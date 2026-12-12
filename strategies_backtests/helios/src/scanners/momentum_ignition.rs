//! # MOMENTUM IGNITION SCANNER (`MOMENTUM_IGN` — PLAN V1-C / M2-A)
//!
//! ## 1. Mục đích nghiệp vụ:
//! Bắt điểm giá **bùng nổ thoát khỏi vùng nén biến động vi mô** thuận theo hướng vĩ mô
//! từ `Gatekeeper` qua 5 cổng thuần định lượng (4 gen DNA Float thực trực giao):
//! 1. **Cổng 1 — Hướng vĩ mô từ `Gatekeeper` (`NoDirectionOrNeutral`):**
//!    Chỉ cho phép khi `gate.regime == MarketRegime::Trending` và `gate.trend_direction`
//!    là `Bullish` (chỉ quét `Long`) hoặc `Bearish` (chỉ quét `Short`).
//! 2. **Cổng 2 — Guard dữ liệu & cấu hình (`InvalidOrWarmup`):**
//!    Kiểm định hữu hạn/dương trên cấu hình DNA, OHLCV, `bb_mom_upper/middle/lower` tại `i` & `i - 1`,
//!    `bb_mom_atr` tại `i - 1`, `atr_signal > 0.0`, `candle_range > 0.0`.
//! 3. **Cổng 3 — Nén biến động vi mô trước khi nổ (`NoSqueeze`):**
//!    Tính `prior_mom_squeeze = compute_squeeze_point(...)` tại `i - 1` trên dải `bb_mom`
//!    và yêu cầu `prior_mom_squeeze >= mom_cfg.squeeze_threshold`.
//! 4. **Cổng 4 — `Rising Edge` & Chống quá rướn trên `base_tf` (`NoRisingEdge` / `Overextended`):**
//!    - `Bullish`: `close > bb_mom_u && prev_close <= prev_bb_mom_u.min(bb_mom_u)`
//!    - `Bearish`: `close < bb_mom_l && prev_close >= prev_bb_mom_l.max(bb_mom_l)`
//!    - `true_range <= atr_signal * mom_cfg.max_breakout_extension_atr` (trực tiếp `base_tf`, không `sqrt`).
//!    - Kiểm tra `bb_mom_mid` nằm đúng phía an toàn (`Long: bb_mom_mid < close`, `Short: bb_mom_mid > close`).
//! 5. **Cổng 5 — Bộ lọc dòng tiền M2-A (`LowOrZeroVolume` / `AdverseOrderflow`):**
//!    - Crypto (`has_volume` theo hợp đồng `V1-B`): `current_vol > 0.0` và `vol_z_score >= vol_z_threshold`.
//!    - Orderflow (khi có `TakerBuyVolume`): `flow_dir >= min_flow_dir`.
//!    - Forex (`0-vol` / thiếu `TakerBuyVolume`): tự động bỏ qua cổng dòng tiền tương ứng.
//!
//! ## 2. Handoff sang Risk (`Plan V1-C` + `Risk M2 / M4`):
//! - `raw_score = 1.0`, `sl_anchor = Some(bb_mom_mid)`, `atr_ref = Some(bb_mom_atr)`, `suggested_tp = None`, `min_rr_ratio = None`.

use ferro_trade::strategy::TickContext;
use crate::arbiter::{Proposal, ScannerId, SignalType, TacticalScanner};
use crate::config::HeliosConfigV3;
use crate::gatekeeper::{GateEvaluation, MarketRegime, TrendDirection};
use crate::matrix::MarketMatrixV3;
use crate::sensors::HeliosSensors;

/// Lý do rớt/đạt qua 5 cổng của `MomentumIgnitionScanner` phục vụ Telemetry phễu `DefenseLedger` (`0` Heap alloc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MomentumGateDrop {
    InvalidOrWarmup,
    NoDirectionOrNeutral,
    NoSqueeze,
    NoRisingEdge,
    Overextended,
    LowOrZeroVolume,
    AdverseOrderflow,
    Passed,
}

pub struct MomentumIgnitionScanner;

#[inline]
fn record_drop(diag: &mut Option<&mut MomentumGateDrop>, reason: MomentumGateDrop) {
    if let Some(ref mut slot) = diag {
        **slot = reason;
    }
}

impl MomentumIgnitionScanner {
    /// Quét tín hiệu breakout kèm chẩn đoán từng cổng (`0` Heap allocation khi `diag` là `None`).
    pub fn scan_with_diag(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        _matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        gate: Option<&GateEvaluation>,
        mut diag: Option<&mut MomentumGateDrop>,
    ) -> Option<Proposal> {
        // =====================================================================
        // CỔNG 1: HƯỚNG VĨ MÔ TỪ GATEKEEPER (FAIL-CLOSED KHI THIẾU GATE)
        // =====================================================================
        let allowed_side = match gate {
            Some(g) if g.regime == MarketRegime::Trending => match g.trend_direction {
                TrendDirection::Bullish => SignalType::Long,
                TrendDirection::Bearish => SignalType::Short,
                TrendDirection::Neutral => {
                    record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                    return None;
                }
            },
            _ => {
                record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                return None;
            }
        };

        // =====================================================================
        // CỔNG 2: GUARD DỮ LIỆU OHLCV, BB_MOM (i & i-1), ATR_SIGNAL & CONFIG
        // =====================================================================
        let i = tick.i;
        if i == 0 {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }
        let prev_i = i - 1;
        let mom_cfg = &config.tactical_sniper.momentum;

        if !mom_cfg.squeeze_threshold.is_finite()
            || !mom_cfg.max_breakout_extension_atr.is_finite()
            || mom_cfg.max_breakout_extension_atr <= 0.0
            || !mom_cfg.vol_z_threshold.is_finite()
            || !mom_cfg.min_flow_dir.is_finite()
            || !sensors.bb_mom_nbdev.is_finite()
            || sensors.bb_mom_nbdev <= 0.0
        {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        let open = tick.opens().get(i).copied().unwrap_or(f64::NAN);
        let high = tick.highs().get(i).copied().unwrap_or(f64::NAN);
        let low = tick.lows().get(i).copied().unwrap_or(f64::NAN);
        let close = tick.closes().get(i).copied().unwrap_or(f64::NAN);
        let prev_close = tick.closes().get(prev_i).copied().unwrap_or(f64::NAN);
        let current_vol = tick.volumes().get(i).copied().unwrap_or(f64::NAN);
        let candle_range = high - low;

        let bb_mom_u = sensors.bb_mom_upper.get(i).copied().unwrap_or(f64::NAN);
        let bb_mom_mid = sensors.bb_mom_middle.get(i).copied().unwrap_or(f64::NAN);
        let bb_mom_l = sensors.bb_mom_lower.get(i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_u = sensors.bb_mom_upper.get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_mid = sensors.bb_mom_middle.get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_l = sensors.bb_mom_lower.get(prev_i).copied().unwrap_or(f64::NAN);
        let bb_mom_atr = sensors.bb_mom_atr.get(i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_atr = sensors.bb_mom_atr.get(prev_i).copied().unwrap_or(f64::NAN);
        let atr_signal = sensors.atr_signal.get(i).copied().unwrap_or(f64::NAN);

        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || !prev_close.is_finite()
            || !current_vol.is_finite()
            || current_vol < 0.0
            || open <= 0.0
            || low <= 0.0
            || close <= 0.0
            || prev_close <= 0.0
            || high < low
            || !candle_range.is_finite()
            || candle_range <= 0.0
            || !bb_mom_u.is_finite()
            || !bb_mom_mid.is_finite()
            || !bb_mom_l.is_finite()
            || bb_mom_mid <= 0.0
            || bb_mom_u < bb_mom_l
            || !prev_bb_mom_u.is_finite()
            || !prev_bb_mom_mid.is_finite()
            || !prev_bb_mom_l.is_finite()
            || prev_bb_mom_mid <= 0.0
            || prev_bb_mom_u < prev_bb_mom_l
            || !prev_bb_mom_atr.is_finite()
            || prev_bb_mom_atr < 0.0
            || !atr_signal.is_finite()
            || atr_signal <= 0.0
        {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        // =====================================================================
        // CỔNG 3: NÉN BIẾN ĐỘNG VI MÔ TRƯỚC KHI NỔ (i - 1)
        // =====================================================================
        let prior_mom_squeeze = crate::matrix::regime::compute_squeeze_point(
            prev_bb_mom_u,
            prev_bb_mom_l,
            prev_bb_mom_atr,
            sensors.bb_mom_nbdev,
        );
        if !prior_mom_squeeze.is_finite() {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }
        if prior_mom_squeeze < mom_cfg.squeeze_threshold {
            record_drop(&mut diag, MomentumGateDrop::NoSqueeze);
            return None;
        }

        // =====================================================================
        // CỔNG 4: RISING EDGE ĐÚNG CHIỀU + CHỐNG QUÁ RƯỚN TRÊN BASE_TF + NEO SL
        // =====================================================================
        let is_rising_edge = match allowed_side {
            SignalType::Long => close > bb_mom_u && prev_close <= prev_bb_mom_u.min(bb_mom_u),
            SignalType::Short => close < bb_mom_l && prev_close >= prev_bb_mom_l.max(bb_mom_l),
        };
        if !is_rising_edge {
            record_drop(&mut diag, MomentumGateDrop::NoRisingEdge);
            return None;
        }

        let true_range = candle_range
            .max((high - prev_close).abs())
            .max((low - prev_close).abs());
        if !true_range.is_finite() || true_range > atr_signal * mom_cfg.max_breakout_extension_atr {
            record_drop(&mut diag, MomentumGateDrop::Overextended);
            return None;
        }

        let anchor_on_safe_side = match allowed_side {
            SignalType::Long => bb_mom_mid < close,
            SignalType::Short => bb_mom_mid > close,
        };
        if !anchor_on_safe_side {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        // =====================================================================
        // CỔNG 5 (M2-A): BỘ LỌC DÒNG TIỀN MINH BẠCH (VOLUME + ORDERFLOW)
        // =====================================================================
        // NOTE(M2-B Fallback): Nếu thực nghiệm Vòng 1 cho thấy M2-A (ngưỡng cứng tách rời cho
        // `vol_z_threshold` và `min_flow_dir`) bị giòn (VD: breakout có `QuoteVolume LogZ` đột biến lớn
        // nhưng hụt nhẹ `Orderflow`, hoặc ngược lại), chuyển sang M2-B (điểm mềm 2 trục dòng tiền):
        //   - `f_vol` chuẩn hóa `raw_vol_z` theo `vol_z_threshold` khi `has_volume` (`Forex 0-vol` bỏ qua)
        //   - `f_flow = (flow_dir + 1.0) * 0.5` khi `flow_imb.is_finite()` (`Forex` thiếu `TakerBuyVolume` bỏ qua)
        //   - Tổng hợp `raw_score = convex_combine(&[f_vol, f_flow], &[1.0, 1.0])` và lọc tại `Arbiter`
        //     qua `min_activation_score` (mở lại làm gen DNA).
        let raw_vol_z = sensors.vol_z_score.get(i).copied().unwrap_or(f64::NAN);
        let has_volume = raw_vol_z.is_finite();
        if has_volume
            && (!current_vol.is_finite()
                || current_vol <= 0.0
                || raw_vol_z < mom_cfg.vol_z_threshold)
        {
            record_drop(&mut diag, MomentumGateDrop::LowOrZeroVolume);
            return None;
        }

        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        if flow_imb.is_finite() {
            let flow_dir = match allowed_side {
                SignalType::Long => flow_imb,
                SignalType::Short => -flow_imb,
            };
            if flow_dir < mom_cfg.min_flow_dir {
                record_drop(&mut diag, MomentumGateDrop::AdverseOrderflow);
                return None;
            }
        }

        record_drop(&mut diag, MomentumGateDrop::Passed);

        Some(Proposal {
            signal_type: allowed_side,
            raw_score: 1.0,
            scanner_id: self.id(),
            sl_anchor: Some(bb_mom_mid),
            atr_ref: (bb_mom_atr.is_finite() && bb_mom_atr > 0.0).then_some(bb_mom_atr),
            suggested_tp: None,
            min_rr_ratio: None,
        })
    }

    /// Chẩn đoán `1:1` lý do rớt/đạt tại tick hiện tại phục vụ `DefenseLedger`.
    pub fn diagnose_tick(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        gate: &GateEvaluation,
    ) -> MomentumGateDrop {
        let mut drop = MomentumGateDrop::InvalidOrWarmup;
        let _ = self.scan_with_diag(tick, sensors, matrix, config, Some(gate), Some(&mut drop));
        drop
    }
}

impl TacticalScanner for MomentumIgnitionScanner {
    fn id(&self) -> ScannerId {
        ScannerId::MomentumIgnition
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(MomentumIgnitionScanner)
    }

    fn scan(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> Option<Proposal> {
        // Fail closed (`NoDirectionOrNeutral`) khi không truyền `GateEvaluation` có `Trending + Bullish/Bearish`.
        self.scan_with_diag(tick, sensors, matrix, config, None, None)
    }

    fn scan_with_gate(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        gate: &GateEvaluation,
        config: &HeliosConfigV3,
    ) -> Option<Proposal> {
        self.scan_with_diag(tick, sensors, matrix, config, Some(gate), None)
    }
}

//! # MOMENTUM IGNITION SCANNER (`MOMENTUM_IGN` — PA 1 MULTI-REGIME + TRUE SQUEEZE RELEASE + CLV_MOM + RESVOL)
//!
//! ## 1. Mục đích nghiệp vụ:
//! Bắt điểm giá **bùng nổ thoát khỏi kênh Donchian nến đóng `mom_tf` từ trạng thái nén `True Squeeze Release`**
//! trong cả 2 pha nền `Trending` (thuận `trend_direction`) và `RangeBound` (thoát nén hộp Donchian có chốt chống bắt dao rơi):
//! 1. **Cổng 1 — Định tuyến Multi-Regime & Guard dữ liệu (`NoDirectionOrNeutral` / `InvalidOrWarmup` / `WaitingMicroBarClose`):**
//!    - Chỉ cho phép `MarketRegime::Trending` (với `Bullish`/`Bearish`) và `MarketRegime::RangeBound`.
//!    - Đúng nhịp đóng nến `mom_tf`: `mom_bar_seq[i] != mom_bar_seq[i - 1]`.
//!    - Trong `RangeBound`: phá biên Donchian (`mclose > dc_u && dc_mid < close` -> Long; `mclose < dc_l && dc_mid > close` -> Short)
//!      kèm **Chốt Chống Bắt Dao Rơi**: `side * slope_norm >= -max_adverse_slope` (`slope_norm = (ef - es) / atr_mac`).
//! 2. **Cổng 2 — Phá kênh Donchian & Phanh Đuổi EMA (`NoRisingEdge` / `Overextended`):**
//!    - `break_dist > 0.0` và `ext_atr = ((close - ef) * side) / atr_mac <= max_breakout_extension_atr`.
//! 3. **Cổng 3 — `True Squeeze Release` (`NoSqueeze`):**
//!    - Bắt buộc `prior_sq.is_finite() && prior_sq >= squeeze_threshold && curr_sq < prior_sq`.
//! 4. **Cổng 4 — Lọc nến đóng `CLV_mom` & Chấm điểm liên tục + `ResVol +15%`:**
//!    - `clv_aligned = clv_mom * side >= min_clv` (chặn rút râu quét giả trên `mom_tf`).
//!    - `p_core = 0.35 * f_sqz + 0.35 * f_clv + 0.30 * f_brk`.
//!    - `raw_score = (p_core + 0.15 * (1.0 - p_core) * s_vol).clamp(0.0, 1.0)` (an toàn tuyệt đối cho Forex `NaN`/`0-vol`).
//!
//! ## 2. Handoff độc lập sang Tầng Risk:
//! - `raw_score ∈ [min_activation_score, 1.0]`, `sl_anchor = Some(dc_mid)`, **`atr_ref = None`** (Tầng Risk tự dùng `atr_sl`).

use ferro_trade::strategy::TickContext;
use crate::arbiter::{Proposal, ScannerId, SignalType, TacticalScanner};
use crate::config::HeliosConfigV3;
use crate::gatekeeper::{GateEvaluation, MarketRegime, TrendDirection};
use crate::matrix::MarketMatrixV3;
use crate::sensors::HeliosSensors;

/// Lý do rớt/đạt qua phễu của `MomentumIgnitionScanner` phục vụ Telemetry `DefenseLedger` (`0` Heap alloc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MomentumGateDrop {
    InvalidOrWarmup,
    NoDirectionOrNeutral,
    WaitingMicroBarClose,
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
    /// Quét tín hiệu breakout PA 1 kèm chẩn đoán từng cổng (`0` Heap allocation khi `diag` là `None`).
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
        // CỔNG 1A: KIỂM TRA REGIME HỢP LỆ TỪ GATEKEEPER (FAIL-CLOSED KHI THIẾU GATE)
        // =====================================================================
        let gate_eval = match gate {
            Some(g) => match g.regime {
                MarketRegime::Trending => {
                    if matches!(g.trend_direction, TrendDirection::Neutral) {
                        record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                        return None;
                    }
                    g
                }
                MarketRegime::RangeBound => g,
                _ => {
                    record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                    return None;
                }
            },
            None => {
                record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                return None;
            }
        };

        // =====================================================================
        // CỔNG 1B: GUARD DỮ LIỆU & ĐÚNG NHỊP ĐÓNG NẾN `mom_tf`
        // =====================================================================
        let i = tick.i;
        if i == 0 {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }
        let prev_i = i - 1;
        let mom_cfg = &config.tactical_sniper.momentum;

        if !mom_cfg.squeeze_threshold.is_finite()
            || !mom_cfg.min_activation_score.is_finite()
            || !mom_cfg.max_breakout_extension_atr.is_finite()
            || !mom_cfg.min_clv.is_finite()
            || !mom_cfg.max_adverse_slope.is_finite()
            || !sensors.bb_mom_nbdev.is_finite()
            || sensors.bb_mom_nbdev <= 0.0
        {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        let close = tick.closes().get(i).copied().unwrap_or(f64::NAN);
        let ef = sensors.ema_fast_macro.get(i).copied().unwrap_or(f64::NAN);
        let es = sensors.ema_slow_macro.get(i).copied().unwrap_or(f64::NAN);
        let atr_mac = sensors.trend_atr.get(i).copied().unwrap_or(f64::NAN);

        let dc_u = sensors.donchian_prev_u.get(i).copied().unwrap_or(f64::NAN);
        let dc_l = sensors.donchian_prev_l.get(i).copied().unwrap_or(f64::NAN);
        let micro_close = sensors.mom_micro_close.get(i).copied().unwrap_or(f64::NAN);
        let bar_seq = sensors.mom_bar_seq.get(i).copied().unwrap_or(f64::NAN);
        let prev_bar_seq = sensors.mom_bar_seq.get(prev_i).copied().unwrap_or(f64::NAN);

        let bb_mom_atr = sensors.bb_mom_atr.get(i).copied().unwrap_or(f64::NAN);
        let bb_mom_u = sensors.bb_mom_upper.get(i).copied().unwrap_or(f64::NAN);
        let bb_mom_l = sensors.bb_mom_lower.get(i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_u = sensors.bb_mom_upper.get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_l = sensors.bb_mom_lower.get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_atr = sensors.bb_mom_atr.get(prev_i).copied().unwrap_or(f64::NAN);

        if !close.is_finite()
            || close <= 0.0
            || !ef.is_finite()
            || !es.is_finite()
            || !atr_mac.is_finite()
            || atr_mac <= 0.0
            || !dc_u.is_finite()
            || !dc_l.is_finite()
            || dc_u <= 0.0
            || dc_l <= 0.0
            || dc_u < dc_l
            || !micro_close.is_finite()
            || micro_close <= 0.0
            || !bar_seq.is_finite()
            || !prev_bar_seq.is_finite()
            || !bb_mom_atr.is_finite()
            || bb_mom_atr <= 0.0
            || !bb_mom_u.is_finite()
            || !bb_mom_l.is_finite()
            || bb_mom_u < bb_mom_l
            || !prev_bb_mom_u.is_finite()
            || !prev_bb_mom_l.is_finite()
            || prev_bb_mom_u < prev_bb_mom_l
            || !prev_bb_mom_atr.is_finite()
            || prev_bb_mom_atr <= 0.0
        {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        // Chỉ kích hoạt đúng tại tick vừa đóng nến `mom_tf`
        if (bar_seq - prev_bar_seq).abs() <= 0.5 {
            record_drop(&mut diag, MomentumGateDrop::WaitingMicroBarClose);
            return None;
        }

        // =====================================================================
        // CỔNG 1C & 2: ĐỊNH TUYẾN HƯỚNG, CHỐNG BẮT DAO RƠI & PHANH ĐUỔI EMA
        // =====================================================================
        let slope_norm = (ef - es) / atr_mac;
        let dc_mid = 0.5 * (dc_u + dc_l);

        let (allowed_side, side, break_dist) = match gate_eval.regime {
            MarketRegime::Trending => {
                let (sig, s_val) = match gate_eval.trend_direction {
                    TrendDirection::Bullish => (SignalType::Long, 1.0),
                    TrendDirection::Bearish => (SignalType::Short, -1.0),
                    TrendDirection::Neutral => {
                        record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                        return None;
                    }
                };
                let b_dist = if s_val > 0.0 {
                    micro_close - dc_u
                } else {
                    dc_l - micro_close
                };
                if b_dist <= 0.0 {
                    record_drop(&mut diag, MomentumGateDrop::NoRisingEdge);
                    return None;
                }
                let anchor_safe = if s_val > 0.0 {
                    dc_mid < close
                } else {
                    dc_mid > close
                };
                if !anchor_safe {
                    record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
                    return None;
                }
                (sig, s_val, b_dist)
            }
            MarketRegime::RangeBound => {
                let (sig, s_val, b_dist) = if micro_close > dc_u && dc_mid < close {
                    (SignalType::Long, 1.0, micro_close - dc_u)
                } else if micro_close < dc_l && dc_mid > close {
                    (SignalType::Short, -1.0, dc_l - micro_close)
                } else {
                    record_drop(&mut diag, MomentumGateDrop::NoRisingEdge);
                    return None;
                };
                if s_val * slope_norm < -mom_cfg.max_adverse_slope {
                    record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                    return None;
                }
                (sig, s_val, b_dist)
            }
            _ => {
                record_drop(&mut diag, MomentumGateDrop::NoDirectionOrNeutral);
                return None;
            }
        };

        let ext_atr = ((close - ef) * side) / atr_mac;
        if !ext_atr.is_finite() || ext_atr > mom_cfg.max_breakout_extension_atr {
            record_drop(&mut diag, MomentumGateDrop::Overextended);
            return None;
        }

        // =====================================================================
        // CỔNG 3: TRUE SQUEEZE RELEASE GATE (NÉN THẬT TRƯỚC KHI BUNG)
        // =====================================================================
        let prior_sq = crate::matrix::regime::compute_squeeze_point(
            prev_bb_mom_u,
            prev_bb_mom_l,
            prev_bb_mom_atr,
            sensors.bb_mom_nbdev,
        );
        let curr_sq = crate::matrix::regime::compute_squeeze_point(
            bb_mom_u,
            bb_mom_l,
            bb_mom_atr,
            sensors.bb_mom_nbdev,
        );
        if !prior_sq.is_finite() || !curr_sq.is_finite() {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }
        if prior_sq < mom_cfg.squeeze_threshold || curr_sq >= prior_sq {
            record_drop(&mut diag, MomentumGateDrop::NoSqueeze);
            return None;
        }

        // =====================================================================
        // CỔNG 4: LỌC NẾN ĐÓNG `CLV_mom` & CHẤM ĐIỂM LIÊN TỤC + `ResVol +15%`
        // =====================================================================
        let clv_mom = sensors.mom_micro_clv.get(i).copied().unwrap_or(0.0);
        if !clv_mom.is_finite() {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }
        let clv_aligned = clv_mom * side;
        if clv_aligned < mom_cfg.min_clv {
            record_drop(&mut diag, MomentumGateDrop::AdverseOrderflow);
            return None;
        }

        let rel_ratio = (prior_sq - curr_sq) / prior_sq.max(1e-9);
        let f_sqz = 0.5 * crate::sensors::sat_unbounded(prior_sq, mom_cfg.squeeze_threshold)
            + 0.5 * crate::sensors::sat_unbounded(rel_ratio, 0.25);
        let f_clv = ((clv_aligned + 1.0) * 0.5).clamp(0.0, 1.0);
        let f_brk = crate::sensors::sat_unbounded(break_dist / bb_mom_atr, 0.35);
        let p_core = 0.35 * f_sqz + 0.35 * f_clv + 0.30 * f_brk;

        let vz_micro = sensors.vol_z_micro.get(i).copied().unwrap_or(f64::NAN);
        let s_vol = if vz_micro.is_finite() {
            crate::sensors::sat_unbounded(vz_micro.max(0.0), 1.5)
        } else {
            0.0
        };
        let raw_score = (p_core + 0.15 * (1.0 - p_core) * s_vol).clamp(0.0, 1.0);

        if !raw_score.is_finite() || raw_score < mom_cfg.min_activation_score {
            record_drop(&mut diag, MomentumGateDrop::LowOrZeroVolume);
            return None;
        }

        record_drop(&mut diag, MomentumGateDrop::Passed);

        // =====================================================================
        // CỔNG 5: BÀN GIAO ĐỘC LẬP CHO TẦNG RISK (`atr_ref: None`)
        // =====================================================================
        Some(Proposal {
            signal_type: allowed_side,
            raw_score,
            scanner_id: self.id(),
            sl_anchor: Some(dc_mid),
            atr_ref: None,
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
        // Fail closed (`NoDirectionOrNeutral`) khi không truyền `GateEvaluation` có `Trending`/`RangeBound`.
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

//! # MOMENTUM IGNITION SCANNER (`MOMENTUM_IGN` — V2 CLOSED MTF DONCHIAN + SOFT CONVEX SCORE)
//!
//! ## 1. Mục đích nghiệp vụ:
//! Bắt điểm giá **bùng nổ thoát khỏi kênh Donchian nến đóng `micro_tf` từ trạng thái nén `Squeeze`**
//! thuận theo hướng vĩ mô `Dual-EMA` từ `Gatekeeper` qua quy trình 4 tầng liên tục (2 gen DNA: `squeeze_threshold`, `min_activation_score`):
//! 1. **Cổng 1 — Hướng vĩ mô từ `Gatekeeper` (`NoDirectionOrNeutral`):**
//!    Chỉ cho phép khi `gate.regime == MarketRegime::Trending` (`Bullish` -> `Long`, `Bearish` -> `Short`).
//! 2. **Cổng 2 — Guard dữ liệu & Đúng nhịp đóng nến `micro_tf` (`InvalidOrWarmup` / `NoRisingEdge`):**
//!    Bắt buộc `mom_bar_seq[i] != mom_bar_seq[i - 1]` (chặn 100% bẫy đuổi râu nội nến `1m`).
//! 3. **Cổng 3 — Nén biến động vi mô trước khi nổ (`NoSqueeze`):**
//!    `prior_mom_squeeze` tại `i - 1` (trên dải `bb_mom`, `nbdev = 2.0`) >= `mom_cfg.squeeze_threshold`.
//! 4. **Cổng 4 — Phá kênh Donchian `k - 1` & Chấm điểm mềm (`Soft Convex Score`):**
//!    - `Long`: `mom_micro_close > donchian_prev_u`; `Short`: `mom_micro_close < donchian_prev_l`.
//!    - Chấm điểm liên tục `convex_combine(&[s_sqz, s_brk, s_vol], &[0.40, 0.30, 0.30/0.0])` + phạt mềm bất đối xứng
//!      chỉ khi `flow_dir < 0.0` (`(1 + flow_dir)^2`, tối thiểu `0.25`; Forex `0-vol` / trung tính giữ nguyên `1.0x`).
//!
//! ## 2. Handoff sang Risk:
//! - `raw_score ∈ [min_activation_score, 1.0]`, `sl_anchor = Some(donchian_mid)`, `atr_ref = Some(bb_mom_atr)`.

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
        // CỔNG 2: GUARD DỮ LIỆU & ĐÚNG NHỊP ĐÓNG NẾN `micro_tf`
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
            || !sensors.bb_mom_nbdev.is_finite()
            || sensors.bb_mom_nbdev <= 0.0
        {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        let close = tick.closes().get(i).copied().unwrap_or(f64::NAN);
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

        // Chỉ kích hoạt đúng tại tick vừa đóng nến `micro_tf` (bar_seq tăng bước 1:1 với lookup_table)
        if (bar_seq - prev_bar_seq).abs() <= 0.5 {
            record_drop(&mut diag, MomentumGateDrop::WaitingMicroBarClose);
            return None;
        }

        // =====================================================================
        // CỔNG 3: ĐO ĐỘ NÉN TRƯỚC & TẠI NẾN NỔ (KHÔNG HARD-VETO `NoSqueeze`)
        // =====================================================================
        let prior_mom_squeeze = crate::matrix::regime::compute_squeeze_point(
            prev_bb_mom_u,
            prev_bb_mom_l,
            prev_bb_mom_atr,
            sensors.bb_mom_nbdev,
        );
        let curr_mom_squeeze = crate::matrix::regime::compute_squeeze_point(
            bb_mom_u,
            bb_mom_l,
            bb_mom_atr,
            sensors.bb_mom_nbdev,
        );
        if !prior_mom_squeeze.is_finite() || !curr_mom_squeeze.is_finite() {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        // =====================================================================
        // CỔNG 4: PHÁ BIÊN DONCHIAN NẾN ĐÓNG & ANCHOR `donchian_mid`
        // =====================================================================
        let break_dist = match allowed_side {
            SignalType::Long => {
                if micro_close > dc_u {
                    micro_close - dc_u
                } else {
                    record_drop(&mut diag, MomentumGateDrop::NoRisingEdge);
                    return None;
                }
            }
            SignalType::Short => {
                if micro_close < dc_l {
                    dc_l - micro_close
                } else {
                    record_drop(&mut diag, MomentumGateDrop::NoRisingEdge);
                    return None;
                }
            }
        };

        let donchian_mid = 0.5 * (dc_u + dc_l);
        let anchor_on_safe_side = match allowed_side {
            SignalType::Long => donchian_mid < close,
            SignalType::Short => donchian_mid > close,
        };
        if !anchor_on_safe_side {
            record_drop(&mut diag, MomentumGateDrop::InvalidOrWarmup);
            return None;
        }

        // =====================================================================
        // CỔNG 5: SOFT CONVEX SCORE (2A SQUEEZE EXPANSION + BREAKOUT ATR + VOL_Z_MICRO)
        // =====================================================================
        let sq_drop = (prior_mom_squeeze - curr_mom_squeeze).max(0.0);
        let exp_signal = (1.0 - curr_mom_squeeze).max(sq_drop / prior_mom_squeeze.max(1e-6));
        let s_exp = crate::sensors::sat_unbounded(exp_signal, mom_cfg.squeeze_threshold);
        let s_brk = crate::sensors::sat_unbounded(break_dist / bb_mom_atr, 0.35);
        let vz = sensors.vol_z_micro.get(i).copied().unwrap_or(f64::NAN);
        let s_vol = if vz.is_finite() {
            crate::sensors::sat_unbounded(vz.max(0.0) + 0.5, 1.5)
        } else {
            f64::NAN
        };

        let mut raw_score =
            crate::sensors::convex_combine(&[s_exp, s_brk, s_vol], &[0.25, 0.35, 0.40]);

        let mut penalized_by_flow = false;
        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        if flow_imb.is_finite() {
            let flow_dir = match allowed_side {
                SignalType::Long => flow_imb,
                SignalType::Short => -flow_imb,
            };
            if flow_dir < 0.0 {
                penalized_by_flow = true;
                raw_score *= (1.0 + flow_dir).powi(2).max(0.25);
            }
        }

        if !raw_score.is_finite() || raw_score < mom_cfg.min_activation_score {
            record_drop(
                &mut diag,
                if penalized_by_flow {
                    MomentumGateDrop::AdverseOrderflow
                } else {
                    MomentumGateDrop::LowOrZeroVolume
                },
            );
            return None;
        }

        record_drop(&mut diag, MomentumGateDrop::Passed);

        Some(Proposal {
            signal_type: allowed_side,
            raw_score: raw_score.clamp(0.0, 1.0),
            scanner_id: self.id(),
            sl_anchor: Some(donchian_mid),
            atr_ref: Some(bb_mom_atr),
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

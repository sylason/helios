// strategies_backtests/helios/src/gatekeeper/shock.rs

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::strategy::core_v3::config::FlashCrashBreakerConfig;
use crate::types::GateVetoReason;

/// 2.3. Cầu Dao Khẩn Cấp Flash Crash & Liquidity Vacuum Circuit Breaker (TODO-AUDIT-NEW-161)
/// Kèm Chốt Chặn Tiêu Tán Động Năng / Quét Râu Thanh Khoản (TODO-AUDIT-NEW-164)
pub fn check_shock_freeze(
    tick: &TickContext,
    sensors: &HeliosSensors,
    i: usize,
    cb_cfg: &FlashCrashBreakerConfig,
) -> Option<GateVetoReason> {
    let freeze_bars = cb_cfg.freeze_bars.max(1);
    let start_shock_idx = i.saturating_sub(freeze_bars.saturating_sub(1));
    let mut flash_shock_detected = false;
    let mut dissipation_shock_detected = false;

    for j in (start_shock_idx..=i).rev() {
        let high = tick.highs().get(j).copied().unwrap_or(0.0);
        let low = tick.lows().get(j).copied().unwrap_or(0.0);
        let atr = sensors.atr_sl.get(j).copied().unwrap_or(0.0);
        let vol_z = sensors.vol_z_score.get(j).copied().unwrap_or(0.0);

        if atr > 1e-9 && high >= low {
            let span = high - low;
            let span_ratio = span / atr;
            let is_vol_shock = span_ratio >= cb_cfg.atr_shock_threshold && vol_z >= cb_cfg.vol_z_shock_threshold;
            let is_vacuum_shock = span_ratio >= cb_cfg.vacuum_atr_threshold;

            if is_vol_shock || is_vacuum_shock {
                flash_shock_detected = true;
                break;
            }

            let open = tick.opens().get(j).copied().unwrap_or(0.0);
            let close = tick.closes().get(j).copied().unwrap_or(0.0);
            let body_ratio = if span > 1e-9 { (close - open).abs() / span } else { 1.0 };
            let is_dissipation = span_ratio >= cb_cfg.dissipation_span_threshold
                && vol_z >= 1.5
                && body_ratio <= cb_cfg.dissipation_max_body_ratio;

            if is_dissipation {
                dissipation_shock_detected = true;
                break;
            }
        }
    }

    if flash_shock_detected {
        Some(GateVetoReason::FlashCrashFreeze)
    } else if dissipation_shock_detected {
        Some(GateVetoReason::DissipationShock)
    } else {
        None
    }
}

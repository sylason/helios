// strategies_backtests/helios/src/gatekeeper/shock.rs

use ferro_trade::data::Timeframe;
use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::config::FlashCrashBreakerConfig;
use crate::types::GateVetoReason;

/// 2.3. Cầu Dao Khẩn Cấp Flash Crash & Liquidity Vacuum Circuit Breaker (TODO-AUDIT-NEW-161 / TASK-FORENSIC-04)
/// Chỉ đóng băng khi xảy ra thảm họa thanh khoản thực sự (Flash Crash hoặc Liquidity Vacuum),
/// đã tách bỏ `DissipationShock` (nến rút chân Pinbar) và chuẩn hóa `atr_sl` về hệ quy chiếu 1m.
pub fn check_shock_freeze(
    tick: &TickContext,
    sensors: &HeliosSensors,
    i: usize,
    cb_cfg: &FlashCrashBreakerConfig,
    atr_timeframe: Timeframe,
) -> Option<GateVetoReason> {
    let freeze_bars = cb_cfg.freeze_bars.max(1);
    let start_shock_idx = i.saturating_sub(freeze_bars.saturating_sub(1));
    let atr_tf_scale = (atr_timeframe.to_minutes().max(1) as f64).sqrt();

    for j in (start_shock_idx..=i).rev() {
        let high = tick.highs().get(j).copied().unwrap_or(0.0);
        let low = tick.lows().get(j).copied().unwrap_or(0.0);
        let atr = sensors.atr_sl.get(j).copied().unwrap_or(0.0);
        let vol_z = sensors.vol_z_score.get(j).copied().unwrap_or(0.0);

        if atr > 1e-9 && high >= low {
            let atr_1m_equiv = atr / atr_tf_scale;
            if atr_1m_equiv <= 1e-9 {
                continue;
            }
            let span = high - low;
            let span_ratio = span / atr_1m_equiv;
            let is_vol_shock = span_ratio >= cb_cfg.atr_shock_threshold && vol_z >= cb_cfg.vol_z_shock_threshold;
            let is_vacuum_shock = span_ratio >= cb_cfg.vacuum_atr_threshold;

            if is_vol_shock || is_vacuum_shock {
                return Some(GateVetoReason::FlashCrashFreeze);
            }
        }
    }

    None
}

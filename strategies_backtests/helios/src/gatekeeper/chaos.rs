// strategies_backtests/helios/src/gatekeeper/chaos.rs

use crate::matrix::MarketMatrixV3;
use crate::types::GateVetoReason;

/// 3. Chốt chặn Bão Chaos Whipsaw (Stateless Hysteresis Lookback K = 5 bars)
/// Trả về `(Option<GateVetoReason>, is_hysteresis_active)`.
pub fn check_chaos_hysteresis(
    matrix: &MarketMatrixV3,
    i: usize,
    current_chaos: f64,
    t_enter: f64,
    delta: f64,
) -> (Option<GateVetoReason>, bool) {
    let t_exit = (t_enter - delta).max(0.0);

    // Trường hợp 3.1: Nến hiện tại vượt ngưỡng kích hoạt bão
    if current_chaos >= t_enter {
        return (Some(GateVetoReason::ChaosWhipsaw), true);
    }

    // Trường hợp 3.2: Nến hiện tại nằm trong dải trễ [t_exit, t_enter]
    if current_chaos >= t_exit {
        let lookback_bars = 5usize;
        let start_idx = i.saturating_sub(lookback_bars.saturating_sub(1));
        let mut storm_locked = false;

        for j in (start_idx..i).rev() {
            let val = matrix.chaos_index.get(j).copied().unwrap_or(f64::NAN);
            if !val.is_finite() {
                break;
            }
            if val >= t_enter {
                storm_locked = true;
                break;
            } else if val < t_exit {
                break;
            }
        }

        if storm_locked {
            return (Some(GateVetoReason::ChaosWhipsaw), true);
        }
    }

    (None, false)
}

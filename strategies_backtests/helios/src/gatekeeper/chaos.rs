// strategies_backtests/helios/src/gatekeeper/chaos.rs

use crate::matrix::MarketMatrixV3;
use crate::types::GateVetoReason;

/// Chuẩn hóa ngưỡng kích hoạt bão `chaos_veto_threshold` về dải hợp lệ `[0.05, 0.99]` (fallback `0.65`).
/// Dùng chung giữa `Gatekeeper` và `RiskManager::manage_trailing_stop` (1 nguồn sự thật duy nhất).
#[inline]
pub fn sanitize_chaos_enter(t_enter_raw: f64) -> f64 {
    if t_enter_raw.is_finite() && t_enter_raw > 0.0 {
        t_enter_raw.clamp(0.05, 0.99)
    } else {
        0.65
    }
}

/// 3. Chốt chặn Bão Chaos Whipsaw (Tiểu chặng 4B-3 — Cách 4B: Stateless MTF-Transition Schmitt Trigger)
/// - Tự động nhận diện số bậc chuyển giá trị MTF của `matrix.chaos_index` (0 phụ thuộc mốc `15m`,
///   không bị chết lâm sàng sau 4 phút trên `15m / 1h / 4h`, 0 thêm RAM).
/// - Kẹp `t_exit >= 0.01` chống lỗi khóa vĩnh viễn khi `delta >= t_enter`.
/// Trả về `(Option<GateVetoReason>, is_hysteresis_active)`.
pub fn check_chaos_hysteresis(
    matrix: &MarketMatrixV3,
    i: usize,
    current_chaos: f64,
    t_enter_raw: f64,
    delta_raw: f64,
) -> (Option<GateVetoReason>, bool) {
    let t_enter = sanitize_chaos_enter(t_enter_raw);
    let max_delta = (t_enter - 0.01).max(0.0);
    let delta = if delta_raw.is_finite() && delta_raw >= 0.0 {
        delta_raw.min(max_delta)
    } else {
        0.10_f64.min(max_delta)
    };
    let t_exit = (t_enter - delta).max(0.01);

    // Trường hợp 3.1: Nến hiện tại vượt ngưỡng kích hoạt bão -> O(1)
    if current_chaos >= t_enter {
        return (Some(GateVetoReason::ChaosWhipsaw), true);
    }

    // Trường hợp 3.2: Nến hiện tại nằm trong dải trễ [t_exit, t_enter) -> quét ngược đếm bậc chuyển MTF
    if current_chaos >= t_exit {
        const MAX_TRANSITIONS: usize = 16; // Tối đa 16 bậc chuyển MTF (VD 4h = 64 tiếng)
        const MAX_SCAN_BARS: usize = 4096; // Trần an toàn chống O(N^2) khi dữ liệu phẳng bệnh lý
        let start_idx = i.saturating_sub(MAX_SCAN_BARS);
        let mut prev_val = current_chaos;
        let mut transitions = 0usize;

        for j in (start_idx..i).rev() {
            let val = matrix.chaos_index.get(j).copied().unwrap_or(f64::NAN);
            if !val.is_finite() || val < 0.0 {
                break;
            }
            if val >= t_enter {
                return (Some(GateVetoReason::ChaosWhipsaw), true);
            }
            if val < t_exit {
                break;
            }
            if (val - prev_val).abs() > 1e-12 {
                transitions += 1;
                if transitions >= MAX_TRANSITIONS {
                    break;
                }
                prev_val = val;
            }
        }
    }

    (None, false)
}

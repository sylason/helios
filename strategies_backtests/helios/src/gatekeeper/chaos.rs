// strategies_backtests/helios/src/gatekeeper/chaos.rs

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

/// 🌪️ Schmitt Trigger `O(1)` cho Cầu Dao Bão Hỗn Loạn Vi Mô (`MicroChaos` — H-V3-08 / PA K3):
/// - Thay thế hoàn toàn vòng lặp quét ngược `4096` nến & giới hạn `16` bậc MTF.
/// - `is_in_chaos == false` -> bật bão (`true`) khi `current_chaos >= t_enter`.
/// - `is_in_chaos == true` -> giữ bão **cho đến khi `current_chaos < t_exit` thật sự** (không bao giờ tự mở khóa giữa cơn bão!).
/// - Gặp 1 nến `NaN` / âm -> giữ nguyên trạng thái cũ `is_in_chaos`.
/// - Kẹp `t_exit >= 0.01` chống khóa vĩnh viễn khi `delta >= t_enter`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChaosTracker {
    pub is_in_chaos: bool,
}

impl ChaosTracker {
    #[inline]
    pub const fn new() -> Self {
        Self { is_in_chaos: false }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.is_in_chaos = false;
    }

    #[inline]
    pub const fn is_in_chaos(&self) -> bool {
        self.is_in_chaos
    }

    /// Cập nhật trạng thái Schmitt Trigger ở chi phí `O(1)`.
    /// Trả về `(Option<GateVetoReason>, is_hysteresis_active)`.
    #[inline]
    pub fn update(
        &mut self,
        current_chaos: f64,
        t_enter_raw: f64,
        delta_raw: f64,
    ) -> (Option<GateVetoReason>, bool) {
        // Nếu gặp 1 nến NaN/±Inf/âm: giữ nguyên trạng thái bão cũ
        if !current_chaos.is_finite() || current_chaos < 0.0 {
            return if self.is_in_chaos {
                (Some(GateVetoReason::ChaosWhipsaw), true)
            } else {
                (None, false)
            };
        }

        let t_enter = sanitize_chaos_enter(t_enter_raw);
        let max_delta = (t_enter - 0.01).max(0.0);
        let delta = if delta_raw.is_finite() && delta_raw >= 0.0 {
            delta_raw.min(max_delta)
        } else {
            0.10_f64.min(max_delta)
        };
        let t_exit = (t_enter - delta).max(0.01);

        if !self.is_in_chaos {
            if current_chaos >= t_enter {
                self.is_in_chaos = true;
                (Some(GateVetoReason::ChaosWhipsaw), true)
            } else {
                (None, false)
            }
        } else if current_chaos < t_exit {
            self.is_in_chaos = false;
            (None, false)
        } else {
            (Some(GateVetoReason::ChaosWhipsaw), true)
        }
    }
}

// strategies_backtests/helios/src/gatekeeper/shock.rs

use ferro_trade::data::Timeframe;
use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::config::FlashCrashBreakerConfig;
use crate::types::GateVetoReason;

/// 2.1. Cầu Dao Khẩn Cấp Flash Crash & Liquidity Vacuum (Tiểu chặng 4B-2 — Cách 4C++):
/// - Thuần vật lý động học giá 2 gen trực giao (`shock_atr_threshold`, `freeze_bars`), Universal cho mọi sàn
///   kể cả Forex 0-volume, Chứng khoán có Gap và Token mệnh giá siêu nhỏ (`$1e-12`).
/// - Chống tự đầu độc mẫu số ATR: dùng `atr_sl[j - 1]` cho `TR_1[j]` và `atr_sl[j - 2]` cho `TR_2[j - 1, j]`.
/// - Bắt trọn cả cú sốc nhảy Gap (`True Range`) lẫn cú sập vắt ngang mốc phút (`TR_2 / sqrt(2)`),
///   với chốt biên `j > start_shock_idx || j == i` tránh kéo dài oan thành `freeze_bars + 1`.
pub fn check_shock_freeze(
    tick: &TickContext,
    sensors: &HeliosSensors,
    i: usize,
    cb_cfg: &FlashCrashBreakerConfig,
    atr_timeframe: Timeframe,
) -> Option<GateVetoReason> {
    let threshold = if cb_cfg.shock_atr_threshold.is_finite() && cb_cfg.shock_atr_threshold > 0.0 {
        cb_cfg.shock_atr_threshold.max(1.0)
    } else {
        4.0
    };
    let freeze_bars = cb_cfg.freeze_bars.max(1);
    let start_shock_idx = i.saturating_sub(freeze_bars.saturating_sub(1));

    // Quy đổi tỷ lệ khung ATR về đúng khung nến cơ sở (O(1) từ init(), hỗ trợ từ T1s tới T1M)
    let base_secs = sensors.base_bar_secs_or(tick).max(1.0);
    let atr_tf_secs = atr_timeframe.to_seconds().max(1) as f64;
    let atr_tf_scale = (atr_tf_secs / base_secs).max(1.0).sqrt();

    let highs = tick.highs();
    let lows = tick.lows();
    let closes = tick.closes();

    for j in (start_shock_idx..=i).rev() {
        let Some(&high) = highs.get(j) else {
            continue;
        };
        let Some(&low) = lows.get(j) else {
            continue;
        };
        if !high.is_finite() || !low.is_finite() || high < low {
            continue;
        }

        // 1. Kiểm định sốc 1 nến (TR_1) so với ATR sạch trước sự kiện (atr_sl[j - 1], fallback atr_sl[j] ở bar đầu warmup)
        let atr_raw_1 = if j > 0 {
            sensors
                .atr_sl
                .get(j - 1)
                .copied()
                .filter(|v| v.is_finite() && *v > 0.0)
        } else {
            None
        }
        .or_else(|| {
            sensors
                .atr_sl
                .get(j)
                .copied()
                .filter(|v| v.is_finite() && *v > 0.0)
        });

        let Some(atr_raw_1) = atr_raw_1 else {
            continue;
        };
        let atr_base_1 = atr_raw_1 / atr_tf_scale;
        if !atr_base_1.is_finite() || atr_base_1 <= 0.0 {
            continue;
        }

        let mut tr_1 = high - low;
        if j > 0 {
            if let Some(&prev_c) = closes.get(j - 1) {
                if prev_c.is_finite() && prev_c > 0.0 {
                    tr_1 = tr_1
                        .max((high - prev_c).abs())
                        .max((low - prev_c).abs());
                }
            }
        }
        let ratio_1 = tr_1 / atr_base_1;
        if ratio_1.is_finite() && ratio_1 >= threshold {
            return Some(GateVetoReason::FlashCrashFreeze);
        }

        // 2. Kiểm định sốc cụm 2 nến liền kề [j - 1, j] chống bẫy vắt ngang mốc phút (dùng atr_sl[j - 2] sạch)
        // Chốt biên: chỉ gộp khi cả j-1 và j đều trong cửa sổ (j > start_shock_idx) HOẶC ngay tại bar hiện tại (j == i)
        if j >= 1 && (j > start_shock_idx || j == i) {
            if let (Some(&prev_h), Some(&prev_l)) = (highs.get(j - 1), lows.get(j - 1)) {
                if prev_h.is_finite() && prev_l.is_finite() && prev_h >= prev_l {
                    let atr_raw_2 = if j >= 2 {
                        sensors
                            .atr_sl
                            .get(j - 2)
                            .copied()
                            .filter(|v| v.is_finite() && *v > 0.0)
                    } else {
                        None
                    }
                    .unwrap_or(atr_raw_1);
                    let atr_base_2 = atr_raw_2 / atr_tf_scale;
                    if atr_base_2.is_finite() && atr_base_2 > 0.0 {
                        let mut hi_2 = high.max(prev_h);
                        let mut lo_2 = low.min(prev_l);
                        if j >= 2 {
                            if let Some(&prev2_c) = closes.get(j - 2) {
                                if prev2_c.is_finite() && prev2_c > 0.0 {
                                    hi_2 = hi_2.max(prev2_c);
                                    lo_2 = lo_2.min(prev2_c);
                                }
                            }
                        }
                        let ratio_2 = (hi_2 - lo_2) / (std::f64::consts::SQRT_2 * atr_base_2);
                        if ratio_2.is_finite() && ratio_2 >= threshold {
                            return Some(GateVetoReason::FlashCrashFreeze);
                        }
                    }
                }
            }
        }
    }

    None
}

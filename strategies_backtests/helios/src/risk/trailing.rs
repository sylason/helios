use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::broker::trade::Trade;
use ferro_trade::strategy::TickContext;

use crate::config::HeliosConfigV3;
use crate::matrix::MarketMatrixV3;
use crate::risk::liquidation::{effective_friction, min_sl_dist_pct};
use crate::sensors::HeliosSensors;
use crate::types::ScannerId;

/// 📏 Trích xuất khoảng rủi ro khởi tạo bất biến `1R` (theo đơn vị giá) của vị thế:
/// 1. Ưu tiên đọc `trade.policy` (bất biến 100% suốt vòng đời lệnh trên `ferro_trade`).
/// 2. Fallback sang `trade.sl_price` CHỈ KHI SL vẫn nằm phía lỗ (hỗ trợ vị thế live/adopted).
/// 3. Fallback cuối cùng sang `current_atr * base_sl_atr`.
/// Luôn kẹp sàn `entry * max(min_sl_dist_pct, 1e-6)` để triệt tiêu chia cho 0 / NaN.
pub fn resolve_one_r(
    trade: &Trade,
    current_atr: f64,
    base_sl_atr: f64,
    min_sl_dist: f64,
) -> Option<f64> {
    let entry = trade.entry_price;
    if !entry.is_finite() || entry <= 0.0 {
        return None;
    }

    let is_long = trade.is_long();
    let safe_floor = entry * if min_sl_dist.is_finite() && min_sl_dist > 0.0 {
        min_sl_dist.max(1e-6)
    } else {
        1e-6
    };

    if let Some(ref policy) = trade.policy {
        match policy {
            RiskPolicy::FixedPrice { sl_price: Some(init_sl), .. } if init_sl.is_finite() => {
                let dist = if is_long { entry - *init_sl } else { *init_sl - entry };
                if dist.is_finite() && dist > 0.0 {
                    return Some(dist.max(safe_floor));
                }
            }
            RiskPolicy::FixedPercentage { sl_pct: Some(pct), .. } if pct.is_finite() && *pct > 0.0 => {
                return Some((entry * *pct).max(safe_floor));
            }
            _ => {}
        }
    }

    if let Some(sl) = trade.sl_price {
        if sl.is_finite() {
            let dist = if is_long { entry - sl } else { sl - entry };
            if dist.is_finite() && dist > 0.0 {
                return Some(dist.max(safe_floor));
            }
        }
    }

    let mult = if base_sl_atr.is_finite() && base_sl_atr > 0.0 {
        base_sl_atr.max(0.5)
    } else {
        2.0
    };
    let atr_dist = if current_atr.is_finite() && current_atr > 0.0 {
        current_atr * mult
    } else {
        0.0
    };

    Some(atr_dist.max(safe_floor))
}

/// 📈 Động cơ khóa lợi nhuận tiệm cận phi thứ nguyên 100% theo `1R` & `%` đỉnh lãi (Cách 1B + P1 + P2):
/// - **Bước 1 (Trước mốc BE — Cách 1B):** Dưới ngưỡng kích hoạt kép `max(active_be_r * 1R, 2.0 * net_be_dist)`
///   và không phải Zombie đang lãi ➔ trả `0.0` (giữ nguyên Hard SL dưới đáy hỗ trợ).
/// - **Bước 2 (Ngay sau mốc BE — Xóa sổ Hố Đen `+$0.02`):**
///   `excess_r = (peak_r - active_be_r).max(0.0)`,
///   `base_lock_ratio = sat_unbounded(excess_r, active_lock_r) * max_profit_lock_ratio`
///   (tăng mượt liên tục từ `0%` ngay tại mốc BE lên tiệm cận `max_profit_lock_ratio`, không giới hạn mức ROE% lấy lời).
/// - **Bước 3 (Co giãn mượt theo Bão `chaos_index` & Zombie đang lãi):**
///   `room_ratio = (1.0 - base_lock_ratio).max(0.0)`,
///   `effective_lock_ratio = (base_lock_ratio + room_ratio * (chaos_index * chaos_tighten_strength)).min(0.90)`.
///   Nếu `zombie_tighten == true` ➔ `effective_lock_ratio = effective_lock_ratio.max(max_profit_lock_ratio)`.
/// - **Bước 4:** Trả `(peak_dist * effective_lock_ratio).max(net_be_dist)`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn calculate_profit_lock_details(
    peak_dist: f64,
    one_r: f64,
    net_be_dist: f64,
    active_be_r: f64,
    active_lock_r: f64,
    max_profit_lock_ratio: f64,
    chaos_index: f64,
    chaos_tighten_strength: f64,
    zombie_tighten: bool,
) -> (f64, f64, f64) {
    if !(peak_dist.is_finite()
        && peak_dist > 0.0
        && one_r.is_finite()
        && one_r > 0.0
        && net_be_dist.is_finite()
        && net_be_dist >= 0.0
        && active_be_r.is_finite()
        && active_be_r > 0.0
        && active_lock_r.is_finite()
        && active_lock_r > 0.0
        && max_profit_lock_ratio.is_finite())
    {
        return (0.0, 0.0, 0.0);
    }

    let max_lock = max_profit_lock_ratio.clamp(0.0, 0.90);
    let be_activation_dist = (active_be_r * one_r).max(2.0 * net_be_dist);
    let is_past_be = peak_dist >= be_activation_dist;
    if !is_past_be && !zombie_tighten {
        return (0.0, 0.0, 0.0);
    }

    let base_lock_ratio = if is_past_be {
        let peak_r = peak_dist / one_r;
        let excess_r = (peak_r - active_be_r).max(0.0);
        let t = crate::sensors::normalizer::sat_unbounded(excess_r, active_lock_r);
        t * max_lock
    } else {
        0.0
    };

    let room_ratio = (1.0 - base_lock_ratio).max(0.0);
    let chaos_val = if chaos_index.is_finite() {
        chaos_index.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let tighten_str = if chaos_tighten_strength.is_finite() {
        chaos_tighten_strength.clamp(0.0, 1.0)
    } else {
        0.0
    };

    let mut effective_lock_ratio = (base_lock_ratio + room_ratio * (chaos_val * tighten_str)).min(0.90);
    if zombie_tighten {
        effective_lock_ratio = effective_lock_ratio.max(max_lock);
    }

    (
        (peak_dist * effective_lock_ratio).max(net_be_dist),
        base_lock_ratio,
        effective_lock_ratio,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn calculate_profit_lock_dist(
    peak_dist: f64,
    one_r: f64,
    net_be_dist: f64,
    active_be_r: f64,
    active_lock_r: f64,
    max_profit_lock_ratio: f64,
    chaos_index: f64,
    chaos_tighten_strength: f64,
    zombie_tighten: bool,
) -> f64 {
    calculate_profit_lock_details(
        peak_dist,
        one_r,
        net_be_dist,
        active_be_r,
        active_lock_r,
        max_profit_lock_ratio,
        chaos_index,
        chaos_tighten_strength,
        zombie_tighten,
    )
    .0
}

/// ⏱️ Đếm số nến thực tế trôi qua kể từ mốc `ts_ms` (Unix ms) bằng `partition_point` O(log N), 0% lookahead:
/// - Miễn nhiễm 100% khoảng nghỉ cuối tuần (48h Forex/Stocks) so với phép chia wall-clock `(now - ts) / delta_t`.
/// - Tương thích `HeliosBridge` Live/Paper nơi `peak_bar` có thể bị lệch sau restart/rolling shift nhưng `peak_timestamp` chính xác.
/// - Fallback an toàn về `i.saturating_sub(fallback_bar)` khi `dt` mock toàn 0 (`dt[i] <= dt[0]`) hoặc thiếu `ts_ms`.
#[inline]
fn bars_since_timestamp_or_bar(
    dt: &[i64],
    i: usize,
    ts_ms: Option<i64>,
    fallback_bar: usize,
) -> usize {
    if let Some(t_ms) = ts_ms {
        if i < dt.len() && dt.len() >= 2 && dt[i] > dt[0] {
            let ts_ns = t_ms.saturating_mul(1_000_000);
            let bar_idx = dt[..=i].partition_point(|&ns| ns < ts_ns);
            return i.saturating_sub(bar_idx);
        }
    }
    i.saturating_sub(fallback_bar)
}

/// 🛡️ Quản lý toàn bộ vị thế đang mở theo kiến trúc Risk V5 Phi Thứ Nguyên (Cách 1B + P1 + P2 + Z1):
/// - Cổng 1: Guard 5 `[H-V2-03]` Giải phóng lệnh Zombie theo phút giao dịch thực (`effective_stagnant_bars * base_bar_secs / 60.0 >= max_stagnant_hold_mins`),
///   miễn nhiễm nghỉ cuối tuần 48h Forex/Stocks (đang lãi thực `> net_be_dist` ➔ siết mượt về `max_profit_lock_ratio`; hòa/lỗ ➔ đóng Market).
/// - Cổng 2: 1 động cơ Trailing SL phi thứ nguyên 100% theo `1R` & `%` đỉnh lãi (2 mốc BE & 2 tốc độ khóa lãi độc lập:
///   `reversion_be_trigger_r / reversion_lock_r` cho `RangeOscillator | ClimaxReversal`,
///   `trend_be_trigger_r / trend_lock_r` cho nhóm sóng lớn), co giãn mượt theo `chaos_index * chaos_tighten_strength`.
/// - Cổng 3: Guard 1 `[H-V2-02]` kẹp trần SL chống `-2021` (không cắt Market oan), Monotonic Ratchet Guard
///   & Guard 4 `[H-V2-04]` Anti-Spam 2 vế `0.05 * atr_sl`.
pub fn manage_trailing_stop(
    config: &HeliosConfigV3,
    matrix: &MarketMatrixV3,
    tick: &mut TickContext,
    sensors: &HeliosSensors,
    debug_mode: bool,
) {
    let i = tick.i;
    let Some(current_atr) = sensors.atr_sl.get(i).copied() else {
        return;
    };
    if !current_atr.is_finite() || current_atr <= 0.0 {
        return;
    }

    let (Some(current_high), Some(current_low), Some(current_close)) = (
        tick.highs().get(i).copied(),
        tick.lows().get(i).copied(),
        tick.closes().get(i).copied(),
    ) else {
        return;
    };
    if !current_high.is_finite()
        || !current_low.is_finite()
        || !current_close.is_finite()
        || current_close <= 0.0
    {
        return;
    }

    let risk_base = &config.risk_management.risk_base;
    let risk_cfg = &config.risk_management.stop_management;
    let friction = effective_friction(risk_base);
    let min_sl_pct = min_sl_dist_pct(risk_base);

    // Đọc thẳng chỉ số mượt `chaos_index` [0..1] (PA K3 — hoàn toàn độc lập với `chaos_veto_threshold` của Gatekeeper)
    let current_chaos = matrix.chaos_index.get(i).copied().unwrap_or(0.0);

    let current_ts_ms = tick.current_timestamp_ms();
    let dt = &tick.data_view.shared.cache.datetime;
    let base_bar_secs = sensors.base_bar_secs_or(tick);

    // Sanitize tường minh các tham số phi thứ nguyên chống NaN/±Inf/<=0 từ cấu hình bất thường
    let trend_be_r = if risk_cfg.trend_be_trigger_r.is_finite() && risk_cfg.trend_be_trigger_r > 0.0 {
        risk_cfg.trend_be_trigger_r
    } else {
        1.20
    };
    let reversion_be_r =
        if risk_cfg.reversion_be_trigger_r.is_finite() && risk_cfg.reversion_be_trigger_r > 0.0 {
            risk_cfg.reversion_be_trigger_r
        } else {
            0.70
        };
    let trend_lock_r = if risk_cfg.trend_lock_r.is_finite() && risk_cfg.trend_lock_r > 0.0 {
        risk_cfg.trend_lock_r
    } else {
        3.50
    };
    let reversion_lock_r =
        if risk_cfg.reversion_lock_r.is_finite() && risk_cfg.reversion_lock_r > 0.0 {
            risk_cfg.reversion_lock_r
        } else {
            1.00
        };
    let max_lock_ratio = if risk_cfg.max_profit_lock_ratio.is_finite() {
        risk_cfg.max_profit_lock_ratio.clamp(0.0, 0.90)
    } else {
        0.55
    };
    let chaos_tighten_strength = if risk_cfg.chaos_tighten_strength.is_finite() {
        risk_cfg.chaos_tighten_strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let max_hold_mins =
        if risk_cfg.max_stagnant_hold_mins.is_finite() && risk_cfg.max_stagnant_hold_mins > 0.0 {
            risk_cfg.max_stagnant_hold_mins
        } else {
            0.0
        };

    for trade in tick.trades.iter().filter(|t| t.is_open()) {
        let entry = trade.entry_price;
        if !entry.is_finite() || entry <= 0.0 {
            continue;
        }
        let is_long = trade.is_long();

        // ---------------------------------------------------------------------
        // TÍNH ĐỈNH THUẬN LỢI O(1) ĐỐI XỨNG LONG/SHORT & THỜI GIAN ĐỨNG IM TỪ ĐỈNH (PHÚT THỰC)
        // ---------------------------------------------------------------------
        let entry_bar = trade.entry_bar;
        let (peak_val, peak_ts_opt) = if is_long {
            let mut max_high = if trade.highest_favorable_price.is_finite()
                && trade.highest_favorable_price > 0.0
            {
                trade.highest_favorable_price
            } else {
                entry
            };
            let mut p_ts = trade.peak_timestamp;
            if i > entry_bar && current_high > max_high {
                max_high = current_high;
                p_ts = current_ts_ms;
            }
            (max_high, p_ts)
        } else {
            let mut min_low = if trade.highest_favorable_price.is_finite()
                && trade.highest_favorable_price > 0.0
            {
                trade.highest_favorable_price
            } else {
                entry
            };
            let mut p_ts = trade.peak_timestamp;
            if i > entry_bar && current_low < min_low {
                min_low = current_low;
                p_ts = current_ts_ms;
            }
            (min_low, p_ts)
        };

        let effective_stagnant_bars =
            bars_since_timestamp_or_bar(dt, i, peak_ts_opt, trade.peak_bar);
        let stagnant_mins = (effective_stagnant_bars as f64) * base_bar_secs / 60.0;

        let Some(one_r) = resolve_one_r(trade, current_atr, risk_cfg.base_sl_atr, min_sl_pct) else {
            continue;
        };
        let net_be_dist = entry * friction;
        let min_sl_dist = entry * min_sl_pct;

        let peak_dist = if is_long { peak_val - entry } else { entry - peak_val };
        let current_dist = if is_long { current_close - entry } else { entry - current_close };
        let current_r = current_dist / one_r;

        let scanner_id = trade.tag.as_deref().and_then(ScannerId::from_tag);

        // ---------------------------------------------------------------------
        // CỔNG 1: GUARD 5 [H-V2-03] — GIẢI PHÓNG LỆNH ZOMBIE TÁCH LÃI / LỖ THEO PHÚT GIAO DỊCH THỰC
        // ---------------------------------------------------------------------
        let mut zombie_tighten = false;
        if max_hold_mins > 0.0 && stagnant_mins >= max_hold_mins {
            if current_dist > net_be_dist {
                // Guard 5 [H-V2-03]: Đang có lãi thực (> Net BE) — không đóng Market oan
                // mà siết mượt tỷ lệ khóa lãi lên tối thiểu `max_profit_lock_ratio` (kèm sàn `net_be_dist`).
                zombie_tighten = true;
            } else {
                if debug_mode {
                    tracing::info!(
                        "⏳ [ZOMBIE RELEASE] Bar: {} | Trade #{} | Stagnant from peak: {:.1}m >= {:.1}m ({} bars) | R: {:+.2}R",
                        i, trade.id, stagnant_mins, max_hold_mins, effective_stagnant_bars, current_r
                    );
                }
                tick.close(None);
                break;
            }
        }

        // ---------------------------------------------------------------------
        // CỔNG 2: ĐỘNG CƠ TRAILING SL PHI THỨ NGUYÊN 100% (CÁCH 1B + P1 + P2)
        // ---------------------------------------------------------------------
        let (active_be_r, active_lock_r) = match scanner_id {
            Some(ScannerId::RangeOscillator | ScannerId::ClimaxReversal) => {
                (reversion_be_r, reversion_lock_r)
            }
            _ => (trend_be_r, trend_lock_r),
        };

        let (locked_dist, base_lock_ratio, effective_lock_ratio) = calculate_profit_lock_details(
            peak_dist,
            one_r,
            net_be_dist,
            active_be_r,
            active_lock_r,
            max_lock_ratio,
            current_chaos,
            chaos_tighten_strength,
            zombie_tighten,
        );
        if locked_dist <= 0.0 {
            continue;
        }

        let raw_calculated_sl = if is_long {
            entry + locked_dist
        } else {
            entry - locked_dist
        };

        // ---------------------------------------------------------------------
        // CỔNG 3: GUARD 1 [H-V2-02] KẸP TRẦN SL (-2021) + MONOTONIC RATCHET + GUARD 4 [H-V2-04] ANTI-SPAM 2 VẾ
        // ---------------------------------------------------------------------
        // Guard 1 [H-V2-02]: Không cắt Market oan khi gặp râu 1m — luôn kẹp trần dưới `current_close - min_sl_dist` (Long)
        // hoặc trên `current_close + min_sl_dist` (Short), để Monotonic Ratchet quyết định có nâng SL hay giữ nguyên.
        let calculated_sl = if is_long {
            raw_calculated_sl.min(current_close - min_sl_dist)
        } else {
            raw_calculated_sl.max(current_close + min_sl_dist)
        };
        let guard1_clamped = if is_long {
            raw_calculated_sl > current_close - min_sl_dist
        } else {
            raw_calculated_sl < current_close + min_sl_dist
        };
        if !calculated_sl.is_finite() || calculated_sl <= 0.0 {
            continue;
        }

        // Monotonic Ratchet Guard: SL chỉ tiến theo hướng có lợi, cấm thụt lùi 100%
        let improvement = match trade.sl_price {
            Some(old) if old.is_finite() => {
                if is_long {
                    calculated_sl - old
                } else {
                    old - calculated_sl
                }
            }
            _ => f64::INFINITY,
        };
        if improvement <= 0.0 {
            continue;
        }

        // Guard 4 [H-V2-04]: `is_first_be_move` chỉ true khi đồng thời SL cũ nằm dưới Net BE
        // VÀ `calculated_sl` thực sự vượt lên >= Net BE (đối xứng cho Short);
        // các nhát kéo còn lại phải tiến >= 0.05 * atr_sl để chống spam API Weight.
        let is_first_be_move = match trade.sl_price {
            Some(old) if old.is_finite() => {
                if is_long {
                    old < entry + net_be_dist - 1e-12 && calculated_sl >= entry + net_be_dist - 1e-12
                } else {
                    old > entry - net_be_dist + 1e-12 && calculated_sl <= entry - net_be_dist + 1e-12
                }
            }
            _ => true,
        };

        if is_first_be_move || improvement >= 0.05 * current_atr {
            if debug_mode {
                let peak_r = peak_dist / one_r;
                let one_r_pct = (one_r / entry) * 100.0;
                tracing::info!(
                    "🎯 [TSL V5 TRACE] Bar: {} | Trade #{} ({}) | peak_r: {:.2}R | 1R: {:.3}% | active_be_r: {:.2}R | base_lock: {:.1}% -> eff_lock: {:.1}% | chaos: {:.3} | zombie: {} | stag_mins: {:.1}m | guard1_clamped: {}",
                    i,
                    trade.id,
                    trade.tag.as_deref().unwrap_or("UNKNOWN"),
                    peak_r,
                    one_r_pct,
                    active_be_r,
                    base_lock_ratio * 100.0,
                    effective_lock_ratio * 100.0,
                    if current_chaos.is_finite() { current_chaos } else { 0.0 },
                    zombie_tighten,
                    stagnant_mins,
                    guard1_clamped
                );
            }
            tick.update_trade_sl_tp(trade.id, Some(calculated_sl), trade.tp_price);
        }
    }
}

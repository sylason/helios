use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::broker::trade::Trade;
use ferro_trade::strategy::TickContext;

use crate::config::{HeliosConfigV3, RiskBaseParams, RiskStopParams};
use crate::matrix::MarketMatrixV3;
use crate::risk::liquidation::{effective_friction, min_sl_dist_pct};
use crate::sensors::HeliosSensors;

/// Đầu vào thuần `O(1)` cho động cơ Trailing Stop `G1+`
/// (không phụ thuộc `TickContext`, `HeliosSensors` hay `MarketMatrixV3`).
#[derive(Debug, Clone, Copy)]
pub struct TrailingEvalInput<'a> {
    pub is_long: bool,
    pub entry_price: f64,
    pub initial_sl: Option<f64>,
    pub current_sl: Option<f64>,
    pub tp_price: Option<f64>,
    pub peak_price: f64,
    pub current_price: f64,
    /// Thước ATR dự phòng cho `resolve_one_r_o1` khi vị thế thiếu `initial_sl` (`adopted` ngoài sàn);
    /// không ghi đè `1R` khi `initial_sl` hợp lệ.
    pub fallback_atr: Option<f64>,
    /// Thời gian giao dịch thực đã trôi qua kể từ lúc mở lệnh (phút); `None` bỏ qua Stagnant Time-Stop.
    pub elapsed_mins: Option<f64>,
    pub risk_base: &'a RiskBaseParams,
    pub stop_cfg: &'a RiskStopParams,
}

/// Kết quả đánh giá từ động cơ Trailing Stop `T2-B` Armed Chandelier `O(1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrailingAction {
    Hold,
    UpdateSl {
        new_sl: f64,
        one_r: f64,
        trail_buffer_r: f64,
        peak_r: f64,
        guard1_clamped: bool,
    },
    CloseStagnant {
        current_r: f64,
    },
}

/// Trích xuất mức `initial_sl` bất biến từ `Trade.policy` (hỗ trợ cả `FixedPrice` và `FixedPercentage`).
#[inline]
fn extract_initial_sl_from_policy(trade: &Trade) -> Option<f64> {
    let entry = trade.entry_price;
    if !entry.is_finite() || entry <= 0.0 {
        return None;
    }
    let is_long = trade.is_long();
    match trade.policy.as_ref()? {
        RiskPolicy::FixedPrice {
            sl_price: Some(init_sl),
            ..
        } if init_sl.is_finite() => Some(*init_sl),
        RiskPolicy::FixedPercentage {
            sl_pct: Some(pct), ..
        } if pct.is_finite() && *pct > 0.0 => Some(if is_long {
            entry * (1.0 - *pct)
        } else {
            entry * (1.0 + *pct)
        }),
        _ => None,
    }
}

/// 📏 Trích xuất khoảng rủi ro khởi tạo bất biến `1R` (theo đơn vị giá) dạng thuần `O(1)`:
/// 1. Ưu tiên `initial_sl` (bất biến 100% suốt vòng đời lệnh).
/// 2. Fallback sang `current_sl` CHỈ KHI SL vẫn nằm phía lỗ (hỗ trợ vị thế live/adopted).
/// 3. Fallback cuối cùng sang `fallback_atr * base_sl_atr`.
/// Luôn kẹp sàn `entry * max(min_sl_pct, 1e-6)` để triệt tiêu chia cho 0 / NaN.
pub fn resolve_one_r_o1(
    is_long: bool,
    entry_price: f64,
    initial_sl: Option<f64>,
    current_sl: Option<f64>,
    fallback_atr: Option<f64>,
    base_sl_atr: f64,
    min_sl_pct: f64,
) -> Option<f64> {
    if !entry_price.is_finite() || entry_price <= 0.0 {
        return None;
    }

    let safe_floor = entry_price
        * if min_sl_pct.is_finite() && min_sl_pct > 0.0 {
            min_sl_pct.max(1e-6)
        } else {
            1e-6
        };

    if let Some(init_sl) = initial_sl.filter(|s| s.is_finite()) {
        let dist = if is_long {
            entry_price - init_sl
        } else {
            init_sl - entry_price
        };
        if dist.is_finite() && dist > 0.0 {
            return Some(dist.max(safe_floor));
        }
    }

    if let Some(sl) = current_sl.filter(|s| s.is_finite()) {
        let dist = if is_long {
            entry_price - sl
        } else {
            sl - entry_price
        };
        if dist.is_finite() && dist > 0.0 {
            return Some(dist.max(safe_floor));
        }
    }

    let mult = if base_sl_atr.is_finite() && base_sl_atr > 0.0 {
        base_sl_atr.max(0.5)
    } else {
        2.0
    };
    let atr_dist = match fallback_atr {
        Some(atr) if atr.is_finite() && atr > 0.0 => atr * mult,
        _ => 0.0,
    };

    Some(atr_dist.max(safe_floor))
}

/// 📏 Wrapper trích xuất `1R` trực tiếp từ `ferro_trade::broker::trade::Trade`.
pub fn resolve_one_r(
    trade: &Trade,
    current_atr: f64,
    base_sl_atr: f64,
    min_sl_dist: f64,
) -> Option<f64> {
    let initial_sl = extract_initial_sl_from_policy(trade);
    let fallback_atr = if current_atr.is_finite() && current_atr > 0.0 {
        Some(current_atr)
    } else {
        None
    };
    resolve_one_r_o1(
        trade.is_long(),
        trade.entry_price,
        initial_sl,
        trade.sl_price,
        fallback_atr,
        base_sl_atr,
        min_sl_dist,
    )
}

/// 📈 Động cơ Trailing SL `T2-B` Armed Chandelier thuần `1R` (2 gen trực giao: `arm_r`, `trail_buffer_r`):
/// - Pha 0 (`peak_r < arm_r`): Trả `None` (`Hold`), bảo toàn 100% khoảng thở `-1R` chống bị quét khi re-test vùng entry.
/// - Pha 1 (`peak_r >= arm_r`): Bảo vệ tối thiểu từ `net_be_dist` trở lên: `max(net_be_dist, peak_dist - trail_buffer_r * one_r)`.
///   Triệt tiêu hoàn toàn vùng kéo SL âm `(-1R, net_be_dist)`.
#[inline]
pub fn calculate_t2b_target_sl_dist(
    peak_dist: f64,
    one_r: f64,
    net_be_dist: f64,
    arm_r: f64,
    trail_buffer_r: f64,
) -> Option<f64> {
    if !(peak_dist.is_finite()
        && peak_dist > 0.0
        && one_r.is_finite()
        && one_r > 0.0
        && net_be_dist.is_finite()
        && net_be_dist >= 0.0
        && arm_r.is_finite()
        && arm_r > 0.0
        && trail_buffer_r.is_finite()
        && trail_buffer_r > 0.0)
    {
        return None;
    }

    let safe_arm_r = arm_r.max(0.50);
    let safe_trail_buf_r = trail_buffer_r.max(0.20);
    let peak_r = peak_dist / one_r;

    if peak_r < safe_arm_r {
        return None;
    }

    let raw_dist = peak_dist - safe_trail_buf_r * one_r;
    Some(raw_dist.max(net_be_dist))
}

/// ⚡ Lõi hàm thuần `O(1)` đánh giá Trailing Stop `T2-B` + Chốt Bảo Vệ:
/// - Chốt 1 (`Stagnant Time-Stop`): chỉ đóng giải phóng vốn khi hết `max_stagnant_hold_mins` kể từ lúc mở lệnh
///   VÀ cả giá hiện tại lẫn `SL` hiện tại đều chưa vào vùng lãi ròng (`<= net_be_dist`).
/// - Động cơ `G1+` thuần `1R` (không phụ thuộc `IndicatorManager`, `HeliosSensors` hay `MarketMatrixV3`).
/// - Chốt 2 (`Exchange & TP Distance Guard`): kẹp `calculated_sl` cách `current_price` và `tp_price` tối thiểu `min_sl_dist`.
/// - Chốt 3 (`Monotonic Ratchet`): SL chỉ tiến theo hướng có lợi khi `improvement > 1e-12` (chống NaN / thụt lùi).
// TODO(Sprint-3): Lõi O(1) không đọc IndicatorManager, sẵn sàng nối vào @markPrice@1s LIVE khi paper trade đạt chuẩn.
pub fn evaluate_trailing_stop_o1(input: &TrailingEvalInput<'_>) -> TrailingAction {
    let entry = input.entry_price;
    let current_price = input.current_price;
    if !entry.is_finite() || entry <= 0.0 || !current_price.is_finite() || current_price <= 0.0 {
        return TrailingAction::Hold;
    }

    let friction = effective_friction(input.risk_base);
    let min_sl_pct = min_sl_dist_pct(input.risk_base);
    let min_sl_dist = entry * min_sl_pct;

    let Some(one_r) = resolve_one_r_o1(
        input.is_long,
        entry,
        input.initial_sl,
        input.current_sl,
        input.fallback_atr,
        input.stop_cfg.base_sl_atr,
        min_sl_pct,
    ) else {
        return TrailingAction::Hold;
    };
    let net_be_dist = (1.5 * friction * entry).max(0.10 * one_r);

    // -------------------------------------------------------------------------
    // CHỐT 1: STAGNANT TIME-STOP (đếm từ lúc mở lệnh, không đóng/siết lệnh đang lãi ròng)
    // -------------------------------------------------------------------------
    // TODO(Exp-ZOff): Tạm tắt nhánh đóng lệnh Zombie (CloseStagnant) để cô lập và thu thập bằng chứng sạch
    // cho G1+ Trailing SL trong pha Trending. Mở lại block này khi đánh giá RangeBound / lệnh chết lâm sàng.
    /*
    let current_dist = if input.is_long {
        current_price - entry
    } else {
        entry - current_price
    };
    let current_r = current_dist / one_r;

    // TODO(Sprint-1-Verify): Kiểm chứng hành vi Stagnant Time-Stop đếm từ entry_time_ns / entry_bar
    // và điều kiện kép (current_dist <= net_be_dist && !sl_locked_in_net_profit) trên walk_forward_smart_seed.
    let max_hold_mins = if input.stop_cfg.max_stagnant_hold_mins.is_finite()
        && input.stop_cfg.max_stagnant_hold_mins > 0.0
    {
        input.stop_cfg.max_stagnant_hold_mins
    } else {
        0.0
    };
    if max_hold_mins > 0.0 {
        if input
            .elapsed_mins
            .is_some_and(|m| m.is_finite() && m >= max_hold_mins)
        {
            let sl_locked_in_net_profit = input.current_sl.is_some_and(|sl| {
                sl.is_finite()
                    && if input.is_long {
                        sl > entry + net_be_dist
                    } else {
                        sl < entry - net_be_dist
                    }
            });
            if current_dist <= net_be_dist && !sl_locked_in_net_profit {
                return TrailingAction::CloseStagnant { current_r };
            }
        }
    }
    */

    // -------------------------------------------------------------------------
    // ĐỘNG CƠ TRAILING SL T2-B ARMED CHANDELIER THUẦN `1R`
    // -------------------------------------------------------------------------
    let peak_dist = if input.peak_price.is_finite() && input.peak_price > 0.0 {
        if input.is_long {
            input.peak_price - entry
        } else {
            entry - input.peak_price
        }
    } else {
        0.0
    };
    let safe_arm_atr = if input.stop_cfg.arm_atr.is_finite() {
        input.stop_cfg.arm_atr.max(0.50)
    } else {
        2.00
    };
    let safe_trail_ratio = if input.stop_cfg.trail_ratio.is_finite() {
        input.stop_cfg.trail_ratio.clamp(0.30, 0.75)
    } else {
        0.55
    };
    let trail_buffer_r = (safe_arm_atr * safe_trail_ratio).clamp(0.25, 1.00);
    let Some(target_dist) = calculate_t2b_target_sl_dist(
        peak_dist,
        one_r,
        net_be_dist,
        safe_arm_atr,
        trail_buffer_r,
    ) else {
        return TrailingAction::Hold;
    };

    let raw_calculated_sl = if input.is_long {
        entry + target_dist
    } else {
        entry - target_dist
    };

    // -------------------------------------------------------------------------
    // CHỐT 2: EXCHANGE & TP DISTANCE GUARD (chống -2021 và không đẩy SL sát TP)
    // -------------------------------------------------------------------------
    let mut calculated_sl = if input.is_long {
        raw_calculated_sl.min(current_price - min_sl_dist)
    } else {
        raw_calculated_sl.max(current_price + min_sl_dist)
    };
    if let Some(tp) = input.tp_price.filter(|t| t.is_finite() && *t > 0.0) {
        if input.is_long {
            calculated_sl = calculated_sl.min(tp - min_sl_dist);
        } else {
            calculated_sl = calculated_sl.max(tp + min_sl_dist);
        }
    }
    if !calculated_sl.is_finite() || calculated_sl <= 0.0 {
        return TrailingAction::Hold;
    }
    let guard1_clamped = (calculated_sl - raw_calculated_sl).abs() > 1e-12;

    // -------------------------------------------------------------------------
    // CHỐT 3: MONOTONIC RATCHET GUARD (thuần túy > 1e-12, không nén Guard 4)
    // -------------------------------------------------------------------------
    let improvement = match input.current_sl {
        Some(old) if old.is_finite() => {
            if input.is_long {
                calculated_sl - old
            } else {
                old - calculated_sl
            }
        }
        _ => f64::INFINITY,
    };
    if improvement <= 1e-12 {
        return TrailingAction::Hold;
    }

    TrailingAction::UpdateSl {
        new_sl: calculated_sl,
        one_r,
        trail_buffer_r,
        peak_r: peak_dist / one_r,
        guard1_clamped,
    }
}

/// ⏱️ Đếm số nến thực tế trôi qua kể từ mốc `ts_ms` (Unix ms) bằng `partition_point` O(log N), 0% lookahead:
/// - Miễn nhiễm 100% khoảng nghỉ cuối tuần (48h Forex/Stocks) so với phép chia wall-clock `(now - ts) / delta_t`.
/// - Tương thích `HeliosBridge` Live/Paper nơi bar index có thể lệch sau restart/rolling shift nhưng timestamp chính xác.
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

/// 🛡️ Wrapper kết nối `TickContext` với lõi `evaluate_trailing_stop_o1`:
/// - Không thoát sớm khi `sensors.atr_sl` rỗng (chỉ truyền `fallback_atr = sensors.atr_sl.get(i).copied()`).
/// - Không đọc `matrix.chaos_index`.
/// - Cập nhật High Watermark `peak_val` từ `current_high` / `current_low` và tính `elapsed_mins` từ `entry_time_ns`/`entry_bar`.
pub fn manage_trailing_stop(
    config: &HeliosConfigV3,
    _matrix: &MarketMatrixV3,
    tick: &mut TickContext,
    sensors: &HeliosSensors,
    debug_mode: bool,
) {
    let i = tick.i;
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

    let fallback_atr = sensors.atr_sl.get(i).copied();
    let risk_base = &config.risk_management.risk_base;
    let risk_cfg = &config.risk_management.stop_management;
    let dt = &tick.data_view.shared.cache.datetime;
    let base_bar_secs = sensors.base_bar_secs_or(tick);

    for trade in tick.trades.iter().filter(|t| t.is_open()) {
        let entry = trade.entry_price;
        if !entry.is_finite() || entry <= 0.0 {
            continue;
        }
        let is_long = trade.is_long();
        let entry_bar = trade.entry_bar;

        let peak_val = if is_long {
            let max_high = if trade.highest_favorable_price.is_finite()
                && trade.highest_favorable_price > 0.0
            {
                trade.highest_favorable_price
            } else {
                entry
            };
            if i > entry_bar && current_high > max_high {
                current_high
            } else {
                max_high
            }
        } else {
            let min_low = if trade.highest_favorable_price.is_finite()
                && trade.highest_favorable_price > 0.0
            {
                trade.highest_favorable_price
            } else {
                entry
            };
            if i > entry_bar && current_low < min_low {
                current_low
            } else {
                min_low
            }
        };

        let entry_ts_ms = trade.entry_time_ns.map(|ns| ns.div_euclid(1_000_000));
        let elapsed_bars = bars_since_timestamp_or_bar(dt, i, entry_ts_ms, entry_bar);
        let elapsed_mins = (elapsed_bars as f64) * base_bar_secs / 60.0;
        let initial_sl = extract_initial_sl_from_policy(trade);

        let action = evaluate_trailing_stop_o1(&TrailingEvalInput {
            is_long,
            entry_price: entry,
            initial_sl,
            current_sl: trade.sl_price,
            tp_price: trade.tp_price,
            peak_price: peak_val,
            current_price: current_close,
            fallback_atr,
            elapsed_mins: Some(elapsed_mins),
            risk_base,
            stop_cfg: risk_cfg,
        });

        match action {
            TrailingAction::Hold => {}
            TrailingAction::CloseStagnant { current_r } => {
                if debug_mode {
                    tracing::info!(
                        "⏳ [ZOMBIE RELEASE] Bar: {} | Trade #{} | Held from entry: {:.1}m >= {:.1}m ({} bars) | R: {:+.2}R",
                        i, trade.id, elapsed_mins, risk_cfg.max_stagnant_hold_mins, elapsed_bars, current_r
                    );
                }
                tick.close(None);
                break;
            }
            TrailingAction::UpdateSl {
                new_sl,
                one_r,
                trail_buffer_r,
                peak_r,
                guard1_clamped,
            } => {
                if debug_mode {
                    let one_r_pct = (one_r / entry) * 100.0;
                    tracing::info!(
                        target: "quant_telemetry",
                        "🎯 [TSL PURE_ATR TRACE] Bar: {} | Trade #{} ({}) | peak: {:.2}x (arm: {:.2}x) | unit: {:.3}% | buf: {:.2}x | new_sl: {} | held: {:.1}m | guard1_clamped: {}",
                        i,
                        trade.id,
                        trade.tag.as_deref().unwrap_or("UNKNOWN"),
                        peak_r,
                        risk_cfg.arm_atr,
                        one_r_pct,
                        trail_buffer_r,
                        crate::telemetry::format_adaptive_price(new_sl),
                        elapsed_mins,
                        guard1_clamped
                    );
                }
                tick.update_trade_sl_tp(trade.id, Some(new_sl), trade.tp_price);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_t2b_1r_normalization_net_be_and_trail_buffer_clamp() {
        let risk_base = RiskBaseParams::default();
        let mut stop_cfg = RiskStopParams::default();
        stop_cfg.arm_atr = 2.00;
        stop_cfg.trail_ratio = 0.75; // 2.00 * 0.75 = 1.50 -> clamp to 1.00

        // 1. Có initial_sl (1R = 5.0), fallback_atr nhỏ (1.0) KHÔNG được làm arm sớm ở +0.52R
        let hold_res = evaluate_trailing_stop_o1(&TrailingEvalInput {
            is_long: true,
            entry_price: 100.0,
            initial_sl: Some(95.0),
            current_sl: Some(95.0),
            tp_price: None,
            peak_price: 102.6,
            current_price: 102.5,
            fallback_atr: Some(1.0),
            elapsed_mins: None,
            risk_base: &risk_base,
            stop_cfg: &stop_cfg,
        });
        assert_eq!(hold_res, TrailingAction::Hold);

        // 2. Khi vượt +2.0R (peak = 110.0), trail_buffer_r bị kẹp <= 1.00 -> SL = 110 - 1.00*5 = 105.0
        let update_res = evaluate_trailing_stop_o1(&TrailingEvalInput {
            is_long: true,
            entry_price: 100.0,
            initial_sl: Some(95.0),
            current_sl: Some(95.0),
            tp_price: None,
            peak_price: 110.0,
            current_price: 109.5,
            fallback_atr: Some(1.0),
            elapsed_mins: None,
            risk_base: &risk_base,
            stop_cfg: &stop_cfg,
        });
        match update_res {
            TrailingAction::UpdateSl {
                new_sl,
                one_r,
                trail_buffer_r,
                peak_r,
                guard1_clamped,
            } => {
                assert!(!guard1_clamped);
                assert!((one_r - 5.0).abs() < 1e-12);
                assert!((trail_buffer_r - 1.00).abs() < 1e-12);
                assert!((peak_r - 2.00).abs() < 1e-12);
                assert!((new_sl - 105.0).abs() < 1e-12);
            }
            other => panic!("Expected UpdateSl, got {:?}", other),
        }

        // 3. Kẹp đáy trail_buffer_r >= 0.25 (0.60 * 0.30 = 0.18 -> 0.25)
        stop_cfg.arm_atr = 0.60;
        stop_cfg.trail_ratio = 0.30;
        let low_clamp = evaluate_trailing_stop_o1(&TrailingEvalInput {
            is_long: true,
            entry_price: 100.0,
            initial_sl: Some(95.0),
            current_sl: Some(95.0),
            tp_price: None,
            peak_price: 103.5, // +0.7R >= 0.6R
            current_price: 103.0,
            fallback_atr: None,
            elapsed_mins: None,
            risk_base: &risk_base,
            stop_cfg: &stop_cfg,
        });
        match low_clamp {
            TrailingAction::UpdateSl {
                new_sl,
                trail_buffer_r,
                ..
            } => {
                assert!((trail_buffer_r - 0.25).abs() < 1e-12);
                // 103.5 - 0.25 * 5.0 = 102.25
                assert!((new_sl - 102.25).abs() < 1e-12);
            }
            other => panic!("Expected UpdateSl, got {:?}", other),
        }
    }
}

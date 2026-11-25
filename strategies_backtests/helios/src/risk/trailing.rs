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

/// 🎯 Hàm khóa lợi nhuận cho Nhánh A Fixed-TP (`5D1-TpRatchet` — RangeOscillator & ClimaxReversal):
/// - Tách hoàn toàn khỏi `be_trigger_r`, `mega_trend_r`, `mega_trend_lock_ratio` của Open-Runner (0% Phanh-Ga).
/// - `activation_dist = (tp_be_ratio.clamp(0.35, 0.85) * tp_dist).max(2.0 * net_be_dist)`.
/// - Dưới `activation_dist` -> trả `0.0` (giữ `Initial_SL`, không siết nhiễu `+8%..+10% ROE`).
/// - Từ `activation_dist` trở lên -> `(peak_dist - activation_dist).max(net_be_dist)` (liên tục C0, 0 chia 0,
///   giữ lãi khi bị front-run ở `85%..99% TP` mà vẫn chừa trọn khoảng thở `activation_dist`).
pub fn calculate_fixed_tp_profit_lock_dist(
    peak_dist: f64,
    tp_dist: f64,
    net_be_dist: f64,
    tp_be_ratio: f64,
) -> f64 {
    if !(peak_dist.is_finite()
        && peak_dist > 0.0
        && tp_dist.is_finite()
        && tp_dist > 0.0
        && net_be_dist.is_finite()
        && net_be_dist >= 0.0
        && tp_be_ratio.is_finite())
    {
        return 0.0;
    }

    let ratio = tp_be_ratio.clamp(0.35, 0.85);
    let activation_dist = (ratio * tp_dist).max(2.0 * net_be_dist);
    if peak_dist < activation_dist {
        return 0.0;
    }

    (peak_dist - activation_dist).max(net_be_dist)
}

/// 📈 Hàm khóa lợi nhuận tiệm cận cho Nhánh B Open-Runner (`5D2-AsymptoticChandelier`) phi thứ nguyên theo `1R`:
/// - Dưới ngưỡng kích hoạt kép `max(be_trigger_r * 1R, 2.0 * net_be_dist)` -> trả `0.0` (giữ nguyên `Initial_SL`).
/// - Trong vùng `[be_trigger_r, mega_trend_r]`: `excess_r = 0.0` -> trả đúng `net_be_dist` (100% Pure Chandelier ATR + sàn Net BE,
///   chấm dứt bóp chết nhịp hồi đầu 38%–50%).
/// - Vượt `mega_trend_r`: dùng DRY `sat_unbounded(excess_r, mega_trend_r) = tanh((peak_r - mega_trend_r) / mega_trend_r)`
///   -> `(peak_dist * lock_ratio).max(net_be_dist)` (liên tục C0 tại `mega_trend_r`, tự động khóa `mega_trend_lock_ratio`
///   ở đỉnh Parabolic `10R..20R` chống xả chữ V khi ATR nở 3x mà `is_chaos = false`).
pub fn calculate_profit_lock_dist(
    peak_dist: f64,
    one_r: f64,
    net_be_dist: f64,
    be_trigger_r: f64,
    mega_trend_r: f64,
    mega_trend_lock_ratio: f64,
) -> f64 {
    if !(peak_dist.is_finite()
        && peak_dist > 0.0
        && one_r.is_finite()
        && one_r > 0.0
        && net_be_dist.is_finite()
        && net_be_dist >= 0.0
        && be_trigger_r.is_finite()
        && be_trigger_r > 0.0
        && mega_trend_r.is_finite()
        && mega_trend_r > 0.0
        && mega_trend_lock_ratio.is_finite())
    {
        return 0.0;
    }

    let be_activation_dist = (be_trigger_r * one_r).max(2.0 * net_be_dist);
    if peak_dist < be_activation_dist {
        return 0.0;
    }

    let peak_r = peak_dist / one_r;
    let excess_r = (peak_r - mega_trend_r).max(0.0);
    let t = crate::sensors::normalizer::sat_unbounded(excess_r, mega_trend_r);
    let lock_ratio = t * mega_trend_lock_ratio.clamp(0.0, 0.90);

    (peak_dist * lock_ratio).max(net_be_dist)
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

/// 🛡️ Quản lý toàn bộ vị thế đang mở theo kiến trúc Risk V4 (`1R + ATR + Regime-Aware`):
/// - Cổng 1: Chốt lời dự phòng cho lệnh Fixed-TP (`tp_price`).
/// - Cổng 2: Impulse Stagnation cho `MomentumIgnition` theo đơn vị `R` (`stagnation_min_r`).
/// - Cổng 3: Giải phóng lệnh Zombie `Z3+` đo từ đỉnh gần nhất (miễn tử Siêu Sóng + siết `tsl_atr_tight`).
/// - Cổng 4: 2 nhánh phòng thủ lãi rõ ràng (Fixed-TP Phương Án B vs Open-Runner `T1`), vá lỗi `Chaos`.
/// - Cổng 5: Chống lỗi Binance `-2021`, Monotonic Ratchet Guard & Anti-Spam `0.05 * ATR`.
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

    // Đồng bộ hệ quy chiếu Chaos [0..1] và sanitize ngưỡng bão 1 nguồn sự thật với Gatekeeper (Tiểu chặng 4B-3)
    let current_chaos = matrix.chaos_index.get(i).copied().unwrap_or(0.0);
    let chaos_enter = crate::gatekeeper::chaos::sanitize_chaos_enter(config.arbiter.chaos_veto_threshold);
    let is_chaos = current_chaos.is_finite() && current_chaos >= chaos_enter;

    let current_ts_ms = tick.current_timestamp_ms();
    let dt = &tick.data_view.shared.cache.datetime;

    // Sanitize tường minh các tham số ATR & Mega-Trend chống NaN/±Inf/<=0 từ cấu hình bất thường
    let mega_trend_r = if risk_cfg.mega_trend_r.is_finite() && risk_cfg.mega_trend_r > 0.0 {
        risk_cfg.mega_trend_r
    } else {
        3.50
    };
    let tsl_tight = if risk_cfg.tsl_atr_tight.is_finite() && risk_cfg.tsl_atr_tight > 0.0 {
        risk_cfg.tsl_atr_tight
    } else {
        1.50
    };
    let tsl_normal = if risk_cfg.tsl_atr_normal.is_finite() && risk_cfg.tsl_atr_normal > 0.0 {
        risk_cfg.tsl_atr_normal
    } else {
        2.50
    };
    let tsl_loose = if risk_cfg.tsl_atr_loose.is_finite() && risk_cfg.tsl_atr_loose > 0.0 {
        risk_cfg.tsl_atr_loose
    } else {
        3.50
    };

    for trade in tick.trades.iter().filter(|t| t.is_open()) {
        let entry = trade.entry_price;
        if !entry.is_finite() || entry <= 0.0 {
            continue;
        }
        let is_long = trade.is_long();

        // ---------------------------------------------------------------------
        // CỔNG 1: CHỐT LỜI DỰ PHÒNG CHO FIXED-TP (BẢO VỆ LIVE KHI CHƯA CÓ TP CLOUD)
        // ---------------------------------------------------------------------
        if let Some(tp) = trade.tp_price {
            if tp.is_finite()
                && tp > 0.0
                && ((is_long && tp > entry && current_close >= tp)
                    || (!is_long && tp < entry && current_close <= tp))
            {
                if debug_mode {
                    tracing::info!(
                        "🎯 [FIXED-TP BACKUP CLOSE] Bar: {} | Trade #{} | Close: {:.6} reached TP: {:.6}",
                        i, trade.id, current_close, tp
                    );
                }
                tick.close(None);
                continue;
            }
        }

        // ---------------------------------------------------------------------
        // TÍNH ĐỈNH THUẬN LỢI O(1) ĐỐI XỨNG LONG/SHORT & THỜI GIAN ĐỨNG IM TỪ ĐỈNH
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

        let trade_entry_ts_ms = trade.entry_time.map(|dt_val| dt_val.and_utc().timestamp_millis());
        let bars_held = bars_since_timestamp_or_bar(dt, i, trade_entry_ts_ms, entry_bar);

        let Some(one_r) = resolve_one_r(trade, current_atr, risk_cfg.base_sl_atr, min_sl_pct) else {
            continue;
        };
        let net_be_dist = entry * friction;
        let min_sl_dist = entry * min_sl_pct;

        let peak_dist = if is_long { peak_val - entry } else { entry - peak_val };
        let current_dist = if is_long { current_close - entry } else { entry - current_close };
        let peak_r = peak_dist / one_r;
        let current_r = current_dist / one_r;

        let scanner_id = trade.tag.as_deref().and_then(ScannerId::from_tag);
        let is_mega_trend = peak_r >= mega_trend_r && current_dist > 0.0;

        // ---------------------------------------------------------------------
        // CỔNG 2: IMPULSE STAGNATION EXIT CHO MOMENTUM IGNITION (PHI THỨ NGUYÊN R)
        // ---------------------------------------------------------------------
        if scanner_id == Some(ScannerId::MomentumIgnition) {
            let mom_cfg = &config.tactical_sniper.momentum;
            let stag_bars = mom_cfg.stagnation_exit_bars.max(1);
            let stag_min_r = if mom_cfg.stagnation_min_r.is_finite() {
                mom_cfg.stagnation_min_r
            } else {
                0.25
            };

            if bars_held >= stag_bars
                && effective_stagnant_bars >= stag_bars
                && current_r < stag_min_r
            {
                if debug_mode {
                    tracing::info!(
                        "⚡ [IMPULSE STAGNATION EXIT] Bar: {} | Trade #{} | Held: {} | Stagnant: {} >= {} | R: {:+.2}R < {:+.2}R",
                        i, trade.id, bars_held, effective_stagnant_bars, stag_bars, current_r, stag_min_r
                    );
                }
                tick.close(None);
                continue;
            }
        }

        // ---------------------------------------------------------------------
        // CỔNG 3: GIẢI PHÓNG LỆNH ZOMBIE ĐI NGANG (Z3+ — RESET THEO ĐỈNH MỚI)
        // ---------------------------------------------------------------------
        let mut zombie_tighten = false;
        let max_hold = risk_cfg.max_stagnant_hold_bars;
        if max_hold > 0 && effective_stagnant_bars >= max_hold {
            if is_mega_trend {
                // Miễn tử Siêu Sóng: không đóng lệnh đột ngột mà siết đệm ATR về tsl_atr_tight
                zombie_tighten = true;
            } else {
                if debug_mode {
                    tracing::info!(
                        "⏳ [ZOMBIE Z3+ RELEASE] Bar: {} | Trade #{} | Stagnant from peak: {} >= {} bars | R: {:+.2}R",
                        i, trade.id, effective_stagnant_bars, max_hold, current_r
                    );
                }
                tick.close(None);
                continue;
            }
        }

        // ---------------------------------------------------------------------
        // CỔNG 4: PHÒNG THỦ LÃI 2 NHÁNH (NHÁNH A: 5D1-TpRatchet vs NHÁNH B: 5D2-AsymptoticChandelier)
        // ---------------------------------------------------------------------
        let valid_tp_dist = trade.tp_price.and_then(|tp| {
            if tp.is_finite() && tp > 0.0 {
                let dist = if is_long { tp - entry } else { entry - tp };
                if dist.is_finite() && dist > 0.0 {
                    Some(dist)
                } else {
                    None
                }
            } else {
                None
            }
        });

        let locked_dist = match valid_tp_dist {
            Some(tp_dist) => calculate_fixed_tp_profit_lock_dist(
                peak_dist,
                tp_dist,
                net_be_dist,
                risk_cfg.tp_be_ratio,
            ),
            None => calculate_profit_lock_dist(
                peak_dist,
                one_r,
                net_be_dist,
                risk_cfg.be_trigger_r,
                mega_trend_r,
                risk_cfg.mega_trend_lock_ratio,
            ),
        };
        if locked_dist <= 0.0 {
            continue;
        }

        let lock_price = if is_long {
            entry + locked_dist
        } else {
            entry - locked_dist
        };

        let mut calculated_sl = if valid_tp_dist.is_some() {
            // NHÁNH A — FIXED-TP (RangeOsc / ClimaxReversal — 5D1-TpRatchet):
            // Chỉ nâng mượt theo `lock_price`; chỉ kích hoạt ATR siết chặt khi gặp bão Chaos lúc đang lãi.
            if is_chaos && current_dist > 0.0 {
                let chaos_sl = if is_long {
                    peak_val - current_atr * tsl_tight
                } else {
                    peak_val + current_atr * tsl_tight
                };
                if is_long {
                    lock_price.max(chaos_sl)
                } else {
                    lock_price.min(chaos_sl)
                }
            } else {
                lock_price
            }
        } else {
            // NHÁNH B — OPEN-RUNNER (TrendPB / Momentum / Absorption — 5D2-AsymptoticChandelier):
            // Chọn đệm ATR theo Chaos / Zombie Siêu Sóng / Mega Trend / Regime của Scanner.
            let atr_mult = if (is_chaos && current_dist > 0.0) || zombie_tighten {
                tsl_tight
            } else if is_mega_trend {
                tsl_loose
            } else {
                match scanner_id {
                    Some(ScannerId::MomentumIgnition) => tsl_loose,
                    Some(ScannerId::TrendPullback | ScannerId::AbsorptionScout) => tsl_normal,
                    Some(ScannerId::RangeOscillator | ScannerId::ClimaxReversal) => tsl_tight,
                    None => tsl_normal,
                }
            };

            let atr_sl = if is_long {
                peak_val - current_atr * atr_mult
            } else {
                peak_val + current_atr * atr_mult
            };
            if is_long {
                atr_sl.max(lock_price)
            } else {
                atr_sl.min(lock_price)
            }
        };

        // ---------------------------------------------------------------------
        // CỔNG 5: CHỐNG LỖI BINANCE -2021 + MONOTONIC RATCHET + ANTI-SPAM 0.05*ATR
        // ---------------------------------------------------------------------
        if (is_long && calculated_sl >= current_close)
            || (!is_long && calculated_sl <= current_close)
        {
            if debug_mode {
                tracing::info!(
                    "🛡️ [LOCKED-SL BREACH EXIT (-2021 GUARD)] Bar: {} | Trade #{} | CalcSL: {:.6} crossed Close: {:.6}",
                    i, trade.id, calculated_sl, current_close
                );
            }
            tick.close(None);
            continue;
        }

        if is_long {
            calculated_sl = calculated_sl.min(current_close - min_sl_dist);
        } else {
            calculated_sl = calculated_sl.max(current_close + min_sl_dist);
        }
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

        // Ưu tiên nhát kéo SL đầu tiên vượt từ vùng lỗ lên vùng >= Net BE ngay lập tức;
        // các nhát kéo tiếp theo phải tiến >= 0.05 * ATR để chống spam API Weight.
        let is_first_be_move = match trade.sl_price {
            Some(old) if old.is_finite() => {
                if is_long {
                    old < entry + net_be_dist - 1e-12
                } else {
                    old > entry - net_be_dist + 1e-12
                }
            }
            _ => true,
        };

        if is_first_be_move || improvement >= 0.05 * current_atr {
            tick.update_trade_sl_tp(trade.id, Some(calculated_sl), trade.tp_price);
        }
    }
}

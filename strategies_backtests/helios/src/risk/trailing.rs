use ferro_trade::strategy::TickContext;
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::matrix::MarketMatrixV3;
use crate::sensors::HeliosSensors;

/// 🛡️ [TODO-STAB-01.B]: Tính toán sàn ROE bảo vệ lợi nhuận đơn điệu (Dynamic Fee-Anchored Ladder).
/// Chuẩn hóa 100% theo ma sát phí 2 chiều và đòn bẩy tài khoản (Friction ROE).
/// Hàm thuần khiết (Pure Function), không phụ thuộc vào trạng thái ngoài, đảm bảo tính tất định và dễ kiểm thử.
pub fn calculate_tiered_profit_floor_roe(
    peak_roe: f64,
    friction_roe: f64,
    net_be_roe: f64,
    base_be_roe_trigger: f64,
    mega_trend_min_lock_roe: f64,
    mega_trend_lock_ratio: f64,
    is_mega_trend: bool,
) -> f64 {
    if friction_roe <= 0.0 || friction_roe.is_nan() || peak_roe <= 0.0 || peak_roe.is_nan() {
        return 0.0;
    }

    // Nấc 0 (True Break-Even): Kích hoạt khi lãi đỉnh MFE >= 2.5 * Friction_ROE
    let tier0_hurdle = (2.5 * friction_roe).max(net_be_roe).max(base_be_roe_trigger);
    // Nấc 1 (Survival Lock): Vượt chi phí 6% ROE (Cứu Lệnh #008, #009)
    let tier1_hurdle = (friction_roe + 0.06).max(tier0_hurdle);
    // Nấc 2 (Half-Back Lock): Vượt chi phí 10% ROE
    let tier2_hurdle = (friction_roe + 0.10).max(tier1_hurdle);
    // Nấc 3 (Trend Lock): Vượt chi phí 18% ROE
    let tier3_hurdle = (friction_roe + 0.18).max(tier2_hurdle);
    // Nấc 4 (Mega Trend): Siêu sóng
    let mega_min = if mega_trend_min_lock_roe > 0.0 { mega_trend_min_lock_roe } else { 0.35 };
    let tier4_hurdle = mega_min.max(tier3_hurdle * 1.25).max(0.35);
    let mega_ratio = if mega_trend_lock_ratio > 0.0 { mega_trend_lock_ratio.min(0.70) } else { 0.50 };

    if peak_roe >= tier4_hurdle || is_mega_trend {
        (peak_roe * mega_ratio).max(net_be_roe)
    } else if peak_roe >= tier3_hurdle {
        (peak_roe * 0.60).max(net_be_roe)
    } else if peak_roe >= tier2_hurdle {
        (peak_roe * 0.50).max(net_be_roe)
    } else if peak_roe >= tier1_hurdle {
        (friction_roe + 0.03).max(net_be_roe)
    } else if peak_roe >= tier0_hurdle {
        net_be_roe
    } else {
        0.0
    }
}

/// Quản lý Trailing Stop cho tất cả các lệnh đang mở (Adaptive Loose Trailing & Stagnant Exit)
pub fn manage_trailing_stop(
    config: &HeliosConfigV3,
    matrix: &MarketMatrixV3,
    tick: &mut TickContext,
    sensors: &HeliosSensors,
    _debug_mode: bool,
) {
    let i = tick.i;
    let risk_cfg = &config.risk_management.stop_management;
    let leverage = config.risk_management.risk_base.leverage.max(1.0);
    
    let current_atr = sensors.atr_sl[i];
    if current_atr.is_nan() || current_atr <= 0.0 {
        return;
    }

    let anomaly_threshold = config.tactical_sniper.anomaly.z_score_threshold;
    let current_anomaly = matrix.chaos_index.get(i).copied().unwrap_or(0.0); 
    let is_volatile = current_anomaly > anomaly_threshold;

    for trade in tick.trades.iter().filter(|t| t.is_open()) {
        let entry_bar = trade.entry_bar;
        
        // 1. Base Multiplier & Playbook Max SL ROE (FLAW-TSL.8: Fallback Hierarchy)
        let (base_multiplier, playbook_max_sl_roe) = if let Some(ref tag_str) = trade.tag {
            match tag_str.as_str() {
                "RANGE_OSC" => (risk_cfg.tsl_atr_tight, config.tactical_sniper.range.max_initial_sl_pct),
                "MOMENTUM_IGN" => (risk_cfg.tsl_atr_loose, config.tactical_sniper.momentum.max_initial_sl_pct),
                "ANOMALY" => (risk_cfg.tsl_atr_loose, config.tactical_sniper.anomaly.max_initial_sl_pct),
                "TREND_PB" => (risk_cfg.tsl_atr_normal, config.tactical_sniper.pullback.max_initial_sl_pct),
                "REVERSAL" => (risk_cfg.tsl_atr_tight, config.tactical_sniper.reversal.max_initial_sl_pct),
                "ABSORPTION" => (risk_cfg.tsl_atr_normal, config.tactical_sniper.absorption.max_initial_sl_pct),
                _ => (risk_cfg.tsl_atr_normal, risk_cfg.default_sl_roe_cap),
            }
        } else {
            (risk_cfg.tsl_atr_normal, risk_cfg.default_sl_roe_cap)
        };

        // 2. [TODO-AUDIT-NEW-12] Bộ Tích Lũy Đơn Điệu O(1) (State Accumulator)
        // Lấy đỉnh thuận lợi đã tích lũy từ Trade và so sánh O(1) với nến hiện tại (nếu i > entry_bar)
        // Triệt tiêu hoàn toàn vòng lặp quét slice O(N) và bảo vệ True High Watermark khi nến trôi khỏi buffer.
        let current_high = tick.highs()[i];
        let current_low = tick.lows()[i];
        let current_ts_ms = tick.current_timestamp_ms();
        let delta_t_ms = tick.candle_interval_ms().unwrap_or(60_000).max(1);

        let (peak_val, peak_ts_opt) = if trade.is_long() {
            let mut max_high = trade.highest_favorable_price;
            let mut p_ts = trade.peak_timestamp;
            if i > entry_bar && current_high > max_high {
                max_high = current_high;
                p_ts = current_ts_ms;
            }
            (max_high, p_ts)
        } else {
            let mut min_low = if trade.highest_favorable_price > 0.0 {
                trade.highest_favorable_price
            } else {
                trade.entry_price
            };
            let mut p_ts = trade.peak_timestamp;
            if i > entry_bar && (current_low < min_low || min_low == 0.0) {
                min_low = current_low;
                p_ts = current_ts_ms;
            }
            (min_low, p_ts)
        };

        // 3. Đếm số nến đi ngang kể từ đỉnh (effective_stagnant_bars) chuẩn hóa thời gian thực
        let effective_stagnant_bars = if let (Some(now_ts), Some(p_ts)) = (current_ts_ms, peak_ts_opt) {
            if now_ts >= p_ts {
                ((now_ts - p_ts) / delta_t_ms) as usize
            } else {
                i.saturating_sub(trade.peak_bar)
            }
        } else {
            i.saturating_sub(trade.peak_bar)
        };

        let time_countdown_bars = risk_cfg.time_countdown_bars.max(1);
        let decay_cycles = effective_stagnant_bars / time_countdown_bars;
        
        let current_pnl = trade.pl(Some(tick.closes()[i]));

        // =========================================================================
        // 🛑 TÁI THIẾT KẾ: GIẢI PHÓNG VỐN NGÂM (STAGNANT CAPITAL RELEASE ĐỘNG)
        // =========================================================================
        // Lệnh chỉ bị đóng do ngâm vốn khi thỏa mãn ĐỒNG THỜI 2 điều kiện:
        // 1. Số nến nắm giữ (holding bars) >= max_stagnant_hold_bars (120 -> 2880 bars)
        // 2. Tỷ lệ lãi trên giá vào lệnh KHÔNG đạt mức tối thiểu (trade_pnl_pct < stagnant_min_profit_pct)
        let trade_entry_ts_ms = trade.entry_time.map(|dt| dt.and_utc().timestamp_millis());
        let bars_held = if let (Some(now_ts), Some(entry_ts)) = (current_ts_ms, trade_entry_ts_ms) {
            if now_ts >= entry_ts {
                ((now_ts - entry_ts) / delta_t_ms) as usize
            } else {
                i.saturating_sub(entry_bar)
            }
        } else {
            i.saturating_sub(entry_bar)
        };
        let current_close = tick.closes()[i];
        let trade_price_pnl_pct = if trade.entry_price > 0.0 {
            if trade.is_long() {
                (current_close - trade.entry_price) / trade.entry_price
            } else {
                (trade.entry_price - current_close) / trade.entry_price
            }
        } else {
            0.0
        };

        let trade_margin = (trade.entry_price * trade.size.abs()) / leverage;
        let current_roe = if trade_margin > 0.0 { current_pnl / trade_margin } else { 0.0 };
        let peak_roe = if trade.entry_price > 0.0 {
            if trade.is_long() {
                ((peak_val - trade.entry_price) / trade.entry_price) * leverage
            } else {
                ((trade.entry_price - peak_val) / trade.entry_price) * leverage
            }
        } else {
            0.0
        };

        // 🛡️ [TODO-AUDIT-NEW-167]: Bỏ qua Stagnant Exit & Zombie Purge nếu vị thế đang có lãi vững chắc (>= +5.0% ROE)
        let is_in_strong_profit = current_roe >= 0.05 || trade_price_pnl_pct >= risk_cfg.stagnant_min_profit_pct;

        let max_hold = risk_cfg.max_stagnant_hold_bars;
        if max_hold > 0 && bars_held >= max_hold && !is_in_strong_profit {
            // Nếu sau thời gian ngâm tối đa mà tỷ lệ lãi chưa đạt ngưỡng tối thiểu
            if _debug_mode {
                tracing::info!(
                    "⏳ [STAGNANT CAPITAL RELEASE] Bar: {} | Trade #{:?} | Held: {} bars >= max: {} | ROE: {:+.2}% < +5.0% -> Closed to release capital",
                    i, trade.id, bars_held, max_hold, current_roe * 100.0
                );
            }
            tick.close(None);
            continue;
        }

        // =========================================================================
        // 🚀 [FLAW-TSL.1: HYBRID TTP - NHÁNH B: PEAK-CALLBACK TRAILING TAKE PROFIT]
        // =========================================================================
        // Áp dụng cho các Playbook xu hướng hoặc không có TP cố định (TREND_PB, MOMENTUM_IGN, ABSORPTION, ANOMALY)
        // Giúp thả diều tối đa lợi nhuận siêu sóng và chỉ chốt lời khi giá tạo đỉnh quay đầu (Callback).
        let tag_str = trade.tag.as_deref().unwrap_or("");

        // =========================================================================
        // ⚡ [TODO-AUDIT-NEW-47: IMPULSE STAGNATION EXIT FOR MOMENTUM IGNITION]
        // =========================================================================
        // Năng lượng xung lực Momentum Ignition suy hao cực nhanh theo hàm số mũ.
        // Nếu sau N nến (mặc định 4 nến) mà giá dậm chân tại chỗ không tạo thêm đỉnh mới
        // (effective_stagnant_bars >= stag_bars) và vị thế chưa đạt ngưỡng lãi vững chắc
        // (current_roe < stag_max_roe, mặc định +2.0% ROE), cú bứt phá coi như đã xịt (Fakeout Trap).
        // Lập tức cắt lỗ vi mô để bảo toàn 99% vốn, không thả trôi về dính full Stop Loss!
        if tag_str == "MOMENTUM_IGN" {
            let mom_cfg = &config.tactical_sniper.momentum;
            let stag_bars = if mom_cfg.stagnation_exit_bars > 0 { mom_cfg.stagnation_exit_bars } else { 4 };
            let stag_max_roe = if mom_cfg.stagnation_max_roe > 0.0 { mom_cfg.stagnation_max_roe } else { 0.02 };

            if bars_held >= stag_bars && effective_stagnant_bars >= stag_bars && current_roe < stag_max_roe {
                if _debug_mode {
                    tracing::info!(
                        "⚡ [IMPULSE STAGNATION EXIT] Bar: {} | Trade #{:?} ({}) | Held: {} >= {} bars | Stagnant: {} bars | ROE: {:+.2}% < {:+.2}% -> Closed failed momentum breakout",
                        i, trade.id, tag_str, bars_held, stag_bars, effective_stagnant_bars, current_roe * 100.0, stag_max_roe * 100.0
                    );
                }
                tick.close(None);
                continue;
            }
        }

        // [ENHANCEMENT 1: REGIME-AWARE DYNAMIC BREAK-EVEN PARAMETERS & DUAL-CRITERION TRIGGER]
        // 1. Phân tầng ngưỡng kích hoạt và khoảng đệm bảo vệ vốn theo 3 nhóm Regime Simplex (Trend, Absorption, Range, Volatile)
        let (be_trigger_mult, _be_buffer_mult) = match tag_str {
            "ABSORPTION" => (
                if risk_cfg.be_atr_trigger_absorption > 0.0 { risk_cfg.be_atr_trigger_absorption } else { 1.2 },
                if risk_cfg.be_buffer_atr_absorption > 0.0 { risk_cfg.be_buffer_atr_absorption } else { 0.8 },
            ),
            "TREND_PB" => (
                if risk_cfg.be_atr_trigger_trend > 0.0 { risk_cfg.be_atr_trigger_trend } else { 2.5 },
                if risk_cfg.be_buffer_atr_trend > 0.0 { risk_cfg.be_buffer_atr_trend } else { 1.5 },
            ),
            "RANGE_OSC" | "REVERSAL" => (
                if risk_cfg.be_atr_trigger_range > 0.0 { risk_cfg.be_atr_trigger_range } else { 1.5 },
                if risk_cfg.be_buffer_atr_range > 0.0 { risk_cfg.be_buffer_atr_range } else { 0.8 },
            ),
            "MOMENTUM_IGN" | "ANOMALY" => (
                if risk_cfg.be_atr_trigger_volatile > 0.0 { risk_cfg.be_atr_trigger_volatile } else { 2.0 },
                if risk_cfg.be_buffer_atr_volatile > 0.0 { risk_cfg.be_buffer_atr_volatile } else { 1.2 },
            ),
            _ => (
                if risk_cfg.be_atr_trigger_trend > 0.0 { risk_cfg.be_atr_trigger_trend } else { 2.5 },
                if risk_cfg.be_buffer_atr_trend > 0.0 { risk_cfg.be_buffer_atr_trend } else { 1.5 },
            ),
        };

        // 2. Tính khoảng cách tiền lời đỉnh chuẩn hóa từ High Watermark
        let peak_dist = if trade.is_long() { peak_val - trade.entry_price } else { trade.entry_price - peak_val };
        let _peak_profit = peak_dist.max(0.0) * trade.size.abs();

        // 3. Single Source of Truth: Tính động fee_buffer_pct từ taker_fee_rate và slippage_allowance_pct
        let round_trip_fee = 2.0 * config.risk_management.risk_base.taker_fee_rate;
        let slippage = config.risk_management.risk_base.slippage_allowance_pct;
        let fee_buffer_pct = round_trip_fee + slippage;

        // 4. Sàn kinh tế kích hoạt BE an toàn (Khử triệt để magic number 0.06 & kế thừa 100% DNA BE)
        // 🛡️ TODO-AUDIT-NEW-196: Với RANGE_OSC có TP0 tại biên đối diện (VAH/VAL), kẹp trần ngưỡng kích hoạt BE
        // tại trung điểm hành trình (0.50 * |TP0 - Entry| >= POC0) nhưng luôn bảo toàn sàn phí net_be_roe.
        let friction_roe = fee_buffer_pct * leverage;
        let net_be_roe = friction_roe + (0.0003 * leverage);
        let structural_poc_dist = if tag_str == "RANGE_OSC" {
            trade.tp_price
                .map(|tp| (tp - trade.entry_price).abs() * 0.50)
                .unwrap_or(f64::INFINITY)
        } else {
            f64::INFINITY
        };
        let structural_poc_roe = if trade.entry_price > 0.0 && structural_poc_dist.is_finite() {
            (structural_poc_dist / trade.entry_price) * leverage
        } else {
            f64::INFINITY
        };
        let be_trigger_roe = risk_cfg.base_be_roe_trigger.min(structural_poc_roe).max(net_be_roe);

        // Khoảng cách giá đỉnh tối thiểu: Kết hợp sàn kinh tế DNA và đệm biến động Regime / POC
        let net_be_gain = trade.entry_price * (net_be_roe / leverage);
        let min_required_gain = trade.entry_price * (be_trigger_roe / leverage);
        let atr_required_gain = current_atr * be_trigger_mult;
        let required_price_gain = min_required_gain
            .max(atr_required_gain)
            .min(structural_poc_dist)
            .max(net_be_gain);

        // 5. Kích hoạt theo Chốt Chặn Kép: Vượt sàn kinh tế DNA VÀ vượt đệm biến động Regime / POC
        let _is_be_triggered = peak_dist >= required_price_gain && peak_roe >= be_trigger_roe;

        // 1. Kiểm tra chế độ Siêu Sóng Mega Trend
        let mega_trend_trigger_pnl = risk_cfg.mega_trend_pnl_trigger * trade.entry_price * trade.size.abs();
        let is_mega_trend = current_pnl > 0.0 && (current_pnl >= mega_trend_trigger_pnl || current_roe >= 0.50);

        // 2. Tính toán hệ số nhân Multiplier hiện tại
        let mut current_multiplier = if is_mega_trend {
            // CHẾ ĐỘ THẢ DIỀU SIÊU SÓNG: Dùng tsl_atr_loose để cho sóng bay cao
            risk_cfg.tsl_atr_loose
        } else if is_volatile && current_pnl > 0.0 {
            if base_multiplier < risk_cfg.tsl_atr_loose {
                risk_cfg.tsl_atr_loose
            } else {
                base_multiplier
            }
        } else {
            base_multiplier
        };

        if decay_cycles > 0 && !is_mega_trend {
            let progressive_factor = risk_cfg.tighten_step_multiplier.powi(decay_cycles as i32);
            current_multiplier *= progressive_factor;
            
            // Tách độc lập sàn siết hẹp bằng tsl_buffer_floor_atr thay vì tsl_atr_tight
            if current_multiplier < risk_cfg.tsl_buffer_floor_atr {
                current_multiplier = risk_cfg.tsl_buffer_floor_atr;
            }
        }

        // [FLAW-TSL.8: DYNAMIC LEVERAGE ROE CAP & UNIVERSAL FLOOR GUARD]
        // Xóa bỏ vĩnh viễn magic number 0.80 / leverage (-80% ROE)
        let cap_price_pct = playbook_max_sl_roe / leverage;
        let effective_cap = cap_price_pct;

        let mut calculated_sl = if trade.is_long() {
            let raw_sl = peak_val - (current_atr * current_multiplier);
            let min_long_sl = trade.entry_price * (1.0 - effective_cap);
            raw_sl.max(min_long_sl)
        } else {
            let raw_sl = peak_val + (current_atr * current_multiplier);
            let max_short_sl = trade.entry_price * (1.0 + effective_cap);
            raw_sl.min(max_short_sl)
        };

        // =========================================================================
        // 🛡️ [TODO-STAB-01.B: TIERED PROFIT RATCHET - DYNAMIC FEE-ANCHORED LADDER]
        // =========================================================================
        // Phá bỏ bẫy Cổng Chờ Kép `is_be_triggered`. Khối Bậc Thang hoạt động độc lập theo High Watermark `peak_roe`.
        let locked_roe_floor = calculate_tiered_profit_floor_roe(
            peak_roe,
            friction_roe,
            net_be_roe,
            be_trigger_roe,
            risk_cfg.mega_trend_min_lock_roe,
            risk_cfg.mega_trend_lock_ratio,
            is_mega_trend,
        );

        if locked_roe_floor > 0.0 {
            if trade.is_long() {
                let min_be_price = trade.entry_price * (1.0 + (locked_roe_floor / leverage));
                calculated_sl = calculated_sl.max(min_be_price);
            } else {
                let max_be_price = trade.entry_price * (1.0 - (locked_roe_floor / leverage));
                calculated_sl = calculated_sl.min(max_be_price);
            }
        }

        // [ENHANCEMENT 3: MONOTONIC RATCHET GUARD]
        // Bảo toàn Stop Loss 1 chiều tuyệt đối: SL chỉ được phép dời theo hướng bảo vệ vốn (Tiến, cấm Lùi).
        // Kích hoạt cập nhật SL ngay khi có lãi danh nghĩa HOẶC Bậc Thang đã khóa sàn lợi nhuận HOẶC Mega Trend.
        if current_pnl > 0.0 || locked_roe_floor > 0.0 || is_mega_trend {
            let sl_changed = if trade.is_long() {
                calculated_sl > trade.sl_price.unwrap_or(f64::NEG_INFINITY)
            } else {
                calculated_sl < trade.sl_price.unwrap_or(f64::INFINITY)
            };

            if sl_changed {
                tick.update_trade_sl_tp(trade.id, Some(calculated_sl), trade.tp_price);
            }
        }
    }
}

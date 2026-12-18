// strategies_backtests/helios/tests/risk/test_trailing_stop.rs
#![allow(unused_imports, dead_code)]

use std::collections::HashMap;
use std::sync::Arc;
use smallvec::SmallVec;

use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::actions::Action;
use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::trade::Trade;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::strategy::TickContext;

use helios::config::HeliosConfigV3;
use helios::matrix::MarketMatrixV3;
use helios::risk::{RiskManager, TrailingAction, TrailingEvalInput};
use helios::strategy::sensors::HeliosSensors;

fn make_bar_cache(len: usize, high: f64, low: f64, close: f64) -> RawDataCache {
    RawDataCache {
        datetime: Arc::new((0..len).map(|k| (k as i64) * 60_000_000_000).collect()),
        open: Arc::new(vec![close; len]),
        high: Arc::new(vec![high; len]),
        low: Arc::new(vec![low; len]),
        close: Arc::new(vec![close; len]),
        volume: Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    }
}

fn make_trade(
    id: usize,
    size: f64,
    entry: f64,
    init_sl: f64,
    curr_sl: f64,
    tp: Option<f64>,
    peak: f64,
    entry_bar: usize,
    peak_bar: usize,
    tag: Option<&str>,
) -> Trade {
    let mut t = Trade::new(id, size, entry, entry_bar, None, tag.map(|s| s.to_string()));
    t.policy = Some(RiskPolicy::FixedPrice {
        sl_price: Some(init_sl),
        tp_price: tp,
    });
    t.sl_price = Some(curr_sl);
    t.tp_price = tp;
    t.highest_favorable_price = peak;
    t.peak_bar = peak_bar;
    t.peak_timestamp = Some((peak_bar as i64) * 60_000);
    t
}

#[test]
fn test_resolve_one_r_immutable_policy_and_fallbacks() {
    // 1. Khi trade.policy có initial_sl = 95.0 nhưng trade.sl_price đã kéo qua Entry lên 105.0,
    //    1R PHẢI vẫn giữ nguyên bất biến bằng 5.0!
    let t_moved = make_trade(1, 1.0, 100.0, 95.0, 105.0, None, 110.0, 0, 5, Some("TREND_PB"));
    let r = RiskManager::resolve_one_r(&t_moved, 2.0, 2.0, 0.001).unwrap();
    assert!((r - 5.0).abs() < 1e-12);

    // 2. Fallback 1: trade.policy == None nhưng trade.sl_price còn ở phía lỗ (96.0) -> 1R = 4.0
    let mut t_adopted_loss = Trade::new(2, 1.0, 100.0, 0, None, Some("TREND_PB".to_string()));
    t_adopted_loss.sl_price = Some(96.0);
    let r2 = RiskManager::resolve_one_r(&t_adopted_loss, 2.0, 2.0, 0.001).unwrap();
    assert!((r2 - 4.0).abs() < 1e-12);

    // 3. Fallback 2: trade.policy == None VÀ sl_price đã nằm phía lãi (102.0) -> fallback ATR * base_sl_atr (2.0 * 2.0 = 4.0)
    let mut t_adopted_profit = Trade::new(3, 1.0, 100.0, 0, None, Some("TREND_PB".to_string()));
    t_adopted_profit.sl_price = Some(102.0);
    let r3 = RiskManager::resolve_one_r(&t_adopted_profit, 2.0, 2.0, 0.001).unwrap();
    assert!((r3 - 4.0).abs() < 1e-12);

    // 4. Short đối xứng: entry = 100.0, init_sl = 104.0 -> 1R = 4.0
    let t_short = make_trade(4, -1.0, 100.0, 104.0, 99.0, None, 92.0, 0, 5, Some("TREND_PB"));
    let r4 = RiskManager::resolve_one_r(&t_short, 2.0, 2.0, 0.001).unwrap();
    assert!((r4 - 4.0).abs() < 1e-12);
}

#[test]
fn test_t2b_armed_chandelier_holds_sub_arm_protects_net_be_and_is_monotonic() {
    let one_r = 5.0;
    let net_be = 1.0;

    // 1. Pha 0 (peak_r < arm_r): giữ nguyên -1R (Hold), tuyệt đối KHÔNG kéo SL vào vùng lỗ (-1R, Net_BE).
    for peak_dist in [1.0, 3.0, 6.5, 8.99] {
        assert!(
            RiskManager::calculate_t2b_target_sl_dist(peak_dist, one_r, net_be, 1.80, 1.00).is_none(),
            "peak_dist={} (< 1.8R * 5 = 9.0) phải giữ nguyên -1R!",
            peak_dist
        );
    }

    // 2. Khi trail_buffer_r >= arm_r (arm=1.80, trail=2.00):
    //    Tại peak=9.0 (+1.8R): raw = 9.0 - 10.0 = -1.0 -> nâng về sàn Net_BE = +1.0!
    //    Tại peak=12.5 (+2.5R): raw = 12.5 - 10.0 = +2.5 >= +1.0 -> trả +2.5!
    assert_eq!(
        RiskManager::calculate_t2b_target_sl_dist(9.0, one_r, net_be, 1.80, 2.00),
        Some(net_be)
    );
    assert_eq!(
        RiskManager::calculate_t2b_target_sl_dist(12.5, one_r, net_be, 1.80, 2.00),
        Some(2.5)
    );

    // 3. Khi trail_buffer_r < arm_r (arm=1.80, trail=0.80):
    //    Tại peak=9.0 (+1.8R): khóa ngay max(Net_BE, 9.0 - 4.0) = +5.0 (+1.0R)!
    assert_eq!(
        RiskManager::calculate_t2b_target_sl_dist(9.0, one_r, net_be, 1.80, 0.80),
        Some(5.0)
    );

    // 4. Đơn điệu không giảm và không bao giờ nằm trong vùng âm (< net_be) sau khi đã arm
    let mut prev = net_be;
    for k in 18..=200 {
        let peak = (k as f64) * 0.5;
        let curr = RiskManager::calculate_t2b_target_sl_dist(peak, one_r, net_be, 1.80, 1.00)
            .expect("Đã vượt arm_r=1.8R phải luôn trả Some(>= net_be)");
        assert!(curr >= net_be - 1e-12, "Không được thấp hơn net_be tại peak={}", peak);
        assert!(curr >= prev - 1e-12, "Vi phạm đơn điệu tại peak={}: {} < {}", peak, curr, prev);
        prev = curr;
    }
}

#[test]
fn test_t2b_holds_below_arm_pure_ratchet_empty_sensors_and_tp_clamp() {
    let len = 10;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10, min_sl_dist = 0.10
    config.risk_management.stop_management.arm_atr = 1.80;
    config.risk_management.stop_management.trail_ratio = 1.00 / 1.80;

    let empty_sensors = HeliosSensors::default();
    let empty_matrix = MarketMatrixV3::default();

    // 1. Pha 0 (+0.6R và +1.2R < arm_r=1.80): GIỮ NGUYÊN -1R (actions rỗng), KHÔNG bóp SL trong vùng âm!
    let dv_sub_arm = DataView::new(make_bar_cache(len, 106.0, 99.0, 105.0));
    let mut act_sub_arm = SmallVec::new();
    let trade_sub_arm = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 106.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_sub_arm = vec![trade_sub_arm];
    let mut tick_sub_arm = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_sub_arm,
        indicator_manager: &im,
        trades: &trades_sub_arm,
        last_closed_trade: None,
        actions: &mut act_sub_arm,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &empty_matrix, &mut tick_sub_arm, &empty_sensors, false);
    assert!(act_sub_arm.is_empty(), "+1.2R (< arm_r=1.80R) phải Hold giữ nguyên -1R!");

    // 2. Pha 1 + Pure Monotonic Ratchet: peak=110 (+2.0R >= arm_r=1.80R) -> SL = max(100.10, 110 - 5) = 105.00
    //    Bước tiến nhỏ 0.01 (> 1e-12) vẫn cập nhật mượt!
    let dv_2r = DataView::new(make_bar_cache(len, 110.0, 104.0, 109.0));
    let expected_2r_sl = 105.0;
    let mut act_micro_step = SmallVec::new();
    let trade_micro = make_trade(2, 1.0, 100.0, 95.0, expected_2r_sl - 0.01, None, 110.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_micro = vec![trade_micro];
    let mut tick_micro = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_2r,
        indicator_manager: &im,
        trades: &trades_micro,
        last_closed_trade: None,
        actions: &mut act_micro_step,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &empty_matrix, &mut tick_micro, &empty_sensors, false);
    match act_micro_step.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - expected_2r_sl).abs() < 1e-9, "T2-B: Bước tiến nhỏ 0.01 phải cập nhật SL lên 105.0, nhận {}", sl);
        }
        other => panic!("T2-B: Kỳ vọng UpdateTradeSlTp(105.0), nhận {:?}", other),
    }

    // 3. M4: TP Distance Guard trong evaluate_trailing_stop_o1 & manage_trailing_stop:
    //    Long entry=100, 1R=5, peak=120 (+4R -> raw SL ~ 115.66), tp_price=Some(110.0), close=111.0
    //    SL bị kẹp <= tp_price - min_sl_dist = 110.0 - 0.10 = 109.90 (bảo vệ TP-A không bị -2021)!
    let res_tp_long = RiskManager::evaluate_trailing_stop_o1(&TrailingEvalInput {
        is_long: true,
        entry_price: 100.0,
        initial_sl: Some(95.0),
        current_sl: Some(95.0),
        tp_price: Some(110.0),
        peak_price: 120.0,
        current_price: 111.0,
        fallback_atr: None,
        elapsed_mins: None,
        risk_base: &config.risk_management.risk_base,
        stop_cfg: &config.risk_management.stop_management,
    });
    match res_tp_long {
        TrailingAction::UpdateSl { new_sl, guard1_clamped, .. } => {
            assert!(guard1_clamped);
            assert!((new_sl - 109.90).abs() < 1e-9, "Long TP Guard phải kẹp SL <= tp - min_sl_dist (109.90), nhận {}", new_sl);
        }
        other => panic!("Kỳ vọng UpdateSl(109.90), nhận {:?}", other),
    }

    // Short đối xứng: entry=100, 1R=5, peak=80, tp_price=Some(90.0), close=89.0 -> kẹp >= 90.10
    let res_tp_short = RiskManager::evaluate_trailing_stop_o1(&TrailingEvalInput {
        is_long: false,
        entry_price: 100.0,
        initial_sl: Some(105.0),
        current_sl: Some(105.0),
        tp_price: Some(90.0),
        peak_price: 80.0,
        current_price: 89.0,
        fallback_atr: None,
        elapsed_mins: None,
        risk_base: &config.risk_management.risk_base,
        stop_cfg: &config.risk_management.stop_management,
    });
    match res_tp_short {
        TrailingAction::UpdateSl { new_sl, guard1_clamped, .. } => {
            assert!(guard1_clamped);
            assert!((new_sl - 90.10).abs() < 1e-9, "Short TP Guard phải kẹp SL >= tp + min_sl_dist (90.10), nhận {}", new_sl);
        }
        other => panic!("Kỳ vọng UpdateSl(90.10), nhận {:?}", other),
    }
}

#[test]
fn test_guard1_exchange_clamp_and_monotonic_ratchet_symmetry() {
    let len = 10;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // min_sl_dist = 0.10
    config.risk_management.stop_management.arm_atr = 1.80;
    config.risk_management.stop_management.trail_ratio = 1.00 / 1.80;

    let sensors = HeliosSensors::default();
    let matrix = MarketMatrixV3::default();

    // 1. Guard 1 (Exchange Clamp -2021): peak=115 (+3R -> raw SL ~ 105.13), close=104.0 (< raw SL)
    //    KHÔNG ClosePosition oan! Kẹp SL về current_close - min_sl_dist = 103.90!
    let dv_clamp = DataView::new(make_bar_cache(len, 115.0, 103.0, 104.0));
    let mut act_clamp = SmallVec::new();
    let trade_clamp = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 115.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_clamp = vec![trade_clamp];
    let mut tick_clamp = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_clamp,
        indicator_manager: &im,
        trades: &trades_clamp,
        last_closed_trade: None,
        actions: &mut act_clamp,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_clamp, &sensors, false);
    assert!(!act_clamp.iter().any(|a| matches!(a, Action::ClosePosition { .. })));
    match act_clamp.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 103.90).abs() < 1e-6, "Guard 1 phải kẹp SL về 103.90, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(103.90), nhận {:?}", other),
    }

    // 2. Guard 1 + Monotonic Ratchet: SL cũ (104.5) > SL sau kẹp (103.90) -> giữ nguyên SL cũ!
    let mut act_ratchet = SmallVec::new();
    let trade_ratchet = make_trade(2, 1.0, 100.0, 95.0, 104.5, None, 115.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_ratchet = vec![trade_ratchet];
    let mut tick_ratchet = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_clamp,
        indicator_manager: &im,
        trades: &trades_ratchet,
        last_closed_trade: None,
        actions: &mut act_ratchet,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_ratchet, &sensors, false);
    assert!(act_ratchet.is_empty(), "Monotonic Ratchet phải giữ nguyên SL cũ khi SL sau kẹp <= SL cũ!");

    // 3. Short Guard 1 & Monotonic Ratchet đối xứng:
    //    peak=85 (-3R -> raw SL ~ 94.87), close=96.0 (> raw SL) -> Guard 1 kẹp về 96.10!
    let dv_short = DataView::new(make_bar_cache(len, 97.0, 85.0, 96.0));
    let mut act_short = SmallVec::new();
    let trade_short = make_trade(3, -1.0, 100.0, 105.0, 105.0, None, 85.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_short = vec![trade_short];
    let mut tick_short = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_short,
        indicator_manager: &im,
        trades: &trades_short,
        last_closed_trade: None,
        actions: &mut act_short,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_short, &sensors, false);
    match act_short.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 96.10).abs() < 1e-6, "Short Guard 1 phải kẹp SL về 96.10, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(96.10), nhận {:?}", other),
    }

    // Short SL cũ 90.0 tốt hơn SL sau kẹp 96.10 -> Hold
    let mut act_short_hold = SmallVec::new();
    let trade_short_hold = make_trade(4, -1.0, 100.0, 105.0, 90.0, None, 85.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_short_hold = vec![trade_short_hold];
    let mut tick_short_hold = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_short,
        indicator_manager: &im,
        trades: &trades_short_hold,
        last_closed_trade: None,
        actions: &mut act_short_hold,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_short_hold, &sensors, false);
    assert!(act_short_hold.is_empty(), "Short Monotonic Ratchet phải cấm dời SL lùi!");
}

#[test]
fn test_leverage_invariance_across_spot_1x_futures_20x_and_forex_500x() {
    let len = 10;
    let raw_cache = make_bar_cache(len, 110.0, 103.0, 109.5); // +2.0R >= arm_r=1.80R trên entry=100, 1R=5
    let dv = DataView::new(raw_cache);
    let im = IndicatorManager::new();
    let sensors = HeliosSensors::default();
    let matrix = MarketMatrixV3::default();

    let trade = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 110.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades = vec![trade];

    let mut sl_results = Vec::new();
    for lev in [1.0, 20.0, 500.0] {
        let mut config = HeliosConfigV3::default();
        config.risk_management.risk_base.leverage = lev;
        config.risk_management.risk_base.taker_fee_rate = 0.0004;
        config.risk_management.risk_base.slippage_allowance_pct = 0.0002;
        config.risk_management.stop_management.arm_atr = 1.80;
        config.risk_management.stop_management.trail_ratio = 1.00 / 1.80;

        let mut actions = SmallVec::new();
        let mut tick = TickContext {
            i: 9,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);
        match actions.first() {
            Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => sl_results.push(*sl),
            other => panic!("Lev {}x phải cập nhật T2-B SL, nhận {:?}", lev, other),
        }
    }

    // Mức SL bảo vệ ở 1x, 20x, 500x PHẢI GIỐNG HỆT NHAU 100% (phi thứ nguyên theo atr_sl / fallback 1R!)
    assert!((sl_results[0] - sl_results[1]).abs() < 1e-12);
    assert!((sl_results[1] - sl_results[2]).abs() < 1e-12);
    assert!(sl_results[0] > 100.10);
}

#[test]
fn test_t2b_pure_1r_ignores_short_atr_clamps_buffer_and_falls_back_for_adopted() {
    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.0010
    config.risk_management.stop_management.arm_atr = 2.00;
    config.risk_management.stop_management.trail_ratio = 0.75; // 2.00 * 0.75 = 1.50 -> clamp 1.00

    // 1. Khi đã có initial_sl (entry=100, initial_sl=95 -> 1R=5.0), atr_sl nhỏ (1.0) KHÔNG kích hoạt sớm ở +0.52R!
    let res_hold_wide_1r = RiskManager::evaluate_trailing_stop_o1(&TrailingEvalInput {
        is_long: true,
        entry_price: 100.0,
        initial_sl: Some(95.0),
        current_sl: Some(95.0),
        tp_price: None,
        peak_price: 102.6,
        current_price: 102.5,
        fallback_atr: Some(1.0),
        elapsed_mins: None,
        risk_base: &config.risk_management.risk_base,
        stop_cfg: &config.risk_management.stop_management,
    });
    assert!(
        matches!(res_hold_wide_1r, TrailingAction::Hold),
        "T2-B thuần 1R phải Hold ở +0.52R dù fallback_atr=1.0!"
    );

    // 2. Khi vượt +2.0R (peak=110.0), trail_buffer_r bị kẹp về 1.00 -> SL = 110.0 - 1.00*5.0 = 105.0
    let res_clamped = RiskManager::evaluate_trailing_stop_o1(&TrailingEvalInput {
        is_long: true,
        entry_price: 100.0,
        initial_sl: Some(95.0),
        current_sl: Some(95.0),
        tp_price: None,
        peak_price: 110.0,
        current_price: 109.5,
        fallback_atr: Some(1.0),
        elapsed_mins: None,
        risk_base: &config.risk_management.risk_base,
        stop_cfg: &config.risk_management.stop_management,
    });
    match res_clamped {
        TrailingAction::UpdateSl {
            new_sl,
            one_r,
            trail_buffer_r,
            ..
        } => {
            assert!((one_r - 5.0).abs() < 1e-12);
            assert!((trail_buffer_r - 1.00).abs() < 1e-12);
            assert!((new_sl - 105.0).abs() < 1e-12);
        }
        other => panic!("Kỳ vọng UpdateSl(105.0), nhận {:?}", other),
    }

    // 3. Adopted position thiếu initial_sl & current_sl -> fallback sang fallback_atr * base_sl_atr (1.0 * 2.0 = 2.0)
    //    peak=104.2 (+2.1R >= 2.0R) -> raw = 4.2 - 1.00*2.0 = 2.20 -> SL = 102.20
    let res_adopted = RiskManager::evaluate_trailing_stop_o1(&TrailingEvalInput {
        is_long: true,
        entry_price: 100.0,
        initial_sl: None,
        current_sl: None,
        tp_price: None,
        peak_price: 104.2,
        current_price: 104.0,
        fallback_atr: Some(1.0),
        elapsed_mins: None,
        risk_base: &config.risk_management.risk_base,
        stop_cfg: &config.risk_management.stop_management,
    });
    match res_adopted {
        TrailingAction::UpdateSl {
            new_sl,
            one_r,
            ..
        } => {
            assert!((one_r - 2.0).abs() < 1e-12);
            assert!((new_sl - 102.20).abs() < 1e-9);
        }
        other => panic!("Adopted position thiếu initial_sl phải fallback atr*base_sl_atr, nhận {:?}", other),
    }

    // 4. Net BE floor = (1.5 * friction * entry).max(0.10 * one_r):
    //    friction = 0.0030, entry = 100 -> 1.5*0.003*100 = 0.45; one_r = 2.0 -> 0.10*2.0 = 0.20 => net_be = 0.45
    //    arm_atr = 0.60, trail_ratio = 0.75 -> trail_buffer_r = 0.45; peak = 101.25 (+0.625R): raw = 1.25 - 0.90 = 0.35 < 0.45 -> khóa ở 100.45!
    config.risk_management.risk_base.taker_fee_rate = 0.0014;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.0030
    config.risk_management.stop_management.arm_atr = 0.60;
    config.risk_management.stop_management.trail_ratio = 0.75;
    let res_net_be = RiskManager::evaluate_trailing_stop_o1(&TrailingEvalInput {
        is_long: true,
        entry_price: 100.0,
        initial_sl: Some(98.0),
        current_sl: Some(98.0),
        tp_price: None,
        peak_price: 101.25,
        current_price: 101.0,
        fallback_atr: None,
        elapsed_mins: None,
        risk_base: &config.risk_management.risk_base,
        stop_cfg: &config.risk_management.stop_management,
    });
    match res_net_be {
        TrailingAction::UpdateSl { new_sl, .. } => {
            assert!((new_sl - 100.45).abs() < 1e-9, "Net BE phải khóa ở 100.45 (1.5*friction*entry), nhận {}", new_sl);
        }
        other => panic!("Kỳ vọng UpdateSl(100.45), nhận {:?}", other),
    }

    // 5. Khi atr_sl=NaN cùng peak=102.6 (< 2.0 * 1R = 10.0) vẫn Hold an toàn
    config.risk_management.stop_management.arm_atr = 2.00;
    let res_nan = RiskManager::evaluate_trailing_stop_o1(&TrailingEvalInput {
        is_long: true,
        entry_price: 100.0,
        initial_sl: Some(95.0),
        current_sl: Some(95.0),
        tp_price: None,
        peak_price: 102.6,
        current_price: 102.5,
        fallback_atr: Some(f64::NAN),
        elapsed_mins: None,
        risk_base: &config.risk_management.risk_base,
        stop_cfg: &config.risk_management.stop_management,
    });
    assert!(matches!(res_nan, TrailingAction::Hold), "Khi atr_sl=NaN phải dùng 1R và Hold khi mới +0.52R!");
}

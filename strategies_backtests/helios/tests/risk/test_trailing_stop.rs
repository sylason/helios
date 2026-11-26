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
use helios::risk::RiskManager;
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
fn test_calculate_profit_lock_dist_monotonic_and_be_floor() {
    let one_r = 10.0;
    let net_be = 2.0; // friction 2.0 giá
    let be_r = 1.2;   // 12.0 giá (> 2 * net_be = 4.0)
    let mega_r = 3.5; // 35.0 giá
    let mega_ratio = 0.60;

    // 1. Dưới be_trigger_r (11.9 < 12.0) -> 0.0 (giữ nguyên Initial_SL)
    assert_eq!(RiskManager::calculate_profit_lock_dist(11.9, one_r, net_be, be_r, mega_r, mega_ratio), 0.0);

    // 2. Trong vùng [be_trigger_r (1.2R), mega_trend_r (3.5R)] -> 5D2-AsymptoticChandelier:
    //    excess_r = 0.0 -> trả đúng net_be_dist (100% Pure Chandelier ATR + sàn Net BE, không bóp nhịp hồi đầu!)
    let at_be = RiskManager::calculate_profit_lock_dist(12.0, one_r, net_be, be_r, mega_r, mega_ratio);
    assert!((at_be - net_be).abs() < 1e-12);
    let at_mid = RiskManager::calculate_profit_lock_dist(22.0, one_r, net_be, be_r, mega_r, mega_ratio);
    assert!((at_mid - net_be).abs() < 1e-12);
    let at_mega = RiskManager::calculate_profit_lock_dist(35.0, one_r, net_be, be_r, mega_r, mega_ratio);
    assert!((at_mega - net_be).abs() < 1e-12);

    // 3. Vượt mega_trend_r: tăng trơn tiệm cận tanh((peak_r - mega_r) / mega_r) * mega_ratio
    //    Tại 7.0R (70.0): excess_r = 3.5 -> tanh(1.0) * 0.60 * 70.0
    let at_7r = RiskManager::calculate_profit_lock_dist(70.0, one_r, net_be, be_r, mega_r, mega_ratio);
    let expected_7r = 70.0 * 1.0_f64.tanh() * mega_ratio;
    assert!((at_7r - expected_7r).abs() < 1e-9);

    // 4. Parabolic 14.0R (140.0): excess_r = 10.5 -> tanh(3.0) ≈ 0.99505 -> khóa sát mega_trend_lock_ratio!
    let at_14r = RiskManager::calculate_profit_lock_dist(140.0, one_r, net_be, be_r, mega_r, mega_ratio);
    let expected_14r = 140.0 * 3.0_f64.tanh() * mega_ratio;
    assert!((at_14r - expected_14r).abs() < 1e-9);
    assert!(at_14r / 140.0 > 0.99 * mega_ratio);

    // 5. Đơn điệu không giảm trên toàn miền
    let mut prev = 0.0;
    for k in 0..=300 {
        let peak = (k as f64) * 0.5;
        let curr = RiskManager::calculate_profit_lock_dist(peak, one_r, net_be, be_r, mega_r, mega_ratio);
        assert!(curr >= prev - 1e-12, "Vi phạm đơn điệu tại peak={}", peak);
        prev = curr;
    }

    // 6. Kiểm tra sàn kinh tế kép 2.0 * net_be khi 1R quá nhỏ (ví dụ one_r = 1.0, be_r = 1.2 -> 1.2 < 4.0)
    assert_eq!(RiskManager::calculate_profit_lock_dist(3.5, 1.0, 2.0, 1.2, 3.5, 0.60), 0.0);
    assert!(RiskManager::calculate_profit_lock_dist(4.1, 1.0, 2.0, 1.2, 3.5, 0.60) >= 2.0);
}

#[test]
fn test_policy_t1_preserves_initial_sl_before_be_trigger() {
    let len = 10;
    let raw_cache = make_bar_cache(len, 109.0, 98.0, 108.0); // Lãi +0.8R < be_trigger_r (1.2R)
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();
    let trade = make_trade(1, 1.0, 100.0, 90.0, 90.0, None, 109.0, 2, 9, Some("TREND_PB"));
    let trades = vec![trade];

    let mut tick = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };

    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.be_trigger_r = 1.20;
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);
    assert!(actions.is_empty(), "Chính sách T1: Chưa đạt be_trigger_r (0.9R < 1.2R) phải giữ nguyên Initial_SL!");
}

#[test]
fn test_unified_trailing_way_b_range_be_trigger_and_mega_trend_upgrade() {
    let len = 10;
    let mut config = HeliosConfigV3::default();
    config.arbiter.chaos_veto_threshold = 0.70;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10
    config.risk_management.stop_management.be_trigger_r = 1.20;
    config.risk_management.stop_management.range_be_trigger_r = 0.70;
    config.risk_management.stop_management.mega_trend_r = 3.0;
    config.risk_management.stop_management.mega_trend_lock_ratio = 0.50;
    config.risk_management.stop_management.tsl_atr_tight = 1.0;
    config.risk_management.stop_management.tsl_atr_normal = 2.5;
    config.risk_management.stop_management.tsl_atr_loose = 4.0;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.20; len]);
    let im = IndicatorManager::new();

    // 1. Cách B: RANGE_OSC tại +0.8R (entry=100, 1R=5, peak=104.0 = +0.8R >= range_be_trigger_r 0.70R, < be_trigger_r 1.20R)
    //    -> PHẢI kích hoạt Net BE & chạy tsl_atr_tight (max(104 - 2.0, 100.10) = 102.0)!
    let raw_range = make_bar_cache(len, 104.0, 101.0, 103.5);
    let dv_range = DataView::new(raw_range);
    let mut actions_range = SmallVec::new();
    let trade_range = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 104.0, 2, 9, Some("RANGE_OSC"));
    let trades_range = vec![trade_range];
    let mut tick_range = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_range,
        indicator_manager: &im,
        trades: &trades_range,
        last_closed_trade: None,
        actions: &mut actions_range,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_range, &sensors, false);
    match actions_range.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 102.0).abs() < 1e-6, "RANGE_OSC ở +0.8R phải chạy tsl_atr_tight = 102.0, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(102.0), nhận {:?}", other),
    }

    // 2. Cùng vị thế +0.8R nhưng là TREND_PB -> chưa đạt be_trigger_r (1.20R) -> giữ nguyên Initial_SL!
    let mut actions_trend = SmallVec::new();
    let trade_trend = make_trade(2, 1.0, 100.0, 95.0, 95.0, None, 104.0, 2, 9, Some("TREND_PB"));
    let trades_trend = vec![trade_trend];
    let mut tick_trend = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_range,
        indicator_manager: &im,
        trades: &trades_trend,
        last_closed_trade: None,
        actions: &mut actions_trend,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_trend, &sensors, false);
    assert!(actions_trend.is_empty(), "TREND_PB ở +0.8R < be_trigger_r (1.20R) phải giữ Initial_SL!");

    // 3. RANGE_OSC phá hộp mạnh lên +4.0R (peak=120.0 >= mega_trend_r 3.0R):
    //    Tự động thăng cấp Mega Trend dùng tsl_atr_loose (120 - 4*2 = 112.0) thay vì tsl_atr_tight (118.0)!
    let raw_mega = make_bar_cache(len, 120.0, 115.0, 119.0);
    let dv_mega = DataView::new(raw_mega);
    let mut actions_mega = SmallVec::new();
    let trade_mega = make_trade(3, 1.0, 100.0, 95.0, 102.0, None, 120.0, 2, 9, Some("RANGE_OSC"));
    let trades_mega = vec![trade_mega];
    let mut tick_mega = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_mega,
        indicator_manager: &im,
        trades: &trades_mega,
        last_closed_trade: None,
        actions: &mut actions_mega,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_mega, &sensors, false);
    match actions_mega.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 112.0).abs() < 1e-6, "RANGE_OSC phá hộp đạt Mega Trend phải thăng cấp tsl_atr_loose = 112.0, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(112.0), nhận {:?}", other),
    }
}

#[test]
fn test_open_runner_chaos_fix_guard1_clamp_guard4_anti_spam() {
    let len = 10;
    let mut config = HeliosConfigV3::default();
    config.arbiter.chaos_veto_threshold = 0.70;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> min_sl_dist = 0.10
    config.risk_management.stop_management.be_trigger_r = 1.0;
    config.risk_management.stop_management.mega_trend_r = 4.0;
    config.risk_management.stop_management.mega_trend_lock_ratio = 0.50;
    config.risk_management.stop_management.tsl_atr_tight = 1.0;
    config.risk_management.stop_management.tsl_atr_normal = 2.5;
    config.risk_management.stop_management.tsl_atr_loose = 4.0;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]); // 0.05 * ATR = 0.10
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.80; len]); // Chaos nổ!

    let im = IndicatorManager::new();

    // 1. Vá lỗi Chaos: Open-Runner TREND_PB đang lãi (entry=100, 1R=5, peak=115=3R, close=114)
    //    Bình thường ATR normal = 115 - 5 = 110; gặp Chaos phải siết theo tight = 115 - 2 = 113.0!
    let raw_1 = make_bar_cache(len, 115.0, 112.0, 114.0);
    let dv_1 = DataView::new(raw_1);
    let mut actions_1 = SmallVec::new();
    let trade_1 = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 115.0, 2, 9, Some("TREND_PB"));
    let trades_1 = vec![trade_1];
    let mut tick_1 = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_1,
        indicator_manager: &im,
        trades: &trades_1,
        last_closed_trade: None,
        actions: &mut actions_1,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_1, &sensors, false);
    match actions_1.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 113.0).abs() < 1e-6, "Open-Runner gặp Chaos phải siết về 113.0, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(113.0), nhận {:?}", other),
    }

    // 2. Guard 1 [H-V2-02]: Đỉnh 115 tạo calculated_sl = 113.0 nhưng nến râu 1m đóng cửa ở 112.0 (< 113.0):
    //    KHÔNG cắt Market oan! PHẢI kẹp trần SL về current_close - min_sl_dist = 112.0 - 0.10 = 111.90!
    let raw_2 = make_bar_cache(len, 115.0, 111.0, 112.0);
    let dv_2 = DataView::new(raw_2);
    let mut actions_2 = SmallVec::new();
    let mut tick_2 = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_2,
        indicator_manager: &im,
        trades: &trades_1,
        last_closed_trade: None,
        actions: &mut actions_2,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_2, &sensors, false);
    assert!(
        !actions_2.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "Guard 1 [H-V2-02]: Tuyệt đối không đóng Market oan khi calculated_sl >= current_close!"
    );
    match actions_2.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 111.90).abs() < 1e-6, "Guard 1 phải kẹp SL về 111.90, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(111.90), nhận {:?}", other),
    }

    // 2b. Guard 1 + Monotonic Ratchet: Nếu SL cũ (112.0) đã cao hơn SL sau kẹp (111.90) -> giữ nguyên SL cũ (không lùi, không close)!
    let mut actions_2b = SmallVec::new();
    let trade_2b = make_trade(2, 1.0, 100.0, 95.0, 112.0, None, 115.0, 2, 9, Some("TREND_PB"));
    let trades_2b = vec![trade_2b];
    let mut tick_2b = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_2,
        indicator_manager: &im,
        trades: &trades_2b,
        last_closed_trade: None,
        actions: &mut actions_2b,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_2b, &sensors, false);
    assert!(actions_2b.is_empty(), "Guard 1 + Monotonic Ratchet: SL sau kẹp <= SL cũ phải giữ nguyên SL cũ!");

    // 3. Anti-Spam 0.05 * ATR (= 0.10): SL đã vượt Net BE (112.95) và SL mới là 113.00 (tiến 0.05 < 0.10) -> NÉN!
    let mut actions_3 = SmallVec::new();
    let trade_3 = make_trade(3, 1.0, 100.0, 95.0, 112.95, None, 115.0, 2, 9, Some("TREND_PB"));
    let trades_3 = vec![trade_3];
    let mut tick_3 = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_1,
        indicator_manager: &im,
        trades: &trades_3,
        last_closed_trade: None,
        actions: &mut actions_3,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_3, &sensors, false);
    assert!(actions_3.is_empty(), "Bước tiến 0.05 < 0.05 * ATR (0.10) sau khi đã BE phải bị nén chống spam API!");

    // 3b. Guard 4 [H-V2-04] Anti-Spam 2 vế: SL cũ = 99.0 (< Net BE 100.10), nến hồi làm close = 99.14 ->
    //     Guard 1 kẹp calculated_sl = 99.04 (< Net BE 100.10), improvement = 0.04 < 0.10.
    //     Vì calculated_sl CHƯA vượt Net BE, `is_first_be_move` PHẢI là false -> NÉN chống spam!
    let raw_g4 = make_bar_cache(len, 115.0, 99.0, 99.14);
    let dv_g4 = DataView::new(raw_g4);
    let mut actions_g4 = SmallVec::new();
    let trade_g4 = make_trade(5, 1.0, 100.0, 95.0, 99.0, None, 115.0, 2, 9, Some("TREND_PB"));
    let trades_g4 = vec![trade_g4];
    let mut tick_g4 = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_g4,
        indicator_manager: &im,
        trades: &trades_g4,
        last_closed_trade: None,
        actions: &mut actions_g4,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_g4, &sensors, false);
    assert!(
        actions_g4.is_empty(),
        "Guard 4 [H-V2-04]: calculated_sl (99.04) chưa chạm Net BE (100.10) và improvement 0.04 < 0.10 phải bị nén!"
    );

    // 4. Monotonic Ratchet Guard (Short đối xứng): SL cũ 90.0 tốt hơn SL tính mới 92.0 -> KHÔNG thụt lùi!
    let raw_short = make_bar_cache(len, 89.0, 85.0, 88.0);
    let dv_short = DataView::new(raw_short);
    let mut actions_short = SmallVec::new();
    let trade_short = make_trade(4, -1.0, 100.0, 105.0, 90.0, None, 85.0, 2, 9, Some("TREND_PB"));
    let trades_short = vec![trade_short];
    matrix.chaos_index = Arc::new(vec![0.10; len]); // normal mult = 2.5 -> 85 + 5 = 90.0, không cải thiện -> không gửi
    let mut tick_short = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_short,
        indicator_manager: &im,
        trades: &trades_short,
        last_closed_trade: None,
        actions: &mut actions_short,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_short, &sensors, false);
    assert!(actions_short.is_empty(), "Monotonic Ratchet phải cấm dời SL lùi hoặc bằng SL cũ!");
}

#[test]
fn test_leverage_invariance_across_spot_1x_futures_20x_and_forex_500x() {
    let len = 10;
    let raw_cache = make_bar_cache(len, 106.0, 103.0, 105.5); // +1.2R trên entry=100, 1R=5
    let dv = DataView::new(raw_cache);
    let im = IndicatorManager::new();
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![4.0; len]); // ATR trail = 106 - 10 = 96 < lock_price -> bị thống trị bởi lock_price
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    let trade = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 106.0, 2, 9, Some("TREND_PB"));
    let trades = vec![trade];

    let mut sl_results = Vec::new();
    for lev in [1.0, 20.0, 500.0] {
        let mut config = HeliosConfigV3::default();
        config.risk_management.risk_base.leverage = lev;
        config.risk_management.risk_base.taker_fee_rate = 0.0004;
        config.risk_management.risk_base.slippage_allowance_pct = 0.0002;
        config.risk_management.stop_management.be_trigger_r = 1.20;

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
            other => panic!("Lev {}x phải kéo SL về Net BE, nhận {:?}", lev, other),
        }
    }

    // Mức SL bảo vệ ở 1x, 20x, 500x PHẢI GIỐNG HỆT NHAU 100% (phi thứ nguyên theo 1R!)
    assert!((sl_results[0] - sl_results[1]).abs() < 1e-12);
    assert!((sl_results[1] - sl_results[2]).abs() < 1e-12);
    assert!((sl_results[0] - 100.10).abs() < 1e-9);
}

#[test]
fn test_guard1_and_guard4_short_symmetry_and_climax_reversal_range_be() {
    let len = 10;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.arbiter.chaos_veto_threshold = 0.70;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10
    config.risk_management.stop_management.be_trigger_r = 1.20;
    config.risk_management.stop_management.range_be_trigger_r = 0.70;
    config.risk_management.stop_management.tsl_atr_tight = 1.0;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]); // 0.05 * ATR = 0.10
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.20; len]);

    // 1. Short CLIMAX_REVERSAL tại +0.8R (entry=100, 1R=5, peak=96.0 -> atr_tight = 98.0),
    //    nến bật râu đóng cửa ở 98.5 (> 98.0): Guard 1 PHẢI kẹp SL về 98.5 + 0.10 = 98.60 (không ClosePosition)!
    let raw_s1 = make_bar_cache(len, 99.0, 96.0, 98.5);
    let dv_s1 = DataView::new(raw_s1);
    let mut actions_s1 = SmallVec::new();
    let trade_s1 = make_trade(1, -1.0, 100.0, 105.0, 105.0, None, 96.0, 2, 9, Some("REVERSAL"));
    let trades_s1 = vec![trade_s1];
    let mut tick_s1 = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_s1,
        indicator_manager: &im,
        trades: &trades_s1,
        last_closed_trade: None,
        actions: &mut actions_s1,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_s1, &sensors, false);
    assert!(!actions_s1.iter().any(|a| matches!(a, Action::ClosePosition { .. })));
    match actions_s1.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 98.60).abs() < 1e-6, "Short Guard 1 phải kẹp SL về 98.60, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(98.60), nhận {:?}", other),
    }

    // 2. Short Guard 4: old_sl = 101.0 (> Net BE 99.90), close = 100.86 -> clamped SL = 100.96 (> Net BE 99.90),
    //    improvement = 0.04 < 0.10 -> is_first_be_move PHẢI false -> NÉN!
    let raw_s2 = make_bar_cache(len, 101.0, 96.0, 100.86);
    let dv_s2 = DataView::new(raw_s2);
    let mut actions_s2 = SmallVec::new();
    let trade_s2 = make_trade(2, -1.0, 100.0, 105.0, 101.0, None, 96.0, 2, 9, Some("REVERSAL"));
    let trades_s2 = vec![trade_s2];
    let mut tick_s2 = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_s2,
        indicator_manager: &im,
        trades: &trades_s2,
        last_closed_trade: None,
        actions: &mut actions_s2,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_s2, &sensors, false);
    assert!(actions_s2.is_empty(), "Short Guard 4: SL sau kẹp chưa qua Net BE và tiến < 0.05*ATR phải bị nén!");
}

#[test]
fn test_5d2_open_runner_asymptotic_chandelier_survives_early_pullback_and_locks_parabolic_vdump() {
    let len = 10;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.arbiter.chaos_veto_threshold = 0.85;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10
    config.risk_management.stop_management.be_trigger_r = 1.20;
    config.risk_management.stop_management.mega_trend_r = 3.50;
    config.risk_management.stop_management.mega_trend_lock_ratio = 0.55;
    config.risk_management.stop_management.tsl_atr_normal = 2.50;
    config.risk_management.stop_management.tsl_atr_loose = 4.00;

    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]); // is_chaos = false

    // 1. Sống sót nhịp hồi sớm trong vùng [1.2R, 3.5R]:
    //    entry=100, 1R=5, peak=112.5 (+2.5R), close=111.0, ATR=4.0 => Chandelier ATR = 112.5 - 2.5*4.0 = 102.50.
    //    5D2 lock_price = 100.10 (Net BE) => không bóp nghẹt nhịp hồi, để Chandelier ATR (102.50) quyết định!
    let raw_early = make_bar_cache(len, 112.5, 108.0, 111.0);
    let dv_early = DataView::new(raw_early);
    let mut actions_early = SmallVec::new();
    let t_early = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 112.5, 2, 9, Some("TREND_PB"));
    let trades_early = vec![t_early];
    let mut sensors_early = HeliosSensors::default();
    sensors_early.atr_sl = Arc::new(vec![4.0; len]);
    let mut tick_early = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_early,
        indicator_manager: &im,
        trades: &trades_early,
        last_closed_trade: None,
        actions: &mut actions_early,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_early, &sensors_early, false);
    match actions_early.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 102.50).abs() < 1e-6, "Vùng 2.5R phải chạy 100% Pure Chandelier (102.50), nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(102.50), nhận {:?}", other),
    }

    // 2. Chống xả chữ V đỉnh Parabolic (14.0R, ATR nở 3x lên 12.0, is_chaos = false):
    //    entry=100, 1R=5, peak=170 (+70 = 14.0R), close=165.0
    //    Chandelier loose = 170 - 4.0*12.0 = 122.0 (quá lỏng!).
    //    5D2 Asymptotic lock = 100 + 70 * tanh(10.5 / 3.5) * 0.55 ≈ 138.31 >> 122.0 -> KHÓA SÁT 55% ĐỈNH!
    let raw_para = make_bar_cache(len, 170.0, 160.0, 165.0);
    let dv_para = DataView::new(raw_para);
    let mut actions_para = SmallVec::new();
    let t_para = make_trade(2, 1.0, 100.0, 95.0, 115.0, None, 170.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_para = vec![t_para];
    let mut sensors_para = HeliosSensors::default();
    sensors_para.atr_sl = Arc::new(vec![12.0; len]);
    let mut tick_para = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_para,
        indicator_manager: &im,
        trades: &trades_para,
        last_closed_trade: None,
        actions: &mut actions_para,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_para, &sensors_para, false);
    let expected_para_sl = 100.0 + 70.0 * 3.0_f64.tanh() * 0.55;
    match actions_para.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!(
                (*sl - expected_para_sl).abs() < 1e-6,
                "Parabolic 14R phải khóa tiệm cận {:.4} chống xả chữ V, nhận {:.4}",
                expected_para_sl,
                sl
            );
            assert!(*sl > 122.0, "5D2 phải bảo vệ chặt hơn Chandelier ATR nở 3x (122.0)!");
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp({:.4}), nhận {:?}", expected_para_sl, other),
    }
}

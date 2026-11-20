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
    let mega_r = 3.2; // 32.0 giá (span = 2.0R)
    let mega_ratio = 0.60;

    // 1. Dưới be_trigger_r (11.9 < 12.0) -> 0.0 (giữ nguyên Initial_SL)
    assert_eq!(RiskManager::calculate_profit_lock_dist(11.9, one_r, net_be, be_r, mega_r, mega_ratio), 0.0);

    // 2. Đúng điểm kích hoạt 1.2R (12.0) -> t = 0.0 -> khóa đúng Net BE = 2.0
    let at_be = RiskManager::calculate_profit_lock_dist(12.0, one_r, net_be, be_r, mega_r, mega_ratio);
    assert!((at_be - net_be).abs() < 1e-12);

    // 3. Điểm giữa 2.2R (22.0) -> t = 0.5 -> ratio = 0.30 -> 22.0 * 0.30 = 6.6
    let at_mid = RiskManager::calculate_profit_lock_dist(22.0, one_r, net_be, be_r, mega_r, mega_ratio);
    assert!((at_mid - 6.6).abs() < 1e-12);

    // 4. Đạt Siêu Sóng 3.2R (32.0) -> t = 1.0 -> ratio = 0.60 -> 32.0 * 0.60 = 19.2
    let at_mega = RiskManager::calculate_profit_lock_dist(32.0, one_r, net_be, be_r, mega_r, mega_ratio);
    assert!((at_mega - 19.2).abs() < 1e-12);

    // 5. Đơn điệu không giảm trên toàn miền
    let mut prev = 0.0;
    for k in 0..=100 {
        let peak = (k as f64) * 0.5;
        let curr = RiskManager::calculate_profit_lock_dist(peak, one_r, net_be, be_r, mega_r, mega_ratio);
        assert!(curr >= prev - 1e-12, "Vi phạm đơn điệu tại peak={}", peak);
        prev = curr;
    }

    // 6. Kiểm tra sàn kinh tế kép 2.0 * net_be khi 1R quá nhỏ (ví dụ one_r = 1.0, be_r = 1.2 -> 1.2 < 4.0)
    assert_eq!(RiskManager::calculate_profit_lock_dist(3.5, 1.0, 2.0, 1.2, 3.2, 0.60), 0.0);
    assert!(RiskManager::calculate_profit_lock_dist(4.1, 1.0, 2.0, 1.2, 3.2, 0.60) >= 2.0);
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
fn test_fixed_tp_option_b_smooth_lock_chaos_tighten_and_backup_close() {
    let len = 10;
    let mut config = HeliosConfigV3::default();
    config.arbiter.chaos_veto_threshold = 0.70;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10
    config.risk_management.stop_management.be_trigger_r = 1.0;
    config.risk_management.stop_management.mega_trend_r = 3.0;
    config.risk_management.stop_management.mega_trend_lock_ratio = 0.50;
    config.risk_management.stop_management.tsl_atr_tight = 1.0;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);

    // 1. Thị trường êm (chaos = 0.20): Fixed-TP Long entry=100, init_sl=95 (1R=5), TP=120, peak=110 (2.0R)
    //    lock_price = 100 + 10 * 0.5 * 0.50 = 102.50. Nếu chạy ATR tight (110 - 2 = 108) sẽ cắt non!
    //    Phương Án B PHẢI đặt SL đúng tại lock_price = 102.50 (KHÔNG chạy ATR!).
    let raw_calm = make_bar_cache(len, 110.0, 105.0, 109.0);
    let dv_calm = DataView::new(raw_calm);
    let im = IndicatorManager::new();
    let mut actions_calm = SmallVec::new();
    let trade_calm = make_trade(1, 1.0, 100.0, 95.0, 95.0, Some(120.0), 110.0, 2, 9, Some("RANGE_OSC"));
    let trades_calm = vec![trade_calm];
    let mut tick_calm = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_calm,
        indicator_manager: &im,
        trades: &trades_calm,
        last_closed_trade: None,
        actions: &mut actions_calm,
        position: Position::default(),
    };
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.20; len]);

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_calm, &sensors, false);
    match actions_calm.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 102.50).abs() < 1e-6, "Fixed-TP êm phải khóa mượt đúng 102.50, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(102.50), nhận {:?}", other),
    }

    // 2. Khi nổ bão Chaos (chaos = 0.85 >= 0.70) lúc đang lãi -> Fixed-TP tự siết theo tsl_atr_tight (110 - 2 = 108.0)
    let mut actions_chaos = SmallVec::new();
    let mut tick_chaos = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_calm,
        indicator_manager: &im,
        trades: &trades_calm,
        last_closed_trade: None,
        actions: &mut actions_chaos,
        position: Position::default(),
    };
    matrix.chaos_index = Arc::new(vec![0.85; len]);
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_chaos, &sensors, false);
    match actions_chaos.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 108.0).abs() < 1e-6, "Fixed-TP gặp Chaos phải siết về 108.0, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(108.0), nhận {:?}", other),
    }

    // 3. Cổng 1 Backup Close: Close = 120.5 >= TP (120.0) -> đóng vị thế chốt lời dự phòng!
    let raw_tp = make_bar_cache(len, 121.0, 118.0, 120.5);
    let dv_tp = DataView::new(raw_tp);
    let mut actions_tp = SmallVec::new();
    let mut tick_tp = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_tp,
        indicator_manager: &im,
        trades: &trades_calm,
        last_closed_trade: None,
        actions: &mut actions_tp,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_tp, &sensors, false);
    assert!(matches!(actions_tp.first(), Some(Action::ClosePosition { .. })));
}

#[test]
fn test_open_runner_chaos_fix_binance_2021_guard_and_anti_spam() {
    let len = 10;
    let mut config = HeliosConfigV3::default();
    config.arbiter.chaos_veto_threshold = 0.70;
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

    // 2. Chống lỗi Binance -2021: Đỉnh 115 tạo calculated_sl = 113.0 nhưng nến sập đóng cửa ở 112.0 (< 113.0)
    //    PHẢI đóng lệnh (ClosePosition) thay vì gửi UpdateTradeSlTp(113.0) trên giá 112.0!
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
    assert!(matches!(actions_2.first(), Some(Action::ClosePosition { .. })));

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

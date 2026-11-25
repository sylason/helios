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
fn test_fixed_tp_option_b_smooth_lock_chaos_tighten_and_backup_close() {
    let len = 10;
    let mut config = HeliosConfigV3::default();
    config.arbiter.chaos_veto_threshold = 0.70;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10
    config.risk_management.stop_management.be_trigger_r = 1.0;
    config.risk_management.stop_management.tp_be_ratio = 0.55;
    config.risk_management.stop_management.mega_trend_r = 3.0;
    config.risk_management.stop_management.mega_trend_lock_ratio = 0.50;
    config.risk_management.stop_management.tsl_atr_tight = 1.0;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);

    // 1. Thị trường êm (chaos = 0.20): Fixed-TP Long entry=100, init_sl=95 (1R=5), TP=120 (tp_dist=20),
    //    tp_be_ratio = 0.55 => activation_dist = 11.0; peak=115 (peak_dist=15 >= 11.0)
    //    5D1-TpRatchet: lock_dist = (15 - 11).max(0.10) = 4.0 => lock_price = 104.00.
    //    Nếu chạy ATR tight (115 - 2 = 113) sẽ cắt non! Nhánh A PHẢI đặt SL đúng tại 104.00.
    let raw_calm = make_bar_cache(len, 115.0, 108.0, 114.0);
    let dv_calm = DataView::new(raw_calm);
    let im = IndicatorManager::new();
    let mut actions_calm = SmallVec::new();
    let trade_calm = make_trade(1, 1.0, 100.0, 95.0, 95.0, Some(120.0), 115.0, 2, 9, Some("RANGE_OSC"));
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
            assert!((*sl - 104.00).abs() < 1e-6, "Fixed-TP êm (5D1-TpRatchet) phải khóa đúng 104.00, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(104.00), nhận {:?}", other),
    }

    // 2. Khi nổ bão Chaos (chaos = 0.85 >= 0.70) lúc đang lãi -> Fixed-TP tự siết theo tsl_atr_tight (115 - 2 = 113.0)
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
            assert!((*sl - 113.0).abs() < 1e-6, "Fixed-TP gặp Chaos phải siết về 113.0, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(113.0), nhận {:?}", other),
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

#[test]
fn test_5d1_fixed_tp_ratchet_protects_front_run_and_tight_tp_edge_case() {
    // 1. Kiểm chứng hàm thuần 5D1-TpRatchet: tp_dist = 20.0, net_be = 0.10, tp_be_ratio = 0.55 => activation = 11.0
    assert_eq!(RiskManager::calculate_fixed_tp_profit_lock_dist(10.9, 20.0, 0.10, 0.55), 0.0);
    let at_act = RiskManager::calculate_fixed_tp_profit_lock_dist(11.0, 20.0, 0.10, 0.55);
    assert!((at_act - 0.10).abs() < 1e-12);

    // 2. Front-run tại 90% đường tới TP (peak_dist = 18.0): khóa (18.0 - 11.0) = 7.0 lãi mà vẫn chừa đủ 11.0 khoảng thở!
    let at_front_run = RiskManager::calculate_fixed_tp_profit_lock_dist(18.0, 20.0, 0.10, 0.55);
    assert!((at_front_run - 7.0).abs() < 1e-12);

    // 3. Edge case TP hẹp: tp_dist = 1.0, net_be = 0.40, ratio = 0.55 => activation = max(0.55, 0.80) = 0.80
    assert_eq!(RiskManager::calculate_fixed_tp_profit_lock_dist(0.75, 1.0, 0.40, 0.55), 0.0);
    assert!((RiskManager::calculate_fixed_tp_profit_lock_dist(0.80, 1.0, 0.40, 0.55) - 0.40).abs() < 1e-12);
    assert!((RiskManager::calculate_fixed_tp_profit_lock_dist(0.95, 1.0, 0.40, 0.55) - 0.40).abs() < 1e-12);

    // 4. Đơn điệu + miễn nhiễm NaN / <=0
    assert_eq!(RiskManager::calculate_fixed_tp_profit_lock_dist(f64::NAN, 20.0, 0.10, 0.55), 0.0);
    assert_eq!(RiskManager::calculate_fixed_tp_profit_lock_dist(15.0, 0.0, 0.10, 0.55), 0.0);
    let mut prev = 0.0;
    for k in 0..=200 {
        let peak = (k as f64) * 0.1;
        let curr = RiskManager::calculate_fixed_tp_profit_lock_dist(peak, 20.0, 0.10, 0.55);
        assert!(curr >= prev - 1e-12, "5D1-TpRatchet phải đơn điệu không giảm tại peak={}", peak);
        prev = curr;
    }

    // 5. Vị thế adopted có tp_price ngược hướng (Long với tp = 90 < entry = 100):
    //    KHÔNG đóng oan ở Cổng 1 và tự fallback an toàn sang Nhánh B Open-Runner!
    let len = 10;
    let raw = make_bar_cache(len, 108.0, 104.0, 107.0);
    let dv = DataView::new(raw);
    let im = IndicatorManager::new();
    let mut actions = SmallVec::new();
    let trade_bad_tp = make_trade(1, 1.0, 100.0, 95.0, 95.0, Some(90.0), 108.0, 2, 9, Some("TREND_PB"));
    let trades = vec![trade_bad_tp];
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
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.be_trigger_r = 1.20;
    config.risk_management.stop_management.tsl_atr_normal = 2.0;
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);
    assert!(!actions.iter().any(|a| matches!(a, Action::ClosePosition { .. })));
    match actions.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            // Fallback Nhánh B: atr_sl = 108 - 2*2 = 104.0 > net_be (100.10)
            assert!((*sl - 104.0).abs() < 1e-6, "TP lỗi phải fallback sang Nhánh B (SL=104.0), nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(104.0) từ fallback Nhánh B, nhận {:?}", other),
    }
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

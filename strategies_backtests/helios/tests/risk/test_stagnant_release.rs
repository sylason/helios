// strategies_backtests/helios/tests/risk/test_stagnant_release.rs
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

fn make_cache(len: usize, high: f64, low: f64, close: f64) -> RawDataCache {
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
    peak: f64,
    entry_bar: usize,
    peak_bar: usize,
    tag: &str,
) -> Trade {
    let mut t = Trade::new(id, size, entry, entry_bar, None, Some(tag.to_string()));
    t.entry_time_ns = Some((entry_bar as i64) * 60_000_000_000);
    t.policy = Some(RiskPolicy::FixedPrice {
        sl_price: Some(init_sl),
        tp_price: None,
    });
    t.sl_price = Some(curr_sl);
    t.highest_favorable_price = peak;
    t.peak_bar = peak_bar;
    t.peak_timestamp = Some((peak_bar as i64) * 60_000);
    t
}

#[test]
#[ignore = "Exp-ZOff: Zombie CloseStagnant tạm tắt để cô lập G1+"]
fn test_stagnant_time_stop_counts_from_entry_and_spares_net_profit() {
    let len = 100;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 60.0;

    let sensors = HeliosSensors::default();
    let matrix = MarketMatrixV3::default();

    // 1. M5: Đồng hồ đếm từ `entry_time_ns` (bar 10), KHÔNG reset khi nhích đỉnh nhẹ dưới net_be ở bar 80!
    //    Tại bar 69 (held 59m < 60m) -> giữ; tại bar 70 (held 60m >= 60m) dù peak_bar = 68 -> ĐÓNG giải phóng vốn!
    let dv_loss = DataView::new(make_cache(len, 100.05, 98.5, 99.5));
    let trade_stagnant = make_trade(1, 1.0, 100.0, 95.0, 95.0, 100.05, 10, 68, "MOMENTUM_IGN");
    let trades_stagnant = vec![trade_stagnant];

    let mut act_59m = SmallVec::new();
    let mut tick_59m = TickContext {
        i: 69, // 69 - 10 = 59m < 60m
        equity: 1000.0,
        data_view: &dv_loss,
        indicator_manager: &im,
        trades: &trades_stagnant,
        last_closed_trade: None,
        actions: &mut act_59m,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_59m, &sensors, false);
    assert!(
        !act_59m.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "59 phút kể từ entry (< 60m) không được đóng Zombie!"
    );

    let mut act_60m = SmallVec::new();
    let mut tick_60m = TickContext {
        i: 70, // 70 - 10 = 60m >= 60m (dù peak_bar = 68 chỉ cách 2m!)
        equity: 1000.0,
        data_view: &dv_loss,
        indicator_manager: &im,
        trades: &trades_stagnant,
        last_closed_trade: None,
        actions: &mut act_60m,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_60m, &sensors, false);
    assert!(
        matches!(act_60m.first(), Some(Action::ClosePosition { .. })),
        "M5: Lệnh kẹt dưới Net BE đủ 60m kể từ entry_time_ns PHẢI đóng giải phóng vốn (không reset theo peak_bar)!"
    );

    // 2. Điều kiện kép M3+M5: Đủ 80m (> 60m) NHƯNG giá hiện tại đang lãi thực (close = 102.5 > Net BE 100.10):
    //    KHÔNG đóng Market, KHÔNG siết zombie_tighten; giao hoàn toàn cho G1+ Trailing SL!
    let dv_profit = DataView::new(make_cache(len, 104.0, 99.0, 102.5));
    let mut actions_profit = SmallVec::new();
    let trade_profit = make_trade(2, 1.0, 100.0, 95.0, 95.0, 104.0, 10, 25, "MOMENTUM_IGN");
    let trades_profit = vec![trade_profit];
    let mut tick_profit = TickContext {
        i: 90,
        equity: 1000.0,
        data_view: &dv_profit,
        indicator_manager: &im,
        trades: &trades_profit,
        last_closed_trade: None,
        actions: &mut actions_profit,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_profit, &sensors, false);
    assert!(
        !actions_profit.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "M5: Lệnh đang có lãi thực (> Net BE) tuyệt đối không được đóng Stagnant!"
    );

    // 3. Điều kiện kép M5: Giá hiện tại tụt về hòa/lỗ (close = 100.05 <= Net BE 100.10) NHƯNG SL hiện tại đã khóa lãi ròng (100.20 > 100.10):
    //    KHÔNG được đóng Market oan, giữ nguyên SL khóa lãi!
    let mut actions_sl_locked = SmallVec::new();
    let trade_sl_locked = make_trade(3, 1.0, 100.0, 95.0, 100.20, 104.0, 10, 25, "MOMENTUM_IGN");
    let trades_sl_locked = vec![trade_sl_locked];
    let mut tick_sl_locked = TickContext {
        i: 90,
        equity: 1000.0,
        data_view: &dv_loss,
        indicator_manager: &im,
        trades: &trades_sl_locked,
        last_closed_trade: None,
        actions: &mut actions_sl_locked,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_sl_locked, &sensors, false);
    assert!(
        !actions_sl_locked.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "M5: Khi SL đã khóa trong vùng lãi ròng (> Net BE), không được đóng Stagnant!"
    );
}

#[test]
fn test_stagnant_spares_profitable_runner_for_g1_plus() {
    let len = 100;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 60.0;
    config.risk_management.stop_management.arm_atr = 1.80;
    config.risk_management.stop_management.trail_ratio = 1.00 / 1.80;

    let sensors = HeliosSensors::default();
    let matrix = MarketMatrixV3::default();

    // Siêu sóng (entry=100, 1R=5, peak=120 => 4.0R >= arm_r 1.80R), đi ngang 80 phút quanh 119.0
    // Không đóng Stagnant và giao cho T2-B Trailing SL: 120.0 - 1.00 * 5.0 = 115.0
    let dv = DataView::new(make_cache(len, 119.5, 118.5, 119.0));
    let mut actions = SmallVec::new();
    let trade_mega = make_trade(3, 1.0, 100.0, 95.0, 107.0, 120.0, 10, 25, "MOMENTUM_IGN");
    let trades = vec![trade_mega];
    let mut tick = TickContext {
        i: 90,
        equity: 1000.0,
        data_view: &dv,
        indicator_manager: &im,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);

    assert!(!actions.iter().any(|a| matches!(a, Action::ClosePosition { .. })), "Siêu sóng đang lãi ròng phải được miễn Stagnant!");
    let expected_sl = 120.0 - 1.00 * 5.0;
    match actions.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - expected_sl).abs() < 1e-6, "Phải để T2-B kéo SL lên {:.4}, nhận {:.4}", expected_sl, sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp({:.4}) từ T2-B, nhận {:?}", expected_sl, other),
    }
}

#[test]
#[ignore = "Exp-ZOff: Zombie CloseStagnant tạm tắt để cô lập G1+"]
fn test_zombie_real_minutes_consistency_between_1m_and_15m_base_timeframes() {
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 60.0; // Đúng 60 phút thực kể từ lúc mở lệnh

    // 1. Nến gốc 1m (base_bar_ns = 60s): 59 nến từ entry = 59m (giữ), 60 nến = 60m (đóng Stagnant khi <= Net BE)
    let len_1m = 80;
    let dv_1m = DataView::new(make_cache(len_1m, 100.0, 98.5, 99.5));
    let sensors_1m = HeliosSensors::default();
    let matrix_1m = MarketMatrixV3::default();

    let t_1m = make_trade(1, 1.0, 100.0, 95.0, 95.0, 100.05, 5, 10, "MOMENTUM_IGN");
    let trades_1m = vec![t_1m];
    let mut act_1m_59 = SmallVec::new();
    let mut tick_1m_59 = TickContext {
        i: 64, // 64 - 5 = 59 nến 1m từ entry = 59 phút < 60m
        equity: 1000.0,
        data_view: &dv_1m,
        indicator_manager: &im,
        trades: &trades_1m,
        last_closed_trade: None,
        actions: &mut act_1m_59,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_1m, &mut tick_1m_59, &sensors_1m, false);
    assert!(!act_1m_59.iter().any(|a| matches!(a, Action::ClosePosition { .. })), "59 phút trên 1m chưa chạm 60m -> phải giữ!");

    let mut act_1m_60 = SmallVec::new();
    let mut tick_1m_60 = TickContext {
        i: 65, // 65 - 5 = 60 nến 1m từ entry = 60 phút >= 60m
        equity: 1000.0,
        data_view: &dv_1m,
        indicator_manager: &im,
        trades: &trades_1m,
        last_closed_trade: None,
        actions: &mut act_1m_60,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_1m, &mut tick_1m_60, &sensors_1m, false);
    assert!(matches!(act_1m_60.first(), Some(Action::ClosePosition { .. })), "60 phút trên 1m phải đóng Stagnant!");

    // 2. Nến gốc 15m (base_bar_ns = 900s): 3 nến từ entry = 45m (giữ), 4 nến = 60m (đóng Stagnant)
    let len_15m = 20;
    let raw_15m = RawDataCache {
        datetime: Arc::new((0..len_15m).map(|k| (k as i64) * 900_000_000_000).collect()),
        open: Arc::new(vec![99.5; len_15m]),
        high: Arc::new(vec![100.0; len_15m]),
        low: Arc::new(vec![98.5; len_15m]),
        close: Arc::new(vec![99.5; len_15m]),
        volume: Arc::new(vec![1000.0; len_15m]),
        custom_columns: HashMap::new(),
        base_bar_ns: 900_000_000_000,
    };
    let dv_15m = DataView::new(raw_15m);
    let sensors_15m = HeliosSensors::default();
    let matrix_15m = MarketMatrixV3::default();

    let mut t_15m = make_trade(2, 1.0, 100.0, 95.0, 95.0, 100.05, 2, 5, "MOMENTUM_IGN");
    t_15m.entry_time_ns = Some(2 * 900_000_000_000);
    t_15m.peak_timestamp = Some(5 * 900_000);
    let trades_15m = vec![t_15m];

    let mut act_15m_3 = SmallVec::new();
    let mut tick_15m_3 = TickContext {
        i: 5, // 5 - 2 = 3 nến 15m từ entry = 45 phút < 60m
        equity: 1000.0,
        data_view: &dv_15m,
        indicator_manager: &im,
        trades: &trades_15m,
        last_closed_trade: None,
        actions: &mut act_15m_3,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_15m, &mut tick_15m_3, &sensors_15m, false);
    assert!(!act_15m_3.iter().any(|a| matches!(a, Action::ClosePosition { .. })), "3 nến 15m = 45 phút < 60m -> phải giữ!");

    let mut act_15m_4 = SmallVec::new();
    let mut tick_15m_4 = TickContext {
        i: 6, // 6 - 2 = 4 nến 15m từ entry = 60 phút >= 60m
        equity: 1000.0,
        data_view: &dv_15m,
        indicator_manager: &im,
        trades: &trades_15m,
        last_closed_trade: None,
        actions: &mut act_15m_4,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_15m, &mut tick_15m_4, &sensors_15m, false);
    assert!(matches!(act_15m_4.first(), Some(Action::ClosePosition { .. })), "4 nến 15m = 60 phút phải đóng Stagnant nhất quán với 60 nến 1m!");
}

#[test]
#[ignore = "Exp-ZOff: Zombie CloseStagnant tạm tắt để cô lập G1+"]
fn test_5d3_weekend_gap_and_live_bridge_timestamp_bar_counting() {
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 30.0;

    // 1. Mô phỏng khoảng nghỉ cuối tuần 48 giờ trên Forex/Stocks:
    //    Bars 0..=50 cách nhau 1 phút; Bar 51 nhảy +48 giờ (+172_800 giây).
    let len = 60;
    let start_ns: i64 = 1_767_225_600_000_000_000;
    let mut dt_weekend = Vec::with_capacity(len);
    for k in 0..len {
        let extra_gap = if k >= 51 { 48 * 3600 * 1_000_000_000i64 } else { 0 };
        dt_weekend.push(start_ns + (k as i64) * 60_000_000_000 + extra_gap);
    }
    let raw_weekend = RawDataCache {
        datetime: Arc::new(dt_weekend.clone()),
        open: Arc::new(vec![99.5; len]),
        high: Arc::new(vec![100.0; len]),
        low: Arc::new(vec![99.0; len]),
        close: Arc::new(vec![99.5; len]),
        volume: Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
        base_bar_ns: 60_000_000_000,
    };
    let dv_weekend = DataView::new(raw_weekend);

    let sensors = HeliosSensors::default();
    let matrix = MarketMatrixV3::default();

    // Lệnh mở tại bar 50 (Thứ Sáu); hiện tại là bar 51 (Thứ Hai sau 48h nghỉ):
    // Số nến thực tế trôi qua từ entry_time_ns = 1 (< 30) -> KHÔNG ĐƯỢC đóng oan Stagnant!
    let mut t_weekend = make_trade(1, 1.0, 100.0, 95.0, 95.0, 100.0, 50, 50, "MOMENTUM_IGN");
    t_weekend.entry_time_ns = Some(dt_weekend[50]);
    t_weekend.peak_timestamp = Some(dt_weekend[50] / 1_000_000);
    let trades_weekend = vec![t_weekend];
    let mut actions_weekend = SmallVec::new();
    let mut tick_weekend = TickContext {
        i: 51,
        equity: 1000.0,
        data_view: &dv_weekend,
        indicator_manager: &im,
        trades: &trades_weekend,
        last_closed_trade: None,
        actions: &mut actions_weekend,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_weekend, &sensors, false);
    assert!(
        !actions_weekend.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "5D-3: Khoảng nghỉ cuối tuần 48h chỉ là 1 nến thực tế từ entry_time_ns (< 30), KHÔNG được đóng oan Stagnant!"
    );

    // 2. Mô phỏng HeliosBridge Live/Paper chỉ có `entry_time_ns` (entry_bar == 0 do rolling buffer / restart):
    //    Mở lệnh ở bar 45 (cách bar 50 đúng 5 nến < 30) -> KHÔNG đóng oan!
    let dv_live = DataView::new(make_cache(len, 100.0, 99.0, 99.5));
    let mut t_live_fresh = make_trade(2, 1.0, 100.0, 95.0, 95.0, 100.0, 0, 0, "MOMENTUM_IGN");
    t_live_fresh.entry_time_ns = Some(45 * 60_000_000_000);
    t_live_fresh.peak_timestamp = Some(45 * 60_000);
    let trades_live_fresh = vec![t_live_fresh];
    let mut actions_live_fresh = SmallVec::new();
    let mut tick_live_fresh = TickContext {
        i: 50,
        equity: 1000.0,
        data_view: &dv_live,
        indicator_manager: &im,
        trades: &trades_live_fresh,
        last_closed_trade: None,
        actions: &mut actions_live_fresh,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_live_fresh, &sensors, false);
    assert!(
        !actions_live_fresh.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "5D-3: HeliosBridge có entry_time_ns ở bar 45 (5 nến < 30) phải giữ lệnh kể cả khi entry_bar == 0!"
    );

    // 3. Ngược lại, HeliosBridge có entry_time_ns cũ ở bar 10 (cách bar 50 đúng 40 nến >= 30) khi đang lỗ (close=99.5 <= Net BE)
    //    -> PHẢI đóng Stagnant!
    let mut t_live_stale = make_trade(3, 1.0, 100.0, 95.0, 95.0, 100.05, 0, 49, "MOMENTUM_IGN");
    t_live_stale.entry_time_ns = Some(10 * 60_000_000_000);
    t_live_stale.peak_timestamp = Some(49 * 60_000);
    let trades_live_stale = vec![t_live_stale];
    let mut actions_live_stale = SmallVec::new();
    let mut tick_live_stale = TickContext {
        i: 50,
        equity: 1000.0,
        data_view: &dv_live,
        indicator_manager: &im,
        trades: &trades_live_stale,
        last_closed_trade: None,
        actions: &mut actions_live_stale,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_live_stale, &sensors, false);
    assert!(
        matches!(actions_live_stale.first(), Some(Action::ClosePosition { .. })),
        "5D-3 + M5: HeliosBridge có entry_time_ns ở bar 10 (40 nến >= 30) đang <= Net BE PHẢI đóng Stagnant!"
    );
}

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
fn test_zombie_z3_plus_resets_on_new_peak_and_closes_stagnant_normal_trade() {
    let len = 100;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 60.0;
    config.risk_management.stop_management.trend_be_trigger_r = 1.20;
    config.risk_management.stop_management.trend_lock_r = 3.50;
    config.risk_management.stop_management.max_profit_lock_ratio = 0.50;
    config.risk_management.stop_management.chaos_tighten_strength = 0.0;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    // 1. Lệnh giữ tổng 80 phút (> 60m) NHƯNG vừa tạo đỉnh mới ở nến 80 (effective_stagnant_bars = 10m < 60m)
    //    -> Zombie KHÔNG ĐƯỢC đóng lệnh!
    let dv_fresh = DataView::new(make_cache(len, 103.0, 99.0, 102.5));
    let mut actions_fresh = SmallVec::new();
    let trade_fresh = make_trade(1, 1.0, 100.0, 95.0, 95.0, 104.0, 10, 80, "TREND_PB");
    let trades_fresh = vec![trade_fresh];
    let mut tick_fresh = TickContext {
        i: 90,
        equity: 1000.0,
        data_view: &dv_fresh,
        indicator_manager: &im,
        trades: &trades_fresh,
        last_closed_trade: None,
        actions: &mut actions_fresh,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_fresh, &sensors, false);
    assert!(
        !actions_fresh.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "Zombie: Đỉnh vừa cập nhật cách 10 phút (< 60m) tuyệt đối không được cắt Zombie!"
    );

    // 2. Guard 5 [H-V2-03] — Lệnh Zombie đi ngang 65 phút NHƯNG đang có lãi thực (close=102.5 > Net BE 100.10, peak_r=0.8R < trend_be_trigger_r 1.2R):
    //    KHÔNG đóng Market oan! PHẢI bật zombie_tighten = true, siết về max_profit_lock_ratio (100 + 4.0 * 0.50 = 102.0)!
    let mut actions_zombie_profit = SmallVec::new();
    let trade_zombie = make_trade(2, 1.0, 100.0, 95.0, 95.0, 104.0, 10, 25, "TREND_PB");
    let trades_zombie = vec![trade_zombie];
    let mut tick_zombie_profit = TickContext {
        i: 90,
        equity: 1000.0,
        data_view: &dv_fresh,
        indicator_manager: &im,
        trades: &trades_zombie,
        last_closed_trade: None,
        actions: &mut actions_zombie_profit,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_zombie_profit, &sensors, false);
    assert!(
        !actions_zombie_profit.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "Guard 5 [H-V2-03]: Lệnh Zombie đang có lãi thực (> Net BE) tuyệt đối không được đóng Market oan!"
    );
    match actions_zombie_profit.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!(
                (*sl - 102.0).abs() < 1e-6,
                "Guard 5 [H-V2-03]: Lệnh Zombie đang lãi phải siết SL về max_profit_lock_ratio = 102.0, nhận {}",
                sl
            );
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(102.0) từ Guard 5, nhận {:?}", other),
    }

    // 3. Guard 5 [H-V2-03] — Lệnh Zombie đi ngang 65 phút và đang hòa/lỗ (close=99.5 <= Net BE 100.10):
    //    PHẢI giải phóng vốn (Action::ClosePosition)!
    let dv_loss = DataView::new(make_cache(len, 100.0, 98.5, 99.5));
    let mut actions_zombie_loss = SmallVec::new();
    let mut tick_zombie_loss = TickContext {
        i: 90,
        equity: 1000.0,
        data_view: &dv_loss,
        indicator_manager: &im,
        trades: &trades_zombie,
        last_closed_trade: None,
        actions: &mut actions_zombie_loss,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_zombie_loss, &sensors, false);
    assert!(
        matches!(actions_zombie_loss.first(), Some(Action::ClosePosition { .. })),
        "Guard 5 [H-V2-03]: Lệnh Zombie đứng im 65 phút đang hòa/lỗ (<= Net BE) PHẢI đóng giải phóng vốn!"
    );
}

#[test]
fn test_zombie_spares_profitable_runner_and_tightens_to_max_profit_lock_ratio() {
    let len = 100;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 60.0;
    config.risk_management.stop_management.trend_be_trigger_r = 1.00;
    config.risk_management.stop_management.trend_lock_r = 5.00;
    config.risk_management.stop_management.max_profit_lock_ratio = 0.60;
    config.risk_management.stop_management.chaos_tighten_strength = 0.0;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    // Siêu Sóng (entry=100, 1R=5, peak=120 => 4.0R), đi ngang 65 phút quanh 119.0
    // Bình thường base_lock_ratio = tanh(3/5)*0.60 ≈ 0.322 -> SL ≈ 106.44.
    // Khi quá 60 phút Zombie: PHẢI miễn tử (KHÔNG ClosePosition) và siết lên max_profit_lock_ratio = 60% -> 100 + 20 * 0.60 = 112.0!
    let dv = DataView::new(make_cache(len, 119.5, 118.5, 119.0));
    let mut actions = SmallVec::new();
    let trade_mega = make_trade(3, 1.0, 100.0, 95.0, 107.0, 120.0, 10, 25, "TREND_PB");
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

    assert!(!actions.iter().any(|a| matches!(a, Action::ClosePosition { .. })), "Siêu Sóng phải được miễn tử Zombie!");
    match actions.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 112.0).abs() < 1e-6, "Siêu Sóng đi ngang phải siết về max_profit_lock_ratio = 112.0, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(112.0), nhận {:?}", other),
    }
}

#[test]
fn test_zombie_real_minutes_consistency_between_1m_and_15m_base_timeframes() {
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 60.0; // Đúng 60 phút thực

    // 1. Nến gốc 1m (base_bar_ns = 60s): 59 nến = 59m (giữ), 60 nến = 60m (đóng Zombie khi đang lỗ)
    let len_1m = 80;
    let dv_1m = DataView::new(make_cache(len_1m, 100.0, 98.5, 99.5));
    let mut sensors_1m = HeliosSensors::default();
    sensors_1m.atr_sl = Arc::new(vec![2.0; len_1m]);
    let mut matrix_1m = MarketMatrixV3::default();
    matrix_1m.chaos_index = Arc::new(vec![0.10; len_1m]);

    let t_1m_59 = make_trade(1, 1.0, 100.0, 95.0, 95.0, 101.0, 5, 10, "MOMENTUM_IGN");
    let trades_1m_59 = vec![t_1m_59];
    let mut act_1m_59 = SmallVec::new();
    let mut tick_1m_59 = TickContext {
        i: 69, // 69 - 10 = 59 nến 1m = 59 phút < 60m
        equity: 1000.0,
        data_view: &dv_1m,
        indicator_manager: &im,
        trades: &trades_1m_59,
        last_closed_trade: None,
        actions: &mut act_1m_59,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_1m, &mut tick_1m_59, &sensors_1m, false);
    assert!(act_1m_59.is_empty(), "59 phút trên 1m chưa chạm 60m (và Momentum không còn Cổng 1 đọc chéo) -> phải giữ!");

    let mut act_1m_60 = SmallVec::new();
    let mut tick_1m_60 = TickContext {
        i: 70, // 70 - 10 = 60 nến 1m = 60 phút >= 60m
        equity: 1000.0,
        data_view: &dv_1m,
        indicator_manager: &im,
        trades: &trades_1m_59,
        last_closed_trade: None,
        actions: &mut act_1m_60,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_1m, &mut tick_1m_60, &sensors_1m, false);
    assert!(matches!(act_1m_60.first(), Some(Action::ClosePosition { .. })), "60 phút trên 1m phải đóng Zombie!");

    // 2. Nến gốc 15m (base_bar_ns = 900s): 3 nến = 45m (giữ), 4 nến = 60m (đóng Zombie)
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
    let mut sensors_15m = HeliosSensors::default();
    sensors_15m.atr_sl = Arc::new(vec![2.0; len_15m]);
    let mut matrix_15m = MarketMatrixV3::default();
    matrix_15m.chaos_index = Arc::new(vec![0.10; len_15m]);

    let mut t_15m = make_trade(2, 1.0, 100.0, 95.0, 95.0, 101.0, 2, 5, "MOMENTUM_IGN");
    t_15m.peak_timestamp = Some(5 * 900_000);
    let trades_15m = vec![t_15m];

    let mut act_15m_3 = SmallVec::new();
    let mut tick_15m_3 = TickContext {
        i: 8, // 8 - 5 = 3 nến 15m = 45 phút < 60m
        equity: 1000.0,
        data_view: &dv_15m,
        indicator_manager: &im,
        trades: &trades_15m,
        last_closed_trade: None,
        actions: &mut act_15m_3,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_15m, &mut tick_15m_3, &sensors_15m, false);
    assert!(act_15m_3.is_empty(), "3 nến 15m = 45 phút < 60m -> phải giữ!");

    let mut act_15m_4 = SmallVec::new();
    let mut tick_15m_4 = TickContext {
        i: 9, // 9 - 5 = 4 nến 15m = 60 phút >= 60m
        equity: 1000.0,
        data_view: &dv_15m,
        indicator_manager: &im,
        trades: &trades_15m,
        last_closed_trade: None,
        actions: &mut act_15m_4,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix_15m, &mut tick_15m_4, &sensors_15m, false);
    assert!(matches!(act_15m_4.first(), Some(Action::ClosePosition { .. })), "4 nến 15m = 60 phút phải đóng Zombie nhất quán với 60 nến 1m!");
}

#[test]
fn test_5d3_weekend_gap_and_live_bridge_timestamp_bar_counting() {
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_mins = 30.0;
    config.risk_management.stop_management.trend_be_trigger_r = 1.20;
    config.risk_management.stop_management.trend_lock_r = 3.50;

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
        open: Arc::new(vec![102.0; len]),
        high: Arc::new(vec![103.0; len]),
        low: Arc::new(vec![101.0; len]),
        close: Arc::new(vec![102.0; len]),
        volume: Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let dv_weekend = DataView::new(raw_weekend);

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    // Đỉnh được lập tại bar 50 (Thứ Sáu); hiện tại là bar 51 (Thứ Hai sau 48h nghỉ):
    // Số nến thực tế trôi qua = 1 (< 30) -> KHÔNG ĐƯỢC đóng oan Zombie!
    let mut t_weekend = make_trade(1, 1.0, 100.0, 95.0, 95.0, 104.0, 45, 50, "TREND_PB");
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
        "5D-3: Khoảng nghỉ cuối tuần 48h chỉ là 1 nến thực tế (effective_stagnant_bars == 1 < 30), KHÔNG được đóng oan Zombie!"
    );

    // 2. Mô phỏng HeliosBridge Live/Paper chỉ có `peak_timestamp` (peak_bar == 0 do rolling buffer / restart):
    //    Đỉnh thực tế ở bar 45 (cách bar 50 đúng 5 nến < 30) -> KHÔNG đóng oan!
    let dv_live = DataView::new(make_cache(len, 103.0, 101.0, 102.0));
    let mut t_live_fresh = make_trade(2, 1.0, 100.0, 95.0, 95.0, 104.0, 0, 0, "TREND_PB");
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
        "5D-3: HeliosBridge có peak_timestamp ở bar 45 (5 nến < 30) phải giữ lệnh kể cả khi peak_bar == 0!"
    );

    // 3. Ngược lại, HeliosBridge có peak_timestamp cũ ở bar 10 (cách bar 50 đúng 40 nến >= 30) khi đang lỗ (close=99.5 <= Net BE)
    //    -> PHẢI đóng Zombie!
    let dv_live_loss = DataView::new(make_cache(len, 100.0, 99.0, 99.5));
    let mut t_live_stale = make_trade(3, 1.0, 100.0, 95.0, 95.0, 104.0, 0, 49, "TREND_PB");
    t_live_stale.peak_timestamp = Some(10 * 60_000);
    let trades_live_stale = vec![t_live_stale];
    let mut actions_live_stale = SmallVec::new();
    let mut tick_live_stale = TickContext {
        i: 50,
        equity: 1000.0,
        data_view: &dv_live_loss,
        indicator_manager: &im,
        trades: &trades_live_stale,
        last_closed_trade: None,
        actions: &mut actions_live_stale,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_live_stale, &sensors, false);
    assert!(
        matches!(actions_live_stale.first(), Some(Action::ClosePosition { .. })),
        "5D-3 + Guard 5: HeliosBridge có peak_timestamp ở bar 10 (40 nến >= 30) đang lỗ PHẢI đóng Zombie!"
    );
}

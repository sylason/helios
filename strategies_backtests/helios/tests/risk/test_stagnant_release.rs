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
    config.risk_management.stop_management.max_stagnant_hold_bars = 60;
    config.risk_management.stop_management.be_trigger_r = 1.20;
    config.risk_management.stop_management.mega_trend_r = 3.50;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    // 1. Lệnh giữ tổng 80 nến (> 60) NHƯNG vừa tạo đỉnh mới ở nến 70 (effective_stagnant_bars = 10 < 60)
    //    -> Z3+ KHÔNG ĐƯỢC đóng lệnh!
    let dv_fresh = DataView::new(make_cache(len, 103.0, 99.0, 102.0));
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
        "Z3+: Đỉnh vừa cập nhật cách 10 nến (< 60) tuyệt đối không được cắt Zombie!"
    );

    // 2. Guard 5 [H-V2-03] — Lệnh Zombie đi ngang 65 nến NHƯNG đang có lãi thực (close=102.0 > Net BE 100.10, peak_r=0.8R < be_trigger_r 1.2R):
    //    KHÔNG đóng Market oan! PHẢI bật zombie_tighten = true, ép sàn locked_dist >= net_be_dist và siết SL thật sự
    //    theo tsl_atr_tight (104.0 - 1.5*2.0 = 101.0 > net_be 100.10)!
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
                (*sl - 101.0).abs() < 1e-6,
                "Guard 5 [H-V2-03]: Lệnh Zombie đang lãi phải vượt Cổng 3 và siết SL về 101.0, nhận {}",
                sl
            );
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(101.0) từ Guard 5, nhận {:?}", other),
    }

    // 3. Guard 5 [H-V2-03] — Lệnh Zombie đi ngang 65 nến và đang hòa/lỗ (close=99.5 <= Net BE 100.10):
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
        "Guard 5 [H-V2-03]: Lệnh Zombie đứng im 65 nến đang hòa/lỗ (<= Net BE) PHẢI đóng giải phóng vốn!"
    );
}

#[test]
fn test_zombie_z3_plus_spares_mega_trend_and_tightens_atr() {
    let len = 100;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_bars = 60;
    config.risk_management.stop_management.be_trigger_r = 1.00;
    config.risk_management.stop_management.mega_trend_r = 3.00;
    config.risk_management.stop_management.mega_trend_lock_ratio = 0.50;
    config.risk_management.stop_management.tsl_atr_tight = 1.00;
    config.risk_management.stop_management.tsl_atr_loose = 4.00;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    // Siêu Sóng (entry=100, 1R=5, peak=120 => 4.0R >= mega_trend_r 3.0R), đi ngang 65 nến quanh 119.0
    // Z3+ PHẢI miễn tử (KHÔNG ClosePosition) và siết đệm ATR về tsl_atr_tight (120 - 1.0*2.0 = 118.0)!
    let dv = DataView::new(make_cache(len, 119.5, 118.5, 119.0));
    let mut actions = SmallVec::new();
    let trade_mega = make_trade(3, 1.0, 100.0, 95.0, 110.0, 120.0, 10, 25, "TREND_PB");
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

    assert!(!actions.iter().any(|a| matches!(a, Action::ClosePosition { .. })), "Siêu Sóng phải được miễn tử Z3+!");
    match actions.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 118.0).abs() < 1e-6, "Siêu Sóng đi ngang phải siết về tsl_atr_tight = 118.0, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(118.0), nhận {:?}", other),
    }
}

#[test]
fn test_momentum_impulse_stagnation_uses_r_unit_not_roe() {
    let len = 30;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.leverage = 1.0; // Spot 1x vẫn hoạt động giống 20x/500x!
    config.tactical_sniper.momentum.stagnation_exit_bars = 4;
    config.tactical_sniper.momentum.stagnation_min_r = 0.25;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    // 1. Fakeout sau 4 nến: entry=100, 1R=10 (sl=90), close=101.0 (+0.10R < 0.25R) -> ĐÓNG NGAY!
    let dv_fail = DataView::new(make_cache(len, 102.0, 99.5, 101.0));
    let mut actions_fail = SmallVec::new();
    let t_fail = make_trade(1, 1.0, 100.0, 90.0, 90.0, 102.0, 10, 10, "MOMENTUM_IGN");
    let trades_fail = vec![t_fail];
    let mut tick_fail = TickContext {
        i: 14,
        equity: 1000.0,
        data_view: &dv_fail,
        indicator_manager: &im,
        trades: &trades_fail,
        last_closed_trade: None,
        actions: &mut actions_fail,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_fail, &sensors, false);
    assert!(matches!(actions_fail.first(), Some(Action::ClosePosition { .. })));

    // 2. Tiếp diễn >= 0.25R: close=103.0 (+0.30R >= 0.25R) -> GIỮ LỆNH!
    let dv_ok = DataView::new(make_cache(len, 103.0, 100.0, 103.0));
    let mut actions_ok = SmallVec::new();
    let t_ok = make_trade(2, 1.0, 100.0, 90.0, 90.0, 103.0, 10, 10, "MOMENTUM_IGN");
    let trades_ok = vec![t_ok];
    let mut tick_ok = TickContext {
        i: 14,
        equity: 1000.0,
        data_view: &dv_ok,
        indicator_manager: &im,
        trades: &trades_ok,
        last_closed_trade: None,
        actions: &mut actions_ok,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_ok, &sensors, false);
    assert!(!actions_ok.iter().any(|a| matches!(a, Action::ClosePosition { .. })));

    // 3. Scanner khác (TREND_PB) ở nến thứ 4 với +0.10R -> KHÔNG bị Momentum Stagnation cắt!
    let mut actions_pb = SmallVec::new();
    let t_pb = make_trade(3, 1.0, 100.0, 90.0, 90.0, 102.0, 10, 10, "TREND_PB");
    let trades_pb = vec![t_pb];
    let mut tick_pb = TickContext {
        i: 14,
        equity: 1000.0,
        data_view: &dv_fail,
        indicator_manager: &im,
        trades: &trades_pb,
        last_closed_trade: None,
        actions: &mut actions_pb,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_pb, &sensors, false);
    assert!(!actions_pb.iter().any(|a| matches!(a, Action::ClosePosition { .. })));
}

#[test]
fn test_5d3_weekend_gap_and_live_bridge_timestamp_bar_counting() {
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.max_stagnant_hold_bars = 30;
    config.risk_management.stop_management.be_trigger_r = 1.20;
    config.risk_management.stop_management.mega_trend_r = 3.50;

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

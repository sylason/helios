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

    // 2. Lệnh thường đi ngang 65 nến kể từ đỉnh gần nhất (effective_stagnant_bars = 65 >= 60, peak_r = 0.8R < mega_trend_r)
    //    -> Z3+ PHẢI giải phóng vốn (Action::ClosePosition)!
    let mut actions_zombie = SmallVec::new();
    let trade_zombie = make_trade(2, 1.0, 100.0, 95.0, 95.0, 104.0, 10, 25, "TREND_PB");
    let trades_zombie = vec![trade_zombie];
    let mut tick_zombie = TickContext {
        i: 90,
        equity: 1000.0,
        data_view: &dv_fresh,
        indicator_manager: &im,
        trades: &trades_zombie,
        last_closed_trade: None,
        actions: &mut actions_zombie,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_zombie, &sensors, false);
    assert!(
        matches!(actions_zombie.first(), Some(Action::ClosePosition { .. })),
        "Z3+: Lệnh thường đứng im 65 nến từ đỉnh (>= 60) PHẢI đóng để giải phóng vốn!"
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

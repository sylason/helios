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
fn test_calculate_profit_lock_dist_monotonic_and_be_floor() {
    let one_r = 10.0;
    let net_be = 2.0; // friction 2.0 giá
    let be_r = 1.2;   // 12.0 giá (> 2 * net_be = 4.0)
    let lock_r = 3.5; // thang tốc độ khóa lãi
    let max_ratio = 0.60;

    // 1. Dưới active_be_r (11.9 < 12.0) -> 0.0 (giữ nguyên Initial_SL)
    assert_eq!(
        RiskManager::calculate_profit_lock_dist(11.9, one_r, net_be, be_r, lock_r, max_ratio, 0.0, 0.0, false),
        0.0
    );

    // 2. Ngay tại mốc BE (12.0 = 1.2R): excess_r = 0.0 -> trả đúng net_be_dist
    let at_be = RiskManager::calculate_profit_lock_dist(12.0, one_r, net_be, be_r, lock_r, max_ratio, 0.0, 0.0, false);
    assert!((at_be - net_be).abs() < 1e-12);

    // 3. Ngay sau BE (xóa Hố Đen +$0.02!): tại 2.5R (25.0), excess_r = 1.3 -> tanh(1.3/3.5)*0.60*25.0 > net_be!
    let at_2_5r = RiskManager::calculate_profit_lock_dist(25.0, one_r, net_be, be_r, lock_r, max_ratio, 0.0, 0.0, false);
    let expected_2_5r = 25.0 * (1.3_f64 / 3.5).tanh() * max_ratio;
    assert!((at_2_5r - expected_2_5r).abs() < 1e-9);
    assert!(at_2_5r > net_be * 2.5, "Phải xóa sổ Hố Đen +$0.02 ngay sau mốc BE!");

    // 4. Parabolic 14.0R (140.0): excess_r = 12.8 -> tanh(12.8 / 3.5) ≈ 0.9987 -> khóa sát max_profit_lock_ratio!
    let at_14r = RiskManager::calculate_profit_lock_dist(140.0, one_r, net_be, be_r, lock_r, max_ratio, 0.0, 0.0, false);
    let expected_14r = 140.0 * (12.8_f64 / 3.5).tanh() * max_ratio;
    assert!((at_14r - expected_14r).abs() < 1e-9);
    assert!(at_14r / 140.0 > 0.99 * max_ratio);

    // 5. Co giãn mượt theo chaos_index * chaos_tighten_strength (kẹp trần <= 0.90)
    let c0 = RiskManager::calculate_profit_lock_dist(25.0, one_r, net_be, be_r, lock_r, max_ratio, 0.0, 0.50, false);
    let c4 = RiskManager::calculate_profit_lock_dist(25.0, one_r, net_be, be_r, lock_r, max_ratio, 0.4, 0.50, false);
    let c8 = RiskManager::calculate_profit_lock_dist(25.0, one_r, net_be, be_r, lock_r, max_ratio, 0.8, 0.50, false);
    assert!(c0 < c4 && c4 < c8, "chaos_index tăng phải siết khóa lãi mượt dần: c0={} < c4={} < c8={}", c0, c4, c8);
    let c_cap = RiskManager::calculate_profit_lock_dist(100.0, one_r, net_be, be_r, lock_r, 0.85, 1.0, 0.80, false);
    assert!(c_cap <= 90.0 + 1e-9, "effective_lock_ratio phải kẹp trần <= 0.90! Nhận {}", c_cap);

    // 6. Đơn điệu không giảm trên toàn miền
    let mut prev = 0.0;
    for k in 0..=300 {
        let peak = (k as f64) * 0.5;
        let curr = RiskManager::calculate_profit_lock_dist(peak, one_r, net_be, be_r, lock_r, max_ratio, 0.2, 0.4, false);
        assert!(curr >= prev - 1e-12, "Vi phạm đơn điệu tại peak={}", peak);
        prev = curr;
    }

    // 7. Kiểm tra sàn kinh tế kép 2.0 * net_be khi 1R quá nhỏ (ví dụ one_r = 1.0, be_r = 1.2 -> 1.2 < 4.0)
    assert_eq!(RiskManager::calculate_profit_lock_dist(3.5, 1.0, 2.0, 1.2, 3.5, 0.60, 0.0, 0.0, false), 0.0);
    assert!(RiskManager::calculate_profit_lock_dist(4.1, 1.0, 2.0, 1.2, 3.5, 0.60, 0.0, 0.0, false) >= 2.0);
}

#[test]
fn test_policy_t1_preserves_initial_sl_before_be_trigger() {
    let len = 10;
    let raw_cache = make_bar_cache(len, 109.0, 98.0, 108.0); // Lãi +0.9R < trend_be_trigger_r (1.2R)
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
    config.risk_management.stop_management.trend_be_trigger_r = 1.20;
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.10; len]);

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);
    assert!(actions.is_empty(), "Cách 1B: Chưa đạt trend_be_trigger_r (0.9R < 1.2R) phải giữ nguyên Hard SL!");
}

#[test]
fn test_dimensionless_trailing_no_black_hole_range_vs_trend_and_unlimited_upside() {
    let len = 10;
    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10
    config.risk_management.stop_management.trend_be_trigger_r = 1.20;
    config.risk_management.stop_management.reversion_be_trigger_r = 0.70;
    config.risk_management.stop_management.trend_lock_r = 3.50;
    config.risk_management.stop_management.reversion_lock_r = 1.00;
    config.risk_management.stop_management.max_profit_lock_ratio = 0.55;
    config.risk_management.stop_management.chaos_tighten_strength = 0.0; // Cô lập kiểm chứng thuần đường cong khóa lãi

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.0; len]);
    let im = IndicatorManager::new();

    // 1. Diệt Hố Đen +$0.02: RANGE_OSC tại +1.5R (entry=100, 1R=5, peak=107.5 = +1.5R, close=107.0):
    //    excess_r = 0.8 -> tanh(0.8/1.0)*0.55 ≈ 0.3652 -> locked_dist = 7.5 * 0.3652 ≈ 2.74 (> 0.5R = 2.50, không kẹt ở +$0.10!)
    let raw_1_5r = make_bar_cache(len, 107.5, 104.0, 107.0);
    let dv_1_5r = DataView::new(raw_1_5r);
    let mut actions_range = SmallVec::new();
    let trade_range = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 107.5, 2, 9, Some("RANGE_OSC"));
    let trades_range = vec![trade_range];
    let mut tick_range = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_1_5r,
        indicator_manager: &im,
        trades: &trades_range,
        last_closed_trade: None,
        actions: &mut actions_range,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_range, &sensors, false);
    let range_sl = match actions_range.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => *sl,
        other => panic!("Kỳ vọng UpdateTradeSlTp cho RANGE_OSC 1.5R, nhận {:?}", other),
    };
    assert!(
        range_sl - 100.0 > 0.5 * 5.0,
        "RANGE_OSC tại 1.5R phải khóa lãi thật > 0.5R (2.50), không kẹt ở Hố Đen Net BE (+0.10)! Thực tế SL={}",
        range_sl
    );

    // 2. TREND_PB tại cùng +1.5R (entry=100, 1R=5, peak=107.5):
    //    excess_r = 0.3 -> tanh(0.3/3.5)*0.55 ≈ 0.0470 -> locked_dist ≈ 0.35 (giữ khoảng thở rộng hơn RANGE_OSC rất nhiều!)
    let mut actions_trend = SmallVec::new();
    let trade_trend = make_trade(2, 1.0, 100.0, 95.0, 95.0, None, 107.5, 2, 9, Some("TREND_PB"));
    let trades_trend = vec![trade_trend];
    let mut tick_trend = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_1_5r,
        indicator_manager: &im,
        trades: &trades_trend,
        last_closed_trade: None,
        actions: &mut actions_trend,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_trend, &sensors, false);
    let trend_sl = match actions_trend.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => *sl,
        other => panic!("Kỳ vọng UpdateTradeSlTp cho TREND_PB 1.5R, nhận {:?}", other),
    };
    assert!(
        trend_sl > 100.10 && trend_sl < range_sl - 1.5,
        "TREND_PB tại 1.5R (SL={:.3}) phải giữ khoảng thở rộng hơn RANGE_OSC (SL={:.3})!",
        trend_sl, range_sl
    );

    // 3. TREND_PB tại siêu sóng +10.0R (entry=100, 1R=5, peak=150.0, close=148.0):
    //    Khóa tiệm cận ~54.3% đỉnh lãi (~127.15), tp_price vẫn là None (không giới hạn mức lời)!
    let raw_10r = make_bar_cache(len, 150.0, 145.0, 148.0);
    let dv_10r = DataView::new(raw_10r);
    let mut actions_10r = SmallVec::new();
    let trade_10r = make_trade(3, 1.0, 100.0, 95.0, 110.0, None, 150.0, 2, 9, Some("TREND_PB"));
    let trades_10r = vec![trade_10r];
    let mut tick_10r = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_10r,
        indicator_manager: &im,
        trades: &trades_10r,
        last_closed_trade: None,
        actions: &mut actions_10r,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_10r, &sensors, false);
    let expected_10r = 100.0 + 50.0 * (8.8_f64 / 3.5).tanh() * 0.55;
    match actions_10r.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), new_tp_price: None, .. }) => {
            assert!((*sl - expected_10r).abs() < 1e-6, "Siêu sóng 10R phải khóa {:.4}, nhận {:.4}", expected_10r, sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp({:.4}, tp=None), nhận {:?}", expected_10r, other),
    }
}

#[test]
fn test_chaos_smooth_tightening_guard1_clamp_guard4_anti_spam() {
    let len = 10;
    let mut config = HeliosConfigV3::default();
    config.macro_regime.chaos_veto_threshold = 0.95; // Ngưỡng Gatekeeper cực cao để chứng minh Trailing SL độc lập 100%!
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> min_sl_dist = 0.10
    config.risk_management.stop_management.trend_be_trigger_r = 1.0;
    config.risk_management.stop_management.trend_lock_r = 3.0;
    config.risk_management.stop_management.max_profit_lock_ratio = 0.50;
    config.risk_management.stop_management.chaos_tighten_strength = 0.60;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]); // 0.05 * ATR = 0.10
    let im = IndicatorManager::new();

    // 1. Co giãn mượt theo chaos_index (0.0 -> 0.4 -> 0.8), hoàn toàn không nhảy bậc tại chaos_veto_threshold (0.95):
    //    entry=100, 1R=5, peak=115 (+3R), close=114
    let raw_1 = make_bar_cache(len, 115.0, 112.0, 114.0);
    let dv_1 = DataView::new(raw_1);
    let trade_1 = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 115.0, 2, 9, Some("TREND_PB"));
    let trades_1 = vec![trade_1];

    let mut chaos_sls = Vec::new();
    for chaos_val in [0.0, 0.4, 0.8] {
        let mut matrix = MarketMatrixV3::default();
        matrix.chaos_index = Arc::new(vec![chaos_val; len]);
        let mut actions = SmallVec::new();
        let mut tick = TickContext {
            i: 9,
            equity: 1000.0,
            data_view: &dv_1,
            indicator_manager: &im,
            trades: &trades_1,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);
        match actions.first() {
            Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => chaos_sls.push(*sl),
            other => panic!("Chaos={} phải cập nhật SL, nhận {:?}", chaos_val, other),
        }
    }
    assert!(
        chaos_sls[0] < chaos_sls[1] && chaos_sls[1] < chaos_sls[2],
        "chaos_index tăng (0.0 -> 0.4 -> 0.8) phải siết SL mượt tăng dần: {:?}",
        chaos_sls
    );
    let sl_chaos_08 = chaos_sls[2];

    let mut matrix_chaos = MarketMatrixV3::default();
    matrix_chaos.chaos_index = Arc::new(vec![0.80; len]);

    // 2. Guard 1 [H-V2-02]: Đỉnh 115 tạo calculated_sl = sl_chaos_08 (~109.45) nhưng nến râu 1m đóng cửa ở 108.0 (< sl_chaos_08):
    //    KHÔNG cắt Market oan! PHẢI kẹp trần SL về current_close - min_sl_dist = 108.0 - 0.10 = 107.90!
    let raw_2 = make_bar_cache(len, 115.0, 107.0, 108.0);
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
    RiskManager::manage_trailing_stop(&config, &matrix_chaos, &mut tick_2, &sensors, false);
    assert!(
        !actions_2.iter().any(|a| matches!(a, Action::ClosePosition { .. })),
        "Guard 1 [H-V2-02]: Tuyệt đối không đóng Market oan khi calculated_sl >= current_close!"
    );
    match actions_2.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - 107.90).abs() < 1e-6, "Guard 1 phải kẹp SL về 107.90, nhận {}", sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp(107.90), nhận {:?}", other),
    }

    // 2b. Guard 1 + Monotonic Ratchet: Nếu SL cũ (108.5) đã cao hơn SL sau kẹp (107.90) -> giữ nguyên SL cũ!
    let mut actions_2b = SmallVec::new();
    let trade_2b = make_trade(2, 1.0, 100.0, 95.0, 108.5, None, 115.0, 2, 9, Some("TREND_PB"));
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
    RiskManager::manage_trailing_stop(&config, &matrix_chaos, &mut tick_2b, &sensors, false);
    assert!(actions_2b.is_empty(), "Guard 1 + Monotonic Ratchet: SL sau kẹp <= SL cũ phải giữ nguyên SL cũ!");

    // 3. Anti-Spam 0.05 * ATR (= 0.10): SL đã vượt Net BE (sl_chaos_08 - 0.05) và SL mới là sl_chaos_08 (tiến 0.05 < 0.10) -> NÉN!
    let mut actions_3 = SmallVec::new();
    let trade_3 = make_trade(3, 1.0, 100.0, 95.0, sl_chaos_08 - 0.05, None, 115.0, 2, 9, Some("TREND_PB"));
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
    RiskManager::manage_trailing_stop(&config, &matrix_chaos, &mut tick_3, &sensors, false);
    assert!(actions_3.is_empty(), "Bước tiến 0.05 < 0.05 * ATR (0.10) sau khi đã BE phải bị nén chống spam API!");

    // 3b. Guard 4 [H-V2-04] Anti-Spam 2 vế: SL cũ = 99.0 (< Net BE 100.10), nến hồi làm close = 99.14 ->
    //     Guard 1 kẹp calculated_sl = 99.04 (< Net BE 100.10), improvement = 0.04 < 0.10 -> NÉN!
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
    RiskManager::manage_trailing_stop(&config, &matrix_chaos, &mut tick_g4, &sensors, false);
    assert!(
        actions_g4.is_empty(),
        "Guard 4 [H-V2-04]: calculated_sl (99.04) chưa chạm Net BE (100.10) và improvement 0.04 < 0.10 phải bị nén!"
    );

    // 4. Monotonic Ratchet Guard (Short đối xứng): SL cũ 90.0 tốt hơn SL tính mới (> 90.0) -> KHÔNG thụt lùi!
    let raw_short = make_bar_cache(len, 89.0, 85.0, 88.0);
    let dv_short = DataView::new(raw_short);
    let mut actions_short = SmallVec::new();
    let trade_short = make_trade(4, -1.0, 100.0, 105.0, 90.0, None, 85.0, 2, 9, Some("TREND_PB"));
    let trades_short = vec![trade_short];
    let mut matrix_calm = MarketMatrixV3::default();
    matrix_calm.chaos_index = Arc::new(vec![0.10; len]);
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
    RiskManager::manage_trailing_stop(&config, &matrix_calm, &mut tick_short, &sensors, false);
    assert!(actions_short.is_empty(), "Monotonic Ratchet phải cấm dời SL lùi hoặc bằng SL cũ!");
}

#[test]
fn test_leverage_invariance_across_spot_1x_futures_20x_and_forex_500x() {
    let len = 10;
    let raw_cache = make_bar_cache(len, 106.0, 103.0, 105.5); // +1.2R trên entry=100, 1R=5
    let dv = DataView::new(raw_cache);
    let im = IndicatorManager::new();
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![4.0; len]);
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
        config.risk_management.stop_management.trend_be_trigger_r = 1.20;
        config.risk_management.stop_management.chaos_tighten_strength = 0.0;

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
fn test_guard1_and_guard4_short_symmetry_and_climax_reversal_reversion_be() {
    let len = 10;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10
    config.risk_management.stop_management.trend_be_trigger_r = 1.20;
    config.risk_management.stop_management.reversion_be_trigger_r = 0.70;
    config.risk_management.stop_management.reversion_lock_r = 0.80;
    config.risk_management.stop_management.max_profit_lock_ratio = 0.60;
    config.risk_management.stop_management.chaos_tighten_strength = 0.50;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![2.0; len]); // 0.05 * ATR = 0.10
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.40; len]);

    // 1. Short CLIMAX_REVERSAL tại +1.6R (entry=100, 1R=5, peak=92.0 -> locked_dist ≈ 4.35 -> raw SL ≈ 95.65),
    //    nến bật râu đóng cửa ở 98.5 (> 95.65): Guard 1 PHẢI kẹp SL về 98.5 + 0.10 = 98.60 (không ClosePosition)!
    let raw_s1 = make_bar_cache(len, 99.0, 92.0, 98.5);
    let dv_s1 = DataView::new(raw_s1);
    let mut actions_s1 = SmallVec::new();
    let trade_s1 = make_trade(1, -1.0, 100.0, 105.0, 105.0, None, 92.0, 2, 9, Some("REVERSAL"));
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
    let raw_s2 = make_bar_cache(len, 101.0, 92.0, 100.86);
    let dv_s2 = DataView::new(raw_s2);
    let mut actions_s2 = SmallVec::new();
    let trade_s2 = make_trade(2, -1.0, 100.0, 105.0, 101.0, None, 92.0, 2, 9, Some("REVERSAL"));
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

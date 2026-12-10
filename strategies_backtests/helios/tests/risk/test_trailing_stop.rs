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
fn test_g1_plus_target_sl_dist_smooth_curve_dead_zone_and_monotonicity() {
    let one_r = 5.0;
    let net_be = 1.0; // Vùng chết lỗ phí [0, 1.0)
    let start = 1.50;
    let floor = 0.50;
    let scale = 4.00;

    // 1. Khi peak chưa đủ kéo raw_dist > -1R (ví dụ peak_dist = 1.0 -> 0.2R, active_buf ≈ 1.451 -> raw_dist ≈ -6.25 <= -5.0)
    assert!(
        RiskManager::calculate_g1_plus_target_sl_dist(1.0, one_r, net_be, start, floor, scale).is_none()
    );

    // 2. M3: Xóa "khoảng chết -1R": tại peak = 3.0 (0.6R), active_buf ≈ 1.3607 -> raw_dist ≈ -3.8035 > -5.0!
    //    SL bắt đầu nhích mượt từ -1R lên sát entry, và active_buffer_r nằm gọn trong [floor, start].
    let (d_06r, buf_06r) =
        RiskManager::calculate_g1_plus_target_sl_dist(3.0, one_r, net_be, start, floor, scale)
            .expect("0.6R phải bắt đầu nhấc SL khỏi -1R");
    assert!(buf_06r >= floor && buf_06r <= start);
    assert!(d_06r > -one_r && d_06r < 0.0);

    // 3. M3: Vùng chết lỗ phí [0, net_be_dist): tại peak = 6.5 (1.3R), raw_dist ≈ +0.387 nằm trong [0, 1.0)
    //    -> PHẢI trả -1e-9 (neo ngay sát dưới entry, không đỗ trong vùng âm phí và không nhảy vọt lên +1.0)!
    let (d_dead, buf_dead) =
        RiskManager::calculate_g1_plus_target_sl_dist(6.5, one_r, net_be, start, floor, scale)
            .expect("Trong vùng [0, net_be) phải trả -1e-9");
    assert!(buf_dead >= floor && buf_dead <= start);
    assert!((d_dead - (-1e-9_f64)).abs() < 1e-12);

    // 4. Vượt vùng chết: tại peak = 8.0 (1.6R), raw_dist ≈ +1.648 >= 1.0 -> vượt qua Net BE vào vùng lãi ròng!
    let (d_profit, buf_profit) =
        RiskManager::calculate_g1_plus_target_sl_dist(8.0, one_r, net_be, start, floor, scale)
            .expect("Vượt net_be phải trả thẳng mức khóa lãi");
    assert!(d_profit >= net_be && buf_profit < buf_dead);

    // 5. Đơn điệu không giảm trên toàn miền (không bao giờ thụt lùi khi peak tăng)
    let mut prev = -one_r;
    for k in 1..=200 {
        let peak = (k as f64) * 0.5;
        if let Some((curr, buf)) =
            RiskManager::calculate_g1_plus_target_sl_dist(peak, one_r, net_be, start, floor, scale)
        {
            assert!(buf >= floor - 1e-12 && buf <= start + 1e-12);
            assert!(curr >= prev - 1e-12, "Vi phạm đơn điệu tại peak={}: curr={} < prev={}", peak, curr, prev);
            assert!(!(0.0..net_be).contains(&curr), "Vi phạm vùng chết [0, net_be) tại peak={}: curr={}", peak, curr);
            prev = curr;
        }
    }
}

#[test]
fn test_g1_plus_smooth_ratchet_empty_sensors_and_tp_clamp() {
    let len = 10;
    let im = IndicatorManager::new();
    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002; // friction = 0.1% -> net_be = 0.10, min_sl_dist = 0.10
    config.risk_management.stop_management.start_buffer_r = 1.50;
    config.risk_management.stop_management.buffer_floor_r = 0.50;
    config.risk_management.stop_management.scale_r = 4.00;

    // M3: Không phụ thuộc sensors.atr_sl hay matrix.chaos_index khi trade có initial_sl!
    let empty_sensors = HeliosSensors::default();
    let empty_matrix = MarketMatrixV3::default();

    // 1. M3: Smooth lift từ -1R (entry=100, init_sl=95 => 1R=5, peak=103 => +0.6R, close=102.5)
    //    Dù mới +0.6R, SL nâng mượt từ 95 lên ~96.196 (không Dead Gap -1R) dù sensors rỗng!
    let dv_lift = DataView::new(make_bar_cache(len, 103.0, 99.0, 102.5));
    let mut act_lift = SmallVec::new();
    let trade_lift = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 103.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades_lift = vec![trade_lift];
    let mut tick_lift = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_lift,
        indicator_manager: &im,
        trades: &trades_lift,
        last_closed_trade: None,
        actions: &mut act_lift,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &empty_matrix, &mut tick_lift, &empty_sensors, false);
    let expected_lift_buf = 0.50 + 1.00 * (-0.6_f64 / 4.0).exp();
    let expected_lift_sl = 103.0 - expected_lift_buf * 5.0;
    match act_lift.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), new_tp_price: None, .. }) => {
            assert!((*sl - expected_lift_sl).abs() < 1e-6, "0.6R phải nâng SL mượt lên {:.4}, nhận {:.4}", expected_lift_sl, sl);
        }
        other => panic!("Kỳ vọng UpdateTradeSlTp({:.4}) với sensors rỗng, nhận {:?}", expected_lift_sl, other),
    }

    // 2. M5: Pure Monotonic Ratchet (đã gỡ Guard 4 0.05*ATR) -> bước tiến nhỏ 0.01 (> 1e-12) vẫn cập nhật mượt!
    let dv_1_5r = DataView::new(make_bar_cache(len, 107.5, 104.0, 107.0));
    let expected_1_5r_buf = 0.50 + 1.00 * (-1.5_f64 / 4.0).exp();
    let expected_1_5r_sl = 107.5 - expected_1_5r_buf * 5.0;
    let mut act_micro_step = SmallVec::new();
    let trade_micro = make_trade(2, 1.0, 100.0, 95.0, expected_1_5r_sl - 0.01, None, 107.5, 2, 9, Some("MOMENTUM_IGN"));
    let trades_micro = vec![trade_micro];
    let mut tick_micro = TickContext {
        i: 9,
        equity: 1000.0,
        data_view: &dv_1_5r,
        indicator_manager: &im,
        trades: &trades_micro,
        last_closed_trade: None,
        actions: &mut act_micro_step,
        position: Position::default(),
    };
    RiskManager::manage_trailing_stop(&config, &empty_matrix, &mut tick_micro, &empty_sensors, false);
    match act_micro_step.first() {
        Some(Action::UpdateTradeSlTp { new_sl_price: Some(sl), .. }) => {
            assert!((*sl - expected_1_5r_sl).abs() < 1e-9, "M5: Bước tiến nhỏ 0.01 phải cập nhật SL mượt không bị nén Guard 4!");
        }
        other => panic!("M5: Kỳ vọng UpdateTradeSlTp cho bước tiến 0.01, nhận {:?}", other),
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
    config.risk_management.stop_management.start_buffer_r = 1.50;
    config.risk_management.stop_management.buffer_floor_r = 0.50;
    config.risk_management.stop_management.scale_r = 4.00;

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
    let raw_cache = make_bar_cache(len, 108.0, 103.0, 107.5); // +1.6R trên entry=100, 1R=5
    let dv = DataView::new(raw_cache);
    let im = IndicatorManager::new();
    let sensors = HeliosSensors::default();
    let matrix = MarketMatrixV3::default();

    let trade = make_trade(1, 1.0, 100.0, 95.0, 95.0, None, 108.0, 2, 9, Some("MOMENTUM_IGN"));
    let trades = vec![trade];

    let mut sl_results = Vec::new();
    for lev in [1.0, 20.0, 500.0] {
        let mut config = HeliosConfigV3::default();
        config.risk_management.risk_base.leverage = lev;
        config.risk_management.risk_base.taker_fee_rate = 0.0004;
        config.risk_management.risk_base.slippage_allowance_pct = 0.0002;
        config.risk_management.stop_management.start_buffer_r = 1.50;
        config.risk_management.stop_management.buffer_floor_r = 0.50;
        config.risk_management.stop_management.scale_r = 4.00;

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
            other => panic!("Lev {}x phải cập nhật G1+ SL, nhận {:?}", lev, other),
        }
    }

    // Mức SL bảo vệ ở 1x, 20x, 500x PHẢI GIỐNG HỆT NHAU 100% (phi thứ nguyên theo 1R!)
    assert!((sl_results[0] - sl_results[1]).abs() < 1e-12);
    assert!((sl_results[1] - sl_results[2]).abs() < 1e-12);
    assert!(sl_results[0] > 100.10);
}

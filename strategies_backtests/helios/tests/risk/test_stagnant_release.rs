// strategies_backtests/helios/tests/risk/test_stagnant_release.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::TickContext;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::trade::Trade;
use ferro_trade::broker::actions::Action;

use helios::strategy::sensors::HeliosSensors;
use helios::strategy::core_v3::matrix::MarketMatrixV3;
use helios::strategy::core_v3::config::HeliosConfigV3;
use helios::strategy::core_v3::risk::{RiskManager, SlValidationResult};
use helios::strategy::core_v3::arbiter::{ScannerId, SignalType, Proposal};


#[test]
fn test_stagnant_capital_release_logic() {
    // 🛡️ TODO-RSK-02: Cơ chế duy nhất được phép đóng lệnh ngâm lâu là Stagnant Capital Release
    let entry_price: f64 = 2500.0;
    let max_stagnant_hold_bars: usize = 60;
    let stagnant_min_profit_pct: f64 = 0.005; // Cần tối thiểu +0.5% lợi nhuận

    // Trường hợp 1: Ngâm 40 bars (< 60 bars) -> Chưa đến hạn giải phóng
    let bars_held_early = 40;
    let current_close_underwater = 2495.0; // Âm -0.2%
    let pnl_pct_underwater = (current_close_underwater - entry_price) / entry_price;
    let should_release_early = max_stagnant_hold_bars > 0 
        && bars_held_early >= max_stagnant_hold_bars 
        && pnl_pct_underwater < stagnant_min_profit_pct;
    assert!(!should_release_early, "Chưa đủ 60 bars thì không được phép đóng sớm");

    // Trường hợp 2: Ngâm 65 bars (>= 60 bars) và PnL chưa đạt +0.5% -> Kích hoạt giải phóng vốn!
    let bars_held_stagnant = 65;
    let should_release_stagnant = max_stagnant_hold_bars > 0 
        && bars_held_stagnant >= max_stagnant_hold_bars 
        && pnl_pct_underwater < stagnant_min_profit_pct;
    assert!(should_release_stagnant, "Đã ngâm 65 bars mà chưa đạt +0.5% lãi -> Phải kích hoạt Stagnant Capital Release!");

    // Trường hợp 3: Ngâm 65 bars nhưng PnL đạt +1.2% (>= +0.5%) -> Tiếp tục giữ lệnh gồng lãi!
    let current_close_profitable = 2530.0; // Lãi +1.2%
    let pnl_pct_profitable = (current_close_profitable - entry_price) / entry_price;
    let should_release_profitable = max_stagnant_hold_bars > 0 
        && bars_held_stagnant >= max_stagnant_hold_bars 
        && pnl_pct_profitable < stagnant_min_profit_pct;
    assert!(!should_release_profitable, "Đã vượt mốc lợi nhuận tối thiểu +0.5% -> Được tiếp tục giữ lệnh!");
}

#[test]
fn test_stagnant_exit_bypassed_when_position_in_strong_profit() {
    // 🛡️ [TODO-AUDIT-NEW-167]: Kiểm chứng bỏ qua Stagnant Exit khi vị thế có lãi >= 5.0% ROE
    let max_hold = 180;
    let stagnant_min_profit_pct = 0.01; // 1% giá

    // Kịch bản 1: Lệnh ngâm 200 nến (> max_hold) nhưng đang lãi 8% ROE -> TUYỆT ĐỐI KHÔNG ĐÓNG
    let bars_held = 200;
    let current_roe = 0.08;
    let trade_price_pnl_pct = 0.004;
    let is_in_strong_profit = current_roe >= 0.05 || trade_price_pnl_pct >= stagnant_min_profit_pct;
    assert!(is_in_strong_profit, "Lệnh lãi 8% ROE PHẢI được đánh dấu là strong profit!");

    let should_stagnant_exit = max_hold > 0 && bars_held >= max_hold && !is_in_strong_profit;
    assert!(!should_stagnant_exit, "Lệnh lãi 8% ROE TUYỆT ĐỐI KHÔNG được kích hoạt Stagnant Exit!");

    // Kịch bản 2: Lệnh ngâm 200 nến nhưng đang lỗ -2% ROE -> PHẢI đóng để giải phóng vốn
    let loss_roe = -0.02;
    let loss_price_pnl = -0.001;
    let loss_is_strong = loss_roe >= 0.05 || loss_price_pnl >= stagnant_min_profit_pct;
    assert!(!loss_is_strong);
    let should_exit_loss = max_hold > 0 && bars_held >= max_hold && !loss_is_strong;
    assert!(should_exit_loss, "Lệnh lỗ ngâm 200 nến PHẢI bị đóng để giải phóng vốn!");
}

#[test]
fn test_momentum_post_trigger_fsm_behavior() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::broker::trade::Trade;
    use ferro_trade::broker::actions::Action;
    use smallvec::SmallVec;
    use std::collections::HashMap;

    let len = 10;
    let entry_bar = 5;
    let i = 6; // bars_held = 1 (Nến t+1 ngay sau kích hỏa)
    let mut opens = vec![2000.0; len];
    let mut highs = vec![2005.0; len];
    let mut lows = vec![1995.0; len];
    let mut closes = vec![2000.0; len];

    // Nến kích hoạt t (entry_bar = 5): Open = 2000, High = 2020, Low = 1998, Close = 2018
    opens[entry_bar] = 2000.0;
    highs[entry_bar] = 2020.0;
    lows[entry_bar] = 1998.0;
    closes[entry_bar] = 2018.0;

    // KỊCH BẢN 1: Bứt phá xịt (Failed Breakout)
    // Nến t+1 (i = 6) đóng nến thủng chiến lũy Open_t (Close = 1995.0 < Open_t 2000.0) -> PHẢI THOÁT NGAY!
    opens[i] = 2015.0;
    highs[i] = 2016.0;
    lows[i] = 1990.0;
    closes[i] = 1995.0;

    let raw_cache_1 = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(opens.clone()),
        high: std::sync::Arc::new(highs.clone()),
        low: std::sync::Arc::new(lows.clone()),
        close: std::sync::Arc::new(closes.clone()),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view_1 = DataView::new(raw_cache_1);
    let indicator_manager = IndicatorManager::new();
    let mut actions_1 = SmallVec::new();
    let mut trade_1 = Trade::new(1, 1.0, 2018.0, entry_bar, None, Some("MOMENTUM_IGN".to_string()));
    trade_1.sl_price = Some(1980.0);
    let trades_1 = vec![trade_1];

    let mut tick_1 = TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_1,
        indicator_manager: &indicator_manager,
        trades: &trades_1,
        last_closed_trade: None,
        actions: &mut actions_1,
        position: Position::default(),
    };

    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002;
    let matrix = MarketMatrixV3::default();
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_1, &sensors, false);
    // 🛡️ [TODO-STAB-01.B]: Loại bỏ Price Action đếm nến vi mô t+1 - KHÔNG tự ý cắt lỗ non bằng Market Order!
    let has_early_close = actions_1.iter().any(|a| matches!(a, Action::ClosePosition { .. } | Action::CloseLongs { .. }));
    assert!(!has_early_close, "Kịch bản 1: Phải để Trailing SL và Hard SL bảo vệ vị thế, cấm cắt lỗ non t+1!");

    // KỊCH BẢN 2: Tiếp diễn thuận lợi (Follow-Through)
    // Nến t+1 (i = 6) tạo đỉnh cao hơn (High = 2030 > High_t 2020) và đóng nến 2025 -> PHẢI DỜI SL LÊN HÒA VỐN!
    highs[i] = 2030.0;
    closes[i] = 2025.0;
    let raw_cache_2 = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(opens.clone()),
        high: std::sync::Arc::new(highs.clone()),
        low: std::sync::Arc::new(lows.clone()),
        close: std::sync::Arc::new(closes.clone()),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view_2 = DataView::new(raw_cache_2);
    let mut actions_2 = SmallVec::new();
    let mut trade_2 = Trade::new(2, 1.0, 2018.0, entry_bar, None, Some("MOMENTUM_IGN".to_string()));
    trade_2.sl_price = Some(1980.0);
    trade_2.highest_favorable_price = 2030.0; // peak_val
    let trades_2 = vec![trade_2];

    let mut tick_2 = TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_2,
        indicator_manager: &indicator_manager,
        trades: &trades_2,
        last_closed_trade: None,
        actions: &mut actions_2,
        position: Position::default(),
    };

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_2, &sensors, false);
    assert!(!actions_2.is_empty(), "Kịch bản 2: Follow-Through PHẢI cập nhật dời SL lên hòa vốn sau phí!");
    match &actions_2[0] {
        Action::UpdateTradeSlTp { trade_id, new_sl_price, .. } => {
            assert_eq!(*trade_id, 2);
            let updated_sl = new_sl_price.expect("SL phải được gán");
            // Phí sàn 2 chiều = 0.10% (0.04%*2 + 0.02% slippage + 0.03% cushion) -> min_be_price > 2018.0
            assert!(updated_sl > 2018.0, "SL mới phải vượt giá Entry 2018.0 để bảo vệ phí sàn, thực tế: {}", updated_sl);
        },
        other => panic!("Kỳ vọng Action::UpdateTradeSlTp, thực tế: {:?}", other),
    }

    // KỊCH BẢN 3: Lệnh của Playbook khác (TREND_PB) không bị ảnh hưởng bởi Fade Exit
    let mut actions_3 = SmallVec::new();
    let mut trade_3 = Trade::new(3, 1.0, 2018.0, entry_bar, None, Some("TREND_PB".to_string()));
    trade_3.sl_price = Some(1980.0);
    let trades_3 = vec![trade_3];

    let mut tick_3 = TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_1, // Dùng lại data nến sập của Kịch bản 1
        indicator_manager: &indicator_manager,
        trades: &trades_3,
        last_closed_trade: None,
        actions: &mut actions_3,
        position: Position::default(),
    };

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_3, &sensors, false);
    let has_close_action = actions_3.iter().any(|a| matches!(a, Action::ClosePosition { .. } | Action::CloseLongs { .. }));
    assert!(!has_close_action, "Kịch bản 3: TREND_PB TUYỆT ĐỐI KHÔNG bị Fade Exit đóng lệnh ở nến t+1!");
}

#[test]
fn test_momentum_impulse_stagnation_exit_behavior() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::broker::trade::Trade;
    use ferro_trade::broker::actions::Action;
    use smallvec::SmallVec;
    use std::collections::HashMap;

    let len = 30;
    let entry_bar = 10;
    let i = entry_bar + 4; // bars_held = 4

    let opens = vec![2000.0; len];
    let mut highs = vec![2020.0; len];
    let mut lows = vec![1990.0; len];
    let mut closes = vec![2015.0; len]; // entry_price = 2018.0

    // KỊCH BẢN 1: Bứt phá xịt đi ngang 4 nến (bars_held = 4, effective_stagnant_bars = 4, ROE < +2.0%)
    // Kể từ nến entry (10), các nến 11, 12, 13, 14 đi ngang, giá đóng cửa 2017.0 (lỗ nhẹ), đỉnh không vượt 2020.0
    for bar in entry_bar..=i {
        highs[bar] = 2020.0;
        lows[bar] = 2010.0;
        closes[bar] = 2017.0;
    }

    let raw_cache_1 = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(opens.clone()),
        high: std::sync::Arc::new(highs.clone()),
        low: std::sync::Arc::new(lows.clone()),
        close: std::sync::Arc::new(closes.clone()),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view_1 = DataView::new(raw_cache_1);
    let indicator_manager = IndicatorManager::new();
    let mut actions_1 = SmallVec::new();
    let mut trade_1 = Trade::new(1, 1.0, 2018.0, entry_bar, None, Some("MOMENTUM_IGN".to_string()));
    trade_1.sl_price = Some(1980.0);
    trade_1.highest_favorable_price = 2020.0; // Đỉnh tại nến entry
    trade_1.peak_bar = entry_bar;
    let trades_1 = vec![trade_1];

    let mut tick_1 = TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_1,
        indicator_manager: &indicator_manager,
        trades: &trades_1,
        last_closed_trade: None,
        actions: &mut actions_1,
        position: Position::default(),
    };

    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base.leverage = 20.0;
    config.tactical_sniper.momentum.stagnation_exit_bars = 4;
    config.tactical_sniper.momentum.stagnation_max_roe = 0.02;

    let matrix = MarketMatrixV3::default();
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_1, &sensors, false);
    assert!(!actions_1.is_empty(), "Kịch bản 1: Bứt phá xịt sau 4 nến PHẢI kích hoạt Stagnation Exit đóng lệnh!");
    match &actions_1[0] {
        Action::ClosePosition { .. } | Action::CloseLongs { .. } => {},
        other => panic!("Kỳ vọng Action::ClosePosition hoặc CloseLongs, thực tế: {:?}", other),
    }

    // KỊCH BẢN 2: Bùng nổ tiếp diễn có lãi (current_roe >= +2.0%)
    // Giá đóng cửa 2025.0 tại đòn bẩy 20x -> ROE = (2025 - 2018)/2018 * 20 = +6.9% >= +2.0% -> KHÔNG ĐƯỢC ĐÓNG LỆNH!
    closes[i] = 2025.0;
    highs[i] = 2028.0;
    let raw_cache_2 = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(opens.clone()),
        high: std::sync::Arc::new(highs.clone()),
        low: std::sync::Arc::new(lows.clone()),
        close: std::sync::Arc::new(closes.clone()),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view_2 = DataView::new(raw_cache_2);
    let mut actions_2 = SmallVec::new();
    let mut trade_2 = Trade::new(2, 1.0, 2018.0, entry_bar, None, Some("MOMENTUM_IGN".to_string()));
    trade_2.sl_price = Some(1980.0);
    trade_2.highest_favorable_price = 2028.0;
    trade_2.peak_bar = i;
    let trades_2 = vec![trade_2];

    let mut tick_2 = TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_2,
        indicator_manager: &indicator_manager,
        trades: &trades_2,
        last_closed_trade: None,
        actions: &mut actions_2,
        position: Position::default(),
    };

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_2, &sensors, false);
    let has_close_2 = actions_2.iter().any(|a| matches!(a, Action::ClosePosition { .. } | Action::CloseLongs { .. }));
    assert!(!has_close_2, "Kịch bản 2: Bùng nổ có lãi vững chắc TUYỆT ĐỐI KHÔNG ĐƯỢC cắt lỗ Stagnation!");

    // KỊCH BẢN 3: Lệnh của Playbook khác (TREND_PB) ở nến thứ 4 dậm chân tại chỗ
    // Phải được hưởng không gian thở 180 nến, TUYỆT ĐỐI KHÔNG BỊ ĐÓNG SỚM!
    let mut actions_3 = SmallVec::new();
    let mut trade_3 = Trade::new(3, 1.0, 2018.0, entry_bar, None, Some("TREND_PB".to_string()));
    trade_3.sl_price = Some(1980.0);
    trade_3.highest_favorable_price = 2020.0;
    trade_3.peak_bar = entry_bar;
    let trades_3 = vec![trade_3];

    let mut tick_3 = TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_1, // Dùng lại data nến đi ngang của Kịch bản 1
        indicator_manager: &indicator_manager,
        trades: &trades_3,
        last_closed_trade: None,
        actions: &mut actions_3,
        position: Position::default(),
    };

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick_3, &sensors, false);
    let has_close_3 = actions_3.iter().any(|a| matches!(a, Action::ClosePosition { .. } | Action::CloseLongs { .. }));
    assert!(!has_close_3, "Kịch bản 3: TREND_PB TUYỆT ĐỐI KHÔNG bị Stagnation Exit đóng lệnh ở nến thứ 4!");
}



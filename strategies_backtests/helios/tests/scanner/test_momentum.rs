// strategies_backtests/helios/tests/scanner/test_momentum.rs
#![allow(unused_imports)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::TickContext;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::actions::Action;
use ferro_trade::broker::trade::Trade;

use helios::strategy::sensors::HeliosSensors;
use helios::matrix::MarketMatrixV3;
use helios::config::HeliosConfigV3;
use helios::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
use helios::scanners::momentum_ignition::MomentumIgnitionScanner;
use helios::risk::RiskManager;

use crate::common::{MockContext, setup_mock_tick};

// [DÁN TOÀN BỘ CÁC BÀI TEST MOMENTUM VÀO DƯỚI ĐÂY]
#[cfg(test)]
#[allow(unused_imports)]
mod tests {
    use super::*;


    #[test]
    fn test_momentum_shooting_star_rejected_by_clv() {
        let len = 50;
        let i = 49;

        let mut closes = vec![2018.0; len];
        closes[i] = 2022.0;

        // Nến Shooting Star rút chân đỉnh: Open=2021, High=2035, Low=2020, Close=2022
        // Range = 15.0. 2*Close - High - Low = 4044 - 2035 - 2020 = -11.0 -> RegCLV = -11/15 = -0.73
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2021.0; len]),
            high: std::sync::Arc::new(vec![2035.0; len]),
            low: std::sync::Arc::new(vec![2020.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.vol_z_threshold = 1.0;
        config.tactical_sniper.momentum.min_clv = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![30.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let matrix = MarketMatrixV3::default();

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Nến Shooting Star có CLV âm (-0.73) PHẢI bị từ chối bởi min_clv guard!");
    }

    #[test]
    fn test_momentum_inside_band_early_exit() {
        let len = 50;
        let i = 49;

        // Nến nằm hoàn toàn bên trong dải BB: Close = 2005.0 in [1980.0, 2020.0]
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2010.0; len]),
            low: std::sync::Arc::new(vec![1995.0; len]),
            close: std::sync::Arc::new(vec![2005.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);

        let matrix = MarketMatrixV3::default();

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Giá nằm trong dải BB PHẢI bị loại bỏ ngay tại Early Exit Guard!");
    }

    #[test]
    fn test_momentum_macro_counter_trend_veto() {
        let len = 50;
        let i = 49;

        // Nến bùng nổ phá vỡ đỉnh BB Upper nhưng Trend vĩ mô KAMA dốc xuống mạnh (kama_slope_adj = -0.25)
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2026.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(vec![2025.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.vol_z_threshold = 1.0;
        config.tactical_sniper.momentum.max_adverse_force = 0.02;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![10.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![35.0; len]); // Ngược trend mạnh

        let matrix = MarketMatrixV3::default();

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Bùng nổ Long khi macro trend dốc xuống quá ngưỡng adverse_slope (0.25 > 0.02) PHẢI bị VETO!");
    }

    #[test]
    fn test_momentum_valid_breakout_approved() {
        let len = 50;
        let i = 49;

        let mut closes = vec![2018.0; len];
        closes[i] = 2025.0; // Rising Edge: nến i bứt phá 2025 > 2020, nến i-1 tích lũy 2018 <= 2020

        // Nến bùng nổ chuẩn: Open=2015, High=2026, Low=2014, Close=2025 (CLV = 0.833, close > open)
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2026.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.vol_z_threshold = 1.0;
        config.tactical_sniper.momentum.min_activation_score = 0.20;
        config.tactical_sniper.momentum.struct_sl_buffer_atr = 0.50;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![30.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]); // Thuận trend

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]); // Đạt điều kiện Prior Squeeze

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "Nến bùng nổ hợp lệ PHẢI được duyệt Proposal Long!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert!(p.raw_score >= config.tactical_sniper.momentum.min_activation_score);
        assert!(p.suggested_sl.is_some());
        let sl = p.suggested_sl.unwrap();
        // Low 2014.0 - 0.5 * 10.0 = 2009.0
        assert!(sl < 2014.0, "SL {} phải dưới Low 2014.0", sl);
    }


    #[test]
    fn test_mtf_phase_coherence_blocks_counter_trend_micro_noise() {
        let len = 50;
        let i = 49;

        let mut closes = vec![2018.0; len];
        closes[i] = 2025.0; // Nến i bứt phá 2025 > 2020, nến i-1 tích lũy 2018 <= 2020 (Rising Edge)

        // Nến 1m bùng nổ vượt đỉnh BB Upper (Long candidate):
        // Open=2015, High=2026, Low=2014, Close=2025 > bb_upper 2020.0 (CLV = 0.833, close > open)
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2026.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.vol_z_threshold = 1.0;
        config.tactical_sniper.momentum.min_activation_score = 0.20;
        config.tactical_sniper.momentum.max_adverse_force = 0.02; // Ngưỡng dung sai vi sai 0.02 (0.4% ATR)

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]); // Đạt điều kiện Prior Squeeze

        // 1. Kịch bản Ca 1: Vĩ mô 15m/1h dốc âm mạnh (Downtrend thác lũ -0.10 < -0.02)
        // Dù nến 1m bùng nổ rất đẹp, MTF Phase Coherence Gate PHẢI VETO cấm bắt dao rơi!
        matrix.directional_force = std::sync::Arc::new(vec![-0.10; len]);
        let prop_veto = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_veto.is_none(), "Bùng nổ Long khi macro KAMA dốc âm mạnh (-0.10 < -0.02) PHẢI bị VETO!");

        // 2. Kịch bản Ca 2: Vĩ mô 15m/1h đi ngang phẳng trong vùng nén tích lũy (-0.01 nằm trong [-0.02, 0.02])
        // Chốt chặn cho phép nổ bứt phá chân sóng Altcoin, KHÔNG được bóp nghẹt!
        matrix.directional_force = std::sync::Arc::new(vec![-0.01; len]);
        let prop_flat = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_flat.is_some(), "Bùng nổ Long khi macro KAMA đi ngang tích lũy (-0.01 >= -0.02) PHẢI được DUYỆT!");

        // 3. Kịch bản Ca 3: Vĩ mô 15m/1h đồng thuận pha dốc lên (+0.15)
        // Thuận sóng vĩ mô -> DUYỆT!
        matrix.directional_force = std::sync::Arc::new(vec![0.15; len]);
        let prop_aligned = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_aligned.is_some(), "Bùng nổ Long khi macro KAMA đồng thuận pha dốc lên (+0.15) PHẢI được DUYỆT!");

        // 4. Kịch bản Ca 4: Nến 1m Short (close < bb_lower) nhưng vĩ mô dốc dương mạnh (+0.10 > 0.02)
        // Cản đầu xe tăng -> VETO!
        let mut closes_short = vec![1982.0; len];
        closes_short[i] = 1975.0; // Nến i bứt phá 1975 < 1980, nến i-1 tích lũy 1982 >= 1980 (Rising Edge Short)
        let raw_cache_short = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1985.0; len]),
            high: std::sync::Arc::new(vec![1986.0; len]),
            low: std::sync::Arc::new(vec![1974.0; len]),
            close: std::sync::Arc::new(closes_short), // < bb_lower 1980.0
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_short = DataView::new(raw_cache_short);
        let mut actions_short = SmallVec::new();
        let trades_short = Vec::new();
        let tick_short = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view_short,
            indicator_manager: &indicator_manager,
            trades: &trades_short,
            last_closed_trade: None,
            actions: &mut actions_short,
            position: Position::default(),
        };
        matrix.directional_force = std::sync::Arc::new(vec![0.10; len]);
        let prop_short_veto = MomentumIgnitionScanner.scan(&tick_short, &sensors, &matrix, &config);
        assert!(prop_short_veto.is_none(), "Bùng nổ Short khi macro KAMA dốc dương mạnh (+0.10 > 0.02) PHẢI bị VETO!");
    }

    // ========================================================================
    // 🚀 UNIT TESTS CHO CỤM 4 TASK MOMENTUM IGNITION (TODO-AUDIT-NEW-40, 43, 44, 45)
    // ========================================================================

    #[test]
    fn test_momentum_first_ignition_rising_edge() {
        let len = 50;
        let mut closes = vec![2018.0; len];
        closes[48] = 2018.0; // <= bb_upper 2020.0
        closes[49] = 2025.0; // > bb_upper 2020.0 -> Nến 1 giao cắt (First Ignition)

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2026.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.vol_z_threshold = 1.0;
        config.tactical_sniper.momentum.min_activation_score = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        // 1. Nến 49 là sườn xung giao cắt đầu tiên -> DUYỆT!
        let prop_first = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_first.is_some(), "Nến 1 giao cắt đầu tiên PHẢI được duyệt!");

        // 2. Kịch bản nến thứ 2 (Spam nến): nếu nến 48 trước đó đã ở ngoài dải (> 2020.0)
        let mut closes_spam = vec![2022.0; len]; // Cả nến 48 và 49 đều ở ngoài dải
        closes_spam[49] = 2026.0;
        let raw_cache_spam = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2021.0; len]),
            high: std::sync::Arc::new(vec![2027.0; len]),
            low: std::sync::Arc::new(vec![2020.0; len]),
            close: std::sync::Arc::new(closes_spam),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_spam = DataView::new(raw_cache_spam);
        let tick_spam = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view_spam,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let prop_spam = MomentumIgnitionScanner.scan(&tick_spam, &sensors, &matrix, &config);
        assert!(prop_spam.is_none(), "Nến thứ 2 trở đi không phải sườn xung đầu tiên PHẢI bị VETO cấm spam!");
    }

    #[test]
    fn test_momentum_prior_squeeze_veto() {
        let len = 50;
        let mut closes = vec![2018.0; len];
        closes[49] = 2025.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2026.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.squeeze_threshold = 0.50; // Ngưỡng nén yêu cầu 0.50

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        // 1. Khi prior_mom_squeeze = 0.20 < 0.50 (thị trường không nén: atr = 20/3 -> ratio = 2.0 -> sqz = 0.20) -> VETO!
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0 / 3.0; len]);
        let prop_no_sqz = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_no_sqz.is_none(), "Khi không có tiền đề nén (0.20 < 0.50), scanner PHẢI bị VETO!");

        // 2. Khi prior_mom_squeeze ≈ 0.692 >= 0.50 (lò xo nén chặt: atr = 20.0 -> ratio = 0.667) -> DUYỆT!
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        let prop_sqz = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_sqz.is_some(), "Khi có tiền đề nén chặt (0.692 >= 0.50), scanner PHẢI được duyệt!");
    }

    #[test]
    fn test_momentum_buying_climax_veto() {
        let len = 50;
        let mut closes = vec![2018.0; len];
        // Cự ly bứt phá = 2055 - 2020 = 35.0 > 2.5 * ATR (2.5 * 10 = 25.0) -> Climax kiệt sức!
        closes[49] = 2055.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2056.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.50; // Kẹp trần 2.5 ATR

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]); // ATR = 10.0 => trần 25.0
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop_climax = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_climax.is_none(), "Nến bứt phá vượt 3.5 ATR (> 2.5 ATR) là Buying Climax kiệt sức PHẢI bị VETO!");
    }

    #[test]
    fn test_momentum_bop_body_purity_scoring() {
        let len = 50;
        let mut closes = vec![2018.0; len];
        closes[49] = 2030.0; // Vượt bb_upper 2020.0

        // Nến 1: Marubozu đặc ruột tuyệt đối (Open=2015, High=2030, Low=2015, Close=2030 => BOP = 1.0)
        let raw_cache_pure = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2030.0; len]),
            low: std::sync::Arc::new(vec![2015.0; len]),
            close: std::sync::Arc::new(closes.clone()),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_pure = DataView::new(raw_cache_pure);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick_pure = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view_pure,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 5.00;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop_pure = MomentumIgnitionScanner.scan(&tick_pure, &sensors, &matrix, &config).unwrap();

        // Nến 2: Nến có râu trên dài (Open=2024, High=2034, Low=2015, Close=2030 => range=19, body=6 => BOP = 6/19 = 0.315)
        let raw_cache_wick = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2024.0; len]),
            high: std::sync::Arc::new(vec![2034.0; len]),
            low: std::sync::Arc::new(vec![2015.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_wick = DataView::new(raw_cache_wick);
        let tick_wick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view_wick,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let prop_wick = MomentumIgnitionScanner.scan(&tick_wick, &sensors, &matrix, &config).unwrap();

        assert!(
            prop_pure.raw_score > prop_wick.raw_score,
            "Nến thân đặc Marubozu (score: {:.3}) PHẢI có điểm cao hơn nến râu dài (score: {:.3})!",
            prop_pure.raw_score,
            prop_wick.raw_score
        );
    }


    
    // ============================================================================
    // UNIT TESTS CHO TODO-AUDIT-NEW-170 (MOM-MAX-BREAKOUT-EXTENSION-CAP)
    // ============================================================================

    #[test]
    fn test_momentum_ignition_vetoes_blown_out_liquidation_cascade() {
        let len = 50;
        let mut closes = vec![2018.0; len];
        // Giả lập nến bão thanh lý giật bay ngoài dải biên:
        // bb_upper = 2020.0, atr = 10.0.
        // Close = 2045.0 => dist = 25.0 => dist / atr = 2.50 ATR
        // Với max_breakout_extension_atr = 1.50 => 2.50 > 1.50 => PHẢI BỊ VETO!
        closes[49] = 2045.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2046.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.80; // Kẹp trần 2.80 ATR (mặc định 5C-3)
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]); // ATR = 10.0 => trần 15.0
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Nến bão thanh lý giật vọt xà 2.50 ATR (> max_breakout_extension_atr 1.50) PHẢI bị VETO tuyệt đối!");
    }

    #[test]
    fn test_momentum_ignition_accepts_healthy_early_breakout() {
        let len = 50;
        let mut closes = vec![2018.0; len];
        // Giả lập nến bứt phá sớm lành mạnh vừa nhô ra ngoài dải biên:
        // bb_upper = 2020.0, atr = 10.0.
        // Close = 2025.0 => dist = 5.0 => dist / atr = 0.50 ATR <= 1.50 => CHẤP THUẬN!
        closes[49] = 2025.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2026.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.80; // Kẹp trần 2.80 ATR (mặc định 5C-3)
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![20.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "Nến bứt phá sớm cự ly 0.50 ATR (<= 1.50) PHẢI được chấp thuận!");
    }

    #[test]
    fn test_momentum_ignition_detects_first_micro_breakout_before_15m_expansion() {
        let len = 50;
        let mut closes = vec![1998.0; len];
        // Giả lập nến vi mô 1m bứt phá dải vi mô bb_mom_upper (2000.0) tại 2005.0.
        // Trong khi đó, dải MTF 15m bb_upper ở tận 2020.0 (giá 2005.0 nằm sâu bên trong dải 15m).
        // Mô hình cũ so với dải 15m sẽ trả về None (bỏ lỡ chân sóng).
        // Mô hình mới so với dải vi mô bb_mom_upper sẽ PHÁT HIỆN THÀNH CÔNG Proposal!
        closes[49] = 2005.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1999.0; len]),
            high: std::sync::Arc::new(vec![2006.0; len]),
            low: std::sync::Arc::new(vec![1997.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.80;
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]); // Dải vĩ mô 15m ở xa
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]); // Dải vi mô bb_mom vừa bị bứt phá
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "Nến vi mô bứt phá bb_mom_upper (2005 > 2000) khi dải 15m vẫn ở 2020 PHẢI sinh Proposal chân sóng thành công!");
    }

    #[test]
    fn test_momentum_ignition_ignores_subthreshold_micro_noise() {
        let len = 50;
        let closes = vec![1995.0; len]; // Giá 1995 nằm dưới dải vi mô bb_mom_upper 2000

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1994.0; len]),
            high: std::sync::Arc::new(vec![1996.0; len]),
            low: std::sync::Arc::new(vec![1993.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.80;
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Nến vi mô dao động bên trong dải bb_mom_upper (1995 < 2000) PHẢI bị bỏ qua!");
    }



    #[test]
    fn test_momentum_ignition_allows_breakout_above_macro_resistance() {
        let len = 50;
        let mut closes = vec![1998.0; len];
        // Giá bứt phá vượt hẳn lên trên cản vĩ mô bb_upper = 2020.0
        closes[49] = 2022.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2015.0; len]),
            high: std::sync::Arc::new(vec![2023.0; len]),
            low: std::sync::Arc::new(vec![2014.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.indicators.atr_signal.timeframe = ferro_trade::data::Timeframe::T1m;
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.80; // Cho phép vọt xà tới 2.8 ATR
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        // Cản vĩ mô ở 2020.0, giá ở 2022.0 >= bb_upper -> Blue Sky / S-R Flip
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "Nến bứt phá vượt qua cản vĩ mô (Blue Sky / S-R Flip) PHẢI được chấp thuận!");
    }

    
    #[test]
    fn test_momentum_ignition_rejects_micro_burst_in_dead_band_narrow_candle() {
        let len = 50;
        let mut closes = vec![1998.0; len];
        closes[49] = 2002.0;

        let mut highs = vec![2002.0; len];
        highs[49] = 2002.5; // candle_range = 2002.5 - 2001.0 = 1.5 (< 0.60 * ATR 10.0 = 6.0)

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2001.2; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(vec![2001.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]); // RegCLV = 0.5 / 4.472 = 0.112 < min_clv 0.20
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]); // Volume cao
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Nến que tăm (range = 1.5, RegCLV = 0.112 < 0.20) trong Dead Band PHẢI BỊ VETO!");
    }

    #[test]
    fn test_momentum_ignition_rejects_sub_average_volume() {
        let len = 50;
        let mut closes = vec![1998.0; len];
        closes[49] = 2008.0;

        let mut highs = vec![2002.0; len];
        highs[49] = 2009.0; // candle_range = 2009.0 - 2001.0 = 8.0

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2002.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(vec![2001.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![25_000.0; len]); // Thanh khoản cạn kiệt: vol / vol_sma = 0.04 < min_activation_score 0.05
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![-0.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Nến bứt phá thanh khoản cạn kiệt (vol_pen = 0.04 < 0.05) PHẢI BỊ VETO!");
    }

    #[test]
    fn test_momentum_ignition_fires_on_genuine_range_expansion() {
        let len = 50;
        let mut closes = vec![1998.0; len];
        closes[49] = 2008.0;

        let mut highs = vec![2002.0; len];
        highs[49] = 2009.0; // candle_range = 2009.0 - 2001.0 = 8.0

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2002.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(vec![2001.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 49,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]); // Volume cao vượt trội
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "Nến bứt phá có range lành mạnh và volume Z > 0.0 PHẢI ĐƯỢC CHẤP THUẬN!");
    }

    #[test]
    fn test_momentum_allows_breakout_after_mild_pullback_di_force() {
        // 🚀 [TASK-FORENSIC-05]: Trước đây max_adverse_slope bị kẹp cứng 0.05 làm VETO oan các cú nổ sau nhịp hồi nhẹ.
        // Với mặc định max_adverse_force = 0.15 trên thang (DI+ - DI-)/100, DI+=20, DI-=30 (force = -0.10 >= -0.15) PHẢI ĐƯỢC DUYỆT!
        let len = 50;
        let i = len - 1;
        let mut opens = vec![1995.0; len];
        let mut highs = vec![1998.0; len];
        let mut lows = vec![1992.0; len];
        let mut closes = vec![1995.0; len];
        opens[i] = 1998.0;
        highs[i] = 2012.0;
        lows[i] = 1996.0;
        closes[i] = 2010.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &data_view, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions, position: Position::default(),
        };

        let config = HeliosConfigV3::default();
        assert!((config.tactical_sniper.momentum.max_adverse_force - 0.15).abs() < 1e-12);

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2050.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1950.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![20.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![30.0; len]); // Force = -0.10

        let mut matrix = MarketMatrixV3::default(); // Force rỗng -> test cả fallback directional_force_or
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "Momentum Long sau hồi nhẹ (DI force = -0.10 >= -0.15) PHẢI được duyệt!");
        assert_eq!(prop.unwrap().signal_type, SignalType::Long);
    }

    // ========================================================================
    // 🚀 CHẶNG 2A UNIT TESTS (PURE ORDERFLOW + SOFT PENALTY + FOREX + 1M RESCUE)
    // ========================================================================

    #[test]
    fn test_orderflow_imbalance_sensor_purity_and_nan_isolation() {
        use helios::sensors::{compute_orderflow_imbalance_point, HeliosSensors};

        // 1. Mua chủ động chiếm 75% (750 / 1000) -> Imbalance = +0.50
        let pos = compute_orderflow_imbalance_point(1000.0, Some(750.0));
        assert!((pos - 0.50).abs() < 1e-12);

        // 2. Bán chủ động 100% (TakerBuy = Some(0.0) / 1000) -> Imbalance = -1.0 (phân biệt rạch ròi với NaN)
        let all_sell = compute_orderflow_imbalance_point(1000.0, Some(0.0));
        assert!((all_sell - (-1.0)).abs() < 1e-12);

        // 3. Thiếu TakerBuyVolume (Forex) / NaN / Volume = 0 -> PHẢI trả về NaN (không trộn CLV)
        assert!(compute_orderflow_imbalance_point(1000.0, None).is_nan());
        assert!(compute_orderflow_imbalance_point(1000.0, Some(f64::NAN)).is_nan());
        assert!(compute_orderflow_imbalance_point(0.0, Some(0.0)).is_nan());

        // 4. Kiểm chứng fast-path O(1): khi init() đã chạy trên Forex (orderflow_initialized = true, vec rỗng),
        // orderflow_imbalance_or PHẢI trả về NaN dù RawDataCache bên dưới thế nào.
        let mut forex_sensors = HeliosSensors::default();
        forex_sensors.orderflow_initialized = true;
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; 2]),
            open: std::sync::Arc::new(vec![100.0; 2]),
            high: std::sync::Arc::new(vec![105.0; 2]),
            low: std::sync::Arc::new(vec![99.0; 2]),
            close: std::sync::Arc::new(vec![104.0; 2]),
            volume: std::sync::Arc::new(vec![500.0; 2]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv = DataView::new(raw_cache);
        let im = IndicatorManager::new();
        let mut acts = SmallVec::new();
        let trs = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i: 1, equity: 1000.0, data_view: &dv, indicator_manager: &im,
            trades: &trs, last_closed_trade: None, actions: &mut acts, position: Position::default(),
        };
        assert!(forex_sensors.orderflow_imbalance_or(1, &tick).is_nan());
    }

    #[test]
    fn test_momentum_orderflow_boost_vs_bull_trap_soft_penalty() {
        let len = 50;
        let i = 49;
        let mut closes = vec![1998.0; len];
        closes[i] = 2008.0;

        let build_tick = |tbv: f64| -> (DataView, IndicatorManager, Vec<Trade>) {
            let mut custom = HashMap::new();
            custom.insert("TakerBuyVolume".to_string(), std::sync::Arc::new(vec![tbv; len]));
            let raw_cache = RawDataCache {
                datetime: std::sync::Arc::new(vec![0i64; len]),
                open: std::sync::Arc::new(vec![2000.0; len]),
                high: std::sync::Arc::new(vec![2009.0; len]),
                low: std::sync::Arc::new(vec![1999.0; len]),
                close: std::sync::Arc::new(closes.clone()),
                volume: std::sync::Arc::new(vec![1000.0; len]),
                custom_columns: custom,
            base_bar_ns: 60_000_000_000,
            };
            (DataView::new(raw_cache), IndicatorManager::new(), Vec::new())
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 5.00;
        config.tactical_sniper.momentum.vol_z_threshold = 2.0;
        config.tactical_sniper.momentum.min_activation_score = 0.25;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]); // Cố tình kẹp sát bb_upper để kiểm chứng không bị bẫy R:R cũ chặn
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![25.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);

        // 1. Breakout thật (TakerBuy = 85% -> flow_dir = +0.70): điểm cao vượt trội
        let (dv_real, im1, tr1) = build_tick(850.0);
        let mut act1 = SmallVec::new();
        let tick_real = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_real, indicator_manager: &im1,
            trades: &tr1, last_closed_trade: None, actions: &mut act1, position: Position::default(),
        };
        let p_real = MomentumIgnitionScanner.scan(&tick_real, &sensors, &matrix, &config)
            .expect("Breakout thật với 85% TakerBuy và bb_macro sát đầu vẫn PHẢI kích hoạt!");

        // 2. Nhiễu nhẹ 1m (TakerBuy = 48% -> flow_dir = -0.04): Soft penalty ~0.92x, KHÔNG bị giết oan bởi vách 50%
        let (dv_noise, im2, tr2) = build_tick(480.0);
        let mut act2 = SmallVec::new();
        let tick_noise = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_noise, indicator_manager: &im2,
            trades: &tr2, last_closed_trade: None, actions: &mut act2, position: Position::default(),
        };
        let p_noise = MomentumIgnitionScanner.scan(&tick_noise, &sensors, &matrix, &config)
            .expect("Nhiễu nhẹ 48% TakerBuy không được chết ở vách 50%!");
        assert!(p_real.raw_score > p_noise.raw_score);

        // 3. Bull Trap xả ngầm (TakerBuy = 20% -> 80% Taker Sell, penalty = 0.4^2 = 0.16): bị đè bẹp dưới min_activation_score (0.25)
        let (dv_trap, im3, tr3) = build_tick(200.0);
        let mut act3 = SmallVec::new();
        let tick_trap = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_trap, indicator_manager: &im3,
            trades: &tr3, last_closed_trade: None, actions: &mut act3, position: Position::default(),
        };
        let p_trap = MomentumIgnitionScanner.scan(&tick_trap, &sensors, &matrix, &config);
        assert!(p_trap.is_none(), "Bull Trap với 80% phe Taker Sell PHẢI bị Soft Penalty hạ gục dưới ngưỡng 0.25!");
    }

    #[test]
    fn test_momentum_forex_nan_taker_fallback_works_seamlessly() {
        let len = 50;
        let i = 49;
        let mut closes = vec![1998.0; len];
        closes[i] = 2008.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2009.0; len]),
            low: std::sync::Arc::new(vec![1999.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(), // Forex không có cột TakerBuyVolume
            base_bar_ns: 60_000_000_000,
        };
        let dv = DataView::new(raw_cache);
        let im = IndicatorManager::new();
        let mut acts = SmallVec::new();
        let trs = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv, indicator_manager: &im,
            trades: &trs, last_closed_trade: None, actions: &mut acts, position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 5.00;

        let mut sensors = HeliosSensors::default();
        sensors.orderflow_initialized = true; // Đánh dấu đã init như vận hành Forex thực tế
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![25.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config)
            .expect("Trên Forex thiếu TakerBuyVolume (NaN), MomentumIgnition PHẢI hoạt động thuần OHLCV!");
        assert!(prop.raw_score.is_finite() && prop.raw_score > 0.60);
    }

    #[test]
    fn test_momentum_micro_vol_sma_rescues_lagging_mtf_vol_z_score() {
        let len = 50;
        let i = 49;
        let mut closes = vec![1998.0; len];
        closes[i] = 2008.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2009.0; len]),
            low: std::sync::Arc::new(vec![1999.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1500.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv = DataView::new(raw_cache);
        let im = IndicatorManager::new();
        let mut acts = SmallVec::new();
        let trs = Vec::new();
        let tick = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv, indicator_manager: &im,
            trades: &trs, last_closed_trade: None, actions: &mut acts, position: Position::default(),
        };

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![-0.2; len]); // Giả lập vol_z 5m chưa kịp đóng nến
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);    // Nhưng vol 1m thực tế (1500) đã vượt vol_sma (1000)!
        sensors.pdi = std::sync::Arc::new(vec![25.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);

        let prop_rescued = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_rescued.is_some(), "Volume 1m > vol_sma (vol_pen = 1.0) phải duyệt được Rising Edge ngay cả khi vol_z âm nhẹ!");

        // Khi thanh khoản cạn kiệt (vol / vol_sma = 1500 / 40000 = 0.0375 < min_activation_score 0.05) -> VETO thanh khoản cạn
        sensors.vol_sma = std::sync::Arc::new(vec![40_000.0; len]);
        let prop_dead = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_dead.is_none(), "Khi thanh khoản cạn kiệt (vol_pen < min_activation_score), PHẢI VETO!");

        // 🛡️ Chặng 4A Ticket #1 + Tiểu chặng 5C-3: prior_mom_squeeze = NaN (bb_mom_atr = NaN) PHẢI bị chặn
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![f64::NAN; len]);
        let prop_nan_sqz = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_nan_sqz.is_none(), "prior_mom_squeeze = NaN phải bị MomentumIgnitionScanner từ chối an toàn!");
    }

    // ========================================================================
    // 🚀 TIỂU CHẶNG 5C-3 REGRESSION TESTS (5C3-COHERENT+)
    // ========================================================================

    #[test]
    fn test_momentum_5c3_universal_forex_zero_vol_and_dummy_const_vol() {
        let len = 50;
        let i = 49;
        let mut closes = vec![1998.0; len];
        closes[i] = 2008.0;

        let build_tick = |vol: f64| -> (DataView, IndicatorManager, Vec<Trade>) {
            let raw_cache = RawDataCache {
                datetime: std::sync::Arc::new(vec![0i64; len]),
                open: std::sync::Arc::new(vec![2000.0; len]),
                high: std::sync::Arc::new(vec![2009.0; len]),
                low: std::sync::Arc::new(vec![1999.0; len]),
                close: std::sync::Arc::new(closes.clone()),
                volume: std::sync::Arc::new(vec![vol; len]),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            };
            (DataView::new(raw_cache), IndicatorManager::new(), Vec::new())
        };

        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();

        let base_sensors = || {
            let mut s = HeliosSensors::default();
            s.orderflow_initialized = true;
            s.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
            s.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
            s.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
            s.bb_mom_nbdev = 2.0;
            s.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        s.atr_signal = std::sync::Arc::new(vec![10.0; len]);
            s.pdi = std::sync::Arc::new(vec![25.0; len]);
            s.mdi = std::sync::Arc::new(vec![20.0; len]);
            s
        };

        // 1. Crypto trung tính (vol = 1000, vol_sma = 1000, vol_z = 0.0)
        let mut s_crypto = base_sensors();
        s_crypto.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        s_crypto.vol_z_score = std::sync::Arc::new(vec![0.0; len]);
        let (dv_c, im_c, tr_c) = build_tick(1000.0);
        let mut act_c = SmallVec::new();
        let tick_c = TickContext {
            i, equity: 1000.0, data_view: &dv_c, indicator_manager: &im_c,
            trades: &tr_c, last_closed_trade: None, actions: &mut act_c, position: Position::default(),
        };
        let p_crypto = MomentumIgnitionScanner
            .scan(&tick_c, &s_crypto, &matrix, &config)
            .expect("Crypto trung tính phải kích hoạt");

        // 2. Forex 0-vol (vol = 0, vol_sma = 0, vol_z = NaN)
        let mut s_forex = base_sensors();
        s_forex.vol_sma = std::sync::Arc::new(vec![0.0; len]);
        s_forex.vol_z_score = std::sync::Arc::new(vec![f64::NAN; len]);
        let (dv_f, im_f, tr_f) = build_tick(0.0);
        let mut act_f = SmallVec::new();
        let tick_f = TickContext {
            i, equity: 1000.0, data_view: &dv_f, indicator_manager: &im_f,
            trades: &tr_f, last_closed_trade: None, actions: &mut act_f, position: Position::default(),
        };
        let p_forex = MomentumIgnitionScanner
            .scan(&tick_f, &s_forex, &matrix, &config)
            .expect("Forex 0-vol phải chạy đủ 100% lực!");

        // 3. Broker dummy hằng số (vol = 1.0, vol_sma = 1.0, vol_z = NaN vì std = 0)
        let mut s_dummy = base_sensors();
        s_dummy.vol_sma = std::sync::Arc::new(vec![1.0; len]);
        s_dummy.vol_z_score = std::sync::Arc::new(vec![f64::NAN; len]);
        let (dv_d, im_d, tr_d) = build_tick(1.0);
        let mut act_d = SmallVec::new();
        let tick_d = TickContext {
            i, equity: 1000.0, data_view: &dv_d, indicator_manager: &im_d,
            trades: &tr_d, last_closed_trade: None, actions: &mut act_d, position: Position::default(),
        };
        let p_dummy = MomentumIgnitionScanner
            .scan(&tick_d, &s_dummy, &matrix, &config)
            .expect("Broker dummy vol == 1.0 phải chạy đủ 100% lực!");

        assert!(
            (p_forex.raw_score - p_crypto.raw_score).abs() < 1e-12,
            "Forex 0-vol ({}) phải ngang bằng 100% Crypto trung tính ({})!",
            p_forex.raw_score,
            p_crypto.raw_score
        );
        assert!(
            (p_dummy.raw_score - p_crypto.raw_score).abs() < 1e-12,
            "Dummy const vol ({}) phải ngang bằng 100% Crypto trung tính ({})!",
            p_dummy.raw_score,
            p_crypto.raw_score
        );
    }

    #[test]
    fn test_momentum_5c3_rising_edge_blocks_double_fire_and_mtf_band_contraction() {
        let len = 50;
        let i = 49;
        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();

        // 1. Long: dải MTF co xuống từ prev_bb_mom_u = 2010 -> bb_mom_u = 2000;
        //    prev_close = 2005 <= prev_bb_mom_u (2010) NHƯNG prev_close > bb_mom_u (2000) -> .min() chặn bắn đúp!
        let mut closes_l = vec![2005.0; len];
        closes_l[i] = 2008.0;
        let raw_l = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2001.0; len]),
            high: std::sync::Arc::new(vec![2009.0; len]),
            low: std::sync::Arc::new(vec![2000.0; len]),
            close: std::sync::Arc::new(closes_l),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_l = DataView::new(raw_l);
        let im_l = IndicatorManager::new();
        let mut act_l = SmallVec::new();
        let tr_l = Vec::new();
        let tick_l = TickContext {
            i, equity: 1000.0, data_view: &dv_l, indicator_manager: &im_l,
            trades: &tr_l, last_closed_trade: None, actions: &mut act_l, position: Position::default(),
        };

        let mut bb_u_l = vec![2010.0; len];
        bb_u_l[i] = 2000.0;
        let mut s_l = HeliosSensors::default();
        s_l.bb_mom_upper = std::sync::Arc::new(bb_u_l);
        s_l.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        s_l.bb_mom_atr = std::sync::Arc::new(vec![10.0; len]);
        s_l.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        s_l.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        s_l.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        s_l.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        s_l.pdi = std::sync::Arc::new(vec![25.0; len]);
        s_l.mdi = std::sync::Arc::new(vec![20.0; len]);
        assert!(
            MomentumIgnitionScanner.scan(&tick_l, &s_l, &matrix, &config).is_none(),
            "Long Rising Edge với .min() PHẢI chặn khi band MTF co xuống qua prev_close!"
        );

        // 2. Short: dải MTF co lên từ prev_bb_mom_l = 1980 -> bb_mom_l = 1990;
        //    prev_close = 1985 >= prev_bb_mom_l (1980) NHƯNG prev_close < bb_mom_l (1990) -> .max() chặn bắn đúp!
        let mut closes_s = vec![1985.0; len];
        closes_s[i] = 1982.0;
        let raw_s = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1989.0; len]),
            high: std::sync::Arc::new(vec![1990.0; len]),
            low: std::sync::Arc::new(vec![1981.0; len]),
            close: std::sync::Arc::new(closes_s),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_s = DataView::new(raw_s);
        let im_s = IndicatorManager::new();
        let mut act_s = SmallVec::new();
        let tr_s = Vec::new();
        let tick_s = TickContext {
            i, equity: 1000.0, data_view: &dv_s, indicator_manager: &im_s,
            trades: &tr_s, last_closed_trade: None, actions: &mut act_s, position: Position::default(),
        };

        let mut bb_l_s = vec![1980.0; len];
        bb_l_s[i] = 1990.0;
        let mut s_s = HeliosSensors::default();
        s_s.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        s_s.bb_mom_lower = std::sync::Arc::new(bb_l_s);
        s_s.bb_mom_atr = std::sync::Arc::new(vec![10.0; len]);
        s_s.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        s_s.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        s_s.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        s_s.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        s_s.pdi = std::sync::Arc::new(vec![20.0; len]);
        s_s.mdi = std::sync::Arc::new(vec![25.0; len]);
        assert!(
            MomentumIgnitionScanner.scan(&tick_s, &s_s, &matrix, &config).is_none(),
            "Short Rising Edge với .max() PHẢI chặn khi band MTF co lên qua prev_close!"
        );
    }

    #[test]
    fn test_momentum_5c3_reg_clv_blocks_tiny_noise_and_true_range_blocks_blowoff_and_gap() {
        let len = 50;
        let i = 49;
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_signal.timeframe = ferro_trade::data::Timeframe::T1m; // base_equiv_atr == atr_sl = 10.0
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.80;   // trần true_range = 28.0
        config.tactical_sniper.momentum.min_clv = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![25.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);
        let matrix = MarketMatrixV3::default();

        // 1. Nến siêu nhỏ (range = 1.0, CLV thô = +1.0) -> RegCLV = 1.0 / 10.0 = 0.10 < 0.20 -> VETO!
        let mut closes_tiny = vec![1999.5; len];
        closes_tiny[i] = 2001.0;
        let raw_tiny = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2001.0; len]),
            low: std::sync::Arc::new(vec![2000.0; len]),
            close: std::sync::Arc::new(closes_tiny),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_tiny = DataView::new(raw_tiny);
        let im = IndicatorManager::new();
        let mut acts = SmallVec::new();
        let trs = Vec::new();
        let tick_tiny = TickContext {
            i, equity: 1000.0, data_view: &dv_tiny, indicator_manager: &im,
            trades: &trs, last_closed_trade: None, actions: &mut acts, position: Position::default(),
        };
        assert!(
            MomentumIgnitionScanner.scan(&tick_tiny, &sensors, &matrix, &config).is_none(),
            "RegCLV PHẢI loại bỏ nến nhiễu siêu nhỏ dù CLV thô = +1.0!"
        );

        // 2. Gap qua đêm Chứng khoán/Forex: thân nến nhỏ (O=2025, H=2030, L=2024, C=2029 -> range=6)
        //    NHƯNG prev_close = 1995 -> true_range = |2030 - 1995| = 35.0 > 28.0 -> VETO!
        let mut closes_gap = vec![1995.0; len];
        closes_gap[i] = 2029.0;
        let raw_gap = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2025.0; len]),
            high: std::sync::Arc::new(vec![2030.0; len]),
            low: std::sync::Arc::new(vec![2024.0; len]),
            close: std::sync::Arc::new(closes_gap),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_gap = DataView::new(raw_gap);
        let tick_gap = TickContext {
            i, equity: 1000.0, data_view: &dv_gap, indicator_manager: &im,
            trades: &trs, last_closed_trade: None, actions: &mut acts, position: Position::default(),
        };
        assert!(
            MomentumIgnitionScanner.scan(&tick_gap, &sensors, &matrix, &config).is_none(),
            "True Range guard PHẢI chặn Gap qua đêm Chứng khoán/Forex (TR = 35 > 28)!"
        );

        // 3. Bất biến atr.timeframe: đổi atr.timeframe = T5m với atr_sl = 10 * sqrt(5) -> cùng base_equiv_atr = 10.0,
        //    nến lành mạnh TR = 12.0 <= 28.0 -> DUYỆT giống hệt T1m!
        let mut closes_ok = vec![1998.0; len];
        closes_ok[i] = 2009.0;
        let raw_ok = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1999.0; len]),
            high: std::sync::Arc::new(vec![2010.0; len]),
            low: std::sync::Arc::new(vec![1998.0; len]),
            close: std::sync::Arc::new(closes_ok),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_ok = DataView::new(raw_ok);
        let tick_ok = TickContext {
            i, equity: 1000.0, data_view: &dv_ok, indicator_manager: &im,
            trades: &trs, last_closed_trade: None, actions: &mut acts, position: Position::default(),
        };
        let p_1m = MomentumIgnitionScanner
            .scan(&tick_ok, &sensors, &matrix, &config)
            .expect("T1m lành mạnh phải duyệt");

        config.indicators.atr_signal.timeframe = ferro_trade::data::Timeframe::T5m;
        sensors.atr_sl = std::sync::Arc::new(vec![10.0 * 5.0_f64.sqrt(); len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0 * 5.0_f64.sqrt(); len]);
        let p_5m = MomentumIgnitionScanner
            .scan(&tick_ok, &sensors, &matrix, &config)
            .expect("T5m quy đổi cùng base_equiv_atr phải duyệt giống hệt T1m!");
        assert!((p_1m.raw_score - p_5m.raw_score).abs() < 1e-12);
    }

    #[test]
    fn test_momentum_5c3_nan_config_and_sleeping_crypto_zero_vol_rejected() {
        let len = 50;
        let i = 49;
        let mut closes = vec![1998.0; len];
        closes[i] = 2008.0;

        let build_tick = |vol: f64| -> (DataView, IndicatorManager, Vec<Trade>) {
            let raw_cache = RawDataCache {
                datetime: std::sync::Arc::new(vec![0i64; len]),
                open: std::sync::Arc::new(vec![2000.0; len]),
                high: std::sync::Arc::new(vec![2009.0; len]),
                low: std::sync::Arc::new(vec![1999.0; len]),
                close: std::sync::Arc::new(closes.clone()),
                volume: std::sync::Arc::new(vec![vol; len]),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            };
            (DataView::new(raw_cache), IndicatorManager::new(), Vec::new())
        };

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_mom_atr = std::sync::Arc::new(vec![5.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![25.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);
        let matrix = MarketMatrixV3::default();

        // 1. Chống NaN.clamp() bypass trên config
        let (dv_ok, im_ok, tr_ok) = build_tick(1000.0);
        let mut act_ok = SmallVec::new();
        let tick_ok = TickContext {
            i, equity: 1000.0, data_view: &dv_ok, indicator_manager: &im_ok,
            trades: &tr_ok, last_closed_trade: None, actions: &mut act_ok, position: Position::default(),
        };
        let mut cfg_nan = HeliosConfigV3::default();
        cfg_nan.tactical_sniper.momentum.squeeze_threshold = f64::NAN;
        assert!(
            MomentumIgnitionScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan).is_none(),
            "Config squeeze_threshold = NaN PHẢI bị chặn, cấm NaN.clamp() bypass!"
        );
        let mut cfg_nan2 = HeliosConfigV3::default();
        cfg_nan2.tactical_sniper.momentum.max_breakout_extension_atr = f64::NAN;
        assert!(
            MomentumIgnitionScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan2).is_none(),
            "Config max_breakout_extension_atr = NaN PHẢI bị chặn!"
        );

        // 2. Chặn Crypto ngủ đông 20p (vol_sma = 0.0, current_vol = 0.0 NHƯNG raw_vol_z hữu hạn -> has_volume = true!)
        sensors.vol_sma = std::sync::Arc::new(vec![0.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![-0.5; len]);
        let (dv_sleep, im_sleep, tr_sleep) = build_tick(0.0);
        let mut act_sleep = SmallVec::new();
        let tick_sleep = TickContext {
            i, equity: 1000.0, data_view: &dv_sleep, indicator_manager: &im_sleep,
            trades: &tr_sleep, last_closed_trade: None, actions: &mut act_sleep, position: Position::default(),
        };
        let cfg_ok = HeliosConfigV3::default();
        assert!(
            MomentumIgnitionScanner.scan(&tick_sleep, &sensors, &matrix, &cfg_ok).is_none(),
            "Crypto ngủ đông 20p (vol=0, vol_sma=0 nhưng raw_vol_z hữu hạn) PHẢI bị nhận diện has_volume=true và VETO!"
        );
    }
}

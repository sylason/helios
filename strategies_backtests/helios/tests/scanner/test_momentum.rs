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

        // Nến Shooting Star rút chân đỉnh: Open=2021, High=2035, Low=2020, Close=2022
        // Range = 15.0. 2*Close - High - Low = 4044 - 2035 - 2020 = -11.0 -> CLV = -11/15 = -0.73
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2021.0; len]),
            high: std::sync::Arc::new(vec![2035.0; len]),
            low: std::sync::Arc::new(vec![2020.0; len]),
            close: std::sync::Arc::new(vec![2022.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);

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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        // 1. Khi squeeze_intensity = 0.20 < 0.50 (thị trường không nén) -> VETO!
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
        let prop_no_sqz = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_no_sqz.is_none(), "Khi không có tiền đề nén (0.20 < 0.50), scanner PHẢI bị VETO!");

        // 2. Khi squeeze_intensity = 0.65 >= 0.50 (lò xo nén chặt) -> DUYỆT!
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.65; len]);
        let prop_sqz = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_sqz.is_some(), "Khi có tiền đề nén chặt (0.65 >= 0.50), scanner PHẢI được duyệt!");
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]); // ATR = 10.0 => trần 25.0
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
        config.tactical_sniper.momentum.w_breakout = 0.50;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        config.tactical_sniper.momentum.max_breakout_extension_atr = 1.50; // Kẹp trần 1.50 ATR
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]); // ATR = 10.0 => trần 15.0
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
        config.tactical_sniper.momentum.max_breakout_extension_atr = 1.50; // Kẹp trần 1.50 ATR
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        config.tactical_sniper.momentum.max_breakout_extension_atr = 1.50;
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]); // Dải vĩ mô 15m ở xa
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]); // Dải vi mô bb_mom vừa bị bứt phá
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        config.tactical_sniper.momentum.max_breakout_extension_atr = 1.50;
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.50; // Cho phép vọt xà tới 2.5 ATR
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        // Cản vĩ mô ở 2020.0, giá ở 2022.0 >= bb_upper -> Blue Sky / S-R Flip
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        config.tactical_sniper.momentum.min_ignition_range_atr = 0.60;
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]); // Ngưỡng range tối thiểu: 0.60 * 10.0 = 6.0
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]); // Volume cao
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Nến que tăm (range = 1.5 < 6.0 ATR) trong Dead Band PHẢI BỊ VETO!");
    }

    #[test]
    fn test_momentum_ignition_rejects_sub_average_volume() {
        let len = 50;
        let mut closes = vec![1998.0; len];
        closes[49] = 2008.0;

        let mut highs = vec![2002.0; len];
        highs[49] = 2009.0; // candle_range = 2009.0 - 2001.0 = 8.0 (>= 6.0 ATR)

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2002.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(vec![2001.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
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
        config.tactical_sniper.momentum.min_ignition_range_atr = 0.60;
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![-0.5; len]); // Volume dưới trung bình (raw_vol_z <= 0.0)
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "Nến bứt phá có volume dưới trung bình (vol_z = -0.5 <= 0.0) PHẢI BỊ VETO!");
    }

    #[test]
    fn test_momentum_ignition_fires_on_genuine_range_expansion() {
        let len = 50;
        let mut closes = vec![1998.0; len];
        closes[49] = 2008.0;

        let mut highs = vec![2002.0; len];
        highs[49] = 2009.0; // candle_range = 2009.0 - 2001.0 = 8.0 (>= 6.0 ATR)

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2002.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(vec![2001.0; len]),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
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
        config.tactical_sniper.momentum.min_ignition_range_atr = 0.60;
        config.tactical_sniper.momentum.squeeze_threshold = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]); // Volume cao vượt trội
        sensors.pdi = std::sync::Arc::new(vec![21.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.01; len]);

        let prop = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "Nến bứt phá có range >= 0.6 ATR và volume Z > 0.0 PHẢI ĐƯỢC CHẤP THUẬN!");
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
        sensors.bb_upper = std::sync::Arc::new(vec![2050.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1950.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
            };
            (DataView::new(raw_cache), IndicatorManager::new(), Vec::new())
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.w_breakout = 0.50;
        config.tactical_sniper.momentum.vol_z_threshold = 2.0;
        config.tactical_sniper.momentum.min_activation_score = 0.25;

        let mut sensors = HeliosSensors::default();
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]); // Cố tình kẹp sát bb_upper để kiểm chứng không bị bẫy R:R cũ chặn
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        config.tactical_sniper.momentum.w_breakout = 0.50;

        let mut sensors = HeliosSensors::default();
        sensors.orderflow_initialized = true; // Đánh dấu đã init như vận hành Forex thực tế
        sensors.bb_mom_upper = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_mom_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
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
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![-0.2; len]); // Giả lập vol_z 5m chưa kịp đóng nến
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);    // Nhưng vol 1m thực tế (1500) đã vượt vol_sma (1000)!
        sensors.pdi = std::sync::Arc::new(vec![25.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);

        let prop_rescued = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_rescued.is_some(), "Volume 1m > vol_sma phải cứu được Rising Edge khi vol_z_score MTF bị trễ!");

        // Khi volume 1m CŨNG yếu (<= vol_sma = 2000) -> VETO thanh khoản cạn kiệt
        sensors.vol_sma = std::sync::Arc::new(vec![2000.0; len]);
        let prop_dead = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_dead.is_none(), "Khi cả vol_z <= 0 lẫn vol_1m <= vol_sma, PHẢI VETO thanh khoản cạn!");

        // 🛡️ Chặng 4A Ticket #1: prior_squeeze = NaN (Honest NaN Policy) PHẢI bị chặn (không lọt IEEE 754 NaN < x == false)
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![f64::NAN; len]);
        let prop_nan_sqz = MomentumIgnitionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_nan_sqz.is_none(), "prior_squeeze = NaN phải bị MomentumIgnitionScanner từ chối an toàn!");
    }
}

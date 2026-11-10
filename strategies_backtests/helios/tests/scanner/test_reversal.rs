#[cfg(test)]
#[allow(unused_imports)]
mod tests {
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
    use helios::strategy::core_v3::matrix::MarketMatrixV3;
    use helios::strategy::core_v3::config::HeliosConfigV3;
    use helios::strategy::core_v3::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
    use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
    use helios::strategy::core_v3::scanners::anomaly::AnomalyScanner;
    use helios::strategy::core_v3::risk::RiskManager;
    #[test]
    fn test_reversal_and_anomaly_use_raw_z_score_not_double_tanh() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::scanners::anomaly::AnomalyScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let opens = vec![2000.0; len];
        let highs = vec![2005.0; len];
        let lows = vec![1950.0; len];
        let closes = vec![1995.0; len];
        let volumes = vec![1000.0; len];
        let datetimes = vec![0i64; len];

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(datetimes),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(volumes),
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

        // Giả lập Sensors:
        // Z-Score thô của giá là -3.0 sigma (thị trường sập hầm)
        let mut sensors = HeliosSensors::default();
        sensors.closes = std::sync::Arc::new(vec![1995.0; len]);
        sensors.highs = std::sync::Arc::new(vec![2005.0; len]);
        sensors.lows = std::sync::Arc::new(vec![1950.0; len]);
        sensors.volumes = std::sync::Arc::new(vec![1000.0; len]);
        sensors.natr = std::sync::Arc::new(vec![1.5; len]);
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]); // Raw Z-Score = -3.0
        sensors.vol_z_score = std::sync::Arc::new(vec![1.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![30.0; len]);
        sensors.chaos_ratio = std::sync::Arc::new(vec![0.5; len]);
        sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
        sensors.adx = std::sync::Arc::new(vec![25.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2070.0; len]); // KAMA ở trên (2070, đảm bảo R:R >= 1.20)
        sensors.kama_slope_adj = std::sync::Arc::new(vec![-0.05; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2050.0; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2040.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.kc_upper = std::sync::Arc::new(vec![2055.0; len]);
        sensors.kc_lower = std::sync::Arc::new(vec![1975.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.5;
        config.tactical_sniper.reversal.min_activation_score = 0.65;
        config.tactical_sniper.anomaly.z_score_threshold = 2.5;
        config.tactical_sniper.anomaly.min_activation_score = 0.65;

        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        // KIỂM CHỨNG FLAW-4.5:
        // Với Z_raw = -3.0 và z_thresh = 2.5:
        // f_z = tanh(3.0 / 2.5) = tanh(1.2) ≈ 0.8337!
        // Nếu bị Double Tanh cũ: f_z ≈ 0.347 -> score < 0.65 và bị loại bỏ!
        // Với Single Tanh mới: Reversal và Anomaly sinh Proposal thành công với raw_score >= 0.65!
        let rev_proposal = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(rev_proposal.is_some(), "ReversalScanner phải kích hoạt thành công khi Z-Score = -3.0 sigma!");
        let rev_p = rev_proposal.unwrap();
        assert!(rev_p.raw_score >= 0.65, "Reversal raw_score ({}) phải >= 0.65", rev_p.raw_score);

        let ano_proposal = AnomalyScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(ano_proposal.is_some(), "AnomalyScanner phải kích hoạt thành công khi râu nến dài và Z-Score = -3.0 sigma!");
        let ano_p = ano_proposal.unwrap();
        assert!(ano_p.raw_score >= 0.65, "Anomaly raw_score ({}) phải >= 0.65", ano_p.raw_score);
    }

    #[test]
    fn test_reversal_clv_guard_rejects_marubozu_and_accepts_hammer() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::{TacticalScanner, SignalType};
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // 1. KỊCH BẢN 1: Nến Marubozu đỏ đặc rơi tự do (High=2000, Low=1950, Close=1950 => CLV = -1.0)
        let opens = vec![2000.0; len];
        let highs = vec![2000.0; len];
        let lows = vec![1950.0; len];
        let closes_marubozu = vec![1950.0; len];
        let volumes = vec![1000.0; len];
        let datetimes = vec![0i64; len];

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(datetimes.clone()),
            open: std::sync::Arc::new(opens.clone()),
            high: std::sync::Arc::new(highs.clone()),
            low: std::sync::Arc::new(lows.clone()),
            close: std::sync::Arc::new(closes_marubozu),
            volume: std::sync::Arc::new(volumes.clone()),
            custom_columns: HashMap::new(),
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick_marubozu = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]); // Dưới 30.0 (quá bán thỏa mãn)
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.5;
        config.tactical_sniper.reversal.min_activation_score = 0.50;
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;
        config.tactical_sniper.reversal.mfi_reversal_thresh = 30.0;

        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        // CLV = -1.0 < 0.20 -> Phải từ chối bắt dao rơi nến Marubozu!
        let prop_marubozu = ReversalScanner.scan(&tick_marubozu, &sensors, &matrix, &config);
        assert!(prop_marubozu.is_none(), "ReversalScanner PHẢI từ chối nến Marubozu cắm đầu không có râu!");

        // 2. KỊCH BẢN 2: Nến Hammer rút chân (High=2000, Low=1950, Close=1995 => CLV = +0.80)
        let closes_hammer = vec![1995.0; len];
        let raw_cache_hammer = RawDataCache {
            datetime: std::sync::Arc::new(datetimes),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes_hammer),
            volume: std::sync::Arc::new(volumes),
            custom_columns: HashMap::new(),
        };
        let data_view_hammer = DataView::new(raw_cache_hammer);
        let tick_hammer = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view_hammer,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        // CLV = (2*1995 - 2000 - 1950) / 50 = +0.80 >= 0.20, Lower Wick = (1980 - 1950)/50 = 60% >= 20% -> Chấp thuận vào lệnh Long!
        let prop_hammer = ReversalScanner.scan(&tick_hammer, &sensors, &matrix, &config);
        assert!(prop_hammer.is_some(), "ReversalScanner PHẢI kích hoạt khi nến có râu rút chân Hammer!");
        assert_eq!(prop_hammer.unwrap().signal_type, SignalType::Long);
    }

    #[test]
    fn test_reversal_rejects_poor_low_without_excess_wick() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // KỊCH BẢN: Nến xanh tăng đóng cao nhưng đáy phẳng lì Poor Low (Open = Low = 1990, Close = 1996, High = 2000)
        // Range = 10, CLV = (2*1996 - 2000 - 1990)/10 = +0.20 (thỏa mãn min_clv = 0.20)
        // Nhưng Lower Wick = min(1990, 1996) - 1990 = 0.0 -> Wick Ratio = 0.0% < 20% -> PHẢI VETO!
        let opens = vec![1990.0; len];
        let highs = vec![2000.0; len];
        let lows = vec![1990.0; len];
        let closes_poor_low = vec![1996.0; len];
        let volumes = vec![1000.0; len];
        let datetimes = vec![0i64; len];

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(datetimes),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes_poor_low),
            volume: std::sync::Arc::new(volumes),
            custom_columns: HashMap::new(),
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick_poor_low = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.5;
        config.tactical_sniper.reversal.min_activation_score = 0.50;
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;
        config.tactical_sniper.reversal.min_excess_wick_ratio = 0.20;
        config.tactical_sniper.reversal.mfi_reversal_thresh = 30.0;

        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        let prop = ReversalScanner.scan(&tick_poor_low, &sensors, &matrix, &config);
        assert!(prop.is_none(), "ReversalScanner PHẢI từ chối nến Poor Low đáy phẳng lì không có râu nến từ chối!");
    }

    #[test]
    fn test_reversal_remaining_displacement_guard() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Giá đã hồi gần sát KAMA Mid: Close = 2038.0, KAMA = 2040.0 => Displacement = 2.0
        // Trong khi min_reversal_displacement = 1.0 * ATR(15.0) = 15.0 > 2.0!
        let opens = vec![2030.0; len];
        let highs = vec![2040.0; len];
        let lows = vec![2020.0; len];
        let closes = vec![2038.0; len]; // CLV = (2*2038 - 2040 - 2020) / 20 = 16/20 = 0.80 (đẹp)
        let volumes = vec![1000.0; len];
        let datetimes = vec![0i64; len];

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(datetimes),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(volumes),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-2.5; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2040.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.min_reversal_displacement = 1.0; // Yêu cầu tối thiểu 1.0 * ATR = 15.0
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;
        config.tactical_sniper.reversal.mfi_reversal_thresh = 30.0;

        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        // Khoảng cách hồi quy chỉ còn 2.0 < 15.0 -> Phải từ chối ngay lập tức!
        let prop = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "ReversalScanner PHẢI từ chối khi khoảng cách tới KAMA không đủ lớn (Remaining Displacement Guard)!");
    }

    #[test]
    fn test_reversal_mfi_exhaustion_filter() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let opens = vec![2000.0; len];
        let highs = vec![2000.0; len];
        let lows = vec![1950.0; len];
        let closes = vec![1995.0; len]; // CLV = 0.80
        let volumes = vec![1000.0; len];
        let datetimes = vec![0i64; len];

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(datetimes),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(volumes),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.mfi_reversal_thresh = 30.0;
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;

        // Trường hợp 1: MFI = 45.0 > 30.0 (chưa kiệt sức bán) -> Phải từ chối!
        sensors.mfi = std::sync::Arc::new(vec![45.0; len]);
        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        let prop_fail = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_fail.is_none(), "ReversalScanner PHẢI từ chối khi MFI > mfi_reversal_thresh!");

        // Trường hợp 2: MFI = 20.0 <= 30.0 (kiệt sức bán chuẩn xác) -> Kích hoạt!
        sensors.mfi = std::sync::Arc::new(vec![20.0; len]);
        let matrix_pass = MarketMatrixV3::from_sensors(&config, &sensors);
        let prop_pass = ReversalScanner.scan(&tick, &sensors, &matrix_pass, &config);
        assert!(prop_pass.is_some(), "ReversalScanner PHẢI kích hoạt khi MFI kiệt sức <= mfi_reversal_thresh!");
    }

    #[test]
    fn test_reversal_nan_safety() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2000.0; len]),
            low: std::sync::Arc::new(vec![1950.0; len]),
            close: std::sync::Arc::new(vec![1995.0; len]),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![f64::NAN; len]); // NaN Z-Score
        sensors.kama_mid = std::sync::Arc::new(vec![2040.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        let prop = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "ReversalScanner PHẢI trả về None khi dữ liệu chứa NaN!");
    }

    #[test]
    fn test_reversal_volume_exhaustion_behavior() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.0;
        config.tactical_sniper.reversal.min_activation_score = 0.70;
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;
        config.tactical_sniper.reversal.mfi_reversal_thresh = 30.0;
        config.tactical_sniper.reversal.climax_vol_threshold = 1.50;
        config.tactical_sniper.reversal.w_z_score = 0.35;
        config.tactical_sniper.reversal.w_displacement = 0.35;

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        let make_tick = |vol: f64| {
            let raw_cache = RawDataCache {
                datetime: std::sync::Arc::new(vec![0i64; len]),
                open: std::sync::Arc::new(vec![2000.0; len]),
                high: std::sync::Arc::new(vec![2000.0; len]),
                low: std::sync::Arc::new(vec![1950.0; len]),
                close: std::sync::Arc::new(vec![1995.0; len]),
                volume: std::sync::Arc::new(vec![vol; len]),
                custom_columns: HashMap::new(),
            };
            DataView::new(raw_cache)
        };

        let indicator_manager = IndicatorManager::new();
        let mut actions_climax = SmallVec::new();
        let mut actions_weak = SmallVec::new();
        let trades = Vec::new();

        // 1. KỊCH BẢN 1 (TODO-AUDIT-H-01): Volume xả lũ cao trào Selling Climax (vol = 2500 > 1500 = 1.5 * SMA)
        // Nến búa rút chân (CLV = +0.80) kèm volume bão thanh lý -> Phê duyệt mở Long bắt đáy cao trào!
        let dv_climax = make_tick(2500.0);
        let tick_climax = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_climax, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions_climax, position: Position::default(),
        };
        let prop_climax = ReversalScanner.scan(&tick_climax, &sensors, &matrix, &config);
        assert!(prop_climax.is_some(), "ReversalScanner PHẢI phê duyệt khi có nến rút chân kèm volume cao trào (Selling Climax)!");

        // 2. KỊCH BẢN 2 (TODO-AUDIT-H-01): Volume teo tóp thiếu lực (vol = 100 << 1000) -> f_vol tiệm cận 0 -> Bị loại bỏ!
        let dv_weak = make_tick(100.0);
        let tick_weak = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_weak, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions_weak, position: Position::default(),
        };
        let prop_weak = ReversalScanner.scan(&tick_weak, &sensors, &matrix, &config);
        assert!(prop_weak.is_none(), "ReversalScanner PHẢI từ chối khi volume teo tóp thiếu lực (không có cao trào xả lũ)!");

        // 3. KỊCH BẢN 3: Warmup NaN trong vol_sma -> Fallback an toàn, không sinh panic
        let mut sensors_nan = sensors.clone();
        sensors_nan.vol_sma = std::sync::Arc::new(vec![f64::NAN; len]);
        let prop_nan = ReversalScanner.scan(&tick_climax, &sensors_nan, &matrix, &config);
        assert!(prop_nan.is_some());
        assert!(!prop_nan.unwrap().raw_score.is_nan(), "raw_score không được là NaN khi vol_sma warmup");
    }

    #[test]
    fn test_reversal_kama_slope_adverse_rejection() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2000.0; len]),
            low: std::sync::Arc::new(vec![1950.0; len]),
            close: std::sync::Arc::new(vec![1995.0; len]),
            volume: std::sync::Arc::new(vec![2500.0; len]),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let config = HeliosConfigV3::default();

        // 1. Kịch bản A: KAMA dốc xuống xả lũ (-0.50 < -0.40) -> Bắt buộc VETO!
        let mut matrix_adverse = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_adverse.kama_slope_atr = std::sync::Arc::new(vec![-0.50; len]);
        let prop_adverse = ReversalScanner.scan(&tick, &sensors, &matrix_adverse, &config);
        assert!(prop_adverse.is_none(), "ReversalScanner PHẢI từ chối Long khi KAMA dốc xả lũ (-0.50 < -0.40)!");

        // 2. Kịch bản B: KAMA dốc nhẹ an toàn (-0.15 >= -0.40) -> Phê duyệt!
        let mut matrix_safe = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_safe.kama_slope_atr = std::sync::Arc::new(vec![-0.15; len]);
        let prop_safe = ReversalScanner.scan(&tick, &sensors, &matrix_safe, &config);
        assert!(prop_safe.is_some(), "ReversalScanner PHẢI phê duyệt khi KAMA dốc nhẹ an toàn (-0.15 >= -0.40)!");
    }

    #[test]
    fn test_reversal_chaos_index_storm_rejection() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2000.0; len]),
            low: std::sync::Arc::new(vec![1950.0; len]),
            close: std::sync::Arc::new(vec![1995.0; len]),
            volume: std::sync::Arc::new(vec![2500.0; len]),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let config = HeliosConfigV3::default();

        // 1. Kịch bản A: Bão Whipsaw hỗn loạn (chaos_index = 0.85 > 0.65) -> Bắt buộc VETO!
        let mut matrix_storm = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_storm.chaos_index = std::sync::Arc::new(vec![0.85; len]);
        let prop_storm = ReversalScanner.scan(&tick, &sensors, &matrix_storm, &config);
        assert!(prop_storm.is_none(), "ReversalScanner PHẢI từ chối khi thị trường bão Whipsaw (0.85 > 0.65)!");

        // 2. Kịch bản B: Môi trường ổn định (chaos_index = 0.30 <= 0.65) -> Phê duyệt!
        let mut matrix_calm = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_calm.chaos_index = std::sync::Arc::new(vec![0.30; len]);
        let prop_calm = ReversalScanner.scan(&tick, &sensors, &matrix_calm, &config);
        assert!(prop_calm.is_some(), "ReversalScanner PHẢI phê duyệt khi môi trường ổn định (0.30 <= 0.65)!");
    }

    #[test]
    fn test_reversal_adx_hurricane_selling_rejection() {
        // 🌪️ TODO-AUDIT-NEW-191 (REV-MACRO-GATE): Kiểm tra VETO Long khi KAMA âm nhẹ nhưng ADX vọt lên bão xả lũ
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2000.0; len]),
            low: std::sync::Arc::new(vec![1950.0; len]),
            close: std::sync::Arc::new(vec![1995.0; len]),
            volume: std::sync::Arc::new(vec![2500.0; len]),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        // Bão ADX = 48.0 (vượt trần mặc định 35.0)
        sensors.adx = std::sync::Arc::new(vec![48.0; len]);

        let config = HeliosConfigV3::default();

        // KAMA chỉ hơi dốc nhẹ âm (-0.08 >= -0.20 thỏa mãn dốc), nhưng ADX = 48.0 >= 35.0 -> Bắt buộc VETO Long!
        let mut matrix_storm = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_storm.kama_slope_atr = std::sync::Arc::new(vec![-0.08; len]);
        let prop_storm = ReversalScanner.scan(&tick, &sensors, &matrix_storm, &config);
        assert!(prop_storm.is_none(), "ReversalScanner PHẢI từ chối Long khi xu hướng giảm vĩ mô có bão ADX (48.0 >= 35.0)!");

        // Khi bão ADX hạ nhiệt (22.0 < 35.0) với cùng độ dốc KAMA an toàn (-0.08) -> Phê duyệt!
        let mut sensors_calm = sensors.clone();
        sensors_calm.adx = std::sync::Arc::new(vec![22.0; len]);
        let matrix_calm = MarketMatrixV3::from_sensors(&config, &sensors_calm);
        let prop_calm = ReversalScanner.scan(&tick, &sensors_calm, &matrix_calm, &config);
        assert!(prop_calm.is_some(), "ReversalScanner PHẢI phê duyệt khi bão ADX đã suy yếu (22.0 < 35.0)!");
    }

    #[test]
    fn test_reversal_adx_hurricane_buying_rejection() {
        // 🌪️ TODO-AUDIT-NEW-191 (REV-MACRO-GATE): Kiểm tra VETO Short khi KAMA dương nhẹ nhưng ADX vọt lên bão tăng vĩ mô
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Dựng nến Shooting Star đè đầu tạo Short Reversal: Open=2000, Low=2000, High=2050, Close=2005
        // Range = 50, CLV = (2*2005 - 2050 - 2000)/50 = -40/50 = -0.80 <= -0.20
        // Upper wick = (2050 - 2005)/50 = 45/50 = 0.90 >= 0.20
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2000.0; len];
        let mut lows = vec![2000.0; len];
        let mut closes = vec![2000.0; len];
        opens[i - 1] = 1950.0; highs[i - 1] = 2020.0; lows[i - 1] = 1950.0; closes[i - 1] = 2015.0;
        opens[i] = 2010.0; highs[i] = 2050.0; lows[i] = 2000.0; closes[i] = 2005.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![2500.0; len]),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![3.0; len]); // Quá mua
        sensors.kama_mid = std::sync::Arc::new(vec![1900.0; len]); // KAMA ở dưới (1900 < 2005)
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![85.0; len]); // MFI >= 70.0 (quá tải)
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.adx = std::sync::Arc::new(vec![55.0; len]); // Bão tăng giá ADX = 55.0

        let config = HeliosConfigV3::default();

        // KAMA hơi dốc lên dương (+0.08 <= 0.20 thỏa mãn dốc), nhưng ADX = 55.0 >= 35.0 -> Bắt buộc VETO Short cản tàu!
        let mut matrix_storm = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_storm.kama_slope_atr = std::sync::Arc::new(vec![0.08; len]);
        let prop_storm = ReversalScanner.scan(&tick, &sensors, &matrix_storm, &config);
        assert!(prop_storm.is_none(), "ReversalScanner PHẢI từ chối Short cản tàu khi xu hướng tăng vĩ mô có bão ADX (55.0 >= 35.0)!");

        // Khi bão ADX hạ nhiệt (20.0 < 35.0) với cùng độ dốc KAMA an toàn (+0.08) -> Phê duyệt Short!
        let mut sensors_calm = sensors.clone();
        sensors_calm.adx = std::sync::Arc::new(vec![20.0; len]);
        let matrix_calm = MarketMatrixV3::from_sensors(&config, &sensors_calm);
        let prop_calm = ReversalScanner.scan(&tick, &sensors_calm, &matrix_calm, &config);
        assert!(prop_calm.is_some(), "ReversalScanner PHẢI phê duyệt Short khi bão ADX đã suy yếu (20.0 < 35.0)!");
    }

    #[test]
    fn test_reversal_rr_hurdle_gate() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2000.0; len]),
            low: std::sync::Arc::new(vec![1950.0; len]),
            close: std::sync::Arc::new(vec![1995.0; len]), // SL = 1950 - 15 = 1935, SL_dist = 60
            volume: std::sync::Arc::new(vec![2500.0; len]),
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let config = HeliosConfigV3::default();

        // 1. Kịch bản A: KAMA Midline quá gần (2040.0), TP_dist = 45.0, R:R = 45/60 = 0.75 < 1.20 -> VETO!
        sensors.kama_mid = std::sync::Arc::new(vec![2040.0; len]);
        let matrix_low_rr = MarketMatrixV3::from_sensors(&config, &sensors);
        let prop_low_rr = ReversalScanner.scan(&tick, &sensors, &matrix_low_rr, &config);
        assert!(prop_low_rr.is_none(), "ReversalScanner PHẢI từ chối khi tỷ lệ R:R < 1.20 (0.75)!");

        // 2. Kịch bản B: KAMA Midline đủ xa (2070.0), TP_dist = 75.0, R:R = 75/60 = 1.25 >= 1.20 -> Phê duyệt!
        sensors.kama_mid = std::sync::Arc::new(vec![2070.0; len]);
        let matrix_good_rr = MarketMatrixV3::from_sensors(&config, &sensors);
        let prop_good_rr = ReversalScanner.scan(&tick, &sensors, &matrix_good_rr, &config);
        assert!(prop_good_rr.is_some(), "ReversalScanner PHẢI phê duyệt khi tỷ lệ R:R >= 1.20 (1.25)!");
    }

    #[test]
    fn test_reversal_dual_bar_confirmation() {
        use helios::strategy::core_v3::scanners::reversal::ReversalScanner;
        use helios::strategy::core_v3::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let mut opens = vec![2000.0; len];
        let mut highs = vec![2000.0; len];
        let mut lows = vec![1950.0; len];
        let mut closes = vec![1995.0; len];
        let volumes = vec![2500.0; len];
        let datetimes = vec![0i64; len];

        // 1. Kịch bản A: Nến trước đó i-1 là nến xả lũ (High=2050, Low=1960).
        // Nến hiện tại i tiếp tục cắm đầu rơi tự do (Open=1960, High=1960, Low=1920, Close=1925)
        // Không hề đóng trên điểm giữa nến trước và phá vỡ đáy cũ -> Bắt buộc VETO!
        opens[i - 1] = 2050.0; highs[i - 1] = 2050.0; lows[i - 1] = 1960.0; closes[i - 1] = 1965.0;
        opens[i] = 1960.0; highs[i] = 1960.0; lows[i] = 1920.0; closes[i] = 1925.0;

        let raw_cache_knife = RawDataCache {
            datetime: std::sync::Arc::new(datetimes.clone()),
            open: std::sync::Arc::new(opens.clone()),
            high: std::sync::Arc::new(highs.clone()),
            low: std::sync::Arc::new(lows.clone()),
            close: std::sync::Arc::new(closes.clone()),
            volume: std::sync::Arc::new(volumes.clone()),
            custom_columns: HashMap::new(),
        };
        let data_view_knife = DataView::new(raw_cache_knife);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick_knife = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &data_view_knife, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions, position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        sensors.z_score = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_mid = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.mfi = std::sync::Arc::new(vec![25.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        let prop_knife = ReversalScanner.scan(&tick_knife, &sensors, &matrix, &config);
        assert!(prop_knife.is_none(), "ReversalScanner PHẢI từ chối khi nến sau tiếp tục cắm đầu rơi tự do (Falling knife)!");

        // 2. Kịch bản B: Nến hiện tại i là nến Wyckoff Spring xác nhận:
        // Đáy không bị rơi thêm (Low=1960 >= Low[i-1]=1960), nến xanh rút chân đóng vượt điểm giữa nến trước
        // Prev Mid = (2050 + 1960)/2 = 2005. Close = 2010 > 2005, Open = 1965, High = 2015.
        // Range = 55, CLV = (2*2010 - 2015 - 1960)/55 = 45/55 = 0.818 >= 0.20
        // Lower wick = (1965 - 1960)/55 = 5/55 = 0.091 < 0.20 => Để thỏa min_excess_wick_ratio = 0.20:
        // Cần lower_wick = min(1980, 2010) - 1960 = 20 / 55 = 0.364 >= 0.20!
        // Cho Open = 1980.0, High = 2015.0, Low = 1960.0, Close = 2010.0!
        opens[i] = 1980.0; highs[i] = 2015.0; lows[i] = 1960.0; closes[i] = 2010.0;
        let raw_cache_spring = RawDataCache {
            datetime: std::sync::Arc::new(datetimes),
            open: std::sync::Arc::new(opens),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(volumes),
            custom_columns: HashMap::new(),
        };
        let data_view_spring = DataView::new(raw_cache_spring);
        let tick_spring = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &data_view_spring, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions, position: Position::default(),
        };

        let prop_spring = ReversalScanner.scan(&tick_spring, &sensors, &matrix, &config);
        assert!(prop_spring.is_some(), "ReversalScanner PHẢI phê duyệt khi nến Wyckoff Spring giữ đáy và đóng vượt điểm giữa nến trước!");
    }
}
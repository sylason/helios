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
    use helios::matrix::MarketMatrixV3;
    use helios::config::HeliosConfigV3;
    use helios::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
    use helios::scanners::reversal::ReversalScanner;
    #[test]
    fn test_reversal_and_anomaly_use_raw_z_score_not_double_tanh() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::TacticalScanner;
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

        // Giả lập Sensors:
        // Z-Score thô của giá là -3.0 sigma (thị trường sập hầm)
        let mut sensors = HeliosSensors::default();
        sensors.closes = std::sync::Arc::new(vec![1995.0; len]);
        sensors.highs = std::sync::Arc::new(vec![2005.0; len]);
        sensors.lows = std::sync::Arc::new(vec![1950.0; len]);
        sensors.volumes = std::sync::Arc::new(vec![1000.0; len]);
        sensors.natr = std::sync::Arc::new(vec![1.5; len]);
        sensors.z_score_reversal = std::sync::Arc::new(vec![-3.0; len]); // Raw Z-Score = -3.0
        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]); // Vượt climax_vol_z_threshold = 1.50
        sensors.micro_chaos_atr_short = std::sync::Arc::new(vec![0.5; len]);
        sensors.micro_chaos_atr_long = std::sync::Arc::new(vec![1.0; len]);
        sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
        sensors.adx = std::sync::Arc::new(vec![25.0; len]);
        sensors.kama_reversal = std::sync::Arc::new(vec![2070.0; len]); // KAMA ở trên (2070, đảm bảo R:R >= 1.20)
        sensors.pdi = std::sync::Arc::new(vec![17.5; len]);
        sensors.mdi = std::sync::Arc::new(vec![22.5; len]); // Force = -0.05
        sensors.bb_upper = std::sync::Arc::new(vec![2050.0; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2040.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.5;
        config.tactical_sniper.reversal.min_activation_score = 0.65;

        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        // KIỂM CHỨNG FLAW-4.5:
        // Với Z_raw = -3.0 và z_thresh = 2.5:
        // f_z = tanh(3.0 / 2.5) = tanh(1.2) ≈ 0.8337!
        // Nếu bị Double Tanh cũ: f_z ≈ 0.347 -> score < 0.65 và bị loại bỏ!
        // Với Single Tanh mới: Reversal sinh Proposal thành công với raw_score >= 0.65!
        let rev_proposal = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(rev_proposal.is_some(), "ReversalScanner phải kích hoạt thành công khi Z-Score = -3.0 sigma!");
        let rev_p = rev_proposal.unwrap();
        assert!(rev_p.raw_score >= 0.65, "Reversal raw_score ({}) phải >= 0.65", rev_p.raw_score);
    }

    #[test]
    fn test_reversal_clv_guard_rejects_marubozu_and_accepts_hammer() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::{TacticalScanner, SignalType};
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
        let volumes = vec![2000.0; len]; // 2.0x SMA >= climax_vol_threshold (1.50) -> cô lập đúng kiểm định CLV
        let datetimes = vec![0i64; len];

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(datetimes.clone()),
            open: std::sync::Arc::new(opens.clone()),
            high: std::sync::Arc::new(highs.clone()),
            low: std::sync::Arc::new(lows.clone()),
            close: std::sync::Arc::new(closes_marubozu),
            volume: std::sync::Arc::new(volumes.clone()),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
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
        sensors.z_score_reversal = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_reversal = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![20.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.5;
        config.tactical_sniper.reversal.min_activation_score = 0.50;
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;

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
            base_bar_ns: 60_000_000_000,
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

    /// 🛡️ Chặng 2D — Test 1: Bắt buộc kéo căng cực hạn |z_score| >= z_score_threshold (tách hẳn RangeOscillator)
    #[test]
    fn test_reversal_requires_extreme_z_score_threshold() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2000.0; len];
        let highs = vec![2000.0; len];
        let lows = vec![1950.0; len];
        let closes = vec![1995.0; len]; // CLV = +0.80
        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![2000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv = DataView::new(raw_cache);
        let im = IndicatorManager::new();
        let mut act = SmallVec::new();
        let tr = Vec::new();
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &tr,
            last_closed_trade: None,
            actions: &mut act,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.00;

        let mut sensors = HeliosSensors::default();
        sensors.kama_reversal = Arc::new(vec![2100.0; len]);
        sensors.atr_sl = Arc::new(vec![15.0; len]);
        sensors.atr_signal = Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = Arc::new(vec![15.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        sensors.pdi = Arc::new(vec![20.0; len]);
        sensors.mdi = Arc::new(vec![20.0; len]);

        // 1A: Chỉ nhúng nhẹ (z_score = -0.80, chưa đạt ngưỡng 2.00) -> PHẢI VETO để không giẫm chân RangeOscillator!
        sensors.z_score_reversal = Arc::new(vec![-0.80; len]);
        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        assert!(
            ReversalScanner.scan(&tick, &sensors, &matrix, &config).is_none(),
            "ClimaxReversal PHẢI VETO khi |z_score| < z_score_threshold!"
        );

        // 1B: Kéo căng đạt cực hạn (z_score = -2.20 <= -2.00) -> PHẢI DUYỆT Long!
        sensors.z_score_reversal = Arc::new(vec![-2.20; len]);
        let prop = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "ClimaxReversal PHẢI DUYỆT khi |z_score| >= z_score_threshold!");
        assert_eq!(prop.unwrap().signal_type, SignalType::Long);
    }

    #[test]
    fn test_reversal_remaining_displacement_guard() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::TacticalScanner;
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = std::sync::Arc::new(vec![-2.5; len]);
        sensors.kama_reversal = std::sync::Arc::new(vec![2040.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.min_reversal_displacement = 1.0; // Yêu cầu tối thiểu 1.0 * ATR = 15.0
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;

        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        // Khoảng cách hồi quy chỉ còn 2.0 < 15.0 -> Phải từ chối ngay lập tức!
        let prop = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "ReversalScanner PHẢI từ chối khi khoảng cách tới KAMA không đủ lớn (Remaining Displacement Guard)!");
    }

    /// 🛡️ Chặng 2D — Test 2: Nhận nến bật thân mạnh không râu (hết phạt oan Excess Wick), SL neo cụm 2 nến & thưởng Volume ở i-1
    #[test]
    fn test_reversal_dual_bar_climax_sl_and_strong_body_reclaim() {
        let len = 50;
        let i = len - 1;
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1990.0; len];
        let mut closes = vec![2000.0; len];
        // Nến i-1: Xả sâu tạo đáy thật 1960 kèm Volume cao trào
        opens[i - 1] = 2000.0; highs[i - 1] = 2000.0; lows[i - 1] = 1960.0; closes[i - 1] = 1965.0;
        // Nến i: Bật tăng thân đặc không râu dưới (open = low = 1966, close = 1990, high = 1992 -> CLV = +0.846, lower_wick = 0%)
        opens[i] = 1966.0; highs[i] = 1992.0; lows[i] = 1966.0; closes[i] = 1990.0;

        let make_dv = |prev_vol: f64| {
            let mut vols = vec![1000.0; len];
            vols[i - 1] = prev_vol;
            vols[i] = 1000.0;
            DataView::new(RawDataCache {
                datetime: Arc::new(vec![0i64; len]),
                open: Arc::new(opens.clone()),
                high: Arc::new(highs.clone()),
                low: Arc::new(lows.clone()),
                close: Arc::new(closes.clone()),
                volume: Arc::new(vols),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            })
        };

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = Arc::new(vec![-2.5; len]);
        sensors.kama_reversal = Arc::new(vec![2090.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.kama_reversal_atr = Arc::new(vec![10.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        sensors.pdi = Arc::new(vec![20.0; len]);
        sensors.mdi = Arc::new(vec![20.0; len]);
        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        let im = IndicatorManager::new();
        let tr = Vec::new();

        // A. Nến i-1 nổ volume cao trào (vol_z = 3.5 >= 1.5) -> PASS, SL neo < prev_low (1960), điểm cao hơn mild
        let mut s_climax = sensors.clone();
        let mut vz_climax = vec![0.0; len];
        vz_climax[i - 1] = 3.5;
        s_climax.vol_z_score = Arc::new(vz_climax);
        let dv_climax = make_dv(3000.0);
        let mut act1 = SmallVec::new();
        let tick_climax = TickContext {
            i, equity: 1000.0, data_view: &dv_climax, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act1, position: Position::default(),
        };
        let p_climax = ReversalScanner.scan(&tick_climax, &s_climax, &matrix, &config)
            .expect("Nến bật thân xanh mạnh (râu 0%) sau đáy i-1 PHẢI được duyệt!");
        assert_eq!(p_climax.signal_type, SignalType::Long);
        let sl_anchor = p_climax.sl_anchor.expect("Phải có sl_anchor");
        assert!(
            (sl_anchor - 1960.0).abs() < 1e-12,
            "sl_anchor ({}) PHẢI neo đúng đáy thật của cả cụm 2 nến (prev_low = 1960.0)!",
            sl_anchor
        );
        assert_eq!(p_climax.min_rr_ratio, Some(config.tactical_sniper.reversal.min_rr_ratio));

        // B. Volume vừa đủ ngưỡng cao trào ở i-1 (vol_z = 1.8 >= 1.5) -> PASS nhưng điểm thấp hơn cú nổ 3.5 sigma
        let mut s_mild = sensors.clone();
        let mut vz_mild = vec![0.0; len];
        vz_mild[i - 1] = 1.8;
        s_mild.vol_z_score = Arc::new(vz_mild);
        let dv_mild = make_dv(1600.0);
        let mut act2 = SmallVec::new();
        let tick_mild = TickContext {
            i, equity: 1000.0, data_view: &dv_mild, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act2, position: Position::default(),
        };
        let p_mild = ReversalScanner.scan(&tick_mild, &s_mild, &matrix, &config)
            .expect("Nến bật thân xanh đạt ngưỡng climax_vol_z_threshold (1.8 >= 1.5) PHẢI PASS!");
        assert!(
            p_climax.raw_score > p_mild.raw_score,
            "Volume cao trào vol_z=3.5 ở nến i-1 ({}) phải chấm điểm cao hơn vol_z=1.8 ({})!",
            p_climax.raw_score,
            p_mild.raw_score
        );

        // C. Không nổ volume (vol_z = 0.5 < 1.5 trên sàn có thanh khoản) -> PHẢI VETO (không phải Climax!)
        let mut s_normal = sensors.clone();
        s_normal.vol_z_score = Arc::new(vec![0.5; len]);
        let dv_normal = make_dv(1000.0);
        let mut act3 = SmallVec::new();
        let tick_normal = TickContext {
            i, equity: 1000.0, data_view: &dv_normal, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act3, position: Position::default(),
        };
        assert!(
            ReversalScanner.scan(&tick_normal, &s_normal, &matrix, &config).is_none(),
            "Tiểu chặng 5C-1: Trên sàn có thanh khoản (vol_sma > 0), Volume 1.0x < climax_vol_threshold (1.5x) PHẢI bị VETO!"
        );
    }

    #[test]
    fn test_reversal_nan_safety() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::TacticalScanner;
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = std::sync::Arc::new(vec![f64::NAN; len]); // NaN Z-Score
        sensors.kama_reversal = std::sync::Arc::new(vec![2040.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);

        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

        let prop = ReversalScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "ReversalScanner PHẢI trả về None khi dữ liệu chứa NaN!");
    }

    #[test]
    fn test_reversal_volume_exhaustion_behavior() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::TacticalScanner;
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
        config.tactical_sniper.reversal.climax_vol_z_threshold = 1.50;

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_reversal = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![20.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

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
            base_bar_ns: 60_000_000_000,
            };
            DataView::new(raw_cache)
        };

        let indicator_manager = IndicatorManager::new();
        let mut actions_climax = SmallVec::new();
        let mut actions_weak = SmallVec::new();
        let trades = Vec::new();

        // 1. KỊCH BẢN 1 ([H-V3-24]): Volume xả lũ cao trào Selling Climax (vol_z = 3.0 >= 1.5)
        let mut s_climax = sensors.clone();
        s_climax.vol_z_score = std::sync::Arc::new(vec![3.0; len]);
        let dv_climax = make_tick(2500.0);
        let tick_climax = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_climax, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions_climax, position: Position::default(),
        };
        let prop_climax = ReversalScanner.scan(&tick_climax, &s_climax, &matrix, &config);
        assert!(prop_climax.is_some(), "ReversalScanner PHẢI phê duyệt khi có nến rút chân kèm volume cao trào (Selling Climax)!");

        // 2. KỊCH BẢN 2 ([H-V3-24] vol_z_score): Volume yếu (vol_z = 0.2 < 1.5) -> VETO;
        // Volume vừa chạm ngưỡng (vol_z = 1.7 >= 1.5) -> PASS nhưng điểm thấp hơn vol_z = 3.0!
        let mut s_weak = sensors.clone();
        s_weak.vol_z_score = std::sync::Arc::new(vec![0.2; len]);
        let dv_weak = make_tick(100.0);
        let tick_weak = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_weak, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions_weak, position: Position::default(),
        };
        assert!(
            ReversalScanner.scan(&tick_weak, &s_weak, &matrix, &config).is_none(),
            "Volume yếu (vol_z = 0.2 < 1.5) trên sàn có thanh khoản PHẢI bị VETO!"
        );

        let mut s_border = sensors.clone();
        s_border.vol_z_score = std::sync::Arc::new(vec![1.7; len]);
        let dv_border = make_tick(1600.0);
        let mut actions_border = SmallVec::new();
        let tick_border = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &dv_border, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions_border, position: Position::default(),
        };
        let prop_border = ReversalScanner.scan(&tick_border, &s_border, &matrix, &config)
            .expect("Volume đạt chuẩn vol_z=1.7 >= 1.5 PHẢI PASS!");
        assert!(
            prop_climax.unwrap().raw_score > prop_border.raw_score,
            "Volume cao trào vol_z=3.0 PHẢI được chấm điểm cao hơn vol_z=1.7!"
        );

        // 3. KỊCH BẢN 3: Warmup NaN trong vol_sma -> Fallback an toàn, không sinh panic
        let mut sensors_nan = sensors.clone();
        sensors_nan.vol_sma = std::sync::Arc::new(vec![f64::NAN; len]);
        let prop_nan = ReversalScanner.scan(&tick_climax, &sensors_nan, &matrix, &config);
        assert!(prop_nan.is_some());
        assert!(!prop_nan.unwrap().raw_score.is_nan(), "raw_score không được là NaN khi vol_sma warmup");
    }

    #[test]
    fn test_reversal_directional_force_adverse_rejection() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::TacticalScanner;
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_reversal = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![20.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let config = HeliosConfigV3::default();

        // 1. Kịch bản A: Lực định hướng xả lũ (-0.50 < -0.25) -> Bắt buộc VETO!
        let mut matrix_adverse = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_adverse.directional_force = std::sync::Arc::new(vec![-0.50; len]);
        let prop_adverse = ReversalScanner.scan(&tick, &sensors, &matrix_adverse, &config);
        assert!(prop_adverse.is_none(), "ReversalScanner PHẢI từ chối Long khi lực định hướng xả lũ (-0.50 < -0.25)!");

        // 2. Kịch bản B: Lực định hướng nhẹ an toàn (-0.15 >= -0.25) -> Phê duyệt!
        let mut matrix_safe = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix_safe.directional_force = std::sync::Arc::new(vec![-0.15; len]);
        let prop_safe = ReversalScanner.scan(&tick, &sensors, &matrix_safe, &config);
        assert!(prop_safe.is_some(), "ReversalScanner PHẢI phê duyệt khi lực định hướng nhẹ an toàn (-0.15 >= -0.25)!");
    }

    /// 🛡️ Chặng 2D — Test 3: Công bằng tuyệt đối Forex (vol=0, flow=NaN) == Crypto trung tính (vol=1x, flow=0) + Soft Penalty ngược dòng
    #[test]
    fn test_reversal_forex_zero_vol_fairness_and_crypto_orderflow_soft_penalty() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2000.0; len];
        let highs = vec![2000.0; len];
        let lows = vec![1950.0; len];
        let closes = vec![1985.0; len]; // CLV = (3970 - 3950)/50 = +0.40 >= 0.20

        let make_dv = |vol: f64| {
            DataView::new(RawDataCache {
                datetime: Arc::new(vec![0i64; len]),
                open: Arc::new(opens.clone()),
                high: Arc::new(highs.clone()),
                low: Arc::new(lows.clone()),
                close: Arc::new(closes.clone()),
                volume: Arc::new(vec![vol; len]),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            })
        };

        let config = HeliosConfigV3::default();
        let im = IndicatorManager::new();
        let tr = Vec::new();
        let mut base_sensors = HeliosSensors::default();
        base_sensors.z_score_reversal = Arc::new(vec![-2.5; len]);
        base_sensors.kama_reversal = Arc::new(vec![2100.0; len]);
        base_sensors.atr_sl = Arc::new(vec![15.0; len]);
        base_sensors.atr_signal = Arc::new(vec![15.0; len]);
        base_sensors.kama_reversal_atr = Arc::new(vec![15.0; len]);
        base_sensors.orderflow_initialized = true;
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);

        // A. Forex (volume = 0, vol_sma = 0, Orderflow = NaN) -> PHẢI PASS sạch
        let mut s_forex = base_sensors.clone();
        s_forex.vol_sma = Arc::new(vec![0.0; len]);
        let dv_forex = make_dv(0.0);
        let mut act1 = SmallVec::new();
        let tick_forex = TickContext {
            i, equity: 1000.0, data_view: &dv_forex, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act1, position: Position::default(),
        };
        let p_forex = ReversalScanner.scan(&tick_forex, &s_forex, &matrix, &config)
            .expect("Forex (vol=0, flow=NaN) PHẢI PASS công bằng!");

        // B1. Crypto thiếu Volume cao trào (vol_z = 0.5 < climax_vol_z_threshold 1.5) -> PHẢI VETO
        let mut s_neutral_low = base_sensors.clone();
        s_neutral_low.vol_sma = Arc::new(vec![1000.0; len]);
        s_neutral_low.vol_z_score = Arc::new(vec![0.5; len]);
        s_neutral_low.orderflow_imbalance = Arc::new(vec![0.0; len]);
        let dv_crypto_low = make_dv(1000.0);
        let mut act2_low = SmallVec::new();
        let tick_crypto_low = TickContext {
            i, equity: 1000.0, data_view: &dv_crypto_low, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act2_low, position: Position::default(),
        };
        assert!(
            ReversalScanner.scan(&tick_crypto_low, &s_neutral_low, &matrix, &config).is_none(),
            "Crypto vol_z = 0.5 < 1.5 (không phải Climax) PHẢI bị VETO!"
        );

        // B2. Crypto đạt Volume cao trào (vol_z = 2.5 >= 1.5, flow = 0.0) -> PHẢI PASS lành mạnh (cùng miền điểm Forex)
        let mut s_neutral = s_neutral_low;
        s_neutral.vol_z_score = Arc::new(vec![2.5; len]);
        let dv_crypto = make_dv(2000.0);
        let mut act2 = SmallVec::new();
        let tick_crypto = TickContext {
            i, equity: 1000.0, data_view: &dv_crypto, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act2, position: Position::default(),
        };
        let p_neutral = ReversalScanner.scan(&tick_crypto, &s_neutral, &matrix, &config)
            .expect("Crypto đạt Climax Vol 2.0x với Flow 50/50 PHẢI PASS!");
        assert!(
            p_forex.raw_score > 0.60 && p_neutral.raw_score > 0.60,
            "Forex ({}) và Crypto Climax trung tính ({}) đều phải đạt điểm cao lành mạnh!",
            p_forex.raw_score,
            p_neutral.raw_score
        );

        // C. Crypto thuận dòng (flow = +0.80) -> tăng điểm mượt không bão hòa 1.00
        let mut s_bull = s_neutral.clone();
        s_bull.orderflow_imbalance = Arc::new(vec![0.80; len]);
        let p_bull = ReversalScanner.scan(&tick_crypto, &s_bull, &matrix, &config).expect("Thuận dòng PASS!");
        assert!(p_bull.raw_score > p_neutral.raw_score && p_bull.raw_score < 0.99);

        // D. Crypto ngược dòng mạnh (flow = -0.60) -> phạt mềm bình phương (1 - 0.6)^2 = 0.16
        let mut s_adverse = s_neutral.clone();
        s_adverse.orderflow_imbalance = Arc::new(vec![-0.60; len]);
        let p_adverse = ReversalScanner.scan(&tick_crypto, &s_adverse, &matrix, &config)
            .expect("Ngược dòng -0.60 vẫn trên sàn 0.05!");
        let expected = p_neutral.raw_score * 0.40_f64.powi(2);
        assert!(
            (p_adverse.raw_score - expected).abs() < 1e-12,
            "Soft Penalty ngược dòng sai lệch: nhận {}, kỳ vọng {}",
            p_adverse.raw_score,
            expected
        );
    }

    /// 🛡️ Chặng 2D — Test 4: Token giá siêu nhỏ ($0.000010), cảm biến rỗng không panic, dir_force=NaN, max_adverse=0.0 & 0-vol
    #[test]
    fn test_reversal_sub_cent_token_precision_and_safety_guards() {
        let len = 50;
        let i = len - 1;
        // Đồng giá siêu nhỏ quanh $0.00001000 (nhỏ hơn rất nhiều ngưỡng 1e-5 / 1e-6 cũ)
        let opens = vec![0.00001000; len];
        let highs = vec![0.00001000; len];
        let lows = vec![0.00000950; len];
        let closes = vec![0.00000995; len]; // CLV = +0.80

        let dv = DataView::new(RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens.clone()),
            high: Arc::new(highs.clone()),
            low: Arc::new(lows.clone()),
            close: Arc::new(closes.clone()),
            volume: Arc::new(vec![2000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        });
        let im = IndicatorManager::new();
        let mut act = SmallVec::new();
        let tr = Vec::new();
        let tick = TickContext {
            i, equity: 1000.0, data_view: &dv, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act, position: Position::default(),
        };

        let config = HeliosConfigV3::default();

        // 4A. Cảm biến rỗng mặc định -> trả về None, TUYỆT ĐỐI không panic index out-of-bounds
        assert!(
            ReversalScanner.scan(&tick, &HeliosSensors::default(), &MarketMatrixV3::default(), &config).is_none(),
            "Cảm biến rỗng không được panic!"
        );

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = Arc::new(vec![-2.5; len]);
        sensors.kama_reversal = Arc::new(vec![0.00001100; len]); // disp = 0.00000105 = 7.0 ATR
        sensors.atr_sl = Arc::new(vec![0.00000015; len]);
        sensors.atr_signal = Arc::new(vec![0.00000015; len]);
        sensors.kama_reversal_atr = Arc::new(vec![0.00000015; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);

        // 4B. Token $0.000010 bình thường -> PHẢI PASS với điểm cao (f_disp không bị 1e-5 bóp nát & sl_dist không bị 1e-6 giết)
        let p_pepe = ReversalScanner.scan(&tick, &sensors, &matrix, &config)
            .expect("Token giá siêu nhỏ $0.000010 PHẢI PASS sau khi sửa disp_atr & <= 1e-12!");
        assert_eq!(p_pepe.signal_type, SignalType::Long);
        assert!(p_pepe.raw_score > 0.70, "f_disp của token $0.000010 không được bị bóp nát (score = {})!", p_pepe.raw_score);

        // 4C. matrix.directional_force[i] = NaN tường minh -> PHẢI VETO (không bị fallback nuốt thành 0.0)
        let mut matrix_nan = MarketMatrixV3::default();
        matrix_nan.directional_force = Arc::new(vec![f64::NAN; len]);
        assert!(
            ReversalScanner.scan(&tick, &sensors, &matrix_nan, &config).is_none(),
            "ClimaxReversal PHẢI VETO khi directional_force là NaN tường minh!"
        );

        // 4D. Sửa bug ngược logic max_adverse_force = 0.0 -> phải chặn lực âm -0.05 (không tự nhảy lên 0.40)
        let mut cfg_strict = HeliosConfigV3::default();
        cfg_strict.tactical_sniper.reversal.max_adverse_force = 0.0;
        let mut matrix_neg = MarketMatrixV3::default();
        matrix_neg.directional_force = Arc::new(vec![-0.05; len]);
        assert!(
            ReversalScanner.scan(&tick, &sensors, &matrix_neg, &cfg_strict).is_none(),
            "max_adverse_force = 0.0 PHẢI chặn mọi lực định hướng ngược chiều!"
        );

        // 4E. Nến chết volume = 0 trên sàn đang hoạt động (vol_sma = 1000 > 0) -> PHẢI VETO
        let mut dead_vols = vec![1000.0; len];
        dead_vols[i] = 0.0;
        let dv_dead = DataView::new(RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(dead_vols),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        });
        let mut act_dead = SmallVec::new();
        let tick_dead = TickContext {
            i, equity: 1000.0, data_view: &dv_dead, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act_dead, position: Position::default(),
        };
        assert!(
            ReversalScanner.scan(&tick_dead, &sensors, &matrix, &config).is_none(),
            "ClimaxReversal PHẢI VETO nến chết volume = 0 trên sàn có thanh khoản!"
        );
    }

    /// 🛡️ Chặng 2D — Test 5: Ngưỡng R:R thích nghi qua DNA (0.50..2.50, không còn hardcode 1.20)
    #[test]
    fn test_reversal_adaptive_min_rr_ratio_dna() {
        let len = 50;
        let i = len - 1;
        // Close = 1995, Low = 1950, ATR = 10, buffer = 5 -> SL = 1945 -> sl_dist = 50
        // KAMA = 2045 -> tp_dist = 50 -> R:R thực tế = 1.00
        let dv = DataView::new(RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(vec![2000.0; len]),
            low: Arc::new(vec![1950.0; len]),
            close: Arc::new(vec![1995.0; len]),
            volume: Arc::new(vec![2000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        });
        let im = IndicatorManager::new();
        let mut act = SmallVec::new();
        let tr = Vec::new();
        let tick = TickContext {
            i, equity: 1000.0, data_view: &dv, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act, position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = Arc::new(vec![-2.5; len]);
        sensors.kama_reversal = Arc::new(vec![2045.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.kama_reversal_atr = Arc::new(vec![10.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);

        // 5A: DNA đặt min_rr_ratio = 0.80 -> Proposal phải mang min_rr_ratio = Some(0.80) & sl_anchor = Some(1950.0)
        // TODO(Wave 2C): Kiểm định VETO R:R (0.80 PASS vs 1.50 VETO) được chuyển sang tests/arbiter sau InitialSlResolver.
        let mut cfg_low = HeliosConfigV3::default();
        cfg_low.tactical_sniper.reversal.min_rr_ratio = 0.80;
        let p_low = ReversalScanner
            .scan(&tick, &sensors, &matrix, &cfg_low)
            .expect("Scanner trả Proposal kèm sl_anchor & min_rr_ratio = 0.80!");
        assert_eq!(p_low.sl_anchor, Some(1950.0));
        assert_eq!(p_low.suggested_tp, Some(2045.0));
        assert_eq!(p_low.min_rr_ratio, Some(0.80));

        // 5B: DNA đặt min_rr_ratio = 1.50 -> Proposal phải truyền đúng min_rr_ratio = Some(1.50) để Arbiter kiểm sau InitialSlResolver
        let mut cfg_high = HeliosConfigV3::default();
        cfg_high.tactical_sniper.reversal.min_rr_ratio = 1.50;
        let p_high = ReversalScanner
            .scan(&tick, &sensors, &matrix, &cfg_high)
            .expect("Scanner trả Proposal kèm sl_anchor & min_rr_ratio = 1.50!");
        assert_eq!(p_high.sl_anchor, Some(1950.0));
        assert_eq!(p_high.suggested_tp, Some(2045.0));
        assert_eq!(p_high.min_rr_ratio, Some(1.50));
    }

    #[test]
    fn test_reversal_rr_hurdle_gate() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::TacticalScanner;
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

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = std::sync::Arc::new(vec![-3.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![20.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

        let config = HeliosConfigV3::default();

        // 1. Kịch bản A: KAMA Midline gần (2040.0) -> Scanner vẫn xuất Proposal kèm sl_anchor & min_rr_ratio = Some(1.20)
        // TODO(Wave 2C): Kiểm định RiskRewardVeto khi R:R < min_rr_ratio được chuyển sang tests/arbiter sau InitialSlResolver.
        sensors.kama_reversal = std::sync::Arc::new(vec![2040.0; len]);
        let matrix_low_rr = MarketMatrixV3::from_sensors(&config, &sensors);
        let prop_low_rr = ReversalScanner
            .scan(&tick, &sensors, &matrix_low_rr, &config)
            .expect("Scanner trả Proposal kèm sl_anchor & min_rr_ratio để Arbiter kiểm R:R sau InitialSlResolver!");
        assert_eq!(prop_low_rr.sl_anchor, Some(1950.0));
        assert_eq!(prop_low_rr.suggested_tp, Some(2040.0));
        assert_eq!(prop_low_rr.min_rr_ratio, Some(config.tactical_sniper.reversal.min_rr_ratio));

        // 2. Kịch bản B: KAMA Midline đủ xa (2070.0) -> Phê duyệt với suggested_tp = Some(2070.0)
        sensors.kama_reversal = std::sync::Arc::new(vec![2070.0; len]);
        let matrix_good_rr = MarketMatrixV3::from_sensors(&config, &sensors);
        let prop_good_rr = ReversalScanner
            .scan(&tick, &sensors, &matrix_good_rr, &config)
            .expect("ReversalScanner PHẢI phê duyệt khi KAMA ở 2070.0!");
        assert_eq!(prop_good_rr.sl_anchor, Some(1950.0));
        assert_eq!(prop_good_rr.suggested_tp, Some(2070.0));
        assert_eq!(prop_good_rr.min_rr_ratio, Some(config.tactical_sniper.reversal.min_rr_ratio));
    }

    #[test]
    fn test_reversal_dual_bar_confirmation() {
        use helios::scanners::reversal::ReversalScanner;
        use helios::arbiter::TacticalScanner;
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
            base_bar_ns: 60_000_000_000,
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
        sensors.z_score_reversal = std::sync::Arc::new(vec![-3.0; len]);
        sensors.kama_reversal = std::sync::Arc::new(vec![2100.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![15.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![15.0; len]);
        sensors.kama_reversal_atr = std::sync::Arc::new(vec![15.0; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.pdi = std::sync::Arc::new(vec![20.0; len]);
        sensors.mdi = std::sync::Arc::new(vec![20.0; len]);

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
            base_bar_ns: 60_000_000_000,
        };
        let data_view_spring = DataView::new(raw_cache_spring);
        let tick_spring = ferro_trade::strategy::TickContext {
            i, equity: 1000.0, data_view: &data_view_spring, indicator_manager: &indicator_manager,
            trades: &trades, last_closed_trade: None, actions: &mut actions, position: Position::default(),
        };

        let prop_spring = ReversalScanner.scan(&tick_spring, &sensors, &matrix, &config);
        assert!(prop_spring.is_some(), "ReversalScanner PHẢI phê duyệt khi nến Wyckoff Spring giữ đáy và đóng vượt điểm giữa nến trước!");
    }

    /// 🛡️ Tiểu chặng 5C-1 (5C1-Clean) — Test 1: Chặn Slow Bleed (#27, #28), duyệt 2-Bar Climax Reversal & công bằng Forex
    #[test]
    fn test_reversal_5c1_blocks_slow_bleed_and_allows_two_bar_climax() {
        let len = 50;
        let i = len - 1;
        let im = IndicatorManager::new();
        let tr = Vec::new();

        // ATR(5m) = 2.74 -> base_equiv_atr(1m) = 2.74 / sqrt(5) ≈ 1.2254; kama_equiv_atr(15m) = 2.74 * sqrt(3) ≈ 4.7458
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.reversal.z_score_threshold = 2.00;
        config.tactical_sniper.reversal.min_reversal_displacement = 1.50;
        config.tactical_sniper.reversal.min_climax_range_atr = 1.60;
        config.tactical_sniper.reversal.climax_vol_z_threshold = 1.50;
        config.tactical_sniper.reversal.min_reversal_clv = 0.20;
        config.tactical_sniper.reversal.min_rr_ratio = 1.00;

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = Arc::new(vec![-4.10; len]);
        sensors.kama_reversal = Arc::new(vec![1672.0; len]); // disp = 12.0 / 4.7458 = 2.53 >= 1.50
        sensors.atr_sl = Arc::new(vec![2.74; len]);
        sensors.atr_signal = Arc::new(vec![2.74; len]);
        sensors.kama_reversal_atr = Arc::new(vec![2.74; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![-0.01; len]);

        let run_case = |r_prev: f64, r_curr: f64, v_prev: f64, v_curr: f64, s: &HeliosSensors| -> Option<Proposal> {
            let mut opens = vec![1660.0; len];
            let mut highs = vec![1661.0; len];
            let mut lows = vec![1659.0; len];
            let mut closes = vec![1660.0; len];
            let mut vols = vec![1000.0; len];
            // Nến i-1 giảm biên r_prev
            opens[i - 1] = 1658.5 + r_prev;
            highs[i - 1] = 1658.5 + r_prev;
            lows[i - 1] = 1658.5;
            closes[i - 1] = 1658.7;
            vols[i - 1] = v_prev;
            // Nến i bật xanh đóng đỉnh (CLV = +1.0) biên r_curr
            opens[i] = 1660.0 - r_curr;
            lows[i] = 1660.0 - r_curr;
            highs[i] = 1660.0;
            closes[i] = 1660.0;
            vols[i] = v_curr;

            let dv = DataView::new(RawDataCache {
                datetime: Arc::new(vec![0i64; len]),
                open: Arc::new(opens),
                high: Arc::new(highs),
                low: Arc::new(lows),
                close: Arc::new(closes),
                volume: Arc::new(vols),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            });
            let mut act = SmallVec::new();
            let tick = TickContext {
                i, equity: 1000.0, data_view: &dv, indicator_manager: &im,
                trades: &tr, last_closed_trade: None, actions: &mut act, position: Position::default(),
            };
            ReversalScanner.scan(&tick, s, &matrix, &config)
        };

        // 1A. Ca Slow Bleed (#28): cả 2 nến biên bé 1.61 & 1.71 -> peak_range_atr = 1.395 < 1.60 dù Vol = 1.84x -> PHẢI VETO!
        assert!(
            run_case(1.61, 1.71, 1840.0, 830.0, &sensors).is_none(),
            "5C1-Clean PHẢI chặn Slow Bleed (#28) khi cả 2 nến đều biên nhỏ (< min_climax_range_atr)!"
        );

        // 1B. Ca thiếu Volume Climax (#27): biên lớn 2.90 nhưng vol_z = 0.4 < 1.50 -> PHẢI VETO!
        let mut s_low_vol = sensors.clone();
        s_low_vol.vol_z_score = Arc::new(vec![0.4; len]);
        assert!(
            run_case(2.90, 1.62, 500.0, 950.0, &s_low_vol).is_none(),
            "5C1-Clean PHẢI chặn ca thiếu Volume Climax (#27) trên sàn có thanh khoản!"
        );

        // 1C. Ca 2-Bar Climax Reversal kinh điển: i-1 xả lớn 3.80 & vol_z = 3.0, i cạn cung biên nhỏ 1.05 & vol = 900, CLV = +1.0 -> PHẢI DUYỆT!
        let mut s_two_bar = sensors.clone();
        let mut vz_two = vec![0.0; len];
        vz_two[i - 1] = 3.0;
        s_two_bar.vol_z_score = Arc::new(vz_two);
        let p_two_bar = run_case(3.80, 1.05, 3000.0, 900.0, &s_two_bar);
        assert!(
            p_two_bar.is_some(),
            "5C1-Clean PHẢI DUYỆT cú đảo chiều 2 pha (i-1 xả cao trào lớn, i cạn cung xác nhận)!"
        );

        // 1D. Forex 0-volume (vol_sma = 0): vẫn chặn Slow Bleed biên bé (1.39x < 1.60), và DUYỆT khi biên cao trào (3.10x >= 1.60)!
        let mut s_forex = sensors.clone();
        s_forex.vol_sma = Arc::new(vec![0.0; len]);
        assert!(
            run_case(1.61, 1.71, 0.0, 0.0, &s_forex).is_none(),
            "Forex (vol_sma = 0) vẫn phải chặn Slow Bleed biên bé (< min_climax_range_atr)!"
        );
        assert!(
            run_case(3.80, 1.05, 0.0, 0.0, &s_forex).is_some(),
            "Forex (vol_sma = 0) PHẢI DUYỆT khi biên độ cụm 2 nến đạt cao trào (>= min_climax_range_atr)!"
        );
    }

    /// 🛡️ Tiểu chặng 5C-1 (5C1-Clean) — Test 2: Bất biến đa khung (KAMA/ATR) & Xóa bug CLV = 1.0 triệt tiêu Volume
    #[test]
    fn test_reversal_5c1_scale_invariance_across_kama_and_atr_timeframes() {
        use ferro_trade::data::Timeframe;

        let len = 50;
        let i = len - 1;
        let im = IndicatorManager::new();
        let tr = Vec::new();

        let make_dv = |vol: f64| {
            DataView::new(RawDataCache {
                datetime: Arc::new(vec![0i64; len]),
                open: Arc::new(vec![1980.0; len]),
                high: Arc::new(vec![2000.0; len]),
                low: Arc::new(vec![1980.0; len]),
                close: Arc::new(vec![2000.0; len]), // CLV = +1.00 tuyệt đối! Range = 20.0
                volume: Arc::new(vec![vol; len]),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            })
        };

        // 2A. Xác minh kama_equiv_atr chặn lỗi phóng đại 15.5x khi KAMA(4h) ghép ATR(1m):
        // ATR(1m) = 5.0 -> kama_equiv_atr(4h) = 5.0 * sqrt(240) ≈ 77.46
        // |close - kama| = 80.0 -> công thức cũ: 80/5 = 16.0 (lọt!), công thức 5C1-Clean: 80/77.46 = 1.03 < 1.50 -> VETO!
        let mut cfg_4h = HeliosConfigV3::default();
        cfg_4h.indicators.macro_timeframe = Timeframe::T4h;
        cfg_4h.indicators.atr_signal.timeframe = Timeframe::T1m;
        cfg_4h.tactical_sniper.reversal.min_reversal_displacement = 1.50;

        let mut s_4h = HeliosSensors::default();
        s_4h.z_score_reversal = Arc::new(vec![-3.0; len]);
        s_4h.kama_reversal = Arc::new(vec![2080.0; len]);
        s_4h.atr_sl = Arc::new(vec![5.0; len]);
        s_4h.atr_signal = Arc::new(vec![5.0; len]);
        // [H-V3-20]: kama_reversal_atr tính trực tiếp trên macro_timeframe (4h -> 5.0 * sqrt(240) ≈ 77.46)
        s_4h.kama_reversal_atr = Arc::new(vec![5.0 * 240.0_f64.sqrt(); len]);
        s_4h.vol_sma = Arc::new(vec![1000.0; len]);
        s_4h.vol_z_score = Arc::new(vec![3.5; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);

        let dv_high_vol = make_dv(3500.0);
        let mut act1 = SmallVec::new();
        let tick_high = TickContext {
            i, equity: 1000.0, data_view: &dv_high_vol, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act1, position: Position::default(),
        };
        assert!(
            ReversalScanner.scan(&tick_high, &s_4h, &matrix, &cfg_4h).is_none(),
            "KAMA(4h) + ATR(1m) với disp = 1.03 kama_equiv_atr < 1.50 PHẢI bị VETO (hết phóng đại 15.5x)!"
        );

        // 2B. Xác minh bất biến atr.timeframe (ATR(1m)=5.0 vs ATR(5m)=5.0*sqrt(5)) cho cùng raw_score 100%
        let mut cfg_1m = HeliosConfigV3::default();
        cfg_1m.indicators.macro_timeframe = Timeframe::T15m;
        cfg_1m.indicators.atr_signal.timeframe = Timeframe::T1m;
        cfg_1m.tactical_sniper.reversal.min_rr_ratio = 0.50;

        let mut cfg_5m = cfg_1m.clone();
        cfg_5m.indicators.atr_signal.timeframe = Timeframe::T5m;

        let mut s_1m = s_4h.clone();
        s_1m.kama_reversal = Arc::new(vec![2060.0; len]);
        s_1m.kama_reversal_atr = Arc::new(vec![5.0 * 15.0_f64.sqrt(); len]);
        s_1m.atr_sl = Arc::new(vec![5.0; len]);
        s_1m.atr_signal = Arc::new(vec![5.0; len]);

        let mut s_5m = s_1m.clone();
        s_5m.atr_sl = Arc::new(vec![5.0 * 5.0_f64.sqrt(); len]);
        s_5m.atr_signal = Arc::new(vec![5.0 * 5.0_f64.sqrt(); len]);

        let p_1m = ReversalScanner.scan(&tick_high, &s_1m, &matrix, &cfg_1m).expect("ATR(1m) PASS!");
        let p_5m = ReversalScanner.scan(&tick_high, &s_5m, &matrix, &cfg_5m).expect("ATR(5m) PASS!");
        assert!(
            (p_1m.raw_score - p_5m.raw_score).abs() < 1e-12,
            "raw_score phải bất biến 100% giữa ATR(1m)={} và ATR(5m)={} khi scale theo sqrt(5)!",
            p_1m.raw_score,
            p_5m.raw_score
        );

        // 2C. Xác minh XÓA BUG CLV = 1.0 triệt tiêu Volume: tại CLV = +1.00, vol_z = 3.5 PHẢI cao điểm hơn vol_z = 1.7!
        let mut s_low_vol = s_1m.clone();
        s_low_vol.vol_z_score = Arc::new(vec![1.7; len]);
        let dv_low_climax = make_dv(1600.0);
        let mut act2 = SmallVec::new();
        let tick_low = TickContext {
            i, equity: 1000.0, data_view: &dv_low_climax, indicator_manager: &im,
            trades: &tr, last_closed_trade: None, actions: &mut act2, position: Position::default(),
        };
        let p_low_vol = ReversalScanner.scan(&tick_low, &s_low_vol, &matrix, &cfg_1m).expect("Vol_Z 1.7 PASS!");
        assert!(
            p_1m.raw_score > p_low_vol.raw_score,
            "Tại CLV = +1.00, Vol 3.5x ({}) PHẢI cao điểm hơn Vol 1.6x ({}) (không còn bị (1-f_conv)=0 triệt tiêu)!",
            p_1m.raw_score,
            p_low_vol.raw_score
        );
    }

    #[test]
    fn test_reversal_h_v3_21_reg_clv_blocks_one_tick_noise_candle() {
        // [H-V3-21]: Nến i-1 xả cao trào lớn (range = 25.0 >= 1.6 * 10.0), nhưng nến i là nến rác 1-tick
        // (range = 0.5, raw CLV = +1.00). Với RegCLV có sàn base_equiv_atr_signal = 10.0:
        // RegCLV = 0.5 / 10.0 = 0.05 < min_reversal_clv (0.20) -> PHẢI bị VETO!
        let len = 50;
        let i = len - 1;
        let mut opens = vec![1980.0; len];
        let mut highs = vec![1985.0; len];
        let mut lows = vec![1975.0; len];
        let mut closes = vec![1980.0; len];
        // Nến i-1 xả lớn
        highs[i - 1] = 2000.0;
        lows[i - 1] = 1975.0;
        closes[i - 1] = 1976.0;
        // Nến i rác 1-tick: raw CLV = +1.00 nhưng range = 0.5 << base_equiv_atr (10.0)
        opens[i] = 1976.0;
        lows[i] = 1976.0;
        highs[i] = 1976.5;
        closes[i] = 1976.5;

        let dv = DataView::new(RawDataCache::from_vectors(
            vec![0i64; len],
            opens,
            highs,
            lows,
            closes,
            vec![2000.0; len],
        ));
        let im = IndicatorManager::new();
        let mut act = SmallVec::new();
        let tr = Vec::new();
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &tr,
            last_closed_trade: None,
            actions: &mut act,
            position: Position::default(),
        };

        let mut cfg = HeliosConfigV3::default();
        cfg.indicators.atr_signal.timeframe = ferro_trade::data::Timeframe::T1m;
        cfg.tactical_sniper.reversal.min_reversal_clv = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.z_score_reversal = Arc::new(vec![-3.0; len]);
        sensors.kama_reversal = Arc::new(vec![2080.0; len]);
        sensors.kama_reversal_atr = Arc::new(vec![15.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        sensors.vol_z_score = Arc::new(vec![3.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);

        assert!(
            ReversalScanner.scan(&tick, &sensors, &matrix, &cfg).is_none(),
            "[H-V3-21] RegCLV PHẢI chặn nến rác 1-tick có raw CLV = +1.00 nhưng RegCLV = 0.05 < 0.20!"
        );
    }
}
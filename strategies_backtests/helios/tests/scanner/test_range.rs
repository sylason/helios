
#[cfg(test)]
#[allow(unused_imports)]
mod tests {
    fn default_range_test_config() -> HeliosConfigV3 {
        let mut cfg = HeliosConfigV3::default();
        // Các unit test mock du?i dây dùng n?n nh?y cóc t?ng h?p (50 di?m/n?n); nâng ngu?ng shock d? cô l?p t?ng ki?m d?nh
        cfg.indicators.atr_signal.timeframe = ferro_trade::data::Timeframe::T1m;
        cfg.tactical_sniper.range.box_shock_atr_threshold = 10.0;
        cfg
    }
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
    use helios::scanners::range_osc::RangeOscScanner;

    fn setup_mock_tick(
        opens: Vec<f64>,
        highs: Vec<f64>,
        lows: Vec<f64>,
        closes: Vec<f64>,
        _i: usize,
    ) -> (DataView, IndicatorManager, SmallVec<[Action; 4]>, Vec<Trade>) {
        let len = opens.len();
        let cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![100.0; len]),
            custom_columns: std::collections::HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv = DataView::new(cache);
        let im = IndicatorManager::new();
        let act = SmallVec::new();
        let tr = Vec::new();
        (dv, im, act, tr)
    }

    #[test]
    fn test_range_bound_approves_rebound_at_val() {
        let len = 50;
        let i = len - 1;
        // Há»™p cáº¥u trÃºc: VAH = 2100.0, VAL = 2000.0, POC = 2050.0 (box_height = 100.0 >= 2.0 * atr)
        let mut opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        
        // Thiáº¿t láº­p cá»±c trá»‹ trong cá»­a sá»• 40 náº¿n:
        highs[10] = 2100.0; lows[10] = 2090.0; // VAH
        lows[15] = 2000.0; highs[15] = 2010.0; // VAL

        // Náº¿n hiá»‡n táº¡i: náº£y táº¡i sÃ n VAL (Close = 2012 -> delta_norm = (2012 - 2050)/50 = -0.76 <= -0.70)
        // Lá»±c náº¿n CLV: High = 2015, Low = 2000, Close = 2012 -> CLV = (4024 - 2015 - 2000) / 15 = 9 / 15 = +0.60 >= 0.35
        opens[i] = 2002.0;
        highs[i] = 2015.0;
        lows[i] = 2000.0;
        closes[i] = 2012.0;

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // box_height 100.0 >= 2 * 10.0
        sensors.atr_signal = Arc::new(vec![10.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]); // Pháº³ng
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHáº¢I duyá»‡t Proposal Long táº¡i sÃ n VAL khi cÃ³ lá»±c náº£y CLV");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert_eq!(p.suggested_tp, Some(2100.0), "TP Long pháº£i hÆ°á»›ng vá» biÃªn trÃªn VAH");
    }

    #[test]
    fn test_range_bound_approves_rebound_at_vah() {
        let len = 50;
        let i = len - 1;
        let mut opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0; // VAH
        lows[15] = 2000.0; highs[15] = 2010.0; // VAL

        // Náº¿n hiá»‡n táº¡i: náº£y táº¡i tráº§n VAH (Close = 2088 -> delta_norm = (2088 - 2050)/50 = +0.76 >= 0.70)
        // Lá»±c náº¿n CLV: High = 2100, Low = 2085, Close = 2088 -> CLV = (4176 - 2100 - 2085) / 15 = -9 / 15 = -0.60 <= -0.35
        opens[i] = 2098.0;
        highs[i] = 2100.0;
        lows[i] = 2085.0;
        closes[i] = 2088.0;

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHáº¢I duyá»‡t Proposal Short táº¡i tráº§n VAH khi cÃ³ lá»±c Ä‘Ã¨ CLV");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Short);
        assert_eq!(p.suggested_tp, Some(2000.0), "TP Short pháº£i hÆ°á»›ng vá» biÃªn dÆ°á»›i VAL");
    }

    #[test]
    fn test_range_bound_vetoes_dead_zone_near_poc() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0; // VAH
        lows[15] = 2000.0; highs[15] = 2010.0; // VAL

        // GiÃ¡ lÆ¡ lá»­ng táº¡i 2045 (delta_norm = (2045 - 2050)/50 = -0.10, |delta_norm| < 0.50)
        closes[i] = 2045.0;

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let matrix = MarketMatrixV3::default();

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeBound PHáº¢I VETO khi giÃ¡ lÆ¡ lá»­ng trong Dead Zone 50% quanh POC!");
    }

    #[test]
    fn test_range_bound_vetoes_sub_frictional_micro_box() {
        let len = 50;
        let i = len - 1;
        // Há»™p quÃ¡ háº¹p: VAH = 2010, VAL = 2000 -> box_height = 10.0 < 2.0 * ATR (20.0)
        let opens = vec![2005.0; len];
        let mut highs = vec![2010.0; len];
        let mut lows = vec![2000.0; len];
        let mut closes = vec![2005.0; len];
        highs[10] = 2010.0;
        lows[15] = 2000.0;

        closes[i] = 2002.0;

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // 2 * ATR = 20.0 > box_height (10.0)
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let matrix = MarketMatrixV3::default();

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeBound PHáº¢I VETO khi chiá»u cao há»™p nhá» hÆ¡n sÃ n chi phÃ­ 2.0 ATR!");
    }

    #[test]
    fn test_range_bound_spring_liquidity_sweep_reentry() {
        let len = 50;
        let i = len - 1;
        // Há»™p: VAH = 2100, VAL = 2000, POC = 2050 (BoxHeight = 100 >= 2 * ATR)
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Ká»‹ch báº£n 1: QuÃ©t thanh khoáº£n dÆ°á»›i VAL (Low = 1992 < 2000) rá»“i rÃºt chÃ¢n máº¡nh vÃ o há»™p
        // Close = 2022 -> delta_norm = -0.56 (náº±m trong [-0.70, -0.50]), CLV = +0.714, R:R = 2.36 >= 1.50
        highs[i] = 2027.0;
        lows[i] = 1992.0;
        closes[i] = 2022.0;

        let (dv, im, mut act, tr) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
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

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHáº¢I duyá»‡t cÃº quÃ©t thanh khoáº£n rÃºt chÃ¢n máº¡nh vÃ o vÃ¹ng [-0.70, -0.50]!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert_eq!(p.suggested_tp, Some(2100.0));
        assert_eq!(p.sl_anchor, Some(1992.0), "sl_anchor pháº£i neo táº¡i Ä‘Ã¡y rÃ¢u quÃ©t 1992.0");
        assert_eq!(p.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));

        // Ká»‹ch báº£n 2: Náº¿n Ä‘Ã¢m thá»§ng Ä‘Ã³ng ngoÃ i há»™p (Close = 1998 < VAL 2000) -> VETO!
        closes[i] = 1998.0;
        let (dv_brk, im_brk, mut act_brk, tr_brk) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick_brk = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_brk,
            indicator_manager: &im_brk,
            trades: &tr_brk,
            last_closed_trade: None,
            actions: &mut act_brk,
            position: Position::default(),
        };
        assert!(RangeOscScanner.scan(&tick_brk, &sensors, &matrix, &config).is_none(), "Pháº£i VETO khi náº¿n Ä‘Ã³ng ngoÃ i há»™p (Close < VAL)!");

        // Ká»‹ch báº£n 3: RÃ¢u quÃ©t quÃ¡ sÃ¢u (Low = 1940) -> Scanner xuáº¥t sl_anchor = Some(1940.0) & min_rr_ratio = Some(1.50).
        // TODO(Wave 2C): Kiá»ƒm Ä‘á»‹nh VETO R:R < 1.50 Ä‘Æ°á»£c chuyá»ƒn sang tests/arbiter sau InitialSlResolver.
        lows[i] = 1940.0;
        closes[i] = 2022.0;
        let (dv_deep, im_deep, mut act_deep, tr_deep) = setup_mock_tick(opens, highs, lows, closes, i);
        let tick_deep = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_deep,
            indicator_manager: &im_deep,
            trades: &tr_deep,
            last_closed_trade: None,
            actions: &mut act_deep,
            position: Position::default(),
        };
        let p_deep = RangeOscScanner
            .scan(&tick_deep, &sensors, &matrix, &config)
            .expect("RangeOscScanner tráº£ Proposal kÃ¨m sl_anchor & min_rr_ratio Ä‘á»ƒ Arbiter kiá»ƒm R:R sau InitialSlResolver");
        assert_eq!(p_deep.sl_anchor, Some(1940.0));
        assert_eq!(p_deep.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));
    }

    #[test]
    fn test_range_bound_upthrust_reentry() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Ká»‹ch báº£n 1: QuÃ©t thanh khoáº£n trÃªn VAH (High = 2108 > 2100) rá»“i Ä‘Ã³ng cá»­a rÃºt chÃ¢n vÃ o há»™p
        // Close = 2078 -> delta_norm = +0.56, CLV = -0.714, R:R = 2.36 >= 1.50
        highs[i] = 2108.0;
        lows[i] = 2073.0;
        closes[i] = 2078.0;

        let (dv, im, mut act, tr) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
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

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHáº¢I duyá»‡t cÃº quÃ©t thanh khoáº£n tráº§n VAH rÃºt chÃ¢n vÃ o vÃ¹ng [0.50, 0.70]!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Short);
        assert_eq!(p.suggested_tp, Some(2000.0));
        assert_eq!(p.sl_anchor, Some(2108.0), "sl_anchor pháº£i neo táº¡i Ä‘á»‰nh rÃ¢u quÃ©t 2108.0");
        assert_eq!(p.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));

        // Ká»‹ch báº£n 2: Náº¿n Ä‘Ã³ng ngoÃ i há»™p trÃªn VAH (Close = 2102 > 2100) -> VETO!
        closes[i] = 2102.0;
        let (dv_brk, im_brk, mut act_brk, tr_brk) = setup_mock_tick(opens, highs, lows, closes, i);
        let tick_brk = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_brk,
            indicator_manager: &im_brk,
            trades: &tr_brk,
            last_closed_trade: None,
            actions: &mut act_brk,
            position: Position::default(),
        };
        assert!(RangeOscScanner.scan(&tick_brk, &sensors, &matrix, &config).is_none(), "Pháº£i VETO khi náº¿n Ä‘Ã³ng vÆ°á»£t ngoÃ i Ä‘á»‰nh VAH!");
    }

    #[test]
    fn test_range_bound_targets_opposite_boundary_rr_ge_1_5() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        // Thiáº¿t láº­p há»™p cáº¥u trÃºc 40 náº¿n: VAL = 2000.0, VAH = 2100.0, POC = 2050.0
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        // Ká»ŠCH Báº¢N 1 (LONG): Cháº¡m biÃªn dÆ°á»›i VAL náº£y lÃªn -> TP pháº£i lÃ  VAH (2100.0) vÃ  R:R >= 1.50
        // Close = 2017 -> delta_norm = -0.66, CLV = +0.60
        lows[i] = 2005.0;
        highs[i] = 2020.0;
        closes[i] = 2017.0;
        let (dv_l, im_l, mut act_l, tr_l) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick_l = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_l,
            indicator_manager: &im_l,
            trades: &tr_l,
            last_closed_trade: None,
            actions: &mut act_l,
            position: Position::default(),
        };
        let prop_l = RangeOscScanner.scan(&tick_l, &sensors, &matrix, &config);
        assert!(prop_l.is_some(), "Long há»£p lá»‡ pháº£i Ä‘Æ°á»£c duyá»‡t");
        let p_l = prop_l.unwrap();
        assert_eq!(p_l.signal_type, SignalType::Long);
        assert_eq!(p_l.suggested_tp, Some(2100.0), "TP cá»§a Long PHáº¢I lÃ  biÃªn trÃªn VAH (2100.0)!");
        assert_eq!(p_l.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));
        let sl_l = p_l.sl_anchor.unwrap();
        assert_eq!(sl_l, 2000.0);
        let rr_l = (2100.0 - 2017.0) / (2017.0 - sl_l);
        assert!(rr_l >= 1.50, "R:R cáº¥u trÃºc cá»§a Long ({:.2}) pháº£i >= 1.50", rr_l);

        // Ká»ŠCH Báº¢N 2 (SHORT): Cháº¡m biÃªn trÃªn VAH dá»™i xuá»‘ng -> TP pháº£i lÃ  VAL (2000.0) vÃ  R:R >= 1.50
        // Close = 2083 -> delta_norm = +0.66, CLV = -0.60
        lows[i] = 2080.0;
        highs[i] = 2095.0;
        closes[i] = 2083.0;
        let (dv_s, im_s, mut act_s, tr_s) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick_s = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_s,
            indicator_manager: &im_s,
            trades: &tr_s,
            last_closed_trade: None,
            actions: &mut act_s,
            position: Position::default(),
        };
        let prop_s = RangeOscScanner.scan(&tick_s, &sensors, &matrix, &config);
        assert!(prop_s.is_some(), "Short há»£p lá»‡ pháº£i Ä‘Æ°á»£c duyá»‡t");
        let p_s = prop_s.unwrap();
        assert_eq!(p_s.signal_type, SignalType::Short);
        assert_eq!(p_s.suggested_tp, Some(2000.0), "TP cá»§a Short PHáº¢I lÃ  biÃªn dÆ°á»›i VAL (2000.0)!");
        assert_eq!(p_s.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));
        let sl_s = p_s.sl_anchor.unwrap();
        assert_eq!(sl_s, 2100.0);
        let rr_s = (2083.0 - 2000.0) / (sl_s - 2083.0);
        assert!(rr_s >= 1.50, "R:R cáº¥u trÃºc cá»§a Short ({:.2}) pháº£i >= 1.50", rr_s);

        // Ká»ŠCH Báº¢N 3: R:R < 1.50 do SL quÃ¡ xa (Low = 1965) -> Scanner xuáº¥t sl_anchor & min_rr_ratio = Some(1.50);
        // TODO(Wave 2C): Kiá»ƒm Ä‘á»‹nh VETO R:R < 1.50 Ä‘Æ°á»£c chuyá»ƒn sang tests/arbiter sau InitialSlResolver.
        lows[i] = 1965.0;
        highs[i] = 2026.0;
        closes[i] = 2024.0;
        let (dv_bad, im_bad, mut act_bad, tr_bad) = setup_mock_tick(opens, highs, lows, closes, i);
        let tick_bad = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_bad,
            indicator_manager: &im_bad,
            trades: &tr_bad,
            last_closed_trade: None,
            actions: &mut act_bad,
            position: Position::default(),
        };
        let p_bad = RangeOscScanner
            .scan(&tick_bad, &sensors, &matrix, &config)
            .expect("RangeOscScanner tráº£ Proposal kÃ¨m sl_anchor & min_rr_ratio Ä‘á»ƒ Arbiter kiá»ƒm R:R sau InitialSlResolver");
        assert_eq!(p_bad.sl_anchor, Some(1965.0));
        assert_eq!(p_bad.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));
    }

    /// ðŸ›¡ï¸ Cháº·ng 2C â€” Test 1: TÃ¡ch biá»‡t bá»‘i cáº£nh khá»i AbsorptionScout báº±ng `max_squeeze_intensity`
    #[test]
    fn test_range_vetoes_when_market_squeezed() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        // Há»™p chuáº©n: VAH = 2100, VAL = 2000, POC = 2050 (Ä‘Ã£ há»“i vá» POC táº¡i cÃ¡c náº¿n sau idx 15)
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;
        lows[i] = 2002.0;
        highs[i] = 2015.0;
        closes[i] = 2012.0; // CLV = +0.54, delta_norm = -0.76

        let config = default_range_test_config(); // max_squeeze_intensity = 0.65
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        // 1A: Thá»‹ trÆ°á»ng Ä‘ang nÃ©n cháº·t (squeeze = 0.80 > 0.65) -> PHáº¢I rÃºt lui nhÆ°á»ng AbsorptionScout
        let mut matrix_squeezed = MarketMatrixV3::default();
        matrix_squeezed.directional_force = Arc::new(vec![0.0; len]);
        matrix_squeezed.squeeze_intensity = Arc::new(vec![0.80; len]);
        assert!(
            RangeOscScanner.scan(&tick, &sensors, &matrix_squeezed, &config).is_none(),
            "RangeOscillator PHáº¢I VETO khi thá»‹ trÆ°á»ng Ä‘ang nÃ©n cháº·t (squeeze > max_squeeze_intensity)!"
        );

        // 1B: Cáº£m biáº¿n squeeze tráº£ NaN -> PHáº¢I tá»« chá»‘i an toÃ n
        let mut matrix_nan = MarketMatrixV3::default();
        matrix_nan.directional_force = Arc::new(vec![0.0; len]);
        matrix_nan.squeeze_intensity = Arc::new(vec![f64::NAN; len]);
        assert!(
            RangeOscScanner.scan(&tick, &sensors, &matrix_nan, &config).is_none(),
            "RangeOscillator PHáº¢I VETO khi squeeze_intensity lÃ  NaN!"
        );

        // 1C: Thá»‹ trÆ°á»ng Ä‘i ngang thoÃ¡ng (squeeze = 0.40 <= 0.65) -> PHáº¢I DUYá»†T Long
        let mut matrix_open = MarketMatrixV3::default();
        matrix_open.directional_force = Arc::new(vec![0.0; len]);
        matrix_open.squeeze_intensity = Arc::new(vec![0.40; len]);
        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix_open, &config);
        assert!(prop.is_some(), "RangeOscillator PHáº¢I DUYá»†T khi há»™p má»Ÿ thoÃ¡ng (squeeze <= max_squeeze_intensity)!");
        assert_eq!(prop.unwrap().signal_type, SignalType::Long);
    }

    /// ðŸ›¡ï¸ Cháº·ng 2C â€” Test 2: Cháº·n xu hÆ°á»›ng cáº§u thang 1 chiá»u (khÃ´ng cÃ³ báº±ng chá»©ng há»“i vá» trá»¥c POC)
    #[test]
    fn test_range_vetoes_monotonic_staircase_without_poc_recovery() {
        let len = 50;
        let i = len - 1;
        let mut opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];

        // GiÃ¡ trÆ°á»£t dáº§n má»™t chiá»u tá»« 2100 xuá»‘ng 2000 (cáº§u thang Ä‘i xuá»‘ng), KHÃ”NG BAO GIá»œ há»“i láº¡i POC = 2050 sau khi cháº¡m Ä‘Ã¡y
        for idx in 9..i {
            let step = (idx - 9) as f64 / ((i - 10) as f64); // 0.0 -> 1.0
            let base = 2095.0 - 90.0 * step;
            opens[idx] = base + 2.0;
            highs[idx] = base + 5.0;
            lows[idx] = base - 5.0;
            closes[idx] = base - 2.0;
        }
        // Náº¿n cuá»‘i i rÃºt chÃ¢n Ä‘áº¹p táº¡i Ä‘Ã¡y cáº§u thang
        opens[i] = 2003.0;
        lows[i] = 2000.0;
        highs[i] = 2015.0;
        closes[i] = 2013.0;

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        assert!(
            RangeOscScanner.scan(&tick, &sensors, &matrix, &config).is_none(),
            "RangeOscillator PHáº¢I VETO xu hÆ°á»›ng cáº§u thang 1 chiá»u chÆ°a tá»«ng há»“i vá» trá»¥c POC!"
        );
    }

    /// ðŸ›¡ï¸ Cháº·ng 2C â€” Test 3: Cháº·n vÃ o lá»‡nh lÆ¡ lá»­ng xa vÃ¡ch há»™p (rÃ¢u khÃ´ng cháº¡m edge_thresh = 0.5 * (1 + dead_zone))
    #[test]
    fn test_range_vetoes_mid_air_entry_far_from_boundary() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        // Há»™p: VAH = 2100, VAL = 2000, POC = 2050, half_box = 50
        // dead_zone = 0.50 -> edge_thresh = 0.75 -> vÃ¹ng sÃ¡t vÃ¡ch Ä‘Ã¡y <= 2012.5
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Náº¿n i Ä‘Ã³ng á»Ÿ 2022 (delta_norm = -0.56 <= -0.50, vÆ°á»£t qua dead_zone) nhÆ°ng rÃ¢u chá»‰ xuá»‘ng 2015 > 2012.5 (lÆ¡ lá»­ng xa vÃ¡ch)
        lows[i - 1] = 2020.0;
        lows[i] = 2015.0;
        highs[i] = 2024.0;
        closes[i] = 2022.0; // CLV = +0.56 >= 0.35

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        assert!(
            RangeOscScanner.scan(&tick, &sensors, &matrix, &config).is_none(),
            "RangeOscillator PHáº¢I VETO lá»‡nh lÆ¡ lá»­ng khi cá»¥m rÃ¢u khÃ´ng cháº¡m vÃ¹ng sÃ¡t vÃ¡ch edge_thresh!"
        );
    }

    /// ðŸ›¡ï¸ Cháº·ng 2C â€” Test 4: CÃ´ng báº±ng Ä‘a thá»‹ trÆ°á»ng (Crypto 50/50 == Forex NaN), tÄƒng Ä‘iá»ƒm mÆ°á»£t khÃ´ng bÃ£o hÃ²a 1.00, pháº¡t má»m ngÆ°á»£c dÃ²ng
    #[test]
    fn test_range_orderflow_boost_neutral_fairness_and_soft_penalty() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;
        // Náº¿n i rÃºt chÃ¢n vá»«a pháº£i: low = 2002, high = 2018, close = 2013 -> CLV = (4026 - 4020) / 16 = 0.375 >= 0.35
        lows[i] = 2002.0;
        highs[i] = 2018.0;
        closes[i] = 2013.0;

        let config = default_range_test_config();
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        // A. Forex / Stocks (khÃ´ng cÃ³ Orderflow -> NaN)
        let mut sensors_forex = HeliosSensors::default();
        sensors_forex.atr_sl = Arc::new(vec![10.0; len]);
        sensors_forex.atr_signal = Arc::new(vec![10.0; len]);
        sensors_forex.orderflow_initialized = true;
        let p_forex = RangeOscScanner.scan(&tick, &sensors_forex, &matrix, &config).expect("Forex pháº£i PASS!");

        // B. Crypto trung tÃ­nh 50/50 (flow = 0.0) -> Ä‘iá»ƒm PHáº¢I Báº°NG TUYá»†T Äá»I Forex
        let mut sensors_neutral = sensors_forex.clone();
        sensors_neutral.orderflow_imbalance = Arc::new(vec![0.0; len]);
        let p_neutral = RangeOscScanner.scan(&tick, &sensors_neutral, &matrix, &config).expect("Crypto 50/50 pháº£i PASS!");
        assert!(
            (p_neutral.raw_score - p_forex.raw_score).abs() < 1e-12,
            "Crypto 50/50 ({}) pháº£i báº±ng Ä‘iá»ƒm tuyá»‡t Ä‘á»‘i Forex ({})!",
            p_neutral.raw_score,
            p_forex.raw_score
        );

        // C. Crypto thuáº­n dÃ²ng cá»±c Ä‘áº¡i (flow = +1.0) -> tÄƒng Ä‘iá»ƒm nhÆ°ng KHÃ”NG bÃ£o hÃ²a 1.00 trÃªn náº¿n CLV = 0.375
        let mut sensors_bull = sensors_forex.clone();
        sensors_bull.orderflow_imbalance = Arc::new(vec![1.0; len]);
        let p_bull = RangeOscScanner.scan(&tick, &sensors_bull, &matrix, &config).expect("Crypto thuáº­n dÃ²ng pháº£i PASS!");
        assert!(p_bull.raw_score > p_neutral.raw_score, "Orderflow thuáº­n dÃ²ng pháº£i tÄƒng raw_score!");
        assert!(p_bull.raw_score < 0.90, "Orderflow +1.0 trÃªn náº¿n CLV 0.375 khÃ´ng Ä‘Æ°á»£c bÃ£o hÃ²a sÃ¡t 1.00 (nháº­n {})!", p_bull.raw_score);

        // D. Crypto ngÆ°á»£c dÃ²ng máº¡nh (flow = -0.60) -> pháº¡t má»m bÃ¬nh phÆ°Æ¡ng (1 - 0.6)^2 = 0.16
        let mut sensors_adverse = sensors_forex.clone();
        sensors_adverse.orderflow_imbalance = Arc::new(vec![-0.60; len]);
        let p_adverse = RangeOscScanner.scan(&tick, &sensors_adverse, &matrix, &config).expect("Crypto ngÆ°á»£c dÃ²ng -0.60 váº«n trÃªn sÃ n 0.05!");
        let expected_adverse = p_neutral.raw_score * 0.40_f64.powi(2);
        assert!(
            (p_adverse.raw_score - expected_adverse).abs() < 1e-12,
            "Soft Penalty ngÆ°á»£c dÃ²ng sai lá»‡ch: nháº­n {}, ká»³ vá»ng {}",
            p_adverse.raw_score,
            expected_adverse
        );
    }

    /// ðŸ›¡ï¸ Cháº·ng 2C â€” Test 5: Äá»™ chÃ­nh xÃ¡c token giÃ¡ siÃªu nhá» ($0.000010), SL ngoÃ i vÃ¡ch há»™p, cháº·n dir_force=NaN & náº¿n cháº¿t 0-vol
    #[test]
    fn test_range_sub_cent_token_precision_and_nan_dir_force_guard() {
        let len = 50;
        let i = len - 1;
        // MÃ´ phá»ng Ä‘á»“ng meme giÃ¡ siÃªu nhá» quanh $0.00001000 (nhá» hÆ¡n ráº¥t nhiá»u ngÆ°á»¡ng 1e-5 cÅ©)
        let opens = vec![0.00001050; len];
        let mut highs = vec![0.00001055; len];
        let mut lows = vec![0.00001045; len];
        let mut closes = vec![0.00001050; len];
        // Há»™p: VAH = 0.00001100, VAL = 0.00001000, POC = 0.00001050, box_height = 0.00000100 (10%)
        highs[10] = 0.00001100; lows[10] = 0.00001090;
        lows[15] = 0.00001000; highs[15] = 0.00001010;
        // Náº¿n i rÃºt chÃ¢n ngay vÃ¡ch Ä‘Ã¡y VAL = 0.00001000 (low = 0.00001002 > VAL -> SL pháº£i neo dÆ°á»›i VAL - buffer!)
        lows[i] = 0.00001002;
        highs[i] = 0.00001015;
        closes[i] = 0.00001012; // CLV = +0.538

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![0.00000010; len]);
        sensors.atr_signal = Arc::new(vec![0.00000010; len]);
        sensors.vol_sma = Arc::new(vec![100.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        // 5A: Token siÃªu nhá» bÃ¬nh thÆ°á»ng -> PHáº¢I PASS vÃ  SL pháº£i neo RA NGOÃ€I vÃ¡ch há»™p VAL (SL < 0.00001000)
        let (dv_ok, im_ok, mut act_ok, tr_ok) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick_ok = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &tr_ok,
            last_closed_trade: None,
            actions: &mut act_ok,
            position: Position::default(),
        };
        let prop = RangeOscScanner.scan(&tick_ok, &sensors, &matrix, &config)
            .expect("Token giÃ¡ siÃªu nhá» $0.000010 PHáº¢I vÆ°á»£t qua guard <= 1e-12!");
        assert_eq!(prop.signal_type, SignalType::Long);
        let sl_anchor = prop.sl_anchor.expect("Pháº£i cÃ³ sl_anchor");
        assert!((sl_anchor - 0.00001000).abs() < 1e-12, "sl_anchor ({:.10}) PHáº¢I neo Ä‘Ãºng vÃ¡ch há»™p VAL (0.00001000)!", sl_anchor);

        // 5B: dir_force = NaN -> PHáº¢I cháº·n an toÃ n
        let mut matrix_nan = MarketMatrixV3::default();
        matrix_nan.directional_force = Arc::new(vec![f64::NAN; len]);
        assert!(
            RangeOscScanner.scan(&tick_ok, &sensors, &matrix_nan, &config).is_none(),
            "RangeOscillator PHáº¢I VETO khi directional_force lÃ  NaN!"
        );

        // 5C: Náº¿n cháº¿t volume = 0 trÃªn sÃ n Ä‘ang hoáº¡t Ä‘á»™ng (vol_sma = 100 > 0) -> PHáº¢I cháº·n
        let mut dead_vols = vec![100.0; len];
        dead_vols[i] = 0.0;
        let dead_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(dead_vols),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_dead = DataView::new(dead_cache);
        let im_dead = IndicatorManager::new();
        let mut act_dead = SmallVec::new();
        let tr_dead = Vec::new();
        let tick_dead = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_dead,
            indicator_manager: &im_dead,
            trades: &tr_dead,
            last_closed_trade: None,
            actions: &mut act_dead,
            position: Position::default(),
        };
        assert!(
            RangeOscScanner.scan(&tick_dead, &sensors, &matrix, &config).is_none(),
            "RangeOscillator PHáº¢I VETO náº¿n cháº¿t volume = 0 khi sÃ n cÃ³ thanh khoáº£n (vol_sma > 0)!"
        );
    }

    #[test]
    fn test_range_bound_breakout_volume_invalidates_range() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        // Ká»ŠCH Báº¢N A: CÃ¢y náº¿n ngay trÆ°á»›c Ä‘Ã³ (i - 1) ná»• Volume xáº£ thá»§ng Ä‘Ã¡y (Breakdown)
        // Náº¿n i há»“i nháº¹ lá» Ä‘á» táº¡i sÃ n VAL -> PHáº¢I Bá»Š VETO (chá»‘ng báº«y Retest sau Breakout)!
        let mut vol_z = vec![0.0; len];
        vol_z[i - 1] = 2.8; // Ná»• Volume Z-Score >= 2.0
        sensors.vol_z_score = Arc::new(vol_z);

        // Náº¿n i - 1: Xáº£ Ä‘Ã¢m thá»§ng VAL (Close = 1986, High = 2010, Low = 1985 -> CLV = -0.92 <= -0.70)
        highs[i - 1] = 2010.0;
        lows[i - 1] = 1985.0;
        closes[i - 1] = 1986.0;

        // Náº¿n i: Nhá»‹p náº£y nháº¹ (Close = 2012, CLV = +0.60)
        lows[i] = 2000.0;
        highs[i] = 2015.0;
        closes[i] = 2012.0;

        let (dv_retest, im_retest, mut act_retest, tr_retest) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick_retest = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_retest,
            indicator_manager: &im_retest,
            trades: &tr_retest,
            last_closed_trade: None,
            actions: &mut act_retest,
            position: Position::default(),
        };
        let prop_retest = RangeOscScanner.scan(&tick_retest, &sensors, &matrix, &config);
        assert!(prop_retest.is_none(), "RangeBound PHáº¢I VETO nhá»‹p náº£y nháº¹ sau khi cÃ¢y náº¿n trÆ°á»›c Ä‘Ã³ vá»«a xáº£ thá»§ng Ä‘Ã¡y vá»›i Volume lá»›n!");

        // Ká»ŠCH Báº¢N B: Náº¿n i ná»• Volume lá»›n nhÆ°ng lÃ  cÃº rÃºt chÃ¢n Spring (Close >= VAL, CLV >= +0.35)
        // -> Báº¢O TOÃ€N SPRING: PHáº¢I ÄÆ¯á»¢C DUYá»†T!
        let mut vol_z_spring = vec![0.0; len];
        vol_z_spring[i] = 3.2; // Volume cá»±c lá»›n do cÃ¡ máº­p gom hÃ ng táº¡i Ä‘Ã¡y
        sensors.vol_z_score = Arc::new(vol_z_spring);

        // Náº¿n i - 1 bÃ¬nh thÆ°á»ng
        highs[i - 1] = 2060.0;
        lows[i - 1] = 2040.0;
        closes[i - 1] = 2050.0;

        // Náº¿n i lÃ  náº¿n Spring: quÃ©t rÃ¢u xuá»‘ng 1995 rá»“i rÃºt chÃ¢n Ä‘Ã³ng 2012 bÃªn trong há»™p (CLV = +0.70)
        lows[i] = 1995.0;
        highs[i] = 2015.0;
        closes[i] = 2012.0;

        let (dv_spring, im_spring, mut act_spring, tr_spring) = setup_mock_tick(opens, highs, lows, closes, i);
        let tick_spring = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_spring,
            indicator_manager: &im_spring,
            trades: &tr_spring,
            last_closed_trade: None,
            actions: &mut act_spring,
            position: Position::default(),
        };
        let prop_spring = RangeOscScanner.scan(&tick_spring, &sensors, &matrix, &config);
        assert!(prop_spring.is_some(), "RangeBound PHáº¢I DUYá»†T cÃº Spring rÃºt chÃ¢n ná»• Volume gom hÃ ng (Báº£o toÃ n Task 195)!");
        assert_eq!(prop_spring.unwrap().signal_type, SignalType::Long);
    }

    #[test]
    fn test_range_bound_rejects_sub_frictional_micro_range() {
        let len = 50;
        let i = len - 1;
        let config = default_range_test_config();
        // Vá»›i máº·c Ä‘á»‹nh taker_fee_rate = 0.0004, slippage = 0.0002 -> roundtrip_friction = 0.0010 (0.10%)
        // Táº¡i má»©c giÃ¡ Close ~ 2000.0 -> SÃ n kinh táº¿ 3.0 * 0.0010 * 2000.0 = 6.0 USD
        // Giáº£ láº­p thá»‹ trÆ°á»ng ngá»§ Ä‘Ã´ng cá»±c Ä‘áº¡i: current_atr = 1.5 -> 2.0 * ATR = 3.0 USD (< 6.0 USD)
        // Há»™p Micro-Range cÃ³ VAL = 1998.0, VAH = 2002.0 -> box_height = 4.0 USD (>= 3.0 ATR nhÆ°ng < 6.0 sÃ n ma sÃ¡t)
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2000.5; len];
        let mut lows = vec![1999.5; len];
        let mut closes = vec![2000.0; len];

        highs[15] = 2002.0; // VAH = 2002.0
        lows[20] = 1998.0;  // VAL = 1998.0 -> box_height = 4.0 < 6.0

        // Náº¿n i rÃºt chÃ¢n táº¡i VAL = 1998.0
        opens[i] = 1998.2;
        lows[i] = 1998.0;
        highs[i] = 1999.0;
        closes[i] = 1998.8;

        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![1.5; len]); // 2.0 * ATR = 3.0 < box_height = 4.0
        sensors.atr_signal = Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let (dv, im, mut actions, trades) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(
            prop.is_none(),
            "RangeBound PHáº¢I Tá»ª CHá»I há»™p Micro-Range (height = 4.0 < sÃ n chi phÃ­ ma sÃ¡t 6.0) dÃ¹ Ä‘Ã£ thá»a >= 2.0 ATR (3.0)!"
        );

        // Khi há»™p má»Ÿ rá»™ng lÃªn VAL = 1990.0, VAH = 2010.0 -> box_height = 20.0 >= max(3.0, 6.0) -> PHáº¢I ÄÆ¯á»¢C DUYá»†T
        highs[15] = 2010.0; lows[15] = 2008.0;
        lows[20] = 1990.0; highs[20] = 1992.0;
        opens[i] = 1990.5;
        lows[i] = 1990.0;
        highs[i] = 1993.0;
        closes[i] = 1992.5; // delta_norm = (1992.5 - 2000)/10 = -0.75 <= -0.50, CLV = +0.667 >= 0.35

        let (dv_ok, im_ok, mut act_ok, tr_ok) = setup_mock_tick(opens, highs, lows, closes, i);
        let tick_ok = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &tr_ok,
            last_closed_trade: None,
            actions: &mut act_ok,
            position: Position::default(),
        };
        let prop_ok = RangeOscScanner.scan(&tick_ok, &sensors, &matrix, &config);
        assert!(
            prop_ok.is_some(),
            "RangeBound PHáº¢I DUYá»†T khi biÃªn Ä‘á»™ há»™p (20.0) vÆ°á»£t qua cáº£ sÃ n ATR (3.0) vÃ  sÃ n kinh táº¿ (6.0)!"
        );
    }

    #[test]
    fn test_range_bound_dead_zone_exclusion_around_poc() {
        let len = 50;
        let i = len - 1;
        let mut config = default_range_test_config();
        // Cáº¥u hÃ¬nh Ä‘á»™ng dead_zone_ratio = 0.40 (vÃ¹ng cáº¥m 40% quanh POC: |delta_norm| < 0.40 bá»‹ cháº·n)
        config.tactical_sniper.range.dead_zone_ratio = 0.40;

        // Há»™p chuáº©n: VAL = 1960, VAH = 2040 -> POC = 2000, half_height = 40.0
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2010.0; len];
        let mut lows = vec![1990.0; len];
        let mut closes = vec![2000.0; len];
        highs[15] = 2040.0;
        lows[20] = 1960.0;

        // Ká»‹ch báº£n 1: GiÃ¡ náº±m trong vÃ¹ng cáº¥m 40% quanh POC (Close = 1986 -> delta_norm = -14/40 = -0.35, |delta_norm| = 0.35 < 0.40)
        opens[i] = 1980.0;
        lows[i] = 1978.0;
        highs[i] = 1988.0;
        closes[i] = 1986.0; // CLV = +0.60 ráº¥t Ä‘áº¹p nhÆ°ng náº±m trong vÃ¹ng cáº¥m 40% quanh POC

        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let (dv1, im1, mut act1, tr1) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick1 = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv1,
            indicator_manager: &im1,
            trades: &tr1,
            last_closed_trade: None,
            actions: &mut act1,
            position: Position::default(),
        };
        assert!(
            RangeOscScanner.scan(&tick1, &sensors, &matrix, &config).is_none(),
            "RangeBound PHáº¢I CHáº¶N Äá»¨NG lá»‡nh náº±m trong vÃ¹ng cáº¥m 40% quanh POC (|delta_norm| = 0.35 < 0.40)!"
        );

        // Ká»‹ch báº£n 2: Khi DNA má»Ÿ rá»™ng dead_zone_ratio = 0.65, náº¿n á»Ÿ |delta_norm| = 0.55 (Close = 1978) cÅ©ng pháº£i bá»‹ cháº·n
        config.tactical_sniper.range.dead_zone_ratio = 0.65;
        opens[i] = 1972.0;
        lows[i] = 1970.0;
        highs[i] = 1980.0;
        closes[i] = 1978.0; // delta_norm = -22/40 = -0.55 -> |delta_norm| = 0.55 < 0.65

        let (dv2, im2, mut act2, tr2) = setup_mock_tick(opens, highs, lows, closes, i);
        let tick2 = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv2,
            indicator_manager: &im2,
            trades: &tr2,
            last_closed_trade: None,
            actions: &mut act2,
            position: Position::default(),
        };
        assert!(
            RangeOscScanner.scan(&tick2, &sensors, &matrix, &config).is_none(),
            "RangeBound PHáº¢I TÃ”N TRá»ŒNG gen dead_zone_ratio Ä‘á»™ng (0.65) vÃ  cháº·n lá»‡nh á»Ÿ |delta_norm| = 0.55!"
        );
    }

    #[test]
    fn test_range_bound_utad_reentry_protocol() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];

        // Há»™p cáº¥u trÃºc chuáº©n 40 náº¿n: VAH = 2100.0, VAL = 2000.0, POC = 2050.0
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Náº¿n i - 1: CÃº rÆ°á»›n bá»©t phÃ¡ giáº£ ngoÃ i tráº§n VAH (High = 2118.0 > 2100.0 + 1.8 ATR)
        highs[i - 1] = 2118.0;
        lows[i - 1] = 2095.0;
        closes[i - 1] = 2105.0;

        // Náº¿n i: Náº¿n Ä‘á» quay xe cáº¯m ngÆ°á»£c vÃ o trong há»™p (Confirmation bar)
        // High = 2102.0, Low = 2080.0, Close = 2082.0 <= VAH (2100.0)
        // CLV = (4164 - 2102 - 2080) / 22 = -18 / 22 = -0.818 <= -0.35
        // delta_norm = (2082 - 2050) / 50 = +0.64 >= 0.50 (ngoÃ i Dead Zone)
        highs[i] = 2102.0;
        lows[i] = 2080.0;
        closes[i] = 2082.0;

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(
            prop.is_some(),
            "RangeBound PHáº¢I DUYá»†T Proposal Short khi náº¿n i xÃ¡c nháº­n Ä‘áº£o chiá»u chui vÃ o trong há»™p sau cÃº rÆ°á»›n UTAD á»Ÿ náº¿n i-1!"
        );
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Short);
        assert_eq!(p.suggested_tp, Some(2000.0), "TP Short pháº£i hÆ°á»›ng vá» sÃ n VAL (2000.0)");
        
        let sl_anchor = p.sl_anchor.unwrap();
        assert!(
            (sl_anchor - 2118.0).abs() < 1e-12,
            "sl_anchor ({:.2}) Báº®T BUá»˜C pháº£i Ä‘áº·t táº¡i Ä‘á»‰nh rÃ¢u cao nháº¥t cá»§a náº¿n UTAD i-1 (2118.0)!",
            sl_anchor
        );
        assert_eq!(p.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));
        let reward = 2082.0 - 2000.0;
        let risk = sl_anchor - 2082.0;
        let rr = reward / risk;
        assert!(rr >= 1.50, "Tá»· lá»‡ R:R cáº¥u trÃºc ({:.2}) pháº£i Ä‘áº¡t >= 1.50", rr);
    }

    #[test]
    fn test_range_bound_spring_multi_bar_reentry_protocol() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];

        // Há»™p cáº¥u trÃºc: VAH = 2100.0, VAL = 2000.0, POC = 2050.0
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Náº¿n i - 1: CÃº nhÃºng giáº£ thá»§ng sÃ n VAL (Low = 1982.0 < 2000.0 - 1.8 ATR)
        highs[i - 1] = 2005.0;
        lows[i - 1] = 1982.0;
        closes[i - 1] = 1995.0;

        // Náº¿n i: Náº¿n xanh rÃºt chÃ¢n Ä‘Ã³ng ngÆ°á»£c vÃ o trong há»™p (Confirmation bar)
        // High = 2020.0, Low = 1998.0, Close = 2018.0 >= VAL (2000.0)
        // CLV = (4036 - 2020 - 1998) / 22 = +18 / 22 = +0.818 >= +0.35
        // delta_norm = (2018 - 2050) / 50 = -0.64 <= -0.50 (ngoÃ i Dead Zone)
        highs[i] = 2020.0;
        lows[i] = 1998.0;
        closes[i] = 2018.0;

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let (dv, im, mut act, tr) = setup_mock_tick(opens, highs, lows, closes, i);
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

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(
            prop.is_some(),
            "RangeBound PHáº¢I DUYá»†T Proposal Long khi náº¿n i xÃ¡c nháº­n rÃºt chÃ¢n vÃ o trong há»™p sau cÃº Spring á»Ÿ náº¿n i-1!"
        );
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert_eq!(p.suggested_tp, Some(2100.0), "TP Long pháº£i hÆ°á»›ng vá» tráº§n VAH (2100.0)");

        let sl_anchor = p.sl_anchor.unwrap();
        assert!(
            (sl_anchor - 1982.0).abs() < 1e-12,
            "sl_anchor ({:.2}) Báº®T BUá»˜C pháº£i Ä‘áº·t táº¡i Ä‘Ã¡y nhÃºng tháº¥p nháº¥t cá»§a náº¿n Spring i-1 (1982.0)!",
            sl_anchor
        );
        assert_eq!(p.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));
        let reward = 2100.0 - 2018.0;
        let risk = 2018.0 - sl_anchor;
        let rr = reward / risk;
        assert!(rr >= 1.50, "Tá»· lá»‡ R:R cáº¥u trÃºc ({:.2}) pháº£i Ä‘áº¡t >= 1.50", rr);
    }

    
    #[test]
    fn test_range_osc_band_walking_drift_blocked() {
        use helios::scanners::range_osc::RangeOscScanner;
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
            open: std::sync::Arc::new(vec![1981.0; len]),
            high: std::sync::Arc::new(vec![1985.0; len]),
            low: std::sync::Arc::new(vec![1978.0; len]),
            close: std::sync::Arc::new(vec![1982.0; len]),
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

        let mut config = default_range_test_config();
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![-0.05; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeOscScanner PHáº¢I VETO báº¯t dao rÆ¡i khi BB Middle dá»‘c xuá»‘ng (-0.25 > 0.10)!");
    }

    #[test]
    fn test_range_osc_rejection_candle_confirmed() {
        use helios::scanners::range_osc::RangeOscScanner;
        use helios::arbiter::{TacticalScanner, SignalType};
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        let mut opens = vec![2000.0; len];
        let mut highs = vec![2015.0; len];
        let mut lows = vec![2005.0; len];
        let mut closes = vec![2000.0; len];
        highs[10] = 2050.0; lows[10] = 2040.0;
        lows[15] = 1970.0; highs[15] = 1980.0;
        opens[i] = 1972.0;
        highs[i] = 1985.0;
        lows[i] = 1970.0;
        closes[i] = 1982.0; // Náº¿n xanh rÃºt chÃ¢n táº¡i VAL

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
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = default_range_test_config();
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeOscScanner PHáº¢I sinh Proposal Long khi cÃ³ náº¿n xÃ¡c nháº­n táº¡i dáº£i pháº³ng!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert!(p.raw_score >= 0.10);
        assert_eq!(p.sl_anchor, Some(1970.0));
        assert!(p.suggested_tp.is_some());
        let tp = p.suggested_tp.unwrap();
        assert!((tp - 2050.0).abs() < 1.0, "TP ({}) pháº£i hÆ°á»›ng sang biÃªn Ä‘á»‘i diá»‡n VAH 2050.0", tp);
    }

    #[test]
    fn test_range_osc_breakdown_penetration_blocked() {
        use helios::scanners::range_osc::RangeOscScanner;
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
            open: std::sync::Arc::new(vec![1985.0; len]),
            high: std::sync::Arc::new(vec![1986.0; len]),
            low: std::sync::Arc::new(vec![1968.0; len]),
            close: std::sync::Arc::new(vec![1970.0; len]), // ÄÃ¢m thá»§ng Ä‘Ã¡y dáº£i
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

        let mut config = default_range_test_config();
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeOscScanner PHáº¢I VETO khi náº¿n Ä‘á» Ä‘Ã¢m thá»§ng dáº£i dÆ°á»›i (close 1970 < bb_lower 1980)!");
    }

    
    /// ðŸ›¡ï¸ TODO-AUDIT-NEW-17 (TODO-SEN-08): Khá»­ bom ná»• cháº­m Panic Crash trong RangeOsc khi cáº£m biáº¿n rá»—ng
    #[test]
    fn test_range_osc_empty_sensors_no_panic() {
        use helios::scanners::range_osc::RangeOscScanner;

        let len = 50;
        let i = 25;
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new((0..len).map(|idx| (idx * 60_000) as i64).collect()),
            open: std::sync::Arc::new(vec![100.0; len]),
            high: std::sync::Arc::new(vec![105.0; len]),
            low: std::sync::Arc::new(vec![95.0; len]),
            close: std::sync::Arc::new(vec![100.0; len]),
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

        // 1. Cáº£m biáº¿n hoÃ n toÃ n rá»—ng máº·c Ä‘á»‹nh (vÃ­ dá»¥ atr_sl chÆ°a khá»Ÿi táº¡o)
        let empty_sensors = HeliosSensors::default();
        let empty_matrix = MarketMatrixV3::default();
        let config = default_range_test_config();

        let scanner = RangeOscScanner;
        // Báº¯t buá»™c khÃ´ng Ä‘Æ°á»£c panic vÃ  tráº£ vá» None an toÃ n
        let result = scanner.scan(&tick, &empty_sensors, &empty_matrix, &config);
        assert!(result.is_none(), "RangeOscScanner pháº£i tráº£ vá» None mÃ  khÃ´ng panic khi cáº£m biáº¿n rá»—ng!");

        // 2. Cáº£m biáº¿n cÃ³ BB nhÆ°ng atr_sl váº«n rá»—ng
        let mut partial_sensors = HeliosSensors::default();
        partial_sensors.bb_upper = std::sync::Arc::new(vec![105.0; len]);
        partial_sensors.bb_middle = std::sync::Arc::new(vec![100.0; len]);
        partial_sensors.bb_lower = std::sync::Arc::new(vec![95.0; len]);
        let partial_matrix = MarketMatrixV3::default();

        let result2 = scanner.scan(&tick, &partial_sensors, &partial_matrix, &config);
        assert!(result2.is_none(), "RangeOscScanner pháº£i tráº£ vá» None mÃ  khÃ´ng panic khi atr_sl rá»—ng!");
    }

    
    #[test]
    fn test_range_osc_revived_with_opposite_boundary_tp_rr() {
        use helios::scanners::range_osc::RangeOscScanner;
        use helios::arbiter::{TacticalScanner, SignalType};

        let len = 50;
        let i = len - 1;
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2015.0; len];
        let mut lows = vec![2005.0; len];
        let mut closes = vec![2000.0; len];
        highs[10] = 2050.0; lows[10] = 2040.0;
        lows[15] = 1970.0; highs[15] = 1980.0;
        opens[i] = 1972.0;
        highs[i] = 1985.0;
        lows[i] = 1970.0;
        closes[i] = 1982.0;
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
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = default_range_test_config();
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeOscScanner pháº£i phÃª duyá»‡t Ä‘iá»ƒm vÃ o Long!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);

        let tp = p.suggested_tp.expect("Pháº£i cÃ³ TP");
        let sl_anchor = p.sl_anchor.expect("Pháº£i cÃ³ sl_anchor");
        assert_eq!(p.min_rr_ratio, Some(config.tactical_sniper.range.min_rr_ratio));
        let entry = 1982.0;

        // Take Profit pháº£i hÆ°á»›ng sang biÃªn trÃªn VAH (2050.0), vÆ°á»£t xa trá»¥c giá»¯a POC (2010.0)
        assert!(tp > 2010.0, "Take profit ({}) pháº£i hÆ°á»›ng sang biÃªn trÃªn, vÆ°á»£t xa trá»¥c giá»¯a 2010.0!", tp);

        let risk = entry - sl_anchor;
        let reward = tp - entry;
        let rr_ratio = reward / risk;
        assert!(rr_ratio >= 1.50, "Tá»· lá»‡ R:R cáº¥u trÃºc ({:.2}) pháº£i >= 1.50 Ä‘á»ƒ báº£o Ä‘áº£m EV > 0 sau phÃ­!", rr_ratio);
    }

    #[test]
    fn test_range_osc_spring_liquidity_sweep_approved() {
        use helios::scanners::range_osc::RangeOscScanner;
        use helios::arbiter::TacticalScanner;

        let len = 50;
        let i = len - 1;
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2015.0; len];
        let mut lows = vec![2005.0; len];
        let mut closes = vec![2000.0; len];
        highs[10] = 2050.0; lows[10] = 2040.0;
        lows[15] = 1970.0; highs[15] = 1980.0;
        // Náº¿n Spring quÃ©t rÃ¢u ra ngoÃ i biÃªn dÆ°á»›i VAL (1970.0) nhÆ°ng Ä‘Ã³ng náº¿n rÃºt chÃ¢n vÃ o trong
        opens[i] = 1975.0;
        highs[i] = 1985.0;
        lows[i] = 1965.0;
        closes[i] = 1980.0;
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
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = default_range_test_config();
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeOscScanner pháº£i phÃª duyá»‡t cÃº rÃºt chÃ¢n Spring quÃ©t rÃ¢u ngoÃ i biÃªn dÆ°á»›i!");
    }

    /// ðŸ›¡ï¸ Tiá»ƒu cháº·ng 5C-4 â€” Test 1: `RegCLV` diá»‡t nhiá»…u 1-tick & tá»« chá»‘i khi `squeeze_intensity` rá»—ng/NaN (khÃ´ng fallback 0.0)
    #[test]
    fn test_range_5c4_reg_clv_blocks_one_tick_noise_and_missing_squeeze_rejected() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0; // VAH
        lows[15] = 2000.0; highs[15] = 2010.0; // VAL

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // base_equiv_atr = 10 / sqrt(5) â‰ˆ 4.472
        sensors.atr_signal = Arc::new(vec![10.0; len]);

        let mut matrix_ok = MarketMatrixV3::default();
        matrix_ok.directional_force = Arc::new(vec![0.0; len]);
        matrix_ok.squeeze_intensity = Arc::new(vec![0.20; len]);

        // A. Náº¿n nhiá»…u 1-tick sÃ¡t VAL: range = 0.05 (raw CLV = +1.00) nhÆ°ng RegCLV = 0.05 / 4.472 â‰ˆ 0.011 < 0.35 -> Bá»Š DIá»†T!
        lows[i] = 2000.00;
        highs[i] = 2000.05;
        closes[i] = 2000.05;
        let (dv_1t, im_1t, mut act_1t, tr_1t) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick_1t = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_1t,
            indicator_manager: &im_1t,
            trades: &tr_1t,
            last_closed_trade: None,
            actions: &mut act_1t,
            position: Position::default(),
        };
        assert!(
            RangeOscScanner.scan(&tick_1t, &sensors, &matrix_ok, &config).is_none(),
            "RegCLV PHáº¢I cháº·n náº¿n nhiá»…u 1-tick táº¡i biÃªn VAL dÃ¹ raw CLV = +1.0!"
        );

        // B. Náº¿n náº£y biÃªn tháº­t (range = 15 >= base_equiv_atr) nhÆ°ng thiáº¿u dá»¯ liá»‡u squeeze_intensity (rá»—ng hoáº·c NaN) -> Bá»Š CHáº¶N!
        lows[i] = 2000.0;
        highs[i] = 2015.0;
        closes[i] = 2012.0;
        let (dv_ok, im_ok, mut act_ok, tr_ok) = setup_mock_tick(opens, highs, lows, closes, i);
        let tick_ok = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &tr_ok,
            last_closed_trade: None,
            actions: &mut act_ok,
            position: Position::default(),
        };
        assert!(
            RangeOscScanner.scan(&tick_ok, &sensors, &matrix_ok, &config).is_some(),
            "Náº¿n náº£y biÃªn tháº­t vá»›i squeeze = 0.20 PHáº¢I PASS!"
        );

        // squeeze_intensity rá»—ng (thiáº¿u dá»¯ liá»‡u) -> KHÃ”NG Ä‘Æ°á»£c fallback vá» 0.0
        let mut matrix_empty_sqz = MarketMatrixV3::default();
        matrix_empty_sqz.directional_force = Arc::new(vec![0.0; len]);
        assert!(
            RangeOscScanner.scan(&tick_ok, &sensors, &matrix_empty_sqz, &config).is_none(),
            "RangeOscillator PHáº¢I tráº£ None khi matrix.squeeze_intensity rá»—ng (khÃ´ng fallback 0.0)!"
        );

        // squeeze_intensity = NaN -> PHáº¢I tráº£ None
        let mut matrix_nan_sqz = MarketMatrixV3::default();
        matrix_nan_sqz.directional_force = Arc::new(vec![0.0; len]);
        matrix_nan_sqz.squeeze_intensity = Arc::new(vec![f64::NAN; len]);
        assert!(
            RangeOscScanner.scan(&tick_ok, &sensors, &matrix_nan_sqz, &config).is_none(),
            "RangeOscillator PHáº¢I tráº£ None khi matrix.squeeze_intensity lÃ  NaN!"
        );
    }

    /// ðŸ›¡ï¸ Tiá»ƒu cháº·ng 5C-4 â€” Test 2: Chá»‘ng `NaN.clamp()` cho config, cháº·n Crypto ngá»§ Ä‘Ã´ng `vol = 0` khi `vol_z` há»¯u háº¡n, vÃ  guard náº¿n `i - 1`
    #[test]
    fn test_range_5c4_nan_config_and_sleeping_crypto_zero_vol_rejected() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;
        lows[i] = 2000.0;
        highs[i] = 2015.0;
        closes[i] = 2012.0;

        let config = default_range_test_config();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);

        // A. Kiá»ƒm chá»©ng chá»‘ng NaN.clamp() / NaN.max() cho cÃ¡c tham sá»‘ DNA & min_rr_ratio
        let (dv_ok, im_ok, mut act_ok, tr_ok) = setup_mock_tick(opens.clone(), highs.clone(), lows.clone(), closes.clone(), i);
        let tick_ok = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &tr_ok,
            last_closed_trade: None,
            actions: &mut act_ok,
            position: Position::default(),
        };
        assert!(RangeOscScanner.scan(&tick_ok, &sensors, &matrix, &config).is_some());

        let mut cfg_nan_sqz = config.clone();
        cfg_nan_sqz.tactical_sniper.range.max_squeeze_intensity = f64::NAN;
        assert!(RangeOscScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan_sqz).is_none());

        let mut cfg_nan_dz = config.clone();
        cfg_nan_dz.tactical_sniper.range.dead_zone_ratio = f64::NAN;
        assert!(RangeOscScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan_dz).is_none());

        let mut cfg_nan_rr = config.clone();
        cfg_nan_rr.tactical_sniper.range.min_rr_ratio = f64::NAN;
        assert!(RangeOscScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan_rr).is_none());

        // B. Crypto ngá»§ Ä‘Ã´ng: vol = 0.0, vol_sma chÆ°a cÃ³/NaN NHÆ¯NG vol_z_score há»¯u háº¡n -> has_volume = true -> PHáº¢I CHáº¶N!
        let mut vols_zero = vec![100.0; len];
        vols_zero[i] = 0.0;
        let cache_zero = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens.clone()),
            high: Arc::new(highs.clone()),
            low: Arc::new(lows.clone()),
            close: Arc::new(closes.clone()),
            volume: Arc::new(vols_zero),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_zero = DataView::new(cache_zero);
        let im_zero = IndicatorManager::new();
        let mut act_zero = SmallVec::new();
        let tr_zero = Vec::new();
        let tick_zero = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_zero,
            indicator_manager: &im_zero,
            trades: &tr_zero,
            last_closed_trade: None,
            actions: &mut act_zero,
            position: Position::default(),
        };

        // Khi vol_sma rá»—ng VÃ€ vol_z_score rá»—ng (Forex 0-vol thuáº§n) -> has_volume = false -> PASS!
        assert!(
            RangeOscScanner.scan(&tick_zero, &sensors, &matrix, &config).is_some(),
            "Forex 0-vol thuáº§n (vol_sma & vol_z rá»—ng) PHáº¢I PASS!"
        );

        // Khi vol_z_score há»¯u háº¡n (Crypto Ä‘ang ngá»§ Ä‘Ã´ng vol = 0) -> has_volume = true -> PHáº¢I CHáº¶N!
        let mut sensors_sleep = sensors.clone();
        sensors_sleep.vol_z_score = Arc::new(vec![-0.5; len]);
        assert!(
            RangeOscScanner.scan(&tick_zero, &sensors_sleep, &matrix, &config).is_none(),
            "Crypto ngá»§ Ä‘Ã´ng vol = 0 khi vol_z_score há»¯u háº¡n PHáº¢I bá»‹ cháº·n theo há»£p Ä‘á»“ng has_volume 5/5!"
        );

        // C. Guard náº¿n i - 1 há»ng dá»¯ liá»‡u (prev_high < prev_low) -> PHáº¢I CHáº¶N!
        let mut highs_bad_prev = highs;
        let mut lows_bad_prev = lows;
        highs_bad_prev[i - 1] = 2030.0;
        lows_bad_prev[i - 1] = 2050.0; // prev_high < prev_low
        let (dv_bad, im_bad, mut act_bad, tr_bad) = setup_mock_tick(opens, highs_bad_prev, lows_bad_prev, closes, i);
        let tick_bad = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_bad,
            indicator_manager: &im_bad,
            trades: &tr_bad,
            last_closed_trade: None,
            actions: &mut act_bad,
            position: Position::default(),
        };
        assert!(
            RangeOscScanner.scan(&tick_bad, &sensors, &matrix, &config).is_none(),
            "RangeOscillator PHáº¢I cháº·n khi náº¿n i - 1 cÃ³ dá»¯ liá»‡u há»ng prev_high < prev_low!"
        );
    }

    /// ðŸ›¡ï¸ Cháº·ng 5 VÃ²ng 2 â€” Guard 7 [H-V2-08]: "Há»™p sáº¡ch sau cÃº sá»‘c" (FlashCrashBreaker shock_atr_threshold)
    /// - Náº¿u cÃ³ náº¿n sá»‘c gáº§n cuá»‘i khiáº¿n Ä‘oáº¡n sau sá»‘c < 10 náº¿n -> return None.
    /// - Náº¿u cÃ³ náº¿n sá»‘c á»Ÿ Ä‘áº§u cá»­a sá»• (phÃ³ng Ä‘á»‰nh 2200) nhÆ°ng Ä‘oáº¡n sau sá»‘c Ä‘á»§ >= 10 náº¿n dá»±ng há»™p má»›i sáº¡ch [2000, 2100]
    ///   -> PHáº¢I cáº¯t bá» quÃ¡ khá»© tá»« shock_idx trá»Ÿ vá» trÆ°á»›c, chá»‰ dá»±ng há»™p má»›i (TP = 2100.0, KHÃ”NG bá»‹ nhiá»…m 2200.0).
    #[test]
    fn test_range_guard_7_clean_box_after_shock_candle() {
        let len = 50;
        let i = len - 1; // 49, base_end = 48
        let config = HeliosConfigV3::default(); // shock_atr_threshold = 4.0, atr_tf = 5m
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // base_equiv_atr â‰ˆ 4.472 -> shock_range_limit â‰ˆ 17.89
        sensors.atr_signal = Arc::new(vec![10.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);

        // Ká»‹ch báº£n A: Náº¿n sá»‘c táº¡i idx = 40 (cÃ²n base_end - 41 = 48 - 41 = 7 < 10 náº¿n sau sá»‘c) -> PHáº¢I TRáº¢ Vá»€ None!
        let opens_a = vec![2050.0; len];
        let mut highs_a = vec![2055.0; len];
        let mut lows_a = vec![2045.0; len];
        let mut closes_a = vec![2050.0; len];
        // Há»™p cÅ© Ä‘áº¹p trÆ°á»›c khi sá»‘c
        highs_a[10] = 2100.0; lows_a[10] = 2090.0;
        lows_a[15] = 2000.0; highs_a[15] = 2010.0;
        // CÃº sá»‘c biÃªn Ä‘á»™ 50.0 >= 17.89 táº¡i idx = 40
        highs_a[40] = 2080.0;
        lows_a[40] = 2030.0;
        // Náº¿n i rÃºt chÃ¢n Ä‘áº¹p táº¡i VAL = 2000
        lows_a[i] = 2000.0;
        highs_a[i] = 2015.0;
        closes_a[i] = 2012.0;

        let (dv_a, im_a, mut act_a, tr_a) = setup_mock_tick(opens_a, highs_a, lows_a, closes_a, i);
        let tick_a = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_a,
            indicator_manager: &im_a,
            trades: &tr_a,
            last_closed_trade: None,
            actions: &mut act_a,
            position: Position::default(),
        };
        assert!(
            RangeOscScanner.scan(&tick_a, &sensors, &matrix, &config).is_none(),
            "Guard 7: Khi Ä‘oáº¡n sau cÃº sá»‘c cÃ³ < 10 náº¿n (7 náº¿n), RangeOscillator PHáº¢I tráº£ vá» None!"
        );

        // Ká»‹ch báº£n B: Náº¿n sá»‘c cá»±c Ä‘áº¡i táº¡i idx = 18 (phÃ³ng Ä‘á»‰nh 2200.0, Ä‘Ã¡y 2100.0 -> range 100.0 >= 17.89),
        // sau Ä‘Ã³ hÃ¬nh thÃ nh há»™p má»›i sáº¡ch trÃªn 19..48 (29 >= 10 náº¿n) vá»›i VAH = 2100.0, VAL = 2000.0, POC = 2050.0
        let opens_b = vec![2050.0; len];
        let mut highs_b = vec![2055.0; len];
        let mut lows_b = vec![2045.0; len];
        let mut closes_b = vec![2050.0; len];
        // Náº¿n sá»‘c cÅ© táº¡i idx = 18 (sáº½ bá»‹ cáº¯t sáº¡ch)
        highs_b[18] = 2200.0;
        lows_b[18] = 2100.0;
        // Há»™p má»›i sáº¡ch hÃ¬nh thÃ nh sau cÃº sá»‘c báº±ng bÆ°á»›c sÃ³ng mÆ°á»£t (má»—i náº¿n bÆ°á»›c 10 Ä‘iá»ƒm, TR <= 15.0 < 17.89):
        // Äi lÃªn mÆ°á»£t cháº¡m VAH = 2100.0 (idx 22..=26), lÃ¹i mÆ°á»£t vá» 2050 (idx 27..=31), xuá»‘ng cháº¡m VAL = 2000.0 (idx 32..=36), rá»“i há»“i vá» POC = 2050 (idx 37..=41)
        let ramp_closes: &[(usize, f64)] = &[
            (22, 2060.0), (23, 2070.0), (24, 2080.0), (25, 2090.0), (26, 2095.0),
            (27, 2085.0), (28, 2075.0), (29, 2065.0), (30, 2055.0), (31, 2045.0),
            (32, 2035.0), (33, 2025.0), (34, 2015.0), (35, 2005.0), (36, 2010.0),
            (37, 2020.0), (38, 2030.0), (39, 2040.0), (40, 2050.0),
        ];
        for &(idx_r, c_val) in ramp_closes {
            closes_b[idx_r] = c_val;
            highs_b[idx_r] = c_val + 5.0;
            lows_b[idx_r] = c_val - 5.0;
        }
        highs_b[26] = 2100.0; // VAH má»›i = 2100.0
        lows_b[35] = 2000.0;  // VAL má»›i = 2000.0 (idx 40 há»“i vá» POC 2050 -> Ä‘áº¡t)
        // Náº¿n i rÃºt chÃ¢n táº¡i VAL má»›i = 2000.0
        lows_b[i] = 2000.0;
        highs_b[i] = 2015.0;
        closes_b[i] = 2012.0;

        let (dv_b, im_b, mut act_b, tr_b) = setup_mock_tick(opens_b, highs_b, lows_b, closes_b, i);
        let tick_b = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_b,
            indicator_manager: &im_b,
            trades: &tr_b,
            last_closed_trade: None,
            actions: &mut act_b,
            position: Position::default(),
        };
        let prop_b = RangeOscScanner
            .scan(&tick_b, &sensors, &matrix, &config)
            .expect("Guard 7: Há»™p má»›i sáº¡ch >= 10 náº¿n sau cÃº sá»‘c PHáº¢I Äáº¬U!");
        assert_eq!(prop_b.signal_type, SignalType::Long);
        assert_eq!(prop_b.atr_ref, Some(10.0));
        assert_eq!(
            prop_b.suggested_tp,
            Some(2100.0),
            "Guard 7: Há»™p má»›i PHáº¢I cáº¯t sáº¡ch Ä‘á»‰nh sá»‘c cÅ© 2200.0 vÃ  dá»±ng VAH má»›i = 2100.0!"
        );

        // Ká»‹ch báº£n C: shock_atr_threshold = NaN -> PHáº¢I cháº·n an toÃ n (khÃ´ng Ä‘á»ƒ NaN.clamp() lá»t qua)
        let mut cfg_nan = config.clone();
        cfg_nan.tactical_sniper.range.box_shock_atr_threshold = f64::NAN;
        assert!(
            RangeOscScanner.scan(&tick_b, &sensors, &matrix, &cfg_nan).is_none(),
            "Guard 7: Khi range.box_shock_atr_threshold lÃ  NaN PHáº¢I tráº£ vá» None!"
        );
    }


}

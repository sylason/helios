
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
        // Hộp cấu trúc: VAH = 2100.0, VAL = 2000.0, POC = 2050.0 (box_height = 100.0 >= 2.0 * atr)
        let mut opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        
        // Thiết lập cực trị trong cửa sổ 40 nến:
        highs[10] = 2100.0; lows[10] = 2090.0; // VAH
        lows[15] = 2000.0; highs[15] = 2010.0; // VAL

        // Nến hiện tại: nảy tại sàn VAL (Close = 2012 -> delta_norm = (2012 - 2050)/50 = -0.76 <= -0.70)
        // Lực nến CLV: High = 2015, Low = 2000, Close = 2012 -> CLV = (4024 - 2015 - 2000) / 15 = 9 / 15 = +0.60 >= 0.35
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // box_height 100.0 >= 2 * 10.0

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]); // Phẳng
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHẢI duyệt Proposal Long tại sàn VAL khi có lực nảy CLV");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert_eq!(p.suggested_tp, Some(2100.0), "TP Long phải hướng về biên trên VAH");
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

        // Nến hiện tại: nảy tại trần VAH (Close = 2088 -> delta_norm = (2088 - 2050)/50 = +0.76 >= 0.70)
        // Lực nến CLV: High = 2100, Low = 2085, Close = 2088 -> CLV = (4176 - 2100 - 2085) / 15 = -9 / 15 = -0.60 <= -0.35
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHẢI duyệt Proposal Short tại trần VAH khi có lực đè CLV");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Short);
        assert_eq!(p.suggested_tp, Some(2000.0), "TP Short phải hướng về biên dưới VAL");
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

        // Giá lơ lửng tại 2045 (delta_norm = (2045 - 2050)/50 = -0.10, |delta_norm| < 0.50)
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        let matrix = MarketMatrixV3::default();

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeBound PHẢI VETO khi giá lơ lửng trong Dead Zone 50% quanh POC!");
    }

    #[test]
    fn test_range_bound_vetoes_sub_frictional_micro_box() {
        let len = 50;
        let i = len - 1;
        // Hộp quá hẹp: VAH = 2010, VAL = 2000 -> box_height = 10.0 < 2.0 * ATR (20.0)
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // 2 * ATR = 20.0 > box_height (10.0)
        let matrix = MarketMatrixV3::default();

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeBound PHẢI VETO khi chiều cao hộp nhỏ hơn sàn chi phí 2.0 ATR!");
    }

    #[test]
    fn test_range_bound_spring_liquidity_sweep_reentry() {
        let len = 50;
        let i = len - 1;
        // Hộp: VAH = 2100, VAL = 2000, POC = 2050 (BoxHeight = 100 >= 2 * ATR)
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Kịch bản 1: Quét thanh khoản dưới VAL (Low = 1992 < 2000) rồi rút chân mạnh vào hộp
        // Close = 2022 -> delta_norm = -0.56 (nằm trong [-0.70, -0.50]), CLV = +0.714, R:R = 2.36 >= 1.50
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHẢI duyệt cú quét thanh khoản rút chân mạnh vào vùng [-0.70, -0.50]!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert_eq!(p.suggested_tp, Some(2100.0));
        assert!(p.suggested_sl.unwrap() < 1992.0, "SL phải nằm dưới đáy râu quét 1992.0");

        // Kịch bản 2: Nến đâm thủng đóng ngoài hộp (Close = 1998 < VAL 2000) -> VETO!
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
        assert!(RangeOscScanner.scan(&tick_brk, &sensors, &matrix, &config).is_none(), "Phải VETO khi nến đóng ngoài hộp (Close < VAL)!");

        // Kịch bản 3: Râu quét quá sâu (Low = 1940) làm R:R < 1.50 -> VETO!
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
        assert!(RangeOscScanner.scan(&tick_deep, &sensors, &matrix, &config).is_none(), "Phải VETO khi râu quét quá sâu làm R:R < 1.50!");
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

        // Kịch bản 1: Quét thanh khoản trên VAH (High = 2108 > 2100) rồi đóng cửa rút chân vào hộp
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeBound PHẢI duyệt cú quét thanh khoản trần VAH rút chân vào vùng [0.50, 0.70]!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Short);
        assert_eq!(p.suggested_tp, Some(2000.0));
        assert!(p.suggested_sl.unwrap() > 2108.0, "SL phải nằm trên đỉnh râu quét 2108.0");

        // Kịch bản 2: Nến đóng ngoài hộp trên VAH (Close = 2102 > 2100) -> VETO!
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
        assert!(RangeOscScanner.scan(&tick_brk, &sensors, &matrix, &config).is_none(), "Phải VETO khi nến đóng vượt ngoài đỉnh VAH!");
    }

    #[test]
    fn test_range_bound_targets_opposite_boundary_rr_ge_1_5() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        // Thiết lập hộp cấu trúc 40 nến: VAL = 2000.0, VAH = 2100.0, POC = 2050.0
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        // KỊCH BẢN 1 (LONG): Chạm biên dưới VAL nảy lên -> TP phải là VAH (2100.0) và R:R >= 1.50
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
        assert!(prop_l.is_some(), "Long hợp lệ phải được duyệt");
        let p_l = prop_l.unwrap();
        assert_eq!(p_l.signal_type, SignalType::Long);
        assert_eq!(p_l.suggested_tp, Some(2100.0), "TP của Long PHẢI là biên trên VAH (2100.0)!");
        let sl_l = p_l.suggested_sl.unwrap();
        let rr_l = (2100.0 - 2017.0) / (2017.0 - sl_l);
        assert!(rr_l >= 1.50, "R:R của Long ({:.2}) phải >= 1.50", rr_l);

        // KỊCH BẢN 2 (SHORT): Chạm biên trên VAH dội xuống -> TP phải là VAL (2000.0) và R:R >= 1.50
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
        assert!(prop_s.is_some(), "Short hợp lệ phải được duyệt");
        let p_s = prop_s.unwrap();
        assert_eq!(p_s.signal_type, SignalType::Short);
        assert_eq!(p_s.suggested_tp, Some(2000.0), "TP của Short PHẢI là biên dưới VAL (2000.0)!");
        let sl_s = p_s.suggested_sl.unwrap();
        let rr_s = (2083.0 - 2000.0) / (sl_s - 2083.0);
        assert!(rr_s >= 1.50, "R:R của Short ({:.2}) phải >= 1.50", rr_s);

        // KỊCH BẢN 3: R:R < 1.50 do SL quá xa (Low = 1965) -> PHẢI BỊ VETO!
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
        assert!(RangeOscScanner.scan(&tick_bad, &sensors, &matrix, &config).is_none(), "R:R < 1.50 bắt buộc phải bị VETO!");
    }

    /// 🛡️ Chặng 2C — Test 1: Tách biệt bối cảnh khỏi AbsorptionScout bằng `max_squeeze_intensity`
    #[test]
    fn test_range_vetoes_when_market_squeezed() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        // Hộp chuẩn: VAH = 2100, VAL = 2000, POC = 2050 (đã hồi về POC tại các nến sau idx 15)
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;
        lows[i] = 2002.0;
        highs[i] = 2015.0;
        closes[i] = 2012.0; // CLV = +0.54, delta_norm = -0.76

        let config = HeliosConfigV3::default(); // max_squeeze_intensity = 0.65
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);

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

        // 1A: Thị trường đang nén chặt (squeeze = 0.80 > 0.65) -> PHẢI rút lui nhường AbsorptionScout
        let mut matrix_squeezed = MarketMatrixV3::default();
        matrix_squeezed.directional_force = Arc::new(vec![0.0; len]);
        matrix_squeezed.squeeze_intensity = Arc::new(vec![0.80; len]);
        assert!(
            RangeOscScanner.scan(&tick, &sensors, &matrix_squeezed, &config).is_none(),
            "RangeOscillator PHẢI VETO khi thị trường đang nén chặt (squeeze > max_squeeze_intensity)!"
        );

        // 1B: Cảm biến squeeze trả NaN -> PHẢI từ chối an toàn
        let mut matrix_nan = MarketMatrixV3::default();
        matrix_nan.directional_force = Arc::new(vec![0.0; len]);
        matrix_nan.squeeze_intensity = Arc::new(vec![f64::NAN; len]);
        assert!(
            RangeOscScanner.scan(&tick, &sensors, &matrix_nan, &config).is_none(),
            "RangeOscillator PHẢI VETO khi squeeze_intensity là NaN!"
        );

        // 1C: Thị trường đi ngang thoáng (squeeze = 0.40 <= 0.65) -> PHẢI DUYỆT Long
        let mut matrix_open = MarketMatrixV3::default();
        matrix_open.directional_force = Arc::new(vec![0.0; len]);
        matrix_open.squeeze_intensity = Arc::new(vec![0.40; len]);
        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix_open, &config);
        assert!(prop.is_some(), "RangeOscillator PHẢI DUYỆT khi hộp mở thoáng (squeeze <= max_squeeze_intensity)!");
        assert_eq!(prop.unwrap().signal_type, SignalType::Long);
    }

    /// 🛡️ Chặng 2C — Test 2: Chặn xu hướng cầu thang 1 chiều (không có bằng chứng hồi về trục POC)
    #[test]
    fn test_range_vetoes_monotonic_staircase_without_poc_recovery() {
        let len = 50;
        let i = len - 1;
        let mut opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];

        // Giá trượt dần một chiều từ 2100 xuống 2000 (cầu thang đi xuống), KHÔNG BAO GIỜ hồi lại POC = 2050 sau khi chạm đáy
        for idx in 9..i {
            let step = (idx - 9) as f64 / ((i - 10) as f64); // 0.0 -> 1.0
            let base = 2095.0 - 90.0 * step;
            opens[idx] = base + 2.0;
            highs[idx] = base + 5.0;
            lows[idx] = base - 5.0;
            closes[idx] = base - 2.0;
        }
        // Nến cuối i rút chân đẹp tại đáy cầu thang
        opens[i] = 2003.0;
        lows[i] = 2000.0;
        highs[i] = 2015.0;
        closes[i] = 2013.0;

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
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
            "RangeOscillator PHẢI VETO xu hướng cầu thang 1 chiều chưa từng hồi về trục POC!"
        );
    }

    /// 🛡️ Chặng 2C — Test 3: Chặn vào lệnh lơ lửng xa vách hộp (râu không chạm edge_thresh = 0.5 * (1 + dead_zone))
    #[test]
    fn test_range_vetoes_mid_air_entry_far_from_boundary() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];
        // Hộp: VAH = 2100, VAL = 2000, POC = 2050, half_box = 50
        // dead_zone = 0.50 -> edge_thresh = 0.75 -> vùng sát vách đáy <= 2012.5
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Nến i đóng ở 2022 (delta_norm = -0.56 <= -0.50, vượt qua dead_zone) nhưng râu chỉ xuống 2015 > 2012.5 (lơ lửng xa vách)
        lows[i - 1] = 2020.0;
        lows[i] = 2015.0;
        highs[i] = 2024.0;
        closes[i] = 2022.0; // CLV = +0.56 >= 0.35

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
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
            "RangeOscillator PHẢI VETO lệnh lơ lửng khi cụm râu không chạm vùng sát vách edge_thresh!"
        );
    }

    /// 🛡️ Chặng 2C — Test 4: Công bằng đa thị trường (Crypto 50/50 == Forex NaN), tăng điểm mượt không bão hòa 1.00, phạt mềm ngược dòng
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
        // Nến i rút chân vừa phải: low = 2002, high = 2018, close = 2013 -> CLV = (4026 - 4020) / 16 = 0.375 >= 0.35
        lows[i] = 2002.0;
        highs[i] = 2018.0;
        closes[i] = 2013.0;

        let config = HeliosConfigV3::default();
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

        // A. Forex / Stocks (không có Orderflow -> NaN)
        let mut sensors_forex = HeliosSensors::default();
        sensors_forex.atr_sl = Arc::new(vec![10.0; len]);
        sensors_forex.orderflow_initialized = true;
        let p_forex = RangeOscScanner.scan(&tick, &sensors_forex, &matrix, &config).expect("Forex phải PASS!");

        // B. Crypto trung tính 50/50 (flow = 0.0) -> điểm PHẢI BẰNG TUYỆT ĐỐI Forex
        let mut sensors_neutral = sensors_forex.clone();
        sensors_neutral.orderflow_imbalance = Arc::new(vec![0.0; len]);
        let p_neutral = RangeOscScanner.scan(&tick, &sensors_neutral, &matrix, &config).expect("Crypto 50/50 phải PASS!");
        assert!(
            (p_neutral.raw_score - p_forex.raw_score).abs() < 1e-12,
            "Crypto 50/50 ({}) phải bằng điểm tuyệt đối Forex ({})!",
            p_neutral.raw_score,
            p_forex.raw_score
        );

        // C. Crypto thuận dòng cực đại (flow = +1.0) -> tăng điểm nhưng KHÔNG bão hòa 1.00 trên nến CLV = 0.375
        let mut sensors_bull = sensors_forex.clone();
        sensors_bull.orderflow_imbalance = Arc::new(vec![1.0; len]);
        let p_bull = RangeOscScanner.scan(&tick, &sensors_bull, &matrix, &config).expect("Crypto thuận dòng phải PASS!");
        assert!(p_bull.raw_score > p_neutral.raw_score, "Orderflow thuận dòng phải tăng raw_score!");
        assert!(p_bull.raw_score < 0.90, "Orderflow +1.0 trên nến CLV 0.375 không được bão hòa sát 1.00 (nhận {})!", p_bull.raw_score);

        // D. Crypto ngược dòng mạnh (flow = -0.60) -> phạt mềm bình phương (1 - 0.6)^2 = 0.16
        let mut sensors_adverse = sensors_forex.clone();
        sensors_adverse.orderflow_imbalance = Arc::new(vec![-0.60; len]);
        let p_adverse = RangeOscScanner.scan(&tick, &sensors_adverse, &matrix, &config).expect("Crypto ngược dòng -0.60 vẫn trên sàn 0.05!");
        let expected_adverse = p_neutral.raw_score * 0.40_f64.powi(2);
        assert!(
            (p_adverse.raw_score - expected_adverse).abs() < 1e-12,
            "Soft Penalty ngược dòng sai lệch: nhận {}, kỳ vọng {}",
            p_adverse.raw_score,
            expected_adverse
        );
    }

    /// 🛡️ Chặng 2C — Test 5: Độ chính xác token giá siêu nhỏ ($0.000010), SL ngoài vách hộp, chặn dir_force=NaN & nến chết 0-vol
    #[test]
    fn test_range_sub_cent_token_precision_and_nan_dir_force_guard() {
        let len = 50;
        let i = len - 1;
        // Mô phỏng đồng meme giá siêu nhỏ quanh $0.00001000 (nhỏ hơn rất nhiều ngưỡng 1e-5 cũ)
        let opens = vec![0.00001050; len];
        let mut highs = vec![0.00001055; len];
        let mut lows = vec![0.00001045; len];
        let mut closes = vec![0.00001050; len];
        // Hộp: VAH = 0.00001100, VAL = 0.00001000, POC = 0.00001050, box_height = 0.00000100 (10%)
        highs[10] = 0.00001100; lows[10] = 0.00001090;
        lows[15] = 0.00001000; highs[15] = 0.00001010;
        // Nến i rút chân ngay vách đáy VAL = 0.00001000 (low = 0.00001002 > VAL -> SL phải neo dưới VAL - buffer!)
        lows[i] = 0.00001002;
        highs[i] = 0.00001015;
        closes[i] = 0.00001012; // CLV = +0.538

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![0.00000010; len]);
        sensors.vol_sma = Arc::new(vec![100.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        // 5A: Token siêu nhỏ bình thường -> PHẢI PASS và SL phải neo RA NGOÀI vách hộp VAL (SL < 0.00001000)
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
            .expect("Token giá siêu nhỏ $0.000010 PHẢI vượt qua guard <= 1e-12!");
        assert_eq!(prop.signal_type, SignalType::Long);
        let sl = prop.suggested_sl.expect("Phải có SL");
        assert!(sl < 0.00001000, "SL ({:.10}) PHẢI neo ra ngoài vách hộp VAL (0.00001000)!", sl);

        // 5B: dir_force = NaN -> PHẢI chặn an toàn
        let mut matrix_nan = MarketMatrixV3::default();
        matrix_nan.directional_force = Arc::new(vec![f64::NAN; len]);
        assert!(
            RangeOscScanner.scan(&tick_ok, &sensors, &matrix_nan, &config).is_none(),
            "RangeOscillator PHẢI VETO khi directional_force là NaN!"
        );

        // 5C: Nến chết volume = 0 trên sàn đang hoạt động (vol_sma = 100 > 0) -> PHẢI chặn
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
            "RangeOscillator PHẢI VETO nến chết volume = 0 khi sàn có thanh khoản (vol_sma > 0)!"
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.0; len]);

        // KỊCH BẢN A: Cây nến ngay trước đó (i - 1) nổ Volume xả thủng đáy (Breakdown)
        // Nến i hồi nhẹ lờ đờ tại sàn VAL -> PHẢI BỊ VETO (chống bẫy Retest sau Breakout)!
        let mut vol_z = vec![0.0; len];
        vol_z[i - 1] = 2.8; // Nổ Volume Z-Score >= 2.0
        sensors.vol_z_score = Arc::new(vol_z);

        // Nến i - 1: Xả đâm thủng VAL (Close = 1986, High = 2010, Low = 1985 -> CLV = -0.92 <= -0.70)
        highs[i - 1] = 2010.0;
        lows[i - 1] = 1985.0;
        closes[i - 1] = 1986.0;

        // Nến i: Nhịp nảy nhẹ (Close = 2012, CLV = +0.60)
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
        assert!(prop_retest.is_none(), "RangeBound PHẢI VETO nhịp nảy nhẹ sau khi cây nến trước đó vừa xả thủng đáy với Volume lớn!");

        // KỊCH BẢN B: Nến i nổ Volume lớn nhưng là cú rút chân Spring (Close >= VAL, CLV >= +0.35)
        // -> BẢO TOÀN SPRING: PHẢI ĐƯỢC DUYỆT!
        let mut vol_z_spring = vec![0.0; len];
        vol_z_spring[i] = 3.2; // Volume cực lớn do cá mập gom hàng tại đáy
        sensors.vol_z_score = Arc::new(vol_z_spring);

        // Nến i - 1 bình thường
        highs[i - 1] = 2060.0;
        lows[i - 1] = 2040.0;
        closes[i - 1] = 2050.0;

        // Nến i là nến Spring: quét râu xuống 1995 rồi rút chân đóng 2012 bên trong hộp (CLV = +0.70)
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
        assert!(prop_spring.is_some(), "RangeBound PHẢI DUYỆT cú Spring rút chân nổ Volume gom hàng (Bảo toàn Task 195)!");
        assert_eq!(prop_spring.unwrap().signal_type, SignalType::Long);
    }

    #[test]
    fn test_range_bound_rejects_sub_frictional_micro_range() {
        let len = 50;
        let i = len - 1;
        let config = HeliosConfigV3::default();
        // Với mặc định taker_fee_rate = 0.0004, slippage = 0.0002 -> roundtrip_friction = 0.0010 (0.10%)
        // Tại mức giá Close ~ 2000.0 -> Sàn kinh tế 3.0 * 0.0010 * 2000.0 = 6.0 USD
        // Giả lập thị trường ngủ đông cực đại: current_atr = 1.5 -> 2.0 * ATR = 3.0 USD (< 6.0 USD)
        // Hộp Micro-Range có VAL = 1998.0, VAH = 2002.0 -> box_height = 4.0 USD (>= 3.0 ATR nhưng < 6.0 sàn ma sát)
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2000.5; len];
        let mut lows = vec![1999.5; len];
        let mut closes = vec![2000.0; len];

        highs[15] = 2002.0; // VAH = 2002.0
        lows[20] = 1998.0;  // VAL = 1998.0 -> box_height = 4.0 < 6.0

        // Nến i rút chân tại VAL = 1998.0
        opens[i] = 1998.2;
        lows[i] = 1998.0;
        highs[i] = 1999.0;
        closes[i] = 1998.8;

        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![1.5; len]); // 2.0 * ATR = 3.0 < box_height = 4.0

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
            "RangeBound PHẢI TỪ CHỐI hộp Micro-Range (height = 4.0 < sàn chi phí ma sát 6.0) dù đã thỏa >= 2.0 ATR (3.0)!"
        );

        // Khi hộp mở rộng lên VAL = 1990.0, VAH = 2010.0 -> box_height = 20.0 >= max(3.0, 6.0) -> PHẢI ĐƯỢC DUYỆT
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
            "RangeBound PHẢI DUYỆT khi biên độ hộp (20.0) vượt qua cả sàn ATR (3.0) và sàn kinh tế (6.0)!"
        );
    }

    #[test]
    fn test_range_bound_dead_zone_exclusion_around_poc() {
        let len = 50;
        let i = len - 1;
        let mut config = HeliosConfigV3::default();
        // Cấu hình động dead_zone_ratio = 0.40 (vùng cấm 40% quanh POC: |delta_norm| < 0.40 bị chặn)
        config.tactical_sniper.range.dead_zone_ratio = 0.40;

        // Hộp chuẩn: VAL = 1960, VAH = 2040 -> POC = 2000, half_height = 40.0
        let mut opens = vec![2000.0; len];
        let mut highs = vec![2010.0; len];
        let mut lows = vec![1990.0; len];
        let mut closes = vec![2000.0; len];
        highs[15] = 2040.0;
        lows[20] = 1960.0;

        // Kịch bản 1: Giá nằm trong vùng cấm 40% quanh POC (Close = 1986 -> delta_norm = -14/40 = -0.35, |delta_norm| = 0.35 < 0.40)
        opens[i] = 1980.0;
        lows[i] = 1978.0;
        highs[i] = 1988.0;
        closes[i] = 1986.0; // CLV = +0.60 rất đẹp nhưng nằm trong vùng cấm 40% quanh POC

        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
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
            "RangeBound PHẢI CHẶN ĐỨNG lệnh nằm trong vùng cấm 40% quanh POC (|delta_norm| = 0.35 < 0.40)!"
        );

        // Kịch bản 2: Khi DNA mở rộng dead_zone_ratio = 0.65, nến ở |delta_norm| = 0.55 (Close = 1978) cũng phải bị chặn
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
            "RangeBound PHẢI TÔN TRỌNG gen dead_zone_ratio động (0.65) và chặn lệnh ở |delta_norm| = 0.55!"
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

        // Hộp cấu trúc chuẩn 40 nến: VAH = 2100.0, VAL = 2000.0, POC = 2050.0
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Nến i - 1: Cú rướn bứt phá giả ngoài trần VAH (High = 2118.0 > 2100.0 + 1.8 ATR)
        highs[i - 1] = 2118.0;
        lows[i - 1] = 2095.0;
        closes[i - 1] = 2105.0;

        // Nến i: Nến đỏ quay xe cắm ngược vào trong hộp (Confirmation bar)
        // High = 2102.0, Low = 2080.0, Close = 2082.0 <= VAH (2100.0)
        // CLV = (4164 - 2102 - 2080) / 22 = -18 / 22 = -0.818 <= -0.35
        // delta_norm = (2082 - 2050) / 50 = +0.64 >= 0.50 (ngoài Dead Zone)
        highs[i] = 2102.0;
        lows[i] = 2080.0;
        closes[i] = 2082.0;

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // ATR = 10.0, struct_sl_buffer_atr = 0.50 -> buffer = 5.0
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
            "RangeBound PHẢI DUYỆT Proposal Short khi nến i xác nhận đảo chiều chui vào trong hộp sau cú rướn UTAD ở nến i-1!"
        );
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Short);
        assert_eq!(p.suggested_tp, Some(2000.0), "TP Short phải hướng về sàn VAL (2000.0)");
        
        let sl = p.suggested_sl.unwrap();
        assert!(
            sl > 2118.0,
            "Stop Loss ({:.2}) BẮT BUỘC phải đặt trên đỉnh râu cao nhất của nến UTAD i-1 (2118.0)!",
            sl
        );
        let reward = 2082.0 - 2000.0;
        let risk = sl - 2082.0;
        let rr = reward / risk;
        assert!(rr >= 1.50, "Tỷ lệ R:R ({:.2}) phải đạt >= 1.50", rr);
    }

    #[test]
    fn test_range_bound_spring_multi_bar_reentry_protocol() {
        let len = 50;
        let i = len - 1;
        let opens = vec![2050.0; len];
        let mut highs = vec![2055.0; len];
        let mut lows = vec![2045.0; len];
        let mut closes = vec![2050.0; len];

        // Hộp cấu trúc: VAH = 2100.0, VAL = 2000.0, POC = 2050.0
        highs[10] = 2100.0; lows[10] = 2090.0;
        lows[15] = 2000.0; highs[15] = 2010.0;

        // Nến i - 1: Cú nhúng giả thủng sàn VAL (Low = 1982.0 < 2000.0 - 1.8 ATR)
        highs[i - 1] = 2005.0;
        lows[i - 1] = 1982.0;
        closes[i - 1] = 1995.0;

        // Nến i: Nến xanh rút chân đóng ngược vào trong hộp (Confirmation bar)
        // High = 2020.0, Low = 1998.0, Close = 2018.0 >= VAL (2000.0)
        // CLV = (4036 - 2020 - 1998) / 22 = +18 / 22 = +0.818 >= +0.35
        // delta_norm = (2018 - 2050) / 50 = -0.64 <= -0.50 (ngoài Dead Zone)
        highs[i] = 2020.0;
        lows[i] = 1998.0;
        closes[i] = 2018.0;

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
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
            "RangeBound PHẢI DUYỆT Proposal Long khi nến i xác nhận rút chân vào trong hộp sau cú Spring ở nến i-1!"
        );
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert_eq!(p.suggested_tp, Some(2100.0), "TP Long phải hướng về trần VAH (2100.0)");

        let sl = p.suggested_sl.unwrap();
        assert!(
            sl < 1982.0,
            "Stop Loss ({:.2}) BẮT BUỘC phải đặt dưới đáy nhúng thấp nhất của nến Spring i-1 (1982.0)!",
            sl
        );
        let reward = 2100.0 - 2018.0;
        let risk = 2018.0 - sl;
        let rr = reward / risk;
        assert!(rr >= 1.50, "Tỷ lệ R:R ({:.2}) phải đạt >= 1.50", rr);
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
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![-0.05; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeOscScanner PHẢI VETO bắt dao rơi khi BB Middle dốc xuống (-0.25 > 0.10)!");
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
        closes[i] = 1982.0; // Nến xanh rút chân tại VAL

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
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;
        config.tactical_sniper.range.struct_sl_buffer_atr = 0.30;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeOscScanner PHẢI sinh Proposal Long khi có nến xác nhận tại dải phẳng!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert!(p.raw_score >= 0.10);
        assert!(p.suggested_sl.is_some());
        assert!(p.suggested_tp.is_some());
        let tp = p.suggested_tp.unwrap();
        assert!((tp - 2050.0).abs() < 1.0, "TP ({}) phải hướng sang biên đối diện VAH 2050.0", tp);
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
            close: std::sync::Arc::new(vec![1970.0; len]), // Đâm thủng đáy dải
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
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "RangeOscScanner PHẢI VETO khi nến đỏ đâm thủng dải dưới (close 1970 < bb_lower 1980)!");
    }

    
    /// 🛡️ TODO-AUDIT-NEW-17 (TODO-SEN-08): Khử bom nổ chậm Panic Crash trong RangeOsc khi cảm biến rỗng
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

        // 1. Cảm biến hoàn toàn rỗng mặc định (ví dụ atr_sl chưa khởi tạo)
        let empty_sensors = HeliosSensors::default();
        let empty_matrix = MarketMatrixV3::default();
        let config = HeliosConfigV3::default();

        let scanner = RangeOscScanner;
        // Bắt buộc không được panic và trả về None an toàn
        let result = scanner.scan(&tick, &empty_sensors, &empty_matrix, &config);
        assert!(result.is_none(), "RangeOscScanner phải trả về None mà không panic khi cảm biến rỗng!");

        // 2. Cảm biến có BB nhưng atr_sl vẫn rỗng
        let mut partial_sensors = HeliosSensors::default();
        partial_sensors.bb_upper = std::sync::Arc::new(vec![105.0; len]);
        partial_sensors.bb_middle = std::sync::Arc::new(vec![100.0; len]);
        partial_sensors.bb_lower = std::sync::Arc::new(vec![95.0; len]);
        let partial_matrix = MarketMatrixV3::default();

        let result2 = scanner.scan(&tick, &partial_sensors, &partial_matrix, &config);
        assert!(result2.is_none(), "RangeOscScanner phải trả về None mà không panic khi atr_sl rỗng!");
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
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;
        config.tactical_sniper.range.struct_sl_buffer_atr = 1.0;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeOscScanner phải phê duyệt điểm vào Long!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);

        let tp = p.suggested_tp.expect("Phải có TP");
        let sl = p.suggested_sl.expect("Phải có SL");
        let entry = 1982.0;

        // Take Profit phải hướng sang biên trên VAH (2050.0), vượt xa trục giữa POC (2010.0)
        assert!(tp > 2010.0, "Take profit ({}) phải hướng sang biên trên, vượt xa trục giữa 2010.0!", tp);

        let risk = entry - sl;
        let reward = tp - entry;
        let rr_ratio = reward / risk;
        assert!(rr_ratio >= 1.50, "Tỷ lệ R:R ({:.2}) phải >= 1.50 để bảo đảm EV > 0 sau phí!", rr_ratio);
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
        // Nến Spring quét râu ra ngoài biên dưới VAL (1970.0) nhưng đóng nến rút chân vào trong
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
        config.tactical_sniper.range.max_adverse_force = 0.15;
        config.tactical_sniper.range.min_activation_score = 0.10;
        config.tactical_sniper.range.struct_sl_buffer_atr = 1.0;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![0.5; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.0; len]);

        let prop = RangeOscScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "RangeOscScanner phải phê duyệt cú rút chân Spring quét râu ngoài biên dưới!");
    }

    /// 🛡️ Tiểu chặng 5C-4 — Test 1: `RegCLV` diệt nhiễu 1-tick & từ chối khi `squeeze_intensity` rỗng/NaN (không fallback 0.0)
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // base_equiv_atr = 10 / sqrt(5) ≈ 4.472

        let mut matrix_ok = MarketMatrixV3::default();
        matrix_ok.directional_force = Arc::new(vec![0.0; len]);
        matrix_ok.squeeze_intensity = Arc::new(vec![0.20; len]);

        // A. Nến nhiễu 1-tick sát VAL: range = 0.05 (raw CLV = +1.00) nhưng RegCLV = 0.05 / 4.472 ≈ 0.011 < 0.35 -> BỊ DIỆT!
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
            "RegCLV PHẢI chặn nến nhiễu 1-tick tại biên VAL dù raw CLV = +1.0!"
        );

        // B. Nến nảy biên thật (range = 15 >= base_equiv_atr) nhưng thiếu dữ liệu squeeze_intensity (rỗng hoặc NaN) -> BỊ CHẶN!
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
            "Nến nảy biên thật với squeeze = 0.20 PHẢI PASS!"
        );

        // squeeze_intensity rỗng (thiếu dữ liệu) -> KHÔNG được fallback về 0.0
        let mut matrix_empty_sqz = MarketMatrixV3::default();
        matrix_empty_sqz.directional_force = Arc::new(vec![0.0; len]);
        assert!(
            RangeOscScanner.scan(&tick_ok, &sensors, &matrix_empty_sqz, &config).is_none(),
            "RangeOscillator PHẢI trả None khi matrix.squeeze_intensity rỗng (không fallback 0.0)!"
        );

        // squeeze_intensity = NaN -> PHẢI trả None
        let mut matrix_nan_sqz = MarketMatrixV3::default();
        matrix_nan_sqz.directional_force = Arc::new(vec![0.0; len]);
        matrix_nan_sqz.squeeze_intensity = Arc::new(vec![f64::NAN; len]);
        assert!(
            RangeOscScanner.scan(&tick_ok, &sensors, &matrix_nan_sqz, &config).is_none(),
            "RangeOscillator PHẢI trả None khi matrix.squeeze_intensity là NaN!"
        );
    }

    /// 🛡️ Tiểu chặng 5C-4 — Test 2: Chống `NaN.clamp()` cho config, chặn Crypto ngủ đông `vol = 0` khi `vol_z` hữu hạn, và guard nến `i - 1`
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

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);

        // A. Kiểm chứng chống NaN.clamp() / NaN.max() cho các tham số DNA & min_rr_ratio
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

        // B. Crypto ngủ đông: vol = 0.0, vol_sma chưa có/NaN NHƯNG vol_z_score hữu hạn -> has_volume = true -> PHẢI CHẶN!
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

        // Khi vol_sma rỗng VÀ vol_z_score rỗng (Forex 0-vol thuần) -> has_volume = false -> PASS!
        assert!(
            RangeOscScanner.scan(&tick_zero, &sensors, &matrix, &config).is_some(),
            "Forex 0-vol thuần (vol_sma & vol_z rỗng) PHẢI PASS!"
        );

        // Khi vol_z_score hữu hạn (Crypto đang ngủ đông vol = 0) -> has_volume = true -> PHẢI CHẶN!
        let mut sensors_sleep = sensors.clone();
        sensors_sleep.vol_z_score = Arc::new(vec![-0.5; len]);
        assert!(
            RangeOscScanner.scan(&tick_zero, &sensors_sleep, &matrix, &config).is_none(),
            "Crypto ngủ đông vol = 0 khi vol_z_score hữu hạn PHẢI bị chặn theo hợp đồng has_volume 5/5!"
        );

        // C. Guard nến i - 1 hỏng dữ liệu (prev_high < prev_low) -> PHẢI CHẶN!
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
            "RangeOscillator PHẢI chặn khi nến i - 1 có dữ liệu hỏng prev_high < prev_low!"
        );
    }

    /// 🛡️ Chặng 5 Vòng 2 — Guard 7 [H-V2-08]: "Hộp sạch sau cú sốc" (FlashCrashBreaker shock_atr_threshold)
    /// - Nếu có nến sốc gần cuối khiến đoạn sau sốc < 10 nến -> return None.
    /// - Nếu có nến sốc ở đầu cửa sổ (phóng đỉnh 2200) nhưng đoạn sau sốc đủ >= 10 nến dựng hộp mới sạch [2000, 2100]
    ///   -> PHẢI cắt bỏ quá khứ từ shock_idx trở về trước, chỉ dựng hộp mới (TP = 2100.0, KHÔNG bị nhiễm 2200.0).
    #[test]
    fn test_range_guard_7_clean_box_after_shock_candle() {
        let len = 50;
        let i = len - 1; // 49, base_end = 48
        let config = HeliosConfigV3::default(); // shock_atr_threshold = 4.0, atr_tf = 5m
        let mut sensors = HeliosSensors::default();
        sensors.atr_sl = Arc::new(vec![10.0; len]); // base_equiv_atr ≈ 4.472 -> shock_range_limit ≈ 17.89

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);

        // Kịch bản A: Nến sốc tại idx = 40 (còn base_end - 41 = 48 - 41 = 7 < 10 nến sau sốc) -> PHẢI TRẢ VỀ None!
        let opens_a = vec![2050.0; len];
        let mut highs_a = vec![2055.0; len];
        let mut lows_a = vec![2045.0; len];
        let mut closes_a = vec![2050.0; len];
        // Hộp cũ đẹp trước khi sốc
        highs_a[10] = 2100.0; lows_a[10] = 2090.0;
        lows_a[15] = 2000.0; highs_a[15] = 2010.0;
        // Cú sốc biên độ 50.0 >= 17.89 tại idx = 40
        highs_a[40] = 2080.0;
        lows_a[40] = 2030.0;
        // Nến i rút chân đẹp tại VAL = 2000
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
            "Guard 7: Khi đoạn sau cú sốc có < 10 nến (7 nến), RangeOscillator PHẢI trả về None!"
        );

        // Kịch bản B: Nến sốc cực đại tại idx = 18 (phóng đỉnh 2200.0, đáy 2100.0 -> range 100.0 >= 17.89),
        // sau đó hình thành hộp mới sạch trên 19..48 (29 >= 10 nến) với VAH = 2100.0, VAL = 2000.0, POC = 2050.0
        let opens_b = vec![2050.0; len];
        let mut highs_b = vec![2055.0; len];
        let mut lows_b = vec![2045.0; len];
        let mut closes_b = vec![2050.0; len];
        // Nến sốc cũ tại idx = 18 (sẽ bị cắt sạch)
        highs_b[18] = 2200.0;
        lows_b[18] = 2100.0;
        // Hộp mới sạch hình thành sau cú sốc (idx = 22 và idx = 26)
        highs_b[22] = 2100.0; lows_b[22] = 2090.0; // VAH mới = 2100.0
        lows_b[26] = 2000.0; highs_b[26] = 2010.0; // VAL mới = 2000.0 (idx 27..47 có high=2055 >= POC 2050 -> hồi POC đạt)
        // Nến i rút chân tại VAL mới = 2000.0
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
            .expect("Guard 7: Hộp mới sạch >= 10 nến sau cú sốc PHẢI ĐẬU!");
        assert_eq!(prop_b.signal_type, SignalType::Long);
        assert_eq!(
            prop_b.suggested_tp,
            Some(2100.0),
            "Guard 7: Hộp mới PHẢI cắt sạch đỉnh sốc cũ 2200.0 và dựng VAH mới = 2100.0!"
        );

        // Kịch bản C: shock_atr_threshold = NaN -> PHẢI chặn an toàn (không để NaN.clamp() lọt qua)
        let mut cfg_nan = config.clone();
        cfg_nan.circuit_breaker.shock_atr_threshold = f64::NAN;
        assert!(
            RangeOscScanner.scan(&tick_b, &sensors, &matrix, &cfg_nan).is_none(),
            "Guard 7: Khi circuit_breaker.shock_atr_threshold là NaN PHẢI trả về None!"
        );
    }


}

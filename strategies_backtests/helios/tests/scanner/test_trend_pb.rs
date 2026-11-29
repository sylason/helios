#[cfg(test)]
mod tests {
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::actions::Action;
    use ferro_trade::broker::position::Position;
    use ferro_trade::broker::trade::Trade;
    use ferro_trade::data::{DataView, RawDataCache, Timeframe};
    use ferro_trade::strategy::TickContext;
    use helios::arbiter::{ScannerId, SignalType, TacticalScanner};
    use helios::config::HeliosConfigV3;
    use helios::matrix::MarketMatrixV3;
    use helios::scanners::trend_pb::TrendPBScanner;
    use helios::strategy::sensors::HeliosSensors;
    use smallvec::SmallVec;
    use std::collections::HashMap;
    use std::sync::Arc;

    struct CandleMockInput {
        opens: Vec<f64>,
        highs: Vec<f64>,
        lows: Vec<f64>,
        closes: Vec<f64>,
        volumes: Vec<f64>,
        taker_buy_volumes: Option<Vec<f64>>,
    }

    impl CandleMockInput {
        fn uniform(len: usize, open: f64, high: f64, low: f64, close: f64, volume: f64) -> Self {
            Self {
                opens: vec![open; len],
                highs: vec![high; len],
                lows: vec![low; len],
                closes: vec![close; len],
                volumes: vec![volume; len],
                taker_buy_volumes: None,
            }
        }
    }

    fn build_tick_components(
        input: CandleMockInput,
    ) -> (DataView, IndicatorManager, SmallVec<[Action; 4]>, Vec<Trade>) {
        let len = input.closes.len();
        let mut custom_columns = HashMap::new();
        if let Some(tbv) = input.taker_buy_volumes {
            custom_columns.insert("TakerBuyVolume".to_string(), Arc::new(tbv));
        }
        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(input.opens),
            high: Arc::new(input.highs),
            low: Arc::new(input.lows),
            close: Arc::new(input.closes),
            volume: Arc::new(input.volumes),
            custom_columns,
            base_bar_ns: 60_000_000_000,
        };
        (
            DataView::new(raw_cache),
            IndicatorManager::new(),
            SmallVec::new(),
            Vec::new(),
        )
    }

    fn base_sensors(len: usize, kama_mid: f64, atr: f64, z_score: f64, vol_sma: f64) -> HeliosSensors {
        let mut s = HeliosSensors::default();
        s.kama_trend = Arc::new(vec![kama_mid; len]);
        s.kama_trend_atr = Arc::new(vec![atr * 3.0_f64.sqrt(); len]);
        s.atr_sl = Arc::new(vec![atr; len]);
        s.atr_signal = Arc::new(vec![atr; len]);
        s.z_score_trend = Arc::new(vec![z_score; len]);
        s.vol_sma = Arc::new(vec![vol_sma; len]);
        s
    }

    fn base_matrix(len: usize, dir_force: f64) -> MarketMatrixV3 {
        let mut m = MarketMatrixV3::default();
        m.directional_force = Arc::new(vec![dir_force; len]);
        m
    }

    #[test]
    fn test_trend_pb_long_and_short_pullback_and_sideways_pause() {
        let len = 10;
        let i = len - 1;
        let config = HeliosConfigV3::default();

        // 1. Long Pullback (Kiểu 1 lùi về gần KAMA)
        let mut inp_long = CandleMockInput::uniform(len, 2000.0, 2006.0, 1998.0, 2005.0, 1000.0);
        // Nến i: CLV = (2*2005 - 2006 - 1998)/(2006 - 1998) = 6/8 = 0.75 >= 0.20, close >= prev_low
        inp_long.lows[i - 1] = 1996.0;
        inp_long.lows[i] = 1998.0;
        let (dv, im, mut act, tr) = build_tick_components(inp_long);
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
        let sensors = base_sensors(len, 2000.0, 4.0, 0.5, 800.0);
        let matrix = base_matrix(len, 0.15);

        let prop_long = TrendPBScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop_long.is_some(), "Phải phát tín hiệu Long ở nhịp hồi sát KAMA");
        let p_long = prop_long.unwrap();
        assert_eq!(p_long.signal_type, SignalType::Long);
        assert_eq!(p_long.scanner_id, ScannerId::TrendPullback);
        assert!(p_long.suggested_tp.is_none(), "TrendPullback phải ủy quyền TP cho Trailing Stop (TP = None)");

        // 2. Long Sideways Pause (Kiểu 2: giá nghỉ đi ngang cao hơn đáy nến trước, chờ KAMA dâng lên đón)
        let mut inp_pause = CandleMockInput::uniform(len, 2003.0, 2007.0, 2001.0, 2006.0, 900.0);
        inp_pause.lows[i - 1] = 1999.0;
        inp_pause.opens[i - 1] = 2000.0;
        inp_pause.closes[i - 1] = 2004.0; // Nến trước xanh nhẹ; Kiểu 2 vẫn hợp lệ vì gần KAMA
        let (dv_p, im_p, mut act_p, tr_p) = build_tick_components(inp_pause);
        let tick_p = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_p,
            indicator_manager: &im_p,
            trades: &tr_p,
            last_closed_trade: None,
            actions: &mut act_p,
            position: Position::default(),
        };
        let prop_pause = TrendPBScanner.scan(&tick_p, &sensors, &matrix, &config);
        assert!(prop_pause.is_some(), "Kiểu 2 (nghỉ đi ngang gần KAMA, không đếm màu nến i-1) phải được duyệt");

        // 3. Short Symmetric Pullback
        let mut inp_short = CandleMockInput::uniform(len, 2000.0, 2003.0, 1994.0, 1995.0, 1000.0);
        inp_short.highs[i - 1] = 2004.0;
        let (dv_s, im_s, mut act_s, tr_s) = build_tick_components(inp_short);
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
        let sensors_s = base_sensors(len, 2000.0, 4.0, -0.5, 800.0);
        let matrix_s = base_matrix(len, -0.15);
        let prop_short = TrendPBScanner.scan(&tick_s, &sensors_s, &matrix_s, &config);
        assert!(prop_short.is_some(), "Short Pullback đối xứng phải phát tín hiệu");
        let p_short = prop_short.unwrap();
        assert_eq!(p_short.signal_type, SignalType::Short);
        assert!(p_short.suggested_tp.is_none());

        // 4. Lực định hướng yếu hơn min_directional_force bị chặn
        let matrix_weak = base_matrix(len, 0.02);
        assert!(TrendPBScanner.scan(&tick, &sensors, &matrix_weak, &config).is_none());
    }

    #[test]
    fn test_trend_pb_bipolar_clv_allows_red_hammer_blocks_weak_close() {
        let len = 10;
        let i = len - 1;
        let config = HeliosConfigV3::default(); // min_clv = 0.20
        let sensors = base_sensors(len, 1998.0, 5.0, 0.0, 1000.0);
        let matrix = base_matrix(len, 0.20);

        // 1. Nến Hammer thân đỏ rút chân mạnh: Open=2000, Close=1999.5, High=2001, Low=1995 -> CLV = +0.50 >= 0.20
        let mut inp_hammer = CandleMockInput::uniform(len, 2000.0, 2005.0, 1995.0, 1999.0, 1000.0);
        inp_hammer.opens[i] = 2000.0;
        inp_hammer.highs[i] = 2001.0;
        inp_hammer.lows[i] = 1995.0;
        inp_hammer.closes[i] = 1999.5;
        let (dv_h, im_h, mut act_h, tr_h) = build_tick_components(inp_hammer);
        let tick_h = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_h,
            indicator_manager: &im_h,
            trades: &tr_h,
            last_closed_trade: None,
            actions: &mut act_h,
            position: Position::default(),
        };
        assert!(
            TrendPBScanner.scan(&tick_h, &sensors, &matrix, &config).is_some(),
            "Nến Hammer thân đỏ CLV = +0.50 phải được phép vào Long"
        );

        // 2. Nến đóng ở 20% dưới đáy: High=2006, Low=1996, Close=1998 -> (C-L)/span = 0.20 nhưng CLV lưỡng cực = -0.60 < 0.20!
        let mut inp_weak = CandleMockInput::uniform(len, 2003.0, 2006.0, 1996.0, 2000.0, 1000.0);
        inp_weak.highs[i] = 2006.0;
        inp_weak.lows[i] = 1996.0;
        inp_weak.closes[i] = 1998.0;
        let (dv_w, im_w, mut act_w, tr_w) = build_tick_components(inp_weak);
        let tick_w = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_w,
            indicator_manager: &im_w,
            trades: &tr_w,
            last_closed_trade: None,
            actions: &mut act_w,
            position: Position::default(),
        };
        assert!(
            TrendPBScanner.scan(&tick_w, &sensors, &matrix, &config).is_none(),
            "Nến đóng cửa ở 20% dưới đáy (CLV lưỡng cực = -0.60) bắt buộc bị chặn"
        );

        // 3. Nến Marubozu đỏ đặc ruột (CLV = -1.0) bị chặn
        let mut inp_maru = CandleMockInput::uniform(len, 2005.0, 2005.0, 1990.0, 1990.0, 1000.0);
        inp_maru.opens[i] = 2005.0;
        inp_maru.highs[i] = 2005.0;
        inp_maru.lows[i] = 1990.0;
        inp_maru.closes[i] = 1990.0;
        let (dv_m, im_m, mut act_m, tr_m) = build_tick_components(inp_maru);
        let tick_m = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_m,
            indicator_manager: &im_m,
            trades: &tr_m,
            last_closed_trade: None,
            actions: &mut act_m,
            position: Position::default(),
        };
        assert!(TrendPBScanner.scan(&tick_m, &sensors, &matrix, &config).is_none());
    }

    #[test]
    fn test_trend_pb_blocks_falling_knife_violating_prev_bar_structure() {
        let len = 10;
        let i = len - 1;
        let config = HeliosConfigV3::default();
        let sensors = base_sensors(len, 2000.0, 6.0, 0.0, 1000.0);

        // Long: CLV tốt (+0.30 >= 0.20) và delta_kama nằm trong hộp, nhưng close = 1996.5 < prev_low = 1998.0 -> Dao rơi!
        let mut inp_long = CandleMockInput::uniform(len, 2000.0, 2005.0, 1998.0, 2002.0, 1000.0);
        inp_long.highs[i] = 2000.0;
        inp_long.lows[i] = 1990.0;
        inp_long.closes[i] = 1996.5; // CLV = (2*1996.5 - 3990)/10 = +0.30 >= 0.20, nhưng close < prev_low (1998.0)
        let (dv_l, im_l, mut act_l, tr_l) = build_tick_components(inp_long);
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
        let matrix_l = base_matrix(len, 0.20);
        assert!(
            TrendPBScanner.scan(&tick_l, &sensors, &matrix_l, &config).is_none(),
            "Phải chặn bắt dao rơi Long khi close < prev_low dù có râu dưới rút nhẹ"
        );

        // Short: -CLV = +0.30 >= 0.20, nhưng close = 2005.5 > prev_high = 2004.0 -> Đâm thủng đỉnh nến trước!
        let mut inp_short = CandleMockInput::uniform(len, 2000.0, 2004.0, 1996.0, 1998.0, 1000.0);
        inp_short.highs[i] = 2012.0;
        inp_short.lows[i] = 2002.0;
        inp_short.closes[i] = 2005.5;
        let (dv_s, im_s, mut act_s, tr_s) = build_tick_components(inp_short);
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
        let matrix_s = base_matrix(len, -0.20);
        assert!(
            TrendPBScanner.scan(&tick_s, &sensors, &matrix_s, &config).is_none(),
            "Phải chặn Short khi close > prev_high"
        );
    }

    #[test]
    fn test_trend_pb_two_bar_structural_sl_and_buffer_up_to_2_50() {
        let len = 10;
        let i = len - 1;
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.pullback.struct_sl_buffer_atr = 0.50;

        // 1. Bảo vệ đáy cụm 2 nến (prev_low = 1990.0 < low[i] = 2000.0) & không bị hút về KAMA (1950.0)
        let mut inp = CandleMockInput::uniform(len, 2001.0, 2006.0, 1998.0, 2004.0, 1000.0);
        inp.lows[i - 1] = 1990.0;
        inp.lows[i] = 2000.0;
        inp.highs[i] = 2005.0;
        inp.closes[i] = 2004.0;
        let (dv, im, mut act, tr) = build_tick_components(inp);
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
        let mut sensors = base_sensors(len, 1996.0, 4.0, 0.2, 1000.0);
        let matrix = base_matrix(len, 0.20);

        let prop = TrendPBScanner.scan(&tick, &sensors, &matrix, &config).unwrap();
        let sl = prop.suggested_sl.unwrap();
        // low.min(prev_low) = 1990.0, buffer = 4.0 * 0.50 = 2.0 -> SL = 1988.0
        assert!((sl - 1988.0).abs() < 1e-4, "SL phải neo tại đáy 2 nến 1988.0, nhận {}", sl);

        // 2. Nâng struct_sl_buffer_atr tới mức trần DNA 2.50 ATR (không bị cắt cụt ở 2.00)
        config.tactical_sniper.pullback.struct_sl_buffer_atr = 2.50;
        sensors.atr_sl = Arc::new(vec![5.0; len]); // buffer = 5.0 * 2.50 = 12.5 -> 1990.0 - 12.5 = 1977.5
        let prop_wide = TrendPBScanner.scan(&tick, &sensors, &matrix, &config).unwrap();
        let sl_wide = prop_wide.suggested_sl.unwrap();
        assert!(
            (sl_wide - 1977.5).abs() < 1e-4,
            "SL phải hỗ trợ buffer 2.50 ATR (1977.5), thực tế {}",
            sl_wide
        );
    }

    #[test]
    fn test_trend_pb_asymmetric_kama_zones_and_mtf_scale_invariance() {
        let len = 10;
        let i = len - 1;
        let mut config = HeliosConfigV3::default();
        // Thiết lập cố tình inval_floor (1.00) > max_dist (0.50) để chứng minh không bị sat_proximity cắt về 0.0
        config.indicators.macro_timeframe = Timeframe::T15m;
        config.indicators.atr_signal.timeframe = Timeframe::T5m;
        config.tactical_sniper.pullback.max_pullback_dist_atr = 0.50;
        config.tactical_sniper.pullback.invalidation_buffer_atr = 1.00;

        let inp = CandleMockInput::uniform(len, 2000.0, 2008.0, 1998.0, 2006.0, 1000.0);
        let (dv, im, mut act, tr) = build_tick_components(inp);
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
        let atr = 10.0;
        let kama_equiv_atr = atr * 3.0_f64.sqrt(); // ~17.3205
        let matrix = base_matrix(len, 0.15);

        // 1. Nhúng dưới KAMA ở mức delta_kama = -0.80 (-1.00 <= -0.80 < -0.50)
        // KAMA = close + 0.80 * kama_equiv_atr
        let kama_above = 2006.0 + 0.80 * kama_equiv_atr;
        let sensors_in = base_sensors(len, kama_above, atr, 0.0, 1000.0);
        let prop = TrendPBScanner.scan(&tick, &sensors_in, &matrix, &config);
        assert!(
            prop.is_some(),
            "Khi inval_floor (1.00) > max_dist (0.50) và delta_kama = -0.80, f_dist phải dùng inval_floor và phát tín hiệu"
        );

        // 2. Gãy sâu dưới -inval_floor (-1.05 < -1.00) -> Bị chặn
        let kama_break = 2006.0 + 1.05 * kama_equiv_atr;
        let sensors_break = base_sensors(len, kama_break, atr, 0.0, 1000.0);
        assert!(TrendPBScanner.scan(&tick, &sensors_break, &matrix, &config).is_none());

        // 3. Lơ lửng xa trên +max_dist (+0.55 > +0.50) -> Bị chặn
        let kama_float = 2006.0 - 0.55 * kama_equiv_atr;
        let sensors_float = base_sensors(len, kama_float, atr, 0.0, 1000.0);
        assert!(TrendPBScanner.scan(&tick, &sensors_float, &matrix, &config).is_none());
    }

    #[test]
    fn test_trend_pb_boundary_z_allows_strong_trend_blocks_climax() {
        let len = 10;
        let i = len - 1;
        let config = HeliosConfigV3::default(); // max_boundary_z = 1.60

        // Long: Z = +1.20 PASS, Z = +1.80 VETO
        let inp_l = CandleMockInput::uniform(len, 2000.0, 2008.0, 1998.0, 2006.0, 1000.0);
        let (dv_l, im_l, mut act_l, tr_l) = build_tick_components(inp_l);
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
        let matrix_l = base_matrix(len, 0.25);
        assert!(TrendPBScanner.scan(&tick_l, &base_sensors(len, 2000.0, 10.0, 1.20, 1000.0), &matrix_l, &config).is_some());
        assert!(TrendPBScanner.scan(&tick_l, &base_sensors(len, 2000.0, 10.0, 1.80, 1000.0), &matrix_l, &config).is_none());

        // Short: Z = -1.20 PASS, Z = -1.80 VETO
        let inp_s = CandleMockInput::uniform(len, 2000.0, 2002.0, 1992.0, 1994.0, 1000.0);
        let (dv_s, im_s, mut act_s, tr_s) = build_tick_components(inp_s);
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
        let matrix_s = base_matrix(len, -0.25);
        assert!(TrendPBScanner.scan(&tick_s, &base_sensors(len, 2000.0, 10.0, -1.20, 1000.0), &matrix_s, &config).is_some());
        assert!(TrendPBScanner.scan(&tick_s, &base_sensors(len, 2000.0, 10.0, -1.80, 1000.0), &matrix_s, &config).is_none());
    }

    #[test]
    fn test_trend_pb_sub_cent_precision_and_safety_guards() {
        let len = 10;
        let i = len - 1;
        let config = HeliosConfigV3::default();
        let atr = 1e-7_f64;

        // 1. Token giá siêu nhỏ ($0.000010 PEPE/SHIB): hợp lệ sát KAMA -> PASS chính xác
        let inp_ok = CandleMockInput::uniform(len, 0.00001000, 0.00001015, 0.00000995, 0.00001010, 1e9);
        let (dv_ok, im_ok, mut act_ok, tr_ok) = build_tick_components(inp_ok);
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
        let sensors_ok = base_sensors(len, 0.00001000, atr, 0.3, 1e9);
        let matrix_ok = base_matrix(len, 0.15);
        let prop_ok = TrendPBScanner.scan(&tick_ok, &sensors_ok, &matrix_ok, &config);
        assert!(prop_ok.is_some(), "Token $0.000010 với ATR = 1e-7 phải pass chính xác");
        assert!(prop_ok.unwrap().suggested_sl.unwrap() < 0.00001010);

        // 2. Sập -5 ATR dưới KAMA ($0.0000090 vs KAMA $0.0000100) phải bị chặn (không bị .max(1e-5) bóp méo!)
        let mut inp_crash = CandleMockInput::uniform(len, 0.0000090, 0.0000091, 0.0000088, 0.00000905, 1e9);
        inp_crash.lows[i - 1] = 0.0000088;
        let (dv_c, im_c, mut act_c, tr_c) = build_tick_components(inp_crash);
        let tick_c = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_c,
            indicator_manager: &im_c,
            trades: &tr_c,
            last_closed_trade: None,
            actions: &mut act_c,
            position: Position::default(),
        };
        assert!(
            TrendPBScanner.scan(&tick_c, &sensors_ok, &matrix_ok, &config).is_none(),
            "Cú sập -5 ATR dưới KAMA trên token $0.000010 bắt buộc bị chặn"
        );

        // 3. Chặn tường minh matrix.directional_force[i] = NaN (tránh bị fallback nuốt thành 0.0)
        let matrix_nan = base_matrix(len, f64::NAN);
        assert!(TrendPBScanner.scan(&tick_ok, &sensors_ok, &matrix_nan, &config).is_none());

        // 4. Cảm biến rỗng không panic & i == 0 trả về None
        assert!(TrendPBScanner.scan(&tick_ok, &HeliosSensors::default(), &matrix_ok, &config).is_none());
        let tick_zero = TickContext {
            i: 0,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &tr_ok,
            last_closed_trade: None,
            actions: &mut act_ok,
            position: Position::default(),
        };
        assert!(TrendPBScanner.scan(&tick_zero, &sensors_ok, &matrix_ok, &config).is_none());

        // 5. Nến chết 0-vol trên sàn hoạt động (vol_sma > 0) bị chặn; cạn cung (vol = 50 > 0) được phép
        let mut inp_dead = CandleMockInput::uniform(len, 2000.0, 2008.0, 1998.0, 2006.0, 1000.0);
        inp_dead.volumes[i] = 0.0;
        let (dv_d, im_d, mut act_d, tr_d) = build_tick_components(inp_dead);
        let tick_d = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_d,
            indicator_manager: &im_d,
            trades: &tr_d,
            last_closed_trade: None,
            actions: &mut act_d,
            position: Position::default(),
        };
        let sensors_active = base_sensors(len, 2000.0, 5.0, 0.2, 1000.0);
        assert!(TrendPBScanner.scan(&tick_d, &sensors_active, &matrix_ok, &config).is_none());

        let mut inp_dry = CandleMockInput::uniform(len, 2000.0, 2008.0, 1998.0, 2006.0, 1000.0);
        inp_dry.volumes[i] = 50.0;
        let (dv_dry, im_dry, mut act_dry, tr_dry) = build_tick_components(inp_dry);
        let tick_dry = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_dry,
            indicator_manager: &im_dry,
            trades: &tr_dry,
            last_closed_trade: None,
            actions: &mut act_dry,
            position: Position::default(),
        };
        assert!(TrendPBScanner.scan(&tick_dry, &sensors_active, &matrix_ok, &config).is_some());
    }

    #[test]
    fn test_trend_pb_orderflow_soft_penalty_and_forex_zero_vol_fairness() {
        let len = 10;
        let i = len - 1;
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.pullback.min_activation_score = 0.50;

        let matrix = base_matrix(len, 0.15);

        // 1. Forex / Chứng khoán (vol = 0, vol_sma = 0, không có TakerBuyVolume -> flow_imb = NaN)
        let inp_fx = CandleMockInput::uniform(len, 1.1000, 1.1020, 1.0990, 1.1014, 0.0);
        let (dv_fx, im_fx, mut act_fx, tr_fx) = build_tick_components(inp_fx);
        let tick_fx = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_fx,
            indicator_manager: &im_fx,
            trades: &tr_fx,
            last_closed_trade: None,
            actions: &mut act_fx,
            position: Position::default(),
        };
        let sensors_fx = base_sensors(len, 1.1010, 0.0020, 0.2, 0.0);
        let prop_fx = TrendPBScanner.scan(&tick_fx, &sensors_fx, &matrix, &config).unwrap();

        // 2. Crypto trung tính 50/50 (TakerBuyVolume = 50% Volume -> flow_imb = 0.0) ở cùng tỷ lệ hình học
        let mut inp_neu = CandleMockInput::uniform(len, 1.1000, 1.1020, 1.0990, 1.1014, 1000.0);
        inp_neu.taker_buy_volumes = Some(vec![500.0; len]);
        let (dv_n, im_n, mut act_n, tr_n) = build_tick_components(inp_neu);
        let tick_n = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_n,
            indicator_manager: &im_n,
            trades: &tr_n,
            last_closed_trade: None,
            actions: &mut act_n,
            position: Position::default(),
        };
        let sensors_crypto = base_sensors(len, 1.1010, 0.0020, 0.2, 1000.0);
        let prop_neu = TrendPBScanner.scan(&tick_n, &sensors_crypto, &matrix, &config).unwrap();
        assert!(
            (prop_fx.raw_score - prop_neu.raw_score).abs() < 1e-12,
            "Forex (flow NaN) phải ngang điểm tuyệt đối Crypto trung tính 50/50: fx={}, neu={}",
            prop_fx.raw_score,
            prop_neu.raw_score
        );

        // 3. Crypto thuận dòng Taker mạnh (90% mua chủ động -> flow_imb = +0.80) -> tăng điểm mượt
        let mut inp_bull = CandleMockInput::uniform(len, 1.1000, 1.1020, 1.0990, 1.1014, 1000.0);
        inp_bull.taker_buy_volumes = Some(vec![900.0; len]);
        let (dv_b, im_b, mut act_b, tr_b) = build_tick_components(inp_bull);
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
        let prop_bull = TrendPBScanner.scan(&tick_b, &sensors_crypto, &matrix, &config).unwrap();
        assert!(prop_bull.raw_score > prop_neu.raw_score);

        // 4. Crypto Taker xả ngược mạnh (5% mua chủ động -> flow_imb = -0.90) -> phạt bình phương 0.01x -> dưới 0.50 -> VETO
        let mut inp_trap = CandleMockInput::uniform(len, 1.1000, 1.1020, 1.0990, 1.1014, 1000.0);
        inp_trap.taker_buy_volumes = Some(vec![50.0; len]);
        let (dv_t, im_t, mut act_t, tr_t) = build_tick_components(inp_trap);
        let tick_t = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_t,
            indicator_manager: &im_t,
            trades: &tr_t,
            last_closed_trade: None,
            actions: &mut act_t,
            position: Position::default(),
        };
        assert!(
            TrendPBScanner.scan(&tick_t, &sensors_crypto, &matrix, &config).is_none(),
            "Phạt mềm Orderflow ngược dòng phải kéo điểm xuống dưới min_activation_score"
        );
    }

    /// 🛡️ Tiểu chặng 5C-2 (5C2-RegCLV) — Test 1: Chặn nến rác 1-tick (#31), giữ mượt VCP (#30),
    /// giữ nguyên 100% điểm nến lớn khi đấu thầu MomentumIgnition & bất biến atr.timeframe.
    #[test]
    fn test_trend_pb_5c2_regularized_clv_blocks_micro_tick_preserves_vcp() {
        let len = 10;
        let i = len - 1;
        // ATR(5m) = 2.13912 -> base_equiv_atr(1m) = 2.13912 / sqrt(5) ≈ 0.9566
        let atr_5m = 2.13912;
        let base_equiv = atr_5m / 5.0_f64.sqrt();

        let run_bar = |span: f64, min_clv: f64, atr_val: f64, atr_tf: Timeframe| -> Option<f64> {
            let mut config = HeliosConfigV3::default();
            config.indicators.macro_timeframe = Timeframe::T15m;
            config.indicators.atr_signal.timeframe = atr_tf;
            config.tactical_sniper.pullback.min_clv = min_clv;

            let open = 1719.80;
            let low = 1719.80;
            let high = low + span;
            let close = high; // CLV thô = +1.00 tuyệt đối!
            let mut inp = CandleMockInput::uniform(len, open, high, low, close, 1000.0);
            inp.lows[i - 1] = low - 0.1;
            let (dv, im, mut act, tr) = build_tick_components(inp);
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
            let mut sensors = base_sensors(len, close - 0.2, atr_val, 0.5, 1000.0);
            // Giữ cố định kama_trend_atr (khung vĩ mô 15m) khi thay đổi atr_signal.timeframe (1m vs 5m)
            sensors.kama_trend_atr = Arc::new(vec![atr_5m * 3.0_f64.sqrt(); len]);
            let matrix = base_matrix(len, 0.20);
            TrendPBScanner.scan(&tick, &sensors, &matrix, &config).map(|p| p.raw_score)
        };

        // 1. Ca nến rác 1-tick (#31: span = 0.15 USD = 0.157x base_equiv_atr) -> CLV_reg = +0.157 < 0.20 -> PHẢI VETO!
        assert!(
            run_bar(0.15, 0.20, atr_5m, Timeframe::T5m).is_none(),
            "5C2-RegCLV PHẢI chặn nến rác 1-tick #31 (0.16x base_equiv_atr)!"
        );

        // Ngay cả khi GA hạ min_clv xuống 0.10, điểm CLV_reg của nến 1-tick vẫn bị dìm thấp hơn hẳn nến chuẩn (hết bơm ảo 0.98)
        let score_micro = run_bar(0.15, 0.10, atr_5m, Timeframe::T5m).expect("min_clv=0.10 cho phép kiểm tra dìm điểm");
        let score_normal = run_bar(1.50, 0.10, atr_5m, Timeframe::T5m).expect("nến chuẩn 1.57x pass");
        assert!(
            score_micro < 0.60 && score_normal - score_micro > 0.35,
            "Nến 1-tick phải bị dìm sâu ({:.3}) so với nến chuẩn ({:.3})!",
            score_micro,
            score_normal
        );

        // 2. Ca VCP nghỉ chặt (#30: span = 0.64x base_equiv_atr, đóng sát đỉnh CLV_raw=1.0 -> CLV_reg=0.64) -> PHẢI DUYỆT!
        let vcp_span = 0.64 * base_equiv;
        assert!(
            run_bar(vcp_span, 0.20, atr_5m, Timeframe::T5m).is_some(),
            "5C2-RegCLV PHẢI bảo toàn nhịp nghỉ chặt VCP #30 (0.64x base_equiv_atr)!"
        );

        // 3. Bất biến atr.timeframe: ATR(1m) = base_equiv vs ATR(5m) = base_equiv*sqrt(5) cho raw_score khớp 100%
        let s_1m = run_bar(vcp_span, 0.20, base_equiv, Timeframe::T1m).expect("ATR(1m) PASS!");
        let s_5m = run_bar(vcp_span, 0.20, atr_5m, Timeframe::T5m).expect("ATR(5m) PASS!");
        assert!(
            (s_1m - s_5m).abs() < 1e-12,
            "CLV_reg & raw_score phải bất biến 100% giữa ATR(1m)={} và ATR(5m)={}!",
            s_1m,
            s_5m
        );
    }

    /// 🛡️ Tiểu chặng 5C-2 (5C2-RegCLV) — Test 2: Biên invalidation_buffer_atr = 0.00 & Bịt lỗ hổng NaN.clamp()
    #[test]
    fn test_trend_pb_5c2_zero_invalidation_and_nan_config_guards() {
        let len = 10;
        let i = len - 1;
        let inp = CandleMockInput::uniform(len, 2000.0, 2008.0, 1998.0, 2006.0, 1000.0);
        let (dv, im, mut act, tr) = build_tick_components(inp);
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
        let matrix = base_matrix(len, 0.20);

        // 1. Biên invalidation_buffer_atr = 0.00: chặn delta_kama < 0, duyệt delta_kama == 0 (0 chia 0!)
        let mut cfg_zero = HeliosConfigV3::default();
        cfg_zero.tactical_sniper.pullback.invalidation_buffer_atr = 0.00;

        let s_below = base_sensors(len, 2006.1, 4.0, 0.0, 1000.0);
        assert!(
            TrendPBScanner.scan(&tick, &s_below, &matrix, &cfg_zero).is_none(),
            "invalidation_buffer_atr = 0.00 PHẢI chặn khi close < KAMA"
        );
        let s_exact = base_sensors(len, 2006.0, 4.0, 0.0, 1000.0);
        assert!(
            TrendPBScanner.scan(&tick, &s_exact, &matrix, &cfg_zero).is_some(),
            "invalidation_buffer_atr = 0.00 PHẢI duyệt khi close == KAMA (delta_kama = 0.0 không chia 0)"
        );

        // 2. Bịt lỗ hổng NaN.clamp(): bất kỳ tham số nào là NaN đều PHẢI trả None (không lọt phép < NaN)
        let s_ok = base_sensors(len, 2005.0, 4.0, 0.0, 1000.0);
        for mutator in [
            (|c: &mut HeliosConfigV3| c.tactical_sniper.pullback.max_pullback_dist_atr = f64::NAN) as fn(&mut HeliosConfigV3),
            |c| c.tactical_sniper.pullback.invalidation_buffer_atr = f64::NAN,
            |c| c.tactical_sniper.pullback.min_clv = f64::NAN,
            |c| c.tactical_sniper.pullback.min_activation_score = f64::NAN,
            |c| c.tactical_sniper.pullback.struct_sl_buffer_atr = f64::NAN,
        ] {
            let mut cfg_nan = HeliosConfigV3::default();
            mutator(&mut cfg_nan);
            assert!(
                TrendPBScanner.scan(&tick, &s_ok, &matrix, &cfg_nan).is_none(),
                "Tham số NaN PHẢI bị guard chặn trước .clamp()!"
            );
        }
    }

    #[test]
    fn test_atr_sl_orthogonality_does_not_affect_trend_pb_signal() {
        // Plan 1 Nút B: thay đổi atr_sl (Tầng Risk) KHÔNG được làm thay đổi signal_type hay raw_score của TrendPB!
        let len = 10;
        let i = len - 1;
        let config = HeliosConfigV3::default();
        let mut inp = CandleMockInput::uniform(len, 2000.0, 2006.0, 1998.0, 2005.0, 1000.0);
        inp.lows[i - 1] = 1996.0;
        let (dv, im, mut act, tr) = build_tick_components(inp);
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
        let matrix = base_matrix(len, 0.20);
        let mut s1 = base_sensors(len, 2000.0, 10.0, 0.5, 1000.0);
        let mut s2 = s1.clone();
        s1.atr_sl = Arc::new(vec![5.0; len]);
        s2.atr_sl = Arc::new(vec![25.0; len]);

        let p1 = TrendPBScanner.scan(&tick, &s1, &matrix, &config).expect("s1 PASS");
        let p2 = TrendPBScanner.scan(&tick, &s2, &matrix, &config).expect("s2 PASS");
        assert_eq!(p1.signal_type, p2.signal_type);
        assert!((p1.raw_score - p2.raw_score).abs() < 1e-12, "raw_score phải bất biến 100% với atr_sl!");
        assert_ne!(p1.suggested_sl, p2.suggested_sl, "atr_sl chỉ điều khiển khoảng đệm SL Tầng Risk!");
    }
}

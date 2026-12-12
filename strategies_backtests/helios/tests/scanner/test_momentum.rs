// strategies_backtests/helios/tests/scanner/test_momentum.rs
#![allow(unused_imports)]

use std::collections::HashMap;
use std::sync::Arc;
use smallvec::SmallVec;

use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::strategy::TickContext;

use helios::arbiter::{Proposal, ScannerId, SignalType, TacticalScanner};
use helios::config::HeliosConfigV3;
use helios::gatekeeper::{GateEvaluation, MarketRegime, TrendDirection};
use helios::matrix::MarketMatrixV3;
use helios::scanners::momentum_ignition::{MomentumGateDrop, MomentumIgnitionScanner};
use helios::sensors::{compute_orderflow_imbalance_point, HeliosSensors};

#[cfg(test)]
mod tests {
    use super::*;

    const LEN: usize = 50;
    const IDX: usize = 49;

    fn make_gate(regime: MarketRegime, trend_direction: TrendDirection) -> GateEvaluation {
        GateEvaluation {
            regime,
            trend_direction,
            passed: matches!(regime, MarketRegime::Trending | MarketRegime::RangeBound | MarketRegime::Neutral),
            ..Default::default()
        }
    }

    fn make_data(
        opens: Vec<f64>,
        highs: Vec<f64>,
        lows: Vec<f64>,
        closes: Vec<f64>,
        volumes: Vec<f64>,
        taker_buy_vol: Option<Vec<f64>>,
    ) -> (DataView, IndicatorManager) {
        let mut custom_columns = HashMap::new();
        if let Some(tbv) = taker_buy_vol {
            custom_columns.insert("TakerBuyVolume".to_string(), Arc::new(tbv));
        }
        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; closes.len()]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(volumes),
            custom_columns,
            base_bar_ns: 60_000_000_000,
        };
        (DataView::new(raw_cache), IndicatorManager::new())
    }

    fn default_long_sensors() -> HeliosSensors {
        let mut s = HeliosSensors::default();
        s.bb_mom_upper = Arc::new(vec![2020.0; LEN]);
        s.bb_mom_middle = Arc::new(vec![2000.0; LEN]);
        s.bb_mom_lower = Arc::new(vec![1980.0; LEN]);
        s.bb_mom_atr = Arc::new(vec![20.0; LEN]); // squeeze ≈ 0.692 >= 0.40
        s.bb_mom_nbdev = 2.0;
        s.atr_signal = Arc::new(vec![10.0; LEN]);
        s.vol_z_score = Arc::new(vec![2.0; LEN]);
        s
    }

    fn default_long_ohlcv() -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let mut opens = vec![2015.0; LEN];
        let mut highs = vec![2020.0; LEN];
        let mut lows = vec![2010.0; LEN];
        let mut closes = vec![2018.0; LEN];
        let volumes = vec![1000.0; LEN];
        opens[IDX] = 2015.0;
        highs[IDX] = 2026.0;
        lows[IDX] = 2014.0;
        closes[IDX] = 2025.0; // Rising edge: prev 2018 <= 2020, current 2025 > 2020; TR = 12.0 <= 28.0
        (opens, highs, lows, closes, volumes)
    }

    fn default_short_ohlcv() -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let mut opens = vec![1985.0; LEN];
        let mut highs = vec![1990.0; LEN];
        let mut lows = vec![1980.0; LEN];
        let mut closes = vec![1982.0; LEN];
        let volumes = vec![1000.0; LEN];
        opens[IDX] = 1985.0;
        highs[IDX] = 1986.0;
        lows[IDX] = 1974.0;
        closes[IDX] = 1975.0; // Rising edge: prev 1982 >= 1980, current 1975 < 1980; TR = 12.0 <= 28.0
        (opens, highs, lows, closes, volumes)
    }

    #[test]
    fn test_momentum_v1c_gate_direction_enforcement() {
        let config = HeliosConfigV3::default();
        let sensors = default_long_sensors();
        let matrix = MarketMatrixV3::default();

        let (o_l, h_l, l_l, c_l, v_l) = default_long_ohlcv();
        let (dv_l, im_l) = make_data(o_l, h_l, l_l, c_l, v_l, None);
        let mut acts_l = SmallVec::new();
        let trades_l = Vec::new();
        let tick_l = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_l,
            indicator_manager: &im_l,
            trades: &trades_l,
            last_closed_trade: None,
            actions: &mut acts_l,
            position: Position::default(),
        };

        let (o_s, h_s, l_s, c_s, v_s) = default_short_ohlcv();
        let (dv_s, im_s) = make_data(o_s, h_s, l_s, c_s, v_s, None);
        let mut acts_s = SmallVec::new();
        let trades_s = Vec::new();
        let tick_s = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_s,
            indicator_manager: &im_s,
            trades: &trades_s,
            last_closed_trade: None,
            actions: &mut acts_s,
            position: Position::default(),
        };

        // 0. scan() không truyền gate phải fail-closed (None)
        assert!(
            MomentumIgnitionScanner.scan(&tick_l, &sensors, &matrix, &config).is_none(),
            "scan() thiếu GateEvaluation phải fail-closed trả về None"
        );

        // 1. Neutral / non-Trending gate -> NoDirectionOrNeutral
        for bad_gate in [
            make_gate(MarketRegime::Trending, TrendDirection::Neutral),
            make_gate(MarketRegime::Neutral, TrendDirection::Neutral),
            make_gate(MarketRegime::RangeBound, TrendDirection::Bullish),
            make_gate(MarketRegime::TurbulentChaos, TrendDirection::Bullish),
        ] {
            assert_eq!(
                MomentumIgnitionScanner.diagnose_tick(&tick_l, &sensors, &matrix, &config, &bad_gate),
                MomentumGateDrop::NoDirectionOrNeutral
            );
            assert!(
                MomentumIgnitionScanner
                    .scan_with_gate(&tick_l, &sensors, &matrix, &bad_gate, &config)
                    .is_none()
            );
        }

        // 2. Trending + Bullish: Long breakout Passed, Short breakout blocked (NoRisingEdge)
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let prop_long = MomentumIgnitionScanner
            .scan_with_gate(&tick_l, &sensors, &matrix, &gate_bull, &config)
            .expect("Trending + Bullish với Long Rising Edge phải nổ Proposal Long");
        assert_eq!(prop_long.signal_type, SignalType::Long);
        assert_eq!(prop_long.scanner_id, ScannerId::MomentumIgnition);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::Passed
        );

        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick_s, &sensors, &matrix, &gate_bull, &config)
                .is_none(),
            "Trending + Bullish tuyệt đối không được phát tín hiệu Short"
        );
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_s, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::NoRisingEdge
        );

        // 3. Trending + Bearish: Short breakout Passed, Long breakout blocked (NoRisingEdge)
        let gate_bear = make_gate(MarketRegime::Trending, TrendDirection::Bearish);
        let prop_short = MomentumIgnitionScanner
            .scan_with_gate(&tick_s, &sensors, &matrix, &gate_bear, &config)
            .expect("Trending + Bearish với Short Rising Edge phải nổ Proposal Short");
        assert_eq!(prop_short.signal_type, SignalType::Short);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_s, &sensors, &matrix, &config, &gate_bear),
            MomentumGateDrop::Passed
        );

        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick_l, &sensors, &matrix, &gate_bear, &config)
                .is_none(),
            "Trending + Bearish tuyệt đối không được phát tín hiệu Long"
        );
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &sensors, &matrix, &config, &gate_bear),
            MomentumGateDrop::NoRisingEdge
        );
    }

    #[test]
    fn test_momentum_v1c_wicked_candle_accepted_without_clv_and_blocked_by_flow_or_vol() {
        // Nến rút râu trên (Shooting Star / đóng ngược open): Open=2023, High=2035, Low=2020, Close=2022
        // Trước đây RegCLV âm (-0.73) sẽ giết chết; dưới V1-C đã xóa RegCLV nên qua đủ 5 cổng vẫn được duyệt.
        let mut opens = vec![2018.0; LEN];
        let mut highs = vec![2020.0; LEN];
        let mut lows = vec![2012.0; LEN];
        let mut closes = vec![2018.0; LEN];
        let volumes = vec![1000.0; LEN];
        opens[IDX] = 2023.0;
        highs[IDX] = 2035.0;
        lows[IDX] = 2020.0;
        closes[IDX] = 2022.0; // TR = 2035 - 2018 = 17.0 <= 2.8 * 10.0

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.vol_z_threshold = 0.50;
        config.tactical_sniper.momentum.min_flow_dir = -0.30;

        let mut sensors = default_long_sensors();
        sensors.vol_z_score = Arc::new(vec![1.50; LEN]);
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);

        // 1. Wicked candle + VolZ đạt + Orderflow thuận (70% TakerBuy => +0.40 >= -0.30) -> PASSED
        let (dv_ok, im_ok) = make_data(
            opens.clone(),
            highs.clone(),
            lows.clone(),
            closes.clone(),
            volumes.clone(),
            Some(vec![700.0; LEN]),
        );
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick_ok = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        let prop = MomentumIgnitionScanner
            .scan_with_gate(&tick_ok, &sensors, &matrix, &gate_bull, &config)
            .expect("Nến rút râu khi bỏ RegCLV và đạt đủ 5 cổng PHẢI được duyệt!");
        assert_eq!(prop.signal_type, SignalType::Long);
        assert!((prop.raw_score - 1.0).abs() < 1e-12);
        assert_eq!(prop.atr_ref, Some(20.0));

        // 2. Nhiễu nhẹ TakerBuy 40% (flow_imb = -0.20 >= min_flow_dir -0.30) -> vẫn PASSED
        let (dv_mild, im_mild) = make_data(
            opens.clone(),
            highs.clone(),
            lows.clone(),
            closes.clone(),
            volumes.clone(),
            Some(vec![400.0; LEN]),
        );
        let mut acts_mild = SmallVec::new();
        let tick_mild = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_mild,
            indicator_manager: &im_mild,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_mild,
            position: Position::default(),
        };
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_mild, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::Passed
        );

        // 3. Bull Trap xả ngầm (TakerBuy 20% => flow_imb = -0.60 < -0.30) -> AdverseOrderflow
        let (dv_trap, im_trap) = make_data(
            opens.clone(),
            highs.clone(),
            lows.clone(),
            closes.clone(),
            volumes.clone(),
            Some(vec![200.0; LEN]),
        );
        let mut acts_trap = SmallVec::new();
        let tick_trap = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_trap,
            indicator_manager: &im_trap,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_trap,
            position: Position::default(),
        };
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_trap, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::AdverseOrderflow
        );
        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick_trap, &sensors, &matrix, &gate_bull, &config)
                .is_none()
        );

        // 4. Low Volume (vol_z_score = 0.20 < 0.50) -> LowOrZeroVolume
        sensors.vol_z_score = Arc::new(vec![0.20; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_ok, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::LowOrZeroVolume
        );
        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick_ok, &sensors, &matrix, &gate_bull, &config)
                .is_none()
        );

        // 5. Crypto ngủ đông (current_vol = 0.0 khi vol_z_score hữu hạn) -> LowOrZeroVolume
        sensors.vol_z_score = Arc::new(vec![1.50; LEN]);
        let (dv_sleep, im_sleep) = make_data(opens, highs, lows, closes, vec![0.0; LEN], None);
        let tick_sleep = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_sleep,
            indicator_manager: &im_sleep,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_sleep, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::LowOrZeroVolume
        );
    }

    #[test]
    fn test_momentum_v1c_forex_nan_vol_and_orderflow_bypass() {
        let (o, h, l, c, _) = default_long_ohlcv();
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);

        // Ngay cả khi cấu hình Crypto rất gắt, Forex (vol_z = NaN, orderflow = NaN) vẫn đi qua công bằng
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.vol_z_threshold = 3.00;
        config.tactical_sniper.momentum.min_flow_dir = 0.45;

        // Ca 1: Forex 0-vol (volume = 0.0, vol_z_score = vec![NaN; LEN], orderflow_initialized = true)
        let (dv_fx0, im_fx0) = make_data(o.clone(), h.clone(), l.clone(), c.clone(), vec![0.0; LEN], None);
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick_fx0 = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_fx0,
            indicator_manager: &im_fx0,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };

        let mut s_fx0 = default_long_sensors();
        s_fx0.orderflow_initialized = true;
        s_fx0.vol_z_score = Arc::new(vec![f64::NAN; LEN]);
        let prop_fx0 = MomentumIgnitionScanner
            .scan_with_gate(&tick_fx0, &s_fx0, &matrix, &gate_bull, &config)
            .expect("Forex 0-vol với vol_z = NaN và orderflow = NaN PHẢI vượt qua Cổng 5!");
        assert!((prop_fx0.raw_score - 1.0).abs() < 1e-12);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_fx0, &s_fx0, &matrix, &config, &gate_bull),
            MomentumGateDrop::Passed
        );

        // Ca 2: Broker dummy const-vol (volume = 1.0, vol_z_score rỗng)
        let (dv_dummy, im_dummy) = make_data(o, h, l, c, vec![1.0; LEN], None);
        let tick_dummy = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_dummy,
            indicator_manager: &im_dummy,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        let mut s_dummy = default_long_sensors();
        s_dummy.orderflow_initialized = true;
        s_dummy.vol_z_score = Arc::default();
        let prop_dummy = MomentumIgnitionScanner
            .scan_with_gate(&tick_dummy, &s_dummy, &matrix, &gate_bull, &config)
            .expect("Dummy const-vol với vol_z_score rỗng PHẢI được duyệt!");
        assert!((prop_dummy.raw_score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn test_momentum_v1c_sl_anchor_is_bb_mom_mid_and_side_guard() {
        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let mut sensors = default_long_sensors();
        sensors.bb_mom_middle = Arc::new(vec![2003.5; LEN]);

        // 1. Long: sl_anchor == bb_mom_mid (2003.5 < close 2025.0), suggested_tp == None
        let (o_l, h_l, l_l, c_l, v_l) = default_long_ohlcv();
        let (dv_l, im_l) = make_data(o_l, h_l, l_l, c_l, v_l, None);
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick_l = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_l,
            indicator_manager: &im_l,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let prop_l = MomentumIgnitionScanner
            .scan_with_gate(&tick_l, &sensors, &matrix, &gate_bull, &config)
            .expect("Long hợp lệ phải xuất sl_anchor = bb_mom_middle");
        assert_eq!(prop_l.sl_anchor, Some(2003.5));
        assert!(prop_l.sl_anchor.unwrap() < 2025.0);
        assert_eq!(prop_l.suggested_tp, None);
        assert_eq!(prop_l.min_rr_ratio, None);
        assert!((prop_l.raw_score - 1.0).abs() < 1e-12);

        // Side guard Long: nếu bb_mom_mid >= close -> InvalidOrWarmup
        let mut s_bad_l = sensors.clone();
        s_bad_l.bb_mom_middle = Arc::new(vec![2026.0; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &s_bad_l, &matrix, &config, &gate_bull),
            MomentumGateDrop::InvalidOrWarmup
        );
        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick_l, &s_bad_l, &matrix, &gate_bull, &config)
                .is_none()
        );

        // 2. Short: sl_anchor == bb_mom_mid (1996.5 > close 1975.0)
        sensors.bb_mom_middle = Arc::new(vec![1996.5; LEN]);
        let (o_s, h_s, l_s, c_s, v_s) = default_short_ohlcv();
        let (dv_s, im_s) = make_data(o_s, h_s, l_s, c_s, v_s, None);
        let tick_s = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_s,
            indicator_manager: &im_s,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        let gate_bear = make_gate(MarketRegime::Trending, TrendDirection::Bearish);
        let prop_s = MomentumIgnitionScanner
            .scan_with_gate(&tick_s, &sensors, &matrix, &gate_bear, &config)
            .expect("Short hợp lệ phải xuất sl_anchor = bb_mom_middle");
        assert_eq!(prop_s.sl_anchor, Some(1996.5));
        assert!(prop_s.sl_anchor.unwrap() > 1975.0);
        assert_eq!(prop_s.suggested_tp, None);
        assert_eq!(prop_s.min_rr_ratio, None);

        // Side guard Short: nếu bb_mom_mid <= close -> InvalidOrWarmup
        let mut s_bad_s = sensors;
        s_bad_s.bb_mom_middle = Arc::new(vec![1974.0; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_s, &s_bad_s, &matrix, &config, &gate_bear),
            MomentumGateDrop::InvalidOrWarmup
        );
        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick_s, &s_bad_s, &matrix, &gate_bear, &config)
                .is_none()
        );
    }

    #[test]
    fn test_momentum_v1c_diagnose_tick_1_to_1_parity_all_drops() {
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let gate_neutral = make_gate(MarketRegime::Neutral, TrendDirection::Neutral);
        let (o, h, l, c, v) = default_long_ohlcv();

        let assert_parity = |tick: &TickContext,
                             sensors: &HeliosSensors,
                             config: &HeliosConfigV3,
                             gate: &GateEvaluation,
                             expected: MomentumGateDrop| {
            let diag = MomentumIgnitionScanner.diagnose_tick(tick, sensors, &matrix, config, gate);
            assert_eq!(diag, expected, "diagnose_tick mismatch");

            let mut via_diag = MomentumGateDrop::InvalidOrWarmup;
            let prop_diag = MomentumIgnitionScanner.scan_with_diag(
                tick,
                sensors,
                &matrix,
                config,
                Some(gate),
                Some(&mut via_diag),
            );
            let prop_gate = MomentumIgnitionScanner.scan_with_gate(tick, sensors, &matrix, gate, config);
            assert_eq!(via_diag, expected, "scan_with_diag out param mismatch");
            assert_eq!(prop_diag.is_some(), prop_gate.is_some());
            assert_eq!(prop_gate.is_some(), expected == MomentumGateDrop::Passed);
        };

        let (dv_ok, im_ok) = make_data(o.clone(), h.clone(), l.clone(), c.clone(), v.clone(), Some(vec![700.0; LEN]));
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick_ok = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        let mut acts_zero = SmallVec::new();
        let tick_zero = TickContext {
            i: 0,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_zero,
            position: Position::default(),
        };

        let cfg_ok = HeliosConfigV3::default();
        let s_ok = default_long_sensors();

        // 1. Passed
        assert_parity(&tick_ok, &s_ok, &cfg_ok, &gate_bull, MomentumGateDrop::Passed);

        // 2. NoDirectionOrNeutral
        assert_parity(&tick_ok, &s_ok, &cfg_ok, &gate_neutral, MomentumGateDrop::NoDirectionOrNeutral);

        // 3. InvalidOrWarmup (i == 0, NaN sensor, atr_signal == 0)
        assert_parity(&tick_zero, &s_ok, &cfg_ok, &gate_bull, MomentumGateDrop::InvalidOrWarmup);
        let mut s_nan_mid = s_ok.clone();
        s_nan_mid.bb_mom_middle = Arc::new(vec![f64::NAN; LEN]);
        assert_parity(&tick_ok, &s_nan_mid, &cfg_ok, &gate_bull, MomentumGateDrop::InvalidOrWarmup);
        let mut s_zero_atr = s_ok.clone();
        s_zero_atr.atr_signal = Arc::new(vec![0.0; LEN]);
        assert_parity(&tick_ok, &s_zero_atr, &cfg_ok, &gate_bull, MomentumGateDrop::InvalidOrWarmup);

        // 4. NoSqueeze (bb_mom_atr nhỏ -> squeeze < 0.40)
        let mut s_nosqz = s_ok.clone();
        s_nosqz.bb_mom_atr = Arc::new(vec![20.0 / 3.0; LEN]); // squeeze = 0.20 < 0.40
        assert_parity(&tick_ok, &s_nosqz, &cfg_ok, &gate_bull, MomentumGateDrop::NoSqueeze);

        // 5. NoRisingEdge (close <= bb_mom_u)
        let mut c_inside = c.clone();
        c_inside[IDX] = 2019.0;
        let (dv_in, im_in) = make_data(o.clone(), h.clone(), l.clone(), c_inside, v.clone(), None);
        let mut acts_in = SmallVec::new();
        let tick_in = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_in,
            indicator_manager: &im_in,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_in,
            position: Position::default(),
        };
        assert_parity(&tick_in, &s_ok, &cfg_ok, &gate_bull, MomentumGateDrop::NoRisingEdge);

        // 6. Overextended (TR = 40.0 > 2.8 * 10.0)
        let mut h_big = h.clone();
        let mut c_big = c.clone();
        h_big[IDX] = 2054.0;
        c_big[IDX] = 2050.0;
        let (dv_ext, im_ext) = make_data(o.clone(), h_big, l.clone(), c_big, v.clone(), None);
        let mut acts_ext = SmallVec::new();
        let tick_ext = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_ext,
            indicator_manager: &im_ext,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_ext,
            position: Position::default(),
        };
        assert_parity(&tick_ext, &s_ok, &cfg_ok, &gate_bull, MomentumGateDrop::Overextended);

        // 7. LowOrZeroVolume
        let mut s_lowvol = s_ok.clone();
        s_lowvol.vol_z_score = Arc::new(vec![0.10; LEN]); // < default 0.50
        assert_parity(&tick_ok, &s_lowvol, &cfg_ok, &gate_bull, MomentumGateDrop::LowOrZeroVolume);

        // 8. AdverseOrderflow
        let (dv_adv, im_adv) = make_data(o, h, l, c, v, Some(vec![100.0; LEN])); // flow_imb = -0.80 < -0.30
        let mut acts_adv = SmallVec::new();
        let tick_adv = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_adv,
            indicator_manager: &im_adv,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_adv,
            position: Position::default(),
        };
        assert_parity(&tick_adv, &s_ok, &cfg_ok, &gate_bull, MomentumGateDrop::AdverseOrderflow);
    }

    #[test]
    fn test_momentum_v1c_rising_edge_blocks_double_fire_and_mtf_band_contraction() {
        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let gate_bear = make_gate(MarketRegime::Trending, TrendDirection::Bearish);

        // 1. Long spam nến thứ 2 + co dải MTF: prev_close=2005 <= prev_bb_mom_u (2010) nhưng > bb_mom_u (2000)
        let mut closes_l = vec![2005.0; LEN];
        closes_l[IDX] = 2008.0;
        let (dv_l, im_l) = make_data(
            vec![2001.0; LEN],
            vec![2009.0; LEN],
            vec![2000.0; LEN],
            closes_l,
            vec![1000.0; LEN],
            None,
        );
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick_l = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_l,
            indicator_manager: &im_l,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        let mut bb_u_l = vec![2010.0; LEN];
        bb_u_l[IDX] = 2000.0;
        let mut s_l = default_long_sensors();
        s_l.bb_mom_upper = Arc::new(bb_u_l);
        s_l.bb_mom_middle = Arc::new(vec![1995.0; LEN]);
        s_l.bb_mom_lower = Arc::new(vec![1990.0; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &s_l, &matrix, &config, &gate_bull),
            MomentumGateDrop::NoRisingEdge
        );

        // 2. Short co dải MTF: prev_close=1985 >= prev_bb_mom_l (1980) nhưng < bb_mom_l (1990)
        let mut closes_s = vec![1985.0; LEN];
        closes_s[IDX] = 1982.0;
        let (dv_s, im_s) = make_data(
            vec![1989.0; LEN],
            vec![1990.0; LEN],
            vec![1981.0; LEN],
            closes_s,
            vec![1000.0; LEN],
            None,
        );
        let tick_s = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_s,
            indicator_manager: &im_s,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        let mut bb_l_s = vec![1980.0; LEN];
        bb_l_s[IDX] = 1990.0;
        let mut s_s = default_long_sensors();
        s_s.bb_mom_upper = Arc::new(vec![2000.0; LEN]);
        s_s.bb_mom_middle = Arc::new(vec![1995.0; LEN]);
        s_s.bb_mom_lower = Arc::new(bb_l_s);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_s, &s_s, &matrix, &config, &gate_bear),
            MomentumGateDrop::NoRisingEdge
        );
    }

    #[test]
    fn test_momentum_v1c_prior_squeeze_uses_prev_bar_and_blocks_nan_atr() {
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.squeeze_threshold = 0.50;
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);

        let (o, h, l, c, v) = default_long_ohlcv();
        let (dv, im) = make_data(o, h, l, c, v, None);
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };

        // 1. Nến i-1 không nén (0.20 < 0.50) dù nến i có atr=20 -> phải chặn tại i-1 (NoSqueeze)
        let mut s = default_long_sensors();
        let mut bb_mom_atr = vec![20.0; LEN];
        bb_mom_atr[IDX - 1] = 20.0 / 3.0; // squeeze tại i-1 = 0.20
        s.bb_mom_atr = Arc::new(bb_mom_atr);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s, &matrix, &config, &gate_bull),
            MomentumGateDrop::NoSqueeze
        );

        // 2. Nến i-1 nén chặt (0.692 >= 0.50) -> Passed
        s.bb_mom_atr = Arc::new(vec![20.0; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s, &matrix, &config, &gate_bull),
            MomentumGateDrop::Passed
        );

        // 3. bb_mom_atr[i-1] = NaN -> InvalidOrWarmup
        s.bb_mom_atr = Arc::new(vec![f64::NAN; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s, &matrix, &config, &gate_bull),
            MomentumGateDrop::InvalidOrWarmup
        );
    }

    #[test]
    fn test_momentum_v1c_overextended_gap_and_direct_base_tf_atr_no_sqrt() {
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_breakout_extension_atr = 2.80; // với atr_signal=10 -> trần TR = 28.0
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let sensors = default_long_sensors(); // atr_signal = 10.0

        // Gap qua đêm: high - low = 6.0 nhỏ, NHƯNG prev_close = 1995.0, high = 2030.0 -> TR = 35.0 > 28.0 -> Overextended
        let mut opens = vec![1995.0; LEN];
        let mut highs = vec![1996.0; LEN];
        let mut lows = vec![1994.0; LEN];
        let mut closes = vec![1995.0; LEN];
        opens[IDX] = 2025.0;
        highs[IDX] = 2030.0;
        lows[IDX] = 2024.0;
        closes[IDX] = 2029.0;
        let (dv_gap, im_gap) = make_data(opens, highs, lows, closes, vec![1000.0; LEN], None);
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick_gap = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_gap,
            indicator_manager: &im_gap,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_gap, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::Overextended
        );
    }

    #[test]
    fn test_momentum_v1c_negative_dna_thresholds_and_nan_config_guards() {
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let (o, h, l, c, v) = default_long_ohlcv();
        let (dv, im) = make_data(o, h, l, c, v, None);
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };

        // 1. Ngưỡng DNA âm hợp lệ (vol_z_threshold = -0.40, min_flow_dir = -0.50) KHÔNG bị chặn nhầm
        let mut cfg_neg = HeliosConfigV3::default();
        cfg_neg.tactical_sniper.momentum.vol_z_threshold = -0.40;
        cfg_neg.tactical_sniper.momentum.min_flow_dir = -0.50;
        let mut s_neg = default_long_sensors();
        s_neg.vol_z_score = Arc::new(vec![-0.25; LEN]);
        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick, &s_neg, &matrix, &gate_bull, &cfg_neg)
                .is_some(),
            "vol_z_threshold âm hợp lệ trong DNA [-0.50..3.50] phải hoạt động bình thường"
        );

        // 2. Chống NaN.clamp() bypass trên cả 4 gen DNA
        for mutator in [
            (|c: &mut HeliosConfigV3| c.tactical_sniper.momentum.squeeze_threshold = f64::NAN) as fn(&mut HeliosConfigV3),
            |c| c.tactical_sniper.momentum.max_breakout_extension_atr = f64::NAN,
            |c| c.tactical_sniper.momentum.vol_z_threshold = f64::NAN,
            |c| c.tactical_sniper.momentum.min_flow_dir = f64::NAN,
        ] {
            let mut cfg_nan = HeliosConfigV3::default();
            mutator(&mut cfg_nan);
            assert_eq!(
                MomentumIgnitionScanner.diagnose_tick(&tick, &s_neg, &matrix, &cfg_nan, &gate_bull),
                MomentumGateDrop::InvalidOrWarmup
            );
        }
    }

    #[test]
    fn test_orderflow_imbalance_sensor_purity_and_nan_isolation() {
        assert!((compute_orderflow_imbalance_point(1000.0, Some(750.0)) - 0.50).abs() < 1e-12);
        assert!((compute_orderflow_imbalance_point(1000.0, Some(0.0)) - (-1.0)).abs() < 1e-12);
        assert!(compute_orderflow_imbalance_point(1000.0, None).is_nan());
        assert!(compute_orderflow_imbalance_point(1000.0, Some(f64::NAN)).is_nan());
        assert!(compute_orderflow_imbalance_point(0.0, Some(0.0)).is_nan());

        let mut forex_sensors = HeliosSensors::default();
        forex_sensors.orderflow_initialized = true;
        let (dv, im) = make_data(vec![100.0; 2], vec![105.0; 2], vec![99.0; 2], vec![104.0; 2], vec![500.0; 2], None);
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
            i: 1,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };
        assert!(forex_sensors.orderflow_imbalance_or(1, &tick).is_nan());
    }
}

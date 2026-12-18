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

    fn default_pa1_sensors(is_long: bool) -> HeliosSensors {
        let mut s = HeliosSensors::default();
        // Prior mom_tf bar (0..IDX): ratio = 20 / 30 = 2/3 -> prior_sq = 9/13 ~= 0.6923 >= 0.50
        let mut bb_u = vec![2020.0; LEN];
        let mut bb_l = vec![1980.0; LEN];
        // Current mom_tf bar (IDX): squeeze releases/expands -> ratio = 40 / 30 = 4/3 -> curr_sq = 0.36 < prior_sq
        bb_u[IDX] = 2040.0;
        bb_l[IDX] = 1960.0;
        s.bb_mom_upper = Arc::new(bb_u);
        s.bb_mom_middle = Arc::new(vec![2000.0; LEN]);
        s.bb_mom_lower = Arc::new(bb_l);
        s.bb_mom_atr = Arc::new(vec![20.0; LEN]);
        s.bb_mom_nbdev = 2.0;

        s.ema_fast_macro = Arc::new(vec![if is_long { 2010.0 } else { 1990.0 }; LEN]);
        s.ema_slow_macro = Arc::new(vec![2000.0; LEN]);
        s.trend_atr = Arc::new(vec![20.0; LEN]);

        s.donchian_prev_u = Arc::new(vec![2020.0; LEN]);
        s.donchian_prev_l = Arc::new(vec![1980.0; LEN]); // dc_mid = 2000.0
        let mut micro_close = vec![2000.0; LEN];
        micro_close[IDX] = if is_long { 2030.0 } else { 1970.0 }; // break_dist = 10 = 0.5 * bb_mom_atr
        s.mom_micro_close = Arc::new(micro_close);
        s.mom_micro_clv = Arc::new(vec![if is_long { 0.60 } else { -0.60 }; LEN]);

        let mut seq = vec![1.0; LEN];
        seq[IDX] = 2.0; // Tick IDX vừa đóng nến mom_tf
        s.mom_bar_seq = Arc::new(seq);
        s.vol_z_micro = Arc::new(vec![1.5; LEN]);
        s
    }

    fn default_ohlcv(close_idx: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let opens = vec![2005.0; LEN];
        let highs = vec![close_idx.max(2005.0) + 2.0; LEN];
        let lows = vec![close_idx.min(2005.0) - 2.0; LEN];
        let mut closes = vec![2000.0; LEN];
        closes[IDX] = close_idx;
        let volumes = vec![1000.0; LEN];
        (opens, highs, lows, closes, volumes)
    }

    fn make_tick<'a>(
        dv: &'a DataView,
        im: &'a IndicatorManager,
        trades: &'a [ferro_trade::broker::trade::Trade],
        acts: &'a mut SmallVec<[ferro_trade::broker::actions::Action; 4]>,
    ) -> TickContext<'a> {
        TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: dv,
            indicator_manager: im,
            trades,
            last_closed_trade: None,
            actions: acts,
            position: Position::default(),
        }
    }

    #[test]
    fn test_momentum_pa1_trending_routing_closed_bar_and_extension_brake() {
        let mut config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let sensors_l = default_pa1_sensors(true);
        let sensors_s = default_pa1_sensors(false);

        let (o_l, h_l, l_l, c_l, v_l) = default_ohlcv(2030.0);
        let (dv_l, im_l) = make_data(o_l, h_l, l_l, c_l, v_l, None);
        let mut acts_l = SmallVec::new();
        let trades = Vec::new();
        let tick_l = make_tick(&dv_l, &im_l, &trades, &mut acts_l);

        let (o_s, h_s, l_s, c_s, v_s) = default_ohlcv(1970.0);
        let (dv_s, im_s) = make_data(o_s, h_s, l_s, c_s, v_s, None);
        let mut acts_s = SmallVec::new();
        let tick_s = make_tick(&dv_s, &im_s, &trades, &mut acts_s);

        // 0. scan() không có gate -> fail-closed
        assert!(MomentumIgnitionScanner.scan(&tick_l, &sensors_l, &matrix, &config).is_none());

        // 1. Neutral / TurbulentChaos / Trending(Neutral) -> NoDirectionOrNeutral
        for bad_gate in [
            make_gate(MarketRegime::Trending, TrendDirection::Neutral),
            make_gate(MarketRegime::Neutral, TrendDirection::Neutral),
            make_gate(MarketRegime::TurbulentChaos, TrendDirection::Bullish),
            make_gate(MarketRegime::VolatilityFlatline, TrendDirection::Bearish),
        ] {
            assert_eq!(
                MomentumIgnitionScanner.diagnose_tick(&tick_l, &sensors_l, &matrix, &config, &bad_gate),
                MomentumGateDrop::NoDirectionOrNeutral
            );
        }

        // 2. Trending Bullish -> Long OK (sl_anchor == Some(dc_mid), atr_ref == None), Short bị chặn
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let prop_l = MomentumIgnitionScanner
            .scan_with_gate(&tick_l, &sensors_l, &matrix, &gate_bull, &config)
            .expect("Trending Bullish + True Squeeze Release + CLV_mom phải nổ Long");
        assert_eq!(prop_l.signal_type, SignalType::Long);
        assert_eq!(prop_l.scanner_id, ScannerId::MomentumIgnition);
        assert_eq!(prop_l.sl_anchor, Some(2000.0));
        assert_eq!(prop_l.atr_ref, None, "PA 1 phải trả atr_ref == None để tầng Risk tự dùng atr_sl!");
        assert!(prop_l.raw_score >= config.tactical_sniper.momentum.min_activation_score);

        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_s, &sensors_s, &matrix, &config, &gate_bull),
            MomentumGateDrop::NoRisingEdge
        );

        // 3. Trending Bearish -> Short OK, atr_ref == None
        let gate_bear = make_gate(MarketRegime::Trending, TrendDirection::Bearish);
        let prop_s = MomentumIgnitionScanner
            .scan_with_gate(&tick_s, &sensors_s, &matrix, &gate_bear, &config)
            .expect("Trending Bearish + True Squeeze Release + CLV_mom phải nổ Short");
        assert_eq!(prop_s.signal_type, SignalType::Short);
        assert_eq!(prop_s.sl_anchor, Some(2000.0));
        assert_eq!(prop_s.atr_ref, None);

        // 4. Chặn nội nến mom_tf (bar_seq[i] == bar_seq[i-1])
        let mut s_intrabar = default_pa1_sensors(true);
        s_intrabar.mom_bar_seq = Arc::new(vec![1.0; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &s_intrabar, &matrix, &config, &gate_bull),
            MomentumGateDrop::WaitingMicroBarClose
        );

        // 5. Phanh đuổi EMA (Extension Brake): ext_atr = (close - ef) * side / atr_mac > max_breakout_extension_atr
        let (o_ext, h_ext, l_ext, c_ext, v_ext) = default_ohlcv(2100.0); // (2100 - 2010) / 20 = 4.50 > 3.50
        let (dv_ext, im_ext) = make_data(o_ext, h_ext, l_ext, c_ext, v_ext, None);
        let mut acts_ext = SmallVec::new();
        let tick_ext = make_tick(&dv_ext, &im_ext, &trades, &mut acts_ext);
        config.tactical_sniper.momentum.max_breakout_extension_atr = 3.50;
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_ext, &sensors_l, &matrix, &config, &gate_bull),
            MomentumGateDrop::Overextended
        );
    }

    #[test]
    fn test_momentum_pa1_range_bound_and_anti_falling_knife() {
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.momentum.max_adverse_slope = 0.35;
        let matrix = MarketMatrixV3::default();
        let gate_range = make_gate(MarketRegime::RangeBound, TrendDirection::Neutral);
        let trades = Vec::new();

        // 1. RangeBound phá lên (mclose > dc_u && dc_mid < close) với dốc nhẹ thuận/trung tính -> PASS Long & atr_ref == None
        let (o_l, h_l, l_l, c_l, v_l) = default_ohlcv(2030.0);
        let (dv_l, im_l) = make_data(o_l, h_l, l_l, c_l, v_l, None);
        let mut acts_l = SmallVec::new();
        let tick_l = make_tick(&dv_l, &im_l, &trades, &mut acts_l);

        let mut s_range_ok = default_pa1_sensors(true);
        // slope_norm = (1995 - 2000) / 20 = -0.25 -> side * slope_norm = -0.25 >= -0.35 (được phép)
        s_range_ok.ema_fast_macro = Arc::new(vec![1995.0; LEN]);
        s_range_ok.ema_slow_macro = Arc::new(vec![2000.0; LEN]);
        let prop_rl = MomentumIgnitionScanner
            .scan_with_gate(&tick_l, &s_range_ok, &matrix, &gate_range, &config)
            .expect("RangeBound phá biên trên với dốc nhẹ phải nổ Long!");
        assert_eq!(prop_rl.signal_type, SignalType::Long);
        assert_eq!(prop_rl.sl_anchor, Some(2000.0));
        assert_eq!(prop_rl.atr_ref, None);

        // 2. RangeBound phá xuống (mclose < dc_l && dc_mid > close) -> PASS Short
        let (o_s, h_s, l_s, c_s, v_s) = default_ohlcv(1970.0);
        let (dv_s, im_s) = make_data(o_s, h_s, l_s, c_s, v_s, None);
        let mut acts_s = SmallVec::new();
        let tick_s = make_tick(&dv_s, &im_s, &trades, &mut acts_s);
        let mut s_range_short = default_pa1_sensors(false);
        s_range_short.ema_fast_macro = Arc::new(vec![2004.0; LEN]); // slope_norm = +0.20 -> (-1)*(+0.20) = -0.20 >= -0.35
        s_range_short.ema_slow_macro = Arc::new(vec![2000.0; LEN]);
        let prop_rs = MomentumIgnitionScanner
            .scan_with_gate(&tick_s, &s_range_short, &matrix, &gate_range, &config)
            .expect("RangeBound phá biên dưới với dốc nhẹ phải nổ Short!");
        assert_eq!(prop_rs.signal_type, SignalType::Short);
        assert_eq!(prop_rs.atr_ref, None);

        // 3. Chốt Chống Bắt Dao Rơi trong RangeBound: Long nhưng slope_norm = -0.50 -> side * slope_norm = -0.50 < -0.35 -> VETO
        let mut s_knife_long = default_pa1_sensors(true);
        s_knife_long.ema_fast_macro = Arc::new(vec![1990.0; LEN]);
        s_knife_long.ema_slow_macro = Arc::new(vec![2000.0; LEN]); // slope_norm = -0.50
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &s_knife_long, &matrix, &config, &gate_range),
            MomentumGateDrop::NoDirectionOrNeutral
        );

        // 4. Chốt Chống Bắt Dao Rơi chiều Short: Short nhưng slope_norm = +0.50 -> (-1)*(0.50) = -0.50 < -0.35 -> VETO
        let mut s_knife_short = default_pa1_sensors(false);
        s_knife_short.ema_fast_macro = Arc::new(vec![2010.0; LEN]);
        s_knife_short.ema_slow_macro = Arc::new(vec![2000.0; LEN]); // slope_norm = +0.50
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_s, &s_knife_short, &matrix, &config, &gate_range),
            MomentumGateDrop::NoDirectionOrNeutral
        );

        // 5. Không phá Donchian trong RangeBound -> NoRisingEdge
        let mut s_inside = default_pa1_sensors(true);
        s_inside.mom_micro_close = Arc::new(vec![2010.0; LEN]); // nằm trong [1980, 2020]
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &s_inside, &matrix, &config, &gate_range),
            MomentumGateDrop::NoRisingEdge
        );
    }

    #[test]
    fn test_momentum_pa1_true_squeeze_release_clv_and_resvol() {
        let mut config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let trades = Vec::new();

        let (o, h, l, c, v) = default_ohlcv(2030.0);
        let (dv, im) = make_data(o, h, l, c, v, None);
        let mut acts = SmallVec::new();
        let tick = make_tick(&dv, &im, &trades, &mut acts);

        // 1. True Squeeze Release Gate:
        //    1a. Không có nén trước đó (prior_sq < squeeze_threshold = 0.50) -> NoSqueeze
        let mut s_no_prior_sqz = default_pa1_sensors(true);
        s_no_prior_sqz.bb_mom_upper = Arc::new(vec![2040.0; LEN]);
        s_no_prior_sqz.bb_mom_lower = Arc::new(vec![1960.0; LEN]); // prior_sq = 0.36 < 0.50
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_no_prior_sqz, &matrix, &config, &gate_bull),
            MomentumGateDrop::NoSqueeze
        );

        //    1b. Có nén trước (0.6923 >= 0.50) nhưng chưa bung (curr_sq >= prior_sq) -> NoSqueeze
        let mut s_not_released = default_pa1_sensors(true);
        s_not_released.bb_mom_upper = Arc::new(vec![2020.0; LEN]);
        s_not_released.bb_mom_lower = Arc::new(vec![1980.0; LEN]); // curr_sq == prior_sq == 0.6923
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_not_released, &matrix, &config, &gate_bull),
            MomentumGateDrop::NoSqueeze
        );

        // 2. CLV_mom Gate: chặn nến rút râu quét giả (clv_aligned < min_clv = 0.10)
        let mut s_bad_clv = default_pa1_sensors(true);
        s_bad_clv.mom_micro_clv = Arc::new(vec![-0.25; LEN]); // rút râu trên nặng ở nến Long
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_bad_clv, &matrix, &config, &gate_bull),
            MomentumGateDrop::AdverseOrderflow
        );

        // 3. Forex NaN / 0-vol (vol_z_micro rỗng hoặc NaN): giữ nguyên p_core và PASS mượt
        let mut s_fx_empty = default_pa1_sensors(true);
        s_fx_empty.vol_z_micro = Arc::new(Vec::new());
        let prop_fx_empty = MomentumIgnitionScanner
            .scan_with_gate(&tick, &s_fx_empty, &matrix, &gate_bull, &config)
            .expect("Forex 0-vol (vol_z_micro rỗng) phải PASS bằng p_core!");

        let mut s_fx_nan = default_pa1_sensors(true);
        s_fx_nan.vol_z_micro = Arc::new(vec![f64::NAN; LEN]);
        let prop_fx_nan = MomentumIgnitionScanner
            .scan_with_gate(&tick, &s_fx_nan, &matrix, &gate_bull, &config)
            .expect("Forex NaN vol_z_micro phải PASS bằng đúng p_core!");
        assert!((prop_fx_empty.raw_score - prop_fx_nan.raw_score).abs() < 1e-12);
        assert_eq!(prop_fx_nan.atr_ref, None);
        assert_eq!(prop_fx_nan.sl_anchor, Some(2000.0));

        // 4. Crypto ResVol +15%: cộng đúng 0.15 * (1 - p_core) * sat(vz, 1.5)
        let mut s_crypto = default_pa1_sensors(true);
        s_crypto.vol_z_micro = Arc::new(vec![1.5; LEN]); // s_vol = tanh(1.0)
        let prop_crypto = MomentumIgnitionScanner
            .scan_with_gate(&tick, &s_crypto, &matrix, &gate_bull, &config)
            .expect("Crypto ResVol +15% phải PASS");
        let p_core = prop_fx_nan.raw_score;
        let expected_resvol = (p_core + 0.15 * (1.0 - p_core) * (1.0_f64).tanh()).clamp(0.0, 1.0);
        assert!(
            (prop_crypto.raw_score - expected_resvol).abs() < 1e-12,
            "ResVol +15% phải khớp đúng công thức: got {} vs expected {}",
            prop_crypto.raw_score,
            expected_resvol
        );
        assert!(prop_crypto.raw_score > prop_fx_nan.raw_score);

        // 5. Config NaN -> InvalidOrWarmup
        let s_ok = default_pa1_sensors(true);
        config.tactical_sniper.momentum.min_activation_score = f64::NAN;
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_ok, &matrix, &config, &gate_bull),
            MomentumGateDrop::InvalidOrWarmup
        );
        config.tactical_sniper.momentum.min_activation_score = 0.55;
        config.tactical_sniper.momentum.min_clv = f64::NAN;
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_ok, &matrix, &config, &gate_bull),
            MomentumGateDrop::InvalidOrWarmup
        );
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

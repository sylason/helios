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

    fn default_v2_sensors(is_long: bool) -> HeliosSensors {
        let mut s = HeliosSensors::default();
        s.bb_mom_upper = Arc::new(vec![2020.0; LEN]);
        s.bb_mom_middle = Arc::new(vec![2000.0; LEN]);
        s.bb_mom_lower = Arc::new(vec![1980.0; LEN]);
        s.bb_mom_atr = Arc::new(vec![20.0; LEN]); // squeeze ~ 0.692 >= 0.50
        s.bb_mom_nbdev = 2.0;

        s.donchian_prev_u = Arc::new(vec![2020.0; LEN]);
        s.donchian_prev_l = Arc::new(vec![1980.0; LEN]); // mid = 2000.0
        let mut micro_close = vec![2000.0; LEN];
        micro_close[IDX] = if is_long { 2030.0 } else { 1970.0 }; // break_dist = 10 = 0.5*ATR
        s.mom_micro_close = Arc::new(micro_close);

        let mut seq = vec![1.0; LEN];
        seq[IDX] = 2.0; // Tick IDX vua dong nen micro_tf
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

    #[test]
    fn test_momentum_v2_gate_direction_and_closed_bar_seq_guard() {
        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let sensors_l = default_v2_sensors(true);
        let sensors_s = default_v2_sensors(false);

        let (o_l, h_l, l_l, c_l, v_l) = default_ohlcv(2030.0);
        let (dv_l, im_l) = make_data(o_l, h_l, l_l, c_l, v_l, None);
        let mut acts_l = SmallVec::new();
        let trades = Vec::new();
        let tick_l = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_l,
            indicator_manager: &im_l,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_l,
            position: Position::default(),
        };

        let (o_s, h_s, l_s, c_s, v_s) = default_ohlcv(1970.0);
        let (dv_s, im_s) = make_data(o_s, h_s, l_s, c_s, v_s, None);
        let mut acts_s = SmallVec::new();
        let tick_s = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_s,
            indicator_manager: &im_s,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts_s,
            position: Position::default(),
        };

        // 0. scan() khong co gate -> fail-closed
        assert!(MomentumIgnitionScanner.scan(&tick_l, &sensors_l, &matrix, &config).is_none());

        // 1. Neutral / RangeBound / Chaos -> NoDirectionOrNeutral
        for bad_gate in [
            make_gate(MarketRegime::Trending, TrendDirection::Neutral),
            make_gate(MarketRegime::Neutral, TrendDirection::Neutral),
            make_gate(MarketRegime::RangeBound, TrendDirection::Bullish),
            make_gate(MarketRegime::TurbulentChaos, TrendDirection::Bullish),
        ] {
            assert_eq!(
                MomentumIgnitionScanner.diagnose_tick(&tick_l, &sensors_l, &matrix, &config, &bad_gate),
                MomentumGateDrop::NoDirectionOrNeutral
            );
        }

        // 2. Bullish -> Long OK, Short rejected
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let prop_l = MomentumIgnitionScanner
            .scan_with_gate(&tick_l, &sensors_l, &matrix, &gate_bull, &config)
            .expect("Trending Bullish + closed Donchian breakout phai no Long");
        assert_eq!(prop_l.signal_type, SignalType::Long);
        assert_eq!(prop_l.scanner_id, ScannerId::MomentumIgnition);
        assert_eq!(prop_l.sl_anchor, Some(2000.0)); // donchian_mid = (2020 + 1980)/2
        assert_eq!(prop_l.atr_ref, Some(20.0));
        assert!(prop_l.raw_score >= config.tactical_sniper.momentum.min_activation_score);

        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_s, &sensors_s, &matrix, &config, &gate_bull),
            MomentumGateDrop::NoRisingEdge
        );

        // 3. Bearish -> Short OK
        let gate_bear = make_gate(MarketRegime::Trending, TrendDirection::Bearish);
        let prop_s = MomentumIgnitionScanner
            .scan_with_gate(&tick_s, &sensors_s, &matrix, &gate_bear, &config)
            .expect("Trending Bearish + closed Donchian breakdown phai no Short");
        assert_eq!(prop_s.signal_type, SignalType::Short);
        assert_eq!(prop_s.sl_anchor, Some(2000.0));

        // 4. Chan rau quet 1m giua nen micro_tf (bar_seq[i] == bar_seq[i-1])
        let mut s_intrabar = default_v2_sensors(true);
        s_intrabar.mom_bar_seq = Arc::new(vec![1.0; LEN]);
        assert!(
            MomentumIgnitionScanner
                .scan_with_gate(&tick_l, &s_intrabar, &matrix, &gate_bull, &config)
                .is_none(),
            "Giua nen micro_tf (bar_seq khong doi) tuyet doi khong duoc kich hoat lenh duoi 1m!"
        );
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_l, &s_intrabar, &matrix, &config, &gate_bull),
            MomentumGateDrop::WaitingMicroBarClose
        );
    }

    #[test]
    fn test_momentum_v2_forex_zero_vol_and_low_vol_no_hard_veto() {
        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);

        let (o, h, l, c, _) = default_ohlcv(2030.0);
        let zero_vol = vec![0.0; LEN];
        let (dv_fx, im_fx) = make_data(o, h, l, c, zero_vol, None);
        let mut acts = SmallVec::new();
        let trades = Vec::new();
        let tick_fx = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_fx,
            indicator_manager: &im_fx,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts,
            position: Position::default(),
        };

        // 1. Forex 0-vol (vol_z_micro rong + orderflow_initialized=true & rong):
        //    Phai giu 1.0x (KHONG bi chia /4.0 thanh 0.25x!) va vuot nguong 0.55 de dang.
        let mut s_fx = default_v2_sensors(true);
        s_fx.vol_z_micro = Arc::new(Vec::new());
        s_fx.orderflow_initialized = true;
        let prop_fx = MomentumIgnitionScanner
            .scan_with_gate(&tick_fx, &s_fx, &matrix, &gate_bull, &config)
            .expect("Forex 0-vol phai khop lenh binh thuong voi Soft Score!");
        assert!(prop_fx.raw_score >= 0.70, "Forex score khong bi phat 0.25x: {}", prop_fx.raw_score);

        // 2. Crypto nhung VolZ am nhe (-0.5) khong bi AND gate giet oan neu Squeeze + Breakout manh
        let mut s_low_vol = default_v2_sensors(true);
        s_low_vol.vol_z_micro = Arc::new(vec![-0.5; LEN]);
        let prop_lv = MomentumIgnitionScanner
            .scan_with_gate(&tick_fx, &s_low_vol, &matrix, &gate_bull, &config)
            .expect("Breakout & Squeeze khoe voi VolZ=-0.5 phai qua qua Soft Score!");
        assert!(prop_lv.raw_score >= config.tactical_sniper.momentum.min_activation_score);
    }

    #[test]
    fn test_momentum_v2_asymmetric_orderflow_soft_penalty() {
        let config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let sensors = default_v2_sensors(true);

        // 1. Orderflow thuan chieu (+0.60) -> giu nguyen 1.0x (khong tru diem)
        let (o1, h1, l1, c1, v1) = default_ohlcv(2030.0);
        let tbv_pos = vec![800.0; LEN]; // (1600 - 1000)/1000 = +0.60
        let (dv_pos, im_pos) = make_data(o1, h1, l1, c1, v1, Some(tbv_pos));
        let mut acts1 = SmallVec::new();
        let trades = Vec::new();
        let tick_pos = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_pos,
            indicator_manager: &im_pos,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts1,
            position: Position::default(),
        };
        let p_pos = MomentumIgnitionScanner
            .scan_with_gate(&tick_pos, &sensors, &matrix, &gate_bull, &config)
            .expect("Orderflow +0.60 phai pass");

        // 2. Orderflow nguoc cuc manh (-0.60 -> (1 - 0.6)^2 = 0.16 -> clamp 0.25x) -> rot duoi min_activation_score (0.55)
        let (o2, h2, l2, c2, v2) = default_ohlcv(2030.0);
        let tbv_neg = vec![200.0; LEN]; // (400 - 1000)/1000 = -0.60
        let (dv_neg, im_neg) = make_data(o2, h2, l2, c2, v2, Some(tbv_neg));
        let mut acts2 = SmallVec::new();
        let tick_neg = TickContext {
            i: IDX,
            equity: 1000.0,
            data_view: &dv_neg,
            indicator_manager: &im_neg,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut acts2,
            position: Position::default(),
        };
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick_neg, &sensors, &matrix, &config, &gate_bull),
            MomentumGateDrop::AdverseOrderflow
        );
        assert!(p_pos.raw_score >= 0.70);
    }

    #[test]
    fn test_momentum_v2_squeeze_floor_and_nan_guards() {
        let mut config = HeliosConfigV3::default();
        let matrix = MarketMatrixV3::default();
        let gate_bull = make_gate(MarketRegime::Trending, TrendDirection::Bullish);
        let (o, h, l, c, v) = default_ohlcv(2030.0);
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

        // 1. Vùng nén chết lịm không bung (sq ~ 0.97 -> 0.97) + break yếu (0.1 ATR) + vol yếu -> rớt mềm dưới min_activation_score (không hard-veto NoSqueeze)
        let mut s_flat_low = default_v2_sensors(true);
        s_flat_low.bb_mom_upper = Arc::new(vec![2005.0; LEN]);
        s_flat_low.bb_mom_lower = Arc::new(vec![1995.0; LEN]); // ratio=0.167, sq=0.973 -> exp=0.027
        let mut mc_weak = vec![2000.0; LEN];
        mc_weak[IDX] = 2022.0; // break_dist = 2 = 0.1*ATR
        s_flat_low.mom_micro_close = Arc::new(mc_weak);
        s_flat_low.vol_z_micro = Arc::new(vec![-0.5; LEN]);
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_flat_low, &matrix, &config, &gate_bull),
            MomentumGateDrop::LowOrZeroVolume
        );

        // 1b. Khi BB đã mở (exp cao) + vol_z_micro rỗng (Forex 0-vol) -> vẫn PASS mượt qua convex_combine
        let mut s_forex_exp = default_v2_sensors(true);
        s_forex_exp.bb_mom_upper = Arc::new(vec![2100.0; LEN]);
        s_forex_exp.bb_mom_lower = Arc::new(vec![1900.0; LEN]);
        s_forex_exp.vol_z_micro = Arc::new(Vec::new());
        let prop_fx = MomentumIgnitionScanner
            .scan_with_gate(&tick, &s_forex_exp, &matrix, &gate_bull, &config)
            .expect("Forex 0-vol (vol_z_micro rỗng) khi mở biến động PHẢI PASS!");
        assert!(prop_fx.raw_score >= config.tactical_sniper.momentum.min_activation_score);

        // 2. Anchor sai phia (donchian_mid >= close khi Long) -> InvalidOrWarmup
        let mut s_bad_anc = default_v2_sensors(true);
        s_bad_anc.donchian_prev_u = Arc::new(vec![2020.0; LEN]);
        s_bad_anc.donchian_prev_l = Arc::new(vec![2050.0; LEN]); // dc_u < dc_l -> InvalidOrWarmup
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_bad_anc, &matrix, &config, &gate_bull),
            MomentumGateDrop::InvalidOrWarmup
        );

        // 3. Config NaN -> InvalidOrWarmup
        let s_ok = default_v2_sensors(true);
        config.tactical_sniper.momentum.min_activation_score = f64::NAN;
        assert_eq!(
            MomentumIgnitionScanner.diagnose_tick(&tick, &s_ok, &matrix, &config, &gate_bull),
            MomentumGateDrop::InvalidOrWarmup
        );
        config.tactical_sniper.momentum.min_activation_score = 0.55;
        config.tactical_sniper.momentum.squeeze_threshold = f64::NAN;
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

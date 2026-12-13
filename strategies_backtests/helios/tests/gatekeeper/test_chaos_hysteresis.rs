// strategies_backtests/helios/tests/gatekeeper/test_chaos_hysteresis.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::{InitContext, TickContext};
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::actions::Action;
use ferro_trade::broker::trade::Trade;

use helios::strategy::sensors::HeliosSensors;
use helios::matrix::MarketMatrixV3;
use helios::config::HeliosConfigV3;
use helios::gatekeeper::{
    ChaosTracker, GateEvaluation, GateStateTracker, GateVetoReason, MarketRegime,
    PrecomputedGateSeries, RegimeGatekeeper, TrendDirection,
};

struct MockTickEnv {
    data_view: DataView,
    indicator_manager: IndicatorManager,
    actions: SmallVec<[Action; 4]>,
    trades: Vec<Trade>,
}

impl MockTickEnv {
    fn new(len: usize) -> Self {
        Self::with_prices(len, 2000.0, 2005.0, 1995.0, 2000.0)
    }

    fn with_prices(len: usize, open: f64, high: f64, low: f64, close: f64) -> Self {
        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![open; len]),
            high: Arc::new(vec![high; len]),
            low: Arc::new(vec![low; len]),
            close: Arc::new(vec![close; len]),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        Self {
            data_view: DataView::new(raw_cache),
            indicator_manager: IndicatorManager::new(),
            actions: SmallVec::new(),
            trades: Vec::new(),
        }
    }

    fn tick(&mut self, i: usize) -> TickContext<'_> {
        TickContext {
            i,
            equity: 1000.0,
            data_view: &self.data_view,
            indicator_manager: &self.indicator_manager,
            trades: &self.trades,
            last_closed_trade: None,
            actions: &mut self.actions,
            position: Position::default(),
        }
    }
}

    
    #[test]
    fn test_gatekeeper_normal_market_passes() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.5, 1999.5, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 20]); // Macro NATR 0.45% > (0.10% fee + 0.12% alpha = 0.22%)
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]); // 0.30 < 0.65 threshold
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed);
        assert_eq!(eval.veto_reason, None);
        assert_eq!(eval.regime, MarketRegime::Trending);
        assert!(!eval.is_hysteresis_active);
        assert!((eval.market_natr_pct - 0.45).abs() < 1e-4, "Market NATR phải là 0.45%");
    }

    #[test]
    fn test_gatekeeper_macro_flatline_veto() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.5, 1999.5, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.10; 20]); // Macro NATR 0.10% < 0.125%
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.chaos_index = Arc::new(vec![0.30; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(eval.regime, MarketRegime::VolatilityFlatline);
        assert_eq!(eval.trend_direction, TrendDirection::Neutral);
        assert!((eval.market_natr_pct - 0.10).abs() < 1e-4);
    }

    #[test]
    fn test_gatekeeper_permits_forex_low_volatility() {
        // 🛡️ TODO-AUDIT-NEW-61 + Tiểu chặng 4B-3 (Cách M2+): Forex biến động thấp tự co giãn theo phí sàn!
        // Phí Forex: taker 0.005%, slippage 0.005% => effective_friction = 0.015%
        // Với mult = 2.25 (default): required = 0.015% * 2.25 = 0.03375% <= NATR 0.04% => PASS!
        let mut config = HeliosConfigV3::default();
        config.macro_regime.min_natr_friction_mult = 2.25;
        config.risk_management.risk_base.taker_fee_rate = 0.00005;
        config.risk_management.risk_base.slippage_allowance_pct = 0.00005;

        let mut env = MockTickEnv::with_prices(20, 1.0000, 1.0002, 0.9998, 1.0000);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.04; 20]);       // EUR/USD Macro NATR 0.04% >= 0.03375%
        sensors.atr_sl = Arc::new(vec![0.0004; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "Forex NATR 0.04% phải PASS ngay ở default mult = 2.25!");
        assert_eq!(eval.veto_reason, None);
        assert_eq!(eval.regime, MarketRegime::Trending);
        assert!((eval.required_min_natr_pct - 0.03375).abs() < 1e-9, "required = 0.015% * 2.25");

        // 🧪 Nhóm đối chứng: khi GA tăng mult = 4.0 => required = 0.06% > 0.04% => VETO MacroFlatline
        config.macro_regime.min_natr_friction_mult = 4.0;
        let tick_strict = env.tick(10);
        let eval_strict = RegimeGatekeeper::evaluate(&tick_strict, &sensors, &matrix, &config);
        assert!(!eval_strict.passed, "Forex NATR 0.04% < 0.06% phải bị MacroFlatline VETO");
        assert_eq!(eval_strict.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(eval_strict.regime, MarketRegime::VolatilityFlatline);
    }

    #[test]
    fn test_gatekeeper_filters_memecoin_high_noise() {
        // 🛡️ TODO-AUDIT-NEW-61 + Tiểu chặng 4B-3 (Cách M2+): Memecoin đi ngang nhiễu (NATR 0.85%) bị lọc
        // ngay trong dải DNA hợp lệ (mult = 10.0x * 0.10% = 1.00% > 0.85%)!
        let mut config = HeliosConfigV3::default();
        config.macro_regime.min_natr_friction_mult = 10.0;
        let roundtrip_fee_pct = helios::risk::RiskManager::effective_friction(&config.risk_management.risk_base) * 100.0;
        let expected_required = roundtrip_fee_pct * 10.0;

        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.85; 20]);       // Vùng chop nhiễu của Memecoin (< 1.00%)
        sensors.atr_sl = Arc::new(vec![0.01; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed, "Memecoin NATR 0.85% < required 1.00% phải bị VETO!");
        assert_eq!(eval.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(eval.regime, MarketRegime::VolatilityFlatline);
        assert!((eval.required_min_natr_pct - expected_required).abs() < 1e-9);

        // 🧪 Nhóm đối chứng: pha bứt phá thật (NATR 2.00% > 1.00%) => PASS
        sensors.natr = Arc::new(vec![2.00; 20]);
        let tick_burst = env.tick(10);
        let eval_burst = RegimeGatekeeper::evaluate(&tick_burst, &sensors, &matrix, &config);
        assert!(eval_burst.passed, "Memecoin NATR 2.00% vượt sàn phải PASS");
        assert_eq!(eval_burst.regime, MarketRegime::Trending);
    }

    #[test]
    fn test_gatekeeper_pa4d_plus_allows_compressed_micro_and_reacts_to_live_spread() {
        // 🛡️ Chặng 4A (PA 4D+ / Ticket #4 & #4B) + Tiểu chặng 4B-3 (Cách M2+):
        // 1. Nến 1m nén chặt (atr_sl = 0.02% giá) trong thị trường vĩ mô khỏe KHÔNG bị veto oan.
        let mut config = HeliosConfigV3::default();
        config.macro_regime.min_natr_friction_mult = 2.25;
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.1, 1999.9, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 20]);
        sensors.atr_sl = Arc::new(vec![0.4; 20]); // 0.02% giá — vùng nén Squeeze BTC/Spot/Forex
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.70; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "PA 4D+: Nến nén vi mô 0.02% trong Macro khỏe phải PASS!");
        assert_eq!(eval.veto_reason, None);

        // 2. Khi sàn mất thanh khoản làm live_spread_pct giãn vọt (0.50%), MacroFlatline nhân toàn bộ effective_friction * mult & VETO!
        config.risk_management.risk_base.live_spread_pct = 0.0050; // 0.50% spread -> effective = 0.58%
        let eval_spread = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval_spread.passed, "live_spread_pct = 0.50% phải kích hoạt MacroFlatline!");
        assert_eq!(eval_spread.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert!((eval_spread.fee_floor_pct - 0.58).abs() < 1e-9);
        assert!((eval_spread.required_min_natr_pct - 0.58 * 2.25).abs() < 1e-9);

        // 3. Ticket #4B + 4B-3: min_natr_friction_mult = NaN hoặc < 1.0 KHÔNG được đục thủng sàn phí (kẹp cứng >= 1.0x)!
        config.risk_management.risk_base.live_spread_pct = 0.0;
        config.macro_regime.min_natr_friction_mult = f64::NAN;
        sensors.natr = Arc::new(vec![0.05; 20]); // 0.05% < roundtrip_fee 0.10%
        let eval_nan_mult = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_nan_mult.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert!((eval_nan_mult.required_min_natr_pct - eval_nan_mult.fee_floor_pct).abs() < 1e-12);

        config.macro_regime.min_natr_friction_mult = 0.25; // Dưới sàn vật lý 1.0x
        let eval_sub_mult = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_sub_mult.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert!((eval_sub_mult.required_min_natr_pct - eval_sub_mult.fee_floor_pct).abs() < 1e-12);
    }

    #[test]
    fn test_gatekeeper_immune_to_micro_candle_range() {
        // 🛡️ CHỐNG BẪY LỆCH NGỮ NGHĨA: Nến vi mô tích lũy co hẹp (0.05% >= 0.04% sàn Taker)
        // và phiên thị trường NATR MTF lành mạnh (0.45%) thì KHÔNG ĐƯỢC VETO!
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.5, 1999.5, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 20]); // Macro NATR 0.45% > 0.22%
        sensors.atr_sl = Arc::new(vec![1.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "Nến vi mô nén tích lũy lành mạnh thì phải PASS!");
        assert_eq!(eval.veto_reason, None);
        assert_eq!(eval.regime, MarketRegime::Trending);
        assert!((eval.market_natr_pct - 0.45).abs() < 1e-4);
    }

    #[test]
    fn test_gatekeeper_ignores_atr_sl_and_vetoes_macro_sensor_anomalies() {
        // PLAN V1-D OVERRIDE: atr_sl thuộc độc quyền Tầng Risk, Gatekeeper KHÔNG kiểm tra sensors.atr_sl!
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 10]);
        sensors.atr_sl = Arc::new(vec![0.0; 10]); // atr_sl == 0.0 không làm Gatekeeper báo DataAnomaly
        sensors.efficiency_ratio = Arc::new(vec![0.50; 10]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 10, Some(true));
        matrix.chaos_index = Arc::new(vec![0.30; 10]);
        matrix.directional_force = Arc::new(vec![0.25; 10]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "Gatekeeper V2 không được chặn atr_sl == 0.0 (thuộc Risk Layer)!");
        assert_eq!(eval.regime, MarketRegime::Trending);
        assert_eq!(eval.trend_direction, TrendDirection::Bullish);

        // Thiếu hoặc NaN các cảm biến Gatekeeper (Dual-EMA) -> DataAnomaly
        sensors.ema_fast_macro = Arc::new(vec![f64::NAN; 10]);
        let eval_ema_nan = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval_ema_nan.passed);
        assert_eq!(eval_ema_nan.veto_reason, Some(GateVetoReason::DataAnomaly));
        assert_eq!(eval_ema_nan.trend_direction, TrendDirection::Neutral);
    }

    #[test]
    fn test_gatekeeper_chaos_immediate_veto() {
        let mut config = HeliosConfigV3::default();
        config.macro_regime.chaos_veto_threshold = 0.65;
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.5, 1999.5, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.25; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.chaos_index = Arc::new(vec![0.75; 20]); // 0.75 >= 0.65 threshold
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::ChaosWhipsaw));
        assert_eq!(eval.regime, MarketRegime::TurbulentChaos);
        assert_eq!(eval.trend_direction, TrendDirection::Neutral);
        assert!(eval.is_hysteresis_active);
    }

    #[test]
    fn test_gatekeeper_chaos_hysteresis_lock() {
        let mut config = HeliosConfigV3::default();
        config.macro_regime.chaos_veto_threshold = 0.65;
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.25; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.directional_force = Arc::new(vec![0.30; 20]);
        // Bar 8: 0.70 (kích hoạt bão >= 0.65)
        // Bar 9: 0.62 (chưa hạ dưới t_exit = 0.55)
        // Bar 10: 0.60 (vẫn >= 0.55)
        let mut chaos_vec = vec![0.30; 20];
        chaos_vec[8] = 0.70;
        chaos_vec[9] = 0.62;
        chaos_vec[10] = 0.60;
        matrix.chaos_index = Arc::new(chaos_vec);

        let mut tracker = ChaosTracker::new();
        for bar in 8..=10 {
            let tick = env.tick(bar);
            let eval = RegimeGatekeeper::evaluate_with_tracker(&tick, &sensors, &matrix, &config, &mut tracker);
            assert!(!eval.passed);
            assert_eq!(eval.veto_reason, Some(GateVetoReason::ChaosWhipsaw));
            assert!(eval.is_hysteresis_active);
        }
    }

    #[test]
    fn test_gatekeeper_chaos_hysteresis_release() {
        let mut config = HeliosConfigV3::default();
        config.macro_regime.chaos_veto_threshold = 0.65;
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.25; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);
        // Bar 7: 0.70 (kích hoạt bão >= 0.65)
        // Bar 8: 0.50 (hạ nhiệt dưới t_exit = 0.55 -> giải phóng)
        // Bar 10: 0.60 (vẫn < 0.65 và bão trước đó đã hạ nhiệt)
        let mut chaos_vec = vec![0.30; 20];
        chaos_vec[7] = 0.70;
        chaos_vec[8] = 0.50;
        chaos_vec[10] = 0.60;
        matrix.chaos_index = Arc::new(chaos_vec);

        let mut tracker = ChaosTracker::new();
        for bar in 7..=9 {
            let tick = env.tick(bar);
            let _ = RegimeGatekeeper::evaluate_with_tracker(&tick, &sensors, &matrix, &config, &mut tracker);
        }
        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate_with_tracker(&tick, &sensors, &matrix, &config, &mut tracker);
        assert!(eval.passed);
        assert_eq!(eval.veto_reason, None);
        assert_eq!(eval.regime, MarketRegime::Trending);
        assert!(!eval.is_hysteresis_active);
    }

    #[test]
    fn test_gatekeeper_data_anomaly_nan() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![f64::NAN; 10]);
        sensors.atr_sl = Arc::new(vec![10.0; 10]);
        matrix.chaos_index = Arc::new(vec![0.30; 10]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::DataAnomaly));
        assert_eq!(eval.regime, MarketRegime::DataAnomaly);

        // Ticket #4 & #4B: Test ±Inf & NATR âm -> DataAnomaly
        sensors.natr = Arc::new(vec![f64::INFINITY; 10]);
        sensors.atr_sl = Arc::new(vec![10.0; 10]);
        let eval_inf = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_inf.veto_reason, Some(GateVetoReason::DataAnomaly));

        sensors.natr = Arc::new(vec![-0.1; 10]);
        let eval_neg_natr = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_neg_natr.veto_reason, Some(GateVetoReason::DataAnomaly));

        sensors.natr = Arc::new(vec![0.45; 10]);
        sensors.atr_sl = Arc::new(vec![f64::NAN; 10]); // PLAN V1-D: Gatekeeper không kiểm tra atr_sl
        sensors.efficiency_ratio = Arc::new(vec![0.50; 10]);
        matrix.directional_force = Arc::new(vec![0.25; 10]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 10, Some(true));
        let eval_atr_nan_ok = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval_atr_nan_ok.passed, "atr_sl = NaN không được kích hoạt DataAnomaly tại Gatekeeper!");

        // Kiểm tra NaN/Inf cho Dual-EMA -> DataAnomaly
        sensors.ema_fast_macro = Arc::new(vec![f64::NAN; 10]);
        assert_eq!(
            RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config).veto_reason,
            Some(GateVetoReason::DataAnomaly)
        );
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 10, Some(true));
        sensors.ema_slow_anchor = Arc::new(vec![f64::INFINITY; 10]);
        assert_eq!(
            RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config).veto_reason,
            Some(GateVetoReason::DataAnomaly)
        );
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 10, Some(true));
        sensors.ema_fast_anchor = Arc::new(vec![0.0; 10]);
        assert_eq!(
            RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config).veto_reason,
            Some(GateVetoReason::DataAnomaly)
        );
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 10, Some(true));

        // Token siêu nhỏ $1e-10 (không còn bị floor 1e-9 chặn oan!)
        let mut env_subcent = MockTickEnv::with_prices(10, 1e-10, 1.001e-10, 0.999e-10, 1e-10);
        let tick_subcent = env_subcent.tick(5);
        sensors.atr_sl = Arc::new(vec![1e-12; 10]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 10]);
        let eval_subcent = RegimeGatekeeper::evaluate(&tick_subcent, &sensors, &matrix, &config);
        assert!(eval_subcent.passed, "Token giá siêu nhỏ $1e-10 phải PASS Gatekeeper!");
    }

    #[test]
    fn test_regime_classification_trending() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.efficiency_ratio = Arc::new(vec![0.45; 10]); // ER 0.45 >= 0.35
        matrix.directional_force = Arc::new(vec![0.30; 10]); // |dir_force| 0.30 >= 0.20
        matrix.squeeze_intensity = Arc::new(vec![0.25; 10]);

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::Trending);
    }

    #[test]
    fn test_regime_classification_transition_zone_stays_neutral() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Kịch bản 1: |dir_force| đạt chuẩn (0.30 >= 0.20) nhưng ER thấp (0.20 < 0.35) -> Neutral
        sensors.efficiency_ratio = Arc::new(vec![0.20; 10]);
        matrix.directional_force = Arc::new(vec![0.30; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.30; 10]);

        let regime1 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime1, MarketRegime::Neutral);

        // Kịch bản 2: ER vọt lên (0.45 >= 0.35) nhưng |dir_force| nằm trong Neutral Deadband (0.10 < 0.20) -> Vẫn phải giữ ở Neutral!
        sensors.efficiency_ratio = Arc::new(vec![0.45; 10]);
        matrix.directional_force = Arc::new(vec![0.10; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.30; 10]);

        let regime2 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime2, MarketRegime::Neutral, "Lọt Neutral Deadband (|dir_force| < 0.20) phải đứng ngoài tại Neutral!");
    }

    #[test]
    fn test_regime_classification_neutral_without_range_bound() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Kịch bản 1: Squeeze nén chặt nhưng ER/dir_force yếu -> Vòng 1 trả MarketRegime::Neutral
        sensors.efficiency_ratio = Arc::new(vec![0.20; 10]);
        matrix.directional_force = Arc::new(vec![0.05; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.75; 10]);
        let regime1 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime1, MarketRegime::Neutral);

        // Kịch bản 2: dir_force yếu và ER thấp
        matrix.squeeze_intensity = Arc::new(vec![0.50; 10]);
        sensors.efficiency_ratio = Arc::new(vec![0.15; 10]);
        matrix.directional_force = Arc::new(vec![0.02; 10]);
        let regime2 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime2, MarketRegime::Neutral);
    }

    #[test]
    fn test_regime_classification_trending_in_high_squeeze_dual_consensus() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Mô hình Cờ Tăng Tiếp Diễn (High Tight Flag): Squeeze cao >= 0.65 nhưng cả ER và |dir_force| đều đạt chuẩn xu hướng
        sensors.efficiency_ratio = Arc::new(vec![0.40; 10]); // ER 0.40 >= 0.35
        matrix.directional_force = Arc::new(vec![0.30; 10]); // |dir_force| 0.30 >= 0.20
        matrix.squeeze_intensity = Arc::new(vec![0.70; 10]); // Squeeze 0.70 >= 0.65

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::Trending, "Đồng thuận kép ER & dir_force trong vùng Squeeze cao phải phân loại là Trending");
    }

    #[test]
    fn test_regime_classification_neutral_in_high_squeeze_single_indicator() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Chop Zone vô hướng: Squeeze cao >= 0.65, |dir_force| >= 0.20 nhưng ER gãy sụp < 0.35
        sensors.efficiency_ratio = Arc::new(vec![0.20; 10]); // ER 0.20 < 0.35
        matrix.directional_force = Arc::new(vec![0.30; 10]); // |dir_force| 0.30 >= 0.20
        matrix.squeeze_intensity = Arc::new(vec![0.70; 10]); // Squeeze 0.70 >= 0.65

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::Neutral, "Thiếu đồng thuận kép trong vùng Squeeze cao phải trả Neutral để bảo vệ vốn");
    }

    #[test]
    fn test_regime_data_anomaly_on_nan_inputs() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.efficiency_ratio = Arc::new(vec![f64::NAN; 10]);
        matrix.directional_force = Arc::new(vec![0.25; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.50; 10]);
        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::DataAnomaly);
    }

    #[test]
    fn test_gatekeeper_chaos_hysteresis_preserves_state_on_nan_bar() {
        // PA K3 / H-V3-08: Khi gặp 1 nến NaN, Gatekeeper trả DataAnomaly và ChaosTracker giữ nguyên trạng thái cũ
        let mut config = HeliosConfigV3::default();
        config.macro_regime.chaos_veto_threshold = 0.65;
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let mut chaos_vec = vec![0.30; 20];
        chaos_vec[8] = 0.80;      // Bão kích hoạt ở bar 8
        chaos_vec[9] = f64::NAN;  // Đứt dữ liệu ở bar 9 -> DataAnomaly, giữ nguyên trạng thái bão
        chaos_vec[10] = 0.60;     // Bar 10 nằm trong [t_exit=0.55, t_enter=0.65) -> vẫn khóa bão
        chaos_vec[11] = 0.40;     // Bar 11 < t_exit -> mở khóa sạch sẽ
        matrix.chaos_index = Arc::new(chaos_vec);

        let mut tracker = ChaosTracker::new();
        let eval8 = RegimeGatekeeper::evaluate_with_tracker(&env.tick(8), &sensors, &matrix, &config, &mut tracker);
        assert_eq!(eval8.veto_reason, Some(GateVetoReason::ChaosWhipsaw));
        assert!(tracker.is_in_chaos());

        let eval9 = RegimeGatekeeper::evaluate_with_tracker(&env.tick(9), &sensors, &matrix, &config, &mut tracker);
        assert_eq!(eval9.veto_reason, Some(GateVetoReason::DataAnomaly));
        assert!(tracker.is_in_chaos(), "Gặp 1 nến NaN phải giữ nguyên trạng thái bão cũ!");

        let eval10 = RegimeGatekeeper::evaluate_with_tracker(&env.tick(10), &sensors, &matrix, &config, &mut tracker);
        assert_eq!(eval10.veto_reason, Some(GateVetoReason::ChaosWhipsaw));

        let eval11 = RegimeGatekeeper::evaluate_with_tracker(&env.tick(11), &sensors, &matrix, &config, &mut tracker);
        assert!(eval11.passed);
        assert!(!tracker.is_in_chaos());
    }

    #[test]
    fn test_regime_4b1_impulse_crash_breaks_lag_immediately_via_linreg_slope() {
        // 🛡️ G-Clean 3: Không dùng ADX 2 lớp EMA trễ. ER = 0.43 >= 0.35 và tanh(LinReg_Slope / ATR) = tanh(-0.60) ≈ -0.537 <= -0.20
        // => PHẢI chuyển ngay sang Trending Bearish ở nến 1!
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let matrix = MarketMatrixV3::default();

        sensors.efficiency_ratio = Arc::new(vec![0.43; 10]);
        sensors.trend_slope = Arc::new(vec![-0.60; 10]);
        sensors.trend_atr = Arc::new(vec![1.0; 10]);

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(
            regime,
            MarketRegime::Trending,
            "Cú sập thẳng với ER=0.43 và tanh(slope/atr)≈-0.537 phải chuyển ngay sang Trending!"
        );
    }

    #[test]
    fn test_regime_4b1_v_shape_wick_and_deadband_stay_neutral() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // 1. Cú xả rút râu V-shape: |dir_force| lớn (0.48) nhưng giá rút hồi kéo ER tụt về 0.25 < 0.35 => giữ Neutral!
        sensors.efficiency_ratio = Arc::new(vec![0.25; 10]);
        matrix.directional_force = Arc::new(vec![-0.48; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.30; 10]);
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::Neutral,
            "V-shape rút râu (ER < min_er) phải giữ Neutral thay vì nhảy Trending!"
        );

        // 2. G-Clean 3 Neutral Deadband: |dir_force| = 0.10 < min_dir_force (0.20) dù ER = 0.40 => Neutral!
        sensors.efficiency_ratio = Arc::new(vec![0.40; 10]);
        matrix.directional_force = Arc::new(vec![0.10; 10]);
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::Neutral,
            "Khi |dir_force| < min_dir_force (Neutral Deadband), phải trả Neutral!"
        );
    }

    #[test]
    fn test_regime_4b1_strict_data_anomaly_and_config_sanitization() {
        let mut config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);

        // 1. Mảng rỗng (None) KHÔNG được im lặng rơi về 0.0 -> RangeBound mà phải trả DataAnomaly!
        let empty_sensors = HeliosSensors::default();
        let empty_matrix = MarketMatrixV3::default();
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &empty_sensors, &empty_matrix, &config, None),
            MarketRegime::DataAnomaly
        );

        // 2. Dữ liệu âm hoặc directional_force = NaN hoặc trend_slope/trend_atr lệch độ dài -> DataAnomaly
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.efficiency_ratio = Arc::new(vec![-0.1; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 10]);
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::DataAnomaly
        );

        sensors.efficiency_ratio = Arc::new(vec![0.45; 10]);
        matrix.directional_force = Arc::new(vec![f64::NAN; 10]);
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::DataAnomaly
        );

        matrix.directional_force = Arc::default();
        sensors.trend_slope = Arc::new(vec![0.40; 10]); // có trend_slope nhưng thiếu trend_atr -> lệch độ dài => DataAnomaly
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::DataAnomaly
        );

        // 3. Config bẩn (min_trending_er = NaN, min_dir_force = NaN) -> fallback an toàn về 0.35 / 0.20
        sensors.trend_atr = Arc::new(vec![1.0; 10]); // tanh(0.40) ≈ 0.3799 >= 0.20
        config.macro_regime.min_trending_er = f64::NAN;
        config.macro_regime.min_dir_force = f64::NAN;
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::Trending
        );
    }

    // =========================================================================
    // 🛡️ BỘ UNIT TESTS TIỂU CHẶNG 4B-3: CHAOS 4B + FLOOR M2+ + DRY FRICTION
    // =========================================================================

    #[test]
    fn test_chaos_4b3_mtf_hysteresis_persists_across_full_15m_and_4h_candle() {
        // 🛡️ BUG CHẾT LÂM SÀNG CŨ (lookback_bars = 5):
        // Nến 4h thứ 1 (bar 0..240) có bão chaos_index = 0.80 >= 0.65.
        // Nến 4h thứ 2 (bar 240..480) hạ nhẹ về 0.60 (trong dải trễ [0.55, 0.65)).
        // Code cũ tự mở khóa ngay ở bar 244 (phút thứ 4)!
        // Cách 4B đếm bậc chuyển MTF PHẢI giữ khóa trọn vẹn tới tận phút cuối bar 479!
        let mut config = HeliosConfigV3::default();
        config.macro_regime.chaos_veto_threshold = 0.65;
        let len = 500;
        let mut env = MockTickEnv::with_prices(len, 2000.0, 2000.5, 1999.5, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);

        let mut chaos_vec = vec![0.30; len];
        for v in chaos_vec.iter_mut().take(240) {
            *v = 0.80; // Nến 4h bão lớn
        }
        for v in chaos_vec.iter_mut().take(480).skip(240) {
            *v = 0.60; // Nến 4h kế tiếp nằm trong dải trễ [0.55, 0.65)
        }
        matrix.chaos_index = Arc::new(chaos_vec);

        // Chạy tuần tự qua ChaosTracker O(1) — không bao giờ tự mở khóa sớm giữa cơn bão kể cả vượt >100 nến!
        let mut tracker = ChaosTracker::new();
        for idx in 0..480usize {
            let tick = env.tick(idx);
            let eval = RegimeGatekeeper::evaluate_with_tracker(&tick, &sensors, &matrix, &config, &mut tracker);
            assert!(
                !eval.passed && eval.veto_reason == Some(GateVetoReason::ChaosWhipsaw) && eval.is_hysteresis_active,
                "Schmitt Trigger O(1) phải giữ khóa bão xuyên suốt tại bar {}!",
                idx
            );
        }

        // Sang bar 480: tụt xuống 0.30 < t_exit (0.55) -> giải phóng ngay lập tức!
        let tick_clear = env.tick(480);
        let eval_clear = RegimeGatekeeper::evaluate_with_tracker(&tick_clear, &sensors, &matrix, &config, &mut tracker);
        assert!(eval_clear.passed, "Khi hạ xuống 0.30 < 0.55 phải mở khóa ngay!");
        assert!(!eval_clear.is_hysteresis_active);
    }

    #[test]
    fn test_chaos_4b3_sanitize_thresholds_prevent_permanent_lock_and_neg_chaos() {
        let mut config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.5, 1999.5, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.50; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        // 1. Chống khóa vĩnh viễn khi delta >= t_enter (VD t_enter = 0.40, delta = 0.80 -> t_exit kẹp >= 0.01):
        // Bar 8 bão 0.80, Bar 9 & 10 thị trường phẳng yên bình 0.0 < 0.01 -> PHẢI MỞ KHÓA!
        config.macro_regime.chaos_veto_threshold = 0.40;
        config.macro_regime.chaos_hysteresis_delta = 0.80;
        let mut chaos_vec = vec![0.0; 20];
        chaos_vec[8] = 0.80;
        matrix.chaos_index = Arc::new(chaos_vec);
        let tick = env.tick(10);
        let eval_unlock = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(
            eval_unlock.passed,
            "delta >= t_enter phải bị kẹp t_exit >= 0.01 để chaos = 0.0 vẫn mở khóa được!"
        );

        // 2. Config bẩn t_enter = NaN hoặc <= 0.0 -> sanitize fallback 0.65 (chặn bão 0.80, cho qua 0.30)
        config.macro_regime.chaos_veto_threshold = f64::NAN;
        config.macro_regime.chaos_hysteresis_delta = -0.5;
        matrix.chaos_index = Arc::new(vec![0.80; 20]);
        let eval_nan_enter = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_nan_enter.veto_reason, Some(GateVetoReason::ChaosWhipsaw));
        assert!((eval_nan_enter.chaos_threshold - 0.65).abs() < 1e-12);

        config.macro_regime.chaos_veto_threshold = -1.0;
        matrix.chaos_index = Arc::new(vec![0.30; 20]);
        let eval_neg_enter = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval_neg_enter.passed, "t_enter <= 0 phải fallback về 0.65, không đóng băng vĩnh viễn!");

        // 3. current_chaos < 0.0 -> DataAnomaly ở Gatekeeper & floor::check_economic_floor(NaN) -> DataAnomaly
        matrix.chaos_index = Arc::new(vec![-0.1; 20]);
        let eval_neg_chaos = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_neg_chaos.veto_reason, Some(GateVetoReason::DataAnomaly));
        assert_eq!(eval_neg_chaos.regime, MarketRegime::DataAnomaly);

        assert_eq!(
            helios::gatekeeper::floor::check_economic_floor(f64::NAN, 0.2),
            Some(GateVetoReason::DataAnomaly)
        );
        assert_eq!(
            helios::gatekeeper::floor::check_economic_floor(0.5, -0.1),
            Some(GateVetoReason::DataAnomaly)
        );
    }

    #[test]
    fn test_floor_4b3_friction_mult_scales_forex_crypto_memecoin_and_legacy_json() {
        // 1. Bảo toàn đẳng thức Telemetry: fee_floor_pct + min_alpha_pct == required_min_natr_pct
        let mut config = HeliosConfigV3::default();
        config.macro_regime.min_natr_friction_mult = 2.25;
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.5, 1999.5, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, 20, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.20; 20]);
        matrix.directional_force = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed);
        assert!((eval.fee_floor_pct - 0.10).abs() < 1e-9);
        assert!((eval.required_min_natr_pct - 0.225).abs() < 1e-9);
        assert!((eval.fee_floor_pct + eval.min_alpha_pct - eval.required_min_natr_pct).abs() < 1e-12);

        // 2. Tương thích ngược JSON cũ: ArbiterConfig deserialize sạch, và MacroRegimeConfig không map nhầm min_natr_threshold
        let legacy_arbiter = serde_json::json!({
            "min_confidence_threshold": 0.25,
            "chaos_veto_threshold": 0.70,
            "min_natr_threshold": 0.0012
        });
        let _parsed_arb: helios::config::ArbiterConfig =
            serde_json::from_value(legacy_arbiter).expect("Legacy ArbiterConfig JSON phải deserialize sạch!");
        let legacy_macro = serde_json::json!({
            "chaos_veto_threshold": 0.70,
            "min_natr_threshold": 0.0012
        });
        let parsed_mr: helios::config::MacroRegimeConfig =
            serde_json::from_value(legacy_macro).expect("Legacy MacroRegimeConfig JSON phải deserialize sạch!");
        assert!((parsed_mr.min_natr_friction_mult - 1.25).abs() < 1e-12);
        assert!((parsed_mr.chaos_veto_threshold - 0.70).abs() < 1e-12);
    }

    #[test]
    fn test_scanners_4b3_dry_effective_friction_reacts_to_live_spread() {
        use helios::arbiter::TacticalScanner;
        use helios::scanners::absorption::AbsorptionScanner;
        use helios::scanners::range_osc::RangeOscScanner;

        // 1. AbsorptionScanner: dải BB rộng 20.0 (1.0% giá = 2000), ATR = 10.0.
        // Bình thường (live_spread = 0.0): roundtrip = 0.001 -> min_width = 10 + 2*0.001*2000 = 14.0 <= 20.0 (PASS sàn)
        // Khi live_spread giãn lên 0.0040 (0.40%): effective_friction = 0.0048 -> min_width = 10 + 2*0.0048*2000 = 29.2 > 20.0 (VETO!)
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.min_activation_score = 0.05;
        config.tactical_sniper.absorption.squeeze_threshold = 0.50;
        let len = 10;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1990.0; len];
        let mut closes = vec![1998.0; len];
        highs[5] = 1999.0;
        lows[5] = 1989.0;  // quét xuống sát bb_lower = 1990 (%B_low <= 0)
        closes[5] = 1998.0; // rút chân mạnh CLV = +0.80, vẫn <= bb_middle = 2000

        let raw_abs = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1992.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![2000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let view_abs = DataView::new(raw_abs);
        let ind_mgr = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick_abs = TickContext {
            i: 5,
            equity: 1000.0,
            data_view: &view_abs,
            indicator_manager: &ind_mgr,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.bb_upper = Arc::new(vec![2010.0; len]);
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_lower = Arc::new(vec![1990.0; len]); // bb_width = 20.0
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_z_score = Arc::new(vec![2.5; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.75; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        assert!(
            AbsorptionScanner.scan(&tick_abs, &sensors, &matrix, &config).is_some(),
            "AbsorptionScanner phải bắn tín hiệu khi spread bình thường!"
        );
        config.risk_management.risk_base.live_spread_pct = 0.0040;
        assert!(
            AbsorptionScanner.scan(&tick_abs, &sensors, &matrix, &config).is_none(),
            "AbsorptionScanner PHẢI VETO khi live_spread_pct giãn rộng vượt sàn kinh tế dải BB!"
        );

        // 2. RangeOscScanner: hộp [1970..2030] cao 60.0 (3.0% giá = 2000), ATR = 10.0.
        // Bình thường (live_spread = 0.0): 3 * 0.001 * 2000 = 6.0 <= 60.0 (PASS)
        // Khi live_spread giãn lên 0.012 (1.2%): effective_friction = 0.0128 -> 3 * 0.0128 * 2000 = 76.8 > 60.0 (VETO!)
        config.risk_management.risk_base.live_spread_pct = 0.0;
        config.tactical_sniper.range.min_activation_score = 0.05;
        config.tactical_sniper.range.box_shock_atr_threshold = 10.0;
        let r_len = 45;
        let mut hi_r = vec![2005.0; r_len];
        let mut lo_r = vec![1995.0; r_len];
        let mut cl_r = vec![2000.0; r_len];
        // Bằng chứng hộp thật: chạm biên trên 2030 & biên dưới 1970 rồi hồi về POC = 2000
        hi_r[15] = 2030.0;
        lo_r[20] = 1970.0;
        hi_r[25] = 2005.0;
        lo_r[34] = 1972.0;
        hi_r[34] = 1982.0;
        cl_r[34] = 1974.0;
        lo_r[35] = 1969.0;  // quét dưới VAL = 1970
        hi_r[35] = 1984.0;
        cl_r[35] = 1982.0;  // bật mạnh trong vùng gần VAL, delta_norm = (1982-2000)/30 = -0.60, CLV = +0.733
        let raw_r = RawDataCache {
            datetime: Arc::new(vec![0i64; r_len]),
            open: Arc::new(vec![1975.0; r_len]),
            high: Arc::new(hi_r),
            low: Arc::new(lo_r),
            close: Arc::new(cl_r),
            volume: Arc::new(vec![1000.0; r_len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let view_r = DataView::new(raw_r);
        let tick_r = TickContext {
            i: 35,
            equity: 1000.0,
            data_view: &view_r,
            indicator_manager: &ind_mgr,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        sensors.atr_sl = Arc::new(vec![10.0; r_len]);
        sensors.atr_signal = Arc::new(vec![10.0; r_len]);
        sensors.vol_sma = Arc::new(vec![1000.0; r_len]);
        sensors.vol_z_score = Arc::new(vec![0.5; r_len]);
        sensors.bb_upper = Arc::new(vec![2030.0; r_len]);
        sensors.bb_middle = Arc::new(vec![2000.0; r_len]);
        sensors.bb_lower = Arc::new(vec![1970.0; r_len]); // box_height = 60.0
        matrix.squeeze_intensity = Arc::new(vec![0.20; r_len]);
        matrix.directional_force = Arc::new(vec![0.0; r_len]);

        assert!(
            RangeOscScanner.scan(&tick_r, &sensors, &matrix, &config).is_some(),
            "RangeOscScanner phải bắn tín hiệu khi spread bình thường!"
        );
        config.risk_management.risk_base.live_spread_pct = 0.012;
        assert!(
            RangeOscScanner.scan(&tick_r, &sensors, &matrix, &config).is_none(),
            "RangeOscScanner PHẢI VETO khi live_spread_pct giãn rộng vượt sàn kinh tế hộp!"
        );
    }

    // =========================================================================
    // 🛡️ BỘ UNIT TESTS PLAN 2: MICROCHAOS O(1), MACROFLATLINE 15m/4h, OHLC GUARD & H-V3-18
    // =========================================================================

    #[test]
    fn test_micro_chaos_schmitt_trigger_persists_over_100_bars_and_releases() {
        let mut tracker = ChaosTracker::new();
        // Bật bão tại bar 0 (0.80 >= 0.65)
        let (veto0, hyst0) = tracker.update(0.80, 0.65, 0.10);
        assert_eq!(veto0, Some(GateVetoReason::ChaosWhipsaw));
        assert!(hyst0);

        // Giữ bão liên tục 150 nến trong dải trễ [0.55, 0.65) -> KHÔNG BAO GIỜ tự mở khóa sớm!
        for bar in 1..=150 {
            let val = 0.56 + ((bar % 7) as f64) * 0.01; // dao động 0.56..0.62
            let (veto, hyst) = tracker.update(val, 0.65, 0.10);
            assert_eq!(
                veto,
                Some(GateVetoReason::ChaosWhipsaw),
                "Bar {}: Schmitt Trigger O(1) phải giữ bão liên tục vượt qua 100 nến!",
                bar
            );
            assert!(hyst);
        }

        // Tụt xuống 0.54 < t_exit (0.55) -> mở khóa ngay lập tức!
        let (veto_exit, hyst_exit) = tracker.update(0.54, 0.65, 0.10);
        assert_eq!(veto_exit, None);
        assert!(!hyst_exit);
        assert!(!tracker.is_in_chaos());
    }

    #[test]
    fn test_macro_flatline_zero_natr_with_zero_fee_and_macro_tf_natr() {
        use ferro_trade::data::global_cache::{CacheConfig, GlobalCache};
        use ferro_trade::data::Timeframe;
        use helios::sensors::SensorManager;

        // 1. Vá lỗ hổng fee == 0: 50 nến phẳng (NATR == 0.0) LUÔN trả MacroFlatline, không NaN / chia 0!
        let mut config = HeliosConfigV3::default();
        config.risk_management.risk_base.taker_fee_rate = 0.0;
        config.risk_management.risk_base.slippage_allowance_pct = 0.0;
        config.risk_management.risk_base.live_spread_pct = 0.0;

        let len = 50;
        let mut env = MockTickEnv::with_prices(len, 100.0, 100.0, 100.0, 100.0);
        let mut sensors = HeliosSensors::default();
        sensors.closes = Arc::new(vec![100.0; len]);
        sensors.natr = Arc::new(vec![0.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
        sensors.trend_slope = Arc::new(vec![0.0; len]);
        sensors.trend_atr = Arc::new(vec![1.0; len]);
        sensors.micro_chaos_atr_short = Arc::new(vec![0.0; len]);
        sensors.micro_chaos_atr_long = Arc::new(vec![0.0; len]);
        sensors.micro_chaos_er = Arc::new(vec![0.0; len]);
        let matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        assert!(matrix.chaos_index[49].is_finite() && matrix.chaos_index[49] == 0.0);

        let eval_flat = RegimeGatekeeper::evaluate(&env.tick(49), &sensors, &matrix, &config);
        assert!(!eval_flat.passed);
        assert_eq!(eval_flat.veto_reason, Some(GateVetoReason::MacroFlatline));

        // 2. Bước 2 F1: `sensors.natr` tính trực tiếp trên `macro_timeframe` (KHÔNG còn hardcode `T15m`),
        //    và `sensors.atr_sl` dùng `base_tf` sau `enforce_invariants_for_base(Some(base))`.
        let n = 4000usize;
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let mut ts = Vec::with_capacity(n);
        let mut o = Vec::with_capacity(n);
        let mut h = Vec::with_capacity(n);
        let mut l = Vec::with_capacity(n);
        let mut c = Vec::with_capacity(n);
        let mut v = Vec::with_capacity(n);
        let mut price = 1000.0_f64;
        for idx in 0..n {
            ts.push(start_ns + (idx as i64) * 60_000_000_000);
            let step = if idx % 2 == 0 { 1.2 } else { -0.9 };
            let open_p = price;
            let close_p = (price + step).max(10.0);
            o.push(open_p);
            h.push(open_p.max(close_p) + 0.8);
            l.push(open_p.min(close_p) - 0.7);
            c.push(close_p);
            v.push(1000.0);
            price = close_p;
        }
        let raw = RawDataCache::from_vectors(ts, o, h, l, c, v);
        let dv = DataView::new(raw.clone());
        let cache = GlobalCache::new(CacheConfig::default());

        let mut cfg_15m = HeliosConfigV3::default();
        cfg_15m.indicators.macro_timeframe = Timeframe::T15m;
        cfg_15m.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_15m.indicators.atr_sl.timeframe, Timeframe::T1m);

        let mut cfg_1h = HeliosConfigV3::default();
        cfg_1h.indicators.macro_timeframe = Timeframe::T1h;
        cfg_1h.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_1h.indicators.atr_sl.timeframe, Timeframe::T1m);

        let mut mgr_15 = IndicatorManager::new();
        let mut ctx_15 = InitContext { raw_data: &raw, data_view: &dv, cache: &cache, indicator_manager: &mut mgr_15 };
        let s_15m = SensorManager::init_sensors(&mut ctx_15, &cfg_15m.indicators);

        let mut mgr_1h = IndicatorManager::new();
        let mut ctx_1h = InitContext { raw_data: &raw, data_view: &dv, cache: &cache, indicator_manager: &mut mgr_1h };
        let s_1h = SensorManager::init_sensors(&mut ctx_1h, &cfg_1h.indicators);

        let natr_15 = s_15m.natr[n - 1];
        let natr_1h = s_1h.natr[n - 1];
        assert!(natr_15.is_finite() && natr_1h.is_finite());
        assert!(
            (natr_1h - natr_15).abs() > 1e-4,
            "F1: sensors.natr PHẢI chạy đúng theo macro_timeframe (T15m={} vs T1h={}), không còn cứng T15m!",
            natr_15, natr_1h
        );
        assert!(
            (s_15m.atr_sl[n - 1] - s_1h.atr_sl[n - 1]).abs() < 1e-12,
            "atr_sl phải đồng nhất trên base_tf=1m bất kể macro_timeframe!"
        );
    }

    #[test]
    fn test_gatekeeper_ohlc_inconsistency_returns_data_anomaly() {
        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.natr = Arc::new(vec![0.50; 10]);
        sensors.atr_sl = Arc::new(vec![5.0; 10]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 10]);
        let mut matrix = MarketMatrixV3::default();
        matrix.chaos_index = Arc::new(vec![0.10; 10]);
        matrix.directional_force = Arc::new(vec![0.30; 10]);

        // Case 1: open < low
        let mut env_open_low = MockTickEnv::with_prices(10, 1990.0, 2005.0, 1995.0, 2000.0);
        let e1 = RegimeGatekeeper::evaluate(&env_open_low.tick(5), &sensors, &matrix, &config);
        assert_eq!(e1.veto_reason, Some(GateVetoReason::DataAnomaly));

        // Case 2: close > high
        let mut env_close_high = MockTickEnv::with_prices(10, 2000.0, 2005.0, 1995.0, 2010.0);
        let e2 = RegimeGatekeeper::evaluate(&env_close_high.tick(5), &sensors, &matrix, &config);
        assert_eq!(e2.veto_reason, Some(GateVetoReason::DataAnomaly));
    }

    #[test]
    fn test_regime_classify_ignores_nan_squeeze_intensity() {
        // [H-V3-18]: Xóa biến chết `sq` khỏi classify_macro_regime để không đánh sập DataAnomaly oan TrendPB/Momentum
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.efficiency_ratio = Arc::new(vec![0.50; 10]);
        matrix.squeeze_intensity = Arc::new(vec![f64::NAN; 10]);
        matrix.directional_force = Arc::new(vec![0.30; 10]);

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::Trending);
    }

    // =========================================================================
    // 🛡️ BỘ UNIT TESTS PLAN V1-B: 1C-FINAL, PRECOMPUTED SERIES & LIVE EQUIVALENCE
    // =========================================================================

    #[test]
    fn test_gatekeeper_trend_direction_bullish_bearish_and_neutral_deadband() {
        let config = HeliosConfigV3::default();
        let len = 7;
        let opens = vec![100.0; len];
        let highs = vec![102.0; len];
        let lows = vec![98.0; len];
        let closes = vec![100.0; len];

        let mut sensors = HeliosSensors::default();
        sensors.natr = Arc::new(vec![0.50, 0.50, 0.50, 0.50, 0.10, 0.50, 0.50]);
        // Bar 0: Macro Up & Anchor Up -> Bullish
        // Bar 1: Macro == Slow (flat) -> Neutral
        // Bar 2: Macro Down & Anchor Down -> Bearish
        // Bar 3: Macro Up, Anchor Down (lệch pha) -> Neutral
        // Bar 4: natr = 0.10 < 0.125 -> VolatilityFlatline
        // Bar 5: chaos = 0.85 >= 0.78 -> TurbulentChaos
        // Bar 6: Macro Down, Anchor Up (lệch pha) -> Neutral
        sensors.ema_fast_macro = Arc::new(vec![105.0, 100.0, 95.0, 105.0, 105.0, 95.0, 95.0]);
        sensors.ema_slow_macro = Arc::new(vec![100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0]);
        sensors.ema_fast_anchor = Arc::new(vec![105.0, 105.0, 95.0, 95.0, 105.0, 95.0, 105.0]);
        sensors.ema_slow_anchor = Arc::new(vec![100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0]);

        let mut matrix = MarketMatrixV3::default();
        matrix.chaos_index = Arc::new(vec![0.20, 0.20, 0.20, 0.20, 0.20, 0.85, 0.20]);

        let series = PrecomputedGateSeries::from_ohlc(
            &opens, &highs, &lows, &closes, &sensors, &matrix, &config,
        );

        let e0 = series.get(0).unwrap();
        assert_eq!(e0.regime, MarketRegime::Trending);
        assert_eq!(e0.trend_direction, TrendDirection::Bullish);
        assert!(e0.passed);

        let e1 = series.get(1).unwrap();
        assert_eq!(e1.regime, MarketRegime::Neutral);
        assert_eq!(e1.trend_direction, TrendDirection::Neutral);
        assert!(e1.passed);

        let e2 = series.get(2).unwrap();
        assert_eq!(e2.regime, MarketRegime::Trending);
        assert_eq!(e2.trend_direction, TrendDirection::Bearish);

        let e3 = series.get(3).unwrap();
        assert_eq!(e3.regime, MarketRegime::Neutral);
        assert_eq!(e3.trend_direction, TrendDirection::Neutral);
        assert!(e3.passed);

        let e4 = series.get(4).unwrap();
        assert_eq!(e4.regime, MarketRegime::VolatilityFlatline);
        assert_eq!(e4.trend_direction, TrendDirection::Neutral);
        assert!(!e4.passed);

        let e5 = series.get(5).unwrap();
        assert_eq!(e5.regime, MarketRegime::TurbulentChaos);
        assert_eq!(e5.trend_direction, TrendDirection::Neutral);
        assert!(!e5.passed);

        let e6 = series.get(6).unwrap();
        assert_eq!(e6.regime, MarketRegime::Neutral);
        assert_eq!(e6.trend_direction, TrendDirection::Neutral);
    }

    #[test]
    fn test_gatekeeper_macro_flatline_10pct_recovery_hysteresis() {
        // roundtrip_fee = 0.10%, mult = 2.0 -> required_min = 0.20%, recovery = 0.20% * 1.10 = 0.22%
        let mut config = HeliosConfigV3::default();
        config.macro_regime.min_natr_friction_mult = 2.0;

        let len = 6;
        let opens = vec![100.0; len];
        let highs = vec![101.0; len];
        let lows = vec![99.0; len];
        let closes = vec![100.0; len];

        let mut sensors = HeliosSensors::default();
        sensors.natr = Arc::new(vec![0.21, 0.19, 0.21, f64::NAN, 0.215, 0.221]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));

        let mut matrix = MarketMatrixV3::default();
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.25; len]);

        let series = PrecomputedGateSeries::from_ohlc(
            &opens, &highs, &lows, &closes, &sensors, &matrix, &config,
        );

        assert_eq!(series.get(0).unwrap().regime, MarketRegime::Trending);
        assert_eq!(series.get(1).unwrap().veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(series.get(2).unwrap().veto_reason, Some(GateVetoReason::MacroFlatline));
        assert!(!series.get(2).unwrap().is_hysteresis_active, "MacroFlatline không bật nhầm cờ Chaos Hysteresis");
        assert_eq!(series.get(3).unwrap().veto_reason, Some(GateVetoReason::DataAnomaly));
        assert_eq!(series.get(4).unwrap().veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(series.get(5).unwrap().regime, MarketRegime::Trending);
        assert!(series.get(5).unwrap().passed);
    }

    #[ignore = "TODO(Sprint-4+): trend_hysteresis_pct (G-Clean 3) tạm cô lập khi Gatekeeper dùng Dual-EMA"]
    #[test]
    fn test_gatekeeper_trend_hysteresis_pct_off_vs_sticky() {
        // min_er = 0.40, min_dir_force = 0.25
        // Khi hyst = 0.20: stay_er = 0.32, stay_dir_force = 0.20
        // Bar 0: (0.42, 0.26) -> Trending Bullish
        // Bar 1: (0.35, 0.22) -> trong vùng trễ [0.32..0.40) & [0.20..0.25)
        // Bar 2: (0.31, 0.22) -> tụt dưới stay_er = 0.32 -> Neutral
        // Bar 3: (0.35, 0.22) -> đang Neutral, chưa đạt ngưỡng vào (0.40, 0.25) -> vẫn Neutral!
        // Bar 4: (0.41, 0.26) -> tái kích hoạt Trending
        // Bar 5: chaos = 0.85 -> TurbulentChaos (cắt trending_active)
        // Bar 6: chaos = 0.20, (0.35, 0.22) -> sau bão phải đạt đủ ngưỡng vào mới, nên vẫn Neutral!
        let len = 7;
        let opens = vec![100.0; len];
        let highs = vec![101.0; len];
        let lows = vec![99.0; len];
        let closes = vec![100.0; len];

        let mut sensors = HeliosSensors::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.42, 0.35, 0.31, 0.35, 0.41, 0.41, 0.35]);

        let mut matrix = MarketMatrixV3::default();
        matrix.chaos_index = Arc::new(vec![0.20, 0.20, 0.20, 0.20, 0.20, 0.85, 0.20]);
        matrix.directional_force = Arc::new(vec![0.26, 0.22, 0.22, 0.22, 0.26, 0.26, 0.22]);

        // Case A: trend_hysteresis_pct = 0.0 (tắt hysteresis)
        let mut cfg_off = HeliosConfigV3::default();
        cfg_off.macro_regime.min_trending_er = 0.40;
        cfg_off.macro_regime.min_dir_force = 0.25;
        cfg_off.macro_regime.trend_hysteresis_pct = 0.0;
        let s_off = PrecomputedGateSeries::from_ohlc(
            &opens, &highs, &lows, &closes, &sensors, &matrix, &cfg_off,
        );
        assert_eq!(s_off.get(0).unwrap().regime, MarketRegime::Trending);
        assert_eq!(s_off.get(1).unwrap().regime, MarketRegime::Neutral, "hyst = 0.0 phải tụt ngay về Neutral!");
        assert_eq!(s_off.get(1).unwrap().trend_direction, TrendDirection::Neutral);

        // Case B: trend_hysteresis_pct = 0.20 (sticky hysteresis)
        let mut cfg_sticky = cfg_off.clone();
        cfg_sticky.macro_regime.trend_hysteresis_pct = 0.20;
        let s_sticky = PrecomputedGateSeries::from_ohlc(
            &opens, &highs, &lows, &closes, &sensors, &matrix, &cfg_sticky,
        );
        assert_eq!(s_sticky.get(0).unwrap().regime, MarketRegime::Trending);
        assert_eq!(s_sticky.get(0).unwrap().trend_direction, TrendDirection::Bullish);
        assert_eq!(s_sticky.get(1).unwrap().regime, MarketRegime::Trending, "hyst = 0.20 phải giữ pha Trending!");
        assert_eq!(s_sticky.get(1).unwrap().trend_direction, TrendDirection::Bullish);
        assert_eq!(s_sticky.get(2).unwrap().regime, MarketRegime::Neutral, "Dưới 0.80*min phải thoát về Neutral!");
        assert_eq!(s_sticky.get(3).unwrap().regime, MarketRegime::Neutral, "Chưa đủ min_er/min_dir_force không được tái kích hoạt!");
        assert_eq!(s_sticky.get(4).unwrap().regime, MarketRegime::Trending);
        assert_eq!(s_sticky.get(5).unwrap().regime, MarketRegime::TurbulentChaos);
        assert_eq!(s_sticky.get(6).unwrap().regime, MarketRegime::Neutral, "Sau TurbulentChaos phải đạt ngưỡng vào đầy đủ!");
    }

    #[test]
    fn test_g_clean3_classify_trending_or_neutral_deadband_and_hysteresis() {
        use helios::gatekeeper::regime::classify_trending_or_neutral_with_state;

        let mut cfg = helios::config::MacroRegimeConfig::default();
        cfg.min_trending_er = 0.35;
        cfg.min_dir_force = 0.20;
        cfg.trend_hysteresis_pct = 0.20; // stay_er = 0.28, stay_dir_force = 0.16

        let mut state = false;
        // 1. Neutral Deadband: dir_force = 0.18 < 0.20 -> stays Neutral (state = false)
        let (r0, d0) = classify_trending_or_neutral_with_state(0.45, 0.18, &cfg, &mut state);
        assert_eq!((r0, d0, state), (MarketRegime::Neutral, TrendDirection::Neutral, false));

        // 2. Neutral -> Trending Bullish khi đạt er >= 0.35 && dir_force >= 0.20
        let (r1, d1) = classify_trending_or_neutral_with_state(0.36, 0.21, &cfg, &mut state);
        assert_eq!((r1, d1, state), (MarketRegime::Trending, TrendDirection::Bullish, true));

        // 3. Hysteresis giữ Bullish khi dir_force lùi về 0.17 (>= 0.16)
        let (r2, d2) = classify_trending_or_neutral_with_state(0.30, 0.17, &cfg, &mut state);
        assert_eq!((r2, d2, state), (MarketRegime::Trending, TrendDirection::Bullish, true));

        // 4. Rơi vào Neutral Deadband (< stay_dir_force 0.16) -> Trending Bullish -> Neutral
        let (r3, d3) = classify_trending_or_neutral_with_state(0.45, 0.12, &cfg, &mut state);
        assert_eq!((r3, d3, state), (MarketRegime::Neutral, TrendDirection::Neutral, false));

        // 5. Neutral -> Trending Bearish -> Neutral
        let (r4, d4) = classify_trending_or_neutral_with_state(0.40, -0.25, &cfg, &mut state);
        assert_eq!((r4, d4, state), (MarketRegime::Trending, TrendDirection::Bearish, true));
        let (r5, d5) = classify_trending_or_neutral_with_state(0.30, -0.17, &cfg, &mut state);
        assert_eq!((r5, d5, state), (MarketRegime::Trending, TrendDirection::Bearish, true));
        let (r6, d6) = classify_trending_or_neutral_with_state(0.40, -0.15, &cfg, &mut state);
        assert_eq!((r6, d6, state), (MarketRegime::Neutral, TrendDirection::Neutral, false));
    }

    #[test]
    fn test_precomputed_gate_series_500_bar_live_equivalence() {
        use ferro_trade::data::global_cache::{CacheConfig, GlobalCache};
        use helios::sensors::SensorManager;

        // 500 nến 1m đi qua đủ các pha: Warmup -> Flatline -> Trending Bullish -> Pullback/Neutral -> Chaos Whipsaw -> Trending Bearish
        let len = 500usize;
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let mut datetime = Vec::with_capacity(len);
        let mut open = Vec::with_capacity(len);
        let mut high = Vec::with_capacity(len);
        let mut low = Vec::with_capacity(len);
        let mut close = Vec::with_capacity(len);
        let mut volume = Vec::with_capacity(len);

        let mut price = 1000.0_f64;
        for idx in 0..len {
            // Dùng base 5m (500 nến = 41.6h) để Dual-EMA 1h (ema_slow >= 13) hoàn tất warmup và có pha Trending trong 500 nến
            datetime.push(start_ns + (idx as i64) * 300_000_000_000);
            let (delta, wick) = match idx {
                0..=119 => {
                    let d = if idx % 2 == 0 { 0.15 } else { -0.15 };
                    (d, 0.10)
                }
                120..=239 => (2.2, 0.30),
                240..=319 => {
                    let d = if idx % 3 == 0 { -1.2 } else { 0.5 };
                    (d, 0.40)
                }
                320..=379 => {
                    let d = if idx % 2 == 0 { 14.0 } else { -13.5 };
                    (d, 6.0)
                }
                _ => (-2.5, 0.30),
            };
            let o = price;
            let c = (price + delta).max(10.0);
            let h = o.max(c) + wick;
            let l = (o.min(c) - wick).max(1.0);
            open.push(o);
            high.push(h);
            low.push(l);
            close.push(c);
            volume.push(1000.0 + (idx % 23) as f64 * 50.0);
            price = c;
        }

        let mut config = HeliosConfigV3::default();
        config.indicators.macro_timeframe = ferro_trade::data::Timeframe::T15m;
        config.indicators.bbands_momentum.timeframe = ferro_trade::data::Timeframe::T5m;
        config.indicators.trend.period = 8;
        config.indicators.natr.period = 8;
        config.indicators.micro_chaos.period = 5;
        config.macro_regime.ema_fast_period = 3;
        config.macro_regime.ema_slow_period = 6;
        config.macro_regime.trend_hysteresis_pct = 0.20;
        config.enforce_invariants_for_base(Some(ferro_trade::data::Timeframe::T5m));

        // 1. Chạy Full Backtest (init 1 lần cho toàn bộ 0..500)
        let full_raw = RawDataCache::from_vectors(
            datetime.clone(),
            open.clone(),
            high.clone(),
            low.clone(),
            close.clone(),
            volume.clone(),
        );
        let full_dv = DataView::new(full_raw.clone());
        let full_cache = GlobalCache::new(CacheConfig::default());
        let mut full_mgr = IndicatorManager::new();
        let mut full_ctx = InitContext {
            raw_data: &full_raw,
            data_view: &full_dv,
            cache: &full_cache,
            indicator_manager: &mut full_mgr,
        };
        let full_sensors = SensorManager::init_sensors_with_macro(
            &mut full_ctx,
            &config.indicators,
            &config.macro_regime,
        );
        let full_matrix = MarketMatrixV3::from_sensors(&config, &full_sensors);
        let full_series = PrecomputedGateSeries::from_raw_data(
            &full_raw,
            &full_sensors,
            &full_matrix,
            &config,
        );
        assert_eq!(full_series.len(), len);

        let anomaly_count = full_series.as_slice().iter().filter(|e| e.regime == MarketRegime::DataAnomaly).count();
        let trending_count = full_series.as_slice().iter().filter(|e| e.regime == MarketRegime::Trending).count();
        assert!(anomaly_count > 0 && anomaly_count < len, "Phải có warmup DataAnomaly hữu hạn");
        assert!(trending_count > 0, "Phải có pha Trending trong chuỗi 500 nến");

        // 2. Giả lập `evaluate_live_tick`: mỗi bar t in 0..500 chỉ cấp prefix 0..=t và gọi init() mới hoàn toàn
        for t in 0..len {
            let live_raw = RawDataCache::from_vectors(
                datetime[..=t].to_vec(),
                open[..=t].to_vec(),
                high[..=t].to_vec(),
                low[..=t].to_vec(),
                close[..=t].to_vec(),
                volume[..=t].to_vec(),
            );
            let live_dv = DataView::new(live_raw.clone());
            let live_cache = GlobalCache::new(CacheConfig::default());
            let mut live_mgr = IndicatorManager::new();
            let mut live_ctx = InitContext {
                raw_data: &live_raw,
                data_view: &live_dv,
                cache: &live_cache,
                indicator_manager: &mut live_mgr,
            };
            let live_sensors = SensorManager::init_sensors_with_macro(
                &mut live_ctx,
                &config.indicators,
                &config.macro_regime,
            );
            let live_matrix = MarketMatrixV3::from_sensors(&config, &live_sensors);
            let live_series = PrecomputedGateSeries::from_raw_data(
                &live_raw,
                &live_sensors,
                &live_matrix,
                &config,
            );

            let full_eval = full_series.get(t).expect("full_series[t] must exist");
            let live_eval = live_series.last().expect("live_series.last() must exist");

            assert_eq!(live_eval.regime, full_eval.regime, "Mismatch regime at bar {}", t);
            assert_eq!(live_eval.trend_direction, full_eval.trend_direction, "Mismatch trend_direction at bar {}", t);
            assert_eq!(live_eval.passed, full_eval.passed, "Mismatch passed at bar {}", t);
            assert_eq!(live_eval.veto_reason, full_eval.veto_reason, "Mismatch veto_reason at bar {}", t);
            assert_eq!(
                live_eval.is_hysteresis_active,
                full_eval.is_hysteresis_active,
                "Mismatch is_hysteresis_active at bar {}",
                t
            );
            assert!((live_eval.current_chaos - full_eval.current_chaos).abs() < 1e-12, "Mismatch chaos at bar {}", t);
            assert!((live_eval.market_natr_pct - full_eval.market_natr_pct).abs() < 1e-12, "Mismatch natr at bar {}", t);
        }
    }

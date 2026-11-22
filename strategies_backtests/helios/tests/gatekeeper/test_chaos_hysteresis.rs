// strategies_backtests/helios/tests/gatekeeper/test_chaos_hysteresis.rs
#![allow(unused_imports, dead_code)]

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
use helios::gatekeeper::{RegimeGatekeeper, MarketRegime, GateVetoReason, GateEvaluation};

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
        sensors.adx = Arc::new(vec![30.0; 20]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]); // 0.30 < 0.65 threshold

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

        sensors.natr = Arc::new(vec![0.10; 20]); // Macro NATR 0.10% < 0.22% (Sàn chi phí 0.10% + DNA Alpha 0.12%)
        sensors.atr_sl = Arc::new(vec![2.0; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(eval.regime, MarketRegime::VolatilityFlatline);
        assert!((eval.market_natr_pct - 0.10).abs() < 1e-4);
    }

    #[test]
    fn test_gatekeeper_permits_forex_low_volatility() {
        // 🛡️ TODO-AUDIT-NEW-61 (H-CFG-06): Forex biến động thấp KHÔNG được bị VETO oan.
        // Phí Forex: taker 0.005%, slippage 0.005% => roundtrip = (2*0.005% + 0.005%) = 0.015%
        // DNA min_natr_threshold = 0.0002 (cận dưới mới) => alpha 0.02% => required = 0.035%
        let mut config = HeliosConfigV3::default();
        config.risk_management.risk_base.taker_fee_rate = 0.00005;
        config.risk_management.risk_base.slippage_allowance_pct = 0.00005;
        config.arbiter.min_natr_threshold = 0.0002;

        let mut env = MockTickEnv::with_prices(20, 1.0000, 1.0002, 0.9998, 1.0000);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.04; 20]);       // EUR/USD Macro NATR 0.04% >= 0.035%
        sensors.atr_sl = Arc::new(vec![0.0004; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        sensors.adx = Arc::new(vec![30.0; 20]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);

        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "Forex NATR 0.04% phải PASS khi alpha DNA = 0.02%!");
        assert_eq!(eval.veto_reason, None);
        assert_eq!(eval.regime, MarketRegime::Trending);
        assert!((eval.required_min_natr_pct - 0.035).abs() < 1e-9, "required = 0.015% phí + 0.02% alpha");

        // 🧪 Nhóm đối chứng: cận dưới DNA cũ (0.0008) => required = 0.095% => VETO oan 100% nến Forex
        config.arbiter.min_natr_threshold = 0.0008;
        let tick_old = env.tick(10);
        let eval_old = RegimeGatekeeper::evaluate(&tick_old, &sensors, &matrix, &config);
        assert!(!eval_old.passed, "Dải DNA cũ phải tái hiện bẫy tê liệt Forex");
        assert_eq!(eval_old.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(eval_old.regime, MarketRegime::VolatilityFlatline);
    }

    #[test]
    fn test_gatekeeper_filters_memecoin_high_noise() {
        // 🛡️ TODO-AUDIT-NEW-61 (H-CFG-06): Memecoin đi ngang nhiễu (NATR 0.85%) phải bị lọc
        // khi GA đặt alpha 1.50% (vượt trần cũ 0.30%). Phí mặc định => roundtrip 0.10% => required = 1.60%
        let mut config = HeliosConfigV3::default();
        config.arbiter.min_natr_threshold = 0.0150;
        let roundtrip_fee_pct = (config.risk_management.risk_base.taker_fee_rate * 2.0
            + config.risk_management.risk_base.slippage_allowance_pct) * 100.0;
        let expected_required = roundtrip_fee_pct + 1.50;

        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.85; 20]);       // Vùng chop nhiễu của Memecoin
        sensors.atr_sl = Arc::new(vec![0.01; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        sensors.adx = Arc::new(vec![30.0; 20]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);

        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed, "Memecoin NATR 0.85% < required phải bị VETO!");
        assert_eq!(eval.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert_eq!(eval.regime, MarketRegime::VolatilityFlatline);
        assert!((eval.required_min_natr_pct - expected_required).abs() < 1e-9);

        // 🧪 Nhóm đối chứng: pha bứt phá thật (NATR 2.00% > required) => PASS
        sensors.natr = Arc::new(vec![2.00; 20]);
        let tick_burst = env.tick(10);
        let eval_burst = RegimeGatekeeper::evaluate(&tick_burst, &sensors, &matrix, &config);
        assert!(eval_burst.passed, "Memecoin NATR 2.00% vượt sàn phải PASS");
        assert_eq!(eval_burst.regime, MarketRegime::Trending);
    }

    #[test]
    fn test_gatekeeper_pa4d_plus_allows_compressed_micro_and_reacts_to_live_spread() {
        // 🛡️ Chặng 4A (PA 4D+ / Ticket #4 & #4B):
        // 1. Nến 1m nén chặt (atr_sl = 0.02% giá) trong thị trường vĩ mô khỏe KHÔNG bị veto oan.
        let mut config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.1, 1999.9, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 20]);
        sensors.atr_sl = Arc::new(vec![0.4; 20]); // 0.02% giá — vùng nén Squeeze BTC/Spot/Forex
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        sensors.adx = Arc::new(vec![30.0; 20]);
        matrix.squeeze_intensity = Arc::new(vec![0.70; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "PA 4D+: Nến nén vi mô 0.02% trong Macro khỏe phải PASS!");
        assert_eq!(eval.veto_reason, None);

        // 2. Khi sàn mất thanh khoản làm live_spread_pct giãn vọt (0.50%), MacroFlatline tự động nâng sàn & VETO!
        config.risk_management.risk_base.live_spread_pct = 0.0050; // 0.50% spread
        let eval_spread = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval_spread.passed, "live_spread_pct = 0.50% phải kích hoạt MacroFlatline!");
        assert_eq!(eval_spread.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert!(eval_spread.fee_floor_pct >= 0.58 - 1e-9);

        // 3. Ticket #4B: min_natr_threshold = NaN hoặc âm KHÔNG được tắt hay đục thủng sàn phí!
        config.risk_management.risk_base.live_spread_pct = 0.0;
        config.arbiter.min_natr_threshold = f64::NAN;
        sensors.natr = Arc::new(vec![0.05; 20]); // 0.05% < roundtrip_fee 0.10%
        let eval_nan_alpha = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_nan_alpha.veto_reason, Some(GateVetoReason::MacroFlatline));

        config.arbiter.min_natr_threshold = -0.05;
        let eval_neg_alpha = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_neg_alpha.veto_reason, Some(GateVetoReason::MacroFlatline));
        assert!((eval_neg_alpha.required_min_natr_pct - eval_neg_alpha.fee_floor_pct).abs() < 1e-12);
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
        sensors.adx = Arc::new(vec![30.0; 20]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        matrix.chaos_index = Arc::new(vec![0.30; 20]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "Nến vi mô nén tích lũy lành mạnh thì phải PASS!");
        assert_eq!(eval.veto_reason, None);
        assert_eq!(eval.regime, MarketRegime::Trending);
        assert!((eval.market_natr_pct - 0.45).abs() < 1e-4);
    }

    #[test]
    fn test_gatekeeper_micro_data_anomaly_zero_atr() {
        // Nếu nến vi mô chết thanh khoản hoàn toàn (ATR_SL <= 0.0), phải trả về DataAnomaly
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 10]);
        sensors.atr_sl = Arc::new(vec![0.0; 10]); // ATR = 0.0 lỗi dữ liệu
        matrix.chaos_index = Arc::new(vec![0.30; 10]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::DataAnomaly));
    }

    #[test]
    fn test_gatekeeper_chaos_immediate_veto() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.5, 1999.5, 2000.0);
        let tick = env.tick(10);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.25; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        matrix.chaos_index = Arc::new(vec![0.75; 20]); // 0.75 >= 0.65 threshold

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::ChaosWhipsaw));
        assert!(eval.is_hysteresis_active);
    }

    #[test]
    fn test_gatekeeper_chaos_hysteresis_lock() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.25; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        // Bar 8: 0.70 (kích hoạt bão >= 0.65)
        // Bar 9: 0.62 (chưa hạ dưới t_exit = 0.55)
        // Bar 10: 0.60 (vẫn >= 0.55)
        let mut chaos_vec = vec![0.30; 20];
        chaos_vec[8] = 0.70;
        chaos_vec[9] = 0.62;
        chaos_vec[10] = 0.60;
        matrix.chaos_index = Arc::new(chaos_vec);

        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::ChaosWhipsaw));
        assert!(eval.is_hysteresis_active);
    }

    #[test]
    fn test_gatekeeper_chaos_hysteresis_release() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.25; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        sensors.adx = Arc::new(vec![30.0; 20]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);
        // Bar 7: 0.70 (kích hoạt bão >= 0.65)
        // Bar 8: 0.50 (hạ nhiệt dưới t_exit = 0.55 -> giải phóng)
        // Bar 10: 0.60 (vẫn < 0.65 và bão trước đó đã hạ nhiệt)
        let mut chaos_vec = vec![0.30; 20];
        chaos_vec[7] = 0.70;
        chaos_vec[8] = 0.50;
        chaos_vec[10] = 0.60;
        matrix.chaos_index = Arc::new(chaos_vec);

        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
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

        // Test ATR_SL chứa NaN hoặc +Inf
        sensors.natr = Arc::new(vec![0.45; 10]);
        sensors.atr_sl = Arc::new(vec![f64::NAN; 10]);
        let eval2 = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval2.veto_reason, Some(GateVetoReason::DataAnomaly));

        sensors.atr_sl = Arc::new(vec![f64::INFINITY; 10]);
        let eval_atr_inf = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_atr_inf.veto_reason, Some(GateVetoReason::DataAnomaly));

        // Token siêu nhỏ $1e-10 (không còn bị floor 1e-9 chặn oan!)
        let mut env_subcent = MockTickEnv::with_prices(10, 1e-10, 1.001e-10, 0.999e-10, 1e-10);
        let tick_subcent = env_subcent.tick(5);
        sensors.atr_sl = Arc::new(vec![1e-12; 10]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 10]);
        sensors.adx = Arc::new(vec![30.0; 10]);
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
        sensors.adx = Arc::new(vec![28.0; 10]);              // ADX 28 >= 25
        matrix.squeeze_intensity = Arc::new(vec![0.25; 10]); // Squeeze 0.25 < 0.65

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::Trending);
    }

    #[test]
    fn test_regime_classification_transition_zone_stays_range_bound() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Kịch bản 1: ADX chớm nhích (22.0) nhưng ER thấp (0.20 < 0.35) -> Giữ ở RangeBound để cả Breakout (MomIGN) lẫn Fakeout cùng cạnh tranh
        sensors.efficiency_ratio = Arc::new(vec![0.20; 10]);
        sensors.adx = Arc::new(vec![22.0; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.30; 10]);

        let regime1 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime1, MarketRegime::RangeBound);

        // Kịch bản 2: ER vọt lên trong hộp sideways (0.45 >= 0.35) nhưng ADX thấp (14.0 < 25.0) -> Vẫn phải giữ ở RangeBound!
        sensors.efficiency_ratio = Arc::new(vec![0.45; 10]);
        sensors.adx = Arc::new(vec![14.0; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.30; 10]);

        let regime2 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime2, MarketRegime::RangeBound, "Thiếu ADX >= 25.0 không được nhảy nhầm sang Trending khóa phe Fakeout!");
    }

    #[test]
    fn test_regime_classification_range_bound() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Kịch bản 1: Squeeze nén chặt
        sensors.efficiency_ratio = Arc::new(vec![0.20; 10]);
        sensors.adx = Arc::new(vec![15.0; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.75; 10]); // Squeeze >= 0.65
        let regime1 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime1, MarketRegime::RangeBound);

        // Kịch bản 2: ADX yếu và ER thấp
        matrix.squeeze_intensity = Arc::new(vec![0.50; 10]);
        sensors.efficiency_ratio = Arc::new(vec![0.15; 10]);
        sensors.adx = Arc::new(vec![12.0; 10]);
        let regime2 = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime2, MarketRegime::RangeBound);
    }

    #[test]
    fn test_regime_classification_trending_in_high_squeeze_dual_consensus() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Mô hình Cờ Tăng Tiếp Diễn (High Tight Flag): Squeeze cao >= 0.65 nhưng cả ER và ADX đều đạt chuẩn xu hướng
        sensors.efficiency_ratio = Arc::new(vec![0.40; 10]); // ER 0.40 >= 0.35
        sensors.adx = Arc::new(vec![26.0; 10]);              // ADX 26 >= 25
        matrix.squeeze_intensity = Arc::new(vec![0.70; 10]); // Squeeze 0.70 >= 0.65

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::Trending, "Đồng thuận kép ER & ADX trong vùng Squeeze cao phải phân loại là Trending");
    }

    #[test]
    fn test_regime_classification_range_bound_in_high_squeeze_single_indicator() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // Chop Zone vô hướng bẫy ADX trễ: Squeeze cao >= 0.65, ADX vẫn neo cao >= 25 nhưng ER gãy sụp < 0.35
        sensors.efficiency_ratio = Arc::new(vec![0.20; 10]); // ER 0.20 < 0.35
        sensors.adx = Arc::new(vec![28.0; 10]);              // ADX trễ 28 >= 25
        matrix.squeeze_intensity = Arc::new(vec![0.70; 10]); // Squeeze 0.70 >= 0.65

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::RangeBound, "Thiếu đồng thuận kép trong vùng Squeeze cao phải phân loại là RangeBound để bảo vệ vốn");
    }

    #[test]
    fn test_regime_data_anomaly_on_nan_inputs() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.efficiency_ratio = Arc::new(vec![f64::NAN; 10]);
        sensors.adx = Arc::new(vec![25.0; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.50; 10]);
        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(regime, MarketRegime::DataAnomaly);
    }

    #[test]
    fn test_gatekeeper_chaos_hysteresis_breaks_on_nan_lookback() {
        // Ticket #1: NaN nằm giữa cửa sổ lookback 5 nến phải ngắt vòng lặp an toàn (không xuyên qua NaN để khóa bão cũ)
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::with_prices(20, 2000.0, 2000.005, 1999.995, 2000.0);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.natr = Arc::new(vec![0.45; 20]);
        sensors.atr_sl = Arc::new(vec![10.0; 20]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; 20]);
        sensors.adx = Arc::new(vec![30.0; 20]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; 20]);

        let mut chaos_vec = vec![0.30; 20];
        chaos_vec[8] = 0.80;      // Bão cũ ở bar 8
        chaos_vec[9] = f64::NAN;  // Đứt dữ liệu ở bar 9
        chaos_vec[10] = 0.60;     // Bar 10 nằm trong [t_exit=0.55, t_enter=0.65]
        matrix.chaos_index = Arc::new(chaos_vec);

        let tick = env.tick(10);
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "NaN ở bar 9 phải ngắt lookback hysteresis, không kéo bão từ bar 8 sang bar 10!");
    }

    #[test]
    fn test_regime_4b1_impulse_crash_breaks_adx_lag_immediately() {
        // 🛡️ Tiểu chặng 4B-1 (Bài toán Autopsy ETH -6%/1h):
        // ADX(14) mới bò lên 16.7 (< 25.0) nhưng ER = 0.43 >= 0.35 và |DI+ - DI-| = 48.0 >= 25.0
        // => PHẢI chuyển ngay sang Trending ở nến 1 (khóa bắt dao rơi, mở TrendPB & MomIGN)!
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        sensors.efficiency_ratio = Arc::new(vec![0.43; 10]);
        sensors.adx = Arc::new(vec![16.7; 10]); // ADX trễ 2 lớp < 25.0
        sensors.pdi = Arc::new(vec![7.0; 10]);
        sensors.mdi = Arc::new(vec![55.0; 10]); // |DI+ - DI-| = 48.0
        matrix.squeeze_intensity = Arc::new(vec![0.25; 10]);

        let regime = RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None);
        assert_eq!(
            regime,
            MarketRegime::Trending,
            "Cú sập thẳng (-6%/1h) với ER=0.43 và |DI+ - DI-|=48 phải chuyển ngay sang Trending!"
        );
    }

    #[test]
    fn test_regime_4b1_v_shape_wick_stays_range_bound_and_pullback_keeps_trending() {
        let config = HeliosConfigV3::default();
        let mut env = MockTickEnv::new(10);
        let tick = env.tick(5);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();

        // 1. Cú xả rút râu V-shape: |dir_force| lớn (0.48) nhưng giá rút hồi kéo ER tụt về 0.25 < 0.35 => giữ RangeBound cho ClimaxReversal!
        sensors.efficiency_ratio = Arc::new(vec![0.25; 10]);
        sensors.adx = Arc::new(vec![18.0; 10]);
        matrix.directional_force = Arc::new(vec![-0.48; 10]);
        matrix.squeeze_intensity = Arc::new(vec![0.30; 10]);
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::RangeBound,
            "V-shape rút râu (ER < min_er) phải giữ RangeBound để ClimaxReversal bắt đáy an toàn!"
        );

        // 2. Nhịp hồi ngắn giữa Trend khỏe (Pullback): |dir_force| tụt tạm về 0.10 nhưng ADX = 28 >= 25 & ER = 0.40 => giữ Trending!
        sensors.efficiency_ratio = Arc::new(vec![0.40; 10]);
        sensors.adx = Arc::new(vec![28.0; 10]);
        matrix.directional_force = Arc::new(vec![0.10; 10]);
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::Trending,
            "Nhịp hồi ngắn giữa sóng khỏe phải giữ vững Trending nhờ ADX cho TrendPullback!"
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

        // 2. Dữ liệu âm hoặc directional_force = NaN hoặc pdi/mdi lệch độ dài -> DataAnomaly
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.efficiency_ratio = Arc::new(vec![-0.1; 10]);
        sensors.adx = Arc::new(vec![30.0; 10]);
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
        sensors.pdi = Arc::new(vec![30.0; 10]); // có pdi nhưng thiếu mdi -> lệch độ dài => DataAnomaly
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::DataAnomaly
        );

        // 3. Config bẩn (min_trending_er = NaN, min_trending_adx = NaN) -> fallback an toàn về 0.35 / 25.0
        sensors.mdi = Arc::new(vec![10.0; 10]);
        config.macro_regime.min_trending_er = f64::NAN;
        config.macro_regime.min_trending_adx = f64::NAN;
        assert_eq!(
            RegimeGatekeeper::classify_regime(&tick, &sensors, &matrix, &config, None),
            MarketRegime::Trending
        );
    }

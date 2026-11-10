// strategies_backtests/helios/tests/gatekeeper/test_flash_crash_filter.rs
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
use helios::strategy::core_v3::matrix::MarketMatrixV3;
use helios::strategy::core_v3::config::HeliosConfigV3;
use helios::strategy::core_v3::gatekeeper::{RegimeGatekeeper, MarketRegime, GateVetoReason, GateEvaluation};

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

    
    // =========================================================================
    // ⚡ BỘ UNIT TESTS CẦU DAO KHẨN CẤP FLASH CRASH BREAKER (TODO-AUDIT-NEW-161)
    // =========================================================================

    #[test]
    fn test_gatekeeper_triggers_emergency_freeze_on_flash_crash_candle() {
        // ⚡ Nến rơi/giật 4.0 ATR và Z_vol = 4.5 >= 4.0 => Phải ngắt mạch khẩn cấp FlashCrashFreeze
        let config = HeliosConfigV3::default();
        let len = 30;
        let opens = vec![2000.0; len];
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];
        let closes = vec![2000.0; len];
        let vols = vec![1000.0; len];

        // Cây nến sốc tại i = 10: high - low = 40.0, với ATR = 10.0 => span_ratio = 4.0 ATR
        highs[10] = 2020.0;
        lows[10] = 1980.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vols),
            custom_columns: HashMap::new(),
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i: 10,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.micro_natr = Arc::new(vec![0.10; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]); // ATR = 10.0
        let mut vol_z = vec![0.0; len];
        vol_z[10] = 4.5; // Z_vol = 4.5 >= 4.0
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.25; len]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed, "Flash crash nến 4.0 ATR + Z_vol 4.5 phải bị VETO!");
        assert_eq!(eval.veto_reason, Some(GateVetoReason::FlashCrashFreeze));
        assert!(eval.is_shock_freeze_active);
        assert_eq!(eval.regime, MarketRegime::TurbulentChaos);
    }

    #[test]
    fn test_gatekeeper_triggers_on_liquidity_vacuum_without_volume() {
        // ⚡ Nến trượt rỗng thanh khoản: span = 4.8 ATR (vượt vacuum_atr_threshold = 4.5) dù Z_vol = 0.5 thấp
        let config = HeliosConfigV3::default();
        let len = 20;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];

        // Nến sốc cạn kiệt thanh khoản tại i = 5: span = 48.0 / 10.0 = 4.8 ATR
        highs[5] = 2024.0;
        lows[5] = 1976.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![100.0; len]),
            custom_columns: HashMap::new(),
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i: 5,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.micro_natr = Arc::new(vec![0.10; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.vol_z_score = Arc::new(vec![0.5; len]); // Volume Z thấp bình thường
        matrix.chaos_index = Arc::new(vec![0.20; len]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed, "Liquidity vacuum span 4.8 ATR phải bị VETO dù volume thấp!");
        assert_eq!(eval.veto_reason, Some(GateVetoReason::FlashCrashFreeze));
        assert!(eval.is_shock_freeze_active);
    }

    #[test]
    fn test_gatekeeper_cools_down_and_resumes_cleanly_after_shock() {
        // ⚡ Nến sốc xảy ra tại i = 5 (span = 4.0 ATR, Z_vol = 4.5).
        // Với freeze_bars = 20: Trong các nến i = 6..24, Cầu dao phải duy trì đóng băng (FlashCrashFreeze).
        // Tại nến i = 25 (khi nến sốc trôi khỏi cửa sổ 20 bars lookback): Cầu dao phải tự động mở lại (PASS).
        let config = HeliosConfigV3::default();
        assert_eq!(config.circuit_breaker.freeze_bars, 20);

        let len = 35;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];

        // Nến sốc duy nhất tại i = 5
        highs[5] = 2020.0;
        lows[5] = 1980.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.micro_natr = Arc::new(vec![0.10; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        sensors.adx = Arc::new(vec![30.0; len]);
        let mut vol_z = vec![0.0; len];
        vol_z[5] = 4.5;
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);

        // Kiểm tra tại nến i = 15 (10 bars sau cú sốc): vẫn đang trong thời gian đóng băng 20 nến
        let tick_frozen = TickContext {
            i: 15,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_frozen = RegimeGatekeeper::evaluate(&tick_frozen, &sensors, &matrix, &config);
        assert!(!eval_frozen.passed, "Bar 15 (10 bars sau shock) phải tiếp tục bị đóng băng!");
        assert_eq!(eval_frozen.veto_reason, Some(GateVetoReason::FlashCrashFreeze));

        // Kiểm tra tại nến i = 24 (19 bars sau cú sốc: 24 - 20 + 1 = 5, nến 5 vẫn còn trong cửa sổ)
        let tick_last_frozen = TickContext {
            i: 24,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_last = RegimeGatekeeper::evaluate(&tick_last_frozen, &sensors, &matrix, &config);
        assert!(!eval_last.passed, "Bar 24 vẫn còn chứa nến 5 trong cửa sổ 20 bars!");
        assert_eq!(eval_last.veto_reason, Some(GateVetoReason::FlashCrashFreeze));

        // Kiểm tra tại nến i = 25 (20 bars sau cú sốc: 25 - 20 + 1 = 6, nến sốc 5 đã trôi ra ngoài cửa sổ!)
        let tick_resumed = TickContext {
            i: 25,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_resumed = RegimeGatekeeper::evaluate(&tick_resumed, &sensors, &matrix, &config);
        assert!(eval_resumed.passed, "Bar 25 cú sốc đã trôi khỏi cửa sổ 20 bars, Cầu dao phải tự động mở lại bình thường!");
        assert_eq!(eval_resumed.veto_reason, None);
        assert!(!eval_resumed.is_shock_freeze_active);
    }

    #[test]
    fn test_gatekeeper_ignores_normal_breakout_candle() {
        // ⚡ Nến bứt phá lành mạnh 2.2 ATR và Z_vol = 3.0 (< ngưỡng shock 3.5 ATR và 4.0 Z_vol) => Không báo động giả!
        let config = HeliosConfigV3::default();
        let len = 20;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];

        // Nến breakout bình thường tại i = 5: span = 22.0 / 10.0 = 2.2 ATR
        highs[5] = 2011.0;
        lows[5] = 1989.0;
        let mut closes = vec![2000.0; len];
        closes[5] = 2010.0; // Nến bứt phá có thân dài dứt khoát 1 chiều (Close = 2010 so với Open = 2000)

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i: 5,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.micro_natr = Arc::new(vec![0.10; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        sensors.adx = Arc::new(vec![30.0; len]);
        let mut vol_z = vec![0.0; len];
        vol_z[5] = 3.0; // Z_vol = 3.0 (< 4.0)
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "Nến bứt phá lành mạnh 2.2 ATR không được kích hoạt Cầu dao Flash Crash!");
        assert_eq!(eval.veto_reason, None);
        assert!(!eval.is_shock_freeze_active);
    }

    #[test]
    fn test_session_open_volatility_buffer_cooldown() {
        // 🌪️ [TODO-AUDIT-NEW-164]: Kiểm chứng Cú sốc tiêu tán động năng (Dissipation Shock / Wick Sweep)
        // Nến tại i = 5 có biên độ 2.0 ATR, Vol_Z = 2.5, nhưng thân nến teo tóp (|Close - Open| / Span = 2.0 / 20.0 = 10%)
        let config = HeliosConfigV3::default();
        let len = 30;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];
        let mut closes = vec![2000.0; len];

        // Nến râu quét tại i = 5: Span = 20.0 / 10.0 = 2.0 ATR, Close = 2002.0, Open = 2000.0
        highs[5] = 2010.0;
        lows[5] = 1990.0;
        closes[5] = 2002.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.micro_natr = Arc::new(vec![0.10; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        sensors.adx = Arc::new(vec![30.0; len]);
        let mut vol_z = vec![0.0; len];
        vol_z[5] = 2.5; // Xung lực Volume bất thường
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);

        // 1. Tại nến i = 5 (ngay khi cú sốc xảy ra): Phải bị Veto DissipationShock!
        let tick_shock = TickContext {
            i: 5,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_shock = RegimeGatekeeper::evaluate(&tick_shock, &sensors, &matrix, &config);
        assert!(!eval_shock.passed, "Cú sốc tiêu tán động năng PHẢI bị Gatekeeper phủ quyết!");
        assert_eq!(eval_shock.veto_reason, Some(GateVetoReason::DissipationShock));
        assert!(eval_shock.is_shock_freeze_active);
        assert_eq!(eval_shock.regime, MarketRegime::TurbulentChaos);

        // 2. Tại nến i = 10 (trong cửa sổ đóng băng freeze_bars = 20 nến): Vẫn phải bị đóng băng bảo vệ vốn!
        let tick_frozen = TickContext {
            i: 10,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_frozen = RegimeGatekeeper::evaluate(&tick_frozen, &sensors, &matrix, &config);
        assert!(!eval_frozen.passed, "Vẫn trong thời gian cooldown 20 nến thì PHẢI tiếp tục đóng băng!");
        assert_eq!(eval_frozen.veto_reason, Some(GateVetoReason::DissipationShock));

        // 3. Tại nến i = 26 (sau khi hết 20 nến freeze_bars tính từ nến 5: 5 + 20 = 25): Tự động giải phóng!
        let tick_resumed = TickContext {
            i: 26,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_resumed = RegimeGatekeeper::evaluate(&tick_resumed, &sensors, &matrix, &config);
        assert!(eval_resumed.passed, "Sau khi hết thời gian cooldown freeze_bars, Gatekeeper PHẢI mở cửa trở lại!");
        assert_eq!(eval_resumed.veto_reason, None);
        assert!(!eval_resumed.is_shock_freeze_active);
    }

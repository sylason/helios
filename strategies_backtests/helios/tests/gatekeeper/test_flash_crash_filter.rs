// strategies_backtests/helios/tests/gatekeeper/test_flash_crash_filter.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::TickContext;
use ferro_trade::data::{DataView, RawDataCache, Timeframe};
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

    
    // =========================================================================
    // ⚡ BỘ UNIT TESTS CẦU DAO KHẨN CẤP FLASH CRASH BREAKER (TODO-AUDIT-NEW-161)
    // =========================================================================

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_gatekeeper_triggers_emergency_freeze_on_flash_crash_candle() {
        // ⚡ Nến rơi/giật 4.0 ATR và Z_vol = 4.5 >= 4.0 => Phải ngắt mạch khẩn cấp FlashCrashFreeze
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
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
            base_bar_ns: 60_000_000_000,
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
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_gatekeeper_triggers_on_liquidity_vacuum_without_volume() {
        // ⚡ Nến trượt rỗng thanh khoản: span = 4.8 ATR (vượt vacuum_atr_threshold = 4.5) dù Z_vol = 0.5 thấp
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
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
            base_bar_ns: 60_000_000_000,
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
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.vol_z_score = Arc::new(vec![0.5; len]); // Volume Z thấp bình thường
        matrix.chaos_index = Arc::new(vec![0.20; len]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(!eval.passed, "Liquidity vacuum span 4.8 ATR phải bị VETO dù volume thấp!");
        assert_eq!(eval.veto_reason, Some(GateVetoReason::FlashCrashFreeze));
        assert!(eval.is_shock_freeze_active);
    }

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_gatekeeper_cools_down_and_resumes_cleanly_after_shock() {
        // ⚡ Nến sốc xảy ra tại i = 5 (span = 4.0 ATR, Z_vol = 4.5).
        // Với freeze_bars = 20: Trong các nến i = 6..24, Cầu dao phải duy trì đóng băng (FlashCrashFreeze).
        // Tại nến i = 25 (khi nến sốc trôi khỏi cửa sổ 20 bars lookback): Cầu dao phải tự động mở lại (PASS).
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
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
            base_bar_ns: 60_000_000_000,
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        let mut vol_z = vec![0.0; len];
        vol_z[5] = 4.5;
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);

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
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_gatekeeper_ignores_normal_breakout_candle() {
        // ⚡ Nến bứt phá lành mạnh 2.2 ATR và Z_vol = 3.0 (< ngưỡng shock 3.5 ATR và 4.0 Z_vol) => Không báo động giả!
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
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
            base_bar_ns: 60_000_000_000,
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
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        let mut vol_z = vec![0.0; len];
        vol_z[5] = 3.0; // Z_vol = 3.0 (< 4.0)
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);

        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed, "Nến bứt phá lành mạnh 2.2 ATR không được kích hoạt Cầu dao Flash Crash!");
        assert_eq!(eval.veto_reason, None);
        assert!(!eval.is_shock_freeze_active);
    }

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_pinbar_wick_sweep_does_not_freeze_gatekeeper() {
        // ⚡ [TASK-FORENSIC-04]: Nến rút chân / hấp thụ thanh khoản (span = 2.0 ATR, Vol_Z = 2.5, body = 10%)
        // là mồi chuẩn của Reversal/Absorption — KHÔNG được kích hoạt đóng băng toàn cục freeze_bars!
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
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
            base_bar_ns: 60_000_000_000,
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        let mut vol_z = vec![0.0; len];
        vol_z[5] = 2.5;
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);

        // 1. Tại nến i = 5 (ngay khi nến rút chân xảy ra): Gatekeeper PHẢI mở cửa cho Scanner đánh giá!
        let tick_pinbar = TickContext {
            i: 5,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_pinbar = RegimeGatekeeper::evaluate(&tick_pinbar, &sensors, &matrix, &config);
        assert!(eval_pinbar.passed, "Nến rút chân 2.0 ATR KHÔNG được bị shock freeze phủ quyết!");
        assert_eq!(eval_pinbar.veto_reason, None);
        assert!(!eval_pinbar.is_shock_freeze_active);

        // 2. Tại nến i = 10: Không được tồn dư trạng thái đóng băng từ nến rút chân i = 5!
        let tick_later = TickContext {
            i: 10,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_later = RegimeGatekeeper::evaluate(&tick_later, &sensors, &matrix, &config);
        assert!(eval_later.passed, "Sau nến rút chân 2.0 ATR, Gatekeeper vẫn phải thông suốt!");
        assert_eq!(eval_later.veto_reason, None);
        assert!(!eval_later.is_shock_freeze_active);
    }

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_shock_freeze_normalizes_5m_atr_dimension() {
        // ⚡ [TASK-FORENSIC-04]: Đồng bộ thứ nguyên span_1m / atr_1m_equiv khi atr.timeframe = T5m
        // atr_sl = 10.0 * sqrt(5) => atr_1m_equiv = 10.0
        let config = HeliosConfigV3::default();
        assert_eq!(config.indicators.atr_sl.timeframe, Timeframe::T5m);
        let len = 20;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];

        // i = 5: Nến breakout lành mạnh (span_1m = 22.0 => 2.2 ATR_1m < 3.5 ATR) dù vol_z = 3.0
        highs[5] = 2011.0;
        lows[5] = 1989.0;

        // i = 10: Nến sốc thật sự (span_1m = 41.0 => 4.1 ATR_1m >= default 4.0 ATR)
        highs[10] = 2020.5;
        lows[10] = 1979.5;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };

        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.atr_sl = Arc::new(vec![10.0 * 5.0_f64.sqrt(); len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        let mut vol_z = vec![0.0; len];
        vol_z[5] = 3.0;
        vol_z[10] = 4.5;
        sensors.vol_z_score = Arc::new(vol_z);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);

        let tick_normal = TickContext {
            i: 5,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_normal = RegimeGatekeeper::evaluate(&tick_normal, &sensors, &matrix, &config);
        assert!(eval_normal.passed, "Nến breakout 2.2 ATR_1m trên khung ATR 5m phải đi qua!");
        assert_eq!(eval_normal.veto_reason, None);

        let tick_shock = TickContext {
            i: 10,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_shock = RegimeGatekeeper::evaluate(&tick_shock, &sensors, &matrix, &config);
        assert!(!eval_shock.passed, "Nến sốc 4.1 ATR_1m trên khung ATR 5m phải kích hoạt FlashCrashFreeze!");
        assert_eq!(eval_shock.veto_reason, Some(GateVetoReason::FlashCrashFreeze));
        assert!(eval_shock.is_shock_freeze_active);
        assert!(!eval_shock.is_hysteresis_active, "FlashCrashFreeze không được bật nhầm cờ Chaos Hysteresis!");
    }

    // =========================================================================
    // 🛡️ BỘ UNIT TESTS TIỂU CHẶNG 4B-2: CÁCH 4C++ (PURE KINETIC PRICE BREAKER)
    // =========================================================================

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_shock_4c_no_atr_self_poisoning_on_1m_period_5() {
        // 🛡️ Lỗ hổng tự đầu độc mẫu số ATR: khi atr.timeframe = T1m và period = 5,
        // nến j sập 50.0 (5.0x ATR trước đó = 10.0) khiến atr_sl[j] phình lên 18.0 -> 50/18 = 2.77 < 4.0 (code cũ MÙ!).
        // Cách 4C++ dùng atr_sl[j - 1] = 10.0 sạch -> 50/10 = 5.0 >= 4.0 => PHẢI KÍCH HOẠT!
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
        let len = 15;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];
        highs[10] = 2025.0;
        lows[10] = 1975.0; // TR_1 = 50.0

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![0.0; len]), // Forex 0-vol vẫn chạy chuẩn 100%!
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        let mut atr_sl = vec![10.0; len];
        atr_sl[10] = 18.0; // Tự đầu độc tại bar 10!
        sensors.atr_sl = Arc::new(atr_sl);
        matrix.chaos_index = Arc::new(vec![0.20; len]);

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
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval.veto_reason, Some(GateVetoReason::FlashCrashFreeze));
        assert!(eval.is_shock_freeze_active);
        assert!(!eval.is_hysteresis_active);

        // Kiểm tra thêm bar đầu tiên sau warmup (atr_sl[j - 1] = NaN, atr_sl[j] = 10.0) -> fallback sạch sang atr_sl[j]!
        let mut atr_warmup = vec![f64::NAN; len];
        atr_warmup[10] = 10.0;
        sensors.atr_sl = Arc::new(atr_warmup);
        let eval_warmup = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_warmup.veto_reason, Some(GateVetoReason::FlashCrashFreeze));
    }

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_shock_4c_two_bar_cascade_and_no_window_boundary_leak() {
        // 1. Cú sập vắt ngang 2 phút (bar 9 & bar 10): mỗi bar rơi 3.0 ATR (< 4.0 đơn lẻ),
        // tổng TR_2 = 60.0 / (sqrt(2) * 10.0) = 4.24 >= 4.0, dù atr_sl[9] đã phình lên 14.0 nhưng atr_sl[8] = 10.0 sạch!
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
        let len = 35;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];
        let mut closes = vec![2000.0; len];

        highs[9] = 2000.0;
        lows[9] = 1970.0;
        closes[9] = 1970.0; // -30.0 (3.0 ATR)
        highs[10] = 1970.0;
        lows[10] = 1940.0;
        closes[10] = 1940.0; // -30.0 (3.0 ATR), tổng cụm [9, 10] = 60.0

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        let mut atr_sl = vec![10.0; len];
        atr_sl[9] = 14.0;  // atr[j - 1] bị nhiễm bar 9
        atr_sl[10] = 17.2; // atr[j] bị nhiễm cả bar 9 & 10
        sensors.atr_sl = Arc::new(atr_sl);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);

        let tick_cascade = TickContext {
            i: 10,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_cascade = RegimeGatekeeper::evaluate(&tick_cascade, &sensors, &matrix, &config);
        assert_eq!(
            eval_cascade.veto_reason,
            Some(GateVetoReason::FlashCrashFreeze),
            "Cú sập vắt ngang 2 phút (3.0 + 3.0 ATR) phải bị TR_2 dùng atr[j-2] bắt dính!"
        );

        // 2. Kể cả khi freeze_bars = 1, cú sập 2 nến vừa hoàn tất ngay tại bar i vẫn phải bị bắt!
        config.circuit_breaker.freeze_bars = 1;
        let eval_fb1 = RegimeGatekeeper::evaluate(&tick_cascade, &sensors, &matrix, &config);
        assert_eq!(eval_fb1.veto_reason, Some(GateVetoReason::FlashCrashFreeze));

        // 3. Chốt biên cửa sổ: nến sốc đơn cực lớn (6.0 ATR) tại bar 5, freeze_bars = 20 -> bar 25 PHẢI mở khóa
        // (TR_2 tại j = 6 KHÔNG được lôi bar 5 đã hết hạn đội mồ sống dậy thành 21 bars!)
        let mut highs2 = vec![2005.0; len];
        let mut lows2 = vec![1995.0; len];
        highs2[5] = 2030.0;
        lows2[5] = 1970.0; // 60.0 = 6.0 ATR (6.0 / sqrt(2) = 4.24 >= 4.0 nếu lỡ gộp ở j = 6!)
        let raw_cache2 = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs2),
            low: Arc::new(lows2),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view2 = DataView::new(raw_cache2);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        config.circuit_breaker.freeze_bars = 20;

        let tick_bar25 = TickContext {
            i: 25,
            equity: 1000.0,
            data_view: &data_view2,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_bar25 = RegimeGatekeeper::evaluate(&tick_bar25, &sensors, &matrix, &config);
        assert!(
            eval_bar25.passed,
            "Bar 25 (đúng 20 bars sau nến sốc đơn bar 5) phải mở khóa, không bị TR_2[6] lôi bar 5 sống dậy!"
        );
    }

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_shock_4c_gap_shock_and_sub_cent_token_precision() {
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
        let len = 15;
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        // 1. Cú sốc nhảy Gap (Chứng khoán / Forex): Close[9] = 100.0 -> Bar 10: High = 95.5, Low = 94.5
        // H - L = 1.0 (bé), nhưng TR_1 = |94.5 - 100.0| = 5.5 >= 4.0 ATR => PHẢI ĐÓNG BĂNG!
        let mut highs = vec![100.5; len];
        let mut lows = vec![99.5; len];
        let mut closes = vec![100.0; len];
        highs[10] = 95.5;
        lows[10] = 94.5;
        closes[10] = 95.0;
        let raw_gap = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![100.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![0.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let view_gap = DataView::new(raw_gap);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.atr_sl = Arc::new(vec![1.0; len]);
        matrix.chaos_index = Arc::new(vec![0.20; len]);

        let tick_gap = TickContext {
            i: 10,
            equity: 1000.0,
            data_view: &view_gap,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_gap = RegimeGatekeeper::evaluate(&tick_gap, &sensors, &matrix, &config);
        assert_eq!(eval_gap.veto_reason, Some(GateVetoReason::FlashCrashFreeze));

        // 2. Token giá siêu nhỏ ($1e-6, atr_1m = 5e-10 <= 1e-9 cũ) -> span = 2.5e-9 (5.0 ATR) vẫn PHẢI ĐÓNG BĂNG!
        let mut hi_sub = vec![1.0002e-6; len];
        let mut lo_sub = vec![0.9998e-6; len];
        hi_sub[10] = 1.00125e-6;
        lo_sub[10] = 0.99875e-6; // span = 2.5e-9 = 5.0 * 5e-10
        let raw_sub = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1.0e-6; len]),
            high: Arc::new(hi_sub),
            low: Arc::new(lo_sub),
            close: Arc::new(vec![1.0e-6; len]),
            volume: Arc::new(vec![1e9; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let view_sub = DataView::new(raw_sub);
        sensors.atr_sl = Arc::new(vec![5.0e-10; len]);
        let tick_sub = TickContext {
            i: 10,
            equity: 1000.0,
            data_view: &view_sub,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval_sub = RegimeGatekeeper::evaluate(&tick_sub, &sensors, &matrix, &config);
        assert_eq!(
            eval_sub.veto_reason,
            Some(GateVetoReason::FlashCrashFreeze),
            "Token giá siêu nhỏ $1e-6 (atr = 5e-10) không được bị bỏ sót bởi hằng số 1e-9 cũ!"
        );
    }

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_shock_4c_non_1m_base_bar_median_and_corrupted_timestamp_immunity() {
        // Dữ liệu gốc khung 5m (300s) có 1 dòng nhiễu 10s và 1 khoảng nghỉ cuối tuần 48h trong 32 bar đầu.
        // Với atr.timeframe = T5m: median phải trả đúng 300.0s -> atr_tf_scale = 1.0 -> nến breakout 2.2 ATR_5m PHẢI PASS!
        let config = HeliosConfigV3::default();
        assert_eq!(config.indicators.atr_sl.timeframe, Timeframe::T5m);
        let len = 40;
        let ns_sec: i64 = 1_000_000_000;
        let mut dts = Vec::with_capacity(len);
        let mut t: i64 = 1_700_000_000 * ns_sec;
        dts.push(t);
        for k in 1..len {
            t += match k {
                2 => 10 * ns_sec,            // 1 lỗi timestamp nhỏ (10s)
                5 => 48 * 3600 * ns_sec,     // 1 khoảng nghỉ cuối tuần (48h)
                _ => 300 * ns_sec,           // chuẩn 5m (300s)
            };
            dts.push(t);
        }
        assert!((helios::sensors::infer_base_bar_secs(&dts) - 300.0).abs() < 1e-9);

        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];
        // Nến breakout bình thường 2.2 ATR trên khung gốc 5m (22.0 / 10.0 = 2.2 < 4.0)
        // Code cũ chia atr_5m cho sqrt(5) => 2.2 * 2.236 = 4.92 >= 4.0 => ĐÓNG BĂNG OAN!
        highs[20] = 2011.0;
        lows[20] = 1989.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(dts),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]); // ATR_5m = 10.0
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);

        let tick = TickContext {
            i: 20,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(
            eval.passed,
            "Dữ liệu gốc 5m với ATR 5m phải có scale = 1.0, nến 2.2 ATR không được bị đóng băng oan!"
        );
    }

    #[test]
    #[ignore = "PA T1 Soft-Lock: waiting for Live Microstructure shield [FUTURE-LIVE-01]"]
    fn test_shock_4c_priority_over_flatline_ohlc_anomaly_sanitize_and_legacy_json() {
        let mut config = HeliosConfigV3::default();
        config.indicators.atr_sl.timeframe = Timeframe::T1m;
        let len = 15;
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        // 1. Ưu tiên Shock trước Flatline: market_natr_pct vĩ mô đang phẳng lặng (0.05% < 0.22%)
        // nhưng bar 10 nổ Flash Crash 5.0 ATR -> PHẢI trả FlashCrashFreeze (TurbulentChaos), không báo nhầm MacroFlatline!
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];
        highs[10] = 2025.0;
        lows[10] = 1975.0;
        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.05; len]); // Phẳng lặng vĩ mô
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        matrix.chaos_index = Arc::new(vec![0.20; len]);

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
        let eval_prio = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert_eq!(eval_prio.veto_reason, Some(GateVetoReason::FlashCrashFreeze));
        assert_eq!(eval_prio.regime, MarketRegime::TurbulentChaos);
        assert!(eval_prio.is_shock_freeze_active);
        assert!(!eval_prio.is_hysteresis_active);

        // 2. Config bẩn (NaN hoặc 0.0) -> fallback an toàn về 4.0 (vẫn bắt sốc 5.0 ATR và không đóng băng vĩnh viễn bar 5 bình thường)
        config.circuit_breaker.shock_atr_threshold = f64::NAN;
        assert_eq!(
            RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config).veto_reason,
            Some(GateVetoReason::FlashCrashFreeze)
        );
        config.circuit_breaker.shock_atr_threshold = 0.0;
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
        matrix.squeeze_intensity = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.30; len]);
        let tick_calm = TickContext {
            i: 5,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        assert!(
            RegimeGatekeeper::evaluate(&tick_calm, &sensors, &matrix, &config).passed,
            "shock_atr_threshold = 0.0 phải fallback về 4.0, không được đóng băng vĩnh viễn!"
        );

        // 3. Tầng 1 DataAnomaly cho OHLC bar i bẩn (high < low hoặc low <= 0 hoặc high = NaN)
        let mut env_bad = MockTickEnv::with_prices(10, 2000.0, 1990.0, 2010.0, 2000.0); // high < low
        let tick_bad = env_bad.tick(5);
        let eval_bad = RegimeGatekeeper::evaluate(&tick_bad, &sensors, &matrix, &config);
        assert_eq!(eval_bad.veto_reason, Some(GateVetoReason::DataAnomaly));
        assert_eq!(eval_bad.regime, MarketRegime::DataAnomaly);

        // 4. Tương thích ngược JSON cũ (4 trường cũ -> map vacuum_atr_threshold sang shock_atr_threshold)
        let legacy_cb = serde_json::json!({
            "atr_shock_threshold": 3.5,
            "vol_z_shock_threshold": 4.0,
            "vacuum_atr_threshold": 5.5,
            "freeze_bars": 16
        });
        let parsed: helios::config::FlashCrashBreakerConfig =
            serde_json::from_value(legacy_cb).expect("Legacy FlashCrashBreakerConfig JSON phải deserialize sạch!");
        assert!((parsed.shock_atr_threshold - 5.5).abs() < 1e-12);
        assert_eq!(parsed.freeze_bars, 16);
    }

    #[test]
    fn test_gatekeeper_1c_final_keeps_flash_crash_breaker_disabled() {
        // 1C-Final: FlashCrashBreaker được giữ tắt trên OHLCV thuần (PA T1 Soft-Lock).
        // Một nến giật 5.0 ATR với cảm biến vĩ mô hợp lệ KHÔNG bị FlashCrashFreeze chặn oan.
        let config = HeliosConfigV3::default();
        let len = 20;
        let mut highs = vec![2005.0; len];
        let mut lows = vec![1995.0; len];
        highs[10] = 2025.0;
        lows[10] = 1975.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![2000.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(vec![2000.0; len]),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        sensors.natr = Arc::new(vec![0.50; len]);
        sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
        sensors.trend_atr = Arc::new(vec![10.0; len]);
        matrix.chaos_index = Arc::new(vec![0.20; len]);
        matrix.directional_force = Arc::new(vec![0.25; len]);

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
        let eval = RegimeGatekeeper::evaluate(&tick, &sensors, &matrix, &config);
        assert!(eval.passed);
        assert_eq!(eval.veto_reason, None);
        assert!(!eval.is_shock_freeze_active);
        assert_eq!(eval.regime, MarketRegime::Trending);
    }

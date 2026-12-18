// strategies_backtests/helios/tests/arbiter/test_ev_hurdle.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::TickContext;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;

use helios::strategy::sensors::HeliosSensors;
use helios::matrix::MarketMatrixV3;
use helios::config::HeliosConfigV3;
use helios::arbiter::{
    HeliosArbiter, Proposal, SignalType, ScannerId, AuctionStatus, TacticalScanner,
};

#[derive(Clone)]
pub struct MockScanner {
    pub id: ScannerId,
    pub proposal: Option<Proposal>,
}

impl TacticalScanner for MockScanner {
    fn id(&self) -> ScannerId { self.id }
    fn scan(&self, _tick: &TickContext, _sensors: &HeliosSensors, _matrix: &MarketMatrixV3, _config: &HeliosConfigV3) -> Option<Proposal> {
        self.proposal.clone()
    }
    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(self.clone())
    }
}




    #[test]
    fn test_ev_hurdle_explicit_tp_rejection() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        // 💰 [TODO-AUDIT-NEW-30]: Track 1 (Explicit TP) phải từ chối lệnh khi biên độ TP < 2.5x ma sát sàn
        // Phí mặc định: taker = 0.04%, slippage = 0.02% => roundtrip friction = 0.10%
        // min_ev_hurdle_ratio = 2.50 => required_hurdle = 0.25% (5.0 giá trên nền Entry 2000.0)
        let len = 50;
        let i = len - 1;
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2001.0; len]),
            low: std::sync::Arc::new(vec![1999.0; len]),
            close: std::sync::Arc::new(vec![2000.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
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
        config.arbiter.min_ev_hurdle_ratio = 2.50;
        config.risk_management.risk_base.leverage = 20.0;

        // Cấu hình thị trường Trending (hợp lệ cho ClimaxReversal trong Gatekeeper 1C-Final)
        let mut sensors = HeliosSensors::default();
        sensors.natr = std::sync::Arc::new(vec![0.30; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
        sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
        let mut matrix = MarketMatrixV3::default();
        matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.30; len]);

        // Đề xuất Reversal Long có TP = 2002.0 (biên độ 2.0 / 2000.0 = 0.10% < 0.25% required hurdle)
        let thin_tp_prop = Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.92,
            scanner_id: ScannerId::ClimaxReversal,
            sl_anchor: Some(1995.0),
            atr_ref: None,
            suggested_tp: Some(2002.0),
            min_rr_ratio: Some(0.50),
        };

        let mut arbiter = HeliosArbiter::new();
        arbiter.add_scanner(Box::new(MockScanner {
            id: ScannerId::ClimaxReversal,
            proposal: Some(thin_tp_prop),
        }));

        let decision = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
        assert!(!decision.is_approved, "Proposal có TP mỏng (0.10% < 0.25%) PHẢI bị FrictionalHurdleVeto từ chối!");
        assert_eq!(decision.auction_ledger.len(), 1);
        assert_eq!(decision.auction_ledger[0].status, AuctionStatus::FrictionalHurdleVeto);
        assert!(
            decision.auction_ledger[0].reason.contains("Explicit TP move 0.100% < required hurdle 0.250%"),
            "Reason thực tế: {}",
            decision.auction_ledger[0].reason
        );
    }

    #[test]
    fn test_ev_hurdle_explicit_tp_direction_contradiction() {
        let config = HeliosConfigV3::default();
        let current_price = 2000.0;

        // 1. Long nhưng TP <= Price (1995.0 <= 2000.0)
        let bad_long = Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.85,
            scanner_id: ScannerId::ClimaxReversal,
            sl_anchor: Some(1985.0),
            atr_ref: None,
            suggested_tp: Some(1995.0),
            min_rr_ratio: None,
        };
        let res_long = HeliosArbiter::validate_ev_hurdle(&bad_long, current_price, &config);
        assert!(res_long.is_err());
        let (st_l, msg_l) = res_long.unwrap_err();
        assert_eq!(st_l, AuctionStatus::FrictionalHurdleVeto);
        assert!(msg_l.contains("Directional contradiction: Long TP"));

        // 2. Short nhưng TP >= Price (2005.0 >= 2000.0)
        let bad_short = Proposal {
            signal_type: SignalType::Short,
            raw_score: 0.85,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(2015.0),
            atr_ref: None,
            suggested_tp: Some(2005.0),
            min_rr_ratio: None,
        };
        let res_short = HeliosArbiter::validate_ev_hurdle(&bad_short, current_price, &config);
        assert!(res_short.is_err());
        let (st_s, msg_s) = res_short.unwrap_err();
        assert_eq!(st_s, AuctionStatus::FrictionalHurdleVeto);
        assert!(msg_s.contains("Directional contradiction: Short TP"));
    }

    #[test]
    fn test_ev_hurdle_dynamic_trend_passes_with_tight_micro_atr() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        // 🛡️ [TASK-FORENSIC-03]: Track 2 (Dynamic Trend, suggested_tp = None)
        // Khi Gatekeeper đã cho qua (natr = 0.30%, micro_natr = 0.10%), dù ATR_sl của 1 nến vi mô
        // chỉ bằng 2.0 / 2000.0 = 0.10% (< 0.25% roundtrip hurdle), Arbiter KHÔNG được VETO oan uổng!
        let len = 50;
        let i = len - 1;
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2000.0; len]),
            high: std::sync::Arc::new(vec![2001.0; len]),
            low: std::sync::Arc::new(vec![1999.0; len]),
            close: std::sync::Arc::new(vec![2000.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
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
        config.arbiter.min_ev_hurdle_ratio = 2.50;
        config.risk_management.risk_base.leverage = 20.0;

        let mut sensors = HeliosSensors::default();
        sensors.natr = std::sync::Arc::new(vec![0.30; len]);
        // ATR 1 nến vi mô chỉ 2.0 USD trên nền giá 2000.0 (0.10% < 0.25% hurdle của cả thương vụ)
        sensors.atr_sl = std::sync::Arc::new(vec![2.0; len]);
        sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
        sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
        crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
        let mut matrix = MarketMatrixV3::default();
        matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.30; len]);

        let trend_prop = Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.90,
            scanner_id: ScannerId::TrendPullback,
            sl_anchor: Some(1995.0),
            atr_ref: None,
            suggested_tp: None,
            min_rr_ratio: None,
        };

        let mut arbiter = HeliosArbiter::new();
        arbiter.add_scanner(Box::new(MockScanner {
            id: ScannerId::TrendPullback,
            proposal: Some(trend_prop),
        }));

        let decision = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
        assert!(decision.is_approved, "Dynamic Trend (suggested_tp = None) đã qua Gatekeeper KHÔNG được bị micro-ATR VETO oan!");
        assert_eq!(decision.auction_ledger.len(), 1);
        assert_eq!(decision.auction_ledger[0].status, AuctionStatus::Won);

        // M4: Arbiter bỏ qua hoàn toàn ev_hurdle khi suggested_tp = None (kể cả khi min_ev_hurdle_ratio rất cao)
        config.arbiter.min_ev_hurdle_ratio = 500.0;
        let decision_no_tp = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
        assert!(decision_no_tp.is_approved, "M4: suggested_tp = None phải bỏ qua ev_hurdle trực tiếp ở Arbiter!");
    }

    #[test]
    fn test_ev_hurdle_pass_and_forex_multi_asset_compatibility() {
        let mut config = HeliosConfigV3::default();
        // 1. Kịch bản Crypto chuẩn (fee 0.04%, slip 0.02% => hurdle 0.25%)
        // Proposal Explicit TP = 2006.0 (+0.30% >= 0.25%) -> PASS
        let crypto_prop = Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.88,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(1990.0),
            atr_ref: None,
            suggested_tp: Some(2006.0),
            min_rr_ratio: None,
        };
        assert!(HeliosArbiter::validate_ev_hurdle(&crypto_prop, 2000.0, &config).is_ok());

        // 2. Kịch bản Forex biến động thấp & phí thấp (TODO-AUDIT-NEW-61 / TASK-FORENSIC-03):
        // EUR/USD @ 1.1000, taker_fee = 0.005% (0.00005), slippage = 0.005% (0.00005)
        // Roundtrip friction = 0.015% => Required hurdle (2.5x) = 0.0375%
        config.risk_management.risk_base.taker_fee_rate = 0.00005;
        config.risk_management.risk_base.slippage_allowance_pct = 0.00005;

        // 2a. Dynamic Trend (suggested_tp = None) luôn PASS qua EV Hurdle
        let forex_trend_prop = Proposal {
            signal_type: SignalType::Short,
            raw_score: 0.82,
            scanner_id: ScannerId::TrendPullback,
            sl_anchor: Some(1.1020),
            atr_ref: None,
            suggested_tp: None,
            min_rr_ratio: None,
        };
        assert!(
            HeliosArbiter::validate_ev_hurdle(&forex_trend_prop, 1.1000, &config).is_ok(),
            "Forex Dynamic Trend (suggested_tp = None) phải PASS!"
        );

        // 2b. Track 1 Explicit TP trên Forex: 6 pips (0.0545% >= 0.0375%) -> PASS; 2 pips (0.0182% < 0.0375%) -> VETO
        let forex_range_pass = Proposal {
            signal_type: SignalType::Short,
            raw_score: 0.85,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(1.1020),
            atr_ref: None,
            suggested_tp: Some(1.0994),
            min_rr_ratio: None,
        };
        assert!(
            HeliosArbiter::validate_ev_hurdle(&forex_range_pass, 1.1000, &config).is_ok(),
            "Forex Explicit TP 6 pips (0.0545% >= 0.0375% hurdle) phải PASS!"
        );

        let forex_range_veto = Proposal {
            signal_type: SignalType::Short,
            raw_score: 0.85,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(1.1020),
            atr_ref: None,
            suggested_tp: Some(1.0998),
            min_rr_ratio: None,
        };
        assert!(
            HeliosArbiter::validate_ev_hurdle(&forex_range_veto, 1.1000, &config).is_err(),
            "Forex Explicit TP 2 pips (0.0182% < 0.0375% hurdle) phải bị VETO!"
        );
    }

    #[test]
    fn test_ev_hurdle_4c1_sub_cent_token_and_non_finite_ratio_sanitize() {
        let mut config = HeliosConfigV3::default();
        // Token giá siêu nhỏ $1e-10 (<= 1e-9 cũ bị bắn hạ oan!):
        // Entry = 1e-10, TP = 1.005e-10 (+0.50% >= 0.25% hurdle) -> PHẢI PASS!
        let sub_pass = Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.85,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(0.995e-10),
            atr_ref: None,
            suggested_tp: Some(1.005e-10),
            min_rr_ratio: None,
        };
        assert!(
            HeliosArbiter::validate_ev_hurdle(&sub_pass, 1.0e-10, &config).is_ok(),
            "Token $1e-10 có TP +0.50% >= 0.25% phải PASS EV Hurdle!"
        );

        let sub_thin = Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.85,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(0.995e-10),
            atr_ref: None,
            suggested_tp: Some(1.001e-10), // +0.10% < 0.25%
            min_rr_ratio: None,
        };
        assert!(
            HeliosArbiter::validate_ev_hurdle(&sub_thin, 1.0e-10, &config).is_err(),
            "Token $1e-10 có TP mỏng +0.10% < 0.25% vẫn phải bị VETO!"
        );

        // Sanitize min_ev_hurdle_ratio = +Inf hoặc NaN -> fallback 2.50 (không khóa chết Explicit TP!)
        config.arbiter.min_ev_hurdle_ratio = f64::INFINITY;
        assert!(
            HeliosArbiter::validate_ev_hurdle(&sub_pass, 1.0e-10, &config).is_ok(),
            "min_ev_hurdle_ratio = +Inf phải fallback về 2.50!"
        );
        config.arbiter.min_ev_hurdle_ratio = f64::NAN;
        assert!(HeliosArbiter::validate_ev_hurdle(&sub_thin, 1.0e-10, &config).is_err());
    }


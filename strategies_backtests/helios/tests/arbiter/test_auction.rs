// strategies_backtests/helios/tests/arbiter/test_auction.rs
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
use helios::gatekeeper::{GateEvaluation, MarketRegime};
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
fn test_arbiter_structural_sl_approved_when_exceeds_roe_cap() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use smallvec::SmallVec;
    use std::collections::HashMap;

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
    config.macro_regime.chaos_veto_threshold = 0.65;
    config.macro_regime.min_natr_friction_mult = 2.0;
    config.risk_management.risk_base.leverage = 20.0;

    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.30; len]); // 0.30% NATR > 2.0 * 0.10% = 0.20%
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
    matrix.directional_force = std::sync::Arc::new(vec![0.30; len]); // |dir_force| 0.30 >= 0.20 & ER 0.45 >= 0.35 -> Trending regime

    // Mock proposal với sl_anchor = 1970.0 (sl_buffer_atr = 0.0) => resolved SL = 1970.0
    // (cách 30 giá = 1.5% giá ở 20x = 30% ROE > 15% ROE, nhưng vẫn <= SL_Ceiling 45.0 = 2.25% và < safe_liq 3.315%)
    let deep_sl_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.90, // Tự tin rất cao nhưng SL sâu
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(1970.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(deep_sl_prop),
    }));

    let decision = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
    // 🛡️ M2 InitialSlResolver: Proposal có SL cấu trúc 1.5% giá (30% ROE) nhưng <= SL_Ceiling & < safe_liq
    // PHẢI được APPROVE và giữ nguyên resolved SL 1970.0 để RiskManager::prepare_entry_order tự định cỡ Equity Risk-Parity!
    assert!(decision.is_approved, "Proposal có SL cấu trúc 1.5% giá (< SL_Ceiling & safe_liq) PHẢI được APPROVE!");
    assert_eq!(decision.winning_scanner, Some(ScannerId::TrendPullback));
    assert_eq!(decision.final_sl, Some(1970.0), "Arbiter phải xuất resolved_sl 1970.0!");
    assert_eq!(decision.auction_ledger.len(), 1);
    assert_eq!(decision.auction_ledger[0].status, AuctionStatus::Won);
}

#[test]
fn test_arbiter_liquidation_risk_vetoed_when_exceeds_safe_liq_dist() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use smallvec::SmallVec;
    use std::collections::HashMap;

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
    config.risk_management.risk_base.leverage = 20.0;

    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.30; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
    matrix.directional_force = std::sync::Arc::new(vec![0.30; len]);

    // Mock proposal với sl_anchor = 1850.0 (cách 150 giá > 7.5% giá ở 20x, vượt xa khoảng cách thanh lý an toàn ~3.315%)
    let kamikaze_sl_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.95,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(1850.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(kamikaze_sl_prop),
    }));

    let decision = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
    assert!(!decision.is_approved, "Proposal có SL vi phạm khoảng cách thanh lý an toàn PHẢI bị VETO!");
    assert_eq!(decision.auction_ledger.len(), 1);
    assert_eq!(decision.auction_ledger[0].status, AuctionStatus::LiquidationRiskVeto);
}

#[test]
fn test_arbiter_structural_sl_approved_when_within_roe_cap() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use smallvec::SmallVec;
    use std::collections::HashMap;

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
    config.macro_regime.chaos_veto_threshold = 0.65;
    config.macro_regime.min_natr_friction_mult = 2.0;
    config.risk_management.risk_base.leverage = 20.0;
    config.risk_management.stop_management.sl_atr_floor_mult = 1.0;

    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.30; len]); // 0.30% NATR > 2.0 * 0.10% = 0.20%
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
    matrix.directional_force = std::sync::Arc::new(vec![0.30; len]);

    // Mock proposal với sl_anchor = 1990.0 (sl_buffer_atr = 0.0) => resolved SL = 1990.0 (cách 10 giá = 0.5% giá = SL_Floor 1.0*ATR)
    let safe_sl_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.85,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(1990.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(safe_sl_prop),
    }));

    let decision = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
    assert!(decision.is_approved, "Proposal có SL cấu trúc 10% ROE (<= 15% ROE) PHẢI được APPROVE!");
    assert_eq!(decision.winning_scanner, Some(ScannerId::TrendPullback));
    assert_eq!(decision.final_sl, Some(1990.0));
}

#[test]
fn test_selective_routing_matrix_contract() {
    // 1. Trending: Cho phép TrendPullback, MomentumIgnition, ClimaxReversal ([H-V3-09]). Cấm RangeOscillator, AbsorptionScout.
    assert!(HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::TrendPullback, MarketRegime::Trending).0);
    assert!(HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::MomentumIgnition, MarketRegime::Trending).0);
    assert!(HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::ClimaxReversal, MarketRegime::Trending).0);
    assert!(!HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::AbsorptionScout, MarketRegime::Trending).0);
    assert!(!HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::RangeOscillator, MarketRegime::Trending).0);

    // 2. RangeBound: Cho phép RangeOscillator, AbsorptionScout, ClimaxReversal, VÀ MomentumIgnition (Breakout vs Fakeout). Cấm TrendPullback.
    assert!(HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::RangeOscillator, MarketRegime::RangeBound).0);
    assert!(HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::AbsorptionScout, MarketRegime::RangeBound).0);
    assert!(HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::ClimaxReversal, MarketRegime::RangeBound).0);
    assert!(HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::MomentumIgnition, MarketRegime::RangeBound).0);
    assert!(!HeliosArbiter::is_scanner_eligible_for_regime(ScannerId::TrendPullback, MarketRegime::RangeBound).0);

    // 3. Các chế độ rủi ro an toàn & Neutral: Cấm tuyệt đối toàn bộ 5 scanners
    for id in &[
        ScannerId::TrendPullback,
        ScannerId::MomentumIgnition,
        ScannerId::RangeOscillator,
        ScannerId::ClimaxReversal,
        ScannerId::AbsorptionScout,
    ] {
        assert!(!HeliosArbiter::is_scanner_eligible_for_regime(*id, MarketRegime::Neutral).0);
        assert!(!HeliosArbiter::is_scanner_eligible_for_regime(*id, MarketRegime::VolatilityFlatline).0);
        assert!(!HeliosArbiter::is_scanner_eligible_for_regime(*id, MarketRegime::TurbulentChaos).0);
        assert!(!HeliosArbiter::is_scanner_eligible_for_regime(*id, MarketRegime::DataAnomaly).0);
    }
    assert!(!helios::arbiter::ActiveRegimes::all().allows(MarketRegime::Neutral));
}

#[test]
fn test_ineligible_scanner_is_pre_filtered_before_scan_invocation() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone)]
    struct CountingScanner {
        id: ScannerId,
        calls: Arc<AtomicUsize>,
    }

    impl TacticalScanner for CountingScanner {
        fn id(&self) -> ScannerId {
            self.id
        }
        fn scan(&self, _tick: &TickContext, _sensors: &HeliosSensors, _matrix: &MarketMatrixV3, _config: &HeliosConfigV3) -> Option<Proposal> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Some(Proposal {
                signal_type: SignalType::Long,
                raw_score: 0.90,
                scanner_id: self.id,
                sl_anchor: Some(1995.0),
                atr_ref: None,
        suggested_tp: None,
                min_rr_ratio: None,
            })
        }
        fn clone_box(&self) -> Box<dyn TacticalScanner> {
            Box::new(self.clone())
        }
    }

    let len = 20;
    let i = len - 1;
    let raw_cache = RawDataCache {
        datetime: Arc::new(vec![0i64; len]),
        open: Arc::new(vec![2000.0; len]),
        high: Arc::new(vec![2001.0; len]),
        low: Arc::new(vec![1999.0; len]),
        close: Arc::new(vec![2000.0; len]),
        volume: Arc::new(vec![1000.0; len]),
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

    let config = HeliosConfigV3::default();
    let mut sensors = HeliosSensors::default();
    sensors.natr = Arc::new(vec![0.30; len]);
    sensors.atr_sl = Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = Arc::new(vec![0.15; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, None);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = Arc::new(vec![0.50; len]);
    matrix.directional_force = Arc::new(vec![0.05; len]); // Neutral Deadband + ER thấp -> Neutral

    let trend_calls = Arc::new(AtomicUsize::new(0));
    let mom_calls = Arc::new(AtomicUsize::new(0));

    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(CountingScanner {
        id: ScannerId::TrendPullback,
        calls: trend_calls.clone(),
    }));
    arbiter.add_scanner(Box::new(CountingScanner {
        id: ScannerId::MomentumIgnition,
        calls: mom_calls.clone(),
    }));

    let gate_range = GateEvaluation {
        regime: MarketRegime::RangeBound,
        passed: true,
        current_chaos: 0.20,
        market_natr_pct: 0.30,
        ..Default::default()
    };
    let decision = arbiter.process_tick_with_gate(&tick, &sensors, &matrix, &config, gate_range, false, true);
    assert_eq!(trend_calls.load(Ordering::SeqCst), 0, "TrendPullback bị cấm trong RangeBound KHÔNG ĐƯỢC gọi scan()!");
    assert_eq!(mom_calls.load(Ordering::SeqCst), 1, "MomentumIgnition hợp lệ trong RangeBound phải được gọi scan() đúng 1 lần!");
    assert!(decision.is_approved);
    assert_eq!(decision.winning_scanner, Some(ScannerId::MomentumIgnition));

    // Trong Gatekeeper 1C-Final (|dir_force| = 0.05 < 0.20, ER = 0.15 -> Neutral): cấm gọi scan() cho mọi scanner!
    let dec_neutral = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
    assert!(!dec_neutral.is_approved);
    assert_eq!(dec_neutral.gate_eval.regime, MarketRegime::Neutral);
    assert_eq!(mom_calls.load(Ordering::SeqCst), 1, "MarketRegime::Neutral không được gọi scan()!");
}

#[test]
fn test_arbiter_process_tick_selective_routing_ledger() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use smallvec::SmallVec;
    use std::collections::HashMap;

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
    config.risk_management.risk_base.leverage = 20.0;

    // Cấu hình thị trường không xu hướng (|dir_force| = 0.05 < 0.20, ER = 0.10 < 0.35, Squeeze = 0.50)
    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.30; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.10; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = std::sync::Arc::new(vec![0.50; len]);
    matrix.directional_force = std::sync::Arc::new(vec![0.05; len]);

    // Đề xuất 1: TrendPullback (Long, raw 0.90) - Không hợp lệ trong RangeBound!
    let trend_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.90,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(1995.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Đề xuất 2: RangeOscillator (Long, raw 0.75) - Hợp lệ trong RangeBound!
    let range_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.75,
        scanner_id: ScannerId::RangeOscillator,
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
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::RangeOscillator,
        proposal: Some(range_prop),
    }));

    let gate_range = GateEvaluation {
        regime: MarketRegime::RangeBound,
        passed: true,
        current_chaos: 0.20,
        market_natr_pct: 0.30,
        ..Default::default()
    };
    let decision = arbiter.process_tick_with_gate(&tick, &sensors, &matrix, &config, gate_range, false, true);

    // KẾT QUẢ KỲ VỌNG:
    // 1. Quyết định được APPROVE vì có RangeOscillator hợp lệ.
    assert!(decision.is_approved);
    // 2. Winner PHẢI là RangeOscillator dù TrendPullback có raw_score cao hơn (0.90 vs 0.75)
    // vì TrendPullback đã bị Selective Routing từ chối!
    assert_eq!(decision.winning_scanner, Some(ScannerId::RangeOscillator));
    // 3. Sổ cái đấu thầu (Auction Ledger) phải ghi nhận đầy đủ 2 proposals
    assert_eq!(decision.auction_ledger.len(), 2);

    let trend_candidate = decision.auction_ledger.iter().find(|c| c.scanner_id == ScannerId::TrendPullback).unwrap();
    assert_eq!(trend_candidate.status, AuctionStatus::RegimeIneligible(MarketRegime::RangeBound));
    assert!(trend_candidate.reason.contains("Ineligible in RangeBound regime"));

    let range_candidate = decision.auction_ledger.iter().find(|c| c.scanner_id == ScannerId::RangeOscillator).unwrap();
    assert_eq!(range_candidate.status, AuctionStatus::Won);
}

#[test]
fn test_intra_regime_fair_auction_pattern_quality_wins() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use smallvec::SmallVec;
    use std::collections::HashMap;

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
    config.risk_management.risk_base.leverage = 20.0;

    // Cấu hình thị trường Trending mạnh mẽ (G1_ER_Slope: slope_norm = 1.0 >= 0.45, ER = 0.45 >= 0.20)
    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.30; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
    matrix.directional_force = std::sync::Arc::new(vec![0.30; len]);

    // Đề xuất 1: TrendPullback (Long, raw 0.75, sl_anchor = 1995.0 -> nới lên SL_Floor 18.0 -> 1982.0) - Hợp lệ trong Trending!
    let trend_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.75,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(1995.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Đề xuất 2: MomentumIgnition (Long, raw 0.88, sl_anchor = 1993.0 -> nới lên SL_Floor 18.0 -> 1982.0) - Cùng hợp lệ trong Trending!
    let mom_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.88,
        scanner_id: ScannerId::MomentumIgnition,
        sl_anchor: Some(1993.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(trend_prop),
    }));
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::MomentumIgnition,
        proposal: Some(mom_prop),
    }));

    let decision = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);

    // KẾT QUẢ KỲ VỌNG:
    // 1. Quyết định được APPROVE vì cả 2 đều hợp lệ trong Trending và vượt min_confidence_threshold
    assert!(decision.is_approved);
    // 2. Winner PHẢI là MomentumIgnition vì có điểm tự tin Pattern Quality cao hơn (0.88 > 0.75)
    assert_eq!(decision.winning_scanner, Some(ScannerId::MomentumIgnition));
    let expected_conf = HeliosArbiter::compute_calibrated_confidence(0.88, config.tactical_sniper.momentum.min_activation_score);
    assert!((decision.final_confidence - expected_conf).abs() < 1e-6);
    assert_eq!(decision.final_sl, Some(1982.0));
    // 3. Sổ cái đấu thầu (Auction Ledger) phải ghi nhận đầy đủ 2 proposals
    assert_eq!(decision.auction_ledger.len(), 2);

    let mom_candidate = decision.auction_ledger.iter().find(|c| c.scanner_id == ScannerId::MomentumIgnition).unwrap();
    assert_eq!(mom_candidate.status, AuctionStatus::Won);

    let trend_candidate = decision.auction_ledger.iter().find(|c| c.scanner_id == ScannerId::TrendPullback).unwrap();
    assert_eq!(trend_candidate.status, AuctionStatus::RunnerUp);
    assert!(trend_candidate.reason.contains("Subordinate to winner on same side"));
}

#[test]
fn test_arbiter_vetos_inverted_sl_proposal() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use smallvec::SmallVec;
    use std::collections::HashMap;

    // 🛡️ [TODO-AUDIT-NEW-05]: Kiểm chứng Arbiter VETO dứt khoát proposal có SL ngược chiều (Inverted SL)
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
    config.risk_management.risk_base.leverage = 20.0;

    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.30; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
    matrix.directional_force = std::sync::Arc::new(vec![0.30; len]);

    // Đề xuất 1: Long nhưng SL = 2005.0 (> Entry 2000.0) -> Dị tật Inverted sl_anchor
    let inverted_long_prop = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.90, // Điểm rất cao nhưng SL dị tật
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(2005.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Đề xuất 2: Short nhưng SL = 1995.0 (< Entry 2000.0) -> Dị tật Inverted sl_anchor
    let inverted_short_prop = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.85,
        scanner_id: ScannerId::MomentumIgnition,
        sl_anchor: Some(1995.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(inverted_long_prop),
    }));
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::MomentumIgnition,
        proposal: Some(inverted_short_prop),
    }));

    let decision = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);

    // KẾT QUẢ KỲ VỌNG:
    // 1. Toàn bộ phiên đấu thầu bị từ chối phê duyệt (is_approved = false)
    assert!(!decision.is_approved, "Arbiter tuyệt đối không được phê duyệt khi mọi proposal đều bị Inverted sl_anchor!");
    assert_eq!(decision.winning_scanner, None);

    // 2. Cả 2 đề xuất đều bị gán StructuralRiskVeto trong Auction Ledger
    assert_eq!(decision.auction_ledger.len(), 2);
    for candidate in &decision.auction_ledger {
        assert_eq!(candidate.status, AuctionStatus::StructuralRiskVeto);
        assert!(
            candidate.reason.contains("Invalid price, ATR_SL, or sl_anchor"),
            "Lý do VETO phải chỉ rõ sl_anchor sai phía/không hợp lệ: {}",
            candidate.reason
        );
    }
}

#[test]
fn test_arbiter_4c1_fast_path_parity_and_low_confidence_guard() {
    let len = 50;
    let i = len - 1;
    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(vec![2000.0; len]),
        high: std::sync::Arc::new(vec![2005.0; len]),
        low: std::sync::Arc::new(vec![1995.0; len]),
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
    config.tactical_sniper.pullback.min_activation_score = 0.40;
    config.tactical_sniper.momentum.min_activation_score = 0.40;
    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.35; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.45; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![5.0; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = std::sync::Arc::new(vec![0.20; len]);
    matrix.squeeze_intensity = std::sync::Arc::new(vec![0.20; len]);
    matrix.directional_force = std::sync::Arc::new(vec![0.30; len]);

    // 1. Parity 1:1 giữa fast path GA (record_ledger = false) và full path (record_ledger = true)
    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.72,
            scanner_id: ScannerId::TrendPullback,
            sl_anchor: Some(1995.0),
            atr_ref: None,
        suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));
    arbiter.add_scanner(Box::new(MockScanner {
        id: ScannerId::MomentumIgnition,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.85,
            scanner_id: ScannerId::MomentumIgnition,
            sl_anchor: Some(1997.0),
            atr_ref: None,
        suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));

    let dec_full = arbiter.process_tick(&tick, &sensors, &matrix, &config, false);
    let dec_fast = arbiter.process_tick_with_ledger(&tick, &sensors, &matrix, &config, false, false);
    assert_eq!(dec_fast.is_approved, dec_full.is_approved);
    assert_eq!(dec_fast.final_signal, dec_full.final_signal);
    assert_eq!(dec_fast.winning_scanner, dec_full.winning_scanner);
    assert!((dec_fast.final_confidence - dec_full.final_confidence).abs() < 1e-12);
    assert_eq!(dec_fast.final_sl, dec_full.final_sl);
    assert_eq!(dec_fast.final_tp, dec_full.final_tp);
    assert!(!dec_full.auction_ledger.is_empty());
    assert!(dec_fast.auction_ledger.is_empty(), "Fast path GA phải trả auction_ledger rỗng (0 malloc)!");

    // 2. Chốt chặn confidence > 0.0: Proposal dưới min_activation hoặc raw_score = +Inf PHẢI bị LowConfidence VETO!
    let mut arbiter_low = HeliosArbiter::new();
    arbiter_low.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.25, // < min_activation = 0.40 -> confidence = 0.0
            scanner_id: ScannerId::TrendPullback,
            sl_anchor: Some(1995.0),
            atr_ref: None,
        suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));
    arbiter_low.add_scanner(Box::new(MockScanner {
        id: ScannerId::MomentumIgnition,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: f64::INFINITY, // +Inf -> confidence = 0.0 (KHÔNG được biến thành 1.0!)
            scanner_id: ScannerId::MomentumIgnition,
            sl_anchor: Some(1995.0),
            atr_ref: None,
        suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));
    let dec_low = arbiter_low.process_tick(&tick, &sensors, &matrix, &config, false);
    assert!(!dec_low.is_approved, "Proposal confidence = 0.0 hoặc +Inf tuyệt đối không được lọt qua cửa!");
    assert_eq!(dec_low.auction_ledger.len(), 2);
    assert!(dec_low.auction_ledger.iter().all(|c| c.status == AuctionStatus::LowConfidence));
}

#[test]
fn test_arbiter_m2_initial_sl_chasing_ceiling_and_rr_after_floor_widening() {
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
    config.risk_management.risk_base.leverage = 20.0;
    // SL_Floor = 1.0 * 10 = 10.0 (0.50%), SL_Ceiling = 5.0 * 10 = 50.0 (2.50%) < safe_liq 3.315%
    let mut sensors = HeliosSensors::default();
    sensors.natr = std::sync::Arc::new(vec![0.30; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    let matrix = MarketMatrixV3::default();

    // 1. ChasingExceedsCeiling -> StructuralRiskVeto (không cắt cụt SL!)
    let mut arbiter_chase = HeliosArbiter::new();
    arbiter_chase.add_scanner(Box::new(MockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.90,
            scanner_id: ScannerId::TrendPullback,
            sl_anchor: Some(1940.0), // raw_sl = 1935.0 => dist 65.0 > SL_Ceiling 50.0
            atr_ref: None,
        suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));
    let gate_trending = GateEvaluation {
        regime: MarketRegime::Trending,
        passed: true,
        current_chaos: 0.20,
        market_natr_pct: 0.30,
        ..Default::default()
    };
    let dec_chase = arbiter_chase.process_tick_with_gate(&tick, &sensors, &matrix, &config, gate_trending.clone(), false, true);
    assert!(!dec_chase.is_approved);
    assert_eq!(dec_chase.auction_ledger[0].status, AuctionStatus::StructuralRiskVeto);
    assert!(dec_chase.auction_ledger[0].reason.contains("Chasing exceeds SL_Ceiling"));

    // 2. RangeOsc / ClimaxReversal kiểm min_rr_ratio trên SL ĐÃ ĐƯỢC InitialSlResolver NỚI LÊN SL_Floor (Plan 3: 1.80 * 10 = 18.0):
    //    anchor = 1999.0 (sl_buffer_atr = 0.0) -> raw_sl = 1999.0 (dist 1.0 < SL_Floor 18.0) -> widened SL = 1982.0 (risk = 18.0).
    //    TP = 2020.0 (reward = 20.0) => R:R trên raw_sl là 20.0 >= 1.50, NHƯNG trên resolved SL là 20/18 = 1.11 < 1.50 -> RiskRewardVeto!
    let mut arbiter_rr = HeliosArbiter::new();
    arbiter_rr.add_scanner(Box::new(MockScanner {
        id: ScannerId::RangeOscillator,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.85,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(1999.0),
            atr_ref: None,
        suggested_tp: Some(2020.0),
            min_rr_ratio: Some(1.50),
        }),
    }));
    let gate_range = GateEvaluation {
        regime: MarketRegime::RangeBound,
        passed: true,
        current_chaos: 0.20,
        market_natr_pct: 0.30,
        ..Default::default()
    };
    let dec_rr_veto = arbiter_rr.process_tick_with_gate(&tick, &sensors, &matrix, &config, gate_range.clone(), false, true);
    assert!(!dec_rr_veto.is_approved);
    assert_eq!(dec_rr_veto.auction_ledger[0].status, AuctionStatus::RiskRewardVeto);

    // Khi TP = 2028.0 (reward = 28.0 / risk 18.0 = 1.556 >= 1.50) -> Approved với resolved SL = 1982.0!
    let mut arbiter_rr_ok = HeliosArbiter::new();
    arbiter_rr_ok.add_scanner(Box::new(MockScanner {
        id: ScannerId::RangeOscillator,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.85,
            scanner_id: ScannerId::RangeOscillator,
            sl_anchor: Some(1999.0),
            atr_ref: None,
        suggested_tp: Some(2028.0),
            min_rr_ratio: Some(1.50),
        }),
    }));
    let dec_rr_ok = arbiter_rr_ok.process_tick_with_gate(&tick, &sensors, &matrix, &config, gate_range, false, true);
    assert!(dec_rr_ok.is_approved);
    assert_eq!(dec_rr_ok.final_sl, Some(1982.0));
    assert_eq!(dec_rr_ok.final_tp, Some(2028.0));
}

#[test]
fn test_arbiter_atr_ref_priority_and_fallback() {
    let len = 50;
    let i = len - 1;
    let raw_cache = RawDataCache {
        datetime: Arc::new(vec![0i64; len]),
        open: Arc::new(vec![2000.0; len]),
        high: Arc::new(vec![2001.0; len]),
        low: Arc::new(vec![1999.0; len]),
        close: Arc::new(vec![2000.0; len]),
        volume: Arc::new(vec![1000.0; len]),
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
    config.risk_management.risk_base.leverage = 20.0;

    let mut sensors = HeliosSensors::default();
    sensors.natr = Arc::new(vec![0.30; len]);
    sensors.atr_sl = Arc::new(vec![10.0; len]);
    let matrix = MarketMatrixV3::default();

    let gate_trending = GateEvaluation {
        regime: MarketRegime::Trending,
        passed: true,
        current_chaos: 0.20,
        market_natr_pct: 0.30,
        ..Default::default()
    };

    // 1. proposal.atr_ref = Some(20.0) ưu tiên hơn sensors.atr_sl = 10.0:
    //    anchor = 1990.0 (sl_buffer_atr = 0.0 -> dist 10.0), SL_Floor = 1.80 * 20.0 = 36.0 => resolved SL = 1964.0 (thay vì 1982.0 nếu dùng atr_sl = 10.0).
    let mut arbiter_ref = HeliosArbiter::new();
    arbiter_ref.add_scanner(Box::new(MockScanner {
        id: ScannerId::MomentumIgnition,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.90,
            scanner_id: ScannerId::MomentumIgnition,
            sl_anchor: Some(1990.0),
            atr_ref: Some(20.0),
            suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));
    let dec_ref = arbiter_ref.process_tick_with_gate(&tick, &sensors, &matrix, &config, gate_trending.clone(), false, true);
    assert!(dec_ref.is_approved);
    assert_eq!(dec_ref.final_sl, Some(1964.0), "Arbiter phải ưu tiên proposal.atr_ref = 20.0 thay vì sensors.atr_sl = 10.0!");

    // 2. proposal.atr_ref = None / NaN / <= 0.0 -> fallback về sensors.atr_sl = 10.0:
    //    anchor = 1990.0 (dist 10.0), SL_Floor = 1.80 * 10.0 = 18.0 => resolved SL = 1982.0.
    for invalid_ref in [None, Some(f64::NAN), Some(0.0), Some(-5.0)] {
        let mut arbiter_fb = HeliosArbiter::new();
        arbiter_fb.add_scanner(Box::new(MockScanner {
            id: ScannerId::TrendPullback,
            proposal: Some(Proposal {
                signal_type: SignalType::Long,
                raw_score: 0.90,
                scanner_id: ScannerId::TrendPullback,
                sl_anchor: Some(1990.0),
                atr_ref: invalid_ref,
                suggested_tp: None,
                min_rr_ratio: None,
            }),
        }));
        let dec_fb = arbiter_fb.process_tick_with_gate(&tick, &sensors, &matrix, &config, gate_trending.clone(), false, true);
        assert!(dec_fb.is_approved);
        assert_eq!(
            dec_fb.final_sl,
            Some(1982.0),
            "Khi atr_ref = {:?} không hợp lệ phải fallback về sensors.atr_sl = 10.0!",
            invalid_ref
        );
    }
}

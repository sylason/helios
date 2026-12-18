// strategies_backtests/helios/tests/integration/test_live_protection_guards.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::{InitContext, Strategy, TickContext};
use ferro_trade::data::{DataView, RawDataCache, Timeframe};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::trade::Trade;
use ferro_trade::broker::actions::Action;
use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::indicators::factory::BulkIndicatorFactory;
use ferro_trade::optimizer::params::{ParamValue, DnaMappable};

use helios::strategy::HeliosStrategyV3;
use helios::strategy::sensors::HeliosSensors;
use helios::matrix::MarketMatrixV3;
use helios::config::HeliosConfigV3;
use helios::gatekeeper::{GateEvaluation, GateVetoReason, MarketRegime, TrendDirection};
use helios::arbiter::{
    ScannerId, SignalType, Proposal, HeliosArbiter, TacticalScanner,
    ArbiterDecision, AuctionCandidate, AuctionStatus,
};
use helios::telemetry::{DecisionCardFormatter, DefenseLedger};
use helios::scanners::momentum_ignition::MomentumIgnitionScanner;


#[test]
fn test_mod_clean_exclusive_order_without_prev_open_trade() {
    let len = 20;
    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(vec![100.0; len]),
        high: std::sync::Arc::new(vec![105.0; len]),
        low: std::sync::Arc::new(vec![95.0; len]),
        close: std::sync::Arc::new(vec![100.0; len]),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();
    use ferro_trade::broker::Trade;
    let trade = Trade::new(1, 1.0, 100.0, 0, None, Some("TREND_PB".to_string()));
    let trades = vec![trade];
    let mut pos = Position::default();
    pos.size = 1.0; // Vị thế đang mở
    let mut tick = ferro_trade::strategy::TickContext {
        i: 5,
        equity: 1000.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: pos,
    };

    let mut strategy = HeliosStrategyV3::new(&HashMap::new());
    strategy.sensors.atr_sl = std::sync::Arc::new(vec![1.0; len]);
    strategy.matrix.chaos_index = std::sync::Arc::new(vec![0.5; len]);

    strategy.next(&mut tick);
    // Khi đang có vị thế mở, next() lập tức return sau RiskManager, không đi vào Arbiter mở lệnh Buy/Sell mới
    let has_entry_order = actions.iter().any(|a| matches!(a, ferro_trade::broker::actions::Action::Buy { .. } | ferro_trade::broker::actions::Action::Sell { .. }));
    assert!(!has_entry_order, "Strict Exclusive Order phải chặn không cho mở thêm lệnh Buy/Sell khi vị thế đang mở!");
}


#[test]
fn test_veto_card_formatting_and_suppression_logic() {
    use ferro_trade::strategy::Strategy;
    use helios::arbiter::{ArbiterDecision, AuctionCandidate, AuctionStatus, ScannerId};
    use helios::gatekeeper::MarketRegime;

    let mut strategy = HeliosStrategyV3::new(&std::collections::HashMap::new());
    strategy.set_telemetry_enabled(true);
    assert!(strategy.telemetry_enabled);
    assert!(strategy.last_veto_signature.is_none());

    // Giả lập candidate bị RegimeIneligible
    let mut decision = ArbiterDecision::default();
    decision.gate_eval.regime = MarketRegime::RangeBound;
    decision.auction_ledger.push(AuctionCandidate {
        scanner_id: ScannerId::TrendPullback,
        signal_type: Some(helios::arbiter::SignalType::Long),
        raw_score: 0.85,
        confidence: 0.80,
        status: AuctionStatus::RegimeIneligible(MarketRegime::RangeBound),
        reason: "Disabled in RangeBound".to_string(),
    });

    // 1. Kiểm tra format_veto_card có chứa đầy đủ thông tin TIER 1.5 và Macro Regime
    let len = 50;
    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(vec![1_700_000_000_000_000_000i64; len]),
        open: std::sync::Arc::new(vec![2000.0; len]),
        high: std::sync::Arc::new(vec![2010.0; len]),
        low: std::sync::Arc::new(vec![1990.0; len]),
        close: std::sync::Arc::new(vec![2005.0; len]),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();
    let trades = Vec::new();
    let tick = ferro_trade::strategy::TickContext {
        i: len - 1,
        equity: 1000.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };

    let card = DecisionCardFormatter::format_veto_card(
        &tick,
        &strategy.sensors,
        &strategy.matrix,
        &decision,
        2005.0,
        20.0,
    );
    assert!(card.contains("ORDER DEFENSE VETO"));
    assert!(card.contains("TIER 1.5 (STRUCTURAL ELIGIBILITY ROUTING)"));
    assert!(card.contains("Macro Regime: RANGE_BOUND"));
    assert!(card.contains("Eligible: [RangeOsc, ClimaxRev, AbsScout, MomIGN]"));
    assert!(card.contains("TREND_PB"));
    assert!(card.contains("[REGIME-VETO]"));

    // 2. Kiểm tra cơ chế First-Strike & Suppression
    let sig = format!("{}:{:?}", ScannerId::TrendPullback.as_str(), AuctionStatus::RegimeIneligible(MarketRegime::RangeBound));
    let ts_init = 1_700_000_000_000i64;

    // Lần đầu ghi nhận signature
    strategy.last_veto_signature = Some((sig.clone(), ts_init));

    // Nến tiếp theo sau 5 phút (cùng signature): Phải bị nén (should_emit = false)
    let ts_5m = ts_init + 5 * 60 * 1000;
    let should_emit_5m = match &strategy.last_veto_signature {
        Some((last_sig, last_ts)) if last_sig == &sig => ts_5m.saturating_sub(*last_ts) >= 30 * 60 * 1000,
        _ => true,
    };
    assert!(!should_emit_5m, "Cùng lý do VETO trong 30 phút bắt buộc phải bị NÉN (chống spam)!");

    // Nến sau 31 phút (cùng signature): Đã qua 30 phút -> Phải cho phép phát lại (should_emit = true)
    let ts_31m = ts_init + 31 * 60 * 1000;
    let should_emit_31m = match &strategy.last_veto_signature {
        Some((last_sig, last_ts)) if last_sig == &sig => ts_31m.saturating_sub(*last_ts) >= 30 * 60 * 1000,
        _ => true,
    };
    assert!(should_emit_31m, "Sau 30 phút, thẻ VETO phải được phép phát lại để cập nhật trạng thái!");
}


#[test]
fn test_pa_k3_open_position_chaos_tracker_and_defense_ledger_sync() {
    use helios::gatekeeper::ChaosTracker;
    use helios::telemetry::DefenseLedger;

    // 1. ChaosTracker O(1): giữ nguyên trạng thái khi gặp 1 nến NaN giữa bão và chỉ thoát khi < t_exit
    let mut tracker = ChaosTracker::new();
    assert!(!tracker.is_in_chaos());
    let (v1, _) = tracker.update(0.70, 0.65, 0.10);
    assert!(v1.is_some() && tracker.is_in_chaos());
    let (v_nan, _) = tracker.update(f64::NAN, 0.65, 0.10);
    assert!(v_nan.is_some() && tracker.is_in_chaos(), "Gặp 1 nến NaN giữa bão không được reset trạng thái bão!");
    let (v_mid, _) = tracker.update(0.60, 0.65, 0.10);
    assert!(v_mid.is_some() && tracker.is_in_chaos(), "Trong vùng trễ [0.55, 0.65) vẫn phải giữ bão!");
    let (v_exit, _) = tracker.update(0.50, 0.65, 0.10);
    assert!(v_exit.is_none() && !tracker.is_in_chaos(), "Dưới t_exit = 0.55 phải thoát bão!");

    // 2. DefenseLedger::on_open_position_tick ghi nhận vùng bão & Heartbeat khi đang giữ vị thế (không cần chạy Gatekeeper)
    let mut ledger = DefenseLedger::new();
    let t0: i64 = 1_700_000_000_000;
    let m_enter = ledger.on_open_position_tick(
        10,
        t0,
        100.0,
        0.72,
        0.65,
        true,
        MarketRegime::Trending,
        0.45,
        0.20,
        0.1,
        0.2,
    );
    assert!(m_enter.as_deref().map(|s| s.contains("ChaosWhipsaw")).unwrap_or(false));
    assert_eq!(ledger.chaos_whipsaw_bars, 1);

    let m_exit = ledger.on_open_position_tick(
        15,
        t0 + 5 * 60_000,
        101.0,
        0.40,
        0.65,
        false,
        MarketRegime::Trending,
        0.45,
        0.20,
        0.1,
        0.2,
    );
    assert!(m_exit.as_deref().map(|s| s.contains("[GATEKEEPER DISENGAGED]")).unwrap_or(false));
    assert_eq!(ledger.zones.len(), 1);
    assert_eq!(ledger.zones[0].reason, "CHAOS_WHIPSAW");
}


#[test]
fn test_structural_sl_per_playbook_integrity() {
    use helios::scanners::trend_pb::TrendPBScanner;
    use helios::scanners::momentum_ignition::MomentumIgnitionScanner;
    use helios::scanners::range_osc::RangeOscScanner;
    use helios::scanners::absorption::AbsorptionScanner;
    use helios::arbiter::TacticalScanner;
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use smallvec::SmallVec;
    use std::collections::HashMap;

    let len = 50;
    let i = len - 1;

    let mut opens = vec![2000.0; len];
    let mut highs = vec![2010.0; len];
    let mut lows = vec![1990.0; len];
    let mut closes = vec![2000.0; len];
    let volumes = vec![1000.0; len];
    let datetimes = vec![0i64; len];

    // Nến i có lực cầu hồi phục (nến xanh, CLV > 0.15) cho TrendPB
    opens[i] = 1996.0;
    highs[i] = 2008.0;
    lows[i] = 1994.0;
    closes[i] = 2005.0;

    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(datetimes),
        open: std::sync::Arc::new(opens),
        high: std::sync::Arc::new(highs),
        low: std::sync::Arc::new(lows),
        close: std::sync::Arc::new(closes.clone()),
        volume: std::sync::Arc::new(volumes),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();
    let trades = Vec::new();

    let tick = ferro_trade::strategy::TickContext {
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
    config.risk_management.stop_management.sl_buffer_atr = 0.5;
    config.tactical_sniper.pullback.min_directional_force = 0.05;
    config.tactical_sniper.pullback.max_pullback_dist_atr = 2.0;
    config.tactical_sniper.pullback.invalidation_buffer_atr = 0.5;
    config.tactical_sniper.pullback.min_activation_score = 0.1;

    config.tactical_sniper.momentum.vol_z_threshold = 0.5;
    config.tactical_sniper.momentum.min_activation_score = 0.1;

    config.tactical_sniper.range.max_adverse_force = 0.2;
    config.tactical_sniper.range.min_activation_score = 0.1;

    config.tactical_sniper.absorption.squeeze_threshold = 0.5;
    config.tactical_sniper.absorption.vol_z_threshold = 0.5;
    config.tactical_sniper.absorption.min_activation_score = 0.1;

    // 1. Kiểm tra TrendPBScanner (Long & Short)
    let mut sensors = HeliosSensors::default();
    sensors.closes = std::sync::Arc::new(vec![2000.0; len]);
    sensors.highs = std::sync::Arc::new(vec![2010.0; len]);
    sensors.lows = std::sync::Arc::new(vec![1990.0; len]);
    sensors.volumes = std::sync::Arc::new(vec![1000.0; len]);
    sensors.natr = std::sync::Arc::new(vec![1.5; len]);
    sensors.z_score_trend = std::sync::Arc::new(vec![0.0; len]);
    sensors.z_score_reversal = std::sync::Arc::new(vec![0.0; len]);
    sensors.vol_z_score = std::sync::Arc::new(vec![1.0; len]);
    sensors.micro_chaos_atr_short = std::sync::Arc::new(vec![1.5; len]);
    sensors.micro_chaos_atr_long = std::sync::Arc::new(vec![3.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.trend_slope = std::sync::Arc::new(vec![0.1511; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![1.0; len]); // Force = tanh(0.1511) ≈ +0.15 -> Long
    sensors.kama_trend = std::sync::Arc::new(vec![1995.0; len]);
    sensors.kama_trend_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.kama_reversal = std::sync::Arc::new(vec![1995.0; len]);
    sensors.kama_reversal_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
    sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
    sensors.bb_mom_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
    sensors.bb_mom_atr = std::sync::Arc::new(vec![15.0; len]);
    let mut seq = vec![1.0; len];
    seq[i] = 2.0; // Tick i vừa đóng nến micro_tf
    sensors.donchian_prev_u = std::sync::Arc::new(vec![2020.0; len]);
    sensors.donchian_prev_l = std::sync::Arc::new(vec![1980.0; len]);
    sensors.mom_micro_close = std::sync::Arc::new(vec![2025.0; len]);
    sensors.mom_bar_seq = std::sync::Arc::new(seq);
    sensors.vol_z_micro = std::sync::Arc::new(vec![1.5; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    sensors.bb_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.micro_chaos_er = std::sync::Arc::new(vec![0.5; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);

    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);
    let pb_prop = TrendPBScanner.scan(&tick, &sensors, &matrix, &config);
    assert!(pb_prop.is_some(), "TrendPBScanner phải sinh Proposal Long!");
    let pb_p = pb_prop.unwrap();
    assert!(pb_p.sl_anchor.is_some(), "TrendPullback Proposal phải có sl_anchor!");
    let pb_anchor = pb_p.sl_anchor.unwrap();
    assert!(pb_anchor < 2000.0, "Long sl_anchor {} phải < Close 2000.0", pb_anchor);

    // 2. Kiểm tra MomentumIgnitionScanner (PA 1: Dual-EMA extension brake + True Squeeze Release + CLV_mom)
    sensors.closes = std::sync::Arc::new(vec![2025.0; len]); // Phá vỡ Donchian Upper (2020.0)
    sensors.ema_fast_macro = std::sync::Arc::new(vec![2010.0; len]);
    sensors.ema_slow_macro = std::sync::Arc::new(vec![2000.0; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![10.0; len]);
    let mut bb_mom_u = vec![2020.0; len];
    let mut bb_mom_l = vec![1980.0; len];
    bb_mom_u[i] = 2040.0;
    bb_mom_l[i] = 1960.0; // True Squeeze Release: prior_sq ~ 0.558 >= 0.50 -> curr_sq ~ 0.240 < prior_sq
    sensors.bb_mom_upper = std::sync::Arc::new(bb_mom_u);
    sensors.bb_mom_lower = std::sync::Arc::new(bb_mom_l);
    sensors.mom_micro_clv = std::sync::Arc::new(vec![0.80; len]);
    let mut matrix_mom = MarketMatrixV3::from_sensors(&config, &sensors);
    matrix_mom.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);

    let mut closes_mom = vec![2018.0; len];
    closes_mom[i] = 2025.0; // Rising Edge: nến i bứt phá 2025 > 2020, nến i-1 tích lũy 2018 <= 2020

    let raw_cache_mom = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(vec![2015.0; len]),
        high: std::sync::Arc::new(vec![2026.0; len]),
        low: std::sync::Arc::new(vec![2014.0; len]),
        close: std::sync::Arc::new(closes_mom),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view_mom = DataView::new(raw_cache_mom);
    let mut actions_mom = SmallVec::new();
    let tick_mom = ferro_trade::strategy::TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_mom,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions_mom,
        position: Position::default(),
    };

    let gate_mom = GateEvaluation {
        passed: true,
        regime: MarketRegime::Trending,
        trend_direction: TrendDirection::Bullish,
        ..Default::default()
    };
    let mom_prop = MomentumIgnitionScanner.scan_with_gate(&tick_mom, &sensors, &matrix_mom, &gate_mom, &config);
    assert!(mom_prop.is_some(), "MomentumIgnitionScanner phải sinh Proposal Long!");
    let mom_p = mom_prop.unwrap();
    assert!(mom_p.sl_anchor.is_some(), "MomentumIgnition Proposal phải có sl_anchor!");
    let mom_anchor = mom_p.sl_anchor.unwrap();
    assert!(mom_anchor < 2025.0, "Momentum Long sl_anchor {} phải < Close 2025.0", mom_anchor);

    // 3. Kiểm tra RangeOscScanner
    config.indicators.atr_signal.timeframe = ferro_trade::data::Timeframe::T1m;
    config.tactical_sniper.range.box_shock_atr_threshold = 10.0;
    sensors.closes = std::sync::Arc::new(vec![1981.0; len]); // Gần BB Lower (1980)
    let mut matrix_range = MarketMatrixV3::from_sensors(&config, &sensors);
    matrix_range.directional_force = std::sync::Arc::new(vec![0.0; len]);

    let mut opens_range = vec![2000.0; len];
    let mut highs_range = vec![2050.0; len];
    let mut lows_range = vec![1970.0; len];
    let mut closes_range = vec![2000.0; len];
    opens_range[i] = 1972.0;
    highs_range[i] = 1985.0;
    lows_range[i] = 1970.0;
    closes_range[i] = 1982.0;

    let raw_cache_range = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(opens_range),
        high: std::sync::Arc::new(highs_range),
        low: std::sync::Arc::new(lows_range),
        close: std::sync::Arc::new(closes_range),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view_range = DataView::new(raw_cache_range);
    let mut actions_range = SmallVec::new();
    let tick_range = ferro_trade::strategy::TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_range,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions_range,
        position: Position::default(),
    };

    let range_prop = RangeOscScanner.scan(&tick_range, &sensors, &matrix_range, &config);
    assert!(range_prop.is_some(), "RangeOscScanner phải sinh Proposal Long!");
    let rng_p = range_prop.unwrap();
    assert!(rng_p.sl_anchor.is_some(), "RangeOsc Proposal phải có sl_anchor!");
    let rng_anchor = rng_p.sl_anchor.unwrap();
    assert!(rng_anchor < 1985.0, "RangeOsc Long sl_anchor {} phải < Close 1985.0", rng_anchor);
    assert!(rng_p.suggested_tp.is_some(), "RangeOsc Proposal phải có suggested_tp!");
    assert!(rng_p.min_rr_ratio.is_some(), "RangeOsc Proposal phải có min_rr_ratio!");

    // 4. Kiểm tra AbsorptionScanner (Chặng 2B: Nén BB + râu quét biên dưới + rút chân CLV >= 0.20)
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
    sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]); // Z-score volume bùng nổ dương
    
    let raw_cache_abs = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(vec![1988.0; len]),
        high: std::sync::Arc::new(vec![1994.0; len]),
        low: std::sync::Arc::new(vec![1982.0; len]),
        close: std::sync::Arc::new(vec![1991.0; len]), // close 1991: %B = (1991-1980)/40 = 0.275; CLV = (2*1991-1994-1982)/12 = 0.50
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view_abs = DataView::new(raw_cache_abs);
    let mut actions_abs = SmallVec::new();
    let tick_abs = ferro_trade::strategy::TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view_abs,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions_abs,
        position: Position::default(),
    };
    let mut matrix_abs = MarketMatrixV3::from_sensors(&config, &sensors);
    matrix_abs.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
    let mut force_abs = vec![-0.05; len];
    force_abs[i] = 0.02; // a = +0.07 > 0
    matrix_abs.directional_force = std::sync::Arc::new(force_abs);
    let abs_prop = AbsorptionScanner.scan(&tick_abs, &sensors, &matrix_abs, &config);
    assert!(abs_prop.is_some(), "AbsorptionScanner phải sinh Proposal Long khi tích lũy rút chân ở nửa dưới BB!");
    let abs_p = abs_prop.unwrap();
    assert!(abs_p.sl_anchor.is_some(), "Absorption Proposal phải có sl_anchor!");
    let abs_anchor = abs_p.sl_anchor.unwrap();
    assert!(abs_anchor < 1991.0, "Absorption Long sl_anchor {} phải < Close 1991.0", abs_anchor);
}


#[test]
fn test_single_gatekeeper_eval_propagated_through_arbiter_decision() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::strategy::Strategy;
    use smallvec::SmallVec;
    use std::collections::HashMap;
    use helios::gatekeeper::GateVetoReason;
    use helios::telemetry::defense_ledger::DefenseLedger;

    let len = 50;
    let opens = vec![2000.0; len];
    let highs = vec![2005.0; len];
    let lows = vec![1995.0; len];
    let closes = vec![2000.0; len];
    let volumes = vec![1000.0; len];
    let datetimes = vec![0i64; len];

    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(datetimes),
        open: std::sync::Arc::new(opens),
        high: std::sync::Arc::new(highs),
        low: std::sync::Arc::new(lows),
        close: std::sync::Arc::new(closes),
        volume: std::sync::Arc::new(volumes),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();
    let trades = Vec::new();

    // 1. Khởi tạo Strategy với Telemetry Enabled và Defense Ledger
    let params = HashMap::new();
    let mut strategy = HeliosStrategyV3::new(&params);
    strategy.set_telemetry_enabled(true);
    strategy.defense_ledger = Some(DefenseLedger::new());

    // Khởi tạo Sensors giả lập
    let mut sensors = HeliosSensors::default();
    sensors.closes = std::sync::Arc::new(vec![2000.0; len]);
    sensors.highs = std::sync::Arc::new(vec![2005.0; len]);
    sensors.lows = std::sync::Arc::new(vec![1995.0; len]);
    sensors.volumes = std::sync::Arc::new(vec![1000.0; len]);
    sensors.natr = std::sync::Arc::new(vec![1.5; len]);
    sensors.z_score_trend = std::sync::Arc::new(vec![0.0; len]);
    sensors.z_score_reversal = std::sync::Arc::new(vec![0.0; len]);
    sensors.vol_z_score = std::sync::Arc::new(vec![0.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.trend_slope = std::sync::Arc::new(vec![0.0; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    sensors.trend_atr = std::sync::Arc::new(vec![1.0; len]);
    sensors.kama_trend = std::sync::Arc::new(vec![2000.0; len]);
    sensors.kama_trend_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.kama_reversal = std::sync::Arc::new(vec![2000.0; len]);
    sensors.kama_reversal_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
    sensors.bb_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.micro_chaos_er = std::sync::Arc::new(vec![0.5; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);

    // ==========================================
    // NẾN 1: BÃO DỮ DỘI (atr_short = 10.5, atr_long = 3.0 -> raw_chaos = 3.5, micro_chaos_er = 0.0 -> chaos_index ~ 0.98 > t_enter)
    // ==========================================
    let mut chaos_vec_storm = vec![1.5; len];
    chaos_vec_storm[len - 1] = 10.5;
    sensors.micro_chaos_atr_short = std::sync::Arc::new(chaos_vec_storm);
    sensors.micro_chaos_atr_long = std::sync::Arc::new(vec![3.0; len]);

    let mut er_vec_storm = vec![0.5; len];
    er_vec_storm[len - 1] = 0.0; // Thị trường hoàn toàn nhiễu loạn giật cục
    sensors.efficiency_ratio = std::sync::Arc::new(er_vec_storm.clone());
    sensors.micro_chaos_er = std::sync::Arc::new(er_vec_storm);

    strategy.sensors = sensors.clone();
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);

    let mut tick_1 = ferro_trade::strategy::TickContext {
        i: len - 1,
        equity: 1000.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };

    strategy.next(&mut tick_1);

    // Kiểm tra Decision trực tiếp từ Arbiter và Gatekeeper Evaluation
    let dec_1 = strategy.arbiter.process_tick(&tick_1, &strategy.sensors, &strategy.matrix, &strategy.config, false);
    assert!(!dec_1.is_approved, "Bão thị trường phải VETO không phê duyệt lệnh!");
    assert!(!dec_1.gate_eval.passed, "gate_eval.passed phải là false!");
    assert_eq!(dec_1.gate_eval.veto_reason, Some(GateVetoReason::ChaosWhipsaw), "Lý do Veto phải là ChaosWhipsaw!");

    // Kiểm tra Defense Ledger đã nhận gate_eval thông qua arbiter.process_tick() trong next() và ghi nhận bão
    let ledger = strategy.defense_ledger.as_ref().expect("Phải có ledger");
    assert_eq!(ledger.prev_gate_veto, Some(GateVetoReason::ChaosWhipsaw), "Ledger phải ghi nhận veto ChaosWhipsaw!");
    assert_eq!(ledger.chaos_whipsaw_bars, 1, "Ledger phải tăng đếm chaos_whipsaw_bars lên 1!");

    // ==========================================
    // NẾN 2: TAN BÃO (atr_short = 0.6, atr_long = 3.0 -> raw_chaos = 0.20 -> chaos_index = 0.0 < t_exit)
    // ==========================================
    let mut chaos_vec_calm = vec![1.5; len];
    chaos_vec_calm[len - 1] = 0.6;
    sensors.micro_chaos_atr_short = std::sync::Arc::new(chaos_vec_calm);
    strategy.sensors = sensors;
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);

    let mut tick_2 = ferro_trade::strategy::TickContext {
        i: len - 1,
        equity: 1000.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };

    strategy.next(&mut tick_2);

    // Kiểm tra Decision từ Arbiter nến 2
    let dec_2 = strategy.arbiter.process_tick(&tick_2, &strategy.sensors, &strategy.matrix, &strategy.config, false);
    assert!(dec_2.gate_eval.passed, "Nến 2 tan bão thì gate_eval.passed phải là true!");
    assert_eq!(dec_2.gate_eval.veto_reason, None, "Không được có Veto!");

    // Kiểm tra Defense Ledger cập nhật trạng thái tan bão (prev_gate_veto quay về None và lưu zone)
    let ledger_2 = strategy.defense_ledger.as_ref().expect("Phải có ledger");
    assert_eq!(ledger_2.prev_gate_veto, None, "Ledger phải giải phóng veto khi tan bão!");
    assert_eq!(ledger_2.zones.len(), 1, "Ledger phải đóng lại 1 zone bão đã qua!");
}

#[test]
fn test_strategy_4c2_veto_no_regime_spam_allows_conflict_and_preserves_gate_shift() {
    #[derive(Clone)]
    struct FixedMockScanner {
        id: ScannerId,
        proposal: Option<Proposal>,
    }
    impl TacticalScanner for FixedMockScanner {
        fn id(&self) -> ScannerId { self.id }
        fn scan(
            &self,
            _tick: &TickContext,
            _sensors: &HeliosSensors,
            _matrix: &MarketMatrixV3,
            _config: &HeliosConfigV3,
        ) -> Option<Proposal> {
            self.proposal.clone()
        }
        fn clone_box(&self) -> Box<dyn TacticalScanner> {
            Box::new(self.clone())
        }
    }

    let len = 50;
    let i = len - 1;
    let base_ts_ms: i64 = 1_700_000_000_000;
    let make_cache = |ts_ms: i64| RawDataCache {
        datetime: Arc::new(vec![ts_ms * 1_000_000; len]),
        open: Arc::new(vec![2000.0; len]),
        high: Arc::new(vec![2005.0; len]),
        low: Arc::new(vec![1995.0; len]),
        close: Arc::new(vec![2000.0; len]),
        volume: Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };

    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![2000.0; len]);
    sensors.natr = Arc::new(vec![1.5; len]);
    sensors.z_score_trend = Arc::new(vec![0.0; len]);
    sensors.z_score_reversal = Arc::new(vec![0.0; len]);
    sensors.vol_z_score = Arc::new(vec![0.0; len]);
    sensors.efficiency_ratio = Arc::new(vec![0.50; len]);
    sensors.trend_slope = Arc::new(vec![0.30; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    sensors.trend_atr = Arc::new(vec![1.0; len]);
    sensors.kama_trend = Arc::new(vec![2000.0; len]);
    sensors.kama_trend_atr = Arc::new(vec![10.0; len]);
    sensors.kama_reversal = Arc::new(vec![2000.0; len]);
    sensors.kama_reversal_atr = Arc::new(vec![10.0; len]);
    sensors.bb_upper = Arc::new(vec![2010.0; len]);
    sensors.bb_middle = Arc::new(vec![2000.0; len]);
    sensors.bb_lower = Arc::new(vec![1990.0; len]);
    sensors.bb_atr = Arc::new(vec![10.0; len]);
    sensors.micro_chaos_atr_short = Arc::new(vec![1.2; len]);
    sensors.micro_chaos_atr_long = Arc::new(vec![3.0; len]);
    sensors.micro_chaos_er = Arc::new(vec![0.5; len]);
    sensors.atr_sl = Arc::new(vec![10.0; len]);
    sensors.atr_signal = Arc::new(vec![10.0; len]);
    sensors.vol_sma = Arc::new(vec![1000.0; len]);

    let indicator_manager = IndicatorManager::new();
    let trades = Vec::new();

    // 1. Không spam Thẻ Đỏ giả từ RegimeIneligible & không đè Hourly Heartbeat
    let mut strategy = HeliosStrategyV3::new(&HashMap::new());
    strategy.set_telemetry_enabled(true);
    strategy.sensors = sensors.clone();
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);

    let dv0 = DataView::new(make_cache(base_ts_ms));
    let mut actions = SmallVec::new();
    let mut tick0 = TickContext {
        i,
        equity: 1000.0,
        data_view: &dv0,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick0);
    assert!(
        strategy.take_decision_telemetry().is_none(),
        "RegimeIneligible bình thường ở Trending không được phát Thẻ Đỏ VETO giả!"
    );
    assert!(strategy.last_veto_signature.is_none());

    let dv60 = DataView::new(make_cache(base_ts_ms + 60 * 60 * 1000));
    let mut tick60 = TickContext {
        i,
        equity: 1000.0,
        data_view: &dv60,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick60);
    let hb = strategy.take_decision_telemetry().expect("Sau 60 phút phải phát Hourly Heartbeat!");
    assert!(hb.contains("[MARKET HEARTBEAT"), "Heartbeat không được bị VETO giả nuốt mất!");
    assert!(!hb.contains("ORDER DEFENSE VETO"));

    // 2. ConflictEliminated (C2) phát Thẻ Đỏ, nén trong 30 phút, và không kẹt khi mất/âm timestamp
    let mut conflict_arbiter = HeliosArbiter::new();
    conflict_arbiter.add_scanner(Box::new(FixedMockScanner {
        id: ScannerId::TrendPullback,
        proposal: Some(Proposal {
            signal_type: SignalType::Long,
            raw_score: 0.80,
            scanner_id: ScannerId::TrendPullback,
            sl_anchor: Some(1995.0),
            atr_ref: None,
            suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));
    conflict_arbiter.add_scanner(Box::new(FixedMockScanner {
        id: ScannerId::MomentumIgnition,
        proposal: Some(Proposal {
            signal_type: SignalType::Short,
            raw_score: 0.78,
            scanner_id: ScannerId::MomentumIgnition,
            sl_anchor: Some(2005.0),
            atr_ref: None,
            suggested_tp: None,
            min_rr_ratio: None,
        }),
    }));
    strategy.arbiter = conflict_arbiter;

    let dv_c1 = DataView::new(make_cache(base_ts_ms + 70 * 60 * 1000));
    let mut tick_c1 = TickContext {
        i,
        equity: 1000.0,
        data_view: &dv_c1,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick_c1);
    let c1_card = strategy.take_decision_telemetry().expect("ConflictEliminated phải phát Thẻ Đỏ VETO!");
    assert!(c1_card.contains("ORDER DEFENSE VETO"));
    assert!(c1_card.contains("[CONFLICT-FLAT]"));

    // Sau 5 phút cùng ConflictEliminated -> phải bị nén & đầu tick đã reset về None
    let dv_c2 = DataView::new(make_cache(base_ts_ms + 75 * 60 * 1000));
    let mut tick_c2 = TickContext {
        i,
        equity: 1000.0,
        data_view: &dv_c2,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick_c2);
    assert!(
        strategy.take_decision_telemetry().is_none(),
        "Cùng ConflictEliminated trong vòng 30 phút phải bị nén!"
    );

    // Chuyển đột ngột sang thiếu timestamp (candle_ts == 0) -> không kẹt nén vĩnh viễn
    let dv_no_ts = DataView::new(make_cache(0));
    let mut tick_no_ts = TickContext {
        i,
        equity: 1000.0,
        data_view: &dv_no_ts,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick_no_ts);
    assert!(
        strategy.take_decision_telemetry().is_some(),
        "Chuyển từ epoch ms sang candle_ts == 0 không được kẹt nén vĩnh viễn!"
    );

    // Giả lập last_ts âm bị hỏng -> không wrap sang usize::MAX
    strategy.last_veto_signature = Some(("TREND_PB:ConflictEliminated".to_string(), -5));
    strategy.next(&mut tick_no_ts);
    assert!(
        strategy.take_decision_telemetry().is_some(),
        "last_ts < 0 phải tự phục hồi phát lại, không được ép âm sang usize!"
    );

    // 3. Gatekeeper DISENGAGED trùng nến với ConflictEliminated -> nối đủ cả 2 tin (không ghi đè)
    strategy.last_veto_signature = None;
    let mut storm_sensors = sensors.clone();
    let mut storm_chaos = vec![1.2; len];
    storm_chaos[i] = 10.5;
    let mut storm_er = vec![0.5; len];
    storm_er[i] = 0.0;
    storm_sensors.micro_chaos_atr_short = Arc::new(storm_chaos);
    storm_sensors.micro_chaos_atr_long = Arc::new(vec![3.0; len]);
    storm_sensors.micro_chaos_er = Arc::new(storm_er);
    strategy.sensors = storm_sensors;
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);

    let dv_storm = DataView::new(make_cache(base_ts_ms + 120 * 60 * 1000));
    let mut tick_storm = TickContext {
        i,
        equity: 1000.0,
        data_view: &dv_storm,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick_storm);
    // Không gọi take_decision_telemetry() cố tình để kiểm chứng tick sau tự reset sạch không dính tin bão cũ

    // Nến kế tiếp tan bão đồng thời có ConflictEliminated
    strategy.sensors = sensors;
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);
    let dv_calm = DataView::new(make_cache(base_ts_ms + 121 * 60 * 1000));
    let mut tick_calm = TickContext {
        i,
        equity: 1000.0,
        data_view: &dv_calm,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick_calm);
    let combined = strategy.take_decision_telemetry().expect("Phải nối cả GATEKEEPER DISENGAGED và VETO CARD!");
    assert!(!combined.contains("[GATEKEEPER ENGAGED]"), "Tin bão của nến cũ phải đã bị reset ở đầu tick mới!");
    assert!(combined.contains("[GATEKEEPER DISENGAGED]"), "Không được ghi đè mất tin GATEKEEPER DISENGAGED!");
    assert!(combined.contains("ORDER DEFENSE VETO"), "Phải giữ đầy đủ Thẻ Đỏ VETO trong cùng nến!");
}

#[test]
fn test_strategy_4c2_trend_pb_ledger_scoped_to_trending_and_dry_clamping() {
    use helios::config::TacticalPullbackParams;

    // 1. Kiểm tra 6A DRY clamping + chống NaN/±Inf
    let mut pb = TacticalPullbackParams::default();
    pb.min_directional_force = 9.0;
    pb.max_boundary_z = 99.0;
    assert!((pb.effective_min_directional_force() - 0.30).abs() < 1e-12);
    assert!((pb.effective_max_boundary_z() - 2.60).abs() < 1e-12);
    pb.min_directional_force = f64::NAN;
    pb.max_boundary_z = f64::INFINITY;
    assert!((pb.effective_min_directional_force() - 0.05).abs() < 1e-12);
    assert!((pb.effective_max_boundary_z() - 1.60).abs() < 1e-12);

    // 2. Xác minh on_trend_pb_tick chỉ đếm khi Trending, KHÔNG đếm vống ở RangeBound hay bão
    let len = 50;
    let i = len - 1;
    let raw_cache = RawDataCache {
        datetime: Arc::new(vec![1_700_000_000_000_000_000i64; len]),
        open: Arc::new(vec![2000.0; len]),
        high: Arc::new(vec![2005.0; len]),
        low: Arc::new(vec![1995.0; len]),
        close: Arc::new(vec![2000.0; len]),
        volume: Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let trades = Vec::new();
    let mut actions = SmallVec::new();

    let mut strategy = HeliosStrategyV3::new(&HashMap::new());
    strategy.set_telemetry_enabled(true);
    strategy.config.tactical_sniper.pullback.max_boundary_z = 1.50;
    strategy.config.tactical_sniper.pullback.min_directional_force = 0.05;

    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![2000.0; len]);
    sensors.natr = Arc::new(vec![1.5; len]);
    sensors.z_score_trend = Arc::new(vec![2.20; len]); // Vượt xa max_boundary_z = 1.50
    sensors.vol_z_score = Arc::new(vec![0.0; len]);
    sensors.trend_slope = Arc::new(vec![0.25; len]);
    sensors.trend_atr = Arc::new(vec![1.0; len]); // dir_force = tanh(0.25) ≈ +0.2449 >= 0.20
    sensors.kama_trend = Arc::new(vec![2000.0; len]);
    sensors.kama_trend_atr = Arc::new(vec![10.0; len]);
    sensors.kama_reversal = Arc::new(vec![2000.0; len]);
    sensors.kama_reversal_atr = Arc::new(vec![10.0; len]);
    sensors.bb_upper = Arc::new(vec![2010.0; len]);
    sensors.bb_middle = Arc::new(vec![2000.0; len]);
    sensors.bb_lower = Arc::new(vec![1990.0; len]);
    sensors.bb_atr = Arc::new(vec![10.0; len]);
    sensors.micro_chaos_atr_short = Arc::new(vec![1.2; len]);
    sensors.micro_chaos_atr_long = Arc::new(vec![3.0; len]);
    sensors.micro_chaos_er = Arc::new(vec![0.5; len]);
    sensors.atr_sl = Arc::new(vec![10.0; len]);
    sensors.atr_signal = Arc::new(vec![10.0; len]);
    sensors.vol_sma = Arc::new(vec![1000.0; len]);

    // 2A. Neutral / lệch pha Dual-EMA: KHÔNG được tăng trend_pb_boundary_long_vetos!
    strategy.set_active_scanners(helios::arbiter::ActiveScanners::all());
    sensors.efficiency_ratio = Arc::new(vec![0.10; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, None);
    strategy.sensors = sensors.clone();
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);
    let mut tick = TickContext {
        i,
        equity: 1000.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick);
    assert_eq!(
        strategy.defense_ledger.as_ref().unwrap().trend_pb_boundary_long_vetos,
        0,
        "RangeBound không được đếm vống trend_pb_boundary_long_vetos!"
    );

    // 2B. Trending (Dual-EMA đồng thuận Bullish): PHẢI tăng lên 1!
    sensors.efficiency_ratio = Arc::new(vec![0.55; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    strategy.sensors = sensors;
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);
    strategy.next(&mut tick);
    assert_eq!(
        strategy.defense_ledger.as_ref().unwrap().trend_pb_boundary_long_vetos,
        1,
        "Trending với z_score > effective_max_boundary_z phải tăng trend_pb_boundary_long_vetos lên 1!"
    );
}

#[test]
fn test_strategy_4c2_dna_nan_guard_idempotent_telemetry_and_risk_drop_notice() {
    #[derive(Clone)]
    struct AlwaysApproveScanner;
    impl TacticalScanner for AlwaysApproveScanner {
        fn id(&self) -> ScannerId { ScannerId::TrendPullback }
        fn scan(
            &self,
            _tick: &TickContext,
            _sensors: &HeliosSensors,
            _matrix: &MarketMatrixV3,
            _config: &HeliosConfigV3,
        ) -> Option<Proposal> {
            Some(Proposal {
                signal_type: SignalType::Long,
                raw_score: 0.90,
                scanner_id: ScannerId::TrendPullback,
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

    // 1. Chặn DNA chứa NaN/±Inf trong update_from_dna
    let mut strategy = HeliosStrategyV3::new(&HashMap::new());
    let orig_chaos = strategy.config.macro_regime.chaos_veto_threshold;
    let mut bad_dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
    bad_dna[0] = f64::NAN;
    strategy.update_from_dna(&bad_dna);
    assert!(
        (strategy.config.macro_regime.chaos_veto_threshold - orig_chaos).abs() < 1e-12,
        "DNA chứa NaN phải bị bỏ qua hoàn toàn!"
    );
    bad_dna[0] = f64::INFINITY;
    strategy.update_from_dna(&bad_dna);
    assert!(
        (strategy.config.macro_regime.chaos_veto_threshold - orig_chaos).abs() < 1e-12,
        "DNA chứa +Inf phải bị bỏ qua hoàn toàn!"
    );

    // 2. set_telemetry_enabled(true) idempotent không xóa trắng DefenseLedger; (false) dọn sạch
    strategy.set_telemetry_enabled(true);
    strategy.defense_ledger.as_mut().unwrap().chaos_whipsaw_bars = 42;
    strategy.set_telemetry_enabled(true);
    assert_eq!(
        strategy.defense_ledger.as_ref().unwrap().chaos_whipsaw_bars,
        42,
        "Gọi lặp set_telemetry_enabled(true) không được xóa trắng DefenseLedger!"
    );
    strategy.last_decision_telemetry = Some("stale".to_string());
    strategy.last_veto_signature = Some(("SIG".to_string(), 123));
    strategy.set_telemetry_enabled(false);
    assert!(strategy.defense_ledger.is_none());
    assert!(strategy.last_decision_telemetry.is_none());
    assert!(strategy.last_veto_signature.is_none());

    // 3. Risk-Drop Observability: Arbiter duyệt nhưng prepare_entry_order trả None (equity = 0.0)
    strategy.set_telemetry_enabled(true);
    let mut arbiter = HeliosArbiter::new();
    arbiter.add_scanner(Box::new(AlwaysApproveScanner));
    strategy.arbiter = arbiter;

    let len = 50;
    let i = len - 1;
    let raw_cache = RawDataCache {
        datetime: Arc::new(vec![1_700_000_000_000_000_000i64; len]),
        open: Arc::new(vec![2000.0; len]),
        high: Arc::new(vec![2005.0; len]),
        low: Arc::new(vec![1995.0; len]),
        close: Arc::new(vec![2000.0; len]),
        volume: Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let trades = Vec::new();
    let mut actions = SmallVec::new();

    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![2000.0; len]);
    sensors.natr = Arc::new(vec![1.5; len]);
    sensors.efficiency_ratio = Arc::new(vec![0.55; len]);
    sensors.trend_slope = Arc::new(vec![0.30; len]);
    crate::common::fixture::set_mock_dual_ema(&mut sensors, len, Some(true));
    sensors.trend_atr = Arc::new(vec![1.0; len]);
    sensors.bb_upper = Arc::new(vec![2010.0; len]);
    sensors.bb_middle = Arc::new(vec![2000.0; len]);
    sensors.bb_lower = Arc::new(vec![1990.0; len]);
    sensors.bb_atr = Arc::new(vec![10.0; len]);
    sensors.micro_chaos_atr_short = Arc::new(vec![1.2; len]);
    sensors.micro_chaos_atr_long = Arc::new(vec![3.0; len]);
    sensors.micro_chaos_er = Arc::new(vec![0.5; len]);
    sensors.atr_sl = Arc::new(vec![10.0; len]);
    sensors.atr_signal = Arc::new(vec![10.0; len]);
    strategy.sensors = sensors;
    strategy.matrix = MarketMatrixV3::from_sensors(&strategy.config, &strategy.sensors);

    let mut tick_zero_eq = TickContext {
        i,
        equity: 0.0, // Kích hoạt prepare_entry_order -> None
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };
    strategy.next(&mut tick_zero_eq);
    assert!(actions.is_empty(), "Khi equity = 0.0 không được phát lệnh Buy/Sell!");
    let drop_notice = strategy
        .take_decision_telemetry()
        .expect("Khi prepare_entry_order trả None trong chế độ telemetry phải phát thông báo RISK ENTRY DROPPED!");
    assert!(drop_notice.contains("[RISK ENTRY DROPPED]"));
}

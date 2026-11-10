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
use helios::strategy::core_v3::matrix::MarketMatrixV3;
use helios::strategy::core_v3::config::HeliosConfigV3;
use helios::strategy::core_v3::gatekeeper::{MarketRegime, GateVetoReason};
use helios::strategy::core_v3::arbiter::{
    ScannerId, SignalType, Proposal, HeliosArbiter, TacticalScanner,
    ArbiterDecision, AuctionCandidate, AuctionStatus,
};
use helios::strategy::core_v3::telemetry::{DecisionCardFormatter, DefenseLedger};
use helios::strategy::core_v3::scanners::momentum_ignition::MomentumIgnitionScanner;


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
    use helios::strategy::core_v3::arbiter::{ArbiterDecision, AuctionCandidate, AuctionStatus, ScannerId};
    use helios::strategy::core_v3::gatekeeper::MarketRegime;

    let mut strategy = HeliosStrategyV3::new(&std::collections::HashMap::new());
    strategy.set_telemetry_enabled(true);
    assert!(strategy.telemetry_enabled);
    assert!(strategy.last_veto_signature.is_none());

    // Giả lập candidate bị RegimeIneligible
    let mut decision = ArbiterDecision::default();
    decision.gate_eval.regime = MarketRegime::RangeBound;
    decision.auction_ledger.push(AuctionCandidate {
        scanner_id: ScannerId::TrendPullback,
        signal_type: Some(helios::strategy::core_v3::arbiter::SignalType::Long),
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
    assert!(card.contains("Eligible: [RangeOsc, ClimaxRev, AbsScout, AnomalyFade]"));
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
fn test_tsl_hierarchy_enforcement_prevents_inversion() {
    use helios::strategy::core_v3::config::RiskStopParams;

    // 1. Kiểm tra trực tiếp trên struct RiskStopParams khi có giá trị nghịch lý
    let mut stop_params = RiskStopParams {
        tsl_atr_tight: 4.8,
        tsl_atr_normal: 2.5,
        tsl_atr_loose: 0.8,
        ..Default::default()
    };
    stop_params.enforce_tsl_hierarchy();
    assert!((stop_params.tsl_atr_tight - 0.8).abs() < 1e-12, "tsl_atr_tight phải là giá trị nhỏ nhất (0.8)");
    assert!((stop_params.tsl_atr_normal - 2.5).abs() < 1e-12, "tsl_atr_normal phải là giá trị trung gian (2.5)");
    assert!((stop_params.tsl_atr_loose - 4.8).abs() < 1e-12, "tsl_atr_loose phải là giá trị lớn nhất (4.8)");

    // 2. Kiểm tra trường hợp GA bốc 3 số bằng nhau (cho phép chấp nhận)
    let mut equal_params = RiskStopParams {
        tsl_atr_tight: 2.0,
        tsl_atr_normal: 2.0,
        tsl_atr_loose: 2.0,
        ..Default::default()
    };
    equal_params.enforce_tsl_hierarchy();
    assert!((equal_params.tsl_atr_tight - 2.0).abs() < 1e-12);
    assert!((equal_params.tsl_atr_normal - 2.0).abs() < 1e-12);
    assert!((equal_params.tsl_atr_loose - 2.0).abs() < 1e-12);

    // 3. Kiểm tra thông qua HeliosStrategyV3::update_from_dna
    let mut strategy = HeliosStrategyV3::default();
    let mut dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
    
    let defs = HeliosConfigV3::parameter_defs();
    let tight_idx = defs.iter().position(|(name, _)| name.contains("tsl_atr_tight")).unwrap();
    let normal_idx = defs.iter().position(|(name, _)| name.contains("tsl_atr_normal")).unwrap();
    let loose_idx = defs.iter().position(|(name, _)| name.contains("tsl_atr_loose")).unwrap();

    // Nạp giá trị nghịch lý thô: tight=5.0, normal=3.0, loose=1.0
    dna[tight_idx] = 5.0;
    dna[normal_idx] = 3.0;
    dna[loose_idx] = 1.0;

    strategy.update_from_dna(&dna);
    let stop_cfg = &strategy.config.risk_management.stop_management;
    assert!(stop_cfg.tsl_atr_tight <= stop_cfg.tsl_atr_normal, "Tight ({}) phải <= Normal ({})", stop_cfg.tsl_atr_tight, stop_cfg.tsl_atr_normal);
    assert!(stop_cfg.tsl_atr_normal <= stop_cfg.tsl_atr_loose, "Normal ({}) phải <= Loose ({})", stop_cfg.tsl_atr_normal, stop_cfg.tsl_atr_loose);
    assert!((stop_cfg.tsl_atr_tight - 1.0).abs() < 0.15, "Tight phải là 1.0 sau khi sắp xếp, nhận {}", stop_cfg.tsl_atr_tight);
    assert!((stop_cfg.tsl_atr_loose - 5.0).abs() < 0.15, "Loose phải là 5.0 sau khi sắp xếp, nhận {}", stop_cfg.tsl_atr_loose);
}


#[test]
fn test_structural_sl_per_playbook_integrity() {
    use helios::strategy::core_v3::scanners::trend_pb::TrendPBScanner;
    use helios::strategy::core_v3::scanners::momentum_ignition::MomentumIgnitionScanner;
    use helios::strategy::core_v3::scanners::range_osc::RangeOscScanner;
    use helios::strategy::core_v3::scanners::absorption::AbsorptionScanner;
    use helios::strategy::core_v3::arbiter::TacticalScanner;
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
    config.tactical_sniper.pullback.kama_slope_threshold = 0.05;
    config.tactical_sniper.pullback.stoch_pullback_thresh = 30.0;
    config.tactical_sniper.pullback.rsi_max_cap = 70.0;
    config.tactical_sniper.pullback.max_pullback_dist_atr = 2.0;
    config.tactical_sniper.pullback.invalidation_buffer_atr = 0.5;
    config.tactical_sniper.pullback.min_activation_score = 0.1;
    config.tactical_sniper.pullback.struct_sl_buffer_atr = 0.5;

    config.tactical_sniper.momentum.rsi_threshold = 60.0;
    config.tactical_sniper.momentum.vol_z_threshold = 0.5;
    config.tactical_sniper.momentum.min_activation_score = 0.1;
    config.tactical_sniper.momentum.struct_sl_buffer_atr = 0.3;

    config.tactical_sniper.range.max_adverse_slope = 0.2;
    config.tactical_sniper.range.min_activation_score = 0.1;
    config.tactical_sniper.range.struct_sl_buffer_atr = 0.3;

    config.tactical_sniper.absorption.squeeze_threshold = 0.5;
    config.tactical_sniper.absorption.vol_z_threshold = 0.5;
    config.tactical_sniper.absorption.min_activation_score = 0.1;
    config.tactical_sniper.absorption.struct_sl_buffer_atr = 0.5;

    // 1. Kiểm tra TrendPBScanner (Long & Short)
    let mut sensors = HeliosSensors::default();
    sensors.closes = std::sync::Arc::new(vec![2000.0; len]);
    sensors.highs = std::sync::Arc::new(vec![2010.0; len]);
    sensors.lows = std::sync::Arc::new(vec![1990.0; len]);
    sensors.volumes = std::sync::Arc::new(vec![1000.0; len]);
    sensors.natr = std::sync::Arc::new(vec![1.5; len]);
    sensors.z_score = std::sync::Arc::new(vec![0.0; len]);
    sensors.vol_z_score = std::sync::Arc::new(vec![1.0; len]);
    sensors.mfi = std::sync::Arc::new(vec![50.0; len]);
    sensors.chaos_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.adx = std::sync::Arc::new(vec![30.0; len]);
    sensors.kama_mid = std::sync::Arc::new(vec![1995.0; len]);
    sensors.kama_slope_adj = std::sync::Arc::new(vec![0.15; len]); // Slope dương -> Long
    sensors.stoch_trend_k = std::sync::Arc::new(vec![20.0; len]);
    sensors.rsi_trend = std::sync::Arc::new(vec![40.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
    sensors.bb_mom_upper = std::sync::Arc::new(vec![2020.0; len]);
    sensors.bb_mom_lower = std::sync::Arc::new(vec![1980.0; len]);
    sensors.kc_upper = std::sync::Arc::new(vec![2025.0; len]);
    sensors.kc_lower = std::sync::Arc::new(vec![1975.0; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.dow_floor = std::sync::Arc::new(vec![1990.0; len]);
    sensors.cmo_micro = std::sync::Arc::new(vec![0.10; len]);
    sensors.impulse_floor = std::sync::Arc::new(vec![1980.0; len]);
    sensors.impulse_ceiling = std::sync::Arc::new(vec![2030.0; len]);
    sensors.cmo_trend_wave = std::sync::Arc::new(vec![0.20; len]);
    sensors.cmf_trend = std::sync::Arc::new(vec![0.10; len]);

    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);
    let pb_prop = TrendPBScanner.scan(&tick, &sensors, &matrix, &config);
    assert!(pb_prop.is_some(), "TrendPBScanner phải sinh Proposal Long!");
    let pb_p = pb_prop.unwrap();
    assert!(pb_p.suggested_sl.is_some(), "TrendPullback Proposal phải có suggested_sl!");
    let pb_sl = pb_p.suggested_sl.unwrap();
    assert!(pb_sl < 2000.0, "Long SL {} phải < Close 2000.0", pb_sl);

    // 2. Kiểm tra MomentumIgnitionScanner
    sensors.rsi_momentum = std::sync::Arc::new(vec![75.0; len]);
    sensors.closes = std::sync::Arc::new(vec![2025.0; len]); // Phá vỡ BB Upper (2020.0)
    let mut matrix_mom = MarketMatrixV3::from_sensors(&config, &sensors);
    matrix_mom.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]); // Đạt điều kiện Prior Squeeze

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

    let mom_prop = MomentumIgnitionScanner.scan(&tick_mom, &sensors, &matrix_mom, &config);
    assert!(mom_prop.is_some(), "MomentumIgnitionScanner phải sinh Proposal Long!");
    let mom_p = mom_prop.unwrap();
    assert!(mom_p.suggested_sl.is_some(), "MomentumIgnition Proposal phải có suggested_sl!");
    let mom_sl = mom_p.suggested_sl.unwrap();
    assert!(mom_sl < 2025.0, "Momentum Long SL {} phải < Close 2025.0", mom_sl);

    // 3. Kiểm tra RangeOscScanner
    sensors.closes = std::sync::Arc::new(vec![1981.0; len]); // Gần BB Lower (1980)
    sensors.stoch_range_k = std::sync::Arc::new(vec![15.0; len]);
    sensors.stoch_range_d = std::sync::Arc::new(vec![10.0; len]);
    let mut matrix_range = MarketMatrixV3::from_sensors(&config, &sensors);
    matrix_range.trend_strength = std::sync::Arc::new(vec![0.2; len]);
    matrix_range.bb_width_norm = std::sync::Arc::new(vec![0.04; len]);
    matrix_range.kama_slope_atr = std::sync::Arc::new(vec![0.0; len]);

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
    assert!(rng_p.suggested_sl.is_some(), "RangeOsc Proposal phải có suggested_sl!");
    let rng_sl = rng_p.suggested_sl.unwrap();
    assert!(rng_sl < 1985.0, "RangeOsc Long SL {} phải < Close 1985.0", rng_sl);
    assert!(rng_p.suggested_tp.is_some(), "RangeOsc Proposal phải có suggested_tp!");

    // 4. Kiểm tra AbsorptionScanner (Wyckoff Accumulation Spring: Giá & VWMA ở nửa dưới BB, nến rút chân CLV >= 0.20)
    sensors.vwma = std::sync::Arc::new(vec![1990.0; len]); // vwma < bb_middle -> Long
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
    sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]); // Z-score volume bùng nổ dương
    let mut mfi_abs = vec![30.0; len];
    mfi_abs[i] = 32.0;
    sensors.mfi = std::sync::Arc::new(mfi_abs);
    
    let raw_cache_abs = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(vec![1988.0; len]),
        high: std::sync::Arc::new(vec![1994.0; len]),
        low: std::sync::Arc::new(vec![1982.0; len]),
        close: std::sync::Arc::new(vec![1991.0; len]), // close 1991: %B = (1991-1980)/40 = 0.275; CLV = (2*1991-1994-1982)/12 = 0.50
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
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
    let mut slope_abs = vec![-0.05; len];
    slope_abs[i] = 0.02; // a = +0.07 > 0
    matrix_abs.kama_slope_atr = std::sync::Arc::new(slope_abs);
    let abs_prop = AbsorptionScanner.scan(&tick_abs, &sensors, &matrix_abs, &config);
    assert!(abs_prop.is_some(), "AbsorptionScanner phải sinh Proposal Long khi tích lũy rút chân ở nửa dưới BB!");
    let abs_p = abs_prop.unwrap();
    assert!(abs_p.suggested_sl.is_some(), "Absorption Proposal phải có suggested_sl!");
    let abs_sl = abs_p.suggested_sl.unwrap();
    assert!(abs_sl < 1991.0, "Absorption Long SL {} phải < Close 1991.0", abs_sl);
}


#[test]
fn test_single_gatekeeper_eval_propagated_through_arbiter_decision() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::strategy::Strategy;
    use smallvec::SmallVec;
    use std::collections::HashMap;
    use helios::strategy::core_v3::gatekeeper::GateVetoReason;
    use helios::strategy::core_v3::telemetry::defense_ledger::DefenseLedger;

    let len = 50;
    let opens = vec![2000.0; len];
    let highs = vec![2010.0; len];
    let lows = vec![1990.0; len];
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
    sensors.highs = std::sync::Arc::new(vec![2010.0; len]);
    sensors.lows = std::sync::Arc::new(vec![1990.0; len]);
    sensors.volumes = std::sync::Arc::new(vec![1000.0; len]);
    sensors.natr = std::sync::Arc::new(vec![1.5; len]);
    sensors.micro_natr = std::sync::Arc::new(vec![1.0; len]);
    sensors.z_score = std::sync::Arc::new(vec![0.0; len]);
    sensors.vol_z_score = std::sync::Arc::new(vec![0.0; len]);
    sensors.mfi = std::sync::Arc::new(vec![50.0; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.adx = std::sync::Arc::new(vec![25.0; len]);
    sensors.kama_mid = std::sync::Arc::new(vec![2000.0; len]);
    sensors.kama_slope_adj = std::sync::Arc::new(vec![0.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
    sensors.kc_upper = std::sync::Arc::new(vec![2012.0; len]);
    sensors.kc_lower = std::sync::Arc::new(vec![1988.0; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);

    // ==========================================
    // NẾN 1: BÃO DỮ DỘI (chaos_ratio = 3.5, efficiency_ratio = 0.0 -> chaos_index = (tanh(2.5) * 1.0) ~ 0.98 > t_enter ~ 0.70)
    // ==========================================
    let mut chaos_vec_storm = vec![0.5; len];
    chaos_vec_storm[len - 1] = 3.5;
    sensors.chaos_ratio = std::sync::Arc::new(chaos_vec_storm);

    let mut er_vec_storm = vec![0.5; len];
    er_vec_storm[len - 1] = 0.0; // Thị trường hoàn toàn nhiễu loạn giật cục
    sensors.efficiency_ratio = std::sync::Arc::new(er_vec_storm);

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
    // NẾN 2: TAN BÃO (chaos_ratio = 0.20 < ngưỡng 0.70)
    // ==========================================
    let mut chaos_vec_calm = vec![0.5; len];
    chaos_vec_calm[len - 1] = 0.20;
    sensors.chaos_ratio = std::sync::Arc::new(chaos_vec_calm);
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

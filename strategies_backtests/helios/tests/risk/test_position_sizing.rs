// strategies_backtests/helios/tests/risk/test_position_sizing.rs
#![allow(unused_imports, dead_code)]

use std::collections::HashMap;
use std::sync::Arc;
use smallvec::SmallVec;

use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::strategy::TickContext;

use helios::arbiter::{ArbiterDecision, AuctionCandidate, AuctionStatus, Proposal, ScannerId, SignalType};
use helios::config::{HeliosConfigV3, RiskBaseParams, RiskStopParams};
use helios::matrix::MarketMatrixV3;
use helios::risk::{
    EntryPreparationResult, EntryRejectReason, InitialSlVetoReason, RiskManager, SizingResult,
    SlValidationResult,
};
use helios::strategy::sensors::HeliosSensors;
use helios::telemetry::DecisionCardFormatter;

fn base_risk(lev: f64, mmr: f64) -> RiskBaseParams {
    RiskBaseParams {
        risk_per_trade_pct: 0.015,
        max_margin_pct: 0.25,
        leverage: lev,
        min_order_usd: 21.0,
        taker_fee_rate: 0.0004,
        slippage_allowance_pct: 0.0002,
        live_spread_pct: 0.0,
        exchange_min_sl_pct: 0.0,
        maintenance_margin_rate: mmr,
        liquidation_buffer_ratio: 0.15,
        max_notional_usd: 0.0,
        max_effective_leverage: 0.0,
        sl_floor_atr_mult: 1.0,
        sl_floor_friction_mult: 2.5,
        sl_ceiling_atr_mult: 4.5,
        max_sl_price_pct: 0.06,
    }
}

#[test]
fn test_resolve_effective_mmr_multi_market() {
    // 1. Tôn trọng 100% giá trị MMR tường minh
    assert_eq!(RiskManager::resolve_effective_mmr(0.025, 40.0), 0.0250);
    assert_eq!(RiskManager::resolve_effective_mmr(0.004, 100.0), 0.0040);

    // 2. Spot / Cổ phiếu 1x không có thanh lý cưỡng bức
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 1.0), 0.0);

    // 3. Crypto Binance Futures Tier 1 (2x..125x)
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 125.0), 0.0040);
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 100.0), 0.0050);
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 50.0), 0.0065);
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 20.0), 0.0100);
    assert_eq!(RiskManager::resolve_effective_mmr(f64::NAN, 100.0), 0.0050);
    assert_eq!(RiskManager::resolve_effective_mmr(-1.0, 100.0), 0.0050);

    // 4. Forex / CFD (200x..2000x): Stop-Out 50% -> 0.50 / leverage
    assert!((RiskManager::resolve_effective_mmr(0.0, 500.0) - 0.0010).abs() < 1e-12);
    assert!((RiskManager::resolve_effective_mmr(0.0, 2000.0) - 0.00025).abs() < 1e-12);
}

#[test]
fn test_effective_friction_and_min_sl_dist_single_source() {
    let mut rb = base_risk(20.0, 0.01);
    // 2 * 0.0004 + max(0.0002, 0.0) = 0.0010 (0.10%)
    assert!((RiskManager::effective_friction(&rb) - 0.0010).abs() < 1e-12);
    assert!((RiskManager::min_sl_dist_pct(&rb) - 0.0010).abs() < 1e-12);

    // Live spread > slippage -> ưu tiên live_spread
    rb.live_spread_pct = 0.0007;
    assert!((RiskManager::effective_friction(&rb) - 0.0015).abs() < 1e-12);
    assert!((RiskManager::min_sl_dist_pct(&rb) - 0.0015).abs() < 1e-12);

    // Exchange Stop Level > friction -> nâng sàn SL tối thiểu
    rb.exchange_min_sl_pct = 0.0025;
    assert!((RiskManager::min_sl_dist_pct(&rb) - 0.0025).abs() < 1e-12);

    // Sàn 0 phí + 0 spread + 0 stop level -> rơi về epsilon tối thiểu 1e-6 (không dùng 0.0015)
    rb.taker_fee_rate = 0.0;
    rb.slippage_allowance_pct = 0.0;
    rb.live_spread_pct = 0.0;
    rb.exchange_min_sl_pct = 0.0;
    assert!((RiskManager::min_sl_dist_pct(&rb) - 1e-6).abs() < 1e-12);
}

#[test]
fn test_validate_structural_sl_approves_100x_btc_and_500x_forex() {
    // 1. BTC 100x Tier 1 (MMR 0.40%, friction 0.10% -> safe_liq = 0.425%):
    //    SL cách 0.15% giá (> min_sl 0.10% và < safe_liq 0.425%) PHẢI được duyệt!
    let btc_rb = base_risk(100.0, 0.0040);
    let entry_btc = 60_000.0;
    let sl_btc = entry_btc * (1.0 - 0.0015);
    assert_eq!(
        RiskManager::validate_structural_sl(true, entry_btc, sl_btc, &btc_rb),
        SlValidationResult::Acceptable
    );

    // 2. Forex 500x (MMR tự nội suy 0.10%, 0 fee, spread 0.01%):
    //    raw_liq = 0.0020 - 0.0010 - 0.0001 = 0.0009; safe_liq = 0.000765 (0.0765% giá)
    let mut fx_rb = base_risk(500.0, 0.0);
    fx_rb.taker_fee_rate = 0.0;
    fx_rb.slippage_allowance_pct = 0.0;
    fx_rb.live_spread_pct = 0.0001;
    fx_rb.min_order_usd = 0.0;
    let safe_fx = RiskManager::calculate_safe_sl_distance(&fx_rb).expect("Forex 500x phải có safe_liq");
    assert!((safe_fx - 0.000765).abs() < 1e-9);

    let sl_fx = 1.1000 * (1.0 - 0.0004); // SL cách 0.04% (< 0.15% cứng cũ!) -> Acceptable!
    assert_eq!(
        RiskManager::validate_structural_sl(true, 1.1000, sl_fx, &fx_rb),
        SlValidationResult::Acceptable
    );

    // 3. Forex 2000x (0 fee, spread 0.005% -> raw_liq = 0.0005 - 0.00025 - 0.00005 = 0.0002; safe_liq = 0.00017 > min_sl 0.00005)
    let mut fx_2000 = fx_rb.clone();
    fx_2000.leverage = 2000.0;
    fx_2000.live_spread_pct = 0.00005;
    let safe_2000 = RiskManager::calculate_safe_sl_distance(&fx_2000).expect("Forex 2000x spread thấp phải hợp lệ");
    assert!((safe_2000 - 0.00017).abs() < 1e-9);
}

#[test]
fn test_liquidation_guard_kamikaze_and_altcoin_high_mmr() {
    let rb_100x_high_mmr = base_risk(100.0, 0.010);
    assert!(RiskManager::calculate_safe_sl_distance(&rb_100x_high_mmr).is_none());

    let res = RiskManager::validate_structural_sl(true, 2000.0, 1998.0, &rb_100x_high_mmr);
    assert!(matches!(res, SlValidationResult::LiquidationRiskVeto { safe_liq_dist_pct, .. } if safe_liq_dist_pct == 0.0));

    let rb_40x_alt = base_risk(40.0, 0.025);
    assert!(RiskManager::calculate_safe_sl_distance(&rb_40x_alt).is_none());
    assert!(!RiskManager::is_structural_sl_acceptable(true, 2000.0, 1996.0, &rb_40x_alt));
}

#[test]
fn test_validate_structural_sl_directional_and_inverted() {
    let rb = base_risk(20.0, 0.01);
    let price = 100.0;

    assert_eq!(RiskManager::validate_structural_sl(true, price, 105.0, &rb), SlValidationResult::InvertedPrice);
    assert_eq!(RiskManager::validate_structural_sl(true, price, 100.0, &rb), SlValidationResult::InvertedPrice);
    assert_eq!(RiskManager::validate_structural_sl(true, price, 99.0, &rb), SlValidationResult::Acceptable);

    assert_eq!(RiskManager::validate_structural_sl(false, price, 95.0, &rb), SlValidationResult::InvertedPrice);
    assert_eq!(RiskManager::validate_structural_sl(false, price, 100.0, &rb), SlValidationResult::InvertedPrice);
    assert_eq!(RiskManager::validate_structural_sl(false, price, 101.0, &rb), SlValidationResult::Acceptable);

    assert_eq!(RiskManager::validate_structural_sl(true, 0.0, 99.0, &rb), SlValidationResult::InvalidPrice);
    assert_eq!(RiskManager::validate_structural_sl(true, price, f64::NAN, &rb), SlValidationResult::InvalidPrice);
}

#[test]
fn test_initial_sl_resolver_floor_ceiling_chasing_and_micro_token() {
    use ferro_trade::optimizer::{DnaMappable, ParamDefinition};

    let rb = base_risk(20.0, 0.01);
    let stop_cfg = RiskStopParams::default();
    assert!((stop_cfg.sl_atr_floor_mult - 1.80).abs() < 1e-12);
    assert!((stop_cfg.sl_buffer_atr - 0.0).abs() < 1e-12);
    assert!((stop_cfg.max_stagnant_hold_mins - 0.0).abs() < 1e-12);

    // Xác minh RiskBaseParams 100% Non-DNA và RiskStopParams đúng 3 gen bước chuẩn
    assert_eq!(RiskBaseParams::DNA_WIDTH, 0);
    assert_eq!(RiskStopParams::DNA_WIDTH, 3);
    let stop_defs = RiskStopParams::parameter_defs();
    assert!(!stop_defs.iter().any(|(k, _)| k == "sl_buffer_atr"));
    assert!(!stop_defs.iter().any(|(k, _)| k == "max_stagnant_hold_mins"));
    for (name, exp_min, exp_max, exp_step) in [
        ("sl_atr_floor_mult", 1.20, 2.80, 0.20),
        ("arm_atr", 0.60, 2.00, 0.10),
        ("trail_ratio", 0.30, 0.75, 0.05),
    ] {
        let def = stop_defs.iter().find(|(k, _)| k == name).unwrap();
        match &def.1 {
            ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12);
                assert!((*max - exp_max).abs() < 1e-12);
                assert!((step.unwrap() - exp_step).abs() < 1e-12);
            }
            _ => panic!("{} phải là ParamDefinition::Range", name),
        }
    }

    let entry = 100.0;
    // atr_pct = 0.50%, floor_atr_mult = 1.80.max(1.0) = 1.80 -> SL_Floor = 0.90% (99.10)
    // SL_Ceiling = min(4.5 * 0.50%, 6.0%, 3.315%) = 2.25% (97.75)
    let atr_sl = 0.50;

    // 1. Anchor hợp lệ trong [SL_Floor, SL_Ceiling]: anchor = 99.0 (1.0%), sl_buffer_atr = 0.0 -> SL = 99.0
    let ok = RiskManager::resolve_initial_sl(true, entry, atr_sl, Some(99.0), &rb, &stop_cfg)
        .expect("Anchor hợp lệ phải được duyệt");
    assert!(!ok.was_widened_to_floor);
    assert!((ok.sl_price - 99.0).abs() < 1e-12);

    // 2. Anchor quá sát (< SL_Floor 0.90%): anchor = 99.50 (0.50%) -> nới lên 99.10 (was_widened_to_floor = true)
    let widened = RiskManager::resolve_initial_sl(true, entry, atr_sl, Some(99.50), &rb, &stop_cfg)
        .expect("SL hẹp phải được nới ra SL_Floor");
    assert!(widened.was_widened_to_floor);
    assert!((widened.sl_price - 99.10).abs() < 1e-12);

    // 2b. Khi stop_cfg.sl_atr_floor_mult = 2.40 -> floor_atr_mult = 2.40 -> SL_Floor = 1.20% (98.80)
    let mut wide_floor_cfg = stop_cfg.clone();
    wide_floor_cfg.sl_atr_floor_mult = 2.40;
    let widened_24 = RiskManager::resolve_initial_sl(true, entry, atr_sl, Some(99.0), &rb, &wide_floor_cfg)
        .expect("sl_atr_floor_mult = 2.40 phải nới 1.0% lên 1.20%");
    assert!(widened_24.was_widened_to_floor);
    assert!((widened_24.sl_price - 98.80).abs() < 1e-12);

    // 3. Không cắt cụt SL vượt trần đuổi giá (> SL_Ceiling 2.25% và < safe_liq 3.315%) -> ChasingExceedsCeiling
    let chase = RiskManager::resolve_initial_sl(true, entry, atr_sl, Some(97.5), &rb, &stop_cfg);
    assert!(matches!(chase, Err(InitialSlVetoReason::ChasingExceedsCeiling { .. })));

    // 4. Vượt safe_liq_dist (3.315% tại 20x) -> LiquidationRisk (dù max_sl_price_pct = 0.06)
    let liq = RiskManager::resolve_initial_sl(true, entry, atr_sl, Some(96.0), &rb, &stop_cfg);
    assert!(matches!(liq, Err(InitialSlVetoReason::LiquidationRisk { .. })));

    // 4b. Ở 5x (safe_liq_dist ~ 16.065% > 0.06), max_sl_price_pct = 0.06 kẹp trần ở 6% còn 4.5x ATR cho phép khi ATR lớn
    let rb_5x = base_risk(5.0, 0.01);
    let res_5x = RiskManager::resolve_initial_sl(true, entry, 2.0, Some(94.5), &rb_5x, &stop_cfg)
        .expect("5x SL 5.5% (< 6% và < 4.5*2%=9%) phải được duyệt");
    assert!((res_5x.ceiling_dist_pct - 0.06).abs() < 1e-12);
    let chase_5x = RiskManager::resolve_initial_sl(true, entry, 2.0, Some(93.5), &rb_5x, &stop_cfg);
    assert!(matches!(chase_5x, Err(InitialSlVetoReason::ChasingExceedsCeiling { .. })));

    // 5. Anchor sai phía (Long: anchor > entry, Short: anchor < entry) -> InvalidPriceOrAnchor
    assert_eq!(
        RiskManager::resolve_initial_sl(true, entry, atr_sl, Some(100.5), &rb, &stop_cfg),
        Err(InitialSlVetoReason::InvalidPriceOrAnchor)
    );
    assert_eq!(
        RiskManager::resolve_initial_sl(false, entry, atr_sl, Some(99.5), &rb, &stop_cfg),
        Err(InitialSlVetoReason::InvalidPriceOrAnchor)
    );
    assert_eq!(
        RiskManager::resolve_initial_sl(true, entry, 0.0, Some(99.0), &rb, &stop_cfg),
        Err(InitialSlVetoReason::InvalidPriceOrAnchor)
    );

    // 6. Bão nhỏ làm SL_Floor (2.5x friction = 0.25%) > SL_Ceiling (4.5 * 0.04% = 0.18%) -> StormFloorExceedsCeiling
    let storm = RiskManager::resolve_initial_sl(true, entry, 0.04, Some(99.85), &rb, &stop_cfg);
    assert!(matches!(storm, Err(InitialSlVetoReason::StormFloorExceedsCeiling { .. })));

    // 7. sl_anchor = None -> fallback base_sl_atr * atr_sl (2.0 * 0.50 = 1.00 -> SL = 99.0)
    let fallback = RiskManager::resolve_initial_sl(true, entry, atr_sl, None, &rb, &stop_cfg)
        .expect("Fallback None phải dùng base_sl_atr * atr_sl");
    assert!((fallback.sl_price - 99.0).abs() < 1e-12);

    // 8. Token mệnh giá siêu nhỏ ($0.000010) giữ độ chính xác 1e-12 (atr_pct=1%, floor=1.8% -> 0.00000982; anchor=0.0000098 -> 2.0%)
    let micro_price = 0.000010;
    let micro_res = RiskManager::resolve_initial_sl(
        true,
        micro_price,
        0.0000001,
        Some(0.0000098),
        &rb,
        &stop_cfg,
    )
    .expect("Token sub-cent phải hoạt động chính xác");
    assert!((micro_res.sl_price - 0.0000098).abs() < 1e-12);
}

#[test]
fn test_equity_risk_parity_sizing_below_min_notional_and_fail_closed() {
    let equity = 1000.0;
    let price = 100.0;

    // 1. Mặc định M1: risk_per_trade_pct = 0.015, max_margin_pct = 0.10, maintenance_margin_rate = 0.0
    let default_rb = RiskBaseParams::default();
    assert!((default_rb.risk_per_trade_pct - 0.015).abs() < 1e-12);
    assert!((default_rb.max_margin_pct - 0.10).abs() < 1e-12);
    assert_eq!(default_rb.maintenance_margin_rate, 0.0);

    // 2. Equity Risk-Parity: equity=$1000, risk=1.5% ($15), SL=2.0%, friction=0.1% -> total=2.1%
    //    target_notional = $15 / 0.021 = $714.285714 (< max_margin $2000) -> size = 714.285714 / 20000
    let res_wide = RiskManager::calculate_position_size(equity, price, 98.0, &default_rb);
    match res_wide {
        SizingResult::Sized {
            size_fraction,
            target_notional,
            was_capped_by_margin,
        } => {
            assert!(!was_capped_by_margin);
            let actual_loss = target_notional * (0.02 + 0.001);
            assert!((actual_loss - 15.0).abs() < 1e-9, "Lỗ chuẩn tại SL+friction phải đúng $15 (1.5% ví), nhận {}", actual_loss);
            assert!((size_fraction - target_notional / (equity * default_rb.leverage)).abs() < 1e-12);
        }
        other => panic!("Kỳ vọng Sized cho SL 2%, nhận {:?}", other),
    }

    // 3. Cầu chì max_margin_pct kẹp trần cho SL hẹp: SL=0.4%, total=0.5% -> risk_notional=$3000 > max_margin=$2000 -> cap $2000 (0.10)
    let res_tight = RiskManager::calculate_position_size(equity, price, 99.6, &default_rb);
    assert!(matches!(
        res_tight,
        SizingResult::Sized { size_fraction, target_notional, was_capped_by_margin: true }
        if (size_fraction - 0.10).abs() < 1e-12 && (target_notional - 2000.0).abs() < 1e-9
    ));

    // 4. BelowMinNotional: ví nhỏ $60, risk 1.5% ($0.90), SL=5.0%, total=5.1% -> notional=$17.65 < $21.0 -> KHÔNG upsize!
    let res_small = RiskManager::calculate_position_size(60.0, price, 95.0, &default_rb);
    assert!(matches!(
        res_small,
        SizingResult::Rejected(EntryRejectReason::BelowMinNotional { target_notional, min_order_usd })
        if target_notional < 21.0 && (min_order_usd - 21.0).abs() < 1e-12
    ));
    assert_eq!(RiskManager::calculate_dynamic_size(60.0, price, 95.0, &default_rb), 0.0);

    // 5. Spot 1x với max_margin_pct = 0.99 & risk_per_trade_pct = 0.50 -> khóa trần <= 0.99
    let mut spot_rb = base_risk(1.0, 0.0);
    spot_rb.max_margin_pct = 0.99;
    spot_rb.risk_per_trade_pct = 0.50;
    spot_rb.min_order_usd = 0.0;
    let spot_size = RiskManager::calculate_dynamic_size(1000.0, 100.0, 99.0, &spot_rb);
    assert!(spot_size <= 0.99 + 1e-12 && spot_size > 0.98);

    // 6. Forex 500x (min_order_usd = 0.0, 0 fee, spread 0.01%), SL 0.04% + risk 1.5% ($15) -> total 0.05% -> notional $30,000 -> size 0.06
    let mut fx_rb = base_risk(500.0, 0.0);
    fx_rb.taker_fee_rate = 0.0;
    fx_rb.slippage_allowance_pct = 0.0;
    fx_rb.live_spread_pct = 0.0001;
    fx_rb.min_order_usd = 0.0;
    fx_rb.max_margin_pct = 0.50;
    let fx_size = RiskManager::calculate_dynamic_size(1000.0, 1.0, 0.9996, &fx_rb);
    assert!((fx_size - 0.06).abs() < 1e-6, "Forex size phải là 0.06, nhận {}", fx_size);

    // 7. Trần max_effective_leverage & max_notional_usd
    let mut capped = base_risk(20.0, 0.01);
    capped.max_margin_pct = 0.50;
    capped.risk_per_trade_pct = 0.50;
    capped.max_effective_leverage = 2.0; // Max notional $2000 trên $1000 -> size 0.10
    assert!((RiskManager::calculate_dynamic_size(1000.0, 100.0, 99.5, &capped) - 0.10).abs() < 1e-9);
    capped.max_notional_usd = 1000.0; // Giới hạn tiếp về $1000 -> size 0.05
    assert!((RiskManager::calculate_dynamic_size(1000.0, 100.0, 99.5, &capped) - 0.05).abs() < 1e-9);

    // 8. Fail-Closed [H-V2-05]: equity/price/SL/leverage/max_margin_pct/risk_per_trade_pct bất hợp lệ -> Rejected(InvalidInputs) / 0.0
    let normal_rb = base_risk(20.0, 0.01);
    assert_eq!(RiskManager::calculate_dynamic_size(f64::NAN, price, 99.0, &normal_rb), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, f64::NAN, 99.0, &normal_rb), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, price, f64::NAN, &normal_rb), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(f64::INFINITY, price, 99.0, &normal_rb), 0.0);

    for bad_risk in [0.0, -0.01, 1.0, 1.5, f64::NAN, f64::INFINITY] {
        let mut bad_rb = normal_rb.clone();
        bad_rb.risk_per_trade_pct = bad_risk;
        assert_eq!(
            RiskManager::calculate_position_size(equity, price, 99.0, &bad_rb),
            SizingResult::Rejected(EntryRejectReason::InvalidInputs)
        );
    }
    for bad_margin in [0.0, -0.10, 1.0, 1.5, f64::NAN, f64::INFINITY] {
        let mut bad_rb = normal_rb.clone();
        bad_rb.max_margin_pct = bad_margin;
        assert_eq!(
            RiskManager::calculate_position_size(equity, price, 99.0, &bad_rb),
            SizingResult::Rejected(EntryRejectReason::InvalidInputs)
        );
    }
    for bad_lev in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        let mut bad_rb = normal_rb.clone();
        bad_rb.leverage = bad_lev;
        assert_eq!(
            RiskManager::calculate_position_size(equity, price, 99.0, &bad_rb),
            SizingResult::Rejected(EntryRejectReason::InvalidInputs)
        );
        assert!(RiskManager::calculate_safe_sl_distance(&bad_rb).is_none());
    }
}

#[test]
fn test_prepare_entry_order_tp_a_fail_closed_and_telemetry_card_precision() {
    let len = 5;
    let micro_price = 0.000010;
    let raw_cache = RawDataCache {
        datetime: Arc::new(vec![1_700_000_000_000_000_000i64; len]),
        open: Arc::new(vec![micro_price; len]),
        high: Arc::new(vec![0.0000105; len]),
        low: Arc::new(vec![0.0000095; len]),
        close: Arc::new(vec![micro_price; len]),
        volume: Arc::new(vec![1_000_000.0; len]),
        custom_columns: HashMap::new(),
        base_bar_ns: 60_000_000_000,
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();
    let trades = Vec::new();
    let tick = TickContext {
        i: len - 1,
        equity: 100.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions,
        position: Position::default(),
    };

    let mut config = HeliosConfigV3::default();
    config.risk_management.risk_base = base_risk(20.0, 0.01);

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = Arc::new(vec![0.0000002; len]);
    sensors.natr = Arc::new(vec![0.5; len]);
    sensors.z_score_trend = Arc::new(vec![1.0; len]);
    sensors.vol_z_score = Arc::new(vec![1.5; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.2; len]);
    matrix.squeeze_intensity = Arc::new(vec![0.3; len]);

    // 1. Trường hợp chuẩn trên token $0.000010 với final_tp = None -> Approved, tp_price = None
    let decision_ok = ArbiterDecision {
        is_approved: true,
        final_signal: Some(SignalType::Long),
        winning_scanner: Some(ScannerId::MomentumIgnition),
        final_confidence: 0.85,
        final_sl: Some(0.0000098),
        final_tp: None,
        auction_ledger: vec![AuctionCandidate {
            scanner_id: ScannerId::MomentumIgnition,
            signal_type: Some(SignalType::Long),
            raw_score: 0.85,
            confidence: 0.85,
            status: AuctionStatus::Won,
            reason: "Won".to_string(),
        }],
        ..ArbiterDecision::default()
    };

    let plan = match RiskManager::prepare_entry_order(&config, &decision_ok, &tick, false) {
        EntryPreparationResult::Approved(p) => p,
        other => panic!("Lệnh hợp lệ trên token $0.000010 phải được duyệt, nhận {:?}", other),
    };
    assert!(!plan.was_sl_widened_to_floor);
    assert!((plan.initial_sl - 0.0000098).abs() < 1e-12);
    assert!(matches!(
        plan.policy,
        ferro_trade::broker::policies::RiskPolicy::FixedPrice { tp_price: None, .. }
    ));

    // Kiểm tra DecisionCard hiển thị đúng notional USD và giá sub-cent
    let card = DecisionCardFormatter::format_approved_card(
        &tick, &sensors, &matrix, plan.signal, &decision_ok,
        plan.entry_price, plan.initial_sl, plan.size_fraction, plan.leverage, None,
    );
    let expected_notional = tick.equity * plan.size_fraction * plan.leverage;
    assert!(card.contains(&format!("(${:.2})", expected_notional)));
    assert!(card.contains("Entry: 0.00001000") && card.contains("Initial SL: 0.00000980"));

    // 2. TP-A: Khi decision.final_tp = Some(tp) hợp lệ -> giữ nguyên tp_price: Some(tp) & thẻ hiển thị [Fixed TP + Trailing SL]
    let mut decision_tp = decision_ok.clone();
    decision_tp.final_tp = Some(0.0000120);
    let tp_plan = match RiskManager::prepare_entry_order(&config, &decision_tp, &tick, false) {
        EntryPreparationResult::Approved(p) => p,
        other => panic!("TP-A hợp lệ phải được duyệt, nhận {:?}", other),
    };
    assert!(matches!(
        tp_plan.policy,
        ferro_trade::broker::policies::RiskPolicy::FixedPrice {
            sl_price: Some(sl),
            tp_price: Some(tp)
        } if (sl - 0.0000098).abs() < 1e-12 && (tp - 0.0000120).abs() < 1e-12
    ));
    let tp_card = DecisionCardFormatter::format_approved_card(
        &tick, &sensors, &matrix, tp_plan.signal, &decision_tp,
        tp_plan.entry_price, tp_plan.initial_sl, tp_plan.size_fraction, tp_plan.leverage, None,
    );
    assert!(tp_card.contains("[Fixed TP + Trailing SL]"), "Thẻ TP-A phải in [Fixed TP + Trailing SL]!\n{}", tp_card);

    // 3. TP-A Fail-Closed: final_tp sai phía (Long tp <= price) hoặc NaN -> Rejected(InvalidInputs)
    for bad_tp in [0.0000100, 0.0000095, 0.0, f64::NAN] {
        let mut bad_dec = decision_ok.clone();
        bad_dec.final_tp = Some(bad_tp);
        assert!(matches!(
            RiskManager::prepare_entry_order(&config, &bad_dec, &tick, false),
            EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs)
        ));
    }

    // 4. BelowMinNotional: equity = $30, SL = 2.0% -> risk $0.45 / 2.1% = $21.43; với SL = 3.0% -> $0.45 / 3.1% = $14.52 < $21 -> BelowMinNotional
    let mut decision_wide = decision_ok.clone();
    decision_wide.final_sl = Some(0.0000097); // 3.0% (< safe_liq 3.315%)
    let mut actions_small = SmallVec::new();
    let tick_small = TickContext {
        i: len - 1,
        equity: 30.0,
        data_view: &data_view,
        indicator_manager: &indicator_manager,
        trades: &trades,
        last_closed_trade: None,
        actions: &mut actions_small,
        position: Position::default(),
    };
    assert!(matches!(
        RiskManager::prepare_entry_order(&config, &decision_wide, &tick_small, false),
        EntryPreparationResult::Rejected(EntryRejectReason::BelowMinNotional { .. })
    ));

    // 5. SL vượt safe_liq hoặc đòn bẩy Kamikaze (100x MMR 1%) -> Rejected(InvalidInputs)
    let mut decision_kamikaze = decision_ok.clone();
    decision_kamikaze.final_sl = Some(0.0000050);
    assert!(matches!(
        RiskManager::prepare_entry_order(&config, &decision_kamikaze, &tick, false),
        EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs)
    ));

    config.risk_management.risk_base.leverage = 100.0;
    assert!(matches!(
        RiskManager::prepare_entry_order(&config, &decision_ok, &tick, false),
        EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs)
    ));

    // 6. Fail-Closed [H-V2-05]: leverage <= 0 / max_margin_pct <= 0 / risk_per_trade_pct <= 0 -> Rejected(InvalidInputs)
    config.risk_management.risk_base.leverage = 0.0;
    assert!(matches!(
        RiskManager::prepare_entry_order(&config, &decision_ok, &tick, false),
        EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs)
    ));
    config.risk_management.risk_base.leverage = 20.0;
    config.risk_management.risk_base.max_margin_pct = 0.0;
    assert!(matches!(
        RiskManager::prepare_entry_order(&config, &decision_ok, &tick, false),
        EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs)
    ));
    config.risk_management.risk_base.max_margin_pct = 0.25;
    config.risk_management.risk_base.risk_per_trade_pct = 0.0;
    assert!(matches!(
        RiskManager::prepare_entry_order(&config, &decision_ok, &tick, false),
        EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs)
    ));
}

#[test]
fn test_calculate_position_size_with_atr_max_1r_1_5_atr_parity() {
    // Equity = 60 USD, Risk = 1.5% (0.90 USD), Friction = 0.10%, Entry = 100.0
    // SL cách 0.5% (sl_price = 99.5), nhưng ATR_ref = 1.0 -> 1.5 * atr_dist_pct = 1.5% > 0.5%!
    // Total risk dist = 1.5% + 0.10% = 1.60% -> Notional = 0.90 / 0.016 = 56.25 USD (không nổ lên 0.90/0.006 = 150 USD!).
    let mut rb = base_risk(50.0, 0.0065);
    rb.max_margin_pct = 0.25;
    let res = RiskManager::calculate_position_size_with_atr(60.0, 100.0, 99.5, Some(1.0), &rb);
    match res {
        SizingResult::Sized { target_notional, .. } => {
            assert!((target_notional - 56.25).abs() < 1e-6, "Expected 56.25, got {}", target_notional);
        }
        other => panic!("Expected Sized, got {:?}", other),
    }

    // Khi SL > 1.5*ATR (SL = 2.0%, 1.5*ATR = 1.5%): dùng đúng 2.0% + 0.10% = 2.10% -> Notional = 0.90 / 0.021 = 42.857 USD
    let res_wide = RiskManager::calculate_position_size_with_atr(60.0, 100.0, 98.0, Some(1.0), &rb);
    match res_wide {
        SizingResult::Sized { target_notional, .. } => {
            let exp = 0.90 / 0.021;
            assert!((target_notional - exp).abs() < 1e-6, "Expected {}, got {}", exp, target_notional);
        }
        other => panic!("Expected Sized, got {:?}", other),
    }
}

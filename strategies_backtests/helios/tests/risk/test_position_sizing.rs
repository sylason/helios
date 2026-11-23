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
use helios::config::{HeliosConfigV3, RiskBaseParams};
use helios::matrix::MarketMatrixV3;
use helios::risk::{RiskManager, SlValidationResult};
use helios::strategy::sensors::HeliosSensors;
use helios::telemetry::DecisionCardFormatter;

fn base_risk(lev: f64, mmr: f64) -> RiskBaseParams {
    RiskBaseParams {
        leverage: lev,
        maintenance_margin_rate: mmr,
        taker_fee_rate: 0.0004,
        slippage_allowance_pct: 0.0002,
        liquidation_buffer_ratio: 0.15,
        risk_per_trade_pct: 0.015,
        max_margin_pct: 0.25,
        min_order_usd: 21.0,
        live_spread_pct: 0.0,
        exchange_min_sl_pct: 0.0,
        max_notional_usd: 0.0,
        max_effective_leverage: 0.0,
        defense_scale: 1.0,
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
fn test_sanitize_structural_sl_exhaustive_including_micro_token() {
    let entry_price = 100.0;
    let min_dist = 0.002;
    let fallback_buffer = 0.50;

    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 99.0, min_dist, fallback_buffer), 99.0);
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 99.95, min_dist, fallback_buffer), 99.80);
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 100.0, min_dist, fallback_buffer), 99.50);
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 105.0, min_dist, fallback_buffer), 99.50);
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, f64::NAN, min_dist, fallback_buffer), 99.50);

    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 101.0, min_dist, fallback_buffer), 101.0);
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 100.05, min_dist, fallback_buffer), 100.20);
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 100.0, min_dist, fallback_buffer), 100.50);
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 95.0, min_dist, fallback_buffer), 100.50);

    // Token mệnh giá siêu nhỏ ($0.000010): không panic min > max hay bị ép sai sàn
    let micro_price = 0.000010;
    let micro_sl = RiskManager::sanitize_structural_sl(true, micro_price, 0.0000095, 0.001, 0.0000005);
    assert!((micro_sl - 0.0000095).abs() < 1e-12);
}

#[test]
fn test_clamp_sl_price_returns_none_on_kamikaze_and_bounds_safe() {
    // 1. 20x Crypto: safe_liq = (0.05 - 0.01 - 0.001) * 0.85 = 0.03315
    let rb = base_risk(20.0, 0.01);
    let price = 2000.0;
    let clamped = RiskManager::clamp_sl_price(price, 1800.0, true, &rb).expect("20x hợp lệ");
    let expected = price * (1.0 - 0.03315);
    assert!((clamped - expected).abs() < 1e-6);

    // Quá sát entry (< min_sl 0.10%) bị đẩy ra min_sl
    let clamped_min = RiskManager::clamp_sl_price(price, 1999.5, true, &rb).expect("20x hợp lệ");
    assert!((clamped_min - price * (1.0 - 0.0010)).abs() < 1e-6);

    // 2. Spot 1x: SL cách 10% giữ nguyên, SL > 99% bị kẹp về 99%
    let spot = base_risk(1.0, 0.0);
    assert_eq!(RiskManager::clamp_sl_price(100.0, 90.0, true, &spot), Some(90.0));
    assert!((RiskManager::clamp_sl_price(100.0, 0.5, true, &spot).unwrap() - 1.0).abs() < 1e-9);

    // 3. Kamikaze 100x MMR 1.0% -> PHẢI trả về None (không tự bịa SL!)
    let kamikaze = base_risk(100.0, 0.01);
    assert_eq!(RiskManager::clamp_sl_price(2000.0, 1998.0, true, &kamikaze), None);
}

#[test]
fn test_dynamic_risk_parity_after_friction_and_caps() {
    let equity = 1000.0;
    let price = 100.0;
    let mut rb = base_risk(20.0, 0.01);
    rb.risk_per_trade_pct = 0.02; // Rủi ro ròng mục tiêu $20 (sau phí)
    rb.max_margin_pct = 0.25;     // Tối đa 25% ký quỹ = $250 margin = $5000 notional
    rb.min_order_usd = 21.0;

    // Kịch bản A: SL cách 0.90%, friction = 0.10% -> total_risk_dist = 1.00%
    // target_notional = $20 / 0.01 = $2000 -> margin = $100 -> size_fraction = 0.10
    let size_a = RiskManager::calculate_dynamic_size(equity, price, 99.10, &rb);
    assert!((size_a - 0.10).abs() < 1e-9, "Size A phải là 0.10, nhận {}", size_a);
    let actual_loss_a = (equity * size_a * rb.leverage) * (0.009 + 0.001);
    assert!((actual_loss_a - 20.0).abs() < 1e-9);

    // Kịch bản B: live_spread tăng mạnh làm friction tăng -> size tự co lại để giữ $20 rủi ro ròng
    rb.live_spread_pct = 0.0012; // friction = 2*0.0004 + 0.0012 = 0.0020; total = 0.0110
    let size_b = RiskManager::calculate_dynamic_size(equity, price, 99.10, &rb);
    assert!(size_b < size_a);
    let actual_loss_b = (equity * size_b * rb.leverage) * (0.009 + 0.002);
    assert!((actual_loss_b - 20.0).abs() < 1e-9);

    // Kịch bản C: Spot 1x với max_margin_pct = 1.0 PHẢI bị khóa cứng <= 0.99 (tránh bug ferro_trade unit vs fraction)
    let mut spot_rb = base_risk(1.0, 0.0);
    spot_rb.max_margin_pct = 1.0;
    spot_rb.risk_per_trade_pct = 0.50;
    spot_rb.min_order_usd = 0.0;
    let spot_size = RiskManager::calculate_dynamic_size(1000.0, 100.0, 99.0, &spot_rb);
    assert!(spot_size <= 0.99 + 1e-12 && spot_size > 0.98, "Spot size phải <= 0.99, thực tế {}", spot_size);

    // Kịch bản D: Forex 500x với min_order_usd = 0.0 và SL 0.04% (không bị .max(0.001) bóp méo!)
    let mut fx_rb = base_risk(500.0, 0.0);
    fx_rb.taker_fee_rate = 0.0;
    fx_rb.slippage_allowance_pct = 0.0;
    fx_rb.live_spread_pct = 0.0001; // 0.01%
    fx_rb.min_order_usd = 0.0;
    fx_rb.max_margin_pct = 0.50;
    fx_rb.risk_per_trade_pct = 0.01; // $10 trên $1000; total = 0.04% + 0.01% = 0.05% -> notional = $20,000 -> lev eff 20x -> margin $40 (0.04)
    let fx_size = RiskManager::calculate_dynamic_size(1000.0, 1.0, 0.9996, &fx_rb);
    assert!((fx_size - 0.04).abs() < 1e-6, "Forex size phải là 0.04, nhận {}", fx_size);

    // Kịch bản E: Trần max_effective_leverage & max_notional_usd & defense_scale
    let mut capped = base_risk(20.0, 0.01);
    capped.risk_per_trade_pct = 0.05;
    capped.max_margin_pct = 0.50;
    capped.max_effective_leverage = 2.0; // Max notional $2000 trên $1000 -> size 0.10
    assert!((RiskManager::calculate_dynamic_size(1000.0, 100.0, 99.5, &capped) - 0.10).abs() < 1e-9);
    capped.max_notional_usd = 1000.0; // Giới hạn tiếp về $1000 -> size 0.05
    assert!((RiskManager::calculate_dynamic_size(1000.0, 100.0, 99.5, &capped) - 0.05).abs() < 1e-9);

    // Kịch bản F: Capital Starvation & IEEE 754 NaN/Inf resilience
    let normal_rb = base_risk(20.0, 0.01);
    assert_eq!(RiskManager::calculate_dynamic_size(10.0, price, 95.0, &normal_rb), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(f64::NAN, price, 99.0, &normal_rb), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, f64::NAN, 99.0, &normal_rb), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, price, f64::NAN, &normal_rb), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(f64::INFINITY, price, 99.0, &normal_rb), 0.0);
}

#[test]
fn test_prepare_entry_order_and_telemetry_card_precision() {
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
    sensors.z_score = Arc::new(vec![1.0; len]);
    sensors.vol_z_score = Arc::new(vec![1.5; len]);
    let mut matrix = MarketMatrixV3::default();
    matrix.chaos_index = Arc::new(vec![0.2; len]);
    matrix.squeeze_intensity = Arc::new(vec![0.3; len]);

    // 1. Trường hợp chuẩn trên token $0.000010: SL cách 2% (< safe_liq 3.315%) -> duyệt sạch, không clamp
    let decision_ok = ArbiterDecision {
        is_approved: true,
        final_signal: Some(SignalType::Long),
        winning_scanner: Some(ScannerId::TrendPullback),
        final_confidence: 0.85,
        final_sl: Some(0.0000098),
        final_tp: None,
        auction_ledger: vec![AuctionCandidate {
            scanner_id: ScannerId::TrendPullback,
            signal_type: Some(SignalType::Long),
            raw_score: 0.85,
            confidence: 0.85,
            status: AuctionStatus::Won,
            reason: "Won".to_string(),
        }],
        ..ArbiterDecision::default()
    };

    let plan = RiskManager::prepare_entry_order(&config, &decision_ok, &tick, &sensors, false)
        .expect("Lệnh hợp lệ trên token $0.000010 phải được duyệt!");
    assert!(!plan.was_sl_clamped_to_liq);
    assert!((plan.initial_sl - 0.0000098).abs() < 1e-12);

    // Kiểm tra DecisionCard hiển thị đúng notional USD (= equity * size * lev)
    let card = DecisionCardFormatter::format_approved_card(
        &tick, &sensors, &matrix, plan.signal, &decision_ok,
        plan.entry_price, plan.initial_sl, plan.size_fraction, plan.leverage, None,
    );
    let expected_notional = tick.equity * plan.size_fraction * plan.leverage;
    assert!(
        card.contains(&format!("(${:.2})", expected_notional)),
        "Thẻ telemetry phải hiển thị đúng Notional USD (${:.2}) thay vì size * price!\n{}",
        expected_notional, card
    );
    assert!(
        card.contains("Entry: 0.00001000") && card.contains("Initial SL: 0.00000980"),
        "Thẻ telemetry phải hiển thị chính xác giá sub-cent (không bị làm tròn 0.00)!\n{}",
        card
    );

    // 2. Trường hợp SL sâu vượt safe_liq -> bị kẹp về safe_liq và bật cờ was_sl_clamped_to_liq
    let mut decision_deep = decision_ok.clone();
    decision_deep.final_sl = Some(0.0000050); // cách 50%
    let clamped_plan = RiskManager::prepare_entry_order(&config, &decision_deep, &tick, &sensors, false)
        .expect("SL sâu ở tầng entry fallback vẫn được kẹp về safe_liq nếu đủ vốn");
    assert!(clamped_plan.was_sl_clamped_to_liq);
    assert!((clamped_plan.initial_sl - micro_price * (1.0 - 0.03315)).abs() < 1e-12);

    // 3. Trường hợp đòn bẩy Kamikaze (100x MMR 1%) -> prepare_entry_order trả None (veto an toàn)
    config.risk_management.risk_base.leverage = 100.0;
    assert!(RiskManager::prepare_entry_order(&config, &decision_ok, &tick, &sensors, false).is_none());
}

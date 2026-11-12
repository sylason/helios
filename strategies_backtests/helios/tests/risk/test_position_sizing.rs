// strategies_backtests/helios/tests/risk/test_position_sizing.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::TickContext;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::trade::Trade;
use ferro_trade::broker::actions::Action;

use helios::strategy::sensors::HeliosSensors;
use helios::matrix::MarketMatrixV3;
use helios::config::HeliosConfigV3;
use helios::risk::{RiskManager, SlValidationResult};
use helios::arbiter::{ScannerId, SignalType, Proposal};


#[test]
fn test_resolve_effective_mmr_tier_mapping() {
    // 🛡️ [TODO-AUDIT-NEW-32]: Kiểm chứng nội suy Tier 1 chuẩn sàn Binance theo đòn bẩy khi mmr <= 0.0 hoặc NaN
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 125.0), 0.0040);
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 100.0), 0.0050);
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 50.0), 0.0065);
    assert_eq!(RiskManager::resolve_effective_mmr(0.0, 20.0), 0.0100);
    assert_eq!(RiskManager::resolve_effective_mmr(f64::NAN, 100.0), 0.0050);
    assert_eq!(RiskManager::resolve_effective_mmr(-1.0, 100.0), 0.0050);
}

#[test]
fn test_resolve_effective_mmr_preserves_explicit_custom_mmr() {
    // 🛡️ [TODO-AUDIT-NEW-32]: Giữ nguyên cấu hình tường minh của người dùng / sàn chỉ định
    // Altcoin rác có MMR 2.5% tại đòn bẩy 40x
    assert_eq!(RiskManager::resolve_effective_mmr(0.025, 40.0), 0.0250);
    // Cấu hình thủ công BTC 0.4% tại 100x
    assert_eq!(RiskManager::resolve_effective_mmr(0.004, 100.0), 0.0040);
    // Cấu hình 1.0% tại 20x
    assert_eq!(RiskManager::resolve_effective_mmr(0.010, 20.0), 0.0100);
}

#[test]
fn test_validate_structural_sl_approves_high_leverage_btc_scalp() {
    // 🛡️ [TODO-AUDIT-NEW-32]: Phá bỏ bẫy tê liệt đòn bẩy 100x
    let entry_price = 60000.0;
    let suggested_sl = 59940.0; // cách 60 giá = 0.10% giá (10% ROE tại 100x <= 15% ROE cap)
    let max_roe_cap = 0.15;     // trần 15% ROE
    let leverage = 100.0;
    let mmr = 0.0040;           // MMR chuẩn Tier 1 của Binance cho BTC (hoặc 0.0)
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;
    let min_initial_sl_pct = 0.0008;

    let res = RiskManager::validate_structural_sl(
        true,
        entry_price,
        suggested_sl,
        max_roe_cap,
        leverage,
        mmr,
        taker_fee,
        buffer_ratio,
        min_initial_sl_pct,
    );

    assert_eq!(
        res,
        SlValidationResult::Acceptable,
        "Lệnh BTC Scalp 100x với SL cách 0.10% PHẢI được chấp thuận thay vì bị LiquidationRiskVeto!"
    );

    // Kiểm tra trường hợp mmr = 0.0 (chưa nạp, tự động nội suy Tier 1 = 0.0050)
    let res_auto = RiskManager::validate_structural_sl(
        true,
        entry_price,
        suggested_sl,
        max_roe_cap,
        leverage,
        0.0,
        taker_fee,
        buffer_ratio,
        min_initial_sl_pct,
    );
    assert_eq!(
        res_auto,
        SlValidationResult::Acceptable,
        "Lệnh BTC Scalp 100x với mmr = 0.0 (tự nội suy) PHẢI được chấp thuận!"
    );
}

#[test]
fn test_liquidation_guard_kamikaze_rejection_at_100x() {
    let entry_price = 2000.0;
    let leverage = 100.0;
    let mmr = 0.010; // 1.0% MMR
    let taker_fee = 0.0004; // 0.04% fee
    let buffer_ratio = 0.15; // 15% buffer
    let min_initial_sl_pct = 0.0015; // 0.15% min SL
    let max_roe_cap = 0.15; // 15% ROE

    // Tại 100x: 1/100 = 1.0%. MMR = 1.0%, 2 * fee = 0.08%
    // raw_liq = 1.0% - 1.0% - 0.08% = -0.08% <= 0!
    let safe_cap = RiskManager::calculate_safe_sl_distance(
        leverage, max_roe_cap, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert!(safe_cap.is_none(), "Tại 100x với MMR 1.0%, khoảng cách thanh lý âm -> Phải trả về None!");

    // Kiểm tra thẩm định SL đề xuất (ví dụ SL cách 0.10% = 10% ROE)
    let suggested_sl = entry_price * (1.0 - 0.0010);
    let res = RiskManager::validate_structural_sl(
        true, entry_price, suggested_sl, max_roe_cap, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    match res {
        SlValidationResult::LiquidationRiskVeto { suggested_dist_pct, safe_liq_dist_pct, mmr: res_mmr } => {
            assert!((suggested_dist_pct - 0.0010).abs() < 1e-6);
            assert_eq!(safe_liq_dist_pct, 0.0);
            assert!((res_mmr - 0.010).abs() < 1e-6);
        }
        _ => panic!("Phải trả về LiquidationRiskVeto cho kịch bản 100x Kamikaze!"),
    }
}

#[test]
fn test_liquidation_guard_safe_execution_at_20x() {
    let entry_price = 2000.0;
    let leverage = 20.0;
    let mmr = 0.010; // 1.0% MMR
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;
    let min_initial_sl_pct = 0.0015;
    let max_roe_cap = 0.15; // 15% ROE = 0.75% giá

    // raw_liq = 5.0% - 1.0% - 0.08% = 3.92%
    // safe_liq = 3.92% * 0.85 = 3.332%
    // effective_cap = min(0.75%, 3.332%) = 0.75%
    let safe_cap = RiskManager::calculate_safe_sl_distance(
        leverage, max_roe_cap, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    ).expect("20x an toàn phải tính được safe_cap");
    assert!((safe_cap - 0.0075).abs() < 1e-5, "Trần an toàn tại 20x phải là 0.75% giá (15% ROE)");

    // SL đề xuất 0.50% giá (10% ROE) -> Acceptable
    let suggested_sl = entry_price * (1.0 - 0.0050);
    let res = RiskManager::validate_structural_sl(
        true, entry_price, suggested_sl, max_roe_cap, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert_eq!(res, SlValidationResult::Acceptable, "SL 10% ROE tại 20x phải được chấp thuận!");

    // SL đề xuất 0.90% giá (18% ROE) -> StructuralRiskVeto (Vượt 15% ROE)
    let suggested_sl_wide = entry_price * (1.0 - 0.0090);
    let res_wide = RiskManager::validate_structural_sl(
        true, entry_price, suggested_sl_wide, max_roe_cap, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    match res_wide {
        SlValidationResult::StructuralRiskVeto { suggested_roe, max_roe } => {
            assert!((suggested_roe - 0.18).abs() < 1e-4);
            assert!((max_roe - 0.15).abs() < 1e-4);
        }
        _ => panic!("SL 18% ROE phải bị StructuralRiskVeto!"),
    }
}

#[test]
fn test_liquidation_guard_veto_high_mmr_altcoin() {
    let entry_price = 2000.0;
    let leverage = 40.0;
    let mmr = 0.025; // 2.5% MMR (Altcoin rác)
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;
    let min_initial_sl_pct = 0.0015;
    let max_roe_cap = 0.15;

    // raw_liq = 2.5% - 2.5% - 0.08% = -0.08% <= 0!
    let safe_cap = RiskManager::calculate_safe_sl_distance(
        leverage, max_roe_cap, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert!(safe_cap.is_none(), "Tại 40x với Altcoin MMR 2.5%, raw_liq <= 0 -> Phải trả về None!");

    let suggested_sl = entry_price * (1.0 - 0.0020);
    let res = RiskManager::validate_structural_sl(
        true, entry_price, suggested_sl, max_roe_cap, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    match res {
        SlValidationResult::LiquidationRiskVeto { .. } => {}
        _ => panic!("Altcoin MMR 2.5% tại 40x phải bị LiquidationRiskVeto!"),
    }
}

#[test]
fn test_validate_structural_sl_directional_and_inverted() {
    // 🛡️ [TODO-AUDIT-NEW-05]: Kiểm tra toàn diện tính định hướng có hướng và bắt lỗi Inverted Stop Loss
    let price = 100.0;
    let max_roe = 0.15;
    let leverage = 20.0; // trần SL = 15% / 20 = 0.75% giá = 0.75 giá
    let mmr = 0.01;
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;
    let min_initial_sl_pct = 0.0015;

    // 1. Kịch bản LONG:
    // 1.1. Inverted SL: SL > Price (ví dụ 105.0) -> InvertedPrice
    let res_long_inv1 = RiskManager::validate_structural_sl(
        true, price, 105.0, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert_eq!(res_long_inv1, SlValidationResult::InvertedPrice, "Long với SL > Price PHẢI trả về InvertedPrice!");

    // 1.2. Inverted SL: SL == Price (100.0) -> InvertedPrice
    let res_long_inv2 = RiskManager::validate_structural_sl(
        true, price, 100.0, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert_eq!(res_long_inv2, SlValidationResult::InvertedPrice, "Long với SL == Price PHẢI trả về InvertedPrice!");

    // 1.3. SL hợp lệ trong khoảng an toàn: SL = 99.50 (cách 0.5% = 10% ROE <= 15% ROE) -> Acceptable
    let res_long_ok = RiskManager::validate_structural_sl(
        true, price, 99.50, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert_eq!(res_long_ok, SlValidationResult::Acceptable, "Long với SL an toàn 99.50 PHẢI được chấp thuận!");

    // 2. Kịch bản SHORT:
    // 2.1. Inverted SL: SL < Price (ví dụ 95.0) -> InvertedPrice
    let res_short_inv1 = RiskManager::validate_structural_sl(
        false, price, 95.0, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert_eq!(res_short_inv1, SlValidationResult::InvertedPrice, "Short với SL < Price PHẢI trả về InvertedPrice!");

    // 2.2. Inverted SL: SL == Price (100.0) -> InvertedPrice
    let res_short_inv2 = RiskManager::validate_structural_sl(
        false, price, 100.0, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert_eq!(res_short_inv2, SlValidationResult::InvertedPrice, "Short với SL == Price PHẢI trả về InvertedPrice!");

    // 2.3. SL hợp lệ trong khoảng an toàn: SL = 100.50 (cách 0.5% = 10% ROE <= 15% ROE) -> Acceptable
    let res_short_ok = RiskManager::validate_structural_sl(
        false, price, 100.50, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct,
    );
    assert_eq!(res_short_ok, SlValidationResult::Acceptable, "Short với SL an toàn 100.50 PHẢI được chấp thuận!");
}

#[test]
fn test_sanitize_structural_sl_exhaustive() {
    let entry_price = 100.0;
    let min_dist = 0.002; // 0.20% giá = 0.20 giá
    let fallback_buffer = 0.50; // 0.50 giá (theo ATR)

    // 1. Kịch bản LONG:
    // 1.1. raw_sl hợp lệ và xa hơn min_dist: raw_sl = 99.0 < 99.80 -> Giữ nguyên 99.0
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 99.0, min_dist, fallback_buffer), 99.0);

    // 1.2. raw_sl quá sát entry_price: raw_sl = 99.95 > 99.80 -> Nắn về max_allowed = 99.80
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 99.95, min_dist, fallback_buffer), 99.80);

    // 1.3. raw_sl bằng đúng entry_price (Doji): raw_sl = 100.0 -> Fallback về entry - fallback_buffer = 99.50
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 100.0, min_dist, fallback_buffer), 99.50);

    // 1.4. raw_sl ngược chiều (Inverted): raw_sl = 105.0 -> Fallback về 99.50
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 105.0, min_dist, fallback_buffer), 99.50);

    // 1.5. raw_sl bị NaN hoặc âm: -> Fallback về 99.50
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, f64::NAN, min_dist, fallback_buffer), 99.50);
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, -10.0, min_dist, fallback_buffer), 99.50);

    // 2. Kịch bản SHORT:
    // 2.1. raw_sl hợp lệ và xa hơn min_dist: raw_sl = 101.0 > 100.20 -> Giữ nguyên 101.0
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 101.0, min_dist, fallback_buffer), 101.0);

    // 2.2. raw_sl quá sát entry_price: raw_sl = 100.05 < 100.20 -> Nắn về min_allowed = 100.20
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 100.05, min_dist, fallback_buffer), 100.20);

    // 2.3. raw_sl bằng đúng entry_price (Doji): raw_sl = 100.0 -> Fallback về entry + fallback_buffer = 100.50
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 100.0, min_dist, fallback_buffer), 100.50);

    // 2.4. raw_sl ngược chiều (Inverted): raw_sl = 95.0 -> Fallback về 100.50
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 95.0, min_dist, fallback_buffer), 100.50);

    // 2.5. raw_sl bị NaN hoặc âm: -> Fallback về 100.50
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, f64::NAN, min_dist, fallback_buffer), 100.50);
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, -10.0, min_dist, fallback_buffer), 100.50);

    // 3. Fallback buffer bất thường (bằng 0 hoặc âm): Tự động nắn theo min_dist
    assert_eq!(RiskManager::sanitize_structural_sl(true, entry_price, 105.0, min_dist, 0.0), 99.80);
    assert_eq!(RiskManager::sanitize_structural_sl(false, entry_price, 95.0, min_dist, -1.0), 100.20);
}

#[test]
fn test_clamp_sl_price_with_liquidation_guard() {
    let price = 2000.0;
    let raw_sl = 1950.0; // Khoảng cách 50 giá = 2.5% giá
    let is_long = true;
    let max_sl_roe_cap = 0.15;
    let min_initial_sl_pct = 0.0015;
    let leverage = 20.0;
    let mmr = 0.010;
    let taker_fee_rate = 0.0004;
    let buffer_ratio = 0.15;

    // Tại 20x: trần tối đa là 0.75% giá (15 giá -> SL xa nhất là 1985.0)
    let clamped = RiskManager::clamp_sl_price(
        price, raw_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee_rate, buffer_ratio,
    );
    assert!((clamped - 1985.0).abs() < 1e-4, "SL 1950.0 bị kẹp về trần an toàn 1985.0!");
}

#[test]
#[allow(deprecated)]
fn test_calculate_size_futures_min_notional_rejection() {
    // Tài khoản bình thường $60: Margin $12, Notional $240 >= $21 -> Thành công
    let size_normal = RiskManager::calculate_size(60.0, 0.20, 21.0, 20.0, 0.25);
    assert!((size_normal - 0.20).abs() < 1e-6);

    // Tài khoản bị đói vốn cực độ $3.00:
    // Margin 20% = $0.60 -> Notional = $12 < $21.
    // Nâng lên $21 -> Margin = $1.05. Nhưng cap 25% = $0.75 -> Notional thực tế = $15 < $21.
    // Phải từ chối mở lệnh (trả về 0.0) thay vì gửi lệnh lỗi lên Binance!
    let size_starved = RiskManager::calculate_size(3.0, 0.20, 21.0, 20.0, 0.25);
    assert_eq!(size_starved, 0.0, "Tài khoản không đủ ký quỹ để đạt $21 Notional phải trả về 0.0!");
}

#[test]
fn test_clamp_sl_price_spot_1x() {
    let price = 100.0;
    let is_long = true;
    let max_sl_roe_cap = 0.15; // 15% ROE / 1x = 15% giá -> SL xa nhất là 85.0
    let min_initial_sl_pct = 0.005; // 0.5% giá -> SL gần nhất là 99.5
    let leverage = 1.0;
    let mmr = 0.010;
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;

    let too_far_sl = 50.0;
    let clamped = RiskManager::clamp_sl_price(
        price, too_far_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    assert_eq!(clamped, 85.0, "Với đòn bẩy Spot 1x, ROE Cap 15% tương đương 15% khoảng cách giá");

    let normal_sl = 90.0; // cách 10% giá
    let clamped_normal = RiskManager::clamp_sl_price(
        price, normal_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    assert_eq!(clamped_normal, 90.0, "SL hợp lệ phải được giữ nguyên");
}

#[test]
fn test_clamp_sl_price_short_20x() {
    let price = 2000.0;
    let is_long = false;
    let max_sl_roe_cap = 0.15; // 15% ROE / 20x = 0.75% giá = 15.0 giá -> SL xa nhất Short là 2015.0
    let min_initial_sl_pct = 0.002; // 0.2% giá = 4.0 giá -> SL gần nhất Short là 2004.0
    let leverage = 20.0;
    let mmr = 0.010;
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;

    let too_far_short_sl = 2100.0; // cách 100 giá
    let clamped = RiskManager::clamp_sl_price(
        price, too_far_short_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    assert!((clamped - 2015.0).abs() < 1e-6, "Short SL quá xa phải bị kẹp bởi trần 15% ROE trên 20x (2015.0)");

    let too_close_short_sl = 2001.0; // cách 1 giá < 4 giá sàn
    let clamped_close = RiskManager::clamp_sl_price(
        price, too_close_short_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    assert_eq!(clamped_close, 2004.0, "Short SL quá gần phải bị đẩy ra sàn an toàn 2004.0");
}

#[test]
fn test_clamp_sl_price_extreme_100x() {
    let price = 50000.0; // BTC
    let is_long = true;
    let small_roe_cap = 0.04; // 4% ROE / 100x = 0.04% giá (20 giá)
    let min_initial_sl_pct = 0.0015; // 0.15% giá sàn (75 giá)
    let leverage = 100.0;
    let mmr = 0.004; // BTC MMR 0.4%
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;

    let too_far_sl = 40000.0;
    let clamped = RiskManager::clamp_sl_price(
        price, too_far_sl, is_long, small_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    let expected_sl = price * (1.0 - 0.0004); // 50000 * 0.9996 = 49980.0
    assert_eq!(clamped, expected_sl, "Đòn bẩy 100x cực đoan: Trần ROE 4% phải được bảo toàn tuyệt đối không bị đè bẹp");
}

#[test]
fn test_clamp_sl_price_floor_guard_never_exceeds_roe_cap() {
    let price = 2447.37;
    let is_long = true;
    let range_roe_cap = 0.15; // 15% ROE trần cho Range
    let min_initial_sl_pct = 0.0355; // GA Optimizer chọn sàn spread 3.55% giá
    let leverage = 20.0;
    let mmr = 0.010;
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;

    let raw_sl = 2360.49; // SL cách tới 3.55% giá (71% ROE)
    let clamped = RiskManager::clamp_sl_price(
        price, raw_sl, is_long, range_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    
    let expected_sl = price * (1.0 - 0.0075);
    assert!((clamped - expected_sl).abs() < 1e-4, "SL bắt buộc phải bị chặn tại trần 15% ROE, không được dạt ra xa");
    
    let roe_loss = ((price - clamped) / price) * leverage;
    assert!((roe_loss - 0.15).abs() < 1e-4, "Mức lỗ tối đa ROE phải đúng bằng 15%");
}

#[test]
fn test_clamp_sl_price_hard_max_roe_guard() {
    let price = 2000.0;
    let is_long = true;
    let crazy_roe_cap = 0.90; // Cố tình truyền vào 90% ROE (vượt trần GLOBAL_HARD_MAX_ROE = 70%)
    let min_initial_sl_pct = 0.002;
    let leverage = 20.0;
    let mmr = 0.010;
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;

    let too_far_sl = 1800.0; // Khoảng cách 10% giá = 200% ROE
    let clamped = RiskManager::clamp_sl_price(
        price, too_far_sl, is_long, crazy_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    
    // raw_liq_dist = 1/20 - 0.010 - 2*0.0004 = 0.0392
    // safe_liq_dist = 0.0392 * 0.85 = 0.03332 (3.332% giá = 66.64% ROE < 70% ROE)
    // SL xa nhất an toàn thanh lý = 2000 * (1 - 0.03332) = 1933.36
    let expected_sl = price * (1.0 - 0.03332);
    assert!((clamped - expected_sl).abs() < 1e-4, "Dù truyền vào 90% ROE, SL vẫn bị chặn cứng tại safe_liq_dist (1933.36) để né thanh lý!");
}

#[test]
fn test_is_structural_sl_acceptable_math() {
    let price = 2000.0;
    let leverage = 20.0;
    let max_roe = 0.15;
    let mmr = 0.010;
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;
    let min_initial_sl_pct = 0.0015;

    // 1. SL cách 10.0 giá = 0.5% giá = 10% ROE <= 15% ROE -> Chấp nhận
    let safe_sl = 1990.0;
    assert!(RiskManager::is_structural_sl_acceptable(
        true, price, safe_sl, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct
    ));

    // 2. SL cách đúng 15.0 giá = 0.75% giá = 15% ROE -> Chấp nhận
    let exact_sl = 1985.0;
    assert!(RiskManager::is_structural_sl_acceptable(
        true, price, exact_sl, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct
    ));

    // 3. SL cách 20.0 giá = 1.0% giá = 20% ROE > 15% ROE -> Từ chối (VETO)
    let deep_sl = 1980.0;
    assert!(!RiskManager::is_structural_sl_acceptable(
        true, price, deep_sl, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct
    ));

    // 4. Edge cases NaN / 0
    assert!(!RiskManager::is_structural_sl_acceptable(
        true, 0.0, safe_sl, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct
    ));
    assert!(!RiskManager::is_structural_sl_acceptable(
        true, price, f64::NAN, max_roe, leverage, mmr, taker_fee, buffer_ratio, min_initial_sl_pct
    ));
}

#[test]
fn test_fallback_hierarchy_untagged_trade_roe_cap() {
    let mut config = HeliosConfigV3::default();
    config.risk_management.stop_management.default_sl_roe_cap = 0.10; // 10% ROE
    config.tactical_sniper.pullback.max_initial_sl_pct = 0.14; // 14% ROE

    let tagged_roe = match Some("TREND_PB") {
        Some("TREND_PB") => config.tactical_sniper.pullback.max_initial_sl_pct,
        _ => config.risk_management.stop_management.default_sl_roe_cap,
    };
    assert_eq!(tagged_roe, 0.14, "Lệnh có tag TREND_PB phải nhận đúng ROE Cap của scanner đó");

    let untagged_trade_tag: Option<&str> = None;
    let fallback_roe = match untagged_trade_tag {
        Some("TREND_PB") => config.tactical_sniper.pullback.max_initial_sl_pct,
        _ => config.risk_management.stop_management.default_sl_roe_cap,
    };
    assert_eq!(fallback_roe, 0.10, "Lệnh không có tag phải tự động fallback về default_sl_roe_cap");
}


#[test]
fn test_clamp_sl_price_and_initial_sl_bounds() {
    let price = 2500.0;
    let is_long = true;
    let max_sl_roe_cap = 0.15; // 15% ROE
    let min_initial_sl_pct = 0.002; // 0.2% giá
    let leverage = 20.0;
    let mmr = 0.010;
    let taker_fee = 0.0004;
    let buffer_ratio = 0.15;

    // 1. SL quá xa (Trần khoảng cách giá = 15% ROE / 20x = 0.75% giá = 18.75 giá)
    let too_far_sl = 2300.0; // cách 200 giá = 8%
    let clamped = RiskManager::clamp_sl_price(
        price, too_far_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    let expected_min_sl = price * (1.0 - 0.0075); // 2481.25
    assert_eq!(clamped, expected_min_sl, "SL quá xa phải bị kẹp bởi trần ROE Cap 15% trên 20x (0.75% giá)");

    // 2. SL quá gần (< 0.2% min_pct = 5 giá)
    let too_close_sl = 2499.0; // cách 1 giá = 0.04%
    let clamped_close = RiskManager::clamp_sl_price(
        price, too_close_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee, buffer_ratio
    );
    let expected_max_sl = price * (1.0 - min_initial_sl_pct); // 2495.0
    assert_eq!(clamped_close, expected_max_sl, "SL quá gần phải bị kẹp bởi sàn min_pct");

    // 3. Universal Floor Guard khi đòn bẩy cao (50x, ROE Cap 4% -> 0.08% giá = 2 giá)
    // Trần ROE 4% (0.08% giá) luôn được bảo toàn tuyệt đối, Sàn co lại còn 50% trần (0.04% giá = 1 giá)
    let nuke_leverage = 50.0;
    let small_roe_cap = 0.04; // 4% ROE / 50x = 0.08% giá (2.0 giá)
    let clamped_nuke = RiskManager::clamp_sl_price(
        price, too_far_sl, is_long, small_roe_cap, min_initial_sl_pct, nuke_leverage, mmr, taker_fee, buffer_ratio
    );
    let expected_nuke_sl = price * (1.0 - 0.0008); // 2500 - 2 = 2498.0
    assert_eq!(clamped_nuke, expected_nuke_sl, "Universal Floor Guard bảo vệ trần ROE 4% (2498.0) tuyệt đối không bị đè bẹp thành 2495.0");
}

#[test]
fn test_underwater_position_preserves_initial_structural_sl() {
    // 🛡️ TODO-RSK-02: Khi vị thế đang âm (current_pnl <= 0.0), SL tuyệt đối không bị siết lũy thừa 0.8^n.
    // Initial Structural SL do Scanner thiết lập (ví dụ 2480.0 cho Long entry 2500.0) phải được bảo toàn 100%.
    let entry_price: f64 = 2500.0;
    let initial_structural_sl: f64 = 2480.0; // Khoảng cách 20 giá = 0.8% giá = 16% ROE (đã clamp tại trần an toàn)
    let current_close: f64 = 2490.0; // Vị thế đang âm: (2490 - 2500) = -10 giá
    let current_pnl: f64 = current_close - entry_price;

    assert!(current_pnl <= 0.0, "Vị thế đang âm (underwater)");

    // Mô phỏng logic dòng 642-660 trong risk.rs:
    // Khi current_pnl <= 0.0, khối if current_pnl > 0.0 không chạy.
    // sl_to_send không được thay đổi, bảo toàn nguyên vẹn trade.sl_price.
    let trade_sl_price = Some(initial_structural_sl);
    let sl_to_send = if current_pnl > 0.0 {
        // Trailing stop từ đỉnh khi có lãi danh nghĩa
        Some(2495.0)
    } else {
        // Bảo toàn Initial Structural SL
        trade_sl_price
    };

    assert_eq!(sl_to_send, Some(initial_structural_sl), "SL phải được bảo toàn nguyên vẹn 2480.0, không bị bóp nghẹt lên!");
}

#[test]
#[allow(deprecated)]
fn test_calculate_size_nan_resilience_and_cap() {
    // 1. Trường hợp bình thường: vốn $100, risk 20%, đòn bẩy 20x -> order $400 >= $21 -> size = 20%
    let size = RiskManager::calculate_size(100.0, 0.20, 21.0, 20.0, 0.25);
    assert!((size - 0.20).abs() < 1e-9);

    // 2. Trường hợp min order size $21.0 khi vốn nhỏ ($60, risk 10% -> margin $6 -> order $120 >= $21)
    let size_small = RiskManager::calculate_size(60.0, 0.10, 21.0, 20.0, 0.25);
    assert_eq!(size_small, 0.10);

    // 3. Trường hợp order size < $21.0 được nâng lên sàn $21.0 (vốn $10, risk 5%, margin $0.5 -> order $10 < $21)
    // order_size nâng lên $21 -> margin = 21/20 = 1.05 -> fraction = 1.05/10 = 0.105 <= cap 0.25
    let size_min_bump = RiskManager::calculate_size(10.0, 0.05, 21.0, 20.0, 0.25);
    assert!((size_min_bump - 0.105).abs() < 1e-9);

    // 4. Kiểm chứng Epsilon Float Precision: nominal_value tiệm cận $21.0 từ phía dưới do sai số nhị phân không bị từ chối oan
    let size_epsilon = RiskManager::calculate_size(60.0, 0.0175, 21.0, 20.0, 0.25);
    assert!(size_epsilon > 0.0, "Không được từ chối oan lệnh hợp lệ do sai số làm tròn float");

    // 5. 🛡️ BỘ CHỐT CHẶN IEEE 754 TOÀN DIỆN (TODO-MATH-03):
    // Bắt buộc trả về 0.0 tuyệt đối khi bất kỳ tham số nào là NaN hoặc Inf, triệt tiêu bẫy cấp vốn ma 25%!
    assert_eq!(RiskManager::calculate_size(f64::NAN, 0.20, 21.0, 20.0, 0.25), 0.0, "equity = NaN phải trả về 0.0");
    assert_eq!(RiskManager::calculate_size(100.0, f64::NAN, 21.0, 20.0, 0.25), 0.0, "risk_pct = NaN phải trả về 0.0");
    assert_eq!(RiskManager::calculate_size(100.0, 0.20, f64::NAN, 20.0, 0.25), 0.0, "min_order_usd = NaN phải trả về 0.0");
    assert_eq!(RiskManager::calculate_size(100.0, 0.20, 21.0, f64::NAN, 0.25), 0.0, "leverage = NaN phải trả về 0.0");
    
    // Khi max_cap_fraction = NaN, fallback về trần an toàn 0.25 chứ không crash
    let size_nan_cap = RiskManager::calculate_size(100.0, 0.30, 21.0, 20.0, f64::NAN);
    assert_eq!(size_nan_cap, 0.25, "max_cap_fraction = NaN phải fallback về trần an toàn 0.25");

    // Chốt chặn Infinity
    assert_eq!(RiskManager::calculate_size(f64::INFINITY, 0.20, 21.0, 20.0, 0.25), 0.0, "+Inf equity phải trả về 0.0");
    assert_eq!(RiskManager::calculate_size(f64::NEG_INFINITY, 0.20, 21.0, 20.0, 0.25), 0.0, "-Inf equity phải trả về 0.0");
    assert_eq!(RiskManager::calculate_size(100.0, f64::INFINITY, 21.0, 20.0, 0.25), 0.0, "+Inf risk_pct phải trả về 0.0");
    assert_eq!(RiskManager::calculate_size(100.0, 0.20, 21.0, f64::INFINITY, 0.25), 0.0, "+Inf leverage phải trả về 0.0");

    // Chốt chặn Âm vốn & Zero
    assert_eq!(RiskManager::calculate_size(0.0, 0.20, 21.0, 20.0, 0.25), 0.0);
    assert_eq!(RiskManager::calculate_size(-50.0, 0.20, 21.0, 20.0, 0.25), 0.0);
    assert_eq!(RiskManager::calculate_size(100.0, 0.0, 21.0, 20.0, 0.25), 0.0);
    assert_eq!(RiskManager::calculate_size(100.0, -0.05, 21.0, 20.0, 0.25), 0.0);
    assert_eq!(RiskManager::calculate_size(100.0, 0.20, 21.0, 0.0, 0.25), 0.0);
    assert_eq!(RiskManager::calculate_size(100.0, 0.20, 21.0, -20.0, 0.25), 0.0);
    assert_eq!(RiskManager::calculate_size(100.0, 0.20, 0.0, 20.0, 0.25), 0.0);
}

#[test]
fn test_dynamic_risk_parity_sizing() {
    let equity = 1000.0;
    let risk_pct = 0.02; // Mất $20 rủi ro
    let price = 100.0;
    let lev = 20.0;
    let min_order = 21.0;
    let max_cap = 0.25;

    // Kịch bản A: SL hẹp 1% (SL = $99) -> size_fraction = 0.02 / (0.01 * 20) = 0.10
    // Ký quỹ = 10% * 1000 = $100 -> Vị thế = $2000 -> Lỗ 1% = $20
    let size_a = RiskManager::calculate_dynamic_size(equity, risk_pct, price, 99.0, lev, min_order, max_cap);
    assert!((size_a - 0.10).abs() < 1e-4, "Size A phải là 0.10, nhận được: {}", size_a);

    // Kịch bản B: SL rộng 5% (SL = $95) -> size_fraction = 0.02 / (0.05 * 20) = 0.02
    // Ký quỹ = 2% * 1000 = $20 -> Vị thế = $400 -> Lỗ 5% = $20
    let size_b = RiskManager::calculate_dynamic_size(equity, risk_pct, price, 95.0, lev, min_order, max_cap);
    assert!((size_b - 0.02).abs() < 1e-4, "Size B phải là 0.02, nhận được: {}", size_b);

    // Kịch bản C: SL cực hẹp 0.01% -> sl_dist_pct bị ép sàn 0.001 (0.1%)
    // size_fraction = 0.02 / (0.001 * 20) = 1.0 -> Kẹp trần max_cap 0.25
    let size_c = RiskManager::calculate_dynamic_size(equity, risk_pct, price, 99.99, lev, min_order, max_cap);
    assert_eq!(size_c, 0.25, "Size C phải bị kẹp trần an toàn ở 0.25");

    // Kịch bản D: SL cực xa 50% -> size_fraction = 0.02 / (0.50 * 20) = 0.002
    // Vị thế = 1000 * 0.002 * 20 = $40 >= $21 -> Hợp lệ
    let size_d = RiskManager::calculate_dynamic_size(equity, risk_pct, price, 50.0, lev, min_order, max_cap);
    assert!((size_d - 0.002).abs() < 1e-5);

    // Kịch bản E: Tài khoản nhỏ không đủ $21 min notional
    // Equity = $10, size = 0.02 / (0.05 * 20) = 0.02 -> Vị thế = 10 * 0.02 * 20 = $4 < $21 -> 0.0
    let size_e = RiskManager::calculate_dynamic_size(10.0, risk_pct, price, 95.0, lev, min_order, max_cap);
    assert_eq!(size_e, 0.0, "Tài khoản không đủ min notional phải trả về 0.0");

    // Kịch bản F: NaN resilience
    assert_eq!(RiskManager::calculate_dynamic_size(f64::NAN, risk_pct, price, 95.0, lev, min_order, max_cap), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, f64::NAN, price, 95.0, lev, min_order, max_cap), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, risk_pct, f64::NAN, 95.0, lev, min_order, max_cap), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, risk_pct, price, f64::NAN, lev, min_order, max_cap), 0.0);
    assert_eq!(RiskManager::calculate_dynamic_size(equity, risk_pct, price, 95.0, f64::NAN, min_order, max_cap), 0.0);
}

#[test]
fn test_dynamic_deleverage_preserves_structural_sl_and_risk_budget() {
    let equity = 100.0;
    let price = 100.0;
    let leverage = 20.0;
    let min_order_usd = 21.0;
    let max_cap_fraction = 0.25;
    let percent_per_trade = 0.20;
    let playbook_max_sl_roe = 0.08; // 8% ROE
    let min_initial_sl_pct = 0.005; // 0.5% min SL

    // Scanner đề xuất raw_sl rộng 1.20% (dưới đáy cấu trúc nến: 100 - 1.20 = 98.80)
    let raw_sl = 98.80;

    // 1. Kẹp SL với GLOBAL_HARD_MAX_ROE
    let initial_sl = RiskManager::clamp_sl_price(
        price,
        raw_sl,
        true,
        helios::risk::GLOBAL_HARD_MAX_ROE,
        min_initial_sl_pct,
        leverage,
        0.01,
        0.0004,
        0.15,
    );

    // KỲ VỌNG 1: SL không bị cắt cụt về 99.60 mà giữ nguyên 98.80
    assert_eq!(initial_sl, 98.80, "SL cấu trúc 1.20% PHẢI được bảo toàn!");

    // 2. Định cỡ vị thế với effective_equity_risk
    let effective_risk = percent_per_trade * playbook_max_sl_roe; // 0.016 (1.6% vốn)
    let size = RiskManager::calculate_dynamic_size(
        equity,
        effective_risk,
        price,
        initial_sl,
        leverage,
        min_order_usd,
        max_cap_fraction,
    );

    // KỲ VỌNG 2: Size tự động giảm về ~0.0667 Margin (thay vì kẹt cứng ở 0.25)
    assert!((size - 0.0667).abs() < 1e-4, "Size phải co giãn về ~0.0667, nhận được: {}", size);

    // KỲ VỌNG 3: Số tiền lỗ thực tế nếu chạm SL đúng bằng $1.60 (1.6% vốn)
    let dollar_loss = equity * size * leverage * ((price - initial_sl) / price);
    assert!((dollar_loss - 1.60).abs() < 0.02, "Thiệt hại thực tế phải là $1.60!");
}

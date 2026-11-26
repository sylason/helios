use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::strategy::TickContext;
use tracing::{info, warn};

use crate::arbiter::{ArbiterDecision, SignalType};
use crate::config::HeliosConfigV3;
use crate::risk::clamp::{clamp_sl_price, get_initial_sl};
use crate::risk::liquidation::effective_friction;
use crate::risk::sizing::calculate_dynamic_size;
use crate::risk::types::EntryPlan;
use crate::sensors::HeliosSensors;

/// 🛡️ Chuẩn bị kế hoạch vào lệnh hoàn chỉnh:
/// 1. Lấy giá khớp & SL thô (hoặc fallback từ ATR).
/// 2. Kiểm tra hình học hướng vị thế + kẹp an toàn thanh lý sàn.
/// 3. Định cỡ vị thế PA 3-Safe theo `% cọc` & van phanh lỗ tùy chọn `max_margin_loss_ratio`.
/// 4. Đóng gói `EntryPlan` (Cách B: luôn thả nổi `tp_price: None`) hoặc từ chối sạch sẽ (`None`).
pub fn prepare_entry_order(
    config: &HeliosConfigV3,
    decision: &ArbiterDecision,
    tick: &TickContext,
    sensors: &HeliosSensors,
    debug_mode: bool,
) -> Option<EntryPlan> {
    let signal = decision.final_signal?;
    let is_long = signal == SignalType::Long;
    let price = tick.closes().get(tick.i).copied()?;
    if !price.is_finite() || price <= 0.0 {
        return None;
    }

    let risk_base = &config.risk_management.risk_base;
    // Fail-Closed [H-V2-05]: Từ chối sạch nếu leverage hoặc max_margin_pct không hợp lệ (<= 0 / NaN).
    if !risk_base.leverage.is_finite()
        || risk_base.leverage < 1.0
        || !risk_base.max_margin_pct.is_finite()
        || risk_base.max_margin_pct <= 0.0
    {
        return None;
    }
    let leverage = risk_base.leverage;

    let raw_sl = match decision.final_sl {
        Some(sl) => sl,
        None => get_initial_sl(
            tick,
            sensors,
            is_long,
            config.risk_management.stop_management.base_sl_atr,
            risk_base,
        )?,
    };

    if !raw_sl.is_finite() || raw_sl <= 0.0 {
        return None;
    }
    if (is_long && raw_sl >= price) || (!is_long && raw_sl <= price) {
        return None;
    }

    let initial_sl = clamp_sl_price(price, raw_sl, is_long, risk_base)?;
    // [H-V2-06]: Chỉ bật `was_sl_clamped_to_liq` khi SL thật sự bị kẹp về phía gần giá vì vượt trần thanh lý (`safe_liq_dist`),
    // không báo nhầm khi SL quá hẹp bị nới ra `min_sl_dist_pct`.
    let was_sl_clamped_to_liq = if is_long {
        (initial_sl - raw_sl) / price > 1e-6
    } else {
        (raw_sl - initial_sl) / price > 1e-6
    };

    let size_fraction = calculate_dynamic_size(tick.equity, price, initial_sl, risk_base);
    if size_fraction <= 0.0 || !size_fraction.is_finite() {
        if debug_mode {
            warn!(
                "🛑 [CAPITAL STARVATION VETO] Bar: {} | Equity: {:.2} | Lev: {:.1}x | Signal: {:?} -> Size <= 0.0 (Order Aborted)",
                tick.i, tick.equity, leverage, signal
            );
        }
        return None;
    }

    // [H-V2-11]: Log minh bạch khi van phanh lỗ `max_margin_loss_ratio` bóp nhỏ tiền cọc.
    if debug_mode && risk_base.max_margin_loss_ratio > 0.0 {
        let base_margin = risk_base.max_margin_pct.min(0.99) * risk_base.defense_scale.min(1.0);
        if size_fraction < base_margin - 1e-9 {
            let sl_dist_pct = (price - initial_sl).abs() / price;
            let total_risk_dist = sl_dist_pct + effective_friction(risk_base);
            info!(
                "🛡️ [MARGIN LOSS VALVE] Bar: {} | Margin squeezed {:.2}% -> {:.2}% | max_margin_loss_ratio={:.2} | SL+Friction={:.3}% | Lev={:.1}x",
                tick.i,
                base_margin * 100.0,
                size_fraction * 100.0,
                risk_base.max_margin_loss_ratio,
                total_risk_dist * 100.0,
                leverage
            );
        }
    }

    let tag = decision.winning_scanner.map(|s| s.as_str().to_string());
    // Cách B (Hợp nhất 1 động cơ Trailing SL): `Arbiter::ev_hurdle` đã thẩm định `decision.final_tp`
    // vượt 2.5x ma sát sàn; tầng thực thi luôn thả nổi `tp_price: None` cho toàn bộ 5 Scanners.
    let policy = RiskPolicy::FixedPrice {
        sl_price: Some(initial_sl),
        tp_price: None,
    };

    Some(EntryPlan {
        signal,
        is_long,
        entry_price: price,
        initial_sl,
        size_fraction,
        leverage,
        was_sl_clamped_to_liq,
        policy,
        tag,
    })
}

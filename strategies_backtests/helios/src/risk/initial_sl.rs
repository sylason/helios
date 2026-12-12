use crate::config::{RiskBaseParams, RiskStopParams};
use crate::risk::liquidation::{
    calculate_safe_sl_distance, effective_friction, min_sl_dist_pct, resolve_effective_mmr,
};
use crate::risk::types::{InitialSlVetoReason, ResolvedSl};

/// 🛡️ Bộ giải Initial Stop Loss chuẩn hóa (Pipe & Filter + Structural Anchor Contract):
/// - Nhận `sl_anchor` cấu trúc thuần từ Scanner (hoặc `None` -> fallback `base_sl_atr * atr_sl`).
/// - Sử dụng `atr_sl` là thước ATR tham chiếu đúng khung của Scanner (`proposal.atr_ref`) hoặc fallback `sensors.atr_sl` trên `base_tf`.
/// - Cộng đệm `stop_cfg.sl_buffer_atr * atr_sl`.
/// - Áp sàn `SL_Floor = max(sl_floor_atr_mult * atr_pct, sl_floor_friction_mult * friction, min_sl_dist_pct)`
///   (nới lên `SL_Floor` nếu quá hẹp để thoát nhiễu micro).
/// - Áp trần `SL_Ceiling = min(sl_ceiling_atr_mult * atr_pct, max_sl_price_pct, safe_liq_dist)`
///   (VETO thẳng tay khi vượt trần đuổi giá / thanh lý, tuyệt đối không cắt cụt SL sai cấu trúc).
pub struct InitialSlResolver;

impl InitialSlResolver {
    #[inline]
    pub fn resolve(
        is_long: bool,
        entry_price: f64,
        atr_sl: f64,
        sl_anchor: Option<f64>,
        risk_base: &RiskBaseParams,
        stop_cfg: &RiskStopParams,
    ) -> Result<ResolvedSl, InitialSlVetoReason> {
        resolve_initial_sl(is_long, entry_price, atr_sl, sl_anchor, risk_base, stop_cfg)
    }
}

/// Giải quyết và chuẩn hóa `Initial SL` từ `sl_anchor` cấu trúc của Scanner.
pub fn resolve_initial_sl(
    is_long: bool,
    entry_price: f64,
    atr_sl: f64,
    sl_anchor: Option<f64>,
    risk_base: &RiskBaseParams,
    stop_cfg: &RiskStopParams,
) -> Result<ResolvedSl, InitialSlVetoReason> {
    if !entry_price.is_finite() || entry_price <= 0.0 || !atr_sl.is_finite() || atr_sl <= 0.0 {
        return Err(InitialSlVetoReason::InvalidPriceOrAnchor);
    }

    let atr_pct = atr_sl / entry_price;
    if !atr_pct.is_finite() || atr_pct <= 0.0 {
        return Err(InitialSlVetoReason::InvalidPriceOrAnchor);
    }

    let buffer_atr = if stop_cfg.sl_buffer_atr.is_finite() && stop_cfg.sl_buffer_atr >= 0.0 {
        stop_cfg.sl_buffer_atr
    } else {
        0.50
    };

    let (raw_sl_opt, raw_dist_pct) = match sl_anchor {
        Some(anchor) => {
            // Fail-Closed tuyệt đối khi anchor không hợp lệ hoặc nằm sai phía vị thế.
            if !anchor.is_finite() || anchor <= 0.0 {
                return Err(InitialSlVetoReason::InvalidPriceOrAnchor);
            }
            if (is_long && anchor > entry_price) || (!is_long && anchor < entry_price) {
                return Err(InitialSlVetoReason::InvalidPriceOrAnchor);
            }

            // TODO(Sprint-4+): Đã gộp 5 gen struct_sl_buffer_atr/wick_sl_buffer_atr của 5 Scanner về 1 gen chung `sl_buffer_atr` tại Risk;
            // cần kiểm chứng lại khi mở RangeOsc (neo ngoài VAL/VAH) & ClimaxReversal ở Sprint 4+.
            let buffer_price = buffer_atr * atr_sl;
            let raw_sl = if is_long {
                anchor - buffer_price
            } else {
                anchor + buffer_price
            };
            let dist_pct = if is_long {
                (entry_price - raw_sl) / entry_price
            } else {
                (raw_sl - entry_price) / entry_price
            };
            if !dist_pct.is_finite() || dist_pct < 0.0 {
                return Err(InitialSlVetoReason::InvalidPriceOrAnchor);
            }
            (Some(raw_sl), dist_pct)
        }
        None => {
            let fallback_mult = if stop_cfg.base_sl_atr.is_finite() && stop_cfg.base_sl_atr > 0.0 {
                stop_cfg.base_sl_atr
            } else {
                buffer_atr.max(2.0)
            };
            (None, fallback_mult * atr_pct)
        }
    };

    let lev = risk_base.leverage;
    let mmr = resolve_effective_mmr(risk_base.maintenance_margin_rate, lev);
    let Some(safe_liq_dist) = calculate_safe_sl_distance(risk_base) else {
        return Err(InitialSlVetoReason::LiquidationRisk {
            raw_dist_pct,
            safe_liq_dist_pct: 0.0,
            mmr,
        });
    };

    let friction = effective_friction(risk_base);
    let min_sl_pct = min_sl_dist_pct(risk_base);

    let floor_atr_mult =
        if risk_base.sl_floor_atr_mult.is_finite() && risk_base.sl_floor_atr_mult >= 0.0 {
            risk_base.sl_floor_atr_mult
        } else {
            1.0
        };
    let floor_friction_mult = if risk_base.sl_floor_friction_mult.is_finite()
        && risk_base.sl_floor_friction_mult >= 0.0
    {
        risk_base.sl_floor_friction_mult
    } else {
        2.5
    };
    let floor_dist_pct = (floor_atr_mult * atr_pct)
        .max(floor_friction_mult * friction)
        .max(min_sl_pct);

    let ceiling_atr_mult =
        if risk_base.sl_ceiling_atr_mult.is_finite() && risk_base.sl_ceiling_atr_mult > 0.0 {
            risk_base.sl_ceiling_atr_mult
        } else {
            5.0
        };
    let max_price_pct =
        if risk_base.max_sl_price_pct.is_finite() && risk_base.max_sl_price_pct > 0.0 {
            risk_base.max_sl_price_pct.min(0.99)
        } else {
            0.05
        };
    let ceiling_dist_pct = (ceiling_atr_mult * atr_pct)
        .min(max_price_pct)
        .min(safe_liq_dist);

    if floor_dist_pct > ceiling_dist_pct {
        return Err(InitialSlVetoReason::StormFloorExceedsCeiling {
            floor_dist_pct,
            ceiling_dist_pct,
        });
    }

    // Không cắt cụt SL vượt trần: VETO minh bạch theo nguyên nhân vật lý (Thanh lý vs Đuổi giá).
    if raw_dist_pct > safe_liq_dist {
        return Err(InitialSlVetoReason::LiquidationRisk {
            raw_dist_pct,
            safe_liq_dist_pct: safe_liq_dist,
            mmr,
        });
    }
    if raw_dist_pct > ceiling_dist_pct {
        return Err(InitialSlVetoReason::ChasingExceedsCeiling {
            raw_dist_pct,
            ceiling_dist_pct,
        });
    }

    let was_widened_to_floor = raw_dist_pct < floor_dist_pct;
    let sl_dist_pct = raw_dist_pct.max(floor_dist_pct);
    let sl_price = match raw_sl_opt {
        Some(raw_sl) if !was_widened_to_floor => raw_sl,
        _ => {
            if is_long {
                entry_price * (1.0 - sl_dist_pct)
            } else {
                entry_price * (1.0 + sl_dist_pct)
            }
        }
    };

    if !sl_price.is_finite() || sl_price <= 0.0 {
        return Err(InitialSlVetoReason::InvalidPriceOrAnchor);
    }

    Ok(ResolvedSl {
        sl_price,
        sl_dist_pct,
        floor_dist_pct,
        ceiling_dist_pct,
        was_widened_to_floor,
    })
}

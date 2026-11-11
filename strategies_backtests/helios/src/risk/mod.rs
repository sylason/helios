// strategies_backtests/helios/src/risk/mod.rs

pub mod types;
pub mod liquidation;
pub mod clamp;
pub mod sizing;
pub mod trailing;

pub use types::*;
pub use liquidation::*;
pub use clamp::*;
pub use sizing::*;
pub use trailing::*;

use ferro_trade::strategy::TickContext;
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::matrix::MarketMatrixV3;
use crate::sensors::HeliosSensors;

pub struct RiskManager;

impl RiskManager {
    #[inline]
    pub fn resolve_effective_mmr(configured_mmr: f64, leverage: f64) -> f64 {
        liquidation::resolve_effective_mmr(configured_mmr, leverage)
    }

    #[inline]
    pub fn calculate_safe_sl_distance(
        leverage: f64,
        max_roe_cap: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
        min_initial_sl_pct: f64,
    ) -> Option<f64> {
        liquidation::calculate_safe_sl_distance(
            leverage,
            max_roe_cap,
            mmr,
            taker_fee_rate,
            buffer_ratio,
            min_initial_sl_pct,
        )
    }

    #[inline]
    pub fn validate_structural_sl(
        is_long: bool,
        price: f64,
        sl: f64,
        max_roe_cap: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
        min_initial_sl_pct: f64,
    ) -> SlValidationResult {
        liquidation::validate_structural_sl(
            is_long,
            price,
            sl,
            max_roe_cap,
            leverage,
            mmr,
            taker_fee_rate,
            buffer_ratio,
            min_initial_sl_pct,
        )
    }

    #[inline]
    pub fn is_structural_sl_acceptable(
        is_long: bool,
        price: f64,
        sl: f64,
        max_roe_cap: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
        min_initial_sl_pct: f64,
    ) -> bool {
        liquidation::is_structural_sl_acceptable(
            is_long,
            price,
            sl,
            max_roe_cap,
            leverage,
            mmr,
            taker_fee_rate,
            buffer_ratio,
            min_initial_sl_pct,
        )
    }

    #[inline]
    pub fn sanitize_structural_sl(
        is_long: bool,
        entry_price: f64,
        raw_sl: f64,
        min_dist_pct: f64,
        fallback_buffer: f64,
    ) -> f64 {
        clamp::sanitize_structural_sl(
            is_long,
            entry_price,
            raw_sl,
            min_dist_pct,
            fallback_buffer,
        )
    }

    #[inline]
    pub fn clamp_sl_price(
        price: f64,
        sl_price: f64,
        is_long: bool,
        max_sl_roe_cap: f64,
        min_initial_sl_pct: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
    ) -> f64 {
        clamp::clamp_sl_price(
            price,
            sl_price,
            is_long,
            max_sl_roe_cap,
            min_initial_sl_pct,
            leverage,
            mmr,
            taker_fee_rate,
            buffer_ratio,
        )
    }

    #[inline]
    pub fn get_initial_sl(
        tick: &TickContext,
        sensors: &HeliosSensors,
        is_long: bool,
        multiplier: f64,
        max_sl_roe_cap: f64,
        min_initial_sl_pct: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
    ) -> f64 {
        clamp::get_initial_sl(
            tick,
            sensors,
            is_long,
            multiplier,
            max_sl_roe_cap,
            min_initial_sl_pct,
            leverage,
            mmr,
            taker_fee_rate,
            buffer_ratio,
        )
    }

    #[inline]
    #[deprecated(
        since = "3.0.0",
        note = "Sử dụng RiskManager::calculate_dynamic_size để định cỡ vị thế theo $Risk Parity chuẩn Quant (TODO-AUDIT-NEW-118)"
    )]
    pub fn calculate_size(
        equity: f64,
        risk_pct: f64,
        min_order_usd: f64,
        leverage: f64,
        max_cap_fraction: f64,
    ) -> f64 {
        #[allow(deprecated)]
        sizing::calculate_size(equity, risk_pct, min_order_usd, leverage, max_cap_fraction)
    }

    #[inline]
    pub fn calculate_dynamic_size(
        equity: f64,
        risk_pct: f64,
        entry_price: f64,
        sl_price: f64,
        leverage: f64,
        min_order_usd: f64,
        max_cap_fraction: f64,
    ) -> f64 {
        sizing::calculate_dynamic_size(
            equity,
            risk_pct,
            entry_price,
            sl_price,
            leverage,
            min_order_usd,
            max_cap_fraction,
        )
    }

    #[inline]
    pub fn calculate_tiered_profit_floor_roe(
        peak_roe: f64,
        friction_roe: f64,
        net_be_roe: f64,
        base_be_roe_trigger: f64,
        mega_trend_min_lock_roe: f64,
        mega_trend_lock_ratio: f64,
        is_mega_trend: bool,
    ) -> f64 {
        trailing::calculate_tiered_profit_floor_roe(
            peak_roe,
            friction_roe,
            net_be_roe,
            base_be_roe_trigger,
            mega_trend_min_lock_roe,
            mega_trend_lock_ratio,
            is_mega_trend,
        )
    }

    #[inline]
    pub fn manage_trailing_stop(
        config: &HeliosConfigV3,
        matrix: &MarketMatrixV3,
        tick: &mut TickContext,
        sensors: &HeliosSensors,
        debug_mode: bool,
    ) {
        trailing::manage_trailing_stop(config, matrix, tick, sensors, debug_mode)
    }
}

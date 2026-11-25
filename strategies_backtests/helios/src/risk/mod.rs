// strategies_backtests/helios/src/risk/mod.rs

pub mod types;
pub mod liquidation;
pub mod clamp;
pub mod sizing;
pub mod entry;
pub mod trailing;

pub use types::*;
pub use liquidation::*;
pub use clamp::*;
pub use sizing::*;
pub use entry::*;
pub use trailing::*;

use ferro_trade::broker::trade::Trade;
use ferro_trade::strategy::TickContext;
use crate::arbiter::ArbiterDecision;
use crate::config::{HeliosConfigV3, RiskBaseParams};
use crate::matrix::MarketMatrixV3;
use crate::sensors::HeliosSensors;

pub struct RiskManager;

impl RiskManager {
    #[inline]
    pub fn effective_friction(risk_base: &RiskBaseParams) -> f64 {
        liquidation::effective_friction(risk_base)
    }

    #[inline]
    pub fn min_sl_dist_pct(risk_base: &RiskBaseParams) -> f64 {
        liquidation::min_sl_dist_pct(risk_base)
    }

    #[inline]
    pub fn resolve_effective_mmr(configured_mmr: f64, leverage: f64) -> f64 {
        liquidation::resolve_effective_mmr(configured_mmr, leverage)
    }

    #[inline]
    pub fn calculate_safe_sl_distance(risk_base: &RiskBaseParams) -> Option<f64> {
        liquidation::calculate_safe_sl_distance(risk_base)
    }

    #[inline]
    pub fn validate_structural_sl(
        is_long: bool,
        price: f64,
        sl: f64,
        risk_base: &RiskBaseParams,
    ) -> SlValidationResult {
        liquidation::validate_structural_sl(is_long, price, sl, risk_base)
    }

    #[inline]
    pub fn is_structural_sl_acceptable(
        is_long: bool,
        price: f64,
        sl: f64,
        risk_base: &RiskBaseParams,
    ) -> bool {
        liquidation::is_structural_sl_acceptable(is_long, price, sl, risk_base)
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
        risk_base: &RiskBaseParams,
    ) -> Option<f64> {
        clamp::clamp_sl_price(price, sl_price, is_long, risk_base)
    }

    #[inline]
    pub fn get_initial_sl(
        tick: &TickContext,
        sensors: &HeliosSensors,
        is_long: bool,
        multiplier: f64,
        risk_base: &RiskBaseParams,
    ) -> Option<f64> {
        clamp::get_initial_sl(tick, sensors, is_long, multiplier, risk_base)
    }

    #[inline]
    pub fn calculate_dynamic_size(
        equity: f64,
        entry_price: f64,
        sl_price: f64,
        risk_base: &RiskBaseParams,
    ) -> f64 {
        sizing::calculate_dynamic_size(equity, entry_price, sl_price, risk_base)
    }

    #[inline]
    pub fn prepare_entry_order(
        config: &HeliosConfigV3,
        decision: &ArbiterDecision,
        tick: &TickContext,
        sensors: &HeliosSensors,
        debug_mode: bool,
    ) -> Option<EntryPlan> {
        entry::prepare_entry_order(config, decision, tick, sensors, debug_mode)
    }

    #[inline]
    pub fn resolve_one_r(
        trade: &Trade,
        current_atr: f64,
        base_sl_atr: f64,
        min_sl_dist: f64,
    ) -> Option<f64> {
        trailing::resolve_one_r(trade, current_atr, base_sl_atr, min_sl_dist)
    }

    #[inline]
    pub fn calculate_fixed_tp_profit_lock_dist(
        peak_dist: f64,
        tp_dist: f64,
        net_be_dist: f64,
        tp_be_ratio: f64,
    ) -> f64 {
        trailing::calculate_fixed_tp_profit_lock_dist(
            peak_dist,
            tp_dist,
            net_be_dist,
            tp_be_ratio,
        )
    }

    #[inline]
    pub fn calculate_profit_lock_dist(
        peak_dist: f64,
        one_r: f64,
        net_be_dist: f64,
        be_trigger_r: f64,
        mega_trend_r: f64,
        mega_trend_lock_ratio: f64,
    ) -> f64 {
        trailing::calculate_profit_lock_dist(
            peak_dist,
            one_r,
            net_be_dist,
            be_trigger_r,
            mega_trend_r,
            mega_trend_lock_ratio,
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

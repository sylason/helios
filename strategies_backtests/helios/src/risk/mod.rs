// strategies_backtests/helios/src/risk/mod.rs

pub mod types;
pub mod liquidation;
pub mod initial_sl;
pub mod sizing;
pub mod entry;
pub mod trailing;

pub use types::*;
pub use liquidation::*;
pub use initial_sl::*;
pub use sizing::*;
pub use entry::*;
pub use trailing::*;

use ferro_trade::broker::trade::Trade;
use ferro_trade::strategy::TickContext;
use crate::arbiter::ArbiterDecision;
use crate::config::{HeliosConfigV3, RiskBaseParams, RiskStopParams};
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
    pub fn resolve_initial_sl(
        is_long: bool,
        entry_price: f64,
        atr_sl: f64,
        sl_anchor: Option<f64>,
        risk_base: &RiskBaseParams,
        stop_cfg: &RiskStopParams,
    ) -> Result<ResolvedSl, InitialSlVetoReason> {
        initial_sl::resolve_initial_sl(
            is_long,
            entry_price,
            atr_sl,
            sl_anchor,
            risk_base,
            stop_cfg,
        )
    }

    #[inline]
    pub fn calculate_position_size(
        equity: f64,
        entry_price: f64,
        sl_price: f64,
        risk_base: &RiskBaseParams,
    ) -> SizingResult {
        sizing::calculate_position_size(equity, entry_price, sl_price, risk_base)
    }

    #[inline]
    pub fn calculate_position_size_with_atr(
        equity: f64,
        entry_price: f64,
        sl_price: f64,
        atr_ref: Option<f64>,
        risk_base: &RiskBaseParams,
    ) -> SizingResult {
        sizing::calculate_position_size_with_atr(equity, entry_price, sl_price, atr_ref, risk_base)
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
        debug_mode: bool,
    ) -> EntryPreparationResult {
        entry::prepare_entry_order(config, decision, tick, debug_mode)
    }

    #[inline]
    pub fn resolve_one_r_o1(
        is_long: bool,
        entry_price: f64,
        initial_sl: Option<f64>,
        current_sl: Option<f64>,
        fallback_atr: Option<f64>,
        base_sl_atr: f64,
        min_sl_pct: f64,
    ) -> Option<f64> {
        trailing::resolve_one_r_o1(
            is_long,
            entry_price,
            initial_sl,
            current_sl,
            fallback_atr,
            base_sl_atr,
            min_sl_pct,
        )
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
    pub fn calculate_t2b_target_sl_dist(
        peak_dist: f64,
        one_r: f64,
        net_be_dist: f64,
        arm_r: f64,
        trail_buffer_r: f64,
    ) -> Option<f64> {
        trailing::calculate_t2b_target_sl_dist(
            peak_dist,
            one_r,
            net_be_dist,
            arm_r,
            trail_buffer_r,
        )
    }

    #[inline]
    pub fn evaluate_trailing_stop_o1(input: &TrailingEvalInput<'_>) -> TrailingAction {
        trailing::evaluate_trailing_stop_o1(input)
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

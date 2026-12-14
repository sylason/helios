// strategies_backtests/helios/src/strategy.rs

// Re-export crate root modules để duy trì tính tương thích
pub use crate::scanners;
pub use crate::sensors;
pub use crate::matrix;
pub use crate::gatekeeper;
pub use crate::arbiter;
pub use crate::risk;
pub use crate::config;
pub use crate::telemetry;


use std::collections::HashMap;

use ferro_trade::optimizer::params::ParamValue;
use ferro_trade::optimizer::DnaMappable;
use ferro_trade::strategy::{InitContext, RuntimeMarketContext, Strategy, TickContext};

use crate::config::HeliosConfigV3;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::gatekeeper::{MarketRegime, PrecomputedGateSeries, RegimeGatekeeper};
use crate::arbiter::{HeliosArbiter, AuctionStatus};
use crate::risk::{EntryPreparationResult, EntryRejectReason, RiskManager};
use tracing::warn;

use crate::telemetry::{DecisionCardFormatter, DefenseLedger};

/// Chiến lược Helios V3.3 - Clean Quant Architecture
#[derive(Clone, Debug)]
pub struct HeliosStrategyV3 {
    pub config: HeliosConfigV3,
    pub sensors: HeliosSensors,
    pub matrix: MarketMatrixV3,
    pub debug_mode: bool,
    pub arbiter: HeliosArbiter,
    pub telemetry_enabled: bool,
    pub last_decision_telemetry: Option<String>,
    /// Sổ Cái Quản Trị & Kiểm Toán Ma Trận Phòng Thủ Vốn (Zero-cost trong GA, Some trong Live/Paper)
    pub defense_ledger: Option<DefenseLedger>,
    /// Chữ ký và mốc thời gian của lần phát Thẻ Đỏ VETO gần nhất (hỗ trợ First-Strike & Suppression chống spam)
    pub last_veto_signature: Option<(String, i64)>,
    /// 🛡️ Chuỗi Gatekeeper tiền tính toán tuần tự `0..len` tại `init()` (xóa lỗi mất state `ChaosTracker::reset()` ở LIVE).
    pub gate_timeline: PrecomputedGateSeries,
}

impl HeliosStrategyV3 {
    /// Cấu hình bộ công tắc cô lập Scanner (mặc định bật 100%; dùng để cô lập lát cắt nghiên cứu).
    pub fn set_active_scanners(&mut self, mask: crate::arbiter::ActiveScanners) {
        self.arbiter.set_active_scanners(mask);
        if let Some(ref mut ledger) = self.defense_ledger {
            ledger.set_active_scanners(mask);
        }
    }

    /// Cấu hình bộ công tắc cô lập Regime giao dịch (mặc định bật 100%).
    pub fn set_active_regimes(&mut self, mask: crate::arbiter::ActiveRegimes) {
        self.arbiter.set_active_regimes(mask);
    }

    /// Chỉ định các trạng thái VETO thực sự từ đề xuất đã trigger (Tiểu chặng 4C-2 — Phương án B++ / C2):
    /// Loại trừ `RegimeIneligible` (phân luồng nền bình thường) để cắt spam Thẻ Đỏ giả và bảo toàn Hourly Heartbeat.
    #[inline]
    fn is_actionable_veto(status: AuctionStatus) -> bool {
        matches!(
            status,
            AuctionStatus::StructuralRiskVeto
                | AuctionStatus::LiquidationRiskVeto
                | AuctionStatus::FrictionalHurdleVeto
                | AuctionStatus::RiskRewardVeto
                | AuctionStatus::ConflictEliminated
        )
    }

    /// Nối thông điệp telemetry trong cùng 1 tick (mượn rời field để an toàn Borrow Checker, không ghi đè mất tin)
    #[inline]
    fn append_telemetry(slot: &mut Option<String>, msg: String) {
        match slot {
            Some(existing) => {
                existing.push('\n');
                existing.push_str(&msg);
            }
            None => *slot = Some(msg),
        }
    }

    /// Tính `mom_squeeze` hiện tại trên trục `bb_mom` cho `Hourly Heartbeat` (chỉ gọi khi `defense_ledger.is_some()`).
    #[inline]
    fn compute_mom_squeeze_opt(sensors: &HeliosSensors, i: usize, is_mom_active: bool) -> Option<f64> {
        if !is_mom_active {
            return None;
        }
        let bu = sensors.bb_mom_upper.get(i).copied().unwrap_or(f64::NAN);
        let bl = sensors.bb_mom_lower.get(i).copied().unwrap_or(f64::NAN);
        let atr = sensors.bb_mom_atr.get(i).copied().unwrap_or(f64::NAN);
        let sqz = crate::matrix::regime::compute_squeeze_point(bu, bl, atr, sensors.bb_mom_nbdev);
        if sqz.is_finite() {
            Some(sqz)
        } else {
            None
        }
    }
}

impl Strategy for HeliosStrategyV3 {
    fn new(_params: &HashMap<String, ParamValue>) -> Self {
        let mut arbiter = HeliosArbiter::new();
        // 🎯 5 PLAYBOOK CHỦ LỰC V3.3: Khởi tạo sẵn 1 lần duy nhất (Zero-Allocation ở runtime)
        arbiter.add_scanner(Box::new(scanners::trend_pb::TrendPBScanner));
        arbiter.add_scanner(Box::new(scanners::momentum_ignition::MomentumIgnitionScanner));
        arbiter.add_scanner(Box::new(scanners::reversal::ReversalScanner));
        arbiter.add_scanner(Box::new(scanners::absorption::AbsorptionScanner));
        arbiter.add_scanner(Box::new(scanners::range_osc::RangeOscScanner));
        // TODO(Sprint-4+): Tạm cô lập chỉ chạy MomentumIgnition khi hoàn thiện nền tảng Gatekeeper Dual-EMA + Momentum + Risk
        arbiter.active_scanners = crate::arbiter::ActiveScanners::only(crate::types::ScannerId::MomentumIgnition);

        Self {
            config: HeliosConfigV3::default(),
            sensors: HeliosSensors::default(),
            matrix: MarketMatrixV3::default(),
            debug_mode: std::env::var("HELIOS_DEBUG").is_ok(),
            arbiter,
            telemetry_enabled: false,
            last_decision_telemetry: None,
            defense_ledger: None,
            last_veto_signature: None,
            gate_timeline: PrecomputedGateSeries::default(),
        }
    }

    fn update_from_dna(&mut self, dna: &[f64]) {
        if dna.len() != HeliosConfigV3::DNA_WIDTH {
            warn!(
                "⚠️ [DNA LENGTH MISMATCH] Yêu cầu {} gen nhưng DNA có {} gen -> Bỏ qua nạp DNA không tương thích để chống crash/lệch chỉ mục!",
                HeliosConfigV3::DNA_WIDTH, dna.len()
            );
            return;
        }
        if !dna.iter().all(|v| v.is_finite()) {
            warn!(
                "⚠️ [DNA NON-FINITE GUARD] Phát hiện gen NaN/±Inf trong mảng DNA {} phần tử -> Bỏ qua nạp để bảo vệ toàn bộ cấu hình!",
                dna.len()
            );
            return;
        }
        self.config.update_from_dna(dna);
        // 🛡️ PA A1.5 & H-CFG-05: Khóa bất biến tập trung (Vi mô < Vĩ mô + thứ bậc Trailing Stop)
        self.config.enforce_invariants();

        // 🛡️ [TODO-AUDIT-NEW-53 / H-MOD-01]: Chỉ tái tính toán Ma trận khi sensors đã được nạp dữ liệu từ init()
        // Nếu sensors rỗng (ví dụ trước khi init trong BacktestBuilder::run_with_dna), giữ matrix ở trạng thái default để tránh cấp phát thừa.
        if !self.sensors.closes.is_empty() {
            self.matrix = MarketMatrixV3::from_sensors(&self.config, &self.sensors);
            // Xóa cache timeline cũ nếu DNA thay đổi sau init() để tránh đọc ngưỡng Gatekeeper cũ
            if !self.gate_timeline.is_empty() {
                self.gate_timeline = PrecomputedGateSeries::default();
            }
        }
    }

    fn update_market_context(&mut self, ctx: &RuntimeMarketContext) {
        let rb = &mut self.config.risk_management.risk_base;
        if let Some(v) = ctx.leverage {
            if v.is_finite() && (1.0..=2000.0).contains(&v) {
                rb.leverage = v;
            }
        }
        if let Some(v) = ctx.max_margin_pct {
            if v.is_finite() && v > 0.0 && v <= 0.99 {
                rb.max_margin_pct = v;
            }
        }
        if let Some(v) = ctx.risk_per_trade_pct {
            if v.is_finite() && v > 0.0 && v < 1.0 {
                rb.risk_per_trade_pct = v;
            }
        }
        if let Some(v) = ctx.min_order_usd {
            if v.is_finite() && v >= 0.0 {
                rb.min_order_usd = v;
            }
        }
        if let Some(v) = ctx.taker_fee_rate {
            if v.is_finite() && (0.0..0.05).contains(&v) {
                rb.taker_fee_rate = v;
            }
        }
        if let Some(v) = ctx.slippage_allowance_pct {
            if v.is_finite() && (0.0..0.10).contains(&v) {
                rb.slippage_allowance_pct = v;
            }
        }
        if let Some(v) = ctx.maintenance_margin_rate {
            if v.is_finite() && (0.0..0.50).contains(&v) {
                rb.maintenance_margin_rate = v;
            }
        }
        if let Some(v) = ctx.live_spread_pct {
            if v.is_finite() && (0.0..0.20).contains(&v) {
                rb.live_spread_pct = v;
            }
        }
        if let Some(v) = ctx.exchange_min_sl_pct {
            if v.is_finite() && (0.0..0.20).contains(&v) {
                rb.exchange_min_sl_pct = v;
            }
        }
    }

    fn init(&mut self, ctx: &mut InitContext) {
        // 🛡️ PA A1.5 & H-CFG-05: Khóa bất biến tập trung kèm khung cơ sở `Vi mô (>= Base) < Vĩ mô`
        let base_tf = ferro_trade::data::Timeframe::from_ms_exact(ctx.raw_data.base_bar_ms());
        self.config.enforce_invariants_for_base(base_tf);

        // 📡 [TẦNG 1 SENSORS]: Nạp và kiểm định cảm biến qua SensorManager (truyền kèm Dual-EMA MacroRegimeConfig)
        self.sensors = crate::sensors::SensorManager::init_sensors_with_macro(
            ctx,
            &self.config.indicators,
            &self.config.macro_regime,
        );
        self.matrix = MarketMatrixV3::from_sensors(&self.config, &self.sensors);
        // 🛡️ [V1-B] Precompute toàn bộ chuỗi Gatekeeper & Hysteresis 1 lần duy nhất tại init()
        self.gate_timeline = PrecomputedGateSeries::from_raw_data(
            ctx.raw_data,
            &self.sensors,
            &self.matrix,
            &self.config,
        );
    }

    fn next(&mut self, tick: &mut TickContext) {
        // Dọn khe telemetry của nến trước ngay đầu tick (0 memory leak, 0 rò tin cũ sang nến mới)
        if self.last_decision_telemetry.is_some() {
            self.last_decision_telemetry = None;
        }

        let i = tick.i;
        if self.sensors.atr_sl.len() <= i || self.matrix.chaos_index.len() <= i {
            return;
        }

        let pos = tick.position();
        let is_pos_open = pos.is_open();

        let log_risk = self.debug_mode || self.telemetry_enabled;

        // 1. Strict Exclusive Order: Quản lý Trailing Stop & Thoát ngay nếu đang có vị thế mở
        if is_pos_open {
            // Ghi nhận nhẹ trạng thái Gatekeeper & Heartbeat khi bật DefenseLedger (0 CPU trong GA)
            if let Some(ref mut ledger) = self.defense_ledger {
                ledger.set_base_bar_secs(self.sensors.base_bar_secs_or(tick));
                let candle_ts = tick
                    .data_view
                    .raw_cache()
                    .datetime
                    .get(i)
                    .copied()
                    .unwrap_or(0)
                    / 1_000_000;
                let price = tick.closes().get(i).copied().unwrap_or(0.0);
                let squeeze = self.matrix.squeeze_intensity.get(i).copied().unwrap_or(0.0);
                let dir_force = self.matrix.directional_force_or(i, &self.sensors);
                let is_mom_active = self.arbiter.active_scanners.allows(crate::types::ScannerId::MomentumIgnition);
                let mom_squeeze_opt = Self::compute_mom_squeeze_opt(&self.sensors, i, is_mom_active);
                let gate_eval = if !self.gate_timeline.is_empty() {
                    self.gate_timeline.get_or_anomaly(i)
                } else {
                    RegimeGatekeeper::evaluate(tick, &self.sensors, &self.matrix, &self.config)
                };

                if let Some(msg) = ledger.on_open_position_gate_tick_with_mom(
                    i,
                    candle_ts,
                    price,
                    &gate_eval,
                    dir_force,
                    squeeze,
                    mom_squeeze_opt,
                ) {
                    Self::append_telemetry(&mut self.last_decision_telemetry, msg);
                }
            }
            RiskManager::manage_trailing_stop(
                &self.config,
                &self.matrix,
                tick,
                &self.sensors,
                log_risk,
            );
            return;
        }

        // 🎯 KHỐI 3 (V1-B PrecomputedGateSeries):
        // Đọc GateEvaluation O(1) từ gate_timeline đã tiền tính toán ở init() (fallback evaluate() cho unit test bỏ qua init()).
        // Trong GA (telemetry_enabled = false, debug_mode = false, defense_ledger = None): kích hoạt 0-malloc SmallVec fast path!
        let gate_eval = if !self.gate_timeline.is_empty() {
            self.gate_timeline.get_or_anomaly(i)
        } else {
            RegimeGatekeeper::evaluate(tick, &self.sensors, &self.matrix, &self.config)
        };
        let record_ledger = self.telemetry_enabled || self.debug_mode || self.defense_ledger.is_some();
        let decision = self.arbiter.process_tick_with_gate(
            tick,
            &self.sensors,
            &self.matrix,
            &self.config,
            gate_eval,
            self.debug_mode,
            record_ledger,
        );

        let candle_ts = if self.defense_ledger.is_some() || self.telemetry_enabled {
            tick.data_view.raw_cache().datetime.get(tick.i).copied().unwrap_or(0) / 1_000_000
        } else {
            0
        };

        // 🛡️ THEO DÕI MA TRẬN PHÒNG THỦ VỐN (Zero-cost trong GA, Some trong Live/Paper)
        // Tái sử dụng trực tiếp decision.gate_eval, triệt tiêu hoàn toàn lệnh gọi Gatekeeper::evaluate lần 2!
        if let Some(ref mut ledger) = self.defense_ledger {
            ledger.set_base_bar_secs(self.sensors.base_bar_secs_or(tick));
            ledger.record_scanner_activity(tick.i, candle_ts, &decision);

            let is_mom_active = self
                .arbiter
                .active_scanners
                .allows(crate::types::ScannerId::MomentumIgnition);
            if is_mom_active {
                let mom_drop = crate::scanners::momentum_ignition::MomentumIgnitionScanner.diagnose_tick(
                    tick,
                    &self.sensors,
                    &self.matrix,
                    &self.config,
                    &decision.gate_eval,
                );
                ledger.on_momentum_tick(mom_drop);
            }

            // Tầng 1: Chuyển đổi trạng thái Gatekeeper (Vào bão / Ra bão)
            let squeeze = self.matrix.squeeze_intensity.get(tick.i).copied().unwrap_or(0.0);
            let dir_force = self.matrix.directional_force_or(tick.i, &self.sensors);
            let mom_squeeze_opt = Self::compute_mom_squeeze_opt(&self.sensors, tick.i, is_mom_active);

            if let Some(msg) = ledger.on_gatekeeper_tick(tick.i, candle_ts, &decision.gate_eval) {
                Self::append_telemetry(&mut self.last_decision_telemetry, msg);
            } else {
                let price = tick.closes().get(tick.i).copied().unwrap_or(0.0);
                if let Some(hb_msg) = ledger.check_hourly_heartbeat_with_mom(
                    tick.i,
                    candle_ts,
                    price,
                    &decision.gate_eval,
                    dir_force,
                    squeeze,
                    mom_squeeze_opt,
                ) {
                    Self::append_telemetry(&mut self.last_decision_telemetry, hb_msg);
                }
            }

            // Tầng 2: Chốt chặn Boundary Guard của TrendPB — chỉ ghi nhận khi thị trường thật sự đang ở chế độ Trending
            // và TrendPullback đang được bật (tránh đếm veto ảo khi cô lập Scanner khác)
            if self.arbiter.active_scanners.allows(crate::types::ScannerId::TrendPullback)
                && decision.gate_eval.passed
                && decision.gate_eval.regime == MarketRegime::Trending
            {
                let pb_cfg = &self.config.tactical_sniper.pullback;
                let z_score = self.sensors.z_score_trend.get(tick.i).copied().unwrap_or(f64::NAN);
                if dir_force.is_finite() && z_score.is_finite() {
                    ledger.on_trend_pb_tick(
                        dir_force,
                        pb_cfg.effective_min_directional_force(),
                        z_score,
                        pb_cfg.effective_max_boundary_z(),
                    );
                }
            }
        }

        if decision.is_approved {
            // 🛡️ [ARCH-COOLDOWN-SEPARATION]: Bot Engine (AssetActor) độc quyền Cooldown theo Net PnL.
            // RiskManager::prepare_entry_order lo trọn thẩm định Fail-Closed SL/TP & định cỡ Equity Risk-Parity sau ma sát.
            let plan = match RiskManager::prepare_entry_order(
                &self.config,
                &decision,
                tick,
                log_risk,
            ) {
                EntryPreparationResult::Approved(plan) => plan,
                EntryPreparationResult::Rejected(reason) => {
                    match reason {
                        EntryRejectReason::BelowMinNotional {
                            target_notional,
                            min_order_usd,
                        } => {
                            if let Some(ref mut ledger) = self.defense_ledger {
                                ledger.on_below_min_notional();
                            }
                            if self.debug_mode || self.telemetry_enabled {
                                let drop_msg = format!(
                                    "🛑 [BELOW MIN NOTIONAL] Bar: {} | Winner: {:?} | Signal: {:?} | Target: ${:.2} < Min: ${:.2}",
                                    i, decision.winning_scanner, decision.final_signal, target_notional, min_order_usd
                                );
                                warn!("{}", drop_msg);
                                if self.telemetry_enabled {
                                    Self::append_telemetry(&mut self.last_decision_telemetry, drop_msg);
                                }
                            }
                        }
                        EntryRejectReason::InvalidInputs => {
                            if self.debug_mode || self.telemetry_enabled {
                                let drop_msg = format!(
                                    "⚠️ [RISK ENTRY DROPPED] Bar: {} | Winner: {:?} | Signal: {:?} | prepare_entry_order returned InvalidInputs",
                                    i, decision.winning_scanner, decision.final_signal
                                );
                                warn!("{}", drop_msg);
                                if self.telemetry_enabled {
                                    Self::append_telemetry(&mut self.last_decision_telemetry, drop_msg);
                                }
                            }
                        }
                    }
                    return;
                }
            };

            let sl_floor_note = if plan.was_sl_widened_to_floor {
                if let Some(ref mut ledger) = self.defense_ledger {
                    ledger.on_sl_widened_to_floor();
                }
                Some("WIDENED: SL_FLOOR")
            } else {
                None
            };

            if plan.is_long {
                tick.buy(Some(plan.size_fraction), None, None, Some(plan.policy), plan.tag);
            } else {
                tick.sell(Some(plan.size_fraction), None, None, Some(plan.policy), plan.tag);
            }

            // 🎯 QUANT DECISION TELEMETRY: Dựng biên bản kiểm toán quyết định phê duyệt mở lệnh
            if self.telemetry_enabled {
                Self::append_telemetry(
                    &mut self.last_decision_telemetry,
                    DecisionCardFormatter::format_approved_card(
                        tick,
                        &self.sensors,
                        &self.matrix,
                        plan.signal,
                        &decision,
                        plan.entry_price,
                        plan.initial_sl,
                        plan.size_fraction,
                        plan.leverage,
                        sl_floor_note,
                    ),
                );
            }
        } else {
            // Cập nhật Sổ Cái các cú VETO từ chối mở lệnh
            if let Some(ref mut ledger) = self.defense_ledger {
                ledger.on_auction_decision(&decision);
            }

            // 🛑 QUANT DECISION TELEMETRY: Xuất Thẻ Đỏ VETO khi có đề xuất thực sự bị chặn bởi
            // Sniper/Liquidation/EV Hurdle Guard hoặc đối đầu hòa ConflictEliminated (duyệt 1 lượt DRY)
            if self.telemetry_enabled {
                if let Some(primary) = decision
                    .auction_ledger
                    .iter()
                    .find(|c| Self::is_actionable_veto(c.status))
                {
                    let primary_veto = format!("{}:{:?}", primary.scanner_id.as_str(), primary.status);

                    // Giao thức First-Strike & Suppression: Chỉ xuất thẻ lần đầu; nén nếu lặp lại cùng lý do trong vòng 30 phút
                    // An toàn tuyệt đối giữa 2 chế độ timestamp thật (ms) và fallback bar_idx (khi mất timestamp)
                    let should_emit = match &self.last_veto_signature {
                        Some((last_sig, last_ts)) if last_sig == &primary_veto => {
                            if candle_ts > 0 && *last_ts > 0 {
                                candle_ts.saturating_sub(*last_ts) >= 30 * 60 * 1000
                            } else if candle_ts == 0 && *last_ts >= 0 && (*last_ts as usize) <= tick.i {
                                tick.i.saturating_sub(*last_ts as usize) >= 30
                            } else {
                                true
                            }
                        }
                        _ => true,
                    };

                    if should_emit {
                        let record_ts = if candle_ts > 0 { candle_ts } else { tick.i as i64 };
                        self.last_veto_signature = Some((primary_veto, record_ts));
                        let price = tick.closes().get(tick.i).copied().unwrap_or(0.0);
                        let leverage = self.config.risk_management.risk_base.leverage.max(1.0);
                        Self::append_telemetry(
                            &mut self.last_decision_telemetry,
                            DecisionCardFormatter::format_veto_card(
                                tick,
                                &self.sensors,
                                &self.matrix,
                                &decision,
                                price,
                                leverage,
                            ),
                        );
                    }
                }
            }
        }
    }

    fn set_telemetry_enabled(&mut self, enabled: bool) {
        self.telemetry_enabled = enabled;
        if enabled {
            let active_scanners = self.arbiter.active_scanners;
            self.defense_ledger
                .get_or_insert_with(DefenseLedger::new)
                .set_active_scanners(active_scanners);
        } else {
            self.defense_ledger = None;
            self.last_decision_telemetry = None;
            self.last_veto_signature = None;
        }
    }

    fn take_decision_telemetry(&mut self) -> Option<String> {
        self.last_decision_telemetry.take()
    }

    fn get_defense_summary(&self) -> Option<String> {
        self.defense_ledger.as_ref().map(|l| l.format_summary_table())
    }

    fn get_gatekeeper_zones_json(&self) -> Option<String> {
        self.defense_ledger.as_ref().map(|l| l.export_zones_json())
    }
}


impl Default for HeliosStrategyV3 {
    fn default() -> Self {
        Self::new(&std::collections::HashMap::new())
    }
}

#[cfg(test)]
mod market_context_tests {
    use super::*;

    #[test]
    fn test_update_market_context_valid_bounds_and_zero_allowed() {
        let mut strat = HeliosStrategyV3::default();

        // Chấp nhận mọi giá trị hợp lệ bao gồm 0.0 cho Spot/Forex (mmr = 0.0, min_order_usd = 0.0, fee = 0.0)
        let ctx = RuntimeMarketContext {
            leverage: Some(50.0),
            max_margin_pct: Some(0.10),
            risk_per_trade_pct: Some(0.02),
            min_order_usd: Some(0.0),
            taker_fee_rate: Some(0.0),
            slippage_allowance_pct: Some(0.0005),
            maintenance_margin_rate: Some(0.0),
            live_spread_pct: Some(0.0012),
            exchange_min_sl_pct: Some(0.0003),
        };
        strat.update_market_context(&ctx);

        let rb = &strat.config.risk_management.risk_base;
        assert_eq!(rb.leverage, 50.0);
        assert_eq!(rb.max_margin_pct, 0.10);
        assert_eq!(rb.risk_per_trade_pct, 0.02);
        assert_eq!(rb.min_order_usd, 0.0);
        assert_eq!(rb.taker_fee_rate, 0.0);
        assert_eq!(rb.slippage_allowance_pct, 0.0005);
        assert_eq!(rb.maintenance_margin_rate, 0.0);
        assert_eq!(rb.live_spread_pct, 0.0012);
        assert_eq!(rb.exchange_min_sl_pct, 0.0003);
    }

    #[test]
    fn test_update_market_context_rejects_nan_inf_and_invalid_ranges() {
        let mut strat = HeliosStrategyV3::default();
        let before = strat.config.risk_management.risk_base.clone();

        let bad_ctx = RuntimeMarketContext {
            leverage: Some(f64::NAN),
            max_margin_pct: Some(1.5),
            risk_per_trade_pct: Some(-0.01),
            min_order_usd: Some(-5.0),
            taker_fee_rate: Some(0.10),
            slippage_allowance_pct: Some(f64::INFINITY),
            maintenance_margin_rate: Some(0.60),
            live_spread_pct: Some(-0.001),
            exchange_min_sl_pct: Some(0.50),
        };
        strat.update_market_context(&bad_ctx);

        let after = &strat.config.risk_management.risk_base;
        assert_eq!(after.leverage, before.leverage);
        assert_eq!(after.max_margin_pct, before.max_margin_pct);
        assert_eq!(after.risk_per_trade_pct, before.risk_per_trade_pct);
        assert_eq!(after.min_order_usd, before.min_order_usd);
        assert_eq!(after.taker_fee_rate, before.taker_fee_rate);
        assert_eq!(after.slippage_allowance_pct, before.slippage_allowance_pct);
        assert_eq!(after.maintenance_margin_rate, before.maintenance_margin_rate);
        assert_eq!(after.live_spread_pct, before.live_spread_pct);
        assert_eq!(after.exchange_min_sl_pct, before.exchange_min_sl_pct);
    }

    #[test]
    fn test_update_market_context_is_orthogonal_to_dna() {
        let mut strat = HeliosStrategyV3::default();
        let ctx = RuntimeMarketContext {
            leverage: Some(35.0),
            max_margin_pct: Some(0.12),
            risk_per_trade_pct: Some(0.025),
            min_order_usd: Some(105.0),
            maintenance_margin_rate: Some(0.0065),
            live_spread_pct: Some(0.0008),
            ..Default::default()
        };
        strat.update_market_context(&ctx);

        let dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
        strat.update_from_dna(&dna);

        let rb = &strat.config.risk_management.risk_base;
        assert_eq!(rb.leverage, 35.0);
        assert_eq!(rb.max_margin_pct, 0.12);
        assert_eq!(rb.risk_per_trade_pct, 0.025);
        assert_eq!(rb.min_order_usd, 105.0);
        assert_eq!(rb.maintenance_margin_rate, 0.0065);
        assert_eq!(rb.live_spread_pct, 0.0008);
    }

    #[test]
    fn test_sprint0_isolation_masks_default_all_and_filtering() {
        use crate::arbiter::{ActiveRegimes, ActiveScanners};
        use crate::types::ScannerId;

        let default_strat = HeliosStrategyV3::default();
        assert_eq!(
            default_strat.arbiter.active_scanners,
            ActiveScanners::only(ScannerId::MomentumIgnition)
        );
        assert_eq!(default_strat.arbiter.active_regimes, ActiveRegimes::all());

        let mut isolated = HeliosStrategyV3::default();
        isolated.set_telemetry_enabled(true);
        isolated.set_active_scanners(ActiveScanners::only(ScannerId::MomentumIgnition));
        isolated.set_active_regimes(ActiveRegimes::only_trending());

        assert!(isolated.arbiter.active_scanners.allows(ScannerId::MomentumIgnition));
        assert!(!isolated.arbiter.active_scanners.allows(ScannerId::TrendPullback));
        assert!(isolated.arbiter.active_regimes.allows(MarketRegime::Trending));
        assert!(!isolated.arbiter.active_regimes.allows(MarketRegime::RangeBound));
        assert!(!isolated.arbiter.active_regimes.allows(MarketRegime::Neutral));
        assert_eq!(
            isolated.defense_ledger.as_ref().unwrap().active_scanners,
            ActiveScanners::only(ScannerId::MomentumIgnition)
        );
    }

    #[test]
    fn test_v1b_strategy_init_precomputes_gate_timeline_for_next() {
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use ferro_trade::data::{DataView, RawDataCache};
        use smallvec::SmallVec;

        let len = 300;
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let mut dt = Vec::with_capacity(len);
        let mut o = Vec::with_capacity(len);
        let mut h = Vec::with_capacity(len);
        let mut l = Vec::with_capacity(len);
        let mut c = Vec::with_capacity(len);
        let mut v = Vec::with_capacity(len);
        let mut price = 100.0;
        for idx in 0..len {
            dt.push(start_ns + (idx as i64) * 60_000_000_000);
            let open = price;
            let close = price + 0.05 * ((idx as f64) * 0.1).sin();
            o.push(open);
            h.push(open.max(close) + 0.1);
            l.push((open.min(close) - 0.1).max(1.0));
            c.push(close);
            v.push(1000.0 + (idx % 10) as f64 * 10.0);
            price = close;
        }
        let raw_cache = RawDataCache::from_vectors(dt, o, h, l, c, v);
        let data_view = DataView::new(raw_cache.clone());
        let mut indicator_manager = IndicatorManager::new();
        let cache = ferro_trade::data::global_cache::GlobalCache::new(Default::default());
        let mut init_ctx = InitContext {
            raw_data: &raw_cache,
            data_view: &data_view,
            cache: &cache,
            indicator_manager: &mut indicator_manager,
        };

        let mut strat = HeliosStrategyV3::default();
        strat.config.indicators.macro_timeframe = ferro_trade::data::Timeframe::T15m;
        strat.config.indicators.bbands_momentum.timeframe = ferro_trade::data::Timeframe::T15m;
        strat.config.macro_regime.ema_slow_hours = 12.0;
        strat.config.macro_regime.ema_fast_ratio = 0.40;
        strat.set_telemetry_enabled(true);
        strat.init(&mut init_ctx);

        assert_eq!(strat.gate_timeline.len(), len);

        let trades = Vec::new();
        let mut actions = SmallVec::new();
        let mut tick_closed = TickContext {
            i: len - 1,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        strat.next(&mut tick_closed);

        let mut open_pos = Position::default();
        open_pos.size = 1.0;
        let mut tick_open = TickContext {
            i: len - 1,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: open_pos,
        };
        strat.next(&mut tick_open);

        let ledger = strat.defense_ledger.as_ref().unwrap();
        assert_eq!(ledger.observed_bars, 2);
    }

    #[test]
    fn test_v1c_strategy_wires_momentum_funnel_and_mom_sqz_heartbeat() {
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use ferro_trade::data::{DataView, RawDataCache};
        use smallvec::SmallVec;

        let len = 1500;
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let mut dt = Vec::with_capacity(len);
        let mut o = Vec::with_capacity(len);
        let mut h = Vec::with_capacity(len);
        let mut l = Vec::with_capacity(len);
        let mut c = Vec::with_capacity(len);
        let mut v = Vec::with_capacity(len);
        let mut price = 100.0;
        for idx in 0..len {
            dt.push(start_ns + (idx as i64) * 60_000_000_000);
            let open = price;
            let close = price + 0.05 * ((idx as f64) * 0.1).sin();
            o.push(open);
            h.push(open.max(close) + 0.1);
            l.push((open.min(close) - 0.1).max(1.0));
            c.push(close);
            v.push(1000.0 + (idx % 10) as f64 * 10.0);
            price = close;
        }
        let raw_cache = RawDataCache::from_vectors(dt, o, h, l, c, v);
        let data_view = DataView::new(raw_cache.clone());
        let mut indicator_manager = IndicatorManager::new();
        let cache = ferro_trade::data::global_cache::GlobalCache::new(Default::default());
        let mut init_ctx = InitContext {
            raw_data: &raw_cache,
            data_view: &data_view,
            cache: &cache,
            indicator_manager: &mut indicator_manager,
        };

        let mut strat = HeliosStrategyV3::default();
        strat.config.indicators.macro_timeframe = ferro_trade::data::Timeframe::T15m;
        strat.config.indicators.bbands_momentum.timeframe = ferro_trade::data::Timeframe::T15m;
        strat.config.macro_regime.ema_slow_hours = 12.0;
        strat.config.macro_regime.ema_fast_ratio = 0.40;
        strat.set_telemetry_enabled(true);
        strat.init(&mut init_ctx);

        let trades = Vec::new();
        let mut actions = SmallVec::new();
        let mut tick_t0 = TickContext {
            i: len - 100,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        strat.next(&mut tick_t0);

        let mut tick_t60 = TickContext {
            i: len - 1,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        strat.next(&mut tick_t60);

        let hb = strat.take_decision_telemetry().expect("Sau >60 phút ổn định phải phát Heartbeat!");
        assert!(hb.contains("[MARKET HEARTBEAT"), "Actual: {}", hb);
        assert!(hb.contains("| MomSqz:"), "Heartbeat phải kèm MomSqz khi MomentumIgnition bật! Actual: {}", hb);
        let ledger = strat.defense_ledger.as_ref().unwrap();
        assert_eq!(ledger.momentum_funnel.total(), 2);
        let summary = ledger.format_summary_table();
        assert!(summary.contains("MOMENTUM_IGN INTERNAL GATE FUNNEL"), "Actual:\n{}", summary);

        // Khi tắt telemetry (chế độ GA): defense_ledger == None
        strat.set_telemetry_enabled(false);
        assert!(strat.defense_ledger.is_none());
        strat.next(&mut tick_t60);
        assert!(strat.take_decision_telemetry().is_none());
    }
}

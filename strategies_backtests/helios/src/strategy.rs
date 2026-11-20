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
use ferro_trade::strategy::{InitContext, Strategy, TickContext};

use crate::config::HeliosConfigV3;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::arbiter::{HeliosArbiter, AuctionStatus};
use crate::risk::RiskManager;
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
        self.config.update_from_dna(dna);
        // 🛡️ TASK-MAT-05: Đồng bộ hóa cấu hình Keltner timeframe theo BBands
        self.config.indicators.keltner.timeframe = self.config.indicators.bbands.timeframe;
        // 🛡️ TODO-AUDIT-NEW-60 (H-CFG-05): Khóa bất biến thứ bậc phân tầng Trailing Stop (tight <= normal <= loose)
        self.config.risk_management.stop_management.enforce_tsl_hierarchy();

        // 🛡️ [TODO-AUDIT-NEW-53 / H-MOD-01]: Chỉ tái tính toán Ma trận khi sensors đã được nạp dữ liệu từ init()
        // Nếu sensors rỗng (ví dụ trước khi init trong BacktestBuilder::run_with_dna), giữ matrix ở trạng thái default để tránh cấp phát thừa.
        if !self.sensors.closes.is_empty() {
            self.matrix = MarketMatrixV3::from_sensors(&self.config, &self.sensors);
        }
    }

    fn init(&mut self, ctx: &mut InitContext) {
        // 🛡️ TASK-MAT-05: Khóa cứng đồng bộ 100% Timeframe của Keltner Channel theo Bollinger Bands (Serde-Safe)
        self.config.indicators.keltner.timeframe = self.config.indicators.bbands.timeframe;
        // 🛡️ TODO-AUDIT-NEW-60 (H-CFG-05): Khóa bất biến thứ bậc phân tầng Trailing Stop khi khởi tạo
        self.config.risk_management.stop_management.enforce_tsl_hierarchy();

        // 📡 [TẦNG 1 SENSORS]: Nạp và kiểm định cảm biến qua SensorManager
        self.sensors = crate::sensors::SensorManager::init_sensors(ctx, &self.config.indicators);
        self.matrix = MarketMatrixV3::from_sensors(&self.config, &self.sensors);
    }

    fn next(&mut self, tick: &mut TickContext) {
        let i = tick.i;
        if self.sensors.atr_sl.len() <= i || self.matrix.chaos_index.len() <= i {
            return;
        }

        let pos = tick.position();
        let is_pos_open = pos.is_open();

        // 1. Strict Exclusive Order: Quản lý Trailing Stop & Thoát ngay nếu đang có vị thế mở
        if is_pos_open {
            RiskManager::manage_trailing_stop(
                &self.config,
                &self.matrix,
                tick,
                &self.sensors,
                self.debug_mode,
            );
            return;
        }

        // 🎯 KHỐI 3 (TASK-ARB-05 / TODO-AUDIT-NEW-54): Đánh giá Gatekeeper & Đấu thầu tập trung 1 lần duy nhất tại Arbiter
        let decision = self.arbiter.process_tick(tick, &self.sensors, &self.matrix, &self.config, self.debug_mode);

        // 🛡️ THEO DÕI MA TRẬN PHÒNG THỦ VỐN (Zero-cost trong GA, Some trong Live/Paper)
        // Tái sử dụng trực tiếp decision.gate_eval, triệt tiêu hoàn toàn lệnh gọi Gatekeeper::evaluate lần 2!
        if let Some(ref mut ledger) = self.defense_ledger {
            // Tầng 1: Chuyển đổi trạng thái Gatekeeper (Vào bão / Ra bão)
            let candle_ts = tick.data_view.raw_cache().datetime.get(tick.i).copied().unwrap_or(0) / 1_000_000;
            let squeeze = self.matrix.squeeze_intensity.get(tick.i).copied().unwrap_or(0.0);
            let dir_force = self.matrix.directional_force_or(tick.i, &self.sensors);

            if let Some(msg) = ledger.on_gatekeeper_tick(tick.i, candle_ts, &decision.gate_eval) {
                self.last_decision_telemetry = Some(msg);
            } else if self.last_decision_telemetry.is_none() {
                let price = tick.closes().get(tick.i).copied().unwrap_or(0.0);
                if let Some(hb_msg) = ledger.check_hourly_heartbeat(tick.i, candle_ts, price, &decision.gate_eval, dir_force, squeeze) {
                    self.last_decision_telemetry = Some(hb_msg);
                }
            }

            // Tầng 2: Chốt chặn Boundary Guard của TrendPB (Gatekeeper đã phân tách Trending nên không còn cổng Squeeze riêng)
            let pb_cfg = &self.config.tactical_sniper.pullback;
            let z_score = self.sensors.z_score.get(tick.i).copied().unwrap_or(0.0);
            ledger.on_trend_pb_tick(
                squeeze,
                1.0,
                dir_force,
                pb_cfg.min_directional_force.max(1e-4),
                z_score,
                pb_cfg.max_boundary_z,
            );
        }

        if decision.is_approved {
            // 🛡️ [ARCH-COOLDOWN-SEPARATION]: Bot Engine (AssetActor) độc quyền Cooldown theo Net PnL.
            // RiskManager::prepare_entry_order lo trọn thẩm định SL thanh lý & định cỡ $Risk Parity sau ma sát.
            let Some(plan) = RiskManager::prepare_entry_order(
                &self.config,
                &decision,
                tick,
                &self.sensors,
                self.debug_mode,
            ) else {
                return;
            };

            let sl_clamped_note = if plan.was_sl_clamped_to_liq {
                if let Some(ref mut ledger) = self.defense_ledger {
                    ledger.on_sl_clamped(true);
                }
                Some("CLAMPED: LIQ GUARD")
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
                self.last_decision_telemetry = Some(DecisionCardFormatter::format_approved_card(
                    tick,
                    &self.sensors,
                    &self.matrix,
                    plan.signal,
                    &decision,
                    plan.entry_price,
                    plan.initial_sl,
                    plan.size_fraction,
                    plan.leverage,
                    sl_clamped_note,
                ));
            }
        } else {
            // Cập nhật Sổ Cái các cú VETO từ chối mở lệnh
            if let Some(ref mut ledger) = self.defense_ledger {
                ledger.on_auction_decision(&decision);
            }

            // 🛑 QUANT DECISION TELEMETRY: Xuất Thẻ Đỏ VETO nếu có proposal bị Sniper Guard, Liquidation Guard, Phân luồng Thẩm quyền hoặc Gatekeeper VETO
            if self.telemetry_enabled {
                let has_structural_veto = decision.auction_ledger.iter().any(|c| {
                    c.status == AuctionStatus::StructuralRiskVeto
                        || c.status == AuctionStatus::LiquidationRiskVeto
                        || matches!(c.status, AuctionStatus::RegimeIneligible(_))
                        || c.status == AuctionStatus::FrictionalHurdleVeto
                });
                let has_candidates = decision.auction_ledger.iter().any(|c| c.status != AuctionStatus::NotTriggered);
                if has_structural_veto || (decision.gate_veto.is_some() && has_candidates) {
                    let candle_ts = tick.data_view.raw_cache().datetime.get(tick.i).copied().unwrap_or(0) / 1_000_000;

                    // Tạo chữ ký VETO đại diện: Scanner đầu tiên bị veto + Trạng thái
                    let primary_veto = decision.auction_ledger.iter()
                        .find(|c| c.status != AuctionStatus::NotTriggered && c.status != AuctionStatus::LowConfidence)
                        .map(|c| format!("{}:{:?}", c.scanner_id.as_str(), c.status))
                        .unwrap_or_else(|| format!("GATE:{:?}", decision.gate_veto));

                    // Giao thức First-Strike & Suppression: Chỉ xuất thẻ lần đầu; nén nếu lặp lại cùng lý do trong vòng 30 phút
                    let should_emit = match &self.last_veto_signature {
                        Some((last_sig, last_ts)) => {
                            if last_sig == &primary_veto {
                                if candle_ts > 0 && *last_ts > 0 {
                                    candle_ts.saturating_sub(*last_ts) >= 30 * 60 * 1000
                                } else {
                                    tick.i.saturating_sub(*last_ts as usize) >= 30
                                }
                            } else {
                                true
                            }
                        }
                        None => true,
                    };

                    if should_emit {
                        let record_ts = if candle_ts > 0 { candle_ts } else { tick.i as i64 };
                        self.last_veto_signature = Some((primary_veto, record_ts));
                        let price = tick.closes().get(tick.i).copied().unwrap_or(0.0);
                        let leverage = self.config.risk_management.risk_base.leverage.max(1.0);
                        self.last_decision_telemetry = Some(DecisionCardFormatter::format_veto_card(
                            tick,
                            &self.sensors,
                            &self.matrix,
                            &decision,
                            price,
                            leverage,
                        ));
                    }
                }
            }
        }
    }

    fn set_telemetry_enabled(&mut self, enabled: bool) {
        self.telemetry_enabled = enabled;
        self.defense_ledger = if enabled { Some(DefenseLedger::new()) } else { None };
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

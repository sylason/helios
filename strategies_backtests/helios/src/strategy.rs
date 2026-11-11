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

/// Tương thích ngược: Re-export toàn bộ module cũ từ `core_v3` trỏ về các module phẳng tại crate root.
pub mod core_v3 {
    pub use super::HeliosStrategyV3;
    pub use crate::scanners as scanners;
    pub use crate::sensors as sensors;
    pub use crate::matrix as matrix;
    pub use crate::gatekeeper as gatekeeper;
    pub use crate::arbiter as arbiter;
    pub use crate::risk as risk;
    pub use crate::config as config;
    pub use crate::telemetry as telemetry;
    pub use crate::sensors::normalizer as normalization;
}

use std::collections::HashMap;

use ferro_trade::optimizer::params::ParamValue;
use ferro_trade::optimizer::DnaMappable;
use ferro_trade::strategy::{InitContext, Strategy, TickContext};
use ferro_trade::broker::policies::RiskPolicy;

use crate::config::HeliosConfigV3;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::arbiter::{HeliosArbiter, SignalType, ScannerId, AuctionStatus};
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

        // 1. Quản lý Rủi ro / Trailing Stop (Chạy mỗi nến khi có vị thế)
        RiskManager::manage_trailing_stop(
            &self.config,
            &self.matrix,
            tick,
            &self.sensors,
            self.debug_mode
        );

        // 2. Strict Exclusive Order: Nếu đang có vị thế mở thì không mở lệnh mới
        if is_pos_open {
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
            let kama_slope = self.matrix.kama_slope_atr.get(tick.i).copied()
                .unwrap_or_else(|| self.sensors.kama_slope_adj.get(tick.i).copied().unwrap_or(0.0));

            if let Some(msg) = ledger.on_gatekeeper_tick(tick.i, candle_ts, &decision.gate_eval) {
                self.last_decision_telemetry = Some(msg);
            } else if self.last_decision_telemetry.is_none() {
                let price = tick.closes().get(tick.i).copied().unwrap_or(0.0);
                if let Some(hb_msg) = ledger.check_hourly_heartbeat(tick.i, candle_ts, price, &decision.gate_eval, kama_slope, squeeze) {
                    self.last_decision_telemetry = Some(hb_msg);
                }
            }

            // Tầng 2: Chốt chặn Boundary Guard & Chop Zone của TrendPB
            let pb_cfg = &self.config.tactical_sniper.pullback;
            let z_score = self.sensors.z_score.get(tick.i).copied().unwrap_or(0.0);
            ledger.on_trend_pb_tick(
                squeeze,
                pb_cfg.max_squeeze_intensity,
                kama_slope,
                pb_cfg.kama_slope_threshold.max(1e-4),
                z_score,
                pb_cfg.max_boundary_z,
            );
        }

        if decision.is_approved {
            if let Some(signal) = decision.final_signal {
                // 4. [ARCH-COOLDOWN-SEPARATION]: Cầu Dao Cooldown VETO được độc quyền sở hữu và thực thi
                // bởi Bot Engine (AssetActor) dựa trên PnL thực tế của tài khoản (Net PnL).
                // Helios Strategy chuyên tâm 100% vào việc sinh tín hiệu Alpha, không tự ý can thiệp Cooldown.
                let leverage = self.config.risk_management.risk_base.leverage.max(1.0);
                let is_long = signal == SignalType::Long;
                
                // [FLAW-TSL.8: FALLBACK HIERARCHY]
                // Đọc trần ROE của Playbook chiến thắng, fallback về default_sl_roe_cap nếu không có tag
                let playbook_max_sl_roe = match decision.winning_scanner {
                    Some(ScannerId::TrendPullback) => self.config.tactical_sniper.pullback.max_initial_sl_pct,
                    Some(ScannerId::MomentumIgnition) => self.config.tactical_sniper.momentum.max_initial_sl_pct,
                    Some(ScannerId::RangeOscillator) => self.config.tactical_sniper.range.max_initial_sl_pct,
                    Some(ScannerId::ClimaxReversal) => self.config.tactical_sniper.reversal.max_initial_sl_pct,
                    Some(ScannerId::AnomalyFade) => self.config.tactical_sniper.anomaly.max_initial_sl_pct,
                    Some(ScannerId::AbsorptionScout) => self.config.tactical_sniper.absorption.max_initial_sl_pct,
                    None => self.config.risk_management.stop_management.default_sl_roe_cap,
                };

                let min_initial_sl_pct = self.config.risk_management.stop_management.min_initial_sl_pct;
                let risk_base = &self.config.risk_management.risk_base;

                let raw_sl = decision.final_sl.unwrap_or_else(|| {
                    RiskManager::get_initial_sl(
                        tick,
                        &self.sensors,
                        is_long,
                        self.config.risk_management.stop_management.base_sl_atr,
                        playbook_max_sl_roe,
                        min_initial_sl_pct,
                        leverage,
                        risk_base.maintenance_margin_rate,
                        risk_base.taker_fee_rate,
                        risk_base.liquidation_buffer_ratio,
                    )
                });
                
                let price = tick.closes()[tick.i];
                let initial_sl = RiskManager::clamp_sl_price(
                    price,
                    raw_sl,
                    is_long,
                    playbook_max_sl_roe,
                    min_initial_sl_pct,
                    leverage,
                    risk_base.maintenance_margin_rate,
                    risk_base.taker_fee_rate,
                    risk_base.liquidation_buffer_ratio,
                );

                // 🛡️ [TODO-AUDIT-NEW-37]: Định cỡ vị thế động theo $Risk Parity (Dynamic De-leverage)
                // Tính toán size dựa trên khoảng cách SL thực tế đã được kẹp an toàn.
                let size = RiskManager::calculate_dynamic_size(
                    tick.equity, 
                    risk_base.percent_per_trade, 
                    price,
                    initial_sl,
                    leverage,
                    risk_base.min_order_usd, 
                    risk_base.max_cap_fraction,
                );

                // Chốt chặn Capital Starvation Guard (TODO-MATH-03):
                // Nếu tài khoản không đủ vốn để đạt min_order_usd hoặc size không hợp lệ,
                // hủy bỏ mở lệnh ngay lập tức để không gửi lệnh ảo tick.buy/sell(Some(0.0))
                // và triệt tiêu nguy cơ downstream nhầm tưởng size None rồi All-in 100%.
                if size <= 0.0 || !size.is_finite() {
                    if self.debug_mode {
                        warn!(
                            "🛑 [CAPITAL STARVATION VETO] Bar: {} | Equity: {:.2} | Lev: {:.1}x | Signal: {:?} -> Size <= 0.0 (Order Aborted)",
                            tick.i, tick.equity, leverage, signal
                        );
                    }
                    return;
                }
                
                // Ghi nhận kẹp SL vào Sổ cái nếu có
                let hard_cap_sl = RiskManager::clamp_sl_price(
                    price,
                    raw_sl,
                    is_long,
                    0.15,
                    min_initial_sl_pct,
                    leverage,
                    risk_base.maintenance_margin_rate,
                    risk_base.taker_fee_rate,
                    risk_base.liquidation_buffer_ratio,
                );
                let is_hard_clamped = (raw_sl - hard_cap_sl).abs() > 1e-4;
                let is_playbook_clamped = (raw_sl - initial_sl).abs() > 1e-4;
                let sl_clamped_note = if is_hard_clamped {
                    if let Some(ref mut ledger) = self.defense_ledger {
                        ledger.on_sl_clamped(true);
                    }
                    Some("CLAMPED: HARD ROE CAP 15%")
                } else if is_playbook_clamped {
                    if let Some(ref mut ledger) = self.defense_ledger {
                        ledger.on_sl_clamped(false);
                    }
                    Some("CLAMPED: PLAYBOOK CAP")
                } else {
                    None
                };

                let tag = decision.winning_scanner.map(|s| s.as_str().to_string());

                let policy = Some(RiskPolicy::FixedPrice {
                    sl_price: Some(initial_sl),
                    tp_price: decision.final_tp,
                });

                if is_long {
                    tick.buy(Some(size), None, None, policy, tag);
                } else {
                    tick.sell(Some(size), None, None, policy, tag);
                }

                // 🎯 QUANT DECISION TELEMETRY: Dựng biên bản kiểm toán quyết định phê duyệt mở lệnh
                if self.telemetry_enabled {
                    self.last_decision_telemetry = Some(DecisionCardFormatter::format_approved_card(
                        tick,
                        &self.sensors,
                        &self.matrix,
                        signal,
                        &decision,
                        price,
                        initial_sl,
                        size,
                        leverage,
                        sl_clamped_note,
                    ));
                }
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
                        let price = tick.closes()[tick.i];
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

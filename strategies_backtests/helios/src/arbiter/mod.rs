// strategies_backtests/helios/src/arbiter/mod.rs

pub mod types;
pub mod confidence;
pub mod eligibility;
pub mod ev_hurdle;
pub mod auction;

pub use types::*;
pub use confidence::*;
pub use eligibility::*;
pub use ev_hurdle::*;
pub use auction::*;

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::gatekeeper::RegimeGatekeeper;
use crate::strategy::core_v3::risk::{RiskManager, SlValidationResult};
use tracing::info;

#[derive(Clone)]
pub struct HeliosArbiter {
    pub scanners: Vec<Box<dyn TacticalScanner>>,
}

impl std::fmt::Debug for HeliosArbiter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scanner_names: Vec<&'static str> = self.scanners.iter().map(|s| s.id().as_str()).collect();
        f.debug_struct("HeliosArbiter")
            .field("scanners", &scanner_names)
            .finish()
    }
}

impl Default for HeliosArbiter {
    fn default() -> Self {
        Self::new()
    }
}

impl HeliosArbiter {
    pub fn new() -> Self {
        Self {
            scanners: Vec::new(),
        }
    }

    pub fn add_scanner(&mut self, scanner: Box<dyn TacticalScanner>) {
        self.scanners.push(scanner);
    }

    #[inline]
    pub fn compute_confidence(raw_score: f64, chaos_index: f64, max_chaos_penalty: f64) -> f64 {
        confidence::compute_confidence(raw_score, chaos_index, max_chaos_penalty)
    }

    #[inline]
    pub fn compute_calibrated_confidence(raw_score: f64, min_activation: f64) -> f64 {
        confidence::compute_calibrated_confidence(raw_score, min_activation)
    }

    #[inline]
    pub fn get_scanner_min_activation(id: ScannerId, config: &HeliosConfigV3) -> f64 {
        confidence::get_scanner_min_activation(id, config)
    }

    #[inline]
    pub fn is_scanner_eligible_for_regime(id: ScannerId, regime: MarketRegime) -> (bool, &'static str) {
        eligibility::is_scanner_eligible_for_regime(id, regime)
    }

    #[inline]
    pub fn validate_ev_hurdle(
        proposal: &Proposal,
        current_price: f64,
        current_atr_sl: f64,
        config: &HeliosConfigV3,
    ) -> Result<(), (AuctionStatus, String)> {
        ev_hurdle::validate_ev_hurdle(proposal, current_price, current_atr_sl, config)
    }

    #[inline]
    pub fn resolve_conflicts(approved_proposals: Vec<(Proposal, f64)>, conflict_margin: f64) -> Option<(Proposal, f64)> {
        auction::resolve_conflicts(approved_proposals, conflict_margin)
    }

    pub fn process_tick(&self, tick: &TickContext, sensors: &HeliosSensors, matrix: &MarketMatrixV3, config: &HeliosConfigV3, debug_mode: bool) -> ArbiterDecision {
        let i = tick.i;
        
        let chaos_val = matrix.chaos_index.get(i).copied().unwrap_or(0.0);
        let min_threshold = config.arbiter.min_confidence_threshold;
        let conflict_margin = config.arbiter.conflict_confidence_margin;
        let _max_chaos_penalty = config.arbiter.max_chaos_penalty;

        // 🛡️ TẦNG 1: CẦU DAO ĐIỀU HƯỚNG CHẾ ĐỘ THỊ TRƯỜNG (REGIME GATEKEEPER)
        // Thoát sớm O(1) nếu thị trường rơi vào tử địa (Bão Whipsaw hoặc Sàn biến động chết Flatline).
        // Triệt tiêu 100% lãng phí CPU chạy Scanners khi thị trường không thể giao dịch (EV < 0).
        let gate_eval = RegimeGatekeeper::evaluate(tick, sensors, matrix, config);
        if !gate_eval.passed {
            if debug_mode {
                info!(
                    "🛡️ [GATEKEEPER VETO] Bar: {} | Veto: {:?} | Chaos: {:.3} (Hysteresis: {}) | NATR: {:.2}%",
                    i,
                    gate_eval.veto_reason,
                    gate_eval.current_chaos,
                    gate_eval.is_hysteresis_active,
                    gate_eval.market_natr_pct
                );
            }
            return ArbiterDecision {
                is_approved: false,
                final_signal: None,
                winning_scanner: None,
                final_confidence: 0.0,
                final_sl: None,
                final_tp: None,
                chaos_val: gate_eval.current_chaos,
                chaos_penalty: 0.0,
                gate_veto: gate_eval.veto_reason,
                gate_eval,
                auction_ledger: Vec::new(),
            };
        }

        // Tính chaos penalty thực tế (0.0 dưới mô hình Pure Confidence)
        let chaos_penalty = 0.0;

        let current_price = tick.closes()[i];
        let current_atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(0.0);
        let leverage = config.risk_management.risk_base.leverage.max(1.0);

        let mut scanned_info = Vec::with_capacity(self.scanners.len());
        let mut approved_proposals: Vec<(Proposal, f64)> = Vec::new();

        // 1. THU THẬP & CHẤM ĐIỂM TỰ TIN PHI TUYẾN O(1) CHO CÁC PROPOSALS
        for scanner in &self.scanners {
            let id = scanner.id();
            let opt_prop = scanner.scan(tick, sensors, matrix, config);
            let (conf, passed, rej_status, rej_reason) = if let Some(ref proposal) = opt_prop {
                let min_act = Self::get_scanner_min_activation(id, config);
                let confidence = Self::compute_calibrated_confidence(proposal.raw_score, min_act);

                // 🛑 CHỐT CHẶN PHÂN LUỒNG CHẾ ĐỘ THỊ TRƯỜNG (SELECTIVE PLAYBOOK ROUTING)
                let (is_eligible, ineligibility_reason) = Self::is_scanner_eligible_for_regime(id, gate_eval.regime);
                if !is_eligible {
                    (
                        confidence,
                        false,
                        Some(AuctionStatus::RegimeIneligible(gate_eval.regime)),
                        ineligibility_reason.to_string(),
                    )
                } else {
                    let playbook_max_sl_roe = match id {
                        ScannerId::TrendPullback => config.tactical_sniper.pullback.max_initial_sl_pct,
                        ScannerId::MomentumIgnition => config.tactical_sniper.momentum.max_initial_sl_pct,
                        ScannerId::RangeOscillator => config.tactical_sniper.range.max_initial_sl_pct,
                        ScannerId::ClimaxReversal => config.tactical_sniper.reversal.max_initial_sl_pct,
                        ScannerId::AnomalyFade => config.tactical_sniper.anomaly.max_initial_sl_pct,
                        ScannerId::AbsorptionScout => config.tactical_sniper.absorption.max_initial_sl_pct,
                    };

                    // 🛑 CHỐT CHẶN VETO RỦI RO CẤU TRÚC & THANH LÝ SÀN (SNIPER & LIQUIDATION GUARD)
                    let risk_base = &config.risk_management.risk_base;
                    let stop_mgmt = &config.risk_management.stop_management;
                    let is_long = proposal.signal_type == SignalType::Long;
                    let validation_res = if let Some(sl) = proposal.suggested_sl {
                        RiskManager::validate_structural_sl(
                            is_long,
                            current_price,
                            sl,
                            playbook_max_sl_roe,
                            leverage,
                            risk_base.maintenance_margin_rate,
                            risk_base.taker_fee_rate,
                            risk_base.liquidation_buffer_ratio,
                            stop_mgmt.min_initial_sl_pct,
                        )
                    } else {
                        // Nếu Scanner không đề xuất SL cụ thể, kiểm tra xem tại đòn bẩy leverage hiện tại
                        // có đủ không gian thanh lý an toàn không
                        if RiskManager::calculate_safe_sl_distance(
                            leverage,
                            playbook_max_sl_roe,
                            risk_base.maintenance_margin_rate,
                            risk_base.taker_fee_rate,
                            risk_base.liquidation_buffer_ratio,
                            stop_mgmt.min_initial_sl_pct,
                        ).is_some() {
                            SlValidationResult::Acceptable
                        } else {
                            SlValidationResult::LiquidationRiskVeto {
                                suggested_dist_pct: 0.0,
                                safe_liq_dist_pct: 0.0,
                                mmr: risk_base.maintenance_margin_rate,
                            }
                        }
                    };

                    match validation_res {
                        SlValidationResult::LiquidationRiskVeto { suggested_dist_pct, safe_liq_dist_pct, mmr } => {
                            (
                                confidence,
                                false,
                                Some(AuctionStatus::LiquidationRiskVeto),
                                format!(
                                    "SL dist {:.2}% exceeds safe liquidation dist {:.2}% (MMR: {:.2}%, Lev: {:.0}x) - Kamikaze rejection",
                                    suggested_dist_pct * 100.0,
                                    safe_liq_dist_pct * 100.0,
                                    mmr * 100.0,
                                    leverage
                                ),
                            )
                        }
                        SlValidationResult::StructuralRiskVeto { suggested_roe, max_roe } => {
                            // 🛡️ [TODO-AUDIT-NEW-37]: Phá bẫy Catch-22 VETO:
                            // Tín hiệu có SL cấu trúc vượt trần ROE không bị Arbiter VETO loại bỏ,
                            // mà được phê duyệt tham gia đấu thầu để chuyển tiếp xuống RiskManager kẹp SL và định cỡ Dynamic De-leverage.
                            if confidence >= min_threshold {
                                match Self::validate_ev_hurdle(proposal, current_price, current_atr_sl, config) {
                                    Ok(()) => {
                                        approved_proposals.push((proposal.clone(), confidence));
                                        (
                                            confidence,
                                            true,
                                            None,
                                            format!(
                                                "Structural SL exceeds ROE cap ({:.1}% > {:.1}%), passed to RiskManager for clamping & dynamic sizing",
                                                suggested_roe * 100.0,
                                                max_roe * 100.0
                                            ),
                                        )
                                    }
                                    Err((status, reason)) => (confidence, false, Some(status), reason),
                                }
                            } else {
                                (
                                    confidence,
                                    false,
                                    Some(AuctionStatus::LowConfidence),
                                    format!("Confidence {:.3} < min_threshold {:.3}", confidence, min_threshold),
                                )
                            }
                        }
                        SlValidationResult::InvalidPrice => {
                            (
                                confidence,
                                false,
                                Some(AuctionStatus::StructuralRiskVeto),
                                "Invalid price or suggested SL (NaN or non-positive)".to_string(),
                            )
                        }
                        SlValidationResult::InvertedPrice => {
                            (
                                confidence,
                                false,
                                Some(AuctionStatus::StructuralRiskVeto),
                                "Inverted SL: suggested SL violates position direction (Long SL >= price or Short SL <= price)".to_string(),
                            )
                        }
                        SlValidationResult::Acceptable => {
                            if confidence >= min_threshold {
                                match Self::validate_ev_hurdle(proposal, current_price, current_atr_sl, config) {
                                    Ok(()) => {
                                        approved_proposals.push((proposal.clone(), confidence));
                                        (confidence, true, None, String::new())
                                    }
                                    Err((status, reason)) => (confidence, false, Some(status), reason),
                                }
                            } else {
                                (
                                    confidence,
                                    false,
                                    Some(AuctionStatus::LowConfidence),
                                    format!("Confidence {:.3} < min_threshold {:.3}", confidence, min_threshold),
                                )
                            }
                        }
                    }
                }
            } else {
                (
                    0.0,
                    false,
                    Some(AuctionStatus::NotTriggered),
                    "Pattern conditions not met".to_string(),
                )
            };
            scanned_info.push((id, opt_prop, conf, passed, rej_status, rej_reason));
        }

        // TELEMETRY: In biên bản đấu thầu nếu có ít nhất 1 proposal và debug_mode được bật
        if debug_mode {
            let triggered_proposals: Vec<_> = scanned_info.iter().filter_map(|(_, opt_p, conf, passed, rej_status, rej_reason)| {
                opt_p.as_ref().map(|p| (p, *conf, *passed, *rej_status, rej_reason))
            }).collect();

            if !triggered_proposals.is_empty() {
                info!(
                    "⚖️ [ARBITER AUCTION] Bar: {} | Scanned Proposals: {} | Approved: {} | Chaos: {:.3} | Min Conf Thresh: {:.3} | Margin: {:.3}",
                    i, triggered_proposals.len(), approved_proposals.len(), chaos_val, min_threshold, conflict_margin
                );
                for (p, conf, passed, rej_status, rej_reason) in &triggered_proposals {
                    let status_str = if *passed {
                        "APPROVED".to_string()
                    } else if let Some(st) = rej_status {
                        format!("{:?}", st)
                    } else {
                        "REJECTED".to_string()
                    };
                    info!(
                        "   - [{:<18}] Scanner: {:<12} | Side: {:<5} | Raw: {:.3} | Conf: {:.3} | SL: {:?} | TP: {:?}",
                        status_str,
                        p.scanner_id.as_str(),
                        format!("{:?}", p.signal_type),
                        p.raw_score,
                        conf,
                        p.suggested_sl,
                        p.suggested_tp
                    );
                    if !*passed && !rej_reason.is_empty() {
                        info!("     └─ Reason: {}", rej_reason);
                    }
                }
            }
        }

        if approved_proposals.is_empty() {
            if debug_mode && scanned_info.iter().any(|(_, opt_p, _, _, _, _)| opt_p.is_some()) {
                info!("   => [ARBITER RESULT] REJECTED: All proposals failed validation (min_confidence or structural risk)");
            }
            let auction_ledger = scanned_info
                .into_iter()
                .map(|(id, opt_p, conf, _, rej_status, rej_reason)| {
                    let sig = opt_p.as_ref().map(|p| p.signal_type);
                    let raw = opt_p.as_ref().map(|p| p.raw_score).unwrap_or(0.0);
                    AuctionCandidate {
                        scanner_id: id,
                        signal_type: sig,
                        raw_score: raw,
                        confidence: conf,
                        status: rej_status.unwrap_or(AuctionStatus::NotTriggered),
                        reason: rej_reason,
                    }
                })
                .collect();

            return ArbiterDecision {
                is_approved: false,
                final_signal: None,
                winning_scanner: None,
                final_confidence: 0.0,
                final_sl: None,
                final_tp: None,
                chaos_val,
                chaos_penalty,
                gate_veto: None,
                gate_eval,
                auction_ledger,
            };
        }

        // 2. GIẢI QUYẾT XUNG ĐỘT TÍN HIỆU QUA TWO-STAGE AUCTION (O(N), COMMUTATIVE, CONFIDENCE-FIRST)
        let winner = Self::resolve_conflicts(approved_proposals, conflict_margin);

        if let Some((ref proposal, confidence)) = winner {
            if debug_mode {
                info!(
                    "   => [ARBITER RESULT] ✅ APPROVED! Winner: {} ({:?}) | Final Conf: {:.3} | SL: {:?} | TP: {:?}",
                    proposal.scanner_id.as_str(), proposal.signal_type, confidence, proposal.suggested_sl, proposal.suggested_tp
                );
            }

            let winner_id = proposal.scanner_id;
            let winner_conf = confidence;
            let runner_up_conf = scanned_info
                .iter()
                .filter(|(id, _, _, passed, _, _)| *id != winner_id && *passed)
                .map(|(_, _, conf, _, _, _)| *conf)
                .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

            let auction_ledger = scanned_info
                .into_iter()
                .map(|(id, opt_p, conf, passed, rej_status, rej_reason)| {
                    let sig = opt_p.as_ref().map(|p| p.signal_type);
                    let raw = opt_p.as_ref().map(|p| p.raw_score).unwrap_or(0.0);
                    let (status, reason) = if id == winner_id {
                        let base_reason = if let Some(r_conf) = runner_up_conf {
                            format!("Won auction with confidence {:.3} (Lead: +{:.3} over runner-up)", winner_conf, winner_conf - r_conf)
                        } else {
                            format!("Won auction with confidence {:.3} (Sole approved proposal)", winner_conf)
                        };
                        let reason_str = if !rej_reason.is_empty() {
                            format!("{} - {}", base_reason, rej_reason)
                        } else {
                            base_reason
                        };
                        (AuctionStatus::Won, reason_str)
                    } else if passed {
                        let base_reason = if sig == Some(proposal.signal_type) {
                            format!("Subordinate to winner on same side (Conf: {:.3} < {:.3})", conf, winner_conf)
                        } else {
                            format!("Defeated in inter-side face-off (Conf: {:.3} vs {:.3})", conf, winner_conf)
                        };
                        let reason_str = if !rej_reason.is_empty() {
                            format!("{} - {}", base_reason, rej_reason)
                        } else {
                            base_reason
                        };
                        (AuctionStatus::RunnerUp, reason_str)
                    } else {
                        (rej_status.unwrap_or(AuctionStatus::NotTriggered), rej_reason)
                    };

                    AuctionCandidate {
                        scanner_id: id,
                        signal_type: sig,
                        raw_score: raw,
                        confidence: conf,
                        status,
                        reason,
                    }
                })
                .collect();

            ArbiterDecision {
                is_approved: true,
                final_signal: Some(proposal.signal_type),
                winning_scanner: Some(proposal.scanner_id),
                final_confidence: confidence,
                final_sl: proposal.suggested_sl,
                final_tp: proposal.suggested_tp,
                chaos_val,
                chaos_penalty,
                gate_veto: None,
                gate_eval,
                auction_ledger,
            }
        } else {
            if debug_mode {
                info!("   => [ARBITER RESULT] 🛡️ FLAT: Conflict deadlock between Long and Short (|diff| <= margin {:.3})", conflict_margin);
            }

            let auction_ledger = scanned_info
                .into_iter()
                .map(|(id, opt_p, conf, passed, rej_status, rej_reason)| {
                    let sig = opt_p.as_ref().map(|p| p.signal_type);
                    let raw = opt_p.as_ref().map(|p| p.raw_score).unwrap_or(0.0);
                    let (status, reason) = if passed {
                        (AuctionStatus::ConflictEliminated, format!("Opposing signals deadlock (|diff| <= margin {:.3})", conflict_margin))
                    } else {
                        (rej_status.unwrap_or(AuctionStatus::NotTriggered), rej_reason)
                    };

                    AuctionCandidate {
                        scanner_id: id,
                        signal_type: sig,
                        raw_score: raw,
                        confidence: conf,
                        status,
                        reason,
                    }
                })
                .collect();

            ArbiterDecision {
                is_approved: false,
                final_signal: None,
                winning_scanner: None,
                final_confidence: 0.0,
                final_sl: None,
                final_tp: None,
                chaos_val,
                chaos_penalty,
                gate_veto: None,
                gate_eval,
                auction_ledger,
            }
        }
    }
}

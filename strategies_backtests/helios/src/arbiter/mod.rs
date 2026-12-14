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
use smallvec::SmallVec;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::HeliosConfigV3;
use crate::gatekeeper::{ChaosTracker, GateEvaluation, RegimeGatekeeper};
use crate::risk::{InitialSlVetoReason, RiskManager};
use tracing::info;

#[derive(Clone)]
pub struct HeliosArbiter {
    pub scanners: Vec<Box<dyn TacticalScanner>>,
    pub active_scanners: ActiveScanners,
    pub active_regimes: ActiveRegimes,
}

impl std::fmt::Debug for HeliosArbiter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scanner_names: Vec<&'static str> = self.scanners.iter().map(|s| s.id().as_str()).collect();
        f.debug_struct("HeliosArbiter")
            .field("scanners", &scanner_names)
            .field("active_scanners", &self.active_scanners)
            .field("active_regimes", &self.active_regimes)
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
            active_scanners: ActiveScanners::all(),
            active_regimes: ActiveRegimes::all(),
        }
    }

    pub fn add_scanner(&mut self, scanner: Box<dyn TacticalScanner>) {
        self.scanners.push(scanner);
    }

    #[inline]
    pub fn set_active_scanners(&mut self, mask: ActiveScanners) {
        self.active_scanners = mask;
    }

    #[inline]
    pub fn set_active_regimes(&mut self, mask: ActiveRegimes) {
        self.active_regimes = mask;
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
        config: &HeliosConfigV3,
    ) -> Result<(), (AuctionStatus, String)> {
        ev_hurdle::validate_ev_hurdle(proposal, current_price, config)
    }

    #[inline]
    pub fn resolve_conflicts(
        approved_proposals: impl IntoIterator<Item = (Proposal, f64)>,
        conflict_margin: f64,
    ) -> Option<(Proposal, f64)> {
        auction::resolve_conflicts(approved_proposals, conflict_margin)
    }

    /// Xử lý tick đầy đủ (kèm dựng biên bản `auction_ledger` cho Live / Paper / Debug / Unit Tests).
    pub fn process_tick(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        debug_mode: bool,
    ) -> ArbiterDecision {
        self.process_tick_with_ledger(tick, sensors, matrix, config, debug_mode, true)
    }

    /// Xử lý tick với tùy chọn `record_ledger` (wrapper không mang trạng thái `ChaosTracker` xuyên nến).
    pub fn process_tick_with_ledger(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        debug_mode: bool,
        record_ledger: bool,
    ) -> ArbiterDecision {
        let mut temp_tracker = ChaosTracker::new();
        self.process_tick_with_tracker(
            tick,
            sensors,
            matrix,
            config,
            &mut temp_tracker,
            debug_mode,
            record_ledger,
        )
    }

    /// Xử lý tick đầy đủ kèm `ChaosTracker` `O(1)` Schmitt Trigger (giữ tương thích cho unit tests gọi trực tiếp).
    pub fn process_tick_with_tracker(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        chaos_tracker: &mut ChaosTracker,
        debug_mode: bool,
        record_ledger: bool,
    ) -> ArbiterDecision {
        // 🛡️ TẦNG 1: CẦU DAO ĐIỀU HƯỚNG CHẾ ĐỘ THỊ TRƯỜNG (REGIME GATEKEEPER)
        let gate_eval =
            RegimeGatekeeper::evaluate_with_tracker(tick, sensors, matrix, config, chaos_tracker);
        self.process_tick_with_gate(
            tick,
            sensors,
            matrix,
            config,
            gate_eval,
            debug_mode,
            record_ledger,
        )
    }

    /// Xử lý tick với `GateEvaluation` đã tiền tính toán `O(1)` từ `PrecomputedGateSeries` (dùng trong `HeliosStrategyV3::next()`).
    /// - Khi `record_ledger == false && !debug_mode` (GA Optimizer): dùng `SmallVec` trên stack,
    ///   bỏ qua hoàn toàn việc dựng `auction_ledger` / cấp phát `String` trên Heap (0-malloc fast path).
    /// - Khi `record_ledger == true || debug_mode`: dựng đầy đủ `auction_ledger` phục vụ Audit Cards & DefenseLedger.
    /// - Ngưỡng tự tin là 1 nguồn sự thật duy nhất tại 5 gen `min_activation_score` (`confidence > 0.0`).
    pub fn process_tick_with_gate(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        gate_eval: GateEvaluation,
        debug_mode: bool,
        record_ledger: bool,
    ) -> ArbiterDecision {
        let i = tick.i;
        let conflict_margin = config.arbiter.conflict_confidence_margin;
        let capture_ledger = record_ledger || debug_mode;

        // Thoát sớm O(1) nếu thị trường rơi vào tử địa (Bão Whipsaw, Sàn biến động chết Flatline, hoặc DataAnomaly).
        // Triệt tiêu 100% lãng phí CPU chạy Scanners khi thị trường không thể giao dịch (EV < 0).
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
                final_atr_ref: None,
                final_tp: None,
                chaos_val: gate_eval.current_chaos,
                gate_veto: gate_eval.veto_reason,
                gate_eval,
                active_scanners: self.active_scanners,
                auction_ledger: Vec::new(),
            };
        }

        // Chốt chặn cô lập Regime (chỉ lọc mở lệnh mới ở chế độ nghiên cứu; Production bật 100%)
        if !self.active_regimes.allows(gate_eval.regime) {
            let auction_ledger = if capture_ledger {
                self.scanners
                    .iter()
                    .map(|s| AuctionCandidate {
                        scanner_id: s.id(),
                        signal_type: None,
                        raw_score: 0.0,
                        confidence: 0.0,
                        status: AuctionStatus::RegimeIneligible(gate_eval.regime),
                        reason: "Filtered by ActiveRegimes isolation mask".to_string(),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            return ArbiterDecision {
                is_approved: false,
                final_signal: None,
                winning_scanner: None,
                final_confidence: 0.0,
                final_sl: None,
                final_atr_ref: None,
                final_tp: None,
                chaos_val: gate_eval.current_chaos,
                gate_veto: None,
                gate_eval,
                active_scanners: self.active_scanners,
                auction_ledger,
            };
        }

        // Đọc chaos_val DRY từ gate_eval
        let chaos_val = gate_eval.current_chaos;

        let current_price = match tick.closes().get(i).copied() {
            Some(p) if p.is_finite() && p > 0.0 => p,
            _ => 0.0,
        };
        let leverage = config.risk_management.risk_base.leverage.max(1.0);

        let mut scanned_info = if capture_ledger {
            Vec::with_capacity(self.scanners.len())
        } else {
            Vec::new()
        };
        let mut approved_proposals: SmallVec<[(Proposal, f64); 5]> = SmallVec::new();
        let mut resolved_sls: SmallVec<[(ScannerId, f64, f64); 5]> = SmallVec::new();

        // 1. LỌC ELIGIBILITY TRƯỚC KHI QUÉT & CHẤM ĐIỂM TỰ TIN O(1) CHO CÁC PROPOSALS (TASK-FORENSIC-08)
        for scanner in &self.scanners {
            let id = scanner.id();

            if !self.active_scanners.allows(id) {
                if capture_ledger {
                    scanned_info.push((
                        id,
                        None,
                        0.0,
                        false,
                        Some(AuctionStatus::RegimeIneligible(gate_eval.regime)),
                        "Disabled by ActiveScanners isolation mask".to_string(),
                    ));
                }
                continue;
            }

            // 🛑 CHỐT CHẶN PHÂN LUỒNG CHẾ ĐỘ THỊ TRƯỜNG TRƯỚC KHI GỌI SCAN()
            // Triệt tiêu 100% tính toán thừa cho các Playbook không hợp lệ trong chế độ nền hiện tại.
            let (is_eligible, ineligibility_reason) = Self::is_scanner_eligible_for_regime(id, gate_eval.regime);
            if !is_eligible {
                if capture_ledger {
                    scanned_info.push((
                        id,
                        None,
                        0.0,
                        false,
                        Some(AuctionStatus::RegimeIneligible(gate_eval.regime)),
                        ineligibility_reason.to_string(),
                    ));
                }
                continue;
            }

            let opt_prop = scanner.scan_with_gate(tick, sensors, matrix, &gate_eval, config);
            let Some(proposal) = opt_prop else {
                if capture_ledger {
                    scanned_info.push((
                        id,
                        None,
                        0.0,
                        false,
                        Some(AuctionStatus::NotTriggered),
                        "Pattern conditions not met".to_string(),
                    ));
                }
                continue;
            };

            let min_act = Self::get_scanner_min_activation(id, config);
            let confidence = Self::compute_calibrated_confidence(proposal.raw_score, min_act);

            // 🛡️ Tiểu chặng 4C-1 (A2+): Khóa cứng confidence > 0.0 (1 nguồn sự thật duy nhất tại min_activation_score của từng Scanner)
            if confidence <= 0.0 {
                if capture_ledger {
                    scanned_info.push((
                        id,
                        Some(proposal.clone()),
                        confidence,
                        false,
                        Some(AuctionStatus::LowConfidence),
                        format!(
                            "Confidence 0.000 (raw_score {:.3} < min_activation {:.3} or non-finite)",
                            proposal.raw_score, min_act
                        ),
                    ));
                }
                continue;
            }

            // 🛑 BƯỚC 1: GIẢI QUYẾT INITIAL SL QUA InitialSlResolver (M2: sl_anchor + sl_buffer_atr -> SL_Floor / SL_Ceiling)
            let is_long = proposal.signal_type == SignalType::Long;
            let base_atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);
            let effective_atr_sl = match proposal.atr_ref {
                Some(v) if v.is_finite() && v > 0.0 => v,
                _ => base_atr_sl,
            };
            let resolved_sl = match RiskManager::resolve_initial_sl(
                is_long,
                current_price,
                effective_atr_sl,
                proposal.sl_anchor,
                &config.risk_management.risk_base,
                &config.risk_management.stop_management,
            ) {
                Ok(resolved) => resolved,
                Err(veto_reason) => {
                    if capture_ledger {
                        let (status, reason) = match veto_reason {
                            InitialSlVetoReason::LiquidationRisk {
                                raw_dist_pct,
                                safe_liq_dist_pct,
                                mmr,
                            } => (
                                AuctionStatus::LiquidationRiskVeto,
                                format!(
                                    "SL dist {:.2}% exceeds safe liquidation dist {:.2}% (MMR: {:.2}%, Lev: {:.0}x) - Kamikaze rejection",
                                    raw_dist_pct * 100.0,
                                    safe_liq_dist_pct * 100.0,
                                    mmr * 100.0,
                                    leverage
                                ),
                            ),
                            InitialSlVetoReason::ChasingExceedsCeiling {
                                raw_dist_pct,
                                ceiling_dist_pct,
                            } => (
                                AuctionStatus::StructuralRiskVeto,
                                format!(
                                    "Chasing exceeds SL_Ceiling: raw SL dist {:.3}% > ceiling {:.3}%",
                                    raw_dist_pct * 100.0,
                                    ceiling_dist_pct * 100.0
                                ),
                            ),
                            InitialSlVetoReason::StormFloorExceedsCeiling {
                                floor_dist_pct,
                                ceiling_dist_pct,
                            } => (
                                AuctionStatus::StructuralRiskVeto,
                                format!(
                                    "Storm floor exceeds ceiling: SL_Floor {:.3}% > SL_Ceiling {:.3}%",
                                    floor_dist_pct * 100.0,
                                    ceiling_dist_pct * 100.0
                                ),
                            ),
                            InitialSlVetoReason::InvalidPriceOrAnchor => (
                                AuctionStatus::StructuralRiskVeto,
                                "Invalid price, ATR_SL, or sl_anchor (NaN/non-positive or wrong side of entry)".to_string(),
                            ),
                        };
                        scanned_info.push((id, Some(proposal), confidence, false, Some(status), reason));
                    }
                    continue;
                }
            };

            // 💰 BƯỚC 2: CHỈ THẨM ĐỊNH EV HURDLE & R:R KHI `suggested_tp` LÀ `Some(tp)` (M2 + M4)
            if let Some(tp) = proposal.suggested_tp {
                if let Err((status, reason)) = Self::validate_ev_hurdle(&proposal, current_price, config) {
                    if capture_ledger {
                        scanned_info.push((id, Some(proposal), confidence, false, Some(status), reason));
                    }
                    continue;
                }

                if let Some(min_rr) = proposal.min_rr_ratio {
                    let reward = if is_long {
                        tp - current_price
                    } else {
                        current_price - tp
                    };
                    let risk = if is_long {
                        current_price - resolved_sl.sl_price
                    } else {
                        resolved_sl.sl_price - current_price
                    };
                    let rr = if risk.is_finite() && risk > 0.0 && reward.is_finite() && reward > 0.0 {
                        reward / risk
                    } else {
                        0.0
                    };
                    if !min_rr.is_finite() || min_rr <= 0.0 || !rr.is_finite() || rr < min_rr {
                        if capture_ledger {
                            scanned_info.push((
                                id,
                                Some(proposal),
                                confidence,
                                false,
                                Some(AuctionStatus::RiskRewardVeto),
                                format!(
                                    "R:R {:.2} < min_rr_ratio {:.2} (TP: {}, Resolved SL: {}, Price: {})",
                                    rr, min_rr, tp, resolved_sl.sl_price, current_price
                                ),
                            ));
                        }
                        continue;
                    }
                }
            }

            resolved_sls.push((id, resolved_sl.sl_price, effective_atr_sl));
            if capture_ledger {
                approved_proposals.push((proposal.clone(), confidence));
                scanned_info.push((id, Some(proposal), confidence, true, None, String::new()));
            } else {
                approved_proposals.push((proposal, confidence));
            }
        }

        // TELEMETRY: In biên bản đấu thầu nếu có ít nhất 1 proposal và debug_mode được bật
        if debug_mode {
            let triggered_proposals: Vec<_> = scanned_info.iter().filter_map(|(_, opt_p, conf, passed, rej_status, rej_reason)| {
                opt_p.as_ref().map(|p| (p, *conf, *passed, *rej_status, rej_reason))
            }).collect();

            if !triggered_proposals.is_empty() {
                info!(
                    "⚖️ [ARBITER AUCTION] Bar: {} | Scanned Proposals: {} | Approved: {} | Chaos: {:.3} | Margin: {:.3}",
                    i, triggered_proposals.len(), approved_proposals.len(), chaos_val, conflict_margin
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
                        "   - [{:<18}] Scanner: {:<12} | Side: {:<5} | Raw: {:.3} | Conf: {:.3} | Anchor: {:?} | TP: {:?}",
                        status_str,
                        p.scanner_id.as_str(),
                        format!("{:?}", p.signal_type),
                        p.raw_score,
                        conf,
                        p.sl_anchor,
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
                info!("   => [ARBITER RESULT] REJECTED: All proposals failed validation (min_activation or structural risk)");
            }
            let auction_ledger = if capture_ledger {
                scanned_info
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
                    .collect()
            } else {
                Vec::new()
            };

            return ArbiterDecision {
                is_approved: false,
                final_signal: None,
                winning_scanner: None,
                final_confidence: 0.0,
                final_sl: None,
                final_atr_ref: None,
                final_tp: None,
                chaos_val,
                gate_veto: None,
                gate_eval,
                active_scanners: self.active_scanners,
                auction_ledger,
            };
        }

        // 2. GIẢI QUYẾT XUNG ĐỘT TÍN HIỆU QUA TWO-STAGE AUCTION (O(N), COMMUTATIVE, CONFIDENCE-FIRST)
        let winner = Self::resolve_conflicts(approved_proposals, conflict_margin);

        if let Some((ref proposal, confidence)) = winner {
            let resolved_match = resolved_sls
                .iter()
                .find(|(sid, _, _)| *sid == proposal.scanner_id);
            let resolved_sl_price = resolved_match.map(|(_, sl, _)| *sl);
            let resolved_atr_ref = resolved_match.map(|(_, _, atr)| *atr);
            // [2A PA-S2]: Sizing dùng thước chuẩn hóa `sensors.atr_sl` (1h.max(base)) tách khỏi `bb_mom_atr`
            // của tầng InitialSlResolver để triệt tiêu nhảy size khi GA đổi mom_tf.
            let sizing_atr_ref = sensors
                .atr_sl
                .get(i)
                .copied()
                .filter(|v| v.is_finite() && *v > 0.0)
                .or(resolved_atr_ref);
            if debug_mode {
                info!(
                    "   => [ARBITER RESULT] ✅ APPROVED! Winner: {} ({:?}) | Final Conf: {:.3} | SL: {:?} (Anchor: {:?}) | TP: {:?}",
                    proposal.scanner_id.as_str(), proposal.signal_type, confidence, resolved_sl_price, proposal.sl_anchor, proposal.suggested_tp
                );
            }

            let auction_ledger = if capture_ledger {
                let winner_id = proposal.scanner_id;
                let winner_conf = confidence;
                let runner_up_conf = scanned_info
                    .iter()
                    .filter(|(id, _, _, passed, _, _)| *id != winner_id && *passed)
                    .map(|(_, _, conf, _, _, _)| *conf)
                    .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

                scanned_info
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
                    .collect()
            } else {
                Vec::new()
            };

            ArbiterDecision {
                is_approved: true,
                final_signal: Some(proposal.signal_type),
                winning_scanner: Some(proposal.scanner_id),
                final_confidence: confidence,
                final_sl: resolved_sl_price,
                final_atr_ref: sizing_atr_ref,
                final_tp: proposal.suggested_tp,
                chaos_val,
                gate_veto: None,
                gate_eval,
                active_scanners: self.active_scanners,
                auction_ledger,
            }
        } else {
            if debug_mode {
                info!("   => [ARBITER RESULT] 🛡️ FLAT: Conflict deadlock between Long and Short (|diff| <= margin {:.3})", conflict_margin);
            }

            let auction_ledger = if capture_ledger {
                scanned_info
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
                    .collect()
            } else {
                Vec::new()
            };

            ArbiterDecision {
                is_approved: false,
                final_signal: None,
                winning_scanner: None,
                final_confidence: 0.0,
                final_sl: None,
                final_atr_ref: None,
                final_tp: None,
                chaos_val,
                gate_veto: None,
                gate_eval,
                active_scanners: self.active_scanners,
                auction_ledger,
            }
        }
    }
}

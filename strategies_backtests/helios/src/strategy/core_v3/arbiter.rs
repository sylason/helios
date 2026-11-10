// strategies_backtests/helios/src/strategy/core_v3/arbiter.rs

use ferro_trade::strategy::TickContext;
use crate::strategy::sensors::HeliosSensors;
use crate::strategy::core_v3::matrix::MarketMatrixV3;
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::strategy::core_v3::gatekeeper::{RegimeGatekeeper, GateVetoReason, MarketRegime, GateEvaluation};
use crate::strategy::core_v3::risk::{RiskManager, SlValidationResult};
use tracing::info;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalType {
    Long,
    Short,
}

/// [TYPE-SAFE SCANNER ID]
/// Định danh duy nhất cho từng Tactical Scanner theo chuẩn Idiomatic Rust.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScannerId {
    TrendPullback,      // TREND_PB
    MomentumIgnition,   // MOMENTUM_IGN
    RangeOscillator,    // RANGE_OSC
    ClimaxReversal,     // REVERSAL
    AnomalyFade,        // ANOMALY
    AbsorptionScout,    // ABSORPTION
}

impl ScannerId {
    pub fn as_str(&self) -> &'static str {
        match self {
            ScannerId::TrendPullback => "TREND_PB",
            ScannerId::MomentumIgnition => "MOMENTUM_IGN",
            ScannerId::RangeOscillator => "RANGE_OSC",
            ScannerId::ClimaxReversal => "REVERSAL",
            ScannerId::AnomalyFade => "ANOMALY",
            ScannerId::AbsorptionScout => "ABSORPTION",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Proposal {
    /// Loại tín hiệu
    pub signal_type: SignalType,
    /// Điểm tự tin do Scanner tự chấm dựa trên độ hoàn hảo của Pattern (0.0 đến 1.0)
    pub raw_score: f64,
    /// Tên định danh của Scanner (Type-Safe Enum)
    pub scanner_id: ScannerId,
    pub suggested_sl: Option<f64>,
    pub suggested_tp: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuctionStatus {
    Won,
    RunnerUp,
    LowConfidence,
    ConflictEliminated,
    StructuralRiskVeto,   // 🛑 Rủi ro cấu trúc SL vượt quá trần ROE cho phép (Sniper Entry Guard)
    LiquidationRiskVeto,  // 🛑 Rủi ro thanh lý sàn (SL nằm ngoài hoặc quá sát P_liq theo MMR)
    FrictionalHurdleVeto, // 💰 Biên độ kỳ vọng không vượt qua rào cản chi phí ma sát sàn (2*Fee + Slippage) * Hurdle Ratio
    RegimeIneligible(MarketRegime), // 🛑 Scanner không phù hợp với chế độ thị trường hiện tại
    NotTriggered,
}

#[derive(Debug, Clone)]
pub struct AuctionCandidate {
    pub scanner_id: ScannerId,
    pub signal_type: Option<SignalType>,
    pub raw_score: f64,
    pub confidence: f64,
    pub status: AuctionStatus,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct ArbiterDecision {
    pub is_approved: bool,
    pub final_signal: Option<SignalType>,
    pub winning_scanner: Option<ScannerId>,
    pub final_confidence: f64,
    pub final_sl: Option<f64>,
    pub final_tp: Option<f64>,
    pub chaos_val: f64,
    pub chaos_penalty: f64,
    pub gate_veto: Option<GateVetoReason>,
    pub gate_eval: GateEvaluation,
    pub auction_ledger: Vec<AuctionCandidate>,
}

pub trait TacticalScanner: Send + Sync {
    /// Tên định danh của Scanner (Type-Safe Enum)
    fn id(&self) -> ScannerId;
    
    /// Hàm quét tín hiệu trên nến hiện tại
    /// Trả về None nếu không có cơ hội. Trả về Some(Proposal) nếu có tín hiệu.
    fn scan(&self, 
            tick: &TickContext, 
            sensors: &HeliosSensors, 
            matrix: &MarketMatrixV3,
            config: &HeliosConfigV3) -> Option<Proposal>;

    /// Hỗ trợ clone trait object theo chuẩn idiomatic Rust
    fn clone_box(&self) -> Box<dyn TacticalScanner>;
}

impl Clone for Box<dyn TacticalScanner> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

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

    /// [LEVEL 4: PURE CONFIDENCE (FLAW-RISK.11 Refactor)]
    /// Sau khi Cầu Dao Gatekeeper (Tầng 1) đã thẩm định thị trường an toàn (Tradable Regime),
    /// điểm tự tin phản ánh 100% độ hoàn hảo của mẫu hình (Pattern Quality) từ chính Scanner.
    /// Loại bỏ hình phạt mềm (quadratic chaos penalty) cũ để tránh tình trạng "phạt 2 lần"
    /// và ngăn chặn các setup kém chất lượng lọt qua cửa khi bão bùng phát.
    /// 
    /// - An toàn tuyệt đối với NaN: Trả về 0.0 nếu raw_score là NaN hoặc <= 0.0.
    #[inline]
    pub fn compute_confidence(raw_score: f64, _chaos_index: f64, _max_chaos_penalty: f64) -> f64 {
        if raw_score.is_nan() || raw_score <= 0.0 {
            0.0
        } else {
            raw_score.clamp(0.0, 1.0)
        }
    }

    /// 🎯 [TODO-AUDIT-H-03] Chuẩn Hóa Điểm Tự Tin Đấu Thầu (Dual-Pillar Harmonized Confidence)
    /// Trụ 1: Điểm chất lượng tuyệt đối (Absolute Pattern Quality) = raw_score.clamp(0.0, 1.0)
    /// Trụ 2: Điểm chất lượng thặng dư (Excess Quality Ratio) = (raw_score - S_min) / (1.0 - S_min)
    /// C_final = 0.5 * raw_score + 0.5 * excess_ratio
    /// - Miễn nhiễm hoàn toàn với NaN, chia cho 0, hoặc raw_score < min_activation.
    #[inline]
    pub fn compute_calibrated_confidence(raw_score: f64, min_activation: f64) -> f64 {
        if raw_score.is_nan() || min_activation.is_nan() || raw_score <= 0.0 {
            return 0.0;
        }
        let clamped_score = raw_score.clamp(0.0, 1.0);
        let s_min = min_activation.clamp(0.0, 0.99);

        let excess_ratio = if clamped_score <= s_min {
            0.0
        } else {
            ((clamped_score - s_min) / (1.0 - s_min)).clamp(0.0, 1.0)
        };

        0.5 * clamped_score + 0.5 * excess_ratio
    }

    /// Đọc ngưỡng kích hoạt tối thiểu (S_min) của scanner từ cấu hình chiến lược
    #[inline]
    pub fn get_scanner_min_activation(id: ScannerId, config: &HeliosConfigV3) -> f64 {
        match id {
            ScannerId::TrendPullback => config.tactical_sniper.pullback.min_activation_score,
            ScannerId::MomentumIgnition => config.tactical_sniper.momentum.min_activation_score,
            ScannerId::RangeOscillator => config.tactical_sniper.range.min_activation_score,
            ScannerId::ClimaxReversal => config.tactical_sniper.reversal.min_activation_score,
            ScannerId::AnomalyFade => config.tactical_sniper.anomaly.min_activation_score,
            ScannerId::AbsorptionScout => config.tactical_sniper.absorption.min_activation_score,
        }
    }

    /// 🧭 [PHÂN LUỒNG THẨM QUYỀN CHỌN LỌC PLAYBOOK THEO CHẾ ĐỘ THỊ TRƯỜNG]
    /// (TODO-AUDIT-NEW-115 / H-GATE-02)
    /// Trả về `(is_eligible, ineligibility_reason)`.
    #[inline]
    pub fn is_scanner_eligible_for_regime(id: ScannerId, regime: MarketRegime) -> (bool, &'static str) {
        match regime {
            MarketRegime::Trending => match id {
                ScannerId::TrendPullback | ScannerId::MomentumIgnition | ScannerId::AbsorptionScout => {
                    (true, "")
                }
                ScannerId::RangeOscillator => (
                    false,
                    "Ineligible in Trending regime: RangeOscillator is disabled during macro trends",
                ),
                ScannerId::ClimaxReversal => (
                    false,
                    "Ineligible in Trending regime: ClimaxReversal prohibited from counter-trend knife-catching",
                ),
                ScannerId::AnomalyFade => (
                    false,
                    "Ineligible in Trending regime: AnomalyFade prohibited from stepping in front of macro trends",
                ),
            },
            MarketRegime::RangeBound => match id {
                ScannerId::RangeOscillator
                | ScannerId::AbsorptionScout
                | ScannerId::ClimaxReversal
                | ScannerId::AnomalyFade => (true, ""),
                ScannerId::TrendPullback => (
                    false,
                    "Ineligible in RangeBound regime: TrendPullback requires directional macro momentum",
                ),
                ScannerId::MomentumIgnition => (
                    false,
                    "Ineligible in RangeBound regime: MomentumIgnition false-breakouts suppressed in chop",
                ),
            },
            MarketRegime::Breakout => match id {
                ScannerId::MomentumIgnition | ScannerId::AbsorptionScout => (true, ""),
                ScannerId::TrendPullback => (
                    false,
                    "Ineligible in Breakout regime: TrendPullback awaits formed pullback, not initial thrust",
                ),
                ScannerId::RangeOscillator => (
                    false,
                    "Ineligible in Breakout regime: RangeOscillator prohibited from fading volatility expansions",
                ),
                ScannerId::ClimaxReversal => (
                    false,
                    "Ineligible in Breakout regime: ClimaxReversal prohibited from counter-breakout fading",
                ),
                ScannerId::AnomalyFade => (
                    false,
                    "Ineligible in Breakout regime: AnomalyFade prohibited during explosive expansions",
                ),
            },
            MarketRegime::VolatilityFlatline | MarketRegime::TurbulentChaos | MarketRegime::DataAnomaly => {
                (false, "Ineligible in un-tradable safety regime")
            }
        }
    }

    /// 💰 [EV HURDLE GATE: BỘ LỌC CHI PHÍ MA SÁT SÀN NHẬN THỨC KỲ VỌNG TOÁN HỌC] (TODO-AUDIT-NEW-30 / TODO-ARB-05)
    /// Thẩm định biên độ lợi nhuận tiềm năng của đề xuất (Proposal) có vượt qua rào cản ma sát sàn 2 chiều:
    ///   Required_Hurdle = (2.0 * taker_fee_rate + slippage_allowance_pct) * min_ev_hurdle_ratio
    ///
    /// Phân tách 2 luồng (Dual-Track Evaluation):
    /// - Track 1 (Explicit TP): Đối với các chiến lược có mục tiêu chốt lời rõ ràng (ClimaxReversal, RangeOscillator):
    ///   + Kiểm tra tính nhất quán phương hướng: Long đòi hỏi TP > Price, Short đòi hỏi TP < Price.
    ///   + Kiểm tra biên độ: |TP - Price| / Price >= Required_Hurdle.
    /// - Track 2 (Dynamic Trend): Đối với các chiến lược gồng lãi theo xu hướng mở rộng (TrendPullback, MomentumIgnition, AbsorptionScout):
    ///   + Kiểm tra dư địa biến động vi mô: ATR_micro / Price >= Required_Hurdle.
    #[inline]
    pub fn validate_ev_hurdle(
        proposal: &Proposal,
        current_price: f64,
        current_atr_sl: f64,
        config: &HeliosConfigV3,
    ) -> Result<(), (AuctionStatus, String)> {
        if !current_price.is_finite() || current_price <= 1e-9 {
            return Err((
                AuctionStatus::FrictionalHurdleVeto,
                "Invalid current price (non-positive or NaN)".to_string(),
            ));
        }

        let risk_base = &config.risk_management.risk_base;
        let roundtrip_friction = 2.0 * risk_base.taker_fee_rate + risk_base.slippage_allowance_pct;
        let hurdle_ratio = config.arbiter.min_ev_hurdle_ratio.max(1.0);
        let required_hurdle = roundtrip_friction * hurdle_ratio;

        if let Some(tp) = proposal.suggested_tp {
            if !tp.is_finite() || tp <= 1e-9 {
                return Err((
                    AuctionStatus::FrictionalHurdleVeto,
                    format!("Invalid suggested TP ({:.2}) for scanner {:?}", tp, proposal.scanner_id),
                ));
            }

            // Kiểm tra tính nhất quán phương hướng
            match proposal.signal_type {
                SignalType::Long => {
                    if tp <= current_price {
                        return Err((
                            AuctionStatus::FrictionalHurdleVeto,
                            format!(
                                "Directional contradiction: Long TP ({:.2}) <= current price ({:.2})",
                                tp, current_price
                            ),
                        ));
                    }
                }
                SignalType::Short => {
                    if tp >= current_price {
                        return Err((
                            AuctionStatus::FrictionalHurdleVeto,
                            format!(
                                "Directional contradiction: Short TP ({:.2}) >= current price ({:.2})",
                                tp, current_price
                            ),
                        ));
                    }
                }
            }

            let expected_move_pct = (tp - current_price).abs() / current_price;
            if expected_move_pct < required_hurdle {
                return Err((
                    AuctionStatus::FrictionalHurdleVeto,
                    format!(
                        "Explicit TP move {:.3}% < required hurdle {:.3}% ({:.1}x friction {:.3}%)",
                        expected_move_pct * 100.0,
                        required_hurdle * 100.0,
                        hurdle_ratio,
                        roundtrip_friction * 100.0
                    ),
                ));
            }
        } else {
            // Track 2: Dynamic Trend (Không có explicit TP, đánh giá qua micro-volatility expansion room)
            if !current_atr_sl.is_finite() || current_atr_sl <= 0.0 {
                return Err((
                    AuctionStatus::FrictionalHurdleVeto,
                    "Invalid micro ATR (non-positive or NaN)".to_string(),
                ));
            }

            let micro_vol_pct = current_atr_sl / current_price;
            if micro_vol_pct < required_hurdle {
                return Err((
                    AuctionStatus::FrictionalHurdleVeto,
                    format!(
                        "Micro volatility room {:.3}% < required hurdle {:.3}% ({:.1}x friction {:.3}%)",
                        micro_vol_pct * 100.0,
                        required_hurdle * 100.0,
                        hurdle_ratio,
                        roundtrip_friction * 100.0
                    ),
                ));
            }
        }

        Ok(())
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

    /// ⚔️ TWO-STAGE AUCTION: Giải quyết xung đột tín hiệu O(N), Commutative, Confidence-First
    /// Tầng 1: Đấu thầu nội bộ từng chiều (Intra-Side Auction: tìm Long mạnh nhất và Short mạnh nhất)
    /// Tầng 2: Phân xử đối đầu liên chiều (Inter-Side Face-Off: Long vs Short)
    pub fn resolve_conflicts(approved_proposals: Vec<(Proposal, f64)>, conflict_margin: f64) -> Option<(Proposal, f64)> {
        let mut best_long: Option<(Proposal, f64)> = None;
        let mut best_short: Option<(Proposal, f64)> = None;

        // TẦNG 1: ĐẤU THẦU NỘI BỘ TỪNG CHIỀU (INTRA-SIDE AUCTION)
        for (proposal, conf) in approved_proposals {
            let target_slot = match proposal.signal_type {
                SignalType::Long => &mut best_long,
                SignalType::Short => &mut best_short,
            };

            match target_slot {
                None => {
                    *target_slot = Some((proposal, conf));
                }
                Some((current_prop, current_conf)) => {
                    // Ưu tiên 1: Confidence cao hơn (vượt sai số 1e-6)
                    if conf > *current_conf + 1e-6 {
                        *target_slot = Some((proposal, conf));
                    } else if (conf - *current_conf).abs() <= 1e-6 && proposal.raw_score > current_prop.raw_score {
                        // Ưu tiên 2 (Tie-breaking): raw_score cao hơn nếu confidence hòa
                        *target_slot = Some((proposal, conf));
                    }
                }
            }
        }

        // TẦNG 2: PHÂN XỬ LIÊN CHIỀU (INTER-SIDE FACE-OFF: LONG VS SHORT)
        match (best_long, best_short) {
            (Some(long_candidate), None) => Some(long_candidate),
            (None, Some(short_candidate)) => Some(short_candidate),
            (Some((l_prop, l_conf)), Some((s_prop, s_conf))) => {
                let diff = l_conf - s_conf;
                if diff > conflict_margin {
                    Some((l_prop, l_conf))
                } else if diff < -conflict_margin {
                    Some((s_prop, s_conf))
                } else {
                    // Xung đột giằng co không bên nào vượt trội (|diff| <= conflict_margin):
                    // Triệt tiêu cả 2 (Flat - Cash is King để bảo vệ tài khoản)
                    None
                }
            }
            (None, None) => None,
        }
    }
}



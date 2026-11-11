use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::gatekeeper::{GateEvaluation, GateVetoReason};
pub use crate::types::{SignalType, ScannerId, MarketRegime};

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

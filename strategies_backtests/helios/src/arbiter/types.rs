use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::HeliosConfigV3;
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
    /// Mức giá neo cấu trúc thuần do Scanner đề xuất (chưa cộng đệm `sl_buffer_atr` và chưa áp `SL_Floor`/`SL_Ceiling` của Risk).
    pub sl_anchor: Option<f64>,
    /// Thước ATR tham chiếu đúng khung thời gian của `sl_anchor` (VD: `bb_mom_atr` cho Momentum, `atr_signal` cho nến cơ sở).
    /// Nếu `None`, `Arbiter` dùng `sensors.atr_sl` trên `base_tf`.
    pub atr_ref: Option<f64>,
    pub suggested_tp: Option<f64>,
    /// Tỷ lệ Risk:Reward tối thiểu mà Scanner (vd `RangeOscillator`, `ClimaxReversal`) yêu cầu Arbiter kiểm định sau khi `InitialSlResolver` giải quyết `Initial SL`.
    pub min_rr_ratio: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuctionStatus {
    Won,
    RunnerUp,
    LowConfidence,
    ConflictEliminated,
    /// 🛑 Rủi ro cấu trúc SL / hình học đầu vào từ `InitialSlResolver` (`SL_Floor > SL_Ceiling`, `sl_anchor` sai phía hoặc giá/ATR không hợp lệ, `ChasingExceedsCeiling`, `LiquidationRisk`).
    StructuralRiskVeto,
    /// 🛑 Rủi ro thanh lý sàn (SL nằm ngoài hoặc quá sát `P_liq` theo MMR / `safe_liq_dist`).
    LiquidationRiskVeto,
    /// 💰 Biên độ kỳ vọng không vượt qua rào cản chi phí ma sát sàn `(2*Fee + Slippage) * Hurdle Ratio`.
    FrictionalHurdleVeto,
    /// 📉 Mục tiêu `suggested_tp` không đạt tỷ lệ `min_rr_ratio` sau khi `InitialSlResolver` chuẩn hóa `Initial SL`.
    RiskRewardVeto,
    /// 🧭 Scanner không phù hợp với chế độ thị trường hiện tại.
    RegimeIneligible(MarketRegime),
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
    /// Thước ATR tham chiếu đúng khung của proposal thắng (`effective_atr_sl`), dùng cho `RP_max(1R, 1.5*ATR)`.
    pub final_atr_ref: Option<f64>,
    pub final_tp: Option<f64>,
    pub chaos_val: f64,
    pub gate_veto: Option<GateVetoReason>,
    pub gate_eval: GateEvaluation,
    /// Công tắc cô lập Scanner đang áp dụng ở tick hiện tại (mặc định bật 100%).
    pub active_scanners: ActiveScanners,
    pub auction_ledger: Vec<AuctionCandidate>,
}

/// Bộ công tắc cô lập từng Tactical Scanner (dùng cho nghiên cứu từng lát cắt; Production mặc định bật 100%).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveScanners {
    pub trend_pullback: bool,
    pub momentum_ignition: bool,
    pub range_oscillator: bool,
    pub climax_reversal: bool,
    pub absorption_scout: bool,
}

impl Default for ActiveScanners {
    fn default() -> Self {
        Self::all()
    }
}

impl ActiveScanners {
    /// Bật đầy đủ tất cả 5 Scanners (mặc định Production).
    #[inline]
    pub const fn all() -> Self {
        Self {
            trend_pullback: true,
            momentum_ignition: true,
            range_oscillator: true,
            climax_reversal: true,
            absorption_scout: true,
        }
    }

    /// Tắt toàn bộ 5 Scanners.
    #[inline]
    pub const fn all_disabled() -> Self {
        Self {
            trend_pullback: false,
            momentum_ignition: false,
            range_oscillator: false,
            climax_reversal: false,
            absorption_scout: false,
        }
    }

    /// Chỉ bật duy nhất 1 Scanner chỉ định.
    #[inline]
    pub fn only(id: ScannerId) -> Self {
        Self::all_disabled().with(id, true)
    }

    /// Bật/tắt một Scanner cụ thể theo kiểu builder.
    #[inline]
    pub fn with(mut self, id: ScannerId, enabled: bool) -> Self {
        match id {
            ScannerId::TrendPullback => self.trend_pullback = enabled,
            ScannerId::MomentumIgnition => self.momentum_ignition = enabled,
            ScannerId::RangeOscillator => self.range_oscillator = enabled,
            ScannerId::ClimaxReversal => self.climax_reversal = enabled,
            ScannerId::AbsorptionScout => self.absorption_scout = enabled,
        }
        self
    }

    /// Kiểm tra Scanner có đang được phép chạy hay không.
    #[inline]
    pub const fn allows(&self, id: ScannerId) -> bool {
        match id {
            ScannerId::TrendPullback => self.trend_pullback,
            ScannerId::MomentumIgnition => self.momentum_ignition,
            ScannerId::RangeOscillator => self.range_oscillator,
            ScannerId::ClimaxReversal => self.climax_reversal,
            ScannerId::AbsorptionScout => self.absorption_scout,
        }
    }
}

/// Bộ công tắc cô lập Regime giao dịch (Trending / RangeBound; Production mặc định bật 100%).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveRegimes {
    pub trending: bool,
    pub range_bound: bool,
}

impl Default for ActiveRegimes {
    fn default() -> Self {
        Self::all()
    }
}

impl ActiveRegimes {
    /// Bật cả 2 pha nền giao dịch (`Trending` và `RangeBound`).
    #[inline]
    pub const fn all() -> Self {
        Self {
            trending: true,
            range_bound: true,
        }
    }

    /// Tắt cả 2 pha nền giao dịch.
    #[inline]
    pub const fn all_disabled() -> Self {
        Self {
            trending: false,
            range_bound: false,
        }
    }

    /// Chỉ bật pha `Trending`.
    #[inline]
    pub const fn only_trending() -> Self {
        Self {
            trending: true,
            range_bound: false,
        }
    }

    /// Chỉ bật pha `RangeBound`.
    #[inline]
    pub const fn only_range_bound() -> Self {
        Self {
            trending: false,
            range_bound: true,
        }
    }

    /// Bật/tắt pha `Trending` theo kiểu builder.
    #[inline]
    pub const fn with_trending(mut self, enabled: bool) -> Self {
        self.trending = enabled;
        self
    }

    /// Bật/tắt pha `RangeBound` theo kiểu builder.
    #[inline]
    pub const fn with_range_bound(mut self, enabled: bool) -> Self {
        self.range_bound = enabled;
        self
    }

    /// Kiểm tra `MarketRegime` hiện tại có nằm trong lát cắt cho phép mở lệnh không.
    #[inline]
    pub const fn allows(&self, regime: MarketRegime) -> bool {
        match regime {
            MarketRegime::Trending => self.trending,
            MarketRegime::RangeBound => self.range_bound,
            MarketRegime::Neutral
            | MarketRegime::VolatilityFlatline
            | MarketRegime::TurbulentChaos
            | MarketRegime::DataAnomaly => false,
        }
    }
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

    /// Quét tín hiệu kèm kết quả thẩm định vĩ mô từ `Gatekeeper` (`Plan V1-C`).
    /// Mặc định ủy quyền sang `scan(...)` để không phá các Scanner chưa dùng trực tiếp `GateEvaluation`.
    fn scan_with_gate(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        _gate: &GateEvaluation,
        config: &HeliosConfigV3,
    ) -> Option<Proposal> {
        self.scan(tick, sensors, matrix, config)
    }

    /// Hỗ trợ clone trait object theo chuẩn idiomatic Rust
    fn clone_box(&self) -> Box<dyn TacticalScanner>;
}

impl Clone for Box<dyn TacticalScanner> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

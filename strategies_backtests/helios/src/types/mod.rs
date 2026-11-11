// strategies_backtests/helios/src/types/mod.rs
pub mod market;
pub mod dna;

pub use market::*;
pub use dna::*;

use serde::{Deserialize, Serialize};

/// Hướng hành động vị thế
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignalType {
    Long,
    Short,
}

/// [TYPE-SAFE SCANNER ID]
/// Định danh duy nhất cho từng Tactical Scanner theo chuẩn Idiomatic Rust.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

/// Lý do Cầu Dao Gatekeeper phủ quyết không cho phép mở vị thế
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GateVetoReason {
    /// ⚡ Cầu dao khẩn cấp đóng băng sau cú sốc nến Flash Crash / Cạn kiệt thanh khoản
    FlashCrashFreeze,
    /// Bão biến động hỗn loạn (Chaos Index >= threshold hoặc đang trong dải trễ Hysteresis)
    ChaosWhipsaw,
    /// Sàn biến động vĩ mô không bù nổi chi phí vị thế (Macro NATR < Roundtrip Fee + Min Alpha)
    MacroFlatline,
    /// Sàn thanh khoản vi mô chết / que tăm (Micro NATR < Single-leg Taker Fee)
    MicroFlatline,
    /// Bất thường dữ liệu (NaN, Inf, hoặc chưa đủ warmup)
    DataAnomaly,
    /// 🌪️ Cú sốc nến râu quét thanh khoản / tiêu tán động năng (TODO-AUDIT-NEW-164)
    DissipationShock,
}

impl GateVetoReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            GateVetoReason::FlashCrashFreeze => "FLASH_CRASH_FREEZE",
            GateVetoReason::ChaosWhipsaw => "CHAOS_WHIPSAW",
            GateVetoReason::MacroFlatline => "MACRO_FLATLINE",
            GateVetoReason::MicroFlatline => "MICRO_FLATLINE",
            GateVetoReason::DataAnomaly => "DATA_ANOMALY",
            GateVetoReason::DissipationShock => "DISSIPATION_SHOCK",
        }
    }
}

/// [MACRO MARKET REGIME]
/// 6 trạng thái vật lý khép kín của thị trường theo chuẩn phân tích định lượng trực giao.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MarketRegime {
    #[default]
    VolatilityFlatline, // 🛑 Tử địa thanh khoản (NATR vi mô/vĩ mô < Sàn chi phí)
    TurbulentChaos,     // 🌪️ Bão biến động hỗn loạn (Chaos Index >= 0.70 hoặc dính Hysteresis)
    DataAnomaly,        // ⚠️ Dữ liệu bất thường hoặc chứa NaN/Inf
    Trending,           // 📈 Xu hướng bền vững có trớn (KER >= 0.35 hoặc ADX >= 25, không nén)
    RangeBound,         // 📦 Vùng dao động đi ngang / nén tích lũy (Squeeze >= 0.65 hoặc KER thấp & ADX < 20)
    Breakout,           // 🚀 Bứt phá nến đầu từ dải nén (Squeeze <= 0.35 và ADX >= 20, nhưng chưa đủ trớn Trend)
}

impl MarketRegime {
    pub fn as_str(&self) -> &'static str {
        match self {
            MarketRegime::VolatilityFlatline => "VOLATILITY_FLATLINE",
            MarketRegime::TurbulentChaos => "TURBULENT_CHAOS",
            MarketRegime::DataAnomaly => "DATA_ANOMALY",
            MarketRegime::Trending => "TRENDING",
            MarketRegime::RangeBound => "RANGE_BOUND",
            MarketRegime::Breakout => "BREAKOUT",
        }
    }
}

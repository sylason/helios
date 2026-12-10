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
/// Định danh duy nhất cho từng Tactical Scanner theo chuẩn Idiomatic Rust (5 Playbooks chủ lực).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScannerId {
    TrendPullback,      // TREND_PB
    MomentumIgnition,   // MOMENTUM_IGN
    RangeOscillator,    // RANGE_OSC
    ClimaxReversal,     // REVERSAL
    AbsorptionScout,    // ABSORPTION
}

impl ScannerId {
    /// Danh sách đầy đủ toàn bộ Tactical Scanners hiện hữu (dùng làm Single Source of Truth cho Telemetry/Eligibility).
    /// Thứ tự bảo toàn định dạng hiển thị quen thuộc (`[TrendPB, MomIGN]` & `[RangeOsc, ClimaxRev, AbsScout, MomIGN]`).
    pub const ALL: [ScannerId; 5] = [
        ScannerId::RangeOscillator,
        ScannerId::ClimaxReversal,
        ScannerId::AbsorptionScout,
        ScannerId::TrendPullback,
        ScannerId::MomentumIgnition,
    ];

    /// Nhãn ngắn gọn phục vụ hiển thị Telemetry (`match self` exhaustive: compiler tự nhắc khi thêm Scanner mới)
    pub fn short_label(self) -> &'static str {
        match self {
            ScannerId::TrendPullback => "TrendPB",
            ScannerId::MomentumIgnition => "MomIGN",
            ScannerId::RangeOscillator => "RangeOsc",
            ScannerId::ClimaxReversal => "ClimaxRev",
            ScannerId::AbsorptionScout => "AbsScout",
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ScannerId::TrendPullback => "TREND_PB",
            ScannerId::MomentumIgnition => "MOMENTUM_IGN",
            ScannerId::RangeOscillator => "RANGE_OSC",
            ScannerId::ClimaxReversal => "REVERSAL",
            ScannerId::AbsorptionScout => "ABSORPTION",
        }
    }

    /// Chuyển đổi chuỗi tag của Trade về enum `ScannerId` an toàn kiểu (Type-Safe)
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "TREND_PB" => Some(ScannerId::TrendPullback),
            "MOMENTUM_IGN" => Some(ScannerId::MomentumIgnition),
            "RANGE_OSC" => Some(ScannerId::RangeOscillator),
            "REVERSAL" => Some(ScannerId::ClimaxReversal),
            "ABSORPTION" => Some(ScannerId::AbsorptionScout),
            _ => None,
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
    /// Sàn biến động vĩ mô không bù nổi chi phí vị thế (Macro NATR < Roundtrip Friction + Min Alpha)
    MacroFlatline,
    /// Bất thường dữ liệu (NaN, Inf, hoặc chưa đủ warmup)
    DataAnomaly,
}

impl GateVetoReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            GateVetoReason::FlashCrashFreeze => "FLASH_CRASH_FREEZE",
            GateVetoReason::ChaosWhipsaw => "CHAOS_WHIPSAW",
            GateVetoReason::MacroFlatline => "MACRO_FLATLINE",
            GateVetoReason::DataAnomaly => "DATA_ANOMALY",
        }
    }
}

/// [MACRO MARKET REGIME]
/// 6 trạng thái vật lý khép kín của thị trường (3 Unsafe Veto + 2 Pha Nền Tradable + 1 Giao thời Neutral).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MarketRegime {
    #[default]
    VolatilityFlatline, // 🛑 Tử địa thanh khoản (Macro NATR < Sàn chi phí ma sát + Min Alpha)
    TurbulentChaos,     // 🌪️ Bão biến động hỗn loạn (Chaos Index >= 0.70 hoặc dính Hysteresis)
    DataAnomaly,        // ⚠️ Dữ liệu bất thường hoặc chứa NaN/Inf
    Trending,           // 📈 Xu hướng bền vững có trớn (đồng thuận kép ER >= min_er và ADX/Impulse >= min_adx)
    RangeBound,         // 📦 Vùng dao động đi ngang / nén tích lũy / mép chuyển tiếp (Breakout vs Fakeout)
    Neutral,            // ⚖️ Vùng giao thời trung tính (chưa đạt ngưỡng Trending / chờ hướng rõ ràng)
}

impl MarketRegime {
    pub fn as_str(&self) -> &'static str {
        match self {
            MarketRegime::VolatilityFlatline => "VOLATILITY_FLATLINE",
            MarketRegime::TurbulentChaos => "TURBULENT_CHAOS",
            MarketRegime::DataAnomaly => "DATA_ANOMALY",
            MarketRegime::Trending => "TRENDING",
            MarketRegime::RangeBound => "RANGE_BOUND",
            MarketRegime::Neutral => "NEUTRAL",
        }
    }
}

use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};
use ferro_trade::data::Timeframe;

#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct IndicatorsConfig {
    #[dna(nest)]
    pub kama: KamaParams,
    #[dna(nest)]
    pub adx: AdxParams,

    #[dna(nest)]
    pub bbands: BbandsParams,
    #[dna(nest)]
    pub bbands_momentum: BbandsMomentumParams,

    #[dna(nest)]
    pub atr: AtrParams,
    #[dna(nest)]
    pub natr: NAtrParams,
    #[dna(nest)]
    pub vol_ma: VolMaParams,

    #[dna(nest)]
    pub price_z_score: PriceZScoreParams,
    #[dna(nest)]
    pub vol_z_score: VolZScoreParams,
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct KamaParams {
    /// Chu kỳ ER nội bộ của KAMA (cận dưới 6 để triệt tiêu dị tật ER(2) = 1.00 trên random walk,
    /// trần 18 luôn nhỏ hơn long_period.min = 20 để bảo toàn bất biến short_period < long_period)
    #[dna(min = 6.0, max = 18.0, step = 2.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub short_period: usize,
    #[dna(min = 20.0, max = 80.0, step = 4.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub long_period: usize,
    /// 🧭 NEO KHUNG VĨ MÔ (Tiểu chặng 5C-2): Đồng bộ 15m, 1h với AdxParams & NAtrParams (cắt điểm mù 239 phút của 4h)
    #[dna(subset = "15m, 1h")]
    pub timeframe: Timeframe,
}

impl Default for KamaParams {
    fn default() -> Self {
        Self {
            short_period: 10,
            long_period: 30,
            timeframe: Timeframe::T15m,
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct AdxParams {
    /// Chu kỳ Wilder ADX & ER đồng trục cho MacroRegime + Directional Force:
    /// - Cận dưới 8 khớp E[ER_RW(8)] ≈ 0.35 với ngưỡng min_trending_er = 0.35
    /// - Trần 36 cắt bỏ vùng chết ADX < 25 & warmup mù 26.5 ngày trên 4h
    #[dna(min = 8.0, max = 36.0, step = 2.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    /// 🧭 NEO KHUNG VĨ MÔ (Tiểu chặng 5B-Final): Giữ chuẩn >= 15m và cắt điểm mù 239 phút của 4h (chỉ chọn 15m, 1h)
    #[dna(subset = "15m, 1h")]
    pub timeframe: Timeframe,
}

impl Default for AdxParams {
    fn default() -> Self {
        Self {
            period: 14,
            timeframe: Timeframe::T15m,
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct BbandsParams {
    /// Chu kỳ Bollinger Bands (đồng trục với bb_atr tính squeeze_intensity trực giao & biên AbsorptionScout)
    #[dna(min = 10.0, max = 60.0, step = 2.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    /// Độ rộng độ lệch chuẩn phục vụ độc quyền AbsorptionScout (squeeze_intensity đã khử triệt tiêu nbdev)
    #[dna(min = 1.5, max = 3.0, step = 0.25)]
    pub nbdev: f64,
    /// 🧭 Tiểu chặng 5C-4: Cắt điểm mù 239 phút của 4h, đồng bộ dải khung chiến thuật (5m, 15m, 1h)
    #[dna(subset = "5m, 15m, 1h")]
    pub timeframe: Timeframe,
}

impl Default for BbandsParams {
    fn default() -> Self {
        Self {
            period: 20,
            nbdev: 2.0,
            timeframe: Timeframe::T15m,
        }
    }
}

/// Cảm biến Dải Bollinger Vi Mô Độc Lập cho Momentum Ignition (TODO-AUDIT-NEW-169, Tiểu chặng 5C-3)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct BbandsMomentumParams {
    #[dna(min = 10.0, max = 50.0, step = 2.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(min = 1.5, max = 3.0, step = 0.25)]
    pub nbdev: f64,
    #[dna(subset = "1m, 3m, 5m, 10m")]
    pub timeframe: Timeframe,
}

impl Default for BbandsMomentumParams {
    fn default() -> Self {
        Self {
            period: 20,
            nbdev: 2.0,
            timeframe: Timeframe::T5m,
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct AtrParams {
    /// Tiểu chặng 5C-4: Chu kỳ thước ATR vi mô (8..60, step 2 -> 26 bước, đồng bộ NAtrParams)
    #[dna(min = 8.0, max = 60.0, step = 2.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(subset = "1m, 3m, 5m")]
    pub timeframe: Timeframe,
}

impl Default for AtrParams {
    fn default() -> Self {
        Self {
            period: 14,
            timeframe: Timeframe::T5m,
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct NAtrParams {
    /// Chu kỳ NATR sàn kinh tế vĩ mô MacroFlatline (8..60, step 2; hoàn toàn trực giao với Chaos 5:50 từ Tiểu chặng 5B-Final)
    #[dna(min = 8.0, max = 60.0, step = 2.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    /// 🧭 NEO KHUNG VĨ MÔ (Tiểu chặng 5B-Final): Giữ chuẩn >= 15m và cắt điểm mù 239 phút của 4h (chỉ chọn 15m, 1h)
    #[dna(subset = "15m, 1h")]
    pub timeframe: Timeframe,
}

impl Default for NAtrParams {
    fn default() -> Self {
        Self {
            period: 14,
            timeframe: Timeframe::T15m,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct VolMaParams {
    #[serde(default = "default_vol_ma_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[serde(default = "default_vol_ma_timeframe")]
    pub timeframe: Timeframe,
}

fn default_vol_ma_period() -> usize { 20 }
fn default_vol_ma_timeframe() -> Timeframe { Timeframe::T1m }

impl Default for VolMaParams {
    fn default() -> Self {
        Self {
            period: default_vol_ma_period(),
            timeframe: default_vol_ma_timeframe(),
        }
    }
}

impl DnaMappable for VolMaParams {
    const DNA_WIDTH: usize = 0;
    fn update_from_dna(&mut self, _dna: &[f64]) {}
    fn parameter_defs() -> Vec<(String, ferro_trade::optimizer::ParamDefinition)> {
        Vec::new()
    }
    fn dna_signature() -> u64 {
        0
    }
}

/// Cảm biến Độ lệch chuẩn Giá Vi mô Realtime trên khung cơ sở (Tiểu chặng 5C-1: 15..300 nến, Step 15 -> 19 bước)
/// Khử hoàn toàn độ trễ đóng băng 4 phút của MTF 5m cho cả ClimaxReversal lẫn TrendPB Boundary Guard.
/// Không gắn `deny_unknown_fields` để JSON champion cũ có `"timeframe": "T5m"` vẫn deserialize sạch 100%.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct PriceZScoreParams {
    #[dna(min = 15.0, max = 300.0, step = 15.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub lookback: usize,
}

impl Default for PriceZScoreParams {
    fn default() -> Self {
        Self {
            lookback: 60,
        }
    }
}

/// Cảm biến Đột biến Khối lượng Vi mô Realtime trên khung cơ sở (Tiểu chặng 5C-3: 15..300 nến, Step 15 -> 19 bước)
/// Khử độ trễ đóng băng MTF cho cả Momentum Ignition & Absorption; không gắn `deny_unknown_fields` để JSON champion cũ có `"timeframe"` vẫn deserialize sạch 100%.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct VolZScoreParams {
    #[dna(min = 15.0, max = 300.0, step = 15.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub lookback: usize,
}

impl Default for VolZScoreParams {
    fn default() -> Self {
        Self {
            lookback: 60,
        }
    }
}

// Re-export MatrixConfig từ Tầng 2 (matrix/config.rs)
pub use crate::matrix::config::MatrixConfig;

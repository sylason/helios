use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};
use ferro_trade::data::Timeframe;

/// Cấu hình toàn bộ tầng Cảm Biến (Level 1 Sensors) theo chuẩn PA A1.5, Bước 1 A+ & Bước 2 G-Clean 3:
/// - 1 gen `macro_timeframe` chung (`15m, 30m, 1h, 2h, 4h`) cho toàn bộ cảm biến Vĩ mô (`trend`, `natr`).
/// - Tách đôi độc lập `atr_sl` (Tầng Risk, cố định `base_tf`) vs `atr_signal` (Tầng Tín Hiệu, cố định `base_tf`).
/// - Vòng 1 (`Isolation-First`): tạm gắn `#[dna(skip)]` cho cảm biến riêng của 4 scanner đang tắt (`kama_trend`, `kama_reversal`, `bbands`, `price_z_trend`, `price_z_reversal`) và `atr_sl.timeframe`, `atr_signal.timeframe`.
/// - Tách `micro_chaos` sang tầng Vi mô (khung `Base`, 1 gen `period [5..20]` phút).
/// - Không gắn `deny_unknown_fields` để JSON champion cũ vẫn deserialize sạch 100%.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct IndicatorsConfig {
    /// 🧭 PA A1.5 & G1_ER_Slope: 1 gen `macro_timeframe` chung (`15m, 30m, 45m, 1h, 2h, 3h, 4h, 6h, 8h`) cho toàn bộ cảm biến Vĩ mô.
    /// Diệt 100% Macro Split-Brain & kẽ hở GA lách `MacroFlatline`.
    #[dna(subset = "15m, 30m, 45m, 1h, 2h, 3h, 4h, 6h, 8h")]
    #[serde(default = "default_macro_timeframe")]
    pub macro_timeframe: Timeframe,

    /// Đường cân bằng động KAMA cho TrendPullback (chạy trên `macro_timeframe`, Vòng 1 tạm `#[dna(skip)]`)
    #[dna(skip)]
    #[serde(default, alias = "kama")]
    pub kama_trend: KamaParams,

    /// Đường cân bằng động KAMA cho ClimaxReversal (chạy trên `macro_timeframe`, Vòng 1 tạm `#[dna(skip)]`)
    #[dna(skip)]
    #[serde(default)]
    pub kama_reversal: KamaParams,

    /// Bộ lọc xu hướng & lực định hướng vĩ mô cũ (LinReg_Slope / ATR + ER, tạm cô lập Sprint 4+)
    // TODO(Sprint-4+): Gỡ #[dna(skip)] khi đánh giá lại LinRegSlope cho TrendPB/RangeOsc/Absorption
    #[dna(skip)]
    #[serde(default, alias = "adx")]
    pub trend: TrendParams,

    /// Dải Bollinger phòng nén chiến thuật cho AbsorptionScout & RangeOscillator (Vòng 1 tạm `#[dna(skip)]`)
    #[dna(skip)]
    #[serde(default)]
    pub bbands: BbandsParams,

    /// Dải Bollinger vi mô độc lập cho MomentumIgnition
    #[dna(nest)]
    #[serde(default)]
    pub bbands_momentum: BbandsMomentumParams,

    /// 🛡️ Thước ATR độc quyền 100% cho Tầng Risk (Initial SL buffer, fallback SL, Trailing SL, Anti-Spam)
    #[dna(nest)]
    #[serde(default, alias = "atr")]
    pub atr_sl: AtrSlParams,

    /// 🎯 Thước ATR độc quyền 100% cho Tầng Tín Hiệu (`RegCLV`, `climax_range`, `max_breakout_extension`, hộp `RangeOsc`, phòng nén `Absorption`)
    #[dna(nest)]
    #[serde(default)]
    pub atr_signal: AtrSignalParams,

    /// Sàn kinh tế vĩ mô NATR (chạy trực tiếp trên `macro_timeframe` Rolling)
    #[dna(nest)]
    #[serde(default)]
    pub natr: NAtrParams,

    /// 🌪️ Cảm biến bão hỗn loạn vi mô (chạy trực tiếp trên khung `Base`, 1 gen `period [5..20]`, nền dài `10 * period`)
    #[dna(nest)]
    #[serde(default)]
    pub micro_chaos: MicroChaosParams,

    /// Volume SMA nền nhận diện thanh khoản 0-vol & phạt mềm `vol_pen` (Non-DNA, chạy trên khung `Base`)
    #[dna(nest)]
    #[serde(default)]
    pub vol_ma: VolMaParams,

    /// Độ lệch chuẩn giá vi mô cho phanh đu đỉnh/đu đáy TrendPullback (chạy trên khung `Base`, Vòng 1 tạm `#[dna(skip)]`)
    #[dna(skip)]
    #[serde(default, alias = "price_z_score")]
    pub price_z_trend: PriceZScoreParams,

    /// Độ lệch chuẩn giá vi mô cho cò súng cao trào ClimaxReversal (chạy trên khung `Base`, Vòng 1 tạm `#[dna(skip)]`)
    #[dna(skip)]
    #[serde(default)]
    pub price_z_reversal: PriceZScoreParams,

    /// Độ lệch chuẩn đột biến khối lượng vi mô (tạm `#[dna(skip)]`: PA-D1a NoVolZ bỏ nhánh VolZ khỏi MomentumIgnition)
    #[dna(skip)]
    #[serde(default)]
    pub vol_z_score: VolZScoreParams,
}

fn default_macro_timeframe() -> Timeframe {
    Timeframe::T1h
}

impl Default for IndicatorsConfig {
    fn default() -> Self {
        Self {
            macro_timeframe: default_macro_timeframe(),
            kama_trend: KamaParams::default(),
            kama_reversal: KamaParams::default(),
            trend: TrendParams::default(),
            bbands: BbandsParams::default(),
            bbands_momentum: BbandsMomentumParams::default(),
            atr_sl: AtrSlParams::default(),
            atr_signal: AtrSignalParams::default(),
            natr: NAtrParams::default(),
            micro_chaos: MicroChaosParams::default(),
            vol_ma: VolMaParams::default(),
            price_z_trend: PriceZScoreParams::default(),
            price_z_reversal: PriceZScoreParams::default(),
            vol_z_score: VolZScoreParams::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct KamaParams {
    /// Chu kỳ ER nội bộ của KAMA (cận dưới 6 để triệt tiêu dị tật ER(2) = 1.00 trên random walk,
    /// trần 18 luôn nhỏ hơn long_period.min = 20 để bảo toàn bất biến short_period < long_period)
    #[dna(min = 6.0, max = 18.0, step = 2.0)]
    #[serde(default = "default_kama_short_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub short_period: usize,
    #[dna(min = 20.0, max = 80.0, step = 4.0)]
    #[serde(default = "default_kama_long_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub long_period: usize,
}

fn default_kama_short_period() -> usize { 10 }
fn default_kama_long_period() -> usize { 30 }

impl Default for KamaParams {
    fn default() -> Self {
        Self {
            short_period: default_kama_short_period(),
            long_period: default_kama_long_period(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TrendParams {
    /// Chu kỳ đồng trục cho `G-Clean 3` (ER + LinReg_Slope / ATR trên `macro_timeframe`):
    /// - Cận dưới 6 giúp khung `15m × 6 = 1.5h` phản ứng nhạy hơn ở đầu sóng
    /// - Trần 36 giữ cửa sổ quan sát vĩ mô tinh gọn, tránh warmup quá dài
    #[dna(min = 6.0, max = 36.0, step = 2.0)]
    #[serde(default = "default_trend_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
}

fn default_trend_period() -> usize { 14 }

impl Default for TrendParams {
    fn default() -> Self {
        Self {
            period: default_trend_period(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct BbandsParams {
    /// Chu kỳ Bollinger Bands (đồng trục với bb_atr tính squeeze_intensity trực giao & biên AbsorptionScout)
    #[dna(min = 10.0, max = 60.0, step = 2.0)]
    #[serde(default = "default_bbands_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    /// Độ rộng độ lệch chuẩn phục vụ độc quyền AbsorptionScout (squeeze_intensity đã khử triệt tiêu nbdev)
    #[dna(min = 1.5, max = 3.0, step = 0.25)]
    #[serde(default = "default_bbands_nbdev")]
    pub nbdev: f64,
    /// Khung thời gian phòng nén chiến thuật (luôn bị `enforce_invariants` kẹp `>= Base` & `< macro_timeframe`)
    #[dna(subset = "1m, 3m, 5m, 10m, 15m")]
    #[serde(default = "default_bbands_timeframe")]
    pub timeframe: Timeframe,
}

fn default_bbands_period() -> usize { 20 }
fn default_bbands_nbdev() -> f64 { 2.0 }
fn default_bbands_timeframe() -> Timeframe { Timeframe::T5m }

impl Default for BbandsParams {
    fn default() -> Self {
        Self {
            period: default_bbands_period(),
            nbdev: default_bbands_nbdev(),
            timeframe: default_bbands_timeframe(),
        }
    }
}

/// Cảm biến Kênh Donchian & Dải Bollinger Nến Đóng Vi Mô cho Momentum Ignition (PA-D1a Universal)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct BbandsMomentumParams {
    #[dna(min = 6.0, max = 60.0, step = 2.0)]
    #[serde(default = "default_bbands_mom_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(skip)]
    #[serde(default = "default_bbands_nbdev")]
    pub nbdev: f64,
    #[dna(subset = "5m, 10m, 15m, 30m, 45m, 1h, 2h")]
    #[serde(default = "default_bbands_mom_timeframe")]
    pub timeframe: Timeframe,
}

fn default_bbands_mom_period() -> usize { 10 }
fn default_bbands_mom_timeframe() -> Timeframe { Timeframe::T30m }

impl Default for BbandsMomentumParams {
    fn default() -> Self {
        Self {
            period: default_bbands_mom_period(),
            nbdev: default_bbands_nbdev(),
            timeframe: default_bbands_mom_timeframe(),
        }
    }
}

/// 🛡️ Thước đo ATR Vi Mô Độc Quyền cho Tầng Risk (`atr_sl`)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct AtrSlParams {
    /// Chu kỳ thước ATR vi mô cho Stop Loss / Trailing Stop (8..60, step 2 -> 26 bước)
    #[dna(min = 8.0, max = 60.0, step = 2.0)]
    #[serde(default = "default_atr_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    /// Khung thời gian độc lập cho thước `atr_sl` (Plan 3: tháo khóa cứng `T1h`, dải `15m..4h`)
    #[dna(subset = "15m, 30m, 45m, 1h, 2h, 4h")]
    #[serde(default = "default_atr_sl_timeframe")]
    pub timeframe: Timeframe,
}

/// 🎯 Thước đo ATR Vi Mô Độc Quyền cho Tầng Tín Hiệu (`atr_signal`)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct AtrSignalParams {
    /// Chu kỳ thước ATR vi mô cho tín hiệu Scanners (8..60, step 2 -> 26 bước)
    #[dna(min = 8.0, max = 60.0, step = 2.0)]
    #[serde(default = "default_atr_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(skip)]
    #[serde(default = "default_atr_timeframe")]
    pub timeframe: Timeframe,
}

/// Type alias tương thích ngược cho `AtrSlParams`
pub type AtrParams = AtrSlParams;

fn default_atr_period() -> usize { 14 }
fn default_atr_sl_timeframe() -> Timeframe { Timeframe::T1h }
fn default_atr_timeframe() -> Timeframe { Timeframe::T5m }

impl Default for AtrSlParams {
    fn default() -> Self {
        Self {
            period: default_atr_period(),
            timeframe: default_atr_sl_timeframe(),
        }
    }
}

impl Default for AtrSignalParams {
    fn default() -> Self {
        Self {
            period: default_atr_period(),
            timeframe: default_atr_timeframe(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct NAtrParams {
    /// Chu kỳ NATR sàn kinh tế vĩ mô MacroFlatline (8..60, step 2; chạy trên `macro_timeframe`)
    #[dna(min = 8.0, max = 60.0, step = 2.0)]
    #[serde(default = "default_natr_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
}

fn default_natr_period() -> usize { 14 }

impl Default for NAtrParams {
    fn default() -> Self {
        Self {
            period: default_natr_period(),
        }
    }
}

/// 🌪️ Cảm biến Bão Hỗn Loạn (`C3_0Dwell_30mBlk` — EXP 13F: 30m TR, EMA 75m/150m, ER 60m)
/// Tạm gắn `#[dna(skip)]` cho `period` (trước đây luôn bị kẹp `= 2` trên `1m` khi nâng lên block `T15m`), giữ struct để tương thích ngược JSON/DB cũ.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct MicroChaosParams {
    #[dna(skip)]
    #[serde(default = "default_micro_chaos_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
}

fn default_micro_chaos_period() -> usize { 5 }

impl Default for MicroChaosParams {
    fn default() -> Self {
        Self {
            period: default_micro_chaos_period(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct VolMaParams {
    #[serde(default = "default_vol_ma_period", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
}

fn default_vol_ma_period() -> usize { 20 }

impl Default for VolMaParams {
    fn default() -> Self {
        Self {
            period: default_vol_ma_period(),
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

/// Cảm biến Độ lệch chuẩn Giá Vi mô Realtime trên khung cơ sở `Base` (15..300 nến, Step 15 -> 19 bước).
/// Không gắn `deny_unknown_fields` để JSON champion cũ có `"timeframe": "T5m"` vẫn deserialize sạch 100%.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct PriceZScoreParams {
    #[dna(min = 15.0, max = 300.0, step = 15.0)]
    #[serde(default = "default_z_lookback", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub lookback: usize,
}

fn default_z_lookback() -> usize { 60 }

impl Default for PriceZScoreParams {
    fn default() -> Self {
        Self {
            lookback: default_z_lookback(),
        }
    }
}

/// Cảm biến Đột biến Khối lượng Vi mô Realtime trên khung cơ sở `Base` (15..300 nến, Step 15 -> 19 bước).
/// Dùng chung đồng bộ cho Momentum Ignition, Absorption, RangeOscillator & ClimaxReversal.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct VolZScoreParams {
    #[dna(min = 15.0, max = 300.0, step = 15.0)]
    #[serde(default = "default_z_lookback", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub lookback: usize,
}

impl Default for VolZScoreParams {
    fn default() -> Self {
        Self {
            lookback: default_z_lookback(),
        }
    }
}

// Re-export MatrixConfig từ Tầng 2 (matrix/config.rs)
pub use crate::matrix::config::MatrixConfig;

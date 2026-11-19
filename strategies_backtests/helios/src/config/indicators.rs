
use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};
use ferro_trade::data::Timeframe;
use ferro_trade::indicators::identifier::MaType;

#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct IndicatorsConfig {
    #[dna(nest)]
    pub kama: KamaParams,
    #[dna(nest)]
    pub adx: AdxParams,

    // CẢM BIẾN RSI ĐỘC LẬP PER-PLAYBOOK
    // [V3.3 TINH GIẢN DNA] Tắt gen cảm biến RSI riêng của Anomaly (giảm 2 gen)
    // #[dna(nest)]
    pub rsi_anomaly: RsiParams,

    #[dna(nest)]
    pub bbands: BbandsParams,
    #[dna(nest)]
    pub bbands_momentum: BbandsMomentumParams,
    #[dna(nest)]
    pub keltner: KeltnerParams,
    #[dna(nest)]
    pub macd: MacdParams,

    #[dna(nest)]
    pub atr: AtrParams,
    #[dna(nest)]
    pub natr: NAtrParams,
    #[dna(nest)]
    #[serde(default)]
    pub micro_natr: MicroNAtrParams,
    #[dna(nest)]
    pub vol_ma: VolMaParams,

    #[dna(nest)]
    pub price_z_score: PriceZScoreParams,
    #[dna(nest)]
    pub vol_z_score: VolZScoreParams,
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct KamaParams {
    #[dna(min = 2.0, max = 18.0, step = 4.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub short_period: usize, 
    #[dna(min = 20.0, max = 80.0, step = 4.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub long_period: usize,
    /// 🧭 NEO KHUNG VĨ MÔ (Macro Anchor): Khóa cận dưới Timeframe KAMA tối thiểu >= 15m (chỉ chọn 15m, 1h, 4h)
    #[dna(subset = "15m, 1h, 4h")]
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
    #[dna(min = 8.0, max = 80.0, step = 3.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize, 
    #[dna(subset = "5m, 15m, 1h, 4h")]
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
pub struct RsiParams {
    #[dna(min = 8.0, max = 80.0, step = 3.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize, 
    #[dna(subset = "5m, 15m, 1h, 4h")]
    pub timeframe: Timeframe,
}

impl Default for RsiParams {
    fn default() -> Self {
        Self {
            period: 14,
            timeframe: Timeframe::T15m,
        }
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct BbandsParams {
    #[dna(min = 8.0, max = 80.0, step = 3.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(min = 1.0, max = 5.0, step = 1.0)]
    pub nbdev: f64,
    #[dna(subset = "5m, 15m, 1h, 4h")]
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

/// Cảm biến Dải Bollinger Vi Mô Độc Lập cho Momentum Ignition (TODO-AUDIT-NEW-169)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct BbandsMomentumParams {
    #[dna(min = 10.0, max = 50.0, step = 2.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(min = 1.5, max = 3.0, step = 0.5)]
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
pub struct KeltnerParams {
    #[dna(min = 8.0, max = 80.0, step = 3.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(min = 1.0, max = 5.0, step = 1.0)]
    pub multiplier: f64,
    #[dna(skip)]
    #[serde(default = "default_timeframe")]
    pub timeframe: Timeframe,
    #[dna(options="SMA,EMA,WMA,HMA,RMA,DMA,DEMA,TMA,TEMA,WSMA,SMM,SWMA,TRIMA,LinReg,Vidya")]
    pub ma_type: MaType,
}

impl Default for KeltnerParams {
    fn default() -> Self {
        Self {
            period: 20,
            multiplier: 1.5,
            timeframe: Timeframe::T15m,
            ma_type: MaType::EMA,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct MacdParams {
    #[serde(default = "default_macd_fast", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub fast: usize, 
    #[serde(default = "default_macd_slow", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub slow: usize,
    #[serde(default = "default_macd_signal", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub signal: usize, 
    #[serde(default = "default_timeframe")]
    pub timeframe: Timeframe,
}

fn default_macd_fast() -> usize { 12 }
fn default_macd_slow() -> usize { 26 }
fn default_macd_signal() -> usize { 9 }
fn default_timeframe() -> Timeframe { Timeframe::T5m }

impl Default for MacdParams {
    fn default() -> Self {
        Self {
            fast: default_macd_fast(),
            slow: default_macd_slow(),
            signal: default_macd_signal(),
            timeframe: default_timeframe(),
        }
    }
}

impl DnaMappable for MacdParams {
    const DNA_WIDTH: usize = 0;
    fn update_from_dna(&mut self, _dna: &[f64]) {}
    fn parameter_defs() -> Vec<(String, ferro_trade::optimizer::ParamDefinition)> {
        Vec::new()
    }
    fn dna_signature() -> u64 {
        0
    }
}

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct AtrParams {
    #[dna(min = 5.0, max = 60.0, step = 1.0)]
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
    #[dna(min = 8.0, max = 80.0, step = 3.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(subset = "15m, 1h, 4h")]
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

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct MicroNAtrParams {
    #[dna(min = 5.0, max = 30.0, step = 1.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub period: usize,
    #[dna(subset = "1m, 3m, 5m")]
    pub timeframe: Timeframe,
}

impl Default for MicroNAtrParams {
    fn default() -> Self {
        Self {
            period: 14,
            timeframe: Timeframe::T1m,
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

/// Cảm biến Độ lệch chuẩn Giá Vi mô (Dùng cho Boundary Guard & Reversal)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct PriceZScoreParams {
    #[dna(min = 10.0, max = 300.0, step = 5.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub lookback: usize,
    #[dna(subset = "1m, 3m, 5m")]
    pub timeframe: Timeframe,
}

impl Default for PriceZScoreParams {
    fn default() -> Self {
        Self {
            lookback: 50,
            timeframe: Timeframe::T5m,
        }
    }
}

/// Cảm biến Đột biến Khối lượng Vi mô (Dùng cho Momentum Ignition & Absorption)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct VolZScoreParams {
    #[dna(min = 20.0, max = 400.0, step = 5.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub lookback: usize,
    #[dna(subset = "1m, 3m, 5m")]
    pub timeframe: Timeframe,
}

impl Default for VolZScoreParams {
    fn default() -> Self {
        Self {
            lookback: 50,
            timeframe: Timeframe::T5m,
        }
    }
}

// Re-export MatrixConfig từ Tầng 2 (matrix/config.rs)
pub use crate::matrix::config::MatrixConfig;

// strategies_backtests/helios/src/matrix/config.rs

use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct MatrixConfig {
    /// 🚀 Hệ số co giãn độ dốc KAMA chuẩn hóa theo ATR qua Tanh scaling (0.02 -> 1.00, Step 0.02 -> 50 nấc)
    #[dna(min = 0.02, max = 1.00, step = 0.02)]
    #[serde(default = "default_kama_slope_scale_atr")]
    pub kama_slope_scale_atr: f64,
}

impl Default for MatrixConfig {
    fn default() -> Self {
        Self {
            kama_slope_scale_atr: default_kama_slope_scale_atr(),
        }
    }
}

pub fn default_kama_slope_scale_atr() -> f64 { 0.20 }

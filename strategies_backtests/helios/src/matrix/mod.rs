// strategies_backtests/helios/src/matrix/mod.rs

pub mod config;
pub mod regime;

use std::sync::Arc;
use crate::sensors::HeliosSensors;
use crate::strategy::core_v3::config::HeliosConfigV3;

pub use config::MatrixConfig;

/// [LEVEL 2: MARKET MATRIX V3.3]
/// Chứa các dữ liệu đã được chuẩn hóa (Normalized 0.x hoặc -1.0 to 1.0).
/// Bổ sung thêm các Regime Multipliers chuẩn Quant phục vụ cho Arbiter.
#[derive(Clone, Debug, Default)]
pub struct MarketMatrixV3 {
    // --- 🚀 3 TRỤC ĐO VẬT LÝ TRỰC GIAO ---
    pub kama_slope_atr: Arc<Vec<f64>>,   // Độ dốc KAMA chuẩn hóa theo ATR phi thứ nguyên [-1.0, 1.0]
    pub chaos_index: Arc<Vec<f64>>,      // Chỉ số bão hỗn loạn Whipsaw [0.0, 1.0]
    pub trend_strength: Arc<Vec<f64>>,   // Sức mạnh xu hướng ADX tuyến tính [0.0, 1.0]

    // --- 🧭 Hướng & Biến động Dải Bollinger/Keltner ---
    pub bb_middle_slope_adj: Arc<Vec<f64>>, // 🛡️ FLAW-REG.10: Độ dốc chuẩn hóa của trục giữa BB Middle (SMA 20) [-2.0, 2.0]
    pub squeeze_intensity: Arc<Vec<f64>>,   // Cường độ nén BB/KC [0.0, 1.0]
    pub bb_width_norm: Arc<Vec<f64>>,       // (Upper - Lower) / Middle kẹp trần [0.0, 1.0]
}

/// Type alias theo chuẩn cấu trúc mới
pub type MarketMatrix = MarketMatrixV3;

impl MarketMatrixV3 {
    /// Khởi tạo MarketMatrixV3 từ HeliosConfigV3 và HeliosSensors (Backward-compatible).
    pub fn from_sensors(config: &HeliosConfigV3, sensors: &HeliosSensors) -> Self {
        Self::from_config(&config.matrix, sensors)
    }

    /// Khởi tạo MarketMatrixV3 trực tiếp từ MatrixConfig và HeliosSensors (Decoupled & Testable).
    pub fn from_config(config: &MatrixConfig, sensors: &HeliosSensors) -> Self {
        let len = sensors.closes.len();
        if len == 0 {
            return Self::default();
        }

        let (squeeze_intensity, bb_width_norm) = regime::compute_squeeze_and_width(sensors);
        let trend_strength = regime::compute_trend_strength(sensors);
        let scale_atr = if config.kama_slope_scale_atr <= 0.0 { 0.20 } else { config.kama_slope_scale_atr };
        let kama_slope_atr = regime::compute_kama_slope_atr(sensors, scale_atr);
        let chaos_index = regime::compute_chaos_index(sensors);
        let bb_middle_slope_adj = regime::compute_bb_middle_slope_adj(sensors);

        Self {
            kama_slope_atr: Arc::new(kama_slope_atr),
            chaos_index: Arc::new(chaos_index),
            trend_strength: Arc::new(trend_strength),
            bb_middle_slope_adj: Arc::new(bb_middle_slope_adj),
            squeeze_intensity: Arc::new(squeeze_intensity),
            bb_width_norm: Arc::new(bb_width_norm),
        }
    }
}

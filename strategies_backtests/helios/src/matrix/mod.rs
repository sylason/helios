// strategies_backtests/helios/src/matrix/mod.rs

pub mod config;
pub mod regime;

use std::sync::Arc;
use crate::sensors::HeliosSensors;
use crate::config::HeliosConfigV3;

pub use config::MatrixConfig;

/// [LEVEL 2: MARKET MATRIX V3.3]
/// Chứa các dữ liệu đã được chuẩn hóa (Normalized 0.x hoặc -1.0 to 1.0).
/// Bổ sung thêm các Regime Multipliers chuẩn Quant phục vụ cho Arbiter.
#[derive(Clone, Debug, Default)]
pub struct MarketMatrixV3 {
    // --- 🚀 3 TRỤC ĐO VẬT LÝ TRỰC GIAO ---
    pub directional_force: Arc<Vec<f64>>, // Lực định hướng ròng (DI+ - DI-) / 100.0 phi thứ nguyên [-1.0, 1.0]
    pub chaos_index: Arc<Vec<f64>>,       // Chỉ số bão hỗn loạn Whipsaw [0.0, 1.0]
    pub trend_strength: Arc<Vec<f64>>,    // Sức mạnh xu hướng ADX tuyến tính [0.0, 1.0]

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
    pub fn from_config(_config: &MatrixConfig, sensors: &HeliosSensors) -> Self {
        let len = sensors.closes.len();
        if len == 0 {
            return Self::default();
        }

        let (squeeze_intensity, bb_width_norm) = regime::compute_squeeze_and_width(sensors);
        let trend_strength = regime::compute_trend_strength(sensors);
        let directional_force = regime::compute_directional_force(sensors);
        let chaos_index = regime::compute_chaos_index(sensors);
        let bb_middle_slope_adj = regime::compute_bb_middle_slope_adj(sensors);

        Self {
            directional_force: Arc::new(directional_force),
            chaos_index: Arc::new(chaos_index),
            trend_strength: Arc::new(trend_strength),
            bb_middle_slope_adj: Arc::new(bb_middle_slope_adj),
            squeeze_intensity: Arc::new(squeeze_intensity),
            bb_width_norm: Arc::new(bb_width_norm),
        }
    }

    /// Đọc lực định hướng ròng tại bar `i`, tự động fallback về `(sensors.pdi - sensors.mdi) / 100.0`
    /// khi `MarketMatrixV3` rỗng hoặc chưa được tính (nhất quán 1:1 qua mọi Scanner & Telemetry).
    #[inline]
    pub fn directional_force_or(&self, i: usize, sensors: &HeliosSensors) -> f64 {
        if let Some(val) = self.directional_force.get(i).copied().filter(|v| v.is_finite()) {
            return val;
        }
        let pdi = sensors.pdi.get(i).copied().unwrap_or(f64::NAN);
        let mdi = sensors.mdi.get(i).copied().unwrap_or(f64::NAN);
        regime::compute_directional_force_point(pdi, mdi)
    }
}

// strategies_backtests/helios/src/matrix/mod.rs

pub mod config;
pub mod regime;

use std::sync::Arc;
use crate::sensors::HeliosSensors;
use crate::config::HeliosConfigV3;

pub use config::MatrixConfig;

/// [LEVEL 2: MARKET MATRIX V3.3]
/// Chứa 3 trục đo vật lý trực giao đã chuẩn hóa (phi thứ nguyên, Honest `NaN` Policy):
/// - `directional_force`: `[-1.0, +1.0]` từ `(DI+ - DI-) / 100.0` (đồng trục `AdxParams`).
/// - `chaos_index`: `[0.0, 1.0]` từ `chaos_ratio` & `chaos_er` (đồng trục `NAtrParams`).
/// - `squeeze_intensity`: `[0.0, 1.0]` từ `bb_w / bb_nbdev` & `bb_atr` (đồng trục `BbandsParams`).
#[derive(Clone, Debug, Default)]
pub struct MarketMatrixV3 {
    pub directional_force: Arc<Vec<f64>>,
    pub chaos_index: Arc<Vec<f64>>,
    pub squeeze_intensity: Arc<Vec<f64>>,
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

        let squeeze_intensity = regime::compute_squeeze_intensity(sensors);
        let directional_force = regime::compute_directional_force(sensors);
        let chaos_index = regime::compute_chaos_index(sensors);

        Self {
            directional_force: Arc::new(directional_force),
            chaos_index: Arc::new(chaos_index),
            squeeze_intensity: Arc::new(squeeze_intensity),
        }
    }

    /// Đọc lực định hướng ròng tại bar `i`:
    /// - Nếu `self.directional_force` có phần tử tại `i`: trả thẳng giá trị đó (kể cả `f64::NAN` tường minh,
    ///   không nuốt thành fallback — Ticket #1 Chặng 4A).
    /// - Chỉ fallback sang `(sensors.pdi - sensors.mdi) / 100.0` khi `MarketMatrixV3` rỗng/chưa có bar `i`.
    #[inline]
    pub fn directional_force_or(&self, i: usize, sensors: &HeliosSensors) -> f64 {
        if let Some(val) = self.directional_force.get(i).copied() {
            return val;
        }
        let pdi = sensors.pdi.get(i).copied().unwrap_or(f64::NAN);
        let mdi = sensors.mdi.get(i).copied().unwrap_or(f64::NAN);
        regime::compute_directional_force_point(pdi, mdi)
    }
}

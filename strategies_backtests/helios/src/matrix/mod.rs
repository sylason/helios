// strategies_backtests/helios/src/matrix/mod.rs

pub mod config;
pub mod regime;

use std::sync::Arc;
use crate::sensors::HeliosSensors;
use crate::config::{HeliosConfigV3, RiskBaseParams};

pub use config::MatrixConfig;

/// [LEVEL 2: MARKET MATRIX V3.4]
/// Chứa 3 trục đo vật lý trực giao đã chuẩn hóa (phi thứ nguyên, Honest `NaN` Policy):
/// - `directional_force`: `[-1.0, +1.0]` từ `tanh(LinReg_Slope / ATR_macro)` (đồng khung `macro_timeframe`).
/// - `chaos_index`: `[0.0, 1.0]` từ `micro_chaos_atr_short`, `micro_chaos_atr_long`, `micro_chaos_er` + sàn `effective_friction * close` (tầng Vi mô `Base`).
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
    /// Khởi tạo MarketMatrixV3 từ HeliosConfigV3 và HeliosSensors (có sẵn `risk_base` để tính sàn `effective_friction * close`).
    pub fn from_sensors(config: &HeliosConfigV3, sensors: &HeliosSensors) -> Self {
        let effective_friction =
            crate::risk::RiskManager::effective_friction(&config.risk_management.risk_base);
        Self::from_config_with_friction(&config.matrix, sensors, effective_friction)
    }

    /// Khởi tạo MarketMatrixV3 trực tiếp từ MatrixConfig và HeliosSensors (dùng `effective_friction` mặc định).
    pub fn from_config(config: &MatrixConfig, sensors: &HeliosSensors) -> Self {
        let default_friction =
            crate::risk::RiskManager::effective_friction(&RiskBaseParams::default());
        Self::from_config_with_friction(config, sensors, default_friction)
    }

    /// Khởi tạo MarketMatrixV3 với `effective_friction` tường minh (Decoupled & Testable).
    pub fn from_config_with_friction(
        _config: &MatrixConfig,
        sensors: &HeliosSensors,
        effective_friction: f64,
    ) -> Self {
        let len = sensors.closes.len();
        if len == 0 {
            return Self::default();
        }

        let squeeze_intensity = regime::compute_squeeze_intensity(sensors);
        let directional_force = regime::compute_directional_force(sensors);
        let chaos_index = regime::compute_chaos_index(sensors, effective_friction);

        Self {
            directional_force: Arc::new(directional_force),
            chaos_index: Arc::new(chaos_index),
            squeeze_intensity: Arc::new(squeeze_intensity),
        }
    }

    /// Đọc lực định hướng ròng tại bar `i`:
    /// - Nếu `self.directional_force` có phần tử tại `i`: trả thẳng giá trị đó (kể cả `f64::NAN` tường minh,
    ///   không nuốt thành fallback — Ticket #1 Chặng 4A).
    /// - Chỉ fallback sang `tanh(trend_slope / trend_atr)` khi `MarketMatrixV3` rỗng/chưa có bar `i`.
    #[inline]
    pub fn directional_force_or(&self, i: usize, sensors: &HeliosSensors) -> f64 {
        if let Some(val) = self.directional_force.get(i).copied() {
            if val.is_finite() {
                return val;
            }
            // TODO(Sprint-4+): Fallback telemetry theo Dual-EMA khi LinRegSlope đang cô lập
            if let (Some(&ef), Some(&es)) = (sensors.ema_fast_macro.get(i), sensors.ema_slow_macro.get(i)) {
                if ef.is_finite() && es.is_finite() && es > 0.0 {
                    return (((ef - es) / es) * 50.0).tanh().clamp(-1.0, 1.0);
                }
            }
            return val;
        }
        let slope = sensors.trend_slope.get(i).copied().unwrap_or(f64::NAN);
        let atr = sensors.trend_atr.get(i).copied().unwrap_or(f64::NAN);
        let legacy = regime::compute_directional_force_point(slope, atr);
        if legacy.is_finite() {
            return legacy;
        }
        if let (Some(&ef), Some(&es)) = (sensors.ema_fast_macro.get(i), sensors.ema_slow_macro.get(i)) {
            if ef.is_finite() && es.is_finite() && es > 0.0 {
                return (((ef - es) / es) * 50.0).tanh().clamp(-1.0, 1.0);
            }
        }
        f64::NAN
    }
}

// strategies_backtests/helios/src/matrix/config.rs

use ferro_trade::optimizer::DnaMappable;
use serde::Deserialize;

/// Cấu hình Tầng Ma trận (TASK-FORENSIC-05: gỡ `kama_slope_scale_atr`, trục DI đã tự chuẩn hóa [-1.0, 1.0]).
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct MatrixConfig {}

impl DnaMappable for MatrixConfig {
    const DNA_WIDTH: usize = 0;

    fn update_from_dna(&mut self, _dna: &[f64]) {}

    fn parameter_defs() -> Vec<(String, ferro_trade::optimizer::ParamDefinition)> {
        Vec::new()
    }

    fn dna_signature() -> u64 {
        0
    }
}

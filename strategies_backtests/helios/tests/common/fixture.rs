// strategies_backtests/helios/tests/common/fixture.rs
#![allow(dead_code)]

use std::sync::Arc;
use helios::strategy::sensors::HeliosSensors;

/// Tạo nhanh bộ cảm biến HeliosSensors với các giá trị mặc định sạch sẽ, chống lỗi Index Out of Bounds
pub fn mock_sensors_default(len: usize, base_price: f64) -> HeliosSensors {
    let mut s = HeliosSensors::default();
    s.closes = Arc::new(vec![base_price; len]);
    s.highs = Arc::new(vec![base_price * 1.002; len]);
    s.lows = Arc::new(vec![base_price * 0.998; len]);
    s.volumes = Arc::new(vec![1000.0; len]);
    s.natr = Arc::new(vec![1.5; len]);
    s.z_score = Arc::new(vec![0.0; len]);
    s.vol_z_score = Arc::new(vec![0.0; len]);
    s.mfi = Arc::new(vec![50.0; len]);
    s.adx = Arc::new(vec![20.0; len]);
    s.pdi = Arc::new(vec![20.0; len]);
    s.mdi = Arc::new(vec![20.0; len]);
    s.kama_mid = Arc::new(vec![base_price; len]);
    s.bb_upper = Arc::new(vec![base_price * 1.01; len]);
    s.bb_middle = Arc::new(vec![base_price; len]);
    s.bb_lower = Arc::new(vec![base_price * 0.99; len]);
    s.atr_sl = Arc::new(vec![base_price * 0.005; len]);
    s.impulse_floor = Arc::new(vec![base_price * 0.99; len]);
    s.impulse_ceiling = Arc::new(vec![base_price * 1.01; len]);
    s.cmo_trend_wave = Arc::new(vec![0.0; len]);
    s.cmf_trend = Arc::new(vec![0.0; len]);
    s
}

/// Helper tạo nến giả lập có râu quét thanh khoản (Hammer / Pinbar)
pub fn create_hammer_bar(open: f64, close: f64, low_wick: f64) -> (f64, f64, f64, f64) {
    let high = open.max(close) + (open - close).abs() * 0.1;
    let low = open.min(close) - low_wick;
    (open, high, low, close)
}

// strategies_backtests/helios/tests/common/fixture.rs
#![allow(dead_code)]

use std::sync::Arc;
use helios::strategy::sensors::HeliosSensors;

/// Helper điền sẵn 4 đường Dual-EMA giả lập hợp lệ (`Some(true)` = Bullish, `Some(false)` = Bearish, `None` = Neutral lệch pha).
pub fn set_mock_dual_ema(s: &mut HeliosSensors, len: usize, bull: Option<bool>) {
    match bull {
        Some(true) => {
            s.ema_fast_macro = Arc::new(vec![105.0; len]);
            s.ema_slow_macro = Arc::new(vec![100.0; len]);
            s.ema_fast_anchor = Arc::new(vec![105.0; len]);
            s.ema_slow_anchor = Arc::new(vec![100.0; len]);
        }
        Some(false) => {
            s.ema_fast_macro = Arc::new(vec![95.0; len]);
            s.ema_slow_macro = Arc::new(vec![100.0; len]);
            s.ema_fast_anchor = Arc::new(vec![95.0; len]);
            s.ema_slow_anchor = Arc::new(vec![100.0; len]);
        }
        None => {
            s.ema_fast_macro = Arc::new(vec![105.0; len]);
            s.ema_slow_macro = Arc::new(vec![100.0; len]);
            s.ema_fast_anchor = Arc::new(vec![95.0; len]);
            s.ema_slow_anchor = Arc::new(vec![100.0; len]);
        }
    }
}

/// Tạo nhanh bộ cảm biến HeliosSensors với các giá trị mặc định sạch sẽ, chống lỗi Index Out of Bounds
pub fn mock_sensors_default(len: usize, base_price: f64) -> HeliosSensors {
    let mut s = HeliosSensors::default();
    s.closes = Arc::new(vec![base_price; len]);
    s.highs = Arc::new(vec![base_price * 1.002; len]);
    s.lows = Arc::new(vec![base_price * 0.998; len]);
    s.volumes = Arc::new(vec![1000.0; len]);
    s.natr = Arc::new(vec![1.5; len]);
    s.micro_chaos_atr_short = Arc::new(vec![base_price * 0.002; len]);
    s.micro_chaos_atr_long = Arc::new(vec![base_price * 0.002; len]);
    s.micro_chaos_er = Arc::new(vec![0.5; len]);
    s.z_score_trend = Arc::new(vec![0.0; len]);
    s.z_score_reversal = Arc::new(vec![0.0; len]);
    s.vol_z_score = Arc::new(vec![0.0; len]);
    s.ema_fast_macro = Arc::new(vec![base_price; len]);
    s.ema_slow_macro = Arc::new(vec![base_price; len]);
    s.ema_fast_anchor = Arc::new(vec![base_price; len]);
    s.ema_slow_anchor = Arc::new(vec![base_price; len]);
    s.donchian_prev_u = Arc::new(vec![base_price * 1.005; len]);
    s.donchian_prev_l = Arc::new(vec![base_price * 0.995; len]);
    s.mom_micro_close = Arc::new(vec![base_price; len]);
    s.mom_bar_seq = Arc::new((0..len).map(|i| i as f64).collect());
    s.vol_z_micro = Arc::new(vec![0.0; len]);
    s.trend_slope = Arc::new(vec![0.0; len]);
    s.trend_atr = Arc::new(vec![base_price * 0.01; len]);
    s.kama_trend = Arc::new(vec![base_price; len]);
    s.kama_trend_atr = Arc::new(vec![base_price * 0.01; len]);
    s.kama_reversal = Arc::new(vec![base_price; len]);
    s.kama_reversal_atr = Arc::new(vec![base_price * 0.01; len]);
    s.bb_upper = Arc::new(vec![base_price * 1.01; len]);
    s.bb_middle = Arc::new(vec![base_price; len]);
    s.bb_lower = Arc::new(vec![base_price * 0.99; len]);
    s.atr_sl = Arc::new(vec![base_price * 0.005; len]);
    s.atr_signal = Arc::new(vec![base_price * 0.005; len]);
    s
}

/// Helper tạo nến giả lập có râu quét thanh khoản (Hammer / Pinbar)
pub fn create_hammer_bar(open: f64, close: f64, low_wick: f64) -> (f64, f64, f64, f64) {
    let high = open.max(close) + (open - close).abs() * 0.1;
    let low = open.min(close) - low_wick;
    (open, high, low, close)
}

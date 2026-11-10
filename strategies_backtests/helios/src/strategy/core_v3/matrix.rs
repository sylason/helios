// strategies_backtests/helios/src/strategy/core_v3/matrix.rs

use std::sync::Arc;
use crate::strategy::sensors::HeliosSensors;
use crate::strategy::core_v3::config::HeliosConfigV3;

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

impl MarketMatrixV3 {
    pub fn from_sensors(config: &HeliosConfigV3, sensors: &HeliosSensors) -> Self {
        let len = sensors.closes.len();
        if len == 0 {
            return Self::default();
        }
        
        let mut bb_width_norm = Vec::with_capacity(len);
        let mut sqz_raw = Vec::with_capacity(len);

        for i in 0..len {
            let bu = sensors.bb_upper.get(i).copied().unwrap_or(f64::NAN);
            let bl = sensors.bb_lower.get(i).copied().unwrap_or(f64::NAN);
            let bm = sensors.bb_middle.get(i).copied().unwrap_or(f64::NAN);
            let bb_w = bu - bl;

            // 🛡️ TASK-MAT-08: Kẹp trần 1.0 cho bb_width_norm chống bùng nổ vô tận khi flash crash
            let norm = if bm > 1e-9 && bb_w.is_finite() {
                (bb_w.max(0.0) / bm).clamp(0.0, 1.0)
            } else {
                0.0
            };
            bb_width_norm.push(norm);

            let ku = sensors.kc_upper.get(i).copied().unwrap_or(f64::NAN);
            let kl = sensors.kc_lower.get(i).copied().unwrap_or(f64::NAN);
            let kc_w = ku - kl;

            // 🚀 TASK-MAT-02 & TASK-MAT-06 (Safe Math Soft Squeeze):
            // - Mẫu số kc_w > 1e-9 và tử số bb_w hữu hạn
            // - Khi kc_w <= 1e-9 hoặc dữ liệu không hợp lệ -> sqz_raw = 0.0 (không nén)
            let sqz_continuous = if kc_w > 1e-9 && bb_w.is_finite() {
                let ratio = (bb_w.max(0.0) / kc_w).max(0.0);
                let val = 1.0 / (1.0 + ratio * ratio);
                val.clamp(0.0, 1.0)
            } else {
                0.0
            };
            sqz_raw.push(sqz_continuous);
        }

        // 🚀 TASK-MAT-03 & TASK-MAT-06: Chuẩn hóa tuyến tính thuần khiết ADX / 100.0 (Occam's Scalpel)
        let mut trend_strength = Vec::with_capacity(len);
        for i in 0..len {
            let adx_v = sensors.adx.get(i).copied().unwrap_or(f64::NAN);
            let val = if adx_v.is_finite() && adx_v > 0.0 {
                (adx_v / 100.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            trend_strength.push(val);
        }

        // 🚀 [TODO-AUDIT-NEW-19 / TODO-MAT-01]: Thoát bẫy thoái hóa phân vị 0.50 (Stationary Percentile Drift).
        // sqz_raw bản thân đã là đại lượng phi thứ nguyên tuyệt đối [0.0, 1.0], gán trực tiếp không qua rolling_percentile.
        let squeeze_intensity = sqz_raw;

        // 🚀 1. DỐC KAMA CHUẨN HÓA THEO ATR QUA TANH SCALING (TODO-AUDIT-NEW-20 / TODO-MAT-02)
        // Khôi phục gradient trơn mượt phi tuyến tính, triệt tiêu hiện tượng kẹt trần và mù giảm tốc của clamp(-1, 1).
        let scale_atr = if config.matrix.kama_slope_scale_atr <= 0.0 { 0.20 } else { config.matrix.kama_slope_scale_atr };
        let kama_slope_atr: Vec<f64> = sensors.kama_slope_adj.iter().map(|&s| {
            if s.is_finite() { (s / scale_atr).tanh() } else { 0.0 }
        }).collect();

        // 🚀 2. CHỈ SỐ BÃO HỖN LOẠN WHIPSAW O(1) LIÊN TỤC (TODO-AUDIT-NEW-157 & TODO-AUDIT-NEW-158)
        // Triệt tiêu hoàn toàn dị tật forward-fill MTF percentile và bẫy nhiễu sàn 0.25 khi flatline.
        // Hằng số vật lý: 1.0 đơn vị biến động vượt chuẩn (tương đương biến động tăng thêm 100% so với SMA50)
        const CHAOS_EXCESS_BASE_SCALE: f64 = 1.0;

        let mut chaos_index = Vec::with_capacity(len);
        for i in 0..len {
            let raw_chaos = sensors.chaos_ratio.get(i).copied().unwrap_or(f64::NAN);
            let raw_er = sensors.efficiency_ratio.get(i).copied().unwrap_or(f64::NAN);

            let ch = if raw_chaos.is_finite() && raw_er.is_finite() {
                // c_r: Độ to của sóng vượt mức trung bình lịch sử 50 nến (chaos_ratio = NATR / SMA50)
                let excess_vol = (raw_chaos - 1.0).max(0.0);
                let c_r = (excess_vol / CHAOS_EXCESS_BASE_SCALE).tanh();

                // noise: Tỷ lệ giật lắc không định hướng (1.0 - Kaufman ER)
                let noise = (1.0 - raw_er.clamp(0.0, 1.0)).clamp(0.0, 1.0);

                // Bão Whipsaw = Sóng to vượt chuẩn * Hướng đi giật cục
                (c_r * noise).clamp(0.0, 1.0)
            } else {
                0.0
            };

            chaos_index.push(ch);
        }
        
        // 🚀 3. ĐỘ DỐC TRỤC GIỮA BB MIDDLE (KẸP BIÊN [-2.0, 2.0] THEO TASK-MAT-08)
        let bb_middle_slope_adj: Vec<f64> = sensors.bb_middle_slope_adj.iter().map(|&s| {
            if s.is_finite() { s.clamp(-2.0, 2.0) } else { 0.0 }
        }).collect();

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

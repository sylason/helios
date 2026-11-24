
use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 4: BỘ 6 CHIẾN ĐỘI TÁC CHIẾN BẮN TỈA (TACTICAL SNIPER CONFIG)
/// ============================================================================
/// Cấu hình các cảm biến kích hoạt mềm và ngưỡng kích hoạt (min_activation_score)
/// cho đúng 6 Tactical Scanners độc lập theo chuẩn Phổ Quát (Universal 1% -> 99%, Step 3%).
#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct TacticalSniperConfig {
    #[dna(nest)]
    pub pullback: TacticalPullbackParams,
    #[dna(nest)]
    pub momentum: TacticalMomentumParams,
    // [TODO-AUDIT-NEW-198] Bật lại 8 gen trực giao của Range Oscillator (Hộp cấu trúc VAH/VAL/POC)
    #[dna(nest)]
    pub range: TacticalRangeParams,
    #[dna(nest)]
    pub reversal: TacticalReversalParams,
    // [V3.3 TINH GIẢN DNA] Tắt gen của Anomaly Fade (giảm 5 gen)
    // #[dna(nest)]
    pub anomaly: TacticalAnomalyParams,
    #[dna(nest)]
    pub absorption: TacticalAbsorptionParams,
}

/// 🏹 1. CHIẾN ĐỘI TREND PULLBACK (Chặng 2E — Săn nhịp hồi & nhịp nghỉ cân bằng KAMA, 6 DNA trực giao)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalPullbackParams {
    /// 1. Lực định hướng ròng tối thiểu |(DI+ - DI-)/100| (0.025 -> 0.30, Step 0.025 -> 11 bước)
    #[dna(min = 0.025, max = 0.30, step = 0.025)]
    #[serde(default = "default_pullback_min_directional_force", alias = "kama_slope_threshold")]
    pub min_directional_force: f64,

    /// 3. Khoảng cách tối đa phía thuận chiều từ giá đến KAMA (0.25 -> 3.25 ATR, Step 0.20 -> 15 bước)
    #[dna(min = 0.25, max = 3.25, step = 0.20)]
    #[serde(default = "default_pullback_max_dist_atr")]
    pub max_pullback_dist_atr: f64,

    /// 4. Biên nhúng tối đa dưới KAMA trước khi gãy cấu trúc xu hướng (0.00 -> 1.00 ATR, Step 0.10 -> 10 bước)
    #[dna(min = 0.00, max = 1.00, step = 0.10)]
    #[serde(default = "default_pullback_invalidation_buffer_atr")]
    pub invalidation_buffer_atr: f64,

    /// 5. Trần Z-Score chống mua đuổi đỉnh / bán đuổi đáy (0.60 -> 2.60, Step 0.10 -> 20 bước)
    #[dna(min = 0.60, max = 2.60, step = 0.10)]
    #[serde(default = "default_pullback_max_boundary_z")]
    pub max_boundary_z: f64,

    /// 6. Ngưỡng CLV lưỡng cực tối thiểu [-1, +1] xác nhận nến đỡ nhịp hồi (0.10 -> 0.90, Step 0.05 -> 16 bước)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_pullback_min_clv")]
    pub min_clv: f64,

    /// 7. Đệm ATR bảo vệ SL cấu trúc cụm 2 nến (0.10 -> 2.50 ATR, Step 0.20 -> 12 bước)
    #[dna(min = 0.10, max = 2.50, step = 0.20)]
    #[serde(default = "default_pullback_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// Ngưỡng kích hoạt mềm sàn kỹ thuật (non-DNA, mặc định 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,
}

impl Default for TacticalPullbackParams {
    fn default() -> Self {
        Self {
            min_directional_force: default_pullback_min_directional_force(),
            max_pullback_dist_atr: default_pullback_max_dist_atr(),
            invalidation_buffer_atr: default_pullback_invalidation_buffer_atr(),
            max_boundary_z: default_pullback_max_boundary_z(),
            min_clv: default_pullback_min_clv(),
            struct_sl_buffer_atr: default_pullback_sl_buffer_atr(),
            min_activation_score: default_min_activation_score(),
        }
    }
}

impl TacticalPullbackParams {
    /// Lực định hướng ròng tối thiểu hiệu dụng đã làm sạch (`[0.025, 0.30]`, fallback `0.05` nếu `NaN/±Inf`)
    #[inline]
    pub fn effective_min_directional_force(&self) -> f64 {
        let raw = if self.min_directional_force.is_finite() {
            self.min_directional_force
        } else {
            default_pullback_min_directional_force()
        };
        raw.clamp(0.025, 0.30)
    }

    /// Trần Z-Score Boundary Guard hiệu dụng đã làm sạch (`[0.60, 2.60]`, fallback `1.60` nếu `NaN/±Inf`)
    #[inline]
    pub fn effective_max_boundary_z(&self) -> f64 {
        let raw = if self.max_boundary_z.is_finite() {
            self.max_boundary_z
        } else {
            default_pullback_max_boundary_z()
        };
        raw.clamp(0.60, 2.60)
    }
}

/// ⚡ 2. CHIẾN ĐỘI MOMENTUM IGNITION (Săn cú bứt phá thật sau vùng nén bằng Nến + Volume + Pure Orderflow)
/// Chặng 2A: Gỡ bỏ 3 gen thừa (`rsi_threshold`, `w_volume`, `min_mtf_headroom_rr`) -> Giữ 9 gen trực giao dải rộng (11-20 bước).
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalMomentumParams {
    /// Ngưỡng Z-Score bùng nổ xung lực khối lượng (0.50 -> 3.50 sigma, Step 0.15 -> 20 bước)
    #[dna(min = 0.50, max = 3.50, step = 0.15)]
    pub vol_z_threshold: f64,

    /// Ngưỡng kích hoạt mềm Momentum Ignition (Sàn kỹ thuật 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// Đệm ATR dưới đáy/đỉnh nến bùng nổ để đặt Stop Loss cấu trúc (0.10 -> 2.50 ATR, Step 0.15 -> 16 bước)
    #[dna(min = 0.10, max = 2.50, step = 0.15)]
    #[serde(default = "default_momentum_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// 🎯 Ngưỡng lực nến đóng cửa dứt khoát CLV tối thiểu, chặn nến rút râu (0.10 -> 0.90, Step 0.05 -> 16 bước)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_momentum_min_clv")]
    pub min_clv: f64,

    /// 🛡️ Ngưỡng lực định hướng ngược chiều tối đa cấm lao ngược sóng vĩ mô (0.00 -> 0.50, Step 0.025 -> 20 bước)
    #[dna(min = 0.00, max = 0.50, step = 0.025)]
    #[serde(default = "default_momentum_max_adverse_force", alias = "max_adverse_slope")]
    pub max_adverse_force: f64,

    /// 🚀 Trọng số trụ Độ dứt khoát Nến & Orderflow (0.10 -> 0.90, Step 0.05 -> 16 bước; trụ Volume = 1.0 - w_breakout)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_momentum_w_breakout")]
    pub w_breakout: f64,

    /// ⏳ [TODO-AUDIT-NEW-47] Thời gian sống tối đa của xung lực Momentum Ignition trước khi kích hoạt Stagnation Exit (Mặc định: 4 nến)
    #[serde(default = "default_momentum_stagnation_bars", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub stagnation_exit_bars: usize,

    /// 🎯 Ngưỡng lãi R tối thiểu để giữ lệnh Momentum sau `stagnation_exit_bars` nến đứng im (Mặc định: 0.25R, phi thứ nguyên)
    #[serde(default = "default_momentum_stagnation_min_r")]
    pub stagnation_min_r: f64,

    /// 🌪️ [TODO-AUDIT-NEW-43] Ngưỡng nén biến động trước đó tối thiểu để cho phép bứt phá (0.10 -> 0.90, Step 0.05 -> 16 bước)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_momentum_squeeze_threshold")]
    pub squeeze_threshold: f64,

    /// 🛑 [TODO-AUDIT-NEW-170] Cự ly vọt ra ngoài dải Bollinger vi mô tối đa cho phép để tránh đu đỉnh Climax (0.50 -> 3.50 ATR, Step 0.15 -> 20 bước)
    #[dna(min = 0.50, max = 3.50, step = 0.15)]
    #[serde(default = "default_momentum_max_breakout_extension_atr", alias = "climax_expansion_cap")]
    pub max_breakout_extension_atr: f64,

    /// 🚀 [TODO-AUDIT-NEW-172] Chiều dài nến kích hỏa tối thiểu so với ATR để loại nến que tăm (0.20 -> 1.50 ATR, Step 0.10 -> 13 bước)
    #[dna(min = 0.20, max = 1.50, step = 0.10)]
    #[serde(default = "default_momentum_min_ignition_range_atr")]
    pub min_ignition_range_atr: f64,
}

impl Default for TacticalMomentumParams {
    fn default() -> Self {
        Self {
            vol_z_threshold: 2.0,
            min_activation_score: default_min_activation_score(),
            struct_sl_buffer_atr: default_momentum_sl_buffer_atr(),
            min_clv: default_momentum_min_clv(),
            max_adverse_force: default_momentum_max_adverse_force(),
            w_breakout: default_momentum_w_breakout(),
            stagnation_exit_bars: default_momentum_stagnation_bars(),
            stagnation_min_r: default_momentum_stagnation_min_r(),
            squeeze_threshold: default_momentum_squeeze_threshold(),
            max_breakout_extension_atr: default_momentum_max_breakout_extension_atr(),
            min_ignition_range_atr: default_momentum_min_ignition_range_atr(),
        }
    }
}

/// 🌊 3. CHIẾN ĐỘI RANGE OSCILLATOR (Hộp Cấu Trúc Cố Định VAH/VAL/POC - Đi Ngang Không Nén)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalRangeParams {
    /// 1. Trần độ nén Squeeze tách biệt hoàn toàn với AbsorptionScout (0.30 -> 0.90, Step 0.05 -> 12 bước)
    #[dna(min = 0.30, max = 0.90, step = 0.05)]
    #[serde(default = "default_range_max_squeeze_intensity")]
    pub max_squeeze_intensity: f64,

    /// 3. Đệm ATR bảo vệ ngoài vách hộp & râu cực trị (0.10 -> 2.50 ATR, Step 0.20 -> 12 bước)
    #[dna(min = 0.10, max = 2.50, step = 0.20)]
    #[serde(default = "default_range_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// 4. Ngưỡng lực định hướng ngược chiều tối đa cấm bắt dao rơi / cản tàu (0.00 -> 0.50, Step 0.025 -> 20 bước)
    #[dna(min = 0.00, max = 0.50, step = 0.025)]
    #[serde(default = "default_range_max_adverse_force", alias = "max_adverse_slope")]
    pub max_adverse_force: f64,

    /// 5. Chu kỳ nến xác lập Hộp Cấu Trúc VAH/VAL/POC (20 -> 240 nến, Step 10 -> 22 bước)
    #[dna(min = 20.0, max = 240.0, step = 10.0)]
    #[serde(
        default = "default_range_box_lookback",
        deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64"
    )]
    pub box_lookback: usize,

    /// 6. Chiều cao hộp tối thiểu theo bội số ATR (1.50 -> 5.00 ATR, Step 0.25 -> 14 bước)
    #[dna(min = 1.50, max = 5.00, step = 0.25)]
    #[serde(default = "default_range_min_box_atr")]
    pub min_box_atr: f64,

    /// 7. Tỷ lệ bán kính vùng cấm Dead-Zone quanh trục POC (0.25 -> 0.75, Step 0.025 -> 20 bước)
    #[dna(min = 0.25, max = 0.75, step = 0.025)]
    #[serde(default = "default_range_dead_zone_ratio")]
    pub dead_zone_ratio: f64,

    /// 8. Lực nến từ chối giá CLV tối thiểu tại biên hộp (0.10 -> 0.90, Step 0.05 -> 16 bước)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_range_min_clv")]
    pub min_clv: f64,

    /// 9. Ngưỡng Z-Score Volume bùng nổ kích hoạt Anti-Breakout Veto (1.50 -> 3.50 sigma, Step 0.10 -> 20 bước)
    #[dna(min = 1.50, max = 3.50, step = 0.10)]
    #[serde(default = "default_range_breakout_vol_z")]
    pub breakout_vol_z: f64,

    /// 🛡️ Chốt chặn bất biến 1: Ngưỡng kích hoạt mềm kỹ thuật (Mặc định: 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// 🛡️ Chốt chặn bất biến 2: Tỷ lệ R:R hình học tối thiểu khi nhắm biên đối diện hộp (Mặc định: 1.50)
    #[serde(default = "default_range_min_rr_ratio")]
    pub min_rr_ratio: f64,
}

impl Default for TacticalRangeParams {
    fn default() -> Self {
        Self {
            max_squeeze_intensity: default_range_max_squeeze_intensity(),
            struct_sl_buffer_atr: default_range_sl_buffer_atr(),
            max_adverse_force: default_range_max_adverse_force(),
            box_lookback: default_range_box_lookback(),
            min_box_atr: default_range_min_box_atr(),
            dead_zone_ratio: default_range_dead_zone_ratio(),
            min_clv: default_range_min_clv(),
            breakout_vol_z: default_range_breakout_vol_z(),
            min_activation_score: default_min_activation_score(),
            min_rr_ratio: default_range_min_rr_ratio(),
        }
    }
}

/// 🔄 4. CHIẾN ĐỘI CLIMAX REVERSAL (Bắt Đỉnh/Đáy Kiệt Sức Cực Hạn — Tiểu chặng 5C-1: 5C1-Clean • 8 DNA trực giao)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalReversalParams {
    /// 1. Độ lệch chuẩn giá cực hạn Z-Score tách hẳn vùng thường RangeOscillator (1.80 -> 4.50 sigma, Step 0.15 -> 18 bước)
    #[dna(min = 1.80, max = 4.50, step = 0.15)]
    pub z_score_threshold: f64,

    /// 2. Khoảng cách tối thiểu về trục KAMA theo bội số `kama_equiv_atr` (0.50 -> 5.00 ATR, Step 0.25 -> 18 bước)
    #[dna(min = 0.50, max = 5.00, step = 0.25)]
    pub min_reversal_displacement: f64,

    /// 3. Biên độ cao trào tối thiểu cụm 2 nến `(i-1, i)` theo `base_equiv_atr` (1.00 -> 3.40 ATR, Step 0.15 -> 16 bước)
    /// Universal 100% cho cả Crypto/Stocks lẫn Forex (0-vol), bất biến `atr.timeframe` & `base_tf`, chặn `Slow Bleed`.
    #[dna(min = 1.00, max = 3.40, step = 0.15)]
    #[serde(default = "default_reversal_min_climax_range_atr")]
    pub min_climax_range_atr: f64,

    /// 4. Ngưỡng tỷ số khối lượng bùng nổ cao trào cụm 2 nến khung cơ sở (1.25 -> 4.25 x SMA, Step 0.25 -> 12 bước)
    /// 100% thuần Volume: bắt buộc khi sàn có thanh khoản (`vol_sma > 0`), miễn trừ sạch trên Forex (`vol_sma <= 0/NaN`).
    #[dna(min = 1.25, max = 4.25, step = 0.25)]
    #[serde(default = "default_reversal_climax_vol_threshold")]
    pub climax_vol_threshold: f64,

    /// 5. Đệm ATR bảo vệ ngoài cực trị cụm 2 nến (0.10 -> 2.50 ATR, Step 0.20 -> 12 bước)
    #[dna(min = 0.10, max = 2.50, step = 0.20)]
    pub wick_sl_buffer_atr: f64,

    /// 6. Ngưỡng lực nến rút chân/đè đầu CLV tối thiểu (0.10 -> 0.90, Step 0.05 -> 16 bước)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_reversal_min_clv")]
    pub min_reversal_clv: f64,

    /// 7. Ngưỡng lực định hướng ngược chiều tối đa cấm bắt dao rơi / cản tàu (0.00 -> 0.50, Step 0.025 -> 20 bước)
    #[dna(min = 0.00, max = 0.50, step = 0.025)]
    #[serde(default = "default_reversal_max_adverse_force", alias = "max_adverse_kama_slope")]
    pub max_adverse_force: f64,

    /// 8. Tỷ lệ R:R hình học tối thiểu thích nghi theo tài sản khi nhắm về KAMA (0.50 -> 2.50, Step 0.10 -> 20 bước)
    #[dna(min = 0.50, max = 2.50, step = 0.10)]
    #[serde(default = "default_reversal_min_rr_ratio")]
    pub min_rr_ratio: f64,

    /// 🛡️ Chốt chặn bất biến kỹ thuật: Ngưỡng kích hoạt mềm tối thiểu (Mặc định: 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,
}

impl Default for TacticalReversalParams {
    fn default() -> Self {
        Self {
            z_score_threshold: 2.00,
            min_reversal_displacement: 1.50,
            min_climax_range_atr: default_reversal_min_climax_range_atr(),
            climax_vol_threshold: default_reversal_climax_vol_threshold(),
            wick_sl_buffer_atr: 0.50,
            min_reversal_clv: default_reversal_min_clv(),
            max_adverse_force: default_reversal_max_adverse_force(),
            min_rr_ratio: default_reversal_min_rr_ratio(),
            min_activation_score: default_min_activation_score(),
        }
    }
}

/// 💥 5. CHIẾN ĐỘI ANOMALY FADE (Săn các râu nến quét thanh khoản dị thường)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalAnomalyParams {
    /// Độ dài râu nến quét thanh khoản (0.5 -> 6.0 ATR, Step 0.2 -> 28 nấc)
    #[dna(min = 0.5, max = 6.0, step = 0.2)]
    pub wick_atr_threshold: f64,

    /// Z-Score độ lệch giá dị thường (0.5 -> 5.0 sigma, Step 0.2 -> 23 nấc)
    #[dna(min = 0.5, max = 5.0, step = 0.2)]
    pub z_score_threshold: f64,

    /// Đệm ATR qua râu nến (0.2 -> 6.0 ATR, Step 0.2 -> 30 nấc)
    #[dna(min = 0.20, max = 6.00, step = 0.20)]
    pub wick_sl_buffer_atr: f64,

    /// Ngưỡng kích hoạt mềm Anomaly Fade (Universal 1% -> 99%, Step 3% -> 33 nấc)
    #[dna(min = 0.01, max = 0.99, step = 0.03)]
    pub min_activation_score: f64,
}

impl Default for TacticalAnomalyParams {
    fn default() -> Self {
        Self {
            wick_atr_threshold: 2.0,
            z_score_threshold: 2.5,
            wick_sl_buffer_atr: 1.0,
            min_activation_score: 0.05,
        }
    }
}

/// 🧲 6. CHIẾN ĐỘI ABSORPTION SCOUT (Quét hấp thụ thanh khoản & rút râu trong vùng nén Squeeze)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalAbsorptionParams {
    /// Độ nén tối thiểu dải Bollinger/Keltner bắt buộc để kích hoạt (10% -> 90%, Step 5% -> 16 nấc)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    pub squeeze_threshold: f64,

    /// Ngưỡng bão hòa Volume Z-Score hấp thụ dòng tiền (0.50 -> 3.50 sigma, Step 0.15 -> 20 nấc)
    #[dna(min = 0.50, max = 3.50, step = 0.15)]
    pub vol_z_threshold: f64,

    /// Ngưỡng kích hoạt mềm Absorption Scout (Sàn kỹ thuật 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// Đệm ATR dưới vùng nén hấp thụ thanh khoản (0.10 -> 2.50 ATR, Step 0.15 -> 16 nấc)
    #[dna(min = 0.10, max = 2.50, step = 0.15)]
    #[serde(default = "default_absorption_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// 🛡️ Ngưỡng lực định hướng ngược chiều tối đa cấm bắt dao rơi (0.00 -> 0.50, Step 0.025 -> 20 nấc)
    /// Chặn bắt dao rơi ngược xu hướng lớn khi lực định hướng vượt ngưỡng an toàn
    #[dna(min = 0.00, max = 0.50, step = 0.025)]
    #[serde(default = "default_absorption_max_adverse_force", alias = "max_adverse_slope")]
    pub max_adverse_force: f64,

    /// 🎯 Ngưỡng lực nến rút chân/đè đầu CLV tối thiểu (0.10 -> 0.90, Step 0.05 -> 16 nấc)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_absorption_min_clv")]
    pub min_clv: f64,

    /// 📏 Độ sâu tối đa vùng râu quét biên %B trên dải nén (0.05 -> 0.45, Step 0.025 -> 16 nấc)
    #[dna(min = 0.05, max = 0.45, step = 0.025)]
    #[serde(default = "default_absorption_max_boundary_pct_b")]
    pub max_boundary_pct_b: f64,

    /// ⚖️ Trọng số kết hợp giữa trụ độ nén và trụ hấp thụ dòng tiền (0.10 -> 0.90, Step 0.05 -> 16 nấc)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_absorption_squeeze_weight")]
    pub squeeze_weight: f64,
}

impl Default for TacticalAbsorptionParams {
    fn default() -> Self {
        Self {
            squeeze_threshold: 0.50,
            vol_z_threshold: 2.0,
            min_activation_score: default_min_activation_score(),
            struct_sl_buffer_atr: default_absorption_sl_buffer_atr(),
            max_adverse_force: default_absorption_max_adverse_force(),
            min_clv: default_absorption_min_clv(),
            max_boundary_pct_b: default_absorption_max_boundary_pct_b(),
            squeeze_weight: default_absorption_squeeze_weight(),
        }
    }
}


fn default_min_activation_score() -> f64 {
    0.05
}

fn default_pullback_sl_buffer_atr() -> f64 {
    0.5
}

fn default_momentum_sl_buffer_atr() -> f64 {
    0.50
}

fn default_momentum_min_clv() -> f64 {
    0.20
}

fn default_momentum_max_adverse_force() -> f64 {
    0.15
}

fn default_momentum_w_breakout() -> f64 {
    0.50
}

fn default_momentum_stagnation_bars() -> usize {
    4
}

fn default_momentum_stagnation_min_r() -> f64 {
    0.25
}

fn default_momentum_squeeze_threshold() -> f64 {
    0.40
}

fn default_momentum_max_breakout_extension_atr() -> f64 {
    1.50
}

fn default_momentum_min_ignition_range_atr() -> f64 {
    0.60
}

#[allow(dead_code)]
fn default_momentum_climax_cap() -> f64 {
    default_momentum_max_breakout_extension_atr()
}

fn default_range_max_squeeze_intensity() -> f64 {
    0.65
}

fn default_range_sl_buffer_atr() -> f64 {
    0.30
}

fn default_absorption_sl_buffer_atr() -> f64 {
    0.50
}

fn default_absorption_max_adverse_force() -> f64 {
    0.15
}

fn default_absorption_min_clv() -> f64 {
    0.20
}

fn default_absorption_max_boundary_pct_b() -> f64 {
    0.40
}

fn default_absorption_squeeze_weight() -> f64 {
    0.50
}

fn default_range_max_adverse_force() -> f64 {
    0.15
}

fn default_range_box_lookback() -> usize {
    40
}

fn default_range_min_box_atr() -> f64 {
    2.0
}

fn default_range_dead_zone_ratio() -> f64 {
    0.50
}

fn default_range_min_clv() -> f64 {
    0.35
}

fn default_range_breakout_vol_z() -> f64 {
    2.0
}

fn default_range_min_rr_ratio() -> f64 {
    1.50
}

fn default_pullback_min_directional_force() -> f64 {
    0.05
}

fn default_pullback_max_dist_atr() -> f64 {
    2.0
}

fn default_pullback_invalidation_buffer_atr() -> f64 {
    0.50
}

fn default_pullback_max_boundary_z() -> f64 {
    1.60
}

fn default_pullback_min_clv() -> f64 {
    0.20
}

fn default_reversal_min_climax_range_atr() -> f64 {
    1.60
}

fn default_reversal_climax_vol_threshold() -> f64 {
    1.50
}

fn default_reversal_min_clv() -> f64 {
    0.20
}

fn default_reversal_min_rr_ratio() -> f64 {
    1.20
}

fn default_reversal_max_adverse_force() -> f64 {
    0.25
}

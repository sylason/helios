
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

/// 🏹 1. CHIẾN ĐỘI TREND PULLBACK (Săn nhịp hồi trong xu hướng mạnh)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalPullbackParams {
    /// Kẹp trần rủi ro ROE ban đầu (4.0% -> 15.0% ROE, Step 1.0% -> 12 nấc)
    #[dna(min = 0.04, max = 0.15, step = 0.01)]
    pub max_initial_sl_pct: f64,

    /// Trần RSI an toàn tránh hưng phấn đỉnh sóng (50.0 -> 80.0, Step 2.0 -> 16 nấc)
    #[dna(min = 50.0, max = 80.0, step = 2.0)]
    #[serde(default = "default_pullback_rsi_max_cap")]
    pub rsi_max_cap: f64,

    /// Stochastic Vùng Hồi Quy (10.0 -> 50.0, Step 2.0 -> 21 nấc)
    #[dna(min = 10.0, max = 50.0, step = 2.0)]
    pub stoch_pullback_thresh: f64,

    /// Lực định hướng ròng tối thiểu |(DI+ - DI-)/100| (0.02 -> 0.30, Step 0.02 -> 15 nấc)
    #[dna(min = 0.02, max = 0.30, step = 0.02)]
    #[serde(default = "default_pullback_min_directional_force", alias = "kama_slope_threshold")]
    pub min_directional_force: f64,

    /// Khoảng cách tối đa cho phép từ giá đến KAMA qua ATR (0.50 -> 3.50 ATR, Step 0.20 -> 16 nấc)
    #[dna(min = 0.50, max = 3.50, step = 0.20)]
    #[serde(default = "default_pullback_max_dist_atr")]
    pub max_pullback_dist_atr: f64,

    /// Ngưỡng cắt đứt hỗ trợ gãy trend KAMA (0.10 -> 1.50 ATR, Step 0.10 -> 15 nấc)
    #[dna(min = 0.10, max = 1.50, step = 0.10)]
    #[serde(default = "default_pullback_invalidation_buffer_atr")]
    pub invalidation_buffer_atr: f64,

    /// Ngưỡng kích hoạt mềm Trend Pullback (Sàn kỹ thuật 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// Đệm ATR bảo vệ qua đáy nhịp hồi vi mô (0.10 -> 2.00 ATR, Step 0.10 -> 20 nấc)
    #[dna(min = 0.10, max = 2.00, step = 0.10)]
    #[serde(default = "default_pullback_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// 🛡️ CHỐT CHẶN BIÊN ĐỘ Z-SCORE (0.50 -> 3.00, Step 0.10 -> 26 nấc)
    /// Long cấm khi Z > +max_z (đu đỉnh Climax), Short cấm khi Z < -max_z (đu đáy hoảng loạn).
    /// Mặc định 1.60 sigma tiệm cận trần xu hướng tuyến tính sqrt(3) ≈ 1.732 sigma.
    #[dna(min = 0.50, max = 3.00, step = 0.10)]
    #[serde(default = "default_pullback_max_boundary_z")]
    pub max_boundary_z: f64,

    /// 🧱 CHỐT CHẶN VÙNG CO THẮT CHOP ZONE (0.50 -> 0.90, Step 0.05 -> 9 nấc)
    /// Cấm mở vị thế khi BB/KC Squeeze vượt ngưỡng (nhường sân cho range_osc).
    #[dna(min = 0.50, max = 0.90, step = 0.05)]
    #[serde(default = "default_pullback_max_squeeze_intensity")]
    pub max_squeeze_intensity: f64,

    /// 11. Ngưỡng Phân Vị Lực Nến Tối Thiểu CLV (Close Location Value từ 0.05 -> 0.50, Step 0.05 -> 10 nấc)
    #[dna(min = 0.05, max = 0.50, step = 0.05)]
    #[serde(default = "default_pullback_min_clv")]
    pub min_clv: f64,

    /// 12. Tỷ lệ hồi quy cực đại cho phép so với biên độ sóng đẩy (0.20 -> 0.95, Step 0.05 -> 16 nấc, TODO-AUDIT-NEW-180)
    #[dna(min = 0.20, max = 0.95, step = 0.05)]
    #[serde(default = "default_pullback_max_retracement_ratio")]
    pub max_retracement_ratio: f64,

    /// 13. Vận tốc sóng tối thiểu CMO [-1.0, 1.0] đo bất đối xứng v_impulse vs v_retrace (-0.60 -> 0.40, Step 0.05 -> 21 nấc, TODO-AUDIT-NEW-180)
    #[dna(min = -0.60, max = 0.40, step = 0.05)]
    #[serde(default = "default_pullback_min_wave_cmo")]
    pub min_wave_cmo: f64,

    /// 14. Dòng tiền Chaikin Money Flow tối thiểu [-1.0, 1.0] đo cạn cung/toxic flow (-0.60 -> 0.40, Step 0.05 -> 21 nấc, TODO-AUDIT-NEW-179)
    #[dna(min = -0.60, max = 0.40, step = 0.05)]
    #[serde(default = "default_pullback_min_cmf_trend")]
    pub min_cmf_trend: f64,
}

impl Default for TacticalPullbackParams {
    fn default() -> Self {
        Self {
            max_initial_sl_pct: 0.15,
            rsi_max_cap: default_pullback_rsi_max_cap(),
            stoch_pullback_thresh: 30.0,
            min_directional_force: default_pullback_min_directional_force(),
            max_pullback_dist_atr: default_pullback_max_dist_atr(),
            invalidation_buffer_atr: default_pullback_invalidation_buffer_atr(),
            min_activation_score: default_min_activation_score(),
            struct_sl_buffer_atr: default_pullback_sl_buffer_atr(),
            max_boundary_z: default_pullback_max_boundary_z(),
            max_squeeze_intensity: default_pullback_max_squeeze_intensity(),
            min_clv: default_pullback_min_clv(),
            max_retracement_ratio: default_pullback_max_retracement_ratio(),
            min_wave_cmo: default_pullback_min_wave_cmo(),
            min_cmf_trend: default_pullback_min_cmf_trend(),
        }
    }
}

/// ⚡ 2. CHIẾN ĐỘI MOMENTUM IGNITION (Săn các cú bùng nổ xung lực Volume & Momentum)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalMomentumParams {
    /// Kẹp trần rủi ro ROE ban đầu (4.0% -> 15.0% ROE, Step 1.0% -> 12 nấc)
    #[dna(min = 0.04, max = 0.15, step = 0.01)]
    pub max_initial_sl_pct: f64,

    /// RSI Xung Lực Bùng Nổ (52.0 -> 88.0, Step 1.0 -> 37 nấc)
    #[dna(min = 52.0, max = 88.0, step = 1.0)]
    pub rsi_threshold: f64,

    /// Ngưỡng Z-Score bùng nổ xung lực khối lượng (1.00 -> 3.50, Step 0.10 -> 26 nấc)
    #[dna(min = 1.00, max = 3.50, step = 0.10)]
    pub vol_z_threshold: f64,

    /// Ngưỡng kích hoạt mềm Momentum Ignition (Sàn kỹ thuật 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// Đệm ATR dưới đáy nến bùng nổ xung lực (0.20 -> 2.00 ATR, Step 0.10 -> 19 nấc)
    #[dna(min = 0.20, max = 2.00, step = 0.10)]
    #[serde(default = "default_momentum_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// 🎯 Ngưỡng lực nến rút chân/đè đầu CLV tối thiểu (0.10 -> 0.60, Step 0.05 -> 11 nấc)
    #[dna(min = 0.10, max = 0.60, step = 0.05)]
    #[serde(default = "default_momentum_min_clv")]
    pub min_clv: f64,

    /// 🛡️ Ngưỡng lực định hướng ngược chiều tối đa cấm bùng nổ ngược sóng (0.00 -> 0.30, Step 0.02 -> 16 nấc)
    #[dna(min = 0.00, max = 0.30, step = 0.02)]
    #[serde(default = "default_momentum_max_adverse_force", alias = "max_adverse_slope")]
    pub max_adverse_force: f64,

    /// 🚀 Trọng số xung lực giá bứt phá vượt biên (0.20 -> 0.60, Step 0.05 -> 9 nấc)
    #[dna(min = 0.20, max = 0.60, step = 0.05)]
    #[serde(default = "default_momentum_w_breakout")]
    pub w_breakout: f64,

    /// 📊 Trọng số xung lực khối lượng bùng nổ (0.20 -> 0.60, Step 0.05 -> 9 nấc)
    #[dna(min = 0.20, max = 0.60, step = 0.05)]
    #[serde(default = "default_momentum_w_volume")]
    pub w_volume: f64,

    /// ⏳ [TODO-AUDIT-NEW-47] Thời gian sống tối đa của xung lực Momentum Ignition trước khi kích hoạt Stagnation Exit (Mặc định: 4 nến)
    #[serde(default = "default_momentum_stagnation_bars", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub stagnation_exit_bars: usize,

    /// 🎯 [TODO-AUDIT-NEW-47] Ngưỡng ROE tối đa để kích hoạt Stagnation Exit khi bứt phá xịt (Mặc định: +2.0% ROE)
    #[serde(default = "default_momentum_stagnation_max_roe")]
    pub stagnation_max_roe: f64,

    /// 🌪️ [TODO-AUDIT-NEW-43] Ngưỡng nén biến động trước đó tối thiểu để cho phép bùng nổ (0.10 -> 0.90, Step 0.05 -> 17 nấc)
    #[dna(min = 0.10, max = 0.90, step = 0.05)]
    #[serde(default = "default_momentum_squeeze_threshold")]
    pub squeeze_threshold: f64,

    /// 🛑 [TODO-AUDIT-NEW-170 / TODO-AUDIT-NEW-40] Ngưỡng cự ly vọt xà ngoài dải biên Bollinger Bands tối đa cho phép chống bão thanh lý & Climax (1.00 -> 3.50 ATR, Step 0.10 -> 26 nấc)
    #[dna(min = 1.00, max = 3.50, step = 0.10)]
    #[serde(default = "default_momentum_max_breakout_extension_atr", alias = "climax_expansion_cap")]
    pub max_breakout_extension_atr: f64,

    /// 🧭 [TODO-AUDIT-NEW-171] Tỷ lệ R:R tối thiểu tới cản vĩ mô MTF (0.50 -> 2.00, Step 0.10 -> 16 nấc)
    #[dna(min = 0.50, max = 2.00, step = 0.10)]
    #[serde(default = "default_momentum_min_mtf_headroom_rr")]
    pub min_mtf_headroom_rr: f64,

    /// 🚀 [TODO-AUDIT-NEW-172] Chiều dài nến kích hỏa tối thiểu so với ATR (0.30 -> 1.20 ATR, Step 0.05 -> 19 nấc)
    #[dna(min = 0.30, max = 1.20, step = 0.05)]
    #[serde(default = "default_momentum_min_ignition_range_atr")]
    pub min_ignition_range_atr: f64,
}

impl Default for TacticalMomentumParams {
    fn default() -> Self {
        Self {
            max_initial_sl_pct: 0.15,
            rsi_threshold: 65.0,
            vol_z_threshold: 2.0,
            min_activation_score: default_min_activation_score(),
            struct_sl_buffer_atr: default_momentum_sl_buffer_atr(),
            min_clv: default_momentum_min_clv(),
            max_adverse_force: default_momentum_max_adverse_force(),
            w_breakout: default_momentum_w_breakout(),
            w_volume: default_momentum_w_volume(),
            stagnation_exit_bars: default_momentum_stagnation_bars(),
            stagnation_max_roe: default_momentum_stagnation_max_roe(),
            squeeze_threshold: default_momentum_squeeze_threshold(),
            max_breakout_extension_atr: default_momentum_max_breakout_extension_atr(),
            min_mtf_headroom_rr: default_momentum_min_mtf_headroom_rr(),
            min_ignition_range_atr: default_momentum_min_ignition_range_atr(),
        }
    }
}

/// 🌊 3. CHIẾN ĐỘI RANGE OSCILLATOR (Hộp Cấu Trúc Cố Định VAH/VAL/POC - Đi Ngang)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalRangeParams {
    /// 1. Kẹp trần rủi ro ROE ban đầu (4.0% -> 15.0% ROE, Step 1.0% -> 12 nấc)
    #[dna(min = 0.04, max = 0.15, step = 0.01)]
    pub max_initial_sl_pct: f64,

    /// 2. Đệm ATR bảo vệ ngoài râu nến biên hộp (0.10 -> 2.50 ATR, Step 0.05 -> 49 nấc)
    #[dna(min = 0.10, max = 2.50, step = 0.05)]
    #[serde(default = "default_range_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// 3. Ngưỡng lực định hướng ngược chiều tối đa cấm bắt dao rơi / cản tàu (0.02 -> 0.50, Step 0.02 -> 25 nấc)
    #[dna(min = 0.02, max = 0.50, step = 0.02)]
    #[serde(default = "default_range_max_adverse_force", alias = "max_adverse_slope")]
    pub max_adverse_force: f64,

    /// 4. Chu kỳ nến xác lập Hộp Cấu Trúc VAH/VAL/POC (20 -> 240 nến, Step 10 -> 23 nấc)
    #[dna(min = 20.0, max = 240.0, step = 10.0)]
    #[serde(
        default = "default_range_box_lookback",
        deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64"
    )]
    pub box_lookback: usize,

    /// 5. Chiều cao hộp tối thiểu theo bội số ATR (1.50 -> 5.00 ATR, Step 0.25 -> 15 nấc)
    #[dna(min = 1.50, max = 5.00, step = 0.25)]
    #[serde(default = "default_range_min_box_atr")]
    pub min_box_atr: f64,

    /// 6. Tỷ lệ bán kính vùng cấm Dead-Zone quanh trục POC (0.25 -> 0.70, Step 0.05 -> 10 nấc)
    #[dna(min = 0.25, max = 0.70, step = 0.05)]
    #[serde(default = "default_range_dead_zone_ratio")]
    pub dead_zone_ratio: f64,

    /// 7. Lực nến từ chối giá CLV tối thiểu tại biên hộp (0.10 -> 0.60, Step 0.05 -> 11 nấc)
    #[dna(min = 0.10, max = 0.60, step = 0.05)]
    #[serde(default = "default_range_min_clv")]
    pub min_clv: f64,

    /// 8. Ngưỡng Z-Score Volume bùng nổ kích hoạt Anti-Breakout Veto (1.50 -> 3.50 sigma, Step 0.10 -> 21 nấc)
    #[dna(min = 1.50, max = 3.50, step = 0.10)]
    #[serde(default = "default_range_breakout_vol_z")]
    pub breakout_vol_z: f64,

    /// 🛡️ Chốt chặn bất biến 1: Ngưỡng kích hoạt mềm kỹ thuật (Mặc định: 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// 🛡️ Chốt chặn bất biến 2: Số chu kỳ chạm biên tối đa trước khi khóa hộp lão hóa (Mặc định: 4 lần)
    #[serde(
        default = "default_range_max_boundary_touches",
        deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64"
    )]
    pub max_boundary_touches: usize,

    /// 🛡️ Chốt chặn bất biến 3: Tỷ lệ R:R tối thiểu khi nhắm biên đối diện (Mặc định: 1.50)
    #[serde(default = "default_range_min_rr_ratio")]
    pub min_rr_ratio: f64,
}

impl Default for TacticalRangeParams {
    fn default() -> Self {
        Self {
            max_initial_sl_pct: 0.15,
            struct_sl_buffer_atr: default_range_sl_buffer_atr(),
            max_adverse_force: default_range_max_adverse_force(),
            box_lookback: default_range_box_lookback(),
            min_box_atr: default_range_min_box_atr(),
            dead_zone_ratio: default_range_dead_zone_ratio(),
            min_clv: default_range_min_clv(),
            breakout_vol_z: default_range_breakout_vol_z(),
            min_activation_score: default_min_activation_score(),
            max_boundary_touches: default_range_max_boundary_touches(),
            min_rr_ratio: default_range_min_rr_ratio(),
        }
    }
}

/// 🔄 4. CHIẾN ĐỘI CLIMAX REVERSAL (Bắt đỉnh/đáy kiệt sức Parabol)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalReversalParams {
    /// Kẹp trần rủi ro ROE ban đầu (4.0% -> 15.0% ROE, Step 1.0% -> 12 nấc)
    #[dna(min = 0.04, max = 0.15, step = 0.01)]
    pub max_initial_sl_pct: f64,

    /// Độ lệch chuẩn giá cực đại Z-Score (0.5 -> 5.0 sigma, Step 0.2 -> 23 nấc)
    #[dna(min = 0.5, max = 5.0, step = 0.2)]
    pub z_score_threshold: f64,

    /// Biên độ nến đảo chiều kiệt sức (0.5 -> 6.0 ATR, Step 0.25 -> 23 nấc)
    #[dna(min = 0.5, max = 6.0, step = 0.25)]
    pub min_reversal_displacement: f64,

    /// Ngưỡng tỷ số khối lượng bùng nổ cao trào Climax Reversal (1.00 -> 3.50 x SMA, Step 0.10 -> 26 nấc)
    #[dna(min = 1.00, max = 3.50, step = 0.10)]
    #[serde(default = "default_reversal_climax_vol_threshold")]
    pub climax_vol_threshold: f64,

    /// Đệm ATR bảo vệ qua râu nến (0.2 -> 6.0 ATR, Step 0.2 -> 30 nấc)
    #[dna(min = 0.20, max = 6.00, step = 0.20)]
    pub wick_sl_buffer_atr: f64,

    /// Ngưỡng kích hoạt mềm Climax Reversal (Sàn kỹ thuật 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// 🎯 Ngưỡng lực nến rút chân/đè đầu CLV tối thiểu (0.05 -> 0.60, Step 0.05 -> 12 nấc)
    #[dna(min = 0.05, max = 0.60, step = 0.05)]
    #[serde(default = "default_reversal_min_clv")]
    pub min_reversal_clv: f64,

    /// 🛡️ Ngưỡng tỷ lệ râu nến từ chối cực trị tối thiểu (Excess Wick: 0.10 -> 0.50, Step 0.05 -> 9 nấc)
    #[dna(min = 0.10, max = 0.50, step = 0.05)]
    #[serde(default = "default_reversal_min_excess_wick_ratio")]
    pub min_excess_wick_ratio: f64,

    /// 💧 Ngưỡng kiệt sức dòng tiền MFI (15.0 -> 45.0, Step 5.0 -> 7 nấc)
    /// Long yêu cầu MFI <= thresh, Short yêu cầu MFI >= 100 - thresh
    #[dna(min = 15.0, max = 45.0, step = 5.0)]
    #[serde(default = "default_reversal_mfi_thresh")]
    pub mfi_reversal_thresh: f64,

    /// ⚖️ Trọng số thành phần Z-Score trong chấm điểm Reversal (0.10 -> 0.80, Step 0.05 -> 15 nấc)
    #[dna(min = 0.10, max = 0.80, step = 0.05)]
    #[serde(default = "default_reversal_w_z_score")]
    pub w_z_score: f64,

    /// ⚖️ Trọng số thành phần Displacement trong chấm điểm Reversal (0.10 -> 0.80, Step 0.05 -> 15 nấc)
    #[dna(min = 0.10, max = 0.80, step = 0.05)]
    #[serde(default = "default_reversal_w_displacement")]
    pub w_displacement: f64,

    /// 🎯 Ngưỡng tỷ lệ R:R tối thiểu (TP Dist / SL Dist >= 1.20)
    #[serde(default = "default_reversal_min_rr_ratio")]
    pub min_rr_ratio: f64,

    /// 🌪️ REV-MACRO-GATE: Ngưỡng lực định hướng ngược chiều tối đa cấm bắt dao rơi (0.02 -> 0.60, Step 0.02 -> 30 nấc, mặc định 0.40)
    #[dna(min = 0.02, max = 0.60, step = 0.02)]
    #[serde(default = "default_reversal_max_adverse_force", alias = "max_adverse_kama_slope")]
    pub max_adverse_force: f64,

    /// 🌪️ REV-MACRO-GATE: Cường độ xu hướng ADX nghịch chiều tối đa cấm cản đầu tàu (15.0 -> 75.0, Step 5.0 -> 13 nấc, mặc định 35.0)
    #[dna(min = 15.0, max = 75.0, step = 5.0)]
    #[serde(default = "default_reversal_max_adverse_adx")]
    pub max_adverse_adx: f64,

    /// ⚡ Chỉ số bão hỗn loạn Whipsaw tối đa (mặc định 0.65)
    #[serde(default = "default_reversal_max_chaos_index")]
    pub max_chaos_index: f64,
}

impl Default for TacticalReversalParams {
    fn default() -> Self {
        Self {
            max_initial_sl_pct: 0.15,
            z_score_threshold: 2.0,
            min_reversal_displacement: 1.5,
            climax_vol_threshold: default_reversal_climax_vol_threshold(),
            wick_sl_buffer_atr: 1.0,
            min_activation_score: default_min_activation_score(),
            min_reversal_clv: default_reversal_min_clv(),
            min_excess_wick_ratio: default_reversal_min_excess_wick_ratio(),
            mfi_reversal_thresh: default_reversal_mfi_thresh(),
            w_z_score: default_reversal_w_z_score(),
            w_displacement: default_reversal_w_displacement(),
            min_rr_ratio: default_reversal_min_rr_ratio(),
            max_adverse_force: default_reversal_max_adverse_force(),
            max_adverse_adx: default_reversal_max_adverse_adx(),
            max_chaos_index: default_reversal_max_chaos_index(),
        }
    }
}

/// 💥 5. CHIẾN ĐỘI ANOMALY FADE (Săn các râu nến quét thanh khoản dị thường)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalAnomalyParams {
    /// Kẹp trần rủi ro ROE ban đầu (4.0% -> 15.0% ROE, Step 1.0% -> 12 nấc)
    #[dna(min = 0.04, max = 0.15, step = 0.01)]
    pub max_initial_sl_pct: f64,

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
            max_initial_sl_pct: 0.15,
            wick_atr_threshold: 2.0,
            z_score_threshold: 2.5,
            wick_sl_buffer_atr: 1.0,
            min_activation_score: 0.05,
        }
    }
}

/// 🧲 6. CHIẾN ĐỘI ABSORPTION SCOUT (Phát hiện dòng tiền cá mập gom/xả hàng trong vùng nén)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct TacticalAbsorptionParams {
    /// Kẹp trần rủi ro ROE ban đầu (4.0% -> 15.0% ROE, Step 1.0% -> 12 nấc)
    #[dna(min = 0.04, max = 0.15, step = 0.01)]
    pub max_initial_sl_pct: f64,

    /// Độ nén dải Bollinger/Keltner (Universal 1% -> 99%, Step 3% -> 33 nấc)
    #[dna(min = 0.01, max = 0.99, step = 0.03)]
    pub squeeze_threshold: f64,

    /// Z-Score Volume hấp thụ dòng tiền (0.2 -> 5.0 sigma, Step 0.2 -> 25 nấc)
    #[dna(min = 0.20, max = 5.00, step = 0.20)]
    pub vol_z_threshold: f64,

    /// Ngưỡng kích hoạt mềm Absorption Scout (Sàn kỹ thuật 0.05)
    #[serde(default = "default_min_activation_score")]
    pub min_activation_score: f64,

    /// Đệm ATR dưới vùng nén hấp thụ thanh khoản (0.10 -> 2.50 ATR, Step 0.10 -> 25 nấc)
    #[dna(min = 0.10, max = 2.50, step = 0.10)]
    #[serde(default = "default_absorption_sl_buffer_atr")]
    pub struct_sl_buffer_atr: f64,

    /// 🛡️ FLAW-REG.9: Ngưỡng lực định hướng ngược chiều tối đa cấm bắt dao rơi (0.02 -> 0.25, Step 0.01 -> 24 nấc)
    /// Ngăn chặn bắt dao rơi: Nếu lực định hướng ngược chiều vượt ngưỡng này -> Cấm Long/Short!
    #[dna(min = 0.02, max = 0.25, step = 0.01)]
    #[serde(default = "default_absorption_max_adverse_force", alias = "max_adverse_slope")]
    pub max_adverse_force: f64,

    /// 🌊 Dung sai quét râu nến ngoài biên dải nén (0.00 -> 0.25, Step 0.05 -> 6 nấc)
    #[dna(min = 0.00, max = 0.25, step = 0.05)]
    #[serde(default = "default_absorption_spring_tolerance")]
    pub spring_tolerance: f64,

    /// 🎯 Ngưỡng lực nến rút chân/đè đầu CLV tối thiểu (0.00 -> 0.60, Step 0.05 -> 13 nấc)
    #[dna(min = 0.00, max = 0.60, step = 0.05)]
    #[serde(default = "default_absorption_min_clv")]
    pub min_clv: f64,

    /// 📏 Vị trí đóng nến tối đa bên trong dải nén (%B từ 0.15 -> 0.48, Step 0.03 -> 12 nấc)
    #[dna(min = 0.15, max = 0.48, step = 0.03)]
    #[serde(default = "default_absorption_max_boundary_pct_b")]
    pub max_boundary_pct_b: f64,

    /// ⚖️ Trọng số kết hợp giữa độ nén và xung lực dòng tiền (0.20 -> 0.80, Step 0.10 -> 7 nấc)
    #[dna(min = 0.20, max = 0.80, step = 0.10)]
    #[serde(default = "default_absorption_squeeze_weight")]
    pub squeeze_weight: f64,

    /// 🌊 Ngưỡng dòng tiền kiệt sức MFI (10.0 -> 50.0, Step 5.0 -> 9 nấc)
    #[dna(min = 10.0, max = 50.0, step = 5.0)]
    #[serde(default = "default_absorption_mfi_thresh")]
    pub mfi_absorption_thresh: f64,
}

impl Default for TacticalAbsorptionParams {
    fn default() -> Self {
        Self {
            max_initial_sl_pct: 0.15,
            squeeze_threshold: 0.50,
            vol_z_threshold: 2.0,
            min_activation_score: default_min_activation_score(),
            struct_sl_buffer_atr: default_absorption_sl_buffer_atr(),
            max_adverse_force: default_absorption_max_adverse_force(),
            spring_tolerance: default_absorption_spring_tolerance(),
            min_clv: default_absorption_min_clv(),
            max_boundary_pct_b: default_absorption_max_boundary_pct_b(),
            squeeze_weight: default_absorption_squeeze_weight(),
            mfi_absorption_thresh: default_absorption_mfi_thresh(),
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
    0.40
}

fn default_momentum_w_volume() -> f64 {
    0.30
}

fn default_momentum_stagnation_bars() -> usize {
    4
}

fn default_momentum_stagnation_max_roe() -> f64 {
    0.02
}

fn default_momentum_squeeze_threshold() -> f64 {
    0.40
}

fn default_momentum_max_breakout_extension_atr() -> f64 {
    1.50
}

fn default_momentum_min_mtf_headroom_rr() -> f64 {
    1.00
}

fn default_momentum_min_ignition_range_atr() -> f64 {
    0.60
}

#[allow(dead_code)]
fn default_momentum_climax_cap() -> f64 {
    default_momentum_max_breakout_extension_atr()
}

fn default_range_sl_buffer_atr() -> f64 {
    0.3
}

fn default_absorption_sl_buffer_atr() -> f64 {
    0.50
}

fn default_absorption_max_adverse_force() -> f64 {
    0.15
}

fn default_absorption_spring_tolerance() -> f64 {
    0.10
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

fn default_absorption_mfi_thresh() -> f64 {
    35.0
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

fn default_range_max_boundary_touches() -> usize {
    4
}

fn default_range_min_rr_ratio() -> f64 {
    1.50
}

fn default_pullback_min_directional_force() -> f64 {
    0.05
}

fn default_pullback_rsi_max_cap() -> f64 {
    68.0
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

fn default_pullback_max_squeeze_intensity() -> f64 {
    0.75
}

fn default_pullback_min_clv() -> f64 {
    0.20
}

fn default_pullback_max_retracement_ratio() -> f64 {
    0.75
}

fn default_pullback_min_wave_cmo() -> f64 {
    -0.10
}

fn default_pullback_min_cmf_trend() -> f64 {
    -0.10
}

fn default_reversal_climax_vol_threshold() -> f64 {
    1.50
}

fn default_reversal_min_clv() -> f64 {
    0.20
}

fn default_reversal_min_excess_wick_ratio() -> f64 {
    0.20
}

fn default_reversal_mfi_thresh() -> f64 {
    30.0
}

fn default_reversal_w_z_score() -> f64 {
    0.40
}

fn default_reversal_w_displacement() -> f64 {
    0.40
}

fn default_reversal_min_rr_ratio() -> f64 {
    1.20
}

fn default_reversal_max_adverse_force() -> f64 {
    0.40
}

fn default_reversal_max_adverse_adx() -> f64 {
    35.0
}

fn default_reversal_max_chaos_index() -> f64 {
    0.65
}

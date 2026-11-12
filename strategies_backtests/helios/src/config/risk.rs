
use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 5: QUẢN TRỊ RỦI RO & TRAILING STOPLOSS (RISK MANAGEMENT CONFIG)
/// ============================================================================
/// Điều phối quy mô vị thế, đòn bẩy an toàn và cơ chế Trailing Stop 3 phân tầng ATR
/// kết hợp phân rã thời gian (Time Decay) và bảo vệ siêu sóng (Mega Trend Shield).
#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct RiskManagementConfig {
    #[dna(nest)]
    pub risk_base: RiskBaseParams,
    #[dna(nest)]
    pub stop_management: RiskStopParams,
}

/// 💰 QUẢN TRỊ VỐN CƠ SỞ & ĐÒN BẨY
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskBaseParams {
    /// 1. Tỷ Lệ Vốn Ký Quỹ Trên Mỗi Lệnh (User Setting: Mặc định 20% vốn = 0.20)
    #[serde(default = "default_percent_per_trade")]
    pub percent_per_trade: f64,

    /// 2. Khoảng Cách Đặt SL Tối Thiểu Tránh Quét Spread
    #[serde(default = "default_sl_min_dist_pct")]
    pub sl_min_dist_pct: f64,

    /// 3. Kích Thước Lot Cơ Sở Tối Thiểu
    #[serde(default = "default_base_lot_size")]
    pub base_lot_size: f64,

    /// 4. Đòn Bẩy Tài Khoản Margin/Futures Chuẩn (User Setting: Mặc định 20x)
    #[serde(default = "default_leverage")]
    pub leverage: f64,

    /// 5. Đòn Bẩy Chiến Lược Nuke Độc Lập (User Setting: Mặc định 50x)
    #[serde(default = "default_nuke_leverage")]
    pub nuke_leverage: f64,

    /// 6. Kích Thước Lệnh Danh Nghĩa Tối Thiểu USD ($21.0 chống sàn từ chối min notional)
    #[serde(default = "default_min_order_usd")]
    pub min_order_usd: f64,

    /// 7. Tỷ Lệ Ký Quỹ Tối Đa Trên Mỗi Vị Thế (Trần bảo vệ rủi ro: Mặc định 25% vốn)
    #[serde(default = "default_max_cap_fraction")]
    pub max_cap_fraction: f64,

    /// 8. Tỷ Lệ Phí Taker 1 Chiều Của Sàn/Asset (Mặc định: 0.0004 = 0.04% Binance Futures)
    #[serde(default = "default_taker_fee_rate")]
    pub taker_fee_rate: f64,

    /// 9. Biên Độ Trượt Giá An Toàn Của Asset (Mặc định: 0.0002 = 0.02% cho Top Coins)
    #[serde(default = "default_slippage_allowance_pct")]
    pub slippage_allowance_pct: f64,

    /// 10. Tỷ Lệ Ký Quỹ Duy Trì Của Sàn/Asset (MMR: Mặc định 0.01 = 1.0% cho Tier 1 Binance Futures)
    #[serde(default = "default_maintenance_margin_rate")]
    pub maintenance_margin_rate: f64,

    /// 11. Hệ Số Vùng Đệm An Toàn Thanh Lý Co Giãn (Mặc định 0.15 = 15% khoảng cách thanh lý)
    #[serde(default = "default_liquidation_buffer_ratio")]
    pub liquidation_buffer_ratio: f64,
}

fn default_percent_per_trade() -> f64 { 0.20 }
fn default_sl_min_dist_pct() -> f64 { 0.005 }
fn default_base_lot_size() -> f64 { 0.01 }
fn default_leverage() -> f64 { 20.0 }
fn default_nuke_leverage() -> f64 { 50.0 }
fn default_min_order_usd() -> f64 { 21.0 }
fn default_max_cap_fraction() -> f64 { 0.25 }
fn default_taker_fee_rate() -> f64 { 0.0004 }
fn default_slippage_allowance_pct() -> f64 { 0.0002 }
fn default_maintenance_margin_rate() -> f64 { 0.01 }
fn default_liquidation_buffer_ratio() -> f64 { 0.15 }

impl Default for RiskBaseParams {
    fn default() -> Self {
        Self {
            percent_per_trade: default_percent_per_trade(),
            sl_min_dist_pct: default_sl_min_dist_pct(),
            base_lot_size: default_base_lot_size(),
            leverage: default_leverage(),
            nuke_leverage: default_nuke_leverage(),
            min_order_usd: default_min_order_usd(),
            max_cap_fraction: default_max_cap_fraction(),
            taker_fee_rate: default_taker_fee_rate(),
            slippage_allowance_pct: default_slippage_allowance_pct(),
            maintenance_margin_rate: default_maintenance_margin_rate(),
            liquidation_buffer_ratio: default_liquidation_buffer_ratio(),
        }
    }
}

/// 🛡️ CƠ CHẾ CẮT LỖ & TRAILING STOP THÍCH ỨNG
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskStopParams {
    /// 0. Khoảng Đệm ATR Tối Thiểu Khi Dời TSL Chống Râu Nến Liếm (0.4 -> 2.5 ATR, Step 0.10 -> 22 nấc)
    #[dna(min = 0.4, max = 2.5, step = 0.10)]
    #[serde(default = "default_tsl_buffer_floor_atr")]
    pub tsl_buffer_floor_atr: f64,

    /// 1. Sàn Cắt Lỗ Khởi Tạo Tối Thiểu (0.15% -> 4.0% giá, Step 0.05% -> 78 nấc)
    #[dna(min = 0.0015, max = 0.040, step = 0.0005)]
    pub min_initial_sl_pct: f64,

    /// 1.1 Trần Cắt Lỗ ROE Mặc Định Cho Lệnh Untagged / Adopted (4.0% -> 15.0% ROE, Step 1.0% -> 12 nấc)
    #[dna(min = 0.04, max = 0.15, step = 0.01)]
    #[serde(default = "default_sl_roe_cap")]
    pub default_sl_roe_cap: f64,
    
    /// 2. Chu Kỳ Đếm Nến Đi Ngang Kể Từ Đỉnh Lợi Nhuận (15 nến -> 720 nến / 12 tiếng, Step 30 nến -> 24 nấc)
    #[dna(min = 15.0, max = 360.0, step = 15.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub time_countdown_bars: usize,

    /// 3. Hệ Số Lũy Thừa Siết SL Mỗi Chu Kỳ Đi Ngang (50% -> 98%, Step 2% -> 25 nấc)
    #[dna(min = 0.50, max = 0.98, step = 0.02)]
    pub tighten_step_multiplier: f64,

    // =========================================================================
    // 4. KÍCH HOẠT HÒA VỐN ĐỘNG THEO 3 NHÓM REGIME SIMPLEX (DYNAMIC BREAK-EVEN)
    // =========================================================================
    /// Ngưỡng ROE Cơ Sở Kích Hoạt Hòa Vốn Break-Even Fallback (3% -> 25% ROE, Step 1% -> 23 nấc)
    #[dna(min = 0.03, max = 0.25, step = 0.01)]
    pub base_be_roe_trigger: f64,

    // --- 4.1 NHÓM XU HƯỚNG (TREND REGIME: TREND_PB) ---
    /// Ngưỡng kích hoạt BE cho Trend (Lãi đạt 1.0 -> 4.5 ATR mới kéo SL, Step 0.10)
    #[dna(min = 1.0, max = 4.5, step = 0.10)]
    pub be_atr_trigger_trend: f64,
    /// Khoảng đệm bảo vệ vốn dưới đỉnh cho Trend (Giữ khoảng cách 0.8 -> 3.0 ATR cho giá thở, Step 0.10)
    #[dna(min = 0.8, max = 3.0, step = 0.10)]
    pub be_buffer_atr_trend: f64,

    // --- 4.1.1 NHÓM HẤP THỤ VI MÔ (ABSORPTION REGIME) ---
    /// Ngưỡng kích hoạt BE cho Absorption (0.8 -> 3.0 ATR, Step 0.10)
    #[dna(min = 0.8, max = 3.0, step = 0.10)]
    pub be_atr_trigger_absorption: f64,
    /// Khoảng đệm bảo vệ vốn cho Absorption (0.4 -> 2.0 ATR, Step 0.10)
    #[dna(min = 0.4, max = 2.0, step = 0.10)]
    pub be_buffer_atr_absorption: f64,

    // --- 4.2 NHÓM ĐI NGANG (RANGE REGIME: RANGE_OSC, REVERSAL) ---
    /// Ngưỡng kích hoạt BE cho Range (Sóng ngắn: 0.8 -> 3.0 ATR, Step 0.10)
    #[dna(min = 0.8, max = 3.0, step = 0.10)]
    pub be_atr_trigger_range: f64,
    /// Khoảng đệm bảo vệ vốn cho Range (0.4 -> 2.0 ATR, Step 0.10)
    #[dna(min = 0.4, max = 2.0, step = 0.10)]
    pub be_buffer_atr_range: f64,

    // --- 4.3 NHÓM BIẾN ĐỘNG / XUNG LỰC (MOMENTUM_IGN, ANOMALY) ---
    /// Ngưỡng kích hoạt BE cho Xung lực (0.8 -> 3.5 ATR, Step 0.10)
    #[dna(min = 0.8, max = 3.5, step = 0.10)]
    pub be_atr_trigger_volatile: f64,
    /// Khoảng đệm bảo vệ vốn cho Xung lực (0.5 -> 2.5 ATR, Step 0.10)
    #[dna(min = 0.5, max = 2.5, step = 0.10)]
    pub be_buffer_atr_volatile: f64,

    // =========================================================================
    // 5. BỘ 3 PHÂN TẦNG ATR TRAILING STOP THỨ BẬC BẤT BIẾN (TODO-AUDIT-NEW-60: TIGHT <= NORMAL <= LOOSE)
    // =========================================================================
    /// - Phân Tầng Siết Chặt: Dành cho thị trường Range / Reversal / Đỉnh sóng (0.40 -> 6.00 ATR, Step 0.10 -> 57 nấc)
    #[dna(min = 0.40, max = 6.00, step = 0.10)]
    pub tsl_atr_tight: f64,

    /// - Phân Tầng Chuẩn: Dành cho xu hướng bậc thang Trend Pullback & Absorption (0.40 -> 6.00 ATR, Step 0.10 -> 57 nấc)
    #[dna(min = 0.40, max = 6.00, step = 0.10)]
    pub tsl_atr_normal: f64,

    /// - Phân Tầng Nới Lỏng: Dành cho siêu sóng bùng nổ Momentum & Anomaly (0.40 -> 6.00 ATR, Step 0.10 -> 57 nấc)
    #[dna(min = 0.40, max = 6.00, step = 0.10)]
    pub tsl_atr_loose: f64,

    // =========================================================================
    // 6. CƠ CHẾ BẢO VỆ SIÊU SÓNG (MEGA TREND PROTECTION)
    // =========================================================================
    /// Ngưỡng Lợi Nhuận Kích Hoạt Chế Độ Bảo Vệ Siêu Sóng (1.0% -> 20.0% giá, tương đương +20% -> +400% ROE trên 20x, Step 0.5% -> 39 nấc)
    #[dna(min = 0.01, max = 0.20, step = 0.005)]
    pub mega_trend_pnl_trigger: f64,

    /// Số Chu Kỳ Tối Đa Được Hưởng Chế Độ Bảo Vệ Thả Diều (Tham số dự phòng: Mặc định 10 chu kỳ)
    #[serde(default = "default_mega_trend_max_cycles", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub mega_trend_max_cycles: usize,

    /// Tỷ Lệ Khóa Lợi Nhuận Đỉnh Sóng Khi Kích Hoạt Mega Trend (20% -> 80% đỉnh lãi, Step 5% -> 13 nấc)
    #[dna(min = 0.20, max = 0.80, step = 0.05)]
    pub mega_trend_lock_ratio: f64,

    /// Mức ROE Sàn Tối Thiểu Được Khóa Khi Kích Hoạt Mega Trend (10% -> 50% ROE, Step 5% -> 9 nấc)
    #[dna(min = 0.10, max = 0.50, step = 0.05)]
    pub mega_trend_min_lock_roe: f64,

    // =========================================================================
    // 7. THAM SỐ PHỤ TRỢ & TÍCH LŨY & COOLDOWN
    // =========================================================================
    /// Thời Gian Ngâm Tối Đa Trước Khi Giải Phóng Vốn (30 nến -> 360 nến / 6 tiếng, Step 30 nến -> 12 nấc)
    #[dna(min = 30.0, max = 360.0, step = 30.0)]
    #[serde(deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub max_stagnant_hold_bars: usize,

    /// Lợi Nhuận Tối Thiểu Để Giữ Lệnh Ngâm Không Bị Đóng Sớm (0.2% -> 5.0% giá, Step 0.2% -> 25 nấc)
    #[dna(min = 0.002, max = 0.050, step = 0.002)]
    pub stagnant_min_profit_pct: f64,

    /// Khoảng Cách Cắt Lỗ Ban Đầu Mặc Định Theo ATR (Bỏ khỏi DNA theo TODO-RSK-02)
    #[dna(skip)]
    #[serde(default = "default_base_sl_atr")]
    pub base_sl_atr: f64,

    /// 🛡️ CƠ CHẾ CẦU DAO BẢO VỆ TÀI KHOẢN TẠI BOT ENGINE (ENGINE COOLDOWN SENTINEL - PURE TTL)
    /// Cờ Bật/Tắt Cơ Chế Giãn Cách Cooldown Tại Bot Engine (true: BẬT, false: TẮT)
    #[dna(skip)]
    #[serde(default = "default_true")]
    pub enable_re_entry_cooldown: bool,

    /// Thời Gian Giãn Cách Cơ Sở Sau Lệnh Dính Hard SL (Cố định: 15 nến 1m = 15 phút)
    #[serde(default = "default_base_cooldown_bars")]
    pub re_entry_cooldown_bars: usize,

    /// Trần Thời Gian Giãn Cách Tối Đa Khi Dính Chuỗi Thua Liên Tiếp (Cố định: 45 nến = 45 phút)
    #[serde(default = "default_max_cooldown_cap_bars")]
    pub max_cooldown_cap_bars: usize,

    /// Thời Gian Giãn Cách Ngắn Sau Lệnh Hòa Vốn True BE Để Ổn Định Nến (Cố định: 3 nến = 3 phút)
    #[serde(default = "default_be_tolerance_cooldown_bars")]
    pub be_tolerance_cooldown_bars: usize,

    /// Khoảng Đệm Bù Phí Sàn 2 Chiều + Trượt Giá Khi Dời SL Hòa Vốn (Mặc định: 0.13% = 0.0013)
    #[serde(default = "default_true_be_roundtrip_fee_pct")]
    pub true_be_roundtrip_fee_pct: f64,

    /// Ngưỡng ROE Phân Định Lệnh Thua Nặng Cần Kích Hoạt Cầu Dao Đầy Đủ (Mặc định: -5.0% ROE)
    #[serde(default = "default_hard_loss_roe_threshold")]
    pub hard_loss_roe_threshold: f64,

    /// Hệ Số ATR Bứt Phá Định Hướng (Dự phòng cho phân tích ngoại vi)
    #[serde(default = "default_cooldown_breakout_atr_mult")]
    pub cooldown_breakout_atr_mult: f64,

    // =========================================================================
    // 8. CƠ CHẾ CHỐT LỜI ĐỘNG LAI (HYBRID TRAILING TAKE PROFIT - FLAW-TSL.1)
    // =========================================================================
    /// Ngưỡng ROE Kích Hoạt Radar Thả Diều Bám Đỉnh Cho Trend Scanners (5% -> 50% ROE, Step 1% -> 46 nấc)
    #[dna(min = 0.05, max = 0.50, step = 0.01)]
    #[serde(default = "default_ttp_activation_roe")]
    pub ttp_activation_roe: f64,

    /// Khoảng Cách Quay Đầu Từ Đỉnh Theo ATR Để Chốt Lời Khóa Lãi (0.3 -> 2.5 ATR, Step 0.05 -> 45 nấc)
    #[dna(min = 0.30, max = 2.50, step = 0.05)]
    #[serde(default = "default_ttp_callback_atr")]
    pub ttp_callback_atr: f64,

    /// Sàn Bảo Vệ Lãi Tối Thiểu Khi Dải Bollinger Co Hẹp Chống Chốt Lỗ (0.1% -> 0.8% giá, Step 0.05% -> 15 nấc)
    #[dna(min = 0.001, max = 0.008, step = 0.0005)]
    #[serde(default = "default_dynamic_tp_min_gain_pct")]
    pub dynamic_tp_min_gain_pct: f64,
}

impl RiskStopParams {
    /// 🛡️ TODO-AUDIT-NEW-60 (H-CFG-05): Khóa bất biến thứ bậc phân tầng Trailing Stop (tight <= normal <= loose)
    #[inline]
    pub fn enforce_tsl_hierarchy(&mut self) {
        if self.tsl_atr_tight > self.tsl_atr_normal {
            std::mem::swap(&mut self.tsl_atr_tight, &mut self.tsl_atr_normal);
        }
        if self.tsl_atr_normal > self.tsl_atr_loose {
            std::mem::swap(&mut self.tsl_atr_normal, &mut self.tsl_atr_loose);
        }
        if self.tsl_atr_tight > self.tsl_atr_normal {
            std::mem::swap(&mut self.tsl_atr_tight, &mut self.tsl_atr_normal);
        }
    }
}

impl Default for RiskStopParams {
    fn default() -> Self {
        Self {
            tsl_buffer_floor_atr: default_tsl_buffer_floor_atr(),
            min_initial_sl_pct: 0.01,
            default_sl_roe_cap: default_sl_roe_cap(),
            time_countdown_bars: 120,
            tighten_step_multiplier: 0.80,
            base_be_roe_trigger: 0.10,
            be_atr_trigger_trend: 2.0,
            be_buffer_atr_trend: 1.0,
            be_atr_trigger_absorption: 1.2,
            be_buffer_atr_absorption: 0.8,
            be_atr_trigger_range: 1.5,
            be_buffer_atr_range: 0.8,
            be_atr_trigger_volatile: 2.0,
            be_buffer_atr_volatile: 1.0,
            tsl_atr_tight: 1.5,
            tsl_atr_normal: 2.5,
            tsl_atr_loose: 3.5,
            mega_trend_pnl_trigger: 0.05,
            mega_trend_max_cycles: default_mega_trend_max_cycles(),
            mega_trend_lock_ratio: 0.50,
            mega_trend_min_lock_roe: 0.20,
            max_stagnant_hold_bars: 180,
            stagnant_min_profit_pct: 0.01,
            base_sl_atr: default_base_sl_atr(),
            enable_re_entry_cooldown: default_true(),
            re_entry_cooldown_bars: default_base_cooldown_bars(),
            max_cooldown_cap_bars: default_max_cooldown_cap_bars(),
            be_tolerance_cooldown_bars: default_be_tolerance_cooldown_bars(),
            true_be_roundtrip_fee_pct: default_true_be_roundtrip_fee_pct(),
            hard_loss_roe_threshold: default_hard_loss_roe_threshold(),
            cooldown_breakout_atr_mult: default_cooldown_breakout_atr_mult(),
            ttp_activation_roe: default_ttp_activation_roe(),
            ttp_callback_atr: default_ttp_callback_atr(),
            dynamic_tp_min_gain_pct: default_dynamic_tp_min_gain_pct(),
        }
    }
}

fn default_cooldown_breakout_atr_mult() -> f64 {
    1.5
}

fn default_sl_roe_cap() -> f64 {
    0.15
}

fn default_ttp_activation_roe() -> f64 {
    0.20
}

fn default_ttp_callback_atr() -> f64 {
    0.80
}

fn default_dynamic_tp_min_gain_pct() -> f64 {
    0.002
}

fn default_tsl_buffer_floor_atr() -> f64 {
    1.0
}

fn default_mega_trend_max_cycles() -> usize {
    10
}

fn default_true() -> bool {
    true
}

fn default_base_cooldown_bars() -> usize {
    15
}

fn default_max_cooldown_cap_bars() -> usize {
    45
}

fn default_be_tolerance_cooldown_bars() -> usize {
    3
}

fn default_true_be_roundtrip_fee_pct() -> f64 {
    0.0013
}

fn default_hard_loss_roe_threshold() -> f64 {
    -0.05
}

fn default_base_sl_atr() -> f64 {
    2.0
}

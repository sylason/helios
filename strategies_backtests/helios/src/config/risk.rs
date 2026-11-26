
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

/// 💰 QUẢN TRỊ VỐN CƠ SỞ, MA SÁT SÀN & ĐÒN BẨY (100% Non-DNA - Bất biến Kinh tế & Sàn)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskBaseParams {
    /// 1. Ngân Sách Rủi Ro Ròng Mục Tiêu Mỗi Lệnh Theo % Vốn Của Asset Budget (Mặc định: 0.015 = 1.5% vốn)
    /// Không alias từ `percent_per_trade` (0.20 ký quỹ cũ) để tránh hiểu nhầm sang rủi ro 20% vốn/lệnh.
    #[serde(default = "default_risk_per_trade_pct")]
    pub risk_per_trade_pct: f64,

    /// 2. Trần Ký Quỹ Tối Đa Cho Phép Trên Mỗi Vị Thế (Mặc định: 0.10 = 10% vốn; khóa an toàn <= 0.99)
    #[serde(default = "default_max_margin_pct", alias = "max_cap_fraction")]
    pub max_margin_pct: f64,

    /// 3. Đòn Bẩy Tài Khoản Margin/Futures Chuẩn (User Setting: Mặc định 20x, hỗ trợ 1x..2000x)
    #[serde(default = "default_leverage")]
    pub leverage: f64,

    /// 4. Kích Thước Lệnh Danh Nghĩa Tối Thiểu USD (Binance: $21.0; Forex/Stocks: 0.0)
    #[serde(default = "default_min_order_usd")]
    pub min_order_usd: f64,

    /// 5. Tỷ Lệ Phí Taker 1 Chiều Của Sàn/Asset (Mặc định: 0.0004 = 0.04% Binance Futures)
    #[serde(default = "default_taker_fee_rate")]
    pub taker_fee_rate: f64,

    /// 6. Biên Độ Trượt Giá An Toàn Của Asset (Mặc định: 0.0002 = 0.02% cho Top Coins)
    #[serde(default = "default_slippage_allowance_pct")]
    pub slippage_allowance_pct: f64,

    /// 7. Spread Thị Trường Thực Tế (0.0 trong Backtest tĩnh; Live nạp từ Bid-Ask/Orderbook)
    #[serde(default)]
    pub live_spread_pct: f64,

    /// 8. Khoảng Cách SL Tối Thiểu Bắt Buộc Từ Sàn (Forex Stop Level, mặc định: 0.0)
    #[serde(default)]
    pub exchange_min_sl_pct: f64,

    /// 9. Tỷ Lệ Ký Quỹ Duy Trì Của Sàn/Asset (0.0 hoặc âm -> tự nội suy theo đòn bẩy)
    #[serde(default = "default_maintenance_margin_rate")]
    pub maintenance_margin_rate: f64,

    /// 10. Hệ Số Vùng Đệm An Toàn Thanh Lý Co Giãn (Mặc định 0.15 = 15% khoảng cách thanh lý)
    #[serde(default = "default_liquidation_buffer_ratio")]
    pub liquidation_buffer_ratio: f64,

    /// 11. Trần Danh Nghĩa Tối Đa USD Của Sàn/Tier (0.0 = không giới hạn)
    #[serde(default)]
    pub max_notional_usd: f64,

    /// 12. Trần Đòn Bẩy Thực Tế Hiệu Dụng Tối Đa = Notional / Equity (0.0 = không giới hạn ngoài leverage * max_margin_pct)
    #[serde(default)]
    pub max_effective_leverage: f64,

    /// 13. Hệ Số Co Giãn Rủi Ro Động Từ Tầng Ngoài (0.0 < defense_scale <= 1.0, mặc định 1.0)
    #[serde(default = "default_defense_scale")]
    pub defense_scale: f64,

    /// 14. Van Phanh Lỗ Tùy Chọn Theo % Tiền Cọc Đã Chọn (Non-DNA, mặc định 0.0 = TẮT;
    ///     0.0 < val < 1.0 giới hạn lỗ tối đa = (equity * max_margin_pct) * val; NaN / <0 / >=1 -> Fail-Closed 0.0)
    #[serde(default)]
    pub max_margin_loss_ratio: f64,
}

fn default_risk_per_trade_pct() -> f64 { 0.015 }
fn default_max_margin_pct() -> f64 { 0.10 }
fn default_leverage() -> f64 { 20.0 }
fn default_min_order_usd() -> f64 { 21.0 }
fn default_taker_fee_rate() -> f64 { 0.0004 }
fn default_slippage_allowance_pct() -> f64 { 0.0002 }
fn default_maintenance_margin_rate() -> f64 { 0.0 }
fn default_liquidation_buffer_ratio() -> f64 { 0.15 }
fn default_defense_scale() -> f64 { 1.0 }

impl Default for RiskBaseParams {
    fn default() -> Self {
        Self {
            risk_per_trade_pct: default_risk_per_trade_pct(),
            max_margin_pct: default_max_margin_pct(),
            leverage: default_leverage(),
            min_order_usd: default_min_order_usd(),
            taker_fee_rate: default_taker_fee_rate(),
            slippage_allowance_pct: default_slippage_allowance_pct(),
            live_spread_pct: 0.0,
            exchange_min_sl_pct: 0.0,
            maintenance_margin_rate: default_maintenance_margin_rate(),
            liquidation_buffer_ratio: default_liquidation_buffer_ratio(),
            max_notional_usd: 0.0,
            max_effective_leverage: 0.0,
            defense_scale: default_defense_scale(),
            max_margin_loss_ratio: 0.0,
        }
    }
}

/// 🛡️ CƠ CHẾ QUẢN LÝ LỆNH MỞ & TRAILING STOP V4 (8 GEN DNA TRỰC GIAO 100%)
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskStopParams {
    // =========================================================================
    // 1. KHÓA LÃI TRƠN PHI THỨ NGUYÊN THEO ĐƠN VỊ 1R (4 GEN — HỢP NHẤT CÁCH B)
    // =========================================================================
    /// 1. Ngưỡng R kích hoạt Hòa Vốn Ròng (Net BE) cho Nhóm Sóng Lớn (TrendPB, Momentum, Absorption) (0.60 -> 1.80 R, Step 0.10 -> 12 bước)
    #[dna(min = 0.60, max = 1.80, step = 0.10)]
    #[serde(default = "default_be_trigger_r")]
    pub be_trigger_r: f64,

    /// 1b. Ngưỡng R kích hoạt Hòa Vốn Ròng (Net BE) cho Nhóm Biên Hẹp (RangeOscillator & ClimaxReversal) (0.40 -> 1.20 R, Step 0.05 -> 16 bước)
    #[dna(min = 0.40, max = 1.20, step = 0.05)]
    #[serde(default = "default_range_be_trigger_r", alias = "tp_be_ratio")]
    pub range_be_trigger_r: f64,

    /// 2. Ngưỡng R bước vào chế độ Siêu Sóng Mega Trend (2.50 -> 6.50 R, Step 0.25 -> 16 bước)
    /// Tách biệt hoàn toàn khỏi `be_trigger_r` (max 1.80) để mẫu số nội suy >= 0.70, triệt tiêu chia cho 0.
    #[dna(min = 2.50, max = 6.50, step = 0.25)]
    #[serde(default = "default_mega_trend_r")]
    pub mega_trend_r: f64,

    /// 3. Tỷ lệ khóa đỉnh lợi nhuận tối đa khi đạt Siêu Sóng (30% -> 75% đỉnh lãi, Step 5% -> 9 bước)
    #[dna(min = 0.30, max = 0.75, step = 0.05)]
    #[serde(default = "default_mega_trend_lock_ratio")]
    pub mega_trend_lock_ratio: f64,

    // =========================================================================
    // 2. BỘ 3 PHÂN TẦNG ATR TRAILING STOP THỨ BẬC BẤT BIẾN (TIGHT <= NORMAL <= LOOSE) (3 GEN)
    // =========================================================================
    /// 4. Phân tầng Siết Chặt: Bão Chaos / Siêu sóng đi ngang (0.50 -> 4.00 ATR, Step 0.25 -> 14 bước)
    #[dna(min = 0.50, max = 4.00, step = 0.25)]
    #[serde(default = "default_tsl_atr_tight")]
    pub tsl_atr_tight: f64,

    /// 5. Phân tầng Chuẩn: Xu hướng bậc thang Trend Pullback & Absorption (0.50 -> 5.00 ATR, Step 0.25 -> 18 bước)
    #[dna(min = 0.50, max = 5.00, step = 0.25)]
    #[serde(default = "default_tsl_atr_normal")]
    pub tsl_atr_normal: f64,

    /// 6. Phân tầng Nới Lỏng: Xung lực Momentum Ignition & Siêu Sóng (0.50 -> 6.00 ATR, Step 0.25 -> 22 bước)
    #[dna(min = 0.50, max = 6.00, step = 0.25)]
    #[serde(default = "default_tsl_atr_loose")]
    pub tsl_atr_loose: f64,

    // =========================================================================
    // 3. GIẢI PHÓNG LỆNH ZOMBIE ĐI NGANG Z3+ (1 GEN)
    // =========================================================================
    /// 7. Số nến tối đa đi ngang kể từ đỉnh gần nhất (30 -> 360 nến, Step 30 nến -> 11 bước)
    #[dna(min = 30.0, max = 360.0, step = 30.0)]
    #[serde(
        default = "default_max_stagnant_hold_bars",
        deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64"
    )]
    pub max_stagnant_hold_bars: usize,

    // =========================================================================
    // 4. THAM SỐ PHỤ TRỢ NON-DNA (FALLBACK SL & COOLDOWN BOT ENGINE -> CHẶNG 3C)
    // =========================================================================
    /// Khoảng Cách Cắt Lỗ Ban Đầu Mặc Định Theo ATR (Fallback khi Scanner không gửi SL hoặc vị thế adopted)
    #[dna(skip)]
    #[serde(default = "default_base_sl_atr")]
    pub base_sl_atr: f64,

    /// 🛡️ CƠ CHẾ CẦU DAO BẢO VỆ TÀI KHOẢN TẠI BOT ENGINE (ENGINE COOLDOWN SENTINEL - PURE TTL)
    /// Cờ Bật/Tắt Cơ Chế Giãn Cách Cooldown Tại Bot Engine (Cooldown B1: tắt mặc định false khi test độc lập; bật true khi live defense)
    #[dna(skip)]
    #[serde(default = "default_false")]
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
            be_trigger_r: default_be_trigger_r(),
            range_be_trigger_r: default_range_be_trigger_r(),
            mega_trend_r: default_mega_trend_r(),
            mega_trend_lock_ratio: default_mega_trend_lock_ratio(),
            tsl_atr_tight: default_tsl_atr_tight(),
            tsl_atr_normal: default_tsl_atr_normal(),
            tsl_atr_loose: default_tsl_atr_loose(),
            max_stagnant_hold_bars: default_max_stagnant_hold_bars(),
            base_sl_atr: default_base_sl_atr(),
            enable_re_entry_cooldown: default_false(),
            re_entry_cooldown_bars: default_base_cooldown_bars(),
            max_cooldown_cap_bars: default_max_cooldown_cap_bars(),
            be_tolerance_cooldown_bars: default_be_tolerance_cooldown_bars(),
        }
    }
}

fn default_be_trigger_r() -> f64 { 1.20 }
fn default_range_be_trigger_r() -> f64 { 0.70 }
fn default_mega_trend_r() -> f64 { 3.50 }
fn default_mega_trend_lock_ratio() -> f64 { 0.55 }
fn default_tsl_atr_tight() -> f64 { 1.50 }
fn default_tsl_atr_normal() -> f64 { 2.50 }
fn default_tsl_atr_loose() -> f64 { 3.50 }
fn default_max_stagnant_hold_bars() -> usize { 180 }
fn default_base_sl_atr() -> f64 { 2.0 }
fn default_false() -> bool { false }
fn default_base_cooldown_bars() -> usize { 15 }
fn default_max_cooldown_cap_bars() -> usize { 45 }
fn default_be_tolerance_cooldown_bars() -> usize { 3 }

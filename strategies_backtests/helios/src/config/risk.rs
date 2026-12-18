
use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 5: QUẢN TRỊ RỦI RO & TRAILING STOPLOSS (RISK MANAGEMENT CONFIG)
/// ============================================================================
/// Điều phối quy mô vị thế (Equity Risk-Parity), đòn bẩy an toàn, Initial SL chuẩn hóa
/// và động cơ Trailing Stop O(1) G1+ phi thứ nguyên theo đơn vị 1R & giải phóng Zombie theo phút thực.
#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct RiskManagementConfig {
    #[dna(nest)]
    pub risk_base: RiskBaseParams,
    #[dna(nest)]
    pub stop_management: RiskStopParams,
}

/// 💰 QUẢN TRỊ VỐN CƠ SỞ, MA SÁT SÀN, ĐÒN BẨY & BIÊN INITIAL SL (100% Non-DNA - Bất biến Kinh tế & Sàn)
/// Không gắn `deny_unknown_fields` để JSON cũ (chứa `max_margin_loss_ratio`, `defense_scale`, ...) deserialize sạch.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskBaseParams {
    /// 1. Tỷ Lệ Rủi Ro Ví Chuẩn Trên Mỗi Lệnh (Mặc định: 0.015 = 1.5% Equity; Fail-Closed nếu <= 0 / NaN / >= 1.0)
    #[serde(default = "default_risk_per_trade_pct")]
    pub risk_per_trade_pct: f64,

    /// 2. Trần Ký Quỹ Tối Đa Cho Phép Trên Mỗi Vị Thế (Mặc định: 0.10 = 10% vốn; khóa an toàn <= 0.99)
    #[serde(default = "default_max_margin_pct", alias = "max_cap_fraction", alias = "max_capital_pct")]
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

    /// 13. Hệ Số Sàn Initial SL Theo Bội Số ATR tham chiếu (`proposal.atr_ref` hoặc `atr_sl` trên `base_tf`, `SL_Floor` chống nhiễu micro, mặc định: 1.0)
    #[serde(default = "default_sl_floor_atr_mult")]
    pub sl_floor_atr_mult: f64,

    /// 14. Hệ Số Sàn Initial SL Theo Bội Số Ma Sát Hiệu Dụng (`SL_Floor >= 2.5x friction`, mặc định: 2.5)
    #[serde(default = "default_sl_floor_friction_mult")]
    pub sl_floor_friction_mult: f64,

    /// 15. Hệ Số Trần Initial SL Theo Bội Số ATR tham chiếu (`atr_sl`, `SL_Ceiling` chống đuổi giá, mặc định: 4.5)
    #[serde(default = "default_sl_ceiling_atr_mult")]
    pub sl_ceiling_atr_mult: f64,

    /// 16. Trần Khoảng Cách SL Tuyệt Đối Theo % Giá (chống phình SL ở đòn bẩy thấp 1x-5x, mặc định: 0.06 = 6%; đòn bẩy cao chịu safe_liq_dist)
    #[serde(default = "default_max_sl_price_pct")]
    pub max_sl_price_pct: f64,
}

fn default_risk_per_trade_pct() -> f64 { 0.015 }
fn default_max_margin_pct() -> f64 { 0.10 }
fn default_leverage() -> f64 { 20.0 }
fn default_min_order_usd() -> f64 { 21.0 }
fn default_taker_fee_rate() -> f64 { 0.0004 }
fn default_slippage_allowance_pct() -> f64 { 0.0002 }
fn default_maintenance_margin_rate() -> f64 { 0.0 }
fn default_liquidation_buffer_ratio() -> f64 { 0.15 }
fn default_sl_floor_atr_mult() -> f64 { 1.0 }
fn default_sl_floor_friction_mult() -> f64 { 2.5 }
fn default_sl_ceiling_atr_mult() -> f64 { 4.5 }
fn default_max_sl_price_pct() -> f64 { 0.06 }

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
            sl_floor_atr_mult: default_sl_floor_atr_mult(),
            sl_floor_friction_mult: default_sl_floor_friction_mult(),
            sl_ceiling_atr_mult: default_sl_ceiling_atr_mult(),
            max_sl_price_pct: default_max_sl_price_pct(),
        }
    }
}

/// 🛡️ CƠ CHẾ INITIAL SL & ĐỘNG CƠ TRAILING STOP T2-B ARMED CHANDELIER O(1) (3 GEN DNA)
/// Không gắn `deny_unknown_fields` để JSON champion cũ deserialize an toàn.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskStopParams {
    // =========================================================================
    // 1. SÀN INITIAL SL THÍCH NGHI THEO ATR (1 GEN - 1.20..2.80 / STEP 0.20)
    // =========================================================================
    /// 1. Hệ số sàn Initial SL theo `atr_sl` (`1.20 -> 2.80`, step `0.20`, mặc định `1.80`).
    /// Kết hợp `max(stop_cfg.sl_atr_floor_mult, risk_base.sl_floor_atr_mult)` để thích nghi độ ồn từng tài sản.
    #[dna(min = 1.20, max = 2.80, step = 0.20)]
    #[serde(default = "default_sl_atr_floor_mult")]
    pub sl_atr_floor_mult: f64,

    // =========================================================================
    // 2. ĐỆM INITIAL SL CŨ (NON-DNA = 0.0; TRIỆT TIÊU CHỒNG CHÉO VỚI sl_atr_floor_mult)
    // =========================================================================
    #[dna(skip)]
    #[serde(default = "default_risk_sl_buffer_atr")]
    pub sl_buffer_atr: f64,

    // =========================================================================
    // 3. ĐỘNG CƠ TRAILING STOP T2-B ARMED CHANDELIER THUẦN 1R O(1) (2 GEN)
    // =========================================================================
    /// 2. Ngưỡng bội số `1R` kích hoạt Trailing SL (`0.60 -> 2.00`, step `0.10`, mặc định `2.00`).
    /// Khi `peak < arm_atr * 1R`, giữ nguyên Initial SL `-1R`, tuyệt đối không dời SL vào vùng lỗ `(-1R, Net_BE)`.
    #[dna(min = 0.60, max = 2.00, step = 0.10)]
    #[serde(default = "default_arm_atr", alias = "arm_r")]
    pub arm_atr: f64,

    /// 3. Tỷ lệ đệm bám đỉnh theo `arm_atr` sau khi đã kích hoạt (`0.30 -> 0.75`, step `0.05`, mặc định `0.55`).
    /// `trail_buffer_r = (arm_atr * trail_ratio).clamp(0.25, 1.00)` -> khóa lãi dương sau khi arm.
    #[dna(min = 0.30, max = 0.75, step = 0.05)]
    #[serde(default = "default_trail_ratio", alias = "trail_buffer_r")]
    pub trail_ratio: f64,

    // =========================================================================
    // 4. GIẢI PHÓNG ZOMBIE THEO PHÚT THỰC (Exp-ZOff: #[dna(skip)] = 0.0)
    // =========================================================================
    // TODO(Exp-ZOff): Tạm gắn #[dna(skip)] mặc định 0.0 để cô lập T2-B Trailing SL và đánh giá thực trạng Trending
    // khi không có Zombie CloseStagnant. Gỡ skip khi thiết kế lại Zombie.
    /// Thời gian giao dịch thực tối đa kể từ lúc mở lệnh khi chưa vượt Net BE (mặc định `0.0` = Tắt)
    #[dna(skip)]
    #[serde(default = "default_max_stagnant_hold_mins", alias = "max_stagnant_hold_bars")]
    pub max_stagnant_hold_mins: f64,

    // =========================================================================
    // 5. THAM SỐ PHỤ TRỢ NON-DNA (FALLBACK SL KHI THIẾU ANCHOR / ADOPTED)
    // =========================================================================
    /// Khoảng Cách Cắt Lỗ Ban Đầu Mặc Định Theo ATR (Fallback khi Scanner không gửi `sl_anchor` hoặc vị thế adopted)
    #[dna(skip)]
    #[serde(default = "default_base_sl_atr")]
    pub base_sl_atr: f64,
}

impl Default for RiskStopParams {
    fn default() -> Self {
        Self {
            sl_atr_floor_mult: default_sl_atr_floor_mult(),
            sl_buffer_atr: default_risk_sl_buffer_atr(),
            arm_atr: default_arm_atr(),
            trail_ratio: default_trail_ratio(),
            max_stagnant_hold_mins: default_max_stagnant_hold_mins(),
            base_sl_atr: default_base_sl_atr(),
        }
    }
}

fn default_sl_atr_floor_mult() -> f64 { 1.80 }
fn default_risk_sl_buffer_atr() -> f64 { 0.0 }
fn default_arm_atr() -> f64 { 2.00 }
fn default_trail_ratio() -> f64 { 0.55 }
fn default_max_stagnant_hold_mins() -> f64 { 0.0 }
fn default_base_sl_atr() -> f64 { 2.0 }

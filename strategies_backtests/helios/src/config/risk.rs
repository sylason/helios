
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

    /// 15. Hệ Số Trần Initial SL Theo Bội Số ATR tham chiếu (`proposal.atr_ref` hoặc `atr_sl` trên `base_tf`, `SL_Ceiling` chống đuổi giá, mặc định: 5.0)
    #[serde(default = "default_sl_ceiling_atr_mult")]
    pub sl_ceiling_atr_mult: f64,

    /// 16. Trần Khoảng Cách SL Tuyệt Đối Theo % Giá (chống phình SL ở đòn bẩy thấp 1x-5x, mặc định: 0.05 = 5%)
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
fn default_sl_ceiling_atr_mult() -> f64 { 5.0 }
fn default_max_sl_price_pct() -> f64 { 0.05 }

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

/// 🛡️ CƠ CHẾ INITIAL SL & ĐỘNG CƠ TRAILING STOP T2-B ARMED CHANDELIER O(1) (3 GEN DNA FLOAT THỰC)
/// Không gắn `deny_unknown_fields` để JSON champion cũ deserialize an toàn.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskStopParams {
    // =========================================================================
    // 1. ĐỆM INITIAL SL CẤU TRÚC CHUNG TẠI RISK (1 GEN - FLOAT THỰC)
    // =========================================================================
    // TODO(Sprint-4+): Đã gộp 5 gen struct_sl_buffer_atr/wick_sl_buffer_atr của 5 Scanner về 1 gen chung tại Risk;
    // cần kiểm chứng lại khi mở RangeOsc (neo ngoài VAL/VAH) & ClimaxReversal ở Sprint 4+.
    #[dna(min = 0.10, max = 2.00)]
    #[serde(default = "default_risk_sl_buffer_atr")]
    pub sl_buffer_atr: f64,

    // =========================================================================
    // 2. ĐỘNG CƠ TRAILING STOP T2-B ARMED CHANDELIER O(1) THUẦN 1R (2 GEN - FLOAT THỰC)
    // =========================================================================
    // TODO(Sprint-1-Verify): Kiểm chứng T2-B (Pha 0 giữ nguyên -1R tới `arm_r`; Pha 1 `max(Net_BE, peak - trail_buffer_r * 1R)`)
    // trên `walk_forward_smart_seed` / `paper_forward_test` (đang giữ `Exp-ZOff` cô lập Zombie).
    // TODO(Sprint-4+): Đánh giá lại có cần tách tham số riêng cho RangeOscillator / ClimaxReversal khi mở lại các scanner này.
    /// 2. Ngưỡng R kích hoạt Trailing SL (`1.00 -> 3.00 R`, Float thực `step = None`).
    /// Khi `peak_r < arm_r`, giữ nguyên Initial SL `-1R`, tuyệt đối không dời SL vào vùng lỗ `(-1R, Net_BE)`.
    #[dna(min = 1.00, max = 3.00)]
    #[serde(default = "default_arm_r")]
    pub arm_r: f64,

    /// 3. Khoảng đệm bám đỉnh theo 1R sau khi đã kích hoạt (`0.50 -> 2.20 R`, Float thực `step = None`).
    /// Khi `trail_buffer_r >= arm_r`, SL dịch lên `Net_BE` tại điểm kích hoạt rồi mới bám đỉnh mượt;
    /// khi `trail_buffer_r < arm_r`, SL khóa ngay phần lãi `arm_r - trail_buffer_r` tại điểm kích hoạt.
    #[dna(min = 0.50, max = 2.20)]
    #[serde(default = "default_trail_buffer_r")]
    pub trail_buffer_r: f64,

    // =========================================================================
    // 3. GIẢI PHÓNG ZOMBIE THEO PHÚT THỰC (1 GEN - FLOAT THỰC)
    // =========================================================================
    // TODO(Exp-ZOff): Tạm gắn #[dna(skip)] để cô lập T2-B Trailing SL và đánh giá thực trạng Trending
    // khi không có Zombie CloseStagnant. Gỡ skip khi thiết kế lại Zombie.
    /// Thời gian giao dịch thực tối đa kể từ lúc mở lệnh khi chưa vượt Net BE (`15 -> 720 phút`, Float thực `step = None`)
    /// Tính theo `elapsed_bars * base_bar_secs / 60.0` (nhất quán 1m/5m/15m và miễn nhiễm nghỉ cuối tuần 48h Forex/Chứng khoán).
    #[dna(skip)]
    #[serde(default = "default_max_stagnant_hold_mins", alias = "max_stagnant_hold_bars")]
    pub max_stagnant_hold_mins: f64,

    // =========================================================================
    // 4. THAM SỐ PHỤ TRỢ NON-DNA (FALLBACK SL KHI THIẾU ANCHOR / ADOPTED)
    // =========================================================================
    /// Khoảng Cách Cắt Lỗ Ban Đầu Mặc Định Theo ATR (Fallback khi Scanner không gửi `sl_anchor` hoặc vị thế adopted)
    #[dna(skip)]
    #[serde(default = "default_base_sl_atr")]
    pub base_sl_atr: f64,
}

impl Default for RiskStopParams {
    fn default() -> Self {
        Self {
            sl_buffer_atr: default_risk_sl_buffer_atr(),
            arm_r: default_arm_r(),
            trail_buffer_r: default_trail_buffer_r(),
            max_stagnant_hold_mins: default_max_stagnant_hold_mins(),
            base_sl_atr: default_base_sl_atr(),
        }
    }
}

fn default_risk_sl_buffer_atr() -> f64 { 0.50 }
fn default_arm_r() -> f64 { 1.80 }
fn default_trail_buffer_r() -> f64 { 1.00 }
fn default_max_stagnant_hold_mins() -> f64 { 180.0 }
fn default_base_sl_atr() -> f64 { 2.0 }


use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 5: QUẢN TRỊ RỦI RO & TRAILING STOPLOSS (RISK MANAGEMENT CONFIG)
/// ============================================================================
/// Điều phối quy mô vị thế, đòn bẩy an toàn và động cơ Trailing Stop phi thứ nguyên
/// theo đơn vị 1R & % đỉnh lãi, co giãn mượt theo `chaos_index` và giải phóng Zombie theo phút thực.
#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct RiskManagementConfig {
    #[dna(nest)]
    pub risk_base: RiskBaseParams,
    #[dna(nest)]
    pub stop_management: RiskStopParams,
}

/// 💰 QUẢN TRỊ VỐN CƠ SỞ, MA SÁT SÀN & ĐÒN BẨY (100% Non-DNA - Bất biến Kinh tế & Sàn)
/// [H-V3-28]: Đã dọn dead config `risk_per_trade_pct` (không gắn `deny_unknown_fields` để JSON cũ deserialize sạch).
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskBaseParams {
    /// 1. Trần Ký Quỹ Tối Đa Cho Phép Trên Mỗi Vị Thế (Mặc định: 0.10 = 10% vốn; khóa an toàn <= 0.99)
    #[serde(default = "default_max_margin_pct", alias = "max_cap_fraction")]
    pub max_margin_pct: f64,

    /// 2. Đòn Bẩy Tài Khoản Margin/Futures Chuẩn (User Setting: Mặc định 20x, hỗ trợ 1x..2000x)
    #[serde(default = "default_leverage")]
    pub leverage: f64,

    /// 3. Kích Thước Lệnh Danh Nghĩa Tối Thiểu USD (Binance: $21.0; Forex/Stocks: 0.0)
    #[serde(default = "default_min_order_usd")]
    pub min_order_usd: f64,

    /// 4. Tỷ Lệ Phí Taker 1 Chiều Của Sàn/Asset (Mặc định: 0.0004 = 0.04% Binance Futures)
    #[serde(default = "default_taker_fee_rate")]
    pub taker_fee_rate: f64,

    /// 5. Biên Độ Trượt Giá An Toàn Của Asset (Mặc định: 0.0002 = 0.02% cho Top Coins)
    #[serde(default = "default_slippage_allowance_pct")]
    pub slippage_allowance_pct: f64,

    /// 6. Spread Thị Trường Thực Tế (0.0 trong Backtest tĩnh; Live nạp từ Bid-Ask/Orderbook)
    #[serde(default)]
    pub live_spread_pct: f64,

    /// 7. Khoảng Cách SL Tối Thiểu Bắt Buộc Từ Sàn (Forex Stop Level, mặc định: 0.0)
    #[serde(default)]
    pub exchange_min_sl_pct: f64,

    /// 8. Tỷ Lệ Ký Quỹ Duy Trì Của Sàn/Asset (0.0 hoặc âm -> tự nội suy theo đòn bẩy)
    #[serde(default = "default_maintenance_margin_rate")]
    pub maintenance_margin_rate: f64,

    /// 9. Hệ Số Vùng Đệm An Toàn Thanh Lý Co Giãn (Mặc định 0.15 = 15% khoảng cách thanh lý)
    #[serde(default = "default_liquidation_buffer_ratio")]
    pub liquidation_buffer_ratio: f64,

    /// 10. Trần Danh Nghĩa Tối Đa USD Của Sàn/Tier (0.0 = không giới hạn)
    #[serde(default)]
    pub max_notional_usd: f64,

    /// 11. Trần Đòn Bẩy Thực Tế Hiệu Dụng Tối Đa = Notional / Equity (0.0 = không giới hạn ngoài leverage * max_margin_pct)
    #[serde(default)]
    pub max_effective_leverage: f64,

    /// 12. Hệ Số Co Giãn Rủi Ro Động Từ Tầng Ngoài (0.0 < defense_scale <= 1.0, mặc định 1.0)
    #[serde(default = "default_defense_scale")]
    pub defense_scale: f64,

    /// 13. [H-V3-14 / PA S2 Non-DNA] Van Phanh Lỗ Theo % Tiền Cọc Đã Chọn (Mặc định: 0.20 = 20% tiền cọc = 2% tổng ví khi đánh 10% cọc;
    ///     0.0 = TẮT; 0.0 < val < 1.0 giới hạn lỗ tối đa = (equity * max_margin_pct) * val; NaN / <0 / >=1 -> Fail-Closed 0.0)
    #[serde(default = "default_max_margin_loss_ratio")]
    pub max_margin_loss_ratio: f64,
}

fn default_max_margin_pct() -> f64 { 0.10 }
fn default_leverage() -> f64 { 20.0 }
fn default_min_order_usd() -> f64 { 21.0 }
fn default_taker_fee_rate() -> f64 { 0.0004 }
fn default_slippage_allowance_pct() -> f64 { 0.0002 }
fn default_maintenance_margin_rate() -> f64 { 0.0 }
fn default_liquidation_buffer_ratio() -> f64 { 0.15 }
fn default_defense_scale() -> f64 { 1.0 }
fn default_max_margin_loss_ratio() -> f64 { 0.20 }

impl Default for RiskBaseParams {
    fn default() -> Self {
        Self {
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
            max_margin_loss_ratio: default_max_margin_loss_ratio(),
        }
    }
}

/// 🛡️ CƠ CHẾ QUẢN LÝ LỆNH MỞ & TRAILING STOP V5 PHI THỨ NGUYÊN (7 GEN DNA TRỰC GIAO 100%)
/// [H-V3-12 & H-V3-13]: Xóa hoàn toàn 3 gen `tsl_atr_tight / normal / loose` & `enforce_tsl_hierarchy()`,
/// thay bằng động cơ khóa lãi liên tục từ ngay sau BE (xóa Hố Đen `+$0.02`), co giãn mượt theo `chaos_index`
/// và giải phóng lệnh Zombie theo phút giao dịch thực tế (`max_stagnant_hold_mins`).
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct RiskStopParams {
    // =========================================================================
    // 1. MỐC THOÁT ĐÁY HỖ TRỢ (BE TRIGGER) PHI THỨ NGUYÊN THEO 1R (2 GEN)
    // =========================================================================
    /// 1. Mốc R thoát đáy hỗ trợ cho Nhóm Thuận Sóng (TrendPB, Momentum, Absorption) (0.25 -> 2.50 R, Step 0.05 -> 45 bước)
    #[dna(min = 0.25, max = 2.50, step = 0.05)]
    #[serde(default = "default_trend_be_trigger_r", alias = "be_trigger_r")]
    pub trend_be_trigger_r: f64,

    /// 2. Mốc R thoát đáy hỗ trợ cho Nhóm Biên Hẹp / Đảo Chiều (RangeOscillator, ClimaxReversal) (0.20 -> 1.80 R, Step 0.05 -> 32 bước)
    #[dna(min = 0.20, max = 1.80, step = 0.05)]
    #[serde(default = "default_reversion_be_trigger_r", alias = "range_be_trigger_r", alias = "tp_be_ratio")]
    pub reversion_be_trigger_r: f64,

    // =========================================================================
    // 2. TỐC ĐỘ KHÓA LÃI TIỆM CẬN & TRẦN BẢO VỆ ĐỈNH LÃI (3 GEN)
    // =========================================================================
    /// 3. Thang R điều tiết tốc độ tăng tỷ lệ giữ lãi cho Nhóm Sóng Lớn (tăng chậm để ăn siêu sóng vô hạn) (1.50 -> 10.00 R, Step 0.25 -> 34 bước)
    #[dna(min = 1.50, max = 10.00, step = 0.25)]
    #[serde(default = "default_trend_lock_r", alias = "mega_trend_r")]
    pub trend_lock_r: f64,

    /// 4. Thang R điều tiết tốc độ tăng tỷ lệ giữ lãi cho Nhóm Biên Hẹp / Đảo Chiều (tăng nhanh khóa lãi hộp, phá hộp vẫn ăn vô hạn) (0.40 -> 3.00 R, Step 0.10 -> 26 bước)
    #[dna(min = 0.40, max = 3.00, step = 0.10)]
    #[serde(default = "default_reversion_lock_r")]
    pub reversion_lock_r: f64,

    /// 5. Tỷ lệ % bảo vệ đỉnh lãi tối đa (không giới hạn mức ROE% lấy lời!) (25% -> 85%, Step 5% -> 12 bước)
    #[dna(min = 0.25, max = 0.85, step = 0.05)]
    #[serde(default = "default_max_profit_lock_ratio", alias = "mega_trend_lock_ratio")]
    pub max_profit_lock_ratio: f64,

    // =========================================================================
    // 3. CO GIÃN MƯỢT THEO BÃO CHAOS & GIẢI PHÓNG ZOMBIE THEO PHÚT THỰC (2 GEN)
    // =========================================================================
    /// 6. Cường độ thu hẹp mượt khoảng thở khi `chaos_index` tăng (độc lập 100% với `chaos_veto_threshold` của Gatekeeper) (0.00 -> 0.80, Step 0.05 -> 16 bước)
    #[dna(min = 0.00, max = 0.80, step = 0.05)]
    #[serde(default = "default_chaos_tighten_strength")]
    pub chaos_tighten_strength: f64,

    /// 7. Thời gian giao dịch thực tối đa đứng im kể từ đỉnh gần nhất (15 -> 720 phút, Step 15 phút -> 47 bước)
    /// Tính theo `effective_stagnant_bars * base_bar_secs / 60.0` (nhất quán 1m/5m/15m và miễn nhiễm nghỉ cuối tuần 48h Forex/Chứng khoán).
    #[dna(min = 15.0, max = 720.0, step = 15.0)]
    #[serde(default = "default_max_stagnant_hold_mins", alias = "max_stagnant_hold_bars")]
    pub max_stagnant_hold_mins: f64,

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

impl Default for RiskStopParams {
    fn default() -> Self {
        Self {
            trend_be_trigger_r: default_trend_be_trigger_r(),
            reversion_be_trigger_r: default_reversion_be_trigger_r(),
            trend_lock_r: default_trend_lock_r(),
            reversion_lock_r: default_reversion_lock_r(),
            max_profit_lock_ratio: default_max_profit_lock_ratio(),
            chaos_tighten_strength: default_chaos_tighten_strength(),
            max_stagnant_hold_mins: default_max_stagnant_hold_mins(),
            base_sl_atr: default_base_sl_atr(),
            enable_re_entry_cooldown: default_false(),
            re_entry_cooldown_bars: default_base_cooldown_bars(),
            max_cooldown_cap_bars: default_max_cooldown_cap_bars(),
            be_tolerance_cooldown_bars: default_be_tolerance_cooldown_bars(),
        }
    }
}

fn default_trend_be_trigger_r() -> f64 { 1.20 }
fn default_reversion_be_trigger_r() -> f64 { 0.70 }
fn default_trend_lock_r() -> f64 { 3.50 }
fn default_reversion_lock_r() -> f64 { 1.00 }
fn default_max_profit_lock_ratio() -> f64 { 0.55 }
fn default_chaos_tighten_strength() -> f64 { 0.40 }
fn default_max_stagnant_hold_mins() -> f64 { 180.0 }
fn default_base_sl_atr() -> f64 { 2.0 }
fn default_false() -> bool { false }
fn default_base_cooldown_bars() -> usize { 15 }
fn default_max_cooldown_cap_bars() -> usize { 45 }
fn default_be_tolerance_cooldown_bars() -> usize { 3 }

use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 2.5: CẤU HÌNH CỔNG GÁC CHẾ ĐỘ THỊ TRƯỜNG & PHÒNG THỦ (GATEKEEPER / MACRO REGIME CONFIG)
/// ============================================================================
/// Gom toàn bộ tham số sở hữu đúng bởi Tầng Gatekeeper (`G1_ER_Slope` + 3-State Dwell Hysteresis):
/// - 2 gen phân loại hướng vĩ mô chuẩn hóa theo giờ vật lý: `ema_slow_hours` (`12..72h`), `ema_fast_ratio` (`0.25..0.60`).
/// - 3 gen phân loại 3 chế độ `Trending / RangeBound / Neutral`:
///   - `min_trending_er` (`0.10..0.35`, step `0.02`, default `0.20`)
///   - `min_dir_force` (`0.20..0.90`, step `0.05`, default `0.45` trên trục raw `slope_norm = (ef - es) / atr`)
///   - `range_threshold_ratio` (`0.45..0.80`, step `0.05`, default `0.60`)
/// - 2 gen DNA phòng thủ Gatekeeper: `chaos_veto_threshold`, `min_natr_friction_mult`.
/// - `max_trending_chop` và `trend_hysteresis_pct` gắn `#[dna(skip)]` giữ tương thích ngược JSON.
/// - 1 bất biến an toàn Hysteresis: `chaos_hysteresis_delta`.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct MacroRegimeConfig {
    /// Tỷ lệ EMA nhanh / EMA chậm trên `macro_timeframe` (`0.25..0.60`, trực giao 100% với `ema_slow_hours`)
    #[dna(min = 0.25, max = 0.60)]
    #[serde(default = "default_ema_fast_ratio")]
    pub ema_fast_ratio: f64,

    /// Tầm nhìn EMA chậm theo giờ vật lý trên `macro_timeframe` (`12.0..72.0` giờ; triệt tiêu độ trễ 8-10 ngày ở `4h`)
    #[dna(min = 12.0, max = 72.0)]
    #[serde(default = "default_ema_slow_hours", alias = "ema_slow_period")]
    pub ema_slow_hours: f64,

    /// Ngưỡng Choppiness Index cũ (đã thay bằng `G1_ER_Slope`, gắn `#[dna(skip)]` giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_max_trending_chop")]
    pub max_trending_chop: f64,

    /// 🧭 Ngưỡng Efficiency Ratio có dấu tối thiểu (`|ER|`) để xác nhận xu hướng (`0.10..0.35`, step `0.02`)
    #[dna(min = 0.10, max = 0.35, step = 0.02)]
    #[serde(default = "default_min_trending_er")]
    pub min_trending_er: f64,

    /// 🧭 Ngưỡng lực định hướng chuẩn hóa tối thiểu `|(ef - es) / atr_macro|` để xác nhận xu hướng (`0.20..0.90`, step `0.05`)
    #[dna(min = 0.20, max = 0.90, step = 0.05)]
    #[serde(default = "default_min_dir_force", alias = "min_trending_slope_atr", alias = "slope_trend_min")]
    pub min_dir_force: f64,

    /// 📦 Tỷ lệ co biên xác định `RangeBound` (`er_r = ratio * min_trending_er`, `sl_r = ratio * min_dir_force`, `0.45..0.80`, step `0.05`)
    #[dna(min = 0.45, max = 0.80, step = 0.05)]
    #[serde(default = "default_range_threshold_ratio")]
    pub range_threshold_ratio: f64,

    /// Đệm Hysteresis giữ pha `Trending` cũ (`#[dna(skip)]`, giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_trend_hysteresis_pct")]
    pub trend_hysteresis_pct: f64,

    /// 🌪️ NGƯỠNG CẮT CẦU DAO BÃO HỖN LOẠN VI MÔ (0.25 -> 0.95, float thực `step = None`)
    /// [H-V3-23]: Dời ownership từ `ArbiterConfig` về đúng Gatekeeper.
    #[dna(min = 0.25, max = 0.95)]
    #[serde(default = "default_chaos_veto_threshold")]
    pub chaos_veto_threshold: f64,

    /// 📉 BỘI SỐ SÀN KINH TẾ VĨ MÔ TRÊN CHI PHÍ MA SÁT HIỆU DỤNG (1.00 -> 15.0, float thực `step = None`)
    /// Required_Min_NATR = effective_friction * min_natr_friction_mult * 100.0 (so với NATR trên `macro_timeframe`).
    /// [H-V3-23]: Dời ownership từ `ArbiterConfig` về đúng Gatekeeper.
    #[dna(min = 1.00, max = 15.0)]
    #[serde(default = "default_min_natr_friction_mult")]
    pub min_natr_friction_mult: f64,

    /// 🛡️ BIÊN ĐỘ HỒI PHỤC AN TOÀN HYSTERESIS (Bất biến mặc định 0.10, Non-DNA)
    #[serde(default = "default_chaos_hysteresis_delta")]
    pub chaos_hysteresis_delta: f64,
}

/// Alias ngữ nghĩa cho tầng Gatekeeper
pub type GatekeeperConfig = MacroRegimeConfig;

impl MacroRegimeConfig {
    /// Quy đổi tầm nhìn giờ vật lý `(ema_slow_hours, ema_fast_ratio)` sang số nến trên `macro_tf`
    /// (đảm bảo bất biến an toàn `2 <= ema_fast <= ema_slow - 2` và `4 <= ema_slow <= 288`).
    #[inline]
    pub fn resolve_ema_bar_periods(&self, macro_tf: ferro_trade::data::Timeframe) -> (usize, usize) {
        let macro_mins = (macro_tf.to_seconds() as f64 / 60.0).max(1.0);
        let slow_h = if self.ema_slow_hours.is_finite() {
            self.ema_slow_hours.clamp(12.0, 72.0)
        } else {
            default_ema_slow_hours()
        };
        let ratio = if self.ema_fast_ratio.is_finite() {
            self.ema_fast_ratio.clamp(0.25, 0.60)
        } else {
            default_ema_fast_ratio()
        };
        let slow_bars = ((slow_h * 60.0) / macro_mins).round().clamp(4.0, 288.0) as usize;
        let max_fast = slow_bars.saturating_sub(2).max(2) as f64;
        let fast_bars = ((slow_h * ratio * 60.0) / macro_mins)
            .round()
            .clamp(2.0, max_fast) as usize;
        (fast_bars.max(2), slow_bars.max(fast_bars + 2))
    }
}

impl Default for MacroRegimeConfig {
    fn default() -> Self {
        Self {
            ema_fast_ratio: default_ema_fast_ratio(),
            ema_slow_hours: default_ema_slow_hours(),
            max_trending_chop: default_max_trending_chop(),
            min_trending_er: default_min_trending_er(),
            min_dir_force: default_min_dir_force(),
            range_threshold_ratio: default_range_threshold_ratio(),
            trend_hysteresis_pct: default_trend_hysteresis_pct(),
            chaos_veto_threshold: default_chaos_veto_threshold(),
            min_natr_friction_mult: default_min_natr_friction_mult(),
            chaos_hysteresis_delta: default_chaos_hysteresis_delta(),
        }
    }
}

fn default_ema_fast_ratio() -> f64 { 0.40 }
fn default_ema_slow_hours() -> f64 { 24.0 }
fn default_max_trending_chop() -> f64 { 60.0 }
fn default_min_trending_er() -> f64 { 0.20 }
fn default_min_dir_force() -> f64 { 0.45 }
fn default_range_threshold_ratio() -> f64 { 0.60 }
fn default_trend_hysteresis_pct() -> f64 { 0.15 }
fn default_chaos_veto_threshold() -> f64 { 0.78 }
fn default_min_natr_friction_mult() -> f64 { 1.25 }
fn default_chaos_hysteresis_delta() -> f64 { 0.10 }

/// ============================================================================
/// PHẦN 2.6: CẦU DAO KHẨN CẤP FLASH CRASH & LIQUIDITY VACUUM (CIRCUIT BREAKER CONFIG)
/// ============================================================================
/// [PA T1 — Soft-Lock, H-V3-07]: Tạm ngắt khỏi không gian DNA (`#[dna(skip)]` tại `HeliosConfigV3`)
/// vì OHLCV thuần không thể phân biệt sạch Flash Crash với Breakout / Climax / Gap Chứng khoán.
/// Giữ lại struct vỏ để tương thích ngược DB/JSON cũ & đón khiên Live Microstructure `[FUTURE-LIVE-01]`.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct FlashCrashBreakerConfig {
    /// ⚡ Ngưỡng sốc động học giá theo bội số ATR sạch trước sự kiện (3.50 -> 10.00, step 0.25 -> 27 nấc)
    #[dna(min = 3.50, max = 10.00, step = 0.25)]
    #[serde(default = "default_shock_atr_threshold", alias = "vacuum_atr_threshold")]
    pub shock_atr_threshold: f64,

    /// ⚡ Số nến cơ sở đóng băng khẩn cấp phong tỏa mở vị thế mới (10 -> 40 nến, step 2 -> 16 nấc)
    #[dna(min = 10.0, max = 40.0, step = 2.0)]
    #[serde(default = "default_shock_freeze_bars", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub freeze_bars: usize,
}

impl Default for FlashCrashBreakerConfig {
    fn default() -> Self {
        Self {
            shock_atr_threshold: default_shock_atr_threshold(),
            freeze_bars: default_shock_freeze_bars(),
        }
    }
}

fn default_shock_atr_threshold() -> f64 { 4.0 }
fn default_shock_freeze_bars() -> usize { 20 }

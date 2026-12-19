use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 2.5: CẤU HÌNH CỔNG GÁC CHẾ ĐỘ THỊ TRƯỜNG & PHÒNG THỦ (GATEKEEPER / MACRO REGIME CONFIG)
/// ============================================================================
/// Gom toàn bộ tham số sở hữu đúng bởi Tầng Gatekeeper V2.1 (`PA_A_FastEscape + D5_ExpER_Hyst`, 8 gen trực giao):
/// - `horizon_hours` (`8..28`, step `4`), `trend_score_min` (`0.35..0.75`, step `0.05`),
///   `range_score_min` (`0.35..0.75`, step `0.05`), `dwell_hours` (`0.5..4.0`, step `0.5`),
///   `escape_er_min` (`0.20..0.65`, step `0.05`), `dir_deadband` (`0.04..0.52`, step `0.06`).
/// - 2 gen cầu dao sinh tồn: `chaos_veto_threshold`, `min_natr_friction_mult`.
/// - Các trường cũ (`ema_fast_ratio`, `ema_slow_hours`, `min_trending_er`, `min_dir_force`,
///   `range_threshold_ratio`, `max_trending_chop`, `trend_hysteresis_pct`, `horizon_blocks`) gắn `#[dna(skip)]`
///   để tương thích ngược DB/JSON và giữ cầu nối `EMA` tạm thời cho `MomentumIgnition` (Chặng B).
/// - 1 bất biến an toàn Hysteresis: `chaos_hysteresis_delta`.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct MacroRegimeConfig {
    /// [Cầu nối Chặng B / legacy] Tỷ lệ EMA nhanh / EMA chậm (`#[dna(skip)]`, default `0.40`)
    #[dna(skip)]
    #[serde(default = "default_ema_fast_ratio")]
    pub ema_fast_ratio: f64,

    /// [Cầu nối Chặng B / legacy] Tầm nhìn EMA chậm theo giờ (`#[dna(skip)]`, default `24.0`)
    #[dna(skip)]
    #[serde(default = "default_ema_slow_hours", alias = "ema_slow_period")]
    pub ema_slow_hours: f64,

    /// Ngưỡng Choppiness Index cũ (`#[dna(skip)]`, giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_max_trending_chop")]
    pub max_trending_chop: f64,

    /// [Legacy G1] Ngưỡng ER cũ (`#[dna(skip)]`, giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_min_trending_er")]
    pub min_trending_er: f64,

    /// [Legacy G1] Ngưỡng lực định hướng cũ (`#[dna(skip)]`, giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_min_dir_force", alias = "min_trending_slope_atr", alias = "slope_trend_min")]
    pub min_dir_force: f64,

    /// [Legacy G1] Tỷ lệ co biên `RangeBound` cũ (`#[dna(skip)]`, giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_range_threshold_ratio")]
    pub range_threshold_ratio: f64,

    /// Đệm Hysteresis giữ pha `Trending` cũ (`#[dna(skip)]`, giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_trend_hysteresis_pct")]
    pub trend_hysteresis_pct: f64,

    /// [Legacy V2] Số khối `macro_timeframe` cũ (`#[dna(skip)]`, giữ tương thích ngược JSON)
    #[dna(skip)]
    #[serde(default = "default_horizon_blocks", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub horizon_blocks: usize,

    /// 🧭 Tầm nhìn vĩ mô vật lý độc lập hoàn toàn với `macro_timeframe` (`8..28h`, step `4h`, EXP 13F: 6/6 tài sản)
    #[dna(min = 8.0, max = 28.0, step = 4.0)]
    #[serde(default = "default_horizon_hours", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub horizon_hours: usize,

    /// 🧭 Ngưỡng điểm mềm `Soft2D` vào pha `Trending` (`0.35..0.75`, step `0.05`)
    #[dna(min = 0.35, max = 0.75, step = 0.05)]
    #[serde(default = "default_trend_score_min")]
    pub trend_score_min: f64,

    /// 📦 Ngưỡng điểm mềm `Choppiness` vào pha `RangeBound` (`0.35..0.75`, step `0.05`)
    #[dna(min = 0.35, max = 0.75, step = 0.05)]
    #[serde(default = "default_range_score_min")]
    pub range_score_min: f64,

    /// ⏱️ Sàn giữ pha chống mã vạch theo giờ vật lý (`0.5..4.0`, step `0.5`)
    #[dna(min = 0.5, max = 4.0, step = 0.5)]
    #[serde(default = "default_dwell_hours")]
    pub dwell_hours: f64,

    /// 🚨 Ngưỡng `|ExpER|` mở cửa thoát khẩn `Fast Escape Valve` khi phá vỡ biên hộp (`0.20..0.65`, step `0.05`)
    #[dna(min = 0.20, max = 0.65, step = 0.05)]
    #[serde(default = "default_escape_er_min")]
    pub escape_er_min: f64,

    /// ↕️ Dải trễ `Schmitt Hysteresis` cho hướng độc lập `D5_ExpER_Hyst` (`0.04..0.52`, step `0.06`, phủ `P10..P95`)
    #[dna(min = 0.04, max = 0.52, step = 0.06)]
    #[serde(default = "default_dir_deadband")]
    pub dir_deadband: f64,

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
    /// Quy đổi tầm nhìn giờ vật lý `horizon_hours` (`8..28h`) sang `(h_mins, block_mins)` độc lập 100% với `macro_timeframe`.
    /// Cỡ gạch nội bộ `block_mins = (h_mins / 12).clamp(15, 60)` đảm bảo luôn có `12..28` viên gạch đều đặn.
    #[inline]
    pub fn resolve_gk_horizon_mins(&self) -> (usize, usize) {
        let h_hours = self.horizon_hours.clamp(8, 28);
        let h_mins = h_hours * 60;
        let block_mins = (h_mins / 12).clamp(15, 60);
        (h_mins, block_mins)
    }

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
            horizon_blocks: default_horizon_blocks(),
            horizon_hours: default_horizon_hours(),
            trend_score_min: default_trend_score_min(),
            range_score_min: default_range_score_min(),
            dwell_hours: default_dwell_hours(),
            escape_er_min: default_escape_er_min(),
            dir_deadband: default_dir_deadband(),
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
fn default_horizon_blocks() -> usize { 10 }
fn default_horizon_hours() -> usize { 16 }
fn default_trend_score_min() -> f64 { 0.50 }
fn default_range_score_min() -> f64 { 0.50 }
fn default_dwell_hours() -> f64 { 1.5 }
fn default_escape_er_min() -> f64 { 0.35 }
fn default_dir_deadband() -> f64 { 0.16 }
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

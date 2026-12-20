use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 2.5: CẤU HÌNH CỔNG GÁC CHẾ ĐỘ THỊ TRƯỜNG & PHÒNG THỦ (GATEKEEPER / MACRO REGIME CONFIG)
/// ============================================================================
/// Gom toàn bộ tham số sở hữu đúng bởi Tầng Gatekeeper V3 (`DualER` 2-State + `SuperTrend` 1-Stream, 7 gen trực giao):
/// - `horizon_hours` (`4..28`, step `4`), `trend_er_min` (`0.10..0.50`, step `0.05`), `dwell_hours` (`0.0..4.0`, step `0.5`).
/// - `dir_block_tf` (`15m, 30m, 1h, 2h`), `dir_atr_mult` (`1.5..4.5`, step `0.5`).
/// - 2 gen cầu dao sinh tồn: `chaos_veto_threshold`, `min_natr_friction_mult`.
/// - Các trường V2.2/G1/legacy cũ gắn `#[dna(skip)]` để tương thích ngược DB/JSON.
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

    /// 🧭 [V3] Tầm nhìn vĩ mô vật lý độc lập với `macro_timeframe` (`4..28h`, step `4h`, fast = `H/4 >= 1h`)
    #[dna(min = 4.0, max = 28.0, step = 4.0)]
    #[serde(default = "default_horizon_hours", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub horizon_hours: usize,

    /// 🧭 [V3] Ngưỡng `|ER|` vào pha `Trending` của `DualER(H, H/4)` (`0.10..0.50`, step `0.05`, khớp Crypto & Forex `EXP 14D`)
    #[dna(min = 0.10, max = 0.50, step = 0.05)]
    #[serde(default = "default_trend_er_min")]
    pub trend_er_min: f64,

    /// 🧭 [V2.2 legacy] Ngưỡng điểm mềm `Soft2D` cũ (`#[dna(skip)]`, giữ tương thích JSON)
    #[dna(skip)]
    #[serde(default = "default_trend_score_min")]
    pub trend_score_min: f64,

    /// 📦 [V2.2 legacy] Ngưỡng điểm mềm `Choppiness` cũ (`#[dna(skip)]`, giữ tương thích JSON)
    #[dna(skip)]
    #[serde(default = "default_range_score_min")]
    pub range_score_min: f64,

    /// ⏱️ [V3] Sàn giữ pha đối xứng chống mã vạch theo giờ vật lý (`0.0..4.0`, step `0.5`, `0.0 => NoDwell 1 bar`)
    #[dna(min = 0.0, max = 4.0, step = 0.5)]
    #[serde(default = "default_dwell_hours")]
    pub dwell_hours: f64,

    /// ↕️ [V3] Khung nến đóng 1 luồng cho trục hướng `SuperTrend` (`15m, 30m, 1h, 2h`, không trộn phase)
    #[dna(subset = "15m, 30m, 1h, 2h")]
    #[serde(default = "default_dir_block_tf")]
    pub dir_block_tf: ferro_trade::data::Timeframe,

    /// ↕️ [V3] Hệ số nhân ATR cho trục hướng `SuperTrend` (`1.5..4.5`, step `0.5`, 7 nấc có nghĩa)
    #[dna(min = 1.5, max = 4.5, step = 0.5)]
    #[serde(default = "default_dir_atr_mult")]
    pub dir_atr_mult: f64,

    /// 🚨 [V2.2 legacy] Ngưỡng `Fast Escape` cũ (`#[dna(skip)]`, giữ tương thích JSON)
    #[dna(skip)]
    #[serde(default = "default_escape_er_min")]
    pub escape_er_min: f64,

    /// ↕️ [V2.2 legacy] Dải trễ `Schmitt` cũ (`#[dna(skip)]`, giữ tương thích JSON)
    #[dna(skip)]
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
    /// Quy đổi tầm nhìn giờ vật lý `horizon_hours` (`4..28h`) sang `(h_mins, block_mins)` độc lập 100% với `macro_timeframe`.
    #[inline]
    pub fn resolve_gk_horizon_mins(&self) -> (usize, usize) {
        let h_hours = self.horizon_hours.clamp(4, 28);
        let h_mins = h_hours * 60;
        let block_mins = (h_mins / 12).clamp(15, 60);
        (h_mins, block_mins)
    }

    /// [V3] Quy đổi `horizon_hours` (`4..28h`) sang cặp cửa sổ `(slow_mins, fast_mins)` với `fast = (H/4).max(60m)`.
    #[inline]
    pub fn resolve_gk_dual_er_mins(&self) -> (usize, usize) {
        let h_hours = self.horizon_hours.clamp(4, 28);
        let slow_mins = h_hours * 60;
        let fast_mins = (slow_mins / 4).max(60);
        (slow_mins, fast_mins)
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
            trend_er_min: default_trend_er_min(),
            trend_score_min: default_trend_score_min(),
            range_score_min: default_range_score_min(),
            dwell_hours: default_dwell_hours(),
            dir_block_tf: default_dir_block_tf(),
            dir_atr_mult: default_dir_atr_mult(),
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
fn default_horizon_hours() -> usize { 12 }
fn default_trend_er_min() -> f64 { 0.25 }
fn default_trend_score_min() -> f64 { 0.50 }
fn default_range_score_min() -> f64 { 0.50 }
fn default_dwell_hours() -> f64 { 1.0 }
fn default_dir_block_tf() -> ferro_trade::data::Timeframe { ferro_trade::data::Timeframe::T15m }
fn default_dir_atr_mult() -> f64 { 2.5 }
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

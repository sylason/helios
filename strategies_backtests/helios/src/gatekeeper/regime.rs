// strategies_backtests/helios/src/gatekeeper/regime.rs

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::MacroRegimeConfig;
use crate::types::{GateVetoReason, MarketRegime, TrendDirection};

/// Đọc và kiểm định lực định hướng ròng `directional_force ∈ [-1.0, +1.0]` tại bar `i` (DRY giữa `Gatekeeper` & `regime`):
/// - Nếu `matrix.directional_force` có phần tử: đọc trực tiếp tại `i` (thiếu/NaN -> `None` => `DataAnomaly`).
/// - Nếu `matrix.directional_force` rỗng nhưng `trend_slope`/`trend_atr` có dữ liệu: tính trực tiếp `tanh(slope / atr)`
///   (thiếu/NaN/`atr < 0` -> `None` => `DataAnomaly`).
/// - Chỉ fallback `Some(0.0)` khi cả 3 mảng đều rỗng trong mock unit test tối giản.
#[inline]
pub fn resolve_directional_force(
    i: usize,
    sensors: &HeliosSensors,
    matrix: &MarketMatrixV3,
) -> Option<f64> {
    if !matrix.directional_force.is_empty() {
        let force = matrix.directional_force.get(i).copied()?;
        if force.is_finite() {
            Some(force)
        } else {
            None
        }
    } else if !sensors.trend_slope.is_empty() || !sensors.trend_atr.is_empty() {
        let slope = sensors.trend_slope.get(i).copied()?;
        let atr = sensors.trend_atr.get(i).copied()?;
        let force = crate::matrix::regime::compute_directional_force_point(slope, atr);
        if force.is_finite() {
            Some(force)
        } else {
            None
        }
    } else {
        Some(0.0)
    }
}

/// Trạng thái máy hữu hạn 3 vùng (`Trending` / `RangeBound` / `Neutral`) kèm bộ đếm giữ pha `dwell_bars`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DwellRegimeState {
    pub regime: MarketRegime,
    pub dwell_bars: usize,
}

impl Default for DwellRegimeState {
    fn default() -> Self {
        Self {
            regime: MarketRegime::Neutral,
            dwell_bars: 0,
        }
    }
}

/// Trạng thái trễ `Schmitt Hysteresis` cho hướng độc lập `D5_ExpER_Hyst` (`Bullish` / `Bearish` / `Neutral`).
/// Hoạt động xuyên suốt trên CẢ `Trending` lẫn `RangeBound`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectionHystState {
    pub dir: TrendDirection,
    pub dwell_bars: usize,
}

impl Default for DirectionHystState {
    fn default() -> Self {
        Self {
            dir: TrendDirection::Neutral,
            dwell_bars: 0,
        }
    }
}

impl DirectionHystState {
    /// Cập nhật hướng độc lập `D5_ExpER_Hyst` từ `exp_er ∈ [-1, +1]`.
    /// Nếu `exp_er` không hữu hạn (`NaN`/`±Inf`), bảo toàn nguyên trạng `self.dir` cũ.
    #[inline]
    pub fn update(&mut self, exp_er: f64, deadband_raw: f64, min_dwell_bars: usize) -> TrendDirection {
        if !exp_er.is_finite() {
            return self.dir;
        }
        let db = if deadband_raw.is_finite() {
            deadband_raw.clamp(0.01, 0.80)
        } else {
            0.16
        };
        let md = min_dwell_bars.max(1);
        self.dwell_bars = self.dwell_bars.saturating_add(1);

        match self.dir {
            TrendDirection::Neutral => {
                if exp_er >= db {
                    self.dir = TrendDirection::Bullish;
                    self.dwell_bars = 0;
                } else if exp_er <= -db {
                    self.dir = TrendDirection::Bearish;
                    self.dwell_bars = 0;
                } else if exp_er >= 0.0 {
                    self.dir = TrendDirection::Bullish;
                    self.dwell_bars = 0;
                } else {
                    self.dir = TrendDirection::Bearish;
                    self.dwell_bars = 0;
                }
            }
            TrendDirection::Bullish => {
                if self.dwell_bars >= md && exp_er <= -db {
                    self.dir = TrendDirection::Bearish;
                    self.dwell_bars = 0;
                }
            }
            TrendDirection::Bearish => {
                if self.dwell_bars >= md && exp_er >= db {
                    self.dir = TrendDirection::Bullish;
                    self.dwell_bars = 0;
                }
            }
        }
        self.dir
    }
}

/// [V3] Phân loại `DualER(H, H/4)` 2-State (`Trending` <-> `RangeBound`, **0 `NEUTRAL`**) + hướng độc lập `SuperTrend` 1-Stream.
/// - `fast_mult = 1.0`, `exit_ratio = 0.70` (đã ablation trên 6 thị trường `EXP 14D`).
/// - Trả `None` khi warmup chưa đủ (`NaN` hoặc `st_dir == 0`) để tầng `evaluate_bar` fail-closed về `DataAnomaly`.
/// - `dwell_hours == 0.0` truyền `min_dwell_bars = 1` (NoDwell thật).
#[inline]
pub fn classify_v3_dual_er_2state(
    er_slow: f64,
    er_fast: f64,
    st_dir: i8,
    cfg: &MacroRegimeConfig,
    state: &mut DwellRegimeState,
    min_dwell_bars: usize,
) -> Option<(MarketRegime, TrendDirection)> {
    const GK_DUAL_ER_EXIT_RATIO: f64 = 0.70;
    if !er_slow.is_finite() || !er_fast.is_finite() || (st_dir != 1 && st_dir != -1) {
        return None;
    }

    let t_min = if cfg.trend_er_min.is_finite() {
        cfg.trend_er_min.clamp(0.05, 0.90)
    } else {
        0.25
    };
    let exit_th = t_min * GK_DUAL_ER_EXIT_RATIO;
    let abs_s = er_slow.abs();
    let abs_f = er_fast.abs();

    let enter_trend = abs_s >= t_min || abs_f >= t_min;
    let exit_trend = abs_s < exit_th && abs_f < exit_th;
    let md = min_dwell_bars.max(1);

    // Khởi tạo trực tiếp vào `RangeBound` (0 `NEUTRAL`) ngay khi hết warmup
    if !matches!(state.regime, MarketRegime::Trending | MarketRegime::RangeBound) {
        state.regime = if enter_trend {
            MarketRegime::Trending
        } else {
            MarketRegime::RangeBound
        };
        state.dwell_bars = 0;
    } else {
        state.dwell_bars = state.dwell_bars.saturating_add(1);
        match state.regime {
            MarketRegime::Trending => {
                if state.dwell_bars >= md && exit_trend {
                    state.regime = MarketRegime::RangeBound;
                    state.dwell_bars = 0;
                }
            }
            MarketRegime::RangeBound => {
                if state.dwell_bars >= md && enter_trend {
                    state.regime = MarketRegime::Trending;
                    state.dwell_bars = 0;
                }
            }
            _ => {}
        }
    }

    let dir = if st_dir > 0 {
        TrendDirection::Bullish
    } else {
        TrendDirection::Bearish
    };
    Some((state.regime, dir))
}

/// Trạng thái liên hoàn `O(1)` cho `Gatekeeper V2` (`PA_A_FastEscape + D5_ExpER_Hyst`):
/// - `t_ema` / `r_ema`: làm mượt ngắn (`<= 60m`) trên 2 điểm mềm `Soft2D`.
/// - `regime_dwell`: máy trạng thái 3 vùng nền thuần (`Trending` / `RangeBound` / `Neutral`).
/// - `dir_hyst`: trục hướng độc lập `Bullish` / `Bearish` trên CẢ `Trending` lẫn `RangeBound`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SoftRegimeState {
    pub regime_dwell: DwellRegimeState,
    pub dir_hyst: DirectionHystState,
    pub t_ema: Option<f64>,
    pub r_ema: Option<f64>,
}

/// Phân loại 2 trục trực giao `Gatekeeper V2` (`PA_A_FastEscape + D5_ExpER_Hyst`):
/// - Trục 1 (`Regime`): `Soft2D(ER, LinReg/ATR, Choppiness)` + làm mượt ngắn + `Fast Escape Valve`
///   (`esc_r` khi phá biên hộp kèm lực `|exp_er|`; `esc_t` khi trong hộp, lực tắt, và `r_raw >= range_score_min` —
///   đã khử số ma thuật `52.0` theo `DT-01`).
/// - Trục 2 (`Direction`): `D5_ExpER_Hyst` độc lập hoạt động trên CẢ `Trending` lẫn `RangeBound`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn classify_pa_a_fast_escape_with_dir(
    close: f64,
    chop: f64,
    er_mac: f64,
    exp_er: f64,
    slope_tot: f64,
    atr_mac: f64,
    box_hi: f64,
    box_lo: f64,
    cfg: &MacroRegimeConfig,
    state: &mut SoftRegimeState,
    smooth_alpha: f64,
    min_dwell_bars: usize,
) -> (MarketRegime, TrendDirection) {
    if !(close.is_finite()
        && chop.is_finite()
        && er_mac.is_finite()
        && exp_er.is_finite()
        && slope_tot.is_finite()
        && atr_mac.is_finite()
        && atr_mac >= 0.0
        && box_hi.is_finite()
        && box_lo.is_finite()
        && box_hi >= box_lo)
    {
        // Bảo toàn nguyên trạng hysteresis cũ khi gặp NaN (Fail-Closed ở evaluate_bar)
        return (state.regime_dwell.regime, state.dir_hyst.dir);
    }

    let slope_atr = if atr_mac > 1e-12 { slope_tot / atr_mac } else { 0.0 };
    let s_er = (er_mac.abs() / 0.50).clamp(0.0, 1.0);
    let s_sl = (slope_atr.abs() / 3.00).clamp(0.0, 1.0);
    let s_ct = ((60.0 - chop) / 30.0).clamp(0.0, 1.0);
    let s_cr = ((chop - 35.0) / 30.0).clamp(0.0, 1.0);

    let t_raw = 0.40 * s_er + 0.35 * s_sl + 0.25 * s_ct;
    let r_raw = s_cr;

    let alpha = if smooth_alpha.is_finite() {
        smooth_alpha.clamp(0.01, 1.0)
    } else {
        0.25
    };
    let t_sc = match state.t_ema {
        Some(prev) => prev + alpha * (t_raw - prev),
        None => t_raw,
    };
    let r_sc = match state.r_ema {
        Some(prev) => prev + alpha * (r_raw - prev),
        None => r_raw,
    };
    state.t_ema = Some(t_sc);
    state.r_ema = Some(r_sc);

    let t_min = if cfg.trend_score_min.is_finite() {
        cfg.trend_score_min.clamp(0.10, 0.95)
    } else {
        0.50
    };
    let r_min = if cfg.range_score_min.is_finite() {
        cfg.range_score_min.clamp(0.10, 0.95)
    } else {
        0.50
    };
    let esc_er = if cfg.escape_er_min.is_finite() {
        cfg.escape_er_min.clamp(0.05, 0.95)
    } else {
        0.35
    };

    let enter_trend = t_sc >= t_min && t_sc > r_sc + 0.05;
    let exit_trend = t_sc < t_min * 0.72 || r_sc > t_sc;
    let enter_range = r_sc >= r_min && r_sc > t_sc + 0.05;
    let exit_range = r_sc < r_min * 0.72 || t_sc > r_sc;

    let brk = close > box_hi || close < box_lo;
    let esc_from_range = brk && exp_er.abs() >= esc_er * 0.85;
    // [DT-01]: Thay `chop >= 52.0` hardcode bằng `r_raw >= r_min` đồng bộ 100% với DNA `range_score_min`
    let esc_from_trend = !brk && exp_er.abs() <= esc_er * 0.30 && r_raw >= r_min;

    let md = min_dwell_bars.max(1);
    state.regime_dwell.dwell_bars = state.regime_dwell.dwell_bars.saturating_add(1);

    match state.regime_dwell.regime {
        MarketRegime::Trending => {
            if esc_from_trend || (state.regime_dwell.dwell_bars >= md && exit_trend) {
                state.regime_dwell.regime = if enter_range {
                    MarketRegime::RangeBound
                } else {
                    MarketRegime::Neutral
                };
                state.regime_dwell.dwell_bars = 0;
            }
        }
        MarketRegime::RangeBound => {
            if esc_from_range || (state.regime_dwell.dwell_bars >= md && exit_range) {
                state.regime_dwell.regime = if enter_trend {
                    MarketRegime::Trending
                } else {
                    MarketRegime::Neutral
                };
                state.regime_dwell.dwell_bars = 0;
            }
        }
        _ => {
            if esc_from_range && enter_trend {
                state.regime_dwell.regime = MarketRegime::Trending;
                state.regime_dwell.dwell_bars = 0;
            } else if state.regime_dwell.dwell_bars >= md {
                if enter_trend && !enter_range {
                    state.regime_dwell.regime = MarketRegime::Trending;
                    state.regime_dwell.dwell_bars = 0;
                } else if enter_range && !enter_trend {
                    state.regime_dwell.regime = MarketRegime::RangeBound;
                    state.regime_dwell.dwell_bars = 0;
                }
            }
        }
    }

    // [DT-V22 / Probe 6 assets]: Tách `dir_hyst` khỏi `dwell_hours` của `Regime` (truyền `min_dwell = 1`),
    // vì `exp_er` + `Schmitt dir_deadband` đã đủ mượt để chống giật mà không gây trễ kép.
    let dir = state.dir_hyst.update(exp_er, cfg.dir_deadband, 1);
    (state.regime_dwell.regime, dir)
}

/// Phân loại 3 chế độ `G1_ER_Slope` + `3-State Dwell Hysteresis` từ `er` (có dấu `[-1, +1]`) và `slope_norm = (ef - es) / atr_mac`:
/// - `Trending` entry: `same_sign && |er| >= min_trending_er && |slope_norm| >= min_dir_force`
/// - `Trending` exit: `!same_sign || |er| < 0.60 * min_trending_er || |slope_norm| < 0.50 * min_dir_force`
/// - `RangeBound` entry: `|er| <= er_r && |slope_norm| <= sl_r` với `er_r = ratio * min_er`, `sl_r = ratio * min_sl`
/// - `RangeBound` exit: `|er| > 1.40 * er_r || |slope_norm| > 1.35 * sl_r`
/// - Dải trung gian -> `MarketRegime::Neutral`.
/// - Cổng giữ tối thiểu `min_dwell_bars` chống lật pha liên tục.
/// - Nếu thiếu/NaN -> reset về `(MarketRegime::Neutral, TrendDirection::Neutral)`.
#[inline]
pub fn classify_g1_er_slope_from_slope_norm_with_dwell(
    er: f64,
    slope_norm: f64,
    cfg: &MacroRegimeConfig,
    state: &mut DwellRegimeState,
    min_dwell_bars: usize,
) -> (MarketRegime, TrendDirection) {
    if !er.is_finite() || !slope_norm.is_finite() {
        *state = DwellRegimeState::default();
        return (MarketRegime::Neutral, TrendDirection::Neutral);
    }

    let min_er = if cfg.min_trending_er.is_finite() {
        cfg.min_trending_er.clamp(0.01, 1.0)
    } else {
        0.20
    };
    let min_sl = if cfg.min_dir_force.is_finite() {
        cfg.min_dir_force.clamp(0.01, 5.0)
    } else {
        0.45
    };
    let ratio = if cfg.range_threshold_ratio.is_finite() {
        cfg.range_threshold_ratio.clamp(0.10, 0.95)
    } else {
        0.60
    };

    let er_r = ratio * min_er;
    let sl_r = ratio * min_sl;
    let same_sign = (er * slope_norm) > 0.0;
    let abs_er = er.abs();
    let abs_sl = slope_norm.abs();

    let enter_trend = same_sign && abs_er >= min_er && abs_sl >= min_sl;
    let exit_trend = !same_sign || abs_er < 0.60 * min_er || abs_sl < 0.50 * min_sl;
    let enter_range = abs_er <= er_r && abs_sl <= sl_r;
    let exit_range = abs_er > 1.40 * er_r || abs_sl > 1.35 * sl_r;

    let min_dwell = min_dwell_bars.max(1);
    state.dwell_bars = state.dwell_bars.saturating_add(1);

    match state.regime {
        MarketRegime::Trending => {
            if state.dwell_bars >= min_dwell && exit_trend {
                state.regime = if enter_range {
                    MarketRegime::RangeBound
                } else {
                    MarketRegime::Neutral
                };
                state.dwell_bars = 0;
            }
        }
        MarketRegime::RangeBound => {
            if state.dwell_bars >= min_dwell && exit_range {
                state.regime = if enter_trend {
                    MarketRegime::Trending
                } else {
                    MarketRegime::Neutral
                };
                state.dwell_bars = 0;
            }
        }
        _ => {
            if state.dwell_bars >= min_dwell {
                if enter_trend && !enter_range {
                    state.regime = MarketRegime::Trending;
                    state.dwell_bars = 0;
                } else if enter_range && !enter_trend {
                    state.regime = MarketRegime::RangeBound;
                    state.dwell_bars = 0;
                }
            }
        }
    }

    let trend_direction = if state.regime == MarketRegime::Trending {
        if slope_norm >= 0.0 {
            TrendDirection::Bullish
        } else {
            TrendDirection::Bearish
        }
    } else {
        TrendDirection::Neutral
    };

    (state.regime, trend_direction)
}

/// Wrapper trực tiếp từ `(er, ef, es, atr_mac)` cho `G1_ER_Slope` + `3-State Dwell Hysteresis`.
/// Nếu `atr_mac <= 0.0` hoặc có giá trị thiếu/NaN -> trả `(MarketRegime::Neutral, TrendDirection::Neutral)`.
#[inline]
pub fn classify_g1_er_slope_with_dwell(
    er: f64,
    ef: f64,
    es: f64,
    atr_mac: f64,
    cfg: &MacroRegimeConfig,
    state: &mut DwellRegimeState,
    min_dwell_bars: usize,
) -> (MarketRegime, TrendDirection) {
    if !er.is_finite() || !ef.is_finite() || !es.is_finite() || !atr_mac.is_finite() || atr_mac <= 0.0 {
        *state = DwellRegimeState::default();
        return (MarketRegime::Neutral, TrendDirection::Neutral);
    }
    let slope_norm = (ef - es) / atr_mac;
    classify_g1_er_slope_from_slope_norm_with_dwell(er, slope_norm, cfg, state, min_dwell_bars)
}

/// Phân loại chế độ thị trường vĩ mô khách quan (`G1_ER_Slope`: `Trending` / `RangeBound` / `Neutral`).
/// Wrapper không trạng thái (`min_dwell = 1`) dùng cho unit test đơn lẻ; chuỗi liên hoàn dùng `PrecomputedGateSeries` để giữ Dwell Hysteresis.
pub fn classify_macro_regime(
    tick: &TickContext,
    sensors: &HeliosSensors,
    matrix: &MarketMatrixV3,
    cfg: &MacroRegimeConfig,
    veto_reason: Option<GateVetoReason>,
) -> MarketRegime {
    if let Some(reason) = veto_reason {
        return match reason {
            GateVetoReason::FlashCrashFreeze => MarketRegime::TurbulentChaos,
            GateVetoReason::MacroFlatline => MarketRegime::VolatilityFlatline,
            GateVetoReason::ChaosWhipsaw => MarketRegime::TurbulentChaos,
            GateVetoReason::DataAnomaly => MarketRegime::DataAnomaly,
        };
    }

    let i = tick.i;
    let Some(er) = sensors.efficiency_ratio.get(i).copied().filter(|v| v.is_finite()) else {
        return MarketRegime::DataAnomaly;
    };

    let slope_norm = if !sensors.trend_slope.is_empty() || !sensors.trend_atr.is_empty() {
        let Some(atr) = sensors.trend_atr.get(i).copied().filter(|v| v.is_finite() && *v >= 0.0) else {
            return MarketRegime::DataAnomaly;
        };
        let slope = if !sensors.trend_slope.is_empty() {
            let Some(s) = sensors.trend_slope.get(i).copied().filter(|v| v.is_finite()) else {
                return MarketRegime::DataAnomaly;
            };
            s
        } else if let (Some(&ef), Some(&es)) = (sensors.ema_fast_macro.get(i), sensors.ema_slow_macro.get(i)) {
            if ef.is_finite() && es.is_finite() {
                ef - es
            } else {
                return MarketRegime::DataAnomaly;
            }
        } else {
            return MarketRegime::DataAnomaly;
        };
        if atr == 0.0 {
            return MarketRegime::Neutral;
        }
        slope / atr
    } else if !matrix.directional_force.is_empty() {
        let Some(df) = matrix.directional_force.get(i).copied().filter(|v| v.is_finite()) else {
            return MarketRegime::DataAnomaly;
        };
        df.clamp(-0.999_999, 0.999_999).atanh()
    } else {
        return MarketRegime::DataAnomaly;
    };

    let mut stateless = DwellRegimeState::default();
    let (regime, _) =
        classify_g1_er_slope_from_slope_norm_with_dwell(er, slope_norm, cfg, &mut stateless, 1);
    regime
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn test_g1_er_slope_3regime_hysteresis_and_dwell() {
        let mut cfg = MacroRegimeConfig::default();
        cfg.min_trending_er = 0.20;
        cfg.min_dir_force = 0.45;
        cfg.range_threshold_ratio = 0.60; // er_r = 0.12, sl_r = 0.27

        let mut state = DwellRegimeState::default();

        // 1. Opposite sign (er > 0, slope_norm < 0) -> Neutral dù biên độ lớn
        assert_eq!(
            classify_g1_er_slope_from_slope_norm_with_dwell(0.40, -0.60, &cfg, &mut state, 1),
            (MarketRegime::Neutral, TrendDirection::Neutral)
        );

        // 2. Entry Trending Bullish (er >= 0.20 && slope_norm >= 0.45 && same_sign)
        assert_eq!(
            classify_g1_er_slope_from_slope_norm_with_dwell(0.25, 0.50, &cfg, &mut state, 1),
            (MarketRegime::Trending, TrendDirection::Bullish)
        );
        // Hysteresis giữ Trending trong vùng [0.60*0.20=0.12 .. 0.20) & [0.50*0.45=0.225 .. 0.45)
        assert_eq!(
            classify_g1_er_slope_from_slope_norm_with_dwell(0.14, 0.25, &cfg, &mut state, 1),
            (MarketRegime::Trending, TrendDirection::Bullish)
        );
        // Rớt dưới 0.50*min_sl (0.22) nhưng chưa vào RangeBound (er = 0.14 > 0.12) -> Neutral
        assert_eq!(
            classify_g1_er_slope_from_slope_norm_with_dwell(0.14, 0.20, &cfg, &mut state, 1),
            (MarketRegime::Neutral, TrendDirection::Neutral)
        );

        // 3. Entry RangeBound (|er| <= 0.12 && |slope_norm| <= 0.27) & Range Hysteresis
        assert_eq!(
            classify_g1_er_slope_from_slope_norm_with_dwell(-0.10, 0.20, &cfg, &mut state, 1),
            (MarketRegime::RangeBound, TrendDirection::Neutral)
        );
        // Giữ RangeBound trong [0.12 .. 1.40*0.12=0.168] & [0.27 .. 1.35*0.27=0.3645]
        assert_eq!(
            classify_g1_er_slope_from_slope_norm_with_dwell(0.15, -0.32, &cfg, &mut state, 1),
            (MarketRegime::RangeBound, TrendDirection::Neutral)
        );
        // Vượt 1.35*sl_r (0.37 > 0.3645) -> thoát RangeBound về Neutral
        assert_eq!(
            classify_g1_er_slope_from_slope_norm_with_dwell(0.15, 0.37, &cfg, &mut state, 1),
            (MarketRegime::Neutral, TrendDirection::Neutral)
        );

        // 4. 3-State Dwell Lock (min_dwell_bars = 10): 9 nến đầu giữ Neutral, nến thứ 10 mới chuyển Trending Bearish
        let mut dwell_state = DwellRegimeState::default();
        for bar in 1..=9 {
            let (r, d) = classify_g1_er_slope_with_dwell(-0.30, 95.0, 100.0, 10.0, &cfg, &mut dwell_state, 10);
            assert_eq!((r, d), (MarketRegime::Neutral, TrendDirection::Neutral), "Bar {} chưa đủ dwell 10!", bar);
        }
        let (r10, d10) = classify_g1_er_slope_with_dwell(-0.30, 95.0, 100.0, 10.0, &cfg, &mut dwell_state, 10);
        assert_eq!((r10, d10), (MarketRegime::Trending, TrendDirection::Bearish));

        // 5. atr_mac <= 0.0 hoặc NaN -> trả về Neutral an toàn (không ép mở)
        assert_eq!(
            classify_g1_er_slope_with_dwell(0.30, 105.0, 100.0, 0.0, &cfg, &mut dwell_state, 1),
            (MarketRegime::Neutral, TrendDirection::Neutral)
        );
    }

    #[test]
    fn test_resolve_directional_force_from_slope_atr_and_fallback() {
        let mut sensors = HeliosSensors::default();
        let matrix = MarketMatrixV3::default();
        assert_eq!(resolve_directional_force(0, &sensors, &matrix), Some(0.0));

        sensors.trend_slope = Arc::new(vec![0.5, -1.0, 0.0]);
        sensors.trend_atr = Arc::new(vec![1.0, 1.0, 0.0]);
        let f0 = resolve_directional_force(0, &sensors, &matrix).unwrap();
        let f1 = resolve_directional_force(1, &sensors, &matrix).unwrap();
        let f2 = resolve_directional_force(2, &sensors, &matrix).unwrap();
        assert!((f0 - 0.5_f64.tanh()).abs() < 1e-12);
        assert!((f1 - (-1.0_f64).tanh()).abs() < 1e-12);
        assert_eq!(f2, 0.0);

        // Mismatched length -> None (DataAnomaly)
        sensors.trend_atr = Arc::new(vec![1.0]);
        assert_eq!(resolve_directional_force(1, &sensors, &matrix), None);
    }

    #[test]
    fn test_pa_a_fast_escape_and_range_direction_bias() {
        let mut cfg = MacroRegimeConfig::default();
        cfg.trend_score_min = 0.50;
        cfg.range_score_min = 0.50;
        cfg.escape_er_min = 0.35;
        cfg.dir_deadband = 0.16;

        let mut st = SoftRegimeState::default();

        // 1. Đi ngang trong hộp (`chop = 60`, `er = 0.05`, `exp_er = -0.20`, trong hộp `[95, 105]`):
        // Phải vào `RangeBound` NHƯNG vẫn trả `Bearish` độc lập (không còn ép `Neutral`!)
        for _ in 0..5 {
            let _ = classify_pa_a_fast_escape_with_dir(100.0, 60.0, 0.05, -0.20, 0.1, 2.0, 105.0, 95.0, &cfg, &mut st, 0.5, 5);
        }
        let (r_rg, d_rg) = classify_pa_a_fast_escape_with_dir(100.0, 60.0, 0.05, -0.20, 0.1, 2.0, 105.0, 95.0, &cfg, &mut st, 0.5, 5);
        assert_eq!(r_rg, MarketRegime::RangeBound);
        assert_eq!(d_rg, TrendDirection::Bearish);

        // 2. Fast Escape Valve: phá đáy hộp (`close = 90 < 95`) kèm lực mạnh (`exp_er = -0.50`)
        // Phải thoát NGAY khỏi `RangeBound` dù `dwell_bars == 0 < min_dwell = 20`!
        let (r_esc, d_esc) = classify_pa_a_fast_escape_with_dir(90.0, 58.0, -0.35, -0.50, -5.0, 2.0, 105.0, 95.0, &cfg, &mut st, 0.5, 20);
        assert_ne!(r_esc, MarketRegime::RangeBound, "Phải thoát khẩn khỏi RangeBound khi phá biên có lực!");
        assert_eq!(d_esc, TrendDirection::Bearish);

        // 3. NaN preservation: gặp NaN không được xóa trạng thái cũ
        let prev_state = st;
        let (r_nan, d_nan) = classify_pa_a_fast_escape_with_dir(f64::NAN, 60.0, 0.05, 0.2, 0.0, 2.0, 105.0, 95.0, &cfg, &mut st, 0.5, 5);
        assert_eq!(r_nan, prev_state.regime_dwell.regime);
        assert_eq!(d_nan, prev_state.dir_hyst.dir);
        assert_eq!(st.t_ema, prev_state.t_ema);
    }

    #[test]
    fn test_v3_dual_er_2state_no_neutral_and_st_dir_independence() {
        let mut cfg = MacroRegimeConfig::default();
        cfg.trend_er_min = 0.25;
        let mut st = DwellRegimeState::default();

        // Warmup invalid -> None (DataAnomaly ở evaluate_bar)
        assert_eq!(classify_v3_dual_er_2state(f64::NAN, 0.30, 1, &cfg, &mut st, 1), None);
        assert_eq!(classify_v3_dual_er_2state(0.10, 0.10, 0, &cfg, &mut st, 1), None);

        // First valid bar in low ER -> RangeBound with independent Bearish dir (0 Neutral!)
        assert_eq!(
            classify_v3_dual_er_2state(0.10, 0.12, -1, &cfg, &mut st, 1),
            Some((MarketRegime::RangeBound, TrendDirection::Bearish))
        );

        // Dwell=3 blocks early flip on bar 1 & 2, switches on bar 3
        assert_eq!(
            classify_v3_dual_er_2state(0.10, 0.30, 1, &cfg, &mut st, 3),
            Some((MarketRegime::RangeBound, TrendDirection::Bullish))
        );
        assert_eq!(
            classify_v3_dual_er_2state(0.10, 0.30, 1, &cfg, &mut st, 3),
            Some((MarketRegime::RangeBound, TrendDirection::Bullish))
        );
        assert_eq!(
            classify_v3_dual_er_2state(0.10, 0.30, 1, &cfg, &mut st, 3),
            Some((MarketRegime::Trending, TrendDirection::Bullish))
        );

        // Hysteresis holds Trending while 0.175 <= |er| < 0.25; exits below 0.175 when dwell=1 (NoDwell)
        assert_eq!(
            classify_v3_dual_er_2state(0.20, 0.10, -1, &cfg, &mut st, 1),
            Some((MarketRegime::Trending, TrendDirection::Bearish))
        );
        assert_eq!(
            classify_v3_dual_er_2state(0.15, 0.12, -1, &cfg, &mut st, 1),
            Some((MarketRegime::RangeBound, TrendDirection::Bearish))
        );
    }
}

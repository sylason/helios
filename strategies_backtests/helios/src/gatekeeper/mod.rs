// strategies_backtests/helios/src/gatekeeper/mod.rs

pub mod floor;
pub mod shock;
pub mod chaos;
pub mod regime;

use ferro_trade::data::RawDataCache;
use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::HeliosConfigV3;

pub use crate::types::{GateVetoReason, MarketRegime, TrendDirection};
pub use chaos::ChaosTracker;

/// Kết quả thẩm định trạng thái thị trường của Gatekeeper (`1C-Final`)
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GateEvaluation {
    /// 🏛️ Chế độ thị trường vĩ mô được phân loại khách quan
    pub regime: MarketRegime,
    /// 🧭 Hướng xu hướng vĩ mô (`Bullish` nếu `directional_force > 0.0`, `Bearish` nếu `< 0.0`,
    /// và `TrendDirection::Neutral` bất cứ khi nào `regime != MarketRegime::Trending`).
    pub trend_direction: crate::types::market::TrendDirection,
    /// Cho phép Arbiter tiếp tục quét tín hiệu hay không (`false` với 4 safety veto)
    pub passed: bool,
    /// Lý do phủ quyết (nếu passed == false)
    pub veto_reason: Option<GateVetoReason>,
    /// Giá trị Chaos Index hiện tại (vi mô `MicroChaos`)
    pub current_chaos: f64,
    /// Giá trị NATR đo đạc thực tế của thị trường (%) trên `macro_timeframe` Rolling
    pub market_natr_pct: f64,
    /// Trạng thái khóa trễ Chaos Hysteresis có đang hoạt động hay không
    pub is_hysteresis_active: bool,
    /// ⚡ Trạng thái đóng băng khẩn cấp do sốc Flash Crash / Liquidity Vacuum
    pub is_shock_freeze_active: bool,
    /// 📉 Ngưỡng NATR vĩ mô tối thiểu yêu cầu (%) = fee_floor_pct + min_alpha_pct
    pub required_min_natr_pct: f64,
    /// 💰 Sàn chi phí ma sát 2 chiều hiệu dụng (%) = RiskManager::effective_friction * 100.0
    pub fee_floor_pct: f64,
    /// 🧬 Ngưỡng Alpha bù đắp từ DNA (%)
    pub min_alpha_pct: f64,
    /// 🌪️ Ngưỡng cắt bão Chaos
    pub chaos_threshold: f64,
    /// ↕️ [V3] Mức giá đường chặn `SuperTrend` thật (đã cộng bù `cum_shift` về giá gốc, `NAN` khi warmup/legacy)
    pub dir_line: f64,
}

/// Quy đổi số phút sang số thanh nến trên khung dữ liệu gốc (`base_ms`),
/// đồng bộ 1:1 với `InitContext::rolling_bars_for_minutes` (`>= 2`).
#[inline]
pub fn rolling_bars_for_minutes_from_base_ms(base_ms: i64, minutes: usize) -> usize {
    let base_ms = base_ms.max(1) as u128;
    let h_ms = (minutes as i64).saturating_mul(60_000).max(0) as u128;
    let bars = (h_ms + base_ms / 2) / base_ms;
    (bars as usize).max(2)
}

/// Bộ theo dõi trạng thái liên hoàn `O(1)` cho 3 cơ chế Hysteresis của Gatekeeper V2 (`PA_A_FastEscape + D5_ExpER_Hyst`):
/// 1. `flatline_active`: `MacroFlatline` với đệm phục hồi `+10%`.
/// 2. `chaos_tracker`: `ChaosWhipsaw` Schmitt Trigger (`t_enter`, `t_exit = t_enter - delta`).
/// 3. `regime_v2`: Điểm mềm `Soft2D`, `Fast Escape Valve`, Dwell theo giờ vật lý, và hướng độc lập `Bull/Bear`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateStateTracker {
    pub flatline_active: bool,
    pub chaos_tracker: ChaosTracker,
    pub regime_dwell: regime::DwellRegimeState,
    pub regime_v2: regime::SoftRegimeState,
}

impl Default for GateStateTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl GateStateTracker {
    #[inline]
    pub const fn new() -> Self {
        Self {
            flatline_active: false,
            chaos_tracker: ChaosTracker::new(),
            regime_dwell: regime::DwellRegimeState {
                regime: MarketRegime::Neutral,
                dwell_bars: 0,
            },
            regime_v2: regime::SoftRegimeState {
                regime_dwell: regime::DwellRegimeState {
                    regime: MarketRegime::Neutral,
                    dwell_bars: 0,
                },
                dir_hyst: regime::DirectionHystState {
                    dir: TrendDirection::Neutral,
                    dwell_bars: 0,
                },
                t_ema: None,
                r_ema: None,
            },
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.flatline_active = false;
        self.chaos_tracker.reset();
        self.regime_dwell = regime::DwellRegimeState::default();
        self.regime_v2 = regime::SoftRegimeState::default();
    }

    #[inline]
    fn update_flatline(
        &mut self,
        market_natr_pct: f64,
        required_min_natr_pct: f64,
    ) -> Option<GateVetoReason> {
        if !market_natr_pct.is_finite()
            || market_natr_pct < 0.0
            || !required_min_natr_pct.is_finite()
            || required_min_natr_pct < 0.0
        {
            return Some(GateVetoReason::DataAnomaly);
        }

        if !self.flatline_active {
            if let Some(veto) = floor::check_economic_floor(market_natr_pct, required_min_natr_pct) {
                if veto == GateVetoReason::MacroFlatline {
                    self.flatline_active = true;
                }
                Some(veto)
            } else {
                None
            }
        } else {
            let recovery_min = required_min_natr_pct * 1.10;
            if market_natr_pct <= 0.0 || market_natr_pct < recovery_min {
                Some(GateVetoReason::MacroFlatline)
            } else {
                self.flatline_active = false;
                None
            }
        }
    }
}

/// Tham số ngưỡng Gatekeeper tiền tính toán một lần từ `HeliosConfigV3`
#[derive(Debug, Clone, Copy)]
struct PreparedGateThresholds {
    roundtrip_fee_pct: f64,
    required_min_natr_pct: f64,
    min_alpha_pct: f64,
    t_enter: f64,
}

impl PreparedGateThresholds {
    #[inline]
    fn from_config(config: &HeliosConfigV3) -> Self {
        // Đồng bộ nguồn sự thật ma sát duy nhất (đã gồm live_spread_pct) và đọc đúng ownership từ `config.macro_regime` ([H-V3-23]).
        // Giữ bất biến fee_floor_pct + min_alpha_pct == required_min_natr_pct cho Telemetry DefenseLedger.
        let risk_base = &config.risk_management.risk_base;
        let roundtrip_fee_pct = crate::risk::RiskManager::effective_friction(risk_base) * 100.0;
        let friction_mult = if config.macro_regime.min_natr_friction_mult.is_finite() {
            config.macro_regime.min_natr_friction_mult.max(1.0)
        } else {
            1.0
        };
        let required_min_natr_pct = roundtrip_fee_pct * friction_mult;
        let min_alpha_pct = (required_min_natr_pct - roundtrip_fee_pct).max(0.0);
        let t_enter = chaos::sanitize_chaos_enter(config.macro_regime.chaos_veto_threshold);

        Self {
            roundtrip_fee_pct,
            required_min_natr_pct,
            min_alpha_pct,
            t_enter,
        }
    }
}

/// Hàm đánh giá lõi dùng chung 100% giữa `PrecomputedGateSeries` (chuỗi `0..len` tại `init()`)
/// và `RegimeGatekeeper` (unit test đơn lẻ):
///
/// 4 cổng tuần tự (`G1_ER_Slope` + `3-State Dwell Hysteresis`):
/// 1. `DataAnomaly`: kiểm định OHLC hữu hạn & nhất quán + hữu hạn `natr, chaos` + `ema_fast_macro / ema_slow_macro`.
///    (KHÔNG kiểm tra `sensors.atr_sl` ở Gatekeeper — `atr_sl` thuộc độc quyền Tầng Risk theo Plan V1-D).
/// 2. `MacroFlatline`: `NATR_macro < required_min` (kèm Hysteresis phục hồi `+10%`, áp dụng cho mọi regime kể cả `RangeBound`).
/// 3. `ChaosWhipsaw`: `chaos_index >= t_enter` (Schmitt Trigger `t_exit = t_enter - delta`, áp dụng cho mọi regime kể cả `RangeBound`).
/// 4. `G1_ER_Slope`: phân loại 3 vùng `Trending` / `RangeBound` / `Neutral` từ `(efficiency_ratio, (ef_m - es_m) / atr_mac)` kèm `3-State Dwell Hysteresis`.
#[allow(clippy::too_many_arguments)]
fn evaluate_bar(
    i: usize,
    opens: &[f64],
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    sensors: &HeliosSensors,
    matrix: &MarketMatrixV3,
    config: &HeliosConfigV3,
    thresholds: &PreparedGateThresholds,
    state: &mut GateStateTracker,
    min_dwell_bars: usize,
) -> GateEvaluation {
    let current_open = opens.get(i).copied().unwrap_or(f64::NAN);
    let current_high = highs.get(i).copied().unwrap_or(f64::NAN);
    let current_low = lows.get(i).copied().unwrap_or(f64::NAN);
    let current_price = closes.get(i).copied().unwrap_or(f64::NAN);

    let current_chaos = matrix.chaos_index.get(i).copied().unwrap_or(f64::NAN);
    let market_natr_pct = sensors.natr.get(i).copied().unwrap_or(f64::NAN);
    let ef_m = sensors.ema_fast_macro.get(i).copied().unwrap_or(f64::NAN);
    let es_m = sensors.ema_slow_macro.get(i).copied().unwrap_or(f64::NAN);

    // 1. Cổng DataAnomaly: OHLC nhất quán + hữu hạn natr, chaos, và 2 đường Dual-EMA
    let ohlc_valid = current_open.is_finite()
        && current_open > 0.0
        && current_price.is_finite()
        && current_price > 0.0
        && current_high.is_finite()
        && current_low.is_finite()
        && current_low > 0.0
        && current_high >= current_low
        && current_low <= current_open
        && current_open <= current_high
        && current_low <= current_price
        && current_price <= current_high;

    let chop = sensors.macro_choppiness.get(i).copied().unwrap_or(f64::NAN);
    let er_mac = sensors.macro_er.get(i).copied().unwrap_or(f64::NAN);
    let exp_er = sensors.macro_exp_er.get(i).copied().unwrap_or(f64::NAN);
    let slope_tot = sensors.macro_linreg_slope.get(i).copied().unwrap_or(f64::NAN);
    let atr_mac = sensors.trend_atr.get(i).copied().unwrap_or(f64::NAN);
    // [DT-V21-01]: Gatekeeper V2.1 dùng `macro_gk_atr` độc lập (fallback `trend_atr` chỉ cho mock unit test cũ)
    let atr_gk = if !sensors.macro_gk_atr.is_empty() {
        sensors.macro_gk_atr.get(i).copied().unwrap_or(f64::NAN)
    } else {
        atr_mac
    };
    let box_hi = sensors.macro_box_hi.get(i).copied().unwrap_or(f64::NAN);
    let box_lo = sensors.macro_box_lo.get(i).copied().unwrap_or(f64::NAN);

    // [DT-02]: Kiểm tra đủ 7 cảm biến cấu trúc vĩ mô mới + bảo toàn nguyên trạng hysteresis khi gặp NaN
    let v2_sensors_ready = !sensors.macro_choppiness.is_empty();
    let v2_valid = !v2_sensors_ready
        || (chop.is_finite()
            && er_mac.is_finite()
            && exp_er.is_finite()
            && slope_tot.is_finite()
            && atr_gk.is_finite()
            && atr_gk >= 0.0
            && box_hi.is_finite()
            && box_lo.is_finite()
            && box_hi >= box_lo);

    let sensors_valid = current_chaos.is_finite()
        && current_chaos >= 0.0
        && market_natr_pct.is_finite()
        && market_natr_pct >= 0.0
        && thresholds.required_min_natr_pct.is_finite()
        && thresholds.required_min_natr_pct >= 0.0
        && ef_m.is_finite()
        && ef_m > 0.0
        && es_m.is_finite()
        && es_m > 0.0
        && v2_valid;

    if !(ohlc_valid && sensors_valid) {
        // Bảo toàn trạng thái Hysteresis cũ khi gặp 1 nến NaN / đứt dữ liệu
        return GateEvaluation {
            regime: MarketRegime::DataAnomaly,
            trend_direction: TrendDirection::Neutral,
            passed: false,
            veto_reason: Some(GateVetoReason::DataAnomaly),
            ..Default::default()
        };
    }

    let build_eval = |regime: MarketRegime,
                      trend_direction: TrendDirection,
                      veto: Option<GateVetoReason>,
                      hyst: bool,
                      shock: bool,
                      dir_line: f64| GateEvaluation {
        regime,
        trend_direction,
        passed: veto.is_none(),
        veto_reason: veto,
        current_chaos,
        market_natr_pct,
        is_hysteresis_active: hyst,
        is_shock_freeze_active: shock,
        required_min_natr_pct: thresholds.required_min_natr_pct,
        fee_floor_pct: thresholds.roundtrip_fee_pct,
        min_alpha_pct: thresholds.min_alpha_pct,
        chaos_threshold: thresholds.t_enter,
        dir_line,
    };

    let v3_sensors_ready = !sensors.gk_er_slow.is_empty();
    let v3_er_s = sensors.gk_er_slow.get(i).copied().unwrap_or(f64::NAN);
    let v3_er_f = sensors.gk_er_fast.get(i).copied().unwrap_or(f64::NAN);
    let v3_st_dir = sensors.gk_st_dir.get(i).copied().unwrap_or(0);
    let v3_st_line = sensors.gk_st_line.get(i).copied().unwrap_or(f64::NAN);

    // Cập nhật đồng bộ các máy trạng thái Hysteresis trên mỗi tick hợp lệ
    // để không bao giờ bị mất đồng bộ khi cổng trước phủ quyết sớm.
    let flatline_veto = state.update_flatline(market_natr_pct, thresholds.required_min_natr_pct);
    let (chaos_veto, is_hyst) = state.chaos_tracker.update(
        current_chaos,
        thresholds.t_enter,
        config.macro_regime.chaos_hysteresis_delta,
    );

    // [PA T1 — Soft-Lock, H-V3-07]: Giữ nguyên tắt cầu dao FlashCrash trên OHLCV thuần
    // để đón khiên Live Microstructure `[FUTURE-LIVE-01]`.

    // 2. Cổng MacroFlatline (kèm +10% recovery hysteresis — bảo vệ mọi regime kể cả RangeBound)
    if let Some(veto) = flatline_veto {
        let regime = if veto == GateVetoReason::DataAnomaly {
            MarketRegime::DataAnomaly
        } else {
            MarketRegime::VolatilityFlatline
        };
        return build_eval(regime, TrendDirection::Neutral, Some(veto), false, false, v3_st_line);
    }

    // 3. Cổng ChaosWhipsaw (Schmitt Trigger O(1) — bảo vệ mọi regime kể cả RangeBound)
    if let Some(veto) = chaos_veto {
        return build_eval(
            MarketRegime::TurbulentChaos,
            TrendDirection::Neutral,
            Some(veto),
            is_hyst,
            false,
            v3_st_line,
        );
    }

    // 4. Cổng Gatekeeper V3 (`DualER` 2-State + `SuperTrend` 1-Stream), fallback `V2`/`G1` cho mock test cũ
    let (regime, trend_direction) = if v3_sensors_ready {
        match regime::classify_v3_dual_er_2state(
            v3_er_s,
            v3_er_f,
            v3_st_dir,
            &config.macro_regime,
            &mut state.regime_dwell,
            min_dwell_bars,
        ) {
            Some((r, d)) => (r, d),
            None => {
                return build_eval(
                    MarketRegime::DataAnomaly,
                    TrendDirection::Neutral,
                    Some(GateVetoReason::DataAnomaly),
                    false,
                    false,
                    f64::NAN,
                );
            }
        }
    } else if v2_sensors_ready {
        let base_secs = if sensors.base_bar_secs.is_finite() && sensors.base_bar_secs >= 1.0 {
            sensors.base_bar_secs
        } else {
            60.0
        };
        // [DT-V21-03]: Cắt đứt hoàn toàn sợi dây cuối cùng với `macro_timeframe`
        let (_, gk_block_mins) = config.macro_regime.resolve_gk_horizon_mins();
        let smooth_mins = (gk_block_mins as f64).min(60.0);
        let smooth_bars = ((smooth_mins * 60.0) / base_secs).round().max(3.0);
        let smooth_alpha = 2.0 / (smooth_bars + 1.0);
        let (r, d) = regime::classify_pa_a_fast_escape_with_dir(
            current_price,
            chop,
            er_mac,
            exp_er,
            slope_tot,
            atr_gk,
            box_hi,
            box_lo,
            &config.macro_regime,
            &mut state.regime_v2,
            smooth_alpha,
            min_dwell_bars,
        );
        state.regime_dwell = state.regime_v2.regime_dwell;
        (r, d)
    } else {
        let er = sensors.efficiency_ratio.get(i).copied().unwrap_or(f64::NAN);
        regime::classify_g1_er_slope_with_dwell(
            er,
            ef_m,
            es_m,
            atr_mac,
            &config.macro_regime,
            &mut state.regime_dwell,
            min_dwell_bars,
        )
    };

    build_eval(regime, trend_direction, None, false, false, v3_st_line)
}

/// Chuỗi thẩm định Gatekeeper được tiền tính toán tuần tự `0..len` một lần duy nhất trong `init()`,
/// triệt tiêu 100% lỗi `ChaosTracker::reset()` khi `init()` được gọi lại ở LIVE (`Backtest == Paper == Live`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrecomputedGateSeries {
    evals: Vec<GateEvaluation>,
}

impl PrecomputedGateSeries {
    /// Tiền tính toán toàn bộ chuỗi `GateEvaluation` từ `RawDataCache` trong `init()`.
    pub fn from_raw_data(
        raw_data: &RawDataCache,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> Self {
        let dwell_h = if config.macro_regime.dwell_hours.is_finite() {
            config.macro_regime.dwell_hours.clamp(0.0, 4.0)
        } else {
            1.0
        };
        let dwell_mins = (dwell_h * 60.0).round().max(0.0) as usize;
        let min_dwell_bars = if dwell_mins == 0 {
            1
        } else {
            rolling_bars_for_minutes_from_base_ms(raw_data.base_bar_ms(), dwell_mins)
        };
        Self::from_ohlc_with_dwell(
            &raw_data.open,
            &raw_data.high,
            &raw_data.low,
            &raw_data.close,
            sensors,
            matrix,
            config,
            min_dwell_bars,
        )
    }

    /// Tiền tính toán toàn bộ chuỗi `GateEvaluation` từ các lát cắt OHLC tường minh (suy luận `base_ms` từ `sensors.base_bar_secs`, mặc định `1m`).
    pub fn from_ohlc(
        opens: &[f64],
        highs: &[f64],
        lows: &[f64],
        closes: &[f64],
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> Self {
        let base_ms = if sensors.base_bar_secs.is_finite() && sensors.base_bar_secs >= 1.0 {
            (sensors.base_bar_secs * 1000.0).round() as i64
        } else {
            60_000
        };
        let dwell_h = if config.macro_regime.dwell_hours.is_finite() {
            config.macro_regime.dwell_hours.clamp(0.0, 4.0)
        } else {
            1.0
        };
        let dwell_mins = (dwell_h * 60.0).round().max(0.0) as usize;
        let min_dwell_bars = if dwell_mins == 0 {
            1
        } else {
            rolling_bars_for_minutes_from_base_ms(base_ms, dwell_mins)
        };
        Self::from_ohlc_with_dwell(
            opens,
            highs,
            lows,
            closes,
            sensors,
            matrix,
            config,
            min_dwell_bars,
        )
    }

    /// Tiền tính toán toàn bộ chuỗi `GateEvaluation` từ các lát cắt OHLC với `min_dwell_bars` tường minh.
    #[allow(clippy::too_many_arguments)]
    pub fn from_ohlc_with_dwell(
        opens: &[f64],
        highs: &[f64],
        lows: &[f64],
        closes: &[f64],
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        min_dwell_bars: usize,
    ) -> Self {
        let len = closes.len();
        let mut evals = Vec::with_capacity(len);
        let thresholds = PreparedGateThresholds::from_config(config);
        let mut state = GateStateTracker::new();

        for i in 0..len {
            evals.push(evaluate_bar(
                i,
                opens,
                highs,
                lows,
                closes,
                sensors,
                matrix,
                config,
                &thresholds,
                &mut state,
                min_dwell_bars,
            ));
        }

        Self { evals }
    }

    /// Đọc `O(1)` kết quả Gatekeeper tại bar `i`.
    #[inline]
    pub fn get(&self, i: usize) -> Option<&GateEvaluation> {
        self.evals.get(i)
    }

    /// Đọc `O(1)` kết quả Gatekeeper tại bar `i`, fallback `DataAnomaly` nếu vượt biên.
    #[inline]
    pub fn get_or_anomaly(&self, i: usize) -> GateEvaluation {
        self.evals.get(i).copied().unwrap_or_else(|| GateEvaluation {
            regime: MarketRegime::DataAnomaly,
            trend_direction: TrendDirection::Neutral,
            passed: false,
            veto_reason: Some(GateVetoReason::DataAnomaly),
            ..Default::default()
        })
    }

    /// Đọc kết quả tại bar cuối cùng (hữu ích cho Live tick).
    #[inline]
    pub fn last(&self) -> Option<&GateEvaluation> {
        self.evals.last()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.evals.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.evals.is_empty()
    }

    #[inline]
    pub fn as_slice(&self) -> &[GateEvaluation] {
        &self.evals
    }
}

/// Bộ gác cổng chế độ thị trường vi mô & vĩ mô
pub struct RegimeGatekeeper;

impl RegimeGatekeeper {
    /// Đánh giá trạng thái thị trường đơn lẻ (dùng cho standalone unit tests không có timeline, `min_dwell = 1`).
    /// Để giữ trễ 3-State Dwell Hysteresis `O(1)` xuyên nến cho Backtest/Paper/Live, dùng `PrecomputedGateSeries`.
    pub fn evaluate(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> GateEvaluation {
        let thresholds = PreparedGateThresholds::from_config(config);
        let mut temp_state = GateStateTracker::new();
        evaluate_bar(
            tick.i,
            tick.opens(),
            tick.highs(),
            tick.lows(),
            tick.closes(),
            sensors,
            matrix,
            config,
            &thresholds,
            &mut temp_state,
            1,
        )
    }

    /// Đánh giá trạng thái thị trường với `GateStateTracker` đầy đủ (`MacroFlatline` + `ChaosWhipsaw` + `3-State Dwell 10m`).
    pub fn evaluate_with_state(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        state: &mut GateStateTracker,
    ) -> GateEvaluation {
        let thresholds = PreparedGateThresholds::from_config(config);
        let min_dwell_bars =
            rolling_bars_for_minutes_from_base_ms(tick.data_view.raw_cache().base_bar_ms(), 10);
        evaluate_bar(
            tick.i,
            tick.opens(),
            tick.highs(),
            tick.lows(),
            tick.closes(),
            sensors,
            matrix,
            config,
            &thresholds,
            state,
            min_dwell_bars,
        )
    }

    /// Đánh giá trạng thái thị trường kèm `ChaosTracker` Schmitt Trigger `O(1)` (wrapper tương thích cho unit tests & Wave 1C, `min_dwell = 1`).
    pub fn evaluate_with_tracker(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        chaos_tracker: &mut ChaosTracker,
    ) -> GateEvaluation {
        let thresholds = PreparedGateThresholds::from_config(config);
        let mut state = GateStateTracker {
            flatline_active: false,
            chaos_tracker: *chaos_tracker,
            regime_dwell: regime::DwellRegimeState::default(),
            regime_v2: regime::SoftRegimeState::default(),
        };
        let eval = evaluate_bar(
            tick.i,
            tick.opens(),
            tick.highs(),
            tick.lows(),
            tick.closes(),
            sensors,
            matrix,
            config,
            &thresholds,
            &mut state,
            1,
        );
        *chaos_tracker = state.chaos_tracker;
        eval
    }

    /// Phân loại chế độ thị trường vĩ mô khách quan dựa trên KER và `directional_force` đồng trục (không trạng thái).
    pub fn classify_regime(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        veto_reason: Option<GateVetoReason>,
    ) -> MarketRegime {
        regime::classify_macro_regime(tick, sensors, matrix, &config.macro_regime, veto_reason)
    }
}

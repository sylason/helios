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
    /// 🧭 Hướng xu hướng vĩ mô (`Bullish` nếu `directional_force >= 0.0`, `Bearish` nếu `< 0.0`,
    /// và `TrendDirection::Neutral` bất cứ khi nào `regime != MarketRegime::Trending`).
    pub trend_direction: crate::types::market::TrendDirection,
    /// Cho phép Arbiter tiếp tục quét tín hiệu hay không (`false` với 4 safety veto)
    pub passed: bool,
    /// Lý do phủ quyết (nếu passed == false)
    pub veto_reason: Option<GateVetoReason>,
    /// Giá trị Chaos Index hiện tại (vi mô `MicroChaos`)
    pub current_chaos: f64,
    /// Giá trị NATR đo đạc thực tế của thị trường (%) trên khung chuẩn `15m` Rolling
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
}

/// Bộ theo dõi trạng thái liên hoàn `O(1)` cho 3 cơ chế Hysteresis của `Gatekeeper 1C-Final`:
/// 1. `flatline_active`: `MacroFlatline` với đệm phục hồi `+10%` (`required_min_natr_pct * 1.10`).
/// 2. `chaos_tracker`: `ChaosWhipsaw` Schmitt Trigger (`t_enter`, `t_exit = t_enter - delta`).
/// 3. `trending_active`: `Trending` vs `Neutral` với đệm `trend_hysteresis_pct ∈ [0.0, 0.35]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GateStateTracker {
    pub flatline_active: bool,
    pub chaos_tracker: ChaosTracker,
    pub trending_active: bool,
}

impl GateStateTracker {
    #[inline]
    pub const fn new() -> Self {
        Self {
            flatline_active: false,
            chaos_tracker: ChaosTracker::new(),
            trending_active: false,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.flatline_active = false;
        self.chaos_tracker.reset();
        self.trending_active = false;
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
/// 4 cổng tuần tự (`1C-Final`):
/// 1. `DataAnomaly`: kiểm định OHLC hữu hạn & nhất quán + hữu hạn `er, adx, dir_force, natr, chaos`.
///    (KHÔNG kiểm tra `sensors.atr_sl` ở Gatekeeper — `atr_sl` thuộc độc quyền Tầng Risk theo Plan V1-D).
/// 2. `MacroFlatline`: `NATR_15m < required_min` (kèm Hysteresis phục hồi `+10%`).
/// 3. `ChaosWhipsaw`: `chaos_index >= t_enter` (Schmitt Trigger `t_exit = t_enter - delta`; `FlashCrashBreaker` giữ tắt).
/// 4. `Trending` vs `MarketRegime::Neutral` (kèm `trend_hysteresis_pct` & `TrendDirection`).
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
) -> GateEvaluation {
    let current_open = opens.get(i).copied().unwrap_or(f64::NAN);
    let current_high = highs.get(i).copied().unwrap_or(f64::NAN);
    let current_low = lows.get(i).copied().unwrap_or(f64::NAN);
    let current_price = closes.get(i).copied().unwrap_or(f64::NAN);

    let current_chaos = matrix.chaos_index.get(i).copied().unwrap_or(f64::NAN);
    let raw_natr_pct = sensors.natr.get(i).copied().unwrap_or(f64::NAN);
    let market_natr_pct = floor::normalize_natr_to_15m(raw_natr_pct, config.indicators.macro_timeframe);
    let er = sensors.efficiency_ratio.get(i).copied().unwrap_or(f64::NAN);
    let adx = sensors.adx.get(i).copied().unwrap_or(f64::NAN);
    let dir_force_opt = regime::resolve_directional_force(i, sensors, matrix);

    // 1. Cổng DataAnomaly: OHLC nhất quán + hữu hạn er, adx, dir_force, natr, chaos (KHÔNG kiểm tra atr_sl!)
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

    let sensors_valid = current_chaos.is_finite()
        && current_chaos >= 0.0
        && market_natr_pct.is_finite()
        && market_natr_pct >= 0.0
        && er.is_finite()
        && er >= 0.0
        && adx.is_finite()
        && adx >= 0.0
        && thresholds.required_min_natr_pct.is_finite()
        && thresholds.required_min_natr_pct >= 0.0;

    let Some(dir_force) = dir_force_opt.filter(|_| ohlc_valid && sensors_valid) else {
        // Bảo toàn trạng thái Hysteresis cũ khi gặp 1 nến NaN / đứt dữ liệu
        return GateEvaluation {
            regime: MarketRegime::DataAnomaly,
            trend_direction: TrendDirection::Neutral,
            passed: false,
            veto_reason: Some(GateVetoReason::DataAnomaly),
            ..Default::default()
        };
    };

    let build_eval = |regime: MarketRegime,
                      trend_direction: TrendDirection,
                      veto: Option<GateVetoReason>,
                      hyst: bool,
                      shock: bool| GateEvaluation {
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
    };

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

    // 2. Cổng MacroFlatline (kèm +10% recovery hysteresis)
    if let Some(veto) = flatline_veto {
        state.trending_active = false;
        let regime = if veto == GateVetoReason::DataAnomaly {
            MarketRegime::DataAnomaly
        } else {
            MarketRegime::VolatilityFlatline
        };
        return build_eval(regime, TrendDirection::Neutral, Some(veto), false, false);
    }

    // 3. Cổng ChaosWhipsaw (Schmitt Trigger O(1))
    if let Some(veto) = chaos_veto {
        state.trending_active = false;
        return build_eval(
            MarketRegime::TurbulentChaos,
            TrendDirection::Neutral,
            Some(veto),
            is_hyst,
            false,
        );
    }

    // 4. Cổng phân loại Trending vs Neutral (Vòng 1: không RangeBound, kèm trend_hysteresis_pct)
    let (regime, trend_direction) = regime::classify_trending_or_neutral_with_state(
        er,
        adx,
        dir_force,
        &config.macro_regime,
        &mut state.trending_active,
    );
    if regime == MarketRegime::DataAnomaly {
        return build_eval(
            MarketRegime::DataAnomaly,
            TrendDirection::Neutral,
            Some(GateVetoReason::DataAnomaly),
            false,
            false,
        );
    }

    build_eval(regime, trend_direction, None, false, false)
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
        Self::from_ohlc(
            &raw_data.open,
            &raw_data.high,
            &raw_data.low,
            &raw_data.close,
            sensors,
            matrix,
            config,
        )
    }

    /// Tiền tính toán toàn bộ chuỗi `GateEvaluation` từ các lát cắt OHLC tường minh.
    pub fn from_ohlc(
        opens: &[f64],
        highs: &[f64],
        lows: &[f64],
        closes: &[f64],
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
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
    /// Đánh giá trạng thái thị trường đơn lẻ (dùng cho standalone unit tests không có timeline).
    /// Để giữ trễ Hysteresis `O(1)` xuyên nến cho Backtest/Paper/Live, dùng `PrecomputedGateSeries`.
    pub fn evaluate(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> GateEvaluation {
        let mut temp_state = GateStateTracker::new();
        Self::evaluate_with_state(tick, sensors, matrix, config, &mut temp_state)
    }

    /// Đánh giá trạng thái thị trường với `GateStateTracker` đầy đủ (`MacroFlatline` + `ChaosWhipsaw` + `Trending`).
    pub fn evaluate_with_state(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        state: &mut GateStateTracker,
    ) -> GateEvaluation {
        let thresholds = PreparedGateThresholds::from_config(config);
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
        )
    }

    /// Đánh giá trạng thái thị trường kèm `ChaosTracker` Schmitt Trigger `O(1)` (wrapper tương thích cho unit tests & Wave 1C).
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
            trending_active: false,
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
        );
        *chaos_tracker = state.chaos_tracker;
        eval
    }

    /// Phân loại chế độ thị trường vĩ mô khách quan dựa trên KER và ADX/Impulse đồng trục (không trạng thái).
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

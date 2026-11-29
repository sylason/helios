// strategies_backtests/helios/src/gatekeeper/mod.rs

pub mod floor;
pub mod shock;
pub mod chaos;
pub mod regime;

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::HeliosConfigV3;

pub use crate::types::{GateVetoReason, MarketRegime};
pub use chaos::ChaosTracker;

/// Kết quả thẩm định trạng thái thị trường của Gatekeeper
#[derive(Debug, Clone, Copy, Default)]
pub struct GateEvaluation {
    /// 🏛️ Chế độ thị trường vĩ mô được phân loại khách quan
    pub regime: MarketRegime,
    /// Cho phép Arbiter tiếp tục quét tín hiệu hay không
    pub passed: bool,
    /// Lý do phủ quyết (nếu passed == false)
    pub veto_reason: Option<GateVetoReason>,
    /// Giá trị Chaos Index hiện tại (vi mô `MicroChaos`)
    pub current_chaos: f64,
    /// Giá trị NATR đo đạc thực tế của thị trường (%) đã quy đổi về khung tham chiếu chuẩn `15m`
    pub market_natr_pct: f64,
    /// Trạng thái khóa trễ Hysteresis có đang hoạt động hay không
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

/// Bộ gác cổng chế độ thị trường vi mô & vĩ mô
pub struct RegimeGatekeeper;

impl RegimeGatekeeper {
    /// Đánh giá trạng thái thị trường (wrapper tiện ích không mang trạng thái `ChaosTracker` xuyên nến).
    /// Để giữ trễ Hysteresis `O(1)` xuyên nến, dùng `evaluate_with_tracker`.
    pub fn evaluate(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> GateEvaluation {
        let mut temp_tracker = ChaosTracker::new();
        Self::evaluate_with_tracker(tick, sensors, matrix, config, &mut temp_tracker)
    }

    /// Đánh giá trạng thái thị trường trước khi cho phép Arbiter quét tín hiệu,
    /// sử dụng `ChaosTracker` Schmitt Trigger `O(1)` (H-V3-08 / PA K3).
    pub fn evaluate_with_tracker(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        chaos_tracker: &mut ChaosTracker,
    ) -> GateEvaluation {
        let i = tick.i;

        // 1. Kiểm tra giới hạn mảng & Dữ liệu bất thường (Data Anomaly Guard)
        if matrix.chaos_index.len() <= i
            || sensors.natr.len() <= i
            || sensors.atr_sl.len() <= i
        {
            return GateEvaluation {
                regime: MarketRegime::DataAnomaly,
                passed: false,
                veto_reason: Some(GateVetoReason::DataAnomaly),
                ..Default::default()
            };
        }

        let current_chaos = matrix.chaos_index.get(i).copied().unwrap_or(f64::NAN);
        let raw_natr_pct = sensors.natr.get(i).copied().unwrap_or(f64::NAN);
        // [H-V3-03]: Quy đổi NATR từ `macro_timeframe` về cùng khung tham chiếu chuẩn `15m`
        let market_natr_pct = floor::normalize_natr_to_15m(raw_natr_pct, config.indicators.macro_timeframe);
        let current_atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);
        let current_open = tick.opens().get(i).copied().unwrap_or(f64::NAN);
        let current_price = tick.closes().get(i).copied().unwrap_or(f64::NAN);
        let current_high = tick.highs().get(i).copied().unwrap_or(f64::NAN);
        let current_low = tick.lows().get(i).copied().unwrap_or(f64::NAN);

        // 🛡️ Đồng bộ nguồn sự thật ma sát duy nhất (đã gồm live_spread_pct) và đọc đúng ownership từ `config.macro_regime` ([H-V3-23]).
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

        // 🛡️ [H-V3-10]: Giữ nguyên chốt chặn DataAnomaly + bổ sung kiểm tra nhất quán OHLC (`open` và `low <= open/close <= high`)
        if !current_chaos.is_finite()
            || current_chaos < 0.0
            || !market_natr_pct.is_finite()
            || market_natr_pct < 0.0
            || !current_atr_sl.is_finite()
            || current_atr_sl <= 0.0
            || !current_open.is_finite()
            || current_open <= 0.0
            || !current_price.is_finite()
            || current_price <= 0.0
            || !current_high.is_finite()
            || !current_low.is_finite()
            || current_low <= 0.0
            || current_high < current_low
            || current_low > current_open
            || current_open > current_high
            || current_low > current_price
            || current_price > current_high
        {
            return GateEvaluation {
                regime: MarketRegime::DataAnomaly,
                passed: false,
                veto_reason: Some(GateVetoReason::DataAnomaly),
                ..Default::default()
            };
        }

        let build_eval = |regime: MarketRegime, veto: Option<GateVetoReason>, hyst: bool, shock: bool| GateEvaluation {
            regime,
            passed: veto.is_none(),
            veto_reason: veto,
            current_chaos,
            market_natr_pct,
            is_hysteresis_active: hyst,
            is_shock_freeze_active: shock,
            required_min_natr_pct,
            fee_floor_pct: roundtrip_fee_pct,
            min_alpha_pct,
            chaos_threshold: t_enter,
        };

        // Cập nhật ChaosTracker O(1) mỗi tick hợp lệ để trạng thái Schmitt Trigger không bao giờ bị mất đồng bộ
        // ngay cả khi tick này bị phủ quyết sớm bởi MacroFlatline.
        let (chaos_veto, is_hyst) = chaos_tracker.update(
            current_chaos,
            t_enter,
            config.macro_regime.chaos_hysteresis_delta,
        );

        // 2.1: [PA T1 — Soft-Lock, H-V3-07]: Tạm ngắt cầu dao FlashCrash trên OHLCV thuần vì OHLCV không có
        // thông tin sổ lệnh (Spread / Độ sâu / Mark-Last) nên đóng băng oan MomentumIgnition & ClimaxReversal.
        // Giữ nguyên vỏ `shock::check_shock_freeze`, `GateVetoReason::FlashCrashFreeze` & `DefenseLedger`
        // để đón khiên Live Microstructure `[FUTURE-LIVE-01]`.
        // if let Some(veto) = shock::check_shock_freeze(tick, sensors, i, &config.circuit_breaker, config.indicators.atr_sl.timeframe) {
        //     return build_eval(MarketRegime::TurbulentChaos, Some(veto), false, true);
        // }

        // 2.2: Chốt chặn Sàn Kinh Tế Vĩ Mô (Macro Economic Floor — chuẩn hóa 15m & chặn NATR <= 0 kể cả fee == 0)
        if let Some(veto) = floor::check_economic_floor(market_natr_pct, required_min_natr_pct) {
            let regime = if veto == GateVetoReason::DataAnomaly {
                MarketRegime::DataAnomaly
            } else {
                MarketRegime::VolatilityFlatline
            };
            return build_eval(regime, Some(veto), false, false);
        }

        // 3: Chốt chặn Bão Chaos Whipsaw Vi Mô (O(1) Schmitt Trigger)
        if let Some(veto) = chaos_veto {
            return build_eval(MarketRegime::TurbulentChaos, Some(veto), is_hyst, false);
        }

        // 4: Phân loại chế độ thị trường giao dịch
        let regime = Self::classify_regime(tick, sensors, matrix, config, None);
        if regime == MarketRegime::DataAnomaly {
            return build_eval(MarketRegime::DataAnomaly, Some(GateVetoReason::DataAnomaly), false, false);
        }

        build_eval(regime, None, false, false)
    }

    /// Phân loại chế độ thị trường vĩ mô khách quan dựa trên KER và ADX đồng trục.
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

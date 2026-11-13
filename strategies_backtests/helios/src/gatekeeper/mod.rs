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

/// Kết quả thẩm định trạng thái thị trường của Gatekeeper
#[derive(Debug, Clone, Copy, Default)]
pub struct GateEvaluation {
    /// 🏛️ Chế độ thị trường vĩ mô được phân loại khách quan
    pub regime: MarketRegime,
    /// Cho phép Arbiter tiếp tục quét tín hiệu hay không
    pub passed: bool,
    /// Lý do phủ quyết (nếu passed == false)
    pub veto_reason: Option<GateVetoReason>,
    /// Giá trị Chaos Index hiện tại
    pub current_chaos: f64,
    /// Giá trị NATR đo đạc thực tế của thị trường (%) từ sensors.natr MTF
    pub market_natr_pct: f64,
    /// 🔬 Giá trị NATR vi mô (%) từ sensors.micro_natr
    pub micro_natr_pct: f64,
    /// Trạng thái khóa trễ Hysteresis có đang hoạt động hay không
    pub is_hysteresis_active: bool,
    /// ⚡ Trạng thái đóng băng khẩn cấp do sốc Flash Crash / Liquidity Vacuum
    pub is_shock_freeze_active: bool,
    /// 📉 Ngưỡng NATR vĩ mô tối thiểu yêu cầu (%) = fee_floor_pct + min_alpha_pct
    pub required_min_natr_pct: f64,
    /// 💰 Sàn chi phí 2 chiều thực tế (%) = 2*taker_fee + slippage
    pub fee_floor_pct: f64,
    /// 🛡️ Sàn chi phí 1 chiều vi mô (%) = taker_fee_rate * 100.0
    pub micro_fee_floor_pct: f64,
    /// 🧬 Ngưỡng Alpha bù đắp từ DNA (%)
    pub min_alpha_pct: f64,
    /// 🌪️ Ngưỡng cắt bão Chaos
    pub chaos_threshold: f64,
}

/// Bộ gác cổng chế độ thị trường vi mô & vĩ mô
pub struct RegimeGatekeeper;

impl RegimeGatekeeper {
    /// Đánh giá trạng thái vi mô thị trường trước khi cho phép Arbiter quét tín hiệu.
    pub fn evaluate(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> GateEvaluation {
        let i = tick.i;

        // 1. Kiểm tra giới hạn mảng & Dữ liệu bất thường (Data Anomaly Guard)
        if matrix.chaos_index.len() <= i
            || sensors.natr.len() <= i
            || sensors.micro_natr.len() <= i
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
        let market_natr_pct = sensors.natr.get(i).copied().unwrap_or(f64::NAN);
        let micro_natr_pct = sensors.micro_natr.get(i).copied().unwrap_or(f64::NAN);
        let current_atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);
        let current_price = tick.closes().get(i).copied().unwrap_or(0.0);

        let risk_base = &config.risk_management.risk_base;
        let roundtrip_fee_pct = (risk_base.taker_fee_rate * 2.0 + risk_base.slippage_allowance_pct) * 100.0;
        let micro_fee_floor_pct = (risk_base.taker_fee_rate * 100.0).max(1e-4);
        let min_alpha_pct = config.arbiter.min_natr_threshold * 100.0;
        let required_min_natr_pct = roundtrip_fee_pct + min_alpha_pct;
        let t_enter = config.arbiter.chaos_veto_threshold;

        if current_chaos.is_nan()
            || market_natr_pct.is_nan()
            || micro_natr_pct.is_nan()
            || current_atr_sl.is_nan()
            || current_price <= 1e-9
            || current_atr_sl <= 0.0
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
            micro_natr_pct,
            is_hysteresis_active: hyst,
            is_shock_freeze_active: shock,
            required_min_natr_pct,
            fee_floor_pct: roundtrip_fee_pct,
            micro_fee_floor_pct,
            min_alpha_pct,
            chaos_threshold: t_enter,
        };

        // 2.1 & 2.2: Chốt chặn Sàn Kinh Tế Vĩ Mô & Sàn Thanh Khoản Vi Mô
        if let Some(veto) = floor::check_economic_floors(market_natr_pct, micro_natr_pct, required_min_natr_pct, micro_fee_floor_pct) {
            return build_eval(MarketRegime::VolatilityFlatline, Some(veto), false, false);
        }

        // 2.3: Cầu Dao Khẩn Cấp Flash Crash & Liquidity Vacuum
        if let Some(veto) = shock::check_shock_freeze(tick, sensors, i, &config.circuit_breaker, config.indicators.atr.timeframe) {
            return build_eval(MarketRegime::TurbulentChaos, Some(veto), true, true);
        }

        // 3: Chốt chặn Bão Chaos Whipsaw (Stateless Hysteresis Lookback K = 5 bars)
        let (chaos_veto, is_hyst) = chaos::check_chaos_hysteresis(matrix, i, current_chaos, t_enter, config.arbiter.chaos_hysteresis_delta);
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

    /// Phân loại chế độ thị trường vĩ mô khách quan dựa trên KER, ADX và Squeeze Intensity.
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

// strategies_backtests/helios/src/strategy/core_v3/gatekeeper.rs

//! # 🛡️ Regime Gatekeeper (Cầu Dao Điều Hướng Chế Độ Thị Trường)
//!
//! ## Bản chất Khoa học Kinh tế lượng & Vi cấu trúc Sổ lệnh:
//! Trong thị trường tài chính, không phải lúc nào thị trường cũng có thể giao dịch sinh lời ($EV > 0$).
//! Có 2 trạng thái thị trường mang tính "tử địa" mà mọi mô hình kỹ thuật đều bị đánh bại:
//! 1. **Bão Biến Động Hỗn Loạn (Chaos Whipsaw):** Biến động bùng nổ không định hướng, râu nến giật 2 chiều
//!    quét sạch Stop Loss trước khi kịp hình thành xu hướng.
//! 2. **Sàn Biến Động Chết / Tê Liệt Thanh Khoản (Volatility Flatline):** Độ biến động thực tế NATR
//!    thấp hơn chi phí sàn và trượt giá ($NATR < 0.12\%$), khiến kỳ vọng toán học $EV < 0$ do "chết vì phí".
//!
//! ## Nguyên tắc Thiết kế (SOLID & Clean Architecture):
//! - **Single Responsibility Principle:** `RegimeGatekeeper` độc quyền quyết định thị trường CÓ ĐƯỢC PHÉP
//!   giao dịch hay không. Không làm thay việc của Scanners hay Risk Manager.
//! - **Stateless Lookback Window (K = 5 bars):** Không lưu trạng thái biến thiên trong RAM bộ nhớ đệm,
//!   đảm bảo thread-safe 100% với Rayon GA Optimizer và miễn nhiễm lỗi mất trạng thái khi restart bot.
//! - **Hysteresis Schmitt Trigger:** Chống hiện tượng rung lắc bật/tắt liên tục quanh ngưỡng kích hoạt.

use ferro_trade::strategy::TickContext;
use crate::strategy::sensors::HeliosSensors;
use crate::strategy::core_v3::matrix::MarketMatrixV3;
use crate::strategy::core_v3::config::HeliosConfigV3;

/// Lý do Cầu Dao Gatekeeper phủ quyết không cho phép mở vị thế
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateVetoReason {
    /// ⚡ Cầu dao khẩn cấp đóng băng sau cú sốc nến Flash Crash / Cạn kiệt thanh khoản
    FlashCrashFreeze,
    /// Bão biến động hỗn loạn (Chaos Index >= threshold hoặc đang trong dải trễ Hysteresis)
    ChaosWhipsaw,
    /// Sàn biến động vĩ mô không bù nổi chi phí vị thế (Macro NATR < Roundtrip Fee + Min Alpha)
    MacroFlatline,
    /// Sàn thanh khoản vi mô chết / que tăm (Micro NATR < Single-leg Taker Fee)
    MicroFlatline,
    /// Bất thường dữ liệu (NaN, Inf, hoặc chưa đủ warmup)
    DataAnomaly,
    /// 🌪️ Cú sốc nến râu quét thanh khoản / tiêu tán động năng (TODO-AUDIT-NEW-164)
    DissipationShock,
}

impl GateVetoReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            GateVetoReason::FlashCrashFreeze => "FLASH_CRASH_FREEZE",
            GateVetoReason::ChaosWhipsaw => "CHAOS_WHIPSAW",
            GateVetoReason::MacroFlatline => "MACRO_FLATLINE",
            GateVetoReason::MicroFlatline => "MICRO_FLATLINE",
            GateVetoReason::DataAnomaly => "DATA_ANOMALY",
            GateVetoReason::DissipationShock => "DISSIPATION_SHOCK",
        }
    }
}

/// [MACRO MARKET REGIME]
/// 6 trạng thái vật lý khép kín của thị trường theo chuẩn phân tích định lượng trực giao.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarketRegime {
    #[default]
    VolatilityFlatline, // 🛑 Tử địa thanh khoản (NATR vi mô/vĩ mô < Sàn chi phí)
    TurbulentChaos,     // 🌪️ Bão biến động hỗn loạn (Chaos Index >= 0.70 hoặc dính Hysteresis)
    DataAnomaly,        // ⚠️ Dữ liệu bất thường hoặc chứa NaN/Inf
    Trending,           // 📈 Xu hướng bền vững có trớn (KER >= 0.35 hoặc ADX >= 25, không nén)
    RangeBound,         // 📦 Vùng dao động đi ngang / nén tích lũy (Squeeze >= 0.65 hoặc KER thấp & ADX < 20)
    Breakout,           // 🚀 Bứt phá nến đầu từ dải nén (Squeeze <= 0.35 và ADX >= 20, nhưng chưa đủ trớn Trend)
}

impl MarketRegime {
    pub fn as_str(&self) -> &'static str {
        match self {
            MarketRegime::VolatilityFlatline => "VOLATILITY_FLATLINE",
            MarketRegime::TurbulentChaos => "TURBULENT_CHAOS",
            MarketRegime::DataAnomaly => "DATA_ANOMALY",
            MarketRegime::Trending => "TRENDING",
            MarketRegime::RangeBound => "RANGE_BOUND",
            MarketRegime::Breakout => "BREAKOUT",
        }
    }
}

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

/// Bộ gác cổng chế độ thị trường vi mô
pub struct RegimeGatekeeper;

impl RegimeGatekeeper {
    /// Đánh giá trạng thái vi mô thị trường trước khi cho phép Arbiter quét tín hiệu.
    /// 
    /// # Tham số:
    /// - `tick`: Ngữ cảnh tick nến hiện tại
    /// - `sensors`: Cảm biến thô từ Factory
    /// - `matrix`: Ma trận dữ liệu chuẩn hóa
    /// - `config`: Cấu hình siêu tham số DNA
    /// 
    /// # Trả về:
    /// `GateEvaluation`: Nếu `passed == false`, Arbiter sẽ thoát sớm $O(1)$ mà không cần chạy bất kỳ Scanner nào.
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
                current_chaos: 0.0,
                market_natr_pct: 0.0,
                micro_natr_pct: 0.0,
                is_hysteresis_active: false,
                is_shock_freeze_active: false,
                required_min_natr_pct: 0.0,
                fee_floor_pct: 0.0,
                micro_fee_floor_pct: 0.0,
                min_alpha_pct: 0.0,
                chaos_threshold: 0.0,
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
                current_chaos: 0.0,
                market_natr_pct: 0.0,
                micro_natr_pct: 0.0,
                is_hysteresis_active: false,
                is_shock_freeze_active: false,
                required_min_natr_pct: 0.0,
                fee_floor_pct: 0.0,
                micro_fee_floor_pct: 0.0,
                min_alpha_pct: 0.0,
                chaos_threshold: 0.0,
            };
        }

        // 2.1. Chốt chặn Sàn Kinh Tế Vĩ Mô (Macro Economic Floor)
        // sensors.natr lưu giá trị phần trăm (%) từ khung MTF chiến thuật (vd: 0.45 tức 0.45%)
        if market_natr_pct < required_min_natr_pct {
            return GateEvaluation {
                regime: MarketRegime::VolatilityFlatline,
                passed: false,
                veto_reason: Some(GateVetoReason::MacroFlatline),
                current_chaos,
                market_natr_pct,
                micro_natr_pct,
                is_hysteresis_active: false,
                is_shock_freeze_active: false,
                required_min_natr_pct,
                fee_floor_pct: roundtrip_fee_pct,
                micro_fee_floor_pct,
                min_alpha_pct,
                chaos_threshold: t_enter,
            };
        }

        // 2.2. Chốt chặn Sàn Thanh Khoản Khớp Lệnh Vi Mô (Micro Execution Liquidity Floor)
        // Nến vi mô không được phép là nến que tăm có biên độ nhỏ hơn phí vào lệnh Taker (0.04%)
        if micro_natr_pct < micro_fee_floor_pct {
            return GateEvaluation {
                regime: MarketRegime::VolatilityFlatline,
                passed: false,
                veto_reason: Some(GateVetoReason::MicroFlatline),
                current_chaos,
                market_natr_pct,
                micro_natr_pct,
                is_hysteresis_active: false,
                is_shock_freeze_active: false,
                required_min_natr_pct,
                fee_floor_pct: roundtrip_fee_pct,
                micro_fee_floor_pct,
                min_alpha_pct,
                chaos_threshold: t_enter,
            };
        }

        // 2.3. Cầu Dao Khẩn Cấp Flash Crash & Liquidity Vacuum Circuit Breaker (TODO-AUDIT-NEW-161)
        // Kèm Chốt Chặn Tiêu Tán Động Năng / Quét Râu Thanh Khoản (TODO-AUDIT-NEW-164)
        let cb_cfg = &config.circuit_breaker;
        let freeze_bars = cb_cfg.freeze_bars.max(1);
        let start_shock_idx = i.saturating_sub(freeze_bars.saturating_sub(1));
        let mut flash_shock_detected = false;
        let mut dissipation_shock_detected = false;

        for j in (start_shock_idx..=i).rev() {
            let high = tick.highs().get(j).copied().unwrap_or(0.0);
            let low = tick.lows().get(j).copied().unwrap_or(0.0);
            let atr = sensors.atr_sl.get(j).copied().unwrap_or(0.0);
            let vol_z = sensors.vol_z_score.get(j).copied().unwrap_or(0.0);

            if atr > 1e-9 && high >= low {
                let span = high - low;
                let span_ratio = span / atr;
                let is_vol_shock = span_ratio >= cb_cfg.atr_shock_threshold && vol_z >= cb_cfg.vol_z_shock_threshold;
                let is_vacuum_shock = span_ratio >= cb_cfg.vacuum_atr_threshold;

                if is_vol_shock || is_vacuum_shock {
                    flash_shock_detected = true;
                    break;
                }

                let open = tick.opens().get(j).copied().unwrap_or(0.0);
                let close = tick.closes().get(j).copied().unwrap_or(0.0);
                let body_ratio = if span > 1e-9 { (close - open).abs() / span } else { 1.0 };
                let is_dissipation = span_ratio >= cb_cfg.dissipation_span_threshold
                    && vol_z >= 1.5
                    && body_ratio <= cb_cfg.dissipation_max_body_ratio;

                if is_dissipation {
                    dissipation_shock_detected = true;
                    break;
                }
            }
        }

        if flash_shock_detected || dissipation_shock_detected {
            let veto_reason = if flash_shock_detected {
                GateVetoReason::FlashCrashFreeze
            } else {
                GateVetoReason::DissipationShock
            };
            return GateEvaluation {
                regime: MarketRegime::TurbulentChaos,
                passed: false,
                veto_reason: Some(veto_reason),
                current_chaos,
                market_natr_pct,
                micro_natr_pct,
                is_hysteresis_active: true,
                is_shock_freeze_active: true,
                required_min_natr_pct,
                fee_floor_pct: roundtrip_fee_pct,
                micro_fee_floor_pct,
                min_alpha_pct,
                chaos_threshold: t_enter,
            };
        }

        // 3. Chốt chặn Bão Chaos Whipsaw (Stateless Hysteresis Lookback K = 5 bars)
        let delta = config.arbiter.chaos_hysteresis_delta;
        let t_exit = (t_enter - delta).max(0.0);

        // Trường hợp 3.1: Nến hiện tại vượt ngưỡng kích hoạt bão
        if current_chaos >= t_enter {
            return GateEvaluation {
                regime: MarketRegime::TurbulentChaos,
                passed: false,
                veto_reason: Some(GateVetoReason::ChaosWhipsaw),
                current_chaos,
                market_natr_pct,
                micro_natr_pct,
                is_hysteresis_active: true,
                is_shock_freeze_active: false,
                required_min_natr_pct,
                fee_floor_pct: roundtrip_fee_pct,
                micro_fee_floor_pct,
                min_alpha_pct,
                chaos_threshold: t_enter,
            };
        }

        // Trường hợp 3.2: Nến hiện tại nằm trong dải trễ [t_exit, t_enter]
        if current_chaos >= t_exit {
            let lookback_bars = 5usize;
            let start_idx = i.saturating_sub(lookback_bars.saturating_sub(1));
            let mut storm_locked = false;

            for j in (start_idx..i).rev() {
                let val = matrix.chaos_index.get(j).copied().unwrap_or(0.0);
                if val >= t_enter {
                    storm_locked = true;
                    break;
                } else if val < t_exit {
                    break;
                }
            }

            if storm_locked {
                return GateEvaluation {
                    regime: MarketRegime::TurbulentChaos,
                    passed: false,
                    veto_reason: Some(GateVetoReason::ChaosWhipsaw),
                    current_chaos,
                    market_natr_pct,
                    micro_natr_pct,
                    is_hysteresis_active: true,
                    is_shock_freeze_active: false,
                    required_min_natr_pct,
                    fee_floor_pct: roundtrip_fee_pct,
                    micro_fee_floor_pct,
                    min_alpha_pct,
                    chaos_threshold: t_enter,
                };
            }
        }

        // Vượt qua toàn bộ các chốt chặn -> Phân loại chế độ thị trường giao dịch
        let regime = Self::classify_regime(tick, sensors, matrix, config, None);
        if regime == MarketRegime::DataAnomaly {
            return GateEvaluation {
                regime: MarketRegime::DataAnomaly,
                passed: false,
                veto_reason: Some(GateVetoReason::DataAnomaly),
                current_chaos,
                market_natr_pct,
                micro_natr_pct,
                is_hysteresis_active: false,
                is_shock_freeze_active: false,
                required_min_natr_pct,
                fee_floor_pct: roundtrip_fee_pct,
                micro_fee_floor_pct,
                min_alpha_pct,
                chaos_threshold: t_enter,
            };
        }

        GateEvaluation {
            regime,
            passed: true,
            veto_reason: None,
            current_chaos,
            market_natr_pct,
            micro_natr_pct,
            is_hysteresis_active: false,
            is_shock_freeze_active: false,
            required_min_natr_pct,
            fee_floor_pct: roundtrip_fee_pct,
            micro_fee_floor_pct,
            min_alpha_pct,
            chaos_threshold: t_enter,
        }
    }

    /// Phân loại chế độ thị trường vĩ mô khách quan dựa trên KER, ADX và Squeeze Intensity.
    pub fn classify_regime(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
        veto_reason: Option<GateVetoReason>,
    ) -> MarketRegime {
        if let Some(reason) = veto_reason {
            return match reason {
                GateVetoReason::FlashCrashFreeze | GateVetoReason::DissipationShock => MarketRegime::TurbulentChaos,
                GateVetoReason::MacroFlatline | GateVetoReason::MicroFlatline => MarketRegime::VolatilityFlatline,
                GateVetoReason::ChaosWhipsaw => MarketRegime::TurbulentChaos,
                GateVetoReason::DataAnomaly => MarketRegime::DataAnomaly,
            };
        }

        let i = tick.i;
        let opt_er = sensors.efficiency_ratio.get(i).copied();
        let opt_adx = sensors.adx.get(i).copied();
        let opt_sq = matrix.squeeze_intensity.get(i).copied();

        // 🛑 PHÁT HIỆN DỊ TẬT SỐ HỌC: Nếu có mảng cảm biến mà giá trị là NaN -> DataAnomaly
        if opt_er.map(|v| v.is_nan()).unwrap_or(false)
            || opt_adx.map(|v| v.is_nan()).unwrap_or(false)
            || opt_sq.map(|v| v.is_nan()).unwrap_or(false)
        {
            return MarketRegime::DataAnomaly;
        }

        let er = opt_er.unwrap_or(0.0);
        let adx = opt_adx.unwrap_or(0.0);
        let squeeze = opt_sq.unwrap_or(0.5);

        let cfg = &config.macro_regime;
        // 🧭 ĐỒNG THUẬN KÉP XU HƯỚNG & NÉN CHẶT BIÊN ĐỘ (TODO-AUDIT-NEW-07):
        // Khi thị trường chưa bị nén (squeeze < threshold): Chỉ cần 1 trong 2 chỉ số ER hoặc ADX đạt chuẩn.
        // Khi thị trường nén chặt (squeeze >= threshold): Đòi hỏi ĐỒNG THUẬN KÉP cả ER và ADX để phân biệt
        // mô hình Cờ Tiếp Diễn dốc mạnh (Continuation Flag) với Cối xay thịt vô hướng (Chop Zone).
        let is_mature_trend = if squeeze < cfg.range_squeeze_threshold {
            er >= cfg.min_trending_er || adx >= cfg.min_trending_adx
        } else {
            er >= cfg.min_trending_er && adx >= cfg.min_trending_adx
        };

        if is_mature_trend {
            MarketRegime::Trending
        } else if squeeze <= cfg.breakout_squeeze_threshold && adx >= cfg.min_breakout_adx {
            MarketRegime::Breakout
        } else {
            MarketRegime::RangeBound
        }
    }
}

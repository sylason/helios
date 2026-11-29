//! # MOMENTUM IGNITION SCANNER (MOMENTUM_IGN — TIỂU CHẶNG 5C-3: `5C3-Coherent+`)
//!
//! ## 1. Mục đích nghiệp vụ:
//! Bắt đúng thời điểm giá **bùng nổ thoát khỏi vùng nén biến động vi mô** (Momentum Breakout)
//! dựa trên hành vi thị trường thực tế qua 4 bước tuần tự không chồng chéo (6 gen DNA trực giao):
//! 1. **Nén đồng trục `bb_mom` & Rising Edge 2 chiều:** Tính `prior_mom_squeeze` ở `O(1)` từ
//!    `(prev_bb_mom_u, prev_bb_mom_l, prev_bb_mom_atr, sensors.bb_mom_nbdev)` qua helper dùng chung
//!    `compute_squeeze_point` (khử Split-Brain với `MarketMatrixV3`, không Phanh-Ga với `AbsorptionScout`).
//!    Rising Edge 2 chiều chống bắn đúp & chống band MTF co ngược:
//!    - Long: `close > bb_mom_u && prev_close <= prev_bb_mom_u.min(bb_mom_u)`
//!    - Short: `close < bb_mom_l && prev_close >= prev_bb_mom_l.max(bb_mom_l)`
//! 2. **1 Thước `base_equiv_atr`, `RegCLV` & Trần `true_range`:**
//!    - Quy đổi `base_equiv_atr = atr / sqrt(T_atr / T_base)` (DRY 100% với `5C-1` & `5C-2`).
//!    - `RegCLV = (2C - H - L) / candle_range.max(base_equiv_atr)` loại nến que tăm mượt mà không cần gen cứng.
//!    - Trần `true_range <= max_breakout_extension_atr * base_equiv_atr` chặn cả Blow-Off kiệt sức lẫn Gap qua đêm.
//! 3. **Chặn ngược lực vĩ mô (`dir_force`):** Explicit `NaN` guard trên `matrix.directional_force[i]`,
//!    cấm lao ngược lực đẩy vĩ mô vượt `max_adverse_force`.
//! 4. **Chấm điểm Residual Boost công bằng 100% Crypto = Forex + `vol_pen` mềm + SL cấu trúc:**
//!    - `f_base = reg_clv_dir`, `f_conv = f_base + 0.5 * (1 - f_base) * flow_dir.clamp(0, 1)`.
//!    - Khi `has_volume`: chặn nến chết `current_vol <= 0.0`, `f_score = f_conv + 0.5 * (1 - f_conv) * f_vol`,
//!      nhân `flow_pen * vol_pen`.
//!    - Khi `!has_volume` (Forex `0-vol`): chạy đủ 100% lực `f_conv * flow_pen`.
//!
//! ## 2. Thiết lập vị thế:
//! - Long: `suggested_sl` neo dưới đáy nến bùng nổ (`Low[i] - buffer * ATR`).
//! - Short: `suggested_sl` neo trên đỉnh nến bùng nổ (`High[i] + buffer * ATR`).
//! - `suggested_tp`: `None` (ủy quyền chốt lời trượt cho `RiskManager::manage_trailing_stop`).

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
use crate::config::HeliosConfigV3;
use crate::sensors::normalizer::sat_unbounded;
use crate::risk::RiskManager;

pub struct MomentumIgnitionScanner;

impl TacticalScanner for MomentumIgnitionScanner {
    fn id(&self) -> ScannerId {
        ScannerId::MomentumIgnition
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(MomentumIgnitionScanner)
    }

    fn scan(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> Option<Proposal> {
        let i = tick.i;
        if i == 0 {
            return None; // Cần tối thiểu 1 nến lịch sử để kiểm tra vùng nén trước đó và điểm cắt biên
        }
        let prev_i = i - 1;
        let mom_cfg = &config.tactical_sniper.momentum;

        // =====================================================================
        // BƯỚC 1: GUARD OHLCV, CONFIG & NÉN VI MÔ ĐỒNG TRỤC + RISING EDGE 2 CHIỀU
        // =====================================================================
        // Guard is_finite() tường minh trước mọi .clamp() để chống IEEE 754 NaN.clamp() bypass
        if !mom_cfg.squeeze_threshold.is_finite()
            || !mom_cfg.min_clv.is_finite()
            || !mom_cfg.max_adverse_force.is_finite()
            || !mom_cfg.max_breakout_extension_atr.is_finite()
            || !mom_cfg.vol_z_threshold.is_finite()
            || !mom_cfg.struct_sl_buffer_atr.is_finite()
            || !mom_cfg.min_activation_score.is_finite()
            || mom_cfg.max_breakout_extension_atr <= 0.0
            || mom_cfg.vol_z_threshold <= 0.0
            || mom_cfg.struct_sl_buffer_atr <= 0.0
        {
            return None;
        }

        let min_squeeze = mom_cfg.squeeze_threshold.clamp(0.05, 0.95);
        let min_clv = mom_cfg.min_clv.clamp(0.05, 0.95);
        let max_adverse = mom_cfg.max_adverse_force.clamp(0.0, 0.50);
        let max_ext = mom_cfg.max_breakout_extension_atr.max(0.50);
        let vol_thresh = mom_cfg.vol_z_threshold.max(0.10);
        let buffer_mult = mom_cfg.struct_sl_buffer_atr.max(0.10);
        let min_act = mom_cfg.min_activation_score.clamp(0.0, 1.0);

        let bb_mom_u = sensors.bb_mom_upper.get(i).copied().unwrap_or(f64::NAN);
        let bb_mom_l = sensors.bb_mom_lower.get(i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_u = sensors.bb_mom_upper.get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_l = sensors.bb_mom_lower.get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_atr = sensors.bb_mom_atr.get(prev_i).copied().unwrap_or(f64::NAN);
        let atr_signal = sensors.atr_signal.get(i).copied().unwrap_or(f64::NAN);
        let atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);

        let open = tick.opens().get(i).copied().unwrap_or(f64::NAN);
        let high = tick.highs().get(i).copied().unwrap_or(f64::NAN);
        let low = tick.lows().get(i).copied().unwrap_or(f64::NAN);
        let close = tick.closes().get(i).copied().unwrap_or(f64::NAN);
        let prev_close = tick.closes().get(prev_i).copied().unwrap_or(f64::NAN);
        let current_vol = tick.volumes().get(i).copied().unwrap_or(f64::NAN);
        let candle_range = high - low;

        if !bb_mom_u.is_finite()
            || !bb_mom_l.is_finite()
            || !prev_bb_mom_u.is_finite()
            || !prev_bb_mom_l.is_finite()
            || !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || !prev_close.is_finite()
            || high < low
            || close <= 1e-12
            || low <= 1e-12
            || prev_close <= 1e-12
            || !candle_range.is_finite()
            || candle_range <= 1e-12
            || !atr_signal.is_finite()
            || atr_signal <= 0.0
            || !atr_sl.is_finite()
            || atr_sl <= 0.0
        {
            return None;
        }

        // Nén vi mô đồng trục với bb_mom (khử Split-Brain với MarketMatrixV3 & không Phanh-Ga với AbsorptionScout)
        let prior_mom_squeeze = crate::matrix::regime::compute_squeeze_point(
            prev_bb_mom_u,
            prev_bb_mom_l,
            prev_bb_mom_atr,
            sensors.bb_mom_nbdev,
        );
        if !prior_mom_squeeze.is_finite() || prior_mom_squeeze < min_squeeze {
            return None;
        }

        // Rising Edge 2 chiều: chặn bắn đúp và chặn dải MTF co ngược qua giá đóng cửa nến trước
        let is_long_candidate = close > bb_mom_u && prev_close <= prev_bb_mom_u.min(bb_mom_u);
        let is_short_candidate = close < bb_mom_l && prev_close >= prev_bb_mom_l.max(bb_mom_l);
        if !is_long_candidate && !is_short_candidate {
            return None;
        }

        // =====================================================================
        // BƯỚC 2: 1 THƯỚC `base_equiv_atr` TỪ `atr_signal`, `RegCLV` & TRẦN `true_range`
        // =====================================================================
        let atr_sig_secs = config.indicators.atr_signal.timeframe.to_seconds().max(1) as f64;
        let base_secs = sensors.base_bar_secs_or(tick).max(1.0);
        let base_equiv_atr = atr_signal / (atr_sig_secs / base_secs).max(1.0).sqrt();
        if !base_equiv_atr.is_finite() || base_equiv_atr <= 0.0 {
            return None;
        }

        // RegCLV chính quy hóa mẫu số bằng base_equiv_atr: loại nến que tăm mượt mà, không cần gen cứng
        let reg_clv =
            ((2.0 * close - high - low) / candle_range.max(base_equiv_atr)).clamp(-1.0, 1.0);
        let signal_type = if is_long_candidate && close > open && reg_clv >= min_clv {
            SignalType::Long
        } else if is_short_candidate && close < open && reg_clv <= -min_clv {
            SignalType::Short
        } else {
            return None; // Nến đóng cửa ngược màu, rút râu mạnh hoặc que tăm nhiễu -> bẫy Fakeout
        };

        // Chặn Blow-Off kiệt sức lẫn Gap qua đêm (Chứng khoán/Forex) bằng True Range bất biến atr.timeframe
        let true_range = candle_range
            .max((high - prev_close).abs())
            .max((low - prev_close).abs());
        if !true_range.is_finite() || true_range > base_equiv_atr * max_ext {
            return None;
        }

        // =====================================================================
        // BƯỚC 3: CHẶN NGƯỢC LỰC VĨ MÔ (`dir_force`)
        // =====================================================================
        if matches!(matrix.directional_force.get(i), Some(&v) if !v.is_finite()) {
            return None;
        }
        let dir_force = matrix.directional_force_or(i, sensors);
        if !dir_force.is_finite() {
            return None;
        }
        match signal_type {
            SignalType::Long if dir_force < -max_adverse => return None,
            SignalType::Short if dir_force > max_adverse => return None,
            _ => {}
        }

        // =====================================================================
        // BƯỚC 4: RESIDUAL BOOST CÔNG BẰNG CRYPTO = FOREX + `vol_pen` MỀM + SL CẤU TRÚC
        // =====================================================================
        let f_base = match signal_type {
            SignalType::Long => reg_clv,
            SignalType::Short => -reg_clv,
        }
        .clamp(0.0, 1.0);

        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        let (f_conv, flow_pen) = if flow_imb.is_finite() {
            let flow_dir = match signal_type {
                SignalType::Long => flow_imb,
                SignalType::Short => -flow_imb,
            };
            let f_conv = f_base + 0.5 * (1.0 - f_base) * flow_dir.clamp(0.0, 1.0);
            // Phạt mềm bình phương (2 * TakerShare)^2 khi phe Taker bán/mua ngược chiều:
            // nhẹ tay quanh vùng nhiễu 48% (0.92x), triệt hạ mạnh Bull/Bear Trap <= 25% (0.25x).
            let penalty = if flow_dir < 0.0 {
                (1.0 + flow_dir).clamp(0.0, 1.0).powi(2)
            } else {
                1.0
            };
            (f_conv, penalty)
        } else {
            // Forex / dữ liệu lịch sử không có TakerBuyVolume: giữ thuần f_base công bằng 100%
            (f_base, 1.0)
        };

        let vol_sma = sensors.vol_sma.get(i).copied().unwrap_or(f64::NAN);
        let raw_vol_z = sensors.vol_z_score.get(i).copied().unwrap_or(f64::NAN);
        // Hợp đồng thanh khoản thống nhất 5/5 scanner: chống nhầm Crypto ngủ đông 20p thành Forex
        let has_volume = (vol_sma.is_finite() && vol_sma > 0.0) || raw_vol_z.is_finite();

        let raw_score = if has_volume {
            if !current_vol.is_finite() || current_vol <= 0.0 {
                return None;
            }
            let f_vol = if raw_vol_z.is_finite() {
                sat_unbounded(raw_vol_z, vol_thresh)
            } else {
                0.0
            };
            let f_score = f_conv + 0.5 * (1.0 - f_conv) * f_vol;
            let vol_pen = if vol_sma.is_finite() && vol_sma > 0.0 {
                (current_vol / vol_sma).clamp(0.0, 1.0)
            } else {
                1.0
            };
            (f_score * flow_pen * vol_pen).clamp(0.0, 1.0)
        } else {
            // Forex 0-vol: chạy đủ 100% lực ngang Crypto trung tính
            (f_conv * flow_pen).clamp(0.0, 1.0)
        };

        if !raw_score.is_finite() || raw_score < min_act {
            return None;
        }

        // Đặt Stop Loss cấu trúc bảo vệ dưới đáy / trên đỉnh cây nến kích hoạt (dùng `atr_sl` độc quyền Tầng Risk)
        let buffer = atr_sl * buffer_mult;
        let raw_sl = match signal_type {
            SignalType::Long => low - buffer,
            SignalType::Short => high + buffer,
        };
        let min_sl_pct = RiskManager::min_sl_dist_pct(&config.risk_management.risk_base);
        let sl = RiskManager::sanitize_structural_sl(
            signal_type == SignalType::Long,
            close,
            raw_sl,
            min_sl_pct,
            buffer,
        );

        Some(Proposal {
            signal_type,
            raw_score,
            scanner_id: self.id(),
            suggested_sl: Some(sl),
            suggested_tp: None,
        })
    }
}

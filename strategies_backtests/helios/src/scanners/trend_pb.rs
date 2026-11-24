//! # TREND PULLBACK SCANNER (PHƯƠNG ÁN E+ — KISS • UNIVERSAL • 7 DNA)
//!
//! ## 1. Mục đích:
//! Bắt cả hai kiểu nhịp hồi quy có kiểm soát thuận theo trục lực định hướng vĩ mô (`directional_force`)
//! quanh đường cân bằng động `KAMA` (Kaufman Adaptive Moving Average):
//! - **Kiểu 1 (Pullback về giá):** Giá lùi trực tiếp vào vùng đệm `KAMA` rồi rút chân / bật lên thuận chiều.
//! - **Kiểu 2 (Pullback theo thời gian):** Trong sóng Trend khỏe, giá nghỉ đi ngang giữ vững cấu trúc 2 nến
//!   (`close >= prev_low` cho Long / `close <= prev_high` cho Short) để chờ `KAMA` dâng lên đón.
//!
//! ## 2. Luồng Xử Lý 4 Bước (0 số ma thuật, Universal cho Crypto / Forex / Chứng khoán / Token giá siêu nhỏ):
//! - **Bước 1 (An toàn số học & Thanh khoản đa thị trường):** Yêu cầu `i >= 1`, đọc cảm biến & OHLCV an toàn
//!   qua `.get(i)`, guard `<= 1e-12` (bỏ `.max(1e-5)` để bảo toàn token `$0.000010`), chặn tường minh
//!   `matrix.directional_force[i] = NaN/Inf`, và chỉ chặn nến chết `0-vol` trên sàn có thanh khoản (`vol_sma > 0`).
//! - **Bước 2 (Xu hướng vĩ mô & Vùng đón `KAMA`):** Kiểm tra `|dir_force| >= min_directional_force`,
//!   khoảng cách chuẩn hóa đa khung theo `kama_equiv_atr = ATR * sqrt(T_kama / T_atr)` nằm trong
//!   `[-inval_floor, +max_dist]`, và chặn đu đỉnh/đu đáy bằng `|z_score| <= max_boundary_z`.
//! - **Bước 3 (Nến đỡ nhịp hồi `CLV_reg` & Giữ cấu trúc 2 nến):** Chính quy hóa mẫu số `CLV` bằng
//!   `tr_span.max(base_equiv_atr)` (`5C2-RegCLV`, `0` số ma thuật, `0` vách đá cứng) để khử lỗi khuếch đại
//!   nhiễu 1-tick khi `tr_span -> 0` nhưng giữ `CLV_reg ≡ CLV` khi `tr_span >= base_equiv_atr` và bảo toàn VCP,
//!   kết hợp giữ vững đáy/đỉnh nến `i - 1`.
//! - **Bước 4 (Chấm điểm 50/50 + Universal `Orderflow` Soft Penalty & SL 2 nến):**
//!   - Trụ 1 (`50%`): `0.5 * (f_force + f_dist)` với `f_dist` đối xứng liên tục hai phía quanh `KAMA`.
//!   - Trụ 2 (`50%`): `clv_dir` + áp lực Taker `orderflow_imbalance_or` ($O(1)$ từ `init()`, trung lập trên Forex),
//!     phạt mềm bình phương `(1 + flow_dir)^2` khi phe Taker đánh ngược chiều.
//!   - SL cấu trúc 2 nến `low.min(prev_low) - buffer` (Long) / `high.max(prev_high) + buffer` (Short), `TP = None`.

use ferro_trade::strategy::TickContext;
use crate::arbiter::{Proposal, ScannerId, SignalType, TacticalScanner};
use crate::config::HeliosConfigV3;
use crate::matrix::MarketMatrixV3;
use crate::risk::RiskManager;
use crate::sensors::normalizer::{sat_proximity, sat_unbounded};
use crate::sensors::HeliosSensors;

pub struct TrendPBScanner;

impl TacticalScanner for TrendPBScanner {
    fn id(&self) -> ScannerId {
        ScannerId::TrendPullback
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(TrendPBScanner)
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
            return None;
        }
        let prev_i = i - 1;
        let pb_cfg = &config.tactical_sniper.pullback;

        // =========================================================================
        // BƯỚC 1: AN TOÀN SỐ HỌC, BẢO TOÀN TOKEN GIÁ SIÊU NHỎ & NẾN CHẾT THANH KHOẢN
        // =========================================================================
        let open = tick.opens().get(i).copied().unwrap_or(f64::NAN);
        let high = tick.highs().get(i).copied().unwrap_or(f64::NAN);
        let low = tick.lows().get(i).copied().unwrap_or(f64::NAN);
        let close = tick.closes().get(i).copied().unwrap_or(f64::NAN);
        let prev_high = tick.highs().get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_low = tick.lows().get(prev_i).copied().unwrap_or(f64::NAN);
        let tr_span = high - low;

        let kama_mid = sensors.kama_mid.get(i).copied().unwrap_or(f64::NAN);
        let z_score = sensors.z_score.get(i).copied().unwrap_or(f64::NAN);
        let current_atr = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);

        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || !prev_high.is_finite()
            || !prev_low.is_finite()
            || close <= 1e-12
            || low <= 1e-12
            || prev_low <= 1e-12
            || high < low
            || prev_high < prev_low
            || !tr_span.is_finite()
            || tr_span <= 1e-12
            || !kama_mid.is_finite()
            || kama_mid <= 1e-12
            || !z_score.is_finite()
            || !current_atr.is_finite()
            || current_atr <= 0.0
        {
            return None;
        }

        // Quy đổi ATR vi mô đối xứng qua căn bậc hai thời gian (Scale-Invariant MTF ATR — DRY với ClimaxReversal 5C-1):
        // - Lên khung KAMA (`kama_equiv_atr`): triệt tiêu lệch pha khi KAMA ở 15m/1h còn ATR ở 1m/3m/5m.
        // - Xuống khung cơ sở (`base_equiv_atr`): chính quy hóa mẫu số CLV chống khuếch đại nhiễu 1-tick ($0.000010 vẫn bất biến).
        let kama_tf_mins = config.indicators.kama.timeframe.to_minutes().max(1) as f64;
        let atr_tf_mins = config.indicators.atr.timeframe.to_minutes().max(1) as f64;
        let base_tf_mins = (sensors.base_bar_secs_or(tick) / 60.0).max(1.0 / 60.0);
        let kama_equiv_atr = current_atr * (kama_tf_mins / atr_tf_mins).max(1.0).sqrt();
        let base_equiv_atr = current_atr / (atr_tf_mins / base_tf_mins).max(1.0).sqrt();
        if !kama_equiv_atr.is_finite()
            || kama_equiv_atr <= 0.0
            || !base_equiv_atr.is_finite()
            || base_equiv_atr <= 0.0
        {
            return None;
        }

        // Chặn tường minh nếu matrix.directional_force[i] bị đánh dấu NaN/Inf (tránh fallback nuốt thành 0.0)
        if matches!(matrix.directional_force.get(i), Some(&v) if !v.is_finite()) {
            return None;
        }
        let dir_force = matrix.directional_force_or(i, sensors);
        if !dir_force.is_finite() {
            return None;
        }

        // Thanh khoản đa thị trường: chạy mượt trên Forex (volume = 0, vol_sma = 0);
        // chỉ chặn nến chết 0-vol trên sàn đang có thanh khoản hoạt động (vẫn cho phép nhịp hồi cạn cung)
        let current_vol = tick.volumes().get(i).copied().unwrap_or(f64::NAN);
        let vol_sma = sensors.vol_sma.get(i).copied().unwrap_or(f64::NAN);
        if !current_vol.is_finite()
            || (current_vol <= 0.0 && vol_sma.is_finite() && vol_sma > 0.0)
        {
            return None;
        }

        // =========================================================================
        // BƯỚC 2: XU HƯỚNG VĨ MÔ & VÙNG ĐÓN CÂN BẰNG ĐỘNG KAMA (CHỐNG ĐU ĐỈNH/ĐÁY)
        // =========================================================================
        let min_force = pb_cfg.effective_min_directional_force();
        if dir_force.abs() < min_force {
            return None;
        }
        let is_long = dir_force >= min_force;

        // Guard is_finite() tường minh trước .clamp() vì f64::NAN.clamp(a, b) trả về NaN và vô hiệu mọi phép < / >
        if !pb_cfg.max_pullback_dist_atr.is_finite() || !pb_cfg.invalidation_buffer_atr.is_finite() {
            return None;
        }
        let max_dist = pb_cfg.max_pullback_dist_atr.clamp(0.25, 3.25);
        let inval_floor = pb_cfg.invalidation_buffer_atr.clamp(0.00, 1.00);
        let delta_kama = if is_long {
            (close - kama_mid) / kama_equiv_atr
        } else {
            (kama_mid - close) / kama_equiv_atr
        };
        if !delta_kama.is_finite() || delta_kama < -inval_floor || delta_kama > max_dist {
            return None;
        }

        let max_z = pb_cfg.effective_max_boundary_z();
        if (is_long && z_score > max_z) || (!is_long && z_score < -max_z) {
            return None;
        }

        // =========================================================================
        // BƯỚC 3: NẾN ĐỠ NHỊP HỒI (CLV CHÍNH QUY HÓA CHỐNG 1-TICK) & CẤU TRÚC 2 NẾN
        // =========================================================================
        // Chính quy hóa mẫu số bằng `tr_span.max(base_equiv_atr)` (`5C2-RegCLV`):
        // - Khi tr_span >= base_equiv_atr: giữ nguyên 100% CLV chuẩn (0 thiệt điểm khi đấu thầu MomentumIgnition).
        // - Khi tr_span < base_equiv_atr: dìm mượt theo tỷ lệ `tr_span / base_equiv_atr`, diệt nhiễu 1-tick mà vẫn giữ VCP.
        if !pb_cfg.min_clv.is_finite() {
            return None;
        }
        let clv = ((2.0 * close - (high + low)) / tr_span.max(base_equiv_atr)).clamp(-1.0, 1.0);
        let clv_dir = if is_long { clv } else { -clv };
        let min_clv = pb_cfg.min_clv.clamp(0.10, 0.90);
        if clv_dir < min_clv || (is_long && close < prev_low) || (!is_long && close > prev_high) {
            return None;
        }

        // =========================================================================
        // BƯỚC 4: CHẤM ĐIỂM 2 TRỤ (50/50) + ORDERFLOW SOFT PENALTY & SL CẤU TRÚC 2 NẾN
        // =========================================================================
        // Trụ 1 (50% Setup Quality): Độ mạnh xu hướng + Độ gần trục cân bằng KAMA hai phía liên tục
        let f_force = sat_unbounded(dir_force.abs(), min_force);
        let f_dist = if delta_kama >= 0.0 {
            sat_proximity(delta_kama, max_dist)
        } else {
            sat_proximity(-delta_kama, inval_floor)
        };
        let f_setup = 0.5 * (f_force + f_dist);

        // Trụ 2 (50% Trigger & Pure Orderflow): công bằng giữa Crypto (50/50) và Forex/Chứng khoán (NaN)
        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        let (f_conv, flow_penalty) = if flow_imb.is_finite() {
            let flow_dir = if is_long { flow_imb } else { -flow_imb };
            let conv = clv_dir + 0.5 * (1.0 - clv_dir) * flow_dir.clamp(0.0, 1.0);
            let pen = if flow_dir < 0.0 {
                (1.0 + flow_dir).clamp(0.0, 1.0).powi(2)
            } else {
                1.0
            };
            (conv, pen)
        } else {
            (clv_dir, 1.0)
        };

        let raw_score = ((0.5 * f_setup + 0.5 * f_conv) * flow_penalty).clamp(0.0, 1.0);
        if !pb_cfg.min_activation_score.is_finite() || raw_score < pb_cfg.min_activation_score {
            return None;
        }

        // Neo SL cấu trúc dưới đáy / trên đỉnh cụm 2 nến (i-1, i) + đệm ATR
        if !pb_cfg.struct_sl_buffer_atr.is_finite() {
            return None;
        }
        let buffer = current_atr * pb_cfg.struct_sl_buffer_atr.clamp(0.10, 2.50);
        let (signal_type, raw_sl) = if is_long {
            (SignalType::Long, low.min(prev_low) - buffer)
        } else {
            (SignalType::Short, high.max(prev_high) + buffer)
        };
        let min_sl_pct = RiskManager::min_sl_dist_pct(&config.risk_management.risk_base);
        let sl = RiskManager::sanitize_structural_sl(is_long, close, raw_sl, min_sl_pct, buffer);

        Some(Proposal {
            signal_type,
            raw_score,
            scanner_id: self.id(),
            suggested_sl: Some(sl),
            suggested_tp: None,
        })
    }
}

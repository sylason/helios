//! # ABSORPTION SCOUT SCANNER (TIỂU CHẶNG 5C-4 — 5C4-FINAL • KISS • UNIVERSAL)
//!
//! ## 1. Bản chất nghiệp vụ (First-Principles):
//! Săn các pha **hấp thụ thanh khoản chủ động (Liquidity Absorption / Spring & Upthrust)** chỉ khi thị trường
//! đang **nén biến động (Squeeze Compression)** — tách biệt hoàn toàn với `MomentumIgnition` (chờ phá vỡ biên)
//! và `RangeOscillator` (giao dịch hộp cấu trúc khi hết nén / đi ngang rộng):
//! - **Long (Spring Absorption):** Râu nến quét thanh khoản ở biên dưới vùng nén (`pct_b_low <= max_bound`),
//!   nhưng lực cầu hấp thụ kéo giá đóng cửa rút chân mạnh (`RegCLV >= min_clv`) quay về lại nửa dưới dải nén
//!   (`0.0 <= pct_b_close`, `close <= bb_middle`).
//! - **Short (Upthrust Absorption):** Râu nến quét lên biên trên vùng nén (`pct_b_high >= 1.0 - max_bound`),
//!   nhưng lực cung đè đầu đẩy giá đóng cửa giảm (`RegCLV <= -min_clv`) quay về nửa trên dải nén
//!   (`pct_b_close <= 1.0`, `close >= bb_middle`).
//!
//! ## 2. Kiến trúc 4 bước tuần tự (Không đạo hàm trễ MTF, 1 bản Universal Crypto = Forex):
//! 1. **Vệ sinh OHLC, DNA & Đúng bối cảnh nén:** Dùng `.get(i).copied()`, chặn `NaN/Inf` cho cả OHLC lẫn 7 gen DNA,
//!    nến phẳng (`<= 1e-12` chuẩn cho cả token `$0.00001`), quy đổi `base_equiv_atr` ($\sqrt{\Delta t}$),
//!    ép buộc `squeeze >= squeeze_threshold` và dải BB đủ rộng vượt phí sàn + 1 ATR.
//! 2. **Hình thái rút râu giữ phòng (`RegCLV`):** Đóng cửa hồi vào lại bên trong nửa phòng tương ứng (`[0.0, mid]` / `[mid, 1.0]`)
//!    và đạt lực rút chân chuẩn hóa `RegCLV` theo `candle_range.max(base_equiv_atr)` để diệt nhiễu 1-tick mà vẫn bảo toàn Spring.
//! 3. **Thanh khoản đồng bộ 5/5 & Không cản tàu:** Hợp đồng chung `has_volume = (vol_sma > 0) || raw_vol_z.is_finite()`,
//!    chặn nến chết `0-vol` khi `has_volume`, miễn trừ sạch trên Forex `0-vol` & broker dummy `vol == 1.0`, đồng thời chặn
//!    `matrix.directional_force[i]` tường minh `NaN` và bắt dao rơi ngược xu hướng lớn.
//! 4. **Chấm điểm Residual Boost công bằng 100% + Outer `vol_pen`:**
//!    - `f_flow_conv = reg_clv_dir + 0.5 * (1 - reg_clv_dir) * flow_dir.clamp(0, 1)` (Crypto 50/50 == Forex).
//!    - `f_absorption = f_flow_conv + 0.5 * (1 - f_flow_conv) * f_vol` khi `has_volume` (dummy/neutral == Forex `100%`).
//!    - Nhân `vol_pen = (current_vol / vol_sma).clamp(0, 1)` ở **lớp ngoài cùng `raw_score`** (chống lách luật `squeeze_weight = 0.90`).

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
use crate::config::HeliosConfigV3;
use crate::sensors::normalizer::{sat_unbounded, convex_combine};
use crate::risk::RiskManager;

pub struct AbsorptionScanner;

impl TacticalScanner for AbsorptionScanner {
    fn id(&self) -> ScannerId {
        ScannerId::AbsorptionScout
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(AbsorptionScanner)
    }

    fn scan(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> Option<Proposal> {
        let i = tick.i;
        let abs_cfg = &config.tactical_sniper.absorption;

        // =====================================================================
        // BƯỚC 1: VỆ SINH OHLC, DNA & KIỂM TRA BỐI CẢNH NÉN BIẾN ĐỘNG + PHÍ SÀN
        // Mục đích: Bảo vệ tuyệt đối khỏi NaN/Inf (kể cả mọi tham số DNA trước .clamp()),
        // giữ nguyên độ chính xác cho token siêu nhỏ ($0.00001), quy đổi base_equiv_atr,
        // và đảm bảo chỉ bắn trong pha nén.
        // =====================================================================
        if !abs_cfg.squeeze_threshold.is_finite()
            || !abs_cfg.vol_z_threshold.is_finite()
            || !abs_cfg.min_activation_score.is_finite()
            || !abs_cfg.struct_sl_buffer_atr.is_finite()
            || !abs_cfg.max_adverse_force.is_finite()
            || !abs_cfg.min_clv.is_finite()
            || !abs_cfg.max_boundary_pct_b.is_finite()
            || !abs_cfg.squeeze_weight.is_finite()
        {
            return None;
        }

        let open = tick.opens().get(i).copied().unwrap_or(f64::NAN);
        let high = tick.highs().get(i).copied().unwrap_or(f64::NAN);
        let low = tick.lows().get(i).copied().unwrap_or(f64::NAN);
        let close = tick.closes().get(i).copied().unwrap_or(f64::NAN);
        let candle_range = high - low;

        let atr_signal = sensors.atr_signal.get(i).copied().unwrap_or(f64::NAN);
        let atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);
        let squeeze = matrix.squeeze_intensity.get(i).copied().unwrap_or(f64::NAN);
        let bb_middle = sensors.bb_middle.get(i).copied().unwrap_or(f64::NAN);
        let bb_lower = sensors.bb_lower.get(i).copied().unwrap_or(f64::NAN);
        let bb_upper = sensors.bb_upper.get(i).copied().unwrap_or(f64::NAN);

        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || low <= 1e-12
            || high < low
            || close <= 1e-12
            || !candle_range.is_finite()
            || candle_range <= 1e-12
            || !atr_signal.is_finite()
            || atr_signal <= 0.0
            || !atr_sl.is_finite()
            || atr_sl <= 0.0
            || !squeeze.is_finite()
            || !bb_middle.is_finite()
            || !bb_lower.is_finite()
            || !bb_upper.is_finite()
        {
            return None;
        }

        // Chốt cứng trạng thái nén theo dải DNA [0.10, 0.90] -> tránh bắn khi biến động đang mở rộng
        let sqz_thresh = abs_cfg.squeeze_threshold.clamp(0.10, 0.90);
        if squeeze < sqz_thresh {
            return None;
        }

        // Quy đổi `atr_signal` xuống khung cơ sở theo `.to_seconds()` (tách biệt hoàn toàn `atr_sl` Tầng Risk)
        let atr_sig_secs = config.indicators.atr_signal.timeframe.to_seconds().max(1) as f64;
        let base_secs = sensors.base_bar_secs_or(tick).max(1.0);
        let base_equiv_atr = atr_signal / (atr_sig_secs / base_secs).max(1.0).sqrt();
        if !base_equiv_atr.is_finite() || base_equiv_atr <= 0.0 {
            return None;
        }

        // Chốt sàn kinh tế: Biên độ dải BB tối thiểu phải trang trải nổi 1 `atr_signal` + ma sát hiệu dụng (gồm live_spread_pct)
        let bb_width = bb_upper - bb_lower;
        let risk_base = &config.risk_management.risk_base;
        let roundtrip_friction = RiskManager::effective_friction(risk_base);
        let min_required_width = atr_signal + 2.0 * roundtrip_friction * close;
        if !bb_width.is_finite() || bb_width <= 0.0 || bb_width < min_required_width {
            return None;
        }

        // =====================================================================
        // BƯỚC 2: NHẬN DIỆN HÌNH THÁI QUÉT RÂU & RÚT CHÂN GIỮ TRONG NỬA PHÒNG
        // Mục đích: Khẳng định có hành vi quét thanh khoản ở biên (%B_low / %B_high)
        // và giá được hấp thụ kéo quay vào trong nửa dải nén [bb_lower..bb_middle]
        // hoặc [bb_middle..bb_upper] với RegCLV diệt nhiễu 1-tick mà vẫn bảo toàn Spring.
        // =====================================================================
        let pct_b_close = (close - bb_lower) / bb_width;
        let pct_b_low = (low - bb_lower) / bb_width;
        let pct_b_high = (high - bb_lower) / bb_width;
        let reg_clv = ((2.0 * close - high - low) / candle_range.max(base_equiv_atr)).clamp(-1.0, 1.0);

        let max_bound = abs_cfg.max_boundary_pct_b.clamp(0.05, 0.45);
        let min_clv = abs_cfg.min_clv.clamp(0.10, 0.90);

        let signal_type = if pct_b_low <= max_bound
            && reg_clv >= min_clv
            && pct_b_close >= 0.0
            && close <= bb_middle
        {
            SignalType::Long
        } else if pct_b_high >= (1.0 - max_bound)
            && reg_clv <= -min_clv
            && pct_b_close <= 1.0
            && close >= bb_middle
        {
            SignalType::Short
        } else {
            return None;
        };

        // =====================================================================
        // BƯỚC 3: XÁC NHẬN THANH KHOẢN ĐỒNG BỘ 5/5 & CHẶN BẮT DAO RƠI NGƯỢC SÓNG
        // Mục đích: Hợp đồng Universal has_volume chạy mượt trên Forex (0-vol) &
        // broker dummy (vol == 1.0), chặn nến chết 0-vol trên sàn hoạt động, và
        // chặn directional_force[i] tường minh NaN / vượt ngưỡng lực ngược chiều.
        // =====================================================================
        let raw_vol_z = sensors.vol_z_score.get(i).copied().unwrap_or(f64::NAN);
        let vol_sma = sensors.vol_sma.get(i).copied().unwrap_or(f64::NAN);
        let current_vol = tick.volumes().get(i).copied().unwrap_or(f64::NAN);

        let has_volume = (vol_sma.is_finite() && vol_sma > 0.0) || raw_vol_z.is_finite();
        if has_volume && (!current_vol.is_finite() || current_vol <= 0.0) {
            return None;
        }
        // Guard 6 [H-V2-07]: Chốt cứng thanh khoản thật trên sàn có volume & vol_z hữu hạn
        // (chặn nến râu còi không có thanh khoản đột biến; miễn trừ sạch cho Forex 0-vol & broker dummy vol == 1.0)
        let vol_thresh = abs_cfg.vol_z_threshold.clamp(0.50, 3.50);
        if has_volume && raw_vol_z.is_finite() && raw_vol_z < vol_thresh {
            return None;
        }

        // Nếu matrix.directional_force[i] tường minh là NaN/Inf thì chặn thẳng, tránh bị fallback nuốt thành 0.0
        if matches!(matrix.directional_force.get(i), Some(&v) if !v.is_finite()) {
            return None;
        }
        let dir_force = matrix.directional_force_or(i, sensors);
        if !dir_force.is_finite() {
            return None;
        }
        let max_adverse = abs_cfg.max_adverse_force.clamp(0.00, 0.50);
        match signal_type {
            SignalType::Long if dir_force < -max_adverse => return None,
            SignalType::Short if dir_force > max_adverse => return None,
            _ => {}
        }

        // =====================================================================
        // BƯỚC 4: CHẤM ĐIỂM RESIDUAL BOOST CÔNG BẰNG + OUTER VOL_PEN & SL CẤU TRÚC
        // Mục đích: Trả về xác suất tự tin liên tục [0, 1] công bằng 100% giữa
        // Forex 0-vol, broker dummy vol == 1.0 và Crypto trung tính; nhân vol_pen
        // ở lớp ngoài cùng raw_score để chống lách luật khi squeeze_weight = 0.90.
        // =====================================================================
        let f_sqz = sat_unbounded(squeeze, sqz_thresh);
        let f_vol = if raw_vol_z.is_finite() {
            sat_unbounded(raw_vol_z, vol_thresh)
        } else {
            0.0
        };

        let reg_clv_dir = match signal_type {
            SignalType::Long => reg_clv,
            SignalType::Short => -reg_clv,
        }
        .clamp(0.0, 1.0);

        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        let (f_flow_conv, flow_penalty) = if flow_imb.is_finite() {
            let flow_dir = match signal_type {
                SignalType::Long => flow_imb,
                SignalType::Short => -flow_imb,
            };
            // Residual Boost: Crypto 50/50 (flow_dir = 0) ngang điểm tuyệt đối Forex; thuận dòng cộng nửa khoảng trống
            let f_conv = reg_clv_dir + 0.5 * (1.0 - reg_clv_dir) * flow_dir.clamp(0.0, 1.0);
            let penalty = if flow_dir < 0.0 {
                (1.0 + flow_dir).clamp(0.0, 1.0).powi(2)
            } else {
                1.0
            };
            (f_conv, penalty)
        } else {
            // Forex / Chứng khoán / dữ liệu lịch sử không có TakerBuyVolume: thuần RegCLV
            (reg_clv_dir, 1.0)
        };

        let (f_absorption, vol_pen) = if has_volume {
            // Residual Boost thanh khoản: khi vol_z <= 0 (f_vol = 0), giữ nguyên f_flow_conv để ngang điểm Forex/dummy
            let f_abs = f_flow_conv + 0.5 * (1.0 - f_flow_conv) * f_vol;
            let v_pen = if vol_sma.is_finite() && vol_sma > 0.0 {
                (current_vol / vol_sma).clamp(0.0, 1.0)
            } else {
                1.0
            };
            (f_abs, v_pen)
        } else {
            // Forex 0-vol: không phạt thanh khoản, dùng thuần f_flow_conv
            (f_flow_conv, 1.0)
        };

        let w_sqz = abs_cfg.squeeze_weight.clamp(0.10, 0.90);
        let raw_score = (convex_combine(&[f_sqz, f_absorption], &[w_sqz, 1.0 - w_sqz])
            * flow_penalty
            * vol_pen)
            .clamp(0.0, 1.0);

        if raw_score < abs_cfg.min_activation_score {
            return None;
        }

        // Neo Stop Loss cấu trúc ngay dưới đáy râu quét (Long) hoặc trên đỉnh râu quét (Short) bằng `atr_sl` Tầng Risk
        let buffer = atr_sl * abs_cfg.struct_sl_buffer_atr.clamp(0.10, 2.50);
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

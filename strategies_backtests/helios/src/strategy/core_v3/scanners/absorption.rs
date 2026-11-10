//! # ABSORPTION SCOUT SCANNER (ABSORPTION)
//!
//! ## 1. Mục đích:
//! Nhận diện vùng nén biến động (Volatility Squeeze) nơi có sự xuất hiện của khối lượng giao dịch
//! hấp thụ lớn (Volume Absorption). Đây là vùng mà dòng tiền tổ chức âm thầm gom hàng (Accumulation)
//! hoặc phân phối (Distribution) trước khi đẩy giá bứt phá.
//!
//! ## 2. Logic Hoạt Động & Bộ Lọc Phòng Ngự 2 Tầng:
//! - **Chỉ báo sử dụng:**
//!   + `squeeze_intensity`: Cường độ nén của biến động thị trường.
//!   + `vol_z_score`: Khối lượng giao dịch gia tăng bất thường (Z-Score).
//!   + `bb_middle`, `bb_lower`, `bb_upper`: Dải Bollinger Bands bao bọc vùng nén.
//!   + `kama_slope_atr`: Độ dốc xu hướng KAMA chuẩn hóa theo ATR để tránh bẫy cản tàu hoặc bắt dao rơi.
//! - **Hệ Thống Phòng Ngự 2 Tầng:**
//!   + Tầng 1 (Price Action & Wick Clearance): Quét râu (%B_low / %B_high) kết hợp lực nến rút chân/đè đầu CLV.
//!     - Long: Râu nến quét sâu vào vùng đáy tích lũy (%B_low <= max_bound) và CLV >= min_clv, close <= bb_middle.
//!     - Short: Râu nến quét cao vào vùng đỉnh phân phối (%B_high >= 1 - max_bound) và CLV <= -min_clv, close >= bb_middle.
//!   + Tầng 2 (Macro Trend Alignment): VETO chặn bắt dao rơi khi `kama_slope_atr` dốc ngược chiều vượt ngưỡng `max_adverse_slope`.
//! - **Thiết lập Vị thế:**
//!   + Long: SL neo dưới đáy nến Spring vi mô: `low - buffer`.
//!   + Short: SL neo trên đỉnh nến Upthrust vi mô: `high + buffer`.
//!   + Take Profit: `None` (để Trailing SL tự động bảo toàn lợi nhuận).

use ferro_trade::strategy::TickContext;
use crate::strategy::sensors::HeliosSensors;
use crate::strategy::core_v3::matrix::MarketMatrixV3;
use crate::strategy::core_v3::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::strategy::core_v3::normalization::{sat_unbounded, sat_ratio_damped, convex_combine};
use crate::strategy::core_v3::risk::RiskManager;

pub struct AbsorptionScanner;

impl TacticalScanner for AbsorptionScanner {
    fn id(&self) -> ScannerId {
        ScannerId::AbsorptionScout
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(AbsorptionScanner)
    }

    fn scan(&self, tick: &TickContext, sensors: &HeliosSensors, matrix: &MarketMatrixV3, config: &HeliosConfigV3) -> Option<Proposal> {
        let i = tick.i;
        if i < 1 {
            return None;
        }
        let abs_cfg = &config.tactical_sniper.absorption;
        
        let raw_vol_z = sensors.vol_z_score.get(i).copied().unwrap_or(0.0);
        let squeeze = matrix.squeeze_intensity.get(i).copied().unwrap_or(0.0);
        let bb_middle = sensors.bb_middle.get(i).copied().unwrap_or(f64::NAN);
        let bb_lower = sensors.bb_lower.get(i).copied().unwrap_or(f64::NAN);
        let bb_upper = sensors.bb_upper.get(i).copied().unwrap_or(f64::NAN);

        if bb_middle.is_nan() || bb_lower.is_nan() || bb_upper.is_nan() || raw_vol_z.is_nan() || squeeze.is_nan() {
            return None;
        }

        let sqz_thresh = abs_cfg.squeeze_threshold.max(0.01);
        let vol_thresh = abs_cfg.vol_z_threshold.max(0.01);

        let high = tick.highs()[i];
        let low = tick.lows()[i];
        let close = tick.closes()[i];
        let candle_range = (high - low).max(1e-5);
        let raw_atr = sensors.atr_sl.get(i).copied().unwrap_or(0.0);
        if !close.is_finite() || close <= 1e-12 || !raw_atr.is_finite() || raw_atr <= 0.0 {
            return None;
        }
        let current_atr = raw_atr.max(1e-12);

        // 🛡️ CHỐT CHẶN BẤT BIẾN (TODO-AUDIT-NEW-36): Bắt buộc Volume phải vượt mức trung bình
        // Triệt tiêu 100% nguy cơ mở lệnh gom hàng khi thị trường chết thanh khoản lúc nửa đêm
        if raw_vol_z <= 0.0 {
            return None;
        }

        // 🛡️ TODO-AUDIT-NEW-176 (ABS-SUB-FRICTIONAL-FILTER): Chốt chặn hộp giá nén nhỏ hơn (1 nến ATR thực tế + 2 nửa hộp phí sàn 2 chiều)
        // Tự động co giãn theo biến động thực tế của từng tài sản/thời điểm mà không dùng số ma thuật 2.5 cứng,
        // đồng thời bảo vệ bb_width > 0.0 tuyệt đối từ đầu hàm cho phép chia %B trên mọi mệnh giá tài sản.
        let bb_width = bb_upper - bb_lower;
        let risk_base = &config.risk_management.risk_base;
        let roundtrip_friction = (2.0 * risk_base.taker_fee_rate + risk_base.slippage_allowance_pct).max(0.0);
        let min_required_width = raw_atr + 2.0 * roundtrip_friction * close;
        if bb_width <= 0.0 || bb_width < min_required_width {
            return None;
        }

        // 🛡️ TODO-AUDIT-NEW-36: Chuẩn hóa biên độ nến qua ATR (phi thứ nguyên, khử số ma thuật sàn 0.10)
        let norm_spread = candle_range / current_atr;
        let f_vol = sat_ratio_damped(raw_vol_z, norm_spread, vol_thresh);

        // 1. Chấm điểm Mềm Cường độ Nén Squeeze & Lực gom Volume qua trọng số DNA squeeze_weight
        let f_sqz = sat_unbounded(squeeze, sqz_thresh);
        let w_sqz = if abs_cfg.squeeze_weight <= 0.0 { 0.50 } else { abs_cfg.squeeze_weight.clamp(0.0, 1.0) };
        let raw_score = convex_combine(&[f_sqz, f_vol], &[w_sqz, 1.0 - w_sqz]);

        if raw_score >= abs_cfg.min_activation_score {
            // 🛡️ TODO-AUDIT-NEW-34 & NEW-35: Dynamic Quant (%B Râu nến + CLV Spring/Upthrust)
            // Khắc phục triệt để nghịch lý hình học nến và lệch pha MTF nến 1m vs BB 15m.
            // Loại bỏ hoàn toàn bộ lọc trễ pha vwma < bb_middle theo TODO-SCN-02.
            let pct_b_close = (close - bb_lower) / bb_width;
            let pct_b_low   = (low - bb_lower) / bb_width;
            let pct_b_high  = (high - bb_lower) / bb_width;
            let clv = (2.0 * close - high - low) / candle_range;

            let spring_tol = abs_cfg.spring_tolerance.max(0.0);
            let min_clv = abs_cfg.min_clv.max(0.0);
            let max_bound = if abs_cfg.max_boundary_pct_b <= 0.0 { 0.40 } else { abs_cfg.max_boundary_pct_b.clamp(0.05, 0.50) };

            // 🛡️ TODO-AUDIT-NEW-49 (ABS-SEQUENCE -> QUANT KINETIC & FLOW DYNAMICS):
            // 1. Gia tốc hãm phanh (Kinetic Deceleration): Vận tốc xu hướng KAMA phải giảm tốc (a > 0 khi Long, a < 0 khi Short)
            let curr_kama_slope = matrix.kama_slope_atr.get(i).copied().unwrap_or(0.0);
            let prev_kama_slope = matrix.kama_slope_atr.get(i - 1).copied().unwrap_or(0.0);
            let kama_deceleration = curr_kama_slope - prev_kama_slope;

            // 2. Dòng tiền đảo chiều (Money Flow Vector Flip): MFI phải ở vùng kiệt sức và bắt đầu quay đầu
            let curr_mfi = sensors.mfi.get(i).copied().unwrap_or(50.0);
            let prev_mfi = sensors.mfi.get(i - 1).copied().unwrap_or(curr_mfi);
            let mfi_thresh = if abs_cfg.mfi_absorption_thresh <= 0.0 { 35.0 } else { abs_cfg.mfi_absorption_thresh.clamp(10.0, 50.0) };

            // - Long (Accumulation Spring / Liquidity Sweep):
            //   + Quét râu: Râu nến (low) nhúng sâu vào vùng đáy tích lũy: pct_b_low <= max_bound
            //   + Lực nến: CLV >= min_clv (rút chân tăng chứng minh cá mập gom hấp thụ)
            //   + 🛡️ TODO-AUDIT-NEW-50 (Wall Defense Reclaim Gate): Đóng cửa phải giữ vững bên trong hoặc trên dải đáy (pct_b_close >= 0.0)
            //   + Chặn trần mua đu đỉnh: pct_b_close <= (max_bound + spring_tol) && close <= bb_middle
            //   + Động lực học: Dòng tiền MFI kiệt sức và bắt đầu tăng (curr_mfi <= mfi_thresh && curr_mfi > prev_mfi)
            //   + Cơ học hãm phanh: Gia tốc KAMA dương (kama_deceleration > 0.0)
            // - Short (Distribution Upthrust / Liquidity Sweep):
            //   + Quét râu: Râu nến (high) nhô cao vào vùng đỉnh phân phối: pct_b_high >= (1.0 - max_bound)
            //   + Lực nến: CLV <= -min_clv (đè đầu giảm chứng minh cá mập xả hàng)
            //   + 🛡️ TODO-AUDIT-NEW-50 (Wall Defense Reclaim Gate): Đóng cửa phải giữ vững bên trong hoặc dưới dải đỉnh (pct_b_close <= 1.0)
            //   + Chặn sàn bán đu đáy: pct_b_close >= (1.0 - max_bound - spring_tol) && close >= bb_middle
            //   + Động lực học: Dòng tiền MFI quá tải và bắt đầu giảm (curr_mfi >= 100 - mfi_thresh && curr_mfi < prev_mfi)
            //   + Cơ học hãm phanh: Gia tốc KAMA âm (kama_deceleration < 0.0)
            let signal_type = if pct_b_low <= max_bound 
                && clv >= min_clv 
                && pct_b_close >= 0.0 
                && pct_b_close <= (max_bound + spring_tol) 
                && close <= bb_middle 
                && curr_mfi <= mfi_thresh 
                && curr_mfi > prev_mfi 
                && kama_deceleration > 0.0
            {
                SignalType::Long
            } else if pct_b_high >= (1.0 - max_bound) 
                && clv <= -min_clv 
                && pct_b_close <= 1.0 
                && pct_b_close >= (1.0 - max_bound - spring_tol) 
                && close >= bb_middle 
                && curr_mfi >= (100.0 - mfi_thresh) 
                && curr_mfi < prev_mfi 
                && kama_deceleration < 0.0
            {
                SignalType::Short
            } else {
                return None;
            };

            // 🛡️ FLAW-REG.9 TẦNG 2: Macro Trend Direction Alignment (100% Dynamic qua DNA)
            // Ngăn chặn triệt để bẫy bắt dao rơi khi xả lũ hoặc cản tàu khi bơm dốc:
            // - Long: Nếu kama_slope < -max_adverse_slope -> VETO cấm bắt dao rơi!
            // - Short: Nếu kama_slope > max_adverse_slope -> VETO cấm cản tàu!
            let kama_slope = matrix.kama_slope_atr.get(i).copied().unwrap_or(0.0);
            let max_adverse = abs_cfg.max_adverse_slope.max(0.01);
            match signal_type {
                SignalType::Long => {
                    if kama_slope < -max_adverse {
                        return None;
                    }
                }
                SignalType::Short => {
                    if kama_slope > max_adverse {
                        return None;
                    }
                }
            }

            let buffer = current_atr * abs_cfg.struct_sl_buffer_atr.max(0.05);

            // 🛡️ TASK-SEN-02: Structural SL neo trực tiếp theo đáy nến Spring (Long) hoặc đỉnh Upthrust (Short) vi mô
            // Xóa bỏ hoàn toàn .min(bb_lower) và .max(bb_upper) để không bị kéo giãn SL theo dải BB khung 1h/4h
            let raw_sl = match signal_type {
                SignalType::Long => low - buffer,
                SignalType::Short => high + buffer,
            };
            let sl = RiskManager::sanitize_structural_sl(
                signal_type == SignalType::Long,
                close,
                raw_sl,
                0.0015,
                buffer,
            );

            return Some(Proposal {
                signal_type,
                raw_score,
                scanner_id: self.id(),
                suggested_sl: Some(sl),
                suggested_tp: None,
            });
        }
        
        None
    }
}

//! # RANGE BOUND SCANNER (FIXED STRUCTURAL BOX VAH/VAL/POC)
//!
//! ## 1. Mục đích:
//! Khai thác trạng thái thị trường đi ngang, tích lũy không có xu hướng (Range-Bound / Choppy Market)
//! dựa trên mô hình Hộp Cấu Trúc Cố Định (Fixed Structural Box) theo chuẩn Auction Market Theory.
//! Thay thế hoàn toàn dải Bollinger Bands động 20 nến co giãn méo mó bằng biên trên VAH, biên dưới VAL
//! và trục giá trị công bằng POC.
//!
//! ## 2. Logic Hoạt Động & Hệ Thống Phòng Ngự Định Lượng:
//! - **Xác lập Hộp:** Quét cực trị N = 40 nến: VAH = max(High), VAL = min(Low), POC = (VAH + VAL) / 2.
//! - **Chốt chặn 1 (Sàn Chi Phí Sinh Tồn):** Chiều cao hộp box_height = VAH - VAL >= 2.0 * ATR.
//! - **Chốt chặn 2 (Dead Zone Exclusion):** Cấm giao dịch trong vùng 50% quanh trục giữa POC (|delta_norm| < 0.50).
//! - **Chốt chặn 3 (Vector Lực Nến CLV):** Đòi hỏi CLV >= +0.35 (Long tại VAL) hoặc CLV <= -0.35 (Short tại VAH).
//! - **Chốt chặn 4 (Chống Cản Tàu / Bắt Dao Rơi):** Cấm Long khi KAMA slope dốc xuống, cấm Short khi KAMA slope dốc lên.
//! - **Chốt Lời & Cắt Lỗ:** TP hướng sang biên đối diện hộp (VAL -> VAH, VAH -> VAL) đạt R:R >= 1.50; SL neo dưới chân râu nến vi mô.

use ferro_trade::strategy::TickContext;
use crate::strategy::sensors::HeliosSensors;
use crate::strategy::core_v3::matrix::MarketMatrixV3;
use crate::strategy::core_v3::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::strategy::core_v3::risk::RiskManager;

pub struct RangeOscScanner;

impl TacticalScanner for RangeOscScanner {
    fn id(&self) -> ScannerId {
        ScannerId::RangeOscillator
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(RangeOscScanner)
    }

    fn scan(&self, tick: &TickContext, sensors: &HeliosSensors, matrix: &MarketMatrixV3, config: &HeliosConfigV3) -> Option<Proposal> {
        let i = tick.i;
        let range_cfg = &config.tactical_sniper.range;
        let lookback = range_cfg.box_lookback.max(10).min(i);
        if lookback < 10 {
            return None;
        }

        let close = tick.closes()[i];
        let high = tick.highs()[i];
        let low = tick.lows()[i];

        if close <= 0.0 || high.is_nan() || low.is_nan() || close.is_nan() {
            return None;
        }

        let current_atr = sensors.atr_sl.get(i).copied().unwrap_or(1.0).max(1e-5);
        let highs = tick.highs();
        let lows = tick.lows();

        // 1. Xác lập Hộp Cấu Trúc Cố Định (Fixed Structural Box) từ cực trị N nến
        // 🛡️ BẢO TỒN HỘP CƠ SỞ: Quét trên cửa sổ [i - lookback .. i - 1] để mốc cản gốc không bị ô nhiễm bởi cú rướn nến i-1 (TODO-AUDIT-NEW-199)
        let mut vah = f64::NEG_INFINITY;
        let mut val = f64::INFINITY;
        let base_end = i.saturating_sub(1);
        for idx in (i - lookback)..base_end {
            let h = highs[idx];
            let l = lows[idx];
            if !h.is_nan() && h > vah { vah = h; }
            if !l.is_nan() && l < val { val = l; }
        }

        if !vah.is_finite() || !val.is_finite() || vah <= val {
            return None;
        }

        let box_height = vah - val;
        // 🛡️ CHỐT CHẶN 1: Sàn chi phí sinh tồn đa tài sản (Max-Envelope Minimum Economic Height - TODO-AUDIT-NEW-198)
        // Bắt buộc biên độ hộp >= max(min_box_atr * ATR, 3.0 * (2 * Fee + Slippage) * Close)
        let min_box_atr = range_cfg.min_box_atr.max(1.0);
        let roundtrip_friction = (2.0 * config.risk_management.risk_base.taker_fee_rate
            + config.risk_management.risk_base.slippage_allowance_pct)
            .max(0.0_f64);
        let min_economic_height = (min_box_atr * current_atr).max(3.0 * roundtrip_friction * close);
        if box_height < min_economic_height {
            return None;
        }

        let poc = (vah + val) * 0.5;

        // 2. Tọa độ phân vị phi thứ nguyên trong hộp: delta_norm in [-1.0, 1.0]
        let delta_norm = ((close - poc) / (0.5 * box_height)).clamp(-1.0, 1.0);

        // 🛡️ CHỐT CHẶN 2: Vùng cấm Dead Zone quanh trục giữa POC (TODO-AUDIT-NEW-198)
        // Triệt tiêu hoàn toàn nguy cơ cào lệnh ở vùng cân bằng quanh POC
        let dead_zone = range_cfg.dead_zone_ratio.clamp(0.25, 0.85);
        if delta_norm.abs() < dead_zone {
            return None;
        }

        // 3. Vector lực từ chối giá phi thứ nguyên (Close Location Value - CLV in [-1.0, 1.0])
        let candle_range = (high - low).max(1e-5);
        let clv = ((2.0 * close - high - low) / candle_range).clamp(-1.0, 1.0);

        let min_clv = range_cfg.min_clv.clamp(0.05, 0.90);
        let buffer = current_atr * range_cfg.struct_sl_buffer_atr.max(0.10);
        // Đường biên tuyến tính liên tục (Continuous Coupling Frontier): tự động đồng bộ thang đo với dead_zone và min_clv
        let effective_min_score = range_cfg
            .min_activation_score
            .max(0.5 * (dead_zone + min_clv));
        let kama_slope = matrix.kama_slope_atr.get(i).copied().unwrap_or(0.0);
        let max_adverse = range_cfg.max_adverse_slope.max(0.01);
        let max_touches = range_cfg.max_boundary_touches.max(2);
        let breakout_vol_z = range_cfg.breakout_vol_z.max(1.0);
        let min_rr = range_cfg.min_rr_ratio.max(1.0);

        // 🛡️ CHỐT CHẶN 5: Bộ Đếm Chu Kỳ Sống Của Hộp (Boundary Touch Counter: Chỉ Đánh Lần 2, 3, 4; Cấm Lần 5+)
        // & Anti-Breakout Directional Volume Veto (TODO-AUDIT-NEW-197)
        let zone_lower = val + 0.15 * box_height;
        let reset_lower = val + 0.30 * box_height;
        let zone_upper = vah - 0.15 * box_height;
        let reset_upper = vah - 0.30 * box_height;

        let vols = tick.volumes();
        let mut sum_vol = 0.0;
        let mut count_vol = 0usize;
        for idx in (i - lookback)..i {
            let v = vols[idx];
            if !v.is_nan() && v > 0.0 {
                sum_vol += v;
                count_vol += 1;
            }
        }
        let avg_box_vol = if count_vol > 0 { sum_vol / (count_vol as f64) } else { 1.0 };
        let start_breakout_idx = i.saturating_sub(2);
        let closes = tick.closes();

        // 4. Định tuyến tín hiệu Long/Short
        if delta_norm <= -dead_zone && close >= val && clv >= min_clv {
            // 🛡️ BỘ ĐẾM CHU KỲ SỐNG: Đếm chu kỳ chạm đáy VAL bằng Schmitt Trigger Hysteresis 15%/30%
            let mut lower_touches = 0usize;
            let mut in_lower_zone = false;
            for idx in (i - lookback)..=i {
                let l = lows[idx];
                if !l.is_nan() && l <= zone_lower {
                    if !in_lower_zone {
                        lower_touches += 1;
                        in_lower_zone = true;
                    }
                } else if !l.is_nan() && l > reset_lower {
                    in_lower_zone = false;
                }
            }

            // Khóa hoàn toàn giao dịch nảy biên khi hộp đã lão hóa (chạm vượt quá max_boundary_touches)
            if lower_touches > max_touches {
                return None;
            }

            // 🛡️ ANTI-BREAKOUT DIRECTIONAL VOLUME VETO: Quét cụm 3 nến gần nhất (i-2..=i)
            // Ngăn chặn cản đầu xe tăng khi có nến xả thủng đáy kèm Volume đột biến
            for idx in start_breakout_idx..=i {
                let vol_z = sensors.vol_z_score.get(idx).copied().unwrap_or(0.0);
                let vol_ratio = if avg_box_vol > 0.0 { vols[idx] / avg_box_vol } else { 0.0 };
                let is_vol_spike = vol_z >= breakout_vol_z || vol_ratio >= 2.5;

                if is_vol_spike {
                    let rng = (highs[idx] - lows[idx]).max(1e-5);
                    let clv_idx = ((2.0 * closes[idx] - highs[idx] - lows[idx]) / rng).clamp(-1.0, 1.0);
                    let is_downward_breakdown = (clv_idx <= -0.70 && closes[idx] <= reset_lower) || closes[idx] < val;
                    if is_downward_breakdown {
                        return None;
                    }
                }
            }

            // 🛡️ CHỐNG BẮT DAO RƠI: Cấm Long khi KAMA slope dốc xuống mạnh
            if kama_slope < -max_adverse {
                return None;
            }

            let raw_score = (0.5 * delta_norm.abs() + 0.5 * clv).clamp(0.0, 1.0);
            if raw_score < effective_min_score {
                return None;
            }

            // 🛡️ BẢO VỆ CỰC TRỊ CỤM NẾN: Neo SL dưới đáy thấp nhất của cả đợt nhúng (nến i và nến i-1) (TODO-AUDIT-NEW-199)
            let prev_idx = i.saturating_sub(1);
            let low_anchor = low.min(lows[prev_idx]);
            let raw_sl = low_anchor - buffer;
            let fallback_buf = buffer.max(current_atr * 0.20);
            let sl = RiskManager::sanitize_structural_sl(true, close, raw_sl, 0.0015, fallback_buf);
            let tp = vah; // Chốt lời sang biên đối diện hộp (Value Area High)

            // 🛡️ BỘ LỌC KỲ VỌNG TOÁN HỌC: Bắt buộc R:R >= min_rr_ratio (Tự động lọc nến quét râu quá sâu / dao rơi)
            let reward = (tp - close).max(0.0);
            let risk = (close - sl).max(1e-5);
            if reward / risk < min_rr {
                return None;
            }

            return Some(Proposal {
                signal_type: SignalType::Long,
                raw_score,
                scanner_id: self.id(),
                suggested_sl: Some(sl),
                suggested_tp: Some(tp),
            });
        } else if delta_norm >= dead_zone && close <= vah && clv <= -min_clv {
            // 🛡️ BỘ ĐẾM CHU KỲ SỐNG: Đếm chu kỳ chạm đỉnh VAH bằng Schmitt Trigger Hysteresis 15%/30%
            let mut upper_touches = 0usize;
            let mut in_upper_zone = false;
            for idx in (i - lookback)..=i {
                let h = highs[idx];
                if !h.is_nan() && h >= zone_upper {
                    if !in_upper_zone {
                        upper_touches += 1;
                        in_upper_zone = true;
                    }
                } else if !h.is_nan() && h < reset_upper {
                    in_upper_zone = false;
                }
            }

            // Khóa hoàn toàn giao dịch nảy biên khi hộp đã lão hóa (chạm vượt quá max_boundary_touches)
            if upper_touches > max_touches {
                return None;
            }

            // 🛡️ ANTI-BREAKOUT DIRECTIONAL VOLUME VETO: Quét cụm 3 nến gần nhất (i-2..=i)
            // Ngăn chặn cản đầu tên lửa khi có nến mua bứt phá đỉnh kèm Volume đột biến
            for idx in start_breakout_idx..=i {
                let vol_z = sensors.vol_z_score.get(idx).copied().unwrap_or(0.0);
                let vol_ratio = if avg_box_vol > 0.0 { vols[idx] / avg_box_vol } else { 0.0 };
                let is_vol_spike = vol_z >= breakout_vol_z || vol_ratio >= 2.5;

                if is_vol_spike {
                    let rng = (highs[idx] - lows[idx]).max(1e-5);
                    let clv_idx = ((2.0 * closes[idx] - highs[idx] - lows[idx]) / rng).clamp(-1.0, 1.0);
                    let is_upward_breakout = (clv_idx >= 0.70 && closes[idx] >= reset_upper) || closes[idx] > vah;
                    if is_upward_breakout {
                        return None;
                    }
                }
            }

            // 🛡️ CHỐNG CẢN TÀU: Cấm Short khi KAMA slope dốc lên mạnh
            if kama_slope > max_adverse {
                return None;
            }

            let raw_score = (0.5 * delta_norm.abs() + 0.5 * (-clv)).clamp(0.0, 1.0);
            if raw_score < effective_min_score {
                return None;
            }

            // 🛡️ BẢO VỆ CỰC TRỊ CỤM NẾN: Neo SL trên đỉnh cao nhất của cả đợt vọt xà UTAD (nến i và nến i-1) (TODO-AUDIT-NEW-199)
            let prev_idx = i.saturating_sub(1);
            let high_anchor = high.max(highs[prev_idx]);
            let raw_sl = high_anchor + buffer;
            let fallback_buf = buffer.max(current_atr * 0.20);
            let sl = RiskManager::sanitize_structural_sl(false, close, raw_sl, 0.0015, fallback_buf);
            let tp = val; // Chốt lời sang biên đối diện hộp (Value Area Low)

            // 🛡️ BỘ LỌC KỲ VỌNG TOÁN HỌC: Bắt buộc R:R >= min_rr_ratio (Tự động lọc nến quét râu quá sâu / tên lửa)
            let reward = (close - tp).max(0.0);
            let risk = (sl - close).max(1e-5);
            if reward / risk < min_rr {
                return None;
            }

            return Some(Proposal {
                signal_type: SignalType::Short,
                raw_score,
                scanner_id: self.id(),
                suggested_sl: Some(sl),
                suggested_tp: Some(tp),
            });
        }

        None
    }
}

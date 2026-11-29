//! # RANGE OSCILLATOR SCANNER (FIXED STRUCTURAL BOX VAH/VAL/POC — PHƯƠNG ÁN C+)
//!
//! ## 1. Mục đích:
//! Khai thác trạng thái thị trường **đi ngang có biên độ rõ ràng (không bị nén chặt)** dựa trên mô hình
//! Hộp Cấu Trúc Cố Định `[VAL, VAH]` quanh trục cân bằng `POC = (VAL + VAH) / 2`.
//! Tự rút lui khi độ nén `squeeze_intensity > max_squeeze_intensity` để tách biệt hoàn toàn với `AbsorptionScout`.
//!
//! ## 2. Luồng xử lý 4 bước (KISS, 0 số ma thuật, Universal cho Crypto / Forex / Chứng khoán):
//! - **Bước 1 (Bối cảnh không nén & an toàn số học):** Chặn `NaN/Inf`, nến phẳng (`<= 1e-12` an toàn cho token `$0.000010`),
//!   kiểm tra `squeeze_intensity <= max_squeeze_intensity`, và chỉ chặn nến chết `volume <= 0` khi dữ liệu có thanh khoản (`vol_sma > 0`).
//! - **Bước 2 (Hộp ngang thật & bằng chứng hồi `POC`):** Quét hộp cố định `[VAL, VAH]` trên `(i - lookback)..(i - 1)`
//!   (bảo toàn cú Spring/UTAD 1–2 nến), kiểm tra sàn kinh tế đa tài sản (`max(min_box_atr * ATR, 3 * Friction * Close)`),
//!   yêu cầu râu cụm nến sát vách `edge_thresh = 0.5 * (1 + dead_zone)` và tồn tại nhịp hồi về `POC` (`t2 > t1`) để chặn cầu thang 1 chiều.
//! - **Bước 3 (Anti-Breakout & Anti-Falling Knife):** Chặn bẫy retest sau nến `i - 1` đóng cửa phá vách hộp kèm `vol_z_score >= breakout_vol_z`,
//!   và chặn đi ngược lực định hướng vĩ mô (`directional_force` hữu hạn & trong ngưỡng `max_adverse_force`).
//! - **Bước 4 (Điểm Universal `Orderflow`, SL ngoài vách hộp & R:R hình học):** Kết hợp `Orderflow` ($O(1)$ từ `init()`) công bằng giữa Crypto và Forex
//!   kèm phạt mềm bình phương `(1 + flow_dir)^2` khi ngược dòng tiền; neo SL ra ngoài vách hộp và đảm bảo `R:R >= min_rr_ratio`.

use crate::arbiter::{Proposal, ScannerId, SignalType, TacticalScanner};
use crate::config::HeliosConfigV3;
use crate::matrix::MarketMatrixV3;
use crate::risk::RiskManager;
use crate::sensors::HeliosSensors;
use ferro_trade::strategy::TickContext;

pub struct RangeOscScanner;

impl TacticalScanner for RangeOscScanner {
    fn id(&self) -> ScannerId {
        ScannerId::RangeOscillator
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(RangeOscScanner)
    }

    fn scan(
        &self,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        config: &HeliosConfigV3,
    ) -> Option<Proposal> {
        let i = tick.i;
        let range_cfg = &config.tactical_sniper.range;
        let lookback = range_cfg.box_lookback.clamp(20, 240).min(i);
        if lookback < 10 {
            return None;
        }

        // =========================================================================
        // BƯỚC 1: GUARD SỐ HỌC, DNA, BỐI CẢNH KHÔNG NÉN & CHỐNG NẾN CHẾT THANH KHOẢN
        // =========================================================================
        if !range_cfg.max_squeeze_intensity.is_finite()
            || !range_cfg.struct_sl_buffer_atr.is_finite()
            || !range_cfg.max_adverse_force.is_finite()
            || !range_cfg.min_box_atr.is_finite()
            || !range_cfg.dead_zone_ratio.is_finite()
            || !range_cfg.min_clv.is_finite()
            || !range_cfg.breakout_vol_z.is_finite()
            || !range_cfg.box_shock_atr_threshold.is_finite()
            || !range_cfg.min_activation_score.is_finite()
            || !range_cfg.min_rr_ratio.is_finite()
        {
            return None;
        }

        let opens = tick.opens();
        let highs = tick.highs();
        let lows = tick.lows();
        let closes = tick.closes();
        let vols = tick.volumes();

        let open = opens.get(i).copied().unwrap_or(f64::NAN);
        let high = highs.get(i).copied().unwrap_or(f64::NAN);
        let low = lows.get(i).copied().unwrap_or(f64::NAN);
        let close = closes.get(i).copied().unwrap_or(f64::NAN);
        let candle_range = high - low;
        let atr_signal = sensors.atr_signal.get(i).copied().unwrap_or(f64::NAN);
        let atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);

        // Chốt <= 1e-12 thay cho .max(1e-5) để bảo toàn độ chính xác RegCLV/SL cho cả token giá siêu nhỏ ($0.000010)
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
        {
            return None;
        }

        // Quy đổi `atr_signal` xuống khung cơ sở theo `.to_seconds()` (tách biệt hoàn toàn `atr_sl` Tầng Risk)
        let atr_sig_secs = config.indicators.atr_signal.timeframe.to_seconds().max(1) as f64;
        let base_secs = sensors.base_bar_secs_or(tick).max(1.0);
        let atr_sig_scale = (atr_sig_secs / base_secs).max(1.0).sqrt();
        let base_equiv_atr = atr_signal / atr_sig_scale;
        if !base_equiv_atr.is_finite() || base_equiv_atr <= 0.0 {
            return None;
        }

        // Tách biệt hoàn toàn với AbsorptionScout (2B): thị trường đang nén chặt hoặc thiếu dữ liệu squeeze (NaN) thì RangeOscillator rút lui
        let max_squeeze = range_cfg.max_squeeze_intensity.clamp(0.30, 0.90);
        let squeeze = matrix.squeeze_intensity.get(i).copied().unwrap_or(f64::NAN);
        if !squeeze.is_finite() || squeeze > max_squeeze {
            return None;
        }

        // Thanh khoản đa thị trường đồng bộ 5/5 scanner: cho phép nảy biên yên ả (không ép vol_z > 0), chỉ chặn nến chết 0-volume khi sàn có thanh khoản
        let prev_idx = i.saturating_sub(1);
        let current_vol = vols.get(i).copied().unwrap_or(f64::NAN);
        let vol_sma = sensors.vol_sma.get(i).copied().unwrap_or(f64::NAN);
        let cur_vz = sensors.vol_z_score.get(i).copied().unwrap_or(f64::NAN);
        let prev_vz = sensors.vol_z_score.get(prev_idx).copied().unwrap_or(f64::NAN);
        let has_volume =
            (vol_sma.is_finite() && vol_sma > 0.0) || cur_vz.is_finite() || prev_vz.is_finite();
        if has_volume && (!current_vol.is_finite() || current_vol <= 0.0) {
            return None;
        }

        // =========================================================================
        // BƯỚC 2: XÁC LẬP HỘP CỐ ĐỊNH [VAL, VAH] & BẰNG CHỨNG ĐI NGANG QUA TRỤC POC
        // =========================================================================
        // Quét cửa sổ cơ sở (i - lookback)..(i - 1) để mốc cản gốc không bị nến i - 1 làm méo (bảo toàn Spring/UTAD 1–2 nến)
        // Guard 7 [H-V3-19] ("Hộp sạch sau cú sốc"): Dùng gen riêng `box_shock_atr_threshold` trong `TacticalRangeParams`
        // (tách sạch khỏi `FlashCrashBreaker`) và so sánh `True Range(idx)` với `atr_signal[idx - 1]` đúng trục thời gian.
        // Nếu xuất hiện nến sốc -> cắt bỏ quá khứ từ `idx` trở về trước; nếu đoạn sau cú sốc `< 10` nến -> đứng ngoài chờ hộp mới.
        let base_end = prev_idx;
        let shock_thresh = range_cfg.box_shock_atr_threshold.clamp(3.50, 10.00);
        let mut box_start = i - lookback;
        for idx in ((i - lookback)..base_end).rev() {
            let h = highs.get(idx).copied().unwrap_or(f64::NAN);
            let l = lows.get(idx).copied().unwrap_or(f64::NAN);
            if !h.is_finite() || !l.is_finite() || h < l {
                continue;
            }
            let tr = if idx > 0 {
                let pc = closes.get(idx - 1).copied().unwrap_or(f64::NAN);
                if pc.is_finite() && pc > 0.0 {
                    (h - l).max((h - pc).abs()).max((l - pc).abs())
                } else {
                    h - l
                }
            } else {
                h - l
            };
            let prev_atr_sig = if idx > 0 {
                sensors.atr_signal.get(idx - 1).copied().unwrap_or(f64::NAN)
            } else {
                sensors.atr_signal.get(0).copied().unwrap_or(f64::NAN)
            };
            if prev_atr_sig.is_finite() && prev_atr_sig > 0.0 {
                let prev_base_atr = prev_atr_sig / atr_sig_scale;
                if tr.is_finite() && prev_base_atr.is_finite() && tr >= shock_thresh * prev_base_atr {
                    box_start = idx + 1;
                    break;
                }
            }
        }
        if base_end.saturating_sub(box_start) < 10 {
            return None;
        }

        let mut vah = f64::NEG_INFINITY;
        let mut val = f64::INFINITY;
        for idx in box_start..base_end {
            let h = highs.get(idx).copied().unwrap_or(f64::NAN);
            let l = lows.get(idx).copied().unwrap_or(f64::NAN);
            if h.is_finite() && h > vah {
                vah = h;
            }
            if l.is_finite() && l < val {
                val = l;
            }
        }

        if !vah.is_finite() || !val.is_finite() || vah <= val {
            return None;
        }

        let box_height = vah - val;
        if !box_height.is_finite() || box_height <= 1e-12 {
            return None;
        }

        // Sàn kinh tế đa tài sản: biên độ hộp phải vượt cả ngưỡng `atr_signal` lẫn 3x ma sát hiệu dụng (gồm live_spread_pct)
        let min_box_atr = range_cfg.min_box_atr.clamp(1.50, 5.00);
        let roundtrip_friction = RiskManager::effective_friction(&config.risk_management.risk_base);
        let min_economic_height = (min_box_atr * atr_signal).max(3.0 * roundtrip_friction * close);
        if box_height < min_economic_height {
            return None;
        }

        let poc = (vah + val) * 0.5;
        let half_box = 0.5 * box_height;
        let delta_norm = ((close - poc) / half_box).clamp(-1.0, 1.0);

        // Vùng cấm quanh trục giữa POC & ngưỡng sát vách hộp tự suy ra từ dead_zone (0 số ma thuật)
        let dead_zone = range_cfg.dead_zone_ratio.clamp(0.25, 0.75);
        if delta_norm.abs() < dead_zone {
            return None;
        }
        let edge_thresh = 0.5 * (1.0 + dead_zone);

        // Lực rút chân/đè đầu chuẩn hóa RegCLV in [-1.0, +1.0] theo base_equiv_atr (diệt nhiễu 1-tick)
        let reg_clv = ((2.0 * close - high - low) / candle_range.max(base_equiv_atr)).clamp(-1.0, 1.0);
        let min_clv = range_cfg.min_clv.clamp(0.10, 0.90);

        let prev_low = lows.get(prev_idx).copied().unwrap_or(f64::NAN);
        let prev_high = highs.get(prev_idx).copied().unwrap_or(f64::NAN);
        let prev_close = closes.get(prev_idx).copied().unwrap_or(f64::NAN);
        if !prev_low.is_finite()
            || !prev_high.is_finite()
            || !prev_close.is_finite()
            || prev_low <= 1e-12
            || prev_high < prev_low
            || prev_close <= 1e-12
        {
            return None;
        }

        // Cụm râu cực trị 2 nến (i và i - 1) để vừa bảo toàn Spring/UTAD 2 nến vừa cấm vào lệnh lơ lửng xa vách
        let low_anchor = low.min(prev_low);
        let high_anchor = high.max(prev_high);
        let low_anchor_norm = (low_anchor - poc) / half_box;
        let high_anchor_norm = (high_anchor - poc) / half_box;

        let is_long = if delta_norm <= -dead_zone
            && close >= val
            && reg_clv >= min_clv
            && low_anchor_norm <= -edge_thresh
        {
            true
        } else if delta_norm >= dead_zone
            && close <= vah
            && reg_clv <= -min_clv
            && high_anchor_norm >= edge_thresh
        {
            false
        } else {
            return None;
        };

        // Chống xu hướng cầu thang 1 chiều: phải có bằng chứng hộp từng chạm vách tại t1 rồi hồi tới trục POC ở t2 > t1
        // Lưu ý thứ tự: kiểm tra `if seen_edge && h >= poc` TRƯỚC `if l_norm <= -edge_thresh` để không bỏ sót nến thân rộng
        let mut seen_edge = false;
        let mut poc_recovered = false;
        for idx in box_start..base_end {
            let h = highs.get(idx).copied().unwrap_or(f64::NAN);
            let l = lows.get(idx).copied().unwrap_or(f64::NAN);
            if !h.is_finite() || !l.is_finite() {
                continue;
            }
            if is_long {
                if seen_edge && h >= poc {
                    poc_recovered = true;
                    break;
                }
                if (l - poc) / half_box <= -edge_thresh {
                    seen_edge = true;
                }
            } else {
                if seen_edge && l <= poc {
                    poc_recovered = true;
                    break;
                }
                if (h - poc) / half_box >= edge_thresh {
                    seen_edge = true;
                }
            }
        }
        if !poc_recovered {
            return None;
        }

        // =========================================================================
        // BƯỚC 3: ANTI-BREAKOUT THUẦN VOL_Z TẠI (i - 1) & ANTI-FALLING KNIFE
        // =========================================================================
        // Chỉ cần kiểm tra trực tiếp tại prev_idx = i - 1 (các nến <= i - 2 nằm trong hộp nên không thể đóng ngoài [VAL, VAH])
        let breakout_vol_z = range_cfg.breakout_vol_z.clamp(1.50, 3.50);
        if prev_vz.is_finite()
            && prev_vz >= breakout_vol_z
            && ((is_long && prev_close < val) || (!is_long && prev_close > vah))
        {
            return None;
        }

        // Chống bắt dao rơi / cản tàu bằng trục lực định hướng vĩ mô
        // Nếu matrix.directional_force[i] tường minh là NaN/Inf thì chặn thẳng, tránh bị fallback nuốt thành 0.0
        if matches!(matrix.directional_force.get(i), Some(&v) if !v.is_finite()) {
            return None;
        }
        let dir_force = matrix.directional_force_or(i, sensors);
        if !dir_force.is_finite() {
            return None;
        }
        let max_adverse = range_cfg.max_adverse_force.clamp(0.00, 0.50);
        if (is_long && dir_force < -max_adverse) || (!is_long && dir_force > max_adverse) {
            return None;
        }

        // =========================================================================
        // BƯỚC 4: CHẤM ĐIỂM UNIVERSAL ORDERFLOW, SL NGOÀI VÁCH HỘP & R:R HÌNH HỌC
        // =========================================================================
        let clv_dir = if is_long { reg_clv } else { -reg_clv };
        // Đọc dòng tiền thực tế O(1) từ init() (NaN trên Forex/Chứng khoán -> giữ thuần clv_dir, không phạt oan)
        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        let (f_conv, flow_penalty) = if flow_imb.is_finite() {
            let flow_dir = if is_long { flow_imb } else { -flow_imb };
            // 50/50 Crypto (flow_dir = 0) ngang điểm tuyệt đối với Forex; thuận dòng cộng nửa khoảng trống để chống bão hòa 1.00
            let conv = clv_dir + 0.5 * (1.0 - clv_dir) * flow_dir.clamp(0.0, 1.0);
            // Phạt mềm bình phương khi dòng tiền Taker chủ động đi ngược hướng vào lệnh
            let pen = if flow_dir < 0.0 {
                (1.0 + flow_dir).clamp(0.0, 1.0).powi(2)
            } else {
                1.0
            };
            (conv, pen)
        } else {
            (clv_dir, 1.0)
        };

        let raw_score = ((0.5 * delta_norm.abs() + 0.5 * f_conv) * flow_penalty).clamp(0.0, 1.0);
        if raw_score < range_cfg.min_activation_score {
            return None;
        }

        // Neo SL ra hẳn ngoài vách hộp & râu cực trị bằng `atr_sl` độc quyền Tầng Risk
        let buffer = atr_sl * range_cfg.struct_sl_buffer_atr.clamp(0.10, 2.50);
        let (signal_type, raw_sl, tp) = if is_long {
            (SignalType::Long, low_anchor.min(val) - buffer, vah)
        } else {
            (SignalType::Short, high_anchor.max(vah) + buffer, val)
        };
        let min_sl_pct = RiskManager::min_sl_dist_pct(&config.risk_management.risk_base);
        let sl = RiskManager::sanitize_structural_sl(is_long, close, raw_sl, min_sl_pct, buffer);

        // NOTE: Giữ bất biến hình học hộp `R:R >= min_rr_ratio` (Arbiter::ev_hurdle chỉ kiểm tra `|TP - Price| / Price`, không kiểm tra R:R)
        let min_rr = range_cfg.min_rr_ratio.max(1.0);
        let reward = if is_long { tp - close } else { close - tp };
        let risk = if is_long { close - sl } else { sl - close };
        if !risk.is_finite() || risk <= 1e-12 || !reward.is_finite() || reward <= 0.0 {
            return None;
        }
        if reward / risk < min_rr {
            return None;
        }

        Some(Proposal {
            signal_type,
            raw_score,
            scanner_id: self.id(),
            suggested_sl: Some(sl),
            suggested_tp: Some(tp),
        })
    }
}

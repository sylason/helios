//! # TREND PULLBACK SCANNER (TREND_PB)
//!
//! ## 1. Mục đích:
//! Bắt các nhịp hồi quy có kiểm soát (Pullback / Retracement) thuận theo trục xu hướng vĩ mô
//! được dẫn dắt bởi KAMA (Kaufman Adaptive Moving Average). Mục tiêu là "Mua khi giá giảm trong Trend tăng,
//! Bán khi giá tăng trong Trend giảm" tại các vùng hỗ trợ/kháng cự động.
//!
//! ## 2. Logic Hoạt Động & Bộ Lọc 3 Tầng An Toàn:
//! - **Chỉ báo sử dụng:**
//!   + `kama_slope_atr`: Độ dốc chuẩn hóa của KAMA làm la bàn xu hướng.
//!   + `kama_mid`: Đường trung vị KAMA đóng vai trò hỗ trợ/kháng cự động.
//!   + `stoch_trend_k`: Stochastic nhận diện nhịp hạ nhiệt tạm thời của giá.
//!   + `rsi_trend`: Trần/Sàn RSI bảo vệ chống mua đu đỉnh hoặc bán đu đáy.
//!   + `clv` (Close Location Value): Đạo hàm vị trí nến xác nhận nến phản ứng thuận chiều.
//! - **Quy trình Chấm Điểm & Phê Duyệt:**
//!   + Bước 1: Kiểm tra độ dốc KAMA đủ mạnh (`|kama_slope| >= slope_thresh`).
//!   + Bước 2: Kiểm tra khoảng cách `delta_kama` nằm trong hộp an toàn `[-inval_floor, max_dist]`.
//!   + Bước 3: Stochastic đã hạ nhiệt + RSI chưa chạm trần cực đại.
//!   + Bước 4: CLV xác nhận đóng nến thuận chiều (Long cấm nến đỏ, Short cấm nến xanh).
//! - **Thiết lập Vị thế:**
//!   + Long: `suggested_sl` neo dưới đáy nhịp hồi hoặc hỗ trợ KAMA: `low.min(kama_mid) - buffer`.
//!   + Short: `suggested_sl` neo trên đỉnh nhịp hồi hoặc kháng cự KAMA: `high.max(kama_mid) + buffer`.
//!   + Take Profit: `None` (để Trailing Stop Loss trong `RiskManager` tự động thả diều lợi nhuận).

use ferro_trade::strategy::TickContext;
use crate::strategy::sensors::HeliosSensors;
use crate::strategy::core_v3::matrix::MarketMatrixV3;
use crate::strategy::core_v3::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::strategy::core_v3::normalization::{sat_unbounded, sat_proximity, convex_combine};
use crate::strategy::core_v3::risk::RiskManager;

pub struct TrendPBScanner;

impl TacticalScanner for TrendPBScanner {
    fn id(&self) -> ScannerId {
        ScannerId::TrendPullback
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(TrendPBScanner)
    }

    fn scan(&self, tick: &TickContext, sensors: &HeliosSensors, matrix: &MarketMatrixV3, config: &HeliosConfigV3) -> Option<Proposal> {
        let i = tick.i;
        let pb_cfg = &config.tactical_sniper.pullback;
        
        let kama_slope = matrix.kama_slope_atr.get(i).copied()
            .unwrap_or_else(|| {
                sensors.kama_slope_adj.get(i).copied()
                    .map(|s| (s / 0.20).clamp(-1.0, 1.0))
                    .unwrap_or(0.0)
            });
        let kama_mid = sensors.kama_mid.get(i).copied().unwrap_or(f64::NAN);
        let stoch_k = sensors.stoch_trend_k.get(i).copied().unwrap_or(f64::NAN);
        let rsi = sensors.rsi_trend.get(i).copied().unwrap_or(f64::NAN);
        let z_score = sensors.z_score.get(i).copied().unwrap_or(0.0);
        let squeeze = matrix.squeeze_intensity.get(i).copied().unwrap_or(0.0);

        if kama_slope.is_nan() || kama_mid.is_nan() || stoch_k.is_nan() || rsi.is_nan() || z_score.is_nan() || squeeze.is_nan() {
            return None;
        }

        let slope_thresh = pb_cfg.kama_slope_threshold.max(1e-4);
        if kama_slope.abs() < slope_thresh {
            return None; // Độ dốc KAMA chưa đủ mạnh để hình thành xu hướng
        }

        let close = tick.closes()[i];
        let low = tick.lows()[i];
        let high = tick.highs()[i];

        // 🧱 PHÒNG THỦ CHOP ZONE & NGOẠI LỆ CỜ TIẾP DIỄN (HIGH TIGHT / CONTINUATION FLAG):
        // Chop Zone là đất diễn của range_osc; TrendPB chỉ vượt trần Squeeze khi xung lực dốc KAMA
        // vượt trội (>= 2x threshold) và giá nến giữ vững phía trên trục KAMA_mid (Long) hoặc dưới KAMA_mid (Short).
        let is_continuation_flag = kama_slope.abs() >= 2.0 * slope_thresh
            && ((kama_slope > 0.0 && close >= kama_mid) || (kama_slope < 0.0 && close <= kama_mid));

        if squeeze > pb_cfg.max_squeeze_intensity && !is_continuation_flag {
            return None;
        }

        let current_atr = sensors.atr_sl.get(i).copied().unwrap_or(1.0).max(1e-5);
        let buffer_mult = pb_cfg.struct_sl_buffer_atr.clamp(0.10, 2.00);
        let buffer = current_atr * buffer_mult;

        // 🧭 Quy đổi ATR vi mô sang hệ quy chiếu khung thời gian KAMA (Scale-Invariant MTF ATR):
        // sqrt(T_kama / T_atr) bảo đảm delta_kama luôn nhất quán dù KAMA chạy ở 15m, 1h hay 4h (TODO-SEM-02 / TODO-AUDIT-NEW-38)
        let kama_tf_mins = config.indicators.kama.timeframe.to_minutes().max(1) as f64;
        let atr_tf_mins = config.indicators.atr.timeframe.to_minutes().max(1) as f64;
        let kama_equiv_atr = (current_atr * (kama_tf_mins / atr_tf_mins).max(1.0).sqrt()).max(1e-5);
        let max_dist = pb_cfg.max_pullback_dist_atr.max(0.10);
        let inval_floor = pb_cfg.invalidation_buffer_atr.max(0.05);

        let cmo = sensors.cmo_micro.get(i).copied().unwrap_or(0.0);
        let prev_cmo = if i >= 1 {
            sensors.cmo_micro.get(i - 1).copied().unwrap_or(cmo)
        } else {
            cmo
        };

        // Đạo hàm vi phân gradient nến: Close Location Value (CLV) [-1.0, +1.0]
        let tr_span = (high - low).max(1e-6);
        let clv = (2.0 * close - (high + low)) / tr_span;

        let f_slope = sat_unbounded(kama_slope.abs(), slope_thresh);

        // -------------------------------------------------------------------------
        // 1. CHIẾN ĐỘI PULLBACK LONG (KAMA Dốc Lên + Hồi Quy Vi Mô + Lực Cầu Rút Chân)
        // -------------------------------------------------------------------------
        if kama_slope > slope_thresh {
            // 🛡️ CHỐT CHẶN VETO CẤU TRÚC BẬC THANG DOW (TODO-AUDIT-NEW-52):
            // Bảo vệ đáy sóng xoay chiều Higher Low (Swing Low cũ). Nếu giá đâm thủng đáy này -> VETO!
            let dow_floor = sensors.dow_floor.get(i).copied().unwrap_or(f64::NAN);
            if dow_floor.is_nan() || close < dow_floor {
                return None;
            }

            // 🛡️ CHỐT CHẶN TỶ LỆ HỒI QUY CỰC ĐẠI (TODO-AUDIT-NEW-180 Part 1):
            // Đo biên độ sóng đẩy impulse_range = impulse_ceiling - impulse_floor
            // retrace_ratio = (impulse_ceiling - close) / impulse_range <= max_retracement_ratio
            let imp_floor = sensors.impulse_floor.get(i).copied().unwrap_or(f64::NAN);
            let imp_ceiling = sensors.impulse_ceiling.get(i).copied().unwrap_or(f64::NAN);
            if !imp_floor.is_finite() || !imp_ceiling.is_finite() || imp_ceiling <= imp_floor {
                return None;
            }
            let impulse_range = (imp_ceiling - imp_floor).max(current_atr * 0.1);
            let retrace_ratio = ((imp_ceiling - close) / impulse_range).clamp(0.0, 2.0);
            if retrace_ratio > pb_cfg.max_retracement_ratio {
                return None;
            }

            // 🛡️ CHỐT CHẶN BẤT ĐỐI XỨNG VẬN TỐC SÓNG (TODO-AUDIT-NEW-180 Part 2):
            // cmo_trend_wave [-1.0, 1.0]: Nếu nhịp hồi xả dốc đứng (thác đổ), cmo < min_wave_cmo -> VETO!
            let wave_cmo = sensors.cmo_trend_wave.get(i).copied().unwrap_or(f64::NAN);
            if !wave_cmo.is_finite() || wave_cmo < pb_cfg.min_wave_cmo {
                return None;
            }

            // 🛡️ CHỐT CHẶN DÒNG TIỀN TÍCH LŨY / CẠN CUNG NO-SUPPLY (TODO-AUDIT-NEW-179):
            // cmf_trend [-1.0, 1.0]: Nếu xuất hiện áp lực xả hàng độc hại (toxic flow), cmf < min_cmf_trend -> VETO!
            let cmf_val = sensors.cmf_trend.get(i).copied().unwrap_or(f64::NAN);
            if !cmf_val.is_finite() || cmf_val < pb_cfg.min_cmf_trend {
                return None;
            }

            // 🛡️ CHỐT CHẶN KHOẢNG CÁCH KAMA (TODO-AUDIT-NEW-38):
            // delta_kama < -inval_floor: Giá đâm thủng sâu qua hỗ trợ KAMA (Breakdown Trap) -> VETO!
            // delta_kama > max_dist: Giá lơ lửng trên không trung xa KAMA (Floating Ghost Pullback) -> VETO!
            let delta_kama = (close - kama_mid) / kama_equiv_atr;
            if delta_kama < -inval_floor || delta_kama > max_dist {
                return None;
            }

            // 🛡️ CHỐT CHẶN BIÊN ĐỘ (BOUNDARY GUARD): Chống mua đu đỉnh Climax phân phối (Z > max_boundary_z)
            if z_score > pb_cfg.max_boundary_z {
                return None;
            }

            // Chốt chặn 1: Vùng hạ nhiệt Stochastic vi mô & Trần RSI an toàn (Single Responsibility)
            let stoch_thresh = pb_cfg.stoch_pullback_thresh.max(1.0);
            if stoch_k > stoch_thresh || rsi > pb_cfg.rsi_max_cap {
                return None;
            }

            // 🛡️ Chốt chặn 2: Xác nhận nảy lên thuận xu hướng vi mô (CMO 1m & CLV >= min_clv - TODO-AUDIT-NEW-52)
            if cmo < prev_cmo || clv < pb_cfg.min_clv {
                return None;
            }

            let f_dist = sat_proximity(delta_kama.abs(), max_dist);
            let f_stoch = sat_proximity(stoch_k, stoch_thresh);
            let f_clv = ((clv - pb_cfg.min_clv) / (1.0 - pb_cfg.min_clv).max(1e-4)).clamp(0.0, 1.0);
            let score_long = convex_combine(&[f_slope, f_dist, f_stoch, f_clv], &[0.35, 0.25, 0.20, 0.20]);

            if score_long >= pb_cfg.min_activation_score {
                // 🛡️ Structural SL neo thích ứng ra ngoài đáy sóng xoay chiều Dow và đáy nến vi mô + đệm ATR
                let struct_floor = dow_floor.min(low);
                let sl = RiskManager::sanitize_structural_sl(true, close, struct_floor - buffer, 0.0015, buffer);

                return Some(Proposal {
                    signal_type: SignalType::Long,
                    raw_score: score_long,
                    scanner_id: self.id(),
                    suggested_sl: Some(sl),
                    suggested_tp: None,
                });
            }
        }
        // -------------------------------------------------------------------------
        // 2. CHIẾN ĐỘI PULLBACK SHORT (KAMA Dốc Xuống + Hồi Quy Vi Mô + Lực Cung Đè Đỉnh)
        // -------------------------------------------------------------------------
        else if kama_slope < -slope_thresh {
            // 🛡️ CHỐT CHẶN VETO CẤU TRÚC BẬC THANG DOW (TODO-AUDIT-NEW-52):
            // Bảo vệ đỉnh sóng xoay chiều Lower High (Swing High cũ). Nếu giá đâm thủng đỉnh này -> VETO!
            let dow_ceiling = sensors.dow_ceiling.get(i).copied().unwrap_or(f64::NAN);
            if dow_ceiling.is_nan() || close > dow_ceiling {
                return None;
            }

            // 🛡️ CHỐT CHẶN TỶ LỆ HỒI QUY CỰC ĐẠI (TODO-AUDIT-NEW-180 Part 1):
            // Đo biên độ sóng đẩy impulse_range = impulse_ceiling - impulse_floor
            // retrace_ratio = (close - impulse_floor) / impulse_range <= max_retracement_ratio
            let imp_floor = sensors.impulse_floor.get(i).copied().unwrap_or(f64::NAN);
            let imp_ceiling = sensors.impulse_ceiling.get(i).copied().unwrap_or(f64::NAN);
            if !imp_floor.is_finite() || !imp_ceiling.is_finite() || imp_ceiling <= imp_floor {
                return None;
            }
            let impulse_range = (imp_ceiling - imp_floor).max(current_atr * 0.1);
            let retrace_ratio = ((close - imp_floor) / impulse_range).clamp(0.0, 2.0);
            if retrace_ratio > pb_cfg.max_retracement_ratio {
                return None;
            }

            // 🛡️ CHỐT CHẶN BẤT ĐỐI XỨNG VẬN TỐC SÓNG (TODO-AUDIT-NEW-180 Part 2):
            // cmo_trend_wave [-1.0, 1.0]: Nếu nhịp hồi đẩy tăng tốc chớp nhoáng, wave_cmo > -min_wave_cmo -> VETO!
            let wave_cmo = sensors.cmo_trend_wave.get(i).copied().unwrap_or(f64::NAN);
            if !wave_cmo.is_finite() || wave_cmo > -pb_cfg.min_wave_cmo {
                return None;
            }

            // 🛡️ CHỐT CHẶN DÒNG TIỀN PHÂN PHỐI / CẠN CẦU NO-DEMAND (TODO-AUDIT-NEW-179):
            // cmf_trend [-1.0, 1.0]: Nếu xuất hiện lực gom hàng ngược xu hướng, cmf > -min_cmf_trend -> VETO!
            let cmf_val = sensors.cmf_trend.get(i).copied().unwrap_or(f64::NAN);
            if !cmf_val.is_finite() || cmf_val > -pb_cfg.min_cmf_trend {
                return None;
            }

            // 🛡️ CHỐT CHẶN KHOẢNG CÁCH KAMA (TODO-AUDIT-NEW-38):
            // delta_kama < -inval_floor: Giá đâm thủng sâu lên trên kháng cự KAMA (Breakout Invalidation) -> VETO!
            // delta_kama > max_dist: Giá lơ lửng ở đáy sâu xa KAMA (Floating Ghost Short) -> VETO!
            let delta_kama = (kama_mid - close) / kama_equiv_atr;
            if delta_kama < -inval_floor || delta_kama > max_dist {
                return None;
            }

            // 🛡️ CHỐT CHẶN BIÊN ĐỘ (BOUNDARY GUARD): Chống bán đuổi đáy Climax hoảng loạn (Z < -max_boundary_z)
            if z_score < -pb_cfg.max_boundary_z {
                return None;
            }

            // Chốt chặn 1: Vùng hạ nhiệt Stochastic vi mô & Sàn RSI an toàn (Single Responsibility)
            let stoch_thresh = pb_cfg.stoch_pullback_thresh.max(1.0);
            if stoch_k < (100.0 - stoch_thresh) || rsi < (100.0 - pb_cfg.rsi_max_cap) {
                return None;
            }

            // 🛡️ Chốt chặn 2: Xác nhận cắm đầu thuận xu hướng vi mô (CMO 1m & CLV <= -min_clv - TODO-AUDIT-NEW-52)
            if cmo > prev_cmo || clv > -pb_cfg.min_clv {
                return None;
            }

            let delta_short = delta_kama.abs();
            let f_dist = sat_proximity(delta_short, max_dist);
            let stoch_dist = (100.0 - stoch_k).max(0.0);
            let f_stoch = sat_proximity(stoch_dist, stoch_thresh);
            let f_clv = ((-clv - pb_cfg.min_clv) / (1.0 - pb_cfg.min_clv).max(1e-4)).clamp(0.0, 1.0);
            let score_short = convex_combine(&[f_slope, f_dist, f_stoch, f_clv], &[0.35, 0.25, 0.20, 0.20]);

            if score_short >= pb_cfg.min_activation_score {
                // 🛡️ Structural SL neo thích ứng ra ngoài đỉnh sóng xoay chiều Dow và đỉnh nến vi mô + đệm ATR
                let struct_ceil = dow_ceiling.max(high);
                let sl = RiskManager::sanitize_structural_sl(false, close, struct_ceil + buffer, 0.0015, buffer);

                return Some(Proposal {
                    signal_type: SignalType::Short,
                    raw_score: score_short,
                    scanner_id: self.id(),
                    suggested_sl: Some(sl),
                    suggested_tp: None,
                });
            }
        }

        None
    }
}

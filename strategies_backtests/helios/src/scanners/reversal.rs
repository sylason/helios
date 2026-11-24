//! # CLIMAX REVERSAL SCANNER (TIỂU CHẶNG 5C-1: 5C1-CLEAN • KISS • UNIVERSAL • 8 DNA TRỰC GIAO)
//!
//! ## 1. Mục đích:
//! Bắt các cú hồi quy về đường cân bằng `KAMA` ngay khi giá vừa bị kéo căng cực hạn (Climax Stretch /
//! Capitulation Run) kèm năng lượng cao trào thật sự trên cụm 2 nến `(i-1, i)` và lực hãm phanh quay đầu rõ rệt.
//!
//! ## 2. Luồng xử lý 4 bước (0 số ma thuật, 0 lệch khung, Universal cho Crypto / Forex / Chứng khoán):
//! - **Bước 1 (An toàn số học & Quy đổi đa khung $\sqrt{\Delta t}$):** Guard `NaN/Inf`, nến phẳng (`<= 1e-12`
//!   an toàn cho token `$0.000010`), chặn nến chết `0-vol` trên sàn có thanh khoản (`vol_sma > 0`), và quy đổi
//!   đồng nhất `kama_equiv_atr` (DRY với `TrendPB`) + `base_equiv_atr` (bất biến `atr.timeframe` & `base_tf`).
//! - **Bước 2 (Kéo căng cực hạn & Cao trào 2 trục trực giao):**
//!   - Kéo căng: `|z_score| >= z_score_threshold` (`1.80..4.50` realtime `base_tf`, tách hẳn `RangeOscillator`)
//!     VÀ còn đủ dư địa hồi về `KAMA` (`disp_atr = |close - kama_mid| / kama_equiv_atr >= min_reversal_displacement`).
//!   - Cao trào Biên độ (Universal Crypto + Forex + Stocks): `max(R_i, R_{i-1}) / base_equiv_atr >= min_climax_range_atr`
//!     (chặn `Slow Bleed` nến còi, bảo toàn cú đảo chiều 2 nến & không chết `= 0` trên coin mỏng).
//!   - Cao trào Khối lượng (100% thuần Volume): khi `vol_sma > 0`, bắt buộc `max(V_i, V_{i-1}) / vol_sma >= climax_vol_threshold`
//!     (miễn trừ sạch sẽ trên Forex `vol_sma <= 0/NaN`).
//! - **Bước 3 (Hãm phanh sắc nét & Không cản tàu):** Đòi hỏi `clv_dir >= min_reversal_clv` (nhận cả nến rút râu lẫn
//!   nến bật thân mạnh) và chặn đi ngược trục lực định hướng vĩ mô `directional_force` (chặn thẳng `NaN` tường minh).
//! - **Bước 4 (Điểm 2 trụ trực giao 50/50 không tự triệt tiêu + `Orderflow` Soft Penalty + SL 2 nến & `R:R` DNA):**
//!   Trụ 1 gom toàn bộ cường độ căng & cao trào (`|Z|`, `disp_atr`, `peak_range_atr`, và `peak_vol_ratio` khi có Volume)
//!   qua `sat_unbounded` (xóa hoàn toàn bug `(1 - f_conv) = 0` nuốt mất Volume khi `CLV = 1.0`). Trụ 2 kết hợp `CLV`
//!   + `Orderflow` ($O(1)$ từ `init()`) kèm phạt mềm `(1 + flow_dir)^2` khi Taker ngược dòng (không chặn oan Limit Absorption).

use crate::arbiter::{Proposal, ScannerId, SignalType, TacticalScanner};
use crate::config::HeliosConfigV3;
use crate::matrix::MarketMatrixV3;
use crate::risk::RiskManager;
use crate::sensors::normalizer::sat_unbounded;
use crate::sensors::HeliosSensors;
use ferro_trade::strategy::TickContext;

pub struct ReversalScanner;

impl TacticalScanner for ReversalScanner {
    fn id(&self) -> ScannerId {
        ScannerId::ClimaxReversal
    }

    fn clone_box(&self) -> Box<dyn TacticalScanner> {
        Box::new(ReversalScanner)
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

        // =========================================================================
        // BƯỚC 1: GUARD SỐ HỌC AN TOÀN, CHỐNG PANIC & CHỐNG NẾN CHẾT THANH KHOẢN
        // =========================================================================
        let opens = tick.opens();
        let highs = tick.highs();
        let lows = tick.lows();
        let closes = tick.closes();
        let vols = tick.volumes();

        let prev_idx = i - 1;
        let open = opens[i];
        let high = highs[i];
        let low = lows[i];
        let close = closes[i];
        let prev_low = lows[prev_idx];
        let prev_high = highs[prev_idx];
        let candle_range = high - low;

        let z_score = sensors.z_score.get(i).copied().unwrap_or(f64::NAN);
        let kama_mid = sensors.kama_mid.get(i).copied().unwrap_or(f64::NAN);
        let current_atr = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);

        // Chốt <= 1e-12 thay cho .max(1e-5) / 1e-6 để bảo toàn độ chính xác cho token giá siêu nhỏ ($0.000010)
        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || !prev_low.is_finite()
            || !prev_high.is_finite()
            || prev_high < prev_low
            || prev_low <= 1e-12
            || prev_high <= 1e-12
            || close <= 1e-12
            || !candle_range.is_finite()
            || candle_range <= 1e-12
            || !z_score.is_finite()
            || !kama_mid.is_finite()
            || !current_atr.is_finite()
            || current_atr <= 0.0
        {
            return None;
        }

        // Quy đổi ATR vi mô đối xứng qua căn bậc hai thời gian (Scale-Invariant MTF ATR — DRY với TrendPB):
        // - Lên khung KAMA (`kama_equiv_atr`): triệt tiêu độ phóng đại 15.5x khi KAMA(4h) ghép với ATR(1m).
        // - Xuống khung cơ sở (`base_equiv_atr`): đo biên độ cao trào cụm 2 nến bất biến atr.timeframe & base_tf.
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

        // Thanh khoản đa thị trường: chạy mượt trên Forex (volume = 0, vol_sma = 0), chỉ chặn nến chết 0-vol trên sàn hoạt động
        let current_vol = vols[i];
        let prev_vol = vols[prev_idx];
        let vol_sma = sensors.vol_sma.get(i).copied().unwrap_or(f64::NAN);
        if !current_vol.is_finite()
            || (current_vol <= 0.0 && vol_sma.is_finite() && vol_sma > 0.0)
        {
            return None;
        }

        // =========================================================================
        // BƯỚC 2: KÉO CĂNG CỰC HẠN & ĐỊNH DANH CAO TRÀO 2 TRỤC TRỰC GIAO (5C1-CLEAN)
        // =========================================================================
        let rev_cfg = &config.tactical_sniper.reversal;
        let z_thresh = rev_cfg.z_score_threshold.clamp(1.80, 4.50);
        let min_disp = rev_cfg.min_reversal_displacement.clamp(0.50, 5.00);

        // Quy đổi khoảng cách về tỷ số phi thứ nguyên theo kama_equiv_atr (bất biến KAMA/ATR timeframe & token $0.000010)
        let disp_atr = (close - kama_mid).abs() / kama_equiv_atr;
        if !disp_atr.is_finite() || disp_atr < min_disp {
            return None;
        }

        let is_long = if z_score <= -z_thresh && close < kama_mid {
            true
        } else if z_score >= z_thresh && close > kama_mid {
            false
        } else {
            return None;
        };

        // Trục Cao trào 1 — Biên độ cụm 2 nến (i-1, i) theo base_equiv_atr (Universal 100% Crypto + Forex + Stocks):
        // Đo max(R_i, R_{i-1}) để diệt Slow Bleed nến còi mà KHÔNG siết oan cú đảo chiều 2 pha (i-1 xả lớn, i cạn cung).
        let prev_range = (prev_high - prev_low).max(0.0);
        let peak_range_atr = candle_range.max(prev_range) / base_equiv_atr;
        let min_climax_range = rev_cfg.min_climax_range_atr.clamp(1.00, 3.40);
        if !peak_range_atr.is_finite() || peak_range_atr < min_climax_range {
            return None;
        }

        // Trục Cao trào 2 — Khối lượng cụm 2 nến (i-1, i) 100% thuần Volume:
        // Hồi sinh gen climax_vol_threshold trên sàn có thanh khoản (vol_sma > 0); miễn trừ sạch sẽ trên Forex (vol_sma <= 0/NaN).
        let vol_thresh = rev_cfg.climax_vol_threshold.clamp(1.25, 4.25);
        let safe_prev_vol = if prev_vol.is_finite() && prev_vol >= 0.0 {
            prev_vol
        } else {
            0.0
        };
        let climax_vol_ratio = if vol_sma.is_finite() && vol_sma > 0.0 {
            let ratio = current_vol.max(safe_prev_vol) / vol_sma;
            if !ratio.is_finite() || ratio < vol_thresh {
                return None;
            }
            Some(ratio)
        } else {
            None
        };

        // =========================================================================
        // BƯỚC 3: HÃM PHANH SẮC NÉT (CLV) & CHỐNG CẢN TÀU (DIRECTIONAL FORCE)
        // =========================================================================
        let clv = ((2.0 * close - high - low) / candle_range).clamp(-1.0, 1.0);
        let clv_dir = if is_long { clv } else { -clv };
        let min_clv = rev_cfg.min_reversal_clv.clamp(0.10, 0.90);
        if clv_dir < min_clv {
            return None;
        }

        // Chặn trực tiếp nếu matrix.directional_force[i] tường minh là NaN/Inf (tránh bị fallback nuốt thành 0.0)
        if matches!(matrix.directional_force.get(i), Some(&v) if !v.is_finite()) {
            return None;
        }
        let dir_force = matrix.directional_force_or(i, sensors);
        if !dir_force.is_finite() {
            return None;
        }
        let max_adverse = rev_cfg.max_adverse_force.clamp(0.00, 0.50);
        if (is_long && dir_force < -max_adverse) || (!is_long && dir_force > max_adverse) {
            return None;
        }

        // =========================================================================
        // BƯỚC 4: CHẤM ĐIỂM 2 TRỤ TRỰC GIAO (0 TRIỆT TIÊU VOLUME) + ORDERFLOW + SL 2 NẾN & R:R DNA
        // =========================================================================
        // Trụ 1 (50%): Cường độ Kéo căng & Cao trào đồng đều (xóa hoàn toàn bug `(1 - f_conv) = 0` nuốt Volume khi CLV = 1.0)
        let f_z = sat_unbounded(z_score.abs(), z_thresh);
        let f_disp = sat_unbounded(disp_atr, min_disp);
        let f_rng = sat_unbounded(peak_range_atr, min_climax_range);
        let f_climax = if let Some(v_ratio) = climax_vol_ratio {
            (f_z + f_disp + f_rng + sat_unbounded(v_ratio, vol_thresh)) * 0.25
        } else {
            (f_z + f_disp + f_rng) / 3.0
        };

        // Trụ 2 (50%): Lực quay đầu CLV + Orderflow O(1) từ init() (thuần mềm, không chặn oan Limit Absorption)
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

        let raw_score = ((0.5 * f_climax + 0.5 * f_conv) * flow_penalty).clamp(0.0, 1.0);
        if raw_score < rev_cfg.min_activation_score {
            return None;
        }

        // Neo SL ngoài cực trị của cả cụm 2 nến (i và i - 1) để không bị quét khi đảo chiều 2 nến
        let wick_buffer = current_atr * rev_cfg.wick_sl_buffer_atr.clamp(0.10, 2.50);
        let (signal_type, raw_sl) = if is_long {
            (SignalType::Long, low.min(prev_low) - wick_buffer)
        } else {
            (SignalType::Short, high.max(prev_high) + wick_buffer)
        };
        let min_sl_pct = RiskManager::min_sl_dist_pct(&config.risk_management.risk_base);
        let sanitized_sl = RiskManager::sanitize_structural_sl(
            is_long,
            close,
            raw_sl,
            min_sl_pct,
            wick_buffer,
        );

        // NOTE: Giữ kiểm tra hình học R:R thích nghi (DNA) vì Arbiter::ev_hurdle chỉ kiểm tra |TP - Price| / Price
        let min_rr = rev_cfg.min_rr_ratio.clamp(0.50, 2.50);
        let tp_dist = if is_long { kama_mid - close } else { close - kama_mid };
        let sl_dist = if is_long { close - sanitized_sl } else { sanitized_sl - close };
        if !sl_dist.is_finite() || sl_dist <= 1e-12 || !tp_dist.is_finite() || tp_dist <= 0.0 {
            return None;
        }
        if (tp_dist / sl_dist) < min_rr {
            return None;
        }

        Some(Proposal {
            signal_type,
            raw_score,
            scanner_id: self.id(),
            suggested_sl: Some(sanitized_sl),
            suggested_tp: Some(kama_mid),
        })
    }
}

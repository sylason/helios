//! # MOMENTUM IGNITION SCANNER (MOMENTUM_IGN — CHẶNG 2A)
//!
//! ## 1. Mục đích nghiệp vụ:
//! Bắt đúng thời điểm giá **bùng nổ thoát khỏi vùng nén biến động** (Momentum Breakout)
//! dựa trên hành vi thị trường thực tế qua 4 lớp tuần tự không chồng chéo:
//! 1. **Thời điểm kích hoạt (`Rising Edge` + `Prior Squeeze`):** Lò xo đã tích lũy nén ở nến trước,
//!    và cây nến hiện tại là **nến đầu tiên** đóng cửa vượt biên Bollinger vi mô (`bb_mom`).
//! 2. **Xác nhận lực thật & thanh khoản (`Candle Conviction` + `Volume`):** Nến đủ độ lớn theo ATR,
//!    đóng cửa dứt khoát sát đỉnh/đáy (không rút râu giả), và có khối lượng vượt trung bình
//!    (`vol_z_score > 0` hoặc `vol_1m > vol_sma_1m` khi `vol_z_score` khung MTF chưa kịp đóng nến).
//! 3. **Tránh rủi ro vĩ mô & đu đỉnh (`Safety Guards`):** Không lao ngược lực đẩy vĩ mô (`dir_force`),
//!    và không mua/bán đuổi khi nến đầu tiên đã phóng quá xa ngoài biên (`max_breakout_extension_atr`).
//! 4. **Chấm điểm 2 trụ trực giao & phát hiện bẫy xả (`Orderflow Soft Penalty`):**
//!    - Trụ 1 (`w_breakout`): Độ dứt khoát thân nến (`BOP`) kết hợp áp lực Mua/Bán chủ động (`orderflow_imbalance`).
//!      + Trên Crypto có `TakerBuyVolume`: nếu phe Taker đánh ngược hướng nến phá vỡ (`flow_dir < 0`),
//!        áp dụng **Soft Penalty bình phương** `(1 + flow_dir)^2` để hạ gục Bull/Bear Trap mà không tạo vách đá.
//!      + Trên Forex / dữ liệu lịch sử cũ (`orderflow_imbalance` là `NaN`): tự động chấm thuần bằng `BOP`,
//!        không pha tạp hay đếm trùng `CLV` — bảo đảm 1 phiên bản Universal duy nhất.
//!    - Trụ 2 (`1 - w_breakout`): Cường độ bùng nổ khối lượng (`vol_z_score`).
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
use crate::sensors::normalizer::{sat_unbounded, convex_combine};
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
        // BƯỚC 1: XÁC ĐỊNH ĐÚNG THỜI ĐIỂM (NÉN LÒ XO + NẾN ĐẦU TIÊN VƯỢT BIÊN)
        // Mục đích: Chỉ kích hoạt khi thị trường có sự tích lũy trước đó và nến i
        // vừa cắt qua dải BB vi mô lần đầu tiên, tránh mua/bán đuổi ở nến 2, 3, 4.
        // =====================================================================
        let bb_mom_u = sensors.bb_mom_upper.get(i).copied().unwrap_or(f64::NAN);
        let bb_mom_l = sensors.bb_mom_lower.get(i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_u = sensors.bb_mom_upper.get(prev_i).copied().unwrap_or(f64::NAN);
        let prev_bb_mom_l = sensors.bb_mom_lower.get(prev_i).copied().unwrap_or(f64::NAN);

        let open = tick.opens()[i];
        let high = tick.highs()[i];
        let low = tick.lows()[i];
        let close = tick.closes()[i];
        let prev_close = tick.closes()[prev_i];
        let current_vol = tick.volumes()[i];

        if !bb_mom_u.is_finite()
            || !bb_mom_l.is_finite()
            || !prev_bb_mom_u.is_finite()
            || !prev_bb_mom_l.is_finite()
            || !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || !prev_close.is_finite()
            || close <= 0.0
        {
            return None;
        }

        let prior_squeeze = matrix.squeeze_intensity.get(prev_i).copied().unwrap_or(0.0);
        let min_squeeze = mom_cfg.squeeze_threshold.clamp(0.05, 0.95);
        if !prior_squeeze.is_finite() || prior_squeeze < min_squeeze {
            return None; // Không có giai đoạn nén năng lượng trước đó hoặc dữ liệu squeeze bất thường -> nhường xu hướng tiếp diễn cho TrendPullback
        }

        let is_long_candidate = close > bb_mom_u && prev_close <= prev_bb_mom_u;
        let is_short_candidate = close < bb_mom_l && prev_close >= prev_bb_mom_l;
        if !is_long_candidate && !is_short_candidate {
            return None;
        }

        // =====================================================================
        // BƯỚC 2: XÁC NHẬN LỰC NẾN THẬT & THANH KHOẢN
        // Mục đích: Loại bỏ nến giả rút râu (Shooting Star / Hammer) và nến chết
        // thanh khoản; dùng thêm vol_sma 1m để cứu Rising Edge khi vol_z khung 3m/5m trễ.
        // =====================================================================
        let atr = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);
        let raw_vol_z = sensors.vol_z_score.get(i).copied().unwrap_or(f64::NAN);
        if !atr.is_finite() || atr <= 0.0 || !raw_vol_z.is_finite() {
            return None;
        }

        let candle_range = (high - low).max(1e-12);
        let min_range_mult = if mom_cfg.min_ignition_range_atr <= 0.0 {
            0.60
        } else {
            mom_cfg.min_ignition_range_atr.max(0.10)
        };
        if candle_range < min_range_mult * atr {
            return None; // Nến que tăm quá nhỏ so với ATR, thiếu xung lực thực tế
        }

        let clv = (2.0 * close - high - low) / candle_range;
        let min_clv = if mom_cfg.min_clv <= 0.0 {
            0.20
        } else {
            mom_cfg.min_clv.clamp(0.05, 0.90)
        };

        let signal_type = if is_long_candidate && close > open && clv >= min_clv {
            SignalType::Long
        } else if is_short_candidate && close < open && clv <= -min_clv {
            SignalType::Short
        } else {
            return None; // Nến đóng cửa ngược màu hoặc rút râu mạnh -> bẫy Fakeout
        };

        // Chặn nến chết thanh khoản lúc nửa đêm, nhưng cho qua nếu vol 1m thực tế đã bùng nổ vượt vol_sma
        // dù vol_z_score khung 3m/5m chưa kịp cập nhật đúng phút cắt biên Rising Edge.
        let vol_sma = sensors.vol_sma.get(i).copied().unwrap_or(f64::NAN);
        let has_micro_vol_surge =
            vol_sma.is_finite() && vol_sma > 0.0 && current_vol.is_finite() && current_vol > vol_sma;
        if raw_vol_z <= 0.0 && !has_micro_vol_surge {
            return None;
        }

        // =====================================================================
        // BƯỚC 3: PHÒNG TRÁNH RỦI RO VĨ MÔ & ĐU ĐỈNH/ĐÁY CLIMAX
        // Mục đích: Cấm lao ngược lực định hướng vĩ mô mạnh và không vào lệnh khi
        // nến đầu tiên đã phóng quá xa khỏi biên BB vi mô.
        // =====================================================================
        let dir_force = matrix.directional_force_or(i, sensors);
        if !dir_force.is_finite() {
            return None;
        }
        let max_adverse = mom_cfg.max_adverse_force.clamp(0.0, 0.50);
        match signal_type {
            SignalType::Long if dir_force < -max_adverse => return None,
            SignalType::Short if dir_force > max_adverse => return None,
            _ => {}
        }

        let dist = match signal_type {
            SignalType::Long => close - bb_mom_u,
            SignalType::Short => bb_mom_l - close,
        };
        let max_ext = if mom_cfg.max_breakout_extension_atr <= 0.0 {
            1.50
        } else {
            mom_cfg.max_breakout_extension_atr.max(0.50)
        };
        if dist > atr * max_ext {
            return None; // Vượt quá xa biên -> rủi ro Climax đảo chiều ngay sau khi khớp
        }

        // =====================================================================
        // BƯỚC 4: CHẤM ĐIỂM ĐẤU THẦU 2 TRỤ TRỰC GIAO & SOFT ORDERFLOW PENALTY
        // Mục đích: Cung cấp điểm chất lượng liên tục [0, 1] cho Arbiter đấu thầu;
        // tự động giảm mạnh điểm nếu Orderflow (Taker) đang xả ngầm ngược hướng nến.
        // =====================================================================
        let f_body = match signal_type {
            SignalType::Long => (close - open) / candle_range,
            SignalType::Short => (open - close) / candle_range,
        }
        .clamp(0.0, 1.0);

        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        let (f_conviction, flow_penalty) = if flow_imb.is_finite() {
            let flow_dir = match signal_type {
                SignalType::Long => flow_imb,
                SignalType::Short => -flow_imb,
            };
            let f_conv = 0.5 * (f_body + flow_dir.clamp(0.0, 1.0));
            // Phạt mềm bình phương (2 * TakerShare)^2 khi phe Taker bán/mua ngược chiều:
            // nhẹ tay quanh vùng nhiễu 48% (0.92x), triệt hạ mạnh Bull/Bear Trap <= 25% (0.25x).
            let penalty = if flow_dir < 0.0 {
                (1.0 + flow_dir).clamp(0.0, 1.0).powi(2)
            } else {
                1.0
            };
            (f_conv, penalty)
        } else {
            // Forex / dữ liệu lịch sử không có TakerBuyVolume: giữ thuần độ đặc thân nến
            (f_body, 1.0)
        };

        let vol_thresh = if mom_cfg.vol_z_threshold <= 0.0 {
            2.0
        } else {
            mom_cfg.vol_z_threshold.max(0.10)
        };
        let f_vol = sat_unbounded(raw_vol_z, vol_thresh);

        let w_break = if mom_cfg.w_breakout <= 0.0 {
            0.50
        } else {
            mom_cfg.w_breakout.clamp(0.10, 0.90)
        };
        let raw_score =
            (convex_combine(&[f_conviction, f_vol], &[w_break, 1.0 - w_break]) * flow_penalty)
                .clamp(0.0, 1.0);

        if raw_score < mom_cfg.min_activation_score {
            return None;
        }

        // Đặt Stop Loss cấu trúc bảo vệ dưới đáy / trên đỉnh cây nến kích hoạt
        let buffer_mult = if mom_cfg.struct_sl_buffer_atr <= 0.0 {
            0.50
        } else {
            mom_cfg.struct_sl_buffer_atr.max(0.10)
        };
        let buffer = atr * buffer_mult;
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

//! # ABSORPTION SCOUT SCANNER (CHẶNG 2B — KISS + PURE ORDERFLOW)
//!
//! ## 1. Bản chất nghiệp vụ (First-Principles):
//! Săn các pha **hấp thụ thanh khoản chủ động (Liquidity Absorption / Spring & Upthrust)** chỉ khi thị trường
//! đang **nén biến động (Squeeze Compression)** — tách biệt hoàn toàn với `MomentumIgnition` (chờ phá vỡ biên)
//! và `RangeOscillator` (giao dịch hộp cấu trúc khi hết nén / đi ngang rộng):
//! - **Long (Spring Absorption):** Râu nến quét thanh khoản ở biên dưới vùng nén (`pct_b_low <= max_bound`),
//!   nhưng lực cầu hấp thụ kéo giá đóng cửa rút chân mạnh (`CLV >= min_clv`) quay về lại nửa dưới dải nén
//!   (`0.0 <= pct_b_close`, `close <= bb_middle`).
//! - **Short (Upthrust Absorption):** Râu nến quét lên biên trên vùng nén (`pct_b_high >= 1.0 - max_bound`),
//!   nhưng lực cung đè đầu đẩy giá đóng cửa giảm (`CLV <= -min_clv`) quay về nửa trên dải nén
//!   (`pct_b_close <= 1.0`, `close >= bb_middle`).
//!
//! ## 2. Kiến trúc 4 bước tuần tự (Không đạo hàm trễ MTF, 1 bản Universal):
//! 1. **Vệ sinh OHLC & Đúng bối cảnh nén:** Chặn dữ liệu `NaN/Inf`, nến phẳng (`<= 1e-12` chuẩn cho cả token
//!    siêu nhỏ `$0.00001`), ép buộc `squeeze >= squeeze_threshold` và dải BB đủ rộng vượt phí sàn + 1 ATR.
//! 2. **Hình thái rút râu giữ phòng:** Đóng cửa hồi vào lại bên trong nửa phòng tương ứng (`[0.0, mid]` / `[mid, 1.0]`)
//!    và đạt lực rút chân `CLV >= min_clv`, không dùng trần phụ `spring_tolerance`.
//! 3. **Thanh khoản thực & Không cản tàu:** Chấp nhận `vol_z_score > 0` hoặc `vol_1m > vol_sma_1m` (cứu phút
//!    kích hoạt 1m khi cảm biến MTF chưa kịp đóng bar), đồng thời chặn bắt dao rơi qua `directional_force`.
//! 4. **Chấm điểm 2 trụ + Orderflow Soft Penalty:**
//!    - Trụ 1 (`squeeze_weight`): Cường độ nén (`f_sqz`).
//!    - Trụ 2 (`1 - squeeze_weight`): Trung bình khối lượng (`f_vol`) và đồng thuận dòng tiền (`f_flow_conv`).
//!    - Crypto có `TakerBuyVolume`: cộng hưởng + phạt mềm bình phương `(1 + flow_dir)^2` khi Taker xả ngược chiều.
//!    - Forex / Chứng khoán / dữ liệu cũ (`orderflow_imbalance` là `NaN`): tự động chấm thuần `CLV`, không pha tạp.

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
        // BƯỚC 1: VỆ SINH OHLC & KIỂM TRA BỐI CẢNH NÉN BIẾN ĐỘNG + PHÍ SÀN
        // Mục đích: Bảo vệ tuyệt đối khỏi NaN/Inf, giữ nguyên độ chính xác CLV
        // cho tài sản giá siêu nhỏ ($0.00001), và đảm bảo chỉ bắn trong pha nén.
        // =====================================================================
        let open = tick.opens()[i];
        let high = tick.highs()[i];
        let low = tick.lows()[i];
        let close = tick.closes()[i];
        let candle_range = high - low;

        let raw_atr = sensors.atr_sl.get(i).copied().unwrap_or(f64::NAN);
        let squeeze = matrix.squeeze_intensity.get(i).copied().unwrap_or(f64::NAN);
        let bb_middle = sensors.bb_middle.get(i).copied().unwrap_or(f64::NAN);
        let bb_lower = sensors.bb_lower.get(i).copied().unwrap_or(f64::NAN);
        let bb_upper = sensors.bb_upper.get(i).copied().unwrap_or(f64::NAN);

        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || close <= 1e-12
            || !candle_range.is_finite()
            || candle_range <= 1e-12
            || !raw_atr.is_finite()
            || raw_atr <= 0.0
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

        // Chốt sàn kinh tế: Biên độ dải BB tối thiểu phải trang trải nổi 1 ATR + ma sát phí/trượt giá 2 chiều
        let bb_width = bb_upper - bb_lower;
        let risk_base = &config.risk_management.risk_base;
        let roundtrip_friction =
            (2.0 * risk_base.taker_fee_rate + risk_base.slippage_allowance_pct).max(0.0);
        let min_required_width = raw_atr + 2.0 * roundtrip_friction * close;
        if !bb_width.is_finite() || bb_width <= 0.0 || bb_width < min_required_width {
            return None;
        }

        // =====================================================================
        // BƯỚC 2: NHẬN DIỆN HÌNH THÁI QUÉT RÂU & RÚT CHÂN GIỮ TRONG NỬA PHÒNG
        // Mục đích: Khẳng định có hành vi quét thanh khoản ở biên (%B_low / %B_high)
        // và giá được hấp thụ kéo quay vào trong nửa dải nén [bb_lower..bb_middle]
        // hoặc [bb_middle..bb_upper] (không phá biên chạy mất).
        // =====================================================================
        let pct_b_close = (close - bb_lower) / bb_width;
        let pct_b_low = (low - bb_lower) / bb_width;
        let pct_b_high = (high - bb_lower) / bb_width;
        let clv = ((2.0 * close - high - low) / candle_range).clamp(-1.0, 1.0);

        let max_bound = abs_cfg.max_boundary_pct_b.clamp(0.05, 0.45);
        let min_clv = abs_cfg.min_clv.clamp(0.10, 0.90);

        let signal_type = if pct_b_low <= max_bound
            && clv >= min_clv
            && pct_b_close >= 0.0
            && close <= bb_middle
        {
            SignalType::Long
        } else if pct_b_high >= (1.0 - max_bound)
            && clv <= -min_clv
            && pct_b_close <= 1.0
            && close >= bb_middle
        {
            SignalType::Short
        } else {
            return None;
        };

        // =====================================================================
        // BƯỚC 3: XÁC NHẬN THANH KHOẢN & CHẶN BẮT DAO RƠI NGƯỢC XU HƯỚNG LỚN
        // Mục đích: Đảm bảo cú rút râu có dòng tiền tham gia (vol_z MTF > 0 hoặc
        // vol 1m > vol_sma 1m để không bỏ lỡ phút rút râu) và lực đẩy vĩ mô
        // không quá hung hãn ngược chiều lệnh.
        // =====================================================================
        let raw_vol_z = sensors.vol_z_score.get(i).copied().unwrap_or(f64::NAN);
        let vol_sma = sensors.vol_sma.get(i).copied().unwrap_or(f64::NAN);
        let current_vol = tick.volumes()[i];

        let has_positive_vol_z = raw_vol_z.is_finite() && raw_vol_z > 0.0;
        let has_micro_vol_surge =
            vol_sma.is_finite() && vol_sma > 0.0 && current_vol.is_finite() && current_vol > vol_sma;
        if !has_positive_vol_z && !has_micro_vol_surge {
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
        // BƯỚC 4: CHẤM ĐIỂM ĐẤU THẦU 2 TRỤ + ORDERFLOW SOFT PENALTY & SL CẤU TRÚC
        // Mục đích: Trả về xác suất tự tin liên tục [0, 1] cho Arbiter đấu thầu;
        // tự động giảm điểm mượt nếu dữ liệu TakerBuyVolume cho thấy phe chủ động
        // đang xả ngược hướng rút râu (tránh bẫy hấp thụ giả trên Crypto).
        // =====================================================================
        let f_sqz = sat_unbounded(squeeze, sqz_thresh);
        let vol_thresh = abs_cfg.vol_z_threshold.clamp(0.50, 3.50);
        let f_vol = sat_unbounded(raw_vol_z, vol_thresh);

        let clv_dir = match signal_type {
            SignalType::Long => clv,
            SignalType::Short => -clv,
        }
        .clamp(0.0, 1.0);

        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        let (f_flow_conv, flow_penalty) = if flow_imb.is_finite() {
            let flow_dir = match signal_type {
                SignalType::Long => flow_imb,
                SignalType::Short => -flow_imb,
            };
            let f_conv = 0.5 * (clv_dir + flow_dir.clamp(0.0, 1.0));
            let penalty = if flow_dir < 0.0 {
                (1.0 + flow_dir).clamp(0.0, 1.0).powi(2)
            } else {
                1.0
            };
            (f_conv, penalty)
        } else {
            // Forex / Chứng khoán / dữ liệu lịch sử không có TakerBuyVolume: thuần CLV
            (clv_dir, 1.0)
        };

        let f_absorption = 0.5 * (f_vol + f_flow_conv);
        let w_sqz = abs_cfg.squeeze_weight.clamp(0.10, 0.90);
        let raw_score =
            (convex_combine(&[f_sqz, f_absorption], &[w_sqz, 1.0 - w_sqz]) * flow_penalty)
                .clamp(0.0, 1.0);

        if raw_score < abs_cfg.min_activation_score {
            return None;
        }

        // Neo Stop Loss cấu trúc ngay dưới đáy râu quét (Long) hoặc trên đỉnh râu quét (Short)
        let buffer = raw_atr * abs_cfg.struct_sl_buffer_atr.clamp(0.10, 2.50);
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

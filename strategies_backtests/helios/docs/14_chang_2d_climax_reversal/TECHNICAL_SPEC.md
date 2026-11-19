# 📐 Đặc Tả Kỹ Thuật Chặng 2D: Tái Cấu Trúc `ClimaxReversal` (Phương Án D+)

> **Trạng thái:** Hoàn tất & Đã kiểm chứng (`251/251` test pass trên `helios`, `0 warnings`; `bot_engine` `cargo check` exit `0`)  
> **Phạm vi:** `strategies_backtests/helios` (`ClimaxReversal` + dọn 4 gen ma `rsi_reversal` & `mfi` + cập nhật cột `Flow` trong `telemetry/cards.rs`)  
> **DNA Impact:** `129 -> 121` (`-8` gen thừa: xóa `indicators.rsi_reversal` `-2`, `indicators.mfi` `-2`, 5 gen thừa trong `TacticalReversalParams`, đưa `min_rr_ratio` vào DNA `+1`)

---

## 1. Bản Chất Bài Toán & Phân Vai Trong `RangeBound`

`ClimaxReversal` khai thác các cú **kéo căng giá cực hạn & kiệt sức ngắn hạn (Extreme Stretch / Capitulation Run)** khi giá bị giật vọt quá xa khỏi giá trị cân bằng `KAMA` rồi đột ngột có lực hãm phanh quay đầu hồi quy về trục `KAMA`.

- Khác `MomentumIgnition` (2A): đánh **ngược cú sốc về `KAMA`** thay vì thuận chiều phá vỡ.
- Khác `AbsorptionScout` (2B): không yêu cầu thị trường nén chặt (`squeeze`).
- Khác `RangeOscillator` (2C): không cần hộp ngang `[VAL, VAH]`; khóa cứng sàn cực đoan `|z_score| >= z_score_threshold` (`min = 1.50`) và nhắm mục tiêu hồi về trục trung bình `KAMA` (thay vì biên đối diện hộp).

---

## 2. Luồng Xử Lý 4 Bước (Phương Án D+)

### Bước 1: An Toàn Số Học, Chống Panic & Chống Nến Chết Thanh Khoản
- Đọc mọi cảm biến qua `.get(i)` an toàn (xóa hoàn toàn truy cập trực tiếp `[i]` gây panic crash).
- Kiểm tra `.is_finite()` và `> 1e-12` cho `open, high, low, close, prev_low, prev_high, candle_range`; kiểm tra `.is_finite()` cho `z_score, kama_mid`; kiểm tra `current_atr.is_finite() && current_atr > 0.0` (loại bỏ hoàn toàn `.max(1e-5)` và `sl_dist <= 1e-6` để bảo toàn token `$0.000010`).
- **Thanh khoản đa thị trường (`Crypto + Forex + Chứng khoán`):** Chỉ chặn nến chết 0-volume khi dữ liệu đang có thanh khoản hoạt động (`!current_vol.is_finite() || (current_vol <= 0.0 && vol_sma.is_finite() && vol_sma > 0.0)`).

### Bước 2: Đúng Bản Chất "Cao Trào Cực Hạn" (Kéo Căng + Xa Nhà `KAMA`)
- Chuyển khoảng cách về tỷ số phi thứ nguyên trước khi dùng: `disp_atr = (close - kama_mid).abs() / current_atr` (tránh lỗi `thresh.max(1e-5)` của `sat_unbounded` trên token `$0.000010`).
- Bắt buộc đồng thời:
  - **Long:** `z_score <= -z_thresh && close < kama_mid && disp_atr >= min_disp`
  - **Short:** `z_score >= z_thresh && close > kama_mid && disp_atr >= min_disp`

### Bước 3: Hãm Phanh Sắc Nét (`CLV`) & Chống Cản Tàu (`dir_force`)
- Bỏ 5 chốt cũ thừa/chậm pha MTF/chết Forex: `MFI (15m)`, `min_excess_wick_ratio`, `Dual-Bar` màu nến (`floor_held` là code chết), `max_chaos_index` (trùng `Gatekeeper`), `max_adverse_adx` (trùng `Gatekeeper` & trễ `15m`).
- **Hãm phanh:** `clv_dir >= min_clv` (nhận cả nến rút râu lẫn nến bật thân xanh mạnh không râu).
- **Chống cản tàu / bắt dao rơi:** Chặn trực tiếp nếu `matrix.directional_force.get(i)` tường minh là `NaN/Inf` (tránh bị fallback nuốt thành `0.0`), sau đó kiểm tra `(is_long && dir_force < -max_adverse) || (!is_long && dir_force > max_adverse)` với `max_adverse = rev_cfg.max_adverse_force.clamp(0.00, 0.50)` (sửa bug ngược logic `if <= 0.0`).

### Bước 4: Chấm Điểm 2 Trụ (50/50) + Pure `Orderflow` + Thưởng Volume Cụm 2 Nến `1m` + SL 2 Nến & `R:R` DNA
- **Trụ 1 (`50%`):** `f_stretch = 0.5 * (sat_unbounded(z_score.abs(), z_thresh) + sat_unbounded(disp_atr, min_disp))`.
- **Trụ 2 (`50%`):**
  - `Orderflow` ($O(1)$ từ `init()`, `NaN` trên Forex/Stocks):
    - Nếu `flow_imb.is_finite()`: `f_conv = clv_dir + 0.5 * (1.0 - clv_dir) * flow_dir.clamp(0.0, 1.0)`, `flow_penalty = if flow_dir < 0.0 { (1.0 + flow_dir).clamp(0.0, 1.0).powi(2) } else { 1.0 }`.
    - Nếu `NaN`: `(f_conv, flow_penalty) = (clv_dir, 1.0)`.
  - **Thưởng Volume cao trào cụm 2 nến `(i-1, i)` khung `1m`:**
    - `safe_prev_vol = if prev_vol.is_finite() && prev_vol >= 0.0 { prev_vol } else { 0.0 }`.
    - Nếu `vol_sma.is_finite() && vol_sma > 0.0` và `peak_ratio = current_vol.max(safe_prev_vol) / vol_sma > 1.0`:
      `f_reversal = f_conv + 0.5 * (1.0 - f_conv) * sat_unbounded(peak_ratio - 1.0, vol_thresh - 1.0)` (với `vol_thresh >= 1.25` không bao giờ chia `0`, không kéo tụt Crypto hay phạt oan Forex).
    - Ngược lại: `f_reversal = f_conv`.
- `raw_score = ((0.5 * f_stretch + 0.5 * f_reversal) * flow_penalty).clamp(0.0, 1.0)`. Từ chối nếu `raw_score < rev_cfg.min_activation_score`.
- **SL cụm 2 nến & TP `KAMA`:**
  - Long: `raw_sl = low.min(prev_low) - wick_buffer`, `tp = kama_mid`.
  - Short: `raw_sl = high.max(prev_high) + wick_buffer`, `tp = kama_mid`.
  - *(TODO Risk: sàn `0.0015` trong `RiskManager::sanitize_structural_sl` sẽ được chuẩn hóa ở Chặng Risk).*
- **Kiểm tra hình học `R:R` thích nghi (gen DNA `min_rr_ratio`):** Giữ lại (với `// NOTE`) vì `Arbiter::ev_hurdle` chỉ kiểm tra `|TP - Price| / Price`, yêu cầu `sl_dist.is_finite() && sl_dist > 1e-12 && tp_dist.is_finite() && tp_dist > 0.0 && tp_dist / sl_dist >= min_rr`.

---

## 3. Bảng 8 Gen DNA Của `TacticalReversalParams` (`DNA_WIDTH = 121`)

| # | Gen DNA | Dải `min..max` | `step` | Số bước | Default |
| :---: | :--- | :---: | :---: | :---: | :---: |
| 1 | `max_initial_sl_pct` | `0.04..0.15` | `0.01` | 11 | `0.15` |
| 2 | `z_score_threshold` | `1.50..4.50` | `0.25` | 12 | `2.00` |
| 3 | `min_reversal_displacement` | `0.50..5.00` | `0.25` | 18 | `1.50` |
| 4 | `climax_vol_threshold` | `1.25..4.25` | `0.25` | 12 | `1.50` |
| 5 | `wick_sl_buffer_atr` | `0.10..2.50` | `0.20` | 12 | `0.50` |
| 6 | `min_reversal_clv` | `0.10..0.90` | `0.05` | 16 | `0.20` |
| 7 | `max_adverse_force` | `0.00..0.50` | `0.025` | 20 | `0.25` |
| 8 | `min_rr_ratio` *(MỚI vào DNA)* | `0.50..2.50` | `0.10` | 20 | `1.20` |

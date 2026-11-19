# 📐 Đặc Tả Kỹ Thuật Chặng 2E: Tái Thiết Kế `TrendPullback` (Phương Án E+)

> **Trạng thái:** Hoàn tất & Đã kiểm chứng (`229/229` test pass trên `helios`, `0 warnings`; `bot_engine` `cargo check` exit `0`, `0 warnings`)  
> **Phạm vi:** `strategies_backtests/helios` (`TrendPBScanner` + dọn 7 chỉ báo độc quyền & `4` ghost genes trong `IndicatorsConfig` / `HeliosSensors` + đồng bộ `strategy.rs`)  
> **DNA Impact:** `121 -> 97` (`-24` gen thừa: xóa `rsi_trend` `-2`, `stoch_trend` `-7`, `dow_structure` `-2`, `cmo_micro` `-1`, `impulse_wave` `-2`, `cmo_trend_wave` `-2`, `cmf_trend` `-2` và rút `TacticalPullbackParams` từ `13 -> 7` gen trực giao)

---

## 1. Bản Chất Bài Toán & Phân Vai Trong `Trending`

`TrendPullback` khai thác các **nhịp hồi quy có kiểm soát (Pullback) hoặc nhịp nghỉ đi ngang tích lũy lại (Sideways Pause)** thuận theo xu hướng vĩ mô (`MarketRegime::Trending`) khi giá tiến sát về vùng cân bằng động `KAMA` (`[-inval_floor, +max_dist]`).

- Khác `MomentumIgnition` (2A): `MomentumIgnition` đánh cú bứt phá thoát nén (z-score giãn biên + volume nổ), còn `TrendPullback` đợi giá hồi hoặc nghỉ sát `KAMA` (giới hạn trần `z_score` chống mua đuổi ở đỉnh sóng).
- Bắt trọn cả **2 kiểu Pullback** (KISS, không đếm màu nến Price Action):
  1. **Kiểu 1 (Pullback về giá):** Giá lùi trực tiếp xuống sát hoặc nhúng nhẹ dưới `KAMA` rồi xuất hiện nến đỡ rút chân (`clv_dir >= min_clv`).
  2. **Kiểu 2 (Pullback theo thời gian):** Trong xu hướng cực khỏe, giá nghỉ đi ngang giữ vững đáy nến trước (`close >= prev_low` cho Long / `close <= prev_high` cho Short) để chờ đường `KAMA` dâng lên đón vào vùng `[-inval_floor, +max_dist]`.

---

## 2. Luồng Xử Lý 4 Bước (Phương Án E+)

### Bước 1: An Toàn Số Học, Chống Panic & Thanh Khoản Đa Thị Trường
- Yêu cầu `i >= 1` và đọc mọi mảng an toàn qua `.get(i)` / `.get(i - 1)`.
- Kiểm tra `.is_finite()` và `> 1e-12` cho `open, high, low, close, prev_low, prev_high, tr_span = high - low`, đồng thời bảo đảm `high >= low && prev_high >= prev_low`.
- Kiểm tra `kama_mid.is_finite()`, `z_score.is_finite()`, `current_atr.is_finite() && current_atr > 0.0`.
- Tính `kama_equiv_atr = current_atr * (kama_tf_mins / atr_tf_mins).max(1.0).sqrt()` và kiểm tra `kama_equiv_atr.is_finite() && kama_equiv_atr > 0.0` (xóa bỏ `.max(1e-5)` để giữ nguyên độ chính xác 100% cho token `$0.000010` như PEPE/SHIB).
- Chặn tường minh `matches!(matrix.directional_force.get(i), Some(&v) if !v.is_finite())` trước khi gọi `matrix.directional_force_or(i, sensors)` để tránh `NaN` bị fallback nuốt thành `0.0`.
- **Thanh khoản đa thị trường (`Crypto + Forex + Chứng khoán`):** Chỉ chặn nến chết `0-vol` khi dữ liệu đang có thanh khoản hoạt động (`!current_vol.is_finite() || (current_vol <= 0.0 && vol_sma.is_finite() && vol_sma > 0.0)`), cho phép nhịp hồi cạn cung và dữ liệu Forex `0-vol`.

### Bước 2: Xu Hướng Vĩ Mô & Vùng Đón Cân Bằng Động `KAMA`
- `min_force = pb_cfg.min_directional_force.clamp(0.025, 0.30)`. Yêu cầu `dir_force.abs() >= min_force`; xác định `is_long = dir_force >= min_force`.
- Tính khoảng cách có dấu chuẩn hóa theo `kama_equiv_atr`:
  - **Long:** `delta_kama = (close - kama_mid) / kama_equiv_atr`
  - **Short:** `delta_kama = (kama_mid - close) / kama_equiv_atr`
- Yêu cầu nằm trong hộp cân bằng động quanh `KAMA`: `-inval_floor <= delta_kama <= max_dist`.
- **Trần `Z-Score` chống mua/bán đuổi ở đỉnh sóng:** Chặn nếu `(is_long && z_score > max_z) || (!is_long && z_score < -max_z)` với `max_z = pb_cfg.max_boundary_z.clamp(0.60, 2.60)` (default `1.60` phù hợp với sóng `4h` mạnh).

### Bước 3: Nến Đỡ Nhịp Hồi (`CLV` Lưỡng Cực) & Giữ Cấu Trúc 2 Nến
- Dùng đúng công thức `CLV` lưỡng cực chuẩn toàn hệ thống `[-1.0, +1.0]`:
  `clv = ((2.0 * close - (high + low)) / tr_span).clamp(-1.0, 1.0)`; `clv_dir = if is_long { clv } else { -clv }`.
- Yêu cầu đồng thời:
  1. `clv_dir >= pb_cfg.min_clv.clamp(0.10, 0.90)` (nhận cả nến xanh thuận chiều lẫn nến Hammer thân đỏ rút râu).
  2. Giữ vững cấu trúc 2 nến: chặn nếu `(is_long && close < prev_low) || (!is_long && close > prev_high)` để không bắt dao rơi đang phá đáy/đỉnh nến liền trước.

### Bước 4: Chấm Điểm 2 Trụ (50/50) + Pure `Orderflow` + SL Cấu Trúc 2 Nến
- **Trụ 1 (`50%` Setup Quality):**
  - `f_force = sat_unbounded(dir_force.abs(), min_force)`
  - `f_dist` liên tục hai phía quanh `KAMA` (triệt tiêu lỗi khi `inval_floor > max_dist`):
    `f_dist = if delta_kama >= 0.0 { sat_proximity(delta_kama, max_dist) } else { sat_proximity(-delta_kama, inval_floor) }`
  - `f_setup = 0.5 * (f_force + f_dist)`
- **Trụ 2 (`50%` Trigger & Pure `Orderflow`):**
  - Đọc `flow_imb = sensors.orderflow_imbalance_or(i, tick)` ($O(1)$ từ `init()`, `NaN` trên Forex/Stocks):
    - Nếu `flow_imb.is_finite()`: `flow_dir = if is_long { flow_imb } else { -flow_imb }`, `f_conv = clv_dir + 0.5 * (1.0 - clv_dir) * flow_dir.clamp(0.0, 1.0)`, `flow_penalty = if flow_dir < 0.0 { (1.0 + flow_dir).clamp(0.0, 1.0).powi(2) } else { 1.0 }`.
    - Nếu `NaN`: `(f_conv, flow_penalty) = (clv_dir, 1.0)`.
- `raw_score = ((0.5 * f_setup + 0.5 * f_conv) * flow_penalty).clamp(0.0, 1.0)`. Từ chối nếu `raw_score < pb_cfg.min_activation_score`.
- **SL cấu trúc 2 nến & `TP = None`:**
  - `buffer = current_atr * pb_cfg.struct_sl_buffer_atr.clamp(0.10, 2.50)`
  - Long: `raw_sl = low.min(prev_low) - buffer`; Short: `raw_sl = high.max(prev_high) + buffer`.
  - `sl = RiskManager::sanitize_structural_sl(is_long, close, raw_sl, 0.0015, buffer)` *(TODO Risk: sàn `0.0015` sẽ được thay bằng sàn thích nghi đa đòn bẩy ở Chặng 3)*, `suggested_tp: None`.

---

## 3. Bảng 7 Gen DNA Của `TacticalPullbackParams` (`DNA_WIDTH = 97`)

| # | Gen DNA | Dải `min..max` | `step` | Số bước | Default |
| :---: | :--- | :---: | :---: | :---: | :---: |
| 1 | `max_initial_sl_pct` | `0.04..0.15` | `0.01` | 11 | `0.15` |
| 2 | `min_directional_force` | `0.025..0.30` | `0.025` | 11 | `0.05` |
| 3 | `max_pullback_dist_atr` | `0.50..3.50` | `0.25` | 12 | `2.00` |
| 4 | `invalidation_buffer_atr` | `0.10..1.50` | `0.10` | 14 | `0.50` |
| 5 | `max_boundary_z` | `0.60..2.60` | `0.10` | 20 | `1.60` |
| 6 | `min_clv` | `0.10..0.90` | `0.05` | 16 | `0.20` |
| 7 | `struct_sl_buffer_atr` | `0.10..2.50` | `0.20` | 12 | `0.50` |

*(Trường `min_activation_score` giữ nguyên dạng non-DNA mặc định `0.05` để tương thích `Arbiter::get_scanner_min_activation`)*

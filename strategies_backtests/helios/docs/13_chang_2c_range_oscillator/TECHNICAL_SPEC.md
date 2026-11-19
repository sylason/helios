# 📐 Đặc Tả Kỹ Thuật Chặng 2C: Tái Cấu Trúc `RangeOscillator` (Phương Án C+)

> **Trạng thái:** Hoàn tất & Đã kiểm chứng (`251/251` test pass trên `helios`, `0 warnings`; `bot_engine` `cargo check` exit `0`)  
> **Phạm vi:** `strategies_backtests/helios` (`RangeOscillator` + dọn cảm biến ma `stoch_range`)  
> **DNA Impact:** `128 -> 129` (`+1` gen `tactical_sniper.range.max_squeeze_intensity`; xóa 2 trường không thuộc DNA là `indicators.stoch_range` và `tactical_sniper.range.max_boundary_touches`)

---

## 1. Bản Chất Bài Toán & Nguyên Lý Thiết Kế (First-Principles)

`RangeOscillator` khai thác thị trường **đi ngang có biên độ rõ ràng (Wide / Established Range-Bound)** khi giá dao động qua lại giữa 2 vách hộp cấu trúc `[VAL, VAH]` quanh trục cân bằng `POC = (VAL + VAH) / 2`.

So với `AbsorptionScout` (Chặng 2B — chuyên săn vùng nén chặt `squeeze >= squeeze_threshold` trước cú nổ), `RangeOscillator` hoạt động ở vùng **không bị nén chặt** (`squeeze <= max_squeeze_intensity`) nhằm triệt tiêu chồng chéo tín hiệu trong cùng chế độ `RangeBound`.

---

## 2. Luồng Xử Lý 4 Bước (Phương Án C+)

### Bước 1: Guard Số Học, Bối Cảnh Không Nén & Chống Nến Chết
- **An toàn giá & token siêu nhỏ (`$0.000010`):** Kiểm tra `open, high, low, close` hữu hạn, `close > 1e-12`, `candle_range = high - low > 1e-12`, `current_atr` hữu hạn và `> 0.0` (xóa hoàn toàn `.max(1e-5)` và `unwrap_or(1.0)`).
- **Tách bối cảnh khỏi `AbsorptionScout`:** Đọc `squeeze = matrix.squeeze_intensity.get(i).copied().unwrap_or(0.0)`. Từ chối nếu `!squeeze.is_finite() || squeeze > max_squeeze`.
- **Thanh khoản đa thị trường (`Crypto + Forex + Chứng khoán`):** Không bắt buộc `vol_z > 0` (cho phép nảy biên thanh khoản yên ả). Chỉ từ chối nến chết 0-volume trên sàn có thanh khoản hoạt động: `!current_vol.is_finite() || (current_vol <= 0.0 && vol_sma.is_finite() && vol_sma > 0.0)`.

### Bước 2: Hộp Ngang Thật `[VAL, VAH]` & Bằng Chứng Hồi `POC`
- **Hộp cơ sở bảo toàn Spring/UTAD 1–2 nến:** Quét `(i - lookback)..base_end` với `base_end = i.saturating_sub(1)`, `lookback = box_lookback.clamp(20, 240).min(i)` (yêu cầu `lookback >= 10`).
- **Sàn kinh tế đa tài sản:**
  $$\text{box\_height} \ge \max\Big(\text{min\_box\_atr} \times \text{ATR},\; 3.0 \times (2 \cdot \text{Fee} + \text{Slippage}) \times \text{Close}\Big)$$
- **Định hướng & Độ sát vách hộp (0 số ma thuật):**
  - `delta_norm = ((close - poc) / half_box).clamp(-1.0, 1.0)`
  - `edge_thresh = 0.5 * (1.0 + dead_zone)`
  - Cụm râu cực trị: `low_anchor = low.min(lows[prev_idx])` (Long), `high_anchor = high.max(highs[prev_idx])` (Short) với `prev_idx = i - 1`.
  - Long khi `delta_norm <= -dead_zone && close >= val && clv >= min_clv && low_anchor_norm <= -edge_thresh`.
  - Short khi `delta_norm >= dead_zone && close <= vah && clv <= -min_clv && high_anchor_norm >= edge_thresh`.
- **Chống xu hướng cầu thang 1 chiều (Bằng chứng hồi về `POC` với `t2 > t1`):**
  - Quét hộp cơ sở `(i - lookback)..base_end`: phải tồn tại nến `t1` chạm sát vách (`l_norm <= -edge_thresh` với Long / `h_norm >= edge_thresh` với Short) và một nến sau đó `t2 > t1` hồi tới ít nhất trục `POC` (`h >= poc` / `l <= poc`).
  - *Thứ tự kiểm tra bắt buộc:* kiểm tra `if seen_edge && h >= poc { poc_recovered = true; break; }` **trước** `if l_norm <= -edge_thresh { seen_edge = true; }` để không bỏ sót nến thân rộng chạm cả biên lẫn `POC`.

### Bước 3: Anti-Breakout Thuần `vol_z_score` & Anti-Falling Knife
- **Anti-Breakout tại `prev_idx = i - 1`:** Bỏ vòng lặp chết `i - 2` (do `i - 2` nằm trong hộp cơ sở nên không thể đóng ngoài `[VAL, VAH]`) và bỏ ngưỡng cứng `vol_ratio >= 2.5` + `clv_idx <= -0.70`. Chỉ chặn nếu `prev_vz.is_finite() && prev_vz >= breakout_vol_z` và nến `i - 1` đóng cửa phá vỡ vách hộp (`closes[prev_idx] < val` với Long / `closes[prev_idx] > vah` với Short).
- **Chống cản tàu / bắt dao rơi:** Chặn trực tiếp nếu `matrix.directional_force.get(i)` tường minh là `NaN/Inf` (tránh bị fallback `directional_force_or` nuốt thành `0.0`), sau đó đọc `dir_force = matrix.directional_force_or(i, sensors)`. Nếu `!dir_force.is_finite()` thì từ chối; Long bị chặn nếu `dir_force < -max_adverse`, Short bị chặn nếu `dir_force > max_adverse`.

### Bước 4: Chấm Điểm Universal `Orderflow`, SL Ngoài Vách Hộp & Bất Biến Hình Học `R:R`
- **Điểm `Orderflow` công bằng + Phạt mềm ngược dòng:**
  - `flow_imb = sensors.orderflow_imbalance_or(i, tick)` ($O(1)$ từ `init()`, `NaN` trên Forex/Stocks).
  - Nếu `flow_imb.is_finite()`:
    - `flow_dir = if is_long { flow_imb } else { -flow_imb }`
    - `f_conv = clv_dir + 0.5 * (1.0 - clv_dir) * flow_dir.clamp(0.0, 1.0)` (50/50 Crypto bằng đúng Forex `clv_dir`, không bão hòa `1.00` trên altcoin thanh khoản mỏng).
    - `flow_penalty = if flow_dir < 0.0 { (1.0 + flow_dir).clamp(0.0, 1.0).powi(2) } else { 1.0 }`
  - Nếu `NaN` (Forex/Stocks/dữ liệu cũ): `(f_conv, flow_penalty) = (clv_dir, 1.0)`.
  - `raw_score = ((0.5 * delta_norm.abs() + 0.5 * f_conv) * flow_penalty).clamp(0.0, 1.0)`. Từ chối nếu `raw_score < range_cfg.min_activation_score`.
- **Neo SL ngoài vách hộp:**
  - Long: `raw_sl = low_anchor.min(val) - buffer`, `tp = vah`.
  - Short: `raw_sl = high_anchor.max(vah) + buffer`, `tp = val`.
  - Truyền thẳng `buffer` vào `RiskManager::sanitize_structural_sl` (bỏ ghi đè `current_atr * 0.20`).
- **Bất biến hình học hộp (`min_rr_ratio = 1.50`):** Giữ lại vì `Arbiter::ev_hurdle` chỉ kiểm tra `|TP - Price| / Price`, không kiểm tra tỷ lệ `Reward / Risk`. Yêu cầu `risk.is_finite() && risk > 1e-12 && reward.is_finite() && reward > 0.0 && reward / risk >= min_rr`.

---

## 3. Bảng 9 Gen DNA Của `TacticalRangeParams` (`DNA_WIDTH = 129`)

| # | Gen DNA | Dải `min..max` | `step` | Số bước | Default |
| :---: | :--- | :---: | :---: | :---: | :---: |
| 1 | `max_initial_sl_pct` | `0.04..0.15` | `0.01` | 11 | `0.15` |
| 2 | `max_squeeze_intensity` *(MỚI)* | `0.30..0.90` | `0.05` | 12 | `0.65` |
| 3 | `struct_sl_buffer_atr` | `0.10..2.50` | `0.20` | 12 | `0.30` |
| 4 | `max_adverse_force` | `0.00..0.50` | `0.025` | 20 | `0.15` |
| 5 | `box_lookback` | `20.0..240.0` | `10.0` | 22 | `40` |
| 6 | `min_box_atr` | `1.50..5.00` | `0.25` | 14 | `2.00` |
| 7 | `dead_zone_ratio` | `0.25..0.75` | `0.025` | 20 | `0.50` |
| 8 | `min_clv` | `0.10..0.90` | `0.05` | 16 | `0.35` |
| 9 | `breakout_vol_z` | `1.50..3.50` | `0.10` | 20 | `2.00` |

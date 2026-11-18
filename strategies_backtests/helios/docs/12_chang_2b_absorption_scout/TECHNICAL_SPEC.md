# 📘 TECHNICAL_SPEC — Chặng 2B: Thiết Kế Lại `AbsorptionScout` (KISS + Pure Orderflow + 128 DNA)

**Trạng thái:** Đã duyệt `/plan` & `/helios-audit` (16/16 PASS — Phương án B+)  
**Phạm vi:** Duy nhất `AbsorptionScout` (`src/scanners/absorption.rs`) + cấu hình/cảm biến liên quan (`TacticalAbsorptionParams`, dọn 2 gen ma `vwma`)  
**Tổng số chiều DNA sau Chặng 2B:** `132 -> 128` (`-2` `indicators.vwma`, `-1` `spring_tolerance`, `-1` `mfi_absorption_thresh`)

---

## 1. Bản Chất Nghiệp Vụ & Tách Biệt Regime (Anti-Overlap)

Ngoài đời thực, **AbsorptionScout** chỉ săn **duy nhất 1 pha**: thị trường **đang nén chặt (Squeeze Compression)**, có **râu nến quét thanh khoản tại biên vùng nén** nhưng **lực đối ứng hấp thụ toàn bộ lệnh quét**, đẩy giá đóng cửa rút chân mạnh vào lại trong nửa phòng tương ứng (`0.0 <= %B_close <= 0.50` cho Long, `0.50 <= %B_close <= 1.0` cho Short).

| Khía cạnh | Thiết kế cũ (Vấn đề) | Thiết kế mới Chặng 2B (Phương Án B+) |
| :--- | :--- | :--- |
| **Điều kiện nén** | Thiếu chốt `squeeze >= sqz_thresh`, bắn ngay cả khi biến động mở rộng (giẫm chân `TrendPullback`/`RangeOscillator`). | **Chốt cứng Bước 1:** `squeeze >= sqz_thresh` & `bb_width >= ATR + 2 * Friction * Close`. |
| **Độ lệch MTF (`i-1`)** | Dùng `curr_mfi > prev_mfi` & `force_deceleration` trên chỉ báo MTF (`15m`/`1h`) $\rightarrow$ khóa chết `14/15` phút và đè lặp `ClimaxReversal`. | **Gỡ bỏ hoàn toàn** đạo hàm `i-1` của `MFI` và `directional_force`; bỏ luôn `mfi_absorption_thresh`. |
| **Hình thái rút râu** | Chặn bởi `spring_tolerance` (cấm thu hồi khỏe vượt quá trần phụ dưới `bb_middle`) và phạt `sat_ratio_damped` khi râu dài. | **Chỉ giữ nửa phòng chuẩn:** `%B_low <= max_bound`, `CLV >= min_clv`, `0.0 <= %B_close <= 0.50` (Long; đối xứng Short). |
| **Thanh khoản & Orderflow** | Chỉ dựa vào `vol_z_score` MTF (dễ trễ ở phút kích hoạt) và không dùng `TakerBuyVolume`. | Cứu thanh khoản bằng `raw_vol_z > 0.0 \|\| (vol_sma.is_finite() && vol_sma > 0.0 && current_vol > vol_sma)`. Dùng `sensors.orderflow_imbalance_or(i, tick)` ($O(1)$) cho 1 bản **Universal** (Crypto dùng cộng hưởng + Soft Penalty `(1 + flow_dir)^2`, Forex/Chứng khoán trả `NaN` dùng thuần `CLV`). |
| **Tài sản giá siêu nhỏ** | `(high - low).max(1e-5)` làm méo `CLV` của token `$0.00001`. | Guard hữu hạn OHLC + `candle_range <= 1e-12` (Defect #1 Fix). |
| **Gen ma `vwma`** | Tồn tại `indicators.vwma` (`2` gen) và `sensors.vwma` nhưng không có bất kỳ nơi nào đọc. | Xóa vĩnh viễn khỏi `IndicatorsConfig`, `HeliosSensors`, `SensorManager::init_sensors`. |

---

## 2. Luồng Xử Lý 4 Bước (`AbsorptionScanner::scan`)

1. **Bước 1 — Vệ Sinh OHLC & Đúng Bối Cảnh Nén:**
   - Guard hữu hạn: `open, high, low, close, raw_atr` phải `is_finite()`, `close > 1e-12`, `candle_range = high - low > 1e-12`, `raw_atr > 0.0`.
   - Ngưỡng nén bắt buộc: `squeeze >= sqz_thresh` (`squeeze_threshold.clamp(0.10, 0.90)`).
   - Biên độ phí sàn tối thiểu: `bb_width > 0.0` và `bb_width >= raw_atr + 2.0 * Friction_ROE * close` (hoặc tương đương `min_required_width` hiện hành).
2. **Bước 2 — Đúng Hình Thái Đỡ/Xả Giá Tại Biên:**
   - Tính `CLV = ((close - low) - (high - close)) / candle_range` trong `[-1.0, 1.0]`.
   - Tính `%B_low`, `%B_high`, `%B_close` trên dải Bollinger `[bb_lower, bb_upper]`.
   - **Long:** `%B_low <= max_bound && clv >= min_clv && pct_b_close >= 0.0 && close <= bb_middle`.
   - **Short:** `%B_high >= (1.0 - max_bound) && clv <= -min_clv && pct_b_close <= 1.0 && close >= bb_middle`.
3. **Bước 3 — Có Thanh Khoản & Không Cản Tàu Ngược Xu Hướng:**
   - Thanh khoản: `raw_vol_z > 0.0 || (vol_sma.is_finite() && vol_sma > 0.0 && current_vol > vol_sma)`.
   - Guard `directional_force`: `if !dir_force.is_finite() { return None; }`.
   - Chặn bắt dao rơi: Long chặn khi `dir_force < -max_adverse_force`; Short chặn khi `dir_force > max_adverse_force` (`max_adverse_force.clamp(0.0, 0.50)`).
4. **Bước 4 — Chấm Điểm 2 Trụ + Pure Orderflow Soft Penalty & SL Cấu Trúc:**
   - Trụ 1 (`f_sqz`): cường độ nén chuẩn hóa.
   - Trụ 2 (`f_absorption = 0.5 * (f_vol + f_flow_conv)`): kết hợp xung lực volume (`f_vol`) và đồng thuận dòng tiền (`f_flow_conv`).
     - Nếu `taker_flow = sensors.orderflow_imbalance_or(i, tick)` hữu hạn (Crypto có dữ liệu sàn): tính `flow_dir = dir_sign * taker_flow`; nếu `flow_dir >= 0.0` thì pha trộn cộng hưởng cùng `clv_dir`, nếu `flow_dir < 0.0` thì nhân Soft Penalty `(1.0 + flow_dir).clamp(0.0, 1.0).powi(2)`.
     - Nếu `taker_flow` là `NaN` (Forex/Chứng khoán/dữ liệu cũ): `f_flow_conv = clv_dir` thuần túy, không pha tạp.
   - Điểm cuối kết hợp bằng `convex_combine(f_sqz, f_absorption, squeeze_weight)` và giới hạn trong `[min_activation_score, 1.0]` khi đạt ngưỡng.
   - SL cấu trúc: `low - struct_sl_buffer_atr * raw_atr` (Long) hoặc `high + struct_sl_buffer_atr * raw_atr` (Short), chuẩn hóa qua `RiskManager::sanitize_structural_sl`.

---

## 3. Cân Bằng DNA (`TacticalAbsorptionParams` — 8 Gen Cốt Lõi)

| Tên Gen DNA | `min .. max` | `step` | Số bước | Default | Ghi chú |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `max_initial_sl_pct` | `0.04 .. 0.15` | `0.01` | 11 | `0.15` | Trần ROE rủi ro ban đầu |
| `squeeze_threshold` | `0.10 .. 0.90` | `0.05` | 16 | `0.50` | Ngưỡng nén bắt buộc |
| `vol_z_threshold` | `0.50 .. 3.50` | `0.15` | 20 | `2.00` | Ngưỡng bão hòa Volume Z-Score |
| `struct_sl_buffer_atr` | `0.10 .. 2.50` | `0.15` | 16 | `0.50` | Đệm ATR cho SL cấu trúc |
| `max_adverse_force` | `0.00 .. 0.50` | `0.025` | 20 | `0.15` | Chặn lực định hướng ngược chiều |
| `min_clv` | `0.10 .. 0.90` | `0.05` | 16 | `0.20` | Ngưỡng rút chân/đè đầu tối thiểu |
| `max_boundary_pct_b` | `0.05 .. 0.45` | `0.025` | 16 | `0.40` | Độ sâu vùng quét biên `%B` |
| `squeeze_weight` | `0.10 .. 0.90` | `0.05` | 16 | `0.50` | Trọng số trụ nén vs trụ hấp thụ |

**Các gen đã loại bỏ (`-4` gen $\rightarrow$ `DNA_WIDTH = 128`):**
- `indicators.vwma.period`, `indicators.vwma.timeframe` (`-2` gen ma)
- `tactical_sniper.absorption.spring_tolerance` (`-1` gen)
- `tactical_sniper.absorption.mfi_absorption_thresh` (`-1` gen)

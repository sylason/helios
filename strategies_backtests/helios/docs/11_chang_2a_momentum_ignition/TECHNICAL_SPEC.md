# 📐 Technical Spec — Chặng 2A: Thiết Kế Lại `MomentumIgnition` (KISS + Pure Orderflow + 132 DNA)

> **Kế hoạch đã duyệt:** [plan_chang_2a_momentum_ignition.md](file:///C:/Users/PC/.gemini/antigravity/brain/f1034055-43b6-4972-9376-0a3d01f548b5/plan_chang_2a_momentum_ignition.md)  
> **Phạm vi:** `strategies_backtests/helios` (`Sensors`, `Config/DNA`, `MomentumIgnitionScanner`, Tests)

---

## 1. Tầng `Sensors` (Pure Orderflow Imbalance — Không Pha Tạp `CLV`)

- **Vị trí khởi tạo:** Kiểm tra cột `"TakerBuyVolume"` **1 lần duy nhất** tại `strategy.rs::init()` $\rightarrow$ `SensorManager::init_sensors(ctx, ind)` trước vòng lặp `next()`.
- **Hàm thuần túy dùng chung (DRY):**
  $$\text{compute\_orderflow\_imbalance\_point}(\text{vol}, \text{tbv}) = \begin{cases} \text{clamp}\!\left(\dfrac{2 \cdot \text{tbv} - \text{vol}}{\text{vol}}, -1.0, +1.0\right) & \text{nếu } \text{tbv} \ge 0,\ \text{vol} > 10^{-12} \\ \text{NaN} & \text{nếu thiếu / } \text{NaN} / \text{vol} \le 10^{-12} \end{cases}$$
- **Đọc tại `O(1)` trong `next()` (`HeliosSensors::orderflow_imbalance_or`):**
  1. Nếu `self.orderflow_imbalance` đã được nạp trong `init()` (Crypto): đọc `self.orderflow_imbalance.get(i)`.
  2. Nếu `self.orderflow_imbalance.is_empty() && !self.closes.is_empty()`: `init()` đã xác nhận tài sản này **không có cột `TakerBuyVolume`** (Forex / dữ liệu cũ) $\rightarrow$ trả `f64::NAN` ngay lập tức ($O(1)$, không tra `HashMap`).
  3. Chỉ khi cả `orderflow_imbalance` lẫn `closes` đều rỗng (Mock Test tạo `HeliosSensors::default()` không qua `init()`): mới đọc dự phòng từ `tick.data_view.raw_cache().custom_columns.get("TakerBuyVolume")`.
- **Dọn bỏ:** Xóa `rsi_momentum` khỏi `HeliosSensors` và `SensorManager`.

---

## 2. Tầng `Config & DNA` (`DNA_WIDTH: 137 -> 132`)

- **Xóa 5 gen thừa:**
  - `IndicatorsConfig.rsi_momentum: RsiParams` (`-2` gen).
  - `TacticalMomentumParams`: `rsi_threshold` (`-1`), `w_volume` (`-1`), `min_mtf_headroom_rr` (`-1`).
- **Giữ tạm đến Chặng 3 (Non-DNA):** `stagnation_exit_bars` và `stagnation_max_roe` (có `// TODO(Chặng 3)` ghi rõ đây là số hardcode cần thay thế hoặc gỡ ở Chặng 3 khi tái cấu trúc `risk/trailing.rs`).
- **9 Gen DNA Cốt Lõi Của `TacticalMomentumParams` (11–20 bước cho `SubspaceSplit`):**

| Tên Gen | `min .. max` | `step` | Số bước | Default |
| :--- | :---: | :---: | :---: | :---: |
| `max_initial_sl_pct` | `0.04 .. 0.15` | `0.01` | 11 | `0.15` |
| `vol_z_threshold` | `0.50 .. 3.50` | `0.15` | 20 | `2.00` |
| `struct_sl_buffer_atr` | `0.10 .. 2.50` | `0.15` | 16 | `0.50` |
| `min_clv` | `0.10 .. 0.90` | `0.05` | 16 | `0.20` |
| `max_adverse_force` | `0.00 .. 0.50` | `0.025` | 20 | `0.15` |
| `w_breakout` | `0.10 .. 0.90` | `0.05` | 16 | `0.50` |
| `squeeze_threshold` | `0.10 .. 0.90` | `0.05` | 16 | `0.40` |
| `max_breakout_extension_atr` | `0.50 .. 3.50` | `0.15` | 20 | `1.50` |
| `min_ignition_range_atr` | `0.20 .. 1.50` | `0.10` | 13 | `0.60` |

---

## 3. Tầng `MomentumIgnitionScanner` (`src/scanners/momentum_ignition.rs`)

1. **Đúng thời điểm (Trigger):** `prior_squeeze >= squeeze_threshold` ở `i - 1`, và cây nến `i` là **nến đầu tiên** cắt vượt `bb_mom` (`Rising Edge`).
2. **Đúng lực nến & thanh khoản:**
   - Biên độ nến `candle_range >= min_ignition_range_atr * atr` (loại nến que tăm).
   - Nến đóng cùng hướng phá vỡ và dứt khoát không rút râu ngược (`close > open && clv >= min_clv` cho Long; ngược lại cho Short).
   - Khối lượng vượt trung bình: cho qua nếu `raw_vol_z > 0.0` **HOẶC** `current_vol > vol_sma_1m` (cứu `Rising Edge` khi `vol_z_score` khung `3m/5m` chưa đóng nến), nhưng vẫn VETO nếu cả hai đều cạn thanh khoản.
3. **Tránh rủi ro vĩ mô & đu đỉnh:**
   - Không lao ngược thác lũ vĩ mô (`dir_force` trong ngưỡng `max_adverse_force.clamp(0.0, 0.50)`).
   - Chưa phóng quá xa ngoài biên (`dist <= atr * max_breakout_extension_atr`).
4. **Chấm điểm 2 Trụ Trực Giao & Soft Orderflow Penalty:**
   - Nếu `flow_imb.is_finite()` (Crypto có `TakerBuyVolume`):
     - `flow_dir` theo hướng lệnh.
     - $f_{\text{conviction}} = 0.5 \cdot (\text{BOP} + \text{clamp}(\text{flow\_dir}, 0, 1))$.
     - Nếu `flow_dir < 0.0`: `penalty = (1.0 + flow_dir).powi(2)`. Ngược lại `1.0`.
   - Nếu `!flow_imb.is_finite()` (Forex / dữ liệu cũ):
     - $f_{\text{conviction}} = \text{BOP}$, `penalty = 1.0` (không đếm trùng `CLV`).
   - $\text{raw\_score} = \text{clamp}\!\left(\text{convex\_combine}([f_{\text{conviction}}, f_{\text{vol}}], [w_{\text{break}}, 1 - w_{\text{break}}]) \cdot \text{penalty},\ 0,\ 1\right)$.
   - Đặt `suggested_sl` theo đáy/đỉnh nến qua `RiskManager::sanitize_structural_sl`; để `suggested_tp = None`.

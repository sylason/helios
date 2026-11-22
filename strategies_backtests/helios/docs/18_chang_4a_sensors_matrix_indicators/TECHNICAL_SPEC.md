# TECHNICAL SPECIFICATION — CHẶNG 4A: TÁI CẤU TRÚC SENSORS, MATRIX, INDICATORS CONFIG & SỬA LỖI `ferro_trade::keltner_channel`

- **Phạm vi:** 2 repository độc lập (`ferro_trade` + `strategies_backtests/helios`), kiểm tra chéo `trading_bot/bot_engine`.
- **Trạng thái kiểm định:** Toàn bộ 5 nhóm + 2 khớp nối tích hợp đều đã qua thẩm định `/helios-audit` 16/16 PASS.
- **Thay đổi DNA:** `HeliosConfigV3::DNA_WIDTH` giảm từ `74` xuống `69` (`-3` từ xóa `KeltnerParams`, `-2` từ xóa `MicroNAtrParams`).
- **Tối ưu tài nguyên GA:** Giảm ròng `-3` mảng 43k phần tử trên mỗi cá thể GA (`-5` mảng thừa: `kc_upper`, `kc_lower`, `micro_natr`, `bb_width_norm`, `trend_strength`; `+2` mảng đồng khung: `chaos_er`, `bb_atr`).

---

## 1. Sửa Lỗi Cốt Lõi `ferro_trade::keltner_channel`
- **Vị trí:** `ferro_trade/src/indicators/calculate/bulk.rs` (`L1488-1494`).
- **Nguyên nhân gốc:** `yata::KeltnerChannel` trả về `IndicatorResult::new(&[source, upper, lower], &[signal])` (`0 = Close`, `1 = Upper`, `2 = Lower`), nhưng `ferro_trade` đọc nhầm `0 = Upper, 1 = Middle, 2 = Lower`, khiến `kc_w = Close - Lower < 0` 100% trong pha downtrend và làm `squeeze_intensity = 0.00`.
- **Giải pháp:**
  ```rust
  let u = res.value(1);
  let l = res.value(2);
  upper_band[i] = u;
  middle_band[i] = 0.5 * (u + l);
  lower_band[i] = l;
  ```

---

## 2. Nhóm 1 — Matrix & Sensors Wiring (`PA B + Ticket #1 + Khớp nối #2`)
- **Đồng trục `chaos_index`:** Bổ sung `s.chaos_er = ctx.efficiency_ratio(ind.natr.timeframe, "ChaosER", ind.natr.period)` (cùng khung & chu kỳ với `chaos_ratio`).
- **Công thức mới không số ma thuật (xóa trần `1 - ER`):**
  $$\text{energy} = \max(\text{raw\_chaos} - 1.0,\ 0.0) \cdot (1.0 - \text{clamp}(\text{chaos\_er}, 0, 1))$$
  $$\text{chaos\_index} = \text{clamp}(\tanh(\text{energy}),\ 0.0,\ 1.0)$$
- **Honest `NaN` Policy:** Cả 3 trục `chaos_index`, `squeeze_intensity`, `directional_force` trả `f64::NAN` trung thực khi dữ liệu đầu vào `NaN`/`±Inf` hoặc bất hợp lệ (`raw_chaos < 0`, `bu < bl`, `atr < 0`, `bb_nbdev <= 0`); nến phẳng hợp lệ (`atr == 0.0`, finite) trả `0.0`.
- **Xóa 2 mảng chết:** Xóa `bb_width_norm` và `trend_strength` khỏi `MarketMatrixV3` (`telemetry/cards.rs` tính inline `adx / 100.0`).
- **Guard hạ lưu (Ticket #1 & Khớp nối #2):**
  1. `scanners/momentum_ignition.rs`: `!prior_squeeze.is_finite() || prior_squeeze < min_squeeze`.
  2. `matrix/mod.rs` (`directional_force_or`): trả trực tiếp `self.directional_force.get(i).copied()` không nuốt `NaN` tường minh.
  3. `gatekeeper/chaos.rs`: `if !val.is_finite() { break; }` trong vòng lặp lookback 5 nến.
  4. `gatekeeper/regime.rs`: đổi `.is_nan()` sang `!v.is_finite()`.

---

## 3. Nhóm 2 — Tinh Gọn & Hardening `sensors/normalizer.rs` (`PA 2A`)
- Xóa 8 hàm + `FenwickTree` chết (~258 dòng V2).
- Giữ 3 hàm sống (`sat_unbounded`, `sat_proximity`, `convex_combine`), nâng cấp guard từ `.is_nan()` sang `.is_finite()` và thay sàn cứng `1e-5`/`1e-9` bằng `<= 0.0`.

---

## 4. Nhóm 3 — Thay `KeltnerParams` Bằng `bb_atr` & `bb_nbdev` (`PA 3B+ + Khớp nối #1`)
- Xóa `KeltnerParams` (`-3` gen DNA), xóa `kc_upper`/`kc_lower`, bỏ `MaType` import và 2 dòng sync Keltner trong `strategy.rs`.
- Thêm `s.bb_atr = ctx.atr(ind.bbands.timeframe, "ATR_BB", ind.bbands.period)` và `s.bb_nbdev = ind.bbands.nbdev` (kèm `Default` thủ công đặt `bb_nbdev: 2.0` và fail-fast `!nbdev.is_finite() || nbdev <= 0.0` tại `SensorManager::init_sensors`).
- Công thức `squeeze_intensity` trực giao tuyệt đối với `nbdev`:
  $$\text{ratio} = \frac{(\text{bb\_upper} - \text{bb\_lower}) / \text{bb\_nbdev}}{1.5 \cdot \text{bb\_atr}} = \frac{2\sigma}{1.5 \cdot \text{ATR}}, \quad \text{squeeze} = \frac{1}{1 + \text{ratio}^2}$$
- Tinh chỉnh `BbandsParams`: `period ∈ [10..60, step 2]`, `nbdev ∈ [1.5..3.0, step 0.25]`, `timeframe ∈ {5m, 15m, 1h, 4h}`.

---

## 5. Nhóm 4 — Xóa `MicroFlatline` & Đồng Bộ `MacroFlatline` (`PA 4D+ + Ticket #4 & #4B`)
- Xóa `MicroNAtrParams` (`-2` gen DNA), `sensors.micro_natr`, `GateVetoReason::MicroFlatline`, `GateEvaluation::{micro_natr_pct, micro_fee_floor_pct}`, nhánh match trong `regime.rs` và `defense_ledger.rs`.
- Đồng bộ `MacroFlatline` trong `gatekeeper/mod.rs`:
  - `roundtrip_fee_pct = RiskManager::effective_friction(risk_base) * 100.0` (đã gồm `live_spread_pct`).
  - Sanitize `min_natr_threshold` (`finite` và `>= 0.0`).
  - `DataAnomaly` guard: `!current_chaos.is_finite() || !market_natr_pct.is_finite() || market_natr_pct < 0.0 || !current_atr_sl.is_finite() || !current_price.is_finite() || current_price <= 0.0 || current_atr_sl <= 0.0`.
- `telemetry/cards.rs`: harden phép tính hiển thị `(atr_sl / price) * 100.0` với `price.is_finite() && price > 0.0 && atr_sl.is_finite()`.

---

## 6. Nhóm 5 — Chuẩn Hóa Tầng Vĩ Mô & Xóa `WarmupConfig` (`PA 5E`)
- Xóa struct chết `WarmupConfig` tại `config/mod.rs`.
- Đồng trục `s.efficiency_ratio = ctx.efficiency_ratio(ind.adx.timeframe, "ER", ind.adx.period)` (chấm dứt lệch khung `MacroRegime` & dị tật `ER(2) = 1.00`, khôi phục trực giao cho `KamaParams`).
- Chuẩn hóa dải DNA Vĩ mô (tất cả chia hết step):
  - `AdxParams`: `timeframe ∈ {15m, 1h, 4h}`, `period ∈ [8..36, step 2]` (15 nấc).
  - `KamaParams::short_period`: `min = 6.0, max = 18.0, step = 2.0` (7 nấc, luôn `< long_period.min = 20.0`).
  - `NAtrParams::period`: `min = 8.0, max = 60.0, step = 2.0` (27 nấc).

# TECHNICAL SPECIFICATION — TIỂU CHẶNG 4B-3: `Chaos Hysteresis` + `Economic Floor` + DRY `effective_friction` (4B + M2+)

- **Phạm vi:** `strategies_backtests/helios` (`src/config/arbiter.rs`, `src/gatekeeper/chaos.rs`, `src/gatekeeper/floor.rs`, `src/gatekeeper/mod.rs`, `src/risk/trailing.rs`, `src/scanners/absorption.rs`, `src/scanners/range_osc.rs`, `tests/gatekeeper/test_chaos_hysteresis.rs`, `tests/arbiter/test_auction.rs`, `tests/integration/test_strategy_lifecycle.rs`).
- **Trạng thái kiểm định:** Đạt `16/16 /helios-audit PASS` + vòng `/grill-me` chốt đồng nhất `effective_friction * mult`.
- **Thay đổi DNA:** `HeliosConfigV3::DNA_WIDTH` giữ nguyên **`69`** (0 tăng số chiều DNA).

---

## 1. Nâng Cấp `Chaos Hysteresis` — Cách 4B (`gatekeeper/chaos.rs`)

- **Giải quyết tận gốc lỗi chết lâm sàng 93%–98% thời gian trên khung MTF (`15m / 1h / 4h`):**
  - Bỏ `lookback_bars = 5` cứng theo bar `1m`.
  - Khi `t_exit <= current_chaos < t_enter`: quét ngược tối đa `MAX_SCAN_BARS = 4096` bar, đếm số bậc chuyển giá trị MTF `(val - prev_val).abs() > 1e-12` tối đa `MAX_TRANSITIONS = 16`.
  - Cắt sớm ngay khi gặp `!val.is_finite() || val < 0.0`, `val < t_exit`, hoặc `val >= t_enter`.
  - 0 phụ thuộc mốc `15m`, 0 thêm RAM/field vào `MarketMatrixV3`.
- **Sanitize & Chống khóa vĩnh viễn:**
  - `sanitize_chaos_enter(raw)`: kẹp `[0.05, 0.99]` nếu hữu hạn và `> 0.0`, ngược lại fallback `0.65` (dùng chung cho `gatekeeper/mod.rs`, `chaos.rs`, và `risk/trailing.rs`).
  - `delta`: kẹp `[0.0, (t_enter - 0.01).max(0.0)]` (fallback `0.10`), đảm bảo `t_exit = (t_enter - delta).max(0.01) > 0.0` -> không bao giờ khóa vĩnh viễn khi thị trường bình yên (`0.0`).

---

## 2. Nâng Cấp Sàn Kinh Tế Phi Thứ Nguyên — Cách M2+ (`floor.rs` & `config/arbiter.rs`)

- **Công thức:**
  $$\text{fee\_floor\_pct} = \text{RiskManager::effective\_friction}(\text{risk\_base}) \times 100.0$$
  $$\text{required\_min\_natr\_pct} = \text{fee\_floor\_pct} \times \max(1.0,\ \text{min\_natr\_friction\_mult})$$
  $$\text{min\_alpha\_pct} = (\text{required\_min\_natr\_pct} - \text{fee\_floor\_pct}).\max(0.0)$$
- **Dải DNA Universal (`ArbiterConfig`, giữ nguyên `DNA_WIDTH == 69`):**
  - `chaos_veto_threshold`: `0.40 -> 0.95`, `step = 0.05` (**12 nấc**, Default `0.65`).
  - `min_natr_friction_mult`: `1.00 -> 10.00`, `step = 0.25` (**37 nấc**, Default `2.25`, không gắn alias vào `min_natr_threshold` `%` cũ để tránh lệch thứ nguyên).
- **Phòng vệ `DataAnomaly`:**
  - `gatekeeper/mod.rs` chặn thêm `current_chaos < 0.0 -> DataAnomaly`.
  - `floor::check_economic_floor` tự phòng vệ `NaN / < 0.0 -> DataAnomaly`.

---

## 3. Gom DRY 100% Ma Sát Sàn (`scanners/absorption.rs` & `scanners/range_osc.rs`)

- Thay 2 chỗ tính tay `(2.0 * taker_fee_rate + slippage_allowance_pct).max(0.0)` cuối cùng trong crate bằng `RiskManager::effective_friction(risk_base)` để cả 2 scanner phản ứng tức thì khi `live_spread_pct` giãn rộng lúc chạy Live.

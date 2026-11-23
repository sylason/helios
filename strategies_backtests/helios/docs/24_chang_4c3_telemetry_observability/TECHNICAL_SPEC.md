# TECHNICAL SPECIFICATION — TIỂU CHẶNG 4C-3: `Telemetry & DefenseLedger Observability` (Phương Án `4C-3++`)

- **Phạm vi:** `strategies_backtests/helios` (`src/types/mod.rs`, `src/telemetry/{mod.rs, cards.rs, defense_ledger.rs}`, `src/strategy.rs`, `tests/risk/test_position_sizing.rs`).
- **Trạng thái kiểm định:** Đạt `16/16 /helios-audit PASS` + 3 vòng tự chất vấn (`T1 + D1+ + C1+ + H1 + Compile-Time ScannerId`).
- **Thay đổi DNA & Giao dịch:** `DNA_WIDTH` giữ nguyên `68`, 0 thay đổi logic vào/thoát lệnh, 0 chi phí GA, 0 breaking changes với `trading_bot/bot_engine`.

---

## 1. Compile-Time `ScannerId` & Shared Helpers (`types/mod.rs`, `telemetry/mod.rs`)
- `ScannerId::ALL` + `ScannerId::short_label(self)` (dùng `match self` exhaustive -> compiler Rust bắt buộc cập nhật khi thêm Scanner mới).
- `telemetry::format_eligible_scanners(regime)`: duyệt `ScannerId::ALL` lọc qua `is_scanner_eligible_for_regime`, triệt tiêu 100% hardcode danh sách scanner ở `cards.rs` và `defense_ledger.rs`.
- `telemetry::format_adaptive_price(v: f64)`:
  - `!is_finite()` -> `"N/A"`; `abs == 0.0` -> `"0.00"` (chống `-0.00`).
  - `abs >= 100.0` -> `{:.2}` (BTC/ETH/Gold); `>= 10.0` -> `{:.4}` (Altcoin); `>= 0.01` -> `{:.5}` (Forex 5 chữ số `1.08425`, DOGE); `>= 1e-6` -> `{:.8}` (PEPE/SHIB); `< 1e-6` -> `{:.3e}` (siêu sub-cent).

---

## 2. Tái Cấu Trúc DRY & Vá Lỗi `src/telemetry/cards.rs` (`C1+`)
- Tách 3 helper private: `format_bar_time` (guard `*ts > 0`), `push_auction_ledger`, `push_sensors_and_matrix`.
- Đảo ưu tiên `veto_tier_str`: `Gatekeeper -> LiquidationRiskVeto -> StructuralRiskVeto -> FrictionalHurdleVeto -> ConflictEliminated ("TIER 2 (ARBITER CONFLICT DEADLOCK)") -> RegimeIneligible ("TIER 1.5 (STRUCTURAL ELIGIBILITY ROUTING)") -> Fallback`.
- Vá panic `tick.highs()[i]` -> `.get(i).copied()`, guard chia cho `0` ở `sl_dist_pct`/`tp_dist`, `.clamp(-1.0, 1.0)` cho `clv`, sửa nhãn TP (`"Dynamic Trailing (No Fixed TP)"`) và luôn hiện TP kể cả khi SL bị `[CLAMPED: LIQ GUARD]`.

---

## 3. Máy Trạng Thái & Đồng Bộ `src/telemetry/defense_ledger.rs` (`T1 + D1+ + H1`)
- **State Machine `on_gatekeeper_tick`:** Dùng `is_new_veto` -> không nuốt cảnh báo `[GATEKEEPER ENGAGED]` khi chuyển trực tiếp sang bão mới (`Chaos -> FlashCrash`), tăng `gatekeeper_state_transitions` đúng 1 lần; thêm `active_veto_bars` và dùng `active_veto_bars.max(current_bar.saturating_sub(veto_start_bar))` (hết `0 bars` trên Live Sliding Window, giữ đúng test nhảy cóc `49 bars`).
- **Universal Timeframe (`H1`):** `base_bar_secs: f64` + `set_base_bar_secs(secs)` + `effective_bar_secs()` (fallback `60.0` chống `Default == 0.0` & `NaN`), tính giờ bão `bars * effective_bar_secs() / 3600.0` (miễn nhiễm cuối tuần Forex/Stock) và `bars_per_hour` cho Heartbeat (kèm `heartbeat_initialized` bít bug `bar == 0`).
- **Đồng bộ Chặng 3A & 4C-2 (`T1 + D1+`):** Xóa `squeeze, max_squeeze` & `trend_pb_chop_zone_vetos` (đổi `>` -> `>=` khớp `TrendPBScanner`); xóa `sl_clamped_to_playbook_cap` & rút gọn `on_sl_clamped(&mut self)`; đổi nhãn `"15% ROE"` -> `Liquidation / Structural SL Guard`; thêm `data_anomaly_bars`, `ev_hurdle_vetos` (theo proposal), `conflict_deadlock_vetos` (theo tick bằng `.any(...)`).

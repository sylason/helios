# TODO & TEST CHECKLIST — TIỂU CHẶNG 4C-3 (`Telemetry & DefenseLedger Observability`)

## Step 0: Tài liệu
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md` trong `docs/24_chang_4c3_telemetry_observability/`.

## Step 1: Compile-Time `ScannerId` & Shared Telemetry Helpers
- [x] `src/types/mod.rs`: thêm `ScannerId::ALL` & `ScannerId::short_label(self)` (exhaustive `match`).
- [x] `src/telemetry/mod.rs`: thêm `format_adaptive_price(v: f64)` & `format_eligible_scanners(regime)`.

## Step 2: Tái cấu trúc DRY & Vá lỗi `src/telemetry/cards.rs`
- [x] Tách 3 helper private (`format_bar_time`, `push_auction_ledger`, `push_sensors_and_matrix`) cắt code lặp.
- [x] Đảo ưu tiên `veto_tier_str` (hết kẹt `TIER 1.5`, thêm `TIER 2 (ARBITER CONFLICT DEADLOCK)`).
- [x] Vá panic `highs()[i]/lows()[i]`, chia 0 `price <= 0`, `ts <= 0`, `clv.clamp(-1.0, 1.0)`, sửa nhãn TP & giữ TP khi SL clamped.

## Step 3: Nâng cấp `src/telemetry/defense_ledger.rs` (`T1 + D1+ + H1`)
- [x] Thêm `data_anomaly_bars`, `active_veto_bars`, `base_bar_secs` + `effective_bar_secs()`, `heartbeat_initialized`, `ev_hurdle_vetos`, `conflict_deadlock_vetos`; xóa `trend_pb_chop_zone_vetos` & `sl_clamped_to_playbook_cap`.
- [x] Sửa máy trạng thái `on_gatekeeper_tick` (không nuốt alert chuyển bão `FlashCrashFreeze`, `active_veto_bars.max(...)`, fallback `duration_mins/hrs`).
- [x] Sửa `check_hourly_heartbeat` (dùng `heartbeat_initialized`, `bars_per_hour`, `format_adaptive_price`, `format_eligible_scanners`).
- [x] Sửa `on_auction_decision` (đếm `conflict_deadlock_vetos` theo tick), `on_trend_pb_tick` (`T1`, `>=`), `on_sl_clamped(&mut self)`, và `format_summary_table` (bỏ `/60.0` và `"15% ROE"`).

## Step 4: Cập nhật `src/strategy.rs`
- [x] Gọi `ledger.set_base_bar_secs(self.sensors.base_bar_secs_or(tick))`, cập nhật `on_trend_pb_tick(...)` (bỏ `squeeze, 1.0`), và `on_sl_clamped()`.

## Step 5: Tests & Verification
- [x] Cập nhật `test_tier2_trend_pb_counters` & `test_tier3_sniper_veto_and_clamping_counters` + thêm 2 unit test 4C-3 mới trong `defense_ledger.rs`.
- [x] Bổ sung assertion sub-cent `0.00001000` / `0.00000980` trong `tests/risk/test_position_sizing.rs`.
- [x] Chạy `cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1` (`209 passed; 0 failed; 0 warnings`).
- [x] Chạy kiểm tra chéo `cargo check --manifest-path trading_bot/bot_engine/Cargo.toml --tests --jobs 1` (`exit 0; 0 warnings`).
- [x] Chạy `/helios-post-check` (PASS 5/5 chốt chặn), viết Walkthrough và bàn giao lệnh `git commit`.

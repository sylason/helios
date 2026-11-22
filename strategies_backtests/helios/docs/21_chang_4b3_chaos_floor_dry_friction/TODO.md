# TODO & TEST CHECKLIST — TIỂU CHẶNG 4B-3 (`Chaos` + `Floor` + DRY `effective_friction`)

## Step 0: Tài liệu
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md` trong `docs/21_chang_4b3_chaos_floor_dry_friction/`.

## Step 1: Cấu hình DNA (`config/arbiter.rs`)
- [x] Mở rộng `chaos_veto_threshold` (`0.40..0.95, step 0.05, default 0.65`).
- [x] Thay `min_natr_threshold` bằng `min_natr_friction_mult` (`1.00..10.00, step 0.25, default 2.25`, không alias vào `%` cũ), giữ nguyên `DNA_WIDTH == 69`.

## Step 2: Gatekeeper & Risk Sync
- [x] `src/gatekeeper/chaos.rs`: tách `sanitize_chaos_enter`, triển khai Cách 4B (đếm bậc MTF `MAX_TRANSITIONS = 16`, trần `4096`, khóa `t_exit >= 0.01`, chặn `val < 0.0`).
- [x] `src/gatekeeper/floor.rs`: tự phòng vệ `NaN/<0 -> DataAnomaly`, cập nhật comment `2.2` và công thức M2+.
- [x] `src/gatekeeper/mod.rs`: tính sàn kinh tế M2+ (`fee_floor_pct * friction_mult`), đồng bộ `min_alpha_pct`, dùng `sanitize_chaos_enter`, chặn `current_chaos < 0.0 -> DataAnomaly`.
- [x] `src/risk/trailing.rs`: đồng bộ dùng `gatekeeper::chaos::sanitize_chaos_enter`.

## Step 3: Gom DRY `effective_friction`
- [x] `src/scanners/absorption.rs` & `src/scanners/range_osc.rs`: thay tính tay bằng `RiskManager::effective_friction`.

## Step 4: Unit/Integration Tests & Verification
- [x] `tests/gatekeeper/test_chaos_hysteresis.rs`: cập nhật 3 test dùng trường cũ + thêm 4 hàm test mới phủ toàn bộ edge cases 4B-3.
- [x] `tests/arbiter/test_auction.rs`: cập nhật 2 dòng dùng `min_natr_friction_mult = 2.0`.
- [x] `tests/integration/test_strategy_lifecycle.rs`: xác minh `DNA_WIDTH == 69`, cấm tên gen cũ `min_natr_threshold`, kiểm tra biên/step `chaos_veto_threshold` và `min_natr_friction_mult`.
- [x] Chạy `cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1` (`201 passed; 0 failed; 0 warnings`).
- [x] Chạy kiểm tra chéo `cargo check --manifest-path trading_bot/bot_engine/Cargo.toml --tests --jobs 1` (`exit 0`, 0 warnings).
- [x] Chạy `/helios-post-check`, viết Walkthrough và bàn giao lệnh `git commit`.

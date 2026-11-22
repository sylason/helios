# TODO & TEST CHECKLIST — TIỂU CHẶNG 4B-2 (`FlashCrashBreaker` — CÁCH 4C++)

## Step 0: Tài liệu
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md` trong `docs/20_chang_4b2_flash_crash_breaker/`.

## Step 1: Cấu hình DNA `FlashCrashBreakerConfig`
- [x] `src/config/gatekeeper.rs`: rút 4 gen về 2 gen trực giao `shock_atr_threshold (2.50..10.00, step 0.25, default 4.0, alias = "vacuum_atr_threshold")` và `freeze_bars (2..40, step 2, default 20)` (`DNA_WIDTH`: `71 -> 69`).

## Step 2: Cảm biến `base_bar_secs` `O(1)`
- [x] `src/sensors/indicators.rs`: thêm `infer_base_bar_secs`, trường `base_bar_secs: f64`, và `base_bar_secs_or`.
- [x] `src/sensors/mod.rs`: tính `s.base_bar_secs` 1 lần duy nhất trong `SensorManager::init_sensors`.

## Step 3: Nâng cấp `gatekeeper/shock.rs` & `gatekeeper/mod.rs`
- [x] `src/gatekeeper/shock.rs`: triển khai Cách 4C++ (`TR_1 / atr[j-1]`, `TR_2 / (sqrt(2) * atr[j-2])`, chốt biên `j > start_shock_idx || j == i`, `to_seconds()`, bỏ `1e-9`, sanitize config).
- [x] `src/gatekeeper/mod.rs`: thêm guard `high[i]/low[i]` -> `DataAnomaly`, đảo `2.1 ShockFreeze` chạy trước `2.2 EconomicFloor`, sửa `is_hysteresis_active: false` cho Shock.

## Step 4: Unit/Integration Tests & Verification
- [x] `tests/gatekeeper/test_flash_crash_filter.rs`: cập nhật test cũ + thêm 5 hàm test phủ toàn bộ edge cases mới (chống tự đầu độc `ATR`, cú sập 2 nến + biên cửa sổ, Gap + token `$1e-6`, dữ liệu `5m` + timestamp nhiễu/cuối tuần, ưu tiên Shock trước Flatline + OHLC bẩn + sanitize config + JSON cũ).
- [x] `tests/integration/test_strategy_lifecycle.rs` & `tests/integration/test_live_protection_guards.rs`: cập nhật `DNA_WIDTH == 69`, xác minh 2 gen mới, cấm 3 tên gen cũ, và sửa mock phi vật lý `span_1m = 20.0 > atr_5m = 10.0`.
- [x] Chạy `cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1` (`197 passed; 0 failed; 0 warnings`).
- [x] Chạy kiểm tra chéo `cargo check --manifest-path trading_bot/bot_engine/Cargo.toml --tests --jobs 1` (`exit 0`, 0 warnings).
- [x] Chạy `/helios-post-check`, viết Walkthrough và bàn giao lệnh `git commit`.

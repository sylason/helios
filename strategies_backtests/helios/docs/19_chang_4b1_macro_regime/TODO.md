# TODO & TEST CHECKLIST — TIỂU CHẶNG 4B-1 (`MacroRegime` — CÁCH 4B+)

## Step 0: Tài liệu
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md` trong `docs/19_chang_4b1_macro_regime/`.

## Step 1: Cấu hình DNA `MacroRegimeConfig`
- [x] `src/config/gatekeeper.rs`: gắn `DnaMappableMacro` + 2 gen `min_trending_er (0.15..0.65, step 0.05)` và `min_trending_adx (15.0..45.0, step 2.5)`.
- [x] `src/config/mod.rs`: đổi `#[dna(skip)]` sang `#[dna(nest)]` trên `HeliosConfigV3::macro_regime`.

## Step 2: Nâng cấp `classify_macro_regime`
- [x] `src/gatekeeper/regime.rs`: tính `trend_power = adx.max(impulse_power)` đọc từ `matrix.directional_force` / `sensors.pdi & mdi`, chặn `None / !is_finite() / < 0.0 -> DataAnomaly`, sanitize config `NaN`/ngoài biên, cập nhật doc-comment.

## Step 3: Unit/Integration Tests & Verification
- [x] `tests/gatekeeper/test_chaos_hysteresis.rs`: giữ toàn bộ test Chặng 1 + thêm 3 hàm test (5 kịch bản mới: Autopsy ETH `-6%/1h`, V-shape giữ RangeBound, Pullback giữ Trending, `None/<0/NaN/pdi-mdi` lệch -> `DataAnomaly`, sanitize config `NaN`).
- [x] `tests/integration/test_strategy_lifecycle.rs`: cập nhật `DNA_WIDTH == 71` và xác minh dải + chia hết step cho `macro_regime.min_trending_er` & `macro_regime.min_trending_adx`.
- [x] Chạy `cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1` (`192 passed; 0 failed; 0 warnings`).
- [x] Chạy kiểm tra chéo `cargo check --manifest-path trading_bot/bot_engine/Cargo.toml --tests --jobs 1` pass 100%, 0 warnings.
- [x] Chạy `/helios-post-check`, viết Walkthrough và bàn giao lệnh `git commit`.

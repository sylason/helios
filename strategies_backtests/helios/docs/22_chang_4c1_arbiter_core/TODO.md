# TODO & TEST CHECKLIST — TIỂU CHẶNG 4C-1 (`Arbiter Core` & Dọn `ArbiterConfig`)

## Step 0: Tài liệu
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md` trong `docs/22_chang_4c1_arbiter_core/`.

## Step 1: Dọn `config/arbiter.rs` (`DNA_WIDTH: 69 -> 68`)
- [x] Xóa 8 trường chết/trùng lặp (`min_confidence_threshold`, `max_chaos_penalty`, `min_multiplier_veto`, `scanner_weight`, 4 trường `min_confidence_*` cũ), giữ đúng 5 trường sống trực giao.

## Step 2: Nâng cấp `src/arbiter/*`
- [x] `src/arbiter/ev_hurdle.rs`: bỏ `<= 1e-9` -> `<= 0.0`, sanitize `min_ev_hurdle_ratio`, check `expected_move_pct.is_finite()`.
- [x] `src/arbiter/confidence.rs`: đổi `.is_nan()` -> `!is_finite()` chặn `+Inf -> 1.0`.
- [x] `src/arbiter/auction.rs`: nhận `impl IntoIterator`, bỏ qua proposal `NaN/Inf/<=0`, sanitize `conflict_margin`, tie-breaker tất định theo `scanner_id.as_str()`.
- [x] `src/arbiter/mod.rs`: thêm `process_tick_with_ledger(..., record_ledger)` dùng `SmallVec` (0-malloc GA), khóa `confidence > 0.0`, dùng `gate_eval.current_chaos` DRY.

## Step 3: Unit/Integration Tests & Verification
- [x] `tests/arbiter/test_auction.rs`: xóa 6 dòng `min_confidence_threshold` thừa + thêm test `test_arbiter_4c1_fast_path_parity_and_low_confidence_guard`.
- [x] `tests/arbiter/test_ev_hurdle.rs`: xóa 2 dòng `min_confidence_threshold` thừa + thêm test `test_ev_hurdle_4c1_sub_cent_token_and_non_finite_ratio_sanitize`.
- [x] `tests/arbiter/test_conflict_resolution.rs`: thêm test `test_conflict_4c1_inf_confidence_nan_proposal_margin_sanitize_and_exact_tie_commutativity`.
- [x] `tests/integration/test_strategy_lifecycle.rs`: cập nhật `DNA_WIDTH == 68`, cấm `min_confidence_threshold` và kiểm tra JSON cũ 8 trường legacy deserialize sạch.
- [x] Chạy `cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1` (pass 100%, 0 warnings — 204/204 passed).
- [x] Chạy kiểm tra chéo `cargo check --manifest-path trading_bot/bot_engine/Cargo.toml --tests --jobs 1` (exit 0, 0 warnings).
- [x] Chạy `/helios-post-check` (PASS 5/5 chốt chặn), viết Walkthrough và bàn giao lệnh `git commit`.

# TODO & TEST CHECKLIST — TIỂU CHẶNG 4C-2 (`Strategy Lifecycle` & Zero-Alloc GA Wiring)

## Step 0: Tài liệu
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md` trong `docs/23_chang_4c2_strategy_lifecycle/`.

## Step 1: Single Source of Truth Ngưỡng `TrendPB` (`6A DRY`)
- [x] `src/config/tactical.rs`: thêm `effective_min_directional_force()` & `effective_max_boundary_z()` (kèm fallback `NaN/Inf`) trên `TacticalPullbackParams`.
- [x] `src/scanners/trend_pb.rs`: gọi lại 2 phương thức DRY từ `pb_cfg`.

## Step 2: Nâng cấp `src/strategy.rs` (Phương án B++)
- [x] Nối `process_tick_with_ledger(..., record_ledger)` kích hoạt 0-malloc GA fast path.
- [x] Chặn DNA chứa `NaN/±Inf` trong `update_from_dna` (giữ hợp đồng `M1`).
- [x] Reset `last_decision_telemetry` đầu `next()` + thêm `Self::append_telemetry` chống mất tin cùng nến & chống memory leak.
- [x] Gộp `Self::is_actionable_veto` (`C2`, duyệt 1 lượt `.find()`) xóa nhánh chết `L208`, cắt spam `RegimeIneligible`, vá trộn đơn vị `ms`/`bar_idx` & âm `i64 -> usize` ở Suppression.
- [x] Giới hạn `on_trend_pb_tick` chỉ chạy khi `gate_eval.passed && MarketRegime::Trending && is_finite()` dùng ngưỡng DRY từ `pb_cfg`.
- [x] Bổ sung `warn!` + dòng cảnh báo `quant_telemetry` khi `prepare_entry_order` trả `None`.
- [x] Làm idempotent `set_telemetry_enabled` (`get_or_insert_with` khi bật, dọn sạch khi tắt).

## Step 3: Integration Tests & Verification
- [x] `tests/integration/test_live_protection_guards.rs`: thêm `test_strategy_4c2_veto_no_regime_spam_allows_conflict_and_preserves_gate_shift`.
- [x] `tests/integration/test_live_protection_guards.rs`: thêm `test_strategy_4c2_trend_pb_ledger_scoped_to_trending_and_dry_clamping`.
- [x] `tests/integration/test_live_protection_guards.rs`: thêm `test_strategy_4c2_dna_nan_guard_idempotent_telemetry_and_risk_drop_notice`.
- [x] Chạy `cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1` (`207 passed; 0 failed; 0 warnings`).
- [x] Chạy kiểm tra chéo `cargo check --manifest-path trading_bot/bot_engine/Cargo.toml --tests --jobs 1` (`exit 0; 0 warnings`).
- [x] Chạy `/helios-post-check` (PASS 5/5 chốt chặn), viết Walkthrough và bàn giao lệnh `git commit`.

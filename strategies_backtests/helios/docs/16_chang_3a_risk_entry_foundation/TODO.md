# ✅ Checklist Chặng 3A: Nền Móng Vào Lệnh Risk V4 (Cụm 1 + Cụm 2)

## 1. Tài liệu & Cấu hình
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md`
- [x] Cập nhật `RiskBaseParams` (non-DNA, `risk_per_trade_pct`, `max_margin_pct`, spread/exchange limits, xóa 3 trường chết) & gỡ `min_initial_sl_pct` khỏi DNA trong `src/config/risk.rs`
- [x] Gỡ `max_initial_sl_pct` khỏi cả 6 Tactical structs trong `src/config/tactical.rs` (`DNA_WIDTH: 97 -> 91`)

## 2. Lõi Risk Entry Foundation (`src/risk/`)
- [x] Dọn `GLOBAL_HARD_MAX_ROE` & `StructuralRiskVeto` trong `src/risk/types.rs`, bổ sung `EntryPlan`
- [x] Nâng cấp `src/risk/liquidation.rs` (`effective_friction`, `min_sl_dist_pct`, `resolve_effective_mmr` hỗ trợ `1x..2000x`, `calculate_safe_sl_distance`, `validate_structural_sl`)
- [x] Nâng cấp `src/risk/clamp.rs` (bỏ `0.0015`, trả `Option<f64>`, `.get(i)` an toàn)
- [x] Nâng cấp `src/risk/sizing.rs` (`$Risk Parity` sau ma sát, cho phép `min_order_usd >= 0.0`, khóa `<= 0.99`, xóa `calculate_size`)
- [x] Tạo `src/risk/entry.rs` (`prepare_entry_order`) & cập nhật facade `src/risk/mod.rs`
- [x] Cầu nối tạm 6 dòng ở `src/risk/trailing.rs` giữ nguyên test Chặng 3B chưa sửa

## 3. Đồng bộ Callers & Telemetry
- [x] Cập nhật 5 Scanners thay `0.0015` bằng `RiskManager::min_sl_dist_pct(&config.risk_management.risk_base)`
- [x] Cập nhật `src/arbiter/ev_hurdle.rs` & `src/arbiter/mod.rs` (gỡ nhánh chết `StructuralRiskVeto`)
- [x] Rút gọn `src/strategy.rs` gọi `RiskManager::prepare_entry_order`
- [x] Sửa lỗi `notional_usd` & `1e-5` trong `src/telemetry/cards.rs` và `on_auction_decision` trong `src/telemetry/defense_ledger.rs`
- [x] Đồng bộ 2 examples trong `trading_bot/bot_engine/examples/` (`live_demo_runner.rs`, `walk_forward_smart_seed.rs`)

## 4. Kiểm thử & Xác minh
- [x] Cập nhật test trong `src/config/mod.rs` (JSON backward compatibility & `risk_per_trade_pct`)
- [x] Cập nhật `tests/integration/test_strategy_lifecycle.rs` (`DNA_WIDTH == 91`, xác nhận gỡ 6 gen)
- [x] Cập nhật `tests/arbiter/test_auction.rs` & mở rộng `tests/risk/test_position_sizing.rs` (Spot `1x`, Crypto `20x/100x`, Forex `500x/2000x`, Token `$0.000010`, `prepare_entry_order`, `cards.rs`)
- [x] Chạy `cargo test --lib --tests --jobs 1` trên `helios` -> **217/217 passed, 0 failed, 0 warnings**
- [x] Chạy `cargo check --examples --jobs 1` trên `helios` -> **exit 0**
- [x] Chạy `cargo check --lib --tests --examples --jobs 1` trên `bot_engine` -> **exit 0** (lib + tests 0 warnings)

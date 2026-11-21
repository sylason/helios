# Checklist Triển Khai — Chặng 3C (`initial_sl_price` + Cooldown B1)

## Tài liệu
- [x] Tạo [TECHNICAL_SPEC.md](file:///e:/Projects/Automations/trading_backtest/trading_bot/docs/engine/chang_3c_risk_v4_sync/TECHNICAL_SPEC.md)
- [x] Tạo `TODO.md`

## Phần A — `strategies_backtests/helios`
- [x] `src/config/risk.rs`: Đổi mặc định `enable_re_entry_cooldown` (`true -> false`), xóa trường chết `hard_loss_roe_threshold` (`DNA_WIDTH` giữ nguyên `74`).
- [x] Chạy `cargo test` trên `helios` xác nhận 100% pass, 0 warnings.

## Phần B — `trading_bot/bot_engine`
- [x] `src/controller/asset_actor.rs`:
  - [x] Thêm `pub initial_sl_price: Option<f64>` vào `LivePositionState`.
  - [x] Tạo helper thuần túy `compute_price_return` thay cho `.max(1e-5)`.
  - [x] Tạo `EngineCooldownGuard::is_true_break_even` bất biến theo đòn bẩy dựa trên `roundtrip_friction`.
  - [x] Cập nhật 4 unit test structs + thêm unit tests mới (`compute_price_return`, `is_true_break_even`, default B1 `false`).
- [x] `src/execution/paper_engine.rs`: Gán `initial_sl_price` từ `self.paper_trader.initial_sl_price` (chỉ gán khi tạo mới / chưa có, không ghi đè khi dời TSL) + thêm unit test.
- [x] `src/execution/order_executor.rs`: Thêm `extract_tp_price(action: &Action) -> Option<f64>` + unit test.
- [x] `src/execution/live_engine.rs`:
  - [x] Thêm `pending_initial_tp: Option<f64>`, backfill `initial_sl_price` bất biến, sửa `.max(1e-5)` trong `try_assemble_closed_trade`.
  - [x] Bảo toàn `initial_sl_price` và `current_tp_price` khi nhận `UpdateTradeSlTp`.
  - [x] Reset `pending_*` khi lệnh bị `REJECTED`/`EXPIRED`/`CANCELED` trong lúc flat.
  - [x] Thêm unit tests: bất biến `initial_sl_price` sau TSL update, giữ `current_tp_price`, tính `%` chuẩn trên token `$0.000001`.
- [x] `src/optimizer/helios_bridge.rs`: Bơm `trade.policy = Some(RiskPolicy::FixedPrice { sl_price: pos.initial_sl_price, tp_price: pos.current_tp_price })`.
- [x] `tests/trailing_sl_test.rs`: Đồng bộ 6 test cũ + thêm integration test `test_immutable_initial_sl_preserves_one_r_after_be_move`.

## Xác minh tổng thể
- [x] `cargo test --manifest-path ...\helios\Cargo.toml --lib --tests --jobs 1` (`193 passed; 0 failed; 0 warnings`)
- [x] `cargo test --manifest-path ...\bot_engine\Cargo.toml --lib --tests --jobs 1` (`81 + 80 + 7 passed; 0 failed; 0 warnings; 1 testnet ignored`)
- [x] `cargo check --manifest-path ...\bot_engine\Cargo.toml --examples --jobs 1` (`exit 0`)

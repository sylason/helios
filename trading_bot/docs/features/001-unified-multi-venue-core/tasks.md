# Kế Hoạch Thực Thi 4 Chặng Sạch (0% Chắp Vá — Không Đồ Tạm)

> **Nguyên tắc kỷ luật:** Mỗi Chặng xóa dứt điểm đồ cũ của mảng đó trên toàn `src/` và `examples/`, biên dịch xanh + `cargo test` PASS 100% rồi mới `git commit` và bước sang Chặng kế tiếp. Tuyệt đối không tạo cầu nối tạm giữa cũ và mới.  
> **Hồ sơ kiến trúc nguồn:** [`spec.md`](./spec.md) | [`design.md`](./design.md) | [`topics/`](./topics/)

---

## ✅ CHẶNG 1: Hợp Nhất Luật Sàn (`AssetSpec`), Đòn Bẩy (`trading_leverage: f64`) & Lõi Sizing/Veto

**Mục tiêu Chặng 1:** Xóa sổ 100% `MarketFilter` (`models/market_info.rs`) và `margin_rate` khỏi `bot_engine`; thay bằng 1 nguồn sự thật duy nhất `AssetSpec` + `trading_leverage: f64` (`margin_rate()` / `binance_leverage_int()`) + 1 hàm Sizing thuần `prepare_entry_order` + `OrderExecutionOutcome` + luật đóng về Flat chờ nến sau.

- [x] **C1-T01: Nâng cấp `AssetSpec` & `EngineConfig.trading_leverage: f64`**
  - **File sở hữu:** `models/asset_spec.rs`, `models/config.rs`, `models/mod.rs`, `models/market_info.rs` `[DELETED]`, `error/mod.rs`, `execution/error.rs`, `helios_optimizer_config.json`
  - **Nội dung đã hoàn tất:**
    - `AssetSpec`: giữ `step_size` (`LOT_SIZE.stepSize`), bổ sung `market_lot_step_size: Option<f64>` (`MARKET_LOT_SIZE.stepSize`), `is_exchange_synced: bool` (`Default = false`, `#[cfg(test)] AssetSpec::for_unit_test`), `base_interval_ms: i64`, `MarketSpecExt::CryptoPerp(CryptoPerpSpec)`, `count_decimals`, `resolve_mmr_for_notional`, `floor_qty_for_order` & `floor_qty_unbounded`.
    - Thêm `PreparedEntryOrder`, `PreparedEntryResult` & hàm sizing thuần `prepare_entry_order(...)` (kiểm tra `is_exchange_synced`, chừa 1x phí mở lệnh trước `floor`, ưu tiên `market_lot_step_size` khi Market, Veto nếu `sl_price` sau làm tròn trùng `exec_price`).
    - `EngineConfig` & `AccountOptimizerConfig`: bỏ `margin_rate: f64`, dùng `trading_leverage: f64` + helper `margin_rate()` & `binance_leverage_int()`. Xóa `market_info.rs`.

- [x] **C1-T02: Cập nhật `binance_rest.rs` & `account_manager.rs` sang `AssetSpec`**
  - **File sở hữu:** `data_engine/binance_rest.rs`, `execution/account_manager.rs`, `data_engine/sqlite_impl.rs`
  - **Nội dung đã hoàn tất:** Parse `exchangeInfo` trả `AssetSpec` (`is_exchange_synced = true`, `LOT_SIZE`, `MARKET_LOT_SIZE`, `CryptoPerpSpec`); `AccountManager::fetch_leverage_brackets` trả `Vec<MmrBracket>`.

- [x] **C1-T03: Thống nhất Sizing, `OrderExecutionOutcome` & Luật "Đóng về Flat chờ nến sau" across Execution, Actor, Bridge & Prospector**
  - **File sở hữu:** `execution/engine.rs`, `execution/paper_engine.rs`, `execution/paper_trader.rs`, `execution/live_engine.rs`, `execution/order_executor.rs`, `controller/asset_actor.rs`, `optimizer/helios_bridge.rs`, `optimizer/prospector_runner.rs`
  - **Nội dung đã hoàn tất:**
    - `ExecutionCore` & Live/Paper dùng `AssetSpec`; `execute_action_ctx` trả `Result<OrderExecutionOutcome, BotError>` (`Executed` | `Vetoed { reason }`).
    - `PaperTrader`: dùng `prepare_entry_order` + `self.equity`.
    - `OrderExecutor` & `LiveEngine`: xóa `calculate_order_size` trùng lặp & **xóa nhánh cộng gộp đảo chiều `target_qty + position_amt.abs()`**; cả Paper lẫn Live khi gặp tín hiệu ngược chiều chỉ đóng về Flat + chờ nến sau.
    - `AssetActor`: xả telemetry sạch không in `ORDER APPROVED` giả khi `Vetoed`; `evaluate_oos_chunk` đi tiếp nến sau khi gặp `Vetoed`.

- [x] **C1-T04: Đồng bộ `main.rs` & 6 `examples/*.rs` + Verification Gate**
  - **File sở hữu:** `src/main.rs`, `examples/binance_execution_test.rs`, `examples/live_demo_runner.rs`, `examples/paper_forward_test.rs`, `examples/resilience_recovery_test.rs`, `examples/walk_forward_evaluator.rs`, `examples/walk_forward_smart_seed.rs`
  - **Nội dung đã hoàn tất:** Fail-Closed `fetch_asset_spec(...).await?` trên `main.rs` & 5 examples nối Binance (mock tường minh ở `resilience_recovery_test.rs`); xanh 156/156 unit tests (`--lib`, 1 ignored sẵn), 7/7 `trailing_sl_test`, và `cargo check` sạch trên `--bin bot_engine`, 6 examples & `bot_desktop_client`.

---

## 🗄️ CHẶNG 2: Chuẩn Hóa Database 5 Nhóm Bảng (`UPSERT` + `RESTRICT`) & Mở Khóa `OPT:Optimizer` Phase 3

- Xóa bảng cũ `candles_1m`, `optimized_params`, `active_algo_orders`; dựng trọn 5 nhóm bảng dùng `id` PK + `INDEX` tên (`broker_accounts` ➔ `managed_assets`, `asset_specs` ➔ `asset_spec_crypto_perp`, `active_positions` ➔ `active_protection_orders`, `trade_history`, `strategy_dnas`, `base_candles`).
- Cấm `INSERT OR REPLACE` (chỉ dùng `ON CONFLICT DO UPDATE`); gắn `ON DELETE RESTRICT` cho `base_candles` & `trade_history`.
- Chuyển đồng bộ `InitialSync`, `OrderExecutor`, `AssetActor`, `ProspectorRunner` qua `DbWorkerHandle` + `CandleRepository` + `StrategyRepository` mới; trả `OptCycleOutcome` nối `PriorityOptQueue` (Cold Start rớt WFE giữ `FlatDefense` + hẹn `UrgentColdStart` sau 1–2h) ➔ **Mở khóa sạch `OPT:Optimizer` Phase 3**.

---

## 💼 CHẶNG 3: Ví Realtime (`WalletTreasury`), `Serial Entry Queue` & Hoàn Thiện `PaperTrader` (`PLAN 01` Cụm 2–4 + `PLAN 06/07`)

- Sửa bug `b.cw` ở `ws_manager.rs:556` (tách `User Stream` khỏi `available_balance`); dựng **4 Hexagonal Ports** (`MarketDataPort`, `ExecutionPort`, `AccountPort`, `RateLimitPort`).
- Nối `WalletTreasury` vào `AccountPort` (Binance Adapter dùng WS API `v2/account.balance` & `v2/account.status`), `Serial Entry Queue` (timeout `2–3s`, Fast-Lane đóng/SL), tự dừng bot `InsufficientCapitalStopped`.
- Hoàn thiện `PaperTrader` Cụm 2–4 (`UpdateTradeSlTp` giữ TP khi `None`, `portion`/`limit`/`stop`, `Liquidation` Isolated dùng `CryptoPerpSpec.mmr_brackets`, Slippage/Funding 8h) + `Adopt & Protect` + Live `1s`.

---

## 🔌 CHẶNG 4: Tách Sạch Chiến Lược & Phục Hồi (`PLAN 04, 05, 08, 09`)

- Hợp nhất 5 Cổng Risk `1s` (`evaluate_position_risk`) trong `ferro_trade` + `helios` (`PLAN 04`).
- Dựng `StrategyBridge`, cắt đứt 100% `HeliosConfigV3` & `EngineCooldownGuard` khỏi `AssetActor` (`PLAN 09`).
- Hoàn thiện `WsManager` Heartbeat/GapFiller (`PLAN 08`) & `1s` OOS cache (`PLAN 05`).

# Kế Hoạch Thực Thi 4 Chặng Sạch (0% Chắp Vá — Không Đồ Tạm)

> **Nguyên tắc kỷ luật:** Mỗi Chặng xóa dứt điểm đồ cũ của mảng đó trên toàn `src/` và `examples/`, biên dịch xanh + `cargo test` PASS 100% rồi mới `git commit` và bước sang Chặng kế tiếp. Tuyệt đối không tạo cầu nối tạm giữa cũ và mới.  
> **Hồ sơ kiến trúc nguồn:** [`spec.md`](./spec.md) | [`design.md`](./design.md) | [`topics/`](./topics/)

---

## 🎯 CHẶNG 1: Hợp Nhất Luật Sàn (`AssetSpec`), Đòn Bẩy (`trading_leverage: u32`) & Lõi Sizing/Veto

**Mục tiêu Chặng 1:** Xóa sổ 100% `MarketFilter` ([`market_info.rs`](../../../bot_engine/src/models/market_info.rs)) và `margin_rate` khỏi `bot_engine`; thay bằng 1 nguồn sự thật duy nhất `AssetSpec` + `trading_leverage: u32` + 1 hàm Sizing thuần + `OrderExecutionOutcome` + luật đóng về Flat chờ nến sau.

- [ ] **C1-T01: Nâng cấp `AssetSpec` cha-con & `EngineConfig.trading_leverage: u32`**
  - **File sở hữu:** `models/asset_key.rs`, `models/asset_spec.rs`, `models/config.rs`, `models/models.rs`, `models/mod.rs`, `models/market_info.rs` `[DELETE]`, `error/mod.rs`, `execution/error.rs`
  - **Nội dung:**
    - `AssetSpec`: đổi `step_size` ➔ `lot_step_size` (`LOT_SIZE.stepSize`), thêm `market_lot_step_size: Option<f64>` (`MARKET_LOT_SIZE.stepSize`), `is_exchange_synced: bool`, `base_interval_ms: i64`, tách `MarketSpecExt::CryptoPerp(CryptoPerpSpec)` (`mmr_brackets`, `max_num_algo_orders`, `funding_interval_hours`).
    - Thêm `OrderExecutionOutcome` (`Executed` / `Vetoed { reason }`) và hàm sizing thuần `prepare_entry_order(...)` (kiểm tra `is_exchange_synced`, chừa phí trước `floor`, ưu tiên `market_lot_step_size` khi Market, Veto nếu `sl_price == exec_price` sau làm tròn `tick_size`).
    - `EngineConfig`: bỏ `margin_rate: f64`, dùng **`trading_leverage: u32`** + helper `effective_margin_rate(&self) -> f64` chỉ gọi ở cửa vào `ferro_trade`. Xóa `market_info.rs` (`MarketFilter`).

- [ ] **C1-T02: Cập nhật `binance_rest.rs` & `account_manager.rs` sang `AssetSpec` & `trading_leverage: u32`**
  - **File sở hữu:** `data_engine/binance_rest.rs`, `execution/account_manager.rs`
  - **Nội dung:** Parse `exchangeInfo` trả thẳng `AssetSpec` thật (`is_exchange_synced = true`, `LOT_SIZE` / `MARKET_LOT_SIZE`, `CryptoPerpSpec`); bỏ fallback `Default::default()`; sửa `account_manager` dùng `AssetSpec` & `u32` leverage.

- [ ] **C1-T03: Thống nhất Sizing, `OrderExecutionOutcome` & Luật "Đóng về Flat chờ nến sau" across Execution, Actor, Bridge & Prospector**
  - **File sở hữu:** `execution/engine.rs`, `execution/paper_engine.rs`, `execution/paper_trader.rs`, `execution/live_engine.rs`, `execution/order_executor.rs`, `controller/asset_actor.rs`, `optimizer/helios_bridge.rs`, `optimizer/prospector_runner.rs`
  - **Nội dung:**
    - `ExecutionCore` & toàn bộ Live/Paper dùng `AssetSpec` + `trading_leverage: u32`; `execute_action_ctx` trả `Result<OrderExecutionOutcome, BotError>`.
    - `PaperTrader`: dùng `prepare_entry_order` + `self.equity` độc lập 1:1 `ferro_trade`.
    - `OrderExecutor` & `LiveEngine`: xóa hàm `calculate_order_size` copy riêng và **xóa nhánh cộng gộp đảo chiều `target_qty + position_amt.abs()`**; cả Paper lẫn Live khi gặp tín hiệu ngược chiều chỉ **đóng sạch về Flat + bật `closed_intra_candle` chờ nến sau**.
    - `AssetActor`: không in `ORDER APPROVED` khi nhận `Vetoed`; `evaluate_oos_chunk` đi tiếp nến sau khi gặp `Vetoed`.

- [ ] **C1-T04: Đồng bộ `main.rs` & toàn bộ `examples/*.rs` + Verification Gate**
  - **File sở hữu:** `src/main.rs`, `examples/binance_execution_test.rs`, `examples/live_demo_runner.rs`, `examples/paper_forward_test.rs`, `examples/resilience_recovery_test.rs`, `examples/walk_forward_evaluator.rs`, `examples/walk_forward_smart_seed.rs`
  - **Nội dung:** Bỏ toàn bộ `.unwrap_or_default()` khi tải Spec từ sàn; cập nhật hết sang `AssetSpec` & `trading_leverage: u32` & `OrderExecutionOutcome`.
  - **DoD Chặng 1:** `cargo test --manifest-path trading_bot/bot_engine/Cargo.toml --lib --jobs 1` và `cargo check --manifest-path trading_bot/bot_engine/Cargo.toml --examples --jobs 1` xanh 100% (`market_info.rs` đã xóa sạch).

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

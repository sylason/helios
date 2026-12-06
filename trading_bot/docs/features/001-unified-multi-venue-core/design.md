# Thiết Kế Kỹ Thuật (TDD / RFC): Nền Tảng Lõi Đa Sàn, Ví Realtime & Hợp Đồng Đồng Bộ (`001-unified-multi-venue-core`)

> **Tham chiếu Nghiệp vụ:** [`spec.md`](./spec.md)  
> **Trạng thái:** `Draft`  
> **Các chủ đề chi tiết đi kèm:**  
> - [`topics/01_database_schema_and_specs.md`](./topics/01_database_schema_and_specs.md)  
> - [`topics/02_realtime_wallet_treasury.md`](./topics/02_realtime_wallet_treasury.md)  
> - [`topics/03_execution_sizing_and_reversal.md`](./topics/03_execution_sizing_and_reversal.md)  
> - [`topics/04_optimizer_and_clean_contract.md`](./topics/04_optimizer_and_clean_contract.md)

---

## 1. Tổng Quan Kiến Trúc & Ranh Giới File (Architecture & File Ownership)

### Kiến Trúc 3 Tầng Thống Nhất

```text
[Tầng 1: Strategy & Math Core - ferro_trade + helios]
  • Hoàn toàn không biết DB, không biết tên sàn (Binance/Bybit/Exness)
  • Nhận RuntimeMarketContext + &[Candle] -> Trả Action { size_fraction in (0, 1], sl, tp }

[Tầng 2: Domain & SQLite Storage - bot_engine::models + data_engine]
  • 5 nhóm bảng: (broker_accounts -> managed_assets), (asset_specs -> asset_spec_crypto_perp),
                 (active_positions -> active_protection_orders, trade_history),
                 (strategy_dnas), (base_candles)
  • Giao tiếp 100% bất đồng bộ qua DbWorkerHandle + CandleRepository + StrategyRepository

[Tầng 3: Treasury, Sizing & Orchestration - execution + ports + controller + optimizer]
  • WalletTreasury (1/tài khoản sàn): nhận dữ liệu qua Port chuẩn đa sàn (AccountPort);
    các adapter cụ thể (như BinanceFuturesAdapter dùng User Stream + WS API v2/account.balance & status) nằm tách biệt phía ngoài
  • Sizing Core thuần duy nhất trên AssetSpec -> OrderExecutionOutcome (Executed / Vetoed)
  • PaperTrader dùng self.equity độc lập; Live dùng usable_budget từ WalletTreasury
  • ProspectorRunner <-> PriorityOptQueue qua OptCycleOutcome
```

### Danh Sách File Tác Động Trong Đợt 1
- `[MODIFY]` `trading_bot/bot_engine/src/models/asset_key.rs` — Bổ sung `MarketDataKey` gồm 4 trường `(broker_id, connector_type, market_type, symbol)` và kiểu `AssetId` / `SpecId` / `AccountId` rõ nghĩa.
- `[MODIFY]` `trading_bot/bot_engine/src/models/asset_spec.rs` — Chia lõi `AssetSpec` + `MarketSpecExt` (`CryptoPerpSpec`...); đổi tên `lot_step_size` (`LOT_SIZE.stepSize`) và `market_lot_step_size` (`MARKET_LOT_SIZE.stepSize`), thêm `is_exchange_synced: bool`, `base_interval_ms`, hàm `to_runtime_market_context()`, và hàm sizing thuần `prepare_entry_order(...)`.
- `[DELETE / DEPRECATE]` `trading_bot/bot_engine/src/models/market_info.rs` — Chuyển toàn bộ caller ở Execution sang `AssetSpec`, chỉ giữ hàm parse trung gian nếu cần rồi xóa bỏ hoàn toàn.
- `[NEW]` `trading_bot/bot_engine/src/models/treasury.rs` *(hoặc mở rộng `position_state.rs` & `account_state.rs`)* — Định nghĩa `BrokerAccount`, `ManagedAsset` (thay `AssetCapitalLedger`), `WalletTreasury` (tính `usable_budget`, luân chuyển vốn, kiểm tra tự dừng `InsufficientCapitalStopped`).
- `[MODIFY]` `trading_bot/bot_engine/src/models/models.rs` & `repository.rs` — Thêm `OrderExecutionOutcome`, `OptCycleOutcome`, `EliteDnaRecord`, mở rộng `CandleRepository` (theo `spec_id` / `MarketDataKey`) & `StrategyRepository` (theo `asset_id`).
- `[MODIFY]` `trading_bot/bot_engine/src/data_engine/sqlite_impl.rs` & `db_worker.rs` — Cài đặt 5 nhóm bảng mới + `DbCommand` mới (`BrokerAccount`, `ManagedAsset`, `AssetSpec` cha-con, `ActivePosition` + `ProtectionOrders`, `StrategyDna`, `BaseCandles`, luân chuyển vốn atomic).
- `[MODIFY]` `trading_bot/bot_engine/src/data_engine/binance_rest.rs` — Trả thẳng `AssetSpec` (`is_exchange_synced = true`, tách `LOT_SIZE` và `MARKET_LOT_SIZE`), bỏ fallback `Default::default()` khi tải spec sàn thật.
- `[MODIFY]` `trading_bot/bot_engine/src/execution/account_manager.rs` & `ws_manager.rs` — Kết nối WS API `v2/account.balance` / `v2/account.status` + User Data Stream vào `WalletTreasury`.
- `[MODIFY]` `trading_bot/bot_engine/src/execution/engine.rs`, `paper_engine.rs`, `paper_trader.rs`, `live_engine.rs`, `order_executor.rs` — `ExecutionCore` dùng `AssetSpec` + `asset_id`; thống nhất `OrderExecutionOutcome` + quy trình đảo chiều 2 bước + hàm `prepare_entry_order` duy nhất.
- `[MODIFY]` `trading_bot/bot_engine/src/controller/asset_actor.rs` — Xóa `HeliosConfigV3` & `EngineCooldownGuard`, nối `WalletTreasury` + tự dừng `InsufficientCapitalStopped`, xử lý sạch `OrderExecutionOutcome::Vetoed`.
- `[MODIFY]` `trading_bot/bot_engine/src/optimizer/prospector_runner.rs`, `opt_queue.rs`, `helios_bridge.rs` — Nối `StrategyRepository(&asset_id)`, trả `OptCycleOutcome`, giữ `FlatDefense` + `UrgentColdStart` retry khi Cold Start rớt WFE, xử lý `OrderExecutionOutcome::Vetoed` trong `evaluate_oos_chunk`.
- `[MODIFY]` `trading_bot/bot_engine/examples/*.rs` & `src/main.rs` — Bỏ `.unwrap_or_default()` ở `fetch_market_filter`, truyền `AssetKey` & `AssetSpec` chuẩn từ sàn.

---

## 2. Mô Hình Dữ Liệu & Hợp Đồng Giao Tiếp (Data Models & Contracts)

### 2.1. `AssetSpec` + `MarketSpecExt` (Cha - Con Tách Bạch Thị Trường)
- **`AssetSpec` (lõi chung, tương ứng bảng `asset_specs`):**
  - `id: String` (`spec_id`), `broker_id: String`, `connector_type: ConnectorType`, `market_type: MarketType`, `symbol: String`
  - `status: TradingStatus` (`Trading` | `Halted` | `Delisted`)
  - `base_interval_ms: i64` (mặc định `60_000`)
  - `tick_size: f64` *(Binance: `PRICE_FILTER.tickSize`)*
  - `lot_step_size: f64` *(Binance: `LOT_SIZE.stepSize` — dùng cho Limit)*
  - `market_lot_step_size: Option<f64>` *(Binance: `MARKET_LOT_SIZE.stepSize` — dùng cho Market)*
  - `min_qty: f64`, `max_qty: f64`, `min_notional: f64`, `max_leverage: f64`
  - `maker_fee: f64`, `taker_fee: f64`
  - `price_precision: u32`, `qty_precision: u32`
  - `is_exchange_synced: bool` *(`false` trong `Default`, bắt buộc `true` khi chạy thật/OOS sàn)*
  - `market_ext: MarketSpecExt`
- **`MarketSpecExt`:**
  - `CryptoPerp(CryptoPerpSpec { mmr_brackets: Vec<MmrBracket>, max_num_algo_orders: Option<u32>, funding_interval_hours: u32 })`
  - `CryptoSpot`
  - `ForexCfd(ForexCfdSpec { ... })` *(giữ chỗ định kiểu, tạo bảng DB khi làm adapter Forex)*
  - `Stock(StockSpec { ... })` *(giữ chỗ định kiểu, tạo bảng DB khi làm adapter Stock)*

### 2.2. `OrderExecutionOutcome` & `SizedEntryOrder` (Hợp Đồng Thực Thi)
- **`SizedEntryOrder` (đầu ra của hàm sizing thuần duy nhất):**
  - `exec_price: f64` (đã làm tròn `tick_size`)
  - `qty: f64` (đã `floor` theo `market_lot_step_size` hoặc `lot_step_size`, đã qua check `min_qty`/`max_qty`/`min_notional`)
  - `margin_required: f64`, `estimated_open_fee: f64`
  - `sl_price: Option<f64>`, `tp_price: Option<f64>` (đã làm tròn `tick_size`, bảo đảm `sl_price != exec_price`)
- **`OrderExecutionOutcome`:**
  - `Executed`
  - `Vetoed { reason: String }`

### 2.3. `OptCycleOutcome` (Hợp Đồng `ProspectorRunner` ➔ `PriorityOptQueue`)
- `ActiveDeployed { asset_id: String, fitness: f64 }`
- `WfeRejectedNeedsRetry { asset_id: String, is_cold_start: bool, retry_after_secs: u64 }`
- `InsufficientData { asset_id: String }`

---

## 3. Bảng Cây Quyết Định `If-Else` & Tình Huống Thực Tế

*(Trình bày hoàn toàn bằng tên biến và luồng hành vi thực tế)*

| Tình huống thực tế | Trạng thái & Đầu vào cụ thể | Nhánh `if-else` kích hoạt | Đầu ra & Hành vi hệ thống |
| :--- | :--- | :--- | :--- |
| **1. Tải luật sàn lúc khởi động** | `binance_rest` rớt mạng khi lấy `ExchangeInfo` | `if !asset_spec.is_exchange_synced` | Trả `Err(BotError)`, **dừng khởi chạy cặp đó**; tuyệt đối không lấy `Default` (`tick_size = 0.1`) |
| **2. Kiểm tra vốn trước khi vào lệnh (Live)** | `asset.current_allocated_capital = $60`, `account.available_balance = $50` (từ `AccountPort`), `max_capital_pct = 0.10`, `trading_leverage = 20` | `usable_budget = min($60, $50) = $50` ➔ dự kiến lệnh = `$50 * 0.10 * 20 = $100 >= min_effective_notional ($5)` | Cho phép đi tiếp vào hàm Sizing với `usable_budget = $50`, cọc `10%` của `$50` là `$5` |
| **3. Tự dừng bot do hết vốn (Live)** | Ví sàn tụt xuống `available_balance = $2.0`, bot vừa đóng lệnh xong về Flat, `min_notional = $5.0`, `max_capital_pct = 0.10`, `leverage = 20` | `planned_notional = $2.0 * 0.10 * 20 = $4.0 < $5.0` | Đang **Flat** ➔ chuyển `lifecycle_state = InsufficientCapitalStopped`, trả `Vetoed`, đẩy thông báo UI; không vào lệnh mới |
| **4. Đang giữ lệnh khi ví tổng tụt** | Bot đang giữ `active_position`, nhưng `available_balance` tụt mạnh | `if active_position.is_some()` | **Không đóng lệnh ngang**; tiếp tục kéo Trailing SL đến khi đóng bình thường rồi mới kiểm tra điều kiện dừng ở bước Flat |
| **5. Mở lệnh Market tại biên 100% vốn (`Paper` / `Live`)** | `usable_budget = $100`, `size_fraction = 1.0`, `leverage = 20`, `taker_fee = 0.0004` | Chừa trước phần phí mở lệnh từ `usable_budget` rồi mới tính `target_notional` và `floor` theo `market_lot_step_size` | Sau khi trừ `commission` mở lệnh và giữ `margin_required`, `equity` / `available_balance` **không bao giờ bị âm** |
| **6. Tín hiệu ngược chiều (`Long` ➔ nhận `Sell`)** | Đang giữ `Long`, nhận `Action::Sell` | Nhánh đóng lệnh + `closed_intra_candle = true` | **Chỉ đóng sạch `Long` về Flat**, cập nhật `self.equity` / ví mới và **chờ nến sau** mới xét mở `Short` (0% lệch Paper/Live) |
| **7. Tách `b.cw` (User Stream) vs `available_balance` (`AccountPort`)** | `ACCOUNT_UPDATE` báo `wb = 100, cw = 80`; `v2/account.balance` báo `availableBalance = 50` | Stream chỉ ghi `wallet_balance = 100`; `AccountPort` ghi `available_balance = 50` | **0% xung đột hay ghi đè nhầm `b.cw`** vào `available_balance` |
| **8. `Paper` vs `Live` đọc `OrderExecutionOutcome::Vetoed`** | `execute_action_ctx` trả `Ok(Vetoed { reason })` | Ở `AssetActor`: nhánh `Vetoed`; ở `evaluate_oos_chunk`: nhánh `Vetoed` | `AssetActor` bỏ qua thẻ `ORDER APPROVED` (không in thẻ giả); `evaluate_oos_chunk` không trả `Err`, tiếp tục chạy nến sau |
| **9. Cold Start rớt WFE 100%** | `strategy_dnas` chưa có `ActiveChampion`, mọi ứng viên rớt WFE | `if is_cold_start && !allow_cold_start_in_sample_fallback` | Gửi `DnaChannelState::FlatDefense`, trả `WfeRejectedNeedsRetry`, `PriorityOptQueue` hẹn `UrgentColdStart` sau `1–2h` |

---

## 4. Bán Kính Tác Động & Chiến Lược An Toàn (Blast Radius & Rollback)

- **Ảnh hưởng lên các Plan đã có:**
  - **`OPT:Optimizer` Phase 3 (`implementation_plan_phase3.md`):** Trở nên **gọn hơn hẳn** vì dùng thẳng `asset_id` (FK tới `managed_assets`), bảng `strategy_dnas` chung (`role = ActiveChampion / EliteArchive`) và cột `trading_leverage` bình thường thay vì khóa ghép 9 cột `leverage_x100`! *(Sau khi Đợt 1 xong, cần cập nhật nhẹ lại bản Plan Phase 3 bên `OPT:Optimizer` để khớp tên bảng `strategy_dnas` & `asset_id` mới trước khi bấm chạy).*
  - **`PLAN 01` (PaperEngine Hotfix):** Cụm 1 được giải quyết triệt để trên nền `AssetSpec` & `OrderExecutionOutcome` ngay trong Đợt 1; Đợt 2 chỉ cần làm nốt Cụm 2, 3, 4 của `PLAN 01`.
  - **`PLAN 06` (`ExchangeOrderQueue`):** Dùng trực tiếp hàm sizing thuần duy nhất trên `AssetSpec` và lấy `usable_budget` từ `WalletTreasury`, tránh viết trùng logic.
- **Chiến lược tương thích ngược khi test nhanh:**
  - Người dùng thường xóa/tạo mới DB test nhanh nên cấu trúc bảng SQLite mới áp dụng sạch qua `SCHEMA_VERSION` mới (tạo thẳng bộ 5 nhóm bảng sạch, có hàm chuyển đổi an toàn nếu gặp DB cũ đang có `candles_1m` / `optimized_params`).
  - Mọi `examples/` (`walk_forward_smart_seed`, `paper_forward_test`, `live_demo_runner`...) được cập nhật đồng bộ trong Wave cuối cùng của Đợt 1 để toàn workspace biên dịch 100% không lỗi, không warning.

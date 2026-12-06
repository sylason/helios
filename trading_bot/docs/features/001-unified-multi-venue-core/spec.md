# Đặc Tả Nghiệp Vụ (PRD): Nền Tảng Lõi Đa Sàn, Quản Lý Ví Realtime & Hợp Đồng Đồng Bộ (`001-unified-multi-venue-core`)

> **Trạng thái:** `Draft`  
> **Ngày tạo:** `2026-12-06`  
> **Tài liệu chuyên đề đính kèm:**  
> - [01_database_schema_and_specs.md](./topics/01_database_schema_and_specs.md) — Thiết kế 5 nhóm bảng SQLite (`id` + `INDEX`), `AssetSpec` cha-con, `base_candles`, JSON DNA  
> - [02_realtime_wallet_treasury.md](./topics/02_realtime_wallet_treasury.md) — Quản lý Ví Sàn Realtime (`WalletTreasury`), Binance WS API V2 & Bot Tự Dừng  
> - [03_execution_sizing_and_reversal.md](./topics/03_execution_sizing_and_reversal.md) — Sizing thống nhất (`lot_step_size` / `market_lot_step_size`), `OrderExecutionOutcome`, Đảo chiều 2 bước  
> - [04_optimizer_and_clean_contract.md](./topics/04_optimizer_and_clean_contract.md) — Cầu nối `OPT:Optimizer` Phase 3 (`PriorityOptQueue`, `OptCycleOutcome`, `StrategyRepository`)

---

## 1. Bối Cảnh & Mục Tiêu (Why & Measurable Goal)

### Nỗi Đau Hiện Tại
1. **Lệch pha hai thế hệ code trong `bot_engine`:** `AssetKey`, `AssetSpec`, `ActivePosition`, `AssetCapitalLedger`, `DbWorkerHandle` và `PriorityOptQueue` đã có ở tầng `models`/`data_engine`/`optimizer`, nhưng `ExecutionCore`, `PaperEngine`, `LiveEngine`, `OrderExecutor`, `AssetActor`, `ProspectorRunner` và `StrategyRepository` vẫn đang chạy trên `symbol: String`, `MarketFilter` cũ và khóa SQLite đơn lẻ theo `symbol`.
2. **Định danh & khóa DB chắp vá:** `candles_1m` và `active_algo_orders` dùng khóa `symbol` (trộn lẫn Live vs Testnet hoặc đa sàn); một số thiết kế nháp dùng khóa ghép 7–9 cột kèm số đòn bẩy (`leverage_x100`) gây cồng kềnh khi truy vấn và tách bảng con.
3. **Thiếu quản lý ví tổng realtime & tự dừng bot:** Chưa đồng bộ tập trung biến động ví sàn (nạp/rút ngoài, win/lose, luân chuyển `asset_budget` giữa các bot), nên `asset_budget` có thể lệch khỏi `available_balance` thật trên sàn.
4. **Hành vi Sizing, Veto và Đảo chiều không đồng nhất:** `PaperTrader` chưa áp `AssetSpec` (`LOT_SIZE` / `MARKET_LOT_SIZE`), `OrderExecutor` cộng gộp lệnh đảo chiều trước khi đóng lệnh cũ, còn khi bị Veto thì `AssetActor` có nguy cơ in nhầm thẻ `ORDER APPROVED` hoặc làm sập vòng lặp `evaluate_oos_chunk`.
5. **Chặn tiến độ `OPT:Optimizer` Phase 3:** Bên Optimizer phải tạm hoãn viết Phase 3 (`elite_dna_archive`, Cold Start `FlatDefense` + retry ngắn) vì giao diện `StrategyRepository` & `ProspectorRunner` vẫn dùng khóa cũ.

### Mục Tiêu Đo Lường Thành Công
- **0% trộn dữ liệu đa môi trường:** Nến, spec, vị thế, ví và DNA của `binance` (Live), `binance_testnet` (Testnet) và `paper_sim` (Walk-Forward) tách bạch 100%; paper và live cùng sàn đọc chung kho `base_candles` mà không tải trùng API.
- **0% chạy mù bằng thông số mặc định giả:** Live / Testnet / Walk-Forward sàn thật từ chối khởi chạy hoặc vào lệnh nếu `AssetSpec.is_exchange_synced == false`.
- **100% đồng nhất 1 nguồn Sizing & Veto:** Cả `Paper` và `Live` dùng chung một hàm chuẩn bị lệnh trên `AssetSpec`, trả về `OrderExecutionOutcome` tách rõ `Executed` vs `Vetoed`.
- **Mở khóa hoàn toàn `OPT:Optimizer` Phase 3:** Hoàn tất đầy đủ contract `StrategyRepository`, `DbWorkerHandle`, `OptCycleOutcome` trên `PriorityOptQueue`.

---

## 2. Ranh Giới Phạm Vi (Scope)

### In-Scope — Đợt 1A (Làm ngay để mở khóa `OPT:Optimizer` Phase 3 & Walk-Forward sạch, tránh Big-Bang vỡ build)
- Chuẩn hóa **5 nhóm bảng SQLite mới** (`broker_accounts`, `managed_assets`, `asset_specs` + `asset_spec_crypto_perp`, `active_positions` + `active_protection_orders` + `trade_history`, `strategy_dnas`, `base_candles`) dùng `id` (`PRIMARY KEY`) + `INDEX` tên; cập nhật bảng cha bằng `INSERT ... ON CONFLICT DO UPDATE`, gắn `ON DELETE RESTRICT` cho `base_candles` & `trade_history`.
- Dùng đòn bẩy số nguyên `trading_leverage: u32` (`INTEGER` trong DB, truyền thẳng từ UI/API/WS, chỉ chia `1.0 / leverage as f64` khi truyền `ferro_trade`).
- Nâng cấp `AssetSpec` thay thế `MarketFilter` ở `ExecutionCore` và `binance_rest` (dùng `lot_step_size` / `market_lot_step_size`, thêm `is_exchange_synced`).
- Thiết kế chuẩn **`WalletTreasury` Schema + tách rạch ròi nguồn `wallet_balance` (Stream `wb`) vs `available_balance` (`AccountPort` WS API `v2/account.balance`)** ở tầng model/DB, nhưng **chưa đập sửa toàn bộ `LiveEngine` trong Đợt 1A** *(đánh dấu rõ `TODO(PLAN_06/07)` để nối **Serial Entry Queue + Fast-Lane Exit** ở Đợt 1B)*.
- Thống nhất `OrderExecutionOutcome` (`Executed` / `Vetoed`), 1 hàm sizing thuần trên `AssetSpec` (chừa đệm phí trước `floor`, Veto nếu `sl_price == exec_price` sau làm tròn `tick_size`), `PaperTrader` dùng `self.equity` độc lập 1:1 `ferro_trade`, và quy tắc **khi gặp tín hiệu ngược chiều thì chỉ đóng sạch lệnh cũ về Flat rồi chờ nến mới (`closed_intra_candle`)** ở cả `Paper` lẫn `Live`.
- Cập nhật `CandleRepository`, `StrategyRepository`, `DbWorkerHandle`, `ProspectorRunner` (`OptCycleOutcome` nối `PriorityOptQueue`) để mở khóa `OPT:Optimizer` Phase 3, đồng thời cập nhật các `examples/`.

### Out-of-Scope (Tách sang Đợt 1B & Đợt 2 — Ghi chú `TODO` rõ Plan tiếp nhận)
- **Đợt 1B (`PLAN 06` & `PLAN 07`):** Nối đầy đủ `WalletTreasury` vào User Data Stream + WS API `v2/account.balance` & `v2/account.status` qua `AccountPort`, `ExchangeOrderQueue`, bỏ lệnh cộng gộp đảo chiều ở `OrderExecutor` sang đóng về Flat chờ nến mới, `Adopt & Protect`, Live `1s`.
- **Đợt 2 (`PLAN 01` Cụm 2–4 & `PLAN 04/05/08/09`):** `UpdateTradeSlTp` TP-None, `portion`/`limit`/`stop`, `Liquidation` Isolated Watchdog, Slippage/Funding 8h, `StrategyBridge` bỏ `HeliosConfigV3` & `EngineCooldownGuard`.
- Adapter cho sàn Forex/Stock (cTrader, MT5) & bảng con `asset_spec_forex_cfd`, `asset_spec_stock`; không thêm `Redis`.

---

## 3. Luồng Nghiệp Vụ Tổng Thể (Business Flow)

```mermaid
flowchart TD
    SYNC["1. Đồng bộ Sàn<br/>ExchangeInfo -> asset_specs + asset_spec_crypto_perp<br/>Account V2 + User Stream -> WalletTreasury"] --> ACT["2. AssetActor nhận nến 1m mới<br/>Lưu vào base_candles theo spec_id"]
    ACT --> STRAT["3. StrategyBridge chạy Helios (Trait Strategy)<br/>Nhận Action (size_fraction 0..1, SL, TP)"]
    STRAT --> REV{"Đang có lệnh ngược chiều?"}
    REV -->|"Có"| CLOSE1["Chỉ đóng sạch lệnh cũ (reduce_only = true)<br/>Cập nhật vốn mới -> Kích hoạt closed_intra_candle (chờ nến sau)"]
    REV -->|"Không"| BUDGET["4. Kiểm tra đủ vốn sinh tồn?<br/>Paper: self.equity | Live: min(asset_budget, available_balance)"]
    BUDGET -->|"Không đủ min_notional"| STOP_BOT["Bot tự dừng (InsufficientCapitalStopped)<br/>Trả OrderExecutionOutcome::Vetoed"]
    BUDGET -->|"Đủ vốn"| SIZE["5. Hàm Sizing duy nhất trên AssetSpec<br/>Chừa phí -> floor(MARKET_LOT_SIZE / LOT_SIZE) -> round SL/TP"]
    SIZE -->|"Vi phạm filter / SL=Entry"| VETO["Trả OrderExecutionOutcome::Vetoed<br/>(Không in ORDER APPROVED, không crash OOS)"]
    SIZE -->|"Hợp lệ"| EXEC["6. Khớp Paper / Gửi Live<br/>Cập nhật active_positions + DB ➔ Trả Executed"]
```

---

## 4. Đặc Tả Hành Vi Chuẩn Gherkin (Functional Scenarios)

```gherkin
Scenario: Tách biệt dữ liệu nến và DNA giữa Binance Live, Binance Testnet và PaperSim
  Given hệ thống cấu hình 3 tài khoản cho cùng mã "BTCUSDT": Live ("binance"), Testnet ("binance_testnet"), và PaperSim
  When các tài khoản đồng bộ dữ liệu nến lịch sử và chạy tối ưu DNA
  Then hệ thống lưu nến của Live và PaperSim dùng chung 1 bản ghi asset_specs ("binance", "BTCUSDT") trong base_candles
  And nến của Testnet được lưu tách riêng theo spec_id của ("binance_testnet", "BTCUSDT")
  And DNA trong strategy_dnas của Live, Testnet và PaperSim phân tách 100% theo asset_id, không ghi đè lẫn nhau

Scenario: Từ chối giao dịch khi AssetSpec chưa đồng bộ từ sàn thật
  Given một AssetSpec được tạo từ Default::default() (is_exchange_synced = false)
  When ExecutionEngine chuẩn bị mở lệnh mới cho tài sản trên môi trường Live, Testnet hoặc Walk-Forward sàn thật
  Then hệ thống trả lỗi BotError ngăn khởi chạy hoặc từ chối mở lệnh ngay lập tức
  And tuyệt đối không dùng tick_size = 0.1 hoặc min_notional = 5.0 mặc định để vào lệnh

Scenario: WalletTreasury phát hiện rút tiền ngoài sàn và Bot tự dừng an toàn
  Given Live Asset BTCUSDT đang có current_allocated_capital = 60.0 USD và ví tổng sàn đang còn 100.0 USD
  When người dùng rút tiền ngoài sàn làm available_balance trên Binance (qua WS Stream / WS API v2/account.balance) tụt xuống còn 15.0 USD
  And BTCUSDT đang giữ 1 vị thế Long mở
  Then hệ thống KHÔNG cắt lỗ hoảng loạn vị thế Long đang mở mà tiếp tục giữ Trailing SL bảo vệ
  And ngay sau khi vị thế Long đóng lại (trạng thái Flat), nếu vốn khả dụng nhân max_capital_pct và trading_leverage nhỏ hơn min_effective_notional của AssetSpec
  Then bot BTCUSDT tự chuyển lifecycle_state sang InsufficientCapitalStopped và phát cảnh báo thiếu vốn

Scenario: Luân chuyển vốn giữa 2 Asset trong cùng tài khoản sàn
  Given Asset A đang Flat với current_allocated_capital = 80.0 USD và Asset B đang có current_allocated_capital = 40.0 USD
  When người dùng yêu cầu luân chuyển 20.0 USD từ A sang B qua WalletTreasury
  Then WalletTreasury kiểm tra phần vốn rảnh của A đủ 20.0 USD và tổng vốn cấp phát không vượt wallet_balance
  And trừ 20.0 USD ở A (còn 60.0 USD) và cộng 20.0 USD cho B (lên 60.0 USD) trong cùng 1 transaction SQLite
  And nếu trước đó B đang ở trạng thái InsufficientCapitalStopped thì B được đánh thức sẵn sàng giao dịch lại

Scenario: Tín hiệu ngược chiều chỉ đóng về Flat và chờ nến mới (chống chồng lệnh)
  Given PaperTrader hoặc Live AssetActor đang giữ vị thế Long và nhận Action::Sell
  When ExecutionEngine xử lý Action::Sell
  Then hệ thống CHỈ thực hiện đóng sạch vị thế Long cũ (reduce_only = true) và cập nhật vốn mới sau phí
  And kích hoạt closed_intra_candle ngăn mở lệnh mới ngay trong cùng cây nến đó
  And chỉ từ cây nến kế tiếp trở đi, nếu chiến lược vẫn báo tín hiệu mở Short thì mới dùng vốn mới kiểm tra AssetSpec để mở lệnh Short

Scenario: Lệnh bị Veto hợp lệ không làm hỏng telemetry Actor và không làm sập OOS
  Given hàm Sizing trả về OrderExecutionOutcome::Vetoed { reason } (ví dụ dưới min_notional)
  When AssetActor nhận kết quả Vetoed
  Then AssetActor ghi log cảnh báo, xả buffer telemetry và KHÔNG in thẻ ORDER APPROVED giả
  When vòng lặp evaluate_oos_chunk nhận kết quả Vetoed
  Then evaluate_oos_chunk ghi log mức warn/debug và tiếp tục chạy các cây nến tiếp theo bình thường

Scenario: Cold Start rớt WFE Gate kích hoạt FlatDefense và hẹn thử lại sớm
  Given một asset mới khởi động chưa có ActiveChampion trong bảng strategy_dnas
  And ProspectorRunner chạy tối ưu chu kỳ đầu tiên nhưng toàn bộ ứng viên Top-K đều rớt WFE Gate
  And allow_cold_start_in_sample_fallback = false (mặc định)
  When ProspectorRunner kết thúc chu kỳ
  Then hệ thống KHÔNG bốc ứng viên In-Sample #1 ra trade mù
  And gửi DnaChannelState::FlatDefense để bot đứng ngoài giữ vốn
  And trả OptCycleOutcome::WfeRejectedNeedsRetry để PriorityOptQueue lên lịch UrgentColdStart thử lại sau 1-2 giờ
  And ngay khi một chu kỳ sau đậu WFE Gate (ActiveDeployed), cooldown thử lại tự xóa và quay về nhịp 12 giờ
```

---

## 5. Yêu Cầu Phi Chức Năng (Non-Functional Requirements)

- **Hiệu năng & Tiết kiệm API Weight:** Khởi động lại bot đọc nến lịch sử từ bảng `base_candles` trên SQLite WAL (< 1 giây cho 43,200 nến), chỉ gọi REST lấp gap; sử dụng `Binance WS API v2/account.balance` & `User Data Stream` để hạn chế tiêu tốn REST weight 2400/phút.
- **Tốc độ tính toán MTF & Chỉ báo:** Không lưu khung resampled xuống DB và không qua Redis; giữ nguyên `GlobalCache` (`moka` + `Arc<Vec<f64>>`) trong RAM để truy cập `0 copy`.
- **An toàn đồng thời (Concurrency Safety):** Toàn bộ truy vấn SQLite đi qua `DbWorkerHandle` trên OS thread nền (`bot-db-worker`), tuyệt đối không khóa luồng Tokio Async xử lý WebSocket.
- **Tính bền vững & Kiểm soát Schema:** Toàn bộ bảng có `id` (`PRIMARY KEY`) + `FOREIGN KEY` rõ ràng (`ON DELETE CASCADE` ở bảng con mở rộng/bảo vệ), và cột `is_exchange_synced` khóa cứng chống rơi về thông số mặc định khi chạy thật.

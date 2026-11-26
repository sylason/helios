# 🏛️ BẢN KIỂM KÊ TOÀN DIỆN FEATURES, MODELS & LUỒNG LOGIC — `bot_engine`

> **Ngày cập nhật:** 2026-11-22 | **Mốc Ground Truth Codebase:** Commit `6ffe5fc7` (Helios `b778c4f3`)  
> **Mục đích:** Tài liệu giám sát tiến trình & làm cơ sở đối chiếu **Code-as-Truth** để:  
> 1. Nhớ lại toàn bộ **Features**, **Data Models (RAM & SQLite)** và **5 Luồng Business Logic** đang chạy trong `trading_bot/bot_engine`.  
> 2. Thảo luận quyết định **Giữ / Bỏ / Cải tiến / Thiết kế lại** cho từng thành phần.  
> 3. Quy hoạch lại toàn bộ `trading_bot/docs/` (`engine/`, `debugs/`, `archive/`) sang chuẩn **Spec-Driven Development (SDD)** (`docs/architecture/`, `docs/adr/`, `docs/features/`).

---

## PHẦN I: 7 BẢNG KIỂM KÊ 100% FEATURES & BUSINESS LOGIC TRONG CODEBASE

### 🗂️ Hạng Mục 1: Mô Hình Dữ Liệu, Cấu Hình & Hệ Thần Kinh (`src/models/`, `src/error/`)

| Mã | Tên Feature & Business Logic | File Code Thực Tế | Độ Hoàn Thiện | Mã Lỗi `ROADMAP.md` / Vấn Đề Tồn Đọng | Ghi Chú / Liên Quan |
| :--- | :--- | :--- | :---: | :--- | :--- |
| **`M1.1`** | **Nến `Candle` & Vi cấu trúc `CandleExtras`**: Lưu OHLCV + `quote_volume`, `taker_buy_volume`, `trade_count` (`Option`); tự kẹp `0 <= tbv <= vol`, tính `effective_quote_volume` (fallback `close * vol`) & `volume_delta`. | [models.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs#L8-L70) | 🟢 **95%** | `TODO-AUDIT-NEW-209` `[x]` | Cần thêm `spread_close`, `spread_max` (`Option<f64>`) ở Pha Multi-Broker/Forex. |
| **`M1.2`** | **Bộ đệm nến RAM (`Asset`)**: Giữ `VecDeque<Candle>` co giãn theo `max_capacity` (mặc định 43,200 nến = 30 ngày), tự `pop_front` khi đầy. | [models.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs#L128-L173) | 🟠 **70%** | 🔴 `TODO-AUDIT-NEW-147`: `push_candle` vứt mọi nến có `ts <= last.ts` (làm mất nến Gap Filler đến sau WS).<br>🟠 `get_candles_vec()` clone cả 43,200 nến mỗi lần gọi. | Cần sửa `push_candle` trả về `bool` + hỗ trợ chèn/merge nến bù gap đúng thứ tự thời gian; xóa trường `indicators` chết trong `Asset`. |
| **`M1.3`** | **Bộ lọc quy tắc sàn (`MarketFilter` & `BracketTier`)**: Làm tròn `tick_size`, `step_size`, kiểm tra `min_qty`, `max_qty`, `min_notional`, tra cứu MMR động theo `notional`. | [market_info.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/market_info.rs#L3-L117) | 🟠 **75%** | 🔴 `TODO-EXEC-03` / `NEW-155`: `round_qty()` đang dùng `.round()` thay vì `floor()` (dễ vượt margin `-2019`).<br>🟢 `NEW-32` `[x]` (MMR động theo tier). | Đang gắn cứng chuẩn Crypto Futures; cần khái quát hóa lên `InstrumentSpec` (hỗ trợ Lot/Pip/ContractSize cho Forex). |
| **`M1.4`** | **Trạng thái Tài khoản & Vị thế (`AccountState`, `PositionState`, `AccountEvent`)**: Lưu số dư, vị thế và helper `can_open_position()` giữ 5% buffer an toàn. | [account_state.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/account_state.rs#L1-L66) | 🟡 **60%** | `can_open_position()` chưa được gọi ở `OrderExecutor` hay `LiveEngine`; `PositionState` tách rời với `LivePositionState` gây trùng lặp state. | Cần gộp hoặc đồng bộ rõ vai trò giữa `PositionState` và `LivePositionState`. |
| **`M1.5`** | **Cấu hình (`AppConfig`, `EngineConfig`, `ExecutionMode`) & `PathResolver`**: Đọc `.env`, dẫn xuất số nến RAM theo ngày (`EngineConfig::for_days`), tự dò đường dẫn file JSON config. | [config.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/config.rs#L1-L172) | 🟢 **90%** | `TODO-AUDIT-NEW-15` `[x]` | Cần mở rộng hỗ trợ cấu hình đa tài khoản / đa sàn (`BrokerProfile`). |
| **`M1.6`** | **Hệ thần kinh (`EventBus`)**: 5 kênh (`data_tx` broadcast 4096, `trade_tx` mpsc 50, `emergency_tx` mpsc 10, `status_tx` mpsc 100, `account_tx` broadcast 512). | [bus.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/bus.rs#L1-L44) | 🟠 **65%** | 🔴 `TODO-AUDIT-NEW-145`: `status_tx` là bounded MPSC (100) nhưng Actor gọi `.send().await` -> treo cứng Actor nếu không có consumer đọc.<br>🟠 `TODO-AUDIT-NEW-125`: `data_tx` dùng broadcast chung dễ bị `Lagged` rớt nến. | `trade_tx`, `TradeSignal`, `TradeAction` hiện là mã chết (không có module nào dùng). Cần thêm luồng `TickQuote (Bid/Ask)` cho Forex. |
| **`M1.7`** | **Hợp đồng Lưu trữ (`CandleRepository`, `StrategyRepository`) & Cây lỗi `BotError`**. | [repository.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/repository.rs), [error/mod.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/error/mod.rs) | 🟢 **85%** | Chưa có `broker_id` / `source_id` trong chữ ký Repository; chưa có mã lỗi chuẩn hóa đa sàn (`MarketClosed`, `InvalidStops`, `RateLimited`). | Sẽ nâng cấp ở Pha Hexagonal Ports. |

---

### 📥 Hạng Mục 2: Thu Thập Dữ Liệu, SQLite & Rate Limit (`src/data_engine/`, `weight_monitor.rs`)

| Mã | Tên Feature & Business Logic | File Code Thực Tế | Độ Hoàn Thiện | Mã Lỗi `ROADMAP.md` / Vấn Đề Tồn Đọng | Ghi Chú / Liên Quan |
| :--- | :--- | :--- | :---: | :--- | :--- |
| **`D2.1`** | **Đồng bộ lịch sử ngược (`InitialSync::ensure_history`)**: Kiểm tra DB đủ $N$ ngày nến 1m chưa; nếu thiếu thì gọi REST kéo lùi từng batch 1,000 nến. | [binance_rest.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_rest.rs#L174-L262) | 🟠 **65%** | 🟠 `TODO-AUDIT-NEW-92`: Chỉ check `count_candles >= target` -> nếu DB có đủ số lượng nhưng bị thủng lỗ ở giữa hoặc dữ liệu cũ cách đây nhiều tháng sẽ bỏ qua sync.<br>🟠 `NEW-122`, `NEW-123` (Gap Skip Trap: gặp 1 batch rỗng do sàn bảo trì là `break` sớm). | Cần kiểm tra tính liên tục thời gian (`min_ts`, `max_ts`, gap count). |
| **`D2.2`** | **Bù khoảng trống nến (`InitialSync::fill_gap`)**: Tìm nến mới nhất trong DB và kéo tiến lên đến `now`. | [binance_rest.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_rest.rs#L94-L171) | 🟠 **75%** | 🟠 `TODO-AUDIT-NEW-123`: Gặp batch rỗng cũng `break` sớm.<br>🟠 `NEW-124`: Chưa có xử lý HTTP 429/418 Emergency Backoff. | — |
| **`D2.3`** | **Nạp `MarketFilter` từ sàn (`fetch_market_filter`)**: Đọc `PRICE_FILTER`, `LOT_SIZE`, `MIN_NOTIONAL` từ `/fapi/v1/exchangeInfo`. | [binance_rest.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_rest.rs#L264-L319) | 🟢 **85%** | Nếu Binance trả `NOTIONAL` thay vì `MIN_NOTIONAL` ở một số contract mới có thể rơi về default `5.0`. | — |
| **`D2.4`** | **Lưu trữ nến SQLite (`SqliteStore::candles_1m`)**: WAL mode, batch upsert bằng transaction, truy vấn theo range, xóa nến cũ (`cleanup_old_data`). | [sqlite_impl.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/sqlite_impl.rs#L40-L73) | 🟠 **60%** | 🔴 `TODO-AUDIT-NEW-85` / `NEW-84`: Chạy Disk I/O đồng bộ trực tiếp trong `async fn` (chặn Tokio worker) + dùng `.lock().unwrap()` dễ poison.<br>🟠 `NEW-88`, `NEW-93`: Chưa tự tạo thư mục cha, chưa có `schema_version` & auto-migration (DB cũ thiếu cột `CandleExtras` sẽ crash). | `cleanup_old_data()` đã viết nhưng **chưa được gọi** ở đâu trong luồng chạy chính. Cần thêm cột `broker_id DEFAULT 'binance'`. |
| **`D2.5`** | **Lưu trữ & Đọc DNA (`optimized_params`)**: Lưu chuỗi JSON `dna`, `mapping`, `fitness`, `stats`, `updated_at`. | [sqlite_impl.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/sqlite_impl.rs#L75-L87) | 🟠 **70%** | 🔴 `TODO-AUDIT-NEW-87`: `get_best_dna()` dùng `.unwrap_or_default()` -> nếu JSON lỗi sẽ âm thầm trả về `dna: vec![]` rỗng thay vì báo lỗi. | Trường `mapping` hiện luôn lưu rỗng `{}` (di sản từ DNA v1). |
| **`D2.6`** | **Lưu Lịch sử Lệnh (`trade_history`) & Lệnh Algo SL (`active_algo_orders`)**. | [sqlite_impl.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/sqlite_impl.rs#L89-L195) | 🟠 **70%** | 🟢 `TODO-AUDIT-NEW-82` `[x]` (đã lưu `active_algo_orders` + `sl_price`).<br>🟠 `NEW-86`, `NEW-91`: `trade_history` thiếu B-Tree index, thiếu cột `realized_pnl`, `fee`, `playbook_tag`, `exit_reason`.<br>🟠 `TODO-RECOV-03`: Chưa có bảng `active_positions` lưu metadata vị thế qua restart. | Bảng `active_algo_orders` hiện dùng `symbol PRIMARY KEY` -> chỉ lưu được 1 lệnh Algo/symbol (nếu lưu cả Algo SL và Algo TP sẽ đè nhau!). |
| **`D2.7`** | **Giám sát Rate Limit (`WeightMonitor`)**: Theo dõi `X-MBX-USED-WEIGHT-1M`, tự ngủ chờ sang phút mới khi chạm 90% hạn mức (2400). | [weight_monitor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/weight_monitor.rs), [rate_limit_monitor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/rate_limit_monitor.rs) | 🟠 **55%** | 🔴 `TODO-AUDIT-NEW-146`: Chưa có Atomic Pre-Reservation (`fetch_add` trước khi bắn request) -> nhiều luồng gọi cùng lúc sẽ vượt trần gây Ban IP.<br>🟠 `NEW-129`: Trùng lặp **2 file `WeightMonitor` khác nhau** (`rate_limit_monitor.rs` là mã mồ côi). | Cần xóa `rate_limit_monitor.rs` và nâng cấp `models/weight_monitor.rs`. |

---

### 🌐 Hạng Mục 3: Kết Nối WebSocket Thời Gian Thực (`src/execution/ws_manager.rs`, `binance_stream.rs`)

| Mã | Tên Feature & Business Logic | File Code Thực Tế | Độ Hoàn Thiện | Mã Lỗi `ROADMAP.md` / Vấn Đề Tồn Đọng | Ghi Chú / Liên Quan |
| :--- | :--- | :--- | :---: | :--- | :--- |
| **`W3.1`** | **Market Data Stream (`start_market_data_stream`)**: Kết nối WS Kline, chạy Gap Filler lúc vừa connect, phát nến đóng (`k.x == true`) vào `data_tx`. | [ws_manager.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/ws_manager.rs#L74-L141), [binance_stream.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_stream.rs) | 🔴 **45%** | 🔴 `TODO-AUDIT-NEW-126` / `TB-02`: Sau khi subscribe rơi vào `loop { sleep(60s) }` vô tận, **không bắt sự kiện `Close`/`Error` và không có Heartbeat Watchdog** -> rớt mạng là chết lâm sàng vĩnh viễn!<br>🔴 Bug: Dòng 99 gọi `InitialSync::new()` (luôn dùng Mainnet) kể cả khi `use_testnet = true`.<br>🟢 `NEW-128`: `binance_stream.rs` là file thừa (chỉ còn dùng ké hàm `parse_ws_kline`). | Cần bắt disconnect + timeout watchdog 120s không có nến -> tự ngắt & reconnect. |
| **`W3.2`** | **User Data Stream (`start_user_data_stream`)**: Lấy `listenKey`, subscribe sự kiện `ACCOUNT_UPDATE` & `ORDER_TRADE_UPDATE`, keep-alive mỗi 30 phút. | [ws_manager.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/ws_manager.rs#L144-L234) | 🟠 **60%** | 🔴 `TODO-AUDIT-NEW-127`: Chỉ check lỗi REST `keepalive`, không bắt sự kiện WS bị Binance chủ động ngắt sau 24h; các lời gọi REST lấy/keepalive `listenKey` không đi qua `WeightMonitor`. | — |
| **`W3.3`** | **WebSocket Trade API (`start_trade_api_stream`)**: Kết nối kênh đặt lệnh WS siêu tốc, bắt `WebsocketEvent::Close/Error` và Fast Reconnect (100ms $\to$ 1000ms), gắn vào `OrderExecutor`. | [ws_manager.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/ws_manager.rs#L237-L297) | 🟢 **90%** | Đã xử lý disconnect event tốt (nên áp dụng đúng mẫu này sang `W3.1` và `W3.2`!). | — |
| **`W3.4`** | **Single Shared Combined Stream + Bảng định tuyến $O(1)$ (`routing_table`) + Dynamic Subscribe/Unsubscribe**. | *(Chỉ mới có trong Docs: [shared_ws_and_routing.md](file:///e:/Projects/Automations/trading_backtest/trading_bot/docs/engine/specs/shared_ws_and_routing.md))* | 🔴 **0% (Chưa code)** | `TODO [E1.2]`, `[E1.3]`, `TODO-AUDIT-NEW-125`. Hiện mỗi symbol vẫn gọi `start_market_data_stream` mở kết nối riêng và bắn chung vào `broadcast`. | Cần hoàn thiện ở Sóng 2 khi lên Multi-Asset. |

---

### 🧬 Hạng Mục 4: Cầu Nối Chiến Lược & Bộ Tối Ưu Hóa GA (`src/optimizer/`)

| Mã | Tên Feature & Business Logic | File Code Thực Tế | Độ Hoàn Thiện | Mã Lỗi `ROADMAP.md` / Vấn Đề Tồn Đọng | Ghi Chú / Liên Quan |
| :--- | :--- | :--- | :---: | :--- | :--- |
| **`O4.1`** | **Chuyển đổi `candles_to_df()`**: Đóng gói mảng `Candle` thành Polars `DataFrame` 9 cột (gồm cả `QuoteVolume`, `TakerBuyVolume`, `TradeCount`). | [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs#L331-L377) | 🟢 **95%** | `TODO-AUDIT-NEW-209` `[x]` | — |
| **`O4.2`** | **Đánh giá nến đóng (`HeliosBridge::evaluate_live_tick`)**: Tiền tính toán 9 khung MTF (`3m..4h`), chạy `strategy.init()`, tiêm vị thế thật (`initial_sl_price` bất biến, `current_tp_price`, High Watermark $O(1)$, `last_closed_trade`) và gọi `strategy.next()`. | [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs#L158-L328) | 🟠 **65%** | 🔴 `TODO-AUDIT-NEW-149`: **Tắc nghẽn hiệu năng nặng** — mỗi nến 1m đều dựng lại Polars DataFrame + resample 9 khung + `init()` lại trên toàn bộ 43,200 nến.<br>🟠 `NEW-150`: `live_position_snapshot` gán cứng `pnl: 0.0, pnl_pct: 0.0`.<br>🟠 `NEW-151`: `closed_trade_snapshot` gán cứng `size = 1.0/-1.0`.<br>🟢 `NEW-12` `[x]`, Chặng 3C `[x]`. | `HeliosBridge::analyze()` (125 dòng đầu) và `optimizer/context.rs` là **100% mã chết** (`NEW-203`). |
| **`O4.3`** | **Backtest chẩn đoán 1:1 (`diagnostic_backtest_with_eval_and_config`)**: Chạy `BacktestBuilder` + `Prospector::precompute_mtf_data` với `eval_start_bar` cô lập cửa sổ OOS. | [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs#L381-L466) | 🟠 **75%** | 🟠 `TODO-AUDIT-NEW-154`: Đang dùng `static DIAGNOSTIC_LOCK: Mutex<()>` toàn cục làm các cặp tiền phải xếp hàng tuần tự khi chạy diagnostic. | — |
| **`O4.4`** | **Chu kỳ tối ưu GA (`ProspectorRunner`)**: Tách cửa sổ In-Sample Train & OOS Validation (`DEFAULT_VALIDATION_SPAN_BARS = 4320`), xóa DB đệm cũ, chạy GA trên `spawn_blocking`. | [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L231-L427) | 🟠 **75%** | 🟢 `TODO-AUDIT-NEW-11` `[x]` (đã xóa DB đệm & `add_initial_job` vô điều kiện mỗi kỳ).<br>🔴 **[P0] Lệch Config:** In-Sample lấy `account` từ JSON, nhưng WFE OOS (dòng 458) lại gọi `diagnostic_backtest_with_eval` dùng cứng `EngineConfig::default()` (\$60, 20x, 0.04%). | — |
| **`O4.5`** | **Smart Seeding 0.5%**: Lấy 1 Champion Rank 1 từ chu kỳ trước tiêm vào `prospector.champions` ở Generation 0, 99.5% quần thể lấy mẫu LHS mới. | [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L138-L161) | 🟢 **90%** | 🟠 `TODO-PROS-09`: Chưa có cơ chế **Seed Retirement** (tẩy não hạt giống cũ nếu trượt OOS 3 kỳ liên tiếp). | — |
| **`O4.6`** | **Hàm mục tiêu 2 pha bão hòa mũ (`calculate_enhanced_fitness_with_leverage`) & `EarlyTermination`**: Thưởng `(ret / (dd + 2.0)) * wr_bonus * (1 - exp(-n/4))`, phạt tử vong `dd >= 35%`, phạt `-1000` nếu `n == 0`. | [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L597-L639) | 🟠 **70%** | 🟠 `TODO-STAB-05`: Struct `FitnessConfig` đọc từ JSON (`slippage_rate`, `min/max_daily_frequency`, `dd_smoothing`) bị gạch dưới `_cfg` **bỏ qua hoàn toàn** không dùng trong hàm tính fitness! | — |
| **`O4.7`** | **Cổng thẩm định OOS Waterfall Top-K (`WFE Gate`, $K=5$) & Cold-Start Fallback**: Duyệt lần lượt Top 5 ứng viên khác biệt qua OOS (`val_trades >= 1`, `val_ret >= 0%`, `val_dd <= 15%`); nếu DB trống thì fallback lấy Rank 1 In-Sample. | [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L430-L583) | 🟠 **70%** | 🟢 `TODO-AUDIT-NEW-153` `[x]`, `NEW-152` `[x]`.<br>🔴 **[P0] Fail-Open (dòng 494):** Khi `diagnostic_backtest_with_eval` trả về `Err(e)`, code lại **phê duyệt luôn ứng viên đó** thay vì `continue`!<br>🟠 Mâu thuẫn với `GEMINI.md` mục 6.3 về việc OOS $N=0$ là PASS hay REJECT.<br>🟠 Lưu key `"Max DD %"` nhưng examples đọc `"max_drawdown"` (luôn in `0.00%`). | — |
| **`O4.8`** | **Điều phối JIT `OptimizerScheduler` (`Semaphore(1)`), `DNA Freshness Guard` & `Staleness Watchdog`**. | *(Mới hardcode `DNA Freshness` trong `live_demo_runner.rs`, chưa có trong `src/`)* | 🔴 **20%** | 🔴 `TODO-AUDIT-NEW-08`, `NEW-148`, `TODO [E2.1]-[E2.3]`: Chưa có `Semaphore(1)` trong `src/optimizer/`, chưa có Staleness Watchdog khi WFE reject nhiều kỳ liên tiếp. | Cần đưa vào `src/optimizer/` thành module chính thức. |

---

### 🎬 Hạng Mục 5: Nhạc Trưởng Điều Phối & Quản Trị Danh Mục (`src/controller/`)

| Mã | Tên Feature & Business Logic | File Code Thực Tế | Độ Hoàn Thiện | Mã Lỗi `ROADMAP.md` / Vấn Đề Tồn Đọng | Ghi Chú / Liên Quan |
| :--- | :--- | :--- | :---: | :--- | :--- |
| **`C5.1`** | **Vòng đời `AssetActor::run()`**: `InitialSync` $\rightarrow$ `load_best_params` $\rightarrow$ `Trading` loop (`tokio::select!` lắng nghe `emergency_rx`, `dna_rx`, `account_rx`, `sync_data_rx` / `data_rx`) $\rightarrow$ xuất `ActorRunOutput`. | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L350-L492) | 🟠 **75%** | 🔴 `TODO-AUDIT-TB-03`: Trong nhánh `dna_rx.changed()` (dòng 419), gọi đồng bộ `HeliosBridge::diagnostic_backtest()` ngay trên Tokio async thread gây nghẽn toàn bộ Actor loop. | — |
| **`C5.2`** | **Đồng bộ MMR động (`sync_dynamic_mmr`)**: Lấy `notional = allocated_capital * leverage`, tra bảng `MarketFilter::resolve_mmr_for_notional` gán vào `helios_config`. | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L194-L209) | 🟢 **95%** | `TODO-AUDIT-NEW-32` `[x]` | Cần đồng bộ thêm vào `self.strategy` (hiện mới gán vào bản sao `self.helios_config` của Actor!). |
| **`C5.3`** | **Kiểm định & Áp dụng DNA nóng (`apply_dna`)**: Kiểm tra đúng `HeliosConfigV3::DNA_WIDTH`, chặn `NaN`/`Inf`, gọi `enforce_tsl_hierarchy()` và `sync_dynamic_mmr()`. | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L495-L529) | 🟢 **90%** | `TODO-AUDIT-NEW-16` `[x]`, `NEW-60` `[x]`.<br>🟠 `TODO-AUDIT-NEW-168`: Chưa có đệm 1-bar tránh sốc state nội bộ scanner sau khi hot-swap. | — |
| **`C5.4`** | **Khóa DNA khi đang có vị thế (`Lock DNA on Active Trade`)**: Nếu đang mở lệnh mà có DNA mới $\rightarrow$ cất vào `pending_dna`; ngay khi lệnh đóng $\rightarrow$ tự nạp `pending_dna`. | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L329-L339) | 🟢 **95%** | `GA-07` `[x]` | — |
| **`C5.5`** | **Cửa sổ bộ nhớ động & Bộ đếm đơn điệu (`processed_candles_count`)**: Giữ tối thiểu `max_live_mem_candles.max(pos_age + buffer_padding_bars)` để không cắt mất nến mở vị thế. | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L635-L666) | 🟠 **80%** | 🟢 `TODO-ACT-01` `[x]`, `NEW-15` `[x]`.<br>🔴 Bug dòng 635: `processed_candles_count` vẫn cộng `+1` kể cả khi `asset.push_candle()` bỏ qua nến trùng lặp! | — |
| **`C5.6`** | **Điểm chốt đóng lệnh hợp nhất (`Unified Lifecycle Sentinel`)**: `sync_and_handle_closed_positions()` dùng Dual-Feed phân loại **Win** / **True Break-Even** (`is_true_break_even` bất biến theo đòn bẩy) / **Hard Loss** và lưu `last_closed_trade_for_bridge`. | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L251-L347) | 🟢 **95%** | `TODO-ACT-02` `[x]`, `TODO-BRG-02` `[x]`, Chặng 3C `[x]`. | — |
| **`C5.7`** | **Chốt chặn kép (`No Same-Bar Re-entry` + `EngineCooldownGuard`)**: Cấm vào lại lệnh trên cùng cây nến vừa đóng; cầu dao phạt lũy tiến $1\times, 2\times, 4\times$ (trần 45 bars, Pure TTL, mặc định tắt `false` theo Cooldown B1). | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L58-L103) | 🟠 **80%** | 🟢 `TODO-ACT-03` `[x]`.<br>🟠 `TODO-AUDIT-NEW-13`: Trên Live, khi lệnh đóng giữa nến qua `account_rx` (dòng 436), vị thế đã về `None` trước khi nến đóng $\rightarrow$ `closed_intra_candle` ở dòng 671 bằng `false` $\rightarrow$ **bị bypass Same-Bar Re-entry Guard**!<br>🟠 `NEW-09`: Cần dọn nốt code cooldown thừa bên strategy nếu còn. | — |
| **`C5.8`** | **Thanh lý khẩn cấp (`emergency_liquidate_position`)**: Đóng 100% vị thế khi nhận `PanicCloseAll`, `StopAsset(symbol)`, `SystemShutdown`. | [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L765-L806) | 🟢 **90%** | `TODO-STAB-07` `[x]` | — |
| **`C5.9`** | **`EngineController` Facade (FSM 8 trạng thái đối xứng, Fault Isolation) & `PortfolioGuardian` (Khống chế đòn bẩy danh mục, Check-and-Reserve Margin, Compounding Floor)**. | *(Chỉ mới có trong Docs: [engine_facade_and_lifecycle.md](file:///e:/Projects/Automations/trading_backtest/trading_bot/docs/engine/specs/engine_facade_and_lifecycle.md) & Cụm G `ROADMAP.md`)* | 🔴 **0% (Chưa code)** | Toàn bộ **Cụm G (12 tasks)** trong `ROADMAP.md` (`TODO-STAB-08`, `NEW-94` $\to$ `NEW-103`) và **Giai đoạn 3** trong `engine/TODO.md` (`[E3.1]` $\to$ `[E3.8]`). | Sẽ xây dựng sau khi chốt xong các feature của 1 Asset. |

---

### 📝 Hạng Mục 6: Động Cơ Khớp Lệnh Giả Lập (`src/execution/paper_engine.rs`, `paper_trader.rs`, `engine.rs`)

| Mã | Tên Feature & Business Logic | File Code Thực Tế | Độ Hoàn Thiện | Mã Lỗi `ROADMAP.md` / Vấn Đề Tồn Đọng | Ghi Chú / Liên Quan |
| :--- | :--- | :--- | :---: | :--- | :--- |
| **`P6.1`** | **Hợp đồng đa hình `ExecutionEngine`, `ExecutionCore` & `ExecutionEngineFactory`**. | [engine.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/engine.rs#L11-L155) | 🟢 **90%** | `ExecutionCore::validate_and_format()` đã viết sẵn nhưng **chưa được gọi** trong cả `PaperExecutionEngine` lẫn `BinanceLiveExecutionEngine`! | Điểm neo chính để cắm thêm `CTraderExecutionEngine` và `ForexPaperEngine`. |
| **`P6.2`** | **Mở/Đóng vị thế & Kế toán Vốn (`PaperTrader`)**: Tính khối lượng theo `equity * size_ratio * leverage / price`, trừ phí mở/đóng 2 chiều, `get_equity()` cộng PnL thả nổi (Marked-to-Market) kèm sàn `0.0`. | [paper_trader.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs#L125-L318), [paper_engine.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_engine.rs#L140-L149) | 🟠 **70%** | 🟢 `TODO-AUDIT-NEW-104` `[x]` (Marked-to-Market `get_equity`).<br>🔴 `TODO-AUDIT-NEW-106`: **Không dùng `MarketFilter`** (`step_size`, `min_qty`, `min_notional`) -> khớp cả lệnh lẻ không hợp lệ trên sàn.<br>🔴 Không chặn mở lệnh mới khi `equity <= 0.0`.<br>🟠 `NEW-108`: `broadcast_account_events` luôn gửi `unrealized_profit: 0.0` và `available_balance: self.equity` (không trừ margin đang dùng).<br>🟠 `NEW-112`: Chưa có trần lãi kép bảo vệ vốn sàn. | — |
| **`P6.3`** | **Quét SL/TP trong nến (`PaperTrader::on_candle`)**: Pessimistic Dual-Hit (chạm cả SL và TP thì khớp SL 1:1 với `ferro_trade`), xử lý trượt giá khi Gap qua Open. | [paper_trader.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs#L480-L585) | 🟠 **75%** | 🔴 `TODO-AUDIT-NEW-105`: **Chưa có Liquidation Watchdog** (khi giá chạy ngược làm lỗ vượt ngưỡng MMR/cháy margin, vị thế không bị thanh lý cưỡng bức như sàn thật).<br>🟠 `NEW-109`, `NEW-107`: Chưa mô phỏng khấu trừ Funding Rate 8h và Slippage/Spread. | — |
| **`P6.4`** | **Khóa một chiều `Monotonic Ratchet Guard` & `Naked Position Guard`**: Cấm lùi SL, cấm xóa SL về `None` khi đang có vị thế; bảo toàn `initial_sl_price` bất biến. | [paper_trader.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs#L655-L756), [paper_engine.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_engine.rs#L84-L108) | 🟢 **95%** | `TODO-STAB-01` `[x]`, `TODO-STAB-06` `[x]`, Chặng 3C `[x]`. | — |
| **`P6.5`** | **Theo dõi `MFE%` / `MAE%`, Phân loại 7 `ExitReason` & Báo cáo Delta Log**: In bảng lệnh mới đóng (`last_logged_trade_idx`) và bảng tổng kết cuối kỳ. | [paper_trader.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs#L244-L423) | 🟠 **80%** | 🟠 Bug ở [paper_trader.rs#L640-L652](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs#L640-L652): Khi nhận `Action::ClosePosition`, tự đoán mò `pnl > 0` là `TrailingTakeProfit`, `pnl <= 0` là `StagnantDecay`.<br>🟠 `NEW-111`: `closed_trades: Vec<...>` chưa có giới hạn RingBuffer khi chạy 24/7.<br>🟠 `NEW-110`: `execute_action()` không có context đang truyền `bar_idx = 0`. | — |

---

### ⚡ Hạng Mục 7: Động Cơ Thực Thi Sàn Thật Binance (`src/execution/live_engine.rs`, `order_executor.rs`, `account_manager.rs`)

| Mã | Tên Feature & Business Logic | File Code Thực Tế | Độ Hoàn Thiện | Mã Lỗi `ROADMAP.md` / Vấn Đề Tồn Đọng | Ghi Chú / Liên Quan |
| :--- | :--- | :--- | :---: | :--- | :--- |
| **`L7.1`** | **Khởi tạo tài khoản (`AccountManager::initialize_account`)**: Chuyển `ISOLATED Margin`, set `Leverage`, đồng bộ Balance & Position từ REST V2, tải bảng `fetch_leverage_brackets`. | [account_manager.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/account_manager.rs#L60-L287) | 🔴 **50%** | 🔴 **[P0] `TODO-AUDIT-NEW-03` / `TODO-STAB-10`:** Dòng `176-177` gọi **Clean Slate (`cancel_all_orders` + `force_close_all_positions`) tự động bán tháo sạch vị thế đang mở lúc khởi động bot!** Phá hủy hoàn toàn cơ chế `Adopt & Protect`. | Bắt buộc xóa Clean Slate khỏi `initialize_account`, chỉ giữ cho nút Panic Close. |
| **`L7.2`** | **Đặt lệnh Market Mở/Đóng/Đảo chiều qua WebSocket API**: Tính `qty` theo `calculate_order_size`, gửi `ws.new_order()`, lưu `trade_history` vào SQLite. | [order_executor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/order_executor.rs#L274-L534) | 🔴 **50%** | 🔴 **[P0] `TODO-AUDIT-NEW-01` / `NEW-72`:** [live_engine.rs#L152](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/live_engine.rs#L152) truyền `usable_capital = self.account_state.available_balance` (**lấy toàn bộ số dư ví tổng** thay vì `allocated_capital`!).<br>🔴 **[P0] `NEW-81`:** Khi Flip đảo chiều (dòng 470-488), cộng `target_qty + position_amt.abs()` trên state cũ -> dễ đánh gấp đôi volume.<br>🟠 `NEW-80`: Hardcode `notional < 5.0` ở dòng 287 thay vì `market_filter.min_notional`.<br>🟠 Dòng 298, 305 dùng `.unwrap()` khi convert `Decimal` dễ panic abort. | — |
| **`L7.3`** | **Đặt Hard SL ban đầu & Cơ chế Cứu hộ Panic Close**: Trích xuất SL từ `RiskPolicy::FixedPrice`, retry 7 lần đặt Algo `STOP_MARKET` (`MarkPrice`, `closePosition=true`), tự gỡ lỗi `-4061`; nếu thất bại cả 7 lần $\rightarrow$ **Emergency Panic Close** vị thế qua WS + fallback REST. | [order_executor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/order_executor.rs#L535-L657) | 🟢 **90%** | `TODO-AUDIT-NEW-10` `[x]` | Đã làm rất kỹ cho Hard SL lúc mở lệnh, nhưng **chưa áp dụng cơ chế cứu hộ tương tự cho Trailing SL** (`L7.4`) và **chưa đặt Take Profit**! |
| **`L7.4`** | **Dời Trailing SL đám mây (`Action::UpdateTradeSlTp`)**: Kiểm tra `evaluate_ratchet_sl` $\rightarrow$ hủy Algo SL cũ qua WS (hoặc REST nếu mất ID) $\rightarrow$ retry 3 lần đặt Algo SL mới bằng `MarkPrice`. | [order_executor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/order_executor.rs#L322-L418) | 🔴 **55%** | 🔴 **[P0] `TODO-STAB-09` / `NEW-77` (Naked SL Gap):** Hủy SL cũ trước rồi mới đặt SL mới. Nếu đặt SL mới thất bại cả 3 lần $\rightarrow$ vị thế mất sạch SL bảo vệ mà không khôi phục SL cũ cũng không Panic Close!<br>🔴 **[P0] `NEW-78` / `EXEC-04`:** **Hoàn toàn không đặt lệnh Algo Take Profit** lên sàn (dòng 424-442 chỉ in `warn!`), dù đã viết hàm `extract_tp_price()`.<br>🟠 `NEW-79`: Fallback dòng 370 gọi `cancel_all_algo_open_orders` quét sạch mọi lệnh Algo của symbol. | — |
| **`L7.5`** | **Lưu & Đồng bộ `algo_id` / `sl_price` (`active_algo_orders`)**: Lưu vào SQLite, tự nạp lại khi khởi tạo `OrderExecutor`, hoặc gọi REST `current_all_algo_open_orders` khi RAM trống. | [order_executor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/order_executor.rs#L65-L199) | 🟢 **85%** | `TODO-AUDIT-NEW-82` `[x]` | Cần mở rộng để lưu được cả cặp `(sl_algo_id, tp_algo_id)` cho mỗi symbol. |
| **`L7.6`** | **Quản lý trạng thái `BinanceLiveExecutionEngine` & Ghép mảnh lệnh đóng**: Bảo toàn `initial_sl_price`, `current_tp_price`, `opening_playbook_tag`; ghép 2 mảnh `PositionUpdate(0)` + `OrderTradeUpdate(FILLED)` thành `PaperTradeRecord`. | [live_engine.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/live_engine.rs#L60-L355) | 🔴 **55%** | 🟢 Chặng 3C `[x]`, `NEW-14` `[x]`, `NEW-74` `[x]`.<br>🔴 **[P0] `TODO-AUDIT-NEW-76` (Deadlock `is_submitting_order`):** Mọi `execute_action` (kể cả `UpdateTradeSlTp`) đều bật `is_submitting_order = true` (dòng 159), nhưng `UpdateTradeSlTp` không sinh ra `PositionUpdate`/`OrderTradeUpdate` $\rightarrow$ **kẹt `true` vĩnh viễn**, khóa chết mọi lệnh sau đó!<br>🔴 **[P0] `NEW-06` / `NEW-73` / `NEW-120`:** Dòng 193 gán `pos.current_sl_price = *new_sl_price` **trước** khi `tokio::spawn` gửi lệnh lên sàn (optimistic desync).<br>🔴 **[P0] `NEW-83`:** `get_equity()` (dòng 231) dùng chung `wallet_balance` ví tổng và kẹp `.max(allocated_capital)`.<br>🟠 `NEW-75`: Hardcode `live_entry_bar: 0`, `bars_held: 0`, `mfe_pct: 0.0`, `mae_pct: 0.0`. | — |

---

## PHẦN II: GIẢI PHẪU TOÀN BỘ MODELS & DATABASE ("TA ĐANG LƯU GÌ?")

### 1. Bảng SQLite Database (`SqliteStore` — [sqlite_impl.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/sqlite_impl.rs))

| Tên Bảng | Khóa Chính (`PRIMARY KEY`) | Các Cột Hiện Có | Đang Lưu Gì & Vấn Đề Cần Thảo Luận |
| :--- | :--- | :--- | :--- |
| **`candles_1m`** | `(symbol, open_time)` | `symbol`, `open_time`, `open`, `high`, `low`, `close`, `volume`, `quote_volume`, `taker_buy_volume`, `trade_count` | Lưu nến 1m lịch sử + real-time. **Thiếu:** `broker_id` (để phân biệt Binance vs cTrader), `spread_close`, `spread_max` (cho Forex). |
| **`optimized_params`** | `(symbol, strategy_id)` | `symbol`, `strategy_id`, `dna` (JSON `Vec<f64>`), `mapping` (JSON), `fitness` (`f64`), `stats` (JSON `HashMap`), `updated_at` (`i64`) | Lưu bộ DNA Champion mới nhất. **Thừa:** cột `mapping` (luôn là `{}`). **Thiếu:** `broker_id`, lịch sử các thế hệ DNA hoặc biến đếm `consecutive_wfe_rejections`. |
| **`trade_history`** | `order_id` | `order_id`, `symbol`, `side`, `price`, `qty`, `timestamp` | Chỉ được ghi khi `OrderExecutor` khớp lệnh Market trên Live. **Thiếu nặng:** `realized_pnl`, `commission`, `playbook_tag`, `exit_reason`, `entry_price`, B-Tree Index `(symbol, timestamp)`. PaperTrader hiện **không lưu** vào bảng này. |
| **`active_algo_orders`** | `symbol` | `symbol`, `algo_id`, `sl_price`, `updated_at` | Lưu lệnh Algo Stop Loss trên Binance để phục hồi sau khi bot restart. **Vấn đề:** Khóa chính là `symbol` nên chỉ lưu được 1 lệnh Algo/symbol (nếu đặt thêm Algo Take Profit sẽ không có chỗ lưu `tp_algo_id` và `tp_price`). |
| *(Chưa có)* **`active_positions`** | `symbol` | *(Đề xuất)* `symbol`, `position_amt`, `entry_price`, `entry_timestamp`, `initial_sl_price`, `current_sl_price`, `current_tp_price`, `opening_playbook_tag`, `highest_favorable_price`, `peak_timestamp` | Hiện tại toàn bộ metadata vị thế (`initial_sl_price`, `opening_playbook_tag`, `highest_favorable_price`, `entry_timestamp`) chỉ nằm trong RAM (`LivePositionState`). Nếu bot restart giữa lệnh, nó phải gán mặc định `"TREND_PB"` và mất đỉnh lịch sử! |

---

### 2. Các Structs & State Trong RAM

```mermaid
classDiagram
    class AssetActor {
        +String symbol
        +String strategy_id
        +AssetState state
        +Asset asset
        +EngineConfig config
        +HeliosConfigV3 helios_config
        +Option~OptimizedDna~ pending_dna
        +EngineCooldownGuard cooldown_guard
        +usize processed_candles_count
        +Option~LivePositionState~ previous_position
        +Option~PaperTradeRecord~ last_closed_trade_for_bridge
        +Box~dyn ExecutionEngine~ execution_engine
    }

    class Asset {
        +String symbol
        +VecDeque~Candle~ ohlcv
        +HashMap indicators [DEAD FIELD]
        +usize max_capacity
    }

    class Candle {
        +String symbol
        +i64 timestamp
        +f64 open, high, low, close, volume
        +CandleExtras extras
    }

    class LivePositionState {
        +String symbol
        +f64 position_amt
        +f64 entry_price
        +i64 entry_timestamp
        +usize live_entry_bar
        +Option~f64~ initial_sl_price
        +Option~f64~ current_sl_price
        +Option~f64~ current_tp_price
        +Option~String~ opening_playbook_tag
        +f64 highest_favorable_price
        +i64 peak_timestamp
    }

    class PaperTrader {
        +f64 equity, initial_equity, leverage
        +PositionType position_type
        +f64 entry_price, position_size
        +f64 commission_rate, entry_commission
        +Option~f64~ initial_sl_price, current_sl_price, current_tp_price
        +i64 entry_timestamp, peak_timestamp
        +usize entry_bar_index
        +Option~String~ opening_playbook_tag
        +f64 highest_price_seen, lowest_price_seen
        +Vec~PaperTradeRecord~ closed_trades
        +Option~PaperTradeRecord~ last_closed_trade
    }

    class BinanceLiveExecutionEngine {
        +ExecutionCore core
        +Arc~OrderExecutor~ executor
        +AccountState account_state
        +PositionState position_state [REDUNDANT]
        +Option~LivePositionState~ live_position
        +bool is_submitting_order
        +Option~PaperTradeRecord~ recently_closed_trade
        +Option~LivePositionState~ last_closed_pos_snapshot
        +Option~Tuple~ pending_closed_fill
        +Option~String~ pending_playbook_tag
        +Option~f64~ pending_initial_sl, pending_initial_tp
    }

    AssetActor *-- Asset
    Asset *-- Candle
    AssetActor --> LivePositionState
    AssetActor *-- PaperTrader : via PaperExecutionEngine
    AssetActor *-- BinanceLiveExecutionEngine : via ExecutionEngine
```

**Các điểm bất hợp lý / dư thừa trong Models RAM cần lưu ý khi thảo luận:**
1. **Trùng lặp trạng thái vị thế (3 nơi lưu cùng 1 thứ):**
   - `PositionState` ([account_state.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/account_state.rs#L12-L19)) chỉ lưu 6 trường thô từ sàn.
   - `LivePositionState` ([asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L21-L36)) lưu 11 trường đầy đủ cho Strategy.
   - `PaperTrader` ([paper_trader.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs#L66-L91)) lại tự lưu rời rạc 12 trường (`entry_price`, `position_size`, `initial_sl_price`, `current_sl_price`...) rồi `PaperExecutionEngine` phải copy qua lại sang `LivePositionState` sau mỗi action!
2. **Các Struct / Field chết (Dead Models):**
   - `Asset.indicators: HashMap<String, Arc<Vec<f64>>>` ([models.rs#L133](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs#L133)) — luôn rỗng 100%, không ai dùng.
   - `TradeAction`, `TradeSignal`, `EventBus.trade_tx`, `AssetActor._trade_tx` ([models.rs#L73-L87](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs#L73-L87)) — hoàn toàn không dùng vì bot đã chuyển sang dùng `ferro_trade::broker::actions::Action`.
   - `LiveInitContext`, `LiveTickContext` ([optimizer/context.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/context.rs)) — không ai dùng.
   - `AssetState` ([models.rs#L91-L97](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs#L91-L97)) có `Optimizing` và `Observing` nhưng `AssetActor` chưa bao giờ chuyển sang 2 trạng thái này.

---

## PHẦN III: 5 LUỒNG BUSINESS LOGIC CỐT LÕI ĐANG CHẠY RA SAO?

### Luồng 1: Khởi Động & Đồng Bộ Dữ Liệu (Startup & Sync Flow)
```mermaid
sequenceDiagram
    participant Main as main.rs / Runner
    participant Sync as InitialSync (REST)
    participant DB as SqliteStore
    participant WS as WsManager
    participant Acc as AccountManager
    participant Actor as AssetActor

    Main->>DB: 1. Mở SQLite (candles_1m, optimized_params, trade_history, active_algo_orders)
    Main->>Sync: 2. ensure_history(33 ngày) [Backward Sync]
    Sync->>DB: Đếm count_candles() -> Kéo lùi từng 1000 nến nếu thiếu
    Main->>Sync: 3. fill_gap() [Forward Sync từ latest_candle -> now]
    Main->>Sync: 4. fetch_market_filter() (/fapi/v1/exchangeInfo)
    Main->>WS: 5. start_market_data_stream() + start_user_data_stream() + start_trade_api_stream()
    Main->>Acc: 6. initialize_account(ISOLATED, 20x) + fetch_leverage_brackets()
    Note over Acc: 🚨 BUG P0: Đang gọi Clean Slate hủy lệnh & bán tháo vị thế mở!
    Main->>Actor: 7. Actor::run() -> sync_history() nạp 30 ngày nến từ DB vào Asset (RAM)
    Actor->>DB: 8. load_best_params() -> apply_dna() -> Chuyển sang AssetState::Trading
```

### Luồng 2: Vòng Lặp Nến 1m & Đánh Giá Chiến Lược (`on_new_candle` $\to$ `HeliosBridge`)
```mermaid
sequenceDiagram
    participant Feed as WS / sync_data_rx
    participant Actor as AssetActor
    participant Exec as ExecutionEngine (Paper/Live)
    participant Bridge as HeliosBridge
    participant Strat as HeliosStrategyV3

    Feed->>Actor: 1. Nhận (Candle 1m mới đóng, is_historical)
    Actor->>Actor: 2. asset.push_candle() + processed_candles_count += 1
    Actor->>Actor: 3. Nếu !is_historical -> Lưu nến xuống SQLite
    Actor->>Exec: 4. Rút cạn account_rx.try_recv() -> on_account_event()
    Actor->>Actor: 5. Cắt rolling_buffer = full_buffer[slice_start..] (bảo toàn live_entry_bar)
    Actor->>Exec: 6. on_candle_ctx(candle, current_bar_idx)
    Note over Exec: Paper: Quét High/Low khớp SL/TP Pessimistic<br/>Live: Chỉ update_peak() High Watermark O(1)
    Actor->>Actor: 7. sync_and_handle_closed_positions() (Nếu vừa đóng lệnh -> cập nhật Cooldown & nạp pending_dna)
    Actor->>Bridge: 8. evaluate_live_tick(rolling_buffer, current_position, current_equity, last_closed_trade)
    Note over Bridge: 🚨 NÚT THẮT: Dựng lại Polars DF + Resample 9 khung + strategy.init() trên 43,200 nến!
    Bridge->>Strat: 9. Tiêm Trade (initial_sl bất biến, current_sl, tp, peak) vào TickContext -> gọi strategy.next()
    Strat-->>Bridge: 10. Trả về Vec<Action> (Buy / Sell / ClosePosition / UpdateTradeSlTp)
    Bridge-->>Actor: 11. Kiểm tra 2 chốt chặn: No Same-Bar Re-entry & EngineCooldownGuard
    Actor->>Exec: 12. execute_action_ctx(valid_action) + Xuất thẻ Telemetry
    Actor->>Actor: 13. Rút lại account_rx + sync_and_handle_closed_positions()
```

### Luồng 3: Thực Thi Lệnh & Dời Trailing SL (Paper vs. Binance Live)
- **Trên `PaperExecutionEngine` (`PaperTrader`):**
  1. `Action::Buy / Sell`: Nếu đang có vị thế ngược chiều $\to$ đóng vị thế cũ trước $\to$ trừ phí mở lệnh `equity -= trade_value * fee` $\to$ lưu `initial_sl_price`, `current_sl_price`, `current_tp_price`. *(Thiếu: chưa qua `MarketFilter` làm tròn `step_size` hay check `min_notional`, chưa chặn `equity <= 0`)*.
  2. `Action::UpdateTradeSlTp`: Đi qua **Monotonic Ratchet Guard** (cấm lùi SL) & **Naked Position Guard** (cấm xóa SL về `None`) $\to$ cập nhật `current_sl_price`, giữ nguyên `initial_sl_price`.
  3. Mỗi nến mới `on_candle`: Cập nhật `highest_price_seen` / `lowest_price_seen` $\to$ kiểm tra chạm SL/TP (nếu chạm cả hai trong 1 nến $\to$ ưu tiên khớp SL 1:1 với `ferro_trade`; nếu Open nhảy gap qua SL $\to$ khớp tại giá Open). *(Thiếu: chưa quét giá thanh lý Liquidation MMR)*.
- **Trên `BinanceLiveExecutionEngine` (`OrderExecutor`):**
  1. Lưu `pending_playbook_tag`, `pending_initial_sl`, `pending_initial_tp` $\to$ bật `is_submitting_order = true` $\to$ `tokio::spawn` gọi `OrderExecutor::execute_action`. *(Lỗi P0: truyền `available_balance` của cả ví tổng làm `usable_capital`; bật `is_submitting_order = true` cho cả `UpdateTradeSlTp` gây deadlock!)*.
  2. Với `Buy / Sell`: Gửi lệnh Market qua **WebSocket Trade API** (`ws.new_order`) $\to$ ghi `trade_history` $\to$ đặt ngay lệnh Algo `STOP_MARKET` (`MarkPrice`, `closePosition=true`) với 7 lần retry exponential backoff (tự gỡ lỗi trùng `-4061`); nếu cả 7 lần thất bại $\to$ kích hoạt **Emergency Panic Close** đóng vị thế ngay lập tức qua WS (fallback REST). *(Lỗi P0: hoàn toàn bỏ qua `pending_initial_tp`, chưa đặt lệnh Algo Take Profit lên sàn!)*.
  3. Với `UpdateTradeSlTp`: Kiểm tra `evaluate_ratchet_sl` $\to$ **hủy Algo SL cũ trước** (`ws.cancel_algo_order`) $\to$ retry 3 lần đặt Algo SL mới (`ws.new_algo_order`) $\to$ lưu `(algo_id, sl_price)` mới vào RAM & SQLite. *(Lỗi P0: nếu 3 lần đặt mới thất bại sau khi đã hủy SL cũ $\to$ vị thế bị Naked không khôi phục, không Panic Close!)*.

### Luồng 4: Đóng Lệnh, Ghép Mảnh Sự Kiện & Hạch Toán (`Unified Lifecycle Sentinel`)
- **Trên Paper:** `close_position()` tạo ngay `PaperTradeRecord` đẩy vào `last_closed_trade` và `closed_trades`.
- **Trên Live:** Sàn Binance gửi 2 sự kiện WS bất đồng bộ (không cố định thứ tự):
  - Mảnh 1: `AccountEvent::PositionUpdate { position_amt: 0.0 }` $\to$ `LiveEngine` cất `live_position` cũ vào `last_closed_pos_snapshot`.
  - Mảnh 2: `AccountEvent::OrderTradeUpdate { order_status: "FILLED", avg_price, realized_pnl, order_type }` $\to$ `LiveEngine` lưu vào `pending_closed_fill`.
  - Khi đủ cả 2 mảnh $\to$ `try_assemble_closed_trade()` ghép lại thành `PaperTradeRecord` hoàn chỉnh.
- **`AssetActor::sync_and_handle_closed_positions()`:**
  - Rút `take_last_closed_trade()` từ Engine $\to$ cất vào `last_closed_trade_for_bridge` (để nến tới bơm vào `TickContext` cho Helios biết lệnh vừa đóng).
  - Phân loại kết quả: **Thắng ròng (`net_pnl > 0`)** $\to$ reset streak thua về 0; **Hòa vốn thực (`is_true_break_even` trong biên độ ma sát phí)** $\to$ giữ nguyên streak, phạt nhẹ; **Thua cấu trúc / Hard SL** $\to$ tăng `consecutive_losses` + tính phạt lũy tiến $1\times, 2\times, 4\times$ (nếu `enable_re_entry_cooldown = true`).
  - Nếu có `pending_dna` đang xếp hàng chờ $\to$ nạp ngay lập tức (`apply_dna`) khi vị thế đã về Flat.

### Luồng 5: Chu Kỳ GA Re-Optimizer, Smart Seeding 0.5%, WFE Gate & Hot-Swap
```mermaid
flowchart TD
    Timer["Định kỳ N phút (4h)"] --> Fetch["Lấy 30–40 ngày nến từ SQLite"]
    Fetch --> Split["Tách In-Sample Train & OOS Validation (3 ngày = 4320 nến)"]
    Split --> Clean["Xóa file prospector_db đệm cũ"]
    Clean --> Seed["Tiêm 1 Champion Rank 1 kỳ trước vào Gen 0 (0.5%) + 99.5% LHS mới"]
    Seed --> RunGA["Chạy Prospector GA trên spawn_blocking (Fitness 2 pha bão hòa mũ)"]
    RunGA --> TopK["Lọc Top-K (K=5) ứng viên có DnaKey khác biệt"]
    TopK --> Waterfall{"Duyệt Waterfall qua WFE Gate OOS:<br/>Trades >= 1, Return >= 0%, MaxDD <= 15%"}
    Waterfall -- "Có ứng viên PASS" --> Deploy["Lưu SQLite + Bắn qua watch::channel (dna_tx)"]
    Waterfall -- "Tất cả REJECT & DB trống" --> ColdStart["Cold-Start Fallback: Lấy Rank 1 In-Sample"]
    Waterfall -- "Tất cả REJECT & DB đã có DNA" --> KeepOld["Giữ nguyên DNA cũ (Flat Defense)"]
    Deploy --> ActorCheck{"AssetActor đang mở vị thế?"}
    ActorCheck -- "Đang mở lệnh" --> Pending["Cất vào pending_dna (Chờ đóng lệnh mới nạp)"]
    ActorCheck -- "Đang Flat" --> Apply["Gọi apply_dna() cập nhật nóng ngay lập tức"]
```

---

## PHẦN IV: KẾ HOẠCH DỌN DẸP & TÁI CẤU TRÚC TÀI LIỆU THEO CHUẨN SDD

Áp dụng bộ 3 skills **`/doc-audit` $\to$ `/doc-diagram` $\to$ `/spec-crafter`** để quy hoạch lại `trading_bot/docs/`:

1. **Bước 1 (`/doc-audit`):** Kiểm toán toàn bộ các file trong `docs/engine/`, `docs/debugs/` và `docs/archive/`:
   - Chắt lọc mọi quy tắc bất biến & kiến trúc còn đúng (🟢 `VALID`) và lý do quyết định kỹ thuật (📘 `ADR`).
   - Những đề xuất tính năng chưa làm (🧭 `FUTURE BEACON`) gom vào backlog tính năng chuẩn.
   - Sau khi đã rút hết tri thức tinh túy sang cấu trúc mới và bạn xác nhận, xóa bỏ hoàn toàn thư mục `docs/archive/` cũ rườm rà.
2. **Bước 2 (`/doc-diagram`):** Dựng bộ **Tài liệu Kiến trúc Sống Tầng 1 (`trading_bot/docs/architecture/`)**:
   - `overview.md` (Bản đồ module, Data Models & 5 Luồng Logic chuẩn 1:1 Code-as-Truth).
   - `invariants.md` (Các luật sinh tồn bất biến: Zero Naked SL, Monotonic Ratchet, Isolated Capital, Zero File-Collision...).
   - `glossary.md` (Từ điển thuật ngữ chuẩn hóa giữa Crypto & Forex Multi-Broker).
3. **Bước 3 (`/spec-crafter`):** Khi bắt đầu sửa/cải tổ từng cụm tính năng của `bot_engine`, tạo hồ sơ cô lập tại `trading_bot/docs/features/NNN-<slug>/` (`spec.md`, `design.md`, `tasks.md`).

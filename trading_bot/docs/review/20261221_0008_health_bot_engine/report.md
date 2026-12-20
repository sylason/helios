# Báo Cáo Khám Sức Khỏe Codebase — `bot_engine`

- **Thời điểm quét:** `2026-12-21 00:08`
- **Phạm vi:** Toàn bộ 45 file `.rs` trong `trading_bot/bot_engine/src/` (`lib.rs`, `main.rs`, `error/`, `interface/`, `strategy_runner/`, `models/`, `controller/`, `data_engine/`, `execution/`, `optimizer/`, `telemetry/`) và đối chiếu caller liên quan trong `examples/` và `ferro_trade/`.
- **Tài liệu neo đã đối chiếu:** `GEMINI.md` (chưa có thư mục `docs/architecture/` chuẩn).
- **Bằng chứng log:** `Không dùng (Code-as-Truth mặc định)`.
- **Trạng thái sửa code:** `Read-Only` (không sửa source code, không đọc `docs/archive/`).

## 1. Tóm Tắt Điều Hành

| Nhóm bất cập | Số lỗi | Mức cao nhất | Tóm tắt 1 câu |
| :--- | :---: | :---: | :--- |
| Thừa | 19 | `P1` | Nhiều module đã viết xong nhưng bị cô lập (`DbWorkerHandle`, `MemoryGuard`, `PriorityOptQueue`, `OptimizerScheduler`), trùng cây module `lib.rs`/`main.rs` và nhiều code chết. |
| Thiếu | 19 | `P0` | Thiếu xử lý `Lagged`/`Closed` ở `AccountEvent`, thiếu `await` thanh lý khi tắt, thiếu transaction migration, thiếu retry 429/418, bỏ qua `listenKeyExpired`/`MARGIN_CALL`, thiếu `active_positions` SQLite và `server_time_offset_ms`. |
| Sai logic & nghiệp vụ | 23 | `P0` | Tồn tại hàng loạt lỗi `P0` trực tiếp đụng tới vốn thật, số dư (`b.cw`), nhận nhầm fill mở lệnh, xóa TP ở Paper, Cold Start vẫn trade khi rớt WFE, lưu nến 1m chưa đóng và bịa nến `0.0`. |
| Sai trách nhiệm | 8 | `P1` | `AssetActor` là God struct (1,192 dòng), trait `ExecutionEngine` trộn Live + Paper + HTML, `visual_report.rs` nằm trong runtime, nhiều nơi gọi `SqliteStore` sync trực tiếp trên luồng async. |
| Cấu trúc / Công cụ sai bản chất | 10 | `P0` | Toàn runtime bypass `DbWorkerHandle`, `WsManager` mở 1 kết nối WS/cặp, `OrderExecutor` tách 4 lock riêng, `AssetActor` clone 43,200 nến lặp lại, `HeliosBridge` rebuild cache mỗi nến 1m. |
| Chồng chéo / Phanh-Ga & Vá víu | 9 | `P0` | Nhánh conflict `-4130` hủy SL cũ trước khi đặt mới, trùng 2 FSM (`AssetState` vs `AssetLifecycleState`), 3 struct Position, 3 cơ chế giới hạn thread và trùng tiền kiểm lệch tham số. |
| Dùng chung biến/ngưỡng sai chỗ | 8 | `P0` | `live_engine` và `executor` giữ 2 bản `AssetSpec` lệch nhau, 3 chuẩn epsilon SL/TP khác nhau, cứng `15.0%` OOS DD và nhiều magic number rải rác. |
| Loạn tên & đặt tên sai bản chất | 10 | `P1` | Trùng tên `WeightMonitor`, dùng `PaperTradeRecord` cho lệnh Live, gán `"TREND_PB"` cho vị thế adopt, gọi `b.cw` là `available_balance`, comment và field (`fitness` = `return_pct`) lệch hành vi thật. |

*(Tổng hợp sau khi khử trùng các mục giao nhau giữa 4 cụm module: **106 phát hiện** có trích dẫn file/dòng thật, trong đó **18 mục `P0`**, **43 mục `P1`**, **45 mục `P2`**.)*

## 2. Drift Check So Với `GEMINI.md`

- **[Lệch — `P0`]** **Zero Naked SL Gap & Atomic SL Replacement (`GEMINI.md` mục 4):** Nhánh xử lý xung đột Algo `-4130/-4061/-4118` tại `execution/order_executor.rs:997-1012` hủy SL cũ trước khi đặt mới (và fallback xóa luôn TP).
- **[Lệch — `P0`]** **Bảo toàn vốn tối thượng & số dư thật (`GEMINI.md` mục 6.4):** `ws_manager.rs:556` gán `b.cw` (Cross Wallet Balance) làm `available_balance`; `live_engine.rs:162-168, 540-546` quay về dùng `allocated_capital` khi số dư sàn bằng `0.0`.
- **[Lệch — `P0`]** **Do No Harm Gate OOS (`GEMINI.md` mục 6.3):** `prospector_runner.rs:565, 737-779` vẫn triển khai Candidate #1 làm `Active` ở Cold Start khi trượt WFE (không kiểm cả `trades > 0 && ret > 0.0`); `main.rs:112` chạy với `DEFAULT_VALIDATION_SPAN_BARS = 0` (tắt hẳn WFE).
- **[Lệch — `P1`]** **Single Shared WsManager & O(1) Routing (`GEMINI.md` mục 4):** `execution/ws_manager.rs:155-299` vẫn mở 1 kết nối TCP/TLS riêng cho từng `(symbol, timeframe)`.
- **[Lệch — `P1`]** **Asset Lifecycle, Compounding & Adopt-Protect Persistence (`GEMINI.md` mục 4, 6.14):** `execution/live_engine.rs:30-61` và `order_executor.rs:76-94` chưa nối `active_positions` và `asset_capital_ledger` trong SQLite; Base Floor chỉ tồn tại trong RAM.
- **[Lệch — `P1`]** **Khớp 1:1 Backtest ↔ Paper ↔ Live (`GEMINI.md` mục 6.4, 6.16):** `paper_trader.rs:1048` xóa TP khi `new_tp_price` là `None` (ngược Live); `paper_trader.rs:852-881` và `order_executor.rs:1207-1234` âm thầm khớp `limit`/`stop` thành Market và bỏ qua `portion`.
- **[Lệch — `P1`]** **Loại bỏ phụ thuộc cứng & tài liệu `bot_engine` (`GEMINI.md` mục 3, 4):** `controller/asset_actor.rs:106` còn giữ bản sao `HeliosConfigV3`; `prospector_runner.rs:535` gọi cứng `HeliosConfigV3::parameter_defs()`; `interface/mod.rs` và `strategy_runner/mod.rs` rỗng 0 byte.
- **[Lệch — `P2`]** **Đặt tag `TREND_PB` mặc định (`GEMINI.md` mục 6.6):** `live_engine.rs:574, 619` gán cứng `"TREND_PB"` cho vị thế Live adopt thiếu tag, làm méo thống kê đa scanner.
- **[Khớp]** `models/asset_spec.rs` đã có `AssetSpec` hợp nhất, `trading_leverage: f64` và `prepare_entry_order`; không có `Entry Cooldown` đóng băng mù trong `bot_engine`; không còn xóa sạch vị thế kiểu Clean Slate cũ khi startup.

## 3. Chi Tiết Phát Hiện Theo 8 Nhóm

### Thừa
- **`[P1]` Nhân đôi cây module `lib.rs` / `main.rs`** (`lib.rs:1-9`, `main.rs:1-9`): `main.rs` khai báo lại toàn bộ `pub mod` thay vì import từ `bot_engine::*` — **Hậu quả:** biên dịch lặp 2 lần và tạo 2 bộ kiểu Rust khác nhau giữa lib và binary.
- **`[P1]` `execution/rate_limit_monitor.rs`** (`execution/rate_limit_monitor.rs:1-138`, `execution/mod.rs:3`): toàn bộ module là code chết không nơi nào import — **Hậu quả:** trùng tên và gây nhầm với `models/weight_monitor.rs` đang chạy thật.
- **`[P1]` Cụm `PriorityOptQueue` / `OptimizerScheduler` bị cô lập** (`optimizer/opt_queue.rs:228-581`, `optimizer/scheduler.rs:53-222`): viết đầy đủ nhưng 0 caller trong `main.rs` hay `AssetActor` — **Hậu quả:** `main.rs` vẫn dùng vòng `tokio::spawn` trần, tự tạo Rayon pool mới mỗi chu kỳ.
- **`[P1]` `DbWorkerHandle` & `MemoryGuard` chưa được đấu nối** (`data_engine/db_worker.rs:99-313`, `telemetry/memory_guard.rs:67-177`): 0 caller trong production (`src/` và `examples/`) — **Hậu quả:** kiến trúc ghi DB bất đồng bộ và bảo vệ RAM hoàn toàn nằm trên giấy.
- **`[P1]` Cột `taker_buy_quote_vol` & `spread_avg` chết** (`data_engine/sqlite_impl.rs:148-149, 321-328`): migration v2 drop cả bảng `candles_1m` để thêm 2 cột nhưng SQL đọc/ghi (`sqlite_impl.rs:19-20`) bỏ quên — **Hậu quả:** luôn `NULL` dù đã mất dữ liệu migrate.
- **`[P2]` Module placeholder rỗng** (`interface/mod.rs`, `strategy_runner/mod.rs`): 0 byte nhưng vẫn `pub mod`.
- **`[P2]` Đường ống tín hiệu chết** (`models/models.rs:83-97`, `models/bus.rs:11,24-34`, `controller/asset_actor.rs:85,286-290`, `main.rs:85,87`): `TradeAction`, `TradeSignal`, `trade_tx` không có người tiêu thụ.
- **`[P2]` Field/struct/variant mồ côi trong `models/`** (`models/models.rs:20-25, 103, 179`, `models/asset_spec.rs:7-58`, `models/account_state.rs:73-77`, `models/config.rs:114-120, 127-128`): `CandleMicrostructureExt`, `AssetState::Optimizing`, `Asset.indicators`, `ExchangeAccountInfo`/`RateLimitProfile`, `can_open_position`, `ExecutionMode` (chỉ `examples/` dùng), `opt_num_threads` (deprecated).
- **`[P2]` `optimizer/context.rs`** (`optimizer/context.rs:1-26`): `LiveInitContext`/`LiveTickContext` 0 caller toàn repo.
- **`[P2]` Method & helper bỏ quên ở `data_engine/`** (`binance_stream.rs:69-72, 76-130, 133-267`, `binance_rest.rs:248, 284-291`, `sqlite_impl.rs:630,701,838,885,946,964,991,1042,1094,1164`): `parse_ws_taker_buy_quote_vol`, `MarkPriceTick`, `start_kline_stream`, `server_time_offset_ms`, các hàm CRUD mới chỉ có test/worker gọi.
- **`[P2]` Error enum song song không dùng** (`error/mod.rs:23-47`, `data_engine/error.rs:5-32`, `execution/error.rs:6-55`, `optimizer/error.rs:5-23`): các tầng đều ném `BotError::Internal(String)` hoặc `String` thô thay vì error enum riêng.
- **`[P2]` Method chết/wrapper thừa ở `controller/`** (`controller/asset_actor.rs:267-314, 435, 449-487, 653-701`): `with_max_mem_candles` 0 caller, lặp `set_telemetry_enabled(true)`, copy-paste logic DNA hot-swap giữa `run()` và `check_and_update_dna`.
- **`[P2]` Method/wrapper thừa ở `optimizer/`** (`helios_bridge.rs:24-134, 568-601`, `prospector_runner.rs:98-118, 158-342, 412, 428-442, 505-517, 830-863, 1037-1062`): `analyze()` 0 caller, 16 wrapper mỏng, `deduplicate_top_k` 0 caller, `prospector_db_path` thao tác ổ cứng vô ích vì `BacklogStorage` chạy 100% RAM.
- **`[P2]` `.unwrap()` thừa và rác nhỏ** (`paper_trader.rs:137-148, 797-798, 820, 827`, `ws_manager.rs:306`, `order_executor.rs:55,62`, `main.rs:129,191`): helper test nằm ngoài `#[cfg(test)]`, `#[allow(dead_code)]` lỗi thời, clone `_weight_monitor` và `account_tx` lặp.
- **`[P2]` Trùng helper test `TempDbFile`** (`sqlite_impl.rs:1254-1283`, `db_worker.rs:467-497`).
- **`[P2]` Lặp directive lọc log** (`telemetry/logging.rs:52,61,72,78,89,99`).

### Thiếu
- **`[P0]` Nuốt `Lagged`/`Closed` của `AccountEvent`** (`controller/asset_actor.rs:515-520, 761-763, 909-911`): dùng `Ok(acc_evt)` thay vì match `RecvError` — **Hậu quả:** mất im lặng báo khớp lệnh, cập nhật vị thế hoặc từ chối SL.
- **`[P0]` Tắt máy ngủ mù 1 giây** (`main.rs:237-242`): Ctrl+C gửi `PanicCloseAll` rồi `sleep(1s)` không `await actor_handle` — **Hậu quả:** thoát process giữa chừng khi sàn chưa đóng xong, để lại vị thế sống mồ côi.
- **`[P0]` Không lưu `active_positions` vào SQLite** (`execution/live_engine.rs:30-61`, `execution/order_executor.rs:76-94`): restart mất `initial_sl_price`, tag scanner, mốc vào lệnh, đỉnh lãi và lãi kép `allocated_capital`.
- **`[P0]` Thiếu đồng bộ `server_time_offset_ms` ở tầng thực thi** (`execution/*`, `data_engine/binance_rest.rs:248`): toàn bộ watchdog/timestamp dựa vào đồng hồ local — **Hậu quả:** sai lệch mốc thời gian nếu máy lệch giờ với sàn.
- **`[P0]` Thiếu heartbeat watchdog trên User Data Stream & Trade API WS** (`execution/ws_manager.rs:384-412, 473-541`): socket nửa mở có thể treo tới 30 phút không phát hiện.
- **`[P0]` Nuốt sự kiện sống còn của User Data Stream** (`execution/ws_manager.rs:613`): nhánh `_ => {}` bỏ qua `listenKeyExpired`, `MARGIN_CALL`, `ACCOUNT_CONFIG_UPDATE`.
- **`[P0]` `migrate_schema_v2` không bọc transaction** (`data_engine/sqlite_impl.rs:314-336`): lỗi/mất điện giữa `DROP TABLE`, `CREATE TABLE` và `user_version = 2` làm hỏng cấu trúc DB.
- **`[P0]` Thiếu retry/backoff 429/418 và mất update weight khi lỗi** (`data_engine/binance_rest.rs:332-345, 423-436, 473-476`): dễ bị ban IP khi chạm ngưỡng rate limit.
- **`[P0]` Smart Seeding không validate DNA** (`optimizer/prospector_runner.rs:185-191, 528-531`): không kiểm chiều dài, `NaN`/`Inf` hay biên `min..max` trước khi nạp seed; lỗi DB bị nuốt thành `None`.
- **`[P1]` Fail-open & thiếu kiểm API key lúc startup** (`main.rs:42, 167-169`, `account_manager.rs:648-653`): rỗng key không chặn sớm; lỗi `initialize_account` hay `can_trade == false` chỉ log và vẫn chạy live.
- **`[P1]` Thiếu gọi `.validate()` và thiếu check `NaN`/`spread`** (`models/config.rs:262-297, 384-404`): `EngineConfig::validate()` chỉ chạy trong unit test và không kiểm `spread`, `NaN`.
- **`[P1]` Thiếu guard trong `AssetSpec`** (`models/asset_spec.rs:326-346, 354-399, 588-614`): `prepare_entry_order` chưa chặn `leverage > max_leverage`; `validate_order`/`notional_to_broker_qty` bỏ sót `is_exchange_synced`/`status`/`max_qty`.
- **`[P1]` Không thoát được trạng thái `Observing` thiếu vốn** (`controller/asset_actor.rs:759, 791-806, 850-856, 903-905`): cờ `is_insufficient_budget_halted` bật lên là khóa chết vĩnh viễn, không kiểm tra phục hồi khi vốn tăng hoặc giá giảm.
- **`[P1]` Thiếu `is_finite()` / tràn số / `.unwrap()` thời gian** (`models/weight_monitor.rs:31,45,66-74`, `models/models.rs:57-62,201-213`, `controller/asset_actor.rs:55-67`, `binance_rest.rs:38-42`, `binance_stream.rs:44-58`).
- **`[P1]` Thiếu nối `AssetSpec` & metadata DNA ở `ProspectorRunner`** (`prospector_runner.rs:414-424, 544, 719-729, 757-773`, `main.rs:112`): không chạy `run_with_abort`, không timeout, không `MemoryHealthState`, `market_ctx` là `None` (`spread = 0.0`), lưu `dna_signature: None`.
- **`[P1]` Thiếu xử lý đóng/giữ weight ở `ws_manager` & `order_executor` & `account_manager`** (`ws_manager.rs:180-205, 403-421`, `order_executor.rs:293,509,577,747,1320-1329`, `account_manager.rs:374,599,842`): gap-fill chạy trước khi subscribe tạo kẽ hở nến; không cập nhật header weight; không ghi `trade_history` cho lệnh SL/TP sàn tự khớp; `cum_maintenance_amount` cứng `0.0`.
- **`[P1]` Thiếu tính năng mô phỏng chuẩn ở `PaperTrader` & MMR toàn tầng `execution/`** (`paper_trader.rs:83,290,597,646`): thiếu funding, slippage khớp lệnh, kiểm tra thanh lý/MMR và tách `maker_fee`/`taker_fee`.
- **`[P1]` Thiếu `PRAGMA foreign_keys = ON`, rotation log và sanitize path** (`sqlite_impl.rs:354-379`, `telemetry/logging.rs:115,123,153-166`).
- **`[P2]` Guard phụ ở `visual_report.rs`, `order_executor.rs`, `memory_guard.rs`, `config.rs`** (`visual_report.rs:154-181,290-291,654-701,856`, `order_executor.rs:76-94,1252-1276`, `memory_guard.rs:50-64`, `config.rs:122-129,241-247,445-463`): thiếu `html_escape`, JSON không lọc `NaN`, thiếu persist TP, `AppConfig` derive `Debug` có thể lộ secret.

### Sai logic & nghiệp vụ
- **`[P0]` `ws_manager.rs:556` gán `b.cw` làm `available_balance`**: Cross Wallet Balance không trừ ký quỹ đang khóa — **Hậu quả:** bot tưởng còn thừa tiền ký quỹ dù đã khóa hết.
- **`[P0]` `live_engine.rs:162-168, 540-546` fallback sang `allocated_capital` khi ví bằng `0.0`**: khi cạn tiền/kẹt ký quỹ/parse lỗi thành `0.0`, bot quay về dùng nguyên mức vốn cấu hình.
- **`[P0]` `live_engine.rs:668-672` nhận nhầm fill mở lệnh là `pending_closed_fill`**: mọi `OrderTradeUpdate` `FILLED` khi đang giữ vị thế (kể cả lệnh mở) đều ghi đè `pending_closed_fill` — **Hậu quả:** sai giá thoát và realized PnL khi đóng lệnh.
- **`[P0]` `paper_trader.rs:1048` xóa TP khi dời Trailing SL**: gán thẳng `self.current_tp_price = new_tp_price` kể cả khi `None` (ngược hoàn toàn Live).
- **`[P0]` `order_executor.rs:1235-1244` & `live_engine.rs:390-394, 488-491` bỏ qua hướng `CloseLongs`/`CloseShorts`**: đóng vô điều kiện bất kể vị thế đang Long hay Short và xóa luôn hàng đợi SL/TP.
- **`[P0]` `account_manager.rs:781-784` `force_close_all_positions` thiếu `reduce_only(true)` và làm tròn `qty`**: nguy cơ lật chiều vị thế hoặc bị sàn từ chối lúc khẩn cấp.
- **`[P0]` `account_manager.rs:529-568` `adopt_and_protect_position` bỏ qua `-2021` và không báo thẳng `OrderExecutor`**: SL khẩn cấp không cập nhật vào state thực thi thực tế.
- **`[P0]` `order_executor.rs:964-971, 1126-1138, 771-773, 1349-1377` lỗi vòng đời SL/lệnh**: ghi `active_sl` trước khi check `resp.data()`, khôi phục Guard 2 không check `resp.data()`, xóa SL/TP trước khi xác nhận `FILLED`, retry Hard SL cùng 1 mức giá 7 lần khi gặp `-2021`.
- **`[P0]` `paper_trader.rs:852-881` & `order_executor.rs:1207-1234` khớp `limit`/`stop` thành Market**: bỏ qua `limit`, `stop` và `portion` (luôn đóng 100%).
- **`[P0]` `prospector_runner.rs:739` biến lỗi DB thành Cold Start**: `.unwrap_or(None)` khi SQLite lỗi sẽ ghi đè DB và đẩy Candidate #1 trượt WFE lên `Active`.
- **`[P0]` `prospector_runner.rs:565, 737-779` Cold Start trượt WFE vẫn trade**: không vào `FlatDefense`, đẩy thẳng Candidate #1 không kiểm cả `trades > 0 && ret > 0.0`.
- **`[P0]` `binance_rest.rs:334-376, 456-458` lưu nến 1m chưa đóng & nuốt lỗi DB**: `fill_gap` thiếu `end_time`, và vẫn trả `Ok` khi `save_candles` thất bại.
- **`[P0]` `binance_stream.rs:44-65` bịa nến giá `0.0` khi frame lỗi**: dùng `unwrap_or(0.0)` / `unwrap_or(0)` thay vì trả `Option<Candle>`.
- **`[P0]` `models/weight_monitor.rs:26-29, 41-63` đọc/ghi không nguyên tử**: tách 2 biến atomic `used_weight` và `last_update_ms` gây trộn weight phút này với mốc phút khác, nhiều task thức dậy cùng lúc vượt trần API.
- **`[P1]` `live_engine.rs:430-471` trả `Executed` giả trước khi gửi API**; **`paper_trader.rs:302` vs `paper_engine.rs:166-168` lệch kẹp vốn âm**; **`paper_trader.rs:381-392` quên reset `peak_timestamp`**.
- **`[P1]` `prospector_runner.rs:448-459` bật `WarmupMinTrades` kể cả khi `enable_warmup_min_trades = false`**; **`L653-675` error fallback thiếu check IS**; **`L152` tắt WFE mặc định**.
- **`[P1]` `controller/asset_actor.rs:463-486, 673-691, 746-759, 791-806`**: tắt `is_flat_defense` trước khi validate DNA; lưu `pending_dna` chưa validate; tăng `processed_candles_count` cả khi nến trùng bị drop; return sớm bỏ qua `account_rx.try_recv()`.
- **`[P1]` `sqlite_impl.rs:19-20, 354-379, 1140-1160`**: `INSERT OR REPLACE` (`DELETE+INSERT`) làm mất cột phụ; `auto_vacuum = INCREMENTAL` vô hiệu trên DB cũ; `load_asset_spec` làm mất `market_lot_step_size`, `base_interval_ms`, `spec_ext`.
- **`[P1]` `binance_rest.rs:375, 389-396`**: `ensure_history` chỉ đếm dòng không check liên tục; `fill_gap` thiếu guard tiến triển đơn điệu.
- **`[P1]` `order_executor.rs:1023, 1320-1327` & `account_manager.rs:738-760`**: làm tròn `-2021` phá nhẹ tính đơn điệu ratchet; ghi `trade_history` bằng giá/qty dự kiến thay vì thực khớp; `cancel_all_orders` nuốt lỗi.
- **`[P1]` `memory_guard.rs:101-106, 136-141` & `visual_report.rs:135-144, 640-649` & `helios_bridge.rs:290-318`**: spam `Critical` mỗi tick; `.unwrap()` timestamp gây panic; bịa snapshot `pnl = 0.0`, `size = 1.0`, `entry_bar = 0`.
- **`[P1]` `models/asset_spec.rs:214-223, 410-416` & `controller/asset_actor.rs:345-367`**: fallback `mmr = 0.01` khi notional vượt bậc cao nhất; lệch phép tính phí mở lệnh giữa actor và `prepare_entry_order`; epsilon cố định `1e-9`.
- **`[P2]` Các lỗi nhỏ**: `live_engine.rs:127-140`, `ws_manager.rs:188,225,378,555-596`, `paper_trader.rs:682,761-773`, `models/models.rs:30-36`, `position_state.rs:121-127`, `main.rs:60,153-167`, `opt_queue.rs:213-221,362-371,441-443`, `helios_bridge.rs:472-511`, `sqlite_impl.rs:1037`, `logging.rs:45-140`.

### Sai trách nhiệm
- **`[P1]` `controller/asset_actor.rs` là God struct (1,192 dòng)** (`asset_actor.rs:72-967`): ôm async loop, FSM, nạp DB, validate DNA, diagnostic backtest (block luôn luồng async ở `L501-509`), giữ bản sao `HeliosConfigV3`, báo cáo Paper và thanh lý khẩn cấp.
- **`[P1]` Trait `ExecutionEngine` phình & trộn trách nhiệm** (`execution/engine.rs:58-83`): trộn điều phối lệnh với báo cáo Paper HTML, buộc Live dùng kiểu `PaperTradeRecord` và `SlTrajectoryPoint`.
- **`[P1]` Truy cập trực tiếp `Arc<SqliteStore>` sync trên Tokio runtime** (`main.rs:52`, `ws_manager.rs:128`, `order_executor.rs:61,208,216,243,1320`, `prospector_runner.rs:161,185,365,729,739,773`).
- **`[P1]` `telemetry/visual_report.rs` (1,425 dòng) nằm nhầm trong runtime crate**: chỉ phục vụ 3 file `examples/` nhưng lại import trực tiếp `paper_trader` và `helios::telemetry`.
- **`[P1]` `paper_trader.rs:213-249, 403-595` trộn format bảng log ANSI vào lõi khớp lệnh**.
- **`[P1]` `live_engine.rs:321-350` & `order_executor.rs:169-192, 1176` cùng nắm quyền phát `SlTpSynced`/`SlUpdateRejected`** (hễ bật `with_account_tx` sẽ phát đúp).
- **`[P1]` `prospector_runner.rs:15,535,866-888` & `helios_bridge.rs:240,611` gắn chặt `HeliosStrategyV3` / `HeliosConfigV3`** ngay trong hàm generic.
- **`[P2]` Rò rỉ cấu hình/trách nhiệm phụ** (`main.rs:33,56,109-125,167-208`, `models/config.rs:4-111,367-369`, `models/asset_spec.rs:7-58`, `binance_rest.rs:244-272`).

### Cấu trúc / Công cụ sai bản chất
- **`[P0]` Runtime bypass hoàn toàn `DbWorkerHandle`** (`sqlite_impl.rs:1189-1247`, `main.rs:52`, `order_executor.rs:61`, `prospector_runner.rs:161`): chạy mutex SQLite đồng bộ ngay trong task async Tokio.
- **`[P1]` `ws_manager.rs:155-299` mở 1 kết nối WS riêng cho mỗi `(symbol, timeframe)`**: chưa dùng Combined Stream + bảng định tuyến O(1).
- **`[P1]` `controller/asset_actor.rs:489, 517, 564, 735, 738, 765, 923` clone toàn bộ 43,200 nến lặp đi lặp lại** qua `get_candles_vec()` chỉ để lấy `.len()` hoặc `.last()`.
- **`[P1]` `helios_bridge.rs:151-168` dựng lại `GlobalCache`, `RawDataCache`, `IndicatorManager` và chạy `strategy.init()` ở mỗi nến 1m**.
- **`[P1]` `order_executor.rs:58-65` tách 4 `Arc<RwLock<HashMap>>` rời rạc**: dễ lệch cặp `(algo_id, trigger_price)` và rủi ro deadlock nếu đổi thứ tự lock.
- **`[P1]` `live_engine.rs:321, 434` spawn task tự do không serialize theo symbol**: lệnh mở/đóng và Trailing SL có thể chạy tranh chấp song song.
- **`[P1]` `paper_engine.rs:18, 76-118, 137-153` nhân đôi `live_position` song song với `paper_trader`**.
- **`[P1]` `prospector_runner.rs:433, 544` tạo Rayon ThreadPool mới mỗi chu kỳ** thay vì dùng pool chung.
- **`[P1]` `sqlite_impl.rs:240-245` dùng `symbol TEXT PRIMARY KEY` ở `active_algo_orders`**: lệch hẳn khóa đa sàn/tài khoản 5 cột `AssetKey` của các bảng mới.
- **`[P1]` Phân loại lỗi sàn bằng so khớp chuỗi** (`order_executor.rs:438-449`, `account_manager.rs:599`) và `ws_manager.rs:479-538` tự viết reconnect không jitter.

### Chồng chéo / Phanh-Ga & Vá víu
- **`[P0]` `order_executor.rs:987-1014` nhánh `-4130/-4061/-4118` phá vỡ Place-Before-Cancel**: hủy SL cũ (và xóa luôn TP ở fallback L1004) trước khi đặt SL mới.
- **`[P1]` Trùng 2 FSM (`AssetState` vs `AssetLifecycleState`)** (`models/models.rs:101-107` vs `models/position_state.rs:58-66`).
- **`[P1]` 3 struct Position song song** (`models/account_state.rs:12-19`, `models/position_state.rs:49-54`, `controller/asset_actor.rs:34-50`).
- **`[P1]` 3 cơ chế giới hạn thread đánh nhau** (`main.rs:201` `opt_num_threads`, JSON `max_threads`, `ResourceProfileConfig.ga_worker_threads`).
- **`[P1]` `AccountOptimizerConfig` nhân đôi `EngineConfig`** (`prospector_runner.rs:23-55` vs `models/config.rs:308-381`).
- **`[P1]` Tiền kiểm trùng nhưng lệch snapshot** (`live_engine.rs:398-423` vs `order_executor.rs:1256-1276`).
- **`[P1]` Khởi tạo Testnet URL vá víu không nhất quán giữa 3 file** (`account_manager.rs:264-266`, `order_executor.rs:119-129`, `ws_manager.rs:66-70, 310-319, 481-485`).
- **`[P1]` Lệch hành vi `PaperTrader` so với `ferro_trade::Broker`** (`paper_trader.rs:852-1048` vs `ferro_trade/src/broker/broker.rs:486-860`).
- **`[P2]` Vá trùng logic nhỏ** (`asset_actor.rs:791-806` vs `841-856`, `paper_trader.rs:911-985`, `prospector_runner.rs:598-603` vs `683-688`, `opt_queue.rs` vs `scheduler.rs` check RAM 2 lần, `binance_stream.rs:133` vs `ws_manager.rs:155`).

### Dùng chung biến/ngưỡng sai chỗ
- **`[P0]` `live_engine.rs:749-751` vs `order_executor.rs:60` giữ 2 bản `AssetSpec` tách rời**: `update_asset_spec` chỉ cập nhật `live_engine`, để `order_executor` chạy bằng thông số cũ.
- **`[P1]` 3 chuẩn epsilon SL/TP lệch nhau** (`order_executor.rs:385-392, 887-891`, `live_engine.rs:180-187`, `paper_trader.rs:1058-1060`).
- **`[P1]` Lệch nguồn phí Paper vs Live** (`paper_trader.rs:636` truyền `fee_override`, Live truyền `None`).
- **`[P1]` `order_executor.rs:1020, 1324` dùng `current_price` thay cho `MarkPrice`/`avg_price` thật**.
- **`[P1]` `prospector_runner.rs:626` cứng `15.0%` OOS DD** tách khỏi cấu hình `effective_max_dd`.
- **`[P1]` Cứng `1m` / `60_000ms` / Binance USD-M ở nhiều tầng** (`binance_rest.rs:118-136,336,375,405,464,505`, `paper_trader.rs:710-719`, `visual_report.rs:1198-1202`).
- **`[P2]` Magic numbers rải rác** (`asset_actor.rs:156,219,248,367`, `config.rs`, `weight_monitor.rs`, `bus.rs`, `helios_bridge.rs:40-51,156`, `prospector_runner.rs:372`).
- **`[P2]` Tên biến môi trường secret không nhất quán** (`models/config.rs:143-147`: `BINANCE_TESTNET_SECRET_KEY` vs `BINANCE_API_SECRET`).

### Loạn tên & đặt tên sai bản chất
- **`[P1]` Trùng tên `WeightMonitor`** (`execution/rate_limit_monitor.rs:17` vs `models/weight_monitor.rs:9`).
- **`[P1]` Dùng `PaperTradeRecord` cho lệnh Live thật** (`execution/engine.rs:68,73`, `execution/live_engine.rs:14,48,126,741`).
- **`[P1]` `ws_manager.rs:556` đặt tên `available_balance` cho `b.cw`** (Cross Wallet Balance).
- **`[P1]` `live_engine.rs:574, 619` tự gán `"TREND_PB"` cho vị thế adopt thiếu tag**.
- **`[P2]` `prospector_runner.rs:724,735,762,770` ghi `return_pct` vào field `fitness`**; `validation_slice` chứa cả train lẫn val (`L395-398`); `enable_warmup_min_trades` nói ngược hành vi (`L70` vs `L454-458`); `"DNA v2"` cho V3 (`L723`).
- **`[P2]` `models/models.rs:216` `get_candles_vec`** tên như getter nhưng clone cả 43,200 nến; `sync_dynamic_mmr` đồng bộ cả `RuntimeMarketContext`; `PositionState` nằm ở `account_state.rs` còn `position_state.rs` chứa `ActivePosition`.
- **`[P2]` `order_executor.rs:58,1187,1206`** (`active_algo_ids` chung chung, `available_balance` thực chất là `usable_capital`, `risk_percentage` thực chất là tỷ lệ margin).
- **`[P2]` `binance_rest.rs:243` `InitialSync`** dùng lại cho `fill_gap` định kỳ; `sqlite_impl.rs` trộn hậu tố `*_sync`.
- **`[P2]` Comment lỗi thời** (`main.rs:39,55,102,131,234`, `visual_report.rs:3`, `logging.rs:4`, `binance_stream.rs:132`).
- **`[P2]` Trộn `BotError::DatabaseError` và `BotError::Data(DataError::Database)`** (`error/mod.rs:11,19-20`).

## 4. Phán Quyết Theo Module: `FIXABLE` vs `DEAD-END`

| Module | Phán quyết | Lý do cốt lõi (1–2 dòng) | Hướng xử lý đề xuất |
| :--- | :---: | :--- | :--- |
| `execution/ws_manager.rs` | **`DEAD-END`** | Tiền đề mở 1 kết nối WS/cặp, đọc sai `b.cw`, thiếu heartbeat 2 luồng và bỏ sót `listenKeyExpired`/`MARGIN_CALL` xung đột trực tiếp với kiến trúc đa tài sản và an toàn vốn. | Thiết kế lại ở `/dev-03-architect` (Combined Stream + O(1) routing + đủ 3 luồng). |
| `data_engine/sqlite_impl.rs` | **`DEAD-END`** | Schema v2 phẳng, thiếu FK/transaction, lạm dụng `INSERT OR REPLACE` (`DELETE+INSERT`) và `active_algo_orders` khóa 1 cột `symbol`; càng vá càng lệch pha với DB đa sàn. | Reset sang Schema v3 (5 nhóm bảng, `UPSERT`, `ON DELETE RESTRICT`) + nối 100% `DbWorkerHandle`. |
| `execution/engine.rs` & `paper_engine.rs` | **`DEAD-END`** | 1 trait `ExecutionEngine` ôm cả Live API, vòng nến và báo cáo HTML của Paper, đồng thời nhân đôi `live_position` — tiền đề dùng chung 1 khuôn cho 2 chế độ đã sai. | Tách hẳn ranh giới `Paper` (1 asset = 1 ví) vs `Live` ở `/dev-03-architect`. |
| `main.rs` | **`DEAD-END`** | Hardcode `ETHUSDT`, ngủ mù 1s khi tắt, lặp cây module của `lib.rs` và bỏ rơi toàn bộ `DbWorkerHandle`, `MemoryGuard`, `PriorityOptQueue`, `OptimizerScheduler`. | Thay bằng `EngineController` + `interface/` tách rời UI/Cloud ở `/dev-03-architect`. |
| `controller/asset_actor.rs` | **`FIXABLE`** *(cần tái phân trách nhiệm)* | Nền Actor đúng hướng nhưng bị phình 1,192 dòng, nuốt `Lagged`, clone 43k nến và gọi CPU-bound sync. | Chốt biên ở `/dev-03-architect`, sau đó tái cấu trúc qua `/dev-13-refactor`. |
| `execution/live_engine.rs`, `order_executor.rs`, `account_manager.rs` | **`FIXABLE`** | Các chốt phòng vệ cốt lõi (Place-Before-Cancel, Adopt & Protect, Watchdog ACK) còn giá trị, nhưng đang thủng nhiều lỗi `P0` ở số dư, fill mở lệnh, `-4130`, `CloseLongs`, `resp.data()`, `AssetSpec` lệch. | `/dev-09-trace` xác minh luồng lệnh/SL rồi nối `WalletTreasury` + `Serial Entry Queue` + 1 `Arc<RwLock<AssetSpec>>`. |
| `execution/paper_trader.rs` | **`FIXABLE`** | Lõi khớp nến còn dùng tốt; lỗi chính nằm ở xóa TP khi `None`, khớp `limit`/`stop` thành Market, `equity < 0`, `base_interval_ms` cứng và trộn format log ANSI. | `/dev-13-refactor` + sửa theo quyết định Cụm 2–4 của `PLAN_01`. |
| `optimizer/prospector_runner.rs` | **`FIXABLE`** | Khung GA/WFE đúng mục tiêu nhưng dính 3 lỗi `P0` (`.unwrap_or(None)`, Cold Start lọt WFE, Smart Seed chưa validate) và chưa gắn `DbWorkerHandle`/`AssetSpec`/pool chung. | `/dev-10-verify` + `/dev-03-architect` (chốt `OptimizerExecutor` & `OptCycleOutcome`). |
| `optimizer/helios_bridge.rs` | **`FIXABLE`** | Cần bỏ rebuild cache mỗi nến 1m, sửa snapshot giả, guard `timestamp * 1_000_000`, dọn wrapper thừa và gỡ coupling cứng `HeliosStrategyV3`. | `/dev-13-refactor` (nằm trong Chặng 4A). |
| `optimizer/opt_queue.rs` & `scheduler.rs` | **`FIXABLE`** | Kiến trúc tốt nhưng đang bị bỏ rời khỏi runtime; chỉ có vài lỗi biên nhỏ (`Warning` chặn `UrgentColdStart`, `abort()` khi drop). | Đấu nối qua `EngineController` + `OptimizerExecutor`. |
| `data_engine/binance_rest.rs` & `binance_stream.rs` | **`FIXABLE`** | Chỉ cần chặn nến chưa đóng ở `fill_gap`, đổi `parse_ws_kline` sang `Option<Candle>`, bỏ nuốt lỗi DB, thêm retry 429/418 và dọn `start_kline_stream`. | `/dev-10-verify` / `/dev-13-refactor`. |
| `models/*` | **`FIXABLE`** | Chỉ cần sửa atomicity của `WeightMonitor`, gọi `.validate()`, hợp nhất FSM/Position, gỡ code chết (`trade_tx`, `Asset.indicators`, `ExchangeAccountInfo`). | `/dev-13-refactor` đồng bộ với `/dev-03-architect`. |
| `telemetry/*` | **`FIXABLE`** | Nối `MemoryGuard` + sửa spam `Critical`, thêm log rotation, chuyển `visual_report.rs` sang `examples/common/` và vá `html_escape`/JSON/`.unwrap()`. | `/dev-13-refactor`. |
| `execution/rate_limit_monitor.rs` & `optimizer/context.rs` | **`FIXABLE`** *(xóa bỏ)* | Code chết hoàn toàn, trùng tên hoặc 0 caller. | Xóa sạch trong đợt dọn Step 0. |

## 5. Thứ Tự Gỡ Rối Khuyến Nghị

1. **Chốt kiến trúc đích trước khi chạm code (`/dev-03-architect`):** Giải quyết dứt điểm 4 cụm `DEAD-END` (`WsManager`, `SQLite v3 + DbWorkerHandle`, tách `ExecutionEngine`/`Paper` vs `Live`, thay `main.rs` bằng `EngineController` + ranh giới Cloud `interface/` & `OptimizerExecutor`), đồng thời hợp nhất 1 FSM (`AssetLifecycleState`) và 1 `Position` chuẩn.
2. **Dọn sạch tài liệu & khóa `docs/archive/` (`/dev-04-docs` + `/dev-15-sync`):** Cập nhật các `PLAN_*.md` cũ cho khớp Code-as-Truth và 18 lỗi `P0` mới phát hiện hôm nay (đặc biệt các lỗi `order_executor.rs:997`, `live_engine.rs:668`, `account_manager.rs:781`, `prospector_runner.rs:739`, `binance_rest.rs:334`, `binance_stream.rs:44`).
3. **Đóng gói SDD & triển khai theo thứ tự an toàn vốn (`/dev-05-spec` → code + `/dev-14-review` + `/dev-16-qa`):**
   - Đợt 1: **SQLite v3 + `DbWorkerHandle` + `OptCycleOutcome` (Chặng 2)** — vá luôn `prospector_runner.rs:739`, Smart Seed validation, `binance_rest.rs` nến chưa đóng/nuốt lỗi/retry 429, `binance_stream.rs` `Option<Candle>`, `WeightMonitor` atomic.
   - Đợt 2: **Tách `Paper` vs `Live` + `WalletTreasury` + `Serial Entry Queue` (Chặng 3)** — vá luôn `b.cw`, fallback `allocated_capital`, nhận nhầm fill mở lệnh, `-4130`, `CloseLongs`/`CloseShorts`, `force_close_all_positions`, `resp.data()`, 1 nguồn `AssetSpec`, `PaperTrader` giữ TP khi `None`.
   - Đợt 3: **`WsManager` Combined Stream + `StrategyBridge` + `EngineController` + nối `Scheduler`/`MemoryGuard` (Chặng 4A)** — vá heartbeat 3 luồng, `listenKeyExpired`/`MARGIN_CALL`, bỏ clone 43k nến, bỏ rebuild cache mỗi 1m, tách `visual_report.rs` và xóa code chết.

## 6. Báo Cáo Cũ Cùng Phạm Vi (Chờ Duyệt Dời)

- Không có folder `*_health_bot_engine` cũ nào trong `docs/review/` hay `trading_bot/docs/review/`.

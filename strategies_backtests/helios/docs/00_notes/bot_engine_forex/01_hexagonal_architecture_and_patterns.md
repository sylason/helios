# 🏗️ Kiến Trúc Tổng Thể & Design Patterns Mở Rộng Đa Sàn / Forex

> ⚠️ **TRẠNG THÁI:** `DRAFT / LIVING NOTES` — Ghi chép kiến trúc để tiếp tục phản biện & điều chỉnh theo hiện trạng `bot_engine`.

---

## 1. Kiến Trúc Tổng Thể Chống Xung Đột (Hexagonal / Ports & Adapters)

Nguyên tắc cốt tử để không va chạm với các nhánh công việc song song (`helios`, `ferro_trade`, `GA Optimizer`, `Binance Live/Paper`, `bot_desktop_client`):
* **KHÔNG sửa** hành vi mặc định của `ferro_trade`, `helios`, `binance_rest.rs`, `ws_manager.rs`, `order_executor.rs`, `live_engine.rs`.
* **KHÔNG viết code `if broker == "ctrader" ... else if broker == "binance" ...`** rải rác trong `AssetActor`, `PaperTrader`, hay `ProspectorRunner`.
* **Mọi mở rộng đi qua Ports (Traits) + Adapters (Modules cô lập):**

```text
+---------------------------------------------------------------------------------+
|                         LÕI ĐIỀU PHỐI (CORE DOMAIN - GIỮ NGUYÊN)                |
|  • AssetActor (chạy Strategy, quản lý trạng thái, Cooldown, High Watermark)     |
|  • EventBus (data_tx, tick_tx, account_tx, emergency_tx, status_tx)             |
|  • ProspectorRunner (chạy GA trên chuỗi dữ liệu + CostProfile được truyền vào)  |
|  • SqliteStore / Repository (lưu trữ chuẩn hóa theo (source_id, symbol))        |
+---------------------------------------------------------------------------------+
          |                          |                              |
          v                          v                              v
+-------------------+    +-----------------------+     +--------------------------+
| PORT 1: DATA FEED |    | PORT 2: POLICY/RULES  |     | PORT 3: EXECUTION ENGINE |
| • HistoricalReader|    | • InstrumentSpec      |     | • ExecutionEngine (đã có)|
| • RealtimeStream  |    | • CostModel (Fee/Spd) |     | • Order/Position Reconcile|
| • GapFiller       |    | • SessionGuard        |     | • TickTrailingController |
+-------------------+    +-----------------------+     +--------------------------+
          ^                          ^                              ^
          |                          |                              |
+---------------------------------------------------------------------------------+
|                    CÁC ADAPTERS ĐỘC LẬP (CẮM RÚT THEO SÀN/NGUỒN)                |
|  1. [Binance Adapter] : Đã có (binance_rest, ws_manager, BinanceLiveEngine)     |
|  2. [cTrader Adapter] : Xây mới cô lập cho Forex (IC Markets/Pepperstone/FP...) |
|  3. [Future Adapters] : CSV/Parquet Reader, IBKR, OANDA, VN30F CTCK, MXV...     |
+---------------------------------------------------------------------------------+
```

### Ranh giới mở rộng cho "Đầu đọc dữ liệu mới" trong tương lai
Tách `DataFeed` làm 2 khả năng nhỏ thay vì gộp chung 1 khối:
1. **`HistoricalCandleReader`:** Chỉ làm nhiệm vụ đọc nến `1m` (hoặc tick) trong khoảng `[start_ts, end_ts]` — có thể implement cho:
   * Binance REST API
   * cTrader `ProtoOAGetTrendbarsReq`
   * Local File (`CSV` / `Parquet` / `DuckDB`)
   * Sàn tương lai (`IBKR`, `OANDA`, `VN30F`)
2. **`RealtimeMarketStream`:** Chỉ làm nhiệm vụ phát sự kiện nến đóng `1m` và `TickQuote (bid, ask, ts)` theo thời gian thực (hoặc giả lập Replay từ dữ liệu lịch sử).

---

## 2. Bảng Đối Chất Design Patterns Cốt Lõi (Ưu – Khuyết – Edge Cases)

| Pattern áp dụng | Vai trò & Giải quyết vấn đề gì? | Ưu điểm | Khuyết điểm & Edge Cases cần phòng vệ |
| :--- | :--- | :--- | :--- |
| **1. Ports & Adapters (Hexagonal)**<br>*Traits: `HistoricalCandleReader`, `RealtimeMarketStream`, `ExecutionEngine`* | Cô lập hoàn toàn SDK/Giao thức mạng (`binance-sdk` REST/WS, `cTrader` Protobuf/WS, `IBKR`...) ra khỏi `AssetActor` và `Prospector`. | - Sửa hoặc thêm sàn mới **0% xung đột** với code Binance đang chạy.<br>- Dễ viết Mock/Replay Adapter để test `AssetActor` không cần mạng. | - Cần thiết kế chuẩn hóa kiểu lỗi chung (`BotError` phân loại được: `RateLimited`, `AuthExpired`, `MarketClosed`, `InvalidStops`, `InsufficientMargin`) để `AssetActor` phản ứng đúng với mọi sàn. |
| **2. Policy / Strategy Pattern**<br>*Traits: `InstrumentSpec` & `CostModel` & `SessionGuard`* | Thay thế các công thức ngầm đang gắn cứng Crypto Futures (`$21 min_notional`, `0.04% fee`, `leverage = 20x`, giao dịch `24/7`) bằng bộ luật cắm theo từng loại tài sản. | - `PaperTrader` & `AssetActor` không cần chứa `if is_forex`.<br>- Cùng một engine chạy được Crypto (`% Fee`), Forex (`Spread + $/lot + Swap`), và tương lai là Chứng khoán/VN30F (`Thuế + Phí CTCK + Phiên ATC/ATO`). | - **Edge Case Quy Đổi Tiền Tệ:** Với Forex cặp chéo (vd `EURGBP` trên tài khoản `USD`), `CostModel` cần thêm tỷ giá quy đổi `QuoteToAccountCcy` mới nhất để tính đúng Pip Value & Risk Sizing.<br>- **Edge Case Đòn Bẩy Động:** Một số sàn giảm đòn bẩy trước tin/cuối tuần $\to$ `InstrumentSpec` cần hỗ trợ cập nhật động từ tài khoản thay vì cache tĩnh 1 lần lúc khởi động. |
| **3. Dual-Clock Tick Aggregator & Debouncer** | Nhận 1 luồng `TickQuote (Bid, Ask, ts)` duy nhất từ sàn để: (a) đúc nến `1m` đóng phát vào `AssetActor`, và (b) cập nhật High Watermark & kéo Trailing SL theo Tick có lọc chống spam. | - Giữ khớp **1:1** nhịp tính Indicator `1m` với `ferro_trade` / `helios`.<br>- Phản xạ Trailing SL nhanh theo biến động Tick mà không đốt CPU hay vi phạm rate limit sàn. | - **Edge Case Phút Không Có Tick (cTrader):** Nếu 1 phút trôi qua không có tick nào, aggregator phải dựa vào đồng hồ/tick đầu phút mới để chốt cây nến cũ đúng mốc thời gian (tránh dồn 2 phút thành 1 nến).<br>- **Edge Case Dual-Price:** BUY trailing theo `Bid`, SELL trailing theo `Ask (= Bid + Spread)`. |
| **4. Composite Key Namespace & Optional Extras**<br>*`(broker_id, symbol)` + `CandleExtras`* | Ngăn nến `EURUSD` của cTrader Demo, cTrader Live, OANDA, hay `BTCUSDT` của Binance đè lên nhau trong SQLite và bảng `optimized_params`. | - Tương thích ngược **100%** với DB cũ (dòng cũ gán mặc định `broker_id = "binance"`, các cột mới để `NULL`/`DEFAULT`).<br>- Phục vụ trực tiếp cho việc chạy độc lập nhiều đầu đọc dữ liệu trong tương lai. | - Cần thiết kế migration SQLite an toàn (idempotent `ALTER TABLE` hoặc bảng mới + view tương thích) để không làm gãy bất kỳ unit test hoặc DB cache nào đang chạy ở nhánh công việc khác. |
| **5. Registry / Factory Pattern**<br>*`BrokerRegistry` / `ConnectorFactory`* | Đăng ký các cặp Adapter theo cấu hình (`BrokerType::BinanceFutures`, `BrokerType::CTrader`, `BrokerType::MockReplay`...) thay vì `match` cứng ở nhiều nơi. | - Thêm sàn mới hoặc đầu đọc mới chỉ cần đăng ký 1 Adapter vào Registry, UI (`bot_desktop_client`) chỉ cần đọc danh sách capability từ Registry. | - Phải phân định rõ **Capability Flags** (ví dụ: `supports_taker_buy_volume: bool`, `supports_market_close_on_weekend: bool`, `requires_token_refresh: bool`) để UI/Actor không bật nhầm tính năng không tồn tại trên sàn đó. |

---

## 3. Lưu Ý Quan Trọng Khi Mở Rộng Cho `bot_engine` Hiện Tại (Chống Gãy Ngầm)

Qua soi chiếu mã nguồn hiện hành của `bot_engine`, khi thảo luận thiết kế chi tiết sau này cần đặc biệt chú ý **4 nút thắt kiến trúc đang tồn tại**:
1. **`AssetActor` đang ôm nhiều trách nhiệm:** Vừa làm FSM vòng đời, vừa xử lý cooldown, vừa làm cầu nối `HeliosBridge`, vừa điều phối `ExecutionEngine`. Nếu không tách rõ **Ports (`DataFeed`, `SessionGuard`, `CostModel`)** ra ngoài, việc nhét thêm logic Forex vào `AssetActor` sẽ làm file (`1,146` dòng hiện tại) phình to và dễ sinh bug.
2. **Tầng `interface/mod.rs` hiện còn trống:** Cần giữ tương thích dữ liệu gửi ra `EventBus` (`StatusUpdate`, `AccountEvent`, `PaperTradeRecord`) để không làm gãy tiến độ phát triển của `bot_desktop_client`.
3. **Tính tách rời của `Candle`:** Giữ nguyên cấu trúc `Candle { symbol, timestamp, open, high, low, close, volume, extras }`; thông tin định danh sàn (`broker_id` / `source_id`) nên nằm ở lớp vỏ bao bọc (`DataStreamId` / `Repository` / `SyncRequest`) thay vì nhét thêm chuỗi string nặng vào từng struct `Candle` trong RAM!
4. **Chuẩn hóa Capability của dữ liệu:** Mọi adapter đầu đọc mới phải khai báo rõ xem dữ liệu nó cung cấp là **Bar đóng chuẩn** hay **Tick thô**, có `Spread` không, có `TakerBuyVolume` không, múi giờ `UTC` ra sao — tránh trường hợp chiến lược tưởng `volume = 0` hay `taker_buy = None` là lỗi mạng.

# 📁 `bot_engine_forex` — Hồ Sơ Ghi Chép Kiến Trúc Mở Rộng Đa Sàn & Forex

> ⚠️ **TRẠNG THÁI TÀI LIỆU:** **`DRAFT / LIVING NOTES` (Bản nháp ghi chép để thảo luận, CHƯA phải Technical Spec chốt để code)**  
> **Bối cảnh:**  
> * `helios`, `ferro_trade`, `GA Optimizer`, `bot_engine` và `bot_desktop_client` đang được nghiên cứu và hoàn thiện độc lập song song.  
> * `bot_engine` hiện tại còn nhiều thiếu sót/lỗi nội tại và đang gắn chặt với giả định của **Binance Futures**.  
> * Mục tiêu của tập ghi chép này không chỉ là nối **Forex (`cTrader Open API` / IC Markets)**, mà là thiết kế **bộ khung mở rộng tổng quát (Multi-Exchange & Multi-Data-Reader)** để tương lai có thể cắm thêm sàn mới (IBKR, OANDA, VN30F, MXV, sàn Crypto nội địa VN...) hoặc nguồn đọc dữ liệu mới mà **không phải đập đi xây lại lõi `bot_engine` và không gây xung đột logic** với các phần đang phát triển song song.

---

## 📚 Mục Lục Ghi Chép

| File | Nội dung chính | Mục đích sử dụng |
| :--- | :--- | :--- |
| [`00_INDEX_AND_MULTI_EXCHANGE_VISION.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/bot_engine_forex/00_INDEX_AND_MULTI_EXCHANGE_VISION.md) | Bối cảnh tổng thể, tầm nhìn mở rộng đa sàn/đa nguồn dữ liệu & danh sách vấn đề cần thảo luận | Điểm neo định hướng, tránh lạc đề khi quay lại |
| [`01_hexagonal_architecture_and_patterns.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/bot_engine_forex/01_hexagonal_architecture_and_patterns.md) | Kiến trúc Hexagonal (Ports & Adapters), Bảng đối chất Design Patterns (Ưu – Khuyết – Edge Cases) | Thảo luận & chốt pattern trước khi sửa interface của `bot_engine` |
| [`02_forex_features_and_business_logic.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/bot_engine_forex/02_forex_features_and_business_logic.md) | Danh sách chi tiết Features & Business Logic Forex (`F1 → F5`), đặc thù `cTrader` vs `Binance` | Kiểm đếm đầy đủ nghiệp vụ Forex không bị sót edge cases |
| [`03_phased_roadmap_and_open_questions.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/bot_engine_forex/03_phased_roadmap_and_open_questions.md) | Lộ trình 5 Pha cô lập (Zero-Conflict) & danh sách câu hỏi mở cần tư vấn tiếp | Chọn chủ đề thảo luận sâu dần từng bước |

---

## 🧭 Tầm Nhìn Mở Rộng Vượt Ra Ngoài Binance & cTrader

Để `bot_engine` không rơi vào cảnh *"vá Binance rồi đắp thêm cTrader thành nồi lẩu `if-else`"*, hạ tầng tương lai cần tách rạch ròi **3 vai trò độc lập** (có thể trộn chéo tùy mục đích):

1. **Đầu đọc Dữ liệu Lịch sử (`HistoricalDataReader`):** Kéo dữ liệu quá khứ để chạy GA Optimizer (`Prospector`) hoặc khởi động warmup. Nguồn có thể là: Binance REST, cTrader `Trendbars`, file CSV/Parquet, MT5 export, hoặc kho dữ liệu riêng (IBKR, CTCK VN30F...).
2. **Luồng Dữ liệu Thời gian thực (`RealtimeFeedAdapter`):** Bơm nến đóng `1m` và/hoặc `TickQuote (Bid/Ask)` vào `EventBus`. Có thể phát sinh từ WebSocket Binance, WebSocket Protobuf cTrader, hoặc bộ phát lại dữ liệu lịch sử (*Replay Feed*) để test `bot_engine`.
3. **Động cơ Thực thi & Tài khoản (`ExecutionEngine` + `AccountBroker`):** Nơi nhận lệnh Mua/Bán/Sửa SL-TP/Đóng lệnh và đồng bộ trạng thái tài khoản (`Paper`, `BinanceFutures`, `CTrader`, tương lai là `IBKR`, `VN30F`...).

> **Điểm mấu chốt:** Một `AssetActor` hoặc `ProspectorRunner` hoàn toàn có thể dùng **Đầu đọc dữ liệu X** kết hợp **Mô hình chi phí Y** hoặc **Sàn thực thi Z** thông qua các Trait chuẩn, mà **không cần biết bên dưới đang dùng SDK nào** (`binance-sdk`, `prost` cTrader, `reqwest` OANDA...).

---

## 🔗 Liên Kết Hiện Trạng Mã Nguồn `bot_engine` (Mốc Tham Chiếu)

Các file nền tảng hiện tại trong [`trading_bot/bot_engine/src`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/lib.rs) sẽ làm điểm tựa để mở rộng (chưa sửa đổi tại bước ghi chú này):
* [`models/models.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs): Đã có `Candle` + `CandleExtras` (`quote_volume`, `taker_buy_volume`, `trade_count` dạng `Option<...>`).
* [`models/market_info.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/market_info.rs): Hiện mới có `MarketFilter` theo chuẩn Crypto Futures (`tick_size`, `step_size`, `min_notional`, `brackets`).
* [`models/config.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/config.rs): Hiện `EngineConfig` đang mang tham số mặc định Binance (`initial_cash: 60.0`, `commission_rate: 0.0004`, `margin_rate: 0.05`).
* [`models/repository.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/repository.rs) & [`data_engine/sqlite_impl.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/sqlite_impl.rs): `CandleRepository` & `StrategyRepository` hiện khóa theo `symbol` đơn lẻ (`PRIMARY KEY (symbol, open_time)`), chưa có `broker_id` / `source_id`.
* [`execution/engine.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/engine.rs): Đã có trait `ExecutionEngine`, `ExecutionCore` và `ExecutionEngineFactory` (`create_paper`, `create_live`).
* [`controller/asset_actor.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs): Đã nhận `Box<dyn ExecutionEngine>`, `Arc<dyn CandleRepository>`, `Arc<dyn StrategyRepository>` — tức là đã tách được một phần khỏi Binance, nhưng vẫn còn một số chỗ ràng buộc vào cấu trúc Crypto/Binance cần bóc tách tiếp khi thảo luận.

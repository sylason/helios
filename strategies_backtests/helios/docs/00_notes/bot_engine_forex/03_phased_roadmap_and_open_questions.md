# 🗺️ Lộ Trình Triển Khai Cô Lập (Zero-Conflict) & Các Vấn Đề Cần Thảo Luận Thêm

> ⚠️ **TRẠNG THÁI:** `DRAFT / LIVING NOTES` — Lộ trình đề xuất để mở rộng `bot_engine` theo từng bước nhỏ an toàn, hoàn toàn **không cản trở** tiến độ nghiên cứu `helios`, `ferro_trade`, `GA Optimizer` và `bot_desktop_client`.

---

## 1. Lộ Trình Triển Khai Chia 5 Pha (Cô Lập Tuyệt Đối)

| Pha | Nội dung triển khai | Phạm vi file dự kiến | Tác động tới các luồng song song khác |
| :---: | :--- | :--- | :--- |
| **Pha 1** | **Chuẩn hóa Abstractions Đa Sàn (Ports & Specs):**<br>• Định nghĩa `BrokerId` / `DataSourceId`, `ForexInstrumentSpec`, `ForexCostProfile`.<br>• Mở rộng `CandleExtras` thêm `spread_close` / `spread_max` (`Option<f64>`).<br>• Định nghĩa traits `HistoricalCandleReader`, `RealtimeMarketStream`, `CostModel`, `SessionGuard`.<br>• Cập nhật `SqliteStore` hỗ trợ `(broker_id, symbol)` tương thích ngược (`DEFAULT 'binance'`). | • `models/` (thêm struct mới + trường `Option` trong `CandleExtras`).<br>• `data_engine/sqlite_impl.rs` (auto-migrate an toàn). | **Rất thấp:** Giữ 100% chữ ký & hành vi mặc định cũ cho Binance; không đụng `ferro_trade` hay `helios`. |
| **Pha 2** | **Lớp Giao Tiếp `cTrader Open API`:**<br>• Biên dịch `.proto` từ `spotware/openapi-proto-messages` bằng `prost`.<br>• Xây WebSocket Client + Correlation ID router.<br>• Xây `CTraderAuthManager` (OAuth2 + Auto-Refresh token 30 ngày).<br>• Xây Heartbeat $\le 10$s, Reconnect, `CTraderRateLimiter` (`5/s` hist, `50/s` gen, mod SL/TP guard). | • Thư mục mới hoàn toàn: `src/brokers/ctrader/` + unit test offline bằng mock frames. | **0% xung đột** (100% mã nguồn mới độc lập). |
| **Pha 3** | **Đường Ống Dữ Liệu Forex & Session Guard:**<br>• `CTraderHistoricalSync` (`Trendbars M1` chunked + giải mã số nguyên Spotware).<br>• `TickToM1Aggregator` từ `ProtoOASpotEvent` (Bid/Ask + xử lý phút vắng tick).<br>• `ForexSessionGuard` (Weekend blackout + Rollover spread spike guard). | • `src/brokers/ctrader/data.rs`<br>• `src/brokers/forex/session.rs` | **0% xung đột.** |
| **Pha 4** | **Execution, Risk Forex & Nối Factory:**<br>• `ForexPositionSizer` (Lot/Units, quy đổi cặp chéo -> USD).<br>• `CTraderExecutionEngine` implement `ExecutionEngine` (`relativeStopLoss` + `AmendSLTP` ngay sau fill = Zero Naked SL Gap).<br>• Bid/Ask Trailing Debouncer + `ProtoOAReconcileReq` (Adopt & Protect).<br>• Thêm nhánh vào `ExecutionEngineFactory`. | • `src/brokers/ctrader/execution.rs`<br>• `src/brokers/forex/sizing.rs`<br>• `src/execution/engine.rs` (thêm factory method mới, không sửa hàm cũ). | **Rất thấp.** |
| **Pha 5** | **Mô Phỏng Forex & Kiểm Chứng E2E Trên Demo:**<br>• `ForexPaperEngine` (khớp giá `Bid/Ask` + spread + commission/100k).<br>• Kịch bản probe `examples/ctrader_demo_probe.rs`: kéo 30 ngày `M1` `EURUSD` từ IC Markets Demo, chạy stream live tick, thử vào lệnh/dời SL/đóng lệnh qua API thật. | • `src/execution/forex_paper_engine.rs` (tách file riêng, không đụng `paper_engine.rs` cũ).<br>• `examples/ctrader_demo_probe.rs` | **0% xung đột** với `walk_forward_smart_seed` hay `paper_forward_test`. |

---

## 2. Nguyên Tắc "Hàng Rào An Toàn" Để Không Phá Việc Khác

1. **Không sửa trực tiếp `PaperTrader` / `BinanceLiveExecutionEngine` / `OrderExecutor`:** Khi cần logic thực thi khác biệt cho Forex (Bid/Ask, Lot, Swap), viết struct mới implement cùng trait `ExecutionEngine` thay vì nhồi `if-else` vào code Binance đang chạy.
2. **Không sửa `ferro_trade` và `helios` trong lộ trình này:** `ferro_trade` và `helios` tiếp tục tiến hóa độc lập trên Crypto Futures. Mọi dữ liệu Forex nếu xuất sang `DataFrame` sau này đều đi qua lớp cầu nối (`Bridge`) dùng `custom_columns` như triết lý Chặng 0.
3. **Tách riêng ví dụ & test:** Mọi kịch bản chạy thử Forex dùng file `examples/ctrader_*.rs` riêng, không đụng vào `walk_forward_smart_seed.rs` hay `live_demo_runner.rs`.

---

## 3. 📌 Danh Sách Các Điểm Cần Thảo Luận Sâu Thêm (Để Sửa Lỗi Gốc `bot_engine` & Chốt Thiết Kế)

Vì bạn chia sẻ rằng bản thân `bot_engine` hiện vẫn còn nhiều lỗi, thiếu sót và chưa hoàn thiện, trước khi chuyển các ghi chép này thành `TECHNICAL_SPEC.md`, chúng ta nên lần lượt thảo luận kỹ các chủ đề sau:

1. **Rà soát hiện trạng lỗi & phần còn thiếu của `bot_engine`:**
   * Kiểm toán xem những điểm yếu nào trong `AssetActor`, `ExecutionEngine`, `EventBus`, `SqliteStore`, `ProspectorRunner` sẽ gây lỗi chung cho **cả Crypto lẫn Forex** (ví dụ: xử lý crash/restart, mất đồng bộ `LivePositionState`, lỗi `interface/mod.rs` nối với `bot_desktop_client`, hay cơ chế tick/bar dispatch) để vá tận gốc trước hoặc gộp vào bộ Port chung.
2. **Kiến trúc "Đa Đầu Đọc Dữ Liệu" (Multi-Data-Reader):**
   * Định hình chuẩn dữ liệu chung giữa các nguồn (`Binance`, `cTrader`, `File CSV/Parquet`, `IBKR`, `VN30F CTCK`...) — đặc biệt là khi **nghiên cứu đọc data từ nguồn A nhưng sau này chạy ở sàn B**, hoặc đọc **Tick thô vs Nến `M1`**.
3. **Chi tiết luồng Tick-Level Trailing SL trong `bot_engine`:**
   * Hiện `AssetActor` đang chỉ có kênh `data_rx: broadcast::Receiver<(Candle, bool)>` (chạy theo nến `1m`). Để chạy Trailing SL theo từng Tick (nhưng vẫn giữ Indicator ở `1m`), ta cần thiết kế thêm kênh `tick_rx` hay cơ chế truyền `LiveQuote` nào cho gọn, không nghẽn `EventBus` và không làm nặng nhánh Crypto cũ?
4. **Cấu trúc cấu hình đa sàn & giao tiếp với `bot_desktop_client`:**
   * Thiết kế cấu hình tài khoản/sàn (`accounts.toml` / DB profiles) và giữ hợp đồng JSON/Event ổn định với Tauri UI khi có thêm tài khoản Forex (`Lot`, `Balance USD`, `Spread`, `Weekend/Closed Status`).
5. **Quy trình kiểm chứng `cTrader Open API` thực tế:**
   * Xác minh chi tiết từng protobuf message của Spotware (`ProtoOAGetTrendbarsReq`, `ProtoOASpotEvent`, `ProtoOANewOrderReq`, `ProtoOAAmendPositionSLTPReq`, `ProtoOAReconcileReq`) bằng một bản probe tối giản trên tài khoản Demo IC Markets trước khi đóng khung kiến trúc lớn.

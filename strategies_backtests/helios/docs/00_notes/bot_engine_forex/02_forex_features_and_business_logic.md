# 📋 Danh Sách Chi Tiết Features & Business Logic Liên Quan Tới Forex (`bot_engine`)

> ⚠️ **TRẠNG THÁI:** `DRAFT / LIVING NOTES` — Bản kiểm kê nghiệp vụ & tính năng cần có khi mở rộng `bot_engine` sang Forex (trọng tâm triển khai đầu tiên: **`cTrader Open API` / IC Markets**, nhưng thiết kế đủ tổng quát cho các sàn Forex khác trong tương lai).

---

## 🔹 Nhóm F1: Mô Hình Dữ Liệu, Định Danh Đa Sàn & Thông Số Hợp Đồng

### F1.1. Định danh Đa Sàn & Đa Đầu Đọc (`BrokerId` / `DataSourceId`)
* **Mục đích:** Tách biệt hoàn toàn dữ liệu nến và DNA tối ưu giữa các sàn/môi trường (`"binance_futures"`, `"ctrader_icmarkets_demo"`, `"ctrader_icmarkets_live"`, `"oanda_practice"`, `"csv_local"`...).
* **Business Logic:**
  * Mọi truy vấn `CandleRepository` và `StrategyRepository` hỗ trợ namespace theo `(broker_id, symbol)` (có fallback tương thích ngược về `"binance"` cho dữ liệu cũ).
  * Ngăn tuyệt đối việc lấy nến `EURUSD` của sàn A đè lên sàn B, hoặc lấy DNA tối ưu ở sàn phí thấp đem chạy ở sàn spread cao.

### F1.2. Mở rộng `CandleExtras` cho Dữ Liệu Forex ([`models.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs#L7-L15))
* **Mục đích:** Lưu vết chi phí spread thực tế của thị trường Forex ngay trên chuỗi nến `1m` phục vụ backtest/paper sát thực tế.
* **Trường mở rộng đề xuất (tất cả là `Option<f64>`, `#[serde(default)]`):**
  * `spread_close: Option<f64>`: Độ giãn Bid–Ask tại thời điểm đóng nến `1m` (đơn vị giá).
  * `spread_max: Option<f64>`: Độ giãn Bid–Ask lớn nhất trong phút đó (phát hiện các cú giãn spread giờ giao phiên / ra tin).
  * Giữ `taker_buy_volume = None` cho Forex Spot/CFD; `volume` chứa `Tick Volume` (số lần nhảy giá).

### F1.3. Chuẩn Hóa Thông Số Hợp Đồng Forex (`ForexInstrumentSpec`)
* **Mục đích:** Thay thế các giả định Crypto của `MarketFilter` (`min_notional = $21`, `step_size` kiểu coin).
* **Thông số lấy động từ `ProtoOASymbolByIdRes` (cTrader) hoặc cấu hình sàn:**
  * `symbol_id: i64` (ID nội bộ của sàn nếu sàn dùng ID số như cTrader) & `symbol_name: String`.
  * `base_currency: String` (VD: `EUR`), `quote_currency: String` (VD: `USD` hoặc `JPY`, `GBP`).
  * `digits: u32` (5 số cho `EURUSD`, 3 số cho `USDJPY`, 2 số cho `XAUUSD`) & `pip_position: u32`.
  * `contract_size: f64` (`100_000.0` units = 1.0 standard lot Forex; `100.0` oz cho `XAUUSD`).
  * `min_volume_units`, `max_volume_units`, `volume_step_units` (VD: `0.01 lot = 1,000 units`; lưu ý đặc thù cTrader Open API truyền volume theo **centi-units**, tức `1,000 units` = `100,000` trong protobuf!).
  * `stops_level_points: u32` / `min_sl_distance`: Khoảng cách tối thiểu giữa giá thị trường và SL/TP theo luật sàn.

---

## 🔹 Nhóm F2: Lớp Giao Tiếp `cTrader Open API` (WebSocket + Protobuf)

### F2.1. Protobuf Codegen & Transport Cô Lập (`brokers/ctrader/`)
* Biên dịch bộ `.proto` chính chủ từ `spotware/openapi-proto-messages` bằng `prost` thành module độc lập.
* Đóng gói `ProtoMessage` frame với `client_msg_id` (Correlation ID) để ghép đúng Request $\leftrightarrow$ Async Response trên cùng một kết nối WebSocket (`wss://live.ctraderapi.com:5035` / `demo.ctraderapi.com:5035` — JSON/Protobuf port tương ứng theo tài liệu Spotware).

### F2.2. Quản Lý Phiên & OAuth2 Auto-Refresh (`CTraderAuthManager`)
* **Business Logic bắt buộc của cTrader:**
  * `access_token` có vòng đời giới hạn (**~30 ngày** / `2,628,000` giây).
  * Phải lưu cặp `(access_token, refresh_token, expires_at)` an toàn và tự động gọi `ProtoOARefreshTokenReq` (hoặc HTTP OAuth refresh) **trước khi hết hạn**, cập nhật ngay cặp token mới (vì dùng refresh token xong sẽ hủy cặp cũ).
  * Xử lý thông báo lỗi `ProtoOAAccountsTokenInvalidatedEvent` khi token bị thu hồi.
  * Trình tự bắt tay 2 lớp: `ProtoOAApplicationAuthReq` (`client_id`, `client_secret`) $\to$ `ProtoOAAccountAuthReq` (`ctidTraderAccountId`, `access_token`).

### F2.3. Heartbeat, Auto-Reconnect & Resync
* **Heartbeat 10 giây:** Gửi `ProtoHeartbeatEvent` định kỳ ($\le 10$ giây) khi kênh nhàn rỗi để server cTrader không đóng socket.
* **Reconnect & State Resync:** Khi đứt kết nối:
  1. Reconnect với Exponential Backoff (tránh spam auth).
  2. Thực hiện lại chuỗi Application Auth $\to$ Account Auth.
  3. Resubscribe toàn bộ `symbol_id` đang hoạt động.
  4. Tự động kích hoạt `GapFiller` kéo bù nến `M1` bị thiếu + `ProtoOAReconcileReq` đồng bộ lại vị thế/lệnh đang mở.

### F2.4. Bộ Điều Tiết Tốc Độ Riêng (`CTraderRateLimiter`)
* Tách biệt hoàn toàn khỏi `WeightMonitor` (2400/phút) của Binance.
* Quản lý đúng 3 xô (Token Bucket) của cTrader Open API:
  * **Historical Data Bucket:** tối đa **5 req/giây**.
  * **General Request Bucket:** tối đa **50 req/giây**.
  * **Trading / SL-TP Modification Guard:** theo dõi ngưỡng **500 new orders/phút** và **1,000 SL/TP mods/phút** (hoặc 5,000/15 phút) để không bị sàn khóa giao dịch 1 phút.

---

## 🔹 Nhóm F3: Đường Ống Dữ Liệu Forex & Quản Trị Phiên Giao Dịch

### F3.1. Đồng Bộ Nến Lịch Sử `M1` (`CTraderHistoricalSync`)
* Kéo lịch sử 30–90 ngày bằng `ProtoOAGetTrendbarsReq` (`PERIOD_M1`), tự chia chunk thời gian hợp lệ và tuân thủ rate limit `5 req/s`.
* **Giải mã chuẩn xác cấu trúc Trendbar của cTrader:** `low` và `deltaOpen/deltaHigh/deltaClose` được Spotware mã hóa dưới dạng số nguyên nhân $10^5$ $\to$ giải mã chính xác về `f64` theo `digits`, kèm unit test đối chiếu.
* Chuẩn hóa timestamp về **UTC milliseconds** thống nhất với `Candle.timestamp`.

### F3.2. Bộ Đúc Nến Realtime Từ Tick (`TickToM1Aggregator`)
* Lắng nghe `ProtoOASpotEvent` (chứa `bid`, `ask` cập nhật từng tick).
* **Quy tắc nhất quán giá:** Nến `M1` lịch sử của cTrader thường là giá **Bid** $\to$ Aggregator đúc nến `M1` theo giá **Bid** (đồng thời ghi nhận `spread_close`, `spread_max` vào `CandleExtras`, và đếm số lượng tick nhận được trong phút vào `volume`).
* **Xử lý phút khuyết tick (Zero-Tick Minute Edge Case):**
  * Ở Forex, phút nào thanh khoản cực vắng có thể **không có tick nào nhảy**.
  * Dùng cơ chế Timer kiểm tra mốc sang phút `:00` (hoặc xử lý ngay khi nhận tick của phút kế tiếp) để **chốt đúng cây nến của phút trước**, tuyệt đối không gộp 2 phút làm 1 hoặc phát hành nến sai `open_time`.
  * Nếu thị trường đang **đóng cửa (Weekend / Holiday)** $\to$ **KHÔNG đúc nến phẳng giả** đưa vào `Asset` / `SqliteStore` (tránh tạo chuỗi nến `High == Low` giả làm tụt `ATR` về 0!).

### F3.3. Lịch Phiên & Cầu Dao Giãn Spread (`ForexSessionGuard`)
* **Weekend Blackout & Holiday Window:**
  * Nhận diện giờ đóng phiên Forex cuối tuần (khoảng 22:00 UTC Thứ 6 $\to$ 22:00 UTC Chủ Nhật, có xét lịch DST Mỹ/Âu nếu cần).
  * Trong giờ nghỉ: tạm dừng cảnh báo "mất dữ liệu", không đúc nến, chặn gửi lệnh mới.
* **Rollover Spread Guard (Khoảng 21:00–22:15 UTC / 04:00–05:15 sáng VN):**
  * Theo dõi `current_spread` so với `normal_spread` và `ATR_1m`.
  * Khi `current_spread` giãn bất thường vượt ngưỡng cấu hình:
    * Chặn mở lệnh mới (*Spread Veto*) để tránh vừa vào đã âm nặng.
    * Báo cho bộ phận Trailing SL tạm giữ an toàn (đặc biệt với lệnh `SELL` dùng `Ask`) tránh bị quét SL do giãn spread tạm thời.

---

## 🔹 Nhóm F4: Business Logic Thực Thi, Sizing & Trailing Forex

### F4.1. Quy Đổi Lot, Pip Value & Margin (`ForexPositionSizer`)
* **Khác biệt gốc rễ với Crypto:** Không tính `qty = notional_usd / price`.
* **Công thức chuẩn Forex:**
  * Tính rủi ro bằng tiền (`risk_amount_usd = equity * effective_equity_risk`).
  * Quy đổi giá trị 1 đơn vị biến động giá của cặp tiền về đồng tiền tài khoản (`Account Currency`, mặc định `USD`):
    * Cặp đuôi `USD` (`EURUSD`, `GBPUSD`, `XAUUSD`): `1 unit * 1$ price move = $1` $\to$ `units = risk_usd / |Entry - SL|`.
    * Cặp đầu `USD` (`USDJPY`, `USDCAD`, `USDCHF`): `units = (risk_usd * current_price) / |Entry - SL|`.
    * Cặp chéo (`EURGBP`, `EURJPY`, `GBPJPY`): cần tỷ giá cặp quy đổi (`GBPUSD` hoặc `USDJPY`) tại thời điểm đặt lệnh để quy ra USD!
  * Kiểm tra giới hạn ký quỹ: `required_margin = (units * base_to_usd_rate) / effective_leverage <= equity * max_cap_fraction * 0.95`.
  * Làm tròn xuống `volume_step` (`0.01 lot = 1,000 units`); nếu `< min_volume` $\to$ hủy lệnh (Capital Starvation Guard).

### F4.2. Thực Thi Lệnh & Bất Biến "Zero Naked SL Gap" Trên cTrader (`CTraderExecutionEngine`)
* Implement trait [`ExecutionEngine`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/engine.rs#L11-L81) để gắn mượt vào `AssetActor`.
* **Xử lý quy tắc riêng của cTrader Market Order:**
  * `ProtoOANewOrderReq` cho lệnh `MARKET` không nhận giá `stopLoss` tuyệt đối trực tiếp, mà hỗ trợ `relativeStopLoss` (tính theo bội số `1/100,000` đơn vị giá).
  * **Quy trình 2 bước nguyên tử đảm bảo an toàn:**
    1. *Bước 1 (Khi gửi Market Order):* Tính trước khoảng cách SL an toàn (`|intended_price - sl_price|`) chuyển sang `relativeStopLoss` đính kèm ngay vào lệnh `MARKET` (đảm bảo **ngay tại mili-giây khớp lệnh trên sàn đã có SL bảo vệ**, không bị hở vị thế!).
    2. *Bước 2 (Ngay khi nhận `ProtoOAExecutionEvent` với giá khớp thực tế `filled_price`):* Nếu giá khớp bị trượt so với giá dự kiến làm `SL thực tế trên sàn` lệch khỏi `sl_price` cấu trúc (hoặc chưa đúng bước làm tròn `digits`), gửi ngay `ProtoOAAmendPositionSLTPReq` để ghim lại đúng `sl_price` & `tp_price` mục tiêu.

### F4.3. Luật 2 Giá (Bid/Ask) & Tick-Level Trailing Debouncer
* **Theo dõi giá kích hoạt chính xác:**
  * Vị thế **BUY (Long):** Đóng lệnh ở giá **Bid** $\to$ Peak High Watermark tính theo `Bid`, kiểm tra SL/TP theo `Bid`.
  * Vị thế **SELL (Short):** Đóng lệnh ở giá **Ask** $\to$ Peak High Watermark tính theo `Ask`, khi tính giá `SL_mới` phải bảo đảm `SL_mới >= Ask_hiện_tại + stops_level + buffer`.
* **Chốt lọc Trailing Debouncer (Chống spam API & `INVALID_STOPS`):**
  * Cập nhật Peak liên tục trong RAM theo từng Tick.
  * Chỉ gọi `ProtoOAAmendPositionSLTPReq` lên sàn khi **thỏa cả 4 điều kiện**:
    1. **Monotonic Ratchet Guard:** `SL_mới` tốt hơn `SL_cũ` (tuyệt đối không lùi).
    2. **Min-Step Filter:** Độ dịch `|SL_mới - SL_cũ| >= min_trail_step` (VD: $\ge 1.0\text{ pip}$ hoặc $\ge 10\%$ khoảng SL).
    3. **Broker Distance Guard:** Khoảng cách từ giá đóng lệnh (`Bid` cho Long, `Ask` cho Short) tới `SL_mới` $\ge \max(\text{stops\_level}, \text{min\_buffer})$.
    4. **Rate Throttle:** Khoảng thời gian từ lần sửa SL gần nhất $\ge \text{min\_amend\_interval\_ms}$ (VD: 1,000–2,000 ms).

### F4.4. Hạch Toán PnL Ròng Forex & Đồng Bộ Vị Thế (`Reconciliation`)
* **Tính PnL Ròng thực tế khi đóng lệnh (`PaperTradeRecord`):**
  * Lấy trực tiếp `grossProfit`, `commission`, `swap` từ `ProtoOADeal` / `ExecutionEvent` của cTrader (quy đổi chính xác về Account Currency `USD`), tránh tự ước lượng sai khác so với sao kê sàn.
* **Khôi phục khi khởi động lại (`Adopt & Protect`):**
  * Gọi `ProtoOAReconcileReq` khi bot start/reconnect để đọc toàn bộ vị thế đang mở + pending orders trên tài khoản cTrader, dựng lại `LivePositionState` và bảo đảm mọi vị thế mở đều có SL bảo vệ.

---

## 🔹 Nhóm F5: Mô Hình Chi Phí & Giả Lập Forex Cho Paper / Optimizer

### F5.1. `ForexCostProfile` (Thay cho tham số Crypto cố định)
* Tách cấu hình chi phí sàn Forex thành struct độc lập (hỗ trợ cả `PaperEngine` lẫn `ProspectorRunner` sau này):
  * `commission_per_million_usd: f64` (VD: `$30 / $1M` = `$3 / $100k` mỗi chiều trên IC Markets cTrader).
  * `fallback_spread_points: f64` (dùng khi nến lịch sử không có `extras.spread_close`).
  * `leverage: f64` (VD: `500.0`).
  * `swap_long_points` / `swap_short_points` (tính phí qua đêm lúc Rollover nếu giữ lệnh qua ngày).

### F5.2. Mô Phỏng Khớp Lệnh `Bid/Ask` Cho `ForexPaperSimulator`
* Khác với `PaperTrader` hiện tại (khớp 1 giá Close + `% fee`):
  * Khi **BUY mở lệnh** hoặc **SELL đóng lệnh / dính SL Short**: khớp theo giá **`Ask = Mid/Bid + Spread`**.
  * Khi **SELL mở lệnh** hoặc **BUY đóng lệnh / dính SL Long**: khớp theo giá **`Bid`**.
  * Trừ commission 2 chiều theo notional USD (hoặc lot) và kiểm tra ký quỹ theo đòn bẩy thực tế của tài khoản Forex.

# 📋 Bản Mô Tả Tổng Thể Kiến Trúc & Nghiệp Vụ `trading_bot::bot_engine`

> **Trạng thái:** Bản mô tả tổng hợp (Living Document — tích hợp bản gốc + các cập nhật mới nhất về Đa Sàn, Dữ liệu API Sàn, Realtime Trailing SL, Quản lý RAM & Kiểm chứng Resample).  
> **Quy ước nhãn:** `[GỐC]` = Ý ban đầu của bạn · `[BỔ SUNG]` = Điểm mới vừa tích hợp & tư vấn bổ sung · `[CẦN CHỐT]` = Điểm sẽ bàn sâu ở các chủ đề tiếp theo.

---

## 1. Cấu Trúc Phân Cấp: Sàn (`Exchange`) ➔ Tài Sản (`Asset`)
- `[GỐC]` **Quản lý theo từng cặp `(Sàn, Asset)`:** `bot_engine` quản lý các bot giao dịch độc lập theo từng Asset của từng Sàn.
- `[GỐC]` **Trong cùng 1 Sàn:**
  - Mỗi Asset **độc lập hoàn toàn** với nhau về dữ liệu thị trường (`Market Data`), bộ `DNA`, vị thế (`Position`) và quản trị rủi ro (`Realtime Risk`).
  - Các Asset trong cùng 1 Sàn **chia sẻ chung** thông tin tài khoản người dùng của sàn đó (ví tổng `Wallet / Available Balance`, trạng thái tài khoản, kết nối tài khoản) và hạn mức gọi API (`Rate Limit / WeightMonitor`).
- `[BỔ SUNG]` **Bộ điều phối cấp Sàn (`ExchangeAccountCoordinator`):** Vì các Asset trong cùng 1 sàn dùng chung ví tổng và Rate Limit ➔ Cần 1 lớp điều phối ở cấp Sàn để chống tranh chấp ký quỹ khi nhiều Asset cùng vào lệnh một lúc và chống vượt giới hạn API (Ban IP).
- `[GỐC]` **Giữa các Sàn khác nhau:**
  - Sàn A cùng các Asset của nó **độc lập 100%** với Sàn B cùng các Asset của Sàn B.
  - Đặc thù thị trường khác nhau hoàn toàn: **Forex** $\neq$ **Chứng khoán** $\neq$ **Crypto Futures Derivatives**.
- `[GỐC]` **Cấu hình (`Config Setting`) & Môi trường (`Environment`):**
  - Mỗi `(Sàn, Asset)` có bộ `Config Setting` riêng ➔ **Lưu vào Database**.
  - Thông tin đăng nhập / `API Key` / `Secret Key` của từng sàn ➔ **Quản lý qua biến môi trường (`.env`)**.
  - Chỉ phục vụ 1 người dùng duy nhất (cá nhân) ➔ **Không làm** hệ thống đăng ký tài khoản / phân quyền (`Authentication / Authorization`).

---

## 2. Đồng Bộ Đầy Đủ Thông Tin Sàn, Tài Khoản & Asset (Hằng Ngày + Realtime)
- `[GỐC]` `bot_engine` đọc mọi thông tin của Sàn và của từng Asset ➔ **Lưu vào Database và tự động cập nhật hằng ngày**.
- `[BỔ SUNG]` **Lấy ĐỦ các trường dữ liệu hữu ích từ API/WebSocket của từng sàn (không bỏ sót như bản demo cũ):**
  - **Cấp Sàn (`Exchange Info`):** Hạn mức `rateLimits` thật của sàn, chênh lệch đồng hồ `serverTime` (chống lỗi lệch giờ `-1021`), trạng thái hỗ trợ Multi-Asset Margin.
  - **Cấp Tài khoản (`Account Info` & `Account Balance`):** Quyền giao dịch (`canTrade`), cấp phí (`feeTier`, phí `Taker/Maker` thật theo tài khoản), tổng số dư ví (`totalWalletBalance`), số dư khả dụng (`availableBalance`), tổng ký quỹ duy trì (`totalMaintMargin`), tổng lời/lỗ thả nổi (`totalUnrealizedProfit`).
  - **Cấp Asset (`Symbol Info`, `Leverage Brackets`, `Ticker 24h`, `BookTicker`):**
    - Trạng thái giao dịch (`status == TRADING` mới cho trade, nếu sàn sắp bảo trì/delist thì chặn).
    - Quy tắc khớp lệnh: `tickSize`, `stepSize`, `minQty`, `maxQty`, `MARKET_LOT_SIZE`, `minNotional`, `PERCENT_PRICE`, `MAX_NUM_ALGO_ORDERS`.
    - Bảng đòn bẩy & ký quỹ: `initialLeverage` (đòn bẩy tối đa theo từng bậc vốn `notionalCap`), `maintMarginRatio (MMR)`.
    - Thanh khoản & giá: `quoteVolume 24h`, `bestBid / bestAsk` (tính `Spread %`), `markPrice`, `fundingRate / nextFundingTime`.
- `[GỐC]` **Cổng kiểm tra thanh khoản (`Liquidity Gate`):** Kiểm tra Asset có đủ thanh khoản (Volume & Spread đạt chuẩn) hay không ➔ **Đủ mới cho phép `Enable` bot giao dịch**.

---

## 3. Chiến Lược `Helios`, Thông Số Vào Lệnh & Quy Tắc `Order Sizing`
- `[GỐC]` **Chiến lược mặc định duy nhất:** Có trường chọn `strategy`, hiện chỉ có **`Helios`** và là mặc định (`Default`). `Helios` là logic giao dịch chung cho mọi Asset/Sàn/Thị trường miễn là có đòn bẩy cao và đủ thanh khoản.
- `[GỐC]` **Thông số vào lệnh (`User Input` hoặc `Default`):**
  - Người dùng điền các thông số vào lệnh; nếu không điền thì lấy mặc định (`Default`):
    - **Kích thước lệnh (`Size`)**: mặc định (ví dụ `10%` vốn cấp cho Asset).
    - **Đòn bẩy thường (`Standard Leverage`)**: cho lệnh bình thường.
    - **Đòn bẩy cực đại (`Nuke Leverage`)**: mặc định tự lấy **đòn bẩy cao nhất mà sàn cho phép trên Asset đó** (theo đúng bậc vốn `notionalCap` trong bảng `Leverage Brackets`).
- `[GỐC + BỔ SUNG]` **Quy tắc nâng lên `Min Size` kèm Chốt Chặn An Toàn:**
  - Nếu `Size` mặc định (`10%`) nhỏ hơn `Min Size` / `Min Notional` của Asset ➔ Tự động chọn giá trị cao hơn là **`Min Size` của Asset**.
  - `[BỔ SUNG - CHỐT AN TOÀN]` Chỉ cho phép nâng lên `Min Size` khi thỏa mãn đồng thời: **(1)** Đủ ký quỹ trong phần vốn cấp riêng của Asset; **(2)** Mức lỗ tối đa nếu chạm SL không vượt quá trần rủi ro cho phép; **(3)** Điểm SL không vượt quá Giá Thanh Lý (`Liquidation Price`). Nếu vi phạm ➔ **Từ chối lệnh (`VETO`)** và báo vốn cấp quá nhỏ.

---

## 4. Quản Lý Dữ Liệu Thị Trường (`Market Data`) & Kiểm Chứng `Resample`
- `[GỐC]` **Mục đích duy nhất của `Market Data`:** Chỉ dùng để giám sát vị thế và chạy `GA Optimizer`. Không lưu trữ lâu dài vì API/WebSocket dễ dàng lấy dữ liệu lịch sử, realtime và lấp khoảng trống (`Fill Gap`).
- `[GỐC + BỔ SUNG]` **Tự động xóa dữ liệu quá hạn — Chạy 1 lần mỗi ngày (`Daily Cleanup`):**
  - Ví dụ dùng `31 ngày` nến `1m` gần nhất để chạy `GA Optimizer` ➔ Mọi nến cũ từ ngày thứ `32` trở về trước sẽ bị đẩy ra khỏi bộ đệm và **chạy lệnh `DELETE` xóa khỏi Database 1 lần mỗi ngày** cho nhẹ ổ cứng.
- `[BỔ SUNG]` **Chính sách đối với `Polars` và hàm `Resample` mới:**
  - Hướng đi dài hạn là giảm/loại bỏ sự cồng kềnh của `Polars` để nhẹ RAM và tăng tốc độ.
  - **Tuy nhiên hiện tại CHƯA vội bỏ `Polars`:** Cần giữ cơ chế chọn backend linh hoạt (`Polars` mặc định $\leftrightarrow$ `fast_resample_ohlcv` Rust thuần) và **chỉ chuyển hẳn sang hàm mới sau khi bên nhánh `OPT:Ferro_trade` kiểm chứng xong 100% độ chính xác 1:1 và hiệu năng so với `Polars` / `pandas` (`backtesting.py`)**.

---

## 5. Bộ Tối Ưu Hóa `GA Optimizer`, Quản Lý `DNA` & Chống Tràn RAM (`BSOD Prevention`)
- `[GỐC]` **Mỗi `(Sàn, Asset)` có 1 bộ `DNA` riêng:** Sau mỗi lần chạy `GA Optimizer`, bộ `DNA` tối ưu mới nhất được lưu ngay vào Database.
- `[GỐC]` **2 chế độ chạy `GA Optimizer` tùy tài nguyên máy:**
  1. **Chế độ Hàng đợi (`Queue`):** Chạy tuần tự từng Asset một (mặc định cho máy giới hạn CPU/RAM).
  2. **Chế độ Song song (`Parallel`):** Cho phép nhiều Asset cùng chạy GA song song (mở tùy chọn khi đủ CPU/RAM).
- `[GỐC + BỔ SUNG]` **Dọn sạch RAM & Phòng chống Màn Hình Xanh Windows (BSOD) `[CẦN CHỐT CHI TIẾT Ở CHỦ ĐỀ 5]`:**
  - Ngay sau khi chạy xong `GA Optimizer` cho 1 Asset, **toàn bộ dữ liệu tạm trong RAM (`DataFrame`, `GlobalCache`, `Prospector`, mảng nến 31 ngày) phải được giải phóng sạch 100%**, chỉ giữ lại chuỗi `DNA` nhỏ gọn đã lưu xuống DB.
  - Bổ sung bộ cấp phát `mimalloc` (trả RAM ngay về Windows OS, chống phân mảnh) + **Cầu dao Giám sát RAM (`Memory Guard`)** tự tạm hoãn GA nếu RAM trống dưới ngưỡng an toàn.

---

## 6. Vị Thế, `Realtime Trailing SL` (Live & Paper) & Lịch Sử Giao Dịch
- `[GỐC]` Mỗi Asset tự quản lý độc lập vị thế (`Position`) và rủi ro thời gian thực (`Realtime Risk`), có liên kết (`Relationship`) rõ ràng tới thông tin Sàn quản lý nó.
- `[BỔ SUNG]` **Thiết kế `Realtime Trailing SL` cho cả bản LIVE lẫn bản Paper (`walk_forward_smart_seed`) `[CẦN CHỐT CHI TIẾT Ở CHỦ ĐỀ 2]`:**
  - Hiện tại Trailing SL mới chỉ chạy khi **đóng nến `1m`** (quá chậm nếu giá giật mạnh trong 60 giây).
  - Cần thiết kế cơ chế **Trailing SL thời gian thực (Intra-bar)** dựa trên luồng giá realtime (`MarkPrice` / `Tick Bid-Ask`) có lọc chống spam API trên bản LIVE, và cơ chế mô phỏng tương ứng (không dính Lookahead Bias) trên bản Paper / `walk_forward_smart_seed`.
- `[GỐC]` **Lịch sử giao dịch (`Trade History`) & Thống kê (`Stats`):**
  - Hiện tại tạm thời **chỉ đọc từ sàn khi cần** (chưa ưu tiên xây bảng lưu sâu).
  - Tương lai sẽ lưu chuẩn hóa để làm **Báo cáo Thuế (`Tax Report`)** và **bằng chứng giao dịch (`Proof`)**.

---

## 7. Kiến Trúc Mở Rộng Đa Sàn / Đa Asset (`Plug-and-Play Architecture`)
- `[GỐC]` Toàn bộ hệ thống quản lý **Sàn (`Exchange`)**, **Tài sản (`Asset`)** và **REST / WebSocket API** phải thiết kế theo Design Pattern cắm-rút (`Ports & Adapters` / `Plugin Registry`) để khi gắn thêm sàn mới (như **cTrader Forex**, **Chứng khoán**, **Sàn Crypto khác**) hoặc Asset mới thì **chỉ việc cắm module mới vào mà hệ thống cũ không bị gãy**.

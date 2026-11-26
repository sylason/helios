# 🔄 BẢN TÍCH HỢP TOÀN DIỆN LUỒNG LOGIC THỰC THI (`bot_engine` — MASTER LOGIC FLOW)

> **Mục đích file này:** Tích hợp đầy đủ **3 nguồn**:  
> 1. **Code hiện tại đang chạy** *(cập nhật tới Chặng `5A-Clean` & nhánh `OPT:Ferro_trade`)*  
> 2. **Yêu cầu trong `Description.md`** *(Đa Sàn, Đa Asset, Đa Thị Trường, Chống tràn RAM)*  
> 3. **Thực tế API/WebSocket Sàn & Tư vấn kiến trúc chuẩn Production**
>
> **Quy ước ký hiệu siêu dễ đọc:**  
> - Mũi tên **`➔`** = Bước tiếp theo trong dòng chảy thực thi.  
> - Chú thích **`(...)`** ngay sau tên hàm/khái niệm = Giải thích bình dân chức năng của nó.  
> - **`[GIỮ TỪ CODE CŨ]`** = Cơ chế tốt đang có trong code, cần giữ lại.  
> - **`[SỬA LỖI P0]`** = Lỗi nghiêm trọng trong code cũ bắt buộc phải sửa.  
> - **`[BỔ SUNG MỚI]`** = Tính năng/chốt chặn mới thêm vào từ `Description.md` & thực tế sàn.  
> - **`[LỖ HỔNG / CẦN THẢO LUẬN]`** = Điểm bất cập hoặc bài toán khó cần bàn sâu ở các chủ đề tiếp theo.

---

# 🟢 LUỒNG 1: Khởi Động Hệ Thống, Đồng Bộ Sàn/Asset & Bảo Trì Hằng Ngày (`Boot & Daily Sync Flow`)

### A. Luồng Khởi Động & Tác Vụ Bảo Trì 1 Lần / Ngày (Tích hợp mới)
`Bật bot_engine`
➔ `Đọc file .env` *(lấy danh sách API Key / Secret Key của từng Sàn đã khai báo: Binance, cTrader...)*
➔ `Khởi tạo SQLite DB` *(mở kho lưu trữ trung tâm — mọi thao tác đọc/ghi đĩa phải chạy trên luồng nền `spawn_blocking` để không làm đơ bot `[SỬA LỖI P0]`)*
➔ `Với mỗi Sàn đã kích hoạt (ví dụ: Binance Futures)`:
  - `[BỔ SUNG MỚI]` `Đồng bộ đồng hồ máy với serverTime của Sàn` *(tránh lỗi lệch giờ Windows `-1021`)*
  - `[BỔ SUNG MỚI]` `Gọi API Exchange Information (/fapi/v1/exchangeInfo)` ➔ Lấy & lưu vào DB:
    - Hạn mức `rateLimits` thật của sàn ➔ Khởi tạo **1 bộ `WeightMonitor` dùng chung toàn Sàn** *(có khóa đặt chỗ trước `Atomic Pre-Reserve` để nhiều Asset không gọi dồn dập làm Ban IP `[SỬA LỖI P0]`)*
    - Danh sách toàn bộ Asset: `status (TRADING hay bảo trì)`, `baseAsset`, `quoteAsset`, `marginAsset`, `pricePrecision`, `quantityPrecision`, `PRICE_FILTER (tick_size)`, `LOT_SIZE (step_size, min_qty, max_qty)`, `MARKET_LOT_SIZE`, `MIN_NOTIONAL`, `PERCENT_PRICE`, `MAX_NUM_ALGO_ORDERS`
  - `[BỔ SUNG MỚI]` `Gọi API Account Information & Futures Balance` ➔ Lấy & lưu vào bộ nhớ Cấp Sàn:
    - `canTrade (tài khoản có bị khóa trade không)`, `feeTier`, `multiAssetsMargin`, `totalWalletBalance`, `availableBalance`, `totalMaintMargin`, `totalUnrealizedProfit`
  - `[BỔ SUNG MỚI]` `Gọi API Commission Rate (/fapi/v1/commissionRate)` ➔ Lấy phí `Taker / Maker` thật theo cấp VIP tài khoản *(không gán cứng `0.04%`)*
  - `[BỔ SUNG MỚI]` `Gọi API Leverage Brackets (/fapi/v1/leverageBracket)` ➔ Lưu bảng đòn bẩy tối đa theo từng mức vốn (`initialLeverage`, `notionalCap`, `maintMarginRatio MMR`) vào DB
  - `[BỔ SUNG MỚI]` `Gọi API Ticker 24h & BookTicker` ➔ Lấy `quoteVolume 24h` và `bestBid / bestAsk (Spread %)` lưu vào DB *(phục vụ Cổng Kiểm Tra Thanh Khoản)*
➔ `[BỔ SUNG MỚI]` `Bật Đồng hồ Bảo Trì Hằng Ngày (Daily Maintenance Job — chạy 1 lần mỗi 24h lúc 00:05 UTC)`:
  1. Cập nhật lại toàn bộ thông tin Sàn, Asset, Phí, Brackets, Thanh khoản vào DB.
  2. Chạy đúng 1 lệnh `DELETE` xóa sạch các cây nến `1m` đã quá hạn (`> 32 ngày`) khỏi bảng `candles_1m` + thu gọn file DB nhẹ nhàng (`PRAGMA incremental_vacuum`).

### B. Luồng Người Dùng Bấm Bật (`Enable`) 1 Asset Cụ Thể
`Người dùng chọn Enable (Sàn X, Asset Y)`
➔ `[BỔ SUNG MỚI]` **Cổng Kiểm Tra Thanh Khoản & Trạng Thái (`Liquidity & Status Gate`):**
  - Kiểm tra `status == TRADING` **VÀ** `Volume 24h >= Ngưỡng tối thiểu` **VÀ** `Spread % <= Ngưỡng tối đa`
  - Nếu **KHÔNG ĐẠT** ➔ `Từ chối bật bot & báo rõ lý do cho người dùng`
➔ `[BỔ SUNG MỚI]` **Nạp Cấu Hình (`Config Setting`) của `(Sàn X, Asset Y)` từ DB:**
  - Nếu người dùng đã tự điền ➔ Dùng thông số người dùng.
  - Nếu chưa điền ➔ Tự động gán **Mặc định (`Default`)**:
    - `Strategy` = `Helios` *(chiến lược duy nhất hiện tại)*
    - `Order Size %` = `10%` *(vốn cấp cho Asset)*
    - `Standard Leverage` = mức đòn bẩy mặc định (ví dụ `20x`, bị kẹp không vượt quá `Max Leverage` của Asset)
    - `Nuke Leverage` = **`Max Leverage` cao nhất của Asset đó trên Sàn** *(lấy từ bảng `Leverage Brackets` đúng với mức vốn của Asset)*
➔ **Thiết Lập Tài Khoản Asset Trên Sàn:**
  - Đặt chế độ ký quỹ `ISOLATED` *(cháy Asset này không ảnh hưởng ví tổng)* + Đặt `Standard Leverage`
  - `[SỬA LỖI P0 — BỎ CLEAN SLATE]` **KHÔNG** hủy lệnh hay bán tháo vị thế đang mở lúc khởi động!
  - Thay bằng **`Adopt & Protect` (Tiếp quản & Bảo vệ):** `Đọc vị thế đang mở thực tế trên Sàn + Đọc lệnh Algo SL/TP đang mở trên Sàn + Đọc metadata (initial_sl_price, opening_playbook_tag, highest_favorable_price) trong SQLite` ➔ Ghép lại thành trạng thái sống để bảo vệ tiếp không bị tụt SL!
➔ **Đồng Bộ Dữ Liệu Nến `1m` (`Market Data Sync`):**
  - `ensure_history(31 ngày)` *(kiểm tra tính liên tục thời gian trong DB, nếu thiếu hoặc có lỗ hổng ở giữa thì tải bù từ API `[SỬA LỖI Gap Skip Trap]`)*
  - `fill_gap()` *(tải bù các nến thiếu từ nến mới nhất trong DB tới giây hiện tại)*
➔ **Kết Nối WebSocket Cấp Sàn (Dùng Chung — Không Mở N Kết Nối Rời):**
  - Đăng ký động (`Dynamic SUBSCRIBE`) kênh nến `1m` + kênh giá thời gian thực (`MarkPrice` / `Tick Bid-Ask`) của Asset Y trên kết nối WebSocket dùng chung của Sàn X.
  - `[SỬA LỖI P0]` Mọi kết nối WebSocket đều gắn **`Heartbeat Watchdog` + `Auto-Reconnect`**: Nếu mất kết nối hoặc quá `120 giây` không thấy tín hiệu ➔ Tự ngắt, kết nối lại, tự chạy `fill_gap()` bù nến bị lỡ và đối chiếu lại (`Reconcile`) vị thế/SL trên sàn!
➔ `[GIỮ TỪ CODE CŨ]` **Kiểm Tra Độ Tươi `DNA` (`DNA Freshness Guard`):**
  - Đọc `DNA` của `(Sàn X, Asset Y, Helios)` trong SQLite:
  - Nếu **Còn tươi (`< 15 phút`)** **VÀ** **Khớp chữ ký cấu trúc Helios hiện tại (`dna_signature`)** ➔ Nạp ngay vào `AssetActor` ➔ Vào trạng thái **`TRADING`**!
  - Nếu **Chưa có / Đã cũ / Sai chữ ký cấu trúc** ➔ Đẩy vào Luồng 2 (`GA Optimizer`) để tìm `DNA` mới trước khi mở lệnh!

> ⚠️ **`[LỖ HỔNG / CẦN THẢO LUẬN]` ở Luồng 1:**
> - Nếu Asset có vị thế cũ được `Adopt & Protect` lúc bật bot nhưng chưa có `DNA` tươi: Bot vẫn phải **quản lý SL/TP bảo vệ vị thế cũ ngay lập tức** trong khi chờ `GA Optimizer` chạy ngầm, tuyệt đối không để vị thế cũ không ai canh trong lúc chờ GA!

---

# 🧬 LUỒNG 2: Chạy `GA Optimizer`, Cổng `WFE Gate` & Dọn Sạch RAM (`Optimization & Anti-BSOD Flow`)

`Đến chu kỳ Re-Optimize (mặc định 4 tiếng/lần) HOẶC Asset mới bật chưa có DNA tươi`
➔ `[BỔ SUNG MỚI]` **Bộ Điều Phối Tối Ưu Hóa (`OptimizerScheduler` — 2 Chế Độ):**
  - Người dùng chọn trong cài đặt hệ thống:
    - **Chế độ 1 (`Queue` — Mặc định an toàn):** Dùng `Semaphore(1)` *(chỉ cho đúng 1 Asset chạy GA tại 1 thời điểm, các Asset khác xếp hàng chờ)*.
    - **Chế độ 2 (`Parallel(k)` — Máy mạnh):** Dùng `Semaphore(k)` *(cho phép tối đa `k` Asset chạy GA song song cùng lúc)*.
  - `[BỔ SUNG MỚI]` **Cầu Dao RAM (`Memory Guard`):** Trước khi cấp phép cho 1 job GA chạy, kiểm tra RAM trống của máy Windows. Nếu RAM trống dưới ngưỡng an toàn (vd `< 2 GB`) ➔ Tạm hoãn job GA (chờ 60s kiểm tra lại), **tuyệt đối không để tràn RAM gây BSOD**!
➔ **Chỉ khi giành được lượt từ `Semaphore` mới bắt đầu nạp dữ liệu lên RAM (Just-In-Time Load):**
  - Truy vấn `31 ngày` nến `1m` của `(Sàn X, Asset Y)` từ `SQLite`.
  - Tạo 1 bản `RuntimeMarketContext` *(cấu trúc chứa phí Taker thật, đòn bẩy thật, `MMR`, `min_order_usd` thật của Asset Y — kế thừa từ Chặng `5A-Clean`)* truyền đồng nhất vào **CẢ Tập Huấn Luyện lẫn Tập Kiểm Định** `[SỬA LỖI P0 Lệch Config]`.
➔ `[GIỮ TỪ CODE CŨ]` **Tách Tập Dữ Liệu (`WFE Split`):**
  - **Tập Huấn Luyện (`In-Sample Train`):** Phần đầu (ví dụ `28 ngày` đầu) ➔ Chạy tiến hóa GA.
  - **Tập Kiểm Định (`Out-Of-Sample Validation`):** `3 ngày cuối (4,320 nến 1m)` ➔ Giữ kín để chấm bài chống học vẹt.
➔ `[GIỮ TỪ CODE CŨ]` **Hạt Giống Thông Minh (`Smart Seeding 0.5%` + `Seed Retirement`):**
  - Xóa file đệm `prospector.db` của chu kỳ cũ *(chống bẫy tê liệt từ chu kỳ 2)*.
  - Nếu có bộ `DNA` vô địch kỳ trước (và chưa bị trượt WFE quá `3 chu kỳ` liên tiếp + khớp `dna_signature`) ➔ Tiêm làm 1 hạt giống vào Thế hệ 0 (`0.5%`), `99.5%` còn lại sinh ngẫu nhiên bằng `LHS`.
  - `[BỔ SUNG MỚI]` Nếu bộ `DNA` cũ đã trượt WFE `>= 3 chu kỳ` liên tiếp ➔ **Tẩy não hạt giống (`Seed Retirement`)**, chạy mới 100% LHS để thoát bẫy cực trị địa phương!
➔ **Chạy Tiến Hóa GA Trên Luồng Độc Lập (`spawn_blocking`):**
  - Chuyển dữ liệu sang backend tính toán *(hiện giữ `Polars` làm chuẩn; chỉ đổi sang `fast_resample_ohlcv` Rust thuần sau khi nhánh `OPT:Ferro_trade` Step 5 kiểm chứng khớp 1:1 với `Polars`/`pandas`)*.
  - Chạy `Prospector::run()` chấm điểm bằng Hàm Fitness 2 pha + Cắt sớm `EarlyTermination` (`Drawdown >= 35%` hoặc quá ít lệnh).
➔ `[GIỮ TỪ CODE CŨ + SỬA LỖI P0]` **Cổng Thẩm Định Thác Nước (`Top-5 Waterfall WFE Gate`):**
  - Lấy **Top 5 bộ DNA** khác biệt tốt nhất (`DnaKey`).
  - Chạy kiểm định lần lượt từng bộ từ Rank 1 ➔ Rank 5 trên `3 ngày cuối` với đúng `RuntimeMarketContext` của Asset đó:
    - Nếu bộ nào chạy kiểm định bị **Lỗi kỹ thuật (`Err`)** ➔ **`[SỬA LỖI P0 — Fail-Closed]` BỎ QUA (`continue`), TUYỆT ĐỐI KHÔNG duyệt deploy mù như code cũ!**
    - Bộ đầu tiên vượt chuẩn (`Trades >= 1` **VÀ** `Return >= 0%` **VÀ** `MaxDD <= 15%`) ➔ **Được Chọn (`Approved Champion`)**!
    - Nếu cả 5 đều trượt: DB chưa từng có DNA ➔ Lấy tạm Rank 1 (`Cold-Start Fallback`); DB đã có DNA cũ ➔ Giữ nguyên DNA cũ & tăng biến đếm `consecutive_wfe_rejections += 1`.
➔ **Lưu `DNA` & Quét Sạch 100% RAM (Chống BSOD):**
  - Lưu bộ `DNA` thắng cuộc (~544 bytes + `dna_signature` + `named_params`) vào bảng `optimized_params` trong SQLite.
  - Gửi thông báo qua kênh `dna_tx (watch::channel)` tới `AssetActor`.
  - **`[BỔ SUNG MỚI]` Dọn Sạch RAM Tức Thì:** `Drop` toàn bộ `Prospector`, `Backtest`, `GlobalCache`, `DataFrame` và mảng 31 ngày nến **TRƯỚC KHI nhả `Semaphore`** cho Asset kế tiếp (kết hợp bộ cấp phát `mimalloc` để ép trả RAM ngay về Windows OS!).
  - **`[SỬA LỖI P0]` Xóa bỏ việc `AssetActor` gọi lại `diagnostic_backtest()` lần thứ 2** khi nhận DNA mới (vừa tốn gấp đôi RAM, vừa chặn luồng xử lý nến!).

> ⚠️ **`[LỖ HỔNG / CẦN THẢO LUẬN]` ở Luồng 2:**
> 1. **Chốt chính sách WFE khi thị trường đi ngang/bão 3 ngày (`val_trades == 0`):** Trong `GEMINI.md` mục 6.3 ghi `N = 0` là PASS phòng thủ, nhưng code hiện tại REJECT `N = 0` để chống DNA ngủ đông. Ta cần chốt 1 chuẩn duy nhất!
> 2. **Cơ chế `Staleness Watchdog` khi WFE trượt nhiều chu kỳ liên tiếp (ví dụ 24h không tìm được DNA mới):** Giữ nguyên DNA cũ đánh 100% size, hay tự co size về 50%, hay chuyển sang chế độ chỉ xem (`Observing`)?

---

# ⚡ LUỒNG 3: Đánh Giá Tín Hiệu Nến `1m`, Tính `Order Sizing` & Đổi Đòn Bẩy (`Candle Eval & Sizing Flow`)

`Nhận nến 1m mới đóng từ WebSocket (hoặc luồng giả lập Walk-Forward)`
➔ **Bước 1 — Nạp Nến An Toàn (`Asset::push_candle`):**
  - `[SỬA LỖI P0]` Nếu là nến mới hơn (`ts > last.ts`) ➔ Đẩy vào cuối hàng đợi RAM. Nếu là nến bù Gap đến muộn (`ts < last.ts`) ➔ Chèn đúng vị trí theo thứ tự thời gian (không vứt bỏ âm thầm như code cũ!). Chỉ tăng `processed_candles_count` khi thực sự chèn nến mới.
  - Lưu cây nến `1m` mới xuống bảng `candles_1m` trong SQLite *(việc xóa nến cũ `> 32 ngày` để Daily Maintenance Job làm 1 lần/ngày cho nhẹ đĩa)*.
  - `[BỔ SUNG MỚI]` Bộ đệm RAM của `AssetActor` chỉ cần giữ lượng nến **vừa đủ Warmup chỉ báo của `Helios`** (ví dụ `14 ngày ~ 20,000 nến` để đủ > 80 nến 4h, thay vì ôm cứng 43,200 nến cho mọi Asset) ➔ Giảm hơn 50% RAM chạy nền! *(Sẽ đo chính xác số nến tối thiểu ở Chủ đề 5 & 6)*.
➔ **Bước 2 — Cập Nhật Trạng Thái Vị Thế & Quét Khớp Lệnh (Paper Mode):**
  - Nếu đang ở **Paper Mode (`walk_forward_smart_seed`)**: Quét High/Low nến vừa đóng kiểm tra **Thanh lý (`Liquidation MMR Watchdog`) `[BỔ SUNG MỚI]`** ➔ Kiểm tra chạm SL / TP (`Pessimistic Dual-Hit`: chạm cả hai thì khớp SL trước).
  - Gọi `sync_and_handle_closed_positions()` *(kiểm tra xem vị thế có vừa đóng không)*.
➔ **Bước 3 — Hỏi Chiến Lược `Helios` (`HeliosBridge::evaluate_live_tick`):**
  - Đồng bộ `RuntimeMarketContext` *(vốn, phí, đòn bẩy, MMR, `min_order_usd`, `exchange_min_sl_pct`)* vào `Helios`.
  - Chạy Resample đa khung thời gian *(dùng `Polars` cho tới khi `fast_resample_ohlcv` được kiểm chứng 1:1)* + tính chỉ báo.
  - Tiêm đầy đủ ngữ cảnh vị thế đang mở (`initial_sl_price` bất biến, `current_sl_price`, `current_tp_price`, `highest_favorable_price`, `pnl`, `pnl_pct` `[SỬA LỖI P1]`) và lệnh vừa đóng gần nhất (`last_closed_trade` đúng `size` thật `[SỬA LỖI P1]`) vào `TickContext`.
  - Gọi `HeliosStrategyV3::next()` ➔ Nhận `Vec<Action>` (`Buy` / `Sell` / `ClosePosition` / `UpdateTradeSlTp`).
➔ **Bước 4 — Lọc Chốt Chặn Tại `AssetActor`:**
  - `[SỬA LỖI P1]` **Cấm vào lại cùng nến (`No Same-Bar Re-entry`):** Lưu `last_closed_bar_idx` để chặn cả trường hợp lệnh bị sàn đóng giữa nến qua WebSocket `account_rx` (vá lỗ hổng bypass cũ!).
  - `[GIỮ TỪ CODE CŨ]` **Cầu dao `EngineCooldownGuard`:** Đang tắt mặc định theo Cooldown B1 (`false`), chỉ bật khi người dùng/config yêu cầu.
➔ **Bước 5 — Tính Khối Lượng Vào Lệnh (`Order Sizing`) & Chốt An Toàn Ký Quỹ (Chỉ áp dụng cho `Buy` / `Sell`):**
  - `[SỬA LỖI P0]` **Cô lập vốn tuyệt đối:** Lấy **Vốn Cấp Riêng của Asset (`AssetCapitalLedger`)**, TUYỆT ĐỐI không lấy `available_balance` của cả ví tổng như code cũ!
  - `[BỔ SUNG MỚI]` **Chọn Đòn Bẩy Theo Loại Lệnh:**
    - Lệnh bình thường ➔ Dùng `Standard Leverage` (của Asset).
    - Lệnh `Nuke` ➔ Dùng `Nuke Leverage` (mặc định = `Max Leverage` hợp lệ theo `Leverage Bracket` của Asset). Nếu trên sàn đang ở đòn bẩy khác ➔ Gọi API đổi đòn bẩy trên Sàn **trước khi gửi lệnh mở**!
  - `[THEO DESCRIPTION.MD + BỔ SUNG AN TOÀN]` **Quy Tắc Nâng Lên `Min Size`:**
    - `target_notional = max(Vốn_Asset * Size%_mặc_định_10% * Leverage, Asset_Min_Notional_Từ_Sàn)`
    - **3 Chốt Chặn An Toàn Bắt Buộc Sau Khi Nâng Lên `Min Size`:**
      1. `Ký quỹ yêu cầu (target_notional / Leverage)` $\le$ `Vốn khả dụng của Asset` **VÀ** $\le$ `95% Free Margin của Ví Tổng Sàn` *(qua `ExchangeAccountCoordinator` giữ chỗ nguyên tử `Check-and-Reserve` `[BỔ SUNG MỚI]`)*.
      2. `Mức lỗ tối đa nếu dính SL` $\le$ `Trần rủi ro tối đa cho phép` *(tránh trường hợp vốn nhỏ mà bị ép nâng Min Size quá lớn dẫn tới cháy 1 lệnh)*.
      3. `Điểm SL` phải nằm an toàn trước `Giá Thanh Lý (Liquidation Price)`.
    - Nếu **Đạt cả 3** ➔ Làm tròn khối lượng `qty` bằng hàm **`FLOOR`** theo `step_size` (`MARKET_LOT_SIZE`) `[SỬA LỖI P1]` (nếu làm tròn xuống khiến `notional < min_notional` thì cộng đúng `+1 step_size` để đạt sàn tối thiểu và kiểm tra lại chốt ký quỹ!).

> ⚠️ **`[LỖ HỔNG / CẦN THẢO LUẬN]` ở Luồng 3:**
> - **Ranh giới ai tính Size: `Helios` hay `bot_engine`?** Hiện tại `Helios::risk` (Chặng 3A & 5A-Clean) đã tự tính `size` dựa trên `risk_per_trade_pct`, `max_margin_pct`, `min_order_usd` rồi trả về số `size` trong `Action::Buy { size }`. Trong khi `Description.md` cũng nói `bot_engine` có quy tắc `default 10%` và tự nâng lên `Min Size`. Ta phải **thống nhất rõ 1 chỗ tính duy nhất (Single Source of Truth)** ở Chủ đề 1 & Chủ đề 6 để 2 bên không tính đè lên nhau!

---

# 🛡️ LUỒNG 4: Khớp Lệnh, `Realtime Trailing SL` (Live & Paper) & Đóng Vị Thế (`Execution & Realtime Trailing SL Flow`)

### A. Mở Vị Thế (`Open Position`)
`Nhận lệnh Buy/Sell đã qua bước Sizing ở Luồng 3`
➔ `[SỬA LỖI P0]` Chỉ khóa cờ **`is_submitting_entry`** *(kèm Timeout Watchdog `10 giây` tự mở khóa & đối chiếu lại với Sàn nếu WS im lặng — KHÔNG khóa cờ này cho lệnh dời SL!)*
➔ Gửi lệnh `MARKET` qua **WebSocket Trade API** *(trên sàn thật)* hoặc khớp ngay *(trên Paper)*
➔ Ngay khi lệnh `MARKET` khớp:
  - `[GIỮ TỪ CODE CŨ]` **Đặt ngay Hard SL (`STOP_MARKET`, `working_type: MarkPrice`, `closePosition: true`):** Thử tối đa `7 lần` với exponential backoff; tự gỡ lỗi trùng `-4061`. **Nếu cả 7 lần thất bại ➔ Bắn ngay lệnh `MARKET` đóng khẩn cấp vị thế (`Emergency Panic Close` qua WS, fallback REST)!**
  - `[SỬA LỖI P0 — BỔ SUNG MỚI]` **Đặt ngay Algo Take Profit (`TAKE_PROFIT_MARKET`, `MarkPrice`, `closePosition: true`)** nếu chiến lược có trả về `tp_price`!
  - `[BỔ SUNG MỚI]` Lưu đầy đủ trạng thái vào bảng **`active_positions` trong SQLite** *(gồm cả `initial_sl_price` bất biến, `current_sl_price`, `current_tp_price`, `opening_playbook_tag`, `highest_favorable_price`, và tay cầm lệnh của Sàn `sl_algo_id` + `tp_algo_id` hoặc `position_id`)*!

### B. `[BỔ SUNG MỚI — ĐẶC BIỆT QUAN TRỌNG]` Luồng `Realtime Trailing SL` Giữa Nến (Intra-Bar)
*(Giải quyết bài toán hiện tại: không phải chờ hết 60 giây đóng nến `1m` mới kéo Trailing SL!)*

- **Kiến trúc 2 Nhịp Đồng Hồ (`Dual-Clock Execution`):**
  1. **Nhịp Chậm (`1m Bar Close`):** Chỉ dùng để chạy `Helios` tính chỉ báo, tìm điểm vào lệnh mới (`Buy/Sell`) và cập nhật mốc **`ATR` mới nhất** (lưu vào RAM của `AssetActor`).
  2. **Nhịp Nhanh (`Realtime Price Tick` — chạy mỗi 1–3 giây trên LIVE khi ĐANG CÓ VỊ THẾ MỞ):**
     - **Đầu vào:** Nhận luồng `MarkPriceUpdate` *(Binance Futures WS, mỗi 1s)* hoặc `SpotEvent (Bid/Ask)` *(cTrader Forex WS)*.
     - **Xử lý siêu nhẹ (`< 0.01 ms`, 0% Polars, 0% Indicator):**
       `Giá Realtime mới` ➔ `Cập nhật đỉnh highest_favorable_price (O(1))`
       ➔ `Gọi hàm tính Trailing SL thuần toán học từ Helios Risk V4 (chỉ cần: entry_price, initial_sl_price 1R, highest_favorable_price, current_sl_price, ATR_mới_nhất, giá_hiện_tại)`
       ➔ `Kiểm tra Bánh Cóc 1 Chiều (Monotonic Ratchet: SL mới phải tốt hơn SL cũ)`
       ➔ `Kiểm tra Bộ Lọc Chống Spam API (Debounce: chỉ gửi lệnh dời SL lên sàn khi mức SL mới nhích lên ít nhất >= ngưỡng tối thiểu theo tick/ATR HOẶC chạm mốc kích hoạt Break-Even / Mega Trend, và cách lần sửa trước >= 1–2 giây)`
       ➔ **Thực Thi Dời SL An Toàn Không Hở Vị Thế (`Safe SL Replacement`):**
         - *Sàn hỗ trợ sửa nguyên tử (`cTrader`):* Gọi `AmendPositionSLTP` *(1 bước, 0ms hở SL)*.
         - *Sàn bắt hủy trước đặt sau (`Binance`):* `Hủy sl_algo_id cũ (KHÔNG hủy nhầm tp_algo_id!)` ➔ `Đặt sl_algo_id mới (thử 5 lần)`. **Nếu cả 5 lần thất bại:** Kiểm tra giá thị trường hiện tại — nếu giá đã thủng mức SL mới ➔ **Đóng Market khẩn cấp ngay**; nếu chưa thủng ➔ **Khôi phục đặt lại mức SL cũ**!
       ➔ `[SỬA LỖI P0 — Closed-Loop Sync]` **Chỉ cập nhật `current_sl_price` trong RAM & SQLite SAU KHI Sàn xác nhận đặt lệnh thành công!**
  3. **Đối ứng trên bản `Paper / walk_forward_smart_seed`:**
     - Vì dữ liệu lịch sử là nến `1m` (`O, H, L, C`), không có tick từng giây: ta cần chốt ở **Chủ đề 2** chọn giữa: (a) Giữ đánh giá Trailing SL tại đóng nến `1m` (đảm bảo 100% không Lookahead Bias và khớp 1:1 `ferro_trade`), HOẶC (b) Bổ sung chế độ mô phỏng Intra-bar bảo thủ / dùng dữ liệu `aggTrade` khi test riêng Realtime Trailing SL!

### C. Đóng Vị Thế (`Position Closed` & `Lock DNA on Active Trade`)
`Vị thế về 0 (do chạm SL/TP trên Sàn, do Helios báo Close, hoặc do Emergency Stop)`
➔ `Hủy sạch các lệnh Algo SL / TP còn thừa của Asset đó trên Sàn`
➔ `Nếu vừa đóng lệnh Nuke ➔ Đổi đòn bẩy trên Sàn về lại Standard Leverage` `[BỔ SUNG MỚI]`
➔ `Xóa khỏi bảng active_positions trong SQLite`
➔ `[GIỮ TỪ CODE CŨ]` **Ghép mảnh lệnh đóng (`Unified Lifecycle Sentinel`):** Ghép `PositionUpdate(0)` + `OrderTradeUpdate(FILLED)` thành `ClosedTradeRecord` ➔ Cập nhật lại Vốn Cấp Riêng của Asset (`AssetCapitalLedger`) ➔ Báo cho `Helios` biết lệnh vừa đóng ở nến tới.
➔ `[GIỮ TỪ CODE CŨ]` **Giải phóng `pending_dna` (`Lock DNA on Active Trade`):** Nếu trong lúc gồng lệnh có bộ `DNA` mới từ GA gửi sang đang chờ trong `pending_dna` ➔ Nạp ngay bộ `DNA` mới đó vào `Helios`!

---

# 🔌 LUỒNG 5: Kiến Trúc Cắm-Rút Đa Sàn / Đa Asset (`Plug-and-Play Multi-Broker Flow`)

`Thêm 1 Sàn mới (ví dụ: cTrader Forex, Chứng khoán, Sàn Crypto khác) hoặc Asset mới`
➔ Chỉ cần viết 1 Module Plugin mới thực thi đúng **4 Ổ Cắm Chuẩn (`Ports / Traits`)** mà **KHÔNG sửa 1 dòng nào trong `AssetActor`, `OptimizerScheduler`, `HeliosBridge`**:
  1. **`ExchangeMetaProvider` *(Ổ cắm Thông tin Sàn)*:** Cung cấp `ExchangeInfo`, `AssetInfo` (`tick_size`, `step_size`, `min_notional`, `contract_size`, `quote_to_account_rate`, `max_leverage`, `MMR`, phí thật, thanh khoản 24h & Spread).
  2. **`MarketDataProvider` *(Ổ cắm Dữ liệu Thị trường)*:** Cung cấp tải lịch sử `1m` (`Historical`), bù nến thiếu (`Fill Gap`), WebSocket nến `1m` đóng và WebSocket giá thời gian thực (`MarkPrice` / `Tick Bid-Ask`).
  3. **`SessionAndCostPolicy` *(Ổ cắm Luật Phiên & Chi Phí)*:** Cung cấp quy tắc giờ đóng/mở cửa thị trường *(Crypto `24/7`, Forex nghỉ cuối tuần + giờ Rollover 22:00 UTC, Chứng khoán phiên ATO/ATC)* và mô hình tính phí *(Crypto `% Notional`, Forex `$/Lot + Spread + Swap`)*.
  4. **`ExecutionEngine` *(Ổ cắm Thực thi Lệnh)*:** Cung cấp `open`, `close`, `place_or_amend_sl_tp`, `change_leverage`, `reconcile_positions_and_orders` (`Adopt & Protect`), `get_account_balance`.

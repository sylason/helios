# ADR-0001: Kiến Trúc Lõi Đa Sàn (Hexagonal Ports), Quản Lý Ví `WalletTreasury`, SQLite Cha-Con & An Toàn Khớp Lệnh

> **Trạng thái:** `Proposed (Đang trình duyệt)`  
> **Ngày tạo:** `2026-12-06`  
> **Phạm vi:** Toàn bộ `trading_bot/bot_engine` và điểm nối với `ferro_trade` / `helios` / `OPT:Optimizer`  
> **Liên quan:** [`docs/features/001-unified-multi-venue-core/spec.md`](../features/001-unified-multi-venue-core/spec.md)

---

## 1. Context (Bối Cảnh & Ràng Buộc)

Hệ thống cần tiến hóa ổn định theo lộ trình: **Testnet ➔ 1 Asset Live ➔ Đa Asset ➔ Đa Thị Trường & Đa Sàn** (Crypto Futures/Spot, Forex cTrader/MT5, Chứng khoán), đồng thời:
1. Chạy trong **1 tiến trình Rust + Tauri Desktop App duy nhất** (độ trễ mili-giây cho nến `1m`/`1s`, hạn chế dịch vụ ngoài phức tạp).
2. Cô lập lỗi từng asset (1 cặp lỗi mạng/API không được kéo sập các cặp khác).
3. Chịu tải dữ liệu lịch sử 30–33 ngày cho 10–100+ cặp mà không đụng trần rate limit API sàn.
4. Tiền thật phải an toàn tuyệt đối trước lỗi đồng thời (tranh ký quỹ `-2019`), rút tiền ngoài sàn, làm tròn sai bước nhảy sàn, hoặc hở lệnh bảo vệ Stop Loss.

---

## 2. Decision (Các Quyết Định Kiến Trúc Đã Chọn)

1. **Tách Sàn Bằng 4 Cổng Hexagonal (`MarketDataPort`, `ExecutionPort`, `AccountPort`, `RateLimitPort`):**
   - Toàn bộ phần lõi (`AssetActor`, `WalletTreasury`, `ExchangeOrderQueue`, `ProspectorRunner`) **hoàn toàn mù sàn**, chỉ làm việc qua các `Trait` chuẩn hóa.
   - Toàn bộ chi tiết đặc thù của từng sàn (như Binance User Stream, Binance WS API `v2/account.balance` & `v2/account.status`, hay sau này là cTrader/MT5) được đóng gói hoàn toàn bên trong **Adapter riêng của sàn đó** (`BinanceFuturesAdapter`, `PaperSimAdapter`...).

2. **Database Quan Hệ Sạch Dùng Khóa `id` + `INDEX` Tên Tự Nhiên (SQLite WAL qua `DbWorkerHandle`):**
   - Thay thế khóa ghép 7–9 cột và bỏ việc nhét số biến động (`leverage_x100`) vào `PRIMARY KEY`. Dùng `id` (UUID/PK) cho các bảng thực thể, đánh `INDEX` theo tên (`broker_id`, `symbol`, `account_name`, `strategy_id`), và lưu `trading_leverage` dạng số nguyên (`INTEGER` / `u32`).
   - Toàn bộ bảng cha cập nhật bằng `ON CONFLICT(...) DO UPDATE SET ...` (cấm `INSERT OR REPLACE` để không vô tình xóa dữ liệu con), và dùng `ON DELETE RESTRICT` cho `base_candles` & `trade_history`.
   - Chia **5 nhóm bảng sạch**: (`broker_accounts` ➔ `managed_assets`), (`asset_specs` ➔ bảng con theo thị trường như `asset_spec_crypto_perp`), (`active_positions` ➔ `active_protection_orders`, `trade_history`), (`strategy_dnas` lưu `dna_json` + cột lọc ngoài), và `base_candles` (chỉ lưu khung gốc, khóa `(spec_id, open_time)`, bỏ cột `timeframe`).

3. **Lưu Trữ Nến Gốc Tại Đĩa + Cache Chỉ Báo Trong RAM (`moka` + `Arc`), Không Dùng Redis Ở Kiến Trúc Đơn Tiến Trình:**
   - Giữ `base_candles` trên SQLite WAL để khởi động nhanh không đụng rate limit sàn.
   - Không lưu các khung resampled (`5m..4h`) xuống SQLite và không thêm Redis Server vì `GlobalCache` (`moka` + `Arc<Vec<f64>>`) truy cập bộ nhớ trực tiếp nhanh hơn việc serialize/deserialize qua mạng nội bộ rất nhiều lần.

4. **Tách Bạch `WalletTreasury` (Live/Testnet) vs `self.equity` (PaperTrader) & 1 Hàm Sizing Duy Nhất + Veto Rõ:**
   - `WalletTreasury` quản lý ví tổng từng `BrokerAccount`: bỏ lấy nhầm `b.cw` ở User Stream làm `available_balance`, dùng `AccountPort` (`v2/account.balance` / `v2/account.status` ở Binance) làm nguồn sự thật duy nhất cho `available_balance`, và chạy hàng đợi mở lệnh tuần tự (`Serial Entry Queue`: đặt lệnh #1 ➔ chờ khớp + lấy số dư thật mới nhất ➔ mới đặt lệnh #2, timeout `2-3s`, lệnh Đóng/SL đi Fast-Lane riêng), kết hợp bot Flat thiếu vốn tự dừng `InsufficientCapitalStopped`.
   - `PaperTrader` giữ `self.equity` độc lập 1:1 với `ferro_trade::Broker` cho bài test 1 asset.
   - Dùng 1 hàm chuẩn bị lệnh thuần trên `AssetSpec` (`lot_step_size` cho `LOT_SIZE`, `market_lot_step_size` cho `MARKET_LOT_SIZE`, chừa phí trước `floor`, từ chối khi `is_exchange_synced == false`, Veto ngay nếu SL sau làm tròn trùng `exec_price`), trả `OrderExecutionOutcome` (`Executed` / `Vetoed`), và khi gặp tín hiệu ngược chiều thì **chỉ đóng sạch lệnh cũ về Flat rồi chờ nến mới (`closed_intra_candle`)**.

---

## 3. Consequences (Hệ Quả, Đánh Đổi & Điều Kiện Xem Xét Lại)

- **Lợi ích đạt được:**
  - Cắm thêm Bybit, cTrader, MT5 sau này chỉ cần viết Adapter + thêm bảng con mở rộng `spec_id`, **không sửa phần lõi**.
  - Triệt tiêu toàn bộ cảnh làm trùng code Sizing giữa `Paper` và `Live`, loại bỏ thẻ `ORDER APPROVED` giả khi Veto, và mở khóa trực tiếp cho `OPT:Optimizer` Phase 3.
- **Cái giá / Đánh đổi:**
  - Phải cập nhật đồng bộ `CandleRepository`, `StrategyRepository`, `ExecutionCore` và các `examples/` trong Đợt 1 trước khi chạy `PLAN 01` Cụm 2–4.
  - Cần giữ kỷ luật bảo trì các Adapter mới tuân thủ đúng các `Port` thay vì gọi tắt API trong `AssetActor`.
- **Revisit Trigger (Khi nào cần xem lại quyết định này):**
  - Chỉ xem xét đưa **Redis** vào khi hệ thống tách thành nhiều tiến trình/nhiều máy chủ chạy phân tán cần chia sẻ chung RAM cache.
  - Chỉ xem xét thêm bảng con `asset_spec_forex_cfd` / `asset_spec_stock` khi bắt đầu triển khai kết nối thực tế sang sàn Forex/Chứng khoán.

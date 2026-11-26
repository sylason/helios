# 02. `Candle` (`candles_1m`), `SubTickSeries (1s)` & `OptimizedDna`

## 1. `Candle` — Bảng SQLite `candles_1m` (Cache Trượt 30–35 Ngày, Tự Dọn 1 Lần/Ngày)

- **Khóa chính (Primary Key):** `(broker_id, market_type, symbol, timestamp)`
  - *Lưu ý:* **Không đưa `account_id` vào khóa chính** để các tài khoản Live / Demo / Paper trên cùng 1 sàn dùng chung 1 bộ nến, không nhân bản dung lượng ổ đĩa!
- **Các cột Core OHLCV (Bắt buộc có ở mọi sàn):**
  - `timestamp: i64` (milliseconds UTC, mốc mở nến)
  - `open: f64`, `high: f64`, `low: f64`, `close: f64`, `volume: f64`
- **Các cột Mở Rộng Phân Tích (Cho phép `NULL` nếu sàn không có như Forex):**
  - `quote_volume: Option<f64>` (Khối lượng theo đồng định giá)
  - `trade_count: Option<i64>` (Số lượt khớp lệnh)
  - `taker_buy_base_vol: Option<f64>` (Khối lượng mua chủ động — `V`)
  - `taker_buy_quote_vol: Option<f64>` (Giá trị mua chủ động — `Q`)
  - `spread_avg: Option<f64>` (Spread trung bình trong phút — dành cho Forex/CFD)
- **Cơ chế tự chữa lành Schema (Không cần viết Migration):**
  - Lưu phiên bản vào `PRAGMA user_version`. Khi đổi cấu trúc cột trong quá trình nghiên cứu ➔ tự `DROP TABLE candles_1m` và `CREATE TABLE` lại rồi tải mới từ API.

---

## 2. `SubTickSeries (1s)` — Dữ Liệu Tạm Phục Vụ OOS `walk_forward_smart_seed` (KHÔNG Lưu Vào SQLite Chính)

- **Nguồn dữ liệu:** REST `GET /fapi/v1/continuousKlines?interval=1s` (Binance Futures).
- **Cấu trúc tối ưu RAM (32 bytes/tick):**
  - `timestamps: Vec<i64>`, `highs: Vec<f64>`, `lows: Vec<f64>`, `closes: Vec<f64>`
  - `minute_offsets: Vec<(u32, u32)>` — Ánh xạ `O(1)` theo `timestamp_ms` từ nến `1m` thứ `i` sang lát cắt `&sub_ticks[start..end]` (chống lỗi `missing seconds` trên coin mỏng).
- **Vòng đời lưu trữ:** Lưu thành file cache tạm riêng theo `(broker_id, symbol, start_ts, end_ts)` trong thư mục `cache/subticks/` và **tự động xóa sau khi hết hạn TTL hoặc kết thúc bài test**.

---

## 3. `OptimizedDna` — Bảng SQLite `optimized_dna` (Chống Ngộ Độc DNA Khi Sửa Strategy)

- **Khóa chính (Primary Key):** `(broker_id, market_type, symbol, strategy_id)`
- **Các cột chính:**
  - `dna_signature: u64` — **Mã băm FNV-1a 64-bit** tính từ toàn bộ `(tên gen + min + max + step + options)` (thay cho XOR cũ dễ trùng lặp!).
  - `dna_width: usize` — Tổng số gen của chiến lược.
  - `dna_values_json: String` — Mảng số thực `Vec<f64>` gốc đưa vào `DnaMappable`.
  - `named_params_json: String` — Map `{ "tên_gen": giá_trị }` giúp con người đọc kiểm tra và debug dễ dàng.
  - `metrics_json: String` — Chỉ số kiểm định (`is_return`, `oos_return`, `wfe`, `max_dd`, `total_trades`, `sharpe`).
  - `created_at_ms: i64`, `expires_at_ms: i64` — Kiểm soát độ tươi (`DNA Freshness Guard`).
- **Quy tắc an toàn:** Khi nạp DNA từ DB, nếu `dna_signature` hoặc `dna_width` khác với chiến lược hiện tại ➔ **bỏ qua ngay** và kích hoạt tối ưu lại, tuyệt đối không `.unwrap_or_default()` ẩn lỗi!

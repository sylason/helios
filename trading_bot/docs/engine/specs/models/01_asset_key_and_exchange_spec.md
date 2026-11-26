# 01. `AssetKey`, `ExchangeAccountInfo` & `AssetSpec`

## 1. `AssetKey` — Bộ 5 Khóa Định Danh Duy Nhất (Chống Đụng Độ Đa Sàn / Đa Cổng)

Phân tách rạch ròi giữa **Tên sàn thật (`broker_id`)** và **Cổng kết nối (`connector_type`)** vì cùng 1 sàn Forex (VD: Exness) có thể kết nối qua `MT5` hoặc `cTrader`.

| Trường | Kiểu dữ liệu | Ví dụ | Ý nghĩa |
| :--- | :--- | :--- | :--- |
| `broker_id` | `String` | `"binance"`, `"exness"`, `"icmarkets"`, `"bybit"` | Tên sàn giao dịch thực tế. |
| `connector_type` | `ConnectorType` (Enum) | `BinanceRestWs`, `CTraderOpenApi`, `Mt5Bridge`, `PaperSim` | Giao thức / nền tảng kết nối với sàn. |
| `market_type` | `MarketType` (Enum) | `CryptoPerp`, `CryptoSpot`, `ForexCfd`, `StockCfd` | Loại thị trường (khác hẳn luật ký quỹ & đòn bẩy). |
| `account_id` | `String` | `"live_main"`, `"demo_01"`, `"paper_wf"` | Phân tách tài khoản Live / Demo / Paper trên cùng 1 DB. |
| `symbol` | `String` | `"BTCUSDT"`, `"EURUSD"`, `"XAUUSD"` | Mã tài sản chuẩn hóa. |

---

## 2. `ExchangeAccountInfo` — Thông Tin Tài Khoản & Sàn (Chỉ Lưu RAM + Sync Định Kỳ)

Đồng bộ từ API sàn (VD: Binance `/fapi/v1/exchangeInfo` + `/fapi/v3/account` + `/fapi/v3/balance`).

- **Khóa tra cứu:** `(broker_id, connector_type, market_type, account_id)`
- **Core chung mọi sàn:**
  - `server_time_offset_ms: i64` — Độ lệch giờ giữa máy local và server sàn (chống lỗi chữ ký thời gian `-1021`).
  - `can_trade: bool` — Tài khoản có đang được phép giao dịch không.
  - `account_currency: String` — Đồng tiền tệ ví gốc (`"USDT"`, `"USD"`, `"USDC"`).
  - `wallet_balance: f64` — Tổng số dư ví trên sàn.
  - `available_balance: f64` — Tiền rảnh khả dụng thực tế (dùng cho `ExchangeOrderQueue`).
  - `rate_limits: RateLimitProfile` — Hạn mức API (Binance: 2400 weight/phút; cTrader: req/giây).
- **Mở rộng theo sàn (`extras_json`):**
  - Binance: `fee_tier`, `multi_assets_margin`.
  - Forex/CFD: `equity`, `margin_level_pct`, `free_margin`.

---

## 3. `AssetSpec` — Luật Giao Dịch Chuẩn Hóa Của Từng Cặp (Thay Thế `MarketFilter` Cũ)

- **Khóa chính:** `AssetKey` (hoặc `(broker_id, market_type, symbol)`).
- **Core chung mọi sàn:**
  - `status: TradingStatus` — `Trading` / `Halted` / `Delisted` (chặn bắn lệnh vào cặp bị tạm ngưng).
  - `tick_size: f64` — Bước nhảy giá nhỏ nhất (dùng cho làm tròn giá & `Monotonic Ratchet Guard` thay cho `1e-4` cứng!).
  - `step_size: f64` — Bước nhảy khối lượng nhỏ nhất (dùng làm tròn xuống `floor()`).
  - `min_qty: f64`, `max_qty: f64` — Khối lượng lệnh tối thiểu / tối đa.
  - `min_notional: f64` — Giá trị danh nghĩa lệnh tối thiểu (`$5–$21` trên Binance, `0.01 lot` quy đổi trên Forex).
  - `max_leverage: f64` — Đòn bẩy tối đa cặp đó hỗ trợ.
  - `mmr_brackets: Vec<MmrBracket>` — Bảng bậc tỷ lệ ký quỹ duy trì thật (tính giá thanh lý chuẩn).
  - `maker_fee: f64`, `taker_fee: f64` — Phí giao dịch thực tế của tài khoản.
  - `contract_size: f64` — Quy mô 1 hợp đồng (Crypto = `1.0`; Forex chuẩn = `100_000.0`).
  - `quote_to_account_rate: f64` — Tỷ giá quy đổi từ đồng định giá về tiền tệ ví (Crypto USDT = `1.0`; Forex `EURJPY` trên ví USD = tỷ giá `JPY -> USD`).
  - `price_precision: u32`, `qty_precision: u32` — Số chữ số thập phân hiển thị & gửi API.
- **Mở rộng theo sàn (`broker_limits_json`):**
  - Binance: `max_num_algo_orders`, `percent_price_up`, `percent_price_down`, `market_lot_size`.
  - Forex/CFD: `swap_long`, `swap_short`, `trading_sessions` (giờ mở/đóng phiên cuối tuần).

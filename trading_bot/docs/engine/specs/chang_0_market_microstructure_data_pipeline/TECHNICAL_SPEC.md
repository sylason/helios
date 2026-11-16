# Chặng 0: Đường Ống Dữ Liệu Vi Cấu Trúc Đa Sàn (`Core + CandleExtras`)

> **Trạng thái:** Đã chốt Phương án A — Chờ duyệt `/plan` để triển khai  
> **Phạm vi:** `trading_bot/bot_engine` (Models, SQLite, Xóa `duckdb_impl.rs`, Binance REST/WS, `HeliosBridge`, Tests/Examples)  
> **Không chạm tới:** `ferro_trade` (giữ nguyên 100%), `strategies_backtests/helios` (sử dụng dữ liệu ở Chặng 1–2)

---

## 1. Bối Cảnh & Nguyên Lý Thiết Kế

Để giải quyết bài toán **Breakout vs. Fakeout**, **Absorption** và **Momentum Ignition** bằng định lượng thuần túy (không bói nến Price Action), chiến lược cần dữ liệu dòng tiền chủ động (`TakerBuyVolume`) và cường độ khớp lệnh (`TradeCount`), đồng thời giữ ranh giới domain sạch sẽ cho **đa sàn / đa tài sản / đa thị trường** (Crypto, Forex, Chứng khoán).

### Quy ước Tam Giác Nhất Quán (`Option` $\leftrightarrow$ `NULL` $\leftrightarrow$ `f64::NAN`)
Mọi tầng thống nhất **1 ngôn ngữ duy nhất** cho "sàn/dòng dữ liệu không hỗ trợ trường này" (tuyệt đối **không dùng `0.0`** để đánh dấu dữ liệu thiếu):
1. **Trong `bot_engine` (`CandleExtras`):** **`None`** (phân biệt rạch ròi với `Some(0.0)` khi 100% lệnh là bán chủ động hoặc nến không thanh khoản).
2. **Trong `SqliteStore` (`candles_1m`):** **`NULL`** (các cột mở rộng `quote_volume`, `taker_buy_volume`, `trade_count` đều cho phép `NULL`, không gắn `DEFAULT 0`).
3. **Khi sang `ferro_trade` (`RawDataCache.custom_columns`):** **`f64::NAN`** cho các trường thiếu (riêng `QuoteVolume` giữ `effective_quote_volume()` fallback `close * volume` khi `None`).

### Nguồn Dữ Liệu Miễn Phí từ Binance Futures USDS-M (0 API Weight phát sinh)

| Trường trong `CandleExtras` | Nguồn REST (`/fapi/v1/klines`) | Nguồn WS (`@kline_1m`) | Bản chất Định lượng | Sử dụng ở Chặng 1–2 (`helios`) |
| :--- | :--- | :--- | :--- | :--- |
| **`quote_volume: Option<f64>`** | Index `7` (`String`) | `k.q` (`Option<String>`) | Giá trị giao dịch theo đồng định giá (Turnover) | Thanh khoản danh nghĩa (`effective_quote_volume()` fallback `close * volume` khi `None`) |
| **`taker_buy_volume: Option<f64>`** | Index `9` (`String`) | `k.V` (`k.v_uppercase`) | Khối lượng **Mua chủ động (Market Buy)** quét Ask | Tính **Volume Delta** ($2 \cdot V_{\text{buy}} - V$), **Delta Ratio**, **Rolling CVD** qua Prefix Sum trên `1m` |
| **`trade_count: Option<u64>`** | Index `8` (`Integer(i64)`) | `k.n` (`Option<i64>`) | Tổng số lượt khớp lệnh trong 1 phút *(tương đương Tick Volume ở Forex)* | Đo **Kích thước lệnh trung bình** ($V / N$) & **Cường độ giao dịch** |

---

## 2. Thiết Kế Kiến Trúc & Data Lineage

```mermaid
graph LR
    REST["Binance REST (/fapi/v1/klines)<br/>[idx 7: qv, idx 8: n, idx 9: V]"] --> HelperREST["parse_rest_kline_row() (DRY)"]
    WS["Binance WS (@kline_1m)<br/>[k.q, k.n, k.V]"] --> HelperWS["parse_ws_kline() (DRY)"]

    HelperREST --> Candle["Candle { 7 Core Fields + extras: CandleExtras }"]
    HelperWS --> Candle

    Candle <--> SQLite[("SqliteStore (candles_1m)<br/>Ephemeral Cache (NULLABLE, Fail-Fast)")]
    Candle --> Bridge["HeliosBridge::candles_to_df()<br/>9-Column DataFrame (None -> NaN / Fallback)"]
    Bridge --> Ferro["ferro_trade::RawDataCache (KHÔNG SỬA)<br/>custom_columns: QuoteVolume, TakerBuyVolume, TradeCount"]
```

---

## 3. Chi Tiết Thiết Kế Từng Module

### 3.1. `Candle` (Pure Core) + `CandleExtras` (`src/models/models.rs`)
`Candle` chỉ giữ đúng 7 trường phổ quát trên mọi thị trường (`symbol, timestamp, open, high, low, close, volume`), toàn bộ trường sàn có-hoặc-không chuyển vào `CandleExtras`:
```rust
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CandleExtras {
    #[serde(default)]
    pub quote_volume: Option<f64>,
    #[serde(default)]
    pub taker_buy_volume: Option<f64>,
    #[serde(default)]
    pub trade_count: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Candle {
    pub symbol: String,
    pub timestamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    #[serde(default)]
    pub extras: CandleExtras,
}
```
- **Sanitize & Helpers trên `Candle`:**
  - `sanitize_taker_buy_volume(volume: f64, raw_tbv: Option<f64>) -> Option<f64>`: chỉ trả `Some(val)` khi `raw_tbv` hữu hạn và `>= 0.0`, kẹp trong `[0.0, volume.max(0.0)]` để đảm bảo $0 \le V_{\text{buy}} \le V_{\text{total}}$.
  - `effective_quote_volume(&self) -> f64`: `self.extras.quote_volume.filter(|&v| v.is_finite() && v > 0.0).unwrap_or_else(|| self.close * self.volume)`.
  - `taker_sell_volume(&self) -> Option<f64>`: `self.extras.taker_buy_volume.map(|tbv| (self.volume - tbv).max(0.0))`.
  - `volume_delta(&self) -> Option<f64>`: `self.extras.taker_buy_volume.map(|tbv| 2.0 * tbv - self.volume)`.

### 3.2. `SqliteStore` & Xóa `duckdb_impl.rs` (`src/data_engine/`)
- **Xóa dead code:** Xóa bỏ hoàn toàn file `duckdb_impl.rs` (đã ngừng sử dụng và đã gỡ khỏi `Cargo.toml`).
- **Schema `candles_1m` sạch (`sqlite_impl.rs`):**
  ```sql
  CREATE TABLE IF NOT EXISTS candles_1m (
      symbol TEXT,
      open_time BIGINT,
      open DOUBLE,
      high DOUBLE,
      low DOUBLE,
      close DOUBLE,
      volume DOUBLE,
      quote_volume DOUBLE,
      taker_buy_volume DOUBLE,
      trade_count BIGINT,
      PRIMARY KEY (symbol, open_time)
  )
  ```
- **Không viết Auto-Migration (`ALTER TABLE`):** `candles_1m` là bộ nhớ đệm tạm cho crash recovery và cửa sổ trượt GA 30 ngày. Khi thay đổi schema trong quá trình phát triển, xóa file `.db` cũ và đồng bộ lại từ Binance REST; không migrate để đảm bảo **Fail-Fast** (tránh âm thầm trộn dữ liệu cũ thiếu Orderflow vào cửa sổ 30 ngày của GA).
- **Bảo toàn nguồn gốc dữ liệu khi ghi/đọc:** `save_candle` và `save_candles` ghi trực tiếp `c.extras.quote_volume`, `c.extras.taker_buy_volume`, `c.extras.trade_count` (`None` $\rightarrow$ `NULL`), **không** ghi đè fallback vào cột `quote_volume` để giữ nguyên dấu vết dữ liệu thật.
- **DRY Row Mapper:** Gom toàn bộ logic đọc `Candle` tại `get_candles_by_range`, `get_latest_candle`, `get_oldest_candle` vào 1 hàm `row_to_candle(row: &rusqlite::Row) -> rusqlite::Result<Candle>`.

### 3.3. DRY Kline Parsers (REST & WebSocket)
- **REST (`src/data_engine/binance_rest.rs`):** Tách `parse_rest_kline_row(symbol: &str, row: &[KlineCandlestickDataItemInner]) -> Option<Candle>` dùng chung cho `fill_gap` & `ensure_history`.
  - Index `7`: parse `f64` hợp lệ (`> 0.0` hoặc hữu hạn `>= 0.0`), giữ `Some(qv)` hoặc fallback `None` nếu lỗi.
  - Index `8`: parse `Integer(n)` / `String` $\rightarrow$ `Option<u64>`.
  - Index `9`: parse `String` $\rightarrow$ `sanitize_taker_buy_volume(volume, raw)`.
- **WebSocket (`src/data_engine/binance_stream.rs` & `src/execution/ws_manager.rs`):** Rút trích `parse_ws_kline(symbol: &str, k: &KlineCandlestickStreamsResponseK) -> Candle` đọc `k.q`, `k.n`, `k.v_uppercase` (`"V"`).

### 3.4. `HeliosBridge::candles_to_df` (`src/optimizer/helios_bridge.rs`)
- Mở rộng `DataFrame` từ **7 cột $\rightarrow$ 9 cột**:
  - `Datetime, Open, High, Low, Close, Volume`
  - `QuoteVolume`: `c.effective_quote_volume()`
  - `TakerBuyVolume`: `c.extras.taker_buy_volume.unwrap_or(f64::NAN)`
  - `TradeCount`: `c.extras.trade_count.map(|n| n as f64).unwrap_or(f64::NAN)`
- **Không sửa `ferro_trade`:** `RawDataCache::new` tự động đưa 3 cột mở rộng vào `custom_columns`.

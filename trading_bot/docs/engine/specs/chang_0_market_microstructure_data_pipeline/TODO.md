# TODO - Chặng 0: Market Microstructure Data Pipeline (`Core + CandleExtras` - Phương án A)

> **Tài liệu kỹ thuật:** [TECHNICAL_SPEC.md](file:///e:/Projects/Automations/trading_backtest/trading_bot/docs/engine/specs/chang_0_market_microstructure_data_pipeline/TECHNICAL_SPEC.md)  
> **Quy ước:** `Option` (Rust) $\leftrightarrow$ `NULL` (SQLite) $\leftrightarrow$ `f64::NAN` (`ferro_trade::RawDataCache`). Không đụng `ferro_trade`, không migrate DB cũ, xóa bỏ `duckdb_impl.rs`.

---

## 📋 Danh sách Công việc (Baby Steps)

### Bước 1: Định nghĩa `CandleExtras` & Nâng cấp `Candle`
- [x] `[C0.1]` Tạo struct `CandleExtras` (`quote_volume: Option<f64>`, `taker_buy_volume: Option<f64>`, `trade_count: Option<u64>`, `#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]`) trong [models.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs).
- [x] `[C0.2]` Giữ đúng 7 trường core trên `Candle` (`symbol, timestamp, open, high, low, close, volume`) + `#[serde(default)] pub extras: CandleExtras`.
- [x] `[C0.3]` Cập nhật `effective_quote_volume(&self)` đọc từ `self.extras.quote_volume`, bổ sung `sanitize_taker_buy_volume(volume, raw_tbv)` và helper `taker_sell_volume()`, `volume_delta()`.
- [x] `[C0.4]` Cập nhật unit tests hiện có trong [models.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs) + thêm test cho `sanitize_taker_buy_volume`, `effective_quote_volume`, `volume_delta`, và `#[serde(default)]` JSON cũ thiếu `extras`.

### Bước 2: Dọn `duckdb_impl.rs` & Nâng cấp `SqliteStore`
- [x] `[C0.5]` Xóa bỏ hẳn file dead code `duckdb_impl.rs`.
- [x] `[C0.6]` Cập nhật `CREATE TABLE IF NOT EXISTS candles_1m` trong [sqlite_impl.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/sqlite_impl.rs) với `quote_volume DOUBLE`, `taker_buy_volume DOUBLE`, `trade_count BIGINT` (cho phép `NULL`, không `ALTER TABLE` migrate).
- [x] `[C0.7]` Tách hàm DRY `row_to_candle` và cập nhật `save_candle`, `save_candles`, `get_candles_by_range`, `get_latest_candle`, `get_oldest_candle` (lưu `extras.quote_volume` gốc không ghi đè fallback).
- [x] `[C0.8]` Cập nhật và bổ sung unit tests kiểm tra lưu/đọc `Some(...)` & `None` (`NULL` không bị biến thành `0.0`).

### Bước 3: Hợp Nhất Bộ Giải Mã REST & WebSocket (DRY)
- [x] `[C0.9]` Rút trích `parse_ws_kline(symbol: &str, k: &KlineCandlestickStreamsResponseK) -> Candle` (đọc `k.q`, `k.n`, `k.v_uppercase` + sanitize) dùng chung cho [binance_stream.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_stream.rs) và [ws_manager.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/ws_manager.rs).
- [x] `[C0.10]` Rút trích `parse_rest_kline_row(symbol: &str, row: &[KlineCandlestickDataItemInner]) -> Option<Candle>` trong [binance_rest.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_rest.rs) (đọc index `7`, `8`, `9` + sanitize) và thay thế cả 2 vòng lặp trùng lặp trong `fill_gap` & `ensure_history`.
- [x] `[C0.11]` Viết unit tests cho `parse_ws_kline` và `parse_rest_kline_row` (payload chuẩn 12 trường Binance + edge cases thiếu trường `7`/`8`/`9` trả `None`, `tbv > volume` được kẹp).

### Bước 4: Mở rộng Cầu Nối `HeliosBridge::candles_to_df`
- [x] `[C0.12]` Xuất thêm cột `"TakerBuyVolume"` (`f64`, `None` $\rightarrow$ `f64::NAN`) và `"TradeCount"` (`f64`, `None` $\rightarrow$ `f64::NAN`) trong `HeliosBridge::candles_to_df` tại [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs) (tổng 9 cột).
- [x] `[C0.13]` Cập nhật assertions `df.width() == 9`, cập nhật `Candle` JSON/struct tests (`extras`), và bổ sung kiểm tra `TakerBuyVolume` / `TradeCount` (`Some` vs `None -> is_nan()`) + `RawDataCache::new` trong [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs) và [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs).

### Bước 5: Đồng Bộ Struct Literals & Kiểm Chứng Toàn Diện
- [x] `[C0.14]` Cập nhật các vị trí khởi tạo `Candle { ... }` dùng `extras` tại:
  - [paper_engine.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_engine.rs)
  - [paper_trader.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs)
  - [visual_report.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/telemetry/visual_report.rs)
  - [trailing_sl_test.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/tests/trailing_sl_test.rs)
  - [resilience_recovery_test.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/resilience_recovery_test.rs)
- [x] `[C0.15]` Chạy `cargo test --lib --jobs 1`, `cargo test --test "*" --jobs 1`, và `cargo check --bin bot_engine --examples --jobs 1` trong `trading_bot/bot_engine`: xác minh biên dịch sạch và toàn bộ tests pass 100%.

# 🗄️ PLAN 02: CORE MODELS ĐA SÀN, AN TOÀN SCHEMA SQLITE & `DbWorker` WAL

> **Thuộc Chủ đề:** Chủ đề 4 (Models & SQLite Schema Đa Sàn) + Chủ đề 5 (Lớp 5: `DbWorker` WAL & Dọn đĩa 1 lần/ngày)
> **Trạng thái cập nhật:** Đã đồng bộ theo mã nguồn mới nhất (**`ferro_trade_derive` đã có FNV-1a 64-bit**, tách đôi quy tắc `DROP & CREATE` bảo vệ dữ liệu tiền thật, **0% đụng WIP** `asset_actor.rs` / `prospector_runner.rs` / `helios/`).
> **Tài liệu Spec gốc:** [`docs/engine/specs/models/README.md`](../specs/models/README.md)
> **File Ownership độc quyền:**
> - `[NEW]` `trading_bot/bot_engine/src/models/asset_key.rs`
> - `[NEW]` `trading_bot/bot_engine/src/models/asset_spec.rs`
> - `[NEW]` `trading_bot/bot_engine/src/models/position_state.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/models/models.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/models/mod.rs`
> - `[NEW]` `trading_bot/bot_engine/src/data_engine/db_worker.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/data_engine/sqlite_impl.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/data_engine/mod.rs`

---

## 1. Mục Tiêu

1. Cài đặt chuẩn bộ **Models đa sàn** (`AssetKey` bộ 5, `ExchangeAccountInfo`, `AssetSpec`, `ActivePosition` tách 3 struct con chống trùng tên biến, `AssetCapitalLedger`, và mở rộng `CandleExtras` / `OptimizedDna` có `dna_signature`). *(Ghi chú: `ferro_trade/ferro_trade_derive/src/lib.rs` đã có sẵn FNV-1a 64-bit `dna_signature()`, không cần làm trùng).*
2. **Bảo toàn dữ liệu tiền thật khi nâng cấp SQLite Schema (`PRAGMA user_version = 2`):**
   - **Chỉ bảng cache dữ liệu thị trường (`candles_1m`, `asset_specs`)** được phép `DROP & CREATE` tự động khi nâng cấp schema (vì tải lại được từ API sàn).
   - **Các bảng trạng thái tiền thật & DNA (`active_positions`, `asset_capital_ledger`, `optimized_params`, `active_algo_orders`, `trade_history`)** dùng `CREATE TABLE IF NOT EXISTS` (tuyệt đối KHÔNG tự `DROP` làm mất mỏ neo `initial_sl_price`, lịch sử lãi kép `realized_pnl_sum`, hay làm gãy [`order_executor.rs:1347`](../../../bot_engine/src/execution/order_executor.rs#L1347)).
3. **Sửa lỗi nuốt log im lặng & lock panic trong `sqlite_impl.rs`:**
   - Dòng `378–381`: Xóa `.unwrap_or_default()` ở `get_best_dna()` (vốn âm thầm nuốt lỗi JSON hỏng và trả `dna = []` không 1 dòng cảnh báo) ➔ parse tường minh, ghi `warn!` / `error!` rõ ràng và trả `Ok(None)` sạch sẽ.
   - Bỏ toàn bộ `.lock().unwrap()` ➔ dùng helper `lock_conn(&self)` trả về `BotError::DatabaseError` nếu mutex poisoned.
4. Chuyển toàn bộ SQLite I/O ra khỏi luồng Tokio Async bằng **`DbWorker`** (`mpsc + oneshot` trên 1 luồng nền riêng), bật `WAL` + `PRAGMA auto_vacuum = INCREMENTAL` + `run_daily_maintenance(retention_days)`.

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### Phần A: Models Đa Sàn tại `bot_engine/src/models/`
#### `[NEW]` `trading_bot/bot_engine/src/models/asset_key.rs`
- `ConnectorType { BinanceRestWs, CTraderOpenApi, Mt5Bridge, PaperSim }`
- `MarketType { CryptoPerp, CryptoSpot, ForexCfd, StockCfd }`
- `AssetKey { broker_id, connector_type, market_type, account_id, symbol }` (implement `Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize`) + helper `AssetKey::binance_perp(account_id, symbol)` & `market_data_key()`.

#### `[NEW]` `trading_bot/bot_engine/src/models/asset_spec.rs`
- `ExchangeAccountInfo` & `RateLimitProfile`.
- `AssetSpec` & `TradingStatus { Trading, Halted, Delisted }` + `MmrBracket`:
  - `floor_qty(&self, raw_qty: f64) -> Option<f64>` (đệm `1e-9` trước `.floor()`, chặn `NaN`/`<= 0`).
  - `round_price(&self, raw_price: f64) -> Option<f64>`.
  - `min_effective_notional(&self, mark_price: f64) -> f64`.
  - `notional_to_broker_qty(&self, notional_usd: f64, mark_price: f64) -> Option<f64>`.

#### `[NEW]` `trading_bot/bot_engine/src/models/position_state.rs`
- `ActivePosition` tách 3 struct con chống trùng tên biến:
  - `position: PositionCore` (`side`, `qty`, `entry_price`, `break_even_price`, `entry_timestamp`, `margin_used`, `liquidation_price`)
  - `risk: PositionRiskState` (`initial_sl_price`, `confirmed_sl_price`, `confirmed_tp_price`, `highest_favorable_price`, `peak_timestamp`, `opening_playbook_tag`)
  - `exchange_refs: ExchangeOrderRefs` (`broker_position_id`, `sl_order_id`, `tp_order_id`, `sl_client_order_id`, `tp_client_order_id`, `extra_refs_json`)
- `AssetCapitalLedger` + `AssetLifecycleState` + công thức `recompute_allocated_capital(&mut self)` giữ bất biến `max(initial_base_capital, initial_base_capital + realized_pnl_sum)`.

#### `[MODIFY]` `trading_bot/bot_engine/src/models/models.rs` & `models/mod.rs`
- Giữ tương thích ngược `Candle` / `CandleExtras` / `OptimizedDna` hiện tại (tất cả caller cũ tiếp tục chạy 100% không lỗi):
  - Bổ sung vào `CandleExtras` với `#[serde(default)]`: `pub taker_buy_quote_vol: Option<f64>`, `pub spread_avg: Option<f64>`.
  - Bổ sung vào `OptimizedDna` với `#[serde(default)]`: `pub dna_signature: Option<u64>`, `pub dna_width: Option<usize>`, `pub named_params: HashMap<String, f64>`, `pub expires_at_ms: Option<i64>`.
- Export `pub mod asset_key; pub mod asset_spec; pub mod position_state;` trong `models/mod.rs`.

### Phần B: SQLite Schema An Toàn + `DbWorker`
#### `[MODIFY]` `trading_bot/bot_engine/src/data_engine/sqlite_impl.rs`
- Bật ngay khi mở kết nối file: `WAL`, `synchronous = NORMAL`, `auto_vacuum = INCREMENTAL`, `busy_timeout = 5000`.
- Kiểm tra `PRAGMA user_version`:
  - Khi version < `2`: **CHỈ `DROP TABLE IF EXISTS` cho bảng cache dữ liệu** (`asset_specs`, và `candles_1m` nếu cấu trúc cột cũ thiếu cột mới ➔ tạo lại schema đầy đủ có `taker_buy_quote_vol`, `spread_avg`, giữ index nhanh `(symbol, open_time)` tương thích ngược với `CandleRepository` hiện tại!).
  - **Không `DROP`** `optimized_params`, `active_algo_orders`, `trade_history`; tạo thêm bảng `active_positions` và `asset_capital_ledger` bằng `CREATE TABLE IF NOT EXISTS`. Sau đó nâng `PRAGMA user_version = 2`.
- Thêm hàm kiểm định DNA an toàn `get_best_dna_checked(symbol, strategy_id, expected_sig, expected_width)` + sửa `get_best_dna` xóa `.unwrap_or_default()` (ghi `error!` nếu parse JSON hỏng, trả `Ok(None)` thay vì `dna = []`!).
- Xóa toàn bộ `.lock().unwrap()` ➔ dùng `self.lock_conn()?`.
- Thêm `run_daily_maintenance(&self, retention_days: u64) -> Result<usize, BotError>` (`DELETE FROM candles_1m WHERE open_time < cutoff` + `PRAGMA incremental_vacuum(500)`).

#### `[NEW]` `trading_bot/bot_engine/src/data_engine/db_worker.rs` & `[MODIFY]` `data_engine/mod.rs`
- Tạo `DbWorkerHandle` chạy trên 1 OS thread nền chuyên dụng (`std::thread::Builder::new().name("bot-db-worker".into())`) giao tiếp qua `tokio::sync::mpsc::Sender<DbCommand>` + `oneshot::Sender` (hỗ trợ `CandleRepository` / `StrategyRepository` / `ActivePosition` / `AssetCapitalLedger` / `run_daily_maintenance` bất đồng bộ mà **0% block Tokio Worker**!).

---

## 3. Kế Hoạch Kiểm Thử (Verification Plan)

```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib models:: --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib data_engine:: --jobs 1
```
- Bắt buộc test thêm:
  - `test_sqlite_corrupt_dna_json_returns_none_with_no_silent_empty_vec`
  - `test_sqlite_schema_v2_preserves_state_tables_and_refreshes_cache_tables`
  - `test_sqlite_run_daily_maintenance_deletes_expired_candles`
  - `test_db_worker_concurrent_reads_and_writes_no_deadlock`

# 🗄️ PLAN 02: CORE MODELS ĐA SÀN, FNV-1a `dna_signature` & `DbWorker` SQLITE WAL

> **Thuộc Chủ đề:** Chủ đề 4 (Models & SQLite Schema Đa Sàn) + Chủ đề 5 (Lớp 5: `DbWorker` WAL & Dọn đĩa 1 lần/ngày)
> **Wave thực thi (Swarm):** **Wave 1** *(Nền tảng dữ liệu — chạy song song với Plan 03)*
> **Tài liệu Spec gốc:** [`docs/engine/specs/models/README.md`](../specs/models/README.md)
> **File Ownership độc quyền:**
> - `[MODIFY]` `ferro_trade/ferro_trade_derive/src/lib.rs` (nâng cấp `dna_signature` FNV-1a)
> - `[NEW]` `trading_bot/bot_engine/src/models/asset_key.rs`
> - `[NEW]` `trading_bot/bot_engine/src/models/asset_spec.rs`
> - `[NEW]` `trading_bot/bot_engine/src/models/position_state.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/models/models.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/models/mod.rs`
> - `[NEW]` `trading_bot/bot_engine/src/data_engine/db_worker.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/data_engine/sqlite_impl.rs`

---

## 1. Mục Tiêu

1. Cài đặt chuẩn bộ **6 Models đa sàn** đã chốt tại Chủ đề 4 (`AssetKey` bộ 5, `ExchangeAccountInfo`, `AssetSpec`, `Candle`, `OptimizedDna`, `ActivePosition` 3 struct con, `AssetCapitalLedger`).
2. Vá dứt điểm lỗ hổng `dna_signature()` dùng XOR cộng giao hoán ở `ferro_trade_derive` sang **FNV-1a 64-bit** băm toàn bộ `(tên gen + min + max + step + options)`.
3. Chuyển toàn bộ SQLite I/O ra khỏi luồng Tokio bằng **`DbWorker`** (chạy trên 1 luồng nền riêng, giao tiếp `mpsc + oneshot`), bật `WAL` + `PRAGMA user_version` (tự `DROP & CREATE` khi đổi schema, không viết migration) + tác vụ dọn dữ liệu quá hạn **1 lần/ngày**.

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### Phần A: Nâng cấp `dna_signature` tại `ferro_trade_derive`
#### `[MODIFY]` `ferro_trade/ferro_trade_derive/src/lib.rs`
- Thay phép XOR hiện tại trong `DnaMappable::dna_signature()` bằng hàm băm tất định **FNV-1a 64-bit** (`OFFSET = 0xcbf29ce484222325`, `PRIME = 0x100000001b3`).
- Băm theo đúng thứ tự trường: `field_name`, loại `Range/Options/Nest`, `min.to_bits()`, `max.to_bits()`, `step.to_bits()`, và từng phần tử trong `options` (không phụ thuộc thứ tự ngẫu nhiên, đổi thứ tự gen hay đổi dải `min/max/step` đều đổi chữ ký ngay lập tức!).

### Phần B: 6 Models Cốt Lõi tại `bot_engine/src/models/`
#### `[NEW]` `trading_bot/bot_engine/src/models/asset_key.rs`
```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConnectorType { BinanceRestWs, CTraderOpenApi, Mt5Bridge, PaperSim }

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarketType { CryptoPerp, CryptoSpot, ForexCfd, StockCfd }

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AssetKey {
    pub broker_id: String,
    pub connector_type: ConnectorType,
    pub market_type: MarketType,
    pub account_id: String,
    pub symbol: String,
}
```
- Kèm helper `market_data_key()` trả về `(broker_id, market_type, symbol)` để chia sẻ bảng `candles_1m` giữa Live / Demo / Paper.

#### `[NEW]` `trading_bot/bot_engine/src/models/asset_spec.rs`
- Định nghĩa `ExchangeAccountInfo`, `AssetSpec`, `TradingStatus`, `MmrBracket`, `RateLimitProfile` khớp 1:1 với [`01_asset_key_and_exchange_spec.md`](../specs/models/01_asset_key_and_exchange_spec.md).
- Cung cấp sẵn các hàm toán học chuẩn xác:
  - `floor_qty(&self, raw_qty: f64) -> Option<f64>` (làm tròn xuống `step_size`, chặn `NaN`/`<= 0`).
  - `round_price(&self, raw_price: f64) -> Option<f64>` (làm tròn theo `tick_size`, chống `.unwrap()`).
  - `min_effective_notional(&self, mark_price: f64) -> f64` (`min_notional.max(min_qty * mark_price) * 1.05`).
  - `notional_to_broker_qty(&self, notional_usd: f64, mark_price: f64) -> Option<f64>` (hỗ trợ cả Crypto `notional / mark_price` lẫn Forex cặp chéo `quote_to_account_rate`).

#### `[NEW]` `trading_bot/bot_engine/src/models/position_state.rs`
- Định nghĩa `ActivePosition` tách rạch ròi 3 struct con chống trùng tên biến:
  - `position: PositionCore`
  - `risk: PositionRiskState` (`initial_sl_price` bất biến, `confirmed_sl_price`, `confirmed_tp_price`, `highest_favorable_price`, `peak_timestamp`, `opening_playbook_tag`)
  - `exchange_refs: ExchangeOrderRefs` (`broker_position_id`, `sl_order_id`, `tp_order_id`, `sl_client_order_id`, `tp_client_order_id`, `extra_refs_json`)
- Định nghĩa `AssetCapitalLedger` (`initial_base_capital`, `realized_pnl_sum`, `current_allocated_capital`, `leverage`, `lifecycle_state`, `updated_at_ms`) + công thức bất biến bảo vệ vốn sàn `recompute_allocated_capital()`.

#### `[MODIFY]` `trading_bot/bot_engine/src/models/models.rs`
- Bổ sung vào `CandleExtras`: `taker_buy_quote_vol: Option<f64>` (`Q`), `spread_avg: Option<f64>`.
- Nâng cấp `OptimizedDnaRecord` với `dna_signature: u64`, `dna_width: usize`, `named_params_json: String`, `metrics_json: String`, `expires_at_ms: i64`.

### Phần C: SQLite Schema v2 + `DbWorker` Bất Đồng Bộ
#### `[MODIFY]` `trading_bot/bot_engine/src/data_engine/sqlite_impl.rs`
- Đặt `const CURRENT_SCHEMA_VERSION: u32 = 2;`.
- Khi mở DB: kiểm tra `PRAGMA user_version;`:
  - Nếu khác `CURRENT_SCHEMA_VERSION` ➔ `DROP TABLE IF EXISTS` các bảng cũ (`candles_1m`, `optimized_dna`, `active_positions`, `active_algo_orders`, `asset_capital_ledger`, `asset_specs`) ➔ tạo sạch bảng mới theo Spec Chủ đề 4 ➔ `PRAGMA user_version = 2;`.
- Bật ngay lúc khởi tạo:
  - `PRAGMA journal_mode = WAL;`
  - `PRAGMA synchronous = NORMAL;`
  - `PRAGMA auto_vacuum = INCREMENTAL;`
  - `PRAGMA busy_timeout = 5000;`
- Xóa `.unwrap_or_default()` ở `get_best_dna` ➔ kiểm tra nghiêm ngặt `dna_signature == expected_sig && dna_width == expected_width`; nếu lệch trả `Ok(None)` kèm `warn!`.
- Thêm hàm `run_daily_maintenance(retention_days: u64)`: `DELETE FROM candles_1m WHERE timestamp < cutoff` + `PRAGMA incremental_vacuum(500);`.

#### `[NEW]` `trading_bot/bot_engine/src/data_engine/db_worker.rs`
- Tạo `DbWorkerHandle` bọc 1 OS thread nền duy nhất (hoặc `tokio::task::spawn_blocking` queue) xử lý toàn bộ `DbCommand` qua `mpsc::Sender<DbCommand>` + `oneshot::Sender<Result<...>>` ➔ **0% block luồng Tokio Async**.

---

## 3. Edge Cases Cần Kiểm Tra

- Đổi `min` hoặc `step` của 1 gen bất kỳ trong `HeliosConfigV3` mà giữ nguyên `DNA_WIDTH` ➔ `dna_signature()` PHẢI đổi khác 100%, và `get_best_dna()` phải từ chối DNA cũ.
- 2 tài khoản (`live_main`, `demo_01`) cùng đọc/ghi `candles_1m` cho `("binance", CryptoPerp, "BTCUSDT")` ➔ chỉ lưu 1 bản duy nhất trong SQLite, không nhân đôi dung lượng.
- `AssetSpec::floor_qty` gặp `NaN`, `Inf`, `step_size == 0.0` ➔ trả `None`, không bao giờ `panic!`.

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
1. Test `ferro_trade_derive`: đổi thứ tự gen / đổi `min`/`max`/`step` ➔ `dna_signature()` thay đổi.
2. Test `bot_engine`: `AssetKey` hash/equality, `AssetSpec::floor_qty` & `notional_to_broker_qty` (Crypto + Forex `EURJPY`), `ActivePosition` round-trip SQLite, `PRAGMA user_version` tự tái tạo bảng, `DbWorker` đọc/ghi song song không deadlock, `run_daily_maintenance()` xóa đúng nến quá hạn.

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\ferro_trade\Cargo.toml --lib optimizer::params --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib models:: --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib data_engine:: --jobs 1
```

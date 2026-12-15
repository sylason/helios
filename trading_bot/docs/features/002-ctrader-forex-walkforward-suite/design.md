# Thiết Kế Kỹ Thuật (TDD): Tích Hợp Dữ Liệu Lịch Sử cTrader Open API & Multi-Market Forex Suite (`002-ctrader-forex-walkforward-suite`)

> **Trạng thái:** `Proposed (Pending Review)`  
> **Tiền điều kiện đã hoàn thành (Giai đoạn 1):** Sửa lỗi thiếu hệ số `contract_size * quote_to_account_rate` trong [`paper_trader.rs`](../../../bot_engine/src/execution/paper_trader.rs) (`position_value_multiplier()`, `position_notional_at()`, `position_margin_used()`) — đã pass 20/20 unit tests `paper_trader` (gồm `EURUSD` & `GBPJPY`) và 70/70 unit tests `execution`.

---

## 1. Mục Tiêu & Phạm Vi Nghiệp Vụ

1. **Mở rộng bộ kiểm thử Walk-Forward từ thuần Crypto sang Multi-Market (Crypto Futures + Forex cTrader):**
   - Duy trì bộ 3 Crypto Thượng–Trung–Hạ: `ETHUSDT` – `ADAUSDT` – `WIFUSDT`.
   - Bổ sung bộ 3 Forex Thượng–Trung–Hạ kinh điển: **`EURUSD` – `GBPUSD` – `GBPJPY`** qua chuẩn Spotware **cTrader Open API (WebSocket JSON, port `5036`)**.
2. **Công tắc Bật/Tắt Linh Hoạt 2 Tầng:**
   - **Tầng Market (`market_enabled`):** Bật/tắt toàn bộ nhóm `"crypto_futures"` hoặc `"forex_ctrader"` ngay trong JSON hoặc qua CLI `--market crypto_futures` / `--market forex`.
   - **Tầng Asset (`cases[].enabled`):** Bật/tắt từng cặp riêng lẻ (VD: chỉ bật `EURUSD`, tắt `GBPJPY`) hoặc qua CLI `--only EURUSD,GBPUSD`.
3. **Độc Lập Vốn Theo Thị Trường & Đồng Bộ Parity Optimizer (`ProspectorRunner`):**
   - Bổ sung `market_defaults` trong `SuiteConfigFile` để tách riêng cấu hình mặc định cho `forex_ctrader` (`initial_cash = 5000.0`, `leverage = 20.0`, `commission_rate = 0.000035`, `fractional_unit = 0.01`) mà không làm hỏng cấu hình `$60` của Crypto.
   - Truyền `initial_cash` thực tế của từng case vào `ProspectorRunner` (`initial_cash_override: Option<f64>`) để triệt tiêu bẫy veto 100% lệnh Forex khi GA vẫn đọc cứng `60.0` từ `helios_optimizer_config.json`.

---

## 2. Kiến Trúc & Luồng Dữ Liệu (Data Lineage)

```mermaid
flowchart TD
    Env["examples/.env (CTRADER_CLIENT_ID, SECRET, ACCESS_TOKEN, ACCOUNT_ID)"] --> CTrader["examples/common/ctrader_client.rs"]
    Suite["suite_quick.json / suite_full.json (market_enabled + market_defaults + cases)"] --> SuiteCfg["examples/common/suite_config.rs"]
    CLI["--market / --only"] --> SuiteCfg
    SuiteCfg -->|"crypto_futures enabled"| Binance["InitialSync (Binance REST)"]
    SuiteCfg -->|"forex_ctrader enabled"| CTrader
    CTrader -->|"AppAuth 2100 -> AccountAuth 2102 -> Symbols 2114/2116"| Spec["AssetSpec ForexCfd (contract_size=100k, step=0.01, quote_to_account_rate)"]
    CTrader -->|"GetTrendbars 2137 (chunk <= 6 days, pace <= 4 req/s)"| DB["SqliteStore (candles_1m)"]
    Binance --> SpecCrypto["AssetSpec CryptoPerp"]
    Binance --> DB
    DB --> Runner["walk_forward_smart_seed.rs"]
    Spec --> Runner
    SpecCrypto --> Runner
    Runner -->|"initial_cash_override + SharedMarketContext"| GA["ProspectorRunner -> ferro_trade"]
    Runner -->|"FastChunked / ParityActor"| Paper["PaperExecutionEngine -> PaperTrader"]
```

---

## 3. Hợp Đồng Module & Công Thức Kỹ Thuật

### 3.1. `examples/common/ctrader_client.rs` (Adapter Lịch Sử + Rate Limit cTrader)
- **Transport:** `tokio-tungstenite` (`0.26`, tái sử dụng dependency đã có sẵn trong `Cargo.lock` qua `[dev-dependencies]` của `bot_engine/Cargo.toml`) kết nối JSON WebSocket `wss://demo.ctraderapi.com:5036` (hoặc `wss://live.ctraderapi.com:5036` khi `CTRADER_ENV=live`, cho phép override qua `CTRADER_WS_URL`).
- **Thông số `.env` bắt buộc khi chạy `forex_ctrader`:**
  - `CTRADER_ENV` (`demo` mặc định / `live`)
  - `CTRADER_CLIENT_ID`
  - `CTRADER_CLIENT_SECRET`
  - `CTRADER_ACCESS_TOKEN`
  - `CTRADER_ACCOUNT_ID` (`i64` — `ctidTraderAccountId`)
  - Tuỳ chọn: `CTRADER_BROKER_ID` (mặc định `"ctrader"`), `CTRADER_RATE_LIMIT_MS` (mặc định `250` ms/request = `4 req/s`, an toàn dưới trần cứng `5 req/s` của Spotware cho `ProtoOAGetTrendbarsReq`).
- **Fail-Closed nếu thiếu credentials:** Chỉ kiểm tra khi có ít nhất 1 case `forex_ctrader` đang bật; báo lỗi rõ biến `.env` nào còn thiếu và trỏ tới [`examples/.env.example`](../../../bot_engine/examples/.env.example). Crypto-only runs không bị ảnh hưởng.
- **Điều tiết tốc độ (`CtraderRateLimiter`) & An toàn kết nối:**
  - Giãn cách tối thiểu `min_interval_ms` (`250ms`, tối đa `4 req/s` < `5 req/s`).
  - Xử lý tự động `PROTO_OA_HEARTBEAT_EVENT` (`payloadType: 51`) cả hai chiều.
  - Khớp response theo `clientMsgId`, bắt `ProtoErrorRes` (`payloadType: 50` hoặc `2142`): nếu lỗi rate-limit / tạm thời → exponential backoff (`500ms -> 1s -> 2s -> 4s`, tối đa `4` lần retry); nếu lỗi xác thực (`CH_ACCESS_TOKEN_INVALID`, `INVALID_REQUEST`...) → fail-closed ngay.
- **Giải mã Nến M1 (`ProtoOAGetTrendbarsReq = 2137` / `Res = 2138`):**
  - Khoảng mỗi request chia tối đa **`6 ngày`** (`518_400_000 ms <= 7 ngày` giới hạn Spotware `604_800_000 ms`), tải lùi/tiến tuần tự tương đương `InitialSync::ensure_history` + `fill_gap`, ghi vào `SqliteStore` qua `save_candles`.
  - Xử lý khoảng nghỉ cuối tuần Forex (Thứ 6 ~22:00 UTC → Chủ Nhật ~22:00 UTC): nếu chunk cuối tuần trả về rỗng nhưng chưa chạm biên `start_ts`, tiếp tục bước sang chunk tiếp theo thay vì coi là hết dữ liệu hoặc treo vòng lặp.
  - Công thức giải mã theo đặc tả Spotware Open API:
    - `timestamp_ms = utcTimestampInMinutes * 60_000`
    - `low_f = low as f64 / 100_000.0`
    - `open = (low + deltaOpen) as f64 / 100_000.0`
    - `high = (low + deltaHigh) as f64 / 100_000.0`
    - `close = (low + deltaClose) as f64 / 100_000.0`
    - Làm tròn sạch theo `digits` (`scale = 10_f64.powi(digits)`).
- **Xây dựng `AssetSpec` chuẩn Forex & Quy đổi Cross-Quote (`GBPJPY`):**
  - Từ `PROTO_OA_SYMBOLS_LIST_RES` (`2115`) & `PROTO_OA_SYMBOL_BY_ID_RES` (`2117`):
    - `tick_size = 10_f64.powi(-(digits as i32))` (`EURUSD`/`GBPUSD`: `0.00001`, `GBPJPY`: `0.001`).
    - `contract_size = (lotSize as f64) / 100.0` (vì Spotware biểu diễn `lotSize`/`minVolume`/`stepVolume`/`maxVolume` theo đơn vị `0.01` base unit = cents).
    - `min_qty = (minVolume as f64) / (lotSize as f64)` (tối thiểu `0.01` lot nếu broker trả `>= 0`).
    - `step_size = (stepVolume as f64) / (lotSize as f64)`.
    - `max_qty = (maxVolume as f64) / (lotSize as f64)`.
  - **`quote_to_account_rate` (tài khoản USD):**
    - Nếu 3 ký tự cuối của symbol == `"USD"` (`EURUSD`, `GBPUSD`): `1.0`.
    - Nếu 3 ký tự cuối là `"JPY"` (`GBPJPY`): lấy giá đóng nến M1 mới nhất của **`USDJPY`** trên cTrader → `quote_to_account_rate = 1.0 / usdjpy_close` (hoặc tổng quát tra `USD{QUOTE}` → `1/close` hoặc `{QUOTE}USD` → `close`).

### 3.2. `examples/common/suite_config.rs` & Suite JSONs
- Chuẩn hóa `MarketKind::CryptoFutures` (giữ `#[serde(rename = "crypto_futures", alias = "futures", alias = "binance_futures")]`), `folder_slug()` trả `"crypto_futures"`.
- Mở rộng `MarketKind::is_supported(self)` cho phép `Self::CryptoFutures | Self::ForexCtrader`.
- Thêm `market_enabled: HashMap<MarketKind, bool>` và `market_defaults: HashMap<MarketKind, MarketSuiteOverrides>` vào `SuiteConfigFile` (tương thích ngược `#[serde(default)]`).
- Thêm `only_markets: Option<Vec<MarketKind>>` vào `SuiteCliOverrides` và cờ `--market crypto_futures,forex_ctrader` (chấp nhận alias `futures`/`crypto` -> `CryptoFutures`, `forex`/`fx`/`ctrader` -> `ForexCtrader`).
- Thứ tự ưu tiên cấu hình mỗi case: `CLI overrides > case config > market_defaults[case.market] > suite.defaults`.
- Trong `suite_quick.json` & `suite_full.json`: giữ 3 case Crypto (`ETHUSDT`, `ADAUSDT`, `WIFUSDT`, `market = "crypto_futures"`) và thêm 3 case Forex (`EURUSD`, `GBPUSD`, `GBPJPY`) với `market_enabled.crypto_futures = true`, `market_enabled.forex_ctrader = false` (chỉ bật khi chạy `--market forex` hoặc đổi sang `true` sau khi người dùng điền `.env`), kèm `market_defaults.forex_ctrader` dùng `initial_cash: 5000.0, leverage: 20.0, commission_rate: 0.000035, fractional_unit: 0.01`.

### 3.3. `ProspectorRunner` Initial Cash Parity & `walk_forward_smart_seed.rs`
- Thêm `ProspectorRunner::run_optimization_cycle_range_for_strategy_with_cash(...)` nhận thêm `initial_cash_override: Option<f64>` (giữ nguyên các hàm cũ truyền `None` để 0% breaking change).
- Trong `run_optimization_cycle_range_internal`, dùng `effective_initial_cash = initial_cash_override.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(account.initial_cash)` cho cả GA Backtest (`BacktestBuilder::cash`), WFE Gate (`wfe_cfg.initial_cash`), và IS Breakdown (`is_cfg.initial_cash`).
- Trong `walk_forward_smart_seed.rs`, phân nhánh Ingestion & Spec theo `cfg.market`:
  - `MarketKind::Futures` → `InitialSync` (Binance) như cũ.
  - `MarketKind::ForexCtrader` → `CtraderHistoricalClient` từ `.env` (`ensure_history` + `fill_gap` + `fetch_forex_asset_spec`).
- Gỡ bỏ cảnh báo `PARITY WARNING` giả ở `walk_forward_smart_seed.rs:1106` vì `ProspectorRunner` đã nhận đúng `cfg.initial_cash`.

---

## 4. Bảng Cây Quyết Định & Edge Cases Chính

| Tình huống thực tế | Đầu vào / Điều kiện | Nhánh xử lý | Đầu ra mong đợi |
| :--- | :--- | :--- | :--- |
| Chạy Crypto không cấu hình cTrader `.env` | `market_enabled.forex_ctrader = false`, `--only ETHUSDT` | Không khởi tạo `CtraderHistoricalClient` | Chạy Binance bình thường, **không đòi** `CTRADER_*` |
| Bật Forex nhưng chưa điền `.env` | `--market forex` hoặc `forex_ctrader = true`, thiếu `CTRADER_ACCESS_TOKEN` | Fail-Closed ngay trước khi mở WS | Báo lỗi rõ biến thiếu và đường dẫn `examples/.env.example` |
| Kéo 53–75 ngày M1 gặp cuối tuần Forex | Chunk `[Thứ 7 -> Chủ Nhật]` trả 0 trendbars | `has_no_bars_in_weekend` vẫn tiến/lùi hết dải `[start..end]` | Không lặp vô hạn; dữ liệu nến tuần giao dịch được nạp đủ |
| Sàn trả `minVolume/lotSize` quy mô cents & `GBPJPY` | `digits = 3`, `lotSize = 10_000_000`, `minVolume = 100_000`, `USDJPY = 152.0` | `tick_size = 0.001`, `contract_size = 100_000`, `min_qty = 0.01`, `quote_to_account_rate = 1 / 152.0` | `PaperTrader` tính PnL, Margin, Exit Fee và ROE% quy đổi về USD chính xác |
| Chạy GA cho `GBPUSD` ở `initial_cash = 5000`, `leverage = 20` | `dynamic_min_order_usd ≈ $2,560`, `max_margin_notional = 5000 * 0.1 * 20 = $10,000` | `ProspectorRunner` nhận `initial_cash_override = Some(5000.0)` | GA và PaperTrader đồng bộ 100%, không bị Veto 100% lệnh do `initial_cash = 60.0` |

---

## 5. Phạm Vi Ngoài Kế Hoạch Này (Sẽ Làm Ở Bước Sau)
- Tích hợp `cTrader` vào live runtime engine (`bot_engine/src/data_engine/`, `live_engine.rs`, `order_executor.rs`) — thuộc **Chặng 2/3 của `001-unified-multi-venue-core`**.
- Chiến thuật **Nuke Leverage (`100x..1000x`)** và **Liquidation Watchdog Cross Margin**.
- Tái cấu trúc 3 tầng **Helios (`A: Gatekeeper Rolling 3-Regime + RangeBound + Chaos -> B: Momentum -> C: Risk`)** — sẽ quay lại hỏi ý kiến người dùng ngay sau khi Giai đoạn 2 hoàn tất & kiểm thử xong.

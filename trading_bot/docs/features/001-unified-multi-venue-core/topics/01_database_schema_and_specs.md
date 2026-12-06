# Chủ Đề 01: Thiết Kế Database Sạch, Cha-Con `AssetSpec` & Bảng `base_candles`

> **Thuộc hồ sơ:** [`001-unified-multi-venue-core`](../spec.md)  
> **Trạng thái:** `Draft`

---

## 1. Nguyên Tắc Thiết Kế Cốt Lõi (Khắc Phục Điểm Yếu Schema Cũ)

Hệ thống trước đây trong `sqlite_impl.rs` mắc 3 vấn đề khi mở rộng đa sàn / đa tài khoản:
1. Dùng khóa ghép quá dài (`5–9` cột chữ + số như `leverage_x100`) làm `PRIMARY KEY` ở các bảng giao dịch/DNA.
2. Nhét chung trường đặc thù Crypto Perp (`mmr_brackets_json`) và trường Forex (`contract_size`, `quote_to_account_rate`, `broker_limits_json`) vào chung 1 bảng `asset_specs`.
3. `candles_1m`, `active_algo_orders`, `optimized_params` vẫn khóa theo `symbol` đơn lẻ (dễ trộn nến `Live` vs `Testnet` hoặc `Binance` vs sàn khác).

### Bộ Quy Tắc Chuẩn Hóa Mới
- **Khóa chính đơn (`id`):** Mọi bảng thực thể đều dùng 1 cột `id` gọn (`TEXT` UUID hoặc `INTEGER` tự tăng) làm `PRIMARY KEY` và dùng làm `FOREIGN KEY` liên kết bảng cha ➔ bảng con.
- **Cập nhật bảng cha bằng `UPSERT`, CẤM `INSERT OR REPLACE`:** Vì trong SQLite, `INSERT OR REPLACE` ngầm **`DELETE` dòng cũ rồi mới `INSERT`**, dễ kích hoạt `ON DELETE CASCADE` làm mất dữ liệu con! Toàn bộ bảng cha (`asset_specs`, `broker_accounts`, `managed_assets`, `active_positions`) bắt buộc dùng `INSERT ... ON CONFLICT(...) DO UPDATE SET ...` để giữ nguyên `id` cũ khi thêm mới hoặc cập nhật từ API/WS sàn.
- **Bảo vệ dữ liệu quý (`ON DELETE RESTRICT`):** Các bảng lịch sử & nến (`base_candles`, `trade_history`) gắn `ON DELETE RESTRICT` để SQLite chặn lỗi ngay nếu code lỡ tay `DELETE` bảng cha; chỉ bảng phụ trợ (`asset_spec_crypto_perp`, `active_protection_orders`) giữ `ON DELETE CASCADE`.
- **Tìm kiếm theo tên tự nhiên (`INDEX`):** Đánh `UNIQUE INDEX` hoặc `INDEX` trên các cột chữ quen thuộc (`broker_id`, `connector_type`, `market_type`, `account_name`, `symbol`, `strategy_id`).
- **Đòn bẩy là số nguyên (`INTEGER` / `u32`):** `trading_leverage` (VD: `20` cho `20x`, nhập thẳng từ UI/DB và truyền thẳng lên API/WS sàn) là thuộc tính số nguyên (`INTEGER`), chỉ đổi sang `margin_rate = 1.0 / (trading_leverage as f64)` lúc gọi `ferro_trade::BacktestBuilder`, không cần `leverage_x100` và không nhét vào khóa chính.
- **Tên biến bám sát tên API sàn:** Trong `AssetSpec`, thay `step_size` / `market_step_size` mập mờ bằng **`lot_step_size`** (từ filter `LOT_SIZE.stepSize` của Binance) và **`market_lot_step_size`** (từ filter `MARKET_LOT_SIZE.stepSize` của Binance).

---

## 2. Sơ Đồ Quan Hệ 5 Nhóm Bảng (ERD)

```mermaid
erDiagram
    broker_accounts ||--o{ managed_assets : "1 ví cấp vốn cho N cặp (account_id)"
    asset_specs ||--o| asset_spec_crypto_perp : "mở rộng Crypto Perp (spec_id)"
    asset_specs ||--o{ managed_assets : "1 luật sàn dùng cho N cặp/account (spec_id)"
    asset_specs ||--o{ base_candles : "nến gốc từng sàn+symbol (spec_id)"
    managed_assets ||--o| active_positions : "tối đa 1 vị thế mở/cặp (asset_id)"
    active_positions ||--o{ active_protection_orders : "lệnh SL/TP bảo vệ (position_id)"
    managed_assets ||--o{ trade_history : "lịch sử lệnh đã đóng (asset_id)"
    managed_assets ||--o{ strategy_dnas : "DNA active + kho elite archive (asset_id)"
```

> [!NOTE]
> **Giải thích quan hệ `managed_assets` ➔ `asset_specs` (Trả lời câu hỏi `asset_id` ở `asset_specs`):**
> `asset_specs` đại diện cho **luật của sàn trên một cặp tiền** (ví dụ `BTCUSDT` trên Binance Futures: `tick_size = 0.1`, `LOT_SIZE`, `MARKET_LOT_SIZE`), còn `managed_assets` đại diện cho **bot đang chạy cặp tiền đó trên một tài khoản cụ thể** (ví dụ tài khoản `Live_Main` vs `PaperSim` cùng trade `BTCUSDT`). Vì nhiều tài khoản/môi trường có thể dùng **chung 1 luật sàn và 1 kho nến**, nên `managed_assets` giữ khóa ngoại **`spec_id`** trỏ sang `asset_specs.id` (thay vì bắt `asset_specs` giữ `asset_id` làm nhân bản trùng dữ liệu luật sàn và nến).

---

## 3. Chi Tiết 5 Nhóm Bảng

### Nhóm 1: Tài Khoản Sàn & Sổ Cái Từng Asset (`broker_accounts` ➔ `managed_assets`)
1. **`broker_accounts`** *(quản lý ví tổng realtime)*:
   - `id` (`TEXT PRIMARY KEY`, UUID)
   - `broker_id` (`TEXT NOT NULL`, VD: `"binance"`, `"binance_testnet"`, `"exness"`)
   - `connector_type` (`TEXT NOT NULL`, VD: `"binance_rest_ws"`, `"paper_sim"`)
   - `market_type` (`TEXT NOT NULL`, VD: `"crypto_perp"`, `"forex_cfd"`)
   - `account_name` (`TEXT NOT NULL`, VD: `"live_main"`, `"testnet_01"`, `"paper_wf"`)
   - `currency` (`TEXT NOT NULL`, VD: `"USDT"`)
   - `wallet_balance` (`REAL NOT NULL`) — tổng số dư ví sàn
   - `available_balance` (`REAL NOT NULL`) — số dư rảnh thực tế trên sàn
   - `updated_at_ms` (`INTEGER NOT NULL`)
   - *Ràng buộc:* `UNIQUE(broker_id, connector_type, market_type, account_name)`

2. **`managed_assets`** *(thay thế & nâng cấp `asset_capital_ledger`)*:
   - `id` (`TEXT PRIMARY KEY`, UUID — gọi là **`asset_id`**)
   - `account_id` (`TEXT NOT NULL REFERENCES broker_accounts(id) ON DELETE CASCADE`)
   - `spec_id` (`TEXT NOT NULL REFERENCES asset_specs(id) ON DELETE RESTRICT`)
   - `symbol` (`TEXT NOT NULL`, để đọc/log nhanh)
   - `initial_base_capital` (`REAL NOT NULL`) — vốn sàn bảo vệ (Base Floor)
   - `realized_pnl_sum` (`REAL NOT NULL`) — tổng lời/lỗ đã chốt
   - `current_allocated_capital` (`REAL NOT NULL`) — ngân sách hiện hành của riêng bot này (`asset_budget`)
   - `trading_leverage` (`INTEGER NOT NULL`) — đòn bẩy số nguyên bot đang cấu hình chạy & gửi thẳng lên sàn (VD: `20`)
   - `lifecycle_state` (`TEXT NOT NULL`) — `Inactive`, `Starting`, `RunningActive`, `Paused`, `InsufficientCapitalStopped`, `GracefulStopping`, `ErrorIsolated`
   - `updated_at_ms` (`INTEGER NOT NULL`)
   - *Ràng buộc:* `UNIQUE(account_id, symbol)`

### Nhóm 2: Luật Giao Dịch Đa Sàn (`asset_specs` + Bảng con theo `market_type`)
1. **`asset_specs`** *(bảng cha — chỉ chứa luật chung mà mọi thị trường đều có)*:
   - `id` (`TEXT PRIMARY KEY`, UUID — gọi là **`spec_id`**)
   - `broker_id` (`TEXT NOT NULL`), `connector_type` (`TEXT NOT NULL`), `market_type` (`TEXT NOT NULL`), `symbol` (`TEXT NOT NULL`)
   - `status` (`TEXT NOT NULL`: `Trading`, `Halted`, `Delisted`)
   - `base_interval_ms` (`INTEGER NOT NULL`, mặc định `60_000` cho nến gốc 1m)
   - `tick_size` (`REAL NOT NULL` — từ `PRICE_FILTER.tickSize`)
   - `lot_step_size` (`REAL NOT NULL` — từ `LOT_SIZE.stepSize`, dùng cho lệnh Limit)
   - `market_lot_step_size` (`REAL` — từ `MARKET_LOT_SIZE.stepSize`, `NULL` nếu sàn dùng chung `lot_step_size`)
   - `min_qty` (`REAL NOT NULL`), `max_qty` (`REAL NOT NULL`)
   - `min_notional` (`REAL NOT NULL`)
   - `max_leverage` (`REAL NOT NULL` — trần đòn bẩy tối đa của sàn)
   - `maker_fee` (`REAL NOT NULL`), `taker_fee` (`REAL NOT NULL`)
   - `price_precision` (`INTEGER NOT NULL`), `qty_precision` (`INTEGER NOT NULL`)
   - `is_exchange_synced` (`INTEGER NOT NULL`, `1` = tải thật từ sàn, `0` = mặc định/giả lập không hợp lệ khi trade thật)
   - `updated_at_ms` (`INTEGER NOT NULL`)
   - *Ràng buộc:* `UNIQUE(broker_id, connector_type, market_type, symbol)`
2. **`asset_spec_crypto_perp`** *(bảng con tạo ngay trong đợt này)*:
   - `spec_id` (`TEXT PRIMARY KEY REFERENCES asset_specs(id) ON DELETE CASCADE`)
   - `mmr_brackets_json` (`TEXT NOT NULL`)
   - `max_num_algo_orders` (`INTEGER`)
   - `funding_interval_hours` (`INTEGER`, mặc định `8`)
3. **Bảng con tương lai (chỉ tạo khi triển khai cTrader/MT5/Stock — đúng YAGNI):**
   - `asset_spec_forex_cfd` (`spec_id` FK, `contract_size`, `pip_size`, `swap_long`, `swap_short`, `quote_to_account_rate`, `trading_sessions_json`)
   - `asset_spec_stock` (`spec_id` FK, `lot_size`, `settlement_days`, `shortable`, `exchange_tz`)

### Nhóm 3: Vị Thế, Lệnh Bảo Vệ & Lịch Sử (`active_positions` ➔ `active_protection_orders`, `trade_history`)
1. **`active_positions`**:
   - `id` (`TEXT PRIMARY KEY`, UUID — gọi là **`position_id`**)
   - `asset_id` (`TEXT NOT NULL UNIQUE REFERENCES managed_assets(id) ON DELETE CASCADE`) *(mỗi `asset_id` tối đa 1 vị thế mở)*
   - `side` (`TEXT NOT NULL`: `Long`, `Short`), `qty` (`REAL NOT NULL`), `entry_price` (`REAL NOT NULL`)
   - `break_even_price` (`REAL`), `entry_timestamp` (`INTEGER NOT NULL`), `margin_used` (`REAL NOT NULL`), `liquidation_price` (`REAL`)
   - `initial_sl_price` (`REAL`), `confirmed_sl_price` (`REAL`), `confirmed_tp_price` (`REAL`)
   - `highest_favorable_price` (`REAL NOT NULL`), `peak_timestamp` (`INTEGER NOT NULL`), `opening_playbook_tag` (`TEXT`)
   - `broker_position_id` (`TEXT`), `extra_refs_json` (`TEXT`)
2. **`active_protection_orders`** *(thay `active_algo_orders` cũ khóa theo `symbol`)*:
   - `id` (`TEXT PRIMARY KEY`, UUID)
   - `position_id` (`TEXT NOT NULL REFERENCES active_positions(id) ON DELETE CASCADE`)
   - `order_role` (`TEXT NOT NULL`: `StopLoss`, `TakeProfit`)
   - `exchange_order_id` (`TEXT NOT NULL`), `client_order_id` (`TEXT`)
   - `trigger_price` (`REAL`), `updated_at_ms` (`INTEGER NOT NULL`)
3. **`trade_history`**:
   - `id` (`TEXT PRIMARY KEY`, UUID)
   - `asset_id` (`TEXT NOT NULL REFERENCES managed_assets(id) ON DELETE RESTRICT`)
   - `exchange_order_id` (`TEXT`), `side` (`TEXT NOT NULL`), `qty` (`REAL NOT NULL`)
   - `entry_price` (`REAL NOT NULL`), `exit_price` (`REAL NOT NULL`)
   - `gross_pnl` (`REAL NOT NULL`), `commission` (`REAL NOT NULL`), `net_pnl` (`REAL NOT NULL`)
   - `exit_reason` (`TEXT NOT NULL`), `playbook_tag` (`TEXT`), `opened_at_ms` (`INTEGER NOT NULL`), `closed_at_ms` (`INTEGER NOT NULL`)
   - *Index:* `INDEX(asset_id, closed_at_ms)`

### Nhóm 4: Bộ Nhớ DNA (`strategy_dnas` — Lưu JSON + Cột lọc ngoài)
- **Lý do chọn JSON thay vì bảng cột cố định cho gen:** Số lượng gen và cấu trúc của `HeliosStrategyV3` đang phát triển liên tục. Lưu `dna_json` (`[f64]`) + `named_params_json` (`HashMap<String, f64>`) giúp **không phải `ALTER TABLE`** mỗi lần thêm/bớt scanner; còn các cột metadata đặt ở ngoài để SQL tìm, lọc, xóa cực nhanh:
- **`strategy_dnas`**:
  - `id` (`TEXT PRIMARY KEY`, UUID)
  - `asset_id` (`TEXT NOT NULL REFERENCES managed_assets(id) ON DELETE CASCADE`)
  - `strategy_id` (`TEXT NOT NULL`)
  - `role` (`TEXT NOT NULL`: `ActiveChampion`, `EliteArchive`)
  - `is_active` (`INTEGER NOT NULL`: `1` / `0`)
  - `trading_leverage` (`INTEGER NOT NULL`)
  - `dna_signature` (`INTEGER NOT NULL`), `dna_width` (`INTEGER NOT NULL`)
  - `dna_key_hex` (`TEXT NOT NULL` — mã định danh bộ gen đã snap để chống trùng trong `EliteArchive`)
  - `dna_json` (`TEXT NOT NULL`), `named_params_json` (`TEXT`), `stats_json` (`TEXT`)
  - `is_fitness` (`REAL NOT NULL`), `oos_score` (`REAL`), `return_pct` (`REAL`), `max_dd_pct` (`REAL`), `total_trades` (`INTEGER`)
  - `created_at_bar_ms` (`INTEGER NOT NULL`), `last_validated_bar_ms` (`INTEGER NOT NULL`), `expires_at_ms` (`INTEGER`)
  - *Index:* `INDEX(asset_id, strategy_id, role, dna_signature)`, `INDEX(asset_id, strategy_id, is_active)`

### Nhóm 5: Dữ Liệu Nến Gốc (`base_candles` — Bỏ `timeframe`, Khóa `spec_id`)
- Chỉ lưu **khung dữ liệu gốc tải từ sàn** (VD: `1m` trên Binance; mọi khung lớn `5m, 15m, 1h, 4h` để `ferro_trade` resample nóng trong RAM bằng `GlobalCache` + `moka`, không lưu trùng xuống DB và không dùng Redis).
- **Lý do phải giữ bảng `base_candles` trên đĩa:** Khởi động 10–100 bot cần `30–33 ngày` lịch sử (`43,200+` nến/mã); nếu tải lại từ API sẽ đụng rate limit sàn và chậm hàng giờ. Có `base_candles` chỉ tải 1 lần và chỉ vá gap vài phút khi chạy lại.
- **`base_candles`**:
  - `spec_id` (`TEXT NOT NULL REFERENCES asset_specs(id) ON DELETE RESTRICT`)
  - `open_time` (`INTEGER NOT NULL`)
  - `open` (`REAL NOT NULL`), `high` (`REAL NOT NULL`), `low` (`REAL NOT NULL`), `close` (`REAL NOT NULL`), `volume` (`REAL NOT NULL`)
  - `quote_volume` (`REAL`), `taker_buy_volume` (`REAL`), `trade_count` (`INTEGER`), `taker_buy_quote_vol` (`REAL`), `spread_avg` (`REAL`)
  - *Khóa chính:* `PRIMARY KEY (spec_id, open_time)` *(siêu gọn, tự động tách riêng Binance Live `"binance"` vs Binance Testnet `"binance_testnet"` nhờ `spec_id` riêng!)*.

# 📡 PLAN 08: TỰ PHỤC HỒI WEBSOCKET (`Heartbeat + Reconnect`), LUỒNG `MarkPrice@1s` & SỬA `GapFiller`

> **Thuộc Chủ đề:** Chủ đề 3 (Phần C — Độ bền kết nối mạng & Tự phục hồi dữ liệu)
> **Wave thực thi (Swarm):** **Wave 3** *(Sau khi Plan 02 & Plan 06 xong — chạy song song với Plan 05 & Plan 07)*
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_3_MULTI_BROKER_ARCHITECTURE.md`](../TOPIC_3_MULTI_BROKER_ARCHITECTURE.md)
> **File Ownership độc quyền:**
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/ws_manager.rs` (Heartbeat Watchdog, Exponential Backoff Reconnect, stream `markPrice@1s`, sửa lỗi hardcode Mainnet)
> - `[MODIFY]` `trading_bot/bot_engine/src/data_engine/binance_rest.rs` (đồng bộ `server_time_offset_ms`, nạp đủ `AssetSpec` & `ExchangeAccountInfo`, sửa `GapFiller` tôn trọng `use_testnet`)
> - `[MODIFY]` `trading_bot/bot_engine/src/data_engine/binance_stream.rs` (parse đầy đủ `markPriceUpdate`, `taker_buy_quote_vol (Q)`, trả lỗi rõ khi ngắt kết nối)

---

## 1. Mục Tiêu

1. **Chấm dứt lỗi `WsManager` mù rớt mạng:** Thay vòng lặp `loop { sleep(60s) }` vô dụng hiện tại bằng **Heartbeat Watchdog** + **Auto-Reconnect Exponential Backoff** (`1s ➔ 2s ➔ 4s ➔ ... max 30s` kèm Jitter) cho cả:
   - **Combined Market Stream** (`{symbol}@kline_1m` + `{symbol}@markPrice@1s`).
   - **User Data Stream** (tự động gia hạn `listenKey` mỗi 30 phút; mất kết nối tự xin `listenKey` mới).
2. **Sửa lỗi `GapFiller` hardcode Mainnet (`ws_manager.rs`):** Truyền đúng `use_testnet` / `base_url` của môi trường đang chạy khi gọi `InitialSync::fill_gap()` sau mỗi lần reconnect!
3. **Nạp đầy đủ dữ liệu sàn thật vào `ExchangeAccountInfo` & `AssetSpec` (`binance_rest.rs`):**
   - Bổ sung parse đầy đủ từ `/fapi/v1/exchangeInfo` (`serverTime`, `rateLimits`, `status == TRADING`, `MARKET_LOT_SIZE`, `PERCENT_PRICE`, `MAX_NUM_ALGO_ORDERS`) và `/fapi/v3/account` (`canTrade`, `feeTier`, `multiAssetsMargin`, `availableBalance`).
   - Bổ sung parse `taker_buy_quote_asset_volume` (`Q`) trong cả REST klines và WebSocket kline stream.
4. **Đối soát sau khi có mạng lại (`Post-Reconnect Reconciliation`):** Sau mỗi lần WebSocket nối lại thành công ➔ bắn sự kiện `SystemEvent::StreamReconnected` để `AssetActor` chạy `fill_gap()` lấp nến thiếu và đối soát lại vị thế mở trên sàn!

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### `[MODIFY]` `trading_bot/bot_engine/src/data_engine/binance_stream.rs`
- Bổ sung event **`MarketTickEvent`**:
  - `CandleClosed(Candle)` (nến `1m` đã đóng — đi kèm đủ `taker_buy_quote_vol (Q)`).
  - `MarkPriceTick { symbol: String, mark_price: f64, timestamp_ms: i64 }` (phục vụ Nhịp Nhanh `1s` Live Trailing SL).
- Xử lý rõ tín hiệu `Close` frame / `Ping-Pong` / read timeout thay vì nuốt lỗi im lặng.

### `[MODIFY]` `trading_bot/bot_engine/src/execution/ws_manager.rs`
- **Heartbeat Watchdog:** Theo dõi `last_message_at: Instant` trên mỗi kết nối WS. Nếu quá `heartbeat_timeout_secs` (mặc định `15s` cho Market Stream vì có `markPrice@1s`, `65s` cho User Stream) không nhận bất kỳ gói tin hay Pong nào ➔ chủ động ngắt kết nối và kích hoạt Reconnect!
- **Auto-Reconnect Exponential Backoff:**
  ```text
  Mất kết nối / Timeout
    ➔ Log warn! + tăng attempt
    ➔ Ngủ backoff = min(1s * 2^attempt, 30s) + random jitter (0..500ms)
    ➔ Kết nối lại & tự động re-subscribe toàn bộ danh sách symbol trong Routing Table
    ➔ Gọi InitialSync::with_env(use_testnet).fill_gap() lấp đủ nến 1m bị mất
    ➔ Phát event StreamReconnected để các AssetActor đối soát lại vị thế thật trên sàn!
  ```
- **Định tuyến `O(1)` cho cả `CandleClosed` lẫn `MarkPriceTick`** theo `AssetKey` mà không làm phiền các actor khác.

### `[MODIFY]` `trading_bot/bot_engine/src/data_engine/binance_rest.rs`
- Đổi `InitialSync` nhận rõ `use_testnet: bool` (xóa hoàn toàn constructor hardcode Mainnet âm thầm).
- Thêm `fetch_exchange_account_info()` & `fetch_full_asset_spec()` ánh xạ đủ 100% các trường của [`01_asset_key_and_exchange_spec.md`](../specs/models/01_asset_key_and_exchange_spec.md), đồng thời đồng bộ `server_time_offset_ms = server_time - local_time`.
- Bắt header `X-MBX-USED-WEIGHT-1M` trên mọi response REST đẩy ngược về `WeightMonitor::sync_from_exchange_header()`.

---

## 3. Edge Cases Cần Kiểm Tra

- Mất mạng 3 phút trong lúc đang giữ vị thế Long trên Testnet ➔ WS tự reconnect, `GapFiller` gọi đúng endpoint **Testnet** (không phải Mainnet!) tải bù 3 cây nến `1m`, và `AssetActor` đối soát lại vị thế (nếu trong 3 phút đó SL trên sàn đã khớp thì cập nhật vị thế về `None` ngay!).
- Đồng hồ Windows lệch 2.5 giây so với server Binance ➔ `server_time_offset_ms` tự bù trừ ➔ không dính lỗi `-1021 Timestamp outside recvWindow`.
- Nhận nến `kline` có `Q` (taker buy quote volume) hợp lệ ➔ lưu đủ vào `Candle.extras.taker_buy_quote_vol`.

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
1. `test_ws_backoff_schedule_caps_at_30s`
2. `test_parse_binance_mark_price_1s_and_kline_with_taker_quote_vol`
3. `test_initial_sync_selects_testnet_vs_mainnet_url_correctly`
4. `test_parse_exchange_info_into_full_asset_spec_including_algo_limits`

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib data_engine:: --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib execution::ws_manager --jobs 1
```

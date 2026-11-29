# 🔌 PLAN 06: KIẾN TRÚC 4 TẦNG HEXAGONAL (4 PORTS), `ExchangeOrderQueue`, `WeightMonitor` HỢP NHẤT & `AssetActor` FSM

> **Thuộc Chủ đề:** Chủ đề 1 (Lỗ hổng 3 & 4) + Chủ đề 3 (Phần A — Khung kiến trúc Đa Sàn & Điều phối)
> **Wave thực thi (Swarm):** **Wave 2** *(Sau khi Plan 02 xong — chạy song song với Plan 04)*
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_3_MULTI_BROKER_ARCHITECTURE.md`](../TOPIC_3_MULTI_BROKER_ARCHITECTURE.md)
> **File Ownership độc quyền (Thuần Ports + Queue + RateLimit + Bus — KHÔNG đụng `asset_actor.rs`, giao cho Plan 09!):**
> - `[NEW]` `trading_bot/bot_engine/src/ports/mod.rs` (4 Rust Traits: `MarketDataPort`, `ExecutionPort`, `AccountPort`, `RateLimitPort`)
> - `[NEW]` `trading_bot/bot_engine/src/execution/order_queue.rs` (`ExchangeOrderQueue` + `pending_reserved` + Sizing `PA C+` không bump)
> - `[MODIFY]` `trading_bot/bot_engine/src/models/weight_monitor.rs` (atomic pre-reserve + đọc header `X-MBX-USED-WEIGHT-1M` + 429/418 backoff)
> - `[DELETE]` `trading_bot/bot_engine/src/execution/rate_limit_monitor.rs` (xóa file trùng lặp chết)
> - `[MODIFY]` `trading_bot/bot_engine/src/models/bus.rs` (sửa lỗi deadlock `status_tx.send().await` thành `try_send` / `broadcast` + thêm `ActorControlCommand` & `MarkPriceTick`)

---

## 1. Mục Tiêu

1. **Định nghĩa 4 Cổng chuẩn hóa (`Ports`)** để `AssetActor` hoàn toàn mù sàn (`Binance`, `Exness/cTrader`, `MT5`, `PaperSim` đều cắm qua 4 Traits này).
2. **Xây dựng `ExchangeOrderQueue` (Lỗ hổng 3):** Tuần tự hóa mọi lệnh mở vị thế trên cùng 1 tài khoản sàn, khóa tạm ký quỹ **`pending_reserved`** và áp trần vốn thực `min(asset_budget, (wallet_available - pending_reserved) * 0.95)` ➔ triệt tiêu 100% lỗi `-2019` khi nhiều cặp cùng vào lệnh trong 1 giây!
3. **Hợp nhất `WeightMonitor`:** Xóa `rate_limit_monitor.rs` thừa, nâng cấp `WeightMonitor` duy nhất với `try_reserve_weight()` nguyên tử và cơ chế tự lùi tốc độ khi gặp 70% / 85% / `429` / `418`.
4. **Tái cấu trúc `AssetActor` sạch, gọn, không Deadlock:**
   - Định danh bằng **`AssetKey` bộ 5**.
   - Vòng đời 8 pha (`Inactive`, `Starting`, `RunningActive`, `Paused`, `GracefulStopping`, `ForceStop`, `ErrorIsolated`, `Stopped`) với **Cô lập lỗi (`Fault Isolation`)**.
   - **Xóa sạch `EngineCooldownGuard`**, xóa `self.helios_config`, sửa lỗi `status_tx.send().await` gây treo khi UI không đọc, sửa lỗi `Asset::push_candle` nuốt nến Gap Filler sai thứ tự mà vẫn cộng `processed_candles_count`.

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### `[NEW]` `trading_bot/bot_engine/src/ports/mod.rs`
Định nghĩa 4 `#[async_trait]` gọn sạch:
1. **`MarketDataPort`:** `fetch_exchange_account_info()`, `fetch_asset_spec(&AssetKey)`, `fetch_candles_1m()`, `subscribe_market_stream(&AssetKey)`.
2. **`ExecutionPort`:** `place_entry_order(EntryOrderRequest)`, `replace_stop_loss(SlReplaceRequest) -> Result<String>`, `place_take_profit(...)`, `close_position_market(CloseRequest { reduce_only: true })`.
3. **`AccountPort`:** `get_wallet_available()`, `fetch_open_position(&AssetKey)`, `fetch_open_protection_orders(&AssetKey)`.
4. **`RateLimitPort`:** `acquire_weight(cost: u32) -> Result<()>`, `sync_from_exchange_header(used: u32)`, `current_utilization_pct() -> f64`, `recommended_sl_debounce_ms(base_ms: u64) -> u64`.

### `[NEW]` `trading_bot/bot_engine/src/execution/order_queue.rs`
- Tạo **`ExchangeOrderQueue`** (mỗi tài khoản `(broker_id, connector_type, market_type, account_id)` sở hữu 1 instance duy nhất):
  ```text
  AssetActor gửi OrderTicket ➔ mpsc::Sender vào Queue Worker
    ➔ Kiểm tra: effective_budget = min(ticket.asset_budget, (wallet_available - pending_reserved) * 0.95)
    ➔ Tính notional = ticket.size_fraction * effective_budget * ticket.leverage
    ➔ Chuyển đổi đơn vị sàn qua AssetSpec::notional_to_broker_qty() + floor_qty() (PA C+ No-Bump!)
    ➔ Nếu qty < min_qty hoặc notional < min_notional ➔ Trả OrderQueueResult::Vetoed (KHÔNG bump!)
    ➔ Nếu hợp lệ:
        1. pending_reserved += required_margin
        2. Gọi ExecutionPort::place_entry_order()
        3. Dù Ok hay Err ➔ trừ lại pending_reserved (dùng Drop Guard chống rò rỉ khóa!)
  ```

### `[MODIFY]` `trading_bot/bot_engine/src/models/weight_monitor.rs` & `[DELETE]` `rate_limit_monitor.rs`
- Cài đặt `RateLimitPort` cho `WeightMonitor`.
- Dùng `AtomicU32` + `compare_exchange` cho `try_reserve_weight(cost)` (0 race condition khi 20 `AssetActor` gọi cùng mili-giây).
- Tự tính `recommended_sl_debounce_ms`: dưới 70% = `base_ms` (VD `2000ms`), 70%–85% = `2 * base_ms`, >85% = `4 * base_ms`.
- Xử lý phản hồi `HTTP 429` / `418`: đọc header `Retry-After`, đặt cờ `cooldown_until_ms` chặn toàn bộ request không khẩn cấp (chỉ ưu tiên đóng lệnh / đặt SL).

### `[MODIFY]` `trading_bot/bot_engine/src/controller/asset_actor.rs` & `models/bus.rs`
- Sửa `bus.rs:28`: đổi `status_tx.send().await` thành `try_send` (không bao giờ làm treo `AssetActor` nếu UI chậm/tắt!).
- Xóa `EngineCooldownGuard` & xóa `self.helios_config` khỏi `AssetActor`.
- Sửa `Asset::push_candle`: khi nến đến cũ hơn nến cuối (Gap Filler) ➔ chèn đúng vị trí theo `timestamp` (hoặc merge bỏ trùng) và chỉ tăng `processed_candles_count` khi là nến mới hợp lệ.
- Bọc toàn bộ vòng lặp chính trong trạng thái `AssetLifecycleState`: mọi lỗi nghiêm trọng không thể hồi phục ngay của cặp A sẽ chuyển riêng cặp A sang `ErrorIsolated { reason, retry_after }` ➔ các cặp B, C tiếp tục chạy 100%!
- Khi nhận `dna_rx.changed()`: đẩy `diagnostic_backtest()` ra khỏi luồng Tokio bằng `spawn_blocking` (hoặc tắt mặc định khi chạy Live để không giật WebSocket!).

---

## 3. Edge Cases Cần Kiểm Tra

- 3 `AssetActor` (mỗi cặp `asset_budget = $60`) bắn lệnh mua trong cùng 1 mili-giây khi ví sàn chỉ có `$100` ➔ `ExchangeOrderQueue` duyệt cặp 1 (`$60`, `pending_reserved = $60`), cặp 2 chỉ còn `$40 * 0.95 = $38` (tự co size hoặc Veto nếu dưới `min_notional`), cặp 3 bị Veto ➔ **0 lỗi `-2019`!**
- Lệnh API trong `ExchangeOrderQueue` bị lỗi mạng/timeout ➔ **Drop Guard** vẫn tự động giải phóng `pending_reserved`, không bị kẹt vốn ảo vĩnh viễn!
- 1 `AssetActor` gặp lỗi giải mã/API ➔ chuyển `ErrorIsolated`, các `AssetActor` khác vẫn nhận nến và đặt lệnh bình thường.

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
1. `test_order_queue_serializes_3_concurrent_actors_no_over_allocation`
2. `test_order_queue_releases_pending_reserved_on_api_error`
3. `test_order_queue_never_bumps_below_min_notional_pa_c_plus`
4. `test_weight_monitor_atomic_reserve_and_dynamic_debounce`
5. `test_asset_actor_fault_isolation_and_non_blocking_status_bus`

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib execution::order_queue --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib models::weight_monitor --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib controller::asset_actor --jobs 1
```

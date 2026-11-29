# 🛡️ PLAN 07: AN TOÀN TIỀN THẬT LIVE (`Adopt & Protect`, `SlUpdateState`, `Zero Naked SL Gap`, `Dual-Clock 1s` & `Cloud TP`)

> **Thuộc Chủ đề:** Chủ đề 3 (Phần B — An toàn tiền thật Live) + Chủ đề 2 (Phần D — Live `Dual-Clock 1s`)
> **Wave thực thi (Swarm):** **Wave 3** *(Sau khi Plan 04 & Plan 06 xong — chạy song song với Plan 05 & Plan 08)*
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_3_MULTI_BROKER_ARCHITECTURE.md`](../TOPIC_3_MULTI_BROKER_ARCHITECTURE.md) & [`docs/engine/TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md`](../TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md)
> **File Ownership độc quyền:**
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/account_manager.rs` (xóa `Clean Slate` ➔ thay bằng `Adopt & Protect` tự động)
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/live_engine.rs` (tách `is_entry_or_exit_pending` khỏi `sl_update_state`, nối `Dual-Clock 1s` qua `MarkPrice`, bỏ lấy sai `wallet_balance`)
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/order_executor.rs` (`Place-Before-Cancel` SL, đặt thật `TAKE_PROFIT_MARKET`, thay `1e-4` bằng `tick_size`, bỏ `.unwrap()`, cài `ExecutionPort` cho Binance)
> - `[MODIFY]` `trading_bot/bot_engine/src/models/market_info.rs` (sửa `round_qty()` thành `floor()`, bỏ `.unwrap()`, cầu nối sang `AssetSpec`)

---

## 1. Mục Tiêu

Vá triệt để toàn bộ **6 lỗ hổng P0 nguy hiểm tiền thật** trên `BinanceFuturesAdapter` (`LiveEngine` / `OrderExecutor` / `AccountManager`):
1. **Xóa sổ bẫy `Clean Slate`** (`account_manager.rs:175-177`) ➔ thay bằng **`Adopt & Protect` tự động**.
2. **Xóa Deadlock & Phantom SL** (`live_engine.rs:145-186`): tách rõ **`is_entry_or_exit_pending`** khỏi **`sl_update_state`** (`Idle` / `WaitingExchangeAck { target_sl, sent_at }` + `queued_next_sl`), cập nhật `confirmed_sl_price` **chỉ sau khi nhận phản hồi ACK (`Ok(algo_id)`) từ Binance**.
3. **Vá lỗ hổng `Zero Naked SL Gap`** (`order_executor.rs:344-404`): đổi thứ tự thành **Đặt SL mới thành công ➔ mới Hủy SL cũ (`Place-Before-Cancel`)**; nếu mất hoàn toàn SL sau retry ➔ **`Panic Close Market (reduceOnly = true)`** ngay!
4. **Đặt thật `TAKE_PROFIT_MARKET`** (`order_executor.rs:412-430`) khi lệnh có `tp_price`.
5. **Thay `1e-4` cứng** trong `evaluate_ratchet_sl()` bằng `tick_size.max(entry * 1e-12)`, sửa `round_qty()` từ `.round()` sang **`floor()`**, xóa toàn bộ `.unwrap()` chống crash `panic = "abort"`.
6. **Gắn Nhịp Nhanh `1s` (`Dual-Clock`) vào Live:** Khi nhận giá `MarkPrice@1s` từ WebSocket ➔ gọi `strategy.on_sub_tick(&sub_ctx)` ➔ qua `Debounce` động (theo `WeightMonitor`, bypass cho nhát kéo Hòa Vốn đầu tiên & `-2021`) + `sl_update_state` ➔ dời SL đám mây tức thì!

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### `[MODIFY]` `trading_bot/bot_engine/src/execution/account_manager.rs`
- **XÓA hoàn toàn** 2 dòng phá hoại lúc khởi động (`cancel_all_orders()` & `force_close_all_positions()` ở dòng 175–177).
- Thay bằng hàm **`adopt_and_protect_position(asset_key, asset_spec, atr_fallback, base_sl_atr)`**:
  ```text
  1. Đọc vị thế đang mở trên sàn + toàn bộ open Algo Orders (STOP_MARKET / TAKE_PROFIT_MARKET)
  2. Nếu không có vị thế mở ➔ dọn Algo Orders mồ côi (nếu có) ➔ trả Ok(None)
  3. Nếu ĐANG CÓ vị thế mở:
       • Khôi phục ActivePosition (so khớp thêm initial_sl_price & peak từ SQLite nếu có)
       • Nếu ĐÃ CÓ Algo SL trên sàn ➔ lưu sl_order_id & confirmed_sl_price ➔ tiếp tục Trailing SL bình thường
       • Nếu CHƯA CÓ Algo SL (vị thế trần!) ➔ tính emergency_sl theo base_sl_atr * atr_fallback
         ➔ Đặt STOP_MARKET (MarkPrice, closePosition=true) NGAY LẬP TỨC!
         ➔ Nếu đặt thất bại sau retry ➔ Panic Close Market (reduceOnly=true)!
  ```
- Bổ sung đảm bảo `ISOLATED Margin` và đòn bẩy đúng trước khi vào lệnh mới.

### `[MODIFY]` `trading_bot/bot_engine/src/execution/live_engine.rs`
- Thay cờ đơn `is_submitting_order: bool` bằng **2 trạng thái độc lập, rõ nghĩa**:
  ```rust
  pub enum SlUpdateState {
      Idle,
      WaitingExchangeAck { target_sl: f64, sent_at_ms: i64 },
  }
  // Trong LiveEngine:
  is_entry_or_exit_pending: bool,
  entry_or_exit_sent_at_ms: i64, // Watchdog timeout 15s chống kẹt vĩnh viễn nếu mất WS
  sl_update_state: SlUpdateState,
  queued_next_sl: Option<f64>,
  last_sl_ack_at_ms: i64,
  ```
- **Luồng `on_mark_price_tick(mark_price, ts_ms, strategy, env_1m)` (Nhịp Nhanh `1s` Live):**
  - Nếu `is_entry_or_exit_pending` hoặc không có vị thế mở ➔ bỏ qua.
  - Cập nhật `highest_favorable_price` & `peak_timestamp`.
  - Gọi `strategy.on_sub_tick(&sub_ctx)`:
    - `ClosePosition { reason }` ➔ hủy `queued_next_sl`, đặt `is_entry_or_exit_pending = true`, gọi `close_position_market(reduce_only = true)`.
    - `UpdateSl { new_sl, is_first_be_move }` ➔ kiểm tra `Debounce` (`now - last_sl_ack_at_ms >= weight_monitor.recommended_sl_debounce_ms(2000)` trừ khi `is_first_be_move == true`):
      - Nếu `sl_update_state` đang `WaitingExchangeAck` ➔ ghi mức SL chặt hơn vào `queued_next_sl` (không gửi chồng 2 request!).
      - Nếu `Idle` ➔ chuyển `WaitingExchangeAck` ➔ gọi `replace_stop_loss()` ➔ nhận `Ok(new_algo_id)` ACK từ sàn ➔ **mới cập nhật `confirmed_sl_price` & `sl_order_id` vào RAM + `DbWorker`** ➔ chuyển `Idle` (nếu có `queued_next_sl` chặt hơn thì gửi tiếp!).
- **Sửa `get_equity()`:** Trả về vốn cấp phát riêng của cặp từ `AssetCapitalLedger` (tính cùng `unrealized_pnl` riêng của cặp), **KHÔNG dùng chung `wallet_balance` toàn ví** như cũ!

### `[MODIFY]` `trading_bot/bot_engine/src/execution/order_executor.rs` & `models/market_info.rs`
- **`replace_stop_loss()` theo `Place-Before-Cancel` (`Zero Naked SL Gap`):**
  1. Đặt lệnh `STOP_MARKET` mới (`workingType = MARK_PRICE`, `closePosition = true`, `newClientOrderId`) trước.
  2. Nếu đặt mới **THÀNH CÔNG** (nhận `Ok(new_algo_id)` từ ACK) ➔ mới gọi `cancel_algo_order(old_algo_id)`!
  3. Nếu đặt mới **THẤT BẠI** do đạt trần `MAX_NUM_ALGO_ORDERS` ➔ kiểm tra xem `old_algo_id` còn sống không; nếu còn sống ➔ **giữ nguyên SL cũ an toàn** (không bao giờ hủy trước khi chắc chắn đặt được mới!).
  4. Nếu vị thế bị phát hiện **không còn SL nào trên sàn** sau retry ➔ kích hoạt **`panic_close_market(reduce_only = true)`** ngay!
- **Triển khai đặt thật `TAKE_PROFIT_MARKET`** (`workingType = MARK_PRICE`, `closePosition = true`) khi lệnh mở có `tp_price`.
- **Sửa `evaluate_ratchet_sl()`:** Nhận thêm `tick_size: f64`, đổi mọi ngưỡng `1e-4` cứng thành `let eps = tick_size.max(entry * 1e-12);`.
- **Sửa `round_qty()`** thành `floor()`, bỏ hardcode `notional < 5.0` (dùng `AssetSpec::min_notional`), xóa toàn bộ `.unwrap()` trên `Decimal::from_f64`.

---

## 3. Edge Cases Cần Kiểm Tra

- Memecoin `PEPE` giá `$0.00001`, `tick_size = 1e-8`: `evaluate_ratchet_sl()` phải cho phép nâng SL bình thường.
- Giây 59.9: `sl_update_state` đang `WaitingExchangeAck`, giây 60.0: Nhịp 1m phát lệnh `ClosePosition` ➔ `queued_next_sl` bị xóa ngay, lệnh đóng `reduceOnly = true` bắn ra, sau khi đóng xong dọn sạch mọi Algo Order còn sót.
- Khởi động bot khi Binance đã có sẵn 1 lệnh Long trần (không có SL) ➔ `Adopt & Protect` tự động đặt SL bảo vệ ngay trong `< 1s`, tuyệt đối KHÔNG đóng lệnh hay hủy SL đang có!
- API đặt SL mới bị lỗi mạng (`503`) ➔ SL cũ trên sàn vẫn còn nguyên (`Zero Naked SL Gap`), `confirmed_sl_price` trong RAM không bị ghi đè ảo (`Zero Phantom SL`)!

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests (dùng Mock `ExecutionPort` — không cần mạng/tiền thật!)
1. `test_adopt_and_protect_keeps_existing_sl_and_never_clean_slates`
2. `test_adopt_and_protect_places_emergency_sl_for_naked_position`
3. `test_sl_update_state_no_deadlock_and_no_phantom_sl_on_ack_failure`
4. `test_place_before_cancel_keeps_old_sl_when_new_place_fails`
5. `test_ratchet_sl_works_on_memecoin_0_00001_using_tick_size`
6. `test_round_qty_always_floors_and_never_panics_on_nan`

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib execution:: --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --test trailing_sl_test --jobs 1
```

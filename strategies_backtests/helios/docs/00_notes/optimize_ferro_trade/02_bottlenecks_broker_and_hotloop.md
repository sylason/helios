# 🔴 Nhóm 2: Vòng Lặp Khớp Lệnh `Backtest` & `Broker` (Chạy Ở MỌI Thanh Nến)

> **Working Note:** Nhóm này nằm trên đường nóng từng nến (`for i in start_bar..full_len`), tác động nhân với `43.200+` thanh nến cho mỗi cá thể hợp lệ.

---

## 1. Tính `broker.position()` & Drawdown In-Flight Vô Ích Ở Mọi Nến
- **Vị trí:** [`ferro_trade/src/backtest/engine.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L317-L378), [`broker.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L180-L210), [`early_termination.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/early_termination.rs#L129-L223)
- **Vấn đề trong mã nguồn:**
  - **Ép tính `broker.position()` (`engine.rs:317`):** Mỗi nến đều gọi `broker.position()` trước khi vào `strategy.next`. Khi có lệnh mở, `position()` lại gọi `get_current_close()`, duyệt toàn bộ `self.trades`, tính `pl` + `entry_price * size.abs()` và thực hiện phép chia `(total_pnl / total_invested) * 100.0` rồi copy `Position` vào `TickContext`, ngay cả khi chiến lược không đọc `tick.position` (hoặc dù `Broker` đã duy trì `net_position_size` & `total_position_cost` ở $O(1)$).
  - **Tính thống kê `EarlyTermination` kể cả khi không bật (`engine.rs:320-345`):** Luôn cập nhật `high_water_mark`, chạy phép chia `((high_water_mark - current_equity) / high_water_mark) * 100.0`, và duyệt `closed_trades` (`t.pl(None)` + `t.pl_pct(None)` với 2 phép chia) dù `self.early_termination` là `None`.
  - **Chi phí thừa ngay cả khi bật `EarlyTermination` (`engine.rs:348-378`, `early_termination.rs:129-223`):**
    - `last_trade_pnl` (`engine.rs:349`) đọc lại mỗi nến dù không có lệnh mới đóng trong nến đó (và 7 variant có sẵn cũng không đọc nó).
    - `should_terminate()` chuẩn hóa lại ngưỡng `* 100.0` / `/ 100.0` và nhân `initial_cash * min_ratio` trên **từng thanh nến**, đồng thời `EarlyTermination::Any(Vec)` duyệt vòng lặp Heap mỗi nến.
- **Hướng xử lý dự kiến:**
  - Chỉ tính HWM/DD/thống kê lệnh đóng khi `self.early_termination.is_some()` (và chỉ tính các đại lượng mà rule đang dùng).
  - Tiền biên dịch / chuẩn hóa `EarlyTermination` 1 lần trước vòng lặp (so sánh nhân `current_equity <= hwm * one_minus_max_dd` thay cho chia).
  - Tối ưu `position()` từ biến tổng hợp $O(1)$ hoặc tính lười theo nhu cầu.

---

## 2. Luân Chuyển Struct `Order` SL/TP Qua Lại Hai `VecDeque` Ở Mọi Nến Có Vị Thế Mở
- **Vị trí:** [`ferro_trade/src/broker/broker.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L376-L605), [`order.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/order.rs#L10-L35)
- **Vấn đề trong mã nguồn:**
  - Dù comment tại `broker.rs:377` giả định 80% số nến `self.orders.is_empty()`, thực tế **mọi nến khi đang có lệnh mở kèm SL/TP** đều giữ `1–2` lệnh contingent `Order` trong `self.orders`.
  - Kết quả là ở mọi nến đang mở lệnh, `process_orders` phải take `self.orders` + `deferred_orders_buf`, `pop_front()` từng `Order` cồng kềnh (chứa 4 `Option<f64>`, `Option<RiskPolicy>`, `Option<usize>`, `Option<String>`, trong đó `sl_price`/`tp_price` trên `Order` còn là 2 trường chết sau khi tách `RiskPolicy`), kiểm tra hit rồi `push_back` vào `deferred_orders`, sau đó append/swap ngược lại.
  - Ngoài ra, khi vào lệnh market có SL/TP, dòng `581 & 601-603` đặt `reprocess_orders = true` và **gọi đệ quy chính `self.process_orders()?`** trong cùng 1 nến, chạy lại toàn bộ take/swap và duyệt toàn bộ các lệnh chờ khác trong hàng đợi. Đồng thời `RiskPolicy` bị `match` tính giá SL/TP lặp lại 2 lần (`L555` và `open_trade` `L639`).
- **Hướng xử lý dự kiến:**
  - Chuyển SL/TP của vị thế đang mở sang kiểm tra trực tiếp trên `Trade` (dùng sentinel `f64::NAN` thay cho `Option<f64>`/`Order` phụ thuộc trong `self.orders`) để `self.orders` rỗng thật sự ở đa số nến; kiểm tra SL/TP cùng nến trực tiếp trên trade vừa mở thay vì gọi đệ quy `process_orders()`.
  - Loại bỏ 2 trường chết `sl_price`, `tp_price` khỏi `Order` và dùng sentinel thu gọn struct.

---

## 3. Sửa Trailing Stop (`update_trade_sl_tp`) Chạy Nhiều Vòng Quét & Clone `tag: String`
- **Vị trí:** [`ferro_trade/src/broker/broker.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L241-L326), [`L648-843`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L648-L843), [`risk.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/strategies/handlers/risk.rs#L30-L51)
- **Vấn đề trong mã nguồn:**
  - `AtrTrailingHandler::manage_trades` (`risk.rs:30-51`) lọc `.filter(|t| t.is_open())` dư thừa (`tick.trades` chỉ chứa open trades), kích hoạt cập nhật cả khi `new_sl` chỉ nhích 1 lượng cực nhỏ, và truyền lại cả `trade.tp_price` không đổi vào `update_trade_sl_tp`.
  - `Broker::update_trade_sl_tp` (`broker.rs:803-843`):
    - Tìm `self.trades.iter_mut().find(...)` **2 lần** (`L810, L837`).
    - Gọi `self.orders.retain(...)` **2 lần** (`L823, L826` — quét & dịch phần tử toàn `VecDeque` cho cả SL lẫn TP dù TP không đổi).
    - **Heap-clone `trade.tag` (`Option<String>`)** tới 2 lần (`L813, L830`). Lỗi clone `trade.tag` thừa này còn lặp lại ở `close_trade` (`L267`), `set_contingent_order` (`L301`), `open_trade` (`L648, 657, 666, 673`), trong khi `process_orders` (`L463-502`) **không bao giờ đọc `order.tag` ở các lệnh có `parent_trade_id.is_some()`**!
    - `reduce_trade` (`L705-721`) cũng quét `self.orders` 2 lần và clone cả struct `Trade` (kèm `tag: String`) khi đóng một phần.
- **Hướng xử lý dự kiến:**
  - Nếu còn dùng `Order` ở giai đoạn trung gian: chỉ sửa khi `sl_changed`/`tp_changed`, sửa tại chỗ (`stop_price`/`limit_price`) không xóa-tạo lại; truyền `tag: None` cho mọi lệnh đóng & lệnh con (hoặc đổi `tag` sang `Option<Arc<str>>`). Thêm ngưỡng hysteresis ở `AtrTrailingHandler`.

---

## 4. `AtomicUsize` & Bọc Kép `Arc` Trên `DataView`
- **Vị trí:** [`ferro_trade/src/data.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data.rs#L53-L225), [`engine.rs:311`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L311)
- **Vấn đề trong mã nguồn:**
  - `engine.rs:311` ghi `broker.data.set_len(i + 1)` (`AtomicUsize::store`) ở mọi nến. Sau đó `Broker::equity()`, `margin_available()`, `position()`, `adjusted_price()` đều gọi `self.data.get_current_close()` thực hiện `AtomicUsize::load` + kiểm tra `len == 0` + index slice.
  - Vì `current_len` là `AtomicUsize` bên trong `DataView` (truyền qua `&Broker`), LLVM khó giữ `len` trong thanh ghi qua các lời gọi hàm.
  - Bên trong `SharedData` (`Arc<SharedData>`), từng cột OHLCV lại bọc tiếp `Arc<Vec<f64>>` (thừa 1 lớp indirection ở mọi lần trỏ).
- **Hướng xử lý dự kiến:**
  - Trong `Broker`, dùng trực tiếp `self.data.close_at(self.i)` thay cho `get_current_close()`.
  - Đánh giá bỏ `AtomicUsize` sang `usize` / `Cell<usize>` (do mỗi luồng backtest clone `DataView` riêng) và làm phẳng cấu trúc `SharedData` khi phù hợp.

---

## 5. Các Chi Phí Lặp Khác Trong Vòng Lặp Khớp Lệnh

1. **Phí giao dịch `Box<dyn Fn>` & gọi 4 lần/lệnh tròn ([engine.rs:223](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L223), [broker.rs:505, 685, 739, 742](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L685-L743)):**
   - Mỗi lần chạy `run_logic` cấp phát `Box<dyn Fn>`. Mỗi trade mở-đóng gọi qua vtable 4 lần (thậm chí `close_trade_internal` tính lại `entry_commission` ở `L742` vì `Trade` không lưu phí vào lệnh).
   - *Fix:* Thay bằng `commission_rate: f64` (hoặc Enum inline) và lưu `entry_commission` trên `Trade`.
2. **Đóng nhiều lệnh ($O(k^2)$ + Heap `Vec<usize>`) ([broker.rs:129, 234, 359, 782, 788](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L129-L791), [engine.rs:401](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L401)):**
   - `new_order` (`exclusive_orders`), `close_position`, `execute_actions` (`CloseLongs`/`CloseShorts`), cháy tài khoản, và `finalize_trades` đều `.collect()` ra `Vec<usize>` trên Heap rồi gọi `close_trade(id)` quét lại `self.trades` cho từng ID.
   - *Fix:* Đóng trực tiếp theo slice/index hoặc dùng `SmallVec<[usize; 4]>`, lọc điều kiện trước khi thu thập.
3. **`std::mem::take(&mut actions_buffer)` chuyển giá trị nặng ([engine.rs:395](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L395), [actions.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/actions.rs#L8-L45)):**
   - Di chuyển cả `SmallVec<[Action; 4]>` theo giá trị (mỗi `Action` mang `Option<RiskPolicy>` + `Option<String>`), và nếu từng spill lên Heap (>4 actions) thì buffer Heap bị hủy sau `execute_actions`.
   - *Fix:* Đổi chữ ký `execute_actions(&mut self, actions: &mut SmallVec<[Action; 4]>)` và dùng `.drain(..)`.
4. **Chia timestamp & chuyển đổi lịch Gregorian thừa ([broker.rs:341, 634, 736](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L341-L736), [trade.rs:75](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/trade.rs#L75), [context.rs:285-293](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L285-L293)):**
   - `Broker::next` chia `timestamp_ms_at(self.i)` (`ns / 1_000_000`) trước vòng lặp `trades`, kể cả ở các nến không lập đỉnh `update_peak` mới.
   - `open_trade` & `close_trade_internal` gọi `get_datetime_at` (tính năm nhuận Gregorian) rồi `Trade::new` lại ép ngược `dt.and_utc().timestamp_millis()`.
   - `TickContext::candle_interval_ms()` chia `(dt[1] - dt[0]).abs() / 1_000_000` lại mỗi lần được gọi trong `next()`.
   - *Fix:* Lưu `i64` thô trong `Trade` (tính `NaiveDateTime` lười khi xuất báo cáo), chỉ tính `peak_timestamp` khi phá đỉnh (hoặc chỉ lưu `peak_bar`), tiền tính `candle_interval_ms` 1 lần trước vòng lặp.
5. **Chi tiết nhỏ khác trong `Broker` & `Engine`:**
   - `margin_available()` (`broker.rs:168-177`) chia `/ self.leverage` trên từng trade (thay cho `* self.margin_rate`), thiếu fast-path `if self.trades.is_empty()` và bị `process_orders` gọi **2 lần** liên tiếp ở `L509` & `L547`.
   - `trade_on_close` (`broker.rs:444`) gọi `get_value_at(..., "Close")` so khớp chuỗi `"Close"` thay vì `close_at(...)`.
   - `run_with_dna` (`engine.rs:209`) gọi `S::new(&Default::default())` trước `update_from_dna(dna)`; `Backtest::run` (`engine.rs:190`) dùng `S: Strategy + ?Sized` nên nếu caller truyền `&mut dyn Strategy` sẽ bị gọi ảo mỗi nến.
   - `RiskPolicy` ([policies.rs:5-6](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/policies.rs#L5-L6)) chưa derive `Copy`.

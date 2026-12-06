# 🛠️ PLAN 01: HOÀN THIỆN `PaperExecutionEngine` & `PaperTrader` CHUẨN 1:1 (SÀN THẬT ↔ `ferro_trade` ↔ `helios`)

> **Thuộc Chủ đề:** Chủ đề 2 (Phần A — Chuẩn hóa Động cơ Paper Trade độc lập khỏi `AssetActor`) + Đồng bộ giao tiếp `Helios ↔ Engine`  
> **Trạng thái:** 🟡 **CỤM 1 ĐÃ GỘP VÀO CHẶNG 1** ([`001-unified-multi-venue-core/tasks.md`](../../features/001-unified-multi-venue-core/tasks.md) — xóa `MarketFilter`, dùng 100% `AssetSpec` & đóng về Flat chờ nến sau); **Cụm 2, 3, 4 sẽ triển khai sạch ở Chặng 3**!  
> **File Ownership dự kiến (0% đụng WIP):**
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_engine.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_trader.rs`
> *(Ghi chú: Phần Peak Sync ở `paper_engine.rs` `[E-V2-01]` và sửa log `StrategySignalClose` + `format_adaptive_price` ở `paper_trader.rs` đã xong từ các đợt trước; Plan này giải quyết dứt điểm 10 lỗi còn lại theo 4 Cụm.)*

---

## 1. Danh Sách 10 Lỗi Thực Tế Đã Kiểm Chứng Trong Mã Nguồn

| STT | Cụm | Lỗi thực tế & Vị trí dòng code | Hậu quả |
| :---: | :---: | :--- | :--- |
| **1** | **Cụm 1** | **Chưa truyền `market_filter` xuống `PaperTrader`:** `paper_engine.rs:23-39` (`new`) & `206-208` (`update_market_filter`) chỉ giữ `core.market_filter` mà không đẩy vào `PaperTrader`. | `PaperTrader` mù hoàn toàn về luật sàn dù `ExecutionCore` đã tải từ Binance. |
| **2** | **Cụm 1** | **Bỏ qua `MarketFilter` (`step_size`, `tick_size`, `min_qty`, `min_notional`):** `paper_trader.rs:479` (`trade_value / current_price`) & `open_position`/`UpdateTradeSlTp` không làm tròn. | Khối lượng & giá SL/TP lẻ vô hạn; vào được các lệnh nhỏ hơn `min_notional` mà Binance thật sẽ từ chối. |
| **3** | **Cụm 1** | **`open_position()` tính `trade_value` trước khi trừ `commission` & `PaperExecutionEngine` không bắt Veto:** `paper_trader.rs:471-476`, `paper_engine.rs:68-110`. | Với `size_ratio = 1.0` ở đòn bẩy cao, trừ phí xong `margin_used` vượt `equity` còn lại; nếu `open_position` bị Veto thì caller khó phân biệt sạch sẽ. |
| **4** | **Cụm 2** | **`UpdateTradeSlTp` xóa trắng TP cũ khi `new_tp_price == None`:** `paper_trader.rs:860` (`self.current_tp_price = new_tp_price;`). | Lệch với `LiveEngine` (giữ nguyên TP trên sàn khi `None`): nếu Strategy chỉ dời SL mà truyền `new_tp_price: None`, TP ban đầu biến mất. |
| **5** | **Cụm 2** | **Bỏ qua `ClosePosition { portion }` & `Buy/Sell { limit, stop }`:** `paper_trader.rs:679-707` dùng `..` bỏ qua các trường hợp lệnh. | Luôn đóng 100% thay vì `portion`, và luôn khớp market thay vì `limit`/`stop`. |
| **6** | **Cụm 2** | **Quên reset `peak_timestamp = 0` trong `close_position()`:** `paper_trader.rs:313-325`. | Vị thế sau có thể kế thừa nhầm `peak_timestamp` cũ trước khi có đỉnh mới. |
| **7** | **Cụm 3** | **Chưa có Liquidation Watchdog (`ExitReason::Liquidation`):** `paper_trader.rs:578-665` (`on_candle`) chưa kiểm tra giá thanh lý theo `leverage` & `MMR`. | Ở đòn bẩy cao khi giật râu vượt giá thanh lý (chưa khớp SL hoặc không có SL), vị thế sống ảo và tính sai lỗ Isolated Margin. |
| **8** | **Cụm 3** | **Chưa chặn `equity <= 0.0` ở `open_position()` & chưa kẹp `.max(0.0)` ở `close_position()`:** `paper_trader.rs:234, 470-476`. | Cháy tài khoản vẫn mở được lệnh với vốn `<= 0`, hoặc `self.equity` tụt thành số âm vĩnh viễn. |
| **9** | **Cụm 3** | **Thiếu chốt `NaN` / `<= 0.0` ở `get_unrealized_pnl()` & `open_position()`:** `paper_trader.rs:125-137, 479`. | Giá lỗi `0.0` hoặc `NaN` làm phép chia thành `inf`/`NaN`, đầu độc toàn bộ `equity`. |
| **10** | **Cụm 4** | **Chưa mô phỏng Slippage thường & Funding Rate 8h, và cần tách sạch `Paper` vs `Live AssetActor`:** | Paper hiện chỉ có phí & Gap Slippage qua SL; chưa có công tắc tùy chọn cho trượt giá thường / funding và chưa chốt ranh giới sạch với `AssetActor`. |

---

## 2. Lộ Trình Thảo Luận Phương Án Theo 4 Cụm (Bắt Buộc Chốt Từng Cụm)

1. **Cụm 1 (Ràng buộc Sàn & Kế toán Ký quỹ — Lỗi #1, #2, #3):** Nối `MarketFilter` xuống `PaperTrader`, làm tròn `floor(step_size)` / `round_price(tick_size)`, chốt Veto PA C+ không bump, và sửa thứ tự trừ phí/ký quỹ không vượt vốn.
2. **Cụm 2 (Hợp đồng `Action` Giữa `Helios ↔ Engine` — Lỗi #4, #5, #6):** Thống nhất ngữ nghĩa `UpdateTradeSlTp` (`new_tp_price: None` giữ hay xóa?), xử lý `ClosePosition { portion }` & `Buy/Sell { limit, stop }`, reset `peak_timestamp = 0`.
3. **Cụm 3 (Bảo vệ Sinh tồn Vốn Isolated — Lỗi #7, #8, #9):** Mô hình thanh lý Isolated Margin chính xác (chỉ cháy phần `margin_used` hay cháy cả ví?), chặn `equity <= 0.0` & kẹp `.max(0.0)`, guard `NaN`.
4. **Cụm 4 (Thực tế Sàn & Kiến trúc Tách `Paper` / `Live` — Lỗi #10):** Slippage thường + Funding 8h tùy chọn (parity 1:1 với GA `Prospector`) và ranh giới giao tiếp chuẩn với `Helios` / `AssetActor`.

---

## 3. Ghi Chú Phương Án Đã Chốt (Cập Nhật Dần Khi Thảo Luận Xong Từng Cụm)
- *(Đang chờ chốt Cụm 1 ➔ Cụm 4)*

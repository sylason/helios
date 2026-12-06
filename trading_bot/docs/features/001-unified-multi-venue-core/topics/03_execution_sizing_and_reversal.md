# Chủ Đề 03: Chuẩn Hóa Sizing, Luật Sàn (`LOT_SIZE` / `MARKET_LOT_SIZE`), Veto & Đảo Chiều 2 Bước

> **Thuộc hồ sơ:** [`001-unified-multi-venue-core`](../spec.md)  
> **Trạng thái:** `Draft`

---

## 1. Hợp Nhất 1 Nguồn Sizing & Kiểm Tra Luật Sàn Duy Nhất

Hiện tại logic tính khối lượng và kiểm tra luật sàn đang bị chia rẽ:
- `Helios` tính `size_fraction` (`<= 0.99`) và tự kiểm tra `min_order_usd`.
- `AssetActor` kiểm tra nhẩm `check_insufficient_budget_for_entry` (không làm tròn `step_size`).
- `OrderExecutor` viết riêng `calculate_order_size` (có chỗ fallback `5.0`, chưa trừ đệm phí mở lệnh).
- `PaperTrader` chưa kiểm tra gì cả (`trade_value / current_price`).

### Quy Ước Thống Nhất Cho Toàn `bot_engine`
1. **Ý nghĩa duy nhất của tham số `size` trong `Action::Buy / Sell`:**
   - Trong toàn `bot_engine`, **`size` luôn là tỷ lệ vốn ký quỹ mong muốn (`size_fraction` nằm trong `(0.0, 1.0]`)** (`None` = `1.0` = `100%` ngân sách được phép).
   - Loại bỏ hoàn toàn bẫy `size >= 1.0` hiểu thành số coin như trong `ferro_trade::Broker`: nếu `size_fraction <= 0.0`, `> 1.0` vượt trần cho phép, hoặc `NaN/Infinity` ➔ xử lý theo guard chặt (`size_fraction <= 0 / NaN` ➔ `Veto`, `> 1.0` ➔ kẹp hoặc `Veto` tường minh, không âm thầm biến thành số coin).
2. **Đặt tên rõ theo đúng filter API sàn trong `AssetSpec`:**
   - **`lot_step_size`** (tương ứng `LOT_SIZE.stepSize` trên Binance): dùng cho lệnh **Limit / Stop-Limit**.
   - **`market_lot_step_size`** (tương ứng `MARKET_LOT_SIZE.stepSize` trên Binance): ưu tiên dùng cho lệnh **Market**; nếu sàn không tách riêng (`None`) thì dùng `lot_step_size`.
3. **1 Hàm Thuần Duy Nhất Cho Cả `Paper` Lẫn `Live` (`prepare_entry_order`):**
   - **Đầu vào:** `asset_spec`, `order_kind` (`Market` / `Limit`), `usable_budget`, `trading_leverage`, `size_fraction`, `raw_exec_price`, `raw_sl_price`, `raw_tp_price`.
   - **Luồng thực thi từng bước (chỉ làm tròn & kiểm tra đúng 1 lần):**
     1. **Kiểm tra trạng thái Spec:** Kiểm tra `asset_spec.is_exchange_synced` (chặn chạy thật/test sàn bằng spec mặc định giả) và `asset_spec.status == TradingStatus::Trading`.
     2. **Kiểm tra sinh tồn đầu vào:** `usable_budget > 0`, `raw_exec_price > 0`, `trading_leverage >= 1`, `size_fraction > 0`, tất cả đều `is_finite()`.
     3. **Làm tròn giá khớp & tính đệm phí TRƯỚC khi chia coin:**
        - Làm tròn `exec_price = asset_spec.round_price(raw_exec_price)` ➔ lỗi nếu ra `None` hoặc `<= 0`.
        - Tính phần tiền cọc tối đa an toàn sau khi đã chừa sẵn phần phí mở lệnh ước lượng (để khi đánh `size_fraction = 1.0` ở đòn bẩy cao `20x–50x`, trừ phí mở lệnh xong `margin + fee` không bao giờ vượt `usable_budget`).
        - Lấy `effective_margin = min(usable_budget * size_fraction, safe_margin_after_fee)`.
        - Tính `target_notional = effective_margin * trading_leverage`.
     4. **Quy đổi & làm tròn XUỐNG khối lượng (`floor`) đúng loại lệnh:**
        - Chọn đúng bước nhảy (`market_lot_step_size` cho lệnh Market, `lot_step_size` cho lệnh Limit).
        - Làm tròn xuống theo bội số bước nhảy (`floor`), kiểm tra `min_qty <= qty <= max_qty` và `qty * exec_price >= asset_spec.min_notional`.
        - Nếu trượt bất kỳ điều kiện nào ➔ trả kết quả **`Vetoed`** ngay lập tức, **tuyệt đối không tự nâng size lên `min_notional`**.
     5. **Kiểm tra SL / TP sau khi làm tròn `tick_size`:**
        - Làm tròn `sl_price` và `tp_price` theo `asset_spec.tick_size`.
        - Nếu `sl_price` sau làm tròn bị **trùng hoặc nằm sai phía** so với `exec_price` (VD: mua ở `$1.00`, `sl_price` sau làm tròn cũng ra `$1.00`) ➔ **Veto lệnh ngay (`OrderExecutionOutcome::Vetoed`)**!
        - *Lý do chọn Veto thay vì đẩy SL ra:* Đẩy SL ra xa sẽ làm tăng tiền lỗ tối đa vượt ngoài kế hoạch của chiến lược, còn giữ `sl_price == exec_price` thì sàn thật sẽ từ chối ngay lập tức (`-2021 Order would immediately trigger`), còn Paper sẽ dính SL giả ở ngay nến sau và mất 2 lần phí. Vì `Helios` vốn đã được cấp `exchange_min_sl_pct`, trường hợp bị trùng sau làm tròn chỉ xảy ra ở biên cực đoan ➔ bỏ qua kèo đó là an toàn nhất.

---

## 2. Phân Biệt Rạch Ròi 3 Trạng Thái Kết Quả Thực Thi (`OrderExecutionOutcome`)

Để chữa triệt để lỗi: *(1) Veto nhưng `AssetActor` lại in nhầm thẻ `ORDER APPROVED` giả* và *(2) Veto làm sập vòng lặp `evaluate_oos_chunk`*:

```rust
pub enum OrderExecutionOutcome {
    /// Lệnh đã được khớp (Paper) hoặc gửi thành công lên sàn (Live)
    Executed,
    /// Lệnh bị từ chối hợp lệ theo luật sàn / thiếu vốn / guard an toàn (KHÔNG phải lỗi hệ thống)
    Vetoed { reason: String },
}
```
- **Khi hàm trả `Ok(OrderExecutionOutcome::Executed)`:**
  - `AssetActor`: in thẻ `ORDER APPROVED` vào `quant_telemetry`.
  - `evaluate_oos_chunk`: tăng `report.actions_executed += 1`.
- **Khi hàm trả `Ok(OrderExecutionOutcome::Vetoed { reason })`:**
  - `AssetActor`: xả bỏ thẻ telemetry pending (**không** in `ORDER APPROVED` giả!), ghi `warn!` lý do Veto.
  - `evaluate_oos_chunk`: ghi `debug!/warn!` và **tiếp tục chạy nến kế tiếp bình thường**, không làm sập cả chu kỳ OOS!
- **Khi hàm trả `Err(BotError)`:**
  - Chỉ dùng cho **lỗi kỹ thuật / cấu hình thật sự** (rớt DB, `asset_spec.is_exchange_synced == false`, API timeout 5xx) ➔ kích hoạt cơ chế cách ly lỗi `ErrorIsolated` hoặc báo lỗi test ngay.

---

## 3. Luồng Hành Vi Chuẩn Khi Gặp Tín Hiệu Ngược Chiều ("Đóng Về Flat ➔ Chờ Nến Mới")

Áp dụng **đồng nhất 100%** cho cả `Paper` lẫn `Live` khi đang giữ `Long` mà nhận `Action::Sell` (hoặc đang `Short` nhận `Action::Buy`):

```mermaid
sequenceDiagram
    participant S as Strategy (Helios)
    participant E as Execution (Paper / Live)
    participant W as Wallet / Equity

    S->>E: Gửi Action::Sell (khi đang giữ Long)
    E->>E: Chỉ thực hiện ĐÓNG SẠCH lệnh Long hiện tại (reduce_only = true)
    E->>W: Cập nhật self.equity (Paper) hoặc WalletTreasury (Live) sau chốt lời/lỗ + phí
    E->>E: Kích hoạt closed_intra_candle -> CẤM mở lệnh mới trên cùng cây nến này
    E-->>S: Kết thúc nhịp (vị thế về Flat sạch sẽ, chờ đánh giá lại từ đầu ở nến tiếp theo)
```

- **Tại sao chọn "Đóng về Flat ➔ Chờ nến mới" thay vì "Vừa đóng vừa đảo chiều ngay trong 1 tích tắc"?**
  1. **An toàn đồng bộ sàn thật:** Trên Live (kể cả qua WebSocket tốc độ nhanh), luôn cần chắc chắn lệnh đóng đã khớp hoàn toàn, số dư mới + vị thế về `0` đã cập nhật sạch rồi mới tính toán lệnh mới — tránh hoàn toàn nguy cơ chồng lệnh hoặc kẹt state `PendingReversal`.
  2. **Không còn lệnh cộng gộp `target_qty + position_amt.abs()` ở `OrderExecutor`:** Xóa bỏ kiểu gộp 2 lệnh vào 1 của `OrderExecutor` cũ (vốn tính size bằng vốn trước khi cắt lỗ nên dễ dính `-2019`).
  3. **Khớp 100% giữa `PaperTrader` và `Live AssetActor`:** Cả hai cùng áp dụng luật `closed_intra_candle` (nến nào vừa đóng lệnh xong thì nghỉ hết nến đó, nến sau còn tín hiệu đẹp mới vào lại với `self.equity` / `usable_budget` mới đã kiểm chứng qua `AssetSpec`). *(Ghi chú: trong `PaperTrader::open_position`, nếu bị gọi khi vẫn đang có vị thế ngược chiều thì chỉ đóng về Flat và trả `Vetoed("Closed opposing position to Flat; wait next bar")` hoặc tách rõ hành vi không tự mở tiếp trong cùng bar).*

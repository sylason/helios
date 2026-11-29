# 🛠️ PLAN 01: VÁ NÓNG `PaperExecutionEngine` (PEAK SYNC) & BẢO VỆ THANH LÝ `PaperTrader`

> **Thuộc Chủ đề:** Chủ đề 2 (Phần A — Ưu tiên nóng cho nghiên cứu `walk_forward_smart_seed`)
> **Wave thực thi (Swarm):** **Wave 0** *(Độc lập 100%, chạy được ngay lập tức không chờ Plan nào)*
> **File Ownership độc quyền:**
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_engine.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_trader.rs`

---

## 1. Mục Tiêu & Bản Chất Lỗi

1. **Bug mất trí nhớ đỉnh (`Peak Amnesia`) ở `paper_engine.rs:120-133`:**
   - Trong `PaperExecutionEngine::on_candle_ctx()`, hàm `self.paper_trader.on_candle()` đã cập nhật `highest_price_seen` / `lowest_price_seen` / `peak_timestamp`, nhưng `PaperExecutionEngine` **quên không chép lại** sang `self.live_position` khi vị thế vẫn đang mở.
   - Hậu quả: Ở các nến không phát sinh `Action`, `HeliosBridge::evaluate_live_tick()` đọc đỉnh & `peak_timestamp` cũ ➔ sai lệch cả `Trailing SL` lẫn Cổng 3 `Zombie Z3+` trong `walk_forward_smart_seed`!
2. **Thiếu chốt an toàn mô phỏng ở `paper_trader.rs`:**
   - Chưa có **Liquidation / MMR Watchdog** trong `on_candle()` (nến giật vượt giá thanh lý ở đòn bẩy cao vẫn sống ảo!).
   - Chưa dùng `floor()` theo `step_size` và kiểm tra `min_notional` / `equity <= 0.0` (chống số âm).
   - `Action::ClosePosition` đang đoán `ExitReason` dựa vào dấu PnL thay vì ghi đúng lý do (`StrategySignalClose` / `Liquidation`).

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_engine.rs`
- Trong `PaperExecutionEngine::on_candle_ctx()`:
  - Nếu `self.paper_trader.on_candle(...)` trả `true` và `position_type == PositionType::None` ➔ gán `self.live_position = None`.
  - **Bổ sung nhánh ngược lại (vị thế vẫn đang mở):** đồng bộ ngay 2 trường tích lũy từ `self.paper_trader` sang `self.live_position`:
    ```rust
    if let Some(ref mut pos) = self.live_position {
        pos.highest_favorable_price = match self.paper_trader.position_type {
            PositionType::Long => self.paper_trader.highest_price_seen,
            PositionType::Short => self.paper_trader.lowest_price_seen,
            PositionType::None => pos.highest_favorable_price,
        };
        if self.paper_trader.peak_timestamp > 0 {
            pos.peak_timestamp = self.paper_trader.peak_timestamp;
        }
    }
    ```
- Thêm 1 helper nhỏ `sync_live_position_peaks(&mut self)` để dùng chung ở cả `execute_action_ctx()` và `on_candle_ctx()` (nguyên tắc DRY).

### `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_trader.rs`
1. **Thêm `Liquidation Watchdog` đầu hàm `on_candle()`:**
   - Tính `liq_price` theo đòn bẩy & `effective_mmr` (đồng bộ công thức `helios::risk::resolve_effective_mmr`).
   - Long: nếu `candle.low <= liq_price` ➔ đóng vị thế ngay tại `liq_price`, `ExitReason::Liquidation`, kẹp `self.equity = self.equity.max(0.0)`.
   - Short: nếu `candle.high >= liq_price` ➔ đóng vị thế ngay tại `liq_price`, `ExitReason::Liquidation`, kẹp `self.equity = self.equity.max(0.0)`.
   - Thứ tự ưu tiên bảo thủ trong `on_candle()`: **`Liquidation` ➔ `Stop Loss` (Pessimistic Dual-Hit) ➔ `Take Profit`**.
2. **Bảo vệ `equity <= 0.0` & làm tròn `floor(step_size)`:**
   - Trong `open_position()`: chặn mở lệnh mới nếu `self.equity <= 0.0` hoặc `notional < min_notional`.
   - Làm tròn khối lượng bằng `(raw_qty / step_size).floor() * step_size` thay vì giữ số lẻ vô hạn.
3. **Sửa `ExitReason` cho `Action::ClosePosition`:** Truyền đúng `ExitReason::StrategySignalClose` thay vì suy đoán từ dấu PnL.

---

## 3. Edge Cases Cần Kiểm Tra

- Nến `t` lập đỉnh mới nhưng chưa chạm `be_trigger_r` (không có `Action`) ➔ sang nến `t+1`, `get_position().highest_favorable_price` & `peak_timestamp` phải phản ánh đúng nến `t`.
- Vị thế Short tạo đáy thấp hơn (`candle.low < lowest_price_seen`) ➔ `live_position.highest_favorable_price` phải cập nhật xuống mức `low` mới nhất.
- Đòn bẩy 20x, nến mở gap vượt qua cả SL và `liq_price` ➔ đóng theo giá gap/thanh lý và `equity` không bao giờ âm (`>= 0.0`).

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
Viết tối thiểu **4 unit tests mới** trong `paper_engine.rs` và `paper_trader.rs`:
1. `test_paper_engine_syncs_peak_and_timestamp_without_action_long`
2. `test_paper_engine_syncs_peak_and_timestamp_without_action_short`
3. `test_paper_trader_liquidation_watchdog_clamps_equity_to_zero`
4. `test_paper_trader_floor_step_size_and_zero_equity_guard`

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib execution::paper --jobs 1
```

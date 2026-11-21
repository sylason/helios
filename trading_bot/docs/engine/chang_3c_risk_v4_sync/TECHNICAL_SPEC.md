# Chặng 3C — Đặc Tả Kỹ Thuật: Đồng Bộ `initial_sl_price` (1R Đồng Nhất 100%) & Cooldown B1

> **Phạm vi:** Liên thông tầng chiến lược [`helios`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios) và tầng thực thi [`trading_bot/bot_engine`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine), khép kín hệ sinh thái **Risk V4 (`Chặng 3A + 3B + 3C`)**.

---

## 1. Đồng Bộ `initial_sl_price` Bất Biến (1R Đồng Nhất Backtest / Paper / Live)

### 1.1. Bối cảnh vấn đề
Từ Chặng 3B, `RiskManager::resolve_one_r` ưu tiên đọc `SL` khởi tạo từ `trade.policy` (`RiskPolicy::FixedPrice { sl_price, tp_price }`) để bảo toàn thước đo `1R = |entry - initial_sl|` suốt vòng đời lệnh — kể cả sau khi Trailing SL đã dời qua `Entry` lên `Net BE` hoặc khóa lãi.
Trước Chặng 3C:
- `LivePositionState` chỉ giữ `current_sl_price` (bị ghi đè mỗi lần `Action::UpdateTradeSlTp`).
- `HeliosBridge::evaluate_live_tick` để trống `trade.policy = None`.
- Hệ quả: Sau khi dời SL lên hòa vốn / có lãi, `Paper` và `Live` mất dấu `initial_sl_price`, buộc `resolve_one_r` rơi về fallback `ATR * base_sl_atr` → thước đo `1R` bị lệch so với Backtest.
- Ngoài ra, `BinanceLiveExecutionEngine` chưa lưu `pending_initial_tp` nên `current_tp_price` luôn là `None`, khiến Cổng 1 (Fixed-TP Backup Close) và nhánh Fixed-TP Phương Án B không nhận biết được mục tiêu TP khi chạy Live.

### 1.2. Dòng dữ liệu (Data Lineage) Chuẩn Sau Chặng 3C

```text
Action::Buy / Sell (RiskPolicy::FixedPrice { sl_price, tp_price })
  │
  ├── PaperExecutionEngine (paper_trader.initial_sl_price, current_tp_price)
  │     └── LivePositionState { initial_sl_price: Some(init_sl), current_sl_price, current_tp_price }
  │           (UpdateTradeSlTp chỉ đổi current_sl_price; initial_sl_price BẤT BIẾN)
  │
  └── BinanceLiveExecutionEngine (pending_initial_sl, pending_initial_tp)
        ├── WS PositionUpdate (vị thế mới) → LivePositionState { initial_sl_price: active_sl, current_tp_price: pending_initial_tp }
        └── UpdateTradeSlTp → chỉ cập nhật current_sl_price (và new_tp_price nếu Some), KHÔNG đụng initial_sl_price
              │
              ▼
HeliosBridge::evaluate_live_tick
  └── trade.policy = Some(RiskPolicy::FixedPrice { sl_price: pos.initial_sl_price, tp_price: pos.current_tp_price })
        │
        ▼
RiskManager::resolve_one_r → 1R = |entry - initial_sl| (KHỚP 100% BACKTEST!)
```

### 1.3. Xử lý Edge Cases
1. **Vị thế Adopt (đã mở sẵn ngoài bot trước khi khởi động):** `initial_sl_price` có thể là `Some(sl_sàn)` nếu SL đang nằm ở phía lỗ (`dist > 0`), hoặc `None`/ở phía lãi. Trong cả 2 trường hợp, `RiskManager::resolve_one_r` tự kiểm tra `dist > 0.0` và tự động fallback an toàn sang `ATR * base_sl_atr`.
2. **Dời SL trên Live có kèm `new_tp_price: None`:** `Action::UpdateTradeSlTp` chỉ ghi đè `current_tp_price` khi `new_tp_price.is_some()`, tuyệt đối không xóa `current_tp_price` đã có.
3. **Lệnh `Buy/Sell` bị sàn từ chối (`REJECTED / EXPIRED / CANCELED` khi đang flat):** Dọn sạch `pending_playbook_tag`, `pending_initial_sl`, `pending_initial_tp` tránh nhiễm sang vị thế mở/adopt về sau.

---

## 2. Cooldown B1 (Tắt Mặc Định + Vá 2 Lỗi Toán Học Định Lượng)

### 2.1. Công tắc B1 (`helios/src/config/risk.rs`)
- Đổi mặc định `enable_re_entry_cooldown`: `true` → `false` (giữ `#[dna(skip)]`, `DNA_WIDTH == 74` bất biến).
- Giúp quá trình đánh giá Walk-Forward Out-Of-Sample độc lập 5 Scanner diễn ra thuần khiết, không bị cooldown gây nhiễu chéo. Hệ thống Cầu Dao vẫn sẵn sàng bật lại bất cứ lúc nào khi set `enable_re_entry_cooldown = true`.

### 2.2. Vá Lỗi 1 — Bẫy Mệnh Giá Siêu Nhỏ `.max(1e-5)`
- **Vị trí cũ:** `asset_actor.rs:261,263` và `live_engine.rs:73,75` dùng `/ entry_price.max(1e-5)`.
- **Hệ quả toán học:** Với token giá `$0.000001` tăng lên `$0.00000105` (+5%), mẫu số bị kẹp thành `1e-5` làm tỷ suất co lại 10 lần còn `+0.5%`.
- **Sửa bằng hàm thuần túy dùng chung `compute_price_return(is_long, entry_price, exit_price)`:**
  - Nếu `!entry_price.is_finite() || entry_price <= 0.0 || !exit_price.is_finite()` trả `0.0`.
  - Ngược lại tính chuẩn theo `entry_price` thực tế không kẹp cận dưới giả tạo.

### 2.3. Vá Lỗi 2 — Phân Loại `True Break-Even` Bất Biến Đòn Bẩy
- **Vị trí cũ:** Dùng `hard_loss_roe_threshold = -0.05` (`-5% ROE`) thiên vị `20x`.
  - Ở Spot `1x`: `-5%` tương ứng giá tụt `-5%` (lỗ nặng cấu trúc nhưng bị tưởng nhầm là BE!).
  - Ở Futures `100x`: giá trượt nhẹ `-0.10%` thành `-10% ROE` (bị tưởng nhầm là Hard Loss và cộng streak phạt oan!).
- **Công thức mới (`EngineCooldownGuard::is_true_break_even`):**
  - Không phải lệnh thắng ròng (`!is_net_win`) và không phải `HardStopLoss`.
  - So sánh **tỷ suất giá ròng sau phí (`net_price_ret`)** với dung sai `2.0 * roundtrip_friction`, trong đó `roundtrip_friction = RiskManager::effective_friction(&risk_base).max(2.0 * config.commission_rate)`:
    $$\text{is\_true\_be} = (\neg \text{is\_net\_win}) \land (\text{exit\_reason} \neq \text{HardStopLoss}) \land (\text{net\_price\_ret} > -2.0 \times \text{roundtrip\_friction})$$
  - Hoàn toàn bất biến trên mọi mức đòn bẩy (`1x..2000x`). Với `PaperTradeRecord` khi thiếu `pnl_pct` bất biến đòn bẩy, có thể tính thẳng `net_price_ret = raw_price_ret - roundtrip_friction` từ `entry_price` & `exit_price` (nhờ đã có `compute_price_return` chính xác cả với token `$0.000001`).
- Xóa trường non-DNA chết `hard_loss_roe_threshold` trong `RiskStopParams` (vẫn tương thích ngược khi deserialize JSON cũ nhờ Serde bỏ qua unknown fields mặc định).

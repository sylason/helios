# 03. `ActivePosition` & `AssetCapitalLedger`

## 1. `ActivePosition` — Bảng SQLite `active_positions` (Gộp Gọn Vị Thế + Risk + ID Lệnh Sàn)

Gộp `active_algo_orders` vào chung 1 dòng với `ActivePosition` để **đồng bộ nguyên tử 100%** (không bao giờ lệch giữa vị thế và lệnh SL/TP). Để **chống rối và chống trùng tên biến**, struct trong Rust được tách làm **3 nhóm con rạch ròi**:

- **Khóa chính (Primary Key):** `AssetKey` (`broker_id, connector_type, market_type, account_id, symbol`)

### Nhóm A: `position: PositionCore` (Thông tin vị thế thuần túy)
- `side: PositionSide` (`Long` / `Short`)
- `qty: f64` (Khối lượng đang giữ trên sàn)
- `entry_price: f64` (Giá vào trung bình)
- `break_even_price: Option<f64>` (Giá hòa vốn thực tế do sàn trả về nếu có)
- `entry_timestamp: i64` (Thời điểm khớp mở lệnh, ms UTC)
- `margin_used: f64` (Ký quỹ đang khóa / `isolated_wallet`)
- `liquidation_price: Option<f64>` (Giá thanh lý ước tính từ sàn)

### Nhóm B: `risk: PositionRiskState` (Trạng thái phòng vệ & Trailing SL của Helios)
- `initial_sl_price: Option<f64>` (**BẤT BIẾN** từ lúc mở lệnh — làm mỏ neo tính `1R`)
- `confirmed_sl_price: Option<f64>` (Mức SL **đã được sàn xác nhận ACK** — chống Phantom SL)
- `confirmed_tp_price: Option<f64>` (Mức TP **đã được sàn xác nhận ACK**)
- `highest_favorable_price: f64` (Đỉnh giá thuận lợi cao nhất / thấp nhất từng đạt)
- `peak_timestamp: i64` (Thời điểm lập đỉnh gần nhất — dùng cho Cổng 2 & Cổng 3)
- `opening_playbook_tag: Option<String>` (Tên Scanner đã mở lệnh: `TrendPB`, `Momentum`, `RangeOsc`...)

### Nhóm C: `exchange_refs: ExchangeOrderRefs` (Tham chiếu ID lệnh bảo vệ trên sàn)
- `broker_position_id: Option<String>` (ID vị thế — dùng cho cTrader / MT5)
- `sl_order_id: Option<String>` (ID lệnh SL đám mây — VD: Binance `algoId`)
- `tp_order_id: Option<String>` (ID lệnh TP đám mây — VD: Binance `algoId`)
- `sl_client_order_id: Option<String>` (Client ID nội bộ để đối soát chống đặt trùng)
- `tp_client_order_id: Option<String>` (Client ID nội bộ cho TP)
- `extra_refs_json: Option<String>` (Mở rộng cho các sàn tương lai)

---

## 2. `AssetCapitalLedger` — Bảng SQLite `asset_capital_ledger` (Sổ Cái Vốn & Lãi Kép Độc Lập Từng Cặp)

- **Khóa chính (Primary Key):** `AssetKey` (`broker_id, connector_type, market_type, account_id, symbol`)
- **Các cột chính:**
  - `initial_base_capital: f64` — Vốn sàn cơ sở cấp cho cặp (VD: `$60.0`).
  - `realized_pnl_sum: f64` — Tổng lãi/lỗ thực tế đã chốt lũy kế.
  - `current_allocated_capital: f64` — Vốn hiện hành tính theo công thức bảo vệ vốn sàn: `max(initial_base_capital, initial_base_capital + realized_pnl_sum)`.
  - `leverage: f64` — Đòn bẩy cấu hình cho cặp.
  - `lifecycle_state: AssetLifecycleState` — Trạng thái vận hành (`Inactive` / `Starting` / `RunningActive` / `Paused` / `GracefulStopping` / `ErrorIsolated`).
  - `updated_at_ms: i64` — Thời điểm cập nhật gần nhất.

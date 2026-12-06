# Chủ Đề 02: Quản Lý Ví Sàn Realtime (`WalletTreasury`) & Bot Tự Dừng Khi Thiếu Vốn

> **Thuộc hồ sơ:** [`001-unified-multi-venue-core`](../spec.md)  
> **Trạng thái:** `Draft`

---

## 1. Vấn Đề Cần Giải Quyết

Trong vận hành thực tế trên sàn thật:
1. Số dư ví tổng (`wallet_balance`, `available_balance`) thay đổi liên tục khi:
   - Một cặp vừa đóng lệnh có lời/lỗ (`realized_pnl`).
   - Nhiều cặp cùng lúc trích cọc để mở vị thế mới.
   - Người dùng **rút/nạp tiền thủ công** trên app/web sàn ngoài ý muốn của bot.
   - Người dùng **luân chuyển vốn (`asset_budget`)** từ Asset A sang Asset B trên UI.
2. Nếu mỗi `AssetActor` chỉ giữ một con số `allocated_capital` tĩnh lúc khởi động, hệ thống sẽ mù trước biến động ví tổng (gửi lệnh bị Binance từ chối `-2019`), hoặc một cặp bị lỗ cạn tiền nhưng không tự dừng đúng lúc.

---

## 2. Kiến Trúc Quản Lý Ví 2 Lớp (`WalletTreasury` + `ManagedAsset`)

Mỗi `BrokerAccount` (tài khoản thật hoặc Testnet) có **1 bộ `WalletTreasury` duy nhất** nắm toàn bộ bức tranh tiền tệ của tài khoản đó:

```mermaid
flowchart LR
    PORT["AccountPort / BrokerStreamEvent<br/>(Chuẩn đa sàn: Binance / Bybit / cTrader / MT5)"] --> TREASURY
    ADAPTER_BN["BinanceFuturesAdapter<br/>(User Stream + WS API v2/account.balance & status)"] -.->|"Cài đặt cho Binance"| PORT
    ADAPTER_FX["CTrader / MT5 / Bybit Adapters<br/>(Cắm thêm ở tương lai)"] -.->|"Cài đặt cho sàn khác"| PORT
    UI_CMD["Lệnh User<br/>Cấp vốn / Luân chuyển giữa các Asset"] --> TREASURY

    subgraph TREASURY ["WalletTreasury (1 per BrokerAccount - Mù Sàn)"]
        ACC["Ví Tổng Sàn<br/>wallet_balance (Stream) / available_balance (AccountPort WS API)"]
        Q["Serial Entry Queue<br/>Tuần tự từng lệnh mở + Chờ balance thật từ sàn (Timeout 2-3s)"]
        SUM["Tổng Ngân Sách Đã Giao Cho Các Bot"]
    end

    TREASURY -->|"Tính usable_budget = min(asset_budget, available_balance)"| BOT1["AssetActor #1 (BTCUSDT)"]
    TREASURY -->|"Tính usable_budget"| BOT2["AssetActor #2 (ETHUSDT)"]
    BOT1 -->|"Báo PnL khi đóng lệnh / Tự dừng nếu hết tiền"| TREASURY
```

> [!IMPORTANT]
> **Nguyên tắc Đa Sàn & Bỏ bug `b.cw` ở `ws_manager.rs:556`:**  
> `ACCOUNT_UPDATE` trên Binance User Data Stream **không có trường `availableBalance`** (code cũ gán nhầm `b.cw` Cross Wallet Balance thành `available_balance`). Vì vậy tách rạch ròi 2 nguồn để **0% đua nhau ghi đè**:
> - **Stream đẩy sự kiện (`User Data Stream`):** Chỉ cập nhật `PositionUpdate`, `OrderTradeUpdate` (`realized_pnl`), và `wallet_balance` (`b.wb`) / nạp rút (`bc`). **Không chạm vào `available_balance`.**
> - **`AccountPort::fetch_available_balance` (ở Binance dùng WS API `v2/account.balance` & `v2/account.status`):** Là **nguồn sự thật duy nhất** cập nhật `available_balance` cho `WalletTreasury`.

### Cơ Chế Chống Racing Khi 10–100 Asset Vào Lệnh Cùng Lúc (`Serial Entry Queue`)
1. **Không dùng `reserved_pending_margin` đoán mò nữa:** Mọi lệnh **MỞ mới** (`Buy`/`Sell`) trên cùng `BrokerAccount` đi qua **1 hàng đợi tuần tự (`Serial Entry Queue`)**:
   - Nếu hàng đợi vừa rảnh quá `2 giây` ➔ gọi nhanh `AccountPort::fetch_available_balance` lấy số dư thật mới nhất (phòng trường hợp bạn vừa rút tiền ngoài sàn).
   - Lấy đúng **1 lệnh #1**: tính size theo `usable_budget = min(asset_budget, available_balance)` ➔ gửi lên sàn qua WebSocket Trade API ➔ chờ khớp xong (`FILLED` / `REJECTED`, có **timeout 2–3s** để 1 cặp lag chuyển `ErrorIsolated` và mở khóa ngay cho các cặp sau) ➔ nếu vừa khớp thành công, gọi lại `AccountPort::fetch_available_balance` để sàn trả số dư thật đã trừ cọc + phí ➔ rồi mới mở lệnh #2!
2. **Làn riêng Fast-Lane cho Lệnh Đóng & Dời SL/TP:** Lệnh thoát vị thế (`Close`, `UpdateSL`) luôn chạy song song tức thì, **không bao giờ xếp hàng sau lệnh mở mới**.
3. **Kênh Luân Chuyển & Cấp Vốn Giữa Các Asset (`Rebalance / Reallocate`):**
   - Hệ thống luôn tính **`unallocated_wallet = available_balance - sum(asset_idle_budgets)`** (do lệnh mở đã chạy tuần tự qua `Serial Entry Queue`).
   - Muốn tăng vốn cho Asset B thêm `$X`:
     - Cách 1: Rút từ `unallocated_wallet` (phần tiền chưa giao cho bot nào) nếu đủ.
     - Cách 2: Chuyển từ Asset A sang Asset B ➔ **Chỉ cho phép** trừ phần rảnh của A (`A.current_allocated_capital` lúc A đang **Flat** hoặc phần dư không bị khóa làm cọc của A) rồi mới cộng cho B trong cùng 1 transaction DB!

---

## 3. Cơ Chế Bot Tự Quản Lý Vốn & Tự Dừng (`Self-Check & InsufficientCapitalStopped`)

Mỗi `AssetActor` tự chịu trách nhiệm với ngân sách `current_allocated_capital` của chính mình, theo luồng hành vi dứt khoát sau:

| Trạng thái Bot | Điều kiện phát hiện thiếu vốn | Hành vi của `AssetActor` |
| :--- | :--- | :--- |
| **Đang giữ lệnh mở** (`active_position.is_some()`) | Phát hiện tổng ví tụt mạnh (rút tiền ngoài / lỗ ở cặp khác) khiến `usable_budget < min_effective_notional` | **KHÔNG đóng lệnh hoảng loạn.** Tiếp tục chạy Trailing SL đám mây bình thường để bảo vệ lệnh đang mở đến khi đóng tự nhiên. |
| **Vừa đóng lệnh xong** ➔ chuyển sang **Flat** | `usable_budget = min(asset.current_allocated_capital, account.available_balance)` nhân với `max_capital_pct` & `trading_leverage` cho ra quy mô lệnh nhỏ hơn `spec.min_effective_notional(mark_price)` | **Tự dừng ngay tại chỗ:** chuyển `lifecycle_state` sang **`InsufficientCapitalStopped`**, chặn hoàn toàn mọi lệnh mở mới, ghi log + phát `StatusUpdate` rõ số tiền thiếu lên UI. |
| **User nạp thêm tiền / Luân chuyển vốn vào Asset** | `WalletTreasury` phát hiện `usable_budget` vượt lại ngưỡng tối thiểu | Tùy chọn cấu hình: hoặc chuyển về `Paused` chờ User bấm `Resume`, hoặc tự đánh thức lại `RunningActive` nếu trước đó chỉ bị tạm ngưng vì chờ vốn. |

> [!IMPORTANT]
> **Tách bạch với Paper Mode:**  
> `WalletTreasury` đa tài khoản phục vụ cho **Binance Live / Testnet** (và sau này là mọi tài khoản đa asset). Còn **`PaperTrader`** chạy Walk-Forward test trên 1 cặp độc lập giữ nguyên **`self.equity` riêng** (không dùng chung ví tổng `WalletTreasury`) để khớp 1:1 với `ferro_trade::Broker`.

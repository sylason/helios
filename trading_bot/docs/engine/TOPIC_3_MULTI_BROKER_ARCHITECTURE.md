# 🏗️ CHỦ ĐỀ 3: KIẾN TRÚC ĐA SÀN (HEXAGONAL 4 TẦNG) & AN TOÀN TIỀN THẬT

> **Trạng thái:** ✅ ĐÃ CHỐT KIẾN TRÚC
> **Mục đích:** Tài liệu thiết kế nền tảng để tái cấu trúc `bot_engine` từ bản demo dính cứng 1 cặp Binance sang nền tảng đa sàn, đa cổng kết nối (`Binance REST/WS`, tương lai `cTrader`, `MT5`, `Bybit`...), đa tài sản (`Crypto`, `Forex`, `CFD`), an toàn tiền thật 100%.

---

## 1. Mô Hình Concurrency Thực Tế (`async/await` Tokio — Không Phải OS Thread!)

- Mỗi cặp tiền được điều phối bởi 1 **`AssetActor`** chạy dưới dạng **`tokio::spawn` Green Task (`async/await`)** — chỉ tốn **~2–8 KB RAM / cặp** và **0% CPU** khi đang chờ gói tin WebSocket.
- 50–100 `AssetActor` chạy ghép chung trên một nhóm nhỏ luồng hệ điều hành của Tokio Runtime (chỉ phần tính toán nặng CPU như GA `ProspectorRunner` mới đẩy sang `OptimizerScheduler` có giới hạn luồng riêng ở Chủ đề 5).
- Mỗi cặp được định danh duy nhất bằng **`AssetKey` bộ 5** (tách rõ tên sàn khỏi cổng giao tiếp):
  `AssetKey = (broker_id, connector_type, market_type, account_id, symbol)`
  *(VD: `("binance", BinanceRestWs, CryptoPerp, "live_main", "BTCUSDT")` hoặc `("exness", CTraderOpenApi, ForexCfd, "demo_01", "EURUSD")`)*

---

## 2. Kiến Trúc 4 Tầng (`Hexagonal / Ports & Adapters`)

```text
┌────────────────────────────────────────────────────────────────────────────┐
│ TẦNG 1: LÕI ĐIỀU PHỐI TRUNG LẬP (100% không biết Binance, Exness hay MT5)  │
│  • AssetActor (tokio::spawn async/await, FSM 8 pha, cô lập lỗi từng cặp)   │
│  • ExchangeOrderQueue (1 hàng đợi/tài khoản sàn ➔ chống đua lệnh -2019)    │
│  • OptimizerScheduler (hàng đợi GA tuần tự/giới hạn luồng — xem Chủ đề 5)  │
└───────────────────────────────────┬────────────────────────────────────────┘
                                    │ giao tiếp qua 4 Cổng chuẩn (Rust Traits)
                                    ▼
┌────────────────────────────────────────────────────────────────────────────┐
│ TẦNG 2: 4 CỔNG CHUẨN HÓA (Ports / Traits)                                  │
│  1. MarketDataPort : tải lịch sử 1m/1s, stream nến 1m + giá 1s, AssetSpec  │
│  2. ExecutionPort  : đặt lệnh + Cloud SL/TP, replace_sl(), close_position()│
│  3. AccountPort    : lấy wallet_available, vị thế mở, stream khớp lệnh     │
│  4. RateLimitPort  : kiểm soát hạn mức API (Binance Weight / cTrader RPS)  │
└───────────────┬───────────────────┬──────────────────────┬─────────────────┘
                ▼                   ▼                      ▼
┌───────────────────────┐ ┌────────────────────┐ ┌───────────────────────────┐
│ TẦNG 3: ADAPTERS      │ │ (Tương lai — mở    │ │                           │
│ BinanceFuturesAdapter │ │ rộng dễ dàng)      │ │ PaperSimulationAdapter    │
│ • REST + WS fapi      │ │ CTrader / MT5      │ │ • Paper Forward & OOS     │
│ • Place-Before-Cancel │ │ • Bid/Ask + Cross  │ │ • Hỗ trợ SubTickSeries 1s │
│ • MarkPrice + ISOLATED│ │ • AmendSLTP 1 bước │ │ • Có Liquidation Watchdog │
└───────────────────────┘ └────────────────────┘ └───────────────────────────┘
                                    │
                                    ▼
┌────────────────────────────────────────────────────────────────────────────┐
│ TẦNG 4: LƯU TRỮ (DbWorker chạy trên luồng nền riêng, SQLite WAL mode)      │
└────────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Vòng Đời 8 Trạng Thái (`AssetLifecycleState`) & Cô Lập Lỗi (`Fault Isolation`)

```text
Inactive ➔ Starting (Sync 1m + Adopt & Protect + Nạp/Train DNA)
             ➔ RunningActive
                  ├── Paused (Ngưng mở lệnh mới, VẪN giữ Trailing SL bảo vệ vị thế mở)
                  ├── GracefulStopping (Đợi vị thế đang mở tự chốt xong ➔ Inactive)
                  ├── ForceStop (Đóng lệnh Market reduceOnly + hủy Algo Orders ➔ Inactive)
                  └── ErrorIsolated (Chỉ cô lập riêng cặp lỗi, tự thử phục hồi, KHÔNG làm sập các cặp khác!)
```

---

## 4. 5 Lỗi Chí Mạng Của Code Cũ Bắt Buộc Phá Bỏ

### Lỗi 1: Bẫy `Clean Slate` (`account_manager.rs:175`) ➔ Thay Bằng **`Adopt & Protect` Tự Động**
- **Code cũ:** Bật bot lên là gọi `cancel_all_orders()` và `force_close_all_positions()` (phá sạch lệnh đang chạy!).
- **Thiết kế mới (`Adopt & Protect`):** Khi `Starting`, đọc vị thế & Algo Orders đang mở trên sàn:
  - Nếu có vị thế mở + đã có SL ➔ tiếp quản vào `ActivePosition` (`confirmed_sl_price`, `sl_order_id`) và cho chạy Trailing SL bình thường, không mở chồng lệnh mới.
  - Nếu có vị thế mở nhưng **chưa có SL (vị thế trần)** ➔ tính ngay SL bảo vệ theo `base_sl_atr` và đặt `STOP_MARKET` lên sàn lập tức!

### Lỗi 2: `ExchangeOrderQueue` Chống Đua Lệnh `-2019` (Lỗ Hổng 3)
- Mọi yêu cầu **mở vị thế mới** trên cùng 1 tài khoản `(broker_id, connector_type, market_type, account_id)` bắt buộc xếp hàng tuần tự qua **`ExchangeOrderQueue`**.
- Công thức cấp vốn thực tế:
  `effective_budget = min(asset_budget, (wallet_available - pending_reserved) * 0.95)`
- Trước khi bắn API mở lệnh ➔ cộng ngay tiền ký quỹ dự kiến vào **`pending_reserved`** (tạm khóa trong RAM) ➔ nhận kết quả API (hoặc timeout) xong mới nhả khóa và duyệt lệnh kế tiếp!

### Lỗi 3: An Toàn Tiền Thật Ở `LiveEngine` & `OrderExecutor`
1. **Tách rõ 2 trạng thái chờ sàn xác nhận** (bỏ biến `is_submitting_order` dùng chung gây Deadlock):
   - `is_entry_or_exit_pending: bool` (khóa mở/đóng vị thế; đóng lệnh luôn có quyền cao nhất, hủy `queued_next_sl` và gắn `reduceOnly = true`).
   - `sl_update_state: SlUpdateState` (`Idle` / `WaitingExchangeAck { target_sl, sent_at }`) + `queued_next_sl: Option<f64>`.
   - Nhận phản hồi ACK trực tiếp từ Binance `algoOrder.place` (`Ok(algo_id)`) ➔ mới ghi `confirmed_sl_price` vào RAM & DB (**triệt tiêu 100% Phantom SL Desync**).
2. **`Zero Naked SL Gap` (`Place-Before-Cancel`):** Đặt lệnh SL mới thành công ➔ mới hủy lệnh SL cũ (nếu đặt mới lỗi và giữ được SL cũ ➔ giữ nguyên; nếu mất sạch SL sau retry ➔ `Panic Close Market` ngay!).
3. **Đặt thật `TAKE_PROFIT_MARKET`** khi lệnh có `tp_price` (hiện code cũ chỉ in `warn!`).
4. **Thay `1e-4` cứng** trong `evaluate_ratchet_sl()` bằng `tick_size.max(entry * 1e-12)`.
5. **Làm tròn xuống `floor()`** trong `round_qty()` (bỏ `.round()` gây làm tròn lên thiếu margin) và **xóa toàn bộ `.unwrap()`** (chống crash `panic = "abort"`).

### Lỗi 4: Hợp Nhất `WeightMonitor` (Chống Khóa IP `429 / 418`)
- Xóa file chết `execution/rate_limit_monitor.rs`, giữ 1 `RateLimitPort` duy nhất.
- Bổ sung cơ chế **trừ trước nguyên tử (`atomic pre-reserve`)**, đọc header `X-MBX-USED-WEIGHT-1M` thật từ Binance, và tự động lùi tốc độ (`backoff`) khi vượt 70% / 85% / nhận mã `429` hoặc `418`.

### Lỗi 5: `WsManager` Mù Kết Nối & `GapFiller` Hardcode Mainnet
- Thêm **Heartbeat Watchdog** cho cả Market Stream (`kline_1m`, `markPrice@1s`) và User Data Stream (`listenKey` tự gia hạn mỗi 30 phút).
- Khi quá ngưỡng không nhận tin nhắn ➔ tự ngắt kết nối ➔ Reconnect Exponential Backoff ➔ tự gọi `GapFiller` **đúng môi trường Mainnet/Testnet** (sửa lỗi hardcode `InitialSync::new()`) ➔ đối soát lại vị thế mở trên sàn!

# 📋 Bot Engine Development Task Tracker (TODO.md)

> [!IMPORTANT]
> **Cập nhật Lộ trình SDD Mới Nhất (4 Chặng Sạch — Không Chắp Vá):**  
> - **Đã hoàn tất & commit (`PLAN 02`, `PLAN 03`, `PLAN 10 Part A+B`):** Nền Models/Schema v2, `DbWorkerHandle`, `OptimizerScheduler`, `MemoryGuard`, `PriorityOptQueue`, `evaluate_oos_chunk`.  
> - **Chặng 1 [HOÀN TẤT ✅] ([`001.../tasks.md`](../features/001-unified-multi-venue-core/tasks.md)):** Đã xóa sổ 100% `MarketFilter` (`market_info.rs`) & trường `margin_rate` trên toàn `src/` + 6 `examples/`, thay bằng `AssetSpec` (`step_size`, `market_lot_step_size`, `is_exchange_synced`), `trading_leverage: f64`, 1 hàm Sizing duy nhất `prepare_entry_order`, `OrderExecutionOutcome`, và đóng về Flat chờ nến sau (`156` lib tests + `7` `trailing_sl_test` + `6` examples + `bot_desktop_client` xanh 100%).  
> - **Chặng 2:** Dựng trọn bộ 5 nhóm bảng SQLite (`id` PK + `UPSERT` + `ON DELETE RESTRICT`), xóa `candles_1m`/`optimized_params`/`active_algo_orders` cũ, nối `DbWorkerHandle` + `OptCycleOutcome` ➔ **Mở khóa `OPT:Optimizer Phase 3`**.  
> - **Chặng 3 (`PLAN 01` Cụm 2–4 + `PLAN 06/07`):** Sửa `b.cw` ở `ws_manager.rs:556`, 4 Ports, `WalletTreasury` + `Serial Entry Queue`, `PaperTrader` (`TP-None`, `portion`, `limit/stop`, `Liquidation`, Slippage/Funding), `Adopt & Protect`, Live `1s`.  
> - **Chặng 4 (`PLAN 04, 05, 08, 09`):** `StrategyBridge` cắt `HeliosConfigV3` & `EngineCooldownGuard`, Risk `1s` dùng chung, `WsManager` GapFiller, `1s` OOS.

Danh sách nhiệm vụ phát triển Lõi `bot_engine` Multi-Asset Server theo phương pháp Baby Steps. Đánh dấu `[x]` khi hoàn thành từng bước.

---

## 🏗️ Giai đoạn 1: Chuẩn Hóa Database & Shared WsManager
- [ ] `[E1.1]` Chuẩn hóa `SqliteStore` dùng 1 file duy nhất `storage/trading_bot.db` kèm Index cho cột `symbol`.
- [ ] `[E1.2]` Nâng cấp `WsManager` hỗ trợ Dynamic Subscribe / Unsubscribe nhiều symbol trên 1 Combined Stream.
- [ ] `[E1.3]` Xây dựng Bảng Điều Hướng `routing_table: Arc<RwLock<HashMap<String, mpsc::Sender<Candle>>>>` trong `WsManager` để phân phối nến $O(1)$.
- [ ] `[E1.4]` Viết Unit Test kiểm tra tính năng Dynamic Subscribe và routing gói tin nến.

---

## ⚡ Giai đoạn 2: JIT Optimizer Scheduler & DNA Freshness Guard
- [ ] `[E2.1]` Xây dựng `OptimizerScheduler` sử dụng `tokio::sync::Semaphore(1)` để quản lý hàng đợi chạy GA chống nghẽn CPU.
- [ ] `[E2.2]` Tích hợp nguyên tắc Just-In-Time: Chỉ truy vấn nến 30 ngày từ SQLite ngay khi lấy được Semaphore lock.
- [ ] `[E2.3]` Bổ sung hàm kiểm tra tính tươi mới của DNA (`check_dna_freshness(symbol, step_interval_mins)`).
- [ ] `[E2.4]` Viết Unit Test cho `OptimizerScheduler` và `DNA Freshness Guard`.

---

## 👑 Giai đoạn 3: Xây Dựng EngineController & Máy Trạng Thái FSM
- [ ] `[E3.1]` Tạo struct `EngineController` làm Facade trung tâm quản lý danh sách các `AssetActor`.
- [ ] `[E3.2]` Triển khai các lệnh điều khiển: `start_asset`, `cancel_start`, `pause_trading`, `resume_trading`.
- [ ] `[E3.3]` Triển khai các lệnh ngắt: `graceful_stop`, `cancel_graceful_stop`, `force_stop_immediate`, `remove_asset`.
- [ ] `[E3.4]` Tích hợp công thức tính vốn lãi kép lũy tiến kèm vốn sàn (Compounding Capital Floor) và Luồng Điều Chuyển Vốn (Rebalancing).
- [ ] `[E3.5]` Cấu hình cố định `Mark Price` cho toàn bộ các lệnh Trailing SL trong `OrderExecutor`.
- [ ] `[E3.6]` Tích hợp cơ chế tự động cấu hình `ISOLATED Margin` và tiếp quản vị thế có sẵn (`Adopt & Protect`).
- [ ] `[E3.7]` Tích hợp cơ chế cô lập lỗi theo từng Asset (`Fault Isolation`).
- [ ] `[E3.8]` Viết Unit Test kiểm tra toàn bộ luồng chuyển đổi trạng thái FSM của `EngineController`.

---

## 🔌 Giai đoạn 4: Tích Hợp Tauri IPC Bridge & System Tray
- [ ] `[E4.1]` Khởi tạo các Tauri Commands (`cmd_start_asset`, `cmd_pause_asset`, `cmd_force_stop_asset`, `cmd_get_full_snapshot`, `cmd_rebalance_capital`).
- [ ] `[E4.2]` Thiết lập Tauri Event Emitter phát Delta Events (`event_candle_tick`, `event_sl_updated`, `event_order_filled`).
- [ ] `[E4.3]` Cấu hình System Tray trong `src-tauri` và chặn sự kiện đóng cửa sổ để hiện Bảng Thoát Tổng Hợp.

---

## 🛡️ Kiểm Toán Risk & Execution (Chặng 5 Vòng 2 — Gói 2)
- [x] `[E-V2-01]` **CRITICAL — `PaperExecutionEngine::on_candle_ctx` quên đồng bộ đỉnh mới & `peak_timestamp`** (`src/execution/paper_engine.rs:120-133`): Đồng bộ `highest_favorable_price` & `peak_timestamp` vào `self.live_position` mỗi nến khi lệnh còn mở (khớp 1:1 với `LiveEngine`).
- [x] `[E-V2-02]` **CRITICAL — `LiveEngine` đánh bằng ví tổng Binance thay vì `asset_budget`** (`src/execution/live_engine.rs:138, 224-227`): Khóa vốn khả dụng và equity theo đúng `allocated_capital` (`asset_budget`) của từng cặp tiền + kiểm tra cập nhật Realized PnL vào `allocated_capital`.
- [x] `[E-V2-03]` **CRITICAL — Guard 2: Chống hở trần SL trên Binance Live khi gặp `-2021`** (`src/execution/order_executor.rs:360-420`): Không bao giờ bỏ mặc vị thế không có SL sau khi hủy SL cũ; xử lý `-2021` theo `MarkPrice` thực tế hoặc đóng an toàn.
- [x] `[E-V2-04]` **CRITICAL — Lỗi ngưỡng cứng `1e-4`, `$5` và `.unwrap()` trên Memecoin** (`src/execution/order_executor.rs:210-237, 291, 302-309` & `src/execution/paper_trader.rs:709-728`): Thay `1e-4` bằng tỷ lệ theo `tick_size` / giá (khắc phục đóng băng Trailing SL trên Live & mất phanh chống lùi SL trên Paper); dùng `market_filter.min_notional` & `min_qty`; xóa `.unwrap()`.
- [x] `[E-V2-05]` **Guard 9 — Biến `FlatDefense` thành cơ chế thật khi `WFE GATE: ALL REJECTED`** (`src/models/models.rs`, `src/optimizer/prospector_runner.rs:618-624`, `src/controller/asset_actor.rs:488-531, 818`): Nâng kênh DNA lên 3 trạng thái (`Pending / Active / FlatDefense`) để khóa mở lệnh mới và tự mở lại khi có DNA Pass.
- [x] `[E-V2-06]` **Guard 10 — Kích hoạt `FitnessConfig` & Chấm toàn bộ Top-K WFE** (`src/optimizer/prospector_runner.rs:431-542, 640-677`): Dùng thật `min_daily_frequency` + `dd_smoothing`, khử trùng Top-K theo hành vi và chọn ứng viên OOS vững nhất.
- [x] `[E-V2-07]` **Truyền `% cọc` & Cơ chế dừng Asset khi không đủ `min_notional`** (`src/controller/asset_actor.rs:266-276`): Truyền `max_capital_pct` người dùng chọn sang `helios`; khi không đủ kinh phí tối thiểu vượt `min_notional`, tự động dừng bot của asset đó và báo người dùng (tuyệt đối không nâng size).

---

## 🔮 Giai đoạn Tương Lai: Realtime WebSocket MTF & Streaming Indicators (Chỉ triển khai khi Core & Strategy đã ổn định cho LIVE)
- [ ] `[FUTURE-RT-01]` Aggregate dữ liệu WebSocket realtime thành nến nền `1m` và thực hiện resample MTF realtime (incremental) theo đúng tập `Timeframe` của DNA đang chạy.
- [ ] `[FUTURE-RT-02]` Tính chỉ báo realtime (streaming/incremental — cân nhắc `yata`, `kand` hoặc stateful Rust indicators) đồng bộ với `GlobalCache` để giảm độ trễ thực thi ở chế độ LIVE.
- [ ] `[FUTURE-LIVE-01]` **Khiên FlashCrash / Liquidity Vacuum Thời Gian Thực (Vi Cấu Trúc Sổ Lệnh Live):**
  - Subscribe Binance WebSocket `bookTicker` (cập nhật realtime `live_spread_pct`) và `markPrice` (tính độ lệch `|MarkPrice - LastPrice| / MarkPrice`) trong `binance_stream.rs` & `ws_manager.rs`.
  - Truyền trực tiếp vào `RuntimeMarketContext` của `helios` để kích hoạt vỏ `GateVetoReason::FlashCrashFreeze` (đã giữ sẵn qua PA T1 Soft-Lock): **0 số ma thuật ATR, 0 đếm nến `freeze_bars`** (sổ lệnh hồi ➔ spread & basis tự co ➔ tự mở khóa), không chỉ dựa vào `MacroFlatline`.
  - Xem xét chính sách bật `enable_re_entry_cooldown` khi chạy Live (`config/risk.rs:179`).

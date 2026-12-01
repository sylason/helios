# 💻 PLAN 03: QUẢN TRỊ RAM/CPU ĐỘNG (`ResourceProfileConfig`), `OptimizerScheduler`, `MemoryGuard` & SỬA LOG SAI

> **Thuộc Chủ đề:** Chủ đề 5 (Quản trị RAM, CPU & Chống BSOD — Cấu hình động cho cả Local `i7-3770 / 16GB` lẫn VPS/Cloud) + **Cụm Sửa Log Sai (`bot_engine`)**
> **Trạng thái cập nhật:** Đã **GỠ `prospector_runner.rs`** ra khỏi Plan này để bảo đảm **0% xung đột WIP** (`asset_actor.rs`, `prospector_runner.rs`, `helios/*` giữ nguyên hoàn toàn). Việc nối `OptimizerScheduler` vào `prospector_runner.rs` sẽ thực hiện ở bước hậu-WIP.
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_5_MEMORY_CPU_ANTI_BSOD.md`](../TOPIC_5_MEMORY_CPU_ANTI_BSOD.md)
> **File Ownership độc quyền (Nhóm 1 — Tài nguyên & Memory):**
> - `[MODIFY]` `trading_bot/bot_engine/Cargo.toml` *(đã có `mimalloc`; thêm `rayon = "1.10.0"`, kiểm tra thêm `sysinfo = "0.32"` hoặc đọc RAM OS an toàn qua `windows-sys` nếu offline)*
> - `[MODIFY]` `trading_bot/bot_engine/src/models/config.rs` (thêm `ResourceProfileConfig`)
> - `[NEW]` `trading_bot/bot_engine/src/telemetry/memory_guard.rs` (`MemoryGuard`)
> - `[NEW]` `trading_bot/bot_engine/src/optimizer/scheduler.rs` (`OptimizerScheduler`) + `[MODIFY]` `optimizer/mod.rs`
> **File Ownership độc quyền (Nhóm 2 — Sửa toàn bộ log sai & chuẩn hóa `mimalloc` + `Dual-Logging`):**
> - `[NEW]` `trading_bot/bot_engine/src/telemetry/logging.rs` (`init_dual_logging` dùng chung) + `[MODIFY]` `telemetry/mod.rs`
> - `[MODIFY]` `trading_bot/bot_engine/src/main.rs` (gắn `#[global_allocator] mimalloc` + bỏ `Level::DEBUG` toàn cục, dùng `init_dual_logging`)
> - `[MODIFY]` `trading_bot/bot_engine/examples/common/mod.rs` (ủy quyền về `bot_engine::telemetry::logging::init_dual_logging`, chuẩn DRY)
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_trader.rs` (đổi `{:.2}` sang `format_adaptive_price` + sửa log đoán mò sai `Action::ClosePosition`)
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/live_engine.rs` (sửa dòng 143 `{:.2}` ➔ `format_adaptive_price`)
> - `[MODIFY]` `trading_bot/bot_engine/src/optimizer/helios_bridge.rs` (sửa dòng 187 `{:.2}` ➔ `format_adaptive_price`)

---

## 1. Mục Tiêu

1. **Bảo vệ máy `i7-3770 / 8 CPUs / 16GB RAM` (và mở rộng linh hoạt trên Cloud/VPS):**
   - Gắn thật **`#[global_allocator] mimalloc::MiMalloc`** vào `main.rs` *(trong `examples/walk_forward_smart_seed.rs` đã có sẵn từ commit `892a59a0`)*.
   - Thêm **`ResourceProfileConfig`** hỗ trợ `Auto-Detect` phần cứng (trên `8 CPUs / 16GB`: tự chọn `max_concurrent_ga_jobs = 1`, `ga_worker_threads = 6`, chừa 2 luồng cho WS & OS) + cho phép ghi đè qua biến môi trường (`BOT_MAX_CONCURRENT_GA`, `BOT_GA_THREADS`, ...) hoặc file config.
   - Tạo **`OptimizerScheduler`** (`Semaphore` + Rayon `ThreadPool` riêng + chống xếp trùng 2 job cùng symbol + tự dừng khi `MemoryGuard` báo Warning/Critical).
   - Tạo **`MemoryGuard`** theo dõi `% RAM` hệ thống (ngưỡng Vàng `80%`, ngưỡng Đỏ `90%`) xuất qua `tokio::sync::watch` (0-lock).
2. **Dọn sạch toàn bộ chỗ viết log sai trong `bot_engine` (0% đụng WIP):**
   - Xóa lỗi bão log `Level::DEBUG` toàn cục ở `main.rs:38` bằng helper dùng chung `telemetry::logging::init_dual_logging` (tách `system.log` + `trades.log` + Console, khóa `helios=warn`, `bot_engine=info`, `quant_telemetry=info`).
   - Sửa toàn bộ `{:.2}` cứng giá tài sản trong `paper_trader.rs`, `live_engine.rs:143`, `helios_bridge.rs:187` sang `helios::telemetry::format_adaptive_price(...)` để không bị `0.00` trên Memecoin hay mất pip trên Forex.
   - Sửa log đoán mò sai bản chất tại `paper_trader.rs:666–678`: khi Strategy phát `Action::ClosePosition`, **KHÔNG tự bịa nhãn `🏆 [TTP TELEMETRY] ... Trailing Take Profit locked` hoặc `STAGNANT TELEMETRY`** theo dấu PnL; ghi trung thực `StrategySignalClose` kèm PnL thực.

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### Phần A: Quản Trị Tài Nguyên (`config.rs`, `memory_guard.rs`, `scheduler.rs`, `Cargo.toml`)
- `Cargo.toml`: Thêm `rayon = "1.10.0"` và `sysinfo = "0.32"` *(trường hợp môi trường mạng chặn crates.io, fallback đo RAM qua `windows-sys` `GlobalMemoryStatusEx` / `/proc/meminfo` không cần tải thêm crate mới!)*.
- `models/config.rs`:
  - `ResourceProfileConfig { max_concurrent_ga_jobs, ga_worker_threads, memory_warn_threshold_pct, memory_critical_threshold_pct, memory_check_interval_secs, live_window_min_candles, db_candle_retention_days, subtick_cache_ttl_hours }`.
  - `auto_detect(total_cpus: usize, total_ram_gb: f64)` + `from_env_or_auto_detect()` + `validate()`.
- `telemetry/memory_guard.rs`:
  - `MemoryHealthState { Normal, Warning { used_pct }, Critical { used_pct } }`.
  - Hàm thuần `evaluate_threshold(used_pct, warn_pct, crit_pct)` + vòng lặp nền xuất `watch::Receiver<MemoryHealthState>`.
- `optimizer/scheduler.rs`:
  - `OptimizerScheduler::new(cfg, memory_rx)` tạo `Semaphore(max_concurrent_ga_jobs)` + `rayon::ThreadPoolBuilder::new().num_threads(ga_worker_threads)`.
  - `submit_job(job_key: String, task)` chống xếp trùng cùng `job_key`, hoãn nhận job mới khi `MemoryHealthState` là `Warning`/`Critical`, thực thi bên trong `rayon_pool.install(...)` và tự giải phóng RAM ngay khi kết thúc.

### Phần B: Sửa Toàn Bộ Chỗ Viết Log Sai (`logging.rs`, `main.rs`, `common/mod.rs`, `paper_trader.rs`, `live_engine.rs`, `helios_bridge.rs`)
1. **`telemetry/logging.rs` + `telemetry/mod.rs`:**
   - Cung cấp `DualLoggingGuards { _system, _trades, log_dir }` và `init_dual_logging(log_root: &str, strategy_id: &str, console_bins: &[&str]) -> Result<DualLoggingGuards, Box<dyn Error>>`.
   - Cấu hình `EnvFilter` chuẩn 3 lớp (`stdout`, `system.log`, `trades.log`): mặc định `helios=warn`, `bot_engine=info`, `quant_telemetry=info`, chặn toàn bộ log DEBUG của `binance_sdk`/`reqwest`/`hyper`.
   - Lưu ý quan trọng: dùng `try_init()` (bỏ qua nếu đã init ở unit tests) thay vì `.init()` panic khi chạy nhiều test!
2. **`main.rs` & `examples/common/mod.rs`:**
   - `main.rs`: Gắn `#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;` và thay đoạn `Level::DEBUG` (dòng 32–41) bằng `bot_engine::telemetry::logging::init_dual_logging("logs", strategy_id, &["bot_engine"])` (hoặc tên binary `bot_engine`).
   - `examples/common/mod.rs`: Giữ nguyên API `init_logging` / `init_dual_logging`, ủy quyền xuống `bot_engine::telemetry::logging::init_dual_logging` (không trùng code).
3. **`paper_trader.rs`:**
   - Thay `{:.2}` bằng `helios::telemetry::format_adaptive_price(...)` tại các dòng `159–160` (`log_cumulative_report`), `295` (`close_position`), `366–370` (`log_all_trades`), `402–403` (`log_final_summary` bảng tổng kết — giữ căn lề bảng đều), `416–420` (`FINAL OPEN POSITION`), `555–556` (`PESSIMISTIC DUAL-HIT`), `572–573` & `592–593` (`GAP SLIPPAGE HIT`).
   - Dòng `666–678` (`Action::ClosePosition`): thay bằng log trung thực `StrategySignalClose` + `format_adaptive_price` cho `entry_price` & `current_price`, gán `ExitReason::StrategySignalClose` (không đoán mò nhãn `TTP` hay `STAGNANT` theo dấu PnL!).
4. **`live_engine.rs` & `helios_bridge.rs`:**
   - `live_engine.rs:143`: Đổi `Entry: {:.2} | Exit: {:.2}` sang `format_adaptive_price(...)`.
   - `helios_bridge.rs:187`: Đổi `True High Watermark: {:.2}` sang `format_adaptive_price(...)`.

---

## 3. Kế Hoạch Kiểm Thử (Verification Plan)

```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib --jobs 1
cargo check --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --bins --examples --jobs 1
```
- Bắt buộc có unit tests mới cho:
  - `ResourceProfileConfig::auto_detect` (`8 CPUs / 16GB`, `16 CPUs / 64GB`, `2 CPUs / 4GB`) + env override + `validate()`.
  - `MemoryGuard` thresholds (`Normal` / `Warning` / `Critical`).
  - `OptimizerScheduler` giới hạn song song & chống trùng `job_key` & hoãn khi `MemoryWarning`.
  - `paper_trader`: test log/close của `Action::ClosePosition` không còn gán nhầm `TrailingTakeProfit` khi có PnL dương, và format đúng giá Memecoin sub-cent `< 0.01`.

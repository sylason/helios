# 💻 PLAN 03: QUẢN TRỊ RAM/CPU CẤU HÌNH ĐỘNG (`ResourceProfileConfig`), `OptimizerScheduler` & `MemoryGuard`

> **Thuộc Chủ đề:** Chủ đề 5 (Quản trị RAM, CPU & Chống BSOD — Cấu hình động cho cả Local `i7-3770 / 16GB` lẫn VPS/Cloud)
> **Wave thực thi (Swarm):** **Wave 1** *(Chạy song song với Plan 02 — Zero File Collision!)*
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_5_MEMORY_CPU_ANTI_BSOD.md`](../TOPIC_5_MEMORY_CPU_ANTI_BSOD.md)
> **File Ownership độc quyền:**
> - `[MODIFY]` `trading_bot/bot_engine/Cargo.toml` (thêm `sysinfo`, `rayon` nếu chưa có trực tiếp)
> - `[MODIFY]` `trading_bot/bot_engine/src/main.rs` (kích hoạt `#[global_allocator] mimalloc`)
> - `[MODIFY]` `trading_bot/bot_engine/src/models/config.rs` (thêm `ResourceProfileConfig`)
> - `[NEW]` `trading_bot/bot_engine/src/optimizer/scheduler.rs` (`OptimizerScheduler`)
> - `[NEW]` `trading_bot/bot_engine/src/telemetry/memory_guard.rs` (`MemoryGuard`)
> - `[MODIFY]` `trading_bot/bot_engine/src/optimizer/prospector_runner.rs` (sửa lỗi WFE fail-open + dùng Rayon pool riêng)

---

## 1. Mục Tiêu

1. **Kích hoạt thật `mimalloc`** (hiện có trong `Cargo.toml` nhưng chưa gắn `#[global_allocator]`).
2. **Tạo `ResourceProfileConfig` cấu hình động** (đọc từ file config / `.env` / tự phát hiện phần cứng `Auto-Detect` — KHÔNG hardcode cứng thông số máy local):
   - Trên máy `i7-3770 (8 CPUs / 16GB RAM)`: mặc định tự tính `max_concurrent_ga_jobs = 1`, `ga_worker_threads = 6` (luôn chừa 2 luồng cho WebSocket & Windows).
   - Khi deploy Cloud/VPS 32–64GB RAM hay nâng cấp máy: người dùng dễ dàng ghi đè qua config hoặc để `Auto-Detect` tự mở rộng!
3. **Tạo `OptimizerScheduler`** điều phối hàng đợi GA tuần tự/giới hạn bằng `Semaphore` + Rayon `ThreadPool` riêng + tự động `drop()` toàn bộ dữ liệu 30 ngày ngay khi xong mỗi job.
4. **Tạo `MemoryGuard`** (`sysinfo`, quét định kỳ) bảo vệ 2 ngưỡng Vàng (80%) & Đỏ (90%) chống BSOD.
5. **Sửa lỗi WFE fail-open** tại `prospector_runner.rs:493-497` và đồng bộ khóa thống kê `"max_drawdown"`.

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### `[MODIFY]` `trading_bot/bot_engine/Cargo.toml` & `src/main.rs`
- Thêm `sysinfo = "0.32"` (chỉ bật feature memory/cpu tối giản) và `rayon = "1.10"` vào `Cargo.toml`.
- Ở đầu `src/main.rs` (và các binary examples chính như `walk_forward_smart_seed.rs`):
  ```rust
  #[global_allocator]
  static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;
  ```

### `[MODIFY]` `trading_bot/bot_engine/src/models/config.rs`
- Thêm struct **`ResourceProfileConfig`** hỗ trợ `Serialize, Deserialize` + `from_env_or_auto_detect()`:
  ```rust
  #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
  pub struct ResourceProfileConfig {
      pub max_concurrent_ga_jobs: usize,        // Override: BOT_MAX_CONCURRENT_GA
      pub ga_worker_threads: usize,             // Override: BOT_GA_THREADS
      pub memory_warn_threshold_pct: f64,       // Mặc định 80.0
      pub memory_critical_threshold_pct: f64,   // Mặc định 90.0
      pub memory_check_interval_secs: u64,      // Mặc định 15
      pub live_window_min_candles: usize,       // Mặc định 14_400 (10 ngày = 60 nến 4h)
      pub db_candle_retention_days: u64,        // Mặc định 35
      pub subtick_cache_ttl_hours: u64,         // Mặc định 24
  }
  ```
- Hàm `ResourceProfileConfig::auto_detect(total_cpus: usize, total_ram_gb: f64)`:
  - `ga_worker_threads = total_cpus.saturating_sub(2).max(1)` (trên 8 CPUs = `6`).
  - `max_concurrent_ga_jobs = if total_ram_gb <= 20.0 { 1 } else if total_ram_gb <= 40.0 { 2 } else { (total_ram_gb / 16.0).floor() as usize }`.
  - Hỗ trợ đọc đè từ biến môi trường (`BOT_MAX_CONCURRENT_GA`, `BOT_GA_THREADS`, `BOT_MEM_WARN_PCT`, `BOT_MEM_CRIT_PCT`, `BOT_LIVE_WINDOW_CANDLES`) hoặc nạp từ file JSON/TOML.
- Thêm `validate()` kiểm tra `0 < warn_pct < critical_pct <= 98.0`, `ga_worker_threads >= 1`, `max_concurrent_ga_jobs >= 1`.

### `[NEW]` `trading_bot/bot_engine/src/telemetry/memory_guard.rs`
- Định nghĩa `MemoryHealthState { Normal, Warning { used_pct }, Critical { used_pct } }`.
- Chạy vòng lặp nền (`tokio::spawn`) mỗi `memory_check_interval_secs`, xuất trạng thái qua `tokio::sync::watch::Receiver<MemoryHealthState>` (Zero-lock, mọi module đọc `O(1)`).
- Có hàm `evaluate_threshold(used_pct, warn_pct, crit_pct)` tách thuần để unit test dễ dàng không phụ thuộc RAM máy thật.

### `[NEW]` `trading_bot/bot_engine/src/optimizer/scheduler.rs`
- Tạo **`OptimizerScheduler`**:
  - Sở hữu `Arc<tokio::sync::Semaphore>` khởi tạo bằng `cfg.max_concurrent_ga_jobs`.
  - Sở hữu `Arc<rayon::ThreadPool>` khởi tạo bằng `ThreadPoolBuilder::new().num_threads(cfg.ga_worker_threads)`.
  - Nhận `watch::Receiver<MemoryHealthState>` từ `MemoryGuard`:
    - Nếu `Warning` hoặc `Critical` ➔ **trì hoãn** không rút thêm job GA mới (log `warn!`), chờ đến khi RAM hạ dưới `warn_pct` (hoặc trả `Err(OptimizerDeferredDueToMemory)` để chu kỳ sau thử lại).
  - Đảm bảo **chống chạy trùng 1 cặp**: duy trì `HashSet<AssetKey>` đang chạy/chờ; nếu cặp đó đã nằm trong hàng đợi thì gộp yêu cầu, không xếp 2 job giống nhau!
  - Chạy GA bên trong `tokio::task::spawn_blocking` + `rayon_pool.install(|| ...)` ➔ xong việc tự động `drop` toàn bộ `Vec<Candle>` 43,200 nến trước khi thả permit `Semaphore`.

### `[MODIFY]` `trading_bot/bot_engine/src/optimizer/prospector_runner.rs`
- **Sửa lỗi WFE fail-open (`prospector_runner.rs:493-497`):** Khi hàm đánh giá WFE trả về `Err(e)` ➔ **BẮT BUỘC từ chối triển khai ứng viên (`return Ok(None)` hoặc `Err`)**, tuyệt đối không deploy DNA chưa qua kiểm định!
- **Sửa khóa thống kê:** Chuẩn hóa truy xuất `"Max DD %"` / `"max_drawdown"` đồng bộ 1 nguồn với `ferro_trade::stats::Stats`.
- Loại bỏ tham số bỏ không `_cfg: &FitnessConfig` bằng cách truyền thật vào `Prospector`.

---

## 3. Edge Cases Cần Kiểm Tra

- Máy chỉ có 2 CPU (VPS nhỏ): `total_cpus.saturating_sub(2).max(1)` phải trả về `1`, không bao giờ bằng `0` gây panic Rayon!
- RAM chạm 85% (`Warning`) khi 3 cặp cùng gửi yêu cầu Re-Opt ➔ cả 3 đều bị hoãn sạch sẽ, Live WebSocket vẫn hoạt động bình thường.
- Cùng 1 cặp gửi yêu cầu Re-Opt 2 lần liên tiếp trong lúc job 1 đang chạy ➔ `OptimizerScheduler` loại bỏ trùng lặp.

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
1. `test_resource_profile_auto_detect_i7_16gb` (8 CPUs, 16GB ➔ `jobs=1, threads=6`).
2. `test_resource_profile_auto_detect_cloud_64gb` (16 CPUs, 64GB ➔ `jobs=4, threads=14`) & test env override.
3. `test_resource_profile_tiny_vps_2cpu_never_zero_threads`.
4. `test_memory_guard_thresholds_normal_warning_critical`.
5. `test_optimizer_scheduler_enforces_concurrency_limit_and_dedup`.
6. `test_prospector_runner_wfe_error_fails_closed`.

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib models::config --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib telemetry::memory_guard --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib optimizer::scheduler --jobs 1
```

# 💻 CHỦ ĐỀ 5: QUẢN TRỊ RAM, CPU CẤU HÌNH ĐỘNG & CHỐNG BSOD TRÊN WINDOWS

> **Trạng thái:** ✅ ĐÃ CHỐT THIẾT KẾ
> **Nguyên tắc vàng:** **KHÔNG hardcode cấu hình phần cứng!** Mọi giới hạn tài nguyên đều đi qua `ResourceProfileConfig` (hỗ trợ tải từ file config / `.env` / tự động nhận diện phần cứng `Auto-Detect`), nên chạy êm trên máy local (`Intel Core i7-3770 / 8 CPUs / 16GB RAM`) và tự mở rộng mượt mà khi deploy VPS / Cloud hoặc nâng cấp máy sau này.

---

## 1. Cấu Hình Tài Nguyên Động (`ResourceProfileConfig`)

| Tham số cấu hình | Mặc định thông minh (`Auto-Detect`) | Giá trị tự tính trên `i7-3770 (8 CPUs / 16GB)` | Ý nghĩa & Khả năng ghi đè (Override) |
| :--- | :--- | :---: | :--- |
| `max_concurrent_ga_jobs` | `1` nếu RAM ≤ 20 GB; `2` nếu RAM ≤ 40 GB; `total_ram_gb / 16` nếu > 40 GB | **`1`** | Số phiên chạy GA `ProspectorRunner` tối đa được phép chạy cùng lúc. Override qua `BOT_MAX_CONCURRENT_GA`. |
| `ga_worker_threads` | `(total_cpus - 2).clamp(1, total_cpus - 1)` | **`6`** *(chừa 2 luồng cho WS & OS)* | Số luồng Rayon riêng cho GA Optimizer. Override qua `BOT_GA_THREADS`. |
| `memory_warn_threshold_pct` | `80.0%` | `80.0%` (~12.8 GB) | Mức Vàng: Tạm hoãn nhận job GA mới; Live WebSocket & Trailing SL vẫn chạy 100%. |
| `memory_critical_threshold_pct` | `90.0%` | `90.0%` (~14.4 GB) | Mức Đỏ: Xả cache tạm trong RAM, dừng hàng đợi GA, bắn cảnh báo khẩn cấp chống BSOD. |
| `memory_check_interval_secs` | `15` giây | `15s` | Chu kỳ `MemoryGuard` đo RAM hệ thống (dùng crate `sysinfo`). |
| `live_window_min_candles` | `14_400` (10 ngày = 60 nến 4h) | `max(warmup * 2, 14_400)` | Cửa sổ nến 1m giữ trong RAM cho mỗi `AssetActor` (tự động nâng theo `warmup_period`). |
| `db_candle_retention_days` | `35` ngày | `35` ngày | Số ngày lưu giữ bảng `candles_1m` trong SQLite trước khi dọn dẹp 1 lần/ngày. |
| `subtick_cache_ttl_hours` | `24` giờ | `24` giờ | Thời gian giữ file cache `1s` tạm cho OOS `walk_forward_smart_seed` trước khi tự xóa. |

---

## 2. 5 Lớp Phòng Vệ RAM / CPU / Ổ Đĩa

### Lớp 1: Kích Hoạt Trình Cấp Phát Bộ Nhớ `mimalloc`
- **Hiện trạng mã nguồn:** `mimalloc` đã có trong `bot_engine/Cargo.toml` (dòng 47), **nhưng chưa được kích hoạt bằng `#[global_allocator]` trong `main.rs` / `lib.rs`!**
- **Giải pháp:** Khai báo `#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;` ở tầng binary / entry point ➔ giảm 40–60% phân mảnh RAM Windows và tự trả trang nhớ thừa về OS ngay sau mỗi đợt GA.

### Lớp 2: `OptimizerScheduler` (Hàng Đợi GA + Rayon ThreadPool Riêng)
- Thay vì để từng `AssetActor` tự ý kích hoạt `ProspectorRunner` đè lên nhau gây tràn RAM & đứng CPU:
  - Mọi yêu cầu tối ưu DNA (lúc khởi động JIT hoặc định kỳ Re-Opt 4–6h) gửi vào **`OptimizerScheduler`**.
  - Dùng `tokio::sync::Semaphore::new(cfg.max_concurrent_ga_jobs)` giới hạn số job chạy đồng thời.
  - Khởi tạo **Rayon `ThreadPool` riêng** với đúng `cfg.ga_worker_threads` luồng (KHÔNG dùng global pool chiếm hết 100% CPU!) ➔ luôn chừa tối thiểu 2 luồng sạch cho Tokio WebSocket `1s` và hệ điều hành.
  - Khi chạy GA 30 ngày cho cặp nào ➔ nạp 43,200 nến từ SQLite riêng cho đúng cặp đó ➔ chạy xong ➔ **`drop()` giải phóng 100% RAM** ngay trước khi nhả Semaphore cho cặp tiếp theo!
  - Đồng thời sửa **lỗi WFE fail-open** tại `prospector_runner.rs:493-497` (khi WFE trả `Err` phải từ chối triển khai DNA ứng viên, không được deploy bừa!) và chuẩn hóa khóa `"max_drawdown"`.

### Lớp 3: Cắt Giảm RAM Nền Của `AssetActor`
- Trong RAM mỗi `AssetActor` chỉ giữ **`VecDeque<Candle>`** dung lượng `live_window = max(warmup_period * 2, cfg.live_window_min_candles)` (~1.3 MB/cặp ➔ 20 cặp chỉ tốn ~26 MB RAM thay vì ~85–120 MB).
- Loại bỏ toàn bộ lời gọi `get_candles_vec()` (clone hàng chục nghìn phần tử) chỉ để xem `.last()` hay `.len()`; cung cấp trực tiếp `last_candle()` và `candle_count()` tốn `O(1)` / 0 byte cấp phát.

### Lớp 4: `MemoryGuard` (Chốt Tự Vệ Chống BSOD)
- Tác vụ nền nhẹ (`tokio::spawn` dùng `sysinfo`, quét mỗi `memory_check_interval_secs`):
  - Kiểm tra `used_memory / total_memory`:
    - `< warn_pct` ➔ `HealthState::Normal` (mọi thứ chạy bình thường).
    - `>= warn_pct` (mặc định 80%) ➔ `HealthState::MemoryWarning` (`OptimizerScheduler` tạm hoãn rút job mới; Live WS & Trailing SL vẫn chạy 100%).
    - `>= critical_pct` (mặc định 90%) ➔ `HealthState::MemoryCritical` (ép xả cache tạm, dừng hàng đợi GA, bắn log cảnh báo khẩn cấp).

### Lớp 5: `DbWorker` Bất Đồng Bộ + SQLite `WAL` + Dọn Đĩa 1 Lần/Ngày
- **Chấm dứt khóa luồng Tokio:** Chuyển toàn bộ thao tác `rusqlite` (hiện đang khóa `std::sync::Mutex<Connection>` trực tiếp trên luồng Tokio!) sang **1 luồng nền chuyên dụng (`DbWorker`)** giao tiếp qua `mpsc` + `oneshot` (hoặc `spawn_blocking`).
- **Tối ưu SQLite:** Bật `PRAGMA journal_mode = WAL;`, `PRAGMA synchronous = NORMAL;`, `PRAGMA auto_vacuum = INCREMENTAL;`, `PRAGMA busy_timeout = 5000;`.
- **Bảo vệ SSD & Ổ đĩa:** Chạy 1 tác vụ dọn dẹp đúng **1 lần/ngày** (hoặc khi bật bot nếu đã quá 24h):
  1. `DELETE FROM candles_1m WHERE timestamp < now - retention_days`
  2. `PRAGMA incremental_vacuum(500);`
  3. Xóa toàn bộ file trong `cache/subticks/` quá hạn `subtick_cache_ttl_hours`.

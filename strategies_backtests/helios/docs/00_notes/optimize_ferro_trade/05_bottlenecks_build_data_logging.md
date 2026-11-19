# 🟡 Nhóm 5: Hạ Tầng Build, Allocator, Nạp Dữ Liệu & Logging

> **Working Note:** Nhóm này đa số là **Cold Path / Build-time / Infra**, nhưng `mimalloc`, `.cargo/config.toml` và `release_max_level_*` tác động xuyên suốt toàn bộ thời gian chạy GA đa luồng.

---

## 1. `mimalloc` Chưa Được Nối Làm Global Allocator
- **Vị trí:** [`ferro_trade/Cargo.toml:17-22`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/Cargo.toml#L17-L22), [`ferro_trade/src/lib.rs:1-25`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/lib.rs#L1-L25)
- **Vấn đề trong mã nguồn:**
  - `Cargo.toml` khai báo feature `allocator = ["dep:mimalloc"]` nhưng `default = []`, và `src/lib.rs` (cũng như việc gắn vào binary/example) chưa kích hoạt `#[global_allocator]`.
  - Khi chạy GA đa luồng trên Windows (`rayon`), mọi thao tác cấp phát/thu hồi `Vec`, `String`, `Box`, `Arc` đều kẹt vào System Heap Allocator mặc định (dễ nghẽn lock đa nhân và phân mảnh bộ nhớ).
- **Hướng xử lý dự kiến:**
  - Để giữ `lib.rs` an toàn (không gây xung đột `cannot define multiple global allocators` với crate downstream như `trading_bot`), cấu hình `#[cfg(feature = "allocator")] #[global_allocator]` hợp lý hoặc gắn trực tiếp `mimalloc::MiMalloc` ở các binary/example chạy GA & benchmark (và truyền feature `ferro_trade/allocator`). *(Sẽ chốt dứt điểm khi triển khai Step 1).*

---

## 2. Cấu Hình `.cargo/config.toml` & Flags Trong `Cargo.toml`
- **Vị trí:** [`ferro_trade/.cargo/config.toml`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/.cargo/config.toml), [`ferro_trade/Cargo.toml:23-100`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/Cargo.toml#L23-L100)
- **Vấn đề trong mã nguồn:**
  - **`.cargo/config.toml` chỉ nằm trong `ferro_trade/`:** Khi người dùng build từ workspace downstream (`helios`, `trading_bot`), Cargo bỏ qua `ferro_trade/.cargo/config.toml`, khiến toàn bộ vòng lặp SIMD/math biên dịch theo baseline SSE2 thay vì AVX2/FMA/BMI2 (`target-cpu=native`).
  - **Thiếu `release_max_level_*` (`L48-51`):** `log` và `tracing` không bật `release_max_level_info` (hoặc `debug`), nên mọi `debug!`/`trace!` vẫn tồn tại và kiểm tra filter trong bản Release.
  - **`lto = "thin"` (`L97-98`):** Dù đã đặt `codegen-units = 1` (từ bỏ compile song song), `Cargo.toml` vẫn để `lto = "thin"` thay vì `lto = "fat"` cho tối ưu devirtualization/inlining xuyên crate tối đa.
  - **Feature dư thừa (`L23-39, L71-72`):** `polars` bật nhiều feature không dùng (`rolling_window`, `rank`, `rle`, `pct_change`, `asof_join`, `interpolate`, `cse`, `timezones`), `tokio` bật `rt-multi-thread` và `macros` dù `notification.rs` chỉ dùng `new_current_thread()`.
- **Hướng xử lý dự kiến:** Đồng bộ `target-cpu=native` lên `.cargo/config.toml` của root workspace / crate downstream; thêm `release_max_level_info` cho `tracing` & `log`; nâng `lto = "fat"` ở `[profile.release]`; tỉa feature thừa của `polars`/`tokio`.

---

## 3. MTF Resampling Vẫn Qua Polars Thay Vì `fast_resample_ohlcv`
- **Vị trí:** [`utils/resample.rs:8-30, 73-108, 125-229`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L73-L229), [`backtest/builder.rs:54-57, 107-120`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/builder.rs#L107-L120)
- **Vấn đề trong mã nguồn:**
  - `BacktestBuilder::build` gọi `precompute_timeframes` (`resample.rs:125-148`), nhưng hàm này vẫn gọi `resample_ohlcv` (`df.clone().lazy().group_by_dynamic(...).collect()`, chạy thêm `.filter(is_not_null)` tạo bản sao DataFrame thứ 2 ở `L105`, rồi `df_to_resampled_ohlcv` copy sang `Vec` lần thứ 3), đồng thời giữ nguyên Polars `DataFrame` trong RAM cho tới dòng `drop(df)` (`builder.rs:120`).
  - Trong khi đó, `fast_resample_ohlcv` thuần Rust $O(N)$ đã có sẵn ngay tại `resample.rs:152-229` (dù chính nó cũng có 2 điểm cần cải thiện: dùng phép chia `times[i] / step_ns` ở mọi nến `L191`, và ước lượng `est_cap` cố định theo nến 1 phút `60_000` tại `L174`).
  - Ngoài ra `BacktestBuilder` còn giữ trường chết `strategy: Option<&'a mut dyn Strategy>` (`builder.rs:33, 58`).
- **Hướng xử lý dự kiến:**
  - Chuyển `precompute_timeframes` sang gọi thẳng `fast_resample_ohlcv` từ `RawDataCache` (bỏ Polars khỏi resampling và `drop(df)` sớm hơn), xóa field chết `strategy` khỏi `BacktestBuilder`.
  - Trong `fast_resample_ohlcv`: slice 6 mảng về `..n` trước vòng lặp, thay `times[i] / step_ns` bằng so sánh ngưỡng `times[i] < next_bucket_end` (chỉ chia khi sang nến mới), sửa công thức `est_cap`.

---

## 4. Nạp CSV (`load_data`) & Dựng `RawDataCache`
- **Vị trí:** [`data.rs:15-50`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data.rs#L15-L50), [`data/cache.rs:26-77`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/cache.rs#L26-L77)
- **Vấn đề trong mã nguồn:**
  - `load_data` (`data.rs:20-46`) truyền `.with_infer_schema_length(Some(0))` ép Polars parse và cấp phát toàn bộ cột OHLCV thành `String` rồi mới `.lazy().with_column(...cast(Float64))`, sau đó luôn gọi `.sort(["Datetime"])` kể cả CSV đầu vào đã sắp xếp sẵn.
  - `RawDataCache::new` (`data/cache.rs:26-66`) dùng `std::collections::HashMap` (SipHash), gọi `col.name().to_string()` cho cả 6 cột chuẩn trước khi bỏ qua (`L60-61`), thử `column_to_arc_vec` lên cả cột không phải `Float64`, và lặp từng phần tử `Option` thay vì `cont_slice()` khi không có `null`.
- **Hướng xử lý dự kiến:** Khai báo Schema rõ ràng khi đọc CSV (`Float64` cho OHLCV), chỉ `.sort()` nếu kiểm tra thấy chưa đơn điệu tăng; kiểm tra `standard_names` và `DataType::Float64` trước khi `.to_string()`, dùng `cont_slice()` + `ahash::AHashMap`.

---

## 5. `logger.rs` & `utils/notification.rs`
- **Vị trí:** [`logger.rs:10-61`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/logger.rs#L10-L61), [`utils/notification.rs:39-127`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/notification.rs#L39-L127)
- **Vấn đề trong mã nguồn:**
  - `init_logging` (`logger.rs:10-61`): `Registry::default()` thiếu global filter (gắn `debug_layer` `LevelFilter::DEBUG` khiến toàn bộ dependency crate như `polars`/`reqwest`/`moka` có `max_level_hint = DEBUG`); `stdout_layer` ghi trực tiếp `std::io::stdout` giữ mutex đồng bộ; 4 layer chồng cấp khiến `ERROR` format 4 lần, `INFO`/`WARN` 3 lần; tạo 3 worker thread `non_blocking` riêng biệt có thể chặn luồng gọi khi đầy queue.
  - `notification.rs` (`L39-127`): Khi bật webhook, `send_champion`/`send_progress`/`send_error` dựng sẵn cây `serde_json::Value` (kèm `Vec<String>`/`join`) **ngay trên luồng GA** trước khi `tx.try_send(payload)` (`L62`); ở worker thread lại `tokio::spawn` không giới hạn kèm clone `webhook_url: String` cho mỗi tin nhắn.
- **Hướng xử lý dự kiến:** Thêm global filter trong `logger.rs` & gom sink async; gửi enum/struct nhẹ qua `try_send` sang background thread rồi mới format/serialize JSON (và post tuần tự qua `Arc<str>` URL).

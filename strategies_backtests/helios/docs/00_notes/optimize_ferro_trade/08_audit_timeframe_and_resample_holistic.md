# 🔬 08. Báo Cáo Kiểm Toán Toàn Diện Hệ Thống `Timeframe` & `Resample` (3 Dự Án: `ferro_trade` · `helios` · `bot_engine`)

> **Nguồn:** Kiểm toán độc lập 100% trên mã nguồn thực tế (ngày 2026-11-26) theo chuẩn `GEMINI.md` và 10 chốt phản biện `helios-debate`.

---

## 🚨 1. 9 LỖ HỔNG CHÍ MẠNG & BUG NGẦM (P0 / P1)

### 🔴 Nhóm P0 (Chí Mạng — Crash / Sai Dữ Liệu Ngầm)
1. **`[P0-1]` Panic Out-Of-Bounds & Cache Poisoning Khi Cache Miss MTF:**
   - [`context.rs:119-159`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L119-L159): Khi `get_resampled_ohlcv(tf)` hoặc `get_lookup(tf)` trả `None`, fallback trả `vec![vec![f64::NAN; base_len]]` (**chỉ 1 phần tử**) **bên trong closure của `cache.get_or_compute(key, ...)`**.
   - **Hệ quả 1 (Panic):** 7 chỉ báo đa đầu ra trong [`bulk.rs:98-321`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/factory/bulk.rs#L98-L321) (`dow_structure:98`, `kama_slope:136`, `adx:215`, `bbands:248`, `macd:263`, `keltner:306`, `stoch:321`) truy cập `results[1]`, `results[2]` $\to$ **PANIC OOB ngay lập tức**.
   - **Hệ quả 2 (Cache Poisoning):** Kết quả 1 mảng `NaN` bị ghi vĩnh viễn vào `moka` cache.
2. **`[P0-2]` `BacktestBuilder::data_view(...)` Bỏ Qua Hoàn Toàn `.timeframes(...)`:**
   - [`builder.rs:110-128`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/builder.rs#L110-L128): `precompute_timeframes` chỉ chạy trong nhánh `else if let Some(df) = self.data`. Truyền `.data_view(...)` sẽ bỏ qua `.timeframes(...)` trong im lặng $\to$ kích hoạt `[P0-1]`.
3. **`[P0-3]` Hardcode `Timeframe::T1m` Là Khung Cơ Sở (Gãy Trên `5m` / `15m` / `1h`):**
   - [`context.rs:121`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L121), [`resample.rs:132`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L132), [`prospector.rs:414`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/optimizer/prospector.rs#L414), [`helios/src/sensors/mod.rs:121-146`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L121-L146).
   - Trên dữ liệu gốc `5m`: gọi `T5m` bị resample lại `5m -> 5m` với `label='right'` gây **trễ oan 1 nến trọn vẹn (5 phút)**; gọi `T3m` (downsampling) sinh dữ liệu lệch pha; gọi `T1m` lách vào `raw_data (5m)` nhưng lưu `CacheKey.timeframe = T1m`.
4. **`[P0-4]` Sai Lệch Đơn Vị Timestamp (`ns` vs `ms` vs `s`):**
   - [`cache.rs:45-55`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/cache.rs#L45-L55) & [`resample.rs:15-20`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L15-L20) đọc thẳng `datetime_ca.physical()` không kiểm tra `TimeUnit`. Codebase đang lẫn 3 đơn vị (`ns` ở `data.rs`/`helios_bridge.rs:356`, `ms` ở `engine.rs:523`, `s` ở `manager.rs:188` & `helios_bridge.rs:494`).

### 🟠 Nhóm P1 (Bug Ngầm & Bất Nhất Nghiêm Trọng)
5. **`[P1-5]` Xung Đột Chuỗi Định Danh `Timeframe` Giữa 3 Hệ (`"T15m"` vs `"15m"` vs `"1mo"`):**
   - [`timeframe.rs:8-29, 88-110`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/timeframe.rs#L8-L29): `serde` dùng `"T15m"`, `strum` dùng `"15m"` và `"1M"`, còn `as_polars_rule()` trả `"1mo"` $\to$ vòng lặp `as_polars_rule() -> from_str()` lỗi trên `T1M`.
6. **`[P1-6]` `fast_resample_ohlcv` Chưa Nối Vào Bất Kỳ Luồng Production Nào** (mới dùng ở 4 file test/example).
7. **`[P1-7]` Silent Vector-Length Desync Trong `df_to_resampled_ohlcv`:** [`resample.rs:11-18`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L11-L18) dùng `.into_no_null_iter()` âm thầm cắt bỏ phần tử null làm lệch độ dài giữa các cột OHLCV.
8. **`[P1-8]` `ProspectorRunner` Hardcode Hằng Số Nến `1m`:** [`prospector_runner.rs:52-303`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L52-L303) hardcode `5760`, `4320`, `5000`, `1440`.
9. **`[P1-9]` `HeliosBridge::evaluate_live_tick` Nuốt Lỗi Resample & Thiếu `has_infeasible_indicator`:** [`helios_bridge.rs:63, 193, 211-216`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs#L193-L216).

---

## ⚠️ 2. 10 EDGE CASES & ĐIỂM MÙ CỰC ĐOAN

1. **Timestamp lùi (`ts < cur_start_ns`) trong `fast_resample_ohlcv` (`resample.rs:275`):** Nếu đầu vào chưa sắp xếp tăng dần sẽ phát bucket có `cur_end_ns` nhỏ hơn bucket trước $\to$ phá hỏng two-pointer `create_lookup_table`.
2. **`.unwrap()` trong `compute_bucket_bounds` cho `T1M` (`resample.rs:163-196`)** và phép cộng `ts_ns + ISO_MONDAY_OFFSET_NS` chưa `saturating_add`/`checked_add`.
3. **Ước lượng `est_cap` hardcode `60_000` (1m) trong `fast_resample_ohlcv` (`resample.rs:235`):** Sai 60x trên `1s` hoặc realloc trên `15m`.
4. **`Timeframe::to_minutes()` trả `0` cho khung giây (`T1s..T15s`):** 5 scanner của `helios` dùng `.to_minutes().max(1)` (sai tỷ lệ $\sqrt{T}$ trên khung giây), lệch đơn vị với `gatekeeper/shock.rs` dùng `.to_seconds()`.
5. **`Timeframe::get_bucket_index(timestamp_ms)` (`timeframe.rs:83-85`):** Dead code, dùng `/` sai số âm, lệch `1w`/`1M`.
6. **`DataView::get_datetime_at` (`data.rs:214-217`):** Wrap-around `(ns % 1e9) as u32` khi `ns < 0`, dùng `NaiveDateTime::from_timestamp_opt` deprecated.
7. **`TickContext::candle_interval_ms()` (`context.rs:285-293`):** Lấy `dt[1] - dt[0]` giòn trước gap cuối tuần (hiện 0 nơi gọi).
8. **`DnaMappableMacro` cho `Timeframe` (`ferro_trade_derive/src/lib.rs:138-140, 226-230`):** Gọi `FromStr` trong hot-loop `update_from_dna` + `.unwrap_or_default()` nuốt typo; `dna_signature()` chỉ XOR tên/kiểu field, **không băm `subset`/`min`/`max`/`step`**.
9. **`warmup_period` ở `add_multi_indicator_mtf_typed` (`context.rs:173`)** truyền theo số bar HTF thay vì quy đổi sang số bar `base_tf`.
10. **Thiếu `PartialOrd, Ord` trên `Timeframe`** và cần phân biệt rõ `duration_ns()` cố định với `T1M` lịch dương.

---

## 🧹 3. CODE THỪA, TRÙNG LẶP & BỐ TRÍ SAI TRÁCH NHIỆM

- **5 danh sách `Timeframe` rời rạc lệch nhau:** `timeframe.rs:32-38` (dead code), `prospector.rs:275-285` (9 khung), `helios_bridge.rs:15-25` (9 khung, dư 4 khung `30m, 2h, 3h, 4h` mà Helios không dùng), `helios_optimizer_config.json:64-75` (10 khung), `v3_run_helios.rs:37` (5 khung thiếu `10m`).
- **`helios_bridge.rs:428-474`:** Khóa `static DIAGNOSTIC_LOCK` + mở SQLite `Prospector::new` chỉ để gọi hàm no-op `precompute_mtf_data`.
- **`helios_bridge.rs:40-66, 171-197`:** `analyze()` và `evaluate_live_tick()` chạy mỗi phút ở Live đều dựng Polars DataFrame 43,100 nến × 9 cột $\to$ chạy 9 lần Polars resample $\to$ vứt bỏ sau 1 tick.
- **`global_cache.rs:62-65, 108-112, 185-189`:** 3 dead fields trong `CacheConfig`; 2 `RwLock<AHashMap>` tách rời; `GlobalCache::clear()` có **0 nơi gọi** toàn workspace (xác nhận `[OnceLock<Arc<ResampledEntry>>; Timeframe::COUNT]` khả thi 100%).
- **`helios/Cargo.toml:11-27`:** Kéo nguyên crate `polars = "0.52.0"` dù `helios/src/` có **0 dòng dùng `polars`**.
- **2 example gãy biên dịch sẵn trong `ferro_trade/examples/`:** `verify_indicators_mtf.rs:63` và `advanced_template.rs:98`.

---

## 🏛️ 4. PHƯƠNG ÁN TÁI THIẾT KẾ FIRST-PRINCIPLES (ĐỀ XUẤT CHO BƯỚC A2–A4)

1. **`RawDataCache` (Canonical `ns` + `base_bar_ns` 1 lần duy nhất):** Chuẩn hóa mọi cột `Datetime` về `Nanoseconds` lúc nạp, kiểm tra tính đơn điệu tăng, và suy luận `base_bar_ns: i64` bằng **Median trên Stack `[i64; 65]`** (0 heap alloc, miễn nhiễm Gap lẫn Jitter).
2. **`Timeframe` (`#[repr(u8)]`, `PartialOrd/Ord`, `COUNT = 19`, Custom Serde):** Chấp nhận cả `"15m"` lẫn `"T15m"` khi `Deserialize` (tương thích ngược 100% SQLite cũ), `Serialize` chuẩn về `"15m"`.
3. **`GlobalCache` (`[OnceLock<Arc<ResampledEntry>>; Timeframe::COUNT]` Lock-Free + Lazy On-Demand):** Gộp `ohlcv + lookup` vào `ResampledEntry`; loại bỏ hoàn toàn cơ chế khai báo tay `available_timeframes`, `HELIOS_REQUIRED_TIMEFRAMES`, `precompute_mtf_data`, `DIAGNOSTIC_LOCK`.
4. **`InitContext` (An toàn đa đầu ra + Zero Cache Poisoning):** Dùng 1 quy tắc vật lý thống nhất với `raw_data.base_bar_ns`; khi `tf < base_tf` tuyệt đối **không** ghi kết quả hỏng vào `moka` cache và trả đủ số vector đầu ra tránh panic OOB.
5. **Làm sạch ranh giới 3 crate (A3–A4):**
   - `ferro_trade`: Pure math/data/resample + sửa `DnaMappableMacro` (`dna_signature` băm cả `subset`, bỏ `FromStr` hot loop) + gỡ `polars`.
   - `helios`: Đọc `ctx.raw_data.base_bar_ns`, gom 1 helper quy đổi ATR dùng `to_seconds()`, gỡ `polars` khỏi `helios/Cargo.toml`.
   - `bot_engine`: Tạo `RawDataCache` trực tiếp từ `&[Candle]`, bổ sung check `has_infeasible_indicator` ở `evaluate_live_tick`, đổi `ProspectorRunner` tính cửa sổ theo thời gian thực thay vì hardcode `1m`.

# 🔴 Nhóm 1: Macro DNA, `GlobalCache` & `InitContext` (Chạy Ở MỌI Cá Thể GA)

> **Working Note:** Các điểm nghẽn ở tầng này thực thi **ở mỗi lần đánh giá cá thể GA**, ngay cả khi `GlobalCache` đạt 100% Cache Hit.

---

## 1. Đọc Enum, Cấp Phát `String` & Chia Float Trong `update_from_dna()`
- **Vị trí:** [`ferro_trade/ferro_trade_derive/src/lib.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/ferro_trade_derive/src/lib.rs#L150-L308)
- **Vấn đề trong mã nguồn:**
  - **Parse/Duyệt Enum lặp lại (`L222-238`):** Trong `update_from_dna()`, các trường Enum có `options`/`subset` gọi `<#field_ty as std::str::FromStr>::from_str(LABELS[idx])` ở mọi cá thể GA; các trường Enum không filter gọi `strum::IntoEnumIterator::iter()` rồi duyệt `iter.nth(idx)` ở mọi lần nạp.
  - **Cấp phát `String` (`L214-221`):** Với trường `String`, lệnh `self.#field_ident = OPTIONS[idx].to_string();` cấp phát mới và giải phóng `String` cũ trên Heap mỗi lần đánh giá cá thể.
  - **Phép chia runtime & Bounds-Check rời rạc (`L194, L204, L298`):**
    - `((raw - min) / step).round()` thực hiện phép chia dấu phẩy động (`divsd`) ở runtime thay vì nhân hằng số biên dịch tĩnh `INV_STEP = 1.0 / #m_step`.
    - Mỗi gene index `dna[offset]` riêng lẻ (và `&dna[offset..]` cho struct lồng nhau tại `L154`) không có check `dna.len() >= Self::DNA_WIDTH` ở đầu hàm, sinh nhánh kiểm tra biên lặp lại; kết hợp `#[inline(always)]` (`L298`) làm phình kích thước mã và tăng áp lực instruction cache.
  - *(Đường Cold)* `parameter_defs()` (`L160-165, L252-287, L304-308`) cấp phát `Vec::new()` rời rạc từng cấp và chạy `format!("{}.{}", ...)` ở mỗi node lồng nhau.
- **Hướng xử lý dự kiến:**
  - Cache sẵn danh sách Enum đã parse một lần bằng `std::sync::OnceLock` (hoặc `VariantArray::VARIANTS`), biến bước nạp thành đọc mảng tĩnh $O(1)$.
  - Với trường `String`: dùng `self.#field_ident.clear(); self.#field_ident.push_str(OPTIONS[idx]);`.
  - Precompute `const INV_STEP: f64 = 1.0 / #m_step;`, kiểm tra `assert!(dna.len() >= Self::DNA_WIDTH)` (hoặc slice) ở đầu hàm khi không có override `#[dna(index)]`, cân nhắc `#[inline]` thay `#[inline(always)]` cho struct lớn.

---

## 2. Clone `IndicatorResult` Trên Mọi Cache Hit, `SipHash` & Thiếu Coalescing Khi Miss
- **Vị trí:** [`ferro_trade/src/data/global_cache.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/global_cache.rs#L12-L19), [`L115-175`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/global_cache.rs#L115-L175)
- **Vấn đề trong mã nguồn:**
  - **Bọc giá trị sai lớp (`L115, L156-175`):** `indicators: Cache<CacheKey, IndicatorResult>` lưu thẳng struct `IndicatorResult` thay vì `Arc<IndicatorResult>`. Vì `moka::sync::Cache::get` clone value khi trả ra, **mọi Cache Hit** đều phải cấp phát mới `raw_values: Vec<Arc<Vec<f64>>>` (`L15`) và thực hiện $K$ cặp tăng/giảm atomic refcount cho từng đầu ra (cả khi ghi ở `L169` cũng `result.clone()`). Ngoài ra `raw_values` dùng `Vec` thay vì `SmallVec<[Arc<Vec<f64>>; 4]>` dù `warmup_counts` (`L18`) đã dùng `SmallVec`.
  - **Dùng SipHash-1-3 (`L121-123`):** `Cache::builder().max_capacity(...)` dùng hasher mặc định của `moka` (SipHash) để băm `CacheKey` thay vì `ahash::RandomState`.
  - **Thundering Herd ở Thế hệ 0 (`L161-170`):** `get_or_compute` kiểm tra `get(&key)` rồi chạy `init()` hoàn toàn bên ngoài lock. Khi nhiều luồng Rayon cùng gặp Cache Miss trên cùng một chỉ báo dùng chung ở thế hệ 0, toàn bộ luồng tính lặp lại cùng một chỉ báo $O(N)$ song song.
- **Hướng xử lý dự kiến:**
  - Chuyển sang `Cache<CacheKey, Arc<IndicatorResult>>`, cấu hình `.build_with_hasher(ahash::RandomState::new())`.
  - Sử dụng `get_with` / coalescing theo từng key cho pha Cache Miss để 1 luồng tính, các luồng trùng key dùng chung kết quả.

---

## 3. Tranh Chấp `RwLock<AHashMap<Timeframe, ...>>` Cho Enum 19 Phần Tử
- **Vị trí:** [`ferro_trade/src/data/global_cache.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/global_cache.rs#L108-L150), [`timeframe.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/timeframe.rs#L9-L29)
- **Vấn đề trong mã nguồn:**
  - `Timeframe` chỉ có đúng 19 biến thể, nhưng `resampled_ohlcv` và `lookup_tables` dùng `parking_lot::RwLock<AHashMap<Timeframe, Arc<...>>>`. Mỗi lần khởi tạo chỉ báo MTF trong `InitContext` đều phải khóa/mở read-lock `RwLock` (tăng giảm biến đếm atomic dùng chung, gây cache-line bouncing giữa các luồng Rayon) và tra bảng băm `AHashMap`.
- **Hướng xử lý dự kiến:**
  - Gắn `#[repr(u8)]` cho `Timeframe` và thay hai `RwLock<AHashMap>` bằng mảng tĩnh `[std::sync::OnceLock<Arc<...>>; 19]` (hoặc struct cố định khởi tạo lúc build) truy xuất $O(1)$ không cần lock, không hash. *(Ghi chú: Cần kiểm tra phương thức `GlobalCache::clear()` xem có cần xóa cả MTF cache không — nếu giữ `clear()`, có thể dùng `Box<[OnceLock<...>; 19]>` hoặc swap, hoặc `ArcSwap`/`OnceLock` reset).*

---

## 4. `add_raw_cached` Vẫn Quét Lại `NaN` Đầu Mảng Khi Cache Hit
- **Vị trí:** [`ferro_trade/src/backtest/manager.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/manager.rs#L65-L77), [`L105-146`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/manager.rs#L105-L146)
- **Vấn đề trong mã nguồn:**
  - `IndicatorManager::add_raw_cached` đã gọi `cache.get_or_compute` và nhận `IndicatorResult` vốn đã có `warmup_counts`, nhưng tại `L143` lại gọi `self.register_indicator(arc_vec.clone(), name.to_string(), warmup)` thay vì `register_indicator_with_warmup`.
  - Kết quả: trên **mọi Cache Hit**, hàm vẫn chạy vòng lặp `for &val in arc_vec.iter()` kiểm tra `val.is_nan()` từ đầu mảng (có thể tới hàng chục nghìn phần tử nếu chỉ báo hỏng) và luôn cấp phát `name.to_string()`.
  - Tương tự, `add_raw` (`L149-163`) luôn gọi `format!("indicator_{}", id)` và `register_indicator`.
- **Hướng xử lý dự kiến:**
  - Gọi `self.register_indicator_with_warmup(arc_vec.clone(), name_if_infeasible, warmup, result.warmup_counts[0])` ngay trong `add_raw_cached` (chỉ tạo `String` khi `actual_warmup >= arc_vec.len()`).

---

## 5. Cấp Phát `Vec`, `Clone` & Đẩy `IndicatorManager` Thừa Ở `InitContext`
- **Vị trí:** [`ferro_trade/src/backtest/context.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L60-L193)
- **Vấn đề trong mã nguồn:**
  - `add_indicator_mtf` (`L69`) và `add_indicator_mtf_typed` (`L81`) đều đi vòng qua `add_multi_indicator_mtf*`: cấp phát `outputs: Vec<Arc<Vec<f64>>>` (`L172`) chỉ để lấy `[0].clone()` rồi drop `Vec`.
  - `add_multi_indicator_mtf` (`L95-98`) luôn cấp phát `String` (`indicator_names[0].to_string()`) và `Vec<OrderedFloat<f64>>` ngay cả khi Cache Hit.
  - `add_multi_indicator_mtf_typed` (`L114-115`) phân tích chuỗi `DataColumn::from(&str)` mỗi lần gọi và gọi `indicator_type.clone()` sớm cho `CacheKey` trước khi cần chuỗi debug ở nhánh lỗi `L179-181`.
  - `IndicatorManager::indicators_fast` và `indicator_names` (`manager.rs:55-56, 99-100`) khởi tạo với capacity `0`, bị resize nhiều lần trong `init()` (và lưu hàng chục `String::new()` rỗng dù chiến lược chỉ đọc trực tiếp `Arc<Vec<f64>>`, không dùng `IndicatorHandle`).
- **Hướng xử lý dự kiến:**
  - Tách đường 1-output (`add_indicator_mtf_typed`) & fixed-arity (2/3 outputs) trả về `Arc` / tuple trực tiếp không cấp phát `outputs: Vec`.
  - Truyền `&[DataColumn]` tĩnh từ `factory/bulk.rs` thay vì `&[&str]` để bỏ string `match`; move `indicator_type` vào `CacheKey`.
  - Khởi tạo trước capacity hoặc bổ sung nhánh không push vào `IndicatorManager` nếu chỉ cần check warmup + cache `Arc`.

---

## 6. `CacheKey` Cồng Kềnh & Tách Key Vô Ích Ở `stoch`
- **Vị trí:** [`ferro_trade/src/indicators/identifier.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/identifier.rs#L10-L34), [`L115-166`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/identifier.rs#L115-L166), [`factory/bulk.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/factory/bulk.rs#L309-L322)
- **Vấn đề trong mã nguồn:**
  - `DataColumn::Indicator(String)` (`L19`) khiến enum `DataColumn` mất `Copy` (phải có drop glue và clone cho `SmallVec<[DataColumn; 4]>`), đồng thời `IndicatorType::Custom` nhúng `String` + `Vec<OrderedFloat<f64>>` trực tiếp trong enum nên phình kích thước mọi giá trị `CacheKey` được truyền/hash.
  - `BulkIndicatorFactory::stoch` truyền `zone: OrderedFloat(zone)` vào `IndicatorType::Stoch` (`L312`), dù `stochastic_oscillator` chỉ trả về `(K, D)` và bỏ toàn bộ tín hiệu zone/cross $\rightarrow$ hai cảm biến khác `zone` (VD: Trend vs Range) bị Cache Miss giả tạo và tính lặp lại.
- **Hướng xử lý dự kiến:**
  - Gỡ `zone` khỏi `IndicatorType::Stoch`, `BulkIndicatorFactory::stoch`, và `stochastic_oscillator` (cập nhật 2 caller ở `helios/src/sensors/mod.rs` hoặc làm wrapper tạm).
  - Bọc `Box` cho `IndicatorType::Custom(...)` và dùng `Arc<str>` (hoặc tách base column mask) cho `DataColumn::Indicator` để thu nhỏ `CacheKey`.

---

## 7. Nhánh Hủy Sớm `InfeasibleIndicator` Vẫn Điền Đầy Mảng & Chạy Full `compute_stats`
- **Vị trí:** [`ferro_trade/src/backtest/engine.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L218-L294)
- **Vấn đề trong mã nguồn:**
  - Trước khi biết chỉ báo có hợp lệ hay tràn warmup không (`L245-254`), `engine.rs:218` đã gọi `Broker::new(...)` (cấp phát & zero-fill `equity_curve: vec![0.0; full_len]`).
  - Khi bị loại ở bar `0` (`0` lệnh), dòng `278` gọi `broker.equity_curve.fill(self.initial_cash)` (ghi đè thêm một lượt `full_len`) rồi dòng `288` gọi `compute_stats(&stats_input, &[], Some(self.stats_mask))` chạy qua toàn bộ `full_len` bar (Drawdown, Daily Resample, Benchmark nếu bật trong `stats_mask`).
- **Hướng xử lý dự kiến:**
  - Dựng `PackedStats` trả ngay ở nhánh Infeasible trong $O(1)$ (không `.fill()` mảng, không quét `compute_stats`); cân nhắc chỉ khởi tạo `Broker` (hoặc cấp phát `equity_curve`) sau khi qua chốt chặn Infeasible.

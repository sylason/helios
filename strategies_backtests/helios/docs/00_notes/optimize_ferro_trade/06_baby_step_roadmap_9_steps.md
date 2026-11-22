# 🪜 Lộ Trình Tối Ưu Hóa Toàn Diện: Chia Thành 9 Baby Steps Nền Tảng (+ Step 0 & Step 10..12)

> **Working Note (Đã đồng bộ với [`ROADMAP_AND_PROGRESS.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/ROADMAP_AND_PROGRESS.md) và [`07_advanced_architecture_and_crates.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md)):** Thứ tự này được thiết kế để **tách phần Độc lập khỏi phần Đan xen**, bắt đầu từ **Step 0 (Đo Baseline Benchmark, Flamegraph & Cache Hit/Miss)**, xử lý từ rủi ro thấp $\rightarrow$ rủi ro cao qua **Steps 1–9**, và nâng cấp kiến trúc sâu ở **Steps 10–12**.

---

## 📋 Bảng Tổng Hợp 9 Baby Steps

| Step | Tên Gói Công Việc | Phạm Vi File | Độ Rủi Ro | Mức Tăng Tốc / Tiết Kiệm |
| :---: | :--- | :--- | :---: | :--- |
| **Step 1** | **Hạ Tầng Build, `mimalloc` & Fast-Abort** | [Cargo.toml](file:///e:/Projects/Automations/trading_backtest/ferro_trade/Cargo.toml), `.cargo/config.toml` gốc, [engine.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L254-L294), [logger.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/logger.rs), [notification.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/notification.rs) | 🟢 Rất thấp | Mở AVX2/FMA xuyên crate, giảm nghẽn Heap đa luồng Windows, bỏ `compute_stats` ở cá thể Infeasible |
| **Step 2** | **Tối Ưu `DnaMappableMacro`** | [ferro_trade_derive/src/lib.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/ferro_trade_derive/src/lib.rs) | 🟢 Thấp | 0 parse Enum/alloc `String`, nhân `INV_STEP` thay vì chia, giảm phình I-cache ở mọi cá thể GA |
| **Step 3** | **Khóa Đứt Cổ Chai `GlobalCache` & `Manager`** | [global_cache.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/global_cache.rs), [manager.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/manager.rs), [context.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs), [backtest/utils.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/utils.rs) | 🟡 Trung bình | **Ăn ngay trên Cache Hit:** `Arc<IndicatorResult>` + `AHash` + `[OnceLock; 19]`, hết quét `NaN` ở `add_raw_cached`, gộp map MTF |
| **Step 4** | **Dọn `Stats Engine` (Giữ Nguyên API `PackedStats`)** | [stats/core.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs), [stats/types.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/types.rs), [stats/math.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/math.rs) | 🟢 Thấp | Bỏ quét kép Stage 3 + đọc thừa `equity_curve`, tách `CAGR`/`ALPHA`/`EXPOSURE`, bỏ chia từng nến ở Drawdown & `pl_pct` |
| **Step 5** | **Nạp CSV & Bật `fast_resample_ohlcv`** | [data.rs (`load_data`)](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data.rs#L15-L50), [data/cache.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/cache.rs), [utils/resample.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs), [builder.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/builder.rs) | 🟢 Thấp | Bỏ Polars khỏi MTF resampling (tăng tốc khởi tạo 10x+), bỏ đọc CSV thành `String` 2 lượt |
| **Step 6** | **Vòng Lặp `Engine` Ngoài `Broker`** | [engine.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L190-L439), [early_termination.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/early_termination.rs), [context.rs (`TickContext`)](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L248-L295) | 🟡 Trung bình | Bỏ tính `HWM/DD/closed_trades` khi không bật `EarlyTermination`, truyền `&mut actions_buffer`, cache `candle_interval_ms`, tinh gọn `position()` |
| **Step 7** | **`Broker` Phí, `DataView`, `tag` & Đóng Lệnh** | [broker.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs), [trade.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/trade.rs), [data.rs (`DataView`)](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data.rs#L53-L225), [risk.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/strategies/handlers/risk.rs) | 🟡 Trung bình | Bỏ `Box<dyn Fn>`, bỏ `AtomicUsize` & double-`Arc` ở đường đọc giá, bỏ `get_datetime_at` & `tag.clone()`, sửa SL/TP tại chỗ |
| **Step 8** | **Tái Cấu Trúc SL/TP Nội Sinh Trong `Trade` & `Order`** | [broker.rs (`process_orders`)](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L376-L605), [order.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/order.rs), [trade.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/trade.rs) | 🔴 Cao | Dứt điểm chi phí tháo/lắp `Order` SL/TP mỗi nến & đệ quy `process_orders()`, thu gọn `Option` trên `Order`/`Trade` |
| **Step 9** | **Tối Ưu Sâu `Indicators` (`O(N)` & 0 Buffer Nháp)** | [calculate/bulk.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs), [factory/bulk.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/factory/bulk.rs), [identifier.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/identifier.rs) | 🟢–🟡 Theo nhóm | `z_score` & `wma` về $O(N)$; cắt mảng nháp ở `mfi`, `bbands`, `kama_slope`, `chaos_ratio`, `adx`, `rsi`, `macd`; gỡ `yata` & bỏ `zone` ở `stoch` |

---

## 🔍 Chi Tiết Ranh Giới & Thứ Tự Bên Trong Các Bước Quan Trọng

### 1. Tại sao Step 1–4 đi trước Step 6–8?
- **Step 1–4 không đụng vào logic khớp lệnh của `Broker`**, nên rủi ro sai lệch hành vi cực thấp mà đã tăng tốc rõ rệt ngay cho vòng lặp GA (đặc biệt qua **Step 2 + Step 3 + Step 4**).
- **Lưu ý riêng cho Step 1 (`mimalloc`):** Không đặt `#[global_allocator]` vào `lib.rs` theo kiểu mặc định gây đụng độ nếu crate downstream (`trading_bot`) tự định nghĩa allocator; chỉ kích hoạt cho các binary/example chạy GA và đồng bộ `.cargo/config.toml` lên workspace gốc.

### 2. Tại sao `Engine` & `Broker` tách thành 3 Step (6 $\rightarrow$ 7 $\rightarrow$ 8)?
Đây là cụm đan xen nhiều nhất. Gộp 1 lần rất dễ làm sai lệch vị thế hoặc thứ tự đóng lệnh:
- **Step 6:** Chỉ dọn quanh vòng lặp ở `engine.rs` (cô lập khỏi ruột `Broker`).
- **Step 7:** Đổi cách tính phí (`f64` thay `Box<dyn Fn>`), bỏ `Atomic` ở đường đọc giá `DataView`, lưu timestamp `i64` thô trong `Trade`, và sửa SL/TP tại chỗ — **chưa thay đổi cấu trúc hàng đợi lệnh**.
- **Step 8 (bước khó nhất):** Mới chạm vào `process_orders()` để không còn tạo/đảo struct `Order` SL/TP qua lại ở từng thanh nến khi có vị thế mở.

### 3. Cảnh báo riêng về 2 điểm đụng API ngoài `ferro_trade` (cần chốt khi tới bước)
1. **Ở Step 9 (`stoch` bỏ `zone` trong `CacheKey`):** Cần cập nhật 2 chỗ gọi `ctx.stoch(...)` trong `strategies_backtests/helios/src/sensors/mod.rs` (hoặc giữ hàm wrapper tương thích tạm nhận `zone` rồi bỏ dần).
2. **Điểm phóng đại RAM MTF (mảng dài `base_len` thay vì mảng ngắn):**
   - Nếu chỉ tối ưu nội bộ ở **Step 3** (ánh xạ RLE 1 pass) thì **không vỡ bất kỳ API ngoài nào**.
   - Nếu muốn **bỏ hẳn việc bung mảng 43.200 phần tử** (đọc gián tiếp qua `lookup_table` trong `Strategy::next`), việc đó đụng toàn bộ strategy (`helios`) nên tách thành **Step 10 nâng cao (tùy chọn)** để bàn kỹ trước khi quyết định.

### 4. Chia nhỏ Step 9 (`calculate/bulk.rs`) thành 3 đợt khi triển khai
- **Đợt 9a:** Đưa `z_score` và `wma` từ $O(N \times P)$ về $O(N)$ (tác động mạnh nhất khi GA quét chu kỳ).
- **Đợt 9b:** Cắt mảng nháp cỡ `len` ở các chỉ báo chiến lược dùng thường xuyên (`mfi`, `bbands`, `kama_slope`, `chaos_ratio`, `adx`, `rsi`, `macd`).
- **Đợt 9c:** Thay `yata` ở `sma`, `vwma`, `linreg_*`, `stochastic_oscillator`, `keltner_channel`, `cmo`, `cmf` + lưu `(usize, f64)` trong deque `dow_structure_channel` + bỏ `zone` ở `stoch`.

---

## ❓ Các Câu Hỏi Mở Cần Thảo Luận Trước Khi Vào Từng Step
*(Sẽ sử dụng `/plan` + `/helios-debate` / `/helios-audit` tương ứng ở từng bước)*
1. **Step 1:** Có đặt `#[global_allocator]` `mimalloc` tại các binary/example hay tạo feature rõ ràng cho `trading_bot` & `helios`? Có muốn gỡ hẳn `timezones` hay các feature phụ của `polars` không?
2. **Step 4:** Có giữ nguyên hoàn toàn `PackedStats` 256B hay bổ sung thêm struct siêu gọn (`GaStats`) cho riêng vòng chạy GA?
3. **Step 6 (`run_with_dna`):** Có muốn thêm `fn from_dna(dna: &[f64]) -> Self` (hoặc `Default`) lên trait `Strategy` để bỏ hẳn `S::new(&Default::default())` không?
4. **Step 10 (Tùy chọn):** Có cần chuyển MTF indicator sang đọc gián tiếp qua `lookup_table` ở `helios` hay giữ nguyên cơ chế trải phẳng 1m (chỉ tối ưu bước map RLE ở Step 3)?

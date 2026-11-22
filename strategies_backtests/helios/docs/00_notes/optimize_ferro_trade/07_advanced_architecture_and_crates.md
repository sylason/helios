# 🏗️ 07. Đề Xuất Kiến Trúc Nâng Cao, Giải Phẫu Native-TF & Hệ Sinh Thái Thư Viện Tốc Độ Cao

> **Trạng thái:** Working Notes (Cập nhật theo thảo luận mới nhất: Giữ nguyên Phần 3 & 4, làm rõ `BacktestWorkspace`, chứng minh tính chính xác 100% của `Native-TF` `MtfSeries` với DNA Timeframe ngẫu nhiên, và thiết kế Bộ Đếm Hit/Miss cho `GlobalCache`).

---

## 🎯 1. `BacktestWorkspace`: Tái Sử Dụng Vùng Nhớ RAM Trong Nội Bộ 1 Phiên Tối Ưu Của 1 Asset

### 1.1. Bối cảnh vận hành thực tế của hệ thống
- Mỗi Asset (và mỗi sàn giao dịch) chạy độc lập 100%, không dùng chung dữ liệu.
- Dữ liệu nến 1m chỉ giữ cửa sổ trượt ~30–31 ngày gần nhất ($N \approx 43,200$ nến 1m); dữ liệu cũ hơn 31 ngày được dọn dẹp liên tục.
- Cứ mỗi 4h hoặc 12h, một Asset sẽ chạy 1 phiên GA Optimizer để tìm DNA thích nghi mới: đánh giá khoảng **15,000 – 25,000 cá thể DNA** trên **cùng một tập 43,200 nến 1m** của chính Asset đó.

### 1.2. Điểm nghẽn hiện tại: "Xin RAM hệ điều hành rồi vứt bỏ 20,000 lần"
Trong [engine.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L170-L433) và [broker.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L48-L77):
- Mỗi lần chạy `run_with_dna()` cho 1 cá thể DNA, hệ thống gọi `malloc` để xin mới hàng loạt mảng:
  - `Broker::equity_curve`: `Vec::with_capacity(43_200)` (~345 KB).
  - `Broker::orders`, `trades`, `closed_trades`, `active_trades_scratch`, `filled_orders_scratch`, `orders_to_cancel`.
  - `IndicatorManager::series`, `actions_buffer`.
  - Các mảng tạm trong `calculate_stats` (`dd_pct_vec`, `returns`, `peaks`, `dd_durations`).
- Khi cá thể đó chạy xong (sau ~1–2 ms), toàn bộ các `Vec` này bị `drop()` trả về cho OS. Ngay micro-giây tiếp theo, cá thể thứ 2 lại xin cấp phát lại đúng các mảng kích thước y hệt!
- Nhân với 20,000 cá thể / phiên GA = **hàng trăm ngàn lần `malloc/free` và hàng Gigabyte vùng nhớ cấp phát thừa**, gây hiện tượng **Page Faults & TLB Shootdown** giữa các luồng Rayon.

### 1.3. Giải pháp `BacktestWorkspace` (Thread-Local Scratchpad trong 1 phiên GA)
- Không lưu dữ liệu giữa các Asset và không giữ dữ liệu quá 31 ngày.
- Khi 1 Asset bắt đầu phiên GA (20,000 cá thể trên 16 luồng CPU): mỗi luồng Rayon khởi tạo **1 `BacktestWorkspace` duy nhất** (tổng cộng 16 workspace trên RAM, chỉ tốn vài MB).
- Sang cá thể tiếp theo trên cùng luồng đó, ta chỉ gọi `.clear()` (đặt `len = 0` trong 1 chu kỳ xung nhịp CPU, giữ nguyên vùng nhớ `capacity` ấm sẵn trong L2/L3 Cache).
- Khi phiên GA kết thúc sau 15–30 giây, 16 `BacktestWorkspace` tự động hủy sạch 100% RAM.

---

## 📈 2. `OnlineStats` (Welford & Streaming Drawdown): Khử Mảng `equity_curve` 43,200 Phần Tử Khi Chạy GA

- **Hiện trạng:** Mọi cá thể GA đều ghi `self.equity_curve.push(current_equity)` tại mỗi thanh nến ([broker.rs:285](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L285)), sau đó `stats/core.rs` phải duyệt lại mảng 43,200 phần tử này 5–7 vòng nữa để tìm Peak, Max Drawdown, Return, Volatility, Sharpe, Sortino.
- **Giải pháp `OnlineStats`:**
  - Khi chạy GA (`need_full_equity_curve = false`), ta tính trực tiếp các đại lượng thống kê **ngay trong lúc nến đóng `i` bước tiến** bằng 6 thanh ghi `f64` nằm gọn trong CPU Register (`peak_equity`, `max_dd_pct`, `current_dd_bars`, `max_dd_bars`, `welford_mean`, `welford_m2`, `downside_m2`).
  - Chỉ khi chạy **Single Diagnostic Backtest** hoặc hiển thị biểu đồ lên Desktop UI (`need_full_equity_curve = true`), ta mới ghi mảng `equity_curve`.
  - **Tác động:** Tiết kiệm 345 KB RAM/cá thể và xóa sổ 80% thời gian chạy của `stats/core.rs`.

---

## ⚡ 3. Chế Độ Vị Thế Đơn (`SinglePosition` Fast-Path Khi `!hedging`) — GIỮ NGUYÊN & BẢO VỆ LOGIC 1:1

### 3.1. Tại sao đây là mỏ vàng hiệu năng cho Helios V3?
- Helios V3 và Binance Futures One-Way Mode luôn vận hành với `hedging = false` và `exclusive_orders = true` — tức tại mọi thời điểm chỉ có **tối đa 1 vị thế mở (`0` hoặc `1` `ActiveTrade`)**.
- Thế nhưng hiện tại `Broker` dùng chung cấu trúc `Vec<Trade>` tổng quát cho mọi chế độ:
  - Mỗi thanh nến phải clone `active_trades_scratch`, duyệt `Vec`, tìm index bằng `iter().position(|t| t.id == id)` ($O(N)$), xóa bằng `Vec::remove(pos)`, và `orders.retain(...)`.

### 3.2. Thiết kế `PositionStorage` & `BracketOrders` chống xung đột logic
Để không làm gãy bất kỳ edge case nào của `backtesting.py` (như Partial Close hay Reversal Order):
```rust
pub enum PositionStorage {
    /// Fast-path O(1) khi hedging == false && exclusive_orders == true
    Single(Option<Trade>),
    /// General-path giữ nguyên 100% logic cũ khi hedging == true hoặc partial split
    Multi(Vec<Trade>),
}
```
- **Chốt chặn an toàn (Safety Invariant):**
  1. Nếu `hedging == false && exclusive_orders == true`, mọi thao tác kiểm tra có vị thế hay không, cập nhật `highest_favorable_price`, kiểm tra SL/TP gắn kèm lệnh đó chỉ truy cập trực tiếp vào ô nhớ `Option<Trade>` ($O(1)$, không vòng lặp, không `active_trades_scratch`).
  2. Nếu có lệnh `Partial Close` (`0 < size.abs() < trade.size.abs()`), `Single(Some(trade))` chỉ trừ trực tiếp `trade.size` tại chỗ và đẩy bản ghi phần đã đóng vào `closed_trades` — không cần tìm kiếm ID trong mảng.
  3. Toàn bộ 14/14 bộ Integration Parity Tests của `ferro_trade` sẽ được dùng làm lưới bảo vệ (Verification Gate) để chứng minh kết quả khớp 1:1.

---

## 🧱 4. Tách `ActiveTrade` (Hot 48 Bytes) vs `ClosedTrade` & Gộp `OhlcBar` (AoS Cache-Locality) — GIỮ NGUYÊN

### 4.1. Tách `ActiveTrade` (Hot) và `ClosedTrade` (Cold)
- **Vấn đề:** Struct `Trade` hiện tại ([trade.rs:7-32](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/trade.rs#L7-L32)) nặng **~160 bytes** vì gánh cả những trường chỉ dùng sau khi lệnh đã đóng (`exit_bar`, `exit_price`, `exit_time: Option<NaiveDateTime>`, `tag: Option<String>`, `commission`) lẫn trường chỉ dùng khi lệnh đang mở (`policy`, `sl_order_id`, `tp_order_id`, `highest_favorable_price`).
- **Giải pháp:**
  - `ActiveTrade` (Hot struct trong vòng lặp khớp lệnh): Chỉ giữ đúng các trường数値 `f64`/`usize` cần thiết mỗi thanh nến (`id`, `size`, `entry_price`, `entry_bar`, `sl_price`, `tp_price`, `highest_favorable_price`, `tag_id`). Kích thước giảm từ **160 bytes xuống ≤ 64 bytes** (vừa khít 1 CPU Cache Line!).
  - Chỉ khi lệnh đóng (`close_trade`), ta mới chuyển nó thành `ClosedTrade` đầy đủ thông tin để phục vụ thống kê & báo cáo.

### 4.2. Gộp `OhlcBar` Liên Tiếp (Array-of-Structs cho Hot Loop)
- **Vấn đề:** Trong vòng lặp khớp lệnh `for i in start..len`, `Broker` đọc đồng thời `open[i]`, `high[i]`, `low[i]`, `close[i]` từ 4 `Vec<f64>` nằm ở 4 địa chỉ bộ nhớ xa nhau (4 Cache Lines khác nhau).
- **Giải pháp:**
  - Giữ nguyên 4 mảng rời `open, high, low, close: Arc<Vec<f64>>` (Structure-of-Arrays) cho tầng **Indicators Calculation** (vì chỉ báo chạy SIMD dọc theo 1 mảng như `close`).
  - Trong `RawDataCache`, tiền tính toán thêm 1 mảng duy nhất `bars: Arc<Vec<OhlcBar>>` (với `#[repr(C, align(32))] struct OhlcBar { open: f64, high: f64, low: f64, close: f64 }` đúng **32 bytes = nửa Cache Line**).
  - Vòng lặp `Broker::next(i)` chỉ cần **1 lần đọc Cache Line duy nhất** (`let bar = raw_data.bars[i];`) là có đủ cả 4 giá `Open, High, Low, Close` trong thanh ghi CPU!

---

## 🔬 5. Đọc Chỉ Báo MTF Theo `Native-TF` (`MtfSeries`): Chứng Minh Chính Xác 100% & Giải Quyết Bài Toán DNA Timeframe Ngẫu Nhiên

Bạn đã đặt 2 câu hỏi cực kỳ sắc bén về đề xuất `Native-TF`:
1. *"Nó có giữ tính chính xác 100% như cách forward-fill ra mảng 43,200 phần tử hiện tại không?"*
2. *"Mỗi indicator có gen DNA timeframe khác nhau được chọn ngẫu nhiên bởi GA optimizer, làm sao giám sát mà không làm phức tạp code chiến thuật?"*

Dưới đây là câu trả lời và chứng minh toán học chi tiết:

### 5.1. Hiện tại `ferro_trade` đang tính và forward-fill chỉ báo MTF như thế nào?
Hãy xem code thật tại [context.rs:146-210](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L146-L210):
1. Khi chiến thuật gọi `ctx.indicator_tf(tf, IndicatorId::Ema(20))`:
   - **Bước A:** `ferro_trade` lấy bảng nến đã resample của khung `tf` (ví dụ khung `4h` chỉ có **$M = 180$ cây nến** cho 30 ngày) và tính chỉ báo EMA(20) **trên đúng 180 cây nến 4h đó** (`calculate_from_cache(&resampled_entry.cache)` -> tạo ra mảng `raw_values` dài **180 phần tử**).
   - *Lưu ý cực kỳ quan trọng:* Chỉ báo **KHÔNG** được tính trên mảng đã forward-fill 43,200 phần tử (vì nếu tính EMA(20) trên mảng 43,200 phần tử lặp giá thì nó thành EMA của 20 phút chứ không phải 20 cây nến 4h!).
   - **Bước B:** Sau khi có mảng kết quả `raw_values` dài $M = 180$ phần tử, [context.rs:180-191](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L180-L191) chạy vòng lặp dàn trải (forward-fill) mảng 180 phần tử đó ra mảng `aligned` dài $N = 43,200$ phần tử nhờ bảng ánh xạ `resampled_entry.lookup` (dài 43,200 phần tử):
     ```rust
     // Code hiện tại tại ferro_trade/src/backtest/context.rs:180-191
     let mut aligned = vec![f64::NAN; base_len]; // base_len = 43,200 (345 KB!)
     for (i, &target_idx) in resampled_entry.lookup.iter().enumerate() {
         if target_idx != usize::MAX {
             if let Some(&val) = raw_values.get(target_idx) {
                 aligned[i] = val;
             }
         }
     }
     ```

### 5.2. Chứng minh Toán học: `Native-TF` (`MtfSeries`) chính xác tuyệt đối 100% (Bit-for-Bit Identical)
Từ đoạn code trên tại `context.rs:180-191`, tại bất kỳ phút thứ `i` nào ($0 \le i < 43,200$), giá trị của mảng forward-fill `aligned[i]` được định nghĩa chính xác bằng đẳng thức:

$$\text{aligned}[i] \equiv \begin{cases} \text{raw\_values}\big[\text{lookup}[i]\big] & \text{nếu } \text{lookup}[i] \neq \text{usize::MAX} \\ \text{NaN} & \text{nếu } \text{lookup}[i] = \text{usize::MAX} \end{cases}$$

- Thay vì **nhân bản** 180 con số của `raw_values` ra một mảng `aligned` 43,200 con số (tốn 345 KB RAM cho **mỗi** chỉ báo trong `GlobalCache`, khiến 15 chỉ báo tốn 5.2 MB/cá thể và làm tràn L2/L3 Cache), ta lưu trực tiếp cấu trúc `MtfSeries`:
```rust
#[derive(Clone)]
pub struct MtfSeries {
    /// Mảng giá trị gốc trên khung thời gian của chỉ báo (VD: 180 phần tử cho 4h, hoặc 43,200 cho 1m)
    values: Arc<Vec<f64>>,
    /// Bảng ánh xạ từ chỉ số nến 1m (i) sang chỉ số nến HTF (lookup[i]).
    /// - Nếu chỉ báo ở khung gốc 1m: lookup = None.
    /// - Nếu chỉ báo ở khung HTF (3m..4h): lookup = Some(Arc::clone(&resampled_entry.lookup))
    ///   (Chú ý: Toàn bộ các chỉ báo cùng khung 4h DÙNG CHUNG 1 con trỏ Arc<Vec<usize>> lookup duy nhất!)
    lookup: Option<Arc<Vec<usize>>>,
}

impl MtfSeries {
    #[inline(always)]
    pub fn get(&self, base_bar_idx: usize) -> f64 {
        match &self.lookup {
            None => self.values[base_bar_idx],
            Some(lut) => {
                let target_idx = lut[base_bar_idx];
                if target_idx == usize::MAX {
                    f64::NAN
                } else {
                    self.values[target_idx]
                }
            }
        }
    }
}
```
- **Tại sao kết quả khớp 100% từng bit (Bit-exact)?**
  Vì `mtf_series.get(i)` thực hiện **đúng phép tra cứu `raw_values[lookup[i]]`** mà vòng lặp forward-fill ở `context.rs:180-191` đã làm trước đó! Không sai lệch dù chỉ 1 bit dấu phẩy động (`0.0` ULP difference).

### 5.3. Giải quyết bài toán "Mỗi Indicator có Gen DNA Timeframe ngẫu nhiên khác nhau" như thế nào?
Bạn lo lắng rất đúng: Trong Helios V3, mỗi chỉ báo có một gen DNA `Timeframe` riêng (ví dụ ở cá thể 1: `kama_tf = 15m`, `atr_tf = 1h`; sang cá thể 2: `kama_tf = 3m`, `atr_tf = 4h`). Nếu `Strategy::next()` phải tự nhớ chỉ báo nào thuộc khung thời gian nào để đổi chỉ số `i` thì code chiến thuật sẽ cực kỳ rối và dễ bug.

**Với thiết kế `MtfSeries` đóng gói bên trong `IndicatorManager`, `Strategy::next()` KHÔNG CẦN BIẾT chỉ báo thuộc Timeframe nào:**
1. Lúc `Strategy::init(&mut init_ctx)` chạy đầu mỗi cá thể:
   - DNA đã giải mã ra `self.config.kama_tf` (ví dụ `T15m`).
   - Chiến thuật gọi `init_ctx.indicator_tf(self.config.kama_tf, IndicatorId::Kama(period))` -> trả về `Handle(0)`.
   - Ngay tại khoảnh khắc đó, `init_ctx` đóng gói luôn `values` (2,880 phần tử của `15m`) kèm con trỏ `lookup` của khung `15m` vào `MtfSeries` tại vị trí `Handle(0)` trong `IndicatorManager`.
2. Lúc `Strategy::next(&mut tick_ctx)` chạy qua từng nến `i` ($0 \dots 43,199$):
   - Chiến thuật chỉ gọi đúng 1 hàm như cũ: `tick_ctx.indicator_val(self.kama_handle, i)` (luôn truyền chỉ số nến 1m `i`!).
   - Bên trong `IndicatorManager`, `self.series[handle.0].get(i)` tự động dùng `lookup` gắn sẵn của `Handle(0)` để dịch `i` sang chỉ số khung `15m`, còn `Handle(1)` tự động dùng `lookup` của khung `4h`!
- **Kết quả:**
  - Code của `HeliosStrategyV3` **không phải sửa đổi hay theo dõi Timeframe của từng chỉ báo**.
  - Dung lượng RAM của mỗi chỉ báo khung `4h` trong `GlobalCache` giảm từ **345,600 bytes xuống còn 1,440 bytes (giảm 240 lần!)**, giúp toàn bộ kho chỉ báo của cả quần thể GA nằm gọn trong L2/L3 Cache của CPU!

---

## 📊 6. Đo Đếm Cache Hit/Miss Trong `GlobalCache` & Bảng Đối Chất Thư Viện Tốc Độ Cao

### 6.1. Thiết kế Bộ Đếm Hit/Miss Không Khóa (Lock-Free Atomic Telemetry) cho `GlobalCache`
Qua kiểm tra trực tiếp mã nguồn `moka 0.12.14` trong Cargo Registry, struct `moka::sync::Cache` chỉ cung cấp `entry_count()` và `weighted_size()`, không có sẵn hàm `.stats()` đếm Hit/Miss.
Tuy nhiên, vì `GlobalCache` của ta bọc `moka::sync::Cache` trong `ferro_trade/src/data/global_cache.rs`, ta chỉ cần thêm 2 bộ đếm nguyên tử (`AtomicU64` với `Ordering::Relaxed` — chi phí chỉ ~1 nano-giây, không tạo khóa):

```rust
pub struct CacheTelemetry {
    pub indicator_hits: AtomicU64,
    pub indicator_misses: AtomicU64,
    pub custom_hits: AtomicU64,
    pub custom_misses: AtomicU64,
}
```
Trong `get_or_compute_indicator(key, compute_fn)`:
```rust
let mut is_miss = false;
let arc_val = self.indicators.get_with(key, || {
    is_miss = true;
    Arc::new(compute_fn())
});
if is_miss {
    self.telemetry.indicator_misses.fetch_add(1, Ordering::Relaxed);
} else {
    self.telemetry.indicator_hits.fetch_add(1, Ordering::Relaxed);
}
arc_val
```
- **Tại sao cách đặt `is_miss = true` bên trong closure của `get_with` lại vượt trội hơn việc gọi `.get()` rồi `.insert()`?**
  - Vì `moka::sync::Cache::get_with` là **Single-Flight Coalescing Lock**: Nếu 16 luồng Rayon cùng hỏi `EMA(20)` trên khung `15m` tại cùng một micro-giây khi cache còn trống, `get_with` đảm bảo **chỉ có 1 luồng duy nhất chạy `compute_fn()`** (`is_miss = true` -> +1 Miss), còn 15 luồng kia đợi kết quả và nhận `is_miss = false` (+15 Hits), đồng thời chỉ tốn **1 lần băm key duy nhất** thay vì 2 lần (`get` + `insert`) như code hiện tại!

### 6.2. Bảng Đối Chất Các Thư Viện Hiệu Năng Cực Cao (Crates) Cho `ferro_trade`

| Thư viện đề xuất | Thay thế cho gì? | Ưu điểm (Pros) | Khuyết điểm (Cons) | Edge Cases & Đánh giá áp dụng |
| :--- | :--- | :--- | :--- | :--- |
| **`rustc-hash` (`FxHashMap`)** *(Đang có sẵn trong `Cargo.toml`!)* | `std::collections::HashMap` (SipHash-1-3) | Nhanh gấp **3–5 lần** với key số nguyên / enum (`Timeframe`, `IndicatorKey`). Không cần cài thêm crate mới. | Không chống DoS hash flooding từ hacker bên ngoài. | Dữ liệu nội bộ 100%, dùng `FxHashMap` an toàn tuyệt đối. **Áp dụng ngay ở Step 1 & Step 6.** |
| **`quick_cache`** | `moka::sync::Cache` trong `GlobalCache` | Thiết kế Clock-PRO chuyên cho In-Memory Cache đồng bộ, có sẵn bộ đếm Hit/Miss cực nhẹ, overhead đọc thấp hơn `moka` **2–4 lần**. | Ít tính năng TTL theo thời gian thực hơn `moka`. | `GlobalCache` của ta chỉ giới hạn theo dung lượng RAM (`max_capacity`), không dùng TTL. Có thể benchmark so sánh trực tiếp với `moka::get_with`. |
| **`mimalloc`** *(Đang có sẵn trong `Cargo.toml` nhưng bị tắt mặc định!)* | OS Default Allocator (Windows Heap / glibc) | Giảm mạnh tranh chấp khóa cấp phát bộ nhớ giữa 16–32 luồng Rayon; tăng tốc **10% – 25%** cho workload nhiều `Vec`. | Tăng nhẹ dung lượng RAM giữ sẵn của tiến trình (~10–20 MB). | Bật làm `default` feature trong `ferro_trade/Cargo.toml` ở **Step 1**. |
| **`compact_str` (`CompactString`)** (hoặc ` TagId: u16` / `&'static str`) | `Option<String>` trong `Order.tag`, `Trade.tag` | Chuỗi $\le 24$ ký tự (như `"TrendPullback_Long"`) nằm 100% trên Stack (Inline SSO), **0 lần `malloc`**. | Thêm 1 dependency nhỏ nếu không dùng `u16` / `&'static str`. | Nếu `tag` trong chiến thuật là chuỗi tĩnh hoặc mã playbook, dùng `Option<CompactString>` hoặc `Option<&'static str>` xóa sạch 100% heap alloc cho tag. |
| **`pulp`** | Tự viết `std::arch::x86_64` rời rạc | Tự động sinh mã SIMD đa nền tảng (`AVX2`, `AVX-512`, `NEON`) an toàn, tự động chọn tập lệnh mạnh nhất lúc runtime. | Cần viết closure theo pattern của `pulp`. | Rất sáng giá cho **Step 7** (`stats/math.rs` và `indicators/calculate/bulk.rs`). |

---

## 🎓 7. Sổ Tay 6 Tầng Checklist Tối Ưu Hiệu Năng Chuẩn Software Engineering & Rust Idioms

Để hệ thống hóa kiến thức phát triển phần mềm hiệu năng cao (High-Performance Computing in Rust), mọi đợt tối ưu trên `ferro_trade` đều được soi chiếu qua **6 tầng Checkbox** từ Vĩ mô xuống Vi mô:

1. **Tầng 1 — Thuật Toán & Loại Bỏ Công Việc Thừa (Algorithmic & Work Elimination):**
   - [x] Độ phức tạp Big-O ($O(N^2) \to O(N) \to O(1)$).
   - [x] **Hoãn tính toán (Lazy / Deferred Evaluation):** Không tạo String hay tính Stats phức tạp nếu chưa chắc đã dùng (`format!` trong `assert_valid_param`, `TradeStats` khi cá thể bị Early Termination).
   - [x] **Trực tuyến hóa (Streaming / Online Algorithms):** Tính gộp Mean/Variance/Drawdown trong 1 vòng lặp thay vì lưu mảng lịch sử (`OnlineStats`).
   - [x] **Đường tắt chuyên biệt (Specialization / Fast-Path):** Tách trường hợp phổ biến 99% (`!hedging` -> `SinglePosition`) ra khỏi trường hợp tổng quát.
2. **Tầng 2 — Kiến Trúc Bộ Nhớ & Vòng Đời Cấp Phát (Memory Lifecycle & Zero-Allocation):**
   - [x] **Biên dịch tĩnh thay vì Phân tích chuỗi lúc chạy (Compile-Time vs Runtime Parsing):** Khử `split('|')` trong `#[derive(DnaMappable)]`.
   - [x] **Tái sử dụng vùng nhớ (Object Pool / Scratchpad Workspace):** Dùng `.clear()` thay vì `Vec::new()` + `drop()` (`BacktestWorkspace`).
   - [x] **Dữ liệu Bất biến Chia sẻ (Zero-Copy Shared Immutability):** Truyền `&Arc<Vec<f64>>` hoặc `MtfSeries` thay vì `.clone()` mảng dữ liệu (`InitContext::custom_series`).
   - [x] **Stack Allocation / Small Buffer Optimization:** Dùng `SmallVec`, `CompactString` hoặc mã số `u16` cho dữ liệu nhỏ.
3. **Tầng 3 — Cơ Học Phần Cứng CPU & Bộ Nhớ Đệm (CPU Cache Locality & Mechanical Sympathy):**
   - [x] **Data Layout (SoA vs AoS):** Dùng SoA (`Vec<f64>`) cho chỉ báo quét dọc; dùng AoS (`Vec<OhlcBar>`) cho Broker đọc ngang 4 giá trị cùng lúc.
   - [x] **Tách Dữ liệu Nóng/Lạnh (Hot/Cold Splitting):** Thu nhỏ `ActiveTrade` xuống $\le 64$ bytes (1 Cache Line).
   - [x] **Thu nhỏ Tập Làm Việc (Working-Set Compression):** Dùng `Native-TF` `MtfSeries` để giữ toàn bộ chỉ báo HTF trong L2/L3 Cache.
4. **Tầng 4 — Vi Kiến Trúc CPU: Nhánh Rẽ & Vector Hóa (Branchless, Inlining & SIMD):**
   - [x] **Khử Rẽ Nhánh Trong Vòng Lặp Nóng (Loop-Invariant Code Motion & Branch Elimination):** Đưa kiểm tra cấu hình (`log_enabled!`, `has_early_term`) ra ngoài vòng lặp 43,200 nến.
   - [x] **Static Dispatch & Inlining:** `#[inline(always)]` cho các hàm gọi triệu lần (`IndicatorManager::get_val`, `Broker::equity`).
   - [x] **Chuẩn hóa IEEE-754 & SIMD Vectorization:** Đưa key `f64` về `.to_bits()`, viết vòng lặp không phụ thuộc nhánh để LLVM tự động vector hóa `AVX2/FMA`.
5. **Tầng 5 — Đa Luồng & Chống Nghẽn Khóa (Concurrency & Lock-Free Scaling):**
   - [x] **Tránh tranh chấp Bộ cấp phát Hệ điều hành (Allocator Contention):** Dùng `mimalloc` và giảm `malloc/free` trên 16–32 luồng Rayon.
   - [x] **Hợp nhất Yêu cầu Trùng lặp (Single-Flight Cache Coalescing):** Dùng `moka::get_with` + `AtomicU64` (`Ordering::Relaxed`).
   - [x] **Tránh Đánh thức Hệ thống I/O (Zero Syscall in Hot Path):** Không gọi `SystemTime::now()` hay khóa `Mutex` logger khi đang chạy GA.
6. **Tầng 6 — Cấu Hình Trình Biên Dịch & Đo Đạc Thực Nghiệm (Compiler Pipeline & Empirical Profiling):**
   - [x] **Compiler Flags:** `lto = "fat"`, `codegen-units = 1`, `target-cpu = native`.
   - [x] **Phương pháp Khoa học Thực nghiệm (Measure First, Optimize Second):** Luôn đo **Step 0 Baseline Benchmark + Flamegraph + Cache Hit/Miss Rate** trước và sau mỗi Baby Step.

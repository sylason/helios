# 🟠 Nhóm 3: Động Cơ Thống Kê (`Stats Engine`)

> **Working Note:** Kiểm toán trực tiếp trên [`stats/core.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs), [`stats/types.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/types.rs), [`stats/math.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/math.rs) và [`broker/trade.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/trade.rs).

---

## 1. Stage 3 (`DAILY_RESAMPLE`) Quét Kép `timestamps` & Đọc Thừa 99,9% `equity_curve`
- **Vị trí:** [`stats/core.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L122-L162), [`L230-276`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L230-L276), [`L752-784`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L752-L784)
- **Vấn đề trong mã nguồn:**
  - **Quét kép `timestamps`:** `compute_stats` chạy `compute_weekend_ratio` (`L752`) duyệt toàn bộ `timestamps`, ngay sau đó `compute_daily_annualized_metrics_streaming` (`L779`) lại duyệt toàn bộ `timestamps` **lần thứ 2** với logic kiểm tra ranh giới ngày y hệt. Thậm chí khi `freq_days` rơi vào `7` / `30..=32` / `360..=366` (`L767-770`), `have_weekends` bị bỏ qua hoàn toàn dù đã quét xong cả mảng.
  - **Ô nhiễm CPU Cache từ `equity_curve[i]` (`L247`):** Trong vòng lặp `for i in 0..len`, dòng `last_equity_of_day = equity_curve[i];` đọc toàn bộ mảng `equity_curve` (345 KB – 4 MB) vào L1/L2 Cache, dù giá trị này chỉ thực sự dùng tại điểm chuyển ngày (~1/1440 trên dữ liệu 1m = **>99,9% lượt đọc bị vứt đi**), đồng thời chặn khả năng vector hóa phép so sánh `timestamps`.
  - **Fallback timestamp âm & `powf` lặp (`L243-268`):** Khi `ts < 0`, gán `day_start = i64::MAX; next_day_ts = i64::MIN` làm nhánh đổi ngày `true` ở mọi thanh nến (2 phép `idiv`/bar). Cuối hàm gọi `(sum_of_logs / total_days).exp()` rồi gọi tiếp `.powf(annual_trading_days)` và `.powf(2.0 * annual_trading_days)` (`L254, L260, L268`).
- **Hướng xử lý dự kiến:**
  - Tính `freq_days` trước; gộp phần đếm nến cuối tuần vào chung 1 lượt duyệt duy nhất của `compute_daily_annualized_metrics_streaming`.
  - Xóa `last_equity_of_day = equity_curve[i]` khỏi thân vòng lặp; chỉ đọc `equity_curve[i - 1]` ngay bên trong nhánh đổi ngày. Dùng `ann_factor = (...).exp()` và `ann_factor * ann_factor` thay cho 2 lần `powf`.

---

## 2. Phân Nhóm `StatMask` / `StageMask` Kéo Thừa Các Khối Tính Toán Nặng
- **Vị trí:** [`stats/types.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/types.rs#L109-L197), [`stats/core.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L45-L70), [`L706-810`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L706-L810)
- **Vấn đề trong mã nguồn:**
  - **`CAGR` kích hoạt nhầm toàn bộ `daily_metrics` (`types.rs:113`, `core.rs:741`):** `CAGR` nằm trong `DAILY_GROUP` và `needs_daily_metrics`, ép chạy `compute_weekend_ratio` + `compute_daily_annualized_metrics_streaming` (`ln`, Welford, `exp`, `powf`), trong khi công thức `CAGR` (`L798-808`) **chỉ cần `annual_trading_days`, `duration_secs`, `equity_final`, `initial_cash`**, hoàn toàn không dùng `daily_metrics`.
  - **`ALPHA` gắn thừa `StageMask::DAILY_RESAMPLE` (`types.rs:192`):** Thực tế `alpha` (`core.rs:854`) chỉ dùng output Stage 0 và `beta` (Stage 4).
  - **`EXPOSURE_TIME_PCT` đặt ở Stage 3 (`types.rs:114`, `core.rs:731`):** Dù thao tác trên `closed_trades`, nó bị tách khỏi vòng lặp Stage 1 (và `compute_exposure_time_pct` tự quét `closed_trades` 2 lần ở `L45` + `L56` để check `is_sorted`, kèm giữ `SmallVec<[(usize, usize); 64]>` trên stack frame của fast-path).
  - **Thiếu cờ chi tiết trong Stage 0/2/3/4:**
    - `fast_path` ở Drawdown (`L706-710`) gom `AVG_DRAWDOWN_PCT` chung với `Duration`, ép chạy logic thời gian kể cả khi chỉ cần `AVG_DRAWDOWN_PCT`.
    - `compute_daily_annualized_metrics_streaming` luôn tính đủ cả `volatility_ann_pct`, `sharpe_ratio`, `sortino_ratio` kể cả khi `GA_DEFAULT` chỉ hỏi `SHARPE_RATIO`.
    - `Stage 0` (`L476-509`) luôn chạy `infer_time_scale` + 3 phép chia timestamp + `buy_and_hold_return_pct` dù mask (`GA_CORE`, `GA_DEFAULT`) không hỏi.
    - `StatMask::default()` (`types.rs:147`) đang là `StatMask::ALL`.
- **Hướng xử lý dự kiến:** Tách `CAGR` khỏi `needs_daily_metrics`; bỏ `DAILY_RESAMPLE` khỏi `ALPHA`; gộp kiểm tra sorted + interval exposure vào Stage 1 (hoặc tách nhánh `#[cold]` cho unsorted fallback); truyền cờ chi tiết vào Stage 2 & 3.

---

## 3. Phép Chia (`divsd`, `i128`) & `ln` Lặp Lại Trong Vòng Lặp Nóng
- **Vị trí:** [`stats/core.rs:341-446`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L341-L446), [`L568-699`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L568-L699), [`L831-848`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L831-L848), [`trade.rs:119-135`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/trade.rs#L119-L135)
- **Vấn đề trong mã nguồn:**
  - **Drawdown (`L341-407`):** Cả Fast Path lẫn Full Path đều chạy phép chia `(high_water_mark - equity) / high_water_mark` ở **mọi nến dưới đỉnh**. Trong một plateau HWM không đổi, ta chỉ cần giữ `plateau_min_equity = plateau_min_equity.min(equity)` (0 phép chia/nến) và chia 1 lần khi vượt đỉnh hoặc kết thúc.
  - **Drawdown Full Path (`L377-443`):** Thực hiện chuỗi chuyển đổi vòng `duration_ns as f64 / NS_IN_DAY` $\rightarrow$ `(duration_days * NS_IN_DAY).round() as i128` rồi chia `i128` ở cuối hàm.
  - **Stage 1 (`L568-630`):** Luôn gọi cả `t.pl(None)` lẫn `t.pl_pct(None)` (**2 phép chia** trong `trade.rs:126, 132`) ở mọi trade, kể cả với `GA_DEFAULT` vốn chỉ dùng `WIN_RATE_PCT` (không cần `ret`)! Ngoài ra `need_sqn` chia Welford `/ count` mỗi lệnh, `need_duration` dùng `NaiveDateTime` + `i128`.
  - **Stage 4 Benchmark (`L832-848`):** Mỗi nến chạy `(e1 / e0).ln()`, `(m1 / m0).ln()` và 2 phép chia Welford `/ nf`, thay vì giữ `prev_ln_e`/`prev_ln_m` hoặc tách tổng log.
- **Hướng xử lý dự kiến:** Áp dụng `plateau_min_equity` ở Drawdown; giữ duration bằng `i64`; chỉ tính `pl`/`ret` khi flag cần (và dùng `pl / entry_value` 1 phép chia khi đã có `pl`); dùng `prev_ln` hoặc `inv_n` ở Stage 4.

---

## 4. Cản Trở SIMD & Chi Phí Copy Struct `PackedStats`
- **Vị trí:** [`stats/core.rs:519`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L519), [`stats/math.rs:41-265`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/math.rs#L41-L265), [`stats/types.rs:238-492`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/types.rs#L238-L492)
- **Vấn đề trong mã nguồn:**
  - `EQUITY_PEAK` ở Stage 0 (`core.rs:519`) dùng `.fold(equity_start, |max, &val| val.max(max))` 1 accumulator nên bị khóa tuần tự bởi quy tắc NaN/-0.0 của IEEE-754.
  - `math::{mean_and_variance, covariance, correlation}` quét mảng 2 lượt từ RAM; riêng `correlation` (`L159-219`) giữ đồng thời quá nhiều biến tích lũy/hiệu (dễ tràn thanh ghi XMM khi build mặc định SSE2) và gọi 2 lần `.sqrt()`. `geometric_mean` (`L101-107`) có `return` sớm trong loop chặn vector hóa. `recompute_equity_curve_iter` (`L234`) luôn `vec![0.0; original_len]`.
  - `PackedStats` luôn khởi tạo đủ **256 bytes** (kèm 11 giá trị `NaN`) và trả theo giá trị kể cả khi GA (`GA_CORE`, `GA_DEFAULT`) chỉ đọc 3–5 trường. `Display::fmt` tạo 7 `String` Heap. `StatMask` thiếu `FromIterator<StatItem>` nên [engine.rs:186](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L186) phải collect `Vec` tạm.
- **Hướng xử lý dự kiến:**
  - 4-lane max cho `EQUITY_PEAK`, tiling/single-pass cho `math.rs`, ghi trực tiếp vào `Formatter` ở `Display::fmt`, thêm `FromIterator<StatItem> for StatMask`, và cân nhắc hàm/struct gọn riêng (`GaStats` hoặc `compute_stats_into`) cho GA.

# 🟠 Nhóm 4: Kho MTF & Động Cơ Chỉ Báo (`Indicators`)

> **Working Note:** Bao gồm phần lưu trữ/ánh xạ MTF giữa `InitContext`–`GlobalCache` và toàn bộ các hàm trong [`indicators/calculate/bulk.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs). Phần Cache Miss ảnh hưởng trực tiếp khi GA quét dải chu kỳ/tham số mới.

---

## 1. Phóng Đại RAM MTF & Ánh Xạ Đa Đầu Ra Nhiều Lượt
- **Vị trí:** [`backtest/context.rs:135-169`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L135-L169), [`backtest/utils.rs:5-19`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/utils.rs#L5-L19), [`data/global_cache.rs:23-38`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/global_cache.rs#L23-L38)
- **Vấn đề trong mã nguồn:**
  - **Phóng đại RAM (Bloat):** Mọi chỉ báo khung lớn (`15m`, `1h`, `4h` — vốn chỉ có khoảng `180–2.880` nến trên 30 ngày) đều bị trải phẳng thành mảng dài `base_len` (`43.200` phần tử = 345,6 KB/output ở 30 ngày; >1 MB ở 90 ngày) trước khi lưu vào `GlobalCache`. Với `indicators_limit = 10_000`, bộ nhớ đệm phình lên tới hàng GB và gây L2/L3 Cache Thrashing trong `Strategy::next`.
  - **Ánh xạ tách rời & quét lặp:** Với chỉ báo đa đầu ra (`bbands`, `adx`, `macd`, `keltner`, `stoch`), `map_indicator_to_base_tf` (`utils.rs:5-19`) được gọi lặp 2–3 lần trên toàn bộ `lookup_table` (mỗi bước kiểm tra `idx != usize::MAX && idx < short_vec.len()` và `.push()`), sau đó `IndicatorResult::new_from_vecs` lại duyệt `43.200` phần tử chỉ để đếm `NaN` đầu thay vì suy ra từ `short_vec`.
- **Hướng xử lý dự kiến:**
  - *Mức an toàn (không đổi API ngoài):* Gộp mapping 2–3 outputs trong 1 pass bằng RLE `fill` (tận dụng `lookup_table` đơn điệu tăng) và tính `warmup_counts` từ mảng ngắn gốc + vị trí hợp lệ đầu của `lookup_table`.
  - *Mức nâng cao (Bước 10 tùy chọn — đổi cách đọc ở Strategy):* Lưu mảng ngắn khung lớn trong cache và đọc qua `lookup_table[i]`.

---

## 2. Các Thuật Toán Vẫn Chạy Độ Phức Tạp Bậc Hai $O(N \times P)$
- **Vị trí:** [`indicators/calculate/bulk.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L126-L370), [`L1141-1199`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L1141-L1199)
- **Vấn đề trong mã nguồn:**
  1. **`z_score` (`L126-180`):** Với mỗi thanh nến `i`, chạy **2 vòng lặp lồng nhau** qua trọn lát cắt `win = &source[i+1-period..=i]` (`L150-159` và `L167-170`), tốn tổng $2 \cdot N \cdot P$ phép toán và chặn SIMD (do `break`, `if x != first`).
  2. **`wma` (`L345-370`):** Ủy quyền cho `kand_wma::wma` ($O(N \times P)$ nhân trọng số đảo ngược & chia mỗi nến) thay vì trượt tổng $O(N)$ (`numerator += P * x[i] - window_sum`).
  3. **`stochastic_oscillator` (`L1141-1199`):** Dùng `yata::StochasticOscillator` (`Highest`/`Lowest`), suy biến về $O(N \times P)$ ở các đoạn giá đi một chiều khi phần tử cực trị rời cửa sổ.
  4. *(Liên đới `mfi` tại `L1082-1132` cũng gọi `kand_mfi::mfi` có vòng lặp quét cửa sổ `period` ở mỗi nến).*
- **Hướng xử lý dự kiến:** Thay `z_score` bằng sliding window $O(N)$ có anchor/resync định kỳ + đếm `nan_count` + theo dõi `last_change_idx`; thay `wma` và `mfi` bằng trượt $O(N)$; thay `stochastic_oscillator` bằng Lemire Monotonic Deque $O(N)$ tương tự `dow_structure_channel`.

---

## 3. Cấp Phát Mảng Nháp Cỡ `len` Rồi Bỏ & Multi-Pass Trong `calculate/bulk.rs`
- **Vị trí:** [`indicators/calculate/bulk.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs)
  - **`mfi` (`L1110-1114`):** Cấp phát & fill `NaN` tới **4 mảng nháp cỡ `len`** (`typical_prices`, `money_flows`, `pos_mf`, `neg_mf`) rồi vứt.
  - **`t3` (`L573-579`):** Cấp phát **6 mảng nháp `ema1..ema6` cỡ `len`**.
  - **`bbands` (`L671-675`):** Cấp phát **4 mảng nháp cỡ `len`** (`sma`, `var`, `sum`, `sum_sq`), chạy nhiều lượt.
  - **`kama_slope` (`L1678-1715`):** Gọi `atr()` cấp phát cả mảng `atr_series` cỡ `len` và `kama_core` cấp phát cả mảng `kama` cỡ `len` rồi bỏ cả hai, dù chỉ cần giữ trượt vòng đệm `slope_period + 1` và `atr` vô hướng.
  - **`chaos_ratio` (`L1728`):** Gọi `natr()` (tạo `natr_values` + buffer `atr` nội bộ trong `kand`) rồi bỏ sau khi ra `ratio`.
  - **`adx` (`L738-770`):** Cấp phát `output_smoothed_tr` cỡ `len` (ngoài các buffer nội bộ của `kand_adx`/`dx`) và chạy thêm vòng lặp `0..data_len` chia `+DI/-DI`.
  - **`rsi` (`L921-922`, 2 mảng nháp), `macd` (`L980-981`, 2 mảng nháp — còn chưa validate param trước khi alloc), `stddev` (`L105-117`, 2 mảng nháp), `atr_sma` (`L1525`, cấp phát `tr_values` cỡ `len`), `dema`/`tema`/`trima`/`adosc`/`supertrend`:** Nhiều mảng trung gian và nhiều lượt duyệt.
  - **Pre-fill `NaN` hai lần:** Đa số hàm cấp phát `vec![f64::NAN; len]` ghi toàn bộ 345+ KB `NaN` trước khi thư viện ghi đè `lookback..len` và tô lại `0..lookback`.
- **Hướng xử lý dự kiến:** Từng bước thay các hàm nóng (`mfi`, `bbands`, `kama_slope`, `chaos_ratio`, `adx`, `rsi`, `macd`, `natr`) bằng vòng lặp 1-pass giữ trạng thái trên thanh ghi / ring-buffer nhỏ (0 mảng nháp cỡ `len`), validate tham số trước khi cấp phát, và chỉ điền `NaN` đúng đoạn `0..lookback`.

---

## 4. Chi Phí Wrapper `yata` & Deque Gián Tiếp
- **Vị trí:** [`calculate/bulk.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L56-L100), [`L237-296`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L237-L296), [`L1141-1199`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L1141-L1199), [`L1441-1497`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L1441-L1497), [`L1816-1979`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L1816-L1979)
- **Vấn đề trong mã nguồn:**
  - `linreg_slope/angle`, `sma`, `vwma`, `stochastic_oscillator`, `keltner_channel`, `cmo`, `cmf` đi qua `yata`: cấp phát heap `Window<f64>`, tính các tín hiệu `Cross`/`Signal` và `IndicatorResult` thừa rồi bỏ, nhảy `match MAInstance` trong vòng lặp (`stoch`/`keltner`), chạy phép chia ở cả giai đoạn warmup (`vwma`, `cmo`, `cmf`), `linreg_slope` gọi `lr.tan()` sau khi `lr.next()` đã tính nó bên trong (`linreg_angle` lại duyệt thêm 1 pass nữa).
  - `dow_structure_channel` (`L1816-1866`) tuy đã $O(N)$ nhưng lưu `usize` index trong `min_dq`/`max_dq`, khiến mọi lần so sánh phải đọc gián tiếp và bounds-check `lows[idx]`/`highs[idx]`.
- **Hướng xử lý dự kiến:** Viết trực tiếp trên slice (bỏ `yata` khỏi hot indicators), tách vòng lặp warmup khỏi vòng lặp chính để không chia trong warmup, gộp `linreg_angle` vào core chung, và lưu `(usize, f64)` trong deque của `dow_structure_channel`.

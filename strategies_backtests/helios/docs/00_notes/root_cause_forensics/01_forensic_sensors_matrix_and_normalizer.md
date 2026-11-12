# 🔬 GIẢI PHẪU NGUYÊN NHÂN GỐC RỄ (ROOT CAUSE FORENSICS) — TẦNG 1: SENSORS, MATRIX & NORMALIZER

> **Báo cáo Kiểm toán Định lượng & Kỹ thuật Hệ thống (Subagent 1)**
> **Phạm vi kiểm toán:** `sensors/`, `matrix/`, `sensors/normalizer.rs`, `strategy.rs (init)`, `ferro_trade/src/utils/resample.rs`, `ferro_trade/src/backtest/context.rs`.
> **Mục tiêu:** Giải thích bằng toán học và dẫn chứng dòng code tại sao kiến trúc tầng Cảm biến (Sensors), Ma trận (Matrix) và Chuẩn hóa (Normalizer) hiện tại trực tiếp gây ra 3 bệnh lý thực chiến của Helios V3.3:
> 1. **Ít lệnh cực đoan (Low Trade Frequency / Signal Starvation)**
> 2. **Vào lệnh trễ pha / Đu đỉnh - Đu đáy (Late & Poor Entries)**
> 3. **Tỷ lệ thua cao (High Loss Rate / Stop-Hunt Vulnerability)**

---

## 🧭 TÓM TẮT ĐIỀU HÀNH: 5 PHÁT HIỆN CỐT TỬ NHẤT (EXECUTIVE SUMMARY)

| Mã Lỗi | Tên Bệnh Lý Kỹ Thuật / Toán Học | Vị Trí Dòng Code Chính | Tác Động Trực Tiếp Tới Giao Dịch Thực Tế |
| :--- | :--- | :--- | :--- |
| **RC-SMN-01** | **Độ trễ Bậc Thang MTF (Staircase Forward-Fill Lag 15–240 phút) & "Điểm Mù Giữa Chu Kỳ"** | [`resample.rs:48-65`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L48-L65)<br>[`context.rs:161-166`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L161-L166) | Toàn bộ cảm biến MTF (`5m`, `15m`, `1h`, `4h`) bị đóng băng cứng (Zero-Order Hold) suốt $T - 1$ phút. Khi nến MTF đóng để cập nhật chỉ báo thì sóng trên `1m` đã chạy xong 70–100% biên độ $\rightarrow$ **Vào lệnh trễ pha & Mua đúng đỉnh / Bán đúng đáy nhịp hồi**. |
| **RC-SMN-02** | **Nghịch Lý Đạo Hàm Bậc Thang: Đạo hàm `i` vs `i-1` trên mảng MTF phẳng = `0.0` suốt 93.3% thời gian** | [`absorption.rs:114-144`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L114-L144) | `AbsorptionScanner` lấy `curr_kama_slope[i] - prev_kama_slope[i-1]` và `curr_mfi[i] > prev_mfi[i-1]` trên mảng MTF (`15m`/`1h`/`4h`). Trong 14/15 nến `1m` của khung `15m` (hoặc 59/60 nến của `1h`), giá trị ở `i` và `i-1` giống hệt nhau $\Rightarrow \Delta = 0.0 \Rightarrow$ **Khóa chết 93.3% – 99.6% cơ hội kích hoạt Absorption!** |
| **RC-SMN-03** | **Bẫy Nhân Kép & Nén Phi Tuyến `tanh(tanh(x))` trên `kama_slope_atr` + Đứt gãy `slope_period`** | [`sensors/mod.rs:67-72`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L67-L72)<br>[`regime.rs:63-68`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L63-L68)<br>[`trend_pb.rs:106`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L106) | 1) Trong `sensors/mod.rs`, `slope_period` bị truyền bằng `short_period` (tới 18 nến MTF = 4.5–72 giờ!) làm độ dốc trễ khủng khiếp.<br>2) `kama_slope_adj` đã nhân `ER`, vào `matrix` bị nén `tanh(s / scale_atr)`, sang `TrendPB` lại bị nén `tanh` lần 2 qua `sat_unbounded`! |
| **RC-SMN-04** | **Bẫy Hình Học `sat_proximity` & Suy Thoái Tổ Hợp Lồi `convex_combine`** | [`normalizer.rs:17-64`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/normalizer.rs#L17-L64)<br>[`trend_pb.rs:171-176`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L171-L176) | Khi giá/Stoch vừa chạm ngưỡng hợp lệ (`dist -> max_dist`), `sat_proximity` sập về `0.0` trong khi `f_clv` tại ngưỡng `min_clv` cũng bằng `0.0`. Ngược lại, trong `Absorption`, `min_activation_score = 0.05` khiến `f_sqz` chỉ cần đạt `0.06` đã qua cổng chấm điểm, đẩy toàn bộ gánh nặng sang các bộ lọc boolean cứng bị lệch pha MTF. |
| **RC-SMN-05** | **Đứt Gãy Hệ Quy Chiếu MTF trong `Matrix` (`chaos_index`, `squeeze_intensity`) & Rác Bộ Nhớ Cảm Biến Mồ Côi** | [`regime.rs:29-39, 73-99`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L29-L39)<br>[`sensors/mod.rs:106-130, 174-193`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L106-L130) | 1) `chaos_index` ghép `chaos_ratio` (`natr.timeframe`) với `efficiency_ratio` (`kama.timeframe`) khác khung thời gian.<br>2) `squeeze_intensity` dùng công thức `1 / (1 + (BB/KC)^2)` luôn có sàn ~`0.20 - 0.50` ngay cả khi không nén, hoặc giữ nguyên giá trị nén cũ suốt 15–60 phút.<br>3) Khởi tạo hàng loạt cảm biến mồ côi (`stoch_range`, `vwma`, `bb_middle_slope_adj`) tốn RAM/CPU nhưng không dùng. |

---

## 1. MỔ XẺ CÂU HỎI 1: ĐỘ TRỄ ĐA KHUNG THỜI GIAN (MTF RESAMPLING & STAIRCASE FORWARD-FILL LAG)

### 1.1. Cơ chế Resampling và Ánh xạ MTF xuống `1m` trong Codebase hiện tại

Toàn bộ luồng tính toán chỉ báo Đa Khung Thời Gian (MTF) đi qua 3 mắt xích:
1. **Resample OHLCV (`Label::Right`, `ClosedWindow::Left`):**
   Tại [`ferro_trade/src/utils/resample.rs:73-108`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L73-L108) và [`fast_resample_ohlcv` (dòng 152-229)](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L152-L229):
   - Nến khung lớn (ví dụ `15m` từ `10:00` đến `10:15`) gom các nến `1m` thuộc `[10:00, 10:14]` và được gán nhãn thời gian đóng nến `out_datetime = (cur_bucket + 1) * step_ns` (tức `10:15:00`).
2. **Tạo bảng ánh xạ `create_lookup_table` (Asof Backward Join / Zero-Order Hold):**
   Tại [`ferro_trade/src/utils/resample.rs:37-67`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/utils/resample.rs#L37-L67):
   ```rust
   while j + 1 < resampled_times.len() && t_base >= resampled_times[j+1] {
       j += 1;
   }
   if t_base >= resampled_times[j] {
       lookup.push(j);
   }
   ```
3. **Rải mảng MTF về mảng `1m` (`map_indicator_to_base_tf`):**
   Tại [`ferro_trade/src/backtest/context.rs:161-166`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L161-L166) và [`ferro_trade/src/backtest/utils.rs:5-19`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/utils.rs#L5-L19):
   - Mảng chỉ báo ngắn `short_vec` (tính trên nến đóng của khung `5m`, `15m`, `1h`, `4h`) được copy lặp lại (forward-fill) vào mảng dài `long_vec` (cùng độ dài với nến `1m`).

### 1.2. Chứng minh Toán học: Hiện tượng "Bậc Thang (Staircase Forward-Fill)" & Độ Trễ Pha Cực Đại

Mặc dù cơ chế `t_base >= resampled_times[j]` là chuẩn mực để **chống rò rỉ tương lai (No Look-Ahead Bias)**, nhưng việc tính toàn bộ chỉ báo trên chuỗi nến MTF rời rạc rồi rải phẳng xuống `1m` tạo ra **Hiệu ứng Bậc Thang (Zero-Order Hold Staircase)** với 2 hệ lụy vật lý nghiêm trọng:

#### A. Bảng Độ Trễ Pha Tĩnh (Static Phase Lag) theo Khung Thời Gian DNA

Trong [`config/indicators.rs:71-521`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L71-L521), GA được phép chọn các khung thời gian sau cho cảm biến:

| Nhóm Cảm Biến | Tên Field trong `HeliosSensors` | Tập Timeframe Cho Phép (`#[dna(subset)]`) | Mặc Định (`Default`) | Thời Gian Đóng Băng Cứng Trên Nến `1m` (Staircase Hold) | Độ Trễ Pha Trung Bình ( chỉ tính riêng lấy mẫu ZOH) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **La bàn Xu hướng** | `kama_mid`, `kama_slope_adj`, `efficiency_ratio` | `15m, 1h, 4h` | `15m` | **15 phút, 60 phút, hoặc 240 phút** | $7.5\text{m} \rightarrow 120\text{m}$ |
| **Sức mạnh & Nén** | `adx`, `bb_upper/mid/lower`, `kc_upper/lower`, `mfi` | `5m, 15m, 1h, 4h` | `15m` | **5 phút $\rightarrow$ 240 phút** | $2.5\text{m} \rightarrow 120\text{m}$ |
| **Biến động Vĩ mô** | `natr`, `chaos_ratio` | `15m, 1h, 4h` | `15m` | **15 phút $\rightarrow$ 240 phút** | $7.5\text{m} \rightarrow 120\text{m}$ |
| **Động lượng Playbook** | `rsi_trend`, `rsi_reversal`, `rsi_momentum`, `stoch_trend_k` | `5m, 15m, 1h, 4h` | `15m` | **5 phút $\rightarrow$ 240 phút** | $2.5\text{m} \rightarrow 120\text{m}$ |
| **Cấu trúc Sóng** | `dow_floor`, `dow_ceiling` | `15m, 1h, 4h` | `15m` | **15 phút $\rightarrow$ 240 phút** | $7.5\text{m} \rightarrow 120\text{m}$ |
| **Biên độ Sóng Đẩy** | `impulse_floor`, `impulse_ceiling` | `5m, 15m, 30m, 1h, 2h, 4h` | `15m` | **5 phút $\rightarrow$ 240 phút** | $2.5\text{m} \rightarrow 120\text{m}$ |
| **Vận tốc & Dòng tiền** | `cmo_trend_wave`, `cmf_trend` | `1m, 3m, 5m, 15m, 30m` | `5m` | **1 phút $\rightarrow$ 30 phút** | $0.5\text{m} \rightarrow 15\text{m}$ |
| **Vi mô & SL** | `z_score`, `vol_z_score`, `atr_sl`, `micro_natr` | `1m, 3m, 5m` (`bb_mom`: tới `10m`) | `5m` (`micro_natr`: `1m`) | **1 phút $\rightarrow$ 10 phút** | $0.5\text{m} \rightarrow 5\text{m}$ |

#### B. Giải phẫu Kịch bản Thực Tế: Tại sao Vào Lệnh Trễ (Late Entry) và Tỷ Lệ Thua Cao?

Hãy xét một ví dụ thực tế với cấu hình mặc định `15m` (hoặc khi GA chọn `1h`):
- Giả sử khung `15m` từ `10:00` đến `10:15`:
  - Tại `10:00`, thị trường đang tích lũy hẹp (`squeeze_intensity = 0.70`, `kama_slope = 0.01`, `rsi_momentum = 52`).
  - Tại phút `10:02` (nến `1m` thứ 2), tin tức ra hoặc cá mập kích hoạt cú bơm mạnh: giá phóng vọt lên +1.8% chỉ trong 4 phút (`10:02 -> 10:06`).
  - **Chuyện gì xảy ra ở tầng Sensors từ `10:01` đến `10:14`?**
    Toàn bộ các mảng `kama_mid`, `kama_slope_atr`, `adx`, `rsi_momentum`, `stoch_trend_k`, `bb_upper`, `dow_floor`, `impulse_ceiling` tại index `i` (ứng với `10:02..10:14`) **vẫn đọc giá trị cũ của nến đóng lúc `10:00:00`!**
    - Với `MomentumIgnitionScanner` ([`momentum_ignition.rs:77, 169-180`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L77)): Khi nến `1m` vừa chớm phá biên `bb_mom_u` tại `10:02`, nó kiểm tra `rsi_mom` (khung `15m`/`1h`). Vì `rsi_mom` vẫn đang giữ giá trị ngủ đông lúc `10:00` (`52.0 < rsi_threshold 65.0`), thành phần `f_rsi = 0.0`! Cú breakout đầu tiên tại chân sóng (`10:02`) bị bỏ lỡ (hoặc nếu `bb_mom` ở `5m`/`10m` thì phải đợi hết 5–10 phút).
    - Tệ hơn, vì `MomentumIgnitionScanner` dùng **Discrete Rising Edge Detection** (`close > bb_mom_u && prev_close <= prev_bb_mom_u` tại [`momentum_ignition.rs:70-74`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L70-L74)):
      Nếu tại nến `1m` đầu tiên vượt `bb_mom_u` (`10:02`), lệnh bị từ chối vì `rsi_momentum` (khung `15m`) chưa kịp cập nhật, thì tới các nến `10:03..10:15`, `prev_close` đã nằm trên `prev_bb_mom_u` rồi! **Toàn bộ con sóng bị bỏ lỡ vĩnh viễn (Low Trade Frequency)!**
    - Ngược lại, nếu giá lình xình dưới `bb_mom_u` rồi mới vượt đúng lúc `10:15` khi nến `15m` đóng: lúc này `rsi_momentum` bật vọt lên `75`, nhưng giá trên `1m` đã chạy được 13 phút và chuẩn bị bước vào nhịp chốt lời (Mean Reversion). Bot nhảy vào mua đúng đỉnh cây nến `15m` vừa đóng $\rightarrow$ **Dính ngay nhịp xả râu nến và quét Stop Loss (High Loss Rate)!**

#### C. Thảm họa Đạo Hàm Bậc Thang (`i` vs `i - 1`) trong `AbsorptionScanner` (Bằng chứng Toán học Tuyệt đối)

Hãy nhìn vào [`scanners/absorption.rs:114-144`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L114-L144):
```rust
// Dòng 114-116:
let curr_kama_slope = matrix.kama_slope_atr.get(i).copied().unwrap_or(0.0);
let prev_kama_slope = matrix.kama_slope_atr.get(i - 1).copied().unwrap_or(0.0);
let kama_deceleration = curr_kama_slope - prev_kama_slope;

// Dòng 119-120:
let curr_mfi = sensors.mfi.get(i).copied().unwrap_or(50.0);
let prev_mfi = sensors.mfi.get(i - 1).copied().unwrap_or(curr_mfi);

// Dòng 137-144 (Điều kiện bắt buộc để kích hoạt Long):
let signal_type = if pct_b_low <= max_bound
    && clv >= min_clv
    ...
    && curr_mfi <= mfi_thresh
    && curr_mfi > prev_mfi          // <--- ĐIỀU KIỆN 1
    && kama_deceleration > 0.0      // <--- ĐIỀU KIỆN 2 (curr_kama_slope > prev_kama_slope)
```
**Phân tích Toán học trên mảng `1m` (`i` là chỉ số phút):**
- `kama_slope_atr` được tính từ `kama.timeframe` $\in \{15\text{m}, 1\text{h}, 4\text{h}\}$.
- `mfi` được tính từ `mfi.timeframe` $\in \{5\text{m}, 15\text{m}, 1\text{h}, 4\text{h}\}$.
- Do cơ chế Staircase Forward-Fill:
  - Nếu `kama` chạy ở khung `15m`: Cứ 15 nến `1m` liên tiếp thì có **14 nến** mà `matrix.kama_slope_atr[i] == matrix.kama_slope_atr[i - 1]`, tức là `kama_deceleration == 0.0`!
  - Nếu `kama` chạy ở khung `1h` (60 phút): Trong **59/60 phút (98.33% thời gian)**, `kama_deceleration == 0.0`!
  - Nếu `kama` chạy ở khung `4h` (240 phút): Trong **239/240 phút (99.58% thời gian)**, `kama_deceleration == 0.0`!
  - Chưa dừng lại ở đó, nếu `kama.timeframe = 1h` (chỉ nhảy giá trị vào phút `:00`) còn `mfi.timeframe = 15m` (nhảy vào `:00, :15, :30, :45`), thì cả hai điều kiện `curr_mfi > prev_mfi` VÀ `kama_deceleration > 0.0` **CHỈ CÓ THỂ ĐỒNG THỜI KHÁC 0 ĐÚNG 1 PHÚT DUY NHẤT MỖI GIỜ (hoặc 1 phút mỗi 4 giờ)** — và đúng vào phút giao điểm đó, cây nến `1m` còn phải đồng thời quét râu xuống dưới `bb_lower` và rút chân `clv >= min_clv`!
- **Kết luận RC-SMN-02:** Phép lấy vi phân `array[i] - array[i - 1]` trên mảng MTF đã forward-fill xuống `1m` là một **lỗi vi phạm giải tích chuỗi thời gian nghiêm trọng**. Nó biến `AbsorptionScanner` thành một scanner gần như bị liệt hoàn toàn (Dead Scanner), giải thích trực tiếp hiện tượng **cực kỳ ít lệnh (Low Trade Frequency)**.

#### D. Sai Lệch Đạo Hàm `bb_middle_slope_adj` Khi Dữ Liệu Khuyết Nến (Gap)

Tại [`sensors/mod.rs:175-193`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L175-L193):
```rust
let k_bars = ind.bbands.timeframe.to_minutes().max(1) as usize;
...
let m_curr = s.bb_middle[idx];
let m_prev = s.bb_middle[idx - k_bars];
let raw_slope = (m_curr - m_prev) / (k_bars as f64 * atr);
```
- Công thức chia thêm cho `k_bars as f64`: Vì `atr_sl` (`s.atr_sl`) có thể đang chạy ở khung `5m` (mặc định `AtrParams::default().timeframe = Timeframe::T5m`, xem [`config/indicators.rs:285`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L285)), trong khi `k_bars` là số phút (`15` nếu BB là `15m`). Chia `(m_curr - m_prev)` cho `15.0 * atr_5m` làm độ dốc bị thu nhỏ đi 15 lần (vì `m_curr - m_prev` là biến thiên của 1 nến `15m`, chỉ tương đương $\sqrt{3} \approx 1.732$ lần `atr_5m`, không phải `15` lần `atr_5m`!).

---

## 2. MỔ XẺ CÂU HỎI 2: BẪY TOÁN HỌC TRONG HÀM CHUẨN HÓA (`sensors/normalizer.rs`)

> **Lưu ý cấu trúc file:** File `src/utils/normalization.rs` đã được hợp nhất hoàn toàn vào [`src/sensors/normalizer.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/normalizer.rs#L1-L333) sau đợt refactor phẳng.

### 2.1. Bảng Giải Phẫu Toán Học Các Hàm Bão Hòa (`normalizer.rs:17-92`)

| Hàm Chuẩn Hóa | Dòng Code | Công Thức Toán Học Thực Tế | Giá Trị Tại Biên / Ngưỡng (`val == thresh`) | Điểm Mù / Dị Tật Toán Học |
| :--- | :--- | :--- | :--- | :--- |
| `sat_unbounded(val, thresh)` | [`normalizer.rs:17-23`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/normalizer.rs#L17-L23) | $f(x, \tau) = \tanh\left(\frac{\max(x, 0)}{\max(\tau, 10^{-5})}\right)$ | Khi $x = \tau$: $f = \tanh(1.0) \approx \mathbf{0.7616}$ | Bản thân hàm đơn lẻ trả về `0.7616` tại $x = \tau$. Tuy nhiên khi $x$ đã bị nén `tanh` từ tầng Matrix (như `kama_slope_atr`), việc đưa vào `sat_unbounded` tạo ra hàm lồng $\tanh(\tanh(x)/\tau)$. |
| `sat_ratio_damped(num, den, thresh)` | [`normalizer.rs:30-38`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/normalizer.rs#L30-L38) | $f = \tanh\left(\frac{\text{num}}{(1 + \max(\text{den}, 0)) \cdot \tau}\right)$ | Khi $\text{den} = 1.0\text{ ATR}$ và $\text{num} = \tau$: $f = \tanh(0.5) \approx \mathbf{0.4621}$ | **Phạt kép mẫu số:** Khi nến có biên độ chuẩn bình thường ($\text{den} = \text{candle\_range}/\text{ATR} = 1.0$), mẫu số nhân $1 + 1 = 2$, làm tỉ số bị chia đôi! Để đạt $\tanh(1.0) \approx 0.7616$, `raw_vol_z` phải bằng $\mathbf{2.0 \times \text{vol\_thresh}}$ (ví dụ `vol_thresh = 2.0` $\Rightarrow$ đòi hỏi `vol_z = 4.0 sigma`!). |
| `sat_proximity(dist, max_dist)` | [`normalizer.rs:56-64`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/normalizer.rs#L56-L64) | $f = \tanh\left(2 \cdot \left(1 - \frac{\text{dist}}{\text{max\_dist}}\right)\right)$ | - Tại $\text{dist} = 0$: $f = \tanh(2) \approx \mathbf{0.9640}$<br>- Tại $\text{dist} = 0.5\,\text{max\_dist}$: $f \approx \mathbf{0.7616}$<br>- **Tại $\text{dist} = \text{max\_dist}$: $f = \mathbf{0.0000}$** | **Hố tử thần tại biên hợp lệ:** Một tín hiệu vừa đạt chuẩn bước vào vùng Pullback ($\text{dist} = 0.9\,\text{max\_dist}$) chỉ nhận được điểm $\tanh(0.2) = \mathbf{0.197}$, và tại đúng ngưỡng `stoch_k == stoch_thresh` thì `f_stoch = 0.0`! |
| `convex_combine(scores, weights)` | [`normalizer.rs:70-92`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/normalizer.rs#L70-L92) | $S = \frac{\sum_{w_i > 0} w_i \cdot \text{clamp}(s_i, 0, 1)}{\sum_{w_i > 0} w_i}$ | Trung bình cộng có trọng số tuyến tính | **Tác dụng phụ hai đầu cực đoan:**<br>1) Ở `TrendPB`, 3/4 thành phần suy giảm về `0.0` khi ở gần ngưỡng cho phép.<br>2) Ở Arbiter, điểm này còn phải qua `compute_calibrated_confidence` so với `min_confidence_threshold`. |

### 2.2. Chứng minh bằng Bảng Thay Số: Hiệu ứng Cắt Ngưỡng Kép (`TrendPBScanner` -> `Arbiter`)

Trong [`scanners/trend_pb.rs:171-174`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L171-L174):
```rust
let f_slope = sat_unbounded(kama_slope.abs(), slope_thresh);
let f_dist = sat_proximity(delta_kama.abs(), max_dist);
let f_stoch = sat_proximity(stoch_k, stoch_thresh);
let f_clv = ((clv - pb_cfg.min_clv) / (1.0 - pb_cfg.min_clv).max(1e-4)).clamp(0.0, 1.0);
let score_long = convex_combine(&[f_slope, f_dist, f_stoch, f_clv], &[0.35, 0.25, 0.20, 0.20]);
```
Sau đó tại [`arbiter/confidence.rs:26-40`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L26-L40), điểm `raw_score` được chuyển thành `confidence`:
$$C_{\text{final}} = 0.5 \cdot S_{\text{raw}} + 0.5 \cdot \frac{S_{\text{raw}} - S_{\min}}{1.0 - S_{\min}}$$
Và phải vượt qua `config.arbiter.min_confidence_threshold` (DNA từ `0.05` đến `0.50`, mặc định `0.20`).

Hãy thay số thực tế khi một nhịp Pullback **đạt đúng các ngưỡng điều kiện biên (Boundary Pass)**:
- Giả sử `kama_slope` vừa vượt `slope_thresh` ($1.0 \times \text{thresh}$) $\Rightarrow f_{\text{slope}} = \tanh(1.0) = 0.7616$.
- Giá hồi về vùng hỗ trợ với khoảng cách $\text{delta\_kama} = 0.85 \times \text{max\_dist}$ $\Rightarrow f_{\text{dist}} = \tanh(2 \times 0.15) = 0.2913$.
- Stochastic hạ nhiệt vừa chạm ngưỡng cho phép $\text{stoch\_k} = 0.90 \times \text{stoch\_thresh}$ (ví dụ `stoch_k = 27` khi `thresh = 30`) $\Rightarrow f_{\text{stoch}} = \tanh(2 \times 0.10) = 0.1974$.
- Nến rút chân vừa đạt chuẩn $\text{clv} = \text{min\_clv} + 0.05$ $\Rightarrow f_{\text{clv}} \approx 0.0625$.
- **Tổng điểm `score_long`:**
  $$S_{\text{raw}} = 0.35(0.7616) + 0.25(0.2913) + 0.20(0.1974) + 0.20(0.0625) = 0.2666 + 0.0728 + 0.0395 + 0.0125 = \mathbf{0.3914}$$
- Nếu DNA của `Arbiter` đang tối ưu `min_confidence_threshold = 0.45` (nằm trong dải `[0.05, 0.50]` của [`config/arbiter.rs:12`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/arbiter.rs#L12)), thì với $S_{\min} = 0.05$:
  $$C_{\text{final}} = 0.5(0.3914) + 0.5\left(\frac{0.3914 - 0.05}{0.95}\right) = 0.1957 + 0.1797 = \mathbf{0.3754 < 0.45} \implies \text{BỊ VETO (LowConfidence)!}$$

**Ngược lại, để đẩy `score_long` lên cao (ví dụ $\ge 0.75$), chuyện gì phải xảy ra?**
1. `stoch_k` phải sập về sát `0.0` (quá bán cực đoan thay vì nhịp hồi nhẹ).
2. `delta_kama` phải về sát `0.0` (giá đâm xuyên sát đường KAMA 15m/1h).
3. Nhưng trong `TrendPBScanner`, đồng thời lại có tới **8 chốt chặn Hard Veto nối tiếp nhau** ([`trend_pb.rs:114-169`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L114-L169)):
   - `close >= dow_floor`
   - `retrace_ratio <= max_retracement_ratio`
   - `wave_cmo >= min_wave_cmo`
   - `cmf_val >= min_cmf_trend`
   - `delta_kama in [-inval_floor, max_dist]`
   - `z_score <= max_boundary_z`
   - `stoch_k <= stoch_thresh && rsi <= rsi_max_cap`
   - `cmo >= prev_cmo && clv >= min_clv`
   **Nghịch lý Vật lý (Catch-22):** Khi giá giảm đủ sâu về sát `kama_mid` để `f_dist` cao và `stoch_k` sập sâu để `f_stoch` cao, thì `wave_cmo` (CMO khung 5m/15m) và `cmf_trend` (CMF khung 5m/15m) lại đang âm nặng (rơi dưới `min_wave_cmo` / `min_cmf_trend`), hoặc `close` đã thủng `dow_floor`!
   $\Rightarrow$ **Khi bộ lọc cứng cho qua thì điểm mềm thấp; khi điểm mềm cao thì bộ lọc cứng VETO!**

### 2.3. Lỗ Hổng Ngược Lại Tại `AnomalyScanner`: Ngưỡng `min_activation_score` Lên Tới `0.99`

Tại [`config/tactical.rs:410-412`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L410-L412):
- Trong khi 4 scanner khác đã khóa `min_activation_score = 0.05`, thì `TacticalAnomalyParams` vẫn giữ gen DNA `#[dna(min = 0.01, max = 0.99, step = 0.03)]` (mặc dù struct `anomaly` đang bị comment `#[dna(nest)]` ở `TacticalSniperConfig`).
- Trong [`scanners/anomaly.rs:68-69`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/anomaly.rs#L68-L69):
  $$S_{\text{long}} = 0.60 \cdot \tanh\left(\frac{\text{lower\_wick}}{\text{wick\_thresh} \cdot \text{ATR}}\right) + 0.40 \cdot \tanh\left(\frac{|Z|}{z_{\text{thresh}}}\right)$$
  Nếu `min_activation_score` được cấu hình ở mức `0.85 - 0.90`:
  Vì $\tanh(1.0) = 0.7616$, tại ngưỡng đạt chuẩn (`lower_wick == wick_thresh * ATR` và `|Z| == z_thresh`), tổng điểm tối đa chỉ là $\mathbf{0.7616}$.
  Để đạt $S = 0.90$, ta cần $\tanh(x/\tau) = 0.90 \implies x/\tau = \text{atanh}(0.90) \approx \mathbf{1.472}$, và để đạt $S = 0.95$ cần $x/\tau = \text{atanh}(0.95) \approx \mathbf{1.832}$ (tức râu nến và Z-Score đều phải gấp **1.83 lần** ngưỡng cấu hình!).

---

## 3. MỔ XẺ CÂU HỎI 3: BẪY MA TRẬN (`matrix/mod.rs` & `matrix/regime.rs`)

### 3.1. Giải Phẫu `kama_slope_atr`: Lỗi Trễ Kép `slope_period` & Nén Chồng `tanh(tanh(x))`

Hãy truy vết dòng dữ liệu (Data Lineage) của `kama_slope_atr` từ gốc tới ngọn:

1. **Bước 1 — Khởi tạo tại `sensors/mod.rs:67-72`:**
   ```rust
   let (_k_slope, k_slope_adj) = ctx.kama_slope(
       ind.kama.timeframe, "KAMA_Slope", 
       ind.kama.short_period, 2, ind.kama.long_period, 
       ind.kama.short_period, ind.kama.short_period
   );
   ```
   Và bên trong [`ferro_trade/src/indicators/calculate/bulk.rs:1613-1623`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L1613-L1623):
   $$\text{slope}_i = \frac{\text{KAMA}_i - \text{KAMA}_{i - P_{\text{slope}}}}{\text{ATR}_i}, \quad \text{adj\_slope}_i = \text{slope}_i \times \text{ER}_i$$
   **Bẫy chí mạng 1 (Lệch chuẩn đạo hàm):** Tham số thứ 6 truyền vào `ctx.kama_slope` là `slope_period = ind.kama.short_period` (DNA từ `2` đến `18`, mặc định `10`).
   - Nghĩa là thay vì đo độ dốc tức thời của đường KAMA giữa 2 nến liên tiếp ($\text{KAMA}_i - \text{KAMA}_{i-1}$), nó lại lấy hiệu số của **10 đến 18 nến MTF trước đó** ($\text{KAMA}_i - \text{KAMA}_{i-18}$), nhưng lại chỉ chia cho $\text{ATR}_i$ của **1 nến** (không chia cho $P_{\text{slope}}$ hay $\sqrt{P_{\text{slope}}}$)!
   - Hậu quả kép:
     1. **Trễ pha đảo chiều cực nặng:** Trên khung `15m` với `short_period = 14`, $\text{KAMA}_i - \text{KAMA}_{i-14}$ nhìn ngược về quá khứ **3.5 giờ trước** (trên khung `1h` là **14 giờ trước**, trên khung `4h` là **56 giờ trước**!). Khi thị trường đã sập gãy xu hướng được 2 tiếng đồng hồ, $\text{KAMA}_i$ vẫn còn cao hơn $\text{KAMA}_{i-14}$ của đáy hôm qua $\Rightarrow$ `kama_slope_atr` vẫn báo **DƯƠNG (+)** $\Rightarrow$ Bot tiếp tục vào lệnh **Long** ngay trong nhịp xả thác đổ (hoặc chặn lệnh Short)!
     2. **Phóng đại biên độ ảo theo `short_period`:** Vì $\text{KAMA}_i - \text{KAMA}_{i - P}$ tích lũy qua $P$ nến nhưng chỉ chia cho $\text{ATR}$ của 1 nến, khi GA đổi `short_period` từ `2` lên `18`, biên độ `kama_slope_adj` phình to gấp 5–9 lần, làm lệch toàn bộ thang đo của `kama_slope_scale_atr`!

2. **Bước 2 — Nén `tanh` lần 1 tại `matrix/regime.rs:63-68`:**
   ```rust
   pub fn compute_kama_slope_atr(sensors: &HeliosSensors, scale_atr: f64) -> Vec<f64> {
       let scale = if scale_atr <= 0.0 { 0.20 } else { scale_atr };
       sensors.kama_slope_adj.iter().map(|&s| {
           if s.is_finite() { (s / scale).tanh() } else { 0.0 }
       }).collect()
   }
   ```
3. **Bước 3 — Nén `tanh` lần 2 tại `scanners/trend_pb.rs:106`:**
   ```rust
   let f_slope = sat_unbounded(kama_slope.abs(), slope_thresh);
   ```
   Tức là:
   $$f_{\text{slope}} = \tanh\left(\frac{\left|\tanh\left(\frac{\text{slope} \cdot \text{ER}}{\text{scale\_atr}}\right)\right|}{\text{slope\_thresh}}\right)$$
   Vì hàm trong $\tanh(\cdot)$ bị chặn cứng bởi trần $1.0$, nếu GA chọn `slope_thresh = 0.40` (max trong DNA [`tactical.rs:44`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L44)), thì dù xu hướng có mạnh đến vô cùng ($\text{slope} \to \infty$), giá trị `kama_slope.abs()` cũng không thể vượt quá $1.0$, dẫn đến trần cứng của $f_{\text{slope}}$ bị khóa ở $\tanh(1.0 / 0.40) = \tanh(2.5) = 0.9866$. Ngược lại, khi `scale_atr` lớn (`1.00`), `kama_slope` bị nén nhỏ khiến nó không bao giờ vượt nổi `slope_thresh`!

### 3.2. Giải Phẫu `chaos_index`: Lệch Khung Thời Gian (Cross-Timeframe Desync) & Bẫy Nhân Triệt Tiêu

Tại [`matrix/regime.rs:73-100`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L73-L100):
```rust
let raw_chaos = sensors.chaos_ratio.get(i).copied().unwrap_or(f64::NAN);
let raw_er = sensors.efficiency_ratio.get(i).copied().unwrap_or(f64::NAN);
...
let excess_vol = (raw_chaos - 1.0).max(0.0);
let c_r = (excess_vol / CHAOS_EXCESS_BASE_SCALE).tanh();
let noise = (1.0 - raw_er.clamp(0.0, 1.0)).clamp(0.0, 1.0);
(c_r * noise).clamp(0.0, 1.0)
```
Có **3 vấn đề định lượng** trong công thức này:
1. **Râu ông nọ cắm cằm bà kia (Cross-Timeframe Pollution):**
   - `sensors.chaos_ratio` được khởi tạo theo `ind.natr.timeframe` ([`sensors/mod.rs:55`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L55)).
   - `sensors.efficiency_ratio` được khởi tạo theo `ind.kama.timeframe` ([`sensors/mod.rs:56`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L56)).
   - Khi GA chọn `natr.timeframe = 15m` và `kama.timeframe = 4h`, `chaos_index` lấy biến động của 15 phút nhân với độ nhiễu ER của... **4 giờ trước**!
2. **Độ trễ 50 nến MTF của `chaos_ratio` và Bão Whipsaw Tàng Hình trên `1m`:**
   - Trong [`ferro_trade/src/indicators/calculate/bulk.rs:1643`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/calculate/bulk.rs#L1643), `chaos_ratio = NATR / SMA(NATR, 50)` trên khung MTF (`15m`, `1h`, `4h`).
   - Khi một cơn bão quét thanh khoản 2 chiều (Bart Simpson / Whipsaw) vừa nổ ra trên khung `1m` trong 10 phút đầu tiên:
     - Vì nến `15m` hoặc `1h` **chưa đóng**, `raw_chaos` và `raw_er` vẫn giữ nguyên giá trị yên ả của giờ trước (`chaos_index = 0.05`). Gatekeeper hoàn toàn **MÙ** trước cơn bão thực tế đang diễn ra, mở cửa cho các Scanner lao vào hứng dao!
     - Ngược lại, **sau khi cơn bão đã kết thúc** và nến `1h` đóng lại với `NATR` cao và `ER` thấp (do nến rút râu 2 đầu), `chaos_index` bật vọt lên vượt `t_enter` và giữ nguyên giá trị cao đó suốt **60 phút tiếp theo** (cộng thêm 5 nến trễ Hysteresis tại [`gatekeeper/chaos.rs:24`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/chaos.rs#L24)), khóa chặt Gatekeeper đúng lúc thị trường đã bình ổn và tạo điểm vào lệnh đẹp nhất!

### 3.3. Giải Phẫu `squeeze_intensity`: Sàn Nhiễu Cao & Lệch Pha MTF

Tại [`matrix/regime.rs:32-39`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L32-L39):
$$\text{squeeze\_intensity} = \frac{1}{1 + \left(\frac{\text{BB\_Width}}{\text{KC\_Width}}\right)^2}$$
Hãy lập bảng thay số cho công thức Cauchy-Lorentz này:

| Trạng thái Thị trường Thực tế | Tỷ số $\text{ratio} = \frac{\text{BB\_Width}}{\text{KC\_Width}}$ | Giá trị `squeeze_intensity` $= \frac{1}{1 + \text{ratio}^2}$ | Hệ quả trên Gatekeeper & Scanners |
| :--- | :--- | :--- | :--- |
| Nén chặt thực sự ($\text{BB} = 0.7 \times \text{KC}$) | $0.70$ | **0.6711** | Vượt ngưỡng `range_squeeze_threshold = 0.65` ([`config/gatekeeper.rs:46`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L46)). |
| Bình thường ($\text{BB} = 1.0 \times \text{KC}$) | $1.00$ | **0.5000** | Đạt đúng `0.50` — vẫn đủ để kích hoạt `MomentumIgnition` (mặc định `squeeze_threshold = 0.40`) và `Absorption`! |
| Giãn nở xu hướng ($\text{BB} = 1.35 \times \text{KC}$) | $1.35$ | **0.3543** | Lớn hơn `breakout_squeeze_threshold = 0.35` ([`config/gatekeeper.rs:47`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L47)). |
| Bùng nổ mạnh ($\text{BB} = 2.0 \times \text{KC}$) | $2.00$ | **0.2000** | Hàm suy giảm quá chậm ở đuôi phải (Heavy Tail). |

**Hai bẫy lớn của `squeeze_intensity`:**
1. **Bẫy Phân Loại `MarketRegime::Breakout` trong Gatekeeper ([`gatekeeper/regime.rs:55`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L55)):**
   ```rust
   } else if squeeze <= cfg.breakout_squeeze_threshold && adx >= cfg.min_breakout_adx {
       MarketRegime::Breakout
   ```
   Để `squeeze <= 0.35`, bắt buộc $\text{BB\_Width} \ge 1.363 \times \text{KC\_Width}$ trên khung MTF (`15m`/`1h`/`4h`). Nhưng khi `BB_Width` trên khung `15m`/`1h` đã phình to gấp `1.363` lần `KC_Width` VÀ `ADX >= 20.0`, thì **cú Breakout đã xảy ra từ rất lâu rồi**! Còn ngay tại thời điểm bắt đầu bứt phá từ vùng nén (khi `prior_squeeze >= 0.40..0.70` như `MomentumIgnitionScanner` yêu cầu tại [`momentum_ignition.rs:62-66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L62-L66)), thì `squeeze` trên MTF vẫn đang cao ($> 0.40$), khiến Gatekeeper phân loại thị trường là **`MarketRegime::RangeBound`** (nếu `ER < 0.35` và `ADX < 25.0`)!
2. **Xung đột giữa `MomentumIgnitionScanner` và `squeeze_intensity` MTF:**
   - `MomentumIgnitionScanner` kiểm tra `bb_mom_upper` trên khung vi mô (`1m, 3m, 5m, 10m`), nhưng lại kiểm tra `prior_squeeze = matrix.squeeze_intensity[prev_i]` được tính từ `bbands.timeframe` (`5m, 15m, 1h, 4h`)!

---

## 4. MỔ XẺ CÂU HỎI 4: CẢM BIẾN MỒ CÔI, DƯ THỪA & Ô NHIỄM KHUNG THỜI GIAN

Qua rà soát đối chiếu 1:1 giữa [`sensors/indicators.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/indicators.rs), [`sensors/mod.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs), [`matrix/mod.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/mod.rs) và toàn bộ 5 Scanners + Gatekeeper + RiskManager, dưới đây là danh sách các cảm biến/trường dữ liệu **mồ côi (Orphaned), tính toán dư thừa (Redundant Computation), hoặc chết lâm sàng**:

### 4.1. Bảng Kiểm Toán Cảm Biến Mồ Côi & Tính Toán Dư Thừa

| Tên Trường (`HeliosSensors` / `MarketMatrixV3`) | Trạng Thái Khởi Tạo trong `init_sensors` / `from_config` | Nơi Sử Dụng Thực Tế Trong Chiến Lược | Kết Luận Kiểm Toán |
| :--- | :--- | :--- | :--- |
| `sensors.stoch_range_k`, `sensors.stoch_range_d` | **Đang tính toán mỗi lần `init()`** ([`sensors/mod.rs:121-129`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L121-L129)) | **KHÔNG DÙNG Ở BẤT KỲ ĐÂU!** (`RangeOscScanner` đã chuyển sang Hộp VAH/VAL/POC thuần túy). | **Dư thừa CPU & RAM:** Tính toán 5 mảng Stochastic MTF rồi vứt bỏ. |
| `sensors.stoch_trend_d` | **Đang tính toán & clone Arc** ([`sensors/mod.rs:110-118`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L110-L118)) | **KHÔNG DÙNG!** (`TrendPBScanner` chỉ đọc `stoch_trend_k`). | **Mồ côi 1 nhánh:** Giữ `Arc<Vec<f64>>` trong RAM nhưng không đọc. |
| `sensors.vwma` | **Đang tính toán mỗi lần `init()`** ([`sensors/mod.rs:132`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L132)) + **Chiếm 2 gen DNA** (`VwmaParams` tại [`config/indicators.rs:53, 376-391`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L376-L391)) | **KHÔNG DÙNG Ở BẤT KỲ ĐÂU!** (`AbsorptionScanner` đã xóa bỏ bộ lọc `vwma < bb_middle` theo comment tại dòng 102). | **Ô nhiễm DNA nghiêm trọng + Dư thừa CPU/RAM:** 2 gen DNA (`vwma.period`, `vwma.timeframe`) hoàn toàn vô tác dụng (Dead Genes), làm loãng không gian tìm kiếm của GA! |
| `sensors.bb_middle_slope_adj` & `matrix.bb_middle_slope_adj` | **Tính vòng lặp O(N) trong `sensors/mod.rs:175-193`** rồi **lại copy vòng lặp O(N) lần 2 trong `matrix/regime.rs:103-106`** | **KHÔNG DÙNG Ở BẤT KỲ ĐÂU!** (Không có Scanner, Gatekeeper hay RiskManager nào đọc `bb_middle_slope_adj`). | **Dư thừa kép 2 vòng lặp O(N) trên mỗi thế hệ GA!** Đặc biệt `update_from_dna` gọi lại `MarketMatrixV3::from_sensors` cấp phát lại mảng `bb_middle_slope_adj` vô ích cho mọi cá thể GA! |
| `matrix.trend_strength` | **Tính vòng lặp O(N) trong `matrix/regime.rs:46-59`** (`adx / 100.0`) | **KHÔNG DÙNG Ở BẤT KỲ ĐÂU!** (`Gatekeeper` và `ReversalScanner` đều đọc trực tiếp `sensors.adx`). | **Dư thừa O(N) trong `MarketMatrixV3::from_config`** (chạy lại ở mỗi lần `update_from_dna` nếu `sensors` không rỗng!). |
| `matrix.bb_width_norm` | **Tính vòng lặp O(N) trong `matrix/regime.rs:6-43`** | **KHÔNG DÙNG Ở BẤT KỲ ĐÂU!** | **Dư thừa O(N) cấp phát Heap `Vec<f64>`** mà không có bất kỳ nơi nào đọc. |
| `sensors.kama_slope`, `rsi_anomaly`, `macd_main`, `macd_signal`, `macd_hist`, `stoch_k` | Khai báo trong struct [`HeliosSensors` (`indicators.rs:28, 45, 58-61`)](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/indicators.rs#L28) nhưng không khởi tạo trong `init_sensors` | Không dùng (luôn là `Arc<Vec::new()>`). | **Rác cấu trúc (Dead Struct Fields)** làm phình struct `HeliosSensors`. |
| Hàm `calculate_squeeze_intensity`, `calculate_z_score_series`, `volatility_adjusted_slope`, `min_max_scale`, `tanh_scale`, `rolling_percentile` | Định nghĩa trong [`sensors/normalizer.rs:102-333`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/normalizer.rs#L102-L333) | **KHÔNG DÙNG** trong runtime V3.3 (`regime.rs` tự viết lại công thức riêng). | **Dead Code Lịch Sử:** Gây nhầm lẫn khi đọc tài liệu vì comment trong `normalizer.rs:239` mô tả "Overlap Logic" cho Squeeze nhưng `matrix/regime.rs:34` lại chạy công thức $1/(1+\text{ratio}^2)$! |

### 4.2. Phát Hiện Lỗi Lệch Thang Đo Nghiêm Trọng Giữa `matrix.chaos_index` và `trailing.rs`

Hãy nhìn vào [`risk/trailing.rs:67-69`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L67-L69):
```rust
let anomaly_threshold = config.tactical_sniper.anomaly.z_score_threshold;
let current_anomaly = matrix.chaos_index.get(i).copied().unwrap_or(0.0); 
let is_volatile = current_anomaly > anomaly_threshold;
```
**Chứng minh Lỗi Không Gian Thang Đo (Dimensional Mismatch Bug):**
- `matrix.chaos_index[i]` là chỉ số hỗn loạn Whipsaw, đã được chuẩn hóa bằng hàm `tanh` và kẹp cứng trong đoạn **$[0.0, 1.0]$** ([`matrix/regime.rs:90`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L90)).
- Trong khi đó, `config.tactical_sniper.anomaly.z_score_threshold` là ngưỡng độ lệch chuẩn Z-Score ($\sigma$), có mặc định là **`2.50`** (và dải DNA từ `0.5` đến `5.0`, nhưng hiện tại gen của `anomaly` đã bị tắt nên nó **cố định bằng `2.50`** tại [`config/tactical.rs:420`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L420))!
- Vì `current_anomaly` $\in [0.0, 1.0]$ còn `anomaly_threshold` $= 2.50$:
  $$\text{current\_anomaly} \le 1.0 < 2.50 \implies \text{is\_volatile} \equiv \mathbf{false} \text{ (100\% MỌI THỜI ĐIỂM)!}$$
- **Hậu quả thực tế:** Nhánh nới rộng Trailing Stop khi thị trường biến động mạnh (`if is_volatile && current_pnl > 0.0` tại [`trailing.rs:295`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L295)) **BỊ CHẾT HOÀN TOÀN (100% Dead Branch)**! Khi có biến động giật râu mạnh, các vị thế `RANGE_OSC`, `REVERSAL`, `TREND_PB`, `ABSORPTION` đang có lãi không bao giờ được nới sang `tsl_atr_loose`, dẫn đến việc bị quét Trailing Stop sớm hoặc cắn SL oan uổng!

---

## 5. TỔNG HỢP CƠ CHẾ GÂY BỆNH (CAUSAL CHAIN MATRIX)

```mermaid
flowchart TD
    subgraph T1 ["Tầng 1: Sensors & MTF Resampling"]
        A1["MTF Staircase Forward-Fill (15m, 1h, 4h)"]
        A2["kama_slope dùng slope_period = short_period (tới 18 nến MTF)"]
        A3["Dead Genes (vwma) & Dead Sensors (stoch_range, bb_slope)"]
    end

    subgraph T2 ["Tầng 2: Matrix & Normalizer"]
        B1["Đạo hàm bậc thang: array[i] - array[i-1] == 0.0 (93% - 99.6% thời gian)"]
        B2["Nén chồng tanh(tanh(x)) trên kama_slope_atr"]
        B3["sat_proximity sập về 0.0 tại biên hợp lệ + sat_ratio_damped chia đôi"]
        B4["chaos_index lệch pha MTF & trailing.rs so chaos_index <= 1.0 với z_thresh = 2.5"]
    end

    subgraph T3 ["Hậu Quả Thực Chiến (3 Bệnh Lý Cốt Lõi)"]
        C1["📉 ÍT LỆNH CỰC ĐOAN (Low Trade Frequency)"]
        C2["🐢 VÀO LỆNH TRỄ PHA (Late / Exhausted Entries)"]
        C3["🩸 TỶ LỆ THUA CAO (High Loss Rate / Whipsaw Stop-Outs)"]
    end

    A1 --> B1 --> C1
    A1 --> C2
    A2 --> B2 --> C2
    B2 --> C3
    B3 --> C1
    A3 --> C1
    B4 --> C3
    C2 --> C3
```

### Bảng Đối Chiếu Nguyên Nhân $\leftrightarrow$ Triệu Chứng

1. **Tại sao Ít Lệnh (Low Trade Frequency)?**
   - `AbsorptionScanner` bị khóa chết 93.3%–99.6% thời gian vì lấy hiệu số `i` và `i-1` trên mảng MTF bậc thang (`kama_slope_atr` và `mfi`).
   - `MomentumIgnitionScanner` chỉ bắt nến `1m` đầu tiên vượt biên (`close > bb_mom_u && prev_close <= prev_bb_mom_u`), nhưng nếu đúng phút đó chỉ báo `rsi_momentum` hoặc `squeeze_intensity` trên khung MTF (`15m`/`1h`) chưa kịp đóng nến để cập nhật, cơ hội tại chân sóng bị hủy và không bao giờ được xét lại ở các phút sau.
   - `TrendPBScanner` chịu tổ hợp 8 bộ lọc cứng MTF lệch pha nhau + hàm `sat_proximity` ép điểm về `0` khi ở gần biên ngưỡng.
   - `chaos_index` trên khung `1h`/`4h` giữ trạng thái bão giả suốt 60–240 phút sau khi sóng đã êm, đóng sập Gatekeeper.

2. **Tại sao Vào Lệnh Trễ / Kém (Poor & Late Entries)?**
   - Mọi chỉ báo xác nhận xu hướng và động lượng (`kama_mid`, `kama_slope`, `adx`, `rsi`, `stoch`, `bbands`, `dow_structure`) đều đợi nến `5m / 15m / 1h / 4h` đóng mới nhảy bậc. Khi chỉ báo nhảy bậc đạt ngưỡng kích hoạt thì giá trên khung `1m` đã chạy hết 70–100% biên độ của cây nến khung lớn đó.
   - `kama_slope` tính hiệu số $\text{KAMA}_i - \text{KAMA}_{i - \text{short\_period}}$ (nhìn lùi tới 18 nến MTF), khiến la bàn xu hướng luôn đi chậm hơn thị trường thực tế từ vài giờ đến hàng chục giờ.

3. **Tại sao Tỷ Lệ Thua Cao (High Loss Rate)?**
   - Vào lệnh đúng lúc nến MTF đóng (đỉnh/đáy tạm thời của sóng vi mô `1m`) khiến vị thế vừa mở ra đã phải chịu nhịp hồi ngược (Mean Reversion / Pullback vi mô) quét trúng Stop Loss.
   - Khi xu hướng thật sự đảo chiều, `kama_slope` (với `slope_period = short_period`) vẫn báo xu hướng cũ trong nhiều giờ, đẩy bot vào lệnh ngược sóng mới (Bắt dao rơi / Cản đầu tàu).
   - Trong `risk/trailing.rs:69`, lỗi so sánh `chaos_index` ($\le 1.0$) với `anomaly.z_score_threshold` ($= 2.5$) làm nhánh phòng vệ `is_volatile` luôn bằng `false`, khiến vị thế không được nới đệm ATR khi thị trường rung lắc mạnh.

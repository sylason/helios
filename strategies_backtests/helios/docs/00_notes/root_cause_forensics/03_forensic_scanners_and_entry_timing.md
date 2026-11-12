# 🔬 BÁO CÁO GIẢI PHẪU PHÁP Y (FORENSIC AUDIT): 5 TACTICAL SCANNERS & CHẤT LƯỢNG ĐIỂM VÀO LỆNH

> **Phạm vi kiểm toán:**
> - [`mod.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/mod.rs)
> - [`trend_pb.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs)
> - [`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs)
> - [`range_osc.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs)
> - [`reversal.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs)
> - [`absorption.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs)

---

## 📌 TÓM TẮT ĐIỀU HÀNH (EXECUTIVE SUMMARY)

Qua giải phẫu từng dòng code (Line-by-Line Forensics) trên cả 5 Tactical Scanners, nguyên nhân cốt lõi khiến hệ thống Helios V3 rơi vào tam chứng **"Ít lệnh (Low Trade Frequency) – Vào lệnh trễ/kém (Late/Poor Entries) – Thua liên tiếp (Consecutive Losses)"** xuất phát từ **3 căn bệnh cấu trúc định lượng**:

1. **Hiệu Ứng Chết Đói Tổ Hợp Cổng `AND` (`AND-Gate Combinatorial Starvation` & `MTF Step-Function Deadlock`):**
   Mỗi Scanner hiện tại bị nhồi nhét từ **11 đến 14 điều kiện giao cắt nhị phân (`if ... return None`)** nối tiếp nhau. Nghiêm trọng hơn, các cổng này ép các đại lượng **khác bậc đạo hàm** (Vị trí $x$, Vận tốc $\dot{x}$, Gia tốc $\ddot{x}$) và **khác khung thời gian** (Nến 1m tức thời vs. Chỉ báo MTF 15m/1h giật bậc thang) phải đồng thời thỏa mãn tại **đúng 1 cây nến 1m duy nhất**.
2. **Nghịch Lý Tự Triệt Tiêu Giữa Các Tầng Chỉ Báo (`Intra-Scanner Indicator Contradictions`):**
   Để vượt qua các bộ lọc hạ nhiệt vi mô (như `stoch_k`, `mfi`, `pct_b_low`), giá buộc phải đi ngược xu hướng đủ sâu/đủ lâu; nhưng khi giá đi đủ sâu để mở khóa bộ lọc vi mô thì lại làm hỏng chỉ báo vĩ mô (`cmo_trend_wave`, `cmf_trend`, `kama_slope`, hoặc chạm trần `max_retracement_ratio`) dẫn đến tự VETO chính mình. Những lần hiếm hoi lách qua được khe cửa hẹp chính là các pha nhiễu râu nến dị biệt hoặc cuối sóng hồi giả.
3. **Lệch Pha Hình Học Điểm Vào & Neo SL/TP (`Confirmation Tax & R:R Compression`):**
   Mọi Scanner đều đòi hỏi **nến xác nhận đóng cửa có lực mạnh** (`CLV >= min_clv` hoặc đóng vượt biên BB `close > bb_mom_u`), sau đó lại lấy chính cây nến biên độ lớn đó để neo Stop Loss (`low - buffer`). Hệ quả là:
   - Nến xác nhận càng mạnh $\rightarrow$ Giá `close` càng xa đáy `low` $\rightarrow$ Điểm vào lệnh càng thiệt (mua cao/bán thấp), đồng thời khoảng cách rủi ro $\text{Risk} = \text{close} - \text{SL}$ phình to còn khoảng cách lợi nhuận $\text{Reward} = \text{TP} - \text{close}$ co rúm lại.

---

## 1. HIỆU ỨNG CHỒNG CHÉO BỘ LỌC NHỊ PHÂN (`FILTER STACKING / AND-GATE STARVATION`)

### 1.1. Bảng Thống Kê Chính Xác Số Lượng Cổng VETO (`return None`) Theo Từng Scanner

| Tên Scanner | File Nguồn | Số lệnh `return None` trong code | Số Cổng Logic `AND` Thực Tế (Mỗi Chiều) | Danh sách các Cổng VETO tuần tự (Hard Gates) |
| :--- | :--- | :---: | :---: | :--- |
| **`TrendPBScanner`** | [`trend_pb.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L60-L275) | **22** | **13 điều kiện** | 1. NaN Guard ([`L60`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L60))<br>2. `\|kama_slope\| >= slope_thresh` ([`L65`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L65))<br>3. `squeeze <= max_squeeze \|\| is_continuation_flag` ([`L79`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L79))<br>4. Dow Structure `close >= dow_floor` ([`L115`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L115))<br>5. Impulse Validity `imp_ceiling > imp_floor` ([`L124`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L124))<br>6. Retracement Ratio `retrace_ratio <= max_retracement_ratio` ([`L129`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L129))<br>7. Wave Velocity `wave_cmo >= min_wave_cmo` ([`L136`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L136))<br>8. Money Flow `cmf_val >= min_cmf_trend` ([`L143`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L143))<br>9. KAMA Box `delta_kama in [-inval_floor, max_dist]` ([`L151`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L151))<br>10. Boundary Z `z_score <= max_boundary_z` ([`L156`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L156))<br>11. Oscillator Cooldown `stoch_k <= stoch_thresh && rsi <= rsi_max_cap` ([`L162`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L162))<br>12. Micro Hook & CLV `cmo >= prev_cmo && clv >= min_clv` ([`L167`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L167))<br>13. Soft Score `score_long >= min_activation_score` ([`L176`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L176)) |
| **`MomentumIgnitionScanner`** | [`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L42-L232) | **14** | **13 điều kiện** | 1. `i > 0` ([`L42`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L42))<br>2. NaN Guard BB Mom ([`L56`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L56))<br>3. Prior Squeeze `squeeze[i-1] >= min_squeeze` ([`L64`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L64))<br>4. Discrete Rising Edge `close > bb_mom_u && prev_close <= prev_bb_mom_u` ([`L70-74`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L70-L74))<br>5. NaN Guard ATR/RSI/Vol ([`L81`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L81))<br>6. Positive Volume Anomaly `raw_vol_z > 0.0` ([`L94`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L94))<br>7. Ignition Span `candle_range >= min_range_mult * atr` ([`L104`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L104))<br>8. Body Color `close > open` ([`L111`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L111))<br>9. CLV Guard `clv >= min_clv` ([`L111`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L111))<br>10. Macro Slope Guard `kama_slope >= -max_adverse` ([`L129`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L129))<br>11. Extension Ceiling `close - bb_mom_u <= atr * max_ext` ([`L151`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L151))<br>12. Soft Score `raw_score >= min_activation_score` ([`L188`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L188))<br>13. Macro BB Headroom R:R `(bb_macro_u - close) / (close - raw_sl) >= min_rr` ([`L218`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L218)) |
| **`RangeOscScanner`** | [`range_osc.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L39-L275) | **16** | **12 điều kiện** | 1. `lookback >= 10` ([`L39`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L39))<br>2. Price NaN Guard ([`L47`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L47))<br>3. Box Finite `vah > val` ([`L67`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L67))<br>4. Economic Box Height `box_height >= max(min_box_atr*ATR, 3*friction*close)` ([`L79`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L79))<br>5. Dead Zone Guard `\|delta_norm\| >= dead_zone` ([`L91`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L91))<br>6. Inside-Box & CLV `close >= val && clv >= min_clv` ([`L133`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L133))<br>7. Schmitt Touch Counter `lower_touches <= max_touches` ([`L150`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L150))<br>8. 3-Bar Anti-Breakout Volume Veto ([`L156-169`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L156-L169))<br>9. KAMA Slope Guard `kama_slope >= -max_adverse` ([`L172`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L172))<br>10. Coupled Score `raw_score >= max(min_score, 0.5*(dead_zone + min_clv))` ([`L177`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L177))<br>11. Cross-Box R:R Gate `(vah - close) / (close - sl) >= min_rr` ([`L192`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L192)) |
| **`ReversalScanner`** | [`reversal.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L47-L195) | **11** | **14 điều kiện** | 1. `i > 0` ([`L47`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L47))<br>2. Chaos Veto `chaos_val <= max_chaos` ([`L60`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L60))<br>3. NaN Guard ([`L76`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L76))<br>4. Displacement `\|close - kama_mid\| >= min_disp * atr` ([`L85`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L85))<br>5. Z-Score & Side `z_score < 0.0 && close < kama_mid` ([`L105`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L105))<br>6. CLV `clv >= min_clv` ([`L109`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L109))<br>7. Excess Wick `lower_wick_ratio >= min_wick_ratio` ([`L109`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L109))<br>8. MFI Exhaustion `mfi <= mfi_thresh` ([`L109`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L109))<br>9. KAMA Slope `kama_slope >= -max_slope` ([`L110`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L110))<br>10. Dual Macro ADX `!(kama_slope < 0.0 && adx >= max_adx)` ([`L110`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L110))<br>11. Dual-bar Absorption `close >= open \|\| close > prev_mid` ([`L119-121`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L119-L121))<br>12. Dual-bar Floor `low >= prev_low \|\| clv >= min_clv` ([`L120-121`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L120-L121))<br>13. Soft Score `score >= min_score` ([`L169`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L169))<br>14. R:R Hurdle `\|kama_mid - close\| / \|close - sl\| >= min_rr` ([`L193`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L193)) |
| **`AbsorptionScanner`** | [`absorption.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L45-L205) | **9** | **14 điều kiện** | 1. `i >= 1` ([`L45`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L45))<br>2. NaN & ATR Guard ([`L56`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L56), [`L68`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L68))<br>3. Positive Volume `raw_vol_z > 0.0` ([`L75`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L75))<br>4. Min Frictional BB Width `bb_width >= raw_atr + 2*friction*close` ([`L86`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L86))<br>5. Soft Score `raw_score >= min_activation_score` ([`L99`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L99))<br>6. Wick Depth `pct_b_low <= max_bound` ([`L137`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L137))<br>7. CLV Guard `clv >= min_clv` ([`L138`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L138))<br>8. Lower Band Reclaim `pct_b_close >= 0.0` ([`L139`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L139))<br>9. Ceiling Cap `pct_b_close <= max_bound + spring_tol` ([`L140`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L140))<br>10. Midline Cap `close <= bb_middle` ([`L141`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L141))<br>11. MFI Oversold `curr_mfi <= mfi_thresh` ([`L142`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L142))<br>12. MFI Hook `curr_mfi > prev_mfi` ([`L143`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L143))<br>13. KAMA Deceleration `curr_kama_slope - prev_kama_slope > 0.0` ([`L144`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L144))<br>14. Macro Slope Guard `kama_slope >= -max_adverse` ([`L169`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L169)) |

---

### 1.2. Chứng Minh Toán Học: Tại Sao Tổ Hợp 11–14 Cổng `AND` Gây "Chết Đói Tín Hiệu" Hoặc "Vào Lệnh Đỉnh Sóng Hồi"?

#### A. Xác Suất Giao Cắt Tổ Hợp (`Combinatorial Intersection Collapse`)
Giả sử một Scanner có $K = 12$ cổng điều kiện nhị phân $C_1, C_2, \dots, C_{12}$. Ngay cả khi từng điều kiện riêng lẻ có xác suất xảy ra khá hợp lý trong một chế độ thị trường là $p_k \approx 0.50$:
$$P\left(\bigcap_{k=1}^{12} C_k\right) = \prod_{k=1}^{12} P(C_k \mid C_1, \dots, C_{k-1})$$
- Nếu các điều kiện độc lập: $0.50^{12} = 0.000244$ (**1 trên 4,096 nến 1m**, tức trung bình ~3 ngày mới có 1 nến thỏa mãn).
- Nhưng thực tế tồi tệ hơn nhiều: các điều kiện trong Scanner **tương quan nghịch pha (Anti-Correlated / Mutually Antagonistic)** giữa đạo hàm bậc 0 (vị trí giá rẻ), đạo hàm bậc 1 (vận tốc xu hướng dương) và đạo hàm bậc 2 (gia tốc đảo chiều tức thời), khiến xác suất giao cắt thực tế sụt xuống tiệm cận $0$.

#### B. Căn Bệnh Chí Tử: Sai Lệch Vi Phân Trên Chuỗi Bậc Thang Đa Khung Thời Gian (`MTF Step-Function Derivative Bug` trong [`absorption.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L114-L144))
Hãy nhìn vào [`absorption.rs:114-144`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L114-L144):
```rust
let curr_kama_slope = matrix.kama_slope_atr.get(i).copied().unwrap_or(0.0);
let prev_kama_slope = matrix.kama_slope_atr.get(i - 1).copied().unwrap_or(0.0);
let kama_deceleration = curr_kama_slope - prev_kama_slope;

let curr_mfi = sensors.mfi.get(i).copied().unwrap_or(50.0);
let prev_mfi = sensors.mfi.get(i - 1).copied().unwrap_or(curr_mfi);
// ...
&& curr_mfi > prev_mfi
&& kama_deceleration > 0.0
```
- **Thực tế kiến trúc MTF Resampling:** Trong Helios V3, `kama_slope_atr` và `mfi` thường được tính trên khung thời gian lớn hơn (ví dụ 5m, 15m hoặc 1h) rồi ánh xạ (forward-fill) xuống mảng 1m `i`.
- Trên trục 1m, một chỉ báo khung $M$ phút là một **hàm bậc thang (Step Function)**: trong $M - 1$ cây nến 1m giữa kỳ, giá trị tại `i` và `i - 1` **hoàn toàn bằng nhau**:
  $$\text{curr\_kama\_slope}[i] = \text{prev\_kama\_slope}[i-1] \implies \text{kama\_deceleration} = 0.0$$
  $$\text{curr\_mfi}[i] = \text{prev\_mfi}[i-1] \implies \text{curr\_mfi} > \text{prev\_mfi} \text{ là FALSE!}$$
- **Hệ quả toán học:**
  1. Nếu `kama` hoặc `mfi` chạy ở khung 15m, thì điều kiện `kama_deceleration > 0.0` và `curr_mfi > prev_mfi` **tự động bị khóa chết (`FALSE`) ở 14/15 cây nến 1m (93.3% thời gian)!** Nó chỉ có thể khác 0 tại đúng cây nến 1m giaoפר ranh giới đóng nến 15m.
  2. Ngay cả khi chạy trên chuỗi trượt 1m, việc ép cả 3 sự kiện vi mô tức thời:
     - Râu nến vừa nhúng thủng biên dưới (`pct_b_low <= max_bound`)
     - Đóng cửa rút chân xanh (`clv >= min_clv`, `pct_b_close >= 0.0`)
     - Đồng thời ngay tại cây nến 1m đó, cả `MFI` (14 chu kỳ) lẫn `kama_slope` (đạo hàm của đường trung bình thích ứng có độ trễ lớn) đều phải lập tức đổi chiều (`> prev`)
     là một **nghịch lý độ trễ pha (Phase Lag Paradox)**:
     - Tại cây nến $i$ vừa quét râu xuống đáy thấp mới (`low` rất thấp), Typical Price $\frac{H+L+C}{3}$ của nến $i$ thường vẫn thấp hơn nến $i-1$, làm dòng tiền âm và `curr_mfi <= prev_mfi`!
     - Để `curr_mfi > prev_mfi` và `kama_deceleration > 0.0` kịp phản ứng, giá phải hồi lên thêm 2–3 cây nến nữa ($i+2, i+3$). Nhưng ở nến $i+2, i+3$, đáy `low` không còn nhúng xuống dưới `pct_b_low <= max_bound` nữa (hoặc `close` đã vượt `max_bound + spring_tol`), nên lại bị VETO bởi cổng vị trí!

---

## 2. SỰ XUNG ĐỘT GIỮA CÁC TẦNG CHỈ BÁO TRONG TỪNG SCANNER

### 2.1. Giải Phẫu [`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs)

#### A. Xung Đột Chế Độ Giữa `prior_squeeze < min_squeeze` Với `Trending` và `Breakout`
Tại [`momentum_ignition.rs:62-66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L62-L66):
```rust
let prior_squeeze = matrix.squeeze_intensity.get(prev_i).copied().unwrap_or(0.0);
let min_squeeze = mom_cfg.squeeze_threshold.clamp(0.05, 0.95);
if prior_squeeze < min_squeeze {
    return None;
}
```
1. **Mâu thuẫn với chế độ `Breakout` của Gatekeeper:**
   - Gatekeeper phân loại thị trường sang `MarketRegime::Breakout` khi dải băng đã bung nở (`squeeze <= breakout_squeeze_threshold`).
   - Thế nhưng `MomentumIgnitionScanner` lại bắt buộc `squeeze_intensity[i-1] >= min_squeeze` (tức là đòi hỏi độ nén cao)!
   - Vì `squeeze_intensity` được tính trên khung MTF (15m), nó biến thiên chậm và liên tục. Khi thị trường được Gatekeeper dán nhãn `Breakout` (`squeeze` thấp), thì `squeeze[i-1]` (cách đó 1 phút) cũng thấp gần như y hệt $\rightarrow$ `prior_squeeze < min_squeeze` kích hoạt VETO!
2. **Mâu thuẫn với chế độ `Trending`:**
   - Trong `Trending`, biến động đã mở rộng nên `squeeze_intensity` luôn ở mức thấp ($\approx 0.0 - 0.2$). Do đó cổng `prior_squeeze < min_squeeze` khóa mõm hoàn toàn `MomentumIgnitionScanner` trong suốt xu hướng, trừ phi `squeeze_threshold` bị GA ép xuống sàn `0.05` (làm vô nghĩa bộ lọc).

#### B. Cái Bẫy Mua Đỉnh / Bán Đáy Của Rising-Edge Close Breakout ([`L70-74`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L70-L74), [`L104`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L104), [`L111`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L111))
Để phát tín hiệu Long, cây nến $i$ phải đồng thời:
- `prev_close <= prev_bb_mom_u` và `close > bb_mom_u` ([`L70`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L70))
- `candle_range >= min_range_mult * atr` ([`L104`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L104), mặc định $\ge 0.60 \times \text{ATR}$)
- `close > open && clv >= min_clv` ([`L111`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L111))
- Đồng thời điểm số `raw_score` ([`L186`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L186)) thưởng điểm tối đa cho `f_body = (close - open) / candle_range` và `f_rsi`.

**Hệ quả Vi Cấu Trúc Thị Trường (Market Microstructure):**
- Để vượt qua cả `close > bb_mom_u`, `candle_range >= 0.6 ATR` và `raw_score >= min_activation_score`, cây nến 1m tại $i$ bắt buộc phải là một **cây nến Marubozu phóng đại (Expansion Spike)** đã đi hết biên độ xung lực ngắn hạn.
- Mua tại giá `close` của cây nến phóng đại vượt biên Bollinger Band trên khung 1m chính là **mua ngay tại đỉnh cục bộ của cú quét thanh khoản (Exhaustion / Stop-Hunt Spike)**. Ngay sau cây nến bung mạnh vượt BB, các thuật toán Market Maker trên Binance Futures thường xuyên thực hiện nhịp *Mean-Reversion Snapback* (test lại biên BB hoặc quét ngược xuống đáy nến bùng nổ `low[i]`), cán đứt Stop Loss trước khi giá kịp đi tiếp.

---

### 2.2. Giải Phẫu [`absorption.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs)

#### Tại Sao `absorption.rs` Hoàn Toàn Tê Liệt Trong Uptrend (`Trending` / `Breakout`) Và Chỉ Đánh Ngược Xu Hướng?
Hãy xét tổ hợp điều kiện Long tại [`absorption.rs:137-144`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L137-L144):
```rust
let signal_type = if pct_b_low <= max_bound 
    && clv >= min_clv 
    && pct_b_close >= 0.0 
    && pct_b_close <= (max_bound + spring_tol) 
    && close <= bb_middle 
    && curr_mfi <= mfi_thresh 
    && curr_mfi > prev_mfi 
    && kama_deceleration > 0.0
```
1. **Bản chất vị trí trong Uptrend (`Trending` / `Breakout`):**
   - Khi thị trường đang trong Uptrend hoặc Breakout tăng, hành vi giá bám dải trên Bollinger Band ($\text{Close} \in [\text{BB\_middle}, \text{BB\_upper}]$, tức $\%B \in [0.5, 1.2]$) và dòng tiền `MFI` duy trì ở vùng khỏe ($50 - 80$).
   - Các nhịp hấp thụ thuận xu hướng (Bullish Flag / High-Tight Consolidation) diễn ra **phía trên `bb_middle`**.
   - Thế nhưng cổng Long của `absorption.rs` lại bắt buộc:
     - `close <= bb_middle` (Giá phải nằm ở nửa dưới Bollinger Band)
     - `pct_b_low <= max_bound` (Mặc định $\le 0.40$, gần biên dưới `bb_lower`)
     - `curr_mfi <= mfi_thresh` (Mặc định $\le 35.0$, tức dòng tiền đã bị xả về vùng quá bán!)
2. **Hệ quả:**
   - Trong một Uptrend khỏe, **Lệnh Long của `absorption.rs` bị khóa 100%** vì giá không bao giờ sập xuống dưới `bb_middle` kèm `MFI <= 35`.
   - Ngược lại, trong Uptrend khỏe (khi giá ở trên `bb_middle`, `pct_b_high >= 1.0 - max_bound`, `curr_mfi >= 65`), nhánh **Short** ([`L147-155`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L147-L155)) lại được kích hoạt ngay khi có 1 nhịp chững lại nhẹ (`kama_deceleration < 0.0`) nếu `kama_slope` chưa vượt `max_adverse_slope`!
   - Tức là: Thay vì "gom hàng thuận xu hướng", `absorption.rs` thực chất là một **bộ bắt đáy / chặn đỉnh ngược pha ngắn hạn (Counter-Trend Band Fade)** đội lốt tên gọi Absorption!

---

### 2.3. Giải Phẫu [`trend_pb.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs)

#### Nghịch Lý Giữa "Độ Sâu Hạ Nhiệt Vi Mô" và "Sức Mạnh Sóng Vĩ Mô" ([`L114-169`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L114-L169))
Để vào một lệnh Pullback Long, giá phải vượt qua 9 hàng rào liên tiếp từ [`L114`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L114) đến [`L169`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L169). Hãy xem sự xung đột trực diện giữa các chỉ báo này:

1. **Xung đột 1: `stoch_k <= stoch_thresh` ([`L162`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L162)) + `f_dist` gần `kama_mid` ([`L150-152`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L150-L152)) VS. `wave_cmo >= min_wave_cmo` ([`L136`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L136)) & `cmf_val >= min_cmf_trend` ([`L143`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L143))**
   - Để `stoch_trend_k` hạ nhiệt sâu xuống dưới `stoch_pullback_thresh` (ví dụ $< 30$) và giá lùi từ đỉnh sóng về sát đường trung bình `kama_mid` (để `delta_kama <= max_dist` và điểm `f_dist = sat_proximity(delta_kama.abs(), max_dist)` đủ cao), thị trường bắt buộc phải trải qua **một chuỗi nến đỏ giảm giá rõ rệt**.
   - Nhưng trong chuỗi nến đỏ giảm giá đó:
     - Chande Momentum Oscillator của sóng (`cmo_trend_wave = (SumUp - SumDown) / (SumUp + SumDown)`) sẽ sụt giảm mạnh (thậm chí âm) vì tổng biên độ giảm `SumDown` chiếm ưu thế trong cửa sổ ngắn hạn $\rightarrow$ **Dính VETO tại [`L136`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L136) (`wave_cmo < pb_cfg.min_wave_cmo`)!**
     - Chaikin Money Flow (`cmf_trend`), vốn tích lũy $\text{CLV} \times \text{Volume}$, cũng sẽ giảm xuống âm khi các nến pullback đóng cửa ở nửa dưới $\rightarrow$ **Dính VETO tại [`L143`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L143) (`cmf_val < pb_cfg.min_cmf_trend`)!**

2. **Xung đột 2: `retrace_ratio <= max_retracement_ratio` ([`L128-130`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L128-L130)) VS. `delta_kama <= max_dist` ([`L150-152`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L150-L152))**
   - Khi một sóng đẩy (Impulse Wave) mới bứt phá mạnh, đường `kama_mid` (đặc biệt trên khung lớn) nằm khá sâu phía dưới (gần `imp_floor` hoặc mức Fibo $0.618 - 0.786$ của sóng đẩy).
   - Nếu giá chỉ hồi nhẹ $30\% - 38.2\%$ (`retrace_ratio` nhỏ, thỏa mãn [`L129`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L129)), thì giá vẫn còn nằm lơ lửng rất xa phía trên `kama_mid` $\rightarrow$ `delta_kama > max_dist` $\rightarrow$ **Dính VETO "Floating Ghost Pullback" tại [`L151`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L151)!**
   - Ngược lại, nếu chờ giá chạm hẳn về `kama_mid` (để `delta_kama` nhỏ và `f_dist` cao), thì `retrace_ratio` đã vượt ngưỡng `max_retracement_ratio` (hoặc chọc thủng `dow_floor` gần nhất tại [`L115`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L115)) $\rightarrow$ **Dính VETO tại [`L115`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L115) hoặc [`L129`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L129)!**

3. **Xung đột 3: `stoch_k <= stoch_thresh` ([`L162`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L162)) VS. `clv >= pb_cfg.min_clv` ([`L167`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L167)) và `f_stoch` ([`L172`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L172))**
   - Tại [`L172`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L172): `f_stoch = sat_proximity(stoch_k, stoch_thresh)` đạt điểm cao nhất khi `stoch_k` gần `0.0` (tức giá đóng cửa sát đáy thấp nhất của cửa sổ Stochastic).
   - Nhưng tại [`L167`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L167) và [`L173`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L173), Scanner lại đòi hỏi `clv >= min_clv` và thưởng điểm khi `clv` tiến về `+1.0` (tức giá đóng cửa sát đỉnh cây nến)!
   - Khi cây nến 1m bật tăng mạnh để tạo `clv` cao, nếu Stochastic có chu kỳ ngắn, chính cú đóng nến cao đó sẽ kéo `stoch_k` vọt lên trên `stoch_thresh` (hoặc làm tụt điểm `f_stoch` và `f_dist`), khiến lệnh bị trượt qua ngưỡng `score_long >= min_activation_score`.

---

### 2.4. Giải Phẫu [`reversal.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs) & [`range_osc.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs): Tại Sao Bị Lừa Vào Lệnh Sớm Và Cán SL Liên Tiếp?

#### A. `reversal.rs`: Cái Bẫy "Bắt Dao Rơi Nến Đầu Tiên" & Biểu Thức Logic Thừa (Redundant Boolean Trap)
1. **Lỗ hổng biểu thức logic tại [`reversal.rs:120`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L120) và [`L141`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L141):**
   Hãy nhìn dòng [`L109`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L109) và [`L120`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L120):
   ```rust
   // Dòng 109: Đã bắt buộc clv >= min_clv (nếu clv < min_clv thì đã return None!)
   if clv < min_clv || lower_wick_ratio < min_wick_ratio || mfi > mfi_thresh ... {
       return None;
   }
   // Dòng 120:
   let floor_held = low_price >= prev_low || clv >= min_clv;
   ```
   - Vì dòng `109` đã đảm bảo `clv >= min_clv` luôn là `TRUE`, nên ở dòng `120`, biểu thức `low_price >= prev_low || clv >= min_clv` **LUÔN LUÔN BẰNG `TRUE` (100% Tautology / Dead Guard)!**
   - Tương tự ở nhánh Short ([`L130`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L130) & [`L141`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L141)): `ceiling_held = high_price <= prev_high || clv <= -min_clv` cũng **luôn luôn bằng `TRUE`**!
   - **Hậu quả thực chiến:** Cốt lõi của "Wyckoff Spring Confirmation" (đòi hỏi nến thứ 2 phải giữ được đáy `low_price >= prev_low` để chứng minh lực xả đã ngừng tạo đáy mới) **hoàn toàn bị vô hiệu hóa**! Chỉ cần 1 cây nến đơn lẻ đang cắm đầu tạo đáy mới (`low_price < prev_low`) nhưng có râu rút chân nhẹ lúc đóng nến 1m (`close >= open`, `clv >= min_clv`), `ReversalScanner` sẽ lập tức nhảy vào bắt dao rơi ngay giữa sóng xả Climax!
2. **Cơ chế Cán SL Liên Tiếp (Serial Stop-Out Cascade) trong `reversal.rs`:**
   - Khi thị trường xảy ra một đợt bán tháo mạnh (Liquidation Cascade), `z_score` âm sâu ($< -2.5$), `displacement` rất lớn, `vol_ratio` cao vọt $\rightarrow$ Điểm `score` ([`L165`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L165)) đạt cực đại ($\approx 1.0$).
   - Trong một sóng giảm mạnh trên khung 15m/1h, trên khung 1m sẽ liên tục xuất hiện các cây nến "nghỉ lấy hơi" (Dead-Cat Bounce 1 phút có râu dưới và `close >= open`).
   - Vì `floor_held` bị hỏng (luôn `true`) và `kama_slope` trên khung lớn có độ trễ (chưa kịp vượt `-max_slope = -0.40`), `ReversalScanner` sẽ vào Long ngay ở cây nến chững lại đầu tiên, đặt SL ngay dưới râu nến đó (`low - wick_buffer`, [`L178`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L178)).
   - Chỉ 1–2 phút sau, sóng xả tiếp tục đâm thủng `low` $\rightarrow$ Cán SL lần 1. Tạo đáy mới sâu hơn, lại xuất hiện 1 cây nến rút chân 1m $\rightarrow$ Vào Long lần 2 $\rightarrow$ Cán SL lần 2!

#### B. `range_osc.rs`: Cái Bẫy "Hộp Trượt Tự Xóa Ký Ức" (`Rolling Box Amnesia`) & Neo SL Sát Biên Đang Vỡ
1. **Hộp 40 nến 1m quá ngắn và tự dời biên theo giá (`Rolling Lookback Drift` tại [`range_osc.rs:59-65`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L59-L65)):**
   - `RangeOscScanner` quét `vah = max(High)` và `val = min(Low)` trên cửa sổ `[i - lookback .. i - 1]` (mặc định `box_lookback = 40` nến 1m, tức chỉ 40 phút).
   - Khi thị trường bắt đầu rỉ máu giảm dần (Slow Bleed / Grinding Downtrend — độ dốc `kama_slope` âm nhẹ chưa vượt `-max_adverse`), cứ mỗi khi giá phá đáy `val` cũ và đi xuống:
     - Chỉ ngay cây nến sau ($i+1$), cái đáy mới vừa phá đó lại nằm trong cửa sổ `[i - lookback .. i - 1]` và **trở thành `val` mới của hộp!**
     - Đồng thời, do `val` vừa dời xuống thấp hơn, bộ đếm `lower_touches` ([`L136-147`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L136-L147)) quét lại vùng `val_mới + 0.15 * box_height` sẽ **reset số lần chạm về 1** (vì các đáy cũ cách đó 20 phút giờ nằm cao hơn `zone_lower` mới)!
   - **Hệ quả:** Bộ đếm `max_boundary_touches` hoàn toàn mất tác dụng khi biên hộp bị đẩy trượt xuống! Mỗi bậc thang giảm giá lại được nhận diện nhầm là "chạm đáy hộp lần 1" $\rightarrow$ Liên tục bắt đáy Long trong một xu hướng giảm rỉ máu và bị cán SL liên hoàn.
2. **Định kiến Kẹp R:R (`R:R Squeeze Bias` tại [`L189-194`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L189-L194)):**
   - Để đạt同時 2 điều kiện: `clv >= min_clv` (nến đóng cao) VÀ `(vah - close) / (close - sl) >= min_rr`, cây nến $i$ **bắt buộc phải có biên độ rất nhỏ (nến ngắn sát đáy `val`)**.
   - Nếu có một cú quét thanh khoản thực sự (Spring râu dài rồi rút chân mạnh lên), thì `close - sl` rất lớn $\rightarrow$ `reward / risk < min_rr` $\rightarrow$ Bị VETO!
   - Ngược lại, khi một cây nến nhỏ xíu lờ đờ nằm sát đáy `val` (chưa hề có cú rũ bỏ thanh khoản nào, lực cầu yếu ớt), thì `close - sl` cực nhỏ $\rightarrow$ `reward / risk` rất cao $\rightarrow$ Được duyệt vào lệnh! Và vì `sl = min(low[i], low[i-1]) - buffer` nằm ngay sát mép biên `val`, chỉ cần giá nhúng nhẹ qua `val` để quét thanh khoản ở phút tiếp theo là lệnh bị cán SL ngay lập tức!

---

## 3. CHẤT LƯỢNG ĐIỂM VÀO & NEO SL/TP CỦA TỪNG SCANNER

### 3.1. Bảng Đối Chiếu Toàn Diện Vị Trí Giá Vào (`close`), `suggested_sl` và `suggested_tp`

| Scanner | Điều Kiện Giá Vào (`close[i]`) | Công Thức `suggested_sl` (Trước Sanitize) | Công Thức `suggested_tp` | Cổng R:R Nội Tại | Khuyết Tật Cấu Trúc Điểm Vào & SL/TP |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`TrendPBScanner`**<br>([`trend_pb.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L178-L187)) | Đóng nến xanh thuận xu hướng (`clv >= min_clv`, `cmo >= prev_cmo`) trong hộp `kama_mid`. | **Long:** `dow_floor.min(low) - buffer`<br>**Short:** `dow_ceiling.max(high) + buffer`<br>(`buffer = atr * struct_sl_buffer_atr`) | `None` (Ủy quyền cho Trailing SL) | **Không có** | **Bất đối xứng SL quá rộng:** Dù comment ở [`L21`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L21) ghi `low.min(kama_mid) - buffer`, nhưng code thực tế ở [`L178`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L178) lại lấy `dow_floor.min(low) - buffer`. Nếu đáy cấu trúc `dow_floor` nằm xa phía dưới, khoảng cách SL bị kéo giãn rất rộng trong khi không có cổng kiểm tra R:R tối thiểu. |
| **`MomentumIgnitionScanner`**<br>([`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L196-L248)) | Đóng nến vượt ngoài biên BB vi mô (`close > bb_mom_u`), thân nến đặc, biên độ $\ge 0.6 \times \text{ATR}$, `clv >= min_clv`. | **Long:** `low[i] - buffer`<br>**Short:** `high[i] + buffer`<br>(`buffer = atr * struct_sl_buffer_atr`) | `None` (Nhưng dùng `bb_macro` để lọc R:R) | `(bb_macro_u - close) / (close - raw_sl) >= min_rr` ([`L218`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L218)) | **Nghịch lý Tự Phạt Nến Mạnh:** Nến bứt phá càng mạnh (`candle_range` lớn, `close` cao) thì mẫu số `risk_dist = close - (low - buffer)` càng phình to, còn tử số `reward_dist = bb_macro_u - close` càng bé lại $\rightarrow$ Những cú Breakout uy lực nhất bị cổng [`L218`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L218) VETO, chỉ giữ lại những nến vừa nhú qua `bb_mom_u` dễ bị tụt lại (Bull/Bear Trap). |
| **`RangeOscScanner`**<br>([`range_osc.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L183-L202)) | Trong vùng biên `15% - 37.5%` của hộp 40 nến (`\|delta_norm\| >= dead_zone`), `clv >= min_clv`. | **Long:** `low.min(low[i-1]) - buffer`<br>**Short:** `high.max(high[i-1]) + buffer` | **Long:** `Some(vah)`<br>**Short:** `Some(val)` | `(tp - close) / (close - sl) >= min_rr` ([`L192`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L192)) | **TP ảo tưởng & SL sát mép:** Đặt TP tận biên đối diện `vah`/`val`, nhưng trong thị trường đi ngang hoặc nghiêng nhẹ, giá thường quay đầu ngay tại trục giữa `POC`. Trong khi đó SL đặt ngay dưới `low[i], low[i-1]` mà điều kiện vào lệnh lại cấm `close < val` ([`L133`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L133)), khiến SL nằm ngay trong vùng râu quét thanh khoản sát `val`. |
| **`ReversalScanner`**<br>([`reversal.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L173-L203)) | Nến có râu từ chối $\ge 20\%$ (`lower_wick_ratio >= min_wick_ratio`) VÀ đóng cửa gần đỉnh nến (`clv >= min_clv`). | **Long:** `low[i] - wick_buffer`<br>**Short:** `high[i] + wick_buffer` | `Some(kama_mid)` ([`L175`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L175)) | `\|kama_mid - close\| / \|close - sl\| >= min_rr` ([`L193`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L193)) | **Thuế Xác Nhận Kép (Double Confirmation Tax):** Đòi hỏi cả râu dưới dài (`lower_wick_ratio`) LẪN đóng cửa trên cao (`clv >= min_clv`) có nghĩa là `close` đã chạy một quãng rất xa từ `low` về phía `kama_mid`. Kết quả là phần lớn quãng đường hồi quy về `kama_mid` đã bị chính cây nến tín hiệu ăn mất! |
| **`AbsorptionScanner`**<br>([`absorption.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L180-L202)) | `pct_b_close` bị kẹp cứng trong `[0.0, max_bound + spring_tol]` và `close <= bb_middle`, `clv >= min_clv`. | **Long:** `low[i] - buffer`<br>**Short:** `high[i] + buffer` | `None` (Ủy quyền cho Trailing SL) | **Không có** | **Hộp Kẹp Nghẹt Thở (`pct_b_close` Squeeze Trap):** `low` phải $\le \text{max\_bound}$, đóng cửa phải rút chân (`clv >= min_clv`), nhưng `pct_b_close` lại không được vượt quá `max_bound + spring_tol`. Nếu nến hấp thụ rút chân mạnh (Spring thật), `pct_b_close` vượt trần `max_bound + spring_tol` $\rightarrow$ Bị VETO! Chỉ những nến rút chân yếu ớt nằm bẹp dưới đáy mới lọt qua, dẫn đến dễ bị đâm thủng `low[i] - buffer` ở nến sau. |

---

### 3.2. Phân Tích Toán Học Về "Thuế Xác Nhận" (`Confirmation Tax`) Trên Cả 5 Scanners

Trên mọi Scanner, điều kiện bắt buộc để kích hoạt Long là:
$$\text{CLV}_i = \frac{2 \cdot \text{Close}_i - \text{High}_i - \text{Low}_i}{\text{High}_i - \text{Low}_i} \ge c_{\min} \quad (c_{\min} \in [0.20, 0.50])$$
Từ công thức này, vị trí giá vào lệnh $\text{Close}_i$ so với đáy cây nến $\text{Low}_i$ luôn thỏa mãn:
$$\text{Close}_i - \text{Low}_i = \frac{1 + \text{CLV}_i}{2} \cdot R_i \ge \frac{1 + c_{\min}}{2} \cdot R_i \quad \text{với } R_i = \text{High}_i - \text{Low}_i$$
- Với $c_{\min} = 0.40$, nhà giao dịch luôn phải mua cao hơn đáy nến ít nhất **$70\%$ chiều dài cây nến** ($0.70 \cdot R_i$).
- Khi kết hợp với việc điểm số `raw_score` ưu tiên $\text{CLV}_i \to 1.0$, hệ thống luôn chọn những cây nến mà $\text{Close}_i \approx \text{High}_i$.
- Lúc này, khoảng cách Stop Loss thực tế là:
  $$\Delta \text{SL} = (\text{Close}_i - \text{Low}_i) + \text{buffer} \approx R_i + \text{buffer}$$
- **Mâu thuẫn chí tử:**
  1. Nếu cây nến tín hiệu có biên độ lớn ($R_i = 1.5 \cdot \text{ATR}$ — nến rút chân/bứt phá thật sự có dòng tiền): Bạn phải mua ở đỉnh cây nến (mất đi $1.5 \cdot \text{ATR}$ lợi thế giá), chịu một cái SL rộng ($1.5 \cdot \text{ATR} + \text{buffer}$), và hầu hết bị các cổng R:R nội tại (`reversal.rs:193`, `range_osc.rs:192`, `momentum_ignition.rs:218`) **tự động VETO** vì $\Delta \text{TP} / \Delta \text{SL} < \text{min\_rr}$!
  2. Nếu cây nến tín hiệu có biên độ nhỏ ($R_i = 0.25 \cdot \text{ATR}$ — nến nhiễu thanh khoản thấp): Khoảng cách $\Delta \text{SL}$ rất hẹp nên dễ dàng lọt qua cổng R:R, nhưng vì đây không phải là nến hấp thụ/đảo chiều thực sự, giá chỉ cần dao động ngẫu nhiên $0.3 \cdot \text{ATR}$ ở phút tiếp theo là **quét đứt SL**!

---

## 4. KẾT LUẬN PHÁP Y (ROOT CAUSE VERDICT)

1. **Tại sao Ít Lệnh (Low Trade Frequency)?**
   - Do **11–14 cổng `AND` tuần tự** trong mỗi Scanner, đặc biệt là việc trộn lẫn chỉ báo MTF bậc thang (`curr_mfi > prev_mfi`, `kama_deceleration > 0.0` trong [`absorption.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L142-L144)) và các điều kiện triệt tiêu lẫn nhau (`stoch_k` thấp + `delta_kama` nhỏ nhưng đòi `wave_cmo` và `cmf_trend` cao trong [`trend_pb.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L136-L164); `prior_squeeze` cao trong chế độ `Breakout` ở [`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L64)).
2. **Tại sao Vào Lệnh Trễ / Giá Kém (Poor & Late Entries)?**
   - Do lạm dụng đồng thời `CLV >= min_clv` (ép mua sát đỉnh nến `High[i]`) và chờ mọi bộ lọc chậm xác nhận đồng pha, khiến giá vào lệnh luôn chịu **Thuế Xác Nhận (Confirmation Tax)** từ $0.7 R_i$ đến $1.0 R_i$.
3. **Tại sao Thua Liên Tiếp (Consecutive Losses)?**
   - **Chọn lọc ngược (Adverse Selection) của cổng R:R + Neo SL chân nến:** Các cổng R:R nội tại và trần kẹp (`pct_b_close <= max_bound + spring_tol`) vô tình **loại bỏ những cây nến đảo chiều/bứt phá có biên độ mạnh thật sự**, và **chỉ cho phép vào lệnh ở những cây nến biên độ hẹp** (SL cực sát mép râu nến).
   - Cộng thêm lỗi **Tautology `floor_held` luôn `true`** tại [`reversal.rs:120`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L120) và **Hộp trượt 40 nến tự xóa bộ đếm chạm** tại [`range_osc.rs:59-65`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L59-L65), hệ thống liên tục bắt dao rơi ở các nhịp chững 1 phút và bị quét SL dây chuyền.

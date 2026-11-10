# magnet NOTE 03: Phân Loại Hệ Thống Hành Vi Thực Tế Của `AbsorptionScout` (`absorption.rs`) Qua Cả 3 Chế Độ

> **Loại tài liệu:** Note nghiên cứu & kiểm toán thực trạng (Working Note).
> **Phạm vi hoạt động:** Là Playbook **duy nhất** được `Arbiter` cấp quyền hoạt động trong **cả 3 chế độ vĩ mô: `RangeBound`, `Trending`, và `Breakout`** ([`arbiter.rs:203, 221, 234`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L203)).
> **Nguồn đối chiếu:** [`notes/32`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/32_absorption_behavioral_ontology_and_scanner_gap_audit.md) và mã nguồn thực tế [`absorption.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs).

---

## 1. Bản Chất Vật Lý Của `Absorption` Và Lý Do Nó Tồn Tại Ở Cả 3 Chế Độ

* **Định nghĩa Vật lý Sổ lệnh (Orderbook Physics):** Hấp thụ (`Absorption`) xảy ra khi phe chủ động (Aggressive Market Orders) tung ra một khối lượng giao dịch khổng lồ (`vol_z_score` cao), nhưng **không thể đẩy giá đi xa theo hướng khớp lệnh** (biên độ nến hẹp tương đối so với Volume, hoặc bị đánh bật rút chân với `CLV` cao) do vấp phải tường lệnh Limit khổng lồ của dòng tiền tổ chức (Passive Institutional Liquidity).
* **3 Hình Thái Biểu Hiện Khác Nhau Của `Absorption` Trong 3 Chế Độ Thị Trường:**

| Chế Độ Thị Trường | Bản Chất Hành Vi Hấp Thụ Thực Tế | Kỳ Vọng Đường Đi Của Giá Sau Khi Hấp Thụ |
| :--- | :--- | :--- |
| **1. Trong `RangeBound`** *(Accumulation / Distribution at Box Edge)* | Giá nhúng xuống biên dưới (`bb_lower` / $VAL$) hoặc chọc lên biên trên (`bb_upper` / $VAH$) với Volume đột biến nhưng rút chân đóng cửa bên trong dải. Cá mập gom hết hàng xả hoảng loạn của nhỏ lẻ ở biên. | Giá bật ngược từ biên về trung tâm hộp và tiến tới biên đối diện. |
| **2. Trong `Trending`** *(Pullback Absorption / Trend Defense)* | Trong sóng tăng (`Trending` Long), có một nhịp chốt lời xả mạnh về quanh đường trung bình (`bb_middle` / `kama_mid`), nhưng cây nến xả đó nổ Volume cao mà rút chân xanh (`CLV` dương) $\to$ Dòng tiền lớn hấp thụ toàn bộ lực chốt lời để đẩy sóng tiếp. | Giá kết thúc nhịp hồi ngay lập tức và phóng tiếp theo xu hướng chính. |
| **3. Trong `Breakout`** *(Pre-Breakout Coiling / High-Tight Absorption)* | Ngay sát dưới kháng cự vùng nén (`Squeeze`), phe bán cố đạp xuống nhưng mọi lực bán đều bị hấp thụ hết ngay trên đường trung vị (`close >= bb_middle`), tạo các cây nến rút chân liên tiếp ép sát trần trước khi nổ tung. | Giá bứt phá mạnh qua cản để khởi tạo sóng lớn. |

---

## 2. Phát Hiện Cốt Tử Trong Code `absorption.rs` Hiện Tại: "Mở Cửa 3 Chế Độ Nhưng Code Chỉ Cho Phép 1 Chế Độ!"

Khi đối chiếu bảng trên với code thực tế tại [`absorption.rs:137-159`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L137-L159), ta phát hiện ra **nguyên nhân lớn nhất làm `Absorption` bị liệt trong `Trending` và `Breakout`**:

```rust
// Code hiện tại trong absorption.rs:137-146 (Long):
let signal_type = if pct_b_low <= max_bound          // (1) Bắt buộc chạm biên dưới BB 15m (%B <= 0.40)
    && clv >= min_clv                                // (2) Nến rút chân
    && pct_b_close >= 0.0 
    && pct_b_close <= (max_bound + spring_tol) 
    && close <= bb_middle                            // (3) Bắt buộc giá đóng cửa DƯỚI đường giữa BB 15m
    && curr_mfi <= mfi_thresh                        // (4) Bắt buộc MFI quá bán (<= 35)
    && curr_mfi > prev_mfi                           // (5) MFI vừa nhích lên
    && kama_deceleration > 0.0                       // (6) Gia tốc KAMA dương
```

### 🚨 Hệ Lụy Thực Tế Của Đoạn Code Trên:
1. **Trong chế độ `Trending` (Uptrend mạnh) và `Breakout` (Bứt phá tăng):**
   * Khi thị trường đang Uptrend hoặc Breakout tăng, giá luôn nằm **ở nửa trên của dải Bollinger (`close > bb_middle`, `%B > 0.50`)** và dòng tiền `MFI` luôn khỏe (`MFI > 50`).
   * Vì code ép cứng `pct_b_low <= 0.40 && close <= bb_middle && curr_mfi <= 35`, nên **trong suốt sóng Uptrend hoặc Breakout tăng, `Absorption` KHÔNG BAO GIỜ có thể vào lệnh Long thuận xu hướng!**
   * Tệ hơn: Trong Uptrend nhẹ (khi `kama_slope` dương nhưng chưa vượt `max_adverse_slope`), giá chạm biên trên `pct_b_high >= 0.60` và `MFI >= 65` lại khiến `Absorption` **kích hoạt lệnh SHORT ngược xu hướng**!
2. **Chồng chéo 8 điều kiện `AND` đồng thời ở cùng 1 cây nến 1m:**
   * Đòi hỏi cùng 1 phút thứ $i$ phải vừa có: Volume nổ + Squeeze cao + Nhúng râu dưới BB 15m + Đóng cửa rút chân trên BB lower + `MFI <= 35` + `MFI[i] > MFI[i-1]` + `kama_slope[i] > kama_slope[i-1]`. Xác suất hội tụ cả 8 điều kiện rời rạc này ở đúng 1 cây nến là cực kỳ thấp!

---

## 3. Phân Loại 22 Hành Vi Thực Tế Của `Absorption` (Theo 5 Nhóm Chức Năng)

### 🏛️ Nhóm B1: Hành Vi Bối Cảnh Vĩ Mô
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Đánh Giá |
| :--- | :--- | :--- | :--- |
| **ABS-B1.1** | **Khung biên độ đủ rộng để trả phí sàn (`bb_width >= ATR + 2 * Friction`):** Tránh gom hàng trong vùng nén chết thanh khoản. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:82-88`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L82-L88). |
| **ABS-B1.2** | **Đồng thuận hướng xu hướng vĩ mô (`Macro Trend Alignment`):** Không bắt dao rơi khi KAMA dốc xuống mạnh hoặc cản tàu khi KAMA dốc lên mạnh. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:165-178`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L165-L178). |

---

### 🎯 Nhóm B2: Hành Vi Kích Hỏa Điểm Vào Có $+EV$ (Entry Triggers)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Khoảng Trống Cần Chú Ý |
| :--- | :--- | :--- | :--- |
| **ABS-B2.1** | **Hấp Thụ Nỗ Lực Cao - Kết Quả Thấp (`Effort vs. Result` / `sat_ratio_damped`):** Volume nổ lớn (`raw_vol_z` cao) nhưng biên độ dịch chuyển giá bị nén (`norm_spread = candle_range / atr`) kèm rút chân `CLV` mạnh. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:91-97`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L91-L97). |
| **ABS-B2.2** | **Hấp Thụ Tại Biên Dưới/Trên Dải Biến Động (Trong `RangeBound`):** Râu nến quét vào biên Bollinger (`pct_b_low <= max_bound` hoặc `pct_b_high >= 1 - max_bound`) và đóng cửa giữ vững bên trong dải (`pct_b_close >= 0.0`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:137-159`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L137-L159). |
| **ABS-B2.3** | **Hấp Thụ Đỡ Nhịp Hồi Trong Sóng `Trending` / `Breakout` (Trend Pullback Defense Absorption):** Trong Uptrend (`kama_slope > 0`), giá điều chỉnh về vùng trung tâm (`bb_middle` / `kama_mid`), nổ Volume hấp thụ và rút chân xanh (`CLV >= min_clv`) để đi tiếp. | ❌ **ĐANG BỊ KHÓA NGẦM** | Do điều kiện `close <= bb_middle && curr_mfi <= mfi_thresh` và điểm số phụ thuộc vào `squeeze_intensity` ([`absorption.rs:95-97, 141-143`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L95-L97)), khiến `Absorption` chỉ hoạt động như một bộ bắt đáy `RangeBound` chứ chưa thực sự bắt được nhịp hấp thụ thuận xu hướng trong `Trending`. |

---

### 🛑 Nhóm B3: Hành Vi Bẫy Thị Trường & Cấm Chỉ Định (Traps & Hard Vetoes)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý |
| :--- | :--- | :--- | :--- |
| **ABS-B3.1** | **Bẫy Giả Hấp Thụ Khi Thanh Khoản Chết (`Zero/Low Volume Doji`):** Nến rút chân đẹp nhưng không có khối lượng khớp lệnh (`raw_vol_z <= 0.0`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:75-77`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L75-L77). |
| **ABS-B3.2** | **Bẫy Vỡ Tường Thanh Khoản (`Wall Breach / Breakdown`):** Volume lớn nhưng giá đóng cửa lọt hẳn ra ngoài biên (`pct_b_close < 0.0` hoặc `> 1.0`) — tức tường Limit đã bị đục thủng! | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:139, 149`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L139) (`Wall Defense Reclaim Gate`). |

---

### 🛡️ Nhóm B4: Hành Vi Quản Trị Vị Thế & Thoát Lệnh (`RiskManager` + `Proposal`)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý |
| :--- | :--- | :--- | :--- |
| **ABS-B4.1** | **Neo SL Ngay Dưới/Trên Râu Nến Hấp Thụ Vi Mô (`low - buffer` / `high + buffer`):** Râu nến hấp thụ chính là ranh giới bảo vệ của tổ chức; nếu thủng lại râu này tức là hấp thụ thất bại. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:180-194`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L180-L194). |
| **ABS-B4.2** | **Không Đặt TP Cứng (`suggested_tp = None`) — Thả Diều Qua `Tiered Ratchet` & `tsl_atr_normal`:** Cho phép ăn trọn sóng bung nén sau khi tích lũy/hấp thụ xong. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`absorption.rs:201`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/absorption.rs#L201) và [`risk.rs:484`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L484). |

---

## 4. Tổng Kết Kiểm Toán `absorption.rs` (Điểm Nghẽn Cần Mở Khóa Cho Demo)

1. **Sự lệch pha giữa `Arbiter` và nội tại `absorption.rs`:** `Arbiter` mở quyền cho `Absorption` trong cả `Trending`, `RangeBound`, `Breakout`, nhưng công thức bên trong `absorption.rs` lại viết độc quyền cho kịch bản **bắt đáy/đỉnh quá bán/quá mua trong vùng nén (`squeeze` cao + `MFI <= 35` + `pct_b_low <= 0.40`)**.
2. **Giải pháp định hướng (sẽ thảo luận sau khi duyệt xong bộ Note):**
   * Giữ nguyên logic hiện tại cho nhánh **Range/Squeeze Boundary Absorption**.
   * Bỏ bớt sự phụ thuộc cứng vào `curr_mfi > prev_mfi` & `kama_deceleration > 0.0` cùng 1 nến (vốn làm nghẹt 90% tín hiệu thật), hoặc tách nhẹ điều kiện khi thị trường đang ở chế độ `Trending` (cho phép hấp thụ nhịp hồi thuận chiều `kama_slope`).

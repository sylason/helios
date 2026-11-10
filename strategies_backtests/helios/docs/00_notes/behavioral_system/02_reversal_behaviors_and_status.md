# 🔄 NOTE 02: Phân Loại Hệ Thống Hành Vi Thực Tế Của `ClimaxReversal` (`reversal.rs`)

> **Loại tài liệu:** Note nghiên cứu & kiểm toán thực trạng (Working Note).
> **Phạm vi hoạt động:** Chỉ được `Arbiter` cấp quyền trong chế độ **`MarketRegime::RangeBound`** ([`arbiter.rs:222`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L222)).
> **Nguồn đối chiếu:** [`notes/33`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/33_reversal_behavioral_ontology_and_scanner_gap_audit.md) và mã nguồn thực tế [`reversal.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs).

---

## 1. Bản Chất Vật Lý & Vị Thế Của `Reversal` Trong `RangeBound`

* **Hiện tượng thị trường khai thác:** Khi thị trường không có xu hướng vĩ mô bền vững (`RangeBound`), những cú bơm/xả đột ngột đẩy giá văng quá xa khỏi trục cân bằng (`KAMA Midline`) với độ lệch chuẩn thống kê lớn (`|Price Z-Score| >= z_thresh`) sẽ nhanh chóng cạn kiệt dòng tiền (`MFI` cực trị) và bị lực chốt lời/bắt đáy kéo giật ngược về đường trung bình (`Mean Reversion`).
* **Phân vai với `RangeOsc` trong `RangeBound`:**
  * `RangeOsc` cần một **Hộp ngang tĩnh lặng đã có $\ge 2$ lần chạm** trong quá khứ (`range_lookback_bars`).
  * `Reversal` bắt các cú **Giãn Nở Cực Đoan (Statistical Overextension / Climax Spike)** ngay cả khi thị trường vừa co giật rộng chưa kịp tạo hộp phẳng, với mục tiêu chốt lời ngắn gọn tại trục cân bằng `kama_mid`.

---

## 2. Phân Loại Toàn Bộ 22 Hành Vi Thực Tế Của Đảo Chiều Cực Trị (Theo 5 Nhóm Chức Năng)

Đối chiếu 22 hành vi thực tế từ [`notes/33`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/33_reversal_behavioral_ontology_and_scanner_gap_audit.md) với code [`reversal.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs):

### 🏛️ Nhóm B1: Hành Vi Bối Cảnh Vĩ Mô (Điều Kiện Tiên Quyết)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Phát Hiện Chồng Chéo |
| :--- | :--- | :--- | :--- |
| **REV-B1.1** | **Không nằm trong sóng Trending hoặc Breakout vĩ mô:** Cấm bắt đỉnh/đáy khi xu hướng lớn đang chạy. | ✅ **ĐÃ CÓ 100%** *(Nhưng đang chồng chéo)* | `Arbiter` đã khóa cứng `Reversal` khi `Trending` và `Breakout` ([`arbiter.rs:210, 244`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L210)). Tuy nhiên [`reversal.rs:52-62, 110, 131`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L52-L62) vẫn tự kiểm tra lại `chaos_val > max_chaos`, `kama_slope` và `adx >= max_adx`. |
| **REV-B1.2** | **Độ lệch thống kê cực đại (`Price Z-Score`) & Khoảng cách ly giác (`Displacement` từ `KAMA`):** Giá phải văng đủ xa khỏi trục cân bằng thì mới có biên độ hồi quy. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`reversal.rs:80-87, 155-156`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L80-L87) (`displacement >= min_disp * atr` và chấm điểm `f_z`, `f_disp`). |

---

### 🎯 Nhóm B2: Hành Vi Kích Hỏa Điểm Vào Có $+EV$ (Entry Triggers)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **REV-B2.1** | **Cao Trào Kiệt Sức & Rút Chân Từ Chối Giá (Selling/Buying Climax with Excess Wick):** Giá bung Volume lớn (`f_vol`), để lại râu nến từ chối dài (`lower_wick_ratio >= min_wick_ratio` hoặc `upper_wick_ratio >= min_wick_ratio`) và đóng cửa rút chân (`CLV >= min_clv`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`reversal.rs:93-109, 127-132, 155-165`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L93-L109). |
| **REV-B2.2** | **Xác Nhận Đa Nến (2-Bar Wyckoff Spring / Upthrust Confirmation):** Nến $i$ phải đóng cửa xanh (hoặc vượt $50\%$ biên độ nến $i-1$) và giữ được sàn đáy `low >= prev_low` (hoặc rút chân `clv >= min_clv`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`reversal.rs:115-123`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L115-L123) (Long) và [`136-144`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L136-L144) (Short). |
| **REV-B2.3** | **Kiệt Sức Dòng Tiền (`MFI Exhaustion`):** Dòng tiền `MFI` rơi vào vùng quá bán (`<= mfi_thresh`) cho Long hoặc quá mua (`>= 100 - mfi_thresh`) cho Short. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`reversal.rs:101-109, 130`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L101-L109). |

---

### 🛑 Nhóm B3: Hành Vi Bẫy Thị Trường & Cấm Chỉ Định (Market Traps & Hard Vetoes)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **REV-B3.1** | **Bẫy Bắt Dao Rơi Nến Đặc (Falling Knife / Marubozu Dump):** Giá giảm sâu (`Z-Score` âm nặng) nhưng nến đóng đặc ở đáy, không có râu dưới và `CLV` âm. | ✅ **ĐÃ CÓ 100%** | Bị chặn bởi `clv < min_clv || lower_wick_ratio < min_wick_ratio` tại [`reversal.rs:109, 130`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L109). |
| **REV-B3.2** | **Bẫy Hồi Quy Nghẹt Biên Độ (R:R Hurdle Trap):** Khi nến rút chân quá dài khiến giá đóng cửa (`close`) đã tiến sát về `kama_mid`, dư địa lợi nhuận còn lại nhỏ hơn rủi ro SL (`tp_dist / sl_dist < min_rr`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`reversal.rs:189-195`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L189-L195) (`(tp_dist / sl_dist) < min_rr -> return None`). |
| **REV-B3.3** | **Bẫy Sập Cấu Trúc Liên Tục (Cascading Liquidation Waterfall):** Xả lũ thanh lý liên hoàn nhiều cây nến lớn. | ✅ **ĐÃ CÓ 100%** | Bị chặn ở cả `Gatekeeper` (`FlashCrashFreeze` / `ChaosWhipsaw`) và chốt chặn `kama_slope` + `adx` trong `reversal.rs`. |

---

### 🛡️ Nhóm B4: Hành Vi Quản Trị Vị Thế & Thoát Lệnh (`RiskManager` + `Proposal`)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Lỗ Hổng Phát Hiện |
| :--- | :--- | :--- | :--- |
| **REV-B4.1** | **Neo Stop Loss Dưới/Trên Cực Trị Cụm Đảo Chiều:** Đặt SL cách điểm cực trị một khoảng `wick_sl_buffer_atr * ATR`. | ⚠️ **ĐÃ CÓ NHƯNG THIẾU NEO 2 NẾN** | Tại [`reversal.rs:177-180`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L177-L180), code chỉ neo SL theo nến hiện tại `low_price - wick_buffer` (dù dòng 115-123 cho phép xác nhận 2 nến với `prev_low`). Nếu nến $i-1$ có râu quét sâu hơn nến $i$ (`prev_low < low_price`), SL đặt ở `low_price - wick_buffer` có thể nằm **cao hơn** đáy râu nến $i-1$ $\to$ Rất dễ bị quét lại! (Cần sửa giống hệt Task 199 của `RangeOsc`: dùng `low_price.min(prev_low)`). |
| **REV-B4.2** | **Chốt Lời Hồi Quy Tại Trục Cân Bằng (`TP = Some(kama_mid)`):** Đảo chiều cực trị chỉ ăn nhịp hồi về trung bình rồi thoát. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`reversal.rs:175, 202`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L175). |
| **REV-B4.3** | **Bảo Vệ Lợi Nhuận Qua `Tiered Profit Ratchet` & `tsl_atr_tight`:** | ⚠️ **CHỒNG CHÉO NHẸ VỚI `RANGE_OSC`** | Trong [`risk.rs:663`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L663), chỉ có `"RANGE_OSC"` được kích hoạt khóa BE tại $50\%$ quãng đường tới `tp_price`, còn `"REVERSAL"` (cũng có `tp_price = Some(kama_mid)`) lại bị rơi vào nhánh `f64::INFINITY`, nên phải đợi đạt ngưỡng ROE tổng quát mới được khóa BE! |

---

## 3. Tổng Kết Kiểm Toán `reversal.rs` (Những Điểm Cần Chỉnh Để Demo Có Lãi)

1. **Lỗi neo SL 1 nến khi xác nhận 2 nến ([`reversal.rs:177-180`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L177-L180)):** Nên đổi `low_price` thành `low_price.min(tick.lows()[i - 1])` và `high_price` thành `high_price.max(tick.highs()[i - 1])` để SL luôn nằm dưới/trên toàn bộ cụm 2 nến đảo chiều.
2. **Đồng bộ khóa BE tại 50% hành trình về `kama_mid` trong [`risk.rs:663`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L663):** Cho phép cả `"REVERSAL"` (giống `"RANGE_OSC"`) được tính `structural_poc_dist = 0.50 * |TP - Entry|` vì cả hai đều là chiến thuật Mean Reversion có `tp_price` cố định.
3. **Chồng chéo bộ lọc vĩ mô:** Các biến `max_chaos_index`, `max_adverse_kama_slope`, `max_adverse_adx` trong `reversal.rs:55-62` lặp lại việc của `Gatekeeper` (vốn đã khóa `Chaos` và đã khóa `Trending/Breakout`).

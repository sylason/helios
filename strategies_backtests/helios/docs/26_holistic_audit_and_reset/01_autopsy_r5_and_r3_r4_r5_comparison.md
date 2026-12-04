# 🔬 01. Giải Phẫu Log Round 5 (`20261201_093716`) & Đối Chiếu R3 vs R4 vs R5

> **Nguồn log chính:** `trading_bot/bot_engine/examples/logs/run_walk_forward_smart_seed_20261201_093716`  
> **Đối chứng:** Round 3 (`run_walk_forward_smart_seed_20261129_201013`), Round 4 (`run_walk_forward_smart_seed_20261130_155435`).  
> **Cấu hình chạy:** `ETHUSDT`, vốn cơ sở `\$60.00`, đòn bẩy `20x` (Isolated), phí `0.04%` mỗi chiều (round-trip friction `~0.10%`), khung thực thi `1m`, Re-Opt định kỳ `4h` trên cửa sổ trượt `40` ngày (In-Sample `37d` + Validation `3d`).

---

## 1. Bảng Sức Khỏe Tổng Quan 7 Khối Telemetry (Round 5)

| Khối Telemetry | Chỉ số Ghi nhận ở Round 5 | Đánh giá Thực tế |
| :--- | :--- | :--- |
| **1. Kết quả Vốn & PnL** | Equity `\$60.00 -> \$56.66` (`-5.57%`), Realized `-\$2.75` (`-4.59%`), Open `#009` uPnL `-\$0.54` | **FAIL:** Lỗ ròng OOS dù IS trung bình `+45.45%`. |
| **2. Tần suất & Tỷ lệ Thắng** | `8` lệnh đóng (`2W / 6L`, WR `25.0%`), `1` lệnh mở (`#009`) | **FAIL:** 6/8 lệnh (`75.0%`) bị quét thẳng `HARD_SL`. |
| **3. Phân bổ Regime (119 Heartbeats)** | `RANGE_BOUND`: `112/119` (`94.1%`), `TRENDING`: `1/119` (`0.8%`), `CHAOTIC`: `6/119` (`5.0%`) | **NGUY HIỂM:** `TRENDING` gần như bị tuyệt chủng. |
| **4. Phân bổ Scanner** | `RANGE_OSC`: `5`, `REVERSAL`: `3`, `TREND_PB`: `1`, `ABSORPTION`: `0`, `MOMENTUM_IGN`: `0` | **MẤT CÂN BẰNG:** 2/5 scanner chết hoàn toàn; `TREND_PB` chỉ mở cổng `45/6421` nến (`0.7%`). |
| **5. Arbiter & Capital Defense** | Veto: `0`, Conflict: `0`, Liq Clamp: `0`, `9/9` lệnh là `Sole approved proposal` | **DEAD CODE:** Toàn bộ cơ chế đấu thầu 2 tầng không hề có việc để làm. |
| **6. Chu kỳ Re-Opt & WFE (29 chu kỳ)** | `24` SOLID PASS, `5` FAIL/KEEP. Trong `24` PASS có **`12/24` (`50%`) chỉ có đúng 1 lệnh OOS** | **OVERFIT NẶNG:** 4 chuỗi 1-lệnh lặp đi lặp lại qua 2–4 chu kỳ liên tiếp. |
| **7. Telemetry & Hiển thị UI** | `cards.rs:287-288` in `Position Size: 0.1000` (là `size_fraction` thay vì số ETH); banner ghi `0.5%` Smart Seed nhưng thực tế là `1/80 = 1.25%` | **LỖI HIỂN THỊ:** Gây nhiễu khi đọc log thủ công. |

---

## 2. Sổ Cái Chi Tiết Toàn Bộ 9 Lệnh Ở Round 5

| ID | Thời điểm (UTC) | Scanner & Hướng | Conf | SL Dist (% Giá / % ROE) | MFE / MAE (% ROE) | Thời gian giữ | Kết quả & Lý do Thoát |
| :--- | :--- | :--- | :---: | :---: | :---: | :---: | :--- |
| `#001` | `11-26 03:07` | `TREND_PB` Long | `0.587` | `-0.19%` / `-3.8%` | `+1.9%` / `-5.0%` | `23` nến | `HARD_SL` **`-\$0.32`** |
| `#002` | `11-26 03:35` | `RANGE_OSC` Long | `0.539` | `-0.44%` / `-8.8%` | `+7.9%` / `-1.9%` | `21` nến | `TSL` **`+\$0.10`** *(bóp cổ sớm)* |
| `#003` | `11-26 08:56` | `RANGE_OSC` Short | `0.822` | `-0.33%` / `-6.6%` | `+1.7%` / `-7.7%` | `40` nến | `HARD_SL` **`-\$0.49`** |
| `#004` | `11-26 18:25` | `RANGE_OSC` Short | `0.780` | `-0.50%` / `-10.0%` | `+1.0%` / `-10.8%` | `2` nến | `HARD_SL` **`-\$0.69`** |
| `#005` | `11-27 14:36` | `REVERSAL` Long | **`0.902`** | `-0.56%` / `-11.3%` | `+3.5%` / `-13.4%` | `2` nến | `HARD_SL` **`-\$0.75`** *(Chaos 0.418, PZ -5.08)* |
| `#006` | `11-28 17:06` | `RANGE_OSC` Short | `0.454` | `-0.31%` / `-6.3%` | `+15.4%` / `-2.6%` | `235` nến | `TTP (Zombie)` **`+\$0.60`** |
| `#007` | `11-29 08:24` | `REVERSAL` Long | **`0.979`** | `-0.65%` / `-12.9%` | `+6.6%` / `-13.9%` | `81` nến | `HARD_SL` **`-\$0.85`** *(Chaos 0.571, PZ -5.20)* |
| `#008` | `11-30 09:44` | `RANGE_OSC` Long | `0.389` | `-0.22%` / `-4.4%` | `+1.8%` / `-5.0%` | `15` nến | `HARD_SL` **`-\$0.34`** |
| `#009` | `12-01 02:20` | `REVERSAL` Short | `0.462` | `-0.85%` / `-17.1%` | Đang mở | Đang mở | Open uPnL **`-\$0.54`** *(PZ +4.96, VolZ +4.02)* |

### Ba điểm bất thường nổi bật nhìn thấy ngay từ sổ cái:
1. **Top 4 lệnh Confidence cao nhất thua trắng 4/4 (`-\$2.78`):** `#007` (`0.979` -> `-\$0.85`), `#005` (`0.902` -> `-\$0.75`), `#003` (`0.822` -> `-\$0.49`), `#004` (`0.780` -> `-\$0.69`). Ngược lại, lệnh ăn to nhất (`#006`, `+\$0.60`) chỉ có Confidence `0.454`. Thang đo Confidence hiện tại đang bị **ngược pha thống kê**.
2. **Rủi ro bằng tiền (`\$Risk`) nhảy múa gấp 3 lần:** Do `sizing.rs` đánh cố định `10%` margin (`\$120` notional) bất chấp độ rộng SL, lệnh `#001` mất `\$0.32` nhưng `#007` mất `\$0.85` (gấp 2.7x) và `#009` có nguy cơ mất `~\$1.05`.
3. **Giải phẫu cú cắt non TSL ở lệnh `#002`:**
   - Lệnh đạt đỉnh MFE `+7.9%` ROE (tương đương `+0.395%` giá ETH).
   - Ở [trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk/trailing.rs#L110-L125), sàn kích hoạt `2.0 * net_be_dist = 0.20%` giá kéo SL lên khóa ngay `49.2%` đỉnh lợi nhuận.
   - Khoảng thở còn lại từ đỉnh xuống TSL chỉ là `~0.10%` giá — **nhỏ hơn biên độ dao động của đúng 1 cây nến 1m ETH**, khiến lệnh bị đá ra ngay lập tức với `+\$0.10` thay vì nuôi được xu hướng.

---

## 3. Giải Phẫu 29 Chu Kỳ Re-Opt & WFE (Ảo Giác In-Sample vs Thực Tế OOS)

| Nhóm Chỉ số Re-Opt (29 chu kỳ) | Giá trị Ghi nhận | Ý nghĩa Định lượng |
| :--- | :--- | :--- |
| **In-Sample Return trung bình** | **`+45.45%`** (đỉnh **`+101.68%`**, WR `87.5%` trên 24 lệnh) | GA đã thuộc lòng tuyệt đối 37 ngày quá khứ. |
| **Out-Of-Sample thực tế (5 ngày chạy)** | **`-4.59%`** Realized (`-5.57%` gồm `#009`), WR `25.0%` | Đứt gãy hoàn toàn giữa IS và OOS (Zero Generalization). |
| **Số chu kỳ SOLID PASS chỉ có 1 lệnh OOS** | **`12 / 24` chu kỳ (`50.0%`)** | Chỉ cần ăn may 1 lệnh trên tập Validation 3 ngày là DNA lên ngôi Champion. |
| **Hiện tượng lặp 1-lệnh qua nhiều chu kỳ** | `4` chuỗi 1-lệnh lặp lại liên tục `2–4` chu kỳ | Do cửa sổ 40d trượt mỗi 4h trùng `99.55%` dữ liệu, 1 lệnh ăn may nuôi sống DNA suốt 8–16 giờ. |

---

## 4. Đối Chiếu Tiến Hóa R3 -> R4 -> R5: Vì Sao Càng Sửa Càng Tệ?

| Yếu tố Thay đổi | Round 3 (Baseline trước khi siết mạnh) | Round 4 (Siết Scanner & TSL đợt 1) | Round 5 (Siết 3 Plan: Layer 1–4 + Rev-Clean) | Hệ quả Quan sát |
| :--- | :--- | :--- | :--- | :--- |
| **Số lệnh đóng** | `26` | `6` | `8` | Càng thêm chốt chặn cứng, mẫu OOS càng cạn kiệt. |
| **Scanner kiếm tiền** | `ABSORPTION` (`4/4`, `+\$4.33`), `RANGE_OSC` (`3/4`, `+\$1.88`) | Hầu hết lỗ | `ABSORPTION = 0`, `MOMENTUM_IGN = 0` | Các chốt chặn mới (`min_box_atr`, `LogZScore`, `11B` ER floor) đã vô tình bóp chết đúng nguồn lợi nhuận cũ. |
| **Tỷ lệ `HARD_SL`** | `46.2%` (`12/26`) | `83.3%` (`5/6`) | `75.0%` (`6/8`) | Giữ nguyên khung `1m` với SL `0.19%–0.50%` thì nhiễu vi mô luôn quét SL trước khi giá chạy. |
| **Chi phí giao dịch** | Ăn mòn lớn trên 26 lệnh | Ăn mòn lớn | `~\$0.76` phí = `27.6%` tổng lỗ R5 | Phí 2 chiều `0.10%` quá lớn so với biên độ `1m`. |
| **Kết luận rút ra** | Hệ thống có edge sơ khai ở `Absorption`/`Range` nhưng bị nhiễu và thiếu `$Risk Parity` | Vá cục bộ làm gãy tương tác liên tầng | Vá sâu thêm làm hệ thống **tự khóa mình** và khuếch đại Overfit | **Cần Reset kiến trúc, không thể vá thêm Vòng 6.** |

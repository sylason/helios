# Nhật Ký Thực Nghiệm `/helios-lab` — EXP 01: Tầng A (Gatekeeper 3-Regime)

- **Ngày:** `2026-12-15`
- **Chế độ:** `Quick Probe` (EDA + Strong Inference Race + Chaos Ablation + Synthetic FX Gap-48h Stress)
- **Script:** [exp_01_gatekeeper_3regime_probe.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_01_gatekeeper_3regime_probe.py)
- **Dữ liệu:** `ETH_75D`, `ADA_75D`, `WIF_75D`, `BTC_75D` (dữ liệu thực 1m) + `FX_ETH_75D`, `FX_ADA_75D` (**mô phỏng** giảm biến động `0.15x`, `0-vol`, cắt gap 48h cuối tuần — chưa có dữ liệu cTrader FX thật).

---

## 1. Phán Quyết Tổng Quát: **CẢ 4 ỨNG VIÊN `H₀, H₁, H₂, H₃` ĐỀU BỊ BÁC BỎ Ở VÒNG NÀY (KILL CRITERIA TRIGGERED)**

| Ứng Viên | Kết Quả `DirAcc%` (H=120m) | Kết Quả `DirRetATR` | `ER_Sep` (Trend - Range) | `Flips / 100h` | Phán Quyết |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **`H₀` (MTF `ffill` EMA + Chop 14)** | `44.79% .. 49.88%` | `-0.044 .. +0.073` | Không có `RangeBound` | `12.8 .. 19.5` | **BÁC BỎ** (Kém hơn cả tung xu `H_rand` trên 6/8 split; 0% `RangeBound`) |
| **`H_rand` (Placebo ngẫu nhiên)** | `47.70% .. 50.37%` | `-0.006 .. +0.013` | `-0.001 .. +0.001` | `~4210 .. 4228` | Đường chuẩn 0-alpha |
| **`H₁` (Rolling Chop + EMA + Hyst)** | `43.94% .. 49.00%` | `-0.049 .. +0.071` | `-0.013 .. +0.015` | `42.6 .. 68.6` | **BÁC BỎ** (`ER_Sep` < `+0.04`, `DirAcc` < `52%`) |
| **`H₂` (Rolling SuperTrend + Chop + Hyst)** | `43.77% .. 48.84%` | `-0.059 .. +0.050` | `-0.013 .. +0.015` | `53.6 .. 98.5` | **BÁC BỎ** (`ER_Sep` < `+0.04`, `DirAcc` < `52%`) |
| **`H₃` (Rolling ADX + DI + ER + Hyst)** | `45.07% .. 50.48%` | `-0.044 .. +0.120` | `-0.010 .. +0.012` | `66.8 .. 112.4` | **BÁC BỎ** (Chủ yếu nhờ `BTC S2` `+0.120` & `WIF S2` `+0.111`, vẫn gãy ở `ETH/ADA S1` & `ER_Sep ~ 0`) |

---

## 2. Phát Hiện Khoa Học Quan Trọng Từ Unsupervised ML EDA (`PHẦN 1`)

1. **Nghịch lý "Bẫy Kiệt Sức 14 Giờ" giữa Coin Lớn (`ETH/BTC`) và Altcoin (`ADA/WIF`):**
   - Trên **`ETH_75D`** và **`BTC_75D`**, các chỉ báo xu hướng truyền thống trên khung `1h(14)` (`~14 giờ quá khứ`) có tương quan hạng Spearman **ÂM** với xung lực tương lai `120m`:
     - `ETH_75D`: `r(ER_1h, fwdER) = -0.054`, `r(ADX_1h, |ret|ATR) = -0.057`. Cụm GMM `C2` (`ER=0.515, Chop=37.16, ADX=41.01`) có `|Ret|ATR = 0.615`, trong khi cụm nén/nhiễu `C1` (`ER=0.135, Chop=56.35, ADX=19.36`) có `FwdER = 0.092` (cao nhất!) và `|Ret|ATR = 0.716`.
     - `BTC_75D`: `r(EMA_Gap_ATR, fwdER) = -0.065`, `r(ADX_1h, |ret|ATR) = -0.051`. Cụm `C3` (`ER=0.165, ADX=20.05`) đạt `FwdER = 0.107, |Ret|ATR = 1.435` cao hơn cụm `C0` (`ADX=39.34`: `FwdER = 0.088, |Ret|ATR = 0.677`).
   - Ngược lại trên **`ADA_75D`** và **`WIF_75D`**, `EMA_Gap_ATR` lại tương quan **DƯƠNG** (`r(fwdER) = +0.114 / +0.113`, `r(|ret|ATR) = +0.106 / +0.116`).
   - **Ý nghĩa gốc:** Khi `ETH/BTC` đã chạy thẳng `14 giờ` tới mức `ADX ~ 40, Chop ~ 37`, sóng đó thường đã **chạm điểm kiệt sức / hồi về cân bằng** trong 2h kế tiếp; còn vùng `Chop cao / ER thấp` lại là vùng tích lũy chuẩn bị bật sóng mới! Dùng `1h(14)` cố định làm cổng bắt trend đang đi trễ 1 nhịp so với bản chất thị trường.

2. **`Chaos_10m` là tín hiệu duy nhất đồng nhất dấu trên cả 4 tài sản (`PHẦN 1 & PHẦN 3`):**
   - Trong EDA, `Chaos_10m` có tương quan dương mạnh nhất với biên độ dao động 2 chiều tương lai (`r(2sideATR) = +0.146 ETH, +0.120 ADA, +0.111 WIF, +0.113 BTC` và `r(|ret|ATR) = +0.155 ETH, +0.095 ADA, +0.071 WIF, +0.100 BTC`).
   - Trong **Ablation (`PHẦN 3`)**: `Chaos` chỉ kích hoạt `0.2% - 0.7%` thời gian nhưng **`FalseVeto = 0.0%`** trên cả 4 coin, bắt `12.5% - 32.9%` whipsaw gắt, và đáng chú ý là **`40.1% - 56.2%` số nến Chaos từng lọt qua bộ lọc `H₃` dưới nhãn `Trending`**!
   - Tuy nhiên, cách reset `state = REG_NEUTRAL` mỗi khi `is_chaos` bật đã làm tăng `Flips/100h` (`89.9 -> 102.1` trên ETH).

3. **2 Lỗ Hổng Đo Lường & Stress Test Cần Sửa Ở Vòng Tiếp Theo:**
   - **Đo nhiễu `fwd_er` bằng nến `1m`:** Tính `sum(|diff_1m|)` trong `120m` bị nhiễu `1m` làm loãng mẫu số nên `FwdER` bị nén sát `0.073 - 0.100` (tỷ lệ random walk `~1/sqrt(120) = 0.091`). Cần bổ sung **Variance Ratio (`Var(60m) / k*Var(5m)` hoặc `Var(240m) / k*Var(15m)`)** và **`5m/15m` Path ER** để đo đúng cấu trúc xu hướng vs mean-reversion ở nhiều chân trời (`H = 30m, 60m, 240m, 480m`).
   - **Lỗi biến dạng Gap 48h Forex (`PHẦN 4`):** Trên `FX_ETH_75D`, trong `6 giờ` ngay sau khi mở cửa Thứ 2 sau gap 48h, `DirRetATR` sụp từ `+0.046` xuống `-0.351` (`H₃`), `-0.259` (`H₂`), `-0.236` (`H₁`) do cú nhảy giá cuối tuần bơm thẳng vào `True Range / EMA / SuperTrend / ADX`.

---

## 3. Hướng Đi Tiếp Theo (`Vòng 2`: Quay lại `/helios-ideate` hoặc Sửa Giả Thuyết Tầng A)

1. **Giữ nguyên code Rust (`ferro_trade` & `helios`):** Tuyệt đối KHÔNG sửa Rolling vào Rust cho `EMA/Chop/SuperTrend` hay `ADX+ER` vì cả 4 đều vừa gãy trước bài kiểm tra thực nghiệm thuần Tầng A.
2. **Mở Vòng 2 thiết kế Tầng A (`exp_02`) tập trung đúng 3 câu hỏi gốc:**
   - **Vai trò thật của `Gatekeeper`:** `Gatekeeper` nên **đo pha cấu trúc ngắn/trung hạn thực thụ (`Variance Ratio` / `Autocorrelation` / `Squeeze-Compression` / `Multi-Horizon Trend Freshness` chống trễ kiệt sức 14h)** để phân biệt *Đang có sóng sạch* vs *Đang nén/dao động trong hộp* vs *Bão/Chết* — hay cố ép `Gatekeeper` đoán hướng `Bull/Bear` bằng chỉ báo trễ?
   - **Khử méo Gap 48h (`Session-Gap Guard`):** Khi phát hiện `dt > 2 * base_bar_ms`, xử lý cú nhảy `True Range` / cửa sổ Rolling thế nào để không đầu độc `NATR`, `ADX`, `SuperTrend` suốt 6h đầu tuần?
   - **Sửa lỗi đo `Oracle`:** Kiểm tra đa chân trời `H = 30m, 60m, 240m, 480m` + `Variance Ratio` trên khung `5m/15m`.

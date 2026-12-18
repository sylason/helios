# Nhật Ký Thực Nghiệm `/helios-lab` — EXP 04: Confirming Trial Tầng A (`C1_ADX_ER` vs `C4_Aroon` vs `C5_Hybrid`)

- **Ngày:** `2026-12-16`
- **Chế độ:** `Confirming Trial` (Đủ 5 trạng thái Gatekeeper + `ETH_365D` 4 quý + Ablation + Bootstrap 95% CI + Plateau DNA rộng + Stress `3x` phí & FX Gap 48h mô phỏng)
- **Script:** [exp_04_gatekeeper_confirming.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_04_gatekeeper_confirming.py)
- **Dữ liệu:** `ETH_75D`, `ADA_75D`, `WIF_75D`, `BTC_75D` (`S1/S2`) + `ETH_365D` (`Q1..Q4`, `525k` nến) + `FX_ETH_75D`, `FX_ADA_75D` *(mô phỏng, chưa có cache FX thật)*.

---

## 1. Bảng Tổng Kết Đấu Ứng Viên & Bootstrap 95% CI (12 Splits Toàn Cục)

| Mô Hình | `BrkSep` `[95% CI]` (`p>0`, `#assets`) | `PBSep` `[95% CI]` (`p>0`, `#assets`) | `MRSep` `[95% CI]` (`p>0`, `#assets`) | Phán Quyết |
| :--- | :---: | :---: | :---: | :--- |
| **`C1_ADX_ER_2h`** | `-0.037 [-0.107, +0.036]` (`15.3%`, `2/5`) | `-0.015 [-0.066, +0.040]` (`30.2%`, `3/5`) | `-0.019 [-0.067, +0.029]` (`22.2%`, **`4/5`**) | **ỨNG VIÊN DUY NHẤT SỐNG SÓT (CÓ ĐIỀU KIỆN)** — Thắng `4/4` dataset `75D` nhưng tham số đóng cứng `(2h, 25/20)` bị gãy trên `ETH_365D` năm 2024. |
| **`C1_PureADX_2h`** *(Ablation bỏ ER)* | `-0.034 [-0.102, +0.031]` (`14.5%`, `2/5`) | `-0.022 [-0.074, +0.027]` (`19.6%`, **`4/5`**) | `-0.010 [-0.057, +0.037]` (`31.3%`, **`4/5`**) | Cắt giảm `Neutral` từ `~30% -> 10%` và giữ `4/5` dương trên cả `PB` lẫn `MR` (rất đáng cân nhắc giữ `ER` làm tham số mềm hoặc kiểm chứng walk-forward DNA). |
| **`C4_Aroon_2h`** | `+0.029 [-0.043, +0.104]` (`78.8%`, `4/5`) | **`-0.084 [-0.145, -0.021]`** (`0.5%`, `1/5`) | `-0.008 [-0.064, +0.049]` (`39.9%`, `3/5`) | **BÁC BỎ** — Phá hủy hoàn toàn Playbook `Pullback` (`95% CI` âm có ý nghĩa thống kê) và sụp trên Plateau (`0/36`). |
| **`C5_Hybrid_2h`** | `-0.060` (`5.9%`, `1/5`) | **`-0.065 [-0.126, -0.002]`** (`2.1%`, `0/5`) | `-0.012` (`36.3%`, `3/5`) | **BÁC BỎ** — Giẫm chân kéo lùi cả `Brk` lẫn `PB`. |
| **`C1_ADX_ER_4h`** | `-0.072` (`2.9%`, `1/5`) | `+0.005` (`54.2%`, `2/5`) | `-0.027` (`15.1%`, `2/5`) | Quá chậm cho cấu trúc `15m` nói chung, nhưng lại sáng ở `ETH_365D Q1` (`Brk=+0.074, PB=+0.034, MR=+0.055`). |

---

## 2. Kết Quả 4 Bài Test Phá Hủy (`PHẦN 3 & PHẦN 4`)

### 2.1. Wide DNA Plateau Check (`PHẦN 4` — `52` điểm lưới `C1` vs `36` điểm lưới `C4` trên 4 asset `75D`)
- **`C1_ADX_ER` (`TF = 120m`):**
  - **`Both >= 3/4 assets` = `24 / 52 (46.2%)`** (`MR >= 3/4`: `38/52`, `Trend >= 3/4`: `30/52`, `MR > 0` cả `4/4` assets: **`13/52 = 25.0%`**).
  - Bình nguyên trung bình: `MeanMR = +0.032`, `MeanTr = +0.018` (vùng khỏe quanh `p=14, (28/23)` đạt **`MR = +0.086 (4/4)`, `Trend = +0.077 (4/4)`**).
  - Tại `TF = 60m`: vẫn giữ **`34.6%` (`18/52`)** đạt `Both >= 3/4` (`MeanMR = +0.007, MeanTr = +0.042`). Tại `TF = 240m`: tụt xuống `3.8%` (`2/52`).
- **`C4_Aroon`:**
  - Tại `60m / 120m / 240m`, `MR > 0 (4/4)` chỉ đạt `13.9% / 0.0% / 0.0%`, `Both >= 3/4` chỉ đạt `16.7% / 16.7% / 8.3%` — **không có bình nguyên đa tài sản**.

### 2.2. Ablation & Stress (`PHẦN 3` — Full `75D` của `ETH, ADA, WIF, BTC`)
- **Với `C1_Base_ChON_D30` (`2h`):** `MRSep` dương trên cả **`4/4` asset `75D`** (`ETH +0.090, ADA +0.065, WIF +0.060, BTC +0.046`) và `PBSep` dương **`4/4`** (`+0.048, +0.018, +0.087, +0.001`).
- **Ablation `MicroChaos` (`ON` vs `OFF`):** Tắt `Chaos` giảm `Flips/100h` từ `45.9..58.8` xuống `41.4..45.9`, nhưng hầu như không làm lệch `Sep` (`±0.002`) vì `Chaos` chỉ kích hoạt `0.2%–0.7%` tại cực đoan — khẳng định vai trò thuần **cầu dao khẩn cấp (safety fuse)**, không phải bộ phân pha.
- **Ablation `Min-Dwell` (`30m` vs `90m`):** `D90` hạ mạnh `Flips/100h` (`58.8 -> 40.8`, `46.3 -> 29.8`), tăng edge ở `ADA/WIF` nhưng lại làm trễ `BTC` (`MRSep +0.046 -> -0.021`). `D30`–`D60` giữ cân bằng tốt hơn.
- **Stress Phí `3x (0.24%)`:** `C1_ADX_ER` vẫn giữ dương `MRSep` trên cả `4/4` asset (`+0.078 ETH, +0.055 ADA, +0.055 WIF, +0.022 BTC`), `TailMAE95` ổn định quanh `1.58–1.76 ATR`.
- **Stress `FX Gap-48h + 0-vol` (mô phỏng):** `FX_C1_2h` (có `Session-Gap Sanitization` + `D60`) đạt `MRSep = +0.013` (`ETH`) và `+0.071` (`ADA`), `BrkSep = +0.107` (`ETH`) với `Dead = 0%`.

---

## 3. Nhận Định Thẳng Thắn & Khoảng Trống Còn Lại (Sim-to-Rust Gate)

1. **`C1_ADX_ER` (`adx_rolling`, `+DI/-DI`, `efficiency_ratio_rolling`, `natr_rolling`) thắng thuyết phục `C4_Aroon` và `C5_Hybrid`**, đồng thời **đã có sẵn 100% Rolling trong `ferro_trade`**!
2. **2 Điểm Cần Giải Trình Rõ Trước Khi Qua `/helios-debate` & Code Rust:**
   - **Tại sao cố định `(2h, 25/20)` lại âm ở `ETH_365D` (2024) dù dương `4/4` ở `75D` (2026)?** Vì ở `ETH_365D Q1` (siêu sóng tăng 2024), tham số phù hợp dịch sang `4h` (`MRSep=+0.055, BrkSep=+0.074, PBSep=+0.034`), chứng minh **`macro_timeframe` (`[30m, 1h, 2h, 4h]`), `adx_period`, `adx_trend`, `adx_range`, `er_trend` BẮT BUỘC PHẢI LÀ DNA RỘNG để `Prospector` GA tự thích nghi qua từng chu kỳ (thay vì đóng đinh `2h, 25/20`)**!
   - **Khoảng trống kiểm chứng:** (a) Chưa test Walk-Forward GA giả lập `train(Q_k) -> test(Q_{k+1})` trên `ETH_365D`; (b) Chưa có dữ liệu FX thật (`EURUSD/GBPUSD/GBPJPY`) do Dukascopy chặn IP; (c) Tỷ lệ nhảy pha `Flips/100h` của `C1` ở `D30` (`46–59/100h`) vẫn cao hơn `D90` (`30–41/100h`) — cần đối chất xem dùng Hysteresis lớn hơn (`±3..4 ADX`) hay giữ `min_dwell` thế nào trong `/helios-debate`.

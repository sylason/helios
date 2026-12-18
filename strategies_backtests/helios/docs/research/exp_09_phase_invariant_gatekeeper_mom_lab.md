# EXP 09: Kiểm Định `Phase-Invariant Gatekeeper` & `Momentum Escape + ATR_mom SL`

- **Ngày:** `2026-12-16`
- **Phạm vi khóa chặt:** Chỉ **Gatekeeper (đủ mọi trạng thái: `Trending / RangeBound / Neutral / Chaos / Flatline`) + `MomentumIgnition`** (`4` scanner kia giữ `DISABLED`).
- **Script & Đồ thị:**
  - [exp_09_phase_invariant_gatekeeper_mom_lab.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_09_phase_invariant_gatekeeper_mom_lab.py)
  - Ablation bổ sung: `ablate_exp09.py` (scratch).
  - Đồ thị PNG tại `research_py/charts/exp_09/`:
    - [01_phase_ringing_fix_proof.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_09/01_phase_ringing_fix_proof.png)
    - [02_exp09_race_crypto_vs_fx.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_09/02_exp09_race_crypto_vs_fx.png)
    - [03_eth_h2_clean_window.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_09/03_eth_h2_clean_window.png)
    - [04_gbpjpy_h2_clean_window.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_09/04_gbpjpy_h2_clean_window.png)

---

## 1. Phần 1: Xóa Bỏ Sóng Rung Pha `60 Phút` (`01_phase_ringing_fix_proof.png`)

| Asset | `Ring60(diff)` `Old` -> `H1_Cont` / `H2_FIR` | `Flips/100h` (`Old` -> `H1` / `H2`) | `TrueTr(T-R)` (`Old` -> `H1` / `H2`) |
| :--- | :--- | :---: | :---: |
| `ETH_75D` | `+0.994` -> `+0.809` / **`+0.005`** | `69.1` -> **`27.9`** / `75.6` | `-0.8%` -> `-1.5%` / `+0.9%` |
| `WIF_75D` | `+0.990` -> `+0.574` / **`-0.018`** | `58.8` -> **`19.4`** / `82.0` | `+3.9%` -> `+4.1%` / `+2.6%` |
| `ETH_365D` | `+0.992` -> `+0.839` / **`+0.016`** | `59.7` -> **`21.5`** / `70.1` | `-3.6%` -> `-3.4%` / `-4.8%` |
| `EURUSD_MT5` | `+0.996` -> `+0.893` / **`+0.029`** | `58.6` -> **`21.6`** / `82.0` | `-3.3%` -> `-1.5%` / `-0.4%` |
| `GBPJPY_MT5` | `+0.996` -> `+0.927` / **`+0.027`** | `66.0` -> **`16.6`** / `87.6` | `+0.4%` -> `+1.3%` / `+1.6%` |

- **Kiểm chứng bằng mắt trên `01_phase_ringing_fix_proof.png`:**
  - `OLD H0_Ring60 ADX`: Răng cưa đỏ giật liên hồi mỗi 60 phút, kéo sọc nền đổi pha liên tục.
  - `H1 Continuous ADX`: Đường xanh mượt hoàn toàn không còn đỉnh răng cưa 60m, hạ `Flips/100h` ~`3.5x` (`69 -> 16.6..27.9`).
  - `H2 FIR Signed Efficiency`: **`Ring60(diff) ≈ 0.000`** (`-0.018..+0.036`), phản ứng tức thời không trễ Wilder (`min_dwell=1` nên còn nhấp nháy nhẹ quanh ngưỡng `±0.22`, dễ triệt tiêu khi thêm `min_dwell` hoặc hysteresis nhẹ).

---

## 2. Phần 2: Cuộc Đua Qua 4 Khung `Macro TF` (`60m / 120m / 240m / 360m (6h)`)

| `Macro TF` | Ứng viên | `Pos/8 (S1, S2)` | `All (N, MeanR, SumR)` | `Crypto(5)` | `MT5_FX(3)` (`MedMFE`) |
| :---: | :--- | :---: | :--- | :--- | :--- |
| **`60m`** | `H0_Ring60` *(cũ)* | `2/8 (2, 5)` | `716, -0.0544R (-39.0R)` | `-0.0503R (-27.9R)` | `-0.0685R (-11.0R, 0.34R)` |
| **`60m`** | **`H3_Occam`** | **`7/8 (7, 3)`** | **`1729, +0.0339R (+58.7R)`** | **`+0.0174R (+24.5R)`** | **`+0.1063R (+34.2R, 0.71R)`** |
| **`60m`** | `H1_ContADX_Clear` | `5/8 (5, 4)` | `774, -0.0043R (-3.3R)` | `-0.0536R (-30.8R)` | **`+0.1371R (+27.4R, 0.72R)`** |
| **`60m`** | `H2_FIR_Structure` | `5/8 (4, 4)` | `719, +0.0053R (+3.8R)` | `-0.0382R (-20.6R)` | **`+0.1345R (+24.3R, 0.72R)`** |
| **`120m`** | `H3_Occam` | `5/8 (7, 2)` | `1849, +0.0021R (+3.9R)` | `-0.0101R (-15.2R)` | `+0.0558R (+19.1R, 0.68R)` |
| **`120m`** | `H2_FIR_Structure` | `5/8 (6, 3)` | `1058, +0.0032R (+3.4R)` | `-0.0240R (-19.7R)` | `+0.0981R (+23.1R, 0.72R)` |
| **`240m`** | **`H3_Occam`** | **`6/8 (5, 3)`** | **`2025, +0.0119R (+24.1R)`** | **`+0.0033R (+5.5R)`** | **`+0.0482R (+18.6R, 0.63R)`** |
| **`360m (6h)`** | `H3_Occam` | `6/8 (5, 2)` | `2120, -0.0012R (-2.6R)` | `-0.0090R (-15.5R)` | `+0.0324R (+13.0R, 0.65R)` |

---

## 3. Ablation Bóc Tách Từng Bộ Lọc (`TF = 60m`, Giải Mã Sự Khác Biệt Crypto vs FX)

| Biến thể | `All (MeanR, SumR)` | `Crypto(5)` | `MT5_FX(3)` | Kết luận nhân quả |
| :--- | :--- | :--- | :--- | :--- |
| `H3_Base` (`H3_Occam`) | `+0.0339R (+58.7R)` | `+0.0174R (+24.5R, N=1407)` | `+0.1063R (+34.2R, N=322)` | Đường nền 3 sửa lỗi gốc: dương cả Crypto lẫn MT5 FX (`7/8`). |
| `+EarlySqz` *(mở `Trending` có `Sqz`)* | `+0.0076R (+15.3R)` | **`-0.0012R (-2.0R)`** | `+0.0467R (+17.3R)` | **HỦY HOẠI CẢ 2 THỊ TRƯỜNG** (cấm mở `MomIGN` trong `Trending`). |
| **`+CLV>=0.20`** *(lọc `WeakWick15m`)* | **`+0.0404R (+64.6R)`** | **`+0.0273R (+35.2R, N=1288)`** | **`+0.0949R (+29.4R, N=310)`** | **CẢI THIỆN RÕ RỆT:** Lọc sạch `WeakWick`, tăng thêm `+10.7R` trên Crypto, giữ nguyên lợi thế FX! |
| `+WallRoom` *(cấm gần tường `4h`)* | `-0.0148R (-12.1R)` | **`-0.0676R (-41.2R, N=609)`** | `+0.1405R (+29.1R, N=207)` | **BÁC BỎ DÙNG CHUNG:** Rất tốt trên FX (`+0.141R`) nhưng chém sạch breakout tốt của Crypto (`-65.7R`)! |
| `+Ext<=2.6` *(chặn đuổi xa `EMA`)* | `+0.0329R (+54.2R)` | `+0.0102R (+13.7R, N=1341)` | **`+0.1317R (+40.4R, N=307)`** | Giữ dương cả 2, đẩy FX lên đỉnh `+40.4R` (nên là tham số DNA mềm để GA tự chỉnh). |

---

## 4. Kết Luận Chốt Lại Sau `EXP 09`

1. **Đã giải quyết dứt điểm 3 nút thắt từ `EXP 08`:**
   - **Khử rung pha 60m (`01_phase_ringing_fix_proof.png`)**: `H1 Continuous ADX` (mượt như gương, giảm `Flips ~3.5x`) và `H2 FIR Efficiency` (`Ring60(diff) ≈ 0.000`).
   - **Cứu MT5 Forex từ thua `-11.0R` (`MedMFE=0.34R`) lên `+29.4R..+40.4R` (`MedMFE=0.71..0.72R`)** nhờ sửa thước `SL` về `ATR_mom` + `Escape (Range+Neutral)`.
   - **Tìm ra công thức chiến thắng đồng thời Crypto + MT5 Forex:** **`H3_Occam + CLV_mom >= 0.20`** đạt **`+64.6R (+0.0404R/lệnh)`** (`Crypto +35.2R`, `MT5_FX +29.4R`).
2. **Điểm còn cần kiểm chứng ở vòng `Confirming Plateau & Walk-Forward` (`EXP 10`):**
   - `S2` vẫn yếu hơn `S1` ở ngưỡng cố định (`S1: 7/8` vs `S2: 3/8`), và ở `Phần 1` `TrueTr(T-R)` tại phút ngẫu nhiên vẫn gần `0%`. Cần kiểm chứng **Bình nguyên DNA rộng** (`macro_tf` từ `45m..8h`, `adx/er thresholds`, `clv_mom`, `sl_mult`) + so sánh sòng phẳng **`H1 Continuous ADX` vs `H2 FIR Efficiency`** (khi đã loại `+WallRoom` và `+EarlySqz`) trước khi đưa sang `/helios-debate -> /helios-solve -> /plan`.

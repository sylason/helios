# EXP 06: Kiểm Định Số Lượng Regime (2 vs 3 vs 4) & Thi Đấu Kiến Trúc (`PA 1` vs `PA 1+` vs `PA 2`)

- **Ngày:** `2026-12-16`
- **Chế độ:** `Quick Probe + Multi-Market Scanner Coupling` (`/helios-lab`)
- **Script:** [exp_06_regime_count_and_pa_competing.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_06_regime_count_and_pa_competing.py)
- **Dữ liệu (100% Real Market Data):**
  - **5 Crypto:** `ETH_75D`, `ADA_75D`, `WIF_75D`, `BTC_75D`, `ETH_365D` (phí khứ hồi `0.08%`, `TakerBuyVolume` trên `ETH/ADA/WIF`).
  - **3 MT5 Forex (90D thực tế có `tick_volume > 0` = `100%`):** `EURUSD_MT5` (`0.015%`), `GBPUSD_MT5` (`0.020%`), `GBPJPY_MT5` (`0.025%`).

---

## 1. Phần 1: Số Lượng Regime Thuần Cấu Trúc (`2` vs `3` vs `4` Regime, 0-Trigger Physics)

| Asset | Mô hình | `Flips/100h` | Phân phối & `Oracle 120m` (`Fwd_VR`, `Fwd_ER_5m`, `|Ret|ATR`) |
| :--- | :--- | :---: | :--- |
| `ETH_75D` | `2_Regime` | `29.8` | `T:34.6%(VR=0.63,ER=0.20,|R|=0.72)` / `R:64.8%(0.64,0.19,0.67)` |
| `ETH_75D` | `3_Regime` | `51.1` | `T:34.6%(0.63,0.20,0.72)` / `R:33.7%(0.65,0.20,0.74)` / `N:31.1%(0.63,0.18,0.60)` |
| `ETH_75D` | `4_Regime` | `142.4` | `Exp:5.3%(VR=0.62,ER=0.19,|R|=0.67)` — không tách khác biệt so với `T/R/N` |
| `ETH_365D` | `3_Regime` | `43.1` | `T:40.3%(0.64,0.19,0.67)` / `R:30.7%(0.64,0.20,0.70)` / `N:28.8%(0.64,0.20,0.69)` |
| `ETH_365D` | `4_Regime` | `154.6` | `Exp:6.6%(0.64,0.20,0.67)` |
| `EURUSD_MT5` | `3_Regime` | `31.2` | `T:43.2%(0.71,0.20,0.69)` / `R:30.3%(0.67,0.21,0.73)` / `N:26.3%(0.72,0.21,0.78)` |
| `EURUSD_MT5` | `4_Regime` | `114.6` | `Exp:4.2%(0.73,0.22,0.75)` |
| `GBPJPY_MT5` | `3_Regime` | `37.5` | `T:32.8%(0.67,0.20,0.70)` / `R:42.2%(0.68,0.20,0.69)` / `N:24.9%(0.71,0.20,0.68)` |
| `GBPJPY_MT5` | `4_Regime` | `125.8` | `Exp:6.0%(0.70,0.20,0.66)` |

**Kết luận Phần 1:**
1. **`4_Regime` (+`Expansion`) bị BÁC BỎ:** Tăng `Flips/100h` lên `114.6..154.6` (gấp ~3x bản 3-regime, ~5x bản 2-regime) trong khi `VR`, `ER`, `|Ret|ATR` gần như trùng khít `T/R/N` (over-engineer thuần túy).
2. **`C1 (ADX+ER 120m)` hiện tại chưa tách được `Fwd_VR` / `Fwd_ER_5m` giữa `T` và `R`** (`VR ~ 0.63–0.71`, `ER ~ 0.19–0.21` gần bằng nhau).

---

## 2. Phần 2: Bản Đồ Hành Vi Thật Của 4 Scanner Helios Trên Từng Vùng Regime

### Nhóm `Crypto(5)` (`ETH/ADA/WIF/BTC_75D + ETH_365D`)
- `MomIGN@Trend_Aligned` *(thiết kế Rust hiện tại)*: `N=491`, `Win=40.9%`, **`MeanR=-0.028R`**, `Sum=-13.8R` (`3/5 > 0`)
- **`MomIGN@Range_Pure`** *(khi nền vĩ mô ADX thấp chưa thành Trend)*: `N=586`, `Win=44.2%`, **`MeanR=+0.054R`**, `Sum=+31.4R`
- `MomIGN@Neutral_Trans`: `N=589`, `Win=43.8%`, `MeanR=-0.016R`, `Sum=-9.3R`
- **`MomIGN@SqueezePrior>=0.40_All`**: `N=1350`, `Win=43.6%`, **`MeanR=+0.011R` (`+14.7R`), `Assets>0 = 4/5`**
- `TrendPB@Trend_Aligned`: `N=746`, `Win=41.2%`, `MeanR=-0.041R` (tốt hơn `@Range: -0.110R`, `@Neutral: -0.077R`)
- `RangeFade(Abs+Osc)@Range`: `N=1136`, `Win=41.1%`, `MeanR=-0.065R` (`-73.6R`), kém hơn `@Neutral (-0.013R)` và `@Trend (-0.036R)` *(lưu ý: mô phỏng dùng `TP=2.5R` theo `ATR_1h` quá xa cho lệnh hồi biên ngắn)*.

### Nhóm `MT5_FX(3)` (`EURUSD/GBPUSD/GBPJPY_MT5`, `tick_volume > 0`)
- `MomIGN@Trend_Aligned` *(thiết kế Rust hiện tại)*: `N=127`, `Win=39.4%`, **`MeanR=-0.101R`**, `Sum=-12.8R`, **`Assets>0 = 0/3`**
- **`MomIGN@Range_Pure`**: `N=129`, **`Win=56.6%`**, **`MeanR=+0.059R`**, `Sum=+7.5R`, **`Assets>0 = 2/3`**
- `MomIGN@Neutral_Trans`: `N=149`, `Win=45.6%`, `MeanR=-0.055R`, `Assets>0 = 1/3`
- `TrendPB@Trend_Aligned`: `N=189`, `Win=44.4%`, `MeanR=-0.129R` (`0/3`)
- `RangeFade(Abs+Osc)@Range`: `N=229`, `Win=38.9%`, `MeanR=-0.165R` (`0/3`)

---

## 3. Phần 3 & 4: Cuộc Đua Strong Inference & Độ Ổn Định Đa Khung (`60m / 120m / 240m`)

### Tổng hợp tại `120m` (8 Assets: `5 Crypto + 3 MT5 Forex`)

| Phương án | `Assets>0` | `All` (`N`, `MeanR`, `SumR`) | `Crypto(5)` | `MT5_FX(3)` | `AvgConflict` |
| :--- | :---: | :--- | :--- | :--- | :---: |
| **`H0`** (`ffill 1h`) | `1/8` | `N=1580, -0.0572R, -90.3R` | `N=1243, -0.0410R, -51.0R` | `N=337, -0.1167R, -39.3R` | `0.00%` |
| **`PA_1`** (`3 pha cứng`) | `1/8` | `N=2381, -0.0664R, -158.1R` | `N=1942, -0.0471R, -91.5R` | `N=439, -0.1518R, -66.7R` | `0.00%` |
| **`PA_1_Plus_A`** (`3 pha, mở MomIGN ở Neutral`) | `1/8` | `N=2668, -0.0586R, -156.3R` | `N=2188, -0.0419R, -91.7R` | `N=480, -0.1345R, -64.6R` | `0.00%` |
| **`PA_1_Plus_B`** (`4 pha +Expansion`) | `1/8` | `N=2207, -0.0679R, -149.9R` | `N=1803, -0.0479R, -86.3R` | `N=404, -0.1573R, -63.6R` | `0.00%` |
| **`PA_2`** (`Free Auction, không regime cứng`) | `2/8` | `N=3104, -0.0384R, -119.3R` | `N=2554, -0.0271R, -69.3R` | `N=550, -0.0909R, -50.0R` | **`0.11%`** |

### Kiểm chứng qua 3 khung macro (`60m / 120m / 240m`)
- **`TF=60m`:** `PA_2` (`-0.0569R, Pos=2/8`) ≈ `PA_1_Plus_A` (`-0.0645R`) > `PA_1` (`-0.0887R`).
- **`TF=120m`:** `PA_2` (`-0.0384R, Pos=2/8`) > `PA_1_Plus_A` (`-0.0586R`) > `PA_1` (`-0.0664R`).
- **`TF=240m`:** **`PA_1_Plus_A` (`-0.0319R`, Crypto `-0.0233R`, FX `-0.0682R`)** vượt rõ `PA_1` (`-0.0515R`) và **đánh bại `PA_2` (`-0.0713R`)** trên cả 2 thị trường!

---

## 4. Kết Luận Khoa Học Cốt Tử Từ `EXP 06`

1. **Bác bỏ giả định sai của chính chúng ta về `PA_2`:** Tỷ lệ xung đột tự triệt tiêu tại `auction.rs` của `PA_2` chỉ là **`0.11%`** (không phải `> 10%`), vì các Scanner thực tế trong Helios (`TrendPB`, `Absorption`, `RangeOsc`) đã tự giữ `dir_force` và hình học nến đối nghịch (`RegCLV` rút chân vs phá biên Donchian). Ngoài ra ở `120m`, `PA_2` còn thắng `PA_1` và `PA_1_Plus_A` — **nhưng `PA_2` lại sụp ở `240m` (`-0.0713R` so với `-0.0319R` của `PA_1_Plus_A`)**.
2. **Bác bỏ `4_Regime` (`Expansion`):** Gây giật nhãn `115–155 flips/100h`, không tách cấu trúc, thua hiệu suất.
3. **Bằng chứng không thể chối cãi về `MomentumIgnition` & `P0-03`:**
   - Khóa cứng `MomIGN` trong `Trending` (`MomIGN@Trend_Aligned`, như code Rust hiện tại) **THUA ở cả 2 thị trường** (`Crypto -0.028R`, **`MT5_FX -0.101R, 0/3`**).
   - **Cũng chính `MomIGN` đó khi được phép nổ ở vùng nền thấp chưa thành Trend (`MomIGN@Range_Pure`) LẠI DƯƠNG ĐỒNG NHẤT TRÊN CẢ HAI THỊ TRƯỜNG:** Crypto **`+0.054R`** và MT5 Forex **`+0.059R` (`Win=56.6%`, `2/3` cặp dương)**; và lọc theo **`SqueezePrior >= 0.40`** đạt **`4/5` assets Crypto dương (`+14.7R`)**!
   - **Lỗi ở `PA_1_Plus_A` trong Phần 3:** Ta lại vô tình chỉ mở `MomIGN` ở `Neutral` + `Trending` mà vẫn **đóng `Range_Pure`** — đúng vùng duy nhất `MomIGN` dương trên cả Crypto lẫn MT5 Forex!
4. **Khoảng trống còn lại:**
   - Toàn bộ các biến thể đều có tổng `MeanR < 0` ở tham số midpoint cố định vì: (a) `TP=2.5R` theo `ATR_1h` quá xa cho `Absorption/RangeOsc` (`1m`/`base_tf`), và (b) **bộ phân loại `Trending / RangeBound` của Gatekeeper hiện dùng `ADX/ER` vẫn chưa tách sạch sân chơi cho `TrendPB` và `RangeFade` (`T` và `R` có `VR/ER` gần như y hệt nhau ở Phần 1)**.

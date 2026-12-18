# EXP 11B — Confirming Trial (`MomentumIgnition PA 1` — 100% Orthogonal DNA, Ceteris Paribus)

- **Ngày thực nghiệm:** 2026-12-17
- **Trạng thái:** **HOÀN TẤT GIAI ĐOẠN 2 — CHỐT `G1_ER_Slope` & `MomentumIgnition PA 1` TRÊN CRYPTO (`70.0%` PLATEAU), CHỜ TẦNG C (`EXP 11C`) CHO FOREX & `3x` FEE STRESS**
- **Script:** [exp_11b_momentum_pa1_confirming.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_11b_momentum_pa1_confirming.py) (`1079.91s`, `exit code 0`, `96 MaximinLHS` DNA x `8` tài sản thật).

---

## 1. Thiết Kế Thực Nghiệm & Nguyên Tắc Khống Chế Biến (`Ceteris Paribus`)

Để đo thuần tác động của **Tầng A (`Gatekeeper`) + Tầng B (`MomentumIgnition PA 1`)** mà không bị nhiễu bởi Tầng C (`Risk/Exit`), toàn bộ 5 mô hình trong `EXP 11B` giữ cố định Tầng C theo baseline thắng của `EXP 10A L2`:
- `sl_dist = min(max(|entry_p - dc_mid|, 1.5 * atr_1h, 3.0 * fee * entry_p), 4.5 * atr_1h)`
- `TP = 2.5 * sl_dist`, khóa `BE = +0.10 * sl_dist` khi `MFE >= 1.2 * sl_dist`, thoát timeout `TIME` tối đa `480` phút (`entry_i + 479`).
- **15 gen DNA 100% trực giao (`DNA_SPACE_11B`, không có hệ số nối cứng):**
  - **Tầng A (`8` gen):** `macro_tf` (`[45, 60, 120, 240, 360, 480]`), `er_mult` (`4..14`), `ema_slow_hours` (`12..72`), `ema_fast_ratio` (`0.25..0.55`), `er_trend_min` (`0.10..0.30`), `slope_trend_min` (`0.25..0.85`), `range_ratio` (`0.45..0.80`), `max_chop_old` (`46..66`, chỉ dùng riêng cho `B0_Rust_Old`).
  - **Tầng B (`7` gen):** `mom_tf` (`[5, 10, 15, 30, 45, 60]` tự ánh xạ xuống dưới `macro_tf`), `mom_period` (`6..24`), `prior_sq_min` (`0.20..0.70`), `min_clv` (`-0.15..0.45`), `max_ext_atr` (`1.5..5.5`), `max_adverse_slope` (`0.10..0.60`), `min_score` (`0.25..0.65`).

### 5 Ứng viên đối đầu:
1. **`B0_Rust_Old`**: Baseline Gatekeeper `MTF Chop/EMA` đóng băng (chỉ `Trending`) + `MomentumIgnition` cũ (`exp_sig` cũ + `40% vol_z` + `orderflow 1m`).
2. **`B1_G1_MomOld`**: Thay Tầng A sang **`G1_ER_Slope`** (bật `RangeBound + Trending`, tắt `Neutral`) nhưng giữ nguyên `MomentumIgnition` cũ.
3. **`B2_G1_MomPA1_Pure`**: `G1_ER_Slope` + **`MomentumIgnition PA 1` thuần giá (`PurePrice`)**: True Squeeze Release (`prev_sq >= prior_sq_min` & `curr_sq < prev_sq`), `CLV_mom >= min_clv`, `max_ext_atr`, chống bắt dao rơi `side * slope_norm >= -max_adverse_slope` trong `RangeBound`, bỏ `orderflow 1m` & bỏ `vol_z`. Trọng số điểm `0.35 * f_sqz + 0.35 * f_clv + 0.30 * f_brk`.
4. **`B3_G1_MomPA1_ResVol`**: Giống `B2` nhưng thêm **`ResidualVol 15%`** không phạt (`score = p_core + 0.15 * (1 - p_core) * s_vol`, bằng `0` khi không có volume).
5. **`B4_G1VBrk_MomPA1`**: Thử nghiệm câu hỏi mở Plan 1 — ghép cơ chế thoát **`V-Break`** dịu vào `G1` trên nền `MomentumIgnition PA 1 Pure`.

---

## 2. Kết Quả Định Lượng Quan Sát Được

### Bảng 1: Tổng hợp LHS Plateau (`96 MaximinLHS`) & Blind Walk-Forward OOS (`1x` Friction)

| Mô hình (Thời gian) | Crypto Plateau (`MeanR > 0`) | FX Plateau (`MeanR > 0`) | Assets > 0 | Top-5 `TopK_Med` | OOS Toàn Cục (`N`, `MeanR`, `SumR`) | OOS Crypto (`MeanR`, `SumR`, `MedMFE`) | OOS MT5 FX (`MeanR`, `SumR`, `MedMFE`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`B0_Rust_Old`** (`156.2s`) | `57.0%` (`med=+0.015R`, `top10=+0.081R`) | `18.7%` (`med=-0.048R`, `top10=+0.026R`) | **6/8** | `-0.013R` | `N=429`, `+0.0224R` (`+9.6R`) | `+0.0107R` (`+3.9R`, `0.69R`) | **`+0.0917R`** (`+5.7R`, `0.36R`) |
| **`B1_G1_MomOld`** (`403.0s`) | `68.8%` (`med=+0.016R`, `top10=+0.094R`) | `30.9%` (`med=-0.039R`, `top10=+0.043R`) | 4/8 | `-0.018R` | `N=730`, **`+0.0472R`** (`+34.4R`) | `+0.0539R` (`+35.4R`, `0.72R`) | `-0.0134R` (`-1.0R`, `0.31R`) |
| **`B2_G1_MomPA1_Pure`** (`140.9s`) | `66.3%` (`med=+0.021R`, `top10=+0.109R`) | **`32.0%`** (`med=-0.032R`, `top10=+0.068R`) | 3/8 | `-0.010R` | `N=742`, `+0.0442R` (`+32.8R`) | `+0.0567R` (`+38.7R`, `0.70R`) | `-0.0980R` (`-5.9R`, `0.27R`) |
| **`B3_G1_MomPA1_ResVol`** (`131.8s`) | **`70.0%`** (`med=+0.029R`, `top10=+0.112R`) | `29.3%` (`med=-0.028R`, `top10=+0.057R`) | 3/8 | **`-0.002R`** | `N=745`, `+0.0466R` (**`+34.7R`**) | **`+0.0593R`** (**`+40.6R`**, `0.70R`) | `-0.0980R` (`-5.9R`, `0.27R`) |
| **`B4_G1VBrk_MomPA1`** (`232.5s`) | `67.4%` (`med=+0.021R`, `top10=+0.109R`) | **`32.0%`** (`med=-0.032R`, `top10=+0.068R`) | 3/8 | `-0.010R` | `N=563`, `+0.0143R` (`+8.1R`) | `+0.0277R` (`+14.0R`, `0.67R`) | `-0.0980R` (`-5.9R`, `0.27R`) |

### Bảng 2: Chi Tiết Blind Walk-Forward Theo Từng Tài Sản (`SumR`, `N`, `MeanR`, `Top5Med`)

| Tài sản | `B0_Rust_Old` | `B1_G1_MomOld` | `B2_G1_MomPA1_Pure` | `B3_G1_MomPA1_ResVol` | `B4_G1VBrk_MomPA1` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `ADA_75D` | `+3.1R` (`N=37`, `+0.085R`, `-0.063R`) | `-7.6R` (`N=69`, `-0.111R`, `-0.135R`) | **`+6.1R`** (`N=23`, `+0.264R`, `-0.017R`) | `+3.9R` (`N=24`, `+0.162R`, `+0.000R`) | `+6.1R` (`N=23`, `+0.264R`, `-0.017R`) |
| `BTC_75D` | `+6.3R` (`N=35`, `+0.181R`, `+0.181R`) | **`+6.4R`** (`N=51`, `+0.125R`, `+0.065R`) | `-0.0R` (`N=26`, `-0.001R`, `+0.064R`) | `-0.0R` (`N=26`, `-0.001R`, `+0.163R`) | `-0.0R` (`N=26`, `-0.001R`, `+0.064R`) |
| `ETH_365D` | `+5.4R` (`N=224`, `+0.061R`, `-0.043R`) | **`+42.5R`** (`N=394`, `+0.129R`, `+0.049R`) | `+38.5R` (`N=523`, `+0.074R`, `+0.015R`) | **`+42.5R`** (`N=525`, `+0.083R`, `+0.021R`) | `+13.7R` (`N=344`, `+0.016R`, `+0.023R`) |
| `ETH_75D` | `-10.0R` (`N=44`, `-0.228R`, `+0.006R`) | `-5.5R` (`N=81`, `-0.068R`, `-0.072R`) | **`+1.1R`** (`N=59`, `+0.018R`, `-0.122R`) | **`+1.1R`** (`N=59`, `+0.018R`, `-0.074R`) | `+1.1R` (`N=59`, `+0.018R`, `-0.122R`) |
| `WIF_75D` | `-1.0R` (`N=27`, `-0.036R`, `-0.036R`) | **`-0.3R`** (`N=62`, `-0.005R`, `-0.091R`) | `-6.9R` (`N=51`, `-0.135R`, `-0.079R`) | `-6.9R` (`N=51`, `-0.135R`, `-0.071R`) | `-6.9R` (`N=51`, `-0.135R`, `-0.091R`) |
| `EURUSD_MT5` | **`+1.6R`** (`N=33`, `+0.049R`, `+0.049R`) | `+0.1R` (`N=31`, `+0.002R`, `-0.015R`) | `-1.9R` (`N=18`, `-0.105R`, `+0.070R`) | `-1.9R` (`N=18`, `-0.105R`, `+0.066R`) | `-1.9R` (`N=18`, `-0.105R`, `+0.070R`) |
| `GBPJPY_MT5` | **`+1.8R`** (`N=7`, `+0.252R`, `-0.125R`) | `-1.7R` (`N=16`, `-0.104R`, `-0.104R`) | `-3.6R` (`N=22`, `-0.164R`, `-0.083R`) | `-3.6R` (`N=22`, `-0.164R`, `-0.083R`) | `-3.6R` (`N=22`, `-0.164R`, `-0.083R`) |
| `GBPUSD_MT5` | **`+2.3R`** (`N=22`, `+0.105R`, `+0.075R`) | `+0.6R` (`N=26`, `+0.024R`, `+0.053R`) | `-0.4R` (`N=20`, `-0.019R`, `-0.003R`) | `-0.4R` (`N=20`, `-0.019R`, `-0.003R`) | `-0.4R` (`N=20`, `-0.019R`, `-0.003R`) |

### Bảng 3: `Paired Win-Rate` (Ceteris Paribus trên đúng 96 DNA) & Stress Test `3x` Phí/Spread

- **Paired Win-Rate (Ceteris Paribus):**
  - `B0_Rust_Old -> B1_G1_MomOld` (đổi mỗi Tầng A): **Crypto `55.4%` (`N=92`, `MedDelta=+0.0077R`)** | **MT5_FX `62.2%` (`N=74`, `MedDelta=+0.0238R`)**.
  - `B1_G1_MomOld -> B2_G1_MomPA1_Pure` (đổi mỗi Tầng B): Crypto `43.7%` (`N=87`, `-0.0108R`) | **MT5_FX `57.1%` (`N=70`, `+0.0108R`)**.
  - `B2_G1_MomPA1_Pure -> B3_G1_MomPA1_ResVol` (thêm `ResVol 15%`): Crypto `50.6%` (`N=89`, `+0.0002R`) | FX `37.3%` (`N=75`, `+0.0000R` median).
  - `B2_G1_MomPA1_Pure -> B4_G1VBrk_MomPA1` (bật `V-Break` trên `G1`): **Crypto `9.0%` (`N=89`) | FX `4.0%` (`N=75`)** — **`V-Break` thua tuyệt đối!**
- **Stress Test `3x` Phí/Spread trên Blind OOS Champions:**
  - `B1_G1_MomOld`: `1/8 > 0`, All `-0.0467R (-34.0R)` | Crypto `-0.0414R (-27.1R)` | FX `-0.0940R (-6.9R)`
  - `B2_G1_MomPA1_Pure`: `1/8 > 0`, All `-0.0412R (-30.6R)` | Crypto `-0.0286R (-19.5R)` | FX `-0.1847R (-11.1R)`
  - `B3_G1_MomPA1_ResVol`: `1/8 > 0`, All **`-0.0389R (-29.0R)`** | Crypto `-0.0261R (-17.9R)` | FX `-0.1847R (-11.1R)`
  - `B4_G1VBrk_MomPA1`: `1/8 > 0`, All `-0.0716R (-40.3R)` | Crypto `-0.0581R (-29.2R)` | FX `-0.1847R (-11.1R)`
- **Phân tích lát cắt DNA `mom_tf` của `B3_G1_MomPA1_ResVol`:**
  - **Crypto:** `5m`: `49% (-0.004R)` | `10m`: `49% (-0.005R)` | `15m`: `54% (+0.017R)` | `30m`: `60% (+0.043R)` | **`45m`: `61% (+0.060R)`** | `60m`: `49% (-0.002R)`
  - **MT5_FX:** `5m`: `28% (-0.060R)` | `10m`: `33% (-0.051R)` | `15m`: `32% (-0.043R)` | **`30m`: `53% (+0.008R)`** | **`45m`: `61% (+0.044R)`** | `60m`: `39% (-0.027R)`

---

## 3. Bằng Chứng Trực Quan Từ 3 Biểu Đồ PNG (`research_py/charts/exp_11b/`)

Đã đọc trực tiếp toàn bộ 3 ảnh PNG và xuất 2 file HTML tương tác ([eth75d_pa1_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11b/eth75d_pa1_oos.html), [gbpjpy_pa1_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11b/gbpjpy_pa1_oos.html)):

1. **[01_exp11b_wf_plateau_overview.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11b/01_exp11b_wf_plateau_overview.png):**
   - Panel 1 xác nhận `B3_G1_MomPA1_ResVol` (`+34.7R`), `B1` (`+34.4R`) và `B2` (`+32.8R`) tách xa `B0_Rust_Old` (`+9.6R`) và `B4_G1VBrk_MomPA1` (`+8.1R`, sụt mạnh sau trade `~450`).
   - Panel 2 cho thấy **Crypto Plateau vọt lên `70.0%` ở `B3`** (vs `57.0%` ở `B0`), trong khi **MT5_FX Plateau kẹt quanh `29.3%–32.0%` (`med = -0.028R..-0.032R`)**.
   - Panel 4 ghi nhận Champion TF của `B4` rải đều nhiều cặp TF: `[45m,15m]=1`, `[60m,10m]=1`, `[120m,60m]=3`, `[360m,10m]=2`, `[360m,30m]=1`, `[480m,30m]=2`.
2. **[02_eth75d_s2_pa1_window.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11b/02_eth75d_s2_pa1_window.png) (`ETH_75D S2 — B3_G1_MomPA1_ResVol`, `macro=360m, mom=10m, prior_sq>=0.6, clv>=0.09`):**
   - Nền `RangeBound(99%)`, xuất hiện 1 lệnh `S -1.05R [HardSL] MFE=0.01` khi quét râu xuống cạnh hộp, sau đó lệnh **`L +1.17R [TIME] MFE=1.50`** bắt đúng cú nổ khỏi hộp nhưng trượt từ `1.50R` về đóng timeout `480m` vì chưa có Chandelier Trailing SL bám sóng.
3. **[03_gbpjpy_s2_pa1_window.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11b/03_gbpjpy_s2_pa1_window.png) (`GBPJPY_MT5 S2 — B3_G1_MomPA1_ResVol`, `macro=120m, mom=60m, prior_sq>=0.2, clv>=0.33`) — Bằng chứng khóa Tầng C quá rộng cho FX:**
   - Giá breakout sạch từ `208.60` tăng thẳng lên `209.15` (**`+55 pips`**), nhưng **`MFE` chỉ ghi nhận `0.63R`** và đóng lỗ **`L -0.20R [TIME]`**!
   - Nguyên nhân thấy thẳng trên đường cam `sl_traj`: đặt ở **`207.75` (`85 pips` dưới điểm vào)** do Tầng C trong `EXP 11B` khóa cứng **`atr_1h * 1.5`** trong khi khung giữ lệnh tối đa `480m` (`8h`). Với `1R = 85 pips`, cú chạy `55 pips` không chạm nổi `BE @ 1.2R`, kéo toàn bộ `MedMFE` của `MT5_FX` tụt xuống `0.27R` (so với `0.58R` ở `EXP 10` khi FX dùng `atr_mom`).

---

## 4. Kết Luận & Chốt Bước Tiếp Theo

1. **Đóng dứt điểm câu hỏi mở của Plan 1:** **GIỮ `G1_ER_Slope` thuần, BỎ hẳn `V-Break`** (`B0 -> B1` thắng `55.4% Cr / 62.2% FX`; `V-Break` thua `9.0% Cr / 4.0% FX` và cắt mất `+24.8R` trên `ETH_365D`).
2. **Định hướng Giai đoạn 3 (`EXP 11C — Risk & Exit`):**
   - Tách **`sl_timeframe` (`15m..4h`)** thành gen DNA độc lập (nhờ đó Crypto vẫn giữ được đệm dày tránh `10.2%` ở `EXP 10A`, còn Forex chọn được `sl_tf` mảnh hơn để hết nghẹt `MFE=0.27R`).
   - Thay `BE 1 nấc + 480m timeout` bằng **Chandelier Trailing SL** + kiểm tra lại dải `mom_tf` (`30m–45m` cho plateau dương trên cả Crypto `60–61%` lẫn FX `53–61%`) để nâng khả năng chịu `3x` Phí/Spread.
   - Đồng thời kiểm tra nhanh lý do **`WIF_75D` âm `-6.9R`** ở `B2/B3` (do `prior_sq_min` / `max_adverse_slope` / `atr_1h` quá rộng hay thiếu thanh khoản) trước khi chốt **Plan 2 (`MomentumIgnition PA 1`)** + **Plan 3 (`Risk`)**.

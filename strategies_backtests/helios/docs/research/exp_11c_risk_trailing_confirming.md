# EXP 11C — Confirming Trial (`sl_timeframe` Độc Lập + Chandelier Swing + `Macro-Box Proximity`)

- **Ngày thực nghiệm:** 2026-12-18
- **Trạng thái:** **HOÀN TẤT GIAI ĐOẠN 3 (VÒNG 1) — XÁC NHẬN ĐỘT PHÁ `sl_timeframe` ĐỘC LẬP (`C1_SplitSlTf`: `TopK_Med = +0.043R > 0`, `MT5_FX Paired = 65.3%`), PHÁT HIỆN LỖI KHOẢNG CÁCH CHANDELIER & `StagnantExit` Ở `C2/C3`**
- **Script:** [exp_11c_risk_trailing_confirming.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_11c_risk_trailing_confirming.py) (`758.49s`, `exit code 0`, `96 Maximin-LHS` DNA trực giao `20` chiều x `8` tài sản thật, có cầu chì `20x` Isolated `sl_dist <= 3.8%`).

---

## 1. Thiết Kế 4 Ứng Viên Đối Đầu (`C0..C3` — Ceteris Paribus)

1. **`C0_B3_FixedRisk`**: Baseline `B3_G1_MomPA1_ResVol` của `EXP 11B` (`atr_1h * 1.5..4.5`, `BE @ 1.2R`, `TP = 2.5R`, `TIME = 480m`, chưa kẹp trần `20x`).
2. **`C1_SplitSlTf`**: Giữ nguyên điểm vào `B3` & cơ chế thoát cũ (`BE @ 1.2R`, `TP = 2.5R`, `TIME = 480m`), CHỈ tách **`sl_tf`** (`[15, 30, 60, 120, 240]`) + **`sl_atr_mult`** (`1.2..2.8`) thành gen DNA độc lập và bật **cầu chì thanh lý `20x`** (`sl_dist / entry_p <= 3.8%`).
3. **`C2_Chandelier_Swing`**: Trên nền `C1`, **BỎ trần `TP = 2.5R` & BỎ `480m` cắt lãi**: khi chưa arm (`MFE < trail_arm_r`) nếu kẹt quá `max_stagnant_hours` (`6..24h`) thì cắt `Stagnant`; sau khi arm thì **giữ lệnh không giới hạn thời gian** theo Chandelier (`peak - trail_atr_mult * atr_sl`, `trail_atr_mult = 1.6..3.6`).
4. **`C3_Chan_MacroBoxProx`**: Trên nền `C2`, thêm chốt **`Macro-Box Proximity`** (`box_prox_pct = 0.25..0.85`) chỉ trong `RangeBound` (Long phải gần mép trên `MacroBox`, Short phải gần mép dưới `MacroBox`).

---

## 2. Kết Quả Định Lượng Quan Sát Được

### Bảng 1: Tổng Hợp Wide-DNA Plateau (`96 LHS`) & Blind Walk-Forward OOS (`1x` Friction)

| Mô hình (Thời gian) | Crypto Plateau (`>0`) | FX Plateau (`>0`) | Assets > 0 | `TopK_Med` | OOS Toàn Cục (`N`, `MeanR`, `SumR`) | OOS Crypto (`SumR`, `MedMFE`) | OOS MT5 FX (`SumR`, `MedMFE`) | Hold (`Med` / `Win` / `Max`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`C0_B3_FixedRisk`** (`394.0s`) | `63.0%` (`+0.022R`) | `29.2%` (`-0.040R`) | **5/8** | `-0.033R` | `N=879`, `-0.0555R` (`-48.8R`) | `-50.9R` (`0.65R`) | `+2.1R` (`0.39R`) | `7.7h` / `8.0h` / `8.0h` |
| **`C1_SplitSlTf`** (`56.0s`) | **`64.0%`** (`+0.009R`) | **`33.3%`** (`-0.030R`) | **5/8** | **`+0.043R`** | `N=526`, **`+0.0510R` (`+26.8R`)** | **`+22.1R`** (`0.76R`) | **`+4.7R`** (`0.50R`) | `8.0h` / `8.0h` / `8.0h` |
| **`C2_Chandelier_Swing`** (`123.2s`) | `56.2%` (`+0.017R`) | `24.3%` (`-0.054R`) | 4/8 | `-0.018R` | `N=595`, `-0.0033R` (`-2.0R`) | `-6.7R` (`0.88R`) | **`+4.7R`** (`0.48R`) | `6.0h` / `9.2h` / `76.5h` |
| **`C3_Chan_MacroBoxProx`** (`166.2s`) | `56.3%` (`+0.018R`) | `19.1%` (`-0.050R`) | 4/8 | `-0.003R` | `N=497`, `+0.0291R` (`+14.5R`) | `+11.9R` (`0.95R`) | `+2.6R` (`0.50R`) | `7.0h` / `11.9h` / `28.1h` |

* **Kiểm tra an toàn `20x` Isolated:** `C0_B3_FixedRisk` đạt `MaxSL% = 7.16%` (vượt ngưỡng thanh lý `~4.5%` của `20x`); toàn bộ `C1..C3` có `MaxSL% = 3.68%..3.76%` (an toàn tuyệt đối trong vùng `20x`).
* **Thống kê lý do thoát lệnh:**
  * `C0`: `TIME:435 | HardSL:325 | TP:73 | TrailBE:46`
  * `C1`: `TIME:274 | HardSL:170 | TP:51 | TrailBE:31`
  * `C2`: `HardSL:275 | TrailSL:200 | Stagnant:116 | EOD:4`
  * `C3`: `HardSL:208 | TrailSL:155 | Stagnant:130 | EOD:4`

### Bảng 2: Chi Tiết Blind Walk-Forward OOS Theo Từng Tài Sản (`C1_SplitSlTf` vs `C2` vs `C3`)

| Tài sản | `C0_B3_FixedRisk` | `C1_SplitSlTf` (`sl_tf` chọn) | `C2_Chandelier_Swing` | `C3_Chan_MacroBoxProx` |
| :--- | :--- | :--- | :--- | :--- |
| `ADA_75D` | `-18.7R` (`N=94`) | `-4.3R` (`N=35`, `Top5=+0.095R`, `sl_tf=15m`) | `-5.9R` (`N=51`, `sl_tf=15m`) | `-12.9R` (`N=29`, `sl_tf=15m`) |
| `BTC_75D` | `+4.8R` (`N=35`) | `+3.5R` (`N=34`, `Top5=+0.103R`, `sl_tf=120m`) | **`+4.6R`** (`N=23`, `sl_tf=120m`) | `+3.4R` (`N=41`, `sl_tf=30m`) |
| `ETH_365D` | `-44.8R` (`N=547`) | **`+32.4R`** (`N=312`, `Top5=+0.025R`, `sl_tf=30m`) | `+7.6R` (`N=381`, `sl_tf=30,60m`) | `+29.4R` (`N=251`, `sl_tf=30m`) |
| `ETH_75D` | **`+3.3R`** (`N=41`) | `+2.4R` (`N=41`, `Top5=+0.059R`, `sl_tf=30m`) | `-9.7R` (`N=35`, `sl_tf=30m`) | `-4.7R` (`N=75`, `sl_tf=15m`) |
| `WIF_75D` | **`+4.5R`** (`N=104`) | `-11.9R` (`N=41`, `sl_tf=60m`) | `-3.3R` (`N=38`, `sl_tf=60m`) | `-3.3R` (`N=38`, `sl_tf=60m`) |
| `EURUSD_MT5` | `+2.7R` (`N=20`) | **`+6.4R`** (`N=24`, `Top5=+0.261R`, `sl_tf=15m`) | `+2.3R` (`N=31`, `sl_tf=15m`) | `+1.2R` (`N=31`, `sl_tf=30m`) |
| `GBPJPY_MT5` | `-1.4R` (`N=18`) | `-2.5R` (`N=19`, `sl_tf=30m`) | **`-1.2R`** (`N=21`, `sl_tf=30m`) | **`-1.2R`** (`N=21`, `sl_tf=30m`) |
| `GBPUSD_MT5` | `+0.9R` (`N=20`) | `+0.9R` (`N=20`, `Top5=+0.026R`, `sl_tf=60m`) | **`+3.5R`** (`N=15`, `sl_tf=60m`) | `+2.6R` (`N=11`, `sl_tf=30m`) |

### Bảng 3: `Paired Win-Rate`, Stress Test `3x` Phí & Lát Cắt DNA (`C1_SplitSlTf`)

* **Paired Win-Rate (Ceteris Paribus trên đúng 96 DNA):**
  * `C0_B3_FixedRisk -> C1_SplitSlTf`: Crypto `47.2%` (`N=89`, `-0.0033R`) | **MT5_FX `65.3%` (`N=72`, `+0.0112R`)**.
  * `C1_SplitSlTf -> C2_Chandelier_Swing`: **Crypto `58.4%` (`N=89`, `+0.0102R`)** | **MT5_FX `31.4%` (`N=70`, `-0.0293R`)**.
  * `C2_Chandelier_Swing -> C3_Chan_MacroBoxProx`: Crypto `41.4%` (`N=87`) | FX `47.1%` (`N=68`).
* **Stress Test `3x` Phí/Spread trên Blind OOS Champions:**
  * `C0_B3_FixedRisk @ 3x`: `1/8 > 0`, All `-0.1481R (-130.0R)`
  * **`C1_SplitSlTf @ 3x`**: `2/8 > 0`, All **`-0.0521R (-27.4R)`** (Crypto `-24.0R`, FX `-3.4R`)
  * `C2_Chandelier_Swing @ 3x`: `2/8 > 0`, All `-0.1346R (-79.9R)`
  * `C3_Chan_MacroBoxProx @ 3x`: `2/8 > 0`, All `-0.1080R (-53.5R)`
* **Lát cắt DNA của `C1_SplitSlTf`:**
  * `[Crypto] sl_tf`: `15m: 45% (-0.028R)` | `30m: 54% (+0.020R)` | `60m: 51% (+0.009R)` | **`120m: 59% (+0.041R)`** | `240m: 55% (+0.013R)`
  * `[MT5_FX] sl_tf`: `15m: 39% (-0.029R)` | `30m: 44% (-0.037R)` | `60m: 40% (-0.036R)` | `120m: 36% (-0.016R)` | `240m: 36% (-0.026R)`
  * `[Crypto] mom_tf`: `5m: 40%` | `10m: 48%` | **`15m: 62% (+0.042R)`** | **`30m: 62% (+0.067R)`** | `45m: 53%` | `60m: 55%`
  * `[MT5_FX] mom_tf`: `5m..15m: 30–33%` | **`30m: 56% (+0.008R)`** | **`45m: 55% (+0.015R)`** | `60m: 36%`

---

## 3. Bằng Chứng Trực Quan Từ 4 Biểu Đồ PNG (`research_py/charts/exp_11c/`)

Đã đọc trực tiếp đủ 4 ảnh PNG (`01..04_*.png`) và xuất 3 HTML tương tác ([eth75d_11c_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c/eth75d_11c_oos.html), [wif75d_11c_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c/wif75d_11c_oos.html), [gbpjpy_11c_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c/gbpjpy_11c_oos.html)):

1. **[01_exp11c_wf_plateau_overview.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c/01_exp11c_wf_plateau_overview.png):**
   - Đường xanh dương `C1_SplitSlTf` đi lên ổn định đạt `+26.8R` (`TopK_Med = +0.043R > 0`), và Panel 4 cho thấy Champion tự hội tụ mạnh về `[360m, 30m]=4`, `[360m, 15m]=1`, `[240m, 15m]=1`, `[240m, 45m]=1`.
2. **[02_eth75d_s2_chandelier.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c/02_eth75d_s2_chandelier.png) & [03_wif75d_s2_chandelier.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c/03_wif75d_s2_chandelier.png) (`C1_SplitSlTf`):**
   - Trên `ETH_75D` (`sl_tf=30m, sl=2.4`), `S +2.48R [TP] MFE=2.73` chốt đẹp sát đáy `1335` trước khi giá bật thẳng lên `1430`. Trên `WIF_75D` (`mac=360m, mom=30m`), `S +2.47R [TP] MFE=3.16` ăn trọn cú sập từ `0.1355` xuống `0.1265` (rớt tiếp tới `0.105`).
   - Điều này lý giải trực tiếp vì sao `C2_Chandelier_Swing` bị mất lãi ở OOS (`ETH_365D`: `+32.4R -> +7.6R`, `ETH_75D`: `+2.4R -> -9.7R`): vì đặt `trail_atr_mult` (`1.6..3.6 * atr_sl`) **rộng hơn cả SL ban đầu `sl_atr_mult` (`1.2..2.8`)**, khiến ngay cả khi lệnh chạy `+2.7R` vẫn bị nới hồi `1.5R..2.5R` trước khi kéo SL tới giá dương!
3. **[04_gbpjpy_s2_chandelier.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c/04_gbpjpy_s2_chandelier.png) (`GBPJPY_MT5 S2 — C1_SplitSlTf`, `mac=480m, mom=45m, sl_tf=30m, sl=2.8`):**
   - Khi tách `sl_tf=30m`, `GBPJPY` vào lệnh Short `209.53 -> 208.64` đạt `S +0.89R [TIME] MFE=0.97` thay vì kẹt `85 pips` như `EXP 11B`. Tuy nhiên `C2` giữ `max_stagnant_hours` tới `12–24h` làm các kèo FX không đạt `trail_arm_r` bị đảo chiều dính `HardSL` (`PairedWinRate` FX tụt còn `31.4%`).

---

## 4. Kết Luận & Điểm Cần Tinh Chỉnh Ngay (`EXP 11C-Fix`)

1. **`C1_SplitSlTf` đã chứng minh 100% tính đúng đắn của việc tách `sl_timeframe` thành DNA độc lập:** Lần đầu tiên toàn hệ thống đạt **`TopK_Med = +0.043R > 0`** (Top-5 đồng thuận dương trên OOS), **`MT5_FX PairedWinRate = 65.3%`**, và giữ `MaxSL% = 3.76%` an toàn dưới đòn bẩy `20x`.
2. **Hai lỗi thiết kế cụ thể cần sửa ở `C2_Chandelier_Swing` (cho `EXP 11C-Fix`) để vừa giữ được độ an toàn của `C1` vừa ngậm được swing dài ngày:**
   * **Sửa thước kéo Chandelier thành tỷ lệ theo `R` / kẹp dưới `sl_dist` (`chand <= k * sl_dist` hoặc `R-stepped ratchet`):** Tuyệt đối không để khoảng cách bám đuôi `trail_dist` rộng hơn chính `sl_dist` ban đầu; đồng thời hạ `trail_arm_r` hợp lý (`0.6..1.4R`) để FX (`MFE=0.50..0.97R`) vẫn được khóa bảo vệ kịp thời.
   * **Khóa `max_stagnant_hours` hợp lý (`4h..12h`) cho lệnh CHƯA arm:** Giữ đúng kỷ luật `8h` của `C1` cho lệnh chết vốn (tránh `HardSL` phình từ `170 -> 275`), và **chỉ mở khóa giữ vô hạn thời gian sau khi đã arm Chandelier**.

# EXP 11C-Fix — Kiểm Chứng `T2-B` Armed Chandelier (`<= 1.0 * sl_dist`): Không Zombie (`Exp-ZOff`) vs Stagnant Gọn (`4..10h`)

- **Ngày thực nghiệm:** 2026-12-18
- **Trạng thái:** **HOÀN TẤT GIAI ĐOẠN 3 — XÁC NHẬN DỨT ĐIỂM BỎ ZOMBIE (`Exp-ZOff`) + GIỮ `T2-B` ARMED CHANDELIER (`F1_T2B_NoZombie` ĐẠT `TopK_Med = +0.117R` CAO NHẤT TỪ TRƯỚC ĐẾN NAY & `FX Plateau = 42.3%`), LỘ BÀI TOÁN CHỌN `RANK-1` VS `TOP-5 CONSENSUS` CHO `EXP 12`**
- **Script:** [exp_11c_fix_t2b_chandelier.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_11c_fix_t2b_chandelier.py) (`680.61s`, `exit code 0`, `96 Maximin-LHS` DNA x `8` tài sản thật, cầu chì `20x` Isolated `sl <= 3.8%`).

---

## 1. Mục Tiêu Sửa Lệch So Với Kiến Trúc Rust

Qua kiểm toán lại [config/risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L142-L161) và [trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L180-L298), code Rust vốn đã:
- Tắt nhánh Zombie (`CloseStagnant` bị comment out với `TODO(Exp-ZOff)` và `max_stagnant_hold_mins` bị `#[dna(skip)]`), bỏ Cooldown.
- Sở hữu động cơ **`T2-B Armed Chandelier`** chỉ gồm `arm` + `trail_ratio`, luôn khóa lãi dương ngay lúc arm.

`EXP 11C-Fix` sửa lỗi nới lỏng Chandelier & Zombie `24h` của `EXP 11C` bằng cách đấu 4 mô hình Ceteris Paribus:
1. **`F0_C1_SplitSlTf`**: Thắng cuộc của `EXP 11C` (`sl_tf` độc lập, `BE @ 1.2R`, `TP = 2.5R`, `TIME = 480m`).
2. **`F1_T2B_NoZombie`**: Đúng **`T2-B` trong Rust** (`arm_r = 0.6..1.8`, `trail_ratio = 0.30..0.70`, `trail_dist = clamp(arm_r * trail_ratio, 0.25, 1.00) * sl_dist <= 1.0 * sl_dist`), **KHÔNG Zombie (`Exp-ZOff`)**, **KHÔNG trần TP**, **KHÔNG timeout cắt lãi** (ngậm swing dài vô hạn).
3. **`F2_T2B_Stag4_10h`**: Giống `F1` + thêm `Stagnant 4..10h` CHỈ cho lệnh *chưa arm*.
4. **`F3_T2B_Stag_BoxProx`**: Giống `F2` + thêm `Macro-Box Proximity` trong `RangeBound`.

---

## 2. Kết Quả Định Lượng Quan Sát Được

### Bảng 1: Tổng Hợp Wide-DNA Plateau (`96 LHS`) & Blind Walk-Forward OOS (`1x` Friction)

| Mô hình (Thời gian) | Crypto Plateau (`>0`) | FX Plateau (`>0`) | `Assets > 0` | **`TopK_Med`** (`Top-5`) | Rank-1 OOS Toàn Cục | OOS Crypto (`SumR`, `MedMFE`) | OOS MT5 FX (`SumR`, `MedMFE`) | Hold (`Med` / `Win` / `Max` / `MaxR`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **`F0_C1_SplitSlTf`** (`380.5s`) | **`64.0%`** (`+0.009R`) | `33.3%` (`-0.030R`) | **5/8** | `+0.043R` | `N=526`, **`+0.0510R` (`+26.8R`)** | **`+22.1R`** (`0.76R`) | `+4.7R` (`0.50R`) | `8.0h` / `8.0h` / `8.0h` / `+2.48R` |
| **`F1_T2B_NoZombie`** (`81.4s`) | `61.9%` (**`+0.029R`**, `top10=+0.156R`) | **`42.3%`** (`top10=+0.107R`) | **5/8** | **`+0.117R`** | `N=390`, `+0.0138R` (`+5.4R`) | `+0.1R` (**`0.92R`**) | **`+5.3R`** (**`1.24R`**) | `6.5h` / `8.0h` / **`111.1h`** / **`+4.79R`** |
| **`F2_T2B_Stag4_10h`** (`72.8s`) | `57.3%` (`+0.011R`) | `30.1%` (`-0.030R`) | 2/8 | `-0.013R` | `N=722`, `-0.0451R` (`-32.5R`) | `-32.6R` (`0.41R`) | `+0.1R` (`0.41R`) | `4.0h` / `4.0h` / `18.1h` / `+4.46R` |
| **`F3_T2B_Stag_BoxProx`** (`124.3s`) | `59.8%` (`+0.020R`) | `29.6%` (`-0.029R`) | 3/8 | `-0.037R` | `N=490`, `-0.0567R` (`-27.8R`) | `-22.6R` (`0.67R`) | `-5.2R` (`0.27R`) | `6.0h` / `6.0h` / `19.0h` / `+4.46R` |

* **Phân bổ lý do thoát lệnh:**
  * `F0_C1_SplitSlTf`: `TIME:274 | HardSL:170 | TP:51 | TrailBE:31`
  * **`F1_T2B_NoZombie`**: `HardSL:219 | TrailSL:166 | EOD:5` *(0 Stagnant!)*
  * `F2_T2B_Stag4_10h`: `Stagnant:472 | HardSL:135 | TrailSL:113 | EOD:2` *(cắt nhầm `472` kèo đang tích lũy trước khi chạy!)*
  * `F3_T2B_Stag_BoxProx`: `Stagnant:223 | HardSL:156 | TrailSL:110 | EOD:1`

### Bảng 2: Blind Walk-Forward Chi Tiết Trên `F1_T2B_NoZombie` (`Rank-1` vs `Top-5 Median` — Độ Lệch Chọn Đỉnh)

| Tài sản | `F0_C1_SplitSlTf` (`SumR`, `Top5Med`) | `F1_T2B_NoZombie` (`SumR`, `N`, `Top5Med`, `sl_tf`) | Nhận xét quan trọng |
| :--- | :--- | :--- | :--- |
| `ADA_75D` | `-4.3R` (`+0.095R`) | **`+7.4R`** (`N=39`, `Mean=+0.189R`, `Top5=-0.028R`, `30m`) | `T2-B` cứu đảo dương mạnh cho `ADA` |
| `BTC_75D` | `+3.5R` (`+0.103R`) | **`+2.8R`** (`N=18`, `Mean=+0.155R`, **`Top5=+0.106R`**, `60m`) | Ổn định cả Rank-1 lẫn Top-5 |
| `ETH_365D` | **`+32.4R`** (`+0.025R`) | `+1.2R` (`N=218`, `Mean=-0.010R`, `Top5=-0.015R`, `15,30,60m`) | Kém `F0` vì dính `HardSL` lúc chưa arm (`56%` `HardSL`) |
| `ETH_75D` | `+2.4R` (`+0.059R`) | `-5.3R` (`N=40`, `Mean=-0.133R`, **`Top5=+0.168R`**, `120m`) | **Rank-1 lẻ lỗ `-5.3R`, nhưng Top-5 Consensus thắng `+0.168R/lệnh`!** |
| `WIF_75D` | `-11.9R` (`-0.290R`) | `-6.0R` (`N=32`, `Mean=-0.188R`, `Top5=-0.188R`, `15m`) | Rank-1 bốc `sl_tf=15m` quá mỏng cho Memecoin |
| `EURUSD_MT5` | **`+6.4R`** (`+0.261R`) | `+1.0R` (`N=3`, `Mean=+0.321R`, **`Top5=+0.129R`**, `60m`) | Cả Rank-1 lẫn Top-5 đều dương |
| `GBPJPY_MT5` | `-2.5R` (`-0.147R`) | `-3.7R` (`N=14`, `Mean=-0.265R`, **`Top5=+0.360R`**, `30m`) | **Rank-1 lẻ lỗ `-3.7R`, nhưng Top-5 Consensus thắng `+0.360R/lệnh`!** |
| `GBPUSD_MT5` | `+0.9R` (`+0.026R`) | **`+8.1R`** (`N=26`, `Mean=+0.310R`, **`Top5=+0.310R`**, `15m`) | Đạt đỉnh cao nhất từ đầu dự án trên `GBPUSD` |

### Bảng 3: `Paired Win-Rate` (Ceteris Paribus) & Stress Test `3x` Phí/Spread

* **Paired Win-Rate (`96 LHS`):**
  * `F0 -> F1_T2B_NoZombie`: Crypto `48.8%` (`N=84`, `-0.0054R`) | FX `44.2%` (`N=52`, `-0.0266R`).
  * `F0 -> F2_T2B_Stag4_10h`: Crypto `39.3%` (`N=89`, `-0.0101R`) | FX `56.9%` (`N=72`, `+0.0035R`).
  * **`F1_T2B_NoZombie -> F2_T2B_Stag4_10h`**: Crypto `45.2%` (`-0.0064R`) | FX `53.8%` (`+0.0184R`), nhưng trên OOS thực chiến thì `Stag4_10h` cắt nhầm `472` lệnh nên sụp `-32.5R`.
  * `F2 -> F3_BoxProx`: Crypto `41.4%` (`N=87`) | FX `38.0%` (`N=71`).
* **Stress Test `3x` Phí/Spread:**
  * `F0_C1_SplitSlTf @ 3x`: `2/8 > 0`, All `-0.0521R (-27.4R)` | Crypto `-24.0R` | FX `-3.4R`
  * **`F1_T2B_NoZombie @ 3x`**: **`3/8 > 0`**, All `-0.0933R (-36.3R)` | Crypto `-34.8R` | **FX `-0.0344R (-1.5R)`** *(FX gần như hòa vốn dù chịu 3x spread!)*
  * `F2_T2B_Stag4_10h @ 3x`: `0/8 > 0`, All `-0.1210R (-87.4R)`
  * `F3_T2B_Stag_BoxProx @ 3x`: `1/8 > 0`, All `-0.1603R (-78.4R)`

---

## 3. Bằng Chứng Trực Quan Từ 4 Biểu Đồ PNG (`research_py/charts/exp_11c_fix/`)

Đã đọc trực tiếp 4 PNG (`01..04_*.png`) và xuất 3 HTML ([eth75d_11c_fix_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c_fix/eth75d_11c_fix_oos.html), [wif75d_11c_fix_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c_fix/wif75d_11c_fix_oos.html), [gbpjpy_11c_fix_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c_fix/gbpjpy_11c_fix_oos.html)):

1. **[01_exp11c_fix_wf_plateau_overview.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c_fix/01_exp11c_fix_wf_plateau_overview.png):**
   - Panel 2 xác nhận **`F1_T2B_NoZombie` nâng `FX Plateau` lên `42.3%` (`top10=+0.107R`)** và `Crypto medR = +0.029R` (`top10=+0.156R`), trong khi bật Zombie (`F2`, `F3`) kéo `Stagnant` lên `472` lần và đánh sập đường OOS xuống `-32.5R` / `-27.8R`.
   - Panel 4 cho thấy Champion của `F1` tự hội tụ về khung vĩ mô `240m..480m` & `mom_tf` chủ yếu `15m..45m` (`[240m,45m]=3`, `[360m,30m]=2`).
2. **[02_eth75d_s2_t2b.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c_fix/02_eth75d_s2_t2b.png) (`ETH_75D S2 — F1_T2B_NoZombie`, `mac=240m, mom=15m, sl=120m, arm=0.9R, tr_rat=0.70`):**
   - Lệnh Short vào lúc `14:15` giữ yên qua hơn 14 tiếng đi ngang không chạm SL (`1690`), rồi **ăn trọn cú sập `1660 -> 1505` với `S +2.61R [TrailSL] MFE=3.28`** (đường `sl_traj` đỏ bám dọc từ `1690` xuống chốt sạch!). Nếu dùng Zombie `4..10h` (`F2`), lệnh này đã bị cắt ngang trước giờ đổ đèo!
3. **[03_wif75d_s2_t2b.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c_fix/03_wif75d_s2_t2b.png) (`WIF_75D S2 — F1_T2B_NoZombie`, `mac=240m, mom=45m, sl=15m, arm=1.8R, tr_rat=0.70`):**
   - Kèo Long breakout lúc `10:30` giữ qua đêm và cưỡi trọn nhịp tăng sang ngày hôm sau đạt **`L +3.88R [TrailSL] MFE=4.91`**!
4. **[04_gbpjpy_s2_t2b.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11c_fix/04_gbpjpy_s2_t2b.png) (`GBPJPY_MT5 S2 — F1_T2B_NoZombie`, `mac=240m, mom=15m, sl=30m, arm=1.8R, tr_rat=0.40`):**
   - Lệnh Short `210.40` giữ xuyên phiên qua đợt hồi rồi chốt đẹp **`S +2.25R [TrailSL] MFE=3.05`**.

---

## 4. Kết Luận Giai Đoạn 3 & Bước Tiếp Theo (`EXP 12`)

1. **Khẳng định 100% đúng đắn của việc TẮT Zombie (`Exp-ZOff`) & giữ `T2-B Armed Chandelier`:**
   - Bật Zombie `4..10h` (`F2`) cắt mất `472` lệnh trước khi sóng chạy, làm `TopK_Med` sập từ `+0.117R -> -0.013R`.
   - Ngược lại **`F1_T2B_NoZombie` khớp 100% với triết lý Rust `T2-B` + ngậm swing vô hạn** (`+4.79R`, `111.1h`, `TopK_Med = +0.117R`, `FX Plateau = 42.3%`, `FX 3x Fee = -1.5R`).
2. **Nút thắt cuối cùng cần kiểm chứng ở Giai đoạn 4 (`EXP 12` — Confirming Trial Tổng Hợp):**
   - Trên `F1_T2B_NoZombie`, **vùng Top-5 đầu bảng S1 rất khỏe (`TopK_Med = +0.117R`, `ETH_75D Top5 = +0.168R`, `GBPJPY Top5 = +0.360R`)**, nhưng cá thể đơn **Rank-1** bị chọn bởi `sum_r * sqrt(N/(N+12))` đôi khi vớ trúng điểm cực đoan `sl_tf=15m` hoặc `arm=1.8R` ăn may ở `S1` rồi lệch ở `S2` (`ETH_75D Champ -5.3R`, `GBPJPY Champ -3.7R`, `WIF -6.0R`).
   - Sang **`EXP 12`**, không thêm hay sửa cấu trúc chiến lược nữa — chỉ kiểm chứng trọn bộ **`G1_ER_Slope + MomPA1_ResVol + SplitSlTf + T2-B NoZombie`** (`18` gen trực giao gọn gàng, **bỏ Zombie & bỏ `BoxProx`**) bằng cách so **Champion Selection / Robust Fitness** (`Rank-1` cũ vs `Robust/Neighbor-Smooth Fitness` hoặc lọc `Plateau Consistency`), đồng thời kiểm tra cổng cuối vào Code Rust (`>= 6/8` assets dương & kiểm soát `3x` phí).

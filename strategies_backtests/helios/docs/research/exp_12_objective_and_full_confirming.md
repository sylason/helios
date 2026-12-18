# EXP 12 (PA A) — Confirming Trial Tổng Hợp `18-DNA` & Kiểm Định 4 Hàm Objective (`128 Maximin-LHS` x `8` Tài Sản Thật)

- **Ngày thực nghiệm:** 2026-12-18
- **Trạng thái:** **VƯỢT QUA TOÀN BỘ CỔNG RUST-READINESS (`PASSES RUST-READINESS GATES`) — SẴN SÀNG LẬP PLAN 2 (`MomentumIgnition`) & PLAN 3 (`Risk + FlatTop Objective`)**
- **Script:** [exp_12_objective_and_full_confirming.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_12_objective_and_full_confirming.py) (`652.08s`, `exit code 0`, `128 Maximin-LHS` DNA x `8` tài sản thật, giữ nguyên 100% logic chiến lược **18 gen trực giao**: `G1_ER_Slope` + `MomPA1_ResVol` + `Split sl_tf` + `T2-B NoZombie` + cầu chì `20x` Isolated `sl <= 3.8%`).

---

## 1. Động Lực Thực Nghiệm & 4 Hàm Objective So Sánh

Ở `EXP 11C-Fix`, dù `TopK_Med = +0.117R`, việc chọn đơn lẻ `Rank-1` bằng hàm `score_py_legacy` của `dna_lab.py` khiến nhiều fold bị lệch về cá thể cực đoan (`mom=5m, sl=15m`). `EXP 12` khóa cứng toàn bộ chiến lược **18 gen** và chỉ kiểm định **4 phương pháp chấm điểm chọn Champion trên `S1` -> chạy mù trên `S2` (và `Q1->Q4` trên `ETH_365D`)**:

1. **`Obj0_PyLegacy`**: `sum_r * sqrt(N/(N+12)) - 0.25 * dd_r` (cũ của `dna_lab.py`).
2. **`Obj1_RustUniversal`**: Port **1:1** hàm `calculate_universal_fitness` hiện tại của [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L949-L1034) (`(ret / (dd + 2.0)) * sample_scale * consistency_4 * anti_lottery`, với `custom_1` từ [core.rs L459–531](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L459-L531) và `custom_2` từ [L742–746](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/stats/core.rs#L742-L746)).
3. **`Obj2_RustUniv_WFEGate`**: Quy trình 2 bước của [prospector_runner.rs L546–651](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L546-L651) — train trên `80%` đầu `S1` -> lọc Top-10 đa dạng qua Validation Gate `20%` cuối `S1` (`val_ret >= 0`, `val_trades >= 1`, `val_dd <= 15%`) -> chạy mù trên `S2`.
4. **`Obj3_FlatTop_Plateau`**: Lấy Top-16 đa dạng khỏe nhất theo `Obj1_RustUniversal`, rồi chọn cá thể có `0.50 * norm_fit + 0.35 * neighbor_pos_rate + 0.15 * tanh(neighbor_med_r * 5)` trên **8 hàng xóm DNA gần nhất** (chống đỉnh nhọn cô độc).

---

## 2. Kết Quả Định Lượng Quan Sát Được (`1x` & `3x` Phí/Spread)

- **Wide-DNA Plateau (`128 Maximin-LHS` toàn bộ sau warmup):**
  - **Crypto:** **`53.3%`** (`med = +0.010R`, `top10 = +0.193R`)
  - **MT5_FX:** **`40.0%`** (`med = -0.062R`, `top10 = +0.187R`)

### Bảng 1: So Sánh 4 Hàm Objective Trên Đúng Cùng 128 DNA x 8 Tài Sản (`Blind Walk-Forward`)

| Objective | `Assets > 0` (`1x`) | `TopK_Med` | OOS Toàn Cục `1x` (`N`, `MeanR`, `SumR`) | OOS Crypto (`SumR`, `MedMFE`) | OOS MT5 FX (`SumR`, `MedMFE`) | **`3x` Fee Stress (`Assets > 0`, `MeanR`, `SumR`)** |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| **`Obj0_PyLegacy`** | 3/8 | `-0.043R` | `N=639`, `+0.0278R` (`+17.8R`) | `+13.9R` (`0.94R`) | `+3.9R` (`1.19R`) | `2/8`, `-0.0904R` (**`-57.8R`** \| Cr `-51.7R`, FX `-6.0R`) |
| **`Obj1_RustUniversal`** | **6/8** | **`+0.049R`** | `N=248`, `+0.1154R` (**`+28.6R`**) | `+21.6R` (`0.94R`) | **`+7.0R`** (`1.22R`) | **`5/8`**, **`+0.0060R` (`+1.5R`** \| Cr `-2.2R`, **FX `+3.7R`**) |
| **`Obj2_RustUniv_WFEGate`** | 5/8 | `+0.013R` | `N=205`, `+0.0237R` (`+4.9R`) | `-3.0R` (`1.00R`) | **`+7.8R`** (`1.22R`) | `4/8`, `-0.0427R` (`-8.6R` \| Cr `-14.1R`, **FX `+5.5R`**) |
| **`Obj3_FlatTop_Plateau`** | **6/8** | **`+0.049R`** | `N=292`, **`+0.1599R` (`+46.7R`)** | **`+39.7R`** (**`1.03R`**) | **`+7.0R`** (`1.22R`) | **`5/8`**, **`+0.0626R` (`+18.3R`** \| **Cr `+14.6R`, FX `+3.7R`**) |

*(Tham chiếu `Ref_Top5_EqualMean` chia đều 5 danh mục: `WeightedSum = +6.4R`, `TopK_Med = +0.061R`.)*

### Bảng 2: Chi Tiết Blind OOS Theo Từng Tài Sản (`Obj1_RustUniversal` vs `Obj3_FlatTop_Plateau`)

| Tài sản | `Obj0_PyLegacy` (`1x` / `3x`) | `Obj1_RustUniversal` (`1x` / `3x` \| `TF` chọn) | `Obj3_FlatTop_Plateau` (`1x` / `3x` \| `TF` chọn) |
| :--- | :--- | :--- | :--- |
| `ETH_75D` | `-7.1R` / `-8.8R` | **`+2.9R`** / **`+2.6R`** (`360m/45m/sl=240m`) | **`+2.9R`** / **`+2.6R`** (`360m/45m/sl=240m`) |
| `ADA_75D` | `-13.8R` / `-22.0R` | **`+3.0R`** / **`+1.6R`** (`360m/30m/sl=30m`) | **`+3.0R`** / **`+1.6R`** (`360m/30m/sl=30m`) |
| `WIF_75D` | `-16.6R` / `-29.9R` | `-10.0R` / `-11.6R` (`120m/60m/sl=30m`) | **`+0.1R`** / `-0.6R` (`360m/30m/sl=30m`) |
| `BTC_75D` | `-3.3R` / `-7.0R` | **`+4.6R`** / `-2.7R` (`240m/45m/sl=15m`) | `-3.3R` / `-7.0R` (`480m/10m/sl=60m`) |
| `ETH_365D` | `+54.7R` / `+15.9R` | **`+21.1R`** / **`+7.9R`** (`360m/30m/sl=60m`) | **`+37.0R`** / **`+18.0R`** (`360m/30m/sl=60m`) |
| `EURUSD_MT5` | `-1.2R` / `-2.6R` | `-1.2R` / `-2.6R` (`120m/60m/sl=30m`) | `-1.2R` / `-2.6R` (`120m/60m/sl=30m`) |
| `GBPUSD_MT5` | `+4.2R` / `+2.3R` | **`+2.1R`** / **`+1.6R`** (`480m/30m/sl=60m`) | **`+2.1R`** / **`+1.6R`** (`480m/30m/sl=60m`) |
| `GBPJPY_MT5` | `+0.9R` / `-5.8R` | **`+6.2R`** / **`+4.7R`** (`240m/45m/sl=30m`) | **`+6.2R`** / **`+4.7R`** (`240m/45m/sl=30m`) |

---

## 3. Bằng Chứng Trực Quan Từ 3 Biểu Đồ PNG (`research_py/charts/exp_12/`)

Đã đọc trực tiếp 3 PNG và xuất 2 HTML tương tác ([eth75d_exp12_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_12/eth75d_exp12_oos.html), [gbpjpy_exp12_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_12/gbpjpy_exp12_oos.html)):

1. **[01_exp12_objectives_overview.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_12/01_exp12_objectives_overview.png):**
   - Đường cam (`Obj3_FlatTop_Plateau`, `+46.7R`) và đường xanh dương (`Obj1_RustUniversal`, `+28.6R`) tăng dốc và mượt hơn hẳn đường đỏ `Obj0_PyLegacy` (tụt tới `-43R` ở 200 lệnh đầu vì chọn sai `5m/15m` ở `ETH/ADA/WIF`).
2. **[02_eth75d_s2_exp12.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_12/02_eth75d_s2_exp12.png) (`ETH_75D S2 — Obj3_FlatTop_Plateau`, `mac=360m, mom=45m, sl=240m, arm=0.9R`):**
   - Kèo Short giữ chắc trong nền `RangeBound(86%)` rồi ăn sóng giảm đạt `S +1.56R [TrailSL] MFE=2.13`.
3. **[03_gbpjpy_s2_exp12.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_12/03_gbpjpy_s2_exp12.png) (`GBPJPY_MT5 S2 — Obj3_FlatTop_Plateau`, `mac=240m, mom=45m, sl=30m, arm=1.2R`):**
   - Đường `sl_traj` màu cam nâng bậc thang rõ nét từ `208.02 -> 209.02 -> 209.30` khi giá đi xuyên `RangeBound -> Neutral -> TrendBull`, ăn trọn con sóng swing gần 2 ngày đạt **`L +2.88R [TrailSL] MFE=3.45`**.

---

## 4. Kết Luận Giai Đoạn 4 & Đánh Giá Cổng Vào Code Rust

1. **Hàm `calculate_universal_fitness` (`Obj1`) của Rust ĐÃ ĐẠT CHUẨN — thủ phạm lệch ở các thí nghiệm trước là `score_py_legacy` (`Obj0`):**
   - Đổi từ `Obj0 -> Obj1` ngay lập tức kéo `Assets > 0` từ **`3/8 -> 6/8`**, `TopK_Med` từ `-0.043R -> +0.049R`, `MeanR` từ `+0.0278R -> +0.1154R` (`+28.6R`), và **lần đầu tiên vượt mốc dương dưới áp lực `3x` Phí/Spread (`+1.5R`, `5/8 > 0`)**.
2. **Nếu cộng thêm kiểm tra Bình Nguyên Lân Cận (`Obj3_FlatTop_Plateau` trong quần thể GA):**
   - Giữ nguyên `6/8` dương (`TopK_Med = +0.049R`), nâng tiếp hiệu suất OOS lên **`+46.7R` (`+0.1599R/lệnh`)** và **`3x` Fee Stress dương tới `+18.3R` (`Crypto +14.6R`, `FX +3.7R`, `5/8 > 0`)**, giải quyết luôn ca `WIF_75D` (`-10.0R -> +0.1R`).
3. **Đủ điều kiện hoàn toàn để chốt 3 Plans kiến trúc (`Gatekeeper` -> `MomentumIgnition` -> `Risk + Obj1 Pure`) trước khi đưa sang `swarm-planner` + `/swarm`.**

---

## 5. Phụ Lục Kiểm Chứng Bổ Sung (`EXP 12B`: `First-Pass WFE` & `Post-GA 8-Perturb`)

* **Script:** [exp_12b_wfe_and_perturb_check.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_12b_wfe_and_perturb_check.py) (`859.06s`, `exit code 0`, `128 Maximin-LHS` x `8` assets).
* **Kết quả kiểm chứng giả thuyết phản biện từ `/helios-audit`:**

| Phương pháp | `Assets > 0` (`1x`) | OOS `1x` (`N`, `MeanR`, `SumR`) | OOS Crypto / FX | **`3x` Fee Stress (`Assets > 0`, `SumR`)** |
| :--- | :---: | :---: | :---: | :--- |
| **`Obj1_RustUniversal`** *(Toàn `S1`, không WFE 3 ngày)* | **6/8** | `N=248`, **`+0.1154R` (`+28.6R`)** | Cr `+21.6R` / FX `+7.0R` | **`5/8`**, **`+1.5R`** (`+0.0060R`, Cr `-2.2R`, FX `+3.7R`) |
| **`Obj2_OldWFE_3d`** *(Code Rust cũ: reject `0-tr`, re-rank 3d)* | 5/8 | `N=230`, `+0.0409R` (`+9.4R`) | Cr `-4.0R` / FX `+13.4R` | `4/8`, `-11.2R` (`-0.0488R`, Cr `-14.7R`, FX `+3.5R`) |
| **`Obj2B_FirstPass_WFE_3d`** *(Allow `0-tr`, First-Pass `Obj1`, 3d)* | 5/8 | `N=265`, `+0.0406R` (`+10.8R`) | Cr `+9.0R` / FX `+1.8R` | `4/8`, `-12.8R` (`-0.0484R`, Cr `-6.0R`, FX `-6.7R`) |
| **`Obj2C_FirstPass_WFE_20p`** *(Allow `0-tr`, First-Pass `Obj1`, 20%)* | 6/8 | `N=188`, `+0.0671R` (`+12.6R`) | Cr `-2.6R` / FX `+15.2R` | `5/8`, `-8.8R` (`-0.0470R`, Cr `-21.0R`, FX `+12.2R`) |
| **`Obj3B_PostGA_8Perturb`** *(Rung `8` hàng xóm quanh Top-8)* | 4/8 | `N=198`, `-0.0434R` (`-8.6R`) | Cr `-15.6R` / FX `+7.0R` | `4/8`, `-21.2R` (`-0.1086R`, Cr `-24.9R`, FX `+3.7R`) |

* **Kết luận dứt khoát từ `EXP 12B`:**
  1. **Loại bỏ `Obj3B_PostGA_8Perturb` (`-8.6R`)** — không đưa kỹ thuật rung nhiễu chưa đạt vào Plan 3.
  2. **MỌI biến thể WFE Gate cắt cửa sổ cuối (`3d` hay `20%`) đều thua `Obj1_RustUniversal` thuần** (`+9.4R..+12.6R` vs **`+28.6R`**, và `3x Fee` âm `-8.8R..-12.8R` vs **`+1.5R`**) vì cắt mất dữ liệu mới nhất khỏi In-Sample và loại oan `Rank #1` (VD `BTC +4.6R -> -8.0R`, `GBPJPY +6.2R -> +0.9R`) chỉ vì 1–2 lệnh nhiễu trong 3 ngày validation!
  3. **Chốt thiết kế Plan 3:** Dùng **`Obj1_RustUniversal` nguyên bản trên 100% cửa sổ train 30 ngày (tắt nhánh cắt WFE 3 ngày gây nhiễu `validation_span_bars = 0` trong `ProspectorRunner`)** — vừa triệt tiêu vi phạm Chốt #16 (`val_trades == 0`), vừa bảo toàn 100% hiệu năng **`6/8 > 0`, `+28.6R`, `3x Fee = +1.5R`**.

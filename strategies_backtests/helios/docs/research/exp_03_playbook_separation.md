# Nhật Ký Thực Nghiệm `/helios-lab` — EXP 03: Conditional Playbook-Separation Oracle (`kand / yata / ferro_trade`)

- **Ngày:** `2026-12-16`
- **Chế độ:** `Quick Probe` (Thử nghiệm điều kiện trên kho indicator sẵn có của `ferro_trade` / `kand` / `yata`)
- **Script:** [exp_03_playbook_separation.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_03_playbook_separation.py)
- **Dữ liệu:** `ETH_75D`, `ADA_75D`, `WIF_75D`, `BTC_75D` (mỗi asset tách 2 split tuần tự `S1` và `S2`; phí khứ hồi `0.08%`, khớp `open[i+1]`). *(Chưa có data FX thật do Dukascopy chặn IP).*

---

## 1. Phân Phối Thực Tế `[P10, P50, P90]` (`Empirical Scale Sync` trên khung `1h`)

| Asset | `ADX` | `ER` | `Squeeze` | `|DirF|` (`tanh(Slope/ATR)`) | `Chop` | `AroonOsc` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`ETH_75D`** | `[15.01, 25.56, 42.94]` | `[0.04, 0.24, 0.56]` | `[0.21, 0.53, 0.79]` | `[0.02, 0.10, 0.28]` | `[35.45, 49.69, 63.36]` | `[14.29, 50.00, 92.86]` |
| **`ADA_75D`** | `[14.00, 24.22, 40.00]` | `[0.04, 0.23, 0.53]` | `[0.24, 0.52, 0.76]` | `[0.02, 0.11, 0.26]` | `[37.55, 50.50, 64.08]` | `[21.43, 57.14, 92.86]` |
| **`WIF_75D`** | `[13.14, 21.96, 42.21]` | `[0.04, 0.23, 0.52]` | `[0.24, 0.51, 0.76]` | `[0.02, 0.11, 0.26]` | `[37.37, 50.17, 63.37]` | `[21.43, 57.14, 92.86]` |
| **`BTC_75D`** | `[14.62, 25.39, 45.37]` | `[0.05, 0.25, 0.55]` | `[0.21, 0.47, 0.74]` | `[0.02, 0.13, 0.30]` | `[36.59, 48.57, 61.19]` | `[21.43, 57.14, 92.86]` |

> **Nhận xét thang đo:** `ADX`, `ER`, `Chop`, `Squeeze`, `AroonOsc` có phân phối `[P10, P50, P90]` **cực kỳ đồng nhất giữa cả 4 đồng coin khác thanh khoản (`BTC` -> `WIF`)** — chứng minh tính chất **phi thứ nguyên Universal** của các chỉ báo này.

---

## 2. Kết Quả Đấu 8 Asset-Splits (`1h` Rolling) & Quét Đa Khung (`30m, 1h, 2h`)

### 2.1. Tổng hợp tại `1h` Rolling (`PHẦN 2`, 8 asset-splits)
- **`H0_ffill` (`EMA + Chop 14`, `0% RangeBound`):** Không có khả năng tách `RangeBound`; ở `Trending` đạt `Brk = -0.091`, `PB = -0.058`, `MeanRev@Trend = -0.076` (tương đương/kém hơn ngẫu nhiên).
- **`H_rand` (Placebo ngẫu nhiên):** `Brk(T>R) = 5/8`, `PB(T>R) = 5/8`, `MR(R>T) = 4/8`.
- **`C2_Sq_LinR` (`Squeeze + LinReg/ATR + ER`):** **BÁC BỎ** — Bị đảo ngược bản chất ở `1h` (`MR R>T = 0/8`, `Brk T>R = 1/8`; đặt `~70%` thời gian vào `RangeBound`, khiến `MeanRev@Trend` `-0.016` lại tốt hơn `MeanRev@Range` `-0.132`). Quét đa khung `30m/1h/2h` cũng đều âm `MR(R-T)` (`-0.039`, `-0.112`, `-0.028`).
- **`C3_ST_Chop` (`SuperTrend + Choppiness`):** **BÁC BỎ** tại `1h` & `2h` (`Brk T>R = 2/8`, `PB T>R = 2/8`, `MR R>T = 2/8` ở `1h`; `MR(R-T) = -0.078` ở `1h` và `-0.017` ở `2h` — chỉ sáng nhẹ ở `30m`).
- **`C4_Aroon` (`yata::Aroon`):** **NỔI BẬT TẠI `1h` & `2h`** — Tại `1h`, thắng cả 2 vế vượt `H_rand`: `Brk(T>R) = 6/8` (`-0.084` vs `-0.132`) và `MR(R>T) = 6/8` (`-0.043` vs `-0.084`). Tại `2h` (`120m`): **`Mean Brk(T-R) = +0.093`**, **`Mean MR(R-T) = +0.045` (`3/4` assets)**. *(Nhược điểm hiện tại ở ngưỡng thô `osc>=50`: gán `64–74%` vào `Trending`, chỉ `12–20%` vào `RangeBound`.)*
- **`C1_ADX_ER` (`ferro_trade` có sẵn 100% Rolling):** Tại `60m` bị trễ (`MR R>T = 2/8`), **NHƯNG khi nâng sang `120m` (`2h`) lại BẬT MẠNH ĐỒNG NHẤT `4/4` ASSETS**:
  - `Mean PB(T-R) = +0.037`
  - `Mean MR(R-T) = +0.057` (**dương trên cả `4/4` assets: ETH, ADA, WIF, BTC!**)
  - `Mean Brk(T-R) = +0.003` (trung tính, phù hợp với việc Breakout có thể vừa nảy ở đầu trend vừa thoát từ biên Range).

---

## 3. Kết Luận & Bước Tiếp Theo (`exp_04`)

1. **Loại thẳng (`Falsified`):**
   - `H0_ffill` (không tách được `RangeBound`, tụt hậu ở `1h`).
   - `C2_Sq_LinR` (`BB/KC Squeeze + LinReg/ATR` dùng làm cổng `Gatekeeper` bị đảo ngược vai trò ở cả `30m/1h/2h`).
   - `C3_ST_Chop` (`SuperTrend + Chop(14)` gãy ở `1h/2h`).
2. **2 Ứng Viên Sống Sót Vào Vòng `Confirming Trial` (`exp_04`):**
   - **`C1_ADX_ER` (đặc biệt trên khung macro `2h–4h`):** Có sẵn **100% Rolling** trong `ferro_trade` (`adx_rolling`, `efficiency_ratio_rolling`), đạt `MR(R-T) = +0.057` dương `4/4` asset và `PB(T-R) = +0.037` ở `120m`.
   - **`C4_Aroon` (trên khung macro `1h–4h`):** Có sẵn hàm gốc trong `yata::indicators::Aroon`, nhạy chuyển pha sớm nên tách `Breakout(T-R) = +0.093` và `MR(R-T) = +0.045` ở `120m`.
3. **Đề xuất cho `exp_04` (Confirming Trial + Plateau Check trước `/helios-debate`):**
   - Mở rộng sang `TF = 120m` & `240m` (`4h`), kiểm tra chi tiết từng split `S1` & `S2` của cả 4 asset + kiểm tra **Bình nguyên DNA rộng** (`adx_period / aroon_period`, `adx_trend / adx_range`, `aroon_osc`, `min_dwell`) xem cả `C1` và `C4` có giữ được lợi thế tách biệt xuyên suốt dải tham số rộng (và kiểm tra `C1` kết hợp/so sánh `C4`, cũng như tính ổn định trên `ETH_365D` dài hạn!).

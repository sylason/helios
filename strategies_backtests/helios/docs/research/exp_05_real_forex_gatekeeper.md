# EXP 05: Kiểm Định Gatekeeper (C1 ADX+ER vs H0) Trên 3 Cặp Forex HistData Thực Tế

- **Script:** `research_py/experiments/exp_05_real_forex_gatekeeper.py`
- **Loader:** `load_forex_histdata_datasets` trong `research_py/core/data_loader.py` (đọc trực tiếp `research_py/cache/histdata/DAT_ASCII_{SYM}_M1_*.csv`, chuyển múi giờ `EST (UTC-5)` sang `UTC`, lưu cache `.pkl` tại `research_py/cache/{SYM}_histdata_1m.pkl`).
- **Mục tiêu:** Kiểm định liệu `C1_ADX_ER` (ứng viên sống sót trên Crypto 75D ở `exp_04`) có còn giữ được khả năng phân tách Playbook (`Trending` vs `RangeBound`) trên **3 cặp Forex thực tế (`EURUSD`, `GBPUSD`, `GBPJPY`)** có `0-volume = 100%` và `Weekend Gaps ~49h` hay không.

---

## 1. Kiểm Toán Dữ Liệu Forex HistData Thực Tế

| Asset | Bars (1m) | Khoảng thời gian (UTC) | `0-vol%` | Weekend Gaps (>12h) | Micro Gaps (>1m) | Friction giả định | `NATR_2h` `[P10, P50, P90]` | `ADX_2h` `[P10, P50, P90]` | `ER_2h` `[P10, P50, P90]` |
| :--- | :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`EURUSD_FX`** | `77,033` | `2026-09-01 05:00` .. `2026-11-13 21:58` | `100.0%` | `10` (max `49.1h`) | `230` | `0.015%` | `[0.1015, 0.1347, 0.189]%` | `[15.54, 24.97, 43.46]` | `[0.05, 0.24, 0.59]` |
| **`GBPUSD_FX`** | `77,041` | `2026-09-01 05:00` .. `2026-11-13 21:58` | `100.0%` | `10` (max `49.0h`) | `195` | `0.020%` | `[0.1119, 0.1373, 0.1662]%` | `[16.20, 25.98, 44.32]` | `[0.05, 0.27, 0.60]` |
| **`GBPJPY_FX`** | `76,947` | `2026-09-01 05:00` .. `2026-11-13 21:58` | `100.0%` | `10` (max `49.1h`) | `140` | `0.025%` | `[0.1381, 0.1752, 0.2394]%` | `[15.02, 23.93, 41.60]` | `[0.05, 0.27, 0.56]` |

**Nhận xét cấu trúc vật lý:**
- `EURUSD`, `GBPUSD`, `GBPJPY` đều có **100.0% nến `volume == 0`** (Feed giá Spot/CFD từ HistData), và đều có **10 lần đứt gãy cuối tuần (~49h)** cùng `140..230` micro-gap `>1m`.
- `NATR_2h` trung vị trên Forex (`0.135%..0.175%`) nhỏ hơn rất nhiều so với Crypto (vốn thường biến động lớn hơn nhiều lần), chứng tỏ bất kỳ ngưỡng sàn `NATR` hay logic dựa vào `volume` nào mang từ Crypto sang đều phải được chuẩn hóa tương đối hoặc vô hiệu an toàn khi `vol == 0`.

---

## 2. Kết Quả Phân Tách Playbook (`H0_ffill` vs `C1_ADX_ER` vs `C1_PureADX`) — `S1 / S2`

### Bảng so sánh chi tiết trên 3 cặp Forex (`S1` & `S2`)

| Asset | Split | Model | `T%` | `R%` | `N%` | `C%` | `D%` | `Flips` | `BrkSep` | `PBSep` | `MRSep` (`MR@R` / `MR@T`) |
| :--- | :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `EURUSD_FX` | S1 | `H0_ffill_Raw` | `74.1` | `0.0` | `25.8` | `0.1` | `0.0` | `15.2` | `+nan` | `+nan` | `+nan` (`+nan` / `-0.128`) |
| `EURUSD_FX` | S1 | `C1_ADX_ER_San2h` | `45.5` | `24.0` | `30.5` | `0.0` | `0.0` | `52.5` | `-0.265` | `-0.039` | `-0.289` (`-0.276` / `+0.013`) |
| `EURUSD_FX` | S1 | `C1_PureADX_San2h` | `64.1` | `22.9` | `13.0` | `0.0` | `0.0` | `49.2` | `-0.153` | `-0.018` | `-0.229` (`-0.276` / `-0.048`) |
| `EURUSD_FX` | S2 | `H0_ffill_Raw` | `73.2` | `0.0` | `26.6` | `0.2` | `0.0` | `15.0` | `+nan` | `+nan` | `+nan` (`+nan` / `-0.140`) |
| `EURUSD_FX` | S2 | `C1_ADX_ER_San2h` | `38.9` | `40.5` | `20.6` | `0.0` | `0.0` | `28.7` | `-0.221` | `+0.085` | `+0.096` (`-0.111` / `-0.207`) |
| `GBPUSD_FX` | S1 | `H0_ffill_Raw` | `65.5` | `0.0` | `34.5` | `0.1` | `0.0` | `15.5` | `+nan` | `+nan` | `+nan` (`+nan` / `-0.150`) |
| `GBPUSD_FX` | S1 | `C1_ADX_ER_San2h` | `33.2` | `42.6` | `24.2` | `0.0` | `0.0` | `37.2` | `-0.146` | `-0.004` | `-0.053` (`-0.097` / `-0.044`) |
| `GBPUSD_FX` | S2 | `H0_ffill_Raw` | `68.0` | `0.0` | `32.0` | `0.0` | `0.0` | `10.5` | `+nan` | `+nan` | `+nan` (`+nan` / `-0.188`) |
| `GBPUSD_FX` | S2 | `C1_ADX_ER_San2h` | `55.8` | `15.1` | `29.1` | `0.0` | `0.0` | `43.4` | `-0.496` | `-0.043` | `-0.243` (`-0.332` / `-0.089`) |
| `GBPJPY_FX` | S1 | `H0_ffill_Raw` | `64.5` | `0.0` | `35.4` | `0.1` | `0.0` | `13.4` | `+nan` | `+nan` | `+nan` (`+nan` / `-0.104`) |
| `GBPJPY_FX` | S1 | `C1_ADX_ER_San2h` | `31.4` | `32.3` | `36.3` | `0.0` | `0.0` | `48.2` | `+0.161` | `-0.414` | `+0.225` (`+0.020` / `-0.205`) |
| `GBPJPY_FX` | S2 | `H0_ffill_Raw` | `58.6` | `0.0` | `41.4` | `0.0` | `0.0` | `12.2` | `+nan` | `+nan` | `+nan` (`+nan` / `-0.112`) |
| `GBPJPY_FX` | S2 | `C1_ADX_ER_San2h` | `38.1` | `40.3` | `21.6` | `0.0` | `0.0` | `42.6` | `+0.061` | `-0.069` | `-0.138` (`-0.184` / `-0.047`) |

*(Chi tiết đầy đủ cả các dòng `Raw2h` và `San1h` đã ghi nhận trong task log; ở trên là các dòng đại diện so sánh `H0`, `San2h`, `PureADX`.)*

---

## 3. Kiểm Định Bình Nguyên (Plateau Grid 52 Điểm x 3 TF) Trên 3 Cặp Forex

| Mô hình | Khung rolling | Số điểm Grid | `MR=3/3` | `Trend=3/3` | `Both >= 2/3` | `MeanMR` | `MeanTr` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `C1_ADX_ER_FX` | `60m` | `52` | `0 (0.0%)` | `0` | `1 (1.9%)` | `-0.067` | `-0.048` |
| `C1_ADX_ER_FX` | `120m` | `52` | `0 (0.0%)` | `1` | `0 (0.0%)` | `-0.083` | `-0.065` |
| `C1_ADX_ER_FX` | `240m` | `52` | `0 (0.0%)` | `0` | `9 (17.3%)` | `-0.037` | `-0.061` |
| `C1_PureADX_FX` | `60m` | `52` | `2 (3.8%)` | `0` | `1 (1.9%)` | `-0.085` | `-0.062` |
| `C1_PureADX_FX` | `120m` | `52` | `0 (0.0%)` | `1` | `0 (0.0%)` | `-0.085` | `-0.056` |
| `C1_PureADX_FX` | `240m` | `52` | `0 (0.0%)` | `9` | `12 (23.1%)` | `-0.032` | `-0.034` |

---

## 4. Kết Luận Thực Nghiệm Rút Ra Từ `exp_05`

1. **`H0_ffill_Raw` bị mù hoàn toàn với `RangeBound` trên Forex:** Trên cả 6 split (`3 cặp x 2 nửa`), `H0_ffill_Raw` xếp `64.5%..74.1%` (và `58.6%`) thời gian vào `Trending`, `0.0%` vào `RangeBound` (`R% = 0.0`), dẫn tới toàn bộ phép đo `RangeBound` ra `NaN`.
2. **`C1_ADX_ER` thắng trên Crypto 75D (`exp_04`) nhưng SỤP ĐỔ trên Forex thực tế (`exp_05`):**
   - Ngay cả khi quét toàn bộ 52 bộ tham số ở `60m`, `120m`, `240m` trên 3 cặp `EURUSD`, `GBPUSD`, `GBPJPY`: tỷ lệ đạt chuẩn `MR=3/3` là **0.0%** ở mọi khung (`C1_ADX_ER_FX`), `Trend=3/3` tối đa `1/52` ở `120m`, và giá trị trung bình `MeanMR` (`-0.083` .. `-0.037`) lẫn `MeanTr` (`-0.065` .. `-0.048`) đều **ÂM**.
   - **Ý nghĩa phản chứng cực kỳ quan trọng:** Nhờ đưa dữ liệu **Forex thật từ HistData** vào kiểm định sớm, ta tránh được sai lầm **fit vào Crypto 75D** (`exp_04`).
3. **2 Giả Thuyết Cần Phải Phân Tách Trước Khi Kết Luận Sửa Rust:**
   - **Giả thuyết G1 (Do Trigger 15m ngây thơ trong `exp_03..05`):** Bộ probe `Donchian20 / EMA10 / BB20` trên khung `15m` với `SL=2.0*ATR, TP=3.0*ATR, Timeout=240m` đang dùng ngưỡng `ADX/ER` ở `2h` để phân loại cho một chiến thuật `15m` — liệu sự thất bại trên Forex đến từ **lệch pha giữa trigger đồ chơi 15m** với cấu trúc phiên (Á/Âu/Mỹ) của Forex, hay do **bản thân `ADX+ER` không phân tách được chế độ thị trường trên Forex**?
   - **Giả thuyết G2 (Do chính Helios đang tách rời Gatekeeper với Scanner thật):** Trong `review_20261215_full_system.md` (`P0-03`), `eligibility.rs` và `momentum_ignition.rs` đang mâu thuẫn trực tiếp về định nghĩa `Momentum` có được phép chạy trong `RangeBound` hay không. Việc kiểm thử Gatekeeper đứng một mình bằng 3 trigger đồ chơi không có `MomentumIgnition` thật của Helios đang làm vòng nghiên cứu bị tách rời khỏi hệ thống thực.

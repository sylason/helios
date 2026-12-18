# EXP 07: Kiểm Định `PA 1+ (True Escape)` & Giải Phẫu Bào Mòn Lợi Nhuận (`Fast-Loss` vs `Erosion-Loss`)

- **Ngày:** `2026-12-16`
- **Chế độ:** `Confirming Multi-TF / Split Race + Loss Anatomy` (`/helios-lab`)
- **Script:** [exp_07_pa1plus_escape_and_scanner_autopsy.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_07_pa1plus_escape_and_scanner_autopsy.py)
- **Dữ liệu (100% Real Market Data):** 5 Crypto (`ETH/ADA/WIF/BTC_75D + ETH_365D`) + 3 MT5 Forex 90D (`EURUSD/GBPUSD/GBPJPY_MT5`, `tick_volume > 0` `100%`).

---

## 1. Phần 1: Giải Phẫu Thoát Lệnh & Bào Mòn Từng Scanner (Crypto vs MT5 Forex)

### Nhóm `Crypto(5)`
| Kịch bản Scanner | `N` | `Win%` | `MeanR` | `SumR` | `FastLoss (MFE<0.4R)` | `ErosLoss (MFE>=0.8R)` | `MedMFE` | `Assets>0` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `MomIGN@Escape(R+N)_NoTrail` | `1060` | `44.0%` | `+0.014R` | `+14.6R` | `32.0%` | `9.1%` | `0.70R` | `1/5` |
| **`MomIGN@Escape(R+N)_BE@1R`** | `1090` | **`48.7%`** | **`+0.027R`** | **`+28.9R`** | `31.4%` | **`4.6%`** | `0.71R` | **`4/5`** |
| `MomIGN@Sqz>=0.40_BE@1R` | `908` | `47.7%` | `+0.007R` | `+6.1R` | `31.7%` | `4.6%` | `0.71R` | `2/5` |
| `TrendPB@Trend_NoTrail` | `746` | `41.2%` | `-0.041R` | `-30.6R` | `32.6%` | `9.9%` | `0.68R` | `2/5` |
| `TrendPB@Trend_BE@1R` | `779` | `45.6%` | `-0.031R` | `-24.3R` | `33.2%` | `4.6%` | `0.66R` | `2/5` |
| `RangeOsc@Range_2.5R` | `1135` | `41.1%` | `-0.068R` | `-77.4R` | `33.3%` | `8.6%` | `0.67R` | `0/5` |
| `RangeOsc@Range_TP=POC` | `71` | `40.8%` | `-0.250R` | `-17.7R` | `38.0%` | `4.2%` | `0.64R` | `1/5` |
| `Absorption@Range_2.5R` | `661` | `43.4%` | `-0.056R` | `-37.3R` | `33.0%` | `9.5%` | `0.69R` | `1/5` |
| `Absorption@Range_TP=BBmid` | `0` | — | — | — | — | — | — | — |

### Nhóm `MT5_FX(3)` (`tick_volume > 0`)
| Kịch bản Scanner | `N` | `Win%` | `MeanR` | `SumR` | `FastLoss (MFE<0.4R)` | `ErosLoss (MFE>=0.8R)` | `MedMFE` | `Assets>0` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `MomIGN@Escape(R+N)_NoTrail` | `240` | `50.0%` | `-0.015R` | `-3.7R` | `41.7%` | `0.8%` | `0.41R` | `1/3` |
| `MomIGN@Escape(R+N)_BE@1R` | `242` | `49.6%` | `-0.025R` | `-6.1R` | `42.1%` | `0.8%` | `0.41R` | `0/3` |
| `TrendPB@Trend_BE@1R` | `191` | `44.0%` | `-0.126R` | `-24.1R` | `48.2%` | `1.6%` | `0.30R` | `0/3` |
| `RangeOsc@Range_2.5R` | `229` | `38.9%` | `-0.165R` | `-37.8R` | `52.0%` | `1.7%` | `0.27R` | `0/3` |
| `RangeOsc@Range_TP=POC` | `204` | `42.6%` | `-0.153R` | `-31.3R` | `45.1%` | `1.0%` | `0.34R` | `0/3` |
| `Absorption@Range_2.5R` | `28` | `46.4%` | `+0.078R` | `+2.2R` | `42.9%` | `0.0%` | `0.34R` | `1/3` |
| `Absorption@Range_TP=BBmid` | `19` | `26.3%` | `-0.161R` | `-3.1R` | `52.6%` | `0.0%` | `0.26R` | `0/3` |

---

## 2. Phần 2: Cuộc Đua Đa Khung (`60m / 120m / 240m`) + `S1/S2` Splits (`BE@1R`)

| `Macro TF` | Phương án | `Pos/8 (S1, S2)` | `All (N, MeanR, SumR)` | `Crypto(5)` | `MT5_FX(3)` |
| :---: | :--- | :---: | :--- | :--- | :--- |
| **`60m`** | `H0` | `1/8 (S1:3, S2:0)` | `1736, -0.0232R (-40.2R)` | `-0.0128R (-17.9R)` | `-0.0660R (-22.3R)` |
| **`60m`** | `PA_1` | `2/8 (S1:2, S2:2)` | `2636, -0.0620R (-163.5R)` | `-0.0536R (-116.1R)` | `-0.1006R (-47.5R)` |
| **`60m`** | `PA_1_Plus_Escape` | `2/8 (S1:1, S2:2)` | `2718, -0.0411R (-111.7R)` | `-0.0330R (-74.1R)` | `-0.0791R (-37.6R)` |
| **`60m`** | **`PA_1_MomEscapeOnly`** | **`6/8 (S1:6, S2:2)`** | **`1429, +0.0443R (+63.3R)`** | **`+0.0511R (+59.8R)`** | **`+0.0134R (+3.5R)`** |
| **`60m`** | `PA_2` | `2/8 (S1:1, S2:3)` | `3231, -0.0311R (-100.6R)` | `-0.0193R (-51.8R)` | `-0.0891R (-48.8R)` |
| **`120m`** | **`PA_1_MomEscapeOnly`** | **`4/8 (S1:6, S2:1)`** | **`1332, +0.0172R (+22.9R)`** | **`+0.0266R (+28.9R)`** | `-0.0251R (-6.1R)` |
| **`120m`** | `PA_1_Plus_Escape` | `1/8 (S1:2, S2:0)` | `2644, -0.0573R (-151.4R)` | `-0.0416R (-90.8R)` | `-0.1308R (-60.6R)` |
| **`120m`** | `PA_2` | `3/8 (S1:1, S2:3)` | `3270, -0.0493R (-161.3R)` | `-0.0449R (-121.9R)` | `-0.0708R (-39.4R)` |
| **`240m`** | **`PA_1_MomEscapeOnly`** | **`4/8 (S1:6, S2:3)`** | **`1223, +0.0141R (+17.2R)`** | **`+0.0175R (+17.2R)`** | **`+0.0001R (+0.0R)`** |
| **`240m`** | `PA_1_Plus_Escape` | `0/8 (S1:2, S2:3)` | `2468, -0.0386R (-95.3R)` | `-0.0317R (-63.4R)` | `-0.0680R (-31.9R)` |
| **`240m`** | `PA_2` | `1/8 (S1:0, S2:5)` | `3276, -0.0547R (-179.1R)` | `-0.0444R (-120.7R)` | `-0.1049R (-58.5R)` |

---

## 3. Phần 3: Giải Phẫu Phân Phối Thắng vs `Fast-Loss` vs `Erosion-Loss`

1. **Trên `Crypto(5)`:**
   - `MomIGN`: `WIN` (`ADX=25.5, ER=0.24, |DirF|=0.11, SqzMomPrev=0.54, VolZ=2.04`) trùng khít `FAST_LOSS` (`ADX=25.0, ER=0.25, |DirF|=0.13, SqzMomPrev=0.56, VolZ=2.05`). `EROS_LOSS` có `VolZ=2.21`.
   - `TrendPB`: `WIN` có `VolZ=0.19` nhỉnh hơn `FAST_LOSS` (`0.02`), nhưng `ADX=27.7 vs 27.0`, `ER=0.36 vs 0.34`, `|DirF|=0.19 vs 0.18` trùng nhau.
   - `RangeOsc`: Kích hoạt ngay cả ở `ADX_p50 = 24.9..25.9` với phân phối `WIN` vs `FAST_LOSS` trùng khít.
2. **Trên `MT5_FX(3)`:**
   - `MomIGN`: **`WIN` có `ADX_p50 = 24.9, ER_p50 = 0.23` THẤP HƠN rõ so với `FAST_LOSS` (`ADX_p50 = 26.9, ER_p50 = 0.26`)** — xác nhận trực tiếp vào Breakout khi `ADX` đã cao sẽ dễ dính `Fast-Loss`!
   - `Fast-Loss` trên MT5 Forex cực cao (`42.1%..52.6%`) và `MedMFE` chỉ `0.26R..0.41R` (vì `SL = 1.5 * ATR_1h` quá rộng so với nhịp nến `1m/15m` của Forex, nên `BE@1R` gần như không kịp kích hoạt — `ErosLoss` chỉ `0.0%..1.7%`).

---

## 4. Kết Luận Chẩn Đoán & Hướng Tái Thiết

1. **Bằng chứng xác nhận `PA_1_MomEscapeOnly` (`MomIGN` thoát nền `Range + Neutral`, KHÔNG khóa vào `Trending` muộn) là cấu trúc DUY NHẤT dương trên cả 3 khung (`+63.3R` ở `60m` `6/8` assets dương cả Crypto lẫn MT5 FX; `+22.9R` ở `120m`; `+17.2R` ở `240m`).**
2. **Chứng minh thẳng thắn vì sao toàn hệ thống bị kéo âm khi ghép đủ 4 Scanner (`PA_1_Plus_Escape` = `-111.7R .. -151.4R`):**
   - `TrendPB` (`-24.3R` Crypto, `-24.1R` FX), `RangeOsc` (`-77.4R` Crypto, `-37.8R` FX — ngay cả khi đổi `TP=POC` vẫn `-0.153R..-0.250R`!), và `Absorption` (`-37.3R` Crypto) **đều âm nặng và không phân biệt được `WIN` vs `FAST_LOSS` bằng bộ cảm biến hiện tại**.
   - Ngoài ra trên `Absorption` & `RangeOsc`, việc lấy `BBands/RegCLV` ở khung `1m` (`base_tf`) đem so `R:R` với `SL = 1.5 * ATR_1h` gây vỡ thang đo (`Absorption@Range_TP=BBmid` cho `0` lệnh đạt `RR >= 0.8` trên Crypto!).
3. **Nguồn gốc chính của tình trạng "lỗ bào mòn" đã được phơi bày rõ:**
   - **Trên Crypto:** Có `4.6%..9.9%` lệnh từng ăn `>= 0.8R` rồi quay đầu lỗ (`BE@1R` cắt một nửa số này và nhân đôi `MomIGN@Escape` từ `+14.6R -> +28.9R`, `4/5` assets dương), **NHƯNG `31%..33%` lệnh là `Fast-Loss` (`MFE < 0.4R`)**.
   - **Trên MT5 Forex:** `ErosLoss` gần như `0%` (`0.0%..1.7%`), toàn bộ thiệt hại đến từ **`42%..52% Fast-Loss`** + `MedMFE` thấp (`0.26R..0.41R`) do `1.5*ATR_1h` quá dày so với sóng M1/M15 Forex và Gatekeeper chưa chặn được sóng kiệt sức/nhiễu.

# 🔬 Kết Quả Thực Nghiệm Python Kiểm Định 5 Giả Thuyết `H1..H5` (6 Datasets + `ETH_35D_OOS`)

> **Ngày thực nghiệm:** 2026-12-14  
> **Bộ script độc lập (`research_py/`):**
> - [common_data_and_sim.py](file:///e:/Projects/Automations/trading_backtest/research_py/common_data_and_sim.py) (Dữ liệu + Closed-MTF + Simulator dùng chung, không trộn logic giả thuyết)
> - [13_h1_h2_gatekeeper_ablation.py](file:///e:/Projects/Automations/trading_backtest/research_py/13_h1_h2_gatekeeper_ablation.py) (`H1` Dual-EMA Pairs & `H2` Chop/Gap/ADX/Slope)
> - [14_h3_momentum_and_extension_audit.py](file:///e:/Projects/Automations/trading_backtest/research_py/14_h3_momentum_and_extension_audit.py) (`H3` Micro TF/Period, VolZ, Orderflow, Overextension)
> - [15_h4_breakeven_and_trailing_ablation.py](file:///e:/Projects/Automations/trading_backtest/research_py/15_h4_breakeven_and_trailing_ablation.py) (`H4` Early BE vs No-BE vs T2-B vs Decay vs Chandelier ATR)
> - [16_h5_sizing_and_initial_sl_audit.py](file:///e:/Projects/Automations/trading_backtest/research_py/16_h5_sizing_and_initial_sl_audit.py) (`H5` StormFloor/Ceiling & Sizing Modes)
> - [17_combined_winners_cross_check.py](file:///e:/Projects/Automations/trading_backtest/research_py/17_combined_winners_cross_check.py) (Cross-check tương tác tổng hợp)

---

## 📊 Tóm Tắt Phán Quyết Từng Giả Thuyết (`H1..H5`)

| Giả thuyết | Phán quyết | Bằng chứng định lượng trực tiếp |
| :--- | :---: | :--- |
| **`H1` (`macro_tf = 4h` làm `0% LONG` & quá chậm)** | ✅ **XÁC NHẬN** | Trên `ETH_35D_OOS`: `(4h+6h)` ra `Bull=0% / Bear=100% / Neut=0%`; `(1h+4h)` ra `0/73/27%`; `(30m+2h)` mở `8/61/32%`; `(15m+1h)` mở `16/51/33%`. Tuy nhiên `(15m+1h)` đảo pha quá nhiều gây gãy nặng trên `ETH_365D` (`-27.2% DD 52%`). Cặp cân bằng nhất là `(30m+2h)` (khi kèm lọc đi ngang) hoặc `(1h+4h)`. |
| **`H2` (`Dual-EMA` cần bộ lọc Đi ngang / Hết lực)** | ✅ **ĐỘT PHÁ** | Thêm **`Choppiness Index <= 52` trên `macro = 30m` (`30m+2h`, `mom=30m`)**: đạt **`6/6` dương**, `avgRet = +20.8%`, `PF = 1.69`, **kéo `Max DD` cả năm `ETH_365D` từ `32.7%` xuống `10.0%`** (`ETH_365 +39.1%`, `WIF +19.0%`, `BTC +14.9%`, `OOS35 +32.9% PF 2.73 DD 4.4%`). Ngoài ra `[1h+4h] ADX >= 20` cũng đạt `6/6` (`avg +8.2%`, `ETH_365 DD 18.4%`). |
| **`H3` (`5m/10m/15m(12)` nhiễu; chuẩn thời gian `~5 giờ`)** | ✅ **XÁC NHẬN** | Trên `1h+4h`: `5m(12)` đạt **`0/6` (`avg -32.0%`)**; `10m(10)` **`1/6` (`avg -18.2%`)**; `15m(12)` **`2/6` (`avg -0.5%`)**; nhưng **`15m(20)` (`= 5h`) đạt `5/6` (`avg +18.3%`)** và **`30m(10)` (`= 5h`) đạt `5/6` (`avg +17.5%`, `OOS35 +44.3%`)**. `1m Orderflow` giúp `WIF` & `ETH` rõ rệt so với bỏ OF. Bỏ `VolZ` hoặc dùng `VolZ_lb=48` đều cho `30m(10)` ổn định hơn (`NoVolZ`: `avg +20.5%`, khi ghép `[30m+2h Chop<=54]` đạt **`6/6`, `avg +25.0%`, `PF 1.69`**). |
| **`H4` (`Breakeven`: BỎ hay GIỮ?)** | ✅ **BỎ EARLY BE** | **Bằng chứng dứt khoát trên 6 datasets (`30m(10)`):** So với `T2-B (No Early BE, arm=1.8, tr=0.55)` (`avg +17.5%`, `OOS35 +44.3%`): thêm `BE@0.8R / 1.0R / 1.2R / 1.5R` cắt sớm `38..186` lệnh và làm `avgRet` sập lần lượt xuống **`+8.5% / +10.8% / +13.8% / +14.8%`** (`arm=2.2`: sập từ `+18.9%` xuống `+4.4%..+13.4%`, đánh gãy `ETH_365` thành âm). `Chandelier (BE=False, 2A/3.5A)` thắng `BE=True` (`+19.4%` vs `+10.3%`), nhưng khi ghép với `Chop<=54` thì **`T2-B (arm=1.8, tr=0.55)` thắng áp đảo** (`6/6`, `avg +24.3%`, `maxDD 15.0%` vs Chandelier `5/6`, `avg +11.4%`, `maxDD 26.2%`). |
| **`H5` (`Sizing` & `StormFloor > Ceiling`)** | ✅ **XÁC NHẬN** | `StormFloor > Ceiling` chỉ xuất hiện ở `5m` (`0.1%`), bằng `0.0%` ở `10m/15m/30m`. Đổi Sizing từ `Risk-Parity 1R` sang **`Risk-Parity theo ATR_micro`** đưa `30m(10)` từ `5/6 (+17.5%) ->` **`6/6 (+20.3%)`**; còn `Fixed Margin 10%` làm `ETH_365 MaxDD` phình lên **`66.7% (-5.6%)`** -> chứng minh `Fixed 10%` quá rủi ro. |

---

## 🏆 Bảng Đối Chứng Tổ Hợp Sạch Tốt Nhất (`Script 17`)

| Cấu hình | `ETH_35D_OOS` | `6/6` Datasets | `avg Ret` | `avg PF` | `max DD (365D)` | Ghi chú |
| :--- | :--- | :---: | :---: | :---: | :---: | :--- |
| **`Base (1h+4h) + 30m(10) + T2B(1.8/0.55) + RP_1R`** | `+44.3% PF2.70 DD4.4%` | `5/6` | `+17.5%` | `1.40` | `39.7%` | `WIF -2.3%`, `365D DD 39.7%` |
| **`[30m+2h Chop<=52] + 30m(10) + T2B(1.8/0.55) + RP_1R`** | `+32.9% PF2.73 DD4.4%` | **`6/6`** | **`+20.8%`** | **`1.69`** | **`10.0%`** | Mọi asset đều `DD <= 10%`! |
| **`[30m+2h Chop<=54] + 30m(10) + T2B(1.8/0.55) + RP_ATR`** | `+33.2% PF2.27 DD6.6%` | **`6/6`** | **`+24.3%`** | `1.58` | **`15.0%`** | `ETH_90D Bull +15.0%`, `365D +40.9%` |
| **`[30m+2h Chop<=54] + 30m(10) NoVolZ + T2B(1.8) + RP_ATR`** | `+34.8% PF2.41 DD6.6%` | **`6/6`** | **`+25.0%`** | **`1.69`** | **`15.0%`** | Sạch, không phụ thuộc VolZ, tốt nhất toàn bảng |

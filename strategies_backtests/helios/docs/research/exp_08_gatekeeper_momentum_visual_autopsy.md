# EXP 08: Khám Nghiệm Trực Quan & Định Lượng Sâu (`Gatekeeper` Toàn Trạng Thái + `MomentumIgnition` Duy Nhất)

- **Ngày:** `2026-12-16`
- **Phạm vi khóa chặt:** Tắt 100% `TrendPB / RangeOsc / Absorption / Reversal`; chỉ phân tích **Gatekeeper (đủ mọi trạng thái: `Trending / RangeBound / Neutral / Chaos / Flatline`) + `MomentumIgnition`**.
- **Script & Module dùng chung:**
  - Plotter chuẩn `walk_forward_smart_seed.rs`: [visual_report.py](file:///e:/Projects/Automations/trading_backtest/research_py/core/visual_report.py)
  - Thực nghiệm: [exp_08_gatekeeper_momentum_visual_autopsy.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_08_gatekeeper_momentum_visual_autopsy.py)
- **Đồ thị PNG & HTML đã lưu tại `research_py/charts/exp_08/`:**
  - [01_crypto_momign_autopsy.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/01_crypto_momign_autopsy.png)
  - [02_forex_mt5_momign_autopsy.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/02_forex_mt5_momign_autopsy.png)
  - [03_eth_fastloss_cluster.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/03_eth_fastloss_cluster.png)
  - [04_wif_mixed_breakouts.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/04_wif_mixed_breakouts.png)
  - [05_eurusd_mt5_fastloss_cluster.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/05_eurusd_mt5_fastloss_cluster.png)
  - [06_gbpjpy_mt5_mixed.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/06_gbpjpy_mt5_mixed.png)
  - HTML tương tác: [eth_75d_momign_interactive.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/eth_75d_momign_interactive.html), [eurusd_mt5_momign_interactive.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_08/eurusd_mt5_momign_interactive.html)

---

## 1. Kết Quả Định Lượng (`Macro TF = 60m`, `BE@1R` Trail)

### A. So Sánh 3 Chế Độ Gate Trên `MomentumIgnition`

| Nhóm Dữ Liệu | `UNGATED` | `TREND_ALIGNED_ONLY` *(Rust cũ)* | `ESCAPE_R_N` *(Thoát nền `Range + Neutral`, chặn ngược vĩ mô `<-0.25`)* |
| :--- | :--- | :--- | :--- |
| **`CRYPTO_5`** (`ETH/ADA/WIF/BTC_75D + ETH_365D`) | `N=1585`, `Win=48.1%`, `+0.013R` (`+21.2R`), `FL=32.0%`, `EL=5.2%` | `N=555`, `Win=46.5%`, **`-0.050R` (`-27.9R`)**, `FL=34.4%` | `N=1172`, `Win=50.8%`, **`+0.051R` (`+59.8R`)**, `FL=28.8%` |
| **`MT5_FX_3`** (`EURUSD/GBPUSD/GBPJPY_MT5`, `tick_volume > 0`) | `N=352`, `Win=46.9%`, `-0.035R` (`-12.4R`), `FL=44.6%`, `EL=1.1%` | `N=161`, `Win=43.5%`, **`-0.069R` (`-11.0R`)**, `FL=43.5%` | `N=257`, `Win=47.5%`, **`+0.013R` (`+3.5R`)**, `FL=44.4%` |

### B. Phân Loại Các Kịch Bản Vào Lệnh Kém (`UNGATED MomIGN`)

1. **Trên `CRYPTO_5`:**
   - **Nhóm KÉO LÃI:** `CleanRangeEsc` (`+0.043R, +18.1R`), `NeutralEsc` (`+0.042R, +13.5R`), `MacroWallHit` (`+0.020R, +6.5R`), `Overextended` (`+0.083R, +3.8R`).
   - **3 NHÓM BÀO MÒN LỖ RÕ RỆT:**
     - `CounterMacro` *(ngược lực `dir_force < -0.18` — bắt dao rơi / hồi giả ngược sóng)*: `N=118 (7.4%)`, `Win=44.9%`, **`-0.056R (-6.6R)`, `FastLoss=37.3%`, `MedMFE=0.61R`**.
     - `WeakWick15m` *(nến `15m` phá biên nhưng đóng rút râu yếu `CLV_15m < 0.25`)*: `N=171 (10.8%)`, `Win=47.4%`, **`-0.045R (-7.7R)`, `ErosLoss=7.0%`**.
     - `LateTrend` *(nổ muộn khi Gatekeeper đã báo `Trending`)*: `N=192 (12.1%)`, **`-0.034R (-6.4R)`, `FastLoss=35.9%`**.

2. **Trên `MT5_FX_3` (`tick_volume > 0`):**
   - **Nhóm KÉO LÃI:** `NeutralEsc` (`+0.106R, +5.7R, Win=50.0%`), `CounterMacro` (`+0.105R, +3.2R, Win=60.0%`).
   - **4 NHÓM BÀO MÒN LỖ:** `Overextended` (`-0.288R, -5.5R`), `WeakWick15m` (`-0.187R, -4.9R`), `MacroWallHit` (`-0.045R, -4.3R, FastLoss=47.9%, MedMFE=0.28R`), `LateTrend` (`-0.071R, -3.4R`), `CleanRangeEsc` (`-0.041R, -3.3R, FastLoss=48.8%`).
   - **Phân tích phiên UTC trên Forex:** `Asia (00-06)`: `-0.026R`; `London (07-12)`: `-0.047R`; **`NY-Overlap (13-17 UTC)`: tệ nhất `-0.123R` (`-8.9R`, `Win=41.7%`)**; `Late NY (18-23)`: `+0.094R` (`+4.6R`, `Win=61.2%`).

3. **Xếp hạng chỉ số tách `WIN` vs `FAST_LOSS` (ROC AUC):**
   - Mọi chỉ số đơn lẻ đều yếu (`AUC = 0.445 .. 0.545`), **NHƯNG cùng chỉ hướng trên cả Crypto & Forex:**
     - `adx` (`0.478` Crypto, `0.490` FX) và `er` (`0.470` Crypto, `0.485` FX) đều `< 0.50` (ADX/ER cao -> tăng Fast-Loss).
     - Trên MT5 Forex: **`wall_room_atr` (`AUC = 0.545`: `WIN_p50 = 2.95` vs `FAST_p50 = 2.07 ATR`)** và `chop_60` (`AUC = 0.445`: `WIN=48.2` vs `FAST=52.0`) là tín hiệu tách rõ nhất.

---

## 2. Phát Hiện Lớn Khi Đọc Trực Tiếp 6 Đồ Thị PNG (`Visual Inspection`)

1. **PHÁT HIỆN CHẤN ĐỘNG TỪ `03_eth_fastloss_cluster.png` & `06_gbpjpy_mt5_mixed.png` — LỖI RUNG PHA `60 PHÚT` CỦA `RollingHorizon` (`ADX Phase-Ringing`):**
   - Nhìn Panel 2 (`ADX(macro)` đường xanh lam) và các sọc màu nền (`Trending` xanh dương / `RangeBound` vàng / `Neutral` xám): **đồ thị dao động theo chu kỳ răng cưa lặp lại ĐÚNG MỖI 60 PHÚT** ngay cả khi giá đi ngang phẳng lặng (như `19:45..22:45` trên `GBPJPY_MT5` và suốt `04:15..14:46` trên `ETH_75D`)!
   - **Xác minh thực nghiệm ngay sau khi nhìn ảnh (`ETH_75D` 120 bar cuối):** **`corr(ADX[-120:-60], ADX[-60:]) = +0.9923`** (`min=15.02, max=22.70, std=1.78`).
   - **Nguyên nhân gốc rễ:** Cơ chế `RollingHorizon` chia thành `60` luồng pha đan xen độc lập (`p = 0..59`), làm mỗi phút kề nhau đọc ký ức Wilder EMA khác nhau -> `ADX` nhảy răng cưa theo đồng hồ mỗi 60 phút và kéo `Gatekeeper` lật `RangeBound ↔ Neutral ↔ Trending` liên tục theo nhịp 1 giờ thay vì theo cấu trúc thị trường thật! Đây là nguyên nhân chính khiến bảng **Gatekeeper Confusion Matrix (Phần 3)** ra `TrueTr ≈ 14–20%` và `TrueRg ≈ 47–57%` giống hệt nhau ở mọi nhãn!
2. **Nhìn thấy tận mắt các cú vào lệnh kém trên `03_eth` & `04_wif` & `05_eurusd`:**
   - Trên `03_eth_fastloss_cluster.png`: (1) `12-11 07:30 Short -1.05R` nổ bán đúng nến rút chân volume kỷ lục (`50k`), bị bật lên chạm SL; (2) `10:15 Long -1.04R` vừa thò đầu qua `DC 15m` xong quay ngược; (3) `14:46 Short -1.04R Overextended` đuổi bán tận đáy cú sập `1465 -> 1412` (`40k` vol) rồi dính cú hồi chữ V.
   - Trên `01_crypto` & `02_forex_mt5` Panel 4 (`MFE vs MAE`): MT5 Forex bị nén toàn bộ phân phối xuống vùng `MFE < 1.0R` (do `SL = 1.5*ATR_1h` quá dày so với nhịp sóng M15 Forex), nên đám `Fast-Loss` (`44.6%`) gom đặc ở góc `(MAE=1.0R, MFE<0.4R)`.
   - *(Ghi chú đọc ảnh `05_eurusd` & `06_gbpjpy`: đường xanh `DC 15m` và cam `Macro 4h` bị lệch dọc so với nến thô vì `exp_08` lấy line trên chuỗi đã trừ gap `sanitize_ohlc_session_gaps` trong khi vẽ nến thô — thuần lỗi tọa độ vẽ đồ thị cần đồng bộ hóa ở `exp_09`.)*

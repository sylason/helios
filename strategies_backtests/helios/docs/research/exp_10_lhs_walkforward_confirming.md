# EXP 10 — Confirming Trial: Wide-DNA LHS Plateau & Blind Walk-Forward OOS (8 Assets)

- **Ngày thực nghiệm:** 2026-12-16
- **Trạng thái:** **HOÀN TẤT — CHƯA ĐẠT CỔNG VÀO CODE RUST (`FAILS RUST-READINESS GATES`)**
- **Phạm vi khóa chặt:** Tầng A (`Gatekeeper` bật đủ mọi trạng thái: `Trending`, `RangeBound`, `Neutral`, `Chaos`, `Flatline`) + Tầng B (`MomentumIgnition` ONLY). Các scanner khác (`TrendPB`, `RangeOsc`, `Absorption`, `ClimaxReversal`) giữ nguyên trạng thái `DISABLED`.
- **Hạ tầng tái sử dụng mới tạo trong `research_py/core/`:**
  - Bộ máy lấy mẫu LHS & Walk-Forward dùng chung: [dna_lab.py](file:///e:/Projects/Automations/trading_backtest/research_py/core/dna_lab.py) (`sample_lhs_dna`, `compute_continuous_fitness`, `summarize_r_metrics`, `build_chronological_splits`, `evaluate_dna_plateau_and_walkforward`).
  - Bộ xuất đồ thị đồng bộ chuẩn `visual_report.rs`: [visual_report.py](file:///e:/Projects/Automations/trading_backtest/research_py/core/visual_report.py) (`adaptive_price_precision`, bảng màu `BgKind` 6 trạng thái, `render_walkforward_dna_overview_png`, `render_trade_window_png`, `export_interactive_html`).
  - Script chạy Confirming Trial: [exp_10_lhs_walkforward_confirming.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_10_lhs_walkforward_confirming.py).

---

## 1. Thiết Kế Không Gian DNA Rộng (`DNA_SPACE`) & Kịch Bản Thực Nghiệm

Thay vì khóa cứng một vài bộ trọng số đơn lẻ, `EXP 10` dùng `sample_lhs_dna(DNA_SPACE, n_samples=60, seed=2026)` để rải **60 bộ DNA phân tầng đều (Latin Hypercube Sampling)** trên 11 chiều tham số phủ rộng cả Crypto lẫn Forex MT5:

| Tham số DNA | Kiểu & Dải (`DNA_SPACE`) | Step / Giá trị | Ý nghĩa nghiệp vụ |
| :--- | :--- | :--- | :--- |
| `macro_tf` | `choice` | `[45, 60, 120, 240, 360, 480]` phút | Khung vĩ mô cho `Gatekeeper` (đã mở thêm `45m`, `6h`, `8h`) |
| `mom_tf` | `choice` | `[5, 10, 15, 30]` phút | Khung động lượng vào lệnh (kẹp trần `<= macro_tf // 3`) |
| `mom_period` | `int` (`8..26`) | `3` | Chu kỳ Donchian breakout của `MomentumIgnition` |
| `gate_strength` | `float` (`0.14..0.34`) | `0.04` | Ngưỡng nhận diện sức mạnh xu hướng `Gatekeeper` |
| `gate_range_ratio` | `float` (`0.45..0.80`) | `0.07` | Tỷ lệ chuyển pha `RangeBound` so với ngưỡng `Trending` |
| `sqz_th` | `float` (`0.15..0.65`) | `0.10` | Ngưỡng nén/xả Squeeze |
| `min_score` | `float` (`0.25..0.65`) | `0.08` | Điểm tự tin tối thiểu của `MomentumIgnition` |
| `clv_min` | `float` (`-0.10..0.45`) | `0.11` | Ngưỡng xác nhận đóng nến theo chiều breakout (`H1`, `H2`) |
| `ext_cap` | `float` (`1.6..4.0`) | `0.6` | Trần giãn quá mức so với trục giữa (`H1`, `H2`) |
| `sl_mult` | `float` (`1.4..3.0`) | `0.4` | Hệ số ATR đặt `HardSL` (`H0_Old` cố định `1.5` theo baseline cũ) |
| `arm_r` | `float` (`0.8..1.6`) | `0.2` | Mức MFE kích hoạt khóa hòa vốn `+0.10R` (`BE`) |

### Dữ liệu & Kịch bản Đánh giá
- **8 tài sản thực tế:** 5 Crypto (`ADA_75D`, `BTC_75D`, `ETH_365D`, `ETH_75D`, `WIF_75D`) + 3 MT5 Forex 90D có `tick_volume > 0` (`EURUSD_MT5`, `GBPJPY_MT5`, `GBPUSD_MT5`).
- **Chia đoạn thời gian mù (Strict Chronological Walk-Forward, `warmup=8000`):**
  - Các asset 75D–90D: Train `S1` -> Blind Test `S2`.
  - Riêng `ETH_365D`: Rolling 3 quý liên tiếp `Q1 -> Q2`, `Q2 -> Q3`, `Q3 -> Q4`.
  - Bộ chọn Champion In-Sample dùng `compute_continuous_fitness(r_arr)` (`sum_r * sqrt(n / (n + 12.0)) - 0.25 * max_dd_r`), đồng thời đo **Top-5 Consensus Median (`TopK_Med`)** để kiểm tra độ ổn định lân cận.
- **3 ứng viên đối đầu trực tiếp (`425.27s`, exit code `0`):**
  1. `H0_Old`: Baseline `RollingHorizon` (60 luồng ADX độc lập) + `atr_1h` ref (`sl_mult=1.5`).
  2. `H1_ContADX`: Continuous Wilder ADX phi chu kỳ (`compute_phase_invariant_macro`) + `atr_mom` ref + `clv_min` + `ext_cap`.
  3. `H2_FIR_Eff`: FIR Directional Efficiency (`abs_er` + `pct_box`) phi chu kỳ + `atr_mom` ref + `clv_min` + `ext_cap`.
- **Thoát lệnh trong mô phỏng:** `TP = 2.5R`, khóa BE `+0.10R` khi `MFE >= arm_r`, thoát thời gian `TIME` sau tối đa `480` phút (`entry_i + 479`).

---

## 2. Kết Quả Định Lượng Quan Sát Được (`1x` Phí/Spread & `3x` Stress Test)

### Bảng 1: Tổng hợp Plateau (60 LHS DNA) & Blind Walk-Forward OOS (1x Friction)

| Mô hình | Crypto Plateau (`MeanR > 0`) | FX Plateau (`MeanR > 0`) | OOS Assets > 0 | OOS Top-5 Consensus (`TopK_Med`) | OOS Toàn Cục (`N`, `MeanR`, `SumR`) | OOS Crypto (`MeanR`, `SumR`, `MedMFE`) | OOS MT5 FX (`MeanR`, `SumR`, `MedMFE`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`H0_Old`** | **64.4%** (`med=+0.036R`, `top10=+0.098R`) | 43.6% (`med=-0.032R`, `top10=+0.122R`) | 4/8 | `-0.001R` | `N=380`, `-0.0191R` (**`-7.3R`**) | `-0.0200R` (`-6.4R`, `MedMFE=0.74R`) | `-0.0145R` (`-0.9R`, `MedMFE=0.24R`) |
| **`H1_ContADX`** | **42.4%** (`med=-0.014R`, `top10=+0.099R`) | 47.2% (`med=-0.002R`, `top10=+0.098R`) | **5/8** | **`-0.016R`** | `N=672`, **`+0.0099R`** (**`+6.7R`**) | `-0.0039R` (`-2.2R`, `MedMFE=0.89R`) | **`+0.0793R`** (`+8.9R`, `MedMFE=0.58R`) |
| **`H2_FIR_Eff`** | 40.7% (`med=-0.026R`, `top10=+0.066R`) | **50.9%** (`med=+0.002R`, `top10=+0.149R`) | 3/8 | `-0.022R` | `N=946`, `-0.0435R` (`-41.2R`) | `-0.0695R` (`-56.0R`, `MedMFE=0.81R`) | **`+0.1058R`** (`+14.8R`, `MedMFE=0.82R`) |

### Bảng 2: Chi Tiết Blind Walk-Forward OOS Theo Từng Tài Sản

| Tài sản | `H0_Old` (`SumR`, `N`, `Mean`, `Top5Med`) | `H1_ContADX` (`SumR`, `N`, `Mean`, `Top5Med`) | `H2_FIR_Eff` (`SumR`, `N`, `Mean`, `Top5Med`) |
| :--- | :--- | :--- | :--- |
| `ADA_75D` | `+2.0R` (`N=31`, `+0.064R`, `-0.003R`) | **`-6.0R`** (`N=60`, `-0.101R`, `-0.219R`) | `-4.9R` (`N=52`, `-0.095R`, `-0.136R`) |
| `BTC_75D` | `+2.2R` (`N=32`, `+0.068R`, `+0.068R`) | **`+5.8R`** (`N=26`, `+0.225R`, `+0.117R`) | `+5.6R` (`N=30`, `+0.185R`, `+0.041R`) |
| `ETH_365D` | `-7.5R` (`N=189`, `-0.020R`, `+0.003R`) | **`+17.2R`** (`N=358`, `+0.155R`, `+0.035R`) | **`-47.5R`** (`N=651`, `-0.037R`, `+0.017R`) |
| `ETH_75D` | `-5.6R` (`N=39`, `-0.144R`, `-0.144R`) | **`-14.7R`** (`N=79`, `-0.186R`, `-0.186R`) | `-3.6R` (`N=35`, `-0.102R`, `-0.146R`) |
| `WIF_75D` | `+2.6R` (`N=28`, `+0.092R`, `+0.058R`) | **`-4.5R`** (`N=37`, `-0.121R`, `-0.121R`) | `-5.5R` (`N=38`, `-0.146R`, `-0.193R`) |
| `EURUSD_MT5` | `-0.2R` (`N=22`, `-0.010R`, `+0.002R`) | **`+2.1R`** (`N=50`, `+0.041R`, `+0.053R`) | `+3.4R` (`N=55`, `+0.062R`, `+0.064R`) |
| `GBPJPY_MT5` | `-2.4R` (`N=17`, `-0.139R`, `-0.054R`) | **`+0.8R`** (`N=20`, `+0.039R`, `-0.052R`) | `-0.2R` (`N=43`, `-0.004R`, `-0.004R`) |
| `GBPUSD_MT5` | `+1.7R` (`N=22`, `+0.077R`, `+0.077R`) | **`+6.0R`** (`N=42`, `+0.144R`, `+0.158R`) | **`+11.6R`** (`N=42`, `+0.276R`, `+0.179R`) |

### Bảng 3: Adversarial Stress Test `3x` Phí / Spread Trên Blind OOS Champions

| Mô hình @ `3x` Fee/Spread | Assets > 0 | Toàn cục (`MeanR`, `SumR`) | Crypto (`MeanR`, `SumR`) | MT5 FX (`MeanR`, `SumR`) |
| :--- | :---: | :---: | :---: | :---: |
| **`H1_ContADX`** | `1/8` | `-0.1244R` (`-83.6R`) | `-0.1240R` (`-69.4R`) | `-0.1267R` (`-14.2R`) |
| **`H2_FIR_Eff`** | `2/8` | `-0.1770R` (`-165.8R`) | `-0.1901R` (`-151.5R`) | `-0.1024R` (`-14.3R`) |

---

## 3. Bằng Chứng Trực Quan Từ Đồ Thị (`research_py/charts/exp_10/`)

Đã đọc trực tiếp 3 biểu đồ PNG và xuất kèm 2 báo cáo HTML tương tác:
- Tổng quan Plateau & Blind Walk-Forward: [01_exp10_wf_plateau_overview.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_10/01_exp10_wf_plateau_overview.png)
- Cửa sổ OOS Champion `ETH_365D` (`H1_ContADX`): [02_eth365d_wf_oos_window.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_10/02_eth365d_wf_oos_window.png) | HTML: [eth_365d_wf_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_10/eth_365d_wf_oos.html)
- Cửa sổ OOS Champion `GBPJPY_MT5` (`H1_ContADX`): [03_gbpjpy_wf_oos_window.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_10/03_gbpjpy_wf_oos_window.png) | HTML: [gbpjpy_mt5_wf_oos.html](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_10/gbpjpy_mt5_wf_oos.html)

### Quan sát chính trên đồ thị:
1. **Triệt tiêu hoàn toàn răng cưa 60 phút:** Trên `02_eth365d_wf_oos_window.png` (`macro=120m, mom=10m`), đường `ContADX(120m)` dao động mượt quanh `15.0..17.2` trong vùng nền `Neutral(100%)`; trên `03_gbpjpy_wf_oos_window.png` (`macro=45m, mom=30m`), Gatekeeper chuyển pha trơn tru từ `RangeBound(64%) -> Neutral(7%) -> TrendBear(30%)`.
2. **Xác nhận nhu cầu dải `macro_tf` rộng:** Panel 4 của `01_exp10_wf_plateau_overview.png` ghi nhận các Champion Walk-Forward của `H1_ContADX` tự chọn đa dạng các cặp TF (`[45m,10m]=1`, `[60m,10m]=1`, `[120m,30m]=2`, `[240m,10m]=1`, `[240m,15m]=2`, `[360m,5m]=2`, `[360m,10m]=1`).
3. **Nút thắt Exit `[TIME]` 480 phút & Edge mỏng:** Trên `02_eth365d_wf_oos_window.png`, lệnh `S +0.61R [TIME] MFE=1.61` đạt đỉnh lợi nhuận `1.61R` rồi trượt về đóng theo timeout `480m` vì mô hình thoát chỉ khóa một nấc BE `+0.10R` mà chưa có cơ chế Trailing SL động bám sóng. Tương tự trên `03_gbpjpy_wf_oos_window.png`, lệnh `S -0.08R [TIME] MFE=0.58` vào khi breakout trong `RangeBound` nhưng không mở rộng tới `arm_r` nên bị kẹt tới hết `480m`.

---

## 4. Kết Luận Thẩm Định Khoa Học (`/helios-lab` Gate Check)

### Những điểm đã chứng minh thành công:
1. **`RollingHorizon` là nguyên nhân gốc tạo răng cưa 60m:** Thay bằng `ContADX` (`H1_ContADX`) giúp triệt tiêu nhiễu chu kỳ, thắng áp đảo `H0_Old` trên **Blind Walk-Forward OOS (`+6.7R`, `5/8` tài sản dương)** vs `H0_Old` (`-7.3R`, `4/8`), trong đó **MT5 Forex thắng 3/3 cặp (`+8.9R`, `MedMFE=0.58R`)** và **`ETH_365D` thắng `+17.2R`** (`Q1->Q4`).
2. **`H2_FIR_Eff` mạnh ở Forex (`+14.8R`) nhưng gãy nặng ở Crypto `ETH_365D` (`-47.5R`, `N=651`)** do mở quá nhiều giao dịch giả trên cấu trúc nhiễu dài hạn của ETH.

### Các cổng thất bại bắt buộc giữ ở Python (KHÔNG được sửa Rust vội):
1. **Crypto DNA Plateau < 50% (`42.4%`) & `Top-5 Consensus` âm (`-0.016R`):** Nghĩa là kết quả `+6.7R` của `H1_ContADX` phụ thuộc vào chọn đúng Rank-1 Champion, trong khi Altcoin `S2` đồng loạt lỗ (`ETH_75D -14.7R`, `ADA_75D -6.0R`, `WIF_75D -4.5R`).
2. **Gãy hoàn toàn khi Stress Test `3x` Phí/Spread (`-0.1244R / -83.6R`, `1/8 > 0`):** Vì kỳ vọng thô mỗi lệnh của `MomentumIgnition` Donchian (`+0.01R..+0.08R`) quá mỏng ở các `mom_tf` nhỏ (`5m/10m` với `sl_dist` hẹp), khi ma sát sàn tăng 3 lần lập tức nuốt sạch edge.
3. **Ghi chú kỹ thuật về `visual_report.py` vs `exp_10`:** Hàm `visual_report.py` đã hỗ trợ đầy đủ `adaptive_price_precision`, 6 màu nền `BgKind`, `reopt_events`, `active_dna` và `sl_traj` tương đương `visual_report.rs`; riêng trong `exp_10` chạy hàng loạt với `capture_sl_traj=False` nên đường SL động trên hai biểu đồ window chỉ giữ `sl_p` ban đầu (cần bật lưu `sl_traj` vào trade dict ở các thí nghiệm mổ xẻ thoát lệnh sắp tới).

### Hướng điều tra tiếp theo đề xuất:
1. **Mổ xẻ trực quan & định lượng vì sao `ETH_75D / ADA_75D / WIF_75D` thua ở `S2` dưới `H1_ContADX`:** So sánh nhóm Top-5 DNA thắng và Top-5 DNA thua để tách rõ lỗi thuộc về **Gatekeeper cho phép `Momentum` vào trong `RangeBound`**, thuộc về **công thức Donchian `MomentumIgnition`**, hay thuộc về **thoát lệnh BE + `480m` timeout**.
2. **Đánh giá nâng cấp `MomentumIgnition` & Chandelier Trailing (`R&D` trên Python) trước khi bước vào `/helios-debate` -> `/helios-solve` -> `/plan`.**

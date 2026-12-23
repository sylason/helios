# Checklist 32 Điểm Không Hiệu Quả Trong Thiết Kế Helios V3 Hiện Tại

> **Ngày lập:** 2026-12-22 | **Cập nhật `/boost`:** 2026-12-23 | **Nguồn đối chiếu:** Source code `HEAD` + log `run_walk_forward_smart_seed_20261220_230430` (`ETH/ADA/WIF`) + `Errors.md #016–#024` + `EXP 15–19` (`eval_standard v1.0`).
> **Quy tắc xử lý:** Đi đúng thứ tự **5 Viên Gạch Móng** (không đốt giai đoạn): *(1) Thước đo thật `eval_standard` khớp Python↔Rust → (2) Điểm vào lệnh có lợi thế thật `Layer B` → (3) Dọn sạch kiến trúc & lá chắn an toàn → (4) `Risk & TSL` theo bằng chứng → (5) `GA` bền vững + Walk-Forward / Forex*.
> **Ghi chú:** Các dòng `[ ]` là chưa sửa logic; các dòng ghi chú *(đã vá telemetry)* vẫn còn phần logic cần giải quyết.
> **Đính chính quan trọng (`2026-12-23`):** Trong log thật `20261220_230430`, `SL` đã bị `atr_sl` (`30m–1h`) nới rộng (`0.63%–3.20%`) nên `Fee_Drag_R` chỉ là **`0.036R–0.058R`** (phí **không** phải thủ phạm chính của 9/13 lệnh thua ETH). Ngoài ra, `exp_19` chứng minh `tsl_be` (`+1.0R → +0.15R`) làm **hại** cả Crypto lẫn Forex — **KHÔNG** bật mù để vá `[18]`.

---

## A. Tầng Cảm Biến & Config / DNA (`sensors/`, `config/`)
- [ ] **[01] Gen chết `atr_signal.period` (1/21 DNA — 26 nấc rác):** `src/config/indicators.rs:226-235` vẫn mở cho GA tối ưu dù `MOMENTUM_IGN` không đọc `atr_signal` ở bất kỳ dòng nào.
- [ ] **[02] 2 thứ tiếng hướng tồn tại song song:** `Dual-EMA` cũ bị `#[dna(skip)]` khóa cứng `24h / 0.40` (`src/config/gatekeeper.rs:16-23`) nhưng vẫn nuôi `matrix.directional_force` cho 4 scanner cũ, trong khi `MOMENTUM_IGN` lại nghe `SuperTrend`.
- [ ] **[03] `macro_timeframe` (`15m..8h`) bị lệch vai trò sau V3:** `Gatekeeper` đã tách `horizon_hours`, nên GA kéo `macro_timeframe = 4h/6h` kéo theo `trend_atr` làm tê liệt cổng `Overextended` ở `MOMENTUM_IGN`.

## B. Tầng `Gatekeeper` (`gatekeeper/`, `matrix/regime.rs`)
- [ ] **[04] `DualER(H, H/4)` ghép `||` cùng 1 ngưỡng `t_min` (`Errors #016`):** `ER_slow` chết trắng `0/17` trên ETH; `dwell_hours` biến thành máy đếm nhịp (`41%` lật ngay khi hết giờ); báo `TRENDING` giả `51–66%` trên `Pure Random Walk` (`EXP 16–17`).
- [ ] **[05] `MicroChaos` sai thang thời gian & bị cắt phẳng (`Errors #019`):** dùng `EMA(75m / 750m)` + `.max(0.0)` cắt phẳng `63.9%` về `0.000`, trễ `50–82 phút` sau sập thật (`12-20 14:00`), nổ giả giữa sóng tăng (`12-17 15:32`).
- [ ] **[06] Không tách *Cú sốc đột ngột (`Spike`)* khỏi *Bão kéo dài (`High-Vol Regime`)*:** dùng 1 chỉ số cố ôm cả 2 hiện tượng khác tần số (`EXP 17` chứng minh `RT_Shock` + `SlowVol` trực giao sạch).
- [ ] **[07] `SuperTrend` khóa cứng vai trò sai (`Errors #017`):** thiếu đầu nhanh `<15m`, `period=10` cứng, phẳng ngang `52.7%` thời gian trên ETH, và chồng chéo độ trễ giữa `dir_block_tf` × `dir_atr_mult`.
- [ ] **[08] Ôm đồm 3 vai trò khác tần số + tồn đọng fallback V2/G1:** `src/gatekeeper/mod.rs:359-397` vẫn giữ nhánh fallback cũ làm tăng độ rối bảo trì.
- [ ] **[09] `MacroFlatline` bị GA lạm dụng:** `min_natr_friction_mult` (`1..15`) trên ETH thực tế `NATR/Req = 2.13×..20.82×`, GA đẩy lên `10.41` để lọc né vài lệnh IS.

## C. Tầng `Scanners` (`scanners/`)
- [ ] **[10] Chưa có scanner nào chứng minh `E[R] > 0` vững sau phí `20x` (NÚT THẮT SỐ 1):** trên `5m–15m`, `Fee_Drag_R = 0.10–0.21R` giết sạch `MOM_IGN`, `FADE_BRK`, và `TREND_PB` (`EXP 17`).
- [ ] **[11] `Overextended` đo sai khung (`Errors #022`):** đo trên `4h ATR` × `4.0..5.5` (`~10–14%` giá) nên `0` lần chặn trên ETH — để `#13 L` mua đuổi đỉnh `12-20 13:10` *(đã vá telemetry `CLVm/Ext`, chưa sửa logic)*.
- [ ] **[12] `min_clv` cho phép GA kéo về `-0.15..0.00` và `WaitingMicroBarClose` loại `81%` ticks:** vô hiệu hóa lọc nến rút râu khi GA kéo âm.
- [ ] **[13] Lãng phí dữ liệu phái sinh sẵn có:** Binance Futures có `TakerBuyVolume` (mới dùng tối đa `+15%` phần dư), `Open Interest`, `Funding Rate` chưa khai thác.
- [ ] **[14] 4/5 scanner đang tắt (`TrendPB`, `RangeOsc`, `Absorption`, `Reversal`):** hệ thống đa-regime hiện mới chạy 1/5 công suất.

## D. Tầng `Arbiter` (`arbiter/`)
- [ ] **[15] `confidence.rs:9-21` chưa chuẩn hóa điểm giữa các scanner:** trả thẳng `raw_score` nội bộ → khi mở đa scanner, scanner nào thang điểm cao hơn sẽ auto cướp quyền đấu thầu.
- [ ] **[16] Nhánh đối đầu `Inter-Side Face-Off` (`Long` vs `Short`) bị tê liệt:** vô tác dụng khi chỉ chạy 1 scanner, hoặc nếu ép mọi scanner nghe chung 1 hướng `Bull/Bear` của `Gatekeeper`.

## E. Tầng `Risk & Trailing` (`risk/trailing.rs`, `Errors #021`)
- [ ] **[17] Đặt tên gen sai bản chất:** `arm_atr` thực chất là `arm_r` (`peak_dist / one_r`, không phải `ATR`).
- [ ] **[18] Pha 0 (`peak_r < arm_r`) không có bất kỳ bảo vệ nào:** `4/9` lệnh lỗ trên ETH từng dương `+1.23R..+1.64R` rồi chết nguyên `-1.00R`.
- [ ] **[19] `trail_buffer_r = clamp(arm_r * trail_ratio, 0.25, 1.00)` quá rộng:** bắt các lệnh thắng trả lại `0.86R..0.99R` trên ETH.
- [ ] **[20] `Stagnant Time-Stop` đang bị comment tắt (`src/risk/trailing.rs:226-263`):** ngâm vốn chết quá lâu (`ADA #001` giữ `85.7h`).

## F. Tầng `GA Optimizer`, `Walk-Forward` & Hạ Tầng (`Errors #023`, `#024`)
- [ ] **[21] Hàm điểm GA thưởng đỉnh nhọn ăn may:** `structural_floor = 0.45` + `min_statistical_trades = 12 / 40d` (`0.3` lệnh/ngày) cho phép cá thể ăn may 1–2 sóng thắng cá thể ổn định.
- [ ] **[22] Không kiểm chứng bình nguyên (`validation_span_days == 0`):** chọn thẳng đỉnh #1 trên 40d IS → GA kéo cực trị (`28h / 3.5h / 4.5x / 0.28`), sụp từ `IS +38..+77%` về `OOS +0.01%` (`LOCK DNA 9/17`).
- [ ] **[23] `opt_dna.fitness` lưu sai giá trị:** lưu `return_pct` thay vì điểm `calculate_universal_fitness` *(đã đổi nhãn log `IS Return:`, chưa sửa field DB)*.
- [ ] **[24] Hạ tầng & Git chưa đồng bộ:** Forex cTrader lỗi tài khoản `[2142]` (`id=22996725`); 5 bản vá telemetry/HTML (`#018, #020, #022, #023, #024` text) chưa commit git.

## G. 8 Lỗi Mới Phát Hiện Qua Kiểm Toán `/boost` (`2026-12-23`)
- [ ] **[25] Log `ACTIVE DNA` in DNA thô chưa kẹp (`walk_forward_smart_seed.rs:489-505`):** runtime gọi `enforce_invariants_for_base` kẹp `mom_tf <= macro_tf` (`WIF 2h → 1h`, `45m → 15m`), nhưng log vẫn in giá trị thô; `DnaKey::from_genes_snapped` (`ga_worker.rs:725`) băm khóa trước khi kẹp → trùng cache vô ích.
- [ ] **[26] Bất đối xứng `Gap-Guard` cho Forex 48h (`sensors/mod.rs:111,390,413,417,420,485,490`):** `micro_chaos_er` (gap đẩy `ER → 1.0`, tắt nhầm báo động bão!), `bb_mom_*`, `bb_mom_atr`, `donchian_prev_u/l`, `natr`, `atr_sl`, `vol_z_micro` thiếu bảo vệ nhảy giá cuối tuần.
- [ ] **[27] Lệch công thức ma sát 3 nơi + Forex bị đội phí `3.9×`:** `liquidation.rs:23` dùng `2*fee + max(slip, spread)` (`0.10%`); `prospector_runner.rs:939` dùng `spread + 2*slip` (`0.12%`); `walk_forward_smart_seed.rs:1255-1257` truyền `None, None` khiến Simulator dùng `0.007%` còn Helios giữ mặc định `slip=0.0002` → **`0.027%`** cho Forex (`3.9×`).
- [ ] **[28] `SuperTrend` không qua `GlobalCache` (`sensors/mod.rs:275-291`):** chỉ có `4 × 7 = 28` tổ hợp nhưng tính lại trên 57,600 nến cho từng cá thể GA → lãng phí CPU lớn.
- [ ] **[29] Tính thừa 5 thống kê nặng trong GA (`prospector_runner.rs:472-484`):** yêu cầu `SharpeRatio`, `SortinoRatio`, `ProfitFactor`, `Sqn`, `Expectancy` nhưng `calculate_universal_fitness` không đọc.
- [ ] **[30] `sizing.rs:50` lệch với `initial_sl.rs:118`:** `sizing.rs` khóa `max(sl_dist_pct, 1.5 * atr_dist_pct)` trong khi DNA `sl_atr_floor_mult` cho `1.20..2.80` → ở `1.20..1.40` bot tự bóp size còn `0.80×..0.93×` ngân sách rủi ro.
- [ ] **[31] `WarmupMinTrades` bật ngầm + `consistency_4` phạt kép HTF:** nhánh `else` ở `prospector_runner.rs:453-459` vẫn cắt cá thể ít lệnh (`-2500..-3500`), `stats/core.rs:459-531` ép khung `1h/2h` về `0.55×`, `worker_config.min_trades = 7` là field chết (`helios_optimizer_config.json:34`).
- [ ] **[32] 6 lệch parity Python↔Rust + Vệ sinh tài liệu/code:** Python (`exp_17/18/19`) lệch `ATR` (SMA vs Wilder RMA), `vol_z` (40 shifted `ddof=1` vs `mom_p` unshifted `ddof=0`), cột volume, hàm bão hòa (`x/(x+k)` vs `tanh(x/k)`), `one_r`, thiếu `Overextended` + nhãn đóng nến; `eval_standard.py:474-476` giả định cửa sổ 3 coin cùng kỳ là độc lập. Kèm lệch comment cũ (`strategy.rs:382`, `momentum_ignition.rs:9-10`, `trailing.rs:482`, `chaos.rs:6`, `prospector_runner.rs:1128`), `momentum_ignition.rs:112,130-131` ép `es` vô ích, `regime_dwell` đóng băng khi veto, và `GEMINI.md` drift (`2.5×` vs `trailing.rs:221` `1.5×`, `3-state` vs `2-state`, `ffill`).

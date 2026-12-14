# 🩺 Sổ Theo Dõi Lỗ Hổng & Tái Thiết Xuyên Tầng (Hậu Kiểm Log `002804`)

> **Ngày lập:** 2026-12-13  
> **Nguồn kiểm chứng:** Mã nguồn thực tế + thực nghiệm trên log [run_walk_forward_smart_seed_20261213_002804](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/logs/run_walk_forward_smart_seed_20261213_002804) (`ETHUSDT`, 75D fetch = 40D In-Sample + 35D OOS, `50,350` nến 1m, `60.00 -> 52.71 USD`, `-12.15%`, `18` trades: `5W/13L`, `PF 0.2807`, `69` Re-Opts).  
> **Mục tiêu:** Lưu trữ toàn bộ **12 lỗ hổng đã có bằng chứng** theo đúng **chuỗi nhân quả xuyên tầng** (`Gatekeeper -> Momentum -> Risk -> Quy trình Test & Telemetry`) để kiểm soát tiến độ xử lý từng nút thắt, tuyệt đối không vá víu rời rạc.

---

## 🧭 Bản Đồ Nhân Quả Xuyên Tầng (Tại Sao `1R` Bị Vướng Ở Tầng Khác?)

```
[1. Gatekeeper] Trễ pha 40–48m, khóa 67.4% NEUTRAL, đảo pha BULL/BEAR
       │  (Vào cổng muộn khi sóng đã chạy -> điểm vào xa vùng nền)
       ▼
[2. MomentumIgnition] Phễu 0.1% + sl_anchor = bb_mom_mid (1m..15m) + atr_ref = bb_mom_atr
       │  (1R nhảy 12.4x: 5%..62.2% ROE; phanh SL_Ceiling tự nới theo bb_mom_atr -> 0 Veto)
       ▼
[3. Risk Manager] Nhồi 3 vai trò xung đột vào 1 biến 1R bất ổn + Trailing arm_r tới 2.85R
       │  (1m SL hẹp dồn $119 -> chết nhiễu; 15m SL rộng bóp $24; #011/#016 chết HARD_SL)
       ▼
[4. Quy Trình Test & GA] Chạy GA 22 chiều 69 lần làm lớp mặt nạ che lỗi từng tầng
```

---

## 📋 Danh Sách 12 Lỗ Hổng Đã Chứng Minh & Trạng Thái Xử Lý

### Nhóm 1 — Tầng Đầu Nguồn: `Gatekeeper` (`gatekeeper/mod.rs`, `gatekeeper/regime.rs`)
- [x] **`[D-01]` Phân loại `BULL/BEAR` bị trễ và đảo pha thực tế:** *(Đã tái thiết bằng `Dual-EMA Alignment` trên `macro_tf` + `step_up_anchor_tf <= T6h` & pass unit tests; chờ OOS verify)*
  - *Bằng chứng (`002804`):* Khi bật `BULL`, giá `4h` sau giảm `57.7%` (`avg -0.196%`), `12h` sau giảm `64.7%` (`avg -0.839%`); `LONG` thua `1W/7L (-5.21 USD)`. Khi bật `BEAR`, giá `4h` sau hồi tăng `57.1%`. Mỗi pha chỉ sống trung bình `40–48 phút` (`136` đoạn `BULL`, `200` đoạn `BEAR`).
  - *File:* [gatekeeper/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs), [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs).
- [x] **`[D-02]` Đóng băng `67.4%` thị trường thành `NEUTRAL` giữa cơn sập `-34.51%`:** *(Đã gỡ `ER`/`LinRegSlope` & `trend_hysteresis_pct` khỏi Gatekeeper sang `#[dna(skip)]`; chờ OOS verify)*
  - *Bằng chứng (`002804`):* `NEUTRAL` chiếm `33,954 / 50,350` nến (`67.4%`, riêng đoạn `11-27..12-02` chiếm `89.1%`), do cổng `AND` cứng giữa `min_trending_er [0.15..0.60]` và `min_dir_force [0.05..0.60]` trên `macro_timeframe` (`80%` Re-Opt chọn `1h–4h`).
  - *File:* [config/gatekeeper.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs), [gatekeeper/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs).
- [x] **`[D-03]` Gộp chung "Nhận diện Regime" với "Khóa cứng 1 chiều giao dịch" tại Gatekeeper:** *(Đã thay bằng đồng thuận xu hướng 2 khung `Dual-EMA` + giữ nguyên khiên `Flatline`/`Chaos`; chờ OOS verify)*
  - *Hậu quả:* Khoá chết `29,249 / 40,257` ticks (`72.7%` = `NoDirectionOrNeutral`) tại `MomentumIgnition`, đẩy toàn bộ hệ thống vào trạng thái vào muộn sau khi sóng `1h–4h` đã đi qua đoạn đầu.

### Nhóm 2 — Tầng Giữa Nguồn: `MomentumIgnition` (`scanners/momentum_ignition.rs`, `config/indicators.rs`)
- [x] **`[D-04]` Phễu `AND` quá hẹp (`0.1%` ticks đạt chuẩn) làm đói mẫu và ép GA phá dải tham số:** *(Đã thay bằng `Soft Convex Score`, giữ lại cổng nến đóng `bar_seq` + `Squeeze` + `Donchian k-1`, Forex `0-vol` an toàn, và thu `DNA_WIDTH` về `17`; chờ OOS verify)*
  - *Bằng chứng (`002804`):* Trong `40,257` ticks chỉ có `21` ticks qua phễu (`0.1%`): rớt `72.7%` ở hướng Gatekeeper, `12.8%` `NoSqueeze`, `14.4%` `NoRisingEdge`. Thiếu mẫu khiến GA đẩy `min_trending_er` lên `0.593`, `arm_r` lên `2.85R`, chọn khung `1m..15m` hỗn loạn.
  - *File:* [momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs), [config/tactical.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs).
- [x] **`[D-05]` `sl_anchor = bb_mom_mid` trên khung `1m..15m` khiến `1R` biến thiên `12.4 lần`:** *(Đã chuyển trigger sang nến đóng `micro_tf` qua `bar_seq` của `donchian_closed`, đổi `sl_anchor = donchian_mid` & khóa trần `3.5 * ATR` / `3.0%`; chờ OOS verify)*
  - *Bằng chứng (`002804`):* `#010` (`15m`) có `1R = 3.11%` (`62.2% ROE` ở 20x), `#016` (`15m`) có `1R = 2.65%` (`53.0% ROE`); ngược lại `#017`/`#018` (`1m`) có `1R = 0.25% / 0.32%` (`5.0% / 6.4% ROE`).
  - *File:* [momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs), [config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs).
- [x] **`[D-06]` `11/13` lệnh `HARD_SL` không bao giờ chạm nổi `+0.4R` MFE (`9` lệnh `< +13.3% ROE`):** *(Đã hoàn tất A/B trên Python `16/16 PASS` (`6/6` tập dữ liệu) & cài `donchian_closed` (`k-1`) + `BBands Squeeze (nbdev=2.0)` vào `ferro_trade` + `helios`, pass unit tests; chờ OOS verify)*
  - *Bằng chứng:* Điểm trigger Breakout cắt biên `BBands` cũ có tỷ lệ thất bại ngay lập tức rất cao (dính false breakout / phá biên nội nến `1m`).

### Nhóm 3 — Tầng Hạ Nguồn: `Risk Manager` (`risk/initial_sl.rs`, `risk/sizing.rs`, `risk/trailing.rs`, `arbiter/mod.rs`)
- [x] **`[D-07]` Phanh trần `SL_Ceiling` tự vô hiệu hóa (`Initial SL Structural Vetoed = 0`):** *(Đã hạ default `sl_ceiling_atr_mult: 5.0 -> 3.5` & `max_sl_price_pct: 0.05 -> 0.030`, kết hợp trigger đóng nến `micro_tf` & `donchian_mid`; chờ OOS verify)*
  - *Bằng chứng trong code:* [arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L332-L343) lấy `proposal.atr_ref` (`bb_mom_atr` khung `1m..15m`) truyền cho `resolve_initial_sl`; [initial_sl.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/initial_sl.rs#L123-L137) nhân `5.0 * atr_pct`, nên khi `Momentum` dùng `15m`, phanh trần tự phình theo lên sát `safe_liq_dist` (`3.6%` = `72% ROE`), làm `Structural Vetoed = 0` suốt 35 ngày.
- [x] **`[D-08]` Nghịch lý `Risk-Parity Sizing` đảo ngược R:R thực tế (`0.73:1`):** *(Đã nâng cấp `sizing.rs` sang `calculate_position_size_with_atr` dùng `max(sl_dist_pct, 1.5 * atr_dist_pct) + friction` với `final_atr_ref` truyền từ `ArbiterDecision` ở PA3; chờ OOS verify)*
  - *Bằng chứng (`002804`):* [sizing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs) chia `equity * 0.015` cho `(1R + friction)`. Vì `1R` nhảy `12.4x`, lệnh `1m` nhiễu được bơm `$84–$119` Notional, còn lệnh sóng lớn `15m` (`#010`, MFE `+148.4%`) bị bóp còn `$24.3`. Kết quả: `13` lệnh thua lỗ trung bình **`-0.78 USD`**, `5` lệnh thắng lãi trung bình **`+0.57 USD`**.
- [x] **`[D-09]` `arm_r` quá cao (`1.02..2.85R`, trung vị `1.90R`) giết chết lệnh chạy lãi lớn:** *(Đã chuyển sang `trail_ratio [0.35..0.85]` & giữ dải `arm_r [0.8..2.0]` cùng Entry/1R sạch hơn; chờ OOS verify)*
  - *Bằng chứng (`002804`):* `#011` chạy tới `+43.15% ROE (2.65R)` nhưng `arm_r = 2.7945R` (`+45.52%`) -> quay đầu chết `HARD_SL -0.79 USD`; `#016` chạy tới `+82.41% ROE (1.56R)` nhưng `arm_r = 2.0386R` (`+108%`) -> chết `HARD_SL -0.76 USD`.
  - *File:* [config/risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs), [risk/trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs).
- [x] **`[D-10]` Thiếu bất biến `trail_buffer_r < arm_r` (`16/49` Re-Opts vi phạm = `32.7%`):** *(Đã thay tham số DNA `trail_buffer_r` bằng `trail_ratio [0.35..0.85]`, tự tính `trail_buffer_r = (arm_r * trail_ratio).max(0.20)` bảo đảm luôn khóa lãi dương khi TSL kích hoạt)*
  - *Bằng chứng (`002804`):* Ở `#001`, `arm_r = 1.84R` nhưng `trail_buffer_r = 2.13R` -> khi vừa kích hoạt ở `~1.84R..2.37R`, SL giật ngay lên sát giá thị trường (`2.37 - 2.13 = 0.24R`), đóng lãi còm `+3.3% ROE (+0.13 USD)` dù MFE tới `+47.9%`.
  - *(Kiểm chứng sơ bộ trên 18 lệnh `002804`: `Immediate 1R Trail` cứu lỗ từ `-7.32 USD -> -1.06 USD`, nhưng làm `#012` tụt `+0.94 -> +0.00 USD` do retest `1.0R` chạm entry -> cần giải quyết dứt điểm edge case khoảng thở retest vs bảo vệ lời).*

### Nhóm 4 — Tầng Quy Trình Kiểm Chứng, GA/WFE & Telemetry (`bot_engine`, `walk_forward_smart_seed.rs`, `helios_stage_check.rs`)
- [ ] **`[D-11]` Chạy GA 22 chiều / 69 Re-Opts trên phễu hẹp gây bóp méo hành vi & che lỗi thật + `helios_stage_check.rs` bị tách đôi code log/HTML:** *(Đã tinh gọn GA `22 -> 17` gen trực giao & gỡ `warmup_safe_bars` 4 ngày ở `prospector_runner.rs`; phần gộp DRY `helios_stage_check.rs` còn mở ở `[R2-00]`)*
  - *Bằng chứng:* `system.log` ghi `109` Passed / `241` Rejected (`68.9%` reject, `11/69` vòng `ALL REJECTED`); [helios_stage_check.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/helios_stage_check.rs#L1087-L1365) tự dùng `backtest.run` và `VisualReportGenerator::generate` thiếu `MFE/MAE`, `sl_trajectory`, `ExitReason`, DNA snapshot so với [walk_forward_smart_seed.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs#L818-L843) -> vi phạm DRY/KISS.
- [x] **`[D-12]` Bug `compute_bars_held` đếm theo lát cắt chunk trong `fast_chunked`:** *(Đã sửa ưu tiên `duration / 60_000` (ms) trước `bar_diff` trong `paper_trader.rs` và bổ sung test `test_compute_bars_held_across_fast_chunk_reset`)*
  - *Bằng chứng:* [paper_trader.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs#L681-L686) dùng `exit_bar_index.saturating_sub(self.entry_bar_index)` lệch khi lệnh vắt qua biên Re-Opt (`#011` chạy `15h23m` báo `Held: 203 bars`; `#016` chạy `36h21m` báo `Held: 20 bars`).

---

## 🛠️ Lộ Trình Tháo Gỡ Theo Đúng Chuỗi Nhân Quả (Chờ Thảo Luận & Chốt Từng Chặng)

1. **[Hạ tầng Test Nhanh & Sạch DRY]** Chuẩn hóa quy trình kiểm chứng 2 cấp:
   - *Cấp 1 (Nhanh vài giây):* Thử nghiệm giả thuyết bằng script Python/Rust tĩnh trên dữ liệu thật trước khi đụng code/GA.
   - *Cấp 2 (Đủ 1 vòng GA 30D + Paper/Chart 1:1):* Gộp lõi thực thi & xuất log/HTML về **1 nguồn duy nhất** (dùng chung `PaperExecutionEngine` + `DefenseLedger` + `VisualReportGenerator::generate_with_telemetry` cho cả `single_pass_ga` lẫn `walk_forward`), bỏ hẳn code vẽ/in lặp ở `helios_stage_check.rs`.
2. **[Chặng 1 — Đầu nguồn `Gatekeeper`]** Thiết kế lại phân loại trạng thái & hướng xu hướng (`[D-01]..[D-03]`) -> kiểm chứng độ chính xác màu nền trên dữ liệu thật `ETH` + `ADA` + `WIF`.
3. **[Chặng 2 — Giữa nguồn `MomentumIgnition`]** A/B test cấu trúc Breakout & chuẩn hóa `sl_anchor` / `atr_ref` (`[D-04]..[D-06]`).
4. **[Chặng 3 — Hạ nguồn `Risk Manager`]** Tách `SL_Ceiling` khỏi `atr_ref`, xử lý nghịch lý `Sizing` và giải quyết bài toán `Trailing SL` (`#012` vs `#011/#016`) + sửa `[D-12]`.
5. **[Chặng 4 — Nghiệm thu Đa Tài Sản]** Chạy `walk_forward_smart_seed` trên `suite_quick.json` (`OOS 7d` = `total_fetch_days: 47`) và `suite_full.json` (`ETH`, `ADA`, `WIF`).

# ✅ TODO — Chặng 2B: Tái Cấu Trúc `AbsorptionScout` (KISS + Pure Orderflow + 128 DNA)

## 📋 Danh Sách Công Việc (Baby Steps)

- [x] **[C2B.0]** Lập hồ sơ thiết kế [TECHNICAL_SPEC.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/12_chang_2b_absorption_scout/TECHNICAL_SPEC.md) và `TODO.md`.
- [x] **[C2B.1]** Gỡ `pub vwma: Arc<Vec<f64>>` khỏi `HeliosSensors` trong `src/sensors/indicators.rs`.
- [x] **[C2B.2]** Gỡ kiểm tra `ind.vwma.period == 0`, log `VWMA` và `s.vwma = ctx.vwma(...)` trong `src/sensors/mod.rs`.
- [x] **[C2B.3]** Xóa `vwma: VwmaParams`, `struct VwmaParams` và `impl Default for VwmaParams` trong `src/config/indicators.rs` (`-2` gen ma).
- [x] **[C2B.4]** Cập nhật `TacticalAbsorptionParams` trong `src/config/tactical.rs`: xóa `spring_tolerance`, `mfi_absorption_thresh` và 2 hàm default; cân chỉnh dải/step `11–20` nấc cho 8 gen cốt lõi.
- [x] **[C2B.5]** Viết lại `AbsorptionScanner::scan` trong `src/scanners/absorption.rs` theo Phương Án B+ (4 bước, comment tiếng Việt rõ mục đích, guard OHLC siêu nhỏ `1e-12`, chốt `squeeze`, `vol_sma 1m` rescue, Pure Orderflow Soft Penalty).
- [x] **[C2B.6]** Gỡ assertion `config.indicators.vwma.period > 0` trong `src/config/mod.rs`.
- [x] **[C2B.7]** Cập nhật `tests/integration/test_strategy_lifecycle.rs` (`DNA_WIDTH == 128`, kiểm tra xóa 4 gen thừa, kiểm tra 8 gen mới của `absorption`).
- [x] **[C2B.8]** Cập nhật `tests/integration/test_live_protection_guards.rs` (gỡ setup `vwma`/`mfi` thừa ở Section 4 `AbsorptionScanner`).
- [x] **[C2B.9]** Đồng bộ & mở rộng `tests/scanner/test_absorption.rs` (+5 unit tests: `not_squeezed`, `strong_reclaim_below_middle_without_spring_tol`, `orderflow_boost_vs_soft_penalty_selling_absorption`, `forex_nan_taker_and_micro_vol_sma_rescue`, `sub_cent_token_clv_precision`).
- [x] **[C2B.10]** Chạy full `cargo test` (`helios`), `cargo check` (`bot_engine`), cập nhật `TODO.md`, xuất Walkthrough & nhắc chạy `/helios-post-check`.

## 🐛 Bug Phát Hiện Khi Kiểm Chứng
- [x] **[BUG-SUBCENT-SL]** Sửa `candidate_sl.clamp(0.0001, max_allowed_sl)` thành sàn tỷ lệ theo mệnh giá tại `src/risk/clamp.rs:43` để không panic trên token giá siêu nhỏ `$0.00001` (ghi nhận tại `Errors.md` Lỗi #015).

---

## 🧪 Danh Sách Test Cases Kiểm Chứng
1. Các unit test hiện giữ trong `tests/scanner/test_absorption.rs` (đã bỏ mock `vwma`, `spring_tolerance`, `mfi_absorption_thresh` và 3 test đạo hàm `MFI`/`force_deceleration` cũ).
2. `test_absorption_vetoes_when_not_squeezed`: `squeeze < sqz_thresh` $\rightarrow$ `None`.
3. `test_absorption_allows_strong_reclaim_below_middle_without_spring_tol`: `%B_close = 0.42 <= 0.50` $\rightarrow$ `Some(Long)`.
4. `test_absorption_orderflow_boost_vs_soft_penalty_selling_absorption`: `TakerBuy = 80%` cho điểm cao hơn rõ rệt so với `TakerBuy = 15%` (bị phạt `(1 + flow_dir)^2`).
5. `test_absorption_forex_nan_taker_and_micro_vol_sma_rescue`: `TakerBuyVolume = NaN` (Forex/Stocks) + `vol_z <= 0` được cứu bởi `vol_1m > vol_sma_1m`.
6. `test_absorption_sub_cent_token_clv_precision`: Token `$0.000010` biên độ `2e-7` giữ `CLV` chính xác (không bị `.max(1e-5)` triệt tiêu).
7. `tests/integration/test_strategy_lifecycle.rs`: Xác nhận `DNA_WIDTH == 128`, dải/step 8 gen `absorption`, tương thích JSON cũ.
8. Toàn bộ test crate `helios` (`0 failed, 0 warnings`) & `bot_engine` compile check (`0 errors, 0 warnings`).

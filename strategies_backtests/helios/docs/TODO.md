# TO-DO LIST CỦA DỰ ÁN HELIOS

> [!NOTE]
> File này theo dõi liên tục tiến độ sửa lỗi và nâng cấp tính năng của Helios Strategy theo lộ trình Agile mới tại [ROADMAP.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/ROADMAP.md).

---

## 🔥 VÒNG 2 (2026-12-13): TÁI THIẾT XUYÊN TẦNG SAU KIỂM TOÁN `002804`

> [!IMPORTANT]
> **Hồ sơ đầy đủ 12 lỗ hổng đã có bằng chứng & lộ trình tháo gỡ:** Xem [12_002804_root_cause_defects_and_redesign_tracker.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/12_002804_root_cause_defects_and_redesign_tracker.md).
> **Nguyên tắc thực hiện:** Kiểm chứng giả thuyết nhanh trước -> Thống nhất kiến trúc sạch không trùng lặp -> `/plan` -> Sửa code -> Test thống nhất.

- [ ] `[R2-00]` **Chuẩn hóa Hạ tầng Test Nhanh 1 Nguồn Duy Nhất (DRY `PaperExecutionEngine` + Telemetry + HTML):** Thống nhất cơ chế chạy *1-vòng GA 30D + Paper Evaluation* dùng chung 100% pipeline log/đồ thị với `walk_forward_smart_seed.rs` (loại bỏ trùng lặp ở `helios_stage_check.rs`) + sửa bug `compute_bars_held` (`D-11`, `D-12`).
- [x] `[R2-01]` **Chặng 1 — Tái thiết `Gatekeeper` (`D-01`..`D-03`):** *(Đã cài code & pass unit tests; chờ OOS verify tại `R2-04`)* Chuyển sang `Dual-EMA Alignment` (`macro_tf` + `step_up_anchor_tf <= T6h`), bỏ `ER`/`LinRegSlope` & deadband cứng, giữ `MacroFlatline >= 1.0` & `ChaosWhipsaw >= t_enter`, đồng thời bỏ `warmup_safe_bars` 4 ngày trong `prospector_runner.rs`.
- [x] `[R2-02]` **Chặng 2 — Tái thiết `MomentumIgnition` & `sl_anchor` (`D-04`..`D-06`):** *(Đã cài code & pass unit tests; chờ OOS verify tại `R2-04`)* Thêm `donchian_closed` (`k-1` + `bar_seq`) ở `ferro_trade`, khóa trigger nến đóng `micro_tf`, `BBands Squeeze (nbdev=2.0)`, `Soft Convex Score` (Forex-safe), `sl_anchor = donchian_mid`, thu `DNA_WIDTH: 22 -> 17` & cô lập 4 scanner cũ (`MomentumIgnition` only).
- [x] `[R2-03]` **Chặng 3 — Khóa trần `1R` & `trail_ratio` ở `Risk Manager` (`D-07`, `D-09`, `D-10`):** *(Đã cài code & pass unit tests; chờ OOS verify `D-08` tại `R2-04`)* Siết `sl_ceiling_atr_mult = 3.5` + `max_sl_price_pct = 0.030`, thay `trail_buffer_r -> trail_ratio [0.35..0.85]` để khóa bất biến `trail_buffer_r = (arm_r * trail_ratio).max(0.20)`.
- [ ] `[R2-04]` **Chặng 4 — Nghiệm thu Stage 1 & Suite Đa Tài Sản:** Chạy 1-pass `walk_forward_smart_seed` kiểm chứng `ETHUSDT`, rồi chạy `suite_quick.json` (`ETHUSDT`, `ADAUSDT`, `WIFUSDT`) -> `suite_full.json`.

---

## 🎯 AGILE RESET (2026-12): CÔ LẬP `Trending + MomentumIgnition` TRÊN `walk_forward_smart_seed.rs`

> [!IMPORTANT]
> Theo nguyên tắc Documentation-Driven: Chỉ chỉnh code sau khi đã duyệt Spec của từng Sprint. Luôn chạy kiểm thử bằng `--jobs 1`.

### 🟡 Sprint 0 — Hạ Tầng Cô Lập & Đo Lường Walk-Forward *(0 thay đổi logic chiến thuật & giữ nguyên DNA)*
- **Tài liệu kỹ thuật:** [07_sprint0_isolation_and_walk_forward_telemetry.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/07_sprint0_isolation_and_walk_forward_telemetry.md)
- [x] `[S0-01]` Lập `ROADMAP.md`, cập nhật `TODO.md` và chốt Spec Sprint 0 qua `/grill-me` (không `#[dna(skip)]`, ribbon theo `Triggered`, `FLAT DEFENSE` có DNA mới vẽ, hỗ trợ CLI `--scanners`/`--regimes`).
- [x] `[S0-02]` Khôi phục `ActiveScanners`, `ActiveRegimes` (`helios/src/arbiter/`), `set_active_scanners` / `set_active_regimes` trên `HeliosStrategyV3` (mặc định bật 100%) + bịt 2 chỗ rò ngoài Arbiter (`on_trend_pb_tick` ở `strategy.rs:314` và `format_eligible_scanners_masked` cho `Heartbeat` + `Thẻ Đỏ VETO`).
- [x] `[S0-03]` Nâng cấp `DefenseLedger` (`helios/src/telemetry/defense_ledger.rs`): thêm `trending_bars` / `range_bound_bars`, xuất dải nền `REGIME_TRENDING` / `REGIME_RANGE_BOUND` và 5 làn đáy `SCANNER_*` (theo nến `Triggered`) vào `export_zones_json()`.
- [x] `[S0-04]` Mở hàm generic theo `S: Strategy` ở `HeliosBridge` và `ProspectorRunner` (hàm cũ giữ nguyên `HeliosStrategyV3`).
- [x] `[S0-05]` Gắn cô lập mặc định `Trending + MomentumIgnition` + CLI `--scanners`/`--regimes`, xử lý `FLAT DEFENSE` (có DNA mới đánh dấu đồ thị), in bảng `%` Regime và block `CHAMPION DNA` vào `walk_forward_smart_seed.rs`.
- [x] `[S0-06]` Viết unit test trong `helios` + kiểm tra `cargo test --lib --jobs 1` và `cargo check --examples --jobs 1` xanh cả `walk_forward_smart_seed` và `helios_stage_check`.
- [x] `[S0-07]` Chạy `walk_forward_smart_seed.rs` lấy **Baseline Sprint 0** trước khi sang Sprint 1 (`run_walk_forward_smart_seed_20261207_010829` — sau khi vá off-by-1 `veto_last_ts`: HTML khớp 1:1 `3284 Trending / 3850 Range / 59 Chaos / 12 MomIGN`, `-$1.33 / -2.21%`, `11 closed trades: 6W/5L`).

### 🟡 Sprint 1 — Bước 1: Thiết Kế Lại Hoàn Chỉnh Tầng Risk *(Đã chốt 5 bản `/plan` Mảng 1–5; chờ triển khai `/swarm`)*
- [x] `[S1-01]` Thảo luận & chốt phương án Position Sizing / Đòn bẩy (`risk_per_trade_pct = 0.015`, Strict Fail-Closed, bỏ `max_margin_loss_ratio` / `defense_scale`, thống nhất `max_margin_pct`, đồng bộ kiểm tra `$21` 2 tầng `AssetActor` + `entry.rs` -> Plan Mảng 1).
- [x] `[S1-02]` Giải quyết kẹt `[NET BE]` & Dead Gap `-1R` (`G1+` 1 bộ 3 gen, Monotonic Ratchet, chặn vùng chết `[entry, entry + friction)` -> Plan Mảng 3), rà soát kẹp `[SL_Floor..SL_Ceiling]` / `Veto` (`InitialSlResolver` -> Plan Mảng 2), `TP-A` Dual-Track trung thực + kẹp SL dưới TP + gộp cổng TP ở `Arbiter` (-> Plan Mảng 4), sửa `Zombie` đếm từ `entry_time`, đổi tên 3 chốt, bỏ `Guard 4` sang `OrderExecutor` và xóa sạch `Cooldown` cả Lớp 1 & Lớp 2 (-> Plan Mảng 5).
- [x] `[S1-02b]` **Gộp 5 gen `struct_sl_buffer_atr` / `wick_sl_buffer_atr` về 1 gen `sl_buffer_atr` chung tại Risk** & chuẩn hóa `atr_sl` trượt `15m` (bỏ kiểm tra thừa `atr_sl` ở `gatekeeper/mod.rs`, tách `InitialSlResolver` sạch dưới `helios/src/risk/`, gắn comment `// TODO(Sprint-4+)` để điều tra lại khi mở `RangeOsc`/`ClimaxReversal` -> Plan Mảng 2).
- [x] `[S1-03]` Đánh giá và chốt **bỏ hẳn `chaos_tighten_strength`** khỏi Trailing SL trong Plan Mảng 3 (gắn `// TODO(Sprint-1-Verify)` kiểm chứng lại sau Sprint 1–3).
- [ ] `[S1-04]` Triển khai code đồng loạt 5 Plan Mảng 1–5 (qua `/swarm-planner` + `/swarm`, không đụng độ file) & chạy kiểm chứng `cargo test --jobs 1`.
- [ ] `[S1-05]` *(Hậu kiểm sau Sprint 1–3)* Kiểm chứng thực nghiệm tất cả khối gắn `// TODO(Sprint-1-Verify)` (`G1+` 1 bộ 3 gen, bỏ `chaos_tighten_strength`, bỏ `zombie_tighten`, `Zombie` từ `entry`, vùng chết `[entry, entry + friction)`) trên `walk_forward_smart_seed.rs` & `paper_forward_test.rs`.

### 🟡 Sprint 2 — Bước 2: Dọn Sạch `MomentumIgnition` & `Arbiter` *(Đang chốt từng `/plan`; [S2-01] đã lập `/plan`)*
- [x] `[S2-01]` **Bước 1 (Dọn `Arbiter` & Telemetry phễu `MomentumIgnition`):** Thảo luận `/grill-me` và lập `/plan` riêng — xóa biến chết `chaos_penalty` & hàm giả `compute_confidence`, giữ ghi chú kiểm đúp `min_activation_score = 0.05` tới `[S2-03]`, thêm bảng phễu rớt từng cổng của `MomentumIgnition` vào `DefenseLedger` (`0` CPU GA) + in `MomSqz` trên `Heartbeat`.
- [x] `[S2-02]` **Bước 2 (Cụm Cảm biến Vi mô):** Bỏ `timeframe` & `sqrt` tại `atr_signal` (chạy thẳng trên `base_tf`, dùng chung helper `normalizer::reg_clv` cho 5 Scanner); chuyển `bbands_momentum` + `bb_mom_atr` sang `Rolling Base` theo phút `rolling_window_mins [20..240, step 10]` (giảm `-2` gen DNA, dải `nbdev [1.25..2.75, step 0.25]`); nâng `vol_z_score` lên `log_z_score_volume` và giữ `vol_sma(20)` cho hợp đồng 5 scanner (-> Plan Mảng 2 Sprint 2).
- [ ] `[S2-03]` **Bước 3 (Bản chất vào lệnh `MomentumIgnition`):** Đánh giá `6–7` cổng lọc cứng (`0.44%` trigger), `max_adverse_force = 0.45` ngược hướng vĩ mô, `Effort vs. Result` (`QuoteVolume`/Volume vs biên độ) và chốt `min_activation_score`.

### ⬜ Sprint 3 — Bước 3: Thu Gọn Chỉ Báo, `Gatekeeper` & Cầu Nối `trading_bot` *(Chờ Sprint 2)*
- [ ] `[S3-01]` Audit độ chính xác dải màu `REGIME_TRENDING` / `REGIME_RANGE_BOUND`, xem lại luật WFE Gate `val_trades == 0` (`prospector_runner.rs:519`), gỡ chỉ báo thừa đã chứng minh.
- [ ] `[S3-01b]` Sửa lỗi **`ChaosTracker::reset()` trong `HeliosStrategyV3::init()` bị `HeliosBridge::evaluate_live_tick()` gọi lại mỗi nến làm mất Hysteresis ở Live**, và nối `RuntimeMarketContext` vào `ProspectorRunner::run_optimization_cycle_smart_seed`.
- [ ] `[S3-02]` **[Mảng 6 Risk — Lưu lại quay lại sau]:** Nối `@markPrice@1s` vào LIVE `AssetActor` dùng hàm trailing `O(1)` (`evaluate_trailing_stop_o1`) + bổ sung Anti-Spam API throttle tại `OrderExecutor` *(tạm hoãn đến Sprint 3 sau khi `Paper Trade` đạt chuẩn và có đủ bằng chứng)*; dọn trùng lặp `check_insufficient_budget_for_entry`.

### ⬜ Sprint 4+ — Mở Khóa Tuần Tự 4 Scanner Còn Lại & Rà Soát Mở Rộng *(Chờ Sprint 3)*
- [ ] `[S4-01]` Mở & kiểm chứng `TrendPullback` → `RangeOsc` (sửa `range_osc.rs:196`) → `Absorption` (điều tra `0` triggers) → `ClimaxReversal` (rà lại `min_rr_ratio` & TP `kama_mid`).
- [ ] `[S4-02]` Điều tra lại **`sl_buffer_atr` dùng chung tại Risk** và **`G1+` dùng chung 1 bộ 3 gen** khi mở `TrendPullback` / `RangeOsc` / `Absorption` / `ClimaxReversal`.
- [ ] `[S4-03]` **[Mảng 7 Risk — Lưu lại quay lại sau]:** Rà soát tổng thể kiến trúc đa thị trường (Crypto / Forex / Chứng khoán — Gap qua đêm, thông số hợp đồng sàn) và ý tưởng chế độ đòn bẩy cao `Ghost Nuke Leverage` *(tạm hoãn — quay lại khi Sprint 1–3 chạy ổn định và có đủ dữ liệu kiểm chứng)* .

---

## 📜 LỊCH SỬ HOÀN THÀNH CÁC ĐỢT TRƯỚC (V2 & CHẶNG 5 VÒNG 3)

## 🐛 BUGS CẦN FIX GẤP (CRITICAL)
- [x] `[H-V2-01]` **MMR mặc định `0.01` đóng băng đòn bẩy `>= 100x` & Forex `200x–2000x`** (`src/config/risk.rs:81`, `src/risk/liquidation.rs:47-68`): Đổi `default_maintenance_margin_rate()` về `0.0` để bảng tự tính MMR hoạt động.
- [x] `[H-V2-02]` **Cổng 5 `-2021 Guard` cắt lệnh Market oan khi gặp râu 1m** (`src/risk/trailing.rs:458-478`): Chuyển sang Guard 1 kẹp trần SL mới dưới giá đóng cửa tối thiểu 1 `min_sl_dist`, cấm gọi `tick.close(None)`.
- [x] `[H-V2-03]` **Zombie đang lãi nhẹ dưới mốc BE bị Cổng 4 nuốt mất** (`src/risk/trailing.rs:350-366, 400-402`): Khi `zombie_tighten = true` (lãi thực `> net_be_dist`), ép sàn khóa lãi tối thiểu bằng `net_be_dist` để luôn siết SL thật; chỉ đóng Market khi lỗ hoặc dưới Hòa Vốn Ròng.
- [x] `[H-V2-04]` **Vá cờ Anti-Spam API 2 vế** (`src/risk/trailing.rs:497-508`): `is_first_be_move` chỉ miễn lọc `0.05 * ATR` khi cả `SL cũ < Net BE` VÀ `SL mới >= Net BE`.
- [x] `[H-V2-05]` **Chuyển Fail-Open sang Fail-Closed cho cấu hình lỗi** (`src/risk/sizing.rs:31-35`, `src/risk/liquidation.rs:74-78`, `src/risk/entry.rs:32-36`): Không tự bịa `0.10` / `1.0` khi `max_margin_pct` hoặc `leverage` là `<= 0` / `NaN`.
- [x] `[H-V2-06]` **Sửa cờ `was_sl_clamped_to_liq` báo sai ngược & thiếu `break` sau `tick.close(None)`** (`src/risk/entry.rs:56-57`, `src/risk/trailing.rs:239`).
- [x] `[H-V2-07]` **Guard 6 — Chốt cứng thanh khoản thật `Vol_Z` cho `ABSORPTION`** (`src/scanners/absorption.rs:196-246`): Khi `has_volume && raw_vol_z.is_finite()`, bắt buộc `raw_vol_z >= vol_z_threshold` (miễn trừ sạch Forex `0-vol` & dummy `vol == 1.0`).
- [x] `[H-V2-08]` **Guard 7 — Hộp sạch sau cú sốc cho `RANGE_OSC`** (`src/scanners/range_osc.rs:127-238`): Cắt bỏ phần quá khứ trước cây nến sốc vượt `shock_atr_threshold` trong cửa sổ dựng hộp.

## 🛠 NÂNG CẤP KIẾN TRÚC (REFACTORING)
- [x] `[H-V2-09]` **Cách B — Hợp nhất 1 động cơ `Trailing SL` duy nhất cho 5 Scanners (`DNA_WIDTH = 67`)** (`src/config/risk.rs`, `src/risk/entry.rs`, `src/risk/trailing.rs`): Đổi `tp_be_ratio` ➔ `range_be_trigger_r` (`0.40..1.20R`, alias `tp_be_ratio`), giữ `Arbiter::ev_hurdle` kiểm định `suggested_tp` nhưng xuất lệnh `tp_price: None`.
- [x] `[H-V2-10]` **Guard 8 — Khóa biên an toàn `MacroRegime` & `FlashCrashBreaker`** (`src/config/gatekeeper.rs`): `min_trending_er` trần `0.50`, `shock_atr_threshold` sàn `3.50`, `freeze_bars` sàn `10`.
- [x] `[H-V2-11]` **V2-4 Position Sizing (`src/risk/sizing.rs` — ĐÃ CHỐT `PA 3-Safe`)**: Đánh đúng `% cọc` người dùng chọn (`max_margin_pct`) + van phanh tùy chọn theo `%` của chính tiền cọc (`max_margin_loss_ratio`, mặc định `0.0` = TẮT, Fail-Closed khi `NaN/<0`, log minh bạch khi van bóp cọc; trả `0.0` nếu dưới `min_order_usd`).
- [x] `[H-V2-12]` **Ngân sách GA 67 chiều (`examples/helios_optimizer_config.json`)**: Nâng `population_size = 160`, `n_generations = 12` (PA GA-1) và bật block `fitness`.
- [ ] `[H-V2-13]` **Dọn 4 trường Cooldown cũ (`src/config/risk.rs:169-185`)**: Chỉ xóa **sau khi** `trading_bot/asset_actor.rs` đã gỡ tham chiếu (tránh lỗi biên dịch `bot_engine`).

---

## 🔍 CHẶNG 5 VÒNG 3 — ĐẠI PHẪU BUSINESS LOGIC & KIẾN TRÚC CẢM BIẾN (HOÀN TẤT WAVE 1 + WAVE 2)

### Chủ đề 1: Tách Vĩ mô vs Vi mô & Kiến trúc Indicator / DNA trên toàn dự án
- [x] `[H-V3-01]` **Đóng băng MTF 59 phút & lẫn lộn tầng Vĩ mô–Vi mô** (`src/sensors/mod.rs:82-91`, `src/gatekeeper/regime.rs:28-89`, `ferro_trade/src/utils/resample.rs:58-63`): Khi `adx.tf = 1h` / `natr.tf = 1h`, toàn bộ `ER`, `ADX`, `dir_force`, `Chaos`, `NATR` đóng băng từ phút `:01..:59`, mù biến động vi mô & mất chốt chặn bắt dao rơi.
- [x] `[H-V3-02]` **Trói chung `Chaos` vào `ind.natr.timeframe` (Catch-22)** (`src/sensors/mod.rs:82-84`): `MacroFlatline` (Vĩ mô) và `Chaos` (Vi mô/Trung mô) buộc chung 1 DNA timeframe, khiến GA không thể tối ưu đồng thời cả 2 nhiệm vụ.
- [x] `[H-V3-03]` **Lệch thang đo `MacroFlatline` giữa `15m` và `1h`** (`src/gatekeeper/floor.rs`): `NATR(1h)` lớn gấp ~2 lần `NATR(15m)` nhưng cùng so với 1 ngưỡng `friction * mult`.
- [x] `[H-V3-04]` **Macro Split-Brain 3 trục độc lập** (`src/config/indicators.rs:41,64,149`): `adx.tf`, `kama.tf`, `natr.tf` chọn `15m`/`1h` độc lập tạo 6/8 tổ hợp lệch pha Vĩ mô.
- [x] `[H-V3-05]` **Độ rộng hộp & vùng hấp thụ trói vào `atr_sl` thô thay vì quy đổi chuẩn** (`src/scanners/range_osc.rs:172`, `src/scanners/absorption.rs:124`): `atr_sl` vừa làm thước SL vi mô vừa đo cấu trúc hộp/vùng thanh khoản, kéo 9 gen DNA lệ thuộc trực tiếp vào `atr.timeframe`.
- [x] `[H-V3-06]` **Rà soát tách Indicator riêng + bộ DNA riêng theo từng vai trò (Vĩ mô vs Vi mô)** & phân vùng dải timeframe sạch để chống đảo lộn trên–dưới, đồng thời triệt tiêu cơ chế **đếm nến cứng** (`freeze_bars`, `stagnation`, v.v.).
  - *Đã chốt Nút A (`PA A1.5`):* 1 gen `macro_timeframe` chung cho `adx + kama + natr` (giữ `period` DNA riêng) + tách hẳn `micro_chaos` sang tầng Vi mô + hàm khóa bất biến `Vi mô (>= Base) < Vĩ mô`.
  - *Đã chốt Nút B:* Tách đôi độc lập **`atr_signal`** (Tầng Tín Hiệu) và **`atr_sl`** (Tầng Risk).
- [x] `[H-V3-19]` **[CRITICAL] `RangeOscScanner` mượn trái phép `shock_atr_threshold` của `FlashCrashBreaker` & so nến quá khứ với ATR hiện tại `i`** (`src/scanners/range_osc.rs:132-142`): Phanh-Ga xuyên tầng Gatekeeper–Scanner; dùng `base_equiv_atr` tại bar hiện tại thay vì `atr[idx - 1]` và chỉ đo `h - l` thay vì `True Range`. *(Đã chốt Cách 1: cấp 1 gen `box_shock_atr_threshold` riêng cho `RangeOsc`, so `True Range` với `atr_signal[idx - 1]`).*
- [x] `[H-V3-20]` **[CRITICAL] Dùng `atr_sl` Vi mô nội suy thước Vĩ mô `kama_equiv_atr`** (`src/scanners/trend_pb.rs:100-104`, `src/scanners/reversal.rs:102-106`): Vi phạm Mục 6.16 — thay bằng `sensors.kama_atr` đồng khung & chu kỳ KAMA tại `init()` (tốn 0 gen DNA).
- [x] `[H-V3-21]` **[CRITICAL] `ReversalScanner` dùng raw `CLV` không sàn `base_equiv_atr`** (`src/scanners/reversal.rs:176`): Lệch pha với 4/5 scanner còn lại (`RegCLV`), dễ dính nhiễu nến 1-tick khi nến `i-1` lớn còn nến `i` siêu nhỏ.
- [x] `[H-V3-22]` **[HIGH] 4 cảm biến đang bị các Scanner trái Regime/Mục đích dùng chung** (`src/config/indicators.rs`, `src/scanners/`): *(Đã chốt hướng xử lý)*
  - `kama_mid`: Tách 2 bản `short/long_period` riêng (`TrendPB` vs `Reversal`, cùng `macro_timeframe`).
  - `price_z_score`: Tách 2 bản `lookback` riêng (`TrendPB` phanh chặn đu đỉnh vs `Reversal` cò súng đảo chiều; đồng bộ `strategy.rs:245` & `telemetry/cards.rs:78`).
  - `vol_z_score`: Chuẩn hóa dùng cho `Momentum`, `Absorption`, `RangeOsc` và thay thế `vol_sma(20)` cứng ở `Reversal`.
  - `bbands`: **Giữ nguyên dùng chung** cho `Absorption` (vào khi nén) và `RangeOsc` (rút lui khi nén) — cùng 1 bản chất vật lý (Mục 6.15).
- [x] `[H-V3-23]` **[HIGH] Sai Ownership Config — `ArbiterConfig` ôm nhầm 3 tham số của Tầng 1 `Gatekeeper`** (`src/config/arbiter.rs:12-31`): `chaos_veto_threshold`, `min_natr_friction_mult`, `chaos_hysteresis_delta` đang nằm ở `ArbiterConfig` khiến cấu hình Gatekeeper bị xé ở 3 struct.
- [x] `[H-V3-24]` **[HIGH] `VolMaParams` (`vol_sma`) bị khóa cứng `period = 20, 1m` (`0` DNA)** (`src/config/indicators.rs:162-191`, `src/scanners/reversal.rs:163-168`): Vừa kiểm tra `has_volume` + phạt mềm `vol_pen`, vừa làm cổng chặn cứng `climax_vol_threshold` ở `Reversal` (lệch pha với `vol_z_score`).
- [x] `[H-V3-25]` **[MEDIUM] Hardcode `Timeframe::T1m` & `.to_minutes()`** (`src/sensors/mod.rs:121,146`, `src/config/indicators.rs:171`, 5 scanners): Chuyển `price_z_score`, `vol_z_score`, `vol_ma` sang `Base Timeframe` động và đổi `.to_minutes()` sang `.to_seconds()` để tương thích dữ liệu `< 1m` và `>= 15m`.
- [x] `[H-V3-26]` **[MEDIUM] 5 chỗ vẫn đếm theo số nến cơ sở (`base_tf`) & Risk đọc chéo config Momentum** (`src/config/tactical.rs:133,187`, `src/config/gatekeeper.rs:47`, `src/config/risk.rs:160,181`, `src/risk/trailing.rs:273-295`): Đã xóa `momentum.stagnation_exit_bars`/`stagnation_min_r` (Cách Z1), Soft-Lock `freeze_bars` (PA T1), đổi `max_stagnant_hold_bars` ➔ `max_stagnant_hold_mins` (phút giao dịch thực).
- [x] `[H-V3-27]` **[MEDIUM] Hàm chuẩn hóa bất biến tập trung `enforce_invariants()`** (`src/strategy.rs:113,173`, `trading_bot/bot_engine/src/controller/asset_actor.rs:718-720`): Đồng bộ ép bất biến `Vi mô < Vĩ mô` & `KAMA short < long` cho cả GA lẫn Live/Paper *(ghi chú: `ferro_trade` đang được viết lại optimization riêng, chưa đụng vào `ferro_trade_derive`)*.
- [x] `[H-V3-28]` **[LOW] Dọn tàn dư chết (`Dead Config` & comment lệch)** (`src/config/risk.rs:24`, `src/config/tactical.rs:21-23,304-332`): Đã xóa sạch `risk_per_trade_pct` và `TacticalAnomalyParams` (phần comment `ferro_trade` giữ nguyên theo ranh giới không đụng `ferro_trade/`).

### Chủ đề 2: Nghiệp vụ `Gatekeeper` (`FlashCrash`, `Chaos`, `Eligibility`) — ĐÃ HOÀN TẤT
- [x] `[H-V3-07]` **`FlashCrash` trên OHLCV bất khả thi về lý thuyết thông tin (lợi bất cập hại)** (`src/gatekeeper/shock.rs`, `src/gatekeeper/mod.rs:125-127`, `src/config/mod.rs:36`): *(Đã chốt **PA T1 Soft-Lock**)* Comment out khối gọi `shock::check_shock_freeze(...)` (giữ nguyên guard `DataAnomaly`), bỏ `FlashCrashBreakerConfig` khỏi DNA (`#[dna(skip)]`, rút 2 gen thừa), **giữ lại vỏ** `GateVetoReason::FlashCrashFreeze`, `DefenseLedger`, `visual_report.rs` làm khung chờ khiên Live `Spread / Mark-Last` ở `trading_bot`; log `asset_actor.rs` báo `Shock: OFF`; tạm `#[ignore]` 11 tests `test_flash_crash_filter.rs`.
- [x] `[H-V3-08]` **`Chaos` duyệt O(N) tới 4096 nến/tick, tự mở khóa giữa cơn bão & `NaN` khi 50 nến phẳng** (`src/gatekeeper/chaos.rs:44-70`, `src/sensors/mod.rs:83-84`): *(Đã chốt)* Chuyển sang **`MicroChaos` Vi mô** (`ATR_short / ATR_long` + `ER` ngắn trên cùng khung Vi mô, chống chia 0 bằng sàn chi phí ma sát, 0 `SMA50`, 0 `sqrt`) + **Schmitt Trigger `O(1)`** (1 biến `bool`, không bao giờ tự mở khóa giữa bão).
- [x] `[H-V3-09]` **`eligibility.rs` cấm cứng `CLIMAX_REV` trong `Trending`** (`src/arbiter/eligibility.rs:15-18`) & trần `min_trending_adx = 45.0` cho phép GA tắt chết `TREND_PB`: *(Đã chốt)* Mở khóa `ClimaxReversal` trong `Trending` (đối lập hoàn toàn vùng không gian với `TrendPullback`, 0 chồng chéo) + hạ trần `min_trending_adx` hợp lý (`35.0`).
- [x] `[H-V3-10]` **Edge cases `Gatekeeper`** (`src/gatekeeper/floor.rs`, `src/gatekeeper/mod.rs`): *(Đã chốt)* Dùng dải `TIMEFRAMES_MACRO` cho `macro_timeframe` + quy đổi `NATR` Vĩ mô về đơn vị chuẩn thời gian (để `4h` không lỏng gấp 4x `15m`); chặn cứng `market_natr_pct <= 0.0` kể cả khi `fee == 0`; bổ sung kiểm tra `open` & tính nhất quán OHLC (`low <= open, close <= high`) ở `gatekeeper/mod.rs`.

### Chủ đề 3: Thiết kế lại `Trailing SL` & `Risk Management` — ĐÃ HOÀN TẤT
- [x] `[H-V3-11]` **Lệch pha `TrailingStop` vs `Gatekeeper` khi đang cầm lệnh** (`src/strategy.rs:195-204`, `src/risk/trailing.rs:180-182`): *(Đã chốt **Khối 1 = PA K3**)* Tách `ChaosTracker` `O(1)` (`1` biến `bool` trong `HeliosStrategyV3`, reset `false` trong `init()`, giữ trạng thái khi gặp 1 nến `NaN`) cập nhật realtime đầu `next()` cho `Gatekeeper`; `Gatekeeper` chỉ chạy khi chưa mở lệnh; ghi nhẹ `DefenseLedger` / `Heartbeat` khi `is_some()`; `Trailing SL` bỏ công tắc nhị phân `is_chaos` & cắt sợi dây buộc chung `chaos_veto_threshold`, chuyển sang đọc chỉ số mượt `chaos_index`.
- [x] `[H-V3-12]` **Vùng chết hòa vốn `+$0.02` & `Trailing SL` chia bậc 3 nấc cứng ngắc** (`src/risk/trailing.rs:79-113, 273-375`): *(Đã chốt **Bệnh #1 = 1B + P1 + P2**, **Bệnh #2 & #3 = Bỏ `tsl_atr tight/normal/loose`**, **Momentum Stagnation = Cách Z1**)*
  - Xóa hẳn 3 gen `tsl_atr_tight`, `tsl_atr_normal`, `tsl_atr_loose` và `enforce_tsl_hierarchy()`.
  - Giữ Hard SL dưới đáy hỗ trợ đến mốc BE (`trend_be_trigger_r` / `reversion_be_trigger_r`), ngay sau BE tăng mượt tỷ lệ giữ lãi liên tục lên `max_profit_lock_ratio` theo 2 tốc độ độc lập (`trend_lock_r` cho `TrendPB/Momentum/Absorption`, `reversion_lock_r` cho `RangeOsc/ClimaxReversal`) — xóa sổ Hố Đen `+$0.02`, không giới hạn mức lời.
  - Co giãn mượt khoảng thở theo `chaos_index * chaos_tighten_strength` (100% trực giao với `Gatekeeper`).
  - Xóa 2 gen đọc chéo `stagnation_exit_bars` & `stagnation_min_r` khỏi `TacticalMomentumParams` (**Cách Z1**), gộp về 1 cơ chế `Zombie` theo phút giao dịch thực `max_stagnant_hold_mins` (khi Zombie đang lãi siết mượt về `max_profit_lock_ratio`).
- [x] `[H-V3-13]` **Mở rộng dải min/max DNA trong `RiskStopParams`** (`src/config/risk.rs:113-166`): Rút từ 8 gen xuống **7 gen phi thứ nguyên** (`trend_be_trigger_r [0.25..2.50]`, `reversion_be_trigger_r [0.20..1.80]`, `trend_lock_r [1.50..10.00]`, `reversion_lock_r [0.40..3.00]`, `max_profit_lock_ratio [0.25..0.85]`, `chaos_tighten_strength [0.00..0.80]`, `max_stagnant_hold_mins [15..720]`).
- [x] `[H-V3-14]` **Thiếu phanh mặc định khi SL giãn rộng theo ATR** (`src/config/risk.rs:106`, `src/risk/sizing.rs:51-62`): *(Đã chốt **Khối 4 = PA S2 + Non-DNA**)* Đổi mặc định `max_margin_loss_ratio` từ `0.0` (TẮT) sang **`0.20`** (20% tiền cọc = 2% tổng ví cặp khi đánh 10% cọc; vẫn cho người dùng tùy chỉnh Non-DNA theo khẩu vị & chế độ Ghost Nuke tương lai).

### Chủ đề 4: Lỗi `Fitness` Ảo & Các Bug Code Thuần Túy (`helios` + `ferro_trade`) — ĐÃ HOÀN TẤT
- [x] `[H-V3-15]` **Bẫy Winrate ảo `+$0.02` trong `Fitness` của GA** (`trading_bot/bot_engine/src/optimizer/prospector_runner.rs:773-774`): *(Đã chốt **Cách F1**)* Bỏ hẳn `wr_bonus`, chấm điểm thuần `(ret / (dd + dd_smoothing)) * n_scale * freq_penalty` — đồng bộ 1:1 với `calculate_oos_quality_score` ở OOS và công bằng cho mọi phong cách Scalp–Day–Swing.
- [x] `[H-V3-16]` **Hardcode `Timeframe::T1m` & panic khi thiếu khung precompute** (`ferro_trade/src/backtest/context.rs:131-166`): *Đã được sửa triệt để trong lượt tối ưu `ferro_trade` mới nhất (`is_base_or_smaller` tự clamp về `base_tf` + `GlobalCache::get_or_resample` Lazy On-Demand Single-Flight).*
- [x] `[H-V3-17]` **Sai hệ số quy đổi `kama_equiv_atr` (~3.87x) trên nến gốc `15m`** (`src/scanners/trend_pb.rs:100-105`, `src/scanners/reversal.rs:102-105`): *Gộp xử lý sạch vào Plan Chủ đề 1 (`[H-V3-20]` thay bằng `sensors.kama_atr` đồng khung KAMA tại `init()`).*
- [x] `[H-V3-18]` **Biến chết `squeeze_intensity` (`sq`) kích hoạt `DataAnomaly` oan** (`src/gatekeeper/regime.rs:29-46`): *Gộp xử lý sạch vào Plan Chủ đề 1.*

## 🚀 TÍNH NĂNG MỚI (NEW FEATURES)

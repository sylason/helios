# 🗺️ LỘ TRÌNH PHẪU THUẬT & TODO TỔNG HỢP: KHẮC PHỤC TRIỆT ĐỂ 18 NÚT THẮT GỐC RỄ TOÀN HỆ THỐNG HELIOS
*(Master Forensic Remediation Roadmap & Checklist)*

> **Bối cảnh & Mục tiêu:**
> Sau cuộc kiểm toán pháp y toàn diện từng dòng code (`Line-by-Line Forensic Audit`) trên toàn bộ 8 modules của `helios` (`sensors`, `matrix`, `gatekeeper`, `arbiter`, `scanners`, `risk`, `config`, `strategy.rs`) và bộ điều phối tối ưu hóa `prospector_runner.rs`, chúng ta đã xác định được **đầy đủ 100% (18 lỗi gốc rễ chia làm 5 Cụm)** gây ra 4 triệu chứng thực chiến:
> 1. **Đói lệnh (Starvation):** Bị VETO sai thứ nguyên thời gian và khóa bậc thang MTF 93%–99% thời gian.
> 2. **Vào lệnh trễ pha (Late Entry):** Nhìn lùi `kama_slope` 10 nến MTF (2.5h–72h) và độ trễ phân loại `ADX/ER`.
> 3. **Cắn SL liên hoàn ngay khi vừa khớp (Consecutive Stop-outs):** Gọi `clamp_sl_price` trước `calculate_dynamic_size` kéo SL từ đáy cấu trúc (`1.2%`) lên vùng nhiễu 1m (`0.20%–0.30%`) nhưng lại đánh kịch trần `25%` Margin, cộng thêm nhồi lệnh cùng một nhịp nhúng.
> 4. **Lệnh thắng bị bóp nghẹt (Premature Exit):** Siết hàm mũ `powi(decay_cycles)` theo phút, khóa `Tiered Profit Ratchet` phớt lờ ATR và nhánh `is_volatile` chết 100% (`chaos_index[0..1] > 2.50`).
>
> **Nguyên tắc bất di bất dịch:** Toàn bộ 5 Cụm (18 Tasks) trong lộ trình này phải được ưu tiên xử lý dứt điểm **TRƯỚC KHI** quay lại làm tiếp `unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/ROADMAP.md`.

---

## 📚 Chỉ Mục Hồ Sơ Pháp Y Nền Tảng (Forensic Notes Reference)
- **[`00_master_root_cause_synthesis.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/00_master_root_cause_synthesis.md)**: Bản tổng hợp nối thẳng 4 triệu chứng lâm sàng về dòng code gây lỗi.
- **[`01_forensic_sensors_matrix_and_normalizer.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/01_forensic_sensors_matrix_and_normalizer.md)**: Kiểm toán Tầng Cảm biến, Ma trận Chế độ & Hàm chuẩn hóa.
- **[`02_forensic_gatekeeper_and_arbiter.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/02_forensic_gatekeeper_and_arbiter.md)**: Kiểm toán Tầng Gatekeeper & Trọng tài Arbiter.
- **[`03_forensic_scanners_and_entry_timing.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/03_forensic_scanners_and_entry_timing.md)**: Kiểm toán 5 Tactical Scanners & Điểm vào lệnh.
- **[`04_forensic_risk_and_strategy_lifecycle.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/04_forensic_risk_and_strategy_lifecycle.md)**: Kiểm toán Tầng Quản trị Rủi ro, Định cỡ & Vòng đời Chiến lược.
- **[`05_forensic_config_dna_and_ga_optimizer.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/05_forensic_config_dna_and_ga_optimizer.md)**: Kiểm toán Không gian DNA (139 chiều) & Động cơ GA Optimizer (`ProspectorRunner`).

---

## 🔥 CỤM P0.1: PHẪU THUẬT TẦNG ĐỊNH CỠ VỊ THẾ & KẸP STOP LOSS KHỞI TẠO (`Risk Sizing & Initial SL Clamp`)
*Mục tiêu: Chấm dứt ngay lập tức hiện tượng kéo SL từ dưới đáy cấu trúc lên nằm giữa vùng nhiễu 1m (`0.20%–0.30%` giá) và đánh Full 25% Margin.*

- [x] **`[TASK-FORENSIC-01]` Khôi phục đúng bản chất `Dynamic De-leverage` ($Risk Parity) & Sửa thứ tự `clamp_sl_price` vs `calculate_dynamic_size`**
  - **Tọa độ lỗi:**
    - [`src/strategy.rs:197-219`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197-L219)
    - [`src/risk/clamp.rs:59-102`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L59-L102)
    - [`src/risk/sizing.rs:34-46`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L34-L46)
    - [`src/config/risk.rs:21-24, 66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L21-L24)
  - **Hiện trạng gây bệnh:**
    1. `strategy.rs:197` gọi `clamp_sl_price` **TRƯỚC** `calculate_dynamic_size`, dùng `playbook_max_sl_roe` (`0.04..0.15` ROE $\equiv 0.20\%..0.75\%$ giá tại `20x`) ép cứng mọi SL cấu trúc (`raw_sl`) về sát giá Entry.
    2. Tại `clamp.rs:91`, `effective_min_pct = min_pct.min(effective_cap * 0.50)` cắt cụt sàn chống nhiễu `min_initial_sl_pct` xuống chỉ còn `0.10%..0.375%` giá!
    3. Tại `strategy.rs:211`, `calculate_dynamic_size` nhận vào `initial_sl` đã bị kẹp $\le 0.75\%$ và `risk_pct = percent_per_trade = 0.20`. Công thức `(0.20 / (sl_dist * 20)).min(0.25)` luôn trả về `0.25` (100% lệnh đều đánh Full 25% Margin với SL siêu hẹp!).
  - **Giải pháp phẫu thuật:**
    1. Tách bạch **Trần Thanh Lý Vật Lý Sàn (`safe_liq_dist` / `GLOBAL_HARD_MAX_ROE = 0.70`)** với **Ngân Sách Rủi Ro Chiến Thuật (`playbook_max_sl_roe`)**:
       - Mức SL đặt trên sàn (`initial_sl`) tôn trọng **đáy/đỉnh cấu trúc `raw_sl`** của Scanner (kẹp trong biên `[min_initial_sl_pct, safe_liq_dist]` để không bao giờ chạm giá thanh lý sàn và không bao giờ gần hơn sàn chống nhiễu `min_initial_sl_pct`).
       - Còn `playbook_max_sl_roe` kết hợp với `percent_per_trade` (`0.20`) đóng vai trò là **Ngân sách rủi ro thực tế trên tổng vốn ($\text{Target Equity Risk} = \text{percent\_per\_trade} \times \text{playbook\_max\_sl\_roe}$, ví dụ $0.20 \times 0.08 = 1.6\%$ Equity)** truyền vào `calculate_dynamic_size`!
       - Nhờ đó: Nếu cấu trúc thị trường đòi hỏi SL rộng `1.20%` giá (tương đương `24%` ROE ở 20x), `initial_sl` vẫn nằm an toàn dưới đáy cấu trúc `1.20%` (không bị cắn oan), trong khi khối lượng vị thế tự động giảm xuống $\frac{0.20 \times 0.08}{0.012 \times 20} = 6.67\%$ Margin (nếu chạm SL ở `-1.20%`, tài khoản vẫn chỉ mất đúng `1.6%` Equity!).
    2. Tại `clamp.rs:91`: Nâng trần bảo toàn sàn chống nhiễu lên `effective_cap * 0.80`.
  - **Test case kiểm chứng:** `test_dynamic_deleverage_preserves_structural_sl_and_risk_budget` và `test_clamp_sl_price_hard_max_roe_guard` trong `tests/risk/test_position_sizing.rs` PASS 100%. (56/56 risk tests pass).

- [x] **`[TASK-FORENSIC-02]` Khóa `#[dna(skip)]` cho `enable_re_entry_cooldown` & Kích hoạt vĩnh viễn Cầu dao Cooldown tại Bot Engine**
  - **Tọa độ lỗi:**
    - [`src/config/risk.rs:215`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L215)
    - [`tests/integration/test_strategy_lifecycle.rs:251`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/integration/test_strategy_lifecycle.rs#L251)
  - **Hiện trạng gây bệnh:**
    - `enable_re_entry_cooldown: bool` thiếu `#[dna(skip)]` nên bị macro `DnaMappableMacro` tự động biến thành 1 gen DNA ngẫu nhiên, khiến GA Optimizer ngẫu nhiên tắt ngầm Cooldown ở Live trong 50% số lần nạp DNA.
  - **Giải pháp phẫu thuật:**
    1. Gắn `#[dna(skip)]` vào `pub enable_re_entry_cooldown: bool` trong `src/config/risk.rs:215`, bảo đảm luôn bằng `true` (mặc định), biến nó thành Bất biến An toàn.
    2. Cập nhật `DNA_WIDTH` từ 141 về 140 chiều trong `test_strategy_lifecycle.rs:251`, loại bỏ 1 gen rác khỏi không gian tối ưu GA.
    3. Giữ nguyên trách nhiệm Cooldown độc quyền tại Bot Engine (`AssetActor`), không lặp lại lỗi 2 lần Cooldown trùng lặp.
  - **Test case kiểm chứng:** `test_dna_width_and_parameter_defs_integrity` (140 chiều) và toàn bộ 5 unit tests của Cooldown trong `AssetActor` PASS 100%.

---

## 🔥 CỤM P0.2: KHAI THÔNG DÒNG TÍN HIỆU — SỬA LỖI LỆCH THỨ NGUYÊN THỜI GIAN & KHÓA BẬC THANG MTF (`Gatekeeper, Arbiter & MTF Sensors`)
*Mục tiêu: Giải cứu 90%–99% các tín hiệu đúng bản chất đang bị VETO oan uổng hoặc bị trễ pha hàng giờ đồng hồ.*

- [x] **`[TASK-FORENSIC-03]` Chuẩn hóa `validate_ev_hurdle`: Loại bỏ Track 2 micro-ATR lệch thứ nguyên (`src/arbiter/ev_hurdle.rs:29-33`, `src/arbiter/mod.rs:75-81,220,263`)**
  - **Hiện trạng gây bệnh:** So sánh trực tiếp `current_atr_sl / current_price` (ATR của **1 cây nến 1m/3m/5m**) với `required_hurdle` (`~0.25%` của cả vòng đời lệnh kéo dài hàng chục/hàng trăm phút), chặn chết 80%–99% lệnh `TrendPB`, `Momentum`, `Absorption`, `Anomaly`.
  - **Giải pháp phẫu thuật (Đã kiểm định `/helios-audit` 16/16 PASS):** Sàn biến động kinh tế (`market_natr_pct`, `micro_natr_pct`) và tính hợp lệ của `atr_sl` đã do `Gatekeeper::floor` bảo chứng độc quyền ở tuyến trước. Do đó `validate_ev_hurdle` chỉ thẩm định Track 1 (`suggested_tp: Some(tp)` cho `RangeOscillator`/`ClimaxReversal`); các lệnh thả nổi TP (`suggested_tp: None`) trả `Ok(())` ngay và xóa bỏ tham số `current_atr_sl` thừa khỏi `ev_hurdle.rs` và `arbiter/mod.rs`.
  - **Test case kiểm chứng:** `test_ev_hurdle_dynamic_trend_passes_with_tight_micro_atr`, `test_ev_hurdle_pass_and_forex_multi_asset_compatibility`, toàn bộ `cargo test --test arbiter` (21/21 PASS) & `--test integration` (11/11 PASS).

- [x] **`[TASK-FORENSIC-04]` Tách `DissipationShock` ra khỏi cầu dao đóng băng toàn cục `freeze_bars` & Đồng bộ thứ nguyên ATR `1m` (`src/gatekeeper/shock.rs`)**
  - **Hiện trạng gây bệnh:** Một cây nến rút chân Volume cao (`span >= 1.5 ATR`, `vol_z >= 1.5`, `body_ratio <= 0.35`) là nến tín hiệu vào lệnh chuẩn của `Reversal`, `Absorption`, `RangeOsc`, nhưng bị `shock.rs` quy thành `DissipationShock` và kích hoạt `freeze_bars` đóng băng toàn bộ bot suốt 10–40 phút; đồng thời `span_1m` chia cho `atr_sl` khung mặc định `5m` bị sai lệch thứ nguyên $\sqrt{5}$.
  - **Giải pháp đã triển khai:** Chỉ kích hoạt đóng băng kéo dài `freeze_bars` đối với **`FlashCrashShock`** (`span_ratio >= atr_shock_threshold && vol_z >= vol_z_shock_threshold`) và **`LiquidityVacuum`** (`span_ratio >= vacuum_atr_threshold`, giữ nguyên kích hoạt không ràng buộc `vol_z`). Quy đổi `atr_1m_equiv = atr / sqrt(atr_timeframe.to_minutes().max(1))` trước khi tính `span_ratio = span / atr_1m_equiv`. Gỡ bỏ hoàn toàn logic `is_dissipation`, `GateVetoReason::DissipationShock`, và 2 gen thừa (`dissipation_span_threshold`, `dissipation_max_body_ratio`) đưa `DNA_WIDTH: 140 -> 138`.

- [x] **`[TASK-FORENSIC-05]` Thay thế `kama_slope` bằng Trục Lực Định Hướng Ròng `(DI+ - DI-) / 100.0` (`src/sensors/mod.rs`, `src/matrix/regime.rs`, `src/scanners/*.rs`, `src/config/tactical.rs`)**
  - **Hiện trạng gây bệnh:** `kama_slope` dùng `slope_period = ind.kama.short_period` trên MTF gây trễ pha kép, trộn KAMA/ATR sai thứ nguyên, `TrendPB` nén chồng `tanh(tanh(x))`, và mỗi scanner fallback khác nhau (`0.0` vs `compute_kama_slope_atr`).
  - **Giải pháp đã triển khai (Theo `/grill-me` + `/helios-debate` + `/helios-solve` + `/helios-audit` 16/16 PASS):**
    1. **Trục lực tuyến tính thuần khiết (`A1`):** Dùng trực tiếp `pdi` (`DI+`), `mdi` (`DI-`) từ `ctx.adx(...)` tạo `directional_force = ((pdi - mdi) / 100.0).clamp(-1.0, 1.0)` (`0.0` khi non-finite); ngừng gọi `ctx.kama_slope`, giữ `s.kama_mid = ctx.kama(...)` cho neo cấu trúc pha vĩ mô; xóa hoàn toàn `matrix.kama_slope_scale_atr` (`DNA_WIDTH: 138 -> 137`); giữ nguyên 1 lớp `sat_unbounded` ở `TrendPB`, không dùng `tanh` ở `Matrix`.
    2. **Chuẩn hóa danh pháp & Tương thích ngược (`A2`):** Đổi `kama_slope_atr` -> `directional_force` (qua helper `matrix.directional_force_or(i, sensors)`), `kama_slope_threshold` -> `min_directional_force`, `max_adverse_slope`/`max_adverse_kama_slope` -> `max_adverse_force`, kèm `#[serde(alias = "...")]` và `MatrixConfig {}` rỗng để nạp sạch JSON champion cũ.
    3. **Khóa khung & Neo pha (`A3`):** Giữ `adx.timeframe` trên tập `["5m", "15m", "1h", "4h"]` và giữ `is_continuation_flag` trong `TrendPB` kiểm tra `close >= kama_mid` / `close <= kama_mid`. Nới DNA `Momentum.max_adverse_force` lên `0.00..0.30` (mặc định `0.15`, clamp `0.35`), chuẩn hóa `TrendPB.min_directional_force` (`0.02..0.30`, mặc định `0.05`) và `Reversal.max_adverse_force` (`0.02..0.60`, mặc định `0.40`).
    4. **Vá lỗi trả nhầm `DM` thay `DI` ở `ferro_trade`:** `kand::adx` trả `(adx, smoothed_plus_dm, smoothed_minus_dm, smoothed_tr)`; `ferro_trade/src/indicators/calculate/bulk.rs::adx` đã được sửa để quy đổi in-place `100.0 * dm / smoothed_tr` (trả tuple 3 phần tử `(adx, plus_di, minus_di)` với `DI+ / DI- ∈ [0, 100]`, khớp $1:1$ `calculate::bulk::plus_di`/`minus_di` và giữ nguyên 2 gen `AdxParams`).
  - **Test case kiểm chứng:** `test_directional_force_linear_bounds_and_fallback`, `test_legacy_kama_slope_json_aliases_deserialize_cleanly`, `test_momentum_allows_breakout_after_mild_pullback_di_force`, `test_trend_pb_micro_5m_force_against_macro_kama_mid_does_not_bypass_squeeze`, `test_directional_force_invariant_across_asset_price_scales` (`helios`) + `test_adx_di_parity.rs` (`ferro_trade`).

- [ ] **`[TASK-FORENSIC-06]` Khai thông nghịch lý khóa chết `Gatekeeper::Breakout` vs `MomentumIgnition` (`src/gatekeeper/regime.rs:55` & `src/scanners/momentum_ignition.rs:62-66`)**
  - **Hiện trạng gây bệnh:** Gatekeeper đòi `squeeze <= 0.35 && adx >= 20.0`, trong khi `MomentumIgnition` đòi `prior_squeeze >= 0.40..0.90` và chỉ bắt duy nhất cây nến 1m đầu tiên vượt biên BB (`Rising Edge`).
  - **Giải pháp phẫu thuật:**
    1. Trong `momentum_ignition.rs`: Thay vì chỉ nhìn `squeeze[i-1]` (cách 1 phút trên mảng MTF bậc thang), kiểm tra trạng thái nén tích lũy trong cửa sổ lùi $W$ nến (`max_recent_squeeze` trong cửa sổ trước khi bung nén) và cho phép cửa sổ xác nhận bứt phá ngắn (2–3 nến) thay vì chết cứng ở 1 nến 1m duy nhất.
    2. Đồng bộ điều kiện nhận diện `Breakout` trong `gatekeeper/regime.rs` để khi giá vừa phá biên kèm xung lực (`adx >= min_breakout_adx` hoặc vận tốc mở rộng dải BB dương), chế độ `Breakout` được mở kịp thời ngay tại điểm nổ.

- [ ] **`[TASK-FORENSIC-07]` Sửa lỗi đạo hàm bậc thang MTF `i` vs `i-1` khóa chết 93%–99% thời gian trong `Absorption` (`src/scanners/absorption.rs:114-144`)**
  - **Hiện trạng gây bệnh:** Tính `kama_slope[i] - kama_slope[i-1] > 0.0` và `mfi[i] > mfi[i-1]` trên mảng MTF forward-fill xuống 1m ($\Delta = 0.0$ trong 14/15 phút hoặc 59/60 phút!).
  - **Giải pháp phẫu thuật:** Kết hợp cùng phương án thu hẹp `Absorption` về độc quyền `RangeBound` (Phương án 1 đã duyệt): Loại bỏ phép trừ bậc thang `i` vs `i-1` của `kama_slope` và `mfi` trên lưới 1m, hoặc so sánh với bước nhảy đúng bằng độ dài khung thời gian MTF (`step = tf_minutes`).

- [ ] **`[TASK-FORENSIC-08]` Chuẩn hóa `compute_calibrated_confidence`, sửa lệch biến `range.min_activation_score` và lọc `is_scanner_eligible_for_regime` trước khi quét (`src/arbiter/confidence.rs:26-52`, `src/arbiter/mod.rs:138-155`)**
  - **Giải pháp phẫu thuật:**
    1. Kiểm tra `is_scanner_eligible_for_regime(regime, scanner.id())` **TRƯỚC** khi gọi `scanner.scan()` để tiết kiệm CPU và không sinh VETO rác.
    2. Sửa `confidence.rs:48` đồng bộ với ngưỡng kích hoạt thực tế của `RangeOsc` và gỡ bỏ việc chặt cụt 50% điểm tự tin tại ngưỡng kích hoạt.

---

## 🔥 CỤM P0.3: PHẪU THUẬT TẦNG TRAILING STOP & QUẢN TRỊ LỆNH ĐANG MỞ (`src/risk/trailing.rs`)
*Mục tiêu: Khôi phục khả năng gồng lãi lớn ($3R - 8R$) để lệnh thắng dư sức gánh các lệnh thua nhỏ.*

- [ ] **`[TASK-FORENSIC-09]` Sửa nhánh chết 100% `is_volatile` trong `trailing.rs:67-69`**
  - **Hiện trạng gây bệnh:** So sánh `matrix.chaos_index[i]` (luôn thuộc `[0.0, 1.0]`) với `anomaly.z_score_threshold` (`2.50`), khiến `is_volatile` luôn bằng `false` 100% thời gian!
  - **Giải pháp phẫu thuật:** So sánh `current_chaos >= config.arbiter.chaos_veto_threshold * 0.75` (hoặc kiểm tra `sensors.price_z_score[i].abs() >= anomaly.z_score_threshold`) để kích hoạt đúng cơ chế nới rộng `atr_multiplier * 1.5` khi thị trường rung lắc mạnh.

- [ ] **`[TASK-FORENSIC-10]` Chống khóa lãi non tại `calculate_tiered_profit_floor_roe` & Hợp nhất cơ chế Break-Even theo ATR (`src/risk/trailing.rs:9-48, 224-285, 334-352`)**
  - **Hiện trạng gây bệnh:**
    1. 8 gen `be_atr_trigger_*` và `be_buffer_atr_*` được tính ở dòng 224–285 nhưng bị gán dấu gạch dưới `_` bỏ xó!
    2. `calculate_tiered_profit_floor_roe` đẩy SL lên khóa lãi ngay khi giá nhích `+0.25%` (`Tier 0 = 5% ROE` ở 20x) và `+0.40%` (`Tier 1 = 8% ROE`), chỉ chừa khoảng thở `0.12% - 0.15%` giá bất chấp ATR hiện tại rộng bao nhiêu $\implies$ Đá văng 90% lệnh thắng ngay chân sóng!
  - **Giải pháp phẫu thuật:**
    1. Chỉ kích hoạt nâng sàn bảo vệ lãi (`Break-Even / Tiered Ratchet`) khi mức di chuyển giá có lợi đã vượt qua **cả ngưỡng ROE tối thiểu LẪN ngưỡng biên độ biến động vật lý (`be_atr_trigger * current_atr`)**, và khoảng cách từ giá hiện tại tới mức SL khóa lãi không được hẹp hơn `tsl_buffer_floor_atr * current_atr` ở các Tier đầu!

- [ ] **`[TASK-FORENSIC-11]` Thuần hóa tốc độ siết hàm mũ `powi(decay_cycles)` & Cắt máu 4 phút `Impulse Stagnation Exit` (`src/risk/trailing.rs:130-131, 205-220, 305-313`)**
  - **Hiện trạng gây bệnh:**
    1. `time_countdown_bars` tính trên nến `1m` (`15..120` phút): Khi sóng Trend 1h/4h đi ngang tích lũy 45 phút (`decay_cycles = 3`), hệ số nhân ATR bị lũy thừa `0.6^3 = 0.216`, ép SL chạm sàn `0.40 ATR 1m` (`~0.05%` giá) và khóa cứng một chiều bởi `Monotonic Ratchet`!
    2. Lệnh `Momentum` sau 4 nến 1m (4 phút) chưa đạt `+2% ROE` bị đóng phẳng bằng Market Order chịu lỗ phí Taker 2 chiều.
  - **Giải pháp phẫu thuật:**
    1. Giảm tốc độ phân rã theo tuyến tính từng bậc nhẹ hoặc giới hạn sàn phân rã thời gian không thấp hơn `50%` hệ số ATR ban đầu khi xu hướng vĩ mô (`kama_slope`) vẫn đang ủng hộ chiều vị thế.
    2. Với `Impulse Stagnation Exit`: Thay vì đóng Market Order tự cắt máu sau 4 phút, chuyển thành thu hẹp SL về dưới đáy nến bứt phá hoặc tăng thời gian thẩm định đủ cho 1–2 cây nến 5m/15m hoàn tất nhịp retest.

---

## 🟠 CỤM P0.4: PHẪU THUẬT LOGIC NỘI TẠI CỦA 5 TACTICAL SCANNERS & NORMALIZER (`src/scanners/`, `src/sensors/normalizer.rs`)
*Mục tiêu: Triệt tiêu lỗi Tautology, xung đột các cổng `AND`, chọn lọc ngược R:R và trôi biên hộp.*

- [ ] **`[TASK-FORENSIC-12]` Thu hẹp `Absorption` về độc quyền `RangeBound` & Gỡ trần kẹp ngược `pct_b_close` (`src/arbiter/eligibility.rs`, `src/scanners/absorption.rs`)**
  - **Giải pháp phẫu thuật:** Thực thi kế hoạch đã duyệt tại [plan_absorption_scope_reduction.md](file:///C:/Users/PC/.gemini/antigravity/brain/f1034055-43b6-4972-9376-0a3d01f548b5/plan_absorption_scope_reduction.md) kết hợp bỏ kẹp trần `pct_b_close <= max_bound + spring_tol` khi nến rút chân hấp thụ mạnh.

- [ ] **`[TASK-FORENSIC-13]` Sửa lỗi Tautology `floor_held` / `ceiling_held` luôn bằng `true`, Neo SL 2 nến & Lọc chống cản tàu trong `reversal.rs` (`src/scanners/reversal.rs:109, 120, 141, 177-180`)**
  - **Hiện trạng gây bệnh:** Dòng 109 đã bắt buộc `clv >= min_clv`, nên dòng 120 `low_price >= prev_low || clv >= min_clv` luôn bằng `true` 100%, vô hiệu hóa hoàn toàn xác nhận 2 nến Wyckoff; đồng thời SL ở dòng 178 chỉ neo theo `low_price` của nến hiện tại thay vì `low_price.min(prev_low)`.
  - **Giải pháp phẫu thuật:**
    1. Sửa điều kiện giữ đáy/đỉnh 2 nến thực chất và neo SL theo cực trị của cả cụm nến (`low_price.min(prev_low) - buffer` cho Long, `high_price.max(prev_high) + buffer` cho Short).
    2. Khi tính R:R tới đường trung tâm `bb_mid`, kiểm tra độ dốc đang lao xuống của `bb_mid` để không bắt dao rơi khi `bb_mid` đang cắm đầu.

- [ ] **`[TASK-FORENSIC-14]` Gỡ xung đột nội tại giữa `stoch_k` và `wave_cmo` / `cmf_trend` trong `trend_pb.rs` (`src/scanners/trend_pb.rs:114-169`)**
  - **Hiện trạng gây bệnh:** Trong một nhịp hồi (pullback) đủ sâu để đưa `stoch_k` về vùng quá bán và kéo giá về sát `kama_mid`, chuỗi nến đỏ ngắn hạn tất yếu kéo `wave_cmo` và `cmf_trend` xuống âm, làm 2 cổng này tự VETO chính nhịp Pullback!
  - **Giải pháp phẫu thuật:** Chuyển `wave_cmo` và `cmf_trend` sang kiểm tra sự **phục hồi động lượng tại nến đảo chiều** ($\Delta \text{CMO} > 0$ hoặc $\text{CLV}$ xác nhận lực mua quay lại) và tính điểm tự tin cộng hưởng thay vì dùng ngưỡng cắt cứng triệt tiêu lẫn nhau với `stoch_k`.

- [ ] **`[TASK-FORENSIC-15]` Chống trôi biên hộp `Rolling Box Amnesia` trong `range_osc.rs` (`src/scanners/range_osc.rs:59-65, 114-156`)**
  - **Hiện trạng gây bệnh:** `box_lookback` tính trên nến `1m` (`10..150` phút, mặc định `40` phút) khiến hộp bị trượt theo đà rỉ máu và tự động reset `lower_touches` về `1`.
  - **Giải pháp phẫu thuật:** Đảm bảo cửa sổ xác định hộp cấu trúc đủ rộng hoặc kiểm tra độ phẳng của đường trục giữa hộp (`mid_box` / `kama_slope` gần `0`) trước khi công nhận biên hộp `RangeOsc`.

- [ ] **`[TASK-FORENSIC-16]` Sửa lỗi lệch khung thời gian trong `chaos_index` & Hàm chuẩn hóa `sat_proximity` / `sat_ratio_damped` (`src/matrix/regime.rs:73-99`, `src/sensors/normalizer.rs:30-64`)**
  - **Giải pháp phẫu thuật:**
    1. Đồng bộ khung thời gian trong phép tính `chaos_index` (`matrix/regime.rs:94`).
    2. Tinh chỉnh `sat_proximity` không để điểm sập thẳng về `0.0` ngay tại biên `dist == max_dist` (sau khi vừa pass cổng `dist <= max_dist`).

---

## 🟠 CỤM P0.5: LÀM SẠCH KHÔNG GIAN DNA & PHẪU THUẬT ĐỘNG CƠ GA OPTIMIZER (`src/config/`, `prospector_runner.rs`)
*Mục tiêu: Cắt bỏ 20 gen chết, vá Hố đen Warmup 5,760 nến ở OOS và ngăn chặn `Cold Start Fallback` nạp DNA rớt chuẩn vào chạy thật.*

- [ ] **`[TASK-FORENSIC-17]` Gắn `#[dna(skip)]` cho các Gen Chết / Mồ Côi & Dọn dẹp tính toán cảm biến thừa (`src/config/indicators.rs`, `src/config/risk.rs`, `src/sensors/mod.rs`, `src/matrix/regime.rs`)**
  - **Giải pháp phẫu thuật:**
    1. Gắn `#[dna(skip)]` cho các gen không sử dụng: `rsi_reversal` (2 gen), `vwma` (2 gen), `stoch_trend.d_period/d_ma_type/zone` (3 gen), `ttp_activation_roe`, `ttp_callback_atr`, `dynamic_tp_min_gain_pct` (3 gen), `default_sl_roe_cap` (1 gen), `enable_re_entry_cooldown` (1 gen) — cùng các gen `be_*` không còn dùng sau khi thống nhất tại `TASK-FORENSIC-10`.
    2. Bỏ tính toán dư thừa trong `sensors/mod.rs` (`rsi_reversal`, `stoch_range`, `vwma`, `bb_middle_slope_adj`) và `matrix/regime.rs` (`trend_strength`, `bb_width_norm`) để tăng tốc độ chạy GA Backtest thêm 15%–25%.

- [ ] **`[TASK-FORENSIC-18]` Vá Hố Đen Warmup `5,760` Nến ở OOS Validation, Kích hoạt `FitnessConfig` & Chặn `Cold Start Fallback` Tự Sát (`trading_bot/bot_engine/src/optimizer/prospector_runner.rs:51, 267-273, 457, 536-600`)**
  - **Hiện trạng gây bệnh:**
    1. In-Sample cho phép warmup tới `15,552` nến (khung `4h` hợp lệ), nhưng OOS chỉ cấp `WARMUP_SAFE_BARS = 5,760` nến $\implies$ Mọi Champion có chỉ báo `4h` với `period >= 25` bị `is_warmup_overflow = true` ở OOS, trả về `0 trades` và bị loại oan!
    2. Nhánh `Cold Start Fallback` (`dòng 536-573`) nạp thẳng Candidate #1 vừa rớt OOS vào chạy thật và lưu làm `Smart Seed`.
    3. Hàm `build_helios_objective(_cfg: &FitnessConfig)` bỏ quên hoàn toàn `_cfg`.
  - **Giải pháp phẫu thuật:**
    1. Tăng vùng đệm Warmup khi cắt lát OOS trong `prospector_runner.rs` (hoặc truyền `start_bar` chính xác từ mảng nến tổng) để các chỉ báo khung `4h` (`period <= 64`, cần tối đa `15,360` nến 1m) không bao giờ bị `is_warmup_overflow` ở OOS!
    2. Sửa `Cold Start Fallback`: Tuyệt đối không lưu DNA rớt chuẩn OOS vào DB làm `Smart Seed` hoặc phát sóng chạy thật nếu vi phạm cổng Do-No-Harm.
    3. Kết nối đúng các tham số của `FitnessConfig` vào `build_helios_objective`.

---

## 📊 BẢNG THEO DÕI TIẾN ĐỘ THỰC THI (EXECUTION TRACKER)

| Mã Task | Cụm | Mô Tả Ngắn | Trạng Thái | Commit Gợi Ý |
| :--- | :---: | :--- | :---: | :--- |
| **`TASK-FORENSIC-01`** | **P0.1** | Phẫu thuật thứ tự `clamp_sl_price` vs `calculate_dynamic_size` & Sàn chống nhiễu SL | ✅ **HOÀN THÀNH** | `fix(helios-risk): preserve structural sl and enable dynamic risk parity sizing` |
| **`TASK-FORENSIC-02`** | **P0.1** | Khóa `#[dna(skip)]` cho `enable_re_entry_cooldown` & Kích hoạt vĩnh viễn Cầu dao Cooldown | ✅ **HOÀN THÀNH** | `fix(helios-risk): skip dna on cooldown bool and enforce safety invariant` |
| **`TASK-FORENSIC-03`** | **P0.2** | Loại bỏ Track 2 micro-ATR lệch thứ nguyên khỏi `validate_ev_hurdle` | ✅ **HOÀN THÀNH** | `fix(helios-arbiter): remove micro-atr track 2 hurdle and clean up signature` |
| **`TASK-FORENSIC-04`** | **P0.2** | Tách `DissipationShock` khỏi cầu dao đóng băng `freeze_bars` & Đồng bộ ATR `1m` (`DNA_WIDTH = 138`) | ✅ **HOÀN THÀNH** | `fix(helios-gatekeeper): decouple dissipation candle and normalize 1m ATR shock` |
| **`TASK-FORENSIC-05`** | **P0.2** | Sửa `slope_period = 1` cho `kama_slope` & Bỏ `tanh` kép | ⬜ Chờ | `fix(helios-sensors): use 1-bar mtf delta for kama_slope` |
| **`TASK-FORENSIC-06`** | **P0.2** | Khai thông nghịch lý `Gatekeeper::Breakout` vs `MomentumIgnition` | ⬜ Chờ | `fix(helios-breakout): reconcile squeeze window between gatekeeper and momentum` |
| **`TASK-FORENSIC-07`** | **P0.2** | Gỡ khóa đạo hàm bậc thang MTF `i` vs `i-1` trong `Absorption` | ⬜ Chờ | `fix(helios-absorption): remove 1m step-function lock on mtf indicators` |
| **`TASK-FORENSIC-08`** | **P0.2** | Chuẩn hóa `compute_calibrated_confidence` & Lọc `eligibility` trước khi quét | ⬜ Chờ | `fix(helios-arbiter): pre-filter regime eligibility and unify confidence scale` |
| **`TASK-FORENSIC-09`** | **P0.3** | Sửa nhánh chết `is_volatile` (`chaos_index` vs `2.50`) trong `trailing.rs` | ⬜ Chờ | `fix(helios-trailing): compare chaos_index on normalized [0,1] scale` |
| **`TASK-FORENSIC-10`** | **P0.3** | Hợp nhất Break-Even ATR & Chống khóa lãi non tại `Tiered Profit Ratchet` | ⬜ Chờ | `fix(helios-trailing): require atr breathing room in tiered profit ratchet` |
| **`TASK-FORENSIC-11`** | **P0.3** | Thuần hóa tốc độ siết `powi(decay_cycles)` & `Impulse Stagnation Exit` | ⬜ Chờ | `fix(helios-trailing): soften time decay ratchet and impulse exit` |
| **`TASK-FORENSIC-12`** | **P0.4** | Thu hẹp `Absorption` về `RangeBound` & Gỡ kẹp trần `pct_b_close` | ⬜ Chờ | `refactor(helios-absorption): restrict to rangebound and relax upper spring cap` |
| **`TASK-FORENSIC-13`** | **P0.4** | Sửa lỗi Tautology `floor_held` & Neo SL 2 nến trong `reversal.rs` | ⬜ Chờ | `fix(helios-reversal): fix floor_held tautology and 2-bar structural sl` |
| **`TASK-FORENSIC-14`** | **P0.4** | Gỡ xung đột nội tại `stoch_k` vs `wave_cmo`/`cmf_trend` trong `trend_pb.rs` | ⬜ Chờ | `fix(helios-trend-pb): resolve pullback oscillator vs flow gate conflict` |
| **`TASK-FORENSIC-15`** | **P0.4** | Chống trôi biên hộp `Rolling Box Amnesia` trong `range_osc.rs` | ⬜ Chờ | `fix(helios-range-osc): stabilize structural box against drifting trends` |
| **`TASK-FORENSIC-16`** | **P0.4** | Đồng bộ khung thời gian `chaos_index` & Tinh chỉnh `sat_proximity` | ⬜ Chờ | `fix(helios-matrix): align chaos_index timeframe and boundary normalizer` |
| **`TASK-FORENSIC-17`** | **P0.5** | Gắn `#[dna(skip)]` cho Gen Chết & Dọn dẹp tính toán cảm biến thừa | ⬜ Chờ | `perf(helios-dna): prune dead dna genes and redundant sensor arrays` |
| **`TASK-FORENSIC-18`** | **P0.5** | Vá Hố Đen Warmup OOS `5,760` nến & Chặn `Cold Start Fallback` lỗi | ⬜ Chờ | `fix(bot-prospector): expand oos warmup buffer for 4h indicators` |

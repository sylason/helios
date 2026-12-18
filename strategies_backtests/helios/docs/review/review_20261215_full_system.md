# Báo Cáo Kiểm Toán Toàn Hệ Thống Helios V3 (`/helios-review`)

- **Ngày kiểm toán:** `2026-12-15`
- **Phương pháp:** **Code-as-Truth + Market-Physics + GEMINI.md Drift Check + 100% DNA & Hardcode Census + 8-Group Flaw Scan** xuyên suốt chuỗi `ferro_trade` → `helios` → `trading_bot/bot_engine`.
- **Nguyên tắc chống Overfit:** **100% không đọc log hay đồ thị**, chỉ soi trực tiếp mã nguồn hiện hành.

---

## 1. Tóm Tắt Phán Quyết Theo 5 Trục Định Hướng (`GEMINI.md`)

| Trục Định Hướng | Trạng Thái | Minh Chứng Mã Nguồn Thực Tế |
| :--- | :---: | :--- |
| **1. Universal & Anti-Asset-Fit** (Crypto + Forex + đa thanh khoản + đa đòn bẩy) | **CÓ DẤU HIỆU TRƯỢT** | - `MacroRegimeConfig.ema_slow_hours` (`config/gatekeeper.rs:22-24`) quy đổi giờ đồng hồ thành số nến `macro_tf` (`gatekeeper/gatekeeper.rs:102-119`), không có nhận thức gap phiên Forex cuối tuần (nhảy thẳng 48h khiến nến mới lệch nhịp) và khi `macro_tf = T4h`, `12.0h` tụt thành **3 nến** EMA quá giật.<br>- `RiskBaseParams.max_effective_leverage` vẫn kẹp cứng tại `risk/sizing.rs:68-70` (chưa tách rành rẽ chế độ Normal 20–50x, Forex Cross-Margin và Nuke max đòn bẩy sàn).<br>- `MomentumIgnitionScanner` gắn chết hằng số `[0.25, 0.35, 0.40]` và `0.35` (`scanners/momentum_ignition.rs:203, 212`). |
| **2. Anti-Candle-Counting & Time-Axis** | **VI PHẠM LUẬT (NHẸ / CỤC BỘ)** | - `sensors/mod.rs:116` hardcode `chop_macro` ở chu kỳ `14` nến thay vì DNA hoặc quy đổi trục thời gian.<br>- `MomentumIgnitionScanner` giữ được trục không cần đếm nến, nhưng `sensors/mod.rs:163-171` đang dùng chung 1 biến `mom_p` (đo theo số nến `mom_tf`) cho cả 4 indicator khác bản chất (`BBands`, `ATR`, `Donchian`, `VolZ`). |
| **3. Rolling MTF (Cấm `ffill` đóng băng & `.sqrt()`)** | **VI PHẠM LUẬT (NGHIÊM TRỌNG)** | - Dù `ferro_trade/src/backtest/context.rs:144-194` đã cung cấp `add_rolling_horizon_indicator_typed` & `add_rolling_horizon_multi_indicator_typed`, **`sensors/mod.rs:114-116, 164-171, 206` đang gọi toàn bộ MTF đóng băng `ffill`** (`ctx.ema`, `ctx.choppiness`, `ctx.bbands`, `ctx.atr`, `ctx.donchian_closed`, `ctx.log_z_score_volume`). Chỉ có `atr_sl` và `atr_signal` là gọi `ctx.atr_rolling` (`sensors/mod.rs:211-212`).<br>- `gatekeeper/shock.rs:33, 118` vẫn dùng công thức bị cấm `(atr_tf_secs / base_secs).sqrt()` và `SQRT_2`. |
| **4. DNA Budget & Anti-Hardcode** (Ranh giới Invariant vs DNA) | **VI PHẠM LUẬT** | - Hiện còn **17 gen DNA** (cộng thêm hơn 20 trường đang `#[dna(skip)]`), nhưng **trộn lẫn vai trò**: ép `atr_sl.timeframe` vào `T1h.max(base_tf)` trong `config/mod.rs:121` & `sensors/mod.rs:210` (mâu thuẫn thẳng doc comment ở `config/indicators.rs:7, 45`), hardcode `chop(14)`, `nbdev = 2.0`, trọng số Momentum `[0.25, 0.35, 0.40]`, ngưỡng `0.35` (`s_brk`), và `((ef-es)/es)*50.0` ở `matrix/mod.rs:77`. |
| **5. Zero-Overlap & 4-Layer Role Separation** | **VI PHẠM LUẬT (NGHIÊM TRỌNG)** | - **Lệch tầng Gatekeeper ↔ Scanners:** `gatekeeper/mod.rs:275-285` chỉ trả `Trending` hoặc `Neutral` — **`MarketRegime::RangeBound` bị xóa khỏi đường chạy thực tế**, dù `arbiter/eligibility.rs:23-27` và `RangeOsc`/`Absorption` được thiết kế riêng cho `RangeBound`.<br>- **Chồng chéo Eligibility vs Scanner:** `eligibility.rs:27` cho phép `MomentumIgnition` chạy trong `RangeBound`, nhưng `momentum_ignition.rs:64-65` tự chặn cứng mọi regime khác `Trending`.<br>- **Lệch đơn vị Risk:** `InitialSlResolver` (`arbiter/mod.rs:334-337`) dùng `bb_mom_atr` (`mom_tf`), còn `Trailing` (`risk/trailing.rs:401`) fallback sang `atr_sl` (`1h`). |

---

## 2. Bảng Kiểm Kê 100% DNA & Hardcodes (`DNA & Hardcode Census`)

### 2.1. Toàn Bộ 17 Gen DNA Đang Bật (`HeliosConfigV3::DNA_WIDTH = 17`)

Kiểm chứng trực tiếp tại `strategies_backtests/helios/src/config/{mod.rs, gatekeeper.rs, indicators.rs, tactical.rs, risk.rs}`:

| # | Struct.Field (`file:line`) | Kiểu & Dải Hiện Tại | Step | Phân Loại Chuẩn (`helios-review`) | Giải Trình Vật Lý / Thiết Kế |
| :-: | :--- | :--- | :-: | :--- | :--- |
| 1 | `indicators.macro_timeframe` (`indicators.rs:15-17`) | `Timeframe` `[15m, 30m, 1h, 2h, 4h]` | enum | **Hợp lý** | Trục vĩ mô đa khung để GA chọn nhịp tài sản/sàn khác nhau; nhưng bắt buộc phải đi kèm **Rolling Horizon** thay `ffill` ở `sensors/mod.rs`. |
| 2 | `indicators.bbands_momentum.period` (`indicators.rs:188-190`) | `usize` `[6 .. 60]` | `2.0` | **Không trực giao / Chồng chéo với gen khác** | Đang bị dùng chung cho **4 chỉ báo khác nhau** (`bb_mom`, `bb_mom_atr`, `dc_mom`, `vol_z_micro`) ở `sensors/mod.rs:162-206`. Bắt buộc tách rạch ròi khi thiết kế lại Tầng B (Momentum). |
| 3 | `indicators.bbands_momentum.timeframe` (`indicators.rs:194-196`) | `Timeframe` `[15m, 30m, 1h, 2h, 4h]` | enum | **Đang bị bóp dải / Loạn vai trò** | Biến thuộc nhóm **vi mô / xung lực** nhưng subset bị đặt thành `[15m..4h]` (trùng hệt dải `macro_timeframe`) và bị kẹp `<= macro_tf` ở `config/mod.rs:144-156`. Cần trả đúng dải micro nếu giữ vai trò chiến thuật dưới macro. |
| 4 | `indicators.atr_sl.period` (`indicators.rs:216-218`) | `usize` `[8 .. 60]` | `2.0` | **Không trực giao / Bị bóp khung** | Khung bị hardcode cưỡng bức về `T1h.max(base_tf)` (`config/mod.rs:121`), khiến GA chỉnh `period` nhưng không chỉnh được thước đo rủi ro theo chiến thuật nhanh/chậm. |
| 5 | `indicators.atr_signal.period` (`indicators.rs:228-230`) | `usize` `[8 .. 60]` | `2.0` | **Hợp lý (nếu dùng đúng)** | Dùng chuẩn hóa động học vi mô trên `base_tf`, nhưng hiện tại `MomentumIgnitionScanner` hầu như dùng `bb_mom_atr` thay vì `atr_signal` (chủ yếu còn phục vụ `RegCLV` cho các scanner đang tắt). |
| 6 | `indicators.natr.period` (`indicators.rs:264-266`) | `usize` `[8 .. 60]` | `2.0` | **Hợp lý (lệch cách tính)** | Dùng đo biến động chuẩn hóa `%` cho `MacroFlatline`, nhưng hiện tính bằng `ctx.natr(macro_tf, ...)` (`ffill` đóng băng) ở `sensors/mod.rs:120` thay vì Rolling. |
| 7 | `indicators.micro_chaos.period` (`indicators.rs:283-285`) | `usize` `[5 .. 20]` | `1.0` | **Đếm nến / Lệch trục thời gian** | Comment ở `indicators.rs:280` & `sensors/mod.rs:145` truyền `micro_chaos.period` vào `rolling_bars_for_minutes(...)` — **biến số đếm nến `5..20` bị hiểu thành `5..20 phút`** dù tên gọi là `period`, dẫn tới `mc_long_bars = mc_short_bars * 10` (`50..200 phút`). |
| 8 | `tactical_sniper.momentum.min_activation_score` (`tactical.rs:112-114`) | `f64` `[0.35 .. 0.80]` | `None` (Float) | **Hợp lý** | Cổng sàn chất lượng điểm tự tin Momentum (dùng `f64` thực liên tục, đúng chuẩn). |
| 9 | `tactical_sniper.momentum.squeeze_threshold` (`tactical.rs:117-119`) | `f64` `[0.15 .. 0.85]` | `None` (Float) | **Không trực giao / Dễ triệt tiêu** | Tính trên `bb_mom` (`mom_tf`) nhưng đo độ nén tương đối so với `bb_mom_atr` (`compute_squeeze_point`), hiện dùng để phạt mềm thay vì làm rõ vai trò chuyển pha nén → nổ. |
| 10 | `risk_management.stop_management.sl_buffer_atr` (`risk.rs:132-134`) | `f64` `[0.10 .. 2.00]` | `None` (Float) | **Không trực giao (lệch thước đo)** | Có dải hợp lý nhưng hiện nhân với `bb_mom_atr` (ở Initial SL) thay vì cùng hệ quy chiếu với `arm_atr` / `atr_sl` (`Trailing`). |
| 11 | `risk_management.stop_management.arm_atr` (`risk.rs:142-144`) | `f64` `[1.00 .. 3.50]` | `None` (Float) | **Không trực giao / Loạn đơn vị** | Đặt tên `arm_atr` nhưng `trailing.rs:280-297` thực chất so sánh theo `one_r` (`resolve_one_r_o1`), trong khi `InitialSlResolver` dùng `bb_mom_atr` còn `Trailing` fallback `atr_sl` (`1h`) -> thước đo không nhất quán. |
| 12 | `risk_management.stop_management.trail_ratio` (`risk.rs:148-150`) | `f64` `[0.35 .. 0.85]` | `None` (Float) | **Hợp lý (về ý niệm)** | Giữ khoảng thở kéo SL theo đỉnh lợi nhuận (`0.35..0.85`), nhưng hiệu quả phụ thuộc 100% vào độ sạch của `arm_atr` và `InitialSL` ở Tầng C. |
| 13 | `macro_regime.ema_fast_ratio` (`gatekeeper.rs:17-19`) | `f64` `[0.25 .. 0.60]` | `None` (Float) | **Đang bị bóp dải / Gắn với thiết kế EMA trễ** | Chỉ dùng cho `Dual-EMA` hiện tại; bản chất bị trói vào tỷ lệ trên `ema_slow_hours` chứ chưa phân tách được xu hướng sạch vs nhiễu. |
| 14 | `macro_regime.ema_slow_hours` (`gatekeeper.rs:22-24`) | `f64` `[12.0 .. 72.0]` | `None` (Float) | **Đang bị bóp dải & Lỗi quy đổi giờ FX** | Trực giác trục thời gian tốt, nhưng chuyển thành số nến trên `macro_tf` khiến khi `macro_tf = 4h` chỉ còn `3..18` nến, và trên Forex có gap cuối tuần thì `EMA theo bar` không tương ứng giờ giao dịch liên tục. |
| 15 | `macro_regime.max_trending_chop` (`gatekeeper.rs:28-30`) | `f64` `[42.0 .. 68.0]` | `None` (Float) | **Không trực giao / Thiếu vế RangeBound** | Chỉ dùng cắt `Trending` vs `Neutral` (`gatekeeper/mod.rs:275-285`), không định nghĩa vùng `RangeBound` (thiếu ngưỡng sàn/tách biên giữa Trending, RangeBound, và Neutral/Transition). |
| 16 | `macro_regime.chaos_veto_threshold` (`gatekeeper.rs:50-52`) | `f64` `[0.25 .. 0.95]` | `None` (Float) | **Đang gắn với sensor thô (`micro_chaos`)** | Độ nhạy chặn hỗn loạn vi mô bị trói vào `micro_chaos.period` hiểu nhầm phút (`5..20m`) và công thức `er_short/er_long` chưa kiểm chứng khả năng giữ cơ hội trên Forex/Altcoin. |
| 17 | `macro_regime.min_natr_friction_mult` (`gatekeeper.rs:57-59`) | `f64` `[1.00 .. 15.0]` | `None` (Float) | **Hợp lý (nhưng cần rà lại mẫu số FX)** | Bội số ma sát sàn giúp tự co giãn từ Crypto (`fee 0.04%`) sang Forex (`spread` siêu mỏng); nhưng trên Forex `fee ~ 0` + `spread` nhỏ có thể khiến vế `required_min_natr_pct` tiến rất thấp nếu không đồng bộ `live_spread_pct` cho backtest FX. |

### 2.2. Kiểm Kê Các Trường `#[dna(skip)]` & Non-DNA Quan Trọng

| Nhóm Cấu Hình (`file:line`) | Trạng Thái | Phân Loại | Ghi Chú Hiện Trạng |
| :--- | :--- | :--- | :--- |
| `MacroRegimeConfig.{min_trending_er, min_dir_force, trend_hysteresis_pct}` (`gatekeeper.rs:34-46`) | `#[dna(skip)]` | **Nên đánh giá lại khi tái thiết Tầng A** | `evaluate_bar` ở `gatekeeper/mod.rs:260-290` không dùng `min_trending_er`, `min_dir_force`, hay `trend_hysteresis_pct`; trong khi `Hysteresis` không nằm trong `evaluate_bar` khiến regime dễ nhấp nháy ở biên `max_trending_chop`. |
| `FlashCrashBreakerConfig.{shock_atr_threshold, freeze_bars}` (`gatekeeper.rs:123-136`, `config/mod.rs:84-86`) | `#[dna(skip)]` | **Nên xem xét tích hợp sạch vào Chaos/Defense** | Hardcode `threshold = 4.0`, `freeze_bars = 16` (`gatekeeper.rs:140-147`) và `shock.rs:33` vẫn dùng `.sqrt()`. |
| `IndicatorsConfig.{kama_trend, kama_reversal, trend, bbands, price_z_trend, price_z_reversal, vol_z_score}` (`indicators.rs:20-83`) | `#[dna(skip)]` | **Đang gây lãng phí CPU** | Tuy `#[dna(skip)]` khỏi vector DNA, **`sensors/mod.rs:125-207` vẫn tính toàn bộ chúng trong `init()`** trừ khi tắt tường minh! |
| `BbandsMomentumParams.nbdev` (`indicators.rs:191-193`) | `#[dna(skip)]` | **Hợp lý tạm thời** | Cố định `2.0` (`sensors/mod.rs:163`). Hợp lý nếu không dùng BBands để đo breakout hoặc giữ chuẩn độ lệch 2σ. |
| `AtrSlParams.timeframe` & `AtrSignalParams.timeframe` (`indicators.rs:219-233`) | `#[dna(skip)]` | **Vi phạm (Hardcode mâu thuẫn doc)** | `config/mod.rs:121` ép cứng `atr_sl.timeframe = base.max(T1h)`, trái với doc comment tại `indicators.rs:7, 45` ghi là `base_tf`. |
| `TacticalMomentumParams.{vol_z_threshold, max_breakout_extension_atr, min_flow_dir}` (`tactical.rs:107-129`) | `#[dna(skip)]` | **Cần quyết định dứt khoát trong Tầng B** | Hiện bị vô hiệu hóa để cô lập NoVolZ, trong khi điểm tự tin vẫn hardcode công thức `VolZ` nếu có volume (`scanners/momentum_ignition.rs:204-210`). |
| `TacticalSniperConfig.{pullback, range, reversal, absorption}` (`tactical.rs:13-28`) | `#[dna(skip)]` | **Đúng tiến độ cô lập** | Giữ tắt trong khi tái thiết Tầng A (Gatekeeper 3-Regime) → Tầng B (Momentum) → Tầng C (Risk), trước khi mở lại từng scanner. |
| `RiskStopParams.{max_stagnant_hold_mins, base_sl_atr}` (`risk.rs:159-169`) | `#[dna(skip)]` | **Nên mở lại / Sửa khi qua Tầng C** | `max_stagnant_hold_mins` là trục thời gian rời rạc đúng chuẩn `GEMINI.md`; `base_sl_atr` (`2.0`) đang làm fallback ngầm cho `resolve_one_r_o1`. |
| `RiskBaseParams` (16 trường ở `risk.rs:21-85`) | Non-DNA | **Đa phần Bất biến Kinh tế hợp lý, 3 điểm cần chỉnh** | `leverage`, `taker_fee_rate`, `slippage`, `live_spread_pct`, `exchange_min_sl_pct`, `mmr`, `min_order_usd`, `risk_per_trade_pct`, `max_margin_pct` thuộc Runtime/User/Sàn; nhưng `sl_floor_atr_mult`, `sl_ceiling_atr_mult`, `max_sl_price_pct` có sự **lệch giá trị mặc định** (`3.5` / `0.030`) vs docstring & fallback (`5.0` / `0.05`). |

### 2.3. Toàn Bộ Hardcodes Trọng Yếu Trong Luồng Thực Thi

| Vị Trí (`file:line`) | Giá Trị Hardcode | Phân Loại (`helios-review`) | Tác Động Hệ Thống |
| :--- | :--- | :--- | :--- |
| `sensors/mod.rs:116` | `ctx.choppiness(macro_tf, "chop_macro", 14)` | **Vi phạm: Nên đưa về DNA hoặc Rolling chuẩn hóa** | Khóa cứng chu kỳ 14 trên nến `macro_tf` (bỏ qua cơ hội thích nghi theo độ ồn từng loại tài sản Crypto/FX). |
| `sensors/mod.rs:210` & `config/mod.rs:121` | `Timeframe::T1h.max(base_tf)` | **Vi phạm: Tự bóp khung & gây lệch đơn vị** | Ép `atr_sl` luôn ở `1h` khi `base = 1m/5m/15m`, làm `Initial SL` (`bb_mom_atr`) và `Trailing` (`atr_sl`) chạy 2 thước đo khác nhau. |
| `matrix/mod.rs:77` | `(((ef - es) / es) * 50.0).tanh()` | **Vi phạm: Bẫy bão hòa số học & Asset-fit** | Nhân hệ số `* 50.0` lên biến động giá tương đối `(ef-es)/es`: với Altcoin biến động `2%`, `2%*50 = 1.0` (`tanh` bão hòa `0.76+`); với Forex EURUSD `0.2%`, `0.2%*50 = 0.1` (`tanh ~ 0.10`) -> **phá vỡ tính Universal giữa Crypto và Forex**. |
| `scanners/momentum_ignition.rs:203` | `sat_unbounded(break_dist / bb_mom_atr, 0.35)` | **Vi phạm: Số ma thuật nội bộ** | Độ bão hòa lực bứt phá cố định `0.35 ATR`. |
| `scanners/momentum_ignition.rs:206, 212` | `vz.max(0.0) + 0.5`, scale `1.5`, weights `[0.25, 0.35, 0.40]` | **Vi phạm: Chắp vá & Lệch công bằng Forex** | Khi có volume (Crypto) cộng `s_vol` tỷ trọng `40%` vào `raw_score`; khi không có volume (Forex) giữ `[0.45, 0.55]` trên `[s_exp, s_brk]`. |
| `scanners/momentum_ignition.rs:226` | `(1.0 + flow_dir).powi(2).max(0.25)` | **Vi phạm: Số ma thuật không qua DNA** | Phạt cứng tối đa còn `0.25` khi orderflow ngược chiều (chỉ tác dụng trên Crypto có TakerBuyVol, Forex `flow_dir = 0.0` giữ `1.0`). |
| `risk/sizing.rs:50` | `sl_dist_pct.max(1.5 * atr_dist_pct)` | **Cần thẩm định lại ở Tầng C** | Hệ số `1.5` gắn cứng với `atr_ref`, nhưng `atr_ref` đang trỏ vào `bb_mom_atr` ở `arbiter/mod.rs:334-337` (thay đổi theo `mom_tf`!). |
| `risk/initial_sl.rs:127, 133` vs `config/risk.rs:97-98` | Fallback `5.0` / `0.05` vs Default `3.5` / `0.030` | **Vi phạm: Sai lệch cấu hình** | Khi truyền số `NaN`/không hợp lệ thì nới trần SL rộng hơn mặc định cấu hình. |
| `arbiter/mod.rs:229-231` | `min_atr_pct = effective_friction * 2.0` | **Bất biến kinh tế hợp lý (cần kiểm tra mẫu số)** | Chắn đề xuất khi `ATR(1h) < 2x` ma sát sàn — cùng ý niệm sàn kinh tế nhưng nên giữ đồng nhất vai trò với `Gatekeeper::MacroFlatline` tránh chặn trùng hai nơi khác khung. |
| `strategy.rs:116` | `ActiveScanners::only(MomentumIgnition)` | **Trạng thái cô lập R&D hiện hành** | Cần tôn trọng khi thiết kế lại từng tầng, nhưng nhớ rằng `Gatekeeper` vẫn phải hoàn thiện đầy đủ 3 regime (`Trending`, `RangeBound`, `Neutral`) và test bật `RangeBound` độc lập. |

---

## 3. Phân Tích 8 Nhóm Bất Cập Code (Xếp Hạng `P0` → `P1` → `P2`)

### 🔴 Nhóm P0 — Lỗi Kiến Trúc Cốt Lõi (Phải Xử Lý Từ Gốc Ngay)

1. **`[P0-01]` Bỏ quên `Rolling Horizon` tại Tầng 1 Sensors (Vi phạm `GEMINI.md` Mục 6.8):**
   - `ferro_trade/src/backtest/context.rs:144-194` đã xây sẵn `add_rolling_horizon_indicator_typed`, nhưng `strategies_backtests/helios/src/sensors/mod.rs:114-120, 164-171, 206` vẫn dùng hàm MTF cũ (`ctx.ema`, `ctx.natr`, `ctx.choppiness`, `ctx.bbands`, `ctx.atr`, `ctx.donchian_closed`, `ctx.log_z_score_volume`).
   - Hệ quả vật lý: Chỉ báo đóng băng bậc thang suốt 15 phút – 4 giờ theo từng cây nến vĩ mô đóng, gây trễ phản ứng ở `Gatekeeper` và chỉ tạo tín hiệu đột biến ngay khoảnh khắc đóng nến `mom_tf`.
   - Lưu ý bổ sung từ `ferro_trade`: `choppiness` (`ferro_trade/src/indicators/calculate/bulk.rs:2183`) mới là hàm thuần tính trên 1 khung (`ctx.choppiness`), chưa có helper bọc `choppiness_rolling_horizon` tương tự `atr_rolling` (dù hoàn toàn gọi được qua `ctx.add_rolling_horizon_indicator_typed`).

2. **`[P0-02]` `Gatekeeper` mất hoàn toàn `MarketRegime::RangeBound` & thiếu `Hysteresis` thực tế:**
   - `gatekeeper/mod.rs:275-285` chỉ có đúng 2 nhánh đầu ra (`Trending` nếu `chop_m <= max_chop`, còn lại `Neutral`). `MarketRegime::RangeBound` không bao giờ được phát ra.
   - Đồng thời `trend_hysteresis_pct` bị `#[dna(skip)]` và không hề tham gia `evaluate_bar` (`gatekeeper/mod.rs:241-306`), khiến ở vùng ranh giới `chop_m ≈ max_chop`, trạng thái `Trending ↔ Neutral` dễ giật liên tục theo từng nến.

3. **`[P0-03]` Mâu thuẫn phân luồng `Eligibility` ↔ `MomentumIgnition` & Chồng chéo `Gatekeeper`:**
   - `arbiter/eligibility.rs:23-27` định nghĩa `MomentumIgnition` hợp lệ ở cả `Trending` và `RangeBound` (bứt phá thoát hộp/nén), nhưng `scanners/momentum_ignition.rs:64-65` lại tự viết `if gate_eval.regime != MarketRegime::Trending { return None; }`.
   - Đồng thời `Momentum` đang đòi `Squeeze + Breakout` trong khi `Gatekeeper` lại cắt bỏ vùng nén/đi ngang vào `Neutral`, tạo nghịch lý tự triệt tiêu cơ hội ngay lúc thị trường chuyển pha từ Nén sang Nổ.

4. **`[P0-04]` Đứt gãy quy đổi thời gian `ema_slow_hours` & `micro_chaos.period` cho thị trường đa phiên (Forex vs Crypto):**
   - `gatekeeper/gatekeeper.rs:102-119`: Quy đổi `ema_slow_hours` (`12..72h`) sang số nến trên `macro_tf`: (a) trên khung `4h`, `12h` chỉ còn **3 nến** EMA (quá nhạy/mất bản chất vĩ mô); (b) trên Forex nghỉ 48h cuối tuần hoặc chứng khoán nghỉ phiên đêm, `N giờ` không bằng `N giờ nến liên tục`, hoặc dữ liệu có khoảng trống làm `EMA` phản ứng sai.
   - `sensors/mod.rs:145`: `micro_chaos.period` (`5..20`) bị truyền thẳng vào `rolling_bars_for_minutes(...)` — biến tham số `period` thành **phút**, sai hẳn ngữ nghĩa tên trường và không đồng bộ khi chạy trên `base_tf = 5m` hay `15m`.

5. **`[P0-05]` Phân rã thước đo ATR (`bb_mom_atr` vs `atr_sl` vs `1R`) xuyên từ `Arbiter` sang `Risk`:**
   - `arbiter/mod.rs:334-337` lấy `proposal.atr_ref = Some(bb_mom_atr)` (trên khung `mom_tf` biến thiên `15m..4h`) đưa vào `InitialSlResolver` và `calculate_position_size_with_atr` (`RP_max(1R, 1.5*ATR)`).
   - Trong khi `config/mod.rs:121` & `sensors/mod.rs:210` cưỡng bức `atr_sl` luôn ở khung `T1h.max(base_tf)`, và `risk/trailing.rs:401` dùng `atr_sl` làm fallback cho `Trailing`. Việc tách đôi thước đo khiến `sl_buffer_atr`, `arm_atr`, và `RP_max(1R, 1.5*ATR)` nhảy thang đo mỗi khi GA đổi `bbands_momentum.timeframe`.

---

### 🟡 Nhóm P1 — Khiếm Khuyết Quan Trọng (Ảnh Hưởng Độ Chính Xác Universal & Tốc Độ GA)

6. **`[P1-01]` Ô nhiễm thước đo Universal Crypto ↔ Forex trong `Matrix` và `Chaos`:**
   - `matrix/mod.rs:77` dùng công thức `((ef - es) / es * 50.0).tanh()` — tỷ lệ `% giá` không chuẩn hóa theo `ATR/NATR`, khiến Crypto và Forex ra thang điểm khác nhau một trời một vực nếu bật lại 4 scanner phụ thuộc `directional_force`.
   - `gatekeeper/floor.rs:13-29`: `MacroFlatline` dựa vào `effective_friction * min_natr_friction_mult`. Khi `leverage/broker` là Forex (`taker_fee_rate ~ 0`), nếu `live_spread_pct` không được nạp chuẩn (hoặc bằng `0.0` trong dữ liệu lịch sử thô), `required_min_natr_pct -> 0`, làm vô hiệu hóa bộ lọc thị trường chết trên Forex.

7. **`[P1-02]` Lãng phí CPU trên các cảm biến của 4 scanner đang tắt (`sensors/mod.rs:125-207`):**
   - `Init` vẫn tính và cấp phát hàng loạt vector: `kama_trend`, `kama_reversal`, `bbands`, `z_score_trend`, `z_score_reversal`, `vol_sma` (và `matrix.squeeze_intensity`), dù `HeliosStrategyV3::new` (`strategy.rs:116`) đang khóa `ActiveScanners::only(MomentumIgnition)` và config gắn `#[dna(skip)]`. Điều này làm chậm `init()` và phình bộ nhớ cache trong mọi vòng GA.

8. **`[P1-03]` Xung đột DNA/Non-DNA & Hằng số ẩn trong `Momentum` + `ShockBreaker`:**
   - `scanners/momentum_ignition.rs` đang hardcode `mom_nbdev = 2.0`, `s_brk` scale `0.35`, `s_vol` (`+0.5`, `1.5`), weights `[0.25, 0.35, 0.40]`, orderflow floor `0.25`.
   - `gatekeeper/shock.rs:33, 118` dùng `.sqrt()` quy đổi `atr_tf_scale` và `SQRT_2`, trái nguyên tắc cấm `.sqrt()` của `GEMINI.md` Mục 6.8.

---

### 🟢 Nhóm P2 — Nợ Kỹ Thuật & Đồng Bộ Tài Liệu / Bảo Trì

9. **`[P2-01]` Sai lệch Docstring / Fallback vs Default ở `RiskBaseParams`:**
   - `config/risk.rs:78-84` ghi mặc định `5.0` và `0.05` (khớp fallback ở `risk/initial_sl.rs:127, 133`), nhưng `default_sl_ceiling_atr_mult()` (`risk.rs:97`) lại trả `3.5` và `default_max_sl_price_pct()` (`risk.rs:98`) trả `0.030`.
10. **`[P2-02]` Mã chết / Trùng chức năng ở `Gatekeeper` & `Config`:**
    - `gatekeeper/regime.rs` vẫn giữ hàm `classify_trending_or_neutral_with_state` song song với logic tự viết lại trong `gatekeeper/mod.rs:241-290`.
    - `config/risk.rs:68` (`max_effective_leverage`) vẫn kẹp chung luồng `sizing.rs:68-70` — cần tách rõ chế độ Normal (`20x..50x`, giới hạn bởi risk/margin) với định hướng `Forex Cross-Margin` / `Nuke` (`max leverage` của sàn) sau này.
11. **`[P2-03]` Liên thông `ProspectorRunner` (`bot_engine`) & `Helios`:**
    - `prospector_runner.rs:949-1034` (`calculate_universal_fitness`) đã tuân thủ tốt công thức liên tục phi tuyến không bóp tần suất ngày; tuy nhiên ở `bot_engine`, cần kiểm tra lại việc nạp `live_spread_pct` thực tế cho `Forex` khi cấu hình từ `suite_config.rs` để `MacroFlatline` và `EV Hurdle` phản ánh đúng chi phí spread.

---

## 4. Thứ Tự Gỡ Rối Từ Gốc & Lộ Trình Tái Thiết 3 Tầng

Để không lặp lại vết xe đổ vá víu cục bộ hay tối ưu mù bằng GA khi nền móng còn lệch, thứ tự xử lý bắt buộc đi từ **Đầu nguồn dữ liệu → Phân loại Trạng thái → Tín hiệu → Quản trị Rủi ro**:

```mermaid
flowchart LR
    F["0. Nền FerroTrade: Bổ sung/Chuẩn hóa Rolling Horizon cho Choppiness & SuperTrend (nếu chọn)"] --> A["1. TẦNG A: Gatekeeper 3-Regime Rolling + RangeBound + Chaos"]
    A --> B["2. TẦNG B: Momentum Scanner (Sạch & Đúng bản chất Breakout)"]
    B --> C["3. TẦNG C: Risk Manager (1 Thước đo ATR thống nhất, InitialSL, Trailing, Sizing)"]
    C --> D["4. Mở rộng dần các Scanner khác (TrendPB / Absorption / RangeOsc) & Kiểm định đa thị trường Crypto + Forex"]
```

1. **Bước Tiền Đề (Hạ tầng `ferro_trade` & `sensors`):**
   - Khôi phục **Rolling Horizon** (`add_rolling_horizon_*`) cho toàn bộ chỉ báo vĩ mô & vi mô của Tầng A/B, xóa sạch mọi phép quy đổi `.sqrt()`.
   - Bổ sung wrapper Rolling cho `Choppiness` (và `SuperTrend` nếu chọn dùng từ `kand::supertrend` trong `ferro_trade/src/indicators/calculate/bulk.rs:1510` sau kiểm chứng).
2. **Tầng A — Gatekeeper 3-Regime Rolling + `RangeBound` bật sẵn + `Chaos`:**
   - Trả lại đủ 3 trạng thái thực thụ: **`Trending` | `RangeBound` | `Neutral`** (có `Hysteresis` sạch chống nhấp nháy biên, phân tách dứt khoát thay vì gom tất cả vùng không trend vào `Neutral`).
   - Chuẩn hóa bộ đo không phụ thuộc độ lớn `% giá` (phi thứ nguyên theo biến động chuẩn hóa, an toàn cả Crypto 24/7 lẫn Forex có gap phiên cuối tuần).
   - Bật sẵn `ActiveRegimes::all()` (hoặc `Trending | RangeBound`) ngay từ bước test Gatekeeper để kiểm chứng khả năng phân loại đúng pha thị trường trước khi tinh chỉnh Scanner.
3. **Tầng B — Momentum (`MomentumIgnitionScanner`):**
   - Giải quyết dứt điểm mâu thuẫn `eligibility.rs` vs `momentum_ignition.rs` (bắt đầu pha bứt phá từ vùng nén/biên hộp hay chỉ đánh continuation trong `Trending`).
   - Tách `mom_p` khỏi việc dùng chung cho 4 indicator khác bản chất; bỏ các số ma thuật cứng ở điểm tự tin / phạt orderflow; bảo toàn sự công bằng giữa Crypto (có Volume/Orderflow) và Forex (`0-volume` / tick-volume).
4. **Tầng C — Risk (`InitialSL` + `Trailing` + `Sizing`):**
   - Thống nhất **1 thước đo ATR chuẩn** cho `sl_buffer`, `arm_atr`, `RP_max(1R, k*ATR)` và `Trailing`.
   - Rà soát lại logic `Breakeven` / `arm_atr` / `max_stagnant_hold_mins` và cấu trúc Risk sẵn sàng phân tách **Normal Leverage (20–50x)** vs **Forex Cross-Margin** vs **Nuke** tương lai.

> **Bước tiếp theo đề xuất:** Không đụng bất kỳ dòng code Rust nào ngay lúc này. Chốt xong các lỗi `P0` ở báo cáo trên rồi đi thẳng vào **Thảo luận Thiết kế Tầng A (`Gatekeeper 3-Regime Rolling + RangeBound + Chaos`)** kèm kiểm chứng nhanh trên dữ liệu thực tế đa tài sản (`ETH/ADA/WIF` + `EURUSD/GBPUSD/GBPJPY`).

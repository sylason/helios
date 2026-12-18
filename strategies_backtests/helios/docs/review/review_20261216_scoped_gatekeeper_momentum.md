# Báo Cáo Kiểm Toán Định Hướng Helios V3 — Phạm Vi Hẹp (`Gatekeeper + MomentumIgnition`)

- **Ngày kiểm toán:** `2026-12-16`
- **Phạm vi khóa chặt:** Chỉ kiểm toán **Tầng A (`Gatekeeper` bật đủ mọi trạng thái thị trường)** và **Tầng B duy nhất (`MomentumIgnitionScanner`)** cùng các điểm nối xuống `Arbiter/Risk` (`TrendPB`, `RangeOsc`, `Absorption`, `ClimaxReversal` giữ **`DISABLED`** theo [strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L116)).
- **Chuẩn đối chiếu:** **Code-as-Truth** tại codebase hiện hành + **Bằng chứng thực nghiệm đa thị trường `EXP 01..07`** (`5 Crypto` + `HistData FX` + `3 MT5 Forex 90D có tick_volume > 0`) + [GEMINI.md](file:///e:/Projects/Automations/trading_backtest/GEMINI.md).

---

## 1. Đánh Giá 5 Trục Định Hướng (`GEMINI.md` Strategic Drift Check)

| Trục Định Hướng | Trạng Thái | Minh Chứng Mã Nguồn & Thực Nghiệm (`EXP 01..07`) |
| :--- | :---: | :--- |
| **1. Universal (Crypto + MT5 Forex `tick_volume` + Gap 48h)** | **VI PHẠM / TRƯỢT** | - `ema_slow_hours` ([gatekeeper.rs:22-24](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L22-L24)) quy đổi giờ thành bar nên gãy ở `T4h` (`3` nến) và Gap 48h cuối tuần Forex (`exp_01`, `exp_02`).<br>- `EXP 05` & `EXP 07`: `NATR_2h` trung vị Forex (`0.135%..0.175%`) khác xa Crypto; `Momentum` đặt `SL = 1.5*ATR_1h` cho `MedMFE = 0.41R` trên Forex vs `0.71R` trên Crypto -> không kích hoạt được `BE@1R`.<br>- `Momentum` gắn chết `[0.25, 0.35, 0.40]` và `s_brk = 0.35` ([momentum_ignition.rs:203-212](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L203-L212)). |
| **2. Logic Hành Vi vs Bóp DNA (`GEMINI.md 6.2 & 6.15`)** | **CÓ DẤU HIỆU TRƯỢT** | - Lỗi hiện tại ở **logic hành vi** (`P0-03` khóa `MomIGN` vào `Trending`, `RangeBound = 0%`).<br>- Toàn bộ gen `f64` trong [gatekeeper.rs:17-59](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L17-L59), [tactical.rs:112-119](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L112-L119), [risk.rs:132-150](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L132-L150) đang dùng `step = None` (chưa cập nhật `step` có nghĩa theo chuẩn mới Mục `6.15`).<br>- `sensors/mod.rs:116` hardcode `chop_macro(14)`; `sensors/mod.rs:163` hardcode `mom_nbdev = 2.0` và dùng chung `mom_p` cho 4 indicator khác bản chất (`BB`, `ATR`, `Donchian`, `VolZ`). |
| **3. Rolling MTF, Chống Đếm Nến & Clean Data Lineage** | **VI PHẠM LUẬT (NGHIÊM TRỌNG)** | - [sensors/mod.rs:114-116, 164-175, 206](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L114-L175) vẫn dùng **`ffill` MTF** (`ctx.ema`, `ctx.choppiness`, `ctx.bbands`, `ctx.atr`, `ctx.donchian_closed`, `ctx.log_z_score_volume`) dù `ferro_trade` đã có `RollingHorizon`.<br>- [sensors/mod.rs:145](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L145) truyền `micro_chaos.period` (`5..20`) vào `rolling_bars_for_minutes(...)` -> biến chu kỳ nến thành phút.<br>- `gatekeeper/shock.rs:33, 118` còn phép vá `.sqrt()` bị cấm. |
| **4. Phân Quyền Tầng A ↔ Tầng B (`Zero Overlap` & `Signal Fluidity`)** | **VI PHẠM LUẬT (NGHIÊM TRỌNG)** | - `gatekeeper/mod.rs:275-285` **xóa sạch `RangeBound = 0%`**, chỉ trả `Trending` hoặc `Neutral`; `trend_hysteresis_pct`, `min_trending_er`, `min_dir_force` bị `#[dna(skip)]`.<br>- **`P0-03`:** [eligibility.rs:27](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L27) mở `MomentumIgnition` ở `RangeBound`, nhưng [momentum_ignition.rs:64-65](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L64-L65) chặn cứng `!= Trending` -> `EXP 06/07` chứng minh việc khóa vào `Trending` làm `MomIGN` **lỗ trên cả 2 thị trường (`-0.028R` Crypto, `-0.101R` MT5_FX `0/3`)**, trong khi mở thoát nền (`Range + Neutral`) lại **dương cả 2 thị trường (`+63.3R` ở `60m`, `6/8` assets dương)**! |
| **5. Cân Bằng Kỹ Nghệ & Quy Trình Nghiên Cứu** | **ĐÚNG HƯỚNG CÓ CẢNH BÁO** | - Giữ đóng băng 100% code Rust trong lúc kiểm chứng Python đã cứu ta khỏi nâng cấp nhầm `SuperTrend/Chop/Aroon/4-Regime` và phát hiện kịp lỗi trên Forex thật.<br>- **Cảnh báo trượt phạm vi ở `EXP 06/07`:** Đã vô tình kéo cả `TrendPB / RangeOsc / Absorption` vào thử ghép sớm (`PA_1_Plus_Escape`) thay vì giữ chặt phạm vi **chỉ Gatekeeper + MomentumIgnition**. Kết quả cho thấy 3 scanner đó tự âm nặng (`-24R..-77R`) và càng khẳng định **phải giữ tắt chúng để dồn toàn lực làm hoàn hảo Gatekeeper + Momentum trước**. |

---

## 2. Kiểm Kê Nhanh DNA Thuộc Phạm Vi (`Gatekeeper` + `Momentum` + `Risk` nối thẳng)

*(Trong tổng `17` gen đang bật của `HeliosConfigV3`, các gen ảnh hưởng trực tiếp đến luồng đang xét)*:
- **Nhóm `Gatekeeper` (`6` gen):** `macro_timeframe` (`OK`), `natr.period` (`OK nếu Rolling`), `micro_chaos.period` (`ĐẾM NẾN / NHẦM PHÚT`), `ema_fast_ratio` & `ema_slow_hours` & `max_trending_chop` (`GẮN VỚI THIẾT KẾ DEAD-END`), `chaos_veto_threshold` (`OK nếu làm rõ micro_chaos`), `min_natr_friction_mult` (`CẦN CHUẨN HÓA SPREAD FX`). *Chưa có `step` chuẩn Mục 6.15 cho các gen `f64`.*
- **Nhóm `MomentumIgnition` (`4` gen):** `bbands_momentum.timeframe` (`BỊ BÓP DẢI 15m..4h trùng macro`), `bbands_momentum.period` (`TRÙNG 4 INDICATOR`), `momentum.min_activation_score` (`STEP=None`), `momentum.squeeze_threshold` (`STEP=None`).
- **Nhóm `Risk` nối thẳng (`4` gen):** `atr_sl.period` (`BỊ ÉP KHUNG T1h`), `sl_buffer_atr`, `arm_atr`, `trail_ratio` (`LỆCH THƯỚC ATR`: InitialSL dùng `bb_mom_atr`, Trailing fallback `atr_sl 1h`).

---

## 3. Phán Quyết Ngõ Cụt Kiến Trúc (`FIXABLE` vs `DEAD-END -> /helios-ideate`)

### 🔴 1. `Gatekeeper` (`SingleEMA + Choppiness` / `C1_ADX_ER 120m`): **`DEAD-END -> REDESIGN VIA /helios-ideate`**
- **Bằng chứng không thể chối cãi (`Code + EXP 01..07`):**
  1. Code hiện tại tắt sạch `RangeBound`, thiếu Hysteresis, dùng `ffill` và quy đổi giờ lỗi trên Forex.
  2. Thử nghiệm đối chứng `EXP 01..05` đã bác bỏ `H0 (EMA+Chop)`, `SuperTrend+Chop`, `Squeeze+LinReg`, `Aroon`, `Hybrid`.
  3. Kể cả `C1_ADX_ER` thắng Crypto `75D` ở `exp_04` nhưng khi đo **thuần cấu trúc (0-Trigger)** ở `exp_06 Phần 1` trên cả Crypto + MT5 Forex: nhãn `Trending` và `RangeBound` của `C1` đều ra **`Fwd_VR ≈ 0.63..0.72` và `Fwd_ER ≈ 0.18..0.21` giống hệt nhau**! Nghĩa là cách cắt ngưỡng `ADX+ER` đơn thuần ở `120m` **chưa phân tích đúng bản chất các trạng thái thị trường** -> **KHÔNG thể chỉ vá ngưỡng**, cần `/helios-ideate` thiết kế lại cách nhận diện mọi trạng thái thị trường (`Trending`, `RangeBound`, `Neutral`, `Chaos`, `Flatline`).

### 🟡 2. `MomentumIgnitionScanner` + Cầu Nối `Arbiter/Risk`: **`CORE HỢP LÝ, CẦN TÁI THIẾT BỘ LỌC BẮT DAO RƠI & FAST-LOSS`**
- **Bằng chứng (`EXP 06 & 07`):**
  - Khi bỏ khóa `Trending` (`PA_1_MomEscapeOnly`), **`Momentum` dương trên cả 3 khung (`+63.3R` ở `60m` `6/8` assets dương cả Crypto lẫn MT5 Forex)**.
  - **Nhưng vẫn còn lỗ hổng lớn gây bào mòn:** **`31.4%` (`Crypto`) đến `42.1%` (`MT5_FX`) lệnh là `Fast-Loss` (`MFE < 0.4R`)**, và nửa sau `S2` yếu hơn `S1` (`S1: 6/8` vs `S2: 1..3/8`). `EXP 07 Phần 3` chứng minh chỉ số hiện tại (`ADX, ER, DirF, SqzMomPrev, VolZ`) giữa `WIN` và `FAST_LOSS` **trùng khít nhau** — cho thấy ta chưa đo được **nguyên nhân thực sự** khiến `Momentum` vào lệnh kém (đâm tường kháng cự khung lớn, bắt dao rơi / đuổi sóng quá dãn, phiên thanh khoản giả, hay nhiễu đóng nến `mom_tf`).

### 🚫 3. `TrendPB`, `RangeOsc`, `Absorption`, `ClimaxReversal`: **GIỮ `DISABLED` ĐÚNG PHẠM VI**
- Không mở lại và không nghiên cứu mở rộng sang 4 scanner này cho tới khi **Gatekeeper + MomentumIgnition** hoàn thiện, dương ổn định đa thị trường và sạch lỗi `P0`.

---

## 4. Lộ Trình Hành Động Tập Trung Ngay (Quay Lại Đúng Trọng Tâm)

1. **Bước A (Chẩn đoán bằng Số Liệu + Đồ Thị Trực Quan cho CHỈ `Gatekeeper + MomentumIgnition` — `EXP 08`):**
   - Tắt 100% `TrendPB / RangeOsc / Absorption`.
   - Khám nghiệm sâu **100% các lệnh `MomIGN` (`WIN` vs `FAST_LOSS` vs `EROS_LOSS` vs `Bắt dao rơi / Phá giả`)** trên Crypto + MT5 Forex (`tick_volume` + `spread`) **KÈM ĐỒ THỊ TRỰC QUAN** (biểu đồ phân bố điều kiện vào lệnh, biểu đồ hành trình MFE/MAE theo thời gian, và chart mẫu các cụm lệnh `Fast-Loss` điển hình trên giá + chỉ báo Gatekeeper) để cả bạn và tôi **nhìn thấy tận mắt** Gatekeeper sai chỗ nào và `Momentum` vào kém vì những tình huống vật lý nào!
2. **Bước B (`/helios-ideate` -> `/helios-lab` -> `/helios-debate`):**
   - Dùng bằng chứng số liệu + đồ thị từ Bước A để sáng tạo lại **cách Gatekeeper phân tích đúng mọi trạng thái thị trường** (bật `RangeBound`) + **cơ chế lọc vào lệnh sạch cho `MomentumIgnition`** (không vá víu, không hardcode, tuân thủ 100% Rolling & Universal).
3. **Bước C:** Chỉ chuyển sang `/helios-audit -> /plan -> code Rust` sau khi Bước B đạt Confirming Trial vững chắc trên cả Crypto và MT5 Forex.

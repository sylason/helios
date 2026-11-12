# 🔬 BÁO CÁO TỔNG HỢP PHÁP Y TOÀN HỆ THỐNG (MASTER ROOT-CAUSE FORENSICS SYNTHESIS)
## Giải Mã Tại Sao Helios "Ít Lệnh, Vào Lệnh Trễ, Thua Liên Tiếp Và Lệnh Thắng Không Gánh Nổi Lệnh Thua"

> **Thư mục báo cáo chi tiết của 5 Sub-Agents:** `strategies_backtests/helios/docs/00_notes/root_cause_forensics/`
> 1. **[`01_forensic_sensors_matrix_and_normalizer.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/01_forensic_sensors_matrix_and_normalizer.md)** *(Sensors, Matrix & Normalizer)*
> 2. **[`02_forensic_gatekeeper_and_arbiter.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/02_forensic_gatekeeper_and_arbiter.md)** *(Gatekeeper & Arbiter)*
> 3. **[`03_forensic_scanners_and_entry_timing.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/03_forensic_scanners_and_entry_timing.md)** *(5 Tactical Scanners & Entry Timing)*
> 4. **[`04_forensic_risk_and_strategy_lifecycle.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/04_forensic_risk_and_strategy_lifecycle.md)** *(Risk Management & Strategy Lifecycle)*
> 5. **[`05_forensic_config_dna_and_ga_optimizer.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/05_forensic_config_dna_and_ga_optimizer.md)** *(Config, DNA Space & GA Optimizer)*

---

## 🎯 1. BỨC TRANH TOÀN CỤC: TẠI SAO CÁC SCANNER "ĐÚNG LÝ THUYẾT" NHƯNG CHẠY THỰC TẾ LẠI THUA LỖ?

Khi nhìn riêng từng Scanner trên lý thuyết, mỗi Scanner đều mô phỏng đúng các hành vi thị trường (Pullback, Breakout, Spring/UTAD, Climax Reversal, Absorption). **NHƯNG** khi ghép toàn bộ 6 tầng (`Sensors` $\to$ `Matrix` $\to$ `Gatekeeper` $\to$ `Arbiter` $\to$ `Scanners` $\to$ `Risk` $\to$ `GA Optimizer`) lại với nhau trên lưới thời gian `1m`, **có 10 lỗi xung đột hệ thống (Systemic Bugs) đang âm thầm phá hủy hoàn toàn Kỳ vọng toán học ($EV$)**.

Dưới đây là lời giải đáp trực diện, nối thẳng từ **4 triệu chứng thực tế bạn gặp phải** về **đúng dòng code gây bệnh**:

---

## 🔍 2. GIẢI MÃ 4 TRIỆU CHỨNG LÂM SÀNG BẰNG BẰNG CHỨNG CODE

### Triệu Chứng 1: Tại Sao "Trades Thì Cực Ít" (Đói Lệnh / Starvation)?
Có **4 nút thắt toán học** đang chặn đứng $90\% - 99\%$ các cơ hội hợp lệ trước khi lệnh kịp mở:

1. **Lỗi Lệch Thứ Nguyên Thời Gian Tại `validate_ev_hurdle` Track 2 ([`src/arbiter/ev_hurdle.rs:81-103`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/ev_hurdle.rs#L81-L103)):**
   * Với mọi chiến lược xu hướng không đặt TP cố định (`TrendPB`, `Momentum`, `Absorption`), Arbiter bắt buộc:
     $$\frac{\text{current\_atr\_sl}}{\text{current\_price}} \ge (2 \times \text{fee} + \text{slippage}) \times \text{hurdle\_ratio} \approx 0.25\%$$
   * **Sự thật trong code:** `current_atr_sl` là `sensors.atr_sl` tính trên khung vi mô **`1m, 3m, 5m`** ([`config/indicators.rs:277`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L277))! Đòi hỏi biên độ trung bình của **1 cây nến 1 phút** phải $\ge 0.25\%$ giá (tương đương BTC phải nhảy $\$225$ mỗi phút, hay biến động ngày $\sim 9.5\%$!) $\implies$ **Chặn đứng 80%–99% tín hiệu của `TrendPB`, `Momentum`, `Absorption`** trong điều kiện thị trường bình thường!
2. **Lỗi Đạo Hàm Bậc Thang MTF Khóa Chết 93%–99% Thời Gian Của `Absorption` ([`src/scanners/absorption.rs:114-144`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L114-L144)):**
   * `Absorption` bắt buộc `kama_deceleration = kama_slope[i] - kama_slope[i-1] > 0.0` VÀ `curr_mfi[i] > prev_mfi[i-1]`.
   * Vì `kama_slope` và `mfi` là chỉ báo MTF (`15m, 1h, 4h`) được forward-fill bậc thang xuống từng phút `1m`, nên ở **14/15 phút** (khung 15m) hoặc **59/60 phút** (khung 1h), giá trị tại `i` và `i-1` **bằng nhau tuyệt đối** ($\Delta \equiv 0.0$)! Tức là `Absorption` bị **tự động tắt cầu dao trong 93.3% đến 99.6% số phút trên thị trường**!
3. **Cầu Dao `DissipationShock` Tự Đóng Băng Hệ Thống Khi Có Nến Rút Chân ([`src/gatekeeper/shock.rs:21-49`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs#L21-L49)):**
   * Khi xuất hiện một cây nến rút chân có Volume (`span >= 1.0..2.5 ATR`, `vol_z >= 1.5`, `body_ratio <= 0.45`) — vốn chính là **cây nến tín hiệu vào lệnh chuẩn mực** của `Reversal`, `Absorption`, `RangeOsc` — thì `shock.rs` lại coi đó là `DissipationShock` và **đóng băng toàn bộ hệ thống suốt `freeze_bars` (10 đến 40 phút tiếp theo)**!
4. **Nghịch Lý Tự Khóa Giữa `Gatekeeper::Breakout` Và `MomentumIgnition` ([`src/gatekeeper/regime.rs:55`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L55) vs [`src/scanners/momentum_ignition.rs:62-66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L62-L66)):**
   * Gatekeeper chỉ bật `Breakout` khi `squeeze[i] <= 0.35`, nhưng `Momentum` lại đòi `squeeze[i-1] >= 0.40..0.90` và chỉ bắt duy nhất cây nến giao cắt đầu tiên (`Rising Edge`). Hai điều kiện này loại trừ lẫn nhau trên mảng MTF forward-fill!

---

### Triệu Chứng 2: Tại Sao "Vào Lệnh Kém / Trễ Pha" (Mua Đúng Đỉnh, Bán Đúng Đáy)?
1. **Độ Trễ Phân Loại Chế Độ Của `ADX` & `ER` (`Regime Misclassification Lag` tại [`src/gatekeeper/regime.rs:47-59`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L47-L59)):**
   * `ADX` (làm mượt RMA 2 lần trên khung MTF `15m..4h`) và `ER` cần hàng giờ đồng hồ sau khi sóng khởi chạy mới bò qua ngưỡng `adx >= 25.0` và `er >= 0.35`.
   * **Nửa đầu con sóng Trend:** Gatekeeper vẫn dán nhãn là **`RangeBound`**!
   * **Cuối con sóng Trend (Khi giá đã chạy hết biên độ):** `ADX` mới vượt `25.0` để bật **`Trending`** $\implies$ Lúc này `TrendPB` và `Momentum` mới được mở khóa để nhảy vào **mua ngay đỉnh phân phối**!
2. **Lỗi Nhìn Lùi Quá Khứ Quá Xa Của `kama_slope` ([`src/sensors/mod.rs:67-72`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L67-L72)):**
   * Khi gọi `ctx.kama_slope(tf, period, fast, slow, slope_period)`, tham số `slope_period` đang bị truyền nhầm bằng `ind.kama.short_period` (`2..18` nến MTF, mặc định `10` nến = **2.5 giờ đến 40 giờ trước**!) thay vì `1..2` nến!
   * Hệ quả: Khi thị trường đã gãy xu hướng và sập suốt nhiều giờ, `KAMA[i] - KAMA[i - 10_bars_MTF]` vẫn mang dấu dương (+) vì so với giá của ngày hôm qua $\implies$ Hệ thống vẫn tưởng đang Uptrend và tiếp tục mở Long bắt dao rơi!
3. **Chồng Chéo 11–14 Cổng `AND` & Chọn Lọc Ngược R:R (`Confirmation Tax` tại [`src/scanners/`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/)):**
   * Đòi hỏi `CLV` cao (đóng cửa sát đỉnh nến) + 12 điều kiện đồng thuận nhưng lại neo SL ở đáy nến và kiểm tra `R:R` tới TP cố định $\implies$ Những cây nến đảo chiều/bứt phá mạnh thật sự (biên độ nến lớn) bị VETO vì `close - sl` rộng, chỉ còn những cây nến nhiễu biên độ nhỏ lọt qua cổng R:R!

---

### Triệu Chứng 3: Tại Sao "Nhiều Lệnh Lỗ Liên Tiếp" (Consecutive Stop-Outs)?
Đây là **phát hiện chấn động nhất** từ Sub-Agent 4 và Sub-Agent 2:

1. **Thảm Họa Gọi `clamp_sl_price` TRƯỚC `calculate_dynamic_size` ([`src/strategy.rs:197-219`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197-L219)):**
   * Theo thiết kế `Dynamic De-leverage`, khi Scanner đặt SL dưới đáy cấu trúc (ví dụ cách Entry `1.20%` giá), nếu vượt trần `max_initial_sl_pct` (`4%..15%` ROE tại `20x` $\equiv \mathbf{0.20\%..0.75\%}$ **giá**), RiskManager phải giữ nguyên vị trí SL cấu trúc đó và giảm khối lượng lệnh xuống để số tiền lỗ không đổi.
   * **NHƯNG tại [`src/strategy.rs:197-211`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197-L211):** Code lại gọi `clamp_sl_price` **TRƯỚC**, ép cứng mức SL từ đáy cấu trúc (`1.20%`) kéo tuột lên sát nút giá vào lệnh (`0.20%..0.30%` giá)!
   * Sau đó mới truyền cái SL đã bị cắt cụt (`0.30%`) vào `calculate_dynamic_size` ([`src/risk/sizing.rs:40`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L40)):
     $$\text{Margin\_Fraction} = \min\left(0.25,\ \frac{\text{risk\_pct } (0.20)}{\text{sl\_dist\_pct } (\le 0.0075) \times 20}\right) = \min(0.25,\ \ge 1.33) \equiv \mathbf{0.25\ (100\%\text{ trường hợp!})}$$
   * **Hậu quả khủng khiếp:**
     * **(a)** `calculate_dynamic_size` bị **vô hiệu hóa 100%** — mọi lệnh đều đánh kịch trần `25%` Margin!
     * **(b)** Mức Stop Loss thực tế bị kéo từ dưới đáy cấu trúc lên nằm **lơ lửng ngay giữa vùng nhiễu 1 phút (`0.20%..0.30%` giá)**! Lệnh vừa khớp xong chỉ cần giá rung nhẹ 1–2 nến là **cắn SL ngay lập tức**!
2. **Nhồi Lệnh Thua Liên Hoàn Cùng Một Nhịp Nhúng Do Thiếu `Same-Side Price Guard` & `Cooldown` ([`src/strategy.rs:160`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L160)):**
   * Khi lệnh Long ở $\$100.0$ vừa bị cắn cái SL "cắt cụt" ở $\$99.70$ (`-0.30%`), giá thực tế vẫn đang nằm trên đáy cấu trúc thật ($\$98.80$) và các chỉ báo MTF 15m/1h vẫn giữ nguyên giá trị kích hoạt.
   * Vì `strategy.rs` không có Cooldown và không có `Same-Side Price Guard` (còn biến `enable_re_entry_cooldown` trong [`config/risk.rs:215`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L215) lại bị macro biến thành gen `bool` ngẫu nhiên làm 50% DNA tắt luôn Cooldown ở Live!), bot **lập tức mở tiếp lệnh Long thứ 2, thứ 3, thứ 4** trên cùng một nhịp nhúng đó $\implies$ **Chuỗi 3–5 lệnh lỗ Full Size liên tiếp!**
3. **Đánh Ngược Sóng Đầu Trend Do Trễ Pha `RangeBound` ([`src/gatekeeper/regime.rs:47`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L47)):**
   * Khi thị trường bắt đầu vào sóng tăng/giảm mới nhưng `ADX` chưa kịp lên 25, Gatekeeper báo `RangeBound` $\implies$ `RangeOsc`, `Reversal`, `Absorption` liên tục nhảy ra **Short cản đầu tàu** và bị cán SL hết lệnh này đến lệnh khác!

---

### Triệu Chứng 4: Tại Sao "Khi Có Lời Thì Lợi Nhuận Nhỏ Nhặt, Không Bù Nổi Chuỗi Lỗ"?
Khi hiếm hoi bắt đúng sóng, **3 lỗi trong [`src/risk/trailing.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs)** lập tức bóp nghẹt lệnh thắng từ trong trứng nước:

1. **Siết SL Hàm Mũ Theo Phút `powi(decay_cycles)` ([`src/risk/trailing.rs:130-131, 305-313`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L305-L313)):**
   * Cứ mỗi `time_countdown_bars` (DNA có thể chỉ `15` phút) mà giá nghỉ đi ngang chưa tạo đỉnh mới, khoảng cách Trailing SL bị nhân lũy thừa `tighten_step_multiplier.powi(decay_cycles)` (`0.6^3 = 0.216`) ép sát về `tsl_buffer_floor_atr` (`0.40 ATR 1m` $\approx 0.05\%$ giá!) và bị khóa một chiều bởi `Monotonic Ratchet`. Một con sóng Trend 1h/4h chỉ cần nghỉ 30 phút là lệnh bị **đá văng ngay chân sóng**!
2. **Bậc Thang `Tiered Profit Ratchet` Khóa Lãi Quá Sát, Phớt Lờ Biến Động ATR ([`src/risk/trailing.rs:9-48, 334-352`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L9-L48)):**
   * Tại `20x`, ngay khi giá vừa nhích nhẹ `+0.25%` (`Tier 0`) hoặc `+0.40%` (`Tier 1`), SL lập tức bị đẩy lên `+0.13%` và `+0.25%` giá (chỉ cho phép giá thở `0.12% - 0.15%` bất chấp ATR đang rộng bao nhiêu!), khiến hầu hết lệnh thắng bị chốt non với mức lãi chỉ `0.1% - 0.2%` giá (không bao giờ bù nổi các lệnh thua!).
3. **Nhánh Nới Rộng TSL Khi Biến Động Mạnh Bị Chết 100% ([`src/risk/trailing.rs:67-69`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L67-L69)):**
   * Code viết: `let is_volatile = matrix.chaos_index[i] > config.tactical_sniper.anomaly.z_score_threshold;`.
   * Vì `chaos_index` luôn nằm trong `[0.0, 1.0]`, còn `anomaly.z_score_threshold` cố định bằng `2.50`, bất đẳng thức `[0, 1] > 2.50` **luôn luôn `false` 100% thời gian**!

---

### Triệu Chứng 5: Tại Sao GA Optimizer Không Tự Sửa Được Mà Còn Làm Tệ Hơn?
Sub-Agent 5 ([`05_forensic_config_dna_and_ga_optimizer.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/root_cause_forensics/05_forensic_config_dna_and_ga_optimizer.md)) đã chứng minh trên code:
1. **`20 / 139` Gen DNA (`14.4%`) là Gen Chết / Mồ Côi:** `be_atr_trigger_*` (4 gen), `be_buffer_atr_*` (4 gen), `ttp_*` (3 gen), `rsi_reversal` (2 gen), `vwma` (2 gen), `stoch_trend.d_*` (3 gen), `default_sl_roe_cap` (1 gen), và `enable_re_entry_cooldown` (1 gen `bool` lọt lưới macro).
2. **Hố Đen Warmup `5,760` Nến Ở OOS Validation ([`prospector_runner.rs:267-273, 457`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L457)):**
   * Tập In-Sample cho phép warmup tới `15,552` nến (nên các cá thể dùng khung `4h` với `period >= 25` thắng giải dễ dàng). Nhưng sang OOS Validation, hệ thống chỉ cấp `5,760` nến warmup $\implies$ Toàn bộ các Champion khung `4h` bị dính `is_warmup_overflow = true`, hủy chạy OOS trả về `0 trades`!
   * Và khi cả Top-5 đều rớt WFE Gate vì lỗi này, nhánh `COLD START FALLBACK` ([`prospector_runner.rs:536-573`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L536-L573)) lại nạp thẳng một bộ DNA lỗi vào chạy Live/Demo!

---

## 🛠️ 3. BẢNG XẾP HẠNG MỨC ĐỘ SÁT THƯƠNG & THỨ TỰ PHẪU THUẬT ƯU TIÊN (SURGICAL ACTION PLAN)

Để đưa bản Demo sang trạng thái **vào lệnh chuẩn, cắt đứt chuỗi thua liên hoàn và gồng được lệnh thắng lớn** trong thời gian ngắn nhất, ta không sửa lan man mà phải phẫu thuật theo đúng **5 Bước Cốt Tử (Critical Path)** dưới đây:

| Ưu Tiên | Hạng Mục Phẫu Thuật | File Cần Sửa | Tác Động Trực Tiếp Lên Kết Quả Demo |
| :---: | :--- | :--- | :--- |
| **🔥 P0.1** | **Sửa Thứ Tự `calculate_dynamic_size` TRƯỚC `clamp_sl_price` & Chuẩn Hóa Rủi Ro 1–2% Equity/Trade** *(Thay vì kẹp SL vào vùng nhiễu `0.30%` và đánh full 25% margin)* | `src/strategy.rs:197-219`, `src/risk/clamp.rs`, `src/risk/sizing.rs` | **Chấm dứt ngay lập tức 80% các vụ cắn SL oan uổng trong vùng nhiễu 1m!** SL được giữ nguyên dưới đáy cấu trúc thật, và khối lượng tự động co giãn chuẩn xác theo độ rộng SL. |
| **🔥 P0.2** | **Gỡ Bỏ Chốt Chặn Sai Thứ Nguyên Thời Gian & MTF Step-Function Lock** *(1. Quy đổi `ATR_SL` theo $\sqrt{T}$ trong `ev_hurdle.rs`; 2. Tách `DissipationShock` khỏi `freeze_bars`; 3. Sửa `slope_period = 1` cho `kama_slope`; 4. Gỡ lỗi `i` vs `i-1` MTF trong `absorption.rs` & lỗi `prior_squeeze` trong `momentum_ignition.rs`)* | `src/arbiter/ev_hurdle.rs`, `src/gatekeeper/shock.rs`, `src/sensors/mod.rs`, `src/scanners/` | **Khai thông dòng lệnh (`Signal Fluidity`):** Mở khóa các lệnh chất lượng cao ở đúng chân sóng thay vì bị chặn 95% hoặc vào lệnh trễ hàng giờ đồng hồ. |
| **🔥 P0.3** | **Khôi Phục Khả Năng Gồng Lãi Lớn Trong `risk/trailing.rs`** *(1. Sửa lỗi `is_volatile` so sánh `chaos_index >= 0.50` thay vì `2.50`; 2. Kết hợp điều kiện biên độ ATR vào `Tiered Profit Ratchet` để không khóa SL quá sát khi vừa nhú lãi; 3. Giảm tốc độ siết `decay_cycles` cho lệnh Trend)* | `src/risk/trailing.rs` | **Giải phóng vế $\text{AvgWin}$:** Cho phép lệnh `TrendPB` và `Momentum` ăn trọn con sóng lớn ($3R - 8R$) để gánh toàn bộ các lệnh thua nhỏ. |
| **🟠 P0.4** | **Chặn Đứng Chuỗi Thua Liên Tiếp (`Consecutive Losses`)** *(1. Phân luồng `Absorption` về `RangeBound`; 2. Sửa lỗi Tautology `floor_held` trong `reversal.rs:120`; 3. Thêm ` #[dna(skip)]` cho `enable_re_entry_cooldown` để Cooldown luôn bật; 4. Chặn đánh ngược sóng khi `kama_slope` đang dốc)* | `src/arbiter/eligibility.rs`, `src/scanners/reversal.rs`, `src/config/risk.rs`, `src/strategy.rs` | **Cắt đứt hiện tượng nhồi 3–5 lệnh thua liên hoàn** trên cùng một nhịp xả hoặc nhảy ra cản đầu tàu khi sóng mới hình thành. |
| **🟠 P0.5** | **Làm Sạch DNA (`#[dna(skip)]` Cho 20 Gen Chết) & Vá Hố Đen Warmup OOS `5,760` Nến** | `src/config/risk.rs`, `src/config/indicators.rs`, `prospector_runner.rs` | Giúp GA hội tụ nhanh hơn, chính xác hơn và không bao giờ đánh trượt oan các bộ DNA khung lớn ở cổng OOS Validation. |

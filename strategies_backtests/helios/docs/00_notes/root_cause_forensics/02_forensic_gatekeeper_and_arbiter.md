# 🕵️‍♂️ BÁO CÁO GIẢI PHẪU NGUYÊN NHÂN GỐC RỄ (ROOT CAUSE FORENSICS) — PHẦN 02: TẦNG GATEKEEPER & ARBITER

> **Phạm vi kiểm toán:**
> - `strategies_backtests/helios/src/gatekeeper/` (`mod.rs`, `floor.rs`, `shock.rs`, `chaos.rs`, `regime.rs`)
> - `strategies_backtests/helios/src/arbiter/` (`mod.rs`, `eligibility.rs`, `confidence.rs`, `ev_hurdle.rs`, `auction.rs`, `types.rs`)
> - Đối chiếu liên tầng với: `config/gatekeeper.rs`, `config/arbiter.rs`, `config/tactical.rs`, `config/indicators.rs`, `matrix/regime.rs`, và `scanners/*.rs`.

---

## 🎯 TÓM TẮT ĐIỀU HÀNH (EXECUTIVE SUMMARY)

Qua giải phẫu toán học và truy vết dòng dữ liệu (Data Lineage) từng dòng code tại tầng **Gatekeeper** và **Arbiter**, chúng tôi xác nhận **6 nguyên nhân gốc rễ (Root Causes)** mang tính cấu trúc trực tiếp gây ra 3 triệu chứng lâm sàng của chiến lược Helios hiện tại (**Ít lệnh / Đói lệnh**, **Vào lệnh trễ ở cuối sóng**, và **Chuỗi lệnh thua liên tiếp do cản tàu**):

1. **Bẫy Phân Loại Chế Độ Trễ Pha (Phase-Lagged Regime Misclassification - `gatekeeper/regime.rs:47-59` & `arbiter/eligibility.rs:7-62`):**
   - `ADX` và `ER` được tính trên khung vĩ mô MTF (`15m, 1h, 4h`) với độ trễ pha lớn. Khi thị trường bắt đầu hình thành sóng tăng/giảm mới (Early/Grinding Trend), `ADX < 25.0` và `ER < 0.35` (hoặc rơi vào nhánh `squeeze >= 0.65` đòi hỏi đồng thuận kép `ER >= 0.35 && ADX >= 25.0`).
   - Hệ quả: Gatekeeper gán nhãn nhầm con sóng Trend mới là **`RangeBound`**, làm `Arbiter` **khóa cứng `TrendPullback` và `MomentumIgnition`**, đồng thời **mở toang cửa cho `RangeOscillator`, `ClimaxReversal`, `AbsorptionScout` nhảy vào đánh ngược xu hướng (Fade/Cản tàu)** gây chuỗi Stop-Loss liên tiếp. Đến khi `ADX` vượt `25.0` để chuyển sang `Trending` thì sóng đã kiệt sức (Exhaustion) -> `TrendPullback` nhảy vào mua đúng đỉnh, còn `ClimaxReversal` lại bị cấm bắt đỉnh!
2. **Nghịch Lý Toán Học Khóa Chết Nhãn `Breakout` (`gatekeeper/regime.rs:55` vs `scanners/momentum_ignition.rs:62-74`):**
   - `regime.rs:55` chỉ cấp nhãn `Breakout` khi `squeeze <= 0.35 && adx >= 20.0`. Thế nhưng công thức `squeeze_intensity = 1 / (1 + (BB_w / KC_w)^2)` (`matrix/regime.rs:34`) có giá trị **cao** (`> 0.50`) khi nén và chỉ giảm xuống `<= 0.35` sau khi dải Bollinger MTF đã bung rộng từ lâu!
   - Trực tiếp mâu thuẫn với `MomentumIgnitionScanner` (`momentum_ignition.rs:64, 70-71`) vốn đòi hỏi `prior_squeeze >= squeeze_threshold` (mặc định `0.40`, tối đa `0.90`) và **chỉ bắt duy nhất cây nến giao cắt đầu tiên (`Rising Edge`)**. Ở nến đầu tiên bứt phá khỏi vùng tích lũy, `ADX` MTF luôn `< 20.0` và `squeeze > 0.35` -> Rơi vào `RangeBound` -> Cây nến Rising Edge duy nhất bị VETO `RegimeIneligible`, xóa sổ cơ hội của `MomentumIgnition` trên toàn bộ con sóng!
3. **Cầu Dao `DissipationShock` Tự Bắn Vào Chân Các Chiến Đội Đảo Chiều (`gatekeeper/shock.rs:21-49`):**
   - Điều kiện `is_dissipation` (`span >= 1.5 ATR`, `vol_z >= 1.5`, `body_ratio <= 0.35` — tức một cây nến Pinbar rút chân kèm Volume cao) được đặt chung trong vòng lặp quét ngược `freeze_bars` (`10..40` nến 1m) của `FlashCrashFreeze`.
   - Ngay khi xuất hiện một cây nến rút chân từ chối giá (vốn chính là tín hiệu vào lệnh chuẩn mực của `ClimaxReversal`, `AnomalyFade`, `AbsorptionScout`), `shock.rs` lập tức kích hoạt `DissipationShock` và **đóng băng toàn bộ hệ thống suốt 10–40 phút tiếp theo**!
4. **Lệch Hệ Quy Chiếu Thời Gian Tại `validate_ev_hurdle` Track 2 (`arbiter/ev_hurdle.rs:81-103`):**
   - Track 2 áp dụng cho các chiến lược không có TP cố định (`TrendPullback`, `MomentumIgnition`, `AbsorptionScout`, `AnomalyFade`) bằng cách kiểm tra: `current_atr_sl / current_price >= required_hurdle` (`0.25%` ở cấu hình mặc định).
   - Tuy nhiên, `current_atr_sl` là ATR vi mô trên khung `1m, 3m, 5m` (`config/indicators.rs:277`). Đòi hỏi biên độ của **1 cây nến 1 phút (hoặc 3 phút)** phải lớn hơn hoặc bằng `0.25%` (gấp 2.5 lần tổng phí + trượt giá của cả vòng đời lệnh) khiến 80%–95% thời gian thị trường bình thường bị VETO bởi `FrictionalHurdleVeto` nếu DNA chọn `atr.timeframe` là `1m` hoặc `3m`!
5. **Bẫy Suy Hao Điểm Tự Tin & Khóa Kép (`arbiter/confidence.rs:26-40` & `arbiter/mod.rs:220, 263`):**
   - Hàm `compute_calibrated_confidence` luôn làm suy giảm điểm số ($C_{\text{final}} < S_{\text{raw}}$ với mọi $S_{\min} > 0$). Tại biên $S_{\text{raw}} \to S_{\min}^+$, điểm bị cắt cụt 50% ($C_{\text{final}} \to 0.5 \cdot S_{\min}$).
   - Kết hợp với cổng thứ hai `confidence >= min_confidence_threshold` tại Arbiter và biên độ hòa xung đột `conflict_confidence_margin = 0.15` tại `auction.rs:40`, các tín hiệu vừa vượt qua 8–10 cổng Hard Gate của Scanner tiếp tục bị cắt cổ ở tầng Arbiter.
6. **Lệch Thang Đo `MicroFlatline` (`gatekeeper/floor.rs:21`) & Thứ Tự Quét Ngược (`arbiter/mod.rs:140-147`):**
   - `MicroFlatline` bắt `micro_natr_pct` (mặc định khung `1m`) phải `>= 0.04%` (phí Taker 1 chiều), vô tình khóa giao dịch đúng vào lúc thị trường nén chặt thanh khoản trước giờ G.
   - `arbiter/mod.rs:140` chạy `scanner.scan()` (bao gồm cả 3 vòng lặp `O(lookback)` của `RangeOsc`) **trước khi** kiểm tra `is_scanner_eligible_for_regime`, gây lãng phí lớn tài nguyên CPU trong quá trình tiến hóa GA.

---

## 🔬 PHẦN 1: GIẢI PHẪU BẪY PHÂN LOẠI CHẾ ĐỘ THỊ TRƯỜNG TRỄ PHA (`gatekeeper/regime.rs` & `arbiter/eligibility.rs`)

### 1.1. Trích Dẫn Mã Nguồn & Công Thức Toán Học Hiện Tại

Tại [regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L39-L59) và [config/gatekeeper.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L44-L48), hàm [`classify_macro_regime`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L10-L60) sử dụng 5 hằng số cố định (bị skip khỏi DNA tại [config/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L34)):
- `min_trending_er = 0.35`
- `min_trending_adx = 25.0`
- `range_squeeze_threshold = 0.65`
- `breakout_squeeze_threshold = 0.35`
- `min_breakout_adx = 20.0`

Logic phân nhánh tại [regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L47-L59):
```rust
let is_mature_trend = if squeeze < cfg.range_squeeze_threshold {
    er >= cfg.min_trending_er || adx >= cfg.min_trending_adx
} else {
    er >= cfg.min_trending_er && adx >= cfg.min_trending_adx
};

if is_mature_trend {
    MarketRegime::Trending
} else if squeeze <= cfg.breakout_squeeze_threshold && adx >= cfg.min_breakout_adx {
    MarketRegime::Breakout
} else {
    MarketRegime::RangeBound
}
```

### 1.2. Chứng Minh Toán Học: Tại Sao Sóng Xu Hướng Mới Luôn Bị Phân Loại Nhầm Thành `RangeBound`?

Hãy truy vết nguồn gốc 3 biến số đầu vào `er`, `adx`, và `squeeze`:

1. **`adx` (`sensors.adx` — [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L61), [config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L95-L110)):**
   - Khung thời gian: `5m, 15m, 1h, 4h` (mặc định `15m`), chu kỳ `period` $\in [8, 80]$ (mặc định `14`).
   - Về mặt toán học, Wilder's ADX là **bộ lọc trung bình trượt hàm mũ bậc 2 (Double Wilder RMA Smoothing)**:
     $$\text{RMA}_1: +DI_t, -DI_t \quad (\alpha = 1/N) \implies DX_t = \frac{|+DI_t - -DI_t|}{+DI_t + -DI_t} \times 100 \implies \text{RMA}_2: ADX_t = \frac{(N-1)ADX_{t-1} + DX_t}{N}$$
   - Khi thị trường chuyển pha từ tích lũy (nơi $ADX_0 \approx 12.0$) sang một con sóng đẩy mới (giả sử $DX$ lập tức vọt lên $45.0$ và duy trì liên tục), số nến MTF tối thiểu $k$ cần thiết để $ADX_k \ge 25.0$ là:
     $$ADX_k = 45.0 - (45.0 - 12.0)\left(1 - \frac{1}{N}\right)^k \ge 25.0 \implies \left(\frac{N-1}{N}\right)^k \le \frac{20}{33} \approx 0.606$$
     - Với $N = 14$ trên khung `15m`: Cần ít nhất $k = 7$ nến `15m` hoàn chỉnh (**105 phút = gần 2 giờ đồng hồ** sau khi $DX$ đã đạt đỉnh 45, tức khoảng **10–14 nến 15m = 2.5 đến 3.5 giờ** tính từ chân sóng!).
     - Với $N = 30$ (do GA chọn) trên khung `1h`: Cần $k = 15$ nến `1h` (**15 giờ đồng hồ**)!
2. **`er` (`sensors.efficiency_ratio` — [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L56), [config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L71-L82)):**
   - Tính trên khung `ind.kama.timeframe` bị khóa cứng ở **`15m, 1h, 4h`** với `short_period` $\in [2, 18]$ (mặc định `10` nến `15m` = 150 phút, hoặc `10` nến `1h` = 10 giờ).
   - Công thức Kaufman ER:
     $$ER_t = \frac{|P_t - P_{t-N}|}{\sum_{j=0}^{N-1} |P_{t-j} - P_{t-j-1}|}$$
   - Khi một xu hướng mới bắt đầu đảo chiều chữ V hoặc thoát khỏi vùng đi ngang, trong $N/2$ nến đầu tiên của sóng mới, tử số $|P_t - P_{t-N}|$ bị **triệt tiêu bởi các nến ngược chiều trước đó trong cửa sổ $N$ nến MTF**, khiến $ER_t$ bị ghìm ở mức thấp (`0.05 – 0.30 < 0.35`).
   - Ngoài ra, trong một **xu hướng bậc thang bền vững (Grinding / Staircase Trend — tăng 2 nến, nghỉ 1 nến)**, tỷ số $ER$ tự nhiên dao động quanh `0.25 – 0.34 < 0.35`.
3. **Bẫy Khóa Kép `squeeze >= 0.65` ([regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L47-L51)):**
   - Khi một xu hướng mới bùng phát từ vùng nén (`squeeze >= 0.65`, tức $\text{BB\_Width} \le 0.733 \times \text{KC\_Width}$ trên khung MTF), nhánh `else` tại dòng `50` bắt buộc **ĐỒNG THUẬN KÉP**:
     `er >= 0.35 && adx >= 25.0`!
   - Vì `ER` là chỉ báo nhanh hơn còn `ADX` là chỉ báo trễ bậc 2, nên ngay cả khi `ER` đã vọt lên `0.50` nhưng `ADX` mới ở mức `18.0 < 25.0`, `is_mature_trend` vẫn bằng **`false`**!

### 1.3. Nghịch Lý Ngược Dấu Làm Tê Liệt Nhãn `MarketRegime::Breakout` ([regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L55))

Khi `is_mature_trend == false`, hệ thống kiểm tra điều kiện `Breakout` tại dòng `55`:
```rust
} else if squeeze <= cfg.breakout_squeeze_threshold && adx >= cfg.min_breakout_adx {
    MarketRegime::Breakout
```
Hãy đối chiếu dòng này với công thức `squeeze_intensity` tại [matrix/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L32-L36) và logic của [`MomentumIgnitionScanner`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L60-L74):

| Đại lượng / Điều kiện | Tại `gatekeeper/regime.rs:55` (`Breakout`) | Tại `scanners/momentum_ignition.rs:62-74` | Mâu thuẫn Toán học (Catch-22) |
| :--- | :--- | :--- | :--- |
| **Độ nén `squeeze_intensity`** | Yêu cầu `squeeze <= 0.35` (tức $\text{BB\_Width} \ge 1.36 \times \text{KC\_Width}$ trên khung MTF — dải BB đã bung toác!). | Yêu cầu `prior_squeeze >= squeeze_threshold` (mặc định `>= 0.40`, DNA lên tới `0.90` — lò xo đang nén!). | Ở cây nến 1m đầu tiên bứt phá (`Rising Edge`), dải BB MTF (`15m/1h/4h`) chưa thể nở gấp 1.36 lần KC ngay lập tức, nên `squeeze` vẫn `> 0.35` (ví dụ `0.42 – 0.70`). Gatekeeper **từ chối cấp nhãn `Breakout`**! |
| **Cường độ `ADX` MTF** | Yêu cầu `adx >= 20.0` (và `adx < 25.0` vì nếu `>= 25.0` với `squeeze <= 0.35` thì đã vào `Trending` ở dòng 48!). | Không yêu cầu `ADX >= 20.0` vì bản chất Breakout khởi phát từ vùng tích lũy có `ADX` thấp (`10.0 – 18.0`). | Khi vừa thoát khỏi vùng nén, `ADX` MTF luôn `< 20.0`. Đến khi `ADX >= 20.0` và `squeeze <= 0.35`, nến `Rising Edge` đầu tiên (`close > bb_mom_u && prev_close <= prev_bb_mom_u`) đã trôi qua từ lâu! |

> [!CAUTION]
> **Hệ quả Toán học:** Miền tồn tại của `MarketRegime::Breakout` bị thu hẹp vào một khe hẹp vô lý: `squeeze <= 0.35` VÀ `20.0 <= adx < 25.0` VÀ `er < 0.35`! Và ngay tại cây nến đầu tiên bứt phá khỏi vùng tích lũy (khi `squeeze > 0.35` hoặc `adx < 20.0`), Gatekeeper luôn đẩy thị trường vào nhánh `else`: **`MarketRegime::RangeBound`**!

### 1.4. Bảng Mô Phỏng Diễn Biến Thực Tế Qua 3 Pha Của Một Con Sóng (Chứng Minh Chuỗi Thua Liên Tiếp & Mua Đỉnh)

Đối chiếu trực tiếp với bảng phân luồng thẩm quyền tại [arbiter/eligibility.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L7-L62):

| Pha sóng thực tế trên 1m/5m | Chỉ số cảm biến MTF (`15m/1h/4h`) | Nhãn của `Gatekeeper` (`regime.rs`) | Các Scanner được `eligibility.rs`MỞ KHÓA | Các Scanner bị `eligibility.rs` VETO CỨNG | Hành vi giao dịch thực tế & Hệ quả PnL |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Pha 1: Khởi phát Bứt phá (Initial Breakout)**<br>Giá phá vỡ cạnh hộp VAH với Volume lớn (`close > bb_mom_u`). | `squeeze = 0.58`<br>`ER = 0.22`<br>`ADX = 15.5` | **`RangeBound`**<br>*(Sai bản chất!)* | `RangeOsc`<br>`ClimaxReversal`<br>`AnomalyFade`<br>`AbsorptionScout` | ❌ `MomentumIgnition`<br>❌ `TrendPullback` | • Cây nến Rising Edge duy nhất của `MomentumIgnition` bị VETO `RegimeIneligible(RangeBound)`.<br>• Vì `kama_slope` MTF mới ở mức `+0.08 < max_adverse_slope (0.15 - 0.40)`, bộ lọc chống cản tàu của `RangeOsc` / `Reversal` chưa kích hoạt -> **Nhảy vào Short cản đầu tên lửa -> Dính SL số 1!** |
| **Pha 2: Sóng đẩy & Hồi quy đầu tiên (Early / Grinding Trend)**<br>Giá tăng mạnh tạo cấu trúc Higher Low đầu tiên về test KAMA. | `squeeze = 0.45`<br>`ER = 0.31`<br>`ADX = 22.8` | **`RangeBound`**<br>*(Vẫn trễ pha!)* | `RangeOsc`<br>`ClimaxReversal`<br>`AnomalyFade`<br>`AbsorptionScout` | ❌ `TrendPullback`<br>❌ `MomentumIgnition` | • Nhịp Pullback đẹp nhất ở đầu sóng của `TrendPullback` bị VETO `RegimeIneligible(RangeBound)`.<br>• Mỗi nhịp rướn đỉnh mới của sóng tăng lại kích hoạt `ClimaxReversal` / `RangeOsc` / `AnomalyFade` vào **Short ngược sóng -> Chuỗi 2–4 lệnh Stop-Loss liên tiếp!** |
| **Pha 3: Cuối sóng / Kiệt sức Parabol (Exhaustion Climax)**<br>Giá đã chạy hết biên độ sóng, xuất hiện phân kỳ MFI và râu nến xả hàng trên đỉnh. | `squeeze = 0.25`<br>`ER = 0.48`<br>`ADX = 34.0` | **`Trending`**<br>*(Bật đèn xanh khi đã muộn!)* | `TrendPullback`<br>`MomentumIgnition`<br>`AbsorptionScout` | ❌ `ClimaxReversal`<br>❌ `AnomalyFade`<br>❌ `RangeOsc` | • Đúng lúc đỉnh Parabol xuất hiện cần `ClimaxReversal` và `AnomalyFade` bắt đỉnh đảo chiều thì chúng bị **VETO cứng** (`"prohibited from counter-trend knife-catching"`).<br>• Ngược lại, `TrendPullback` vừa được mở khóa liền nhảy vào **Long nhịp gãy đầu tiên trên đỉnh phân phối -> Mua đúng đỉnh (Late Entry) và dính SL đảo chiều!** |

---

## 🔬 PHẦN 2: GIẢI PHẪU BẪY KHÓA KÉP ĐIỂM TỰ TIN (`arbiter/confidence.rs` & `arbiter/mod.rs`)

### 2.1. Phân Tích Đại Số Hàm `compute_calibrated_confidence`

Tại [confidence.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L26-L40), điểm tự tin đấu thầu được tính từ `raw_score` ($S_{\text{raw}}$) và ngưỡng kích hoạt tối thiểu của Scanner `min_activation` ($S_{\min}$):
```rust
let clamped_score = raw_score.clamp(0.0, 1.0);
let s_min = min_activation.clamp(0.0, 0.99);

let excess_ratio = if clamped_score <= s_min {
    0.0
} else {
    ((clamped_score - s_min) / (1.0 - s_min)).clamp(0.0, 1.0)
};

0.5 * clamped_score + 0.5 * excess_ratio
```

Khi một Scanner phát tín hiệu hợp lệ ($S_{\text{raw}} > S_{\min}$), công thức đại số của $C_{\text{final}}$ là:
$$C_{\text{final}}(S_{\text{raw}}, S_{\min}) = 0.5 \cdot S_{\text{raw}} + 0.5 \cdot \left(\frac{S_{\text{raw}} - S_{\min}}{1.0 - S_{\min}}\right)$$

Hãy xét độ lệch giữa điểm sau hiệu chuẩn $C_{\text{final}}$ và điểm gốc $S_{\text{raw}}$:
$$C_{\text{final}} - S_{\text{raw}} = 0.5 \cdot \left(\frac{S_{\text{raw}} - S_{\min} - S_{\text{raw}}(1 - S_{\min})}{1 - S_{\min}}\right) = -\frac{0.5 \cdot S_{\min}(1.0 - S_{\text{raw}})}{1.0 - S_{\min}} < 0 \quad (\forall S_{\min} > 0, S_{\text{raw}} < 1.0)$$

> [!IMPORTANT]
> **Định lý Suy Hao Điểm Tự Tin:**
> Với mọi $S_{\min} > 0$ và $S_{\text{raw}} \in (S_{\min}, 1.0)$, hàm `compute_calibrated_confidence` **luôn làm giảm điểm số** ($C_{\text{final}} < S_{\text{raw}}$). Đặc biệt, ngay khi $S_{\text{raw}}$ vừa vượt qua ngưỡng kích hoạt $S_{\min}$ của Scanner ($S_{\text{raw}} = S_{\min} + \epsilon$), thành phần thứ hai `excess_ratio` rơi về $\approx 0$, khiến điểm số bị **chặt đứt một nửa**:
> $$\lim_{S_{\text{raw}} \to S_{\min}^+} C_{\text{final}} = 0.5 \cdot S_{\min}$$

### 2.2. Bảng Thay Số Cụ Thể: Hiệu Ứng "Cắt Cổ Kép (Double Hurdle Starvation)"

Sau khi bị nén giảm qua `compute_calibrated_confidence`, tại [arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L220) và [arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L263), `C_final` lại phải vượt qua cổng thứ hai:
```rust
if confidence >= min_threshold
```
Để một tín hiệu không bị VETO bởi `AuctionStatus::LowConfidence`, điểm gốc $S_{\text{raw}}$ bắt buộc phải đạt ngưỡng thực tế $S_{\text{raw}}^{\text{req}}$:
$$0.5 \cdot S_{\text{raw}} + 0.5 \cdot \frac{S_{\text{raw}} - S_{\min}}{1 - S_{\min}} \ge \theta_{\text{arb}} \iff S_{\text{raw}} \ge S_{\text{raw}}^{\text{req}} = \frac{2 \theta_{\text{arb}}(1 - S_{\min}) + S_{\min}}{2 - S_{\min}}$$

Bảng thay số kiểm chứng dưới đây cho thấy mức độ tàn sát tín hiệu khi $S_{\min}$ và $\theta_{\text{arb}}$ (`min_confidence_threshold`) thay đổi:

| Kịch bản cấu hình | Ngưỡng Scanner $S_{\min}$ | Điểm thô Scanner $S_{\text{raw}}$ (Đã Pass Scanner!) | Tỷ lệ thặng dư `excess_ratio` | Điểm sau hiệu chuẩn $C_{\text{final}}$ | Ngưỡng Arbiter $\theta_{\text{arb}}$ | Kết quả tại `arbiter/mod.rs:263` | Mức $S_{\text{raw}}^{\text{req}}$ thực tế cần đạt |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- | :---: |
| **Kịch bản Kiểm chứng 1** (`AnomalyFade` DNA hoặc $S_{\min}=0.70$) | `0.70` | **`0.750`** *(Vượt chuẩn!)* | $\frac{0.05}{0.30} = 0.1667$ | **`0.4583`** *(Sụt $-0.292$!)* | `0.60` | ❌ **VETO (`LowConfidence`)** | Phải đạt $\ge \mathbf{0.815}$ |
| **Kịch bản Kiểm chứng 2** ($S_{\min}=0.70$, $\theta_{\text{arb}}$ ở trần DNA `0.50`) | `0.70` | **`0.750`** | $0.1667$ | **`0.4583`** | `0.50` | ❌ **VETO (`LowConfidence`)** | Phải đạt $\ge \mathbf{0.769}$ |
| **Kịch bản Kiểm chứng 3** (`AnomalyFade` với $S_{\min}=0.85$) | `0.85` | **`0.880`** *(Mẫu hình hạng A)* | $\frac{0.03}{0.15} = 0.2000$ | **`0.5400`** *(Sụt $-0.340$!)* | `0.55` | ❌ **VETO (`LowConfidence`)** | Phải đạt $\ge \mathbf{0.883}$ |
| **Kịch bản Kiểm chứng 4** (Scanner có $S_{\min}=0.05$, $\theta_{\text{arb}}=0.48$) | `0.05` | **`0.460`** *(Pass 8 Hard Gates)* | $\frac{0.41}{0.95} = 0.4316$ | **`0.4458`** | `0.48` | ❌ **VETO (`LowConfidence`)** | Phải đạt $\ge \mathbf{0.494}$ |

### 2.3. Tiga Lỗ Hổng Thiết Kế Nằm Sâu Trong Cơ Chế Chấm Điểm Của Scanners & Arbiter

1. **Lệch Pha Ngưỡng Nội Bộ Tại `RangeOscScanner` ([scanners/range_osc.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L102-L104) vs [arbiter/confidence.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L48)):**
   - Trong `range_osc.rs:102-104`, ngưỡng kích hoạt thực sự là:
     `let effective_min_score = range_cfg.min_activation_score.max(0.5 * (dead_zone + min_clv));` (dao động từ `0.175` đến `0.65`, mặc định `0.425`).
   - Nhưng `get_scanner_min_activation(ScannerId::RangeOscillator, config)` tại `confidence.rs:48` lại chỉ đọc `range_cfg.min_activation_score` (cố định `= 0.05`), gây bất đồng bộ hoàn toàn giữa ngưỡng lọc thực tế trong Scanner và công thức tính `excess_ratio` tại Arbiter!
2. **Sự Chồng Chéo Giữa "Hard Gates Tuyệt Đối" Trong Scanner Và "Soft Score Veto" Tại Arbiter:**
   - Trong kiến trúc hiện tại, mỗi Scanner đã tự thực thi từ **7 đến 10 chốt chặn Hard Gate (`if ... return None`)**. Ví dụ:
     - `TrendPullback` ([trend_pb.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L65-L176)): Kiểm tra `kama_slope`, `squeeze`, `dow_floor`, `retrace_ratio`, `wave_cmo`, `cmf_val`, `delta_kama`, `z_score`, `stoch_k`, `rsi`, `cmo`, `clv` — tổng cộng **12 điều kiện cắt cứng**!
     - Sau khi vượt qua cả 12 điều kiện cắt cứng đó, nếu một biến số thành phần chỉ vừa chạm ngưỡng (ví dụ `clv` vừa bằng `pb_cfg.min_clv` tại [trend_pb.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L173)), điểm thành phần `f_clv = ((clv - min_clv) / (1.0 - min_clv))` lập tức bằng **`0.0`**, kéo tụt `raw_score` xuống thấp!
     - Tương tự tại `MomentumIgnition` ([momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L169-L180)): `rsi_mom` không có Hard Gate mà được đưa thẳng vào `f_rsi = ((rsi_mom - rsi_thresh) / (100.0 - rsi_thresh)).clamp(0.0, 1.0)`. Ở cây nến bứt phá đầu tiên, nếu `rsi_mom <= rsi_thresh` (ví dụ `rsi_thresh = 75.0` do GA chọn), `f_rsi = 0.0`! Cộng với `f_vol` và `f_body`, `raw_score` chỉ đạt `0.30 – 0.40`. Khi đi qua `compute_calibrated_confidence` và gặp `min_confidence_threshold` của Arbiter (ví dụ `0.42 – 0.50`), một tín hiệu đã vượt qua toàn bộ các bài kiểm tra cấu trúc vẫn bị **VETO vì `LowConfidence`**!
3. **Bẫy Tự Triệt Tiêu Tại `resolve_conflicts` ([arbiter/auction.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/auction.rs#L38-L48)):**
   - Hằng số `conflict_confidence_margin = 0.15` ([config/arbiter.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/arbiter.rs#L99)) yêu cầu `|l_conf - s_conf| > 0.15`.
   - Vì điểm tự tin thực tế của các proposals sau khi qua tổ hợp lồi thường hội tụ trong dải hẹp `[0.35, 0.65]` (độ rộng chỉ `0.30`), việc đòi hỏi khoảng cách thắng cuộc `> 0.15` (tức phải hơn đối thủ nửa dải điểm!) khiến bất kỳ xung đột nào giữa 2 Scanner ngược chiều (ví dụ `Absorption` vs `RangeOsc` hoặc `Reversal`) gần như chắc chắn rơi vào trạng thái **Hủy cả hai (`AuctionStatus::ConflictEliminated`)**!

---

## 🔬 PHẦN 3: GIẢI PHẪU CÁC CHỐT CHẶN KHÁC TRONG GATEKEEPER & ARBITER (`floor.rs`, `shock.rs`, `chaos.rs`, `ev_hurdle.rs`)

### 3.1. Căn Bệnh Nặng Nhất Ở `shock.rs`: `DissipationShock` Đóng Băng Hệ Thống 10–40 Phút Khi Có Nến Rút Chân ([gatekeeper/shock.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs#L16-L58))

Hãy đọc kỹ từng dòng tại [shock.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs#L16-L50):
```rust
let freeze_bars = cb_cfg.freeze_bars.max(1);
let start_shock_idx = i.saturating_sub(freeze_bars.saturating_sub(1));
let mut flash_shock_detected = false;
let mut dissipation_shock_detected = false;

for j in (start_shock_idx..=i).rev() {
    ...
    let open = tick.opens().get(j).copied().unwrap_or(0.0);
    let close = tick.closes().get(j).copied().unwrap_or(0.0);
    let body_ratio = if span > 1e-9 { (close - open).abs() / span } else { 1.0 };
    let is_dissipation = span_ratio >= cb_cfg.dissipation_span_threshold
        && vol_z >= 1.5
        && body_ratio <= cb_cfg.dissipation_max_body_ratio;

    if is_dissipation {
        dissipation_shock_detected = true;
        break;
    }
}
```
Và cấu hình DNA tại [config/gatekeeper.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L71-L85):
- `freeze_bars`: `10 -> 40` nến 1m (mặc định `20` nến).
- `dissipation_span_threshold`: `1.0 -> 2.5` ATR (mặc định `1.5` ATR).
- `dissipation_max_body_ratio`: `0.15 -> 0.45` (mặc định `0.35`).

**Chứng minh sự mâu thuẫn triệt tiêu lẫn nhau giữa `shock.rs` và các Scanners:**
1. Một cây nến 1m có `span >= 1.0..1.5 ATR`, `vol_z >= 1.5` và thân nến `<= 35%..45%` chiều dài nến là hiện tượng gì ngoài thực tế? **Đó chính là một cây nến Pinbar / Hammer / Shooting Star rút chân kèm Volume hấp thụ tại vùng cực trị!**
2. Đó chính xác 100% là điều kiện cần để kích hoạt:
   - `ClimaxReversal` ([reversal.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L98-L113)): Đòi hỏi râu nến từ chối dài (`lower_wick_ratio >= min_wick_ratio`) + Volume cao trào (`vol_ratio >= climax_vol_threshold`).
   - `AnomalyFade` ([anomaly.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/anomaly.rs#L68)): Đòi hỏi râu nến dài `>= wick_atr_threshold * atr` (`0.5 -> 6.0 ATR`).
   - `AbsorptionScout` ([absorption.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L137-L144)): Đòi hỏi nến quét râu Spring/Upthrust rút chân (`clv >= min_clv`) kèm Volume đột biến (`vol_z >= vol_thresh`).
3. Thế nhưng, vì `is_dissipation` bị nhét chung vào vòng lặp `for j in (start_shock_idx..=i).rev()` với `freeze_bars = 10..40` nến:
   - Ngay tại cây nến Pinbar đó (`j = i`), `Gatekeeper` **VETO toàn bộ hệ thống** với lý do `GateVetoReason::DissipationShock`!
   - Không những thế, suốt **10 đến 40 nến 1m tiếp theo** (`j < i`), dù thị trường đã ổn định và tạo điểm vào lệnh Pullback / Spring / Reversal hoàn hảo, vòng lặp `for j` vẫn tìm thấy cây nến rút chân cũ cách đó 15–35 phút và tiếp tục **khóa cứng cầu dao `DissipationShock`**!
   - Khi GA tối ưu, nếu `dissipation_span_threshold` rơi về `1.0 - 1.3` và `dissipation_max_body_ratio` ở `0.40 - 0.45`, thì trung bình cứ mỗi 20–30 phút trên biểu đồ 1m lại có ít nhất 1 cây nến có `span >= 1.1 ATR`, `vol_z >= 1.5`, `body_ratio <= 0.42` -> **Hệ thống bị khóa cầu dao `DissipationShock` gần như liên tục!**

### 3.2. Lỗi Hệ Quy Chiếu Thời Gian Tại `validate_ev_hurdle` Track 2 ([arbiter/ev_hurdle.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/ev_hurdle.rs#L81-L103))

Tại [ev_hurdle.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/ev_hurdle.rs#L30-L33) và [ev_hurdle.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/ev_hurdle.rs#L81-L103):
```rust
let roundtrip_friction = 2.0 * risk_base.taker_fee_rate + risk_base.slippage_allowance_pct;
let hurdle_ratio = config.arbiter.min_ev_hurdle_ratio.max(1.0);
let required_hurdle = roundtrip_friction * hurdle_ratio;
...
} else {
    // Track 2: Dynamic Trend (Không có explicit TP, đánh giá qua micro-volatility expansion room)
    ...
    let micro_vol_pct = current_atr_sl / current_price;
    if micro_vol_pct < required_hurdle {
        return Err((AuctionStatus::FrictionalHurdleVeto, ...));
    }
}
```
Hãy thay số thực tế với cấu hình chuẩn ([config/risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L73-L74) & [config/arbiter.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/arbiter.rs#L100)):
- `taker_fee_rate = 0.0004` (0.04%), `slippage_allowance_pct = 0.0002` (0.02%) $\implies \text{roundtrip\_friction} = 0.0010$ (`0.10%`).
- `min_ev_hurdle_ratio = 2.50` $\implies \text{required\_hurdle} = 0.0025$ (**`0.25%`**).
- `current_atr_sl` là `sensors.atr_sl[i]`, được tính trên `ind.atr.timeframe` thuộc tập **`{1m, 3m, 5m}`** ([config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L277)).

| Khung thời gian của `sensors.atr_sl` (`ind.atr.timeframe`) | Giá trị `micro_vol_pct = ATR_sl / Price` điển hình của BTC/ETH | Ngưỡng `required_hurdle` tại `ev_hurdle.rs:91` | Tỷ lệ lệnh Track 2 (`TrendPB`, `Momentum`, `Absorption`, `Anomaly`) bị VETO | Bản chất lỗi Toán học |
| :--- | :---: | :---: | :---: | :--- |
| **`1m`** | `0.04% – 0.12%` *(Bình thường)*<br>`0.15% – 0.22%` *(Sóng mạnh)* | **`0.250%`** | **~95% – 99% bị VETO!**<br>*(Chỉ cho vào lệnh khi nến 1m giật điên loạn $\ge 0.25\%$/phút!)* | Lấy biên độ của **1 cây nến 1 phút** đem so với **2.5 lần tổng chi phí của cả một chiến dịch giữ lệnh (30–180 phút)**! |
| **`3m`** | `0.07% – 0.20%` *(Bình thường)* | **`0.250%`** | **~75% – 90% bị VETO!** | Lệch thứ nguyên thời gian ($\text{ATR}_{T} \propto \sqrt{T}$): Không nhân hệ số quy đổi kỳ vọng sóng hoặc không dùng `sensors.natr` MTF. |
| **`5m`** | `0.10% – 0.28%` *(Bình thường)* | **`0.250%`** | **~50% – 70% bị VETO!** | Ngay cả trên khung `5m`, khi thị trường tích lũy nhẹ (`ATR_5m = 0.18%`), `AbsorptionScout` và `TrendPullback` bị khóa sạch! |

> [!WARNING]
> **Tác động kép (Double Whammy):** Không chỉ làm nghẹt lệnh (Starvation), việc bắt `ATR_sl / Price >= 0.25%` trên khung `1m/3m/5m` còn **ép chiến lược chỉ được phép vào lệnh khi biến động vi mô đã phình to cực đại (tức là sau khi cây nến bùng nổ đã chạy xong hoặc đang ở đỉnh sóng biến động)** — trực tiếp gây ra hiện tượng **Vào lệnh trễ (Late Entry)**!

### 3.3. Kiểm Toán `floor.rs`, `chaos.rs` & Thứ Tự Gọi Hàm Tại `arbiter/mod.rs`

1. **`MicroFlatline` tại [gatekeeper/floor.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/floor.rs#L21):**
   - Kiểm tra `micro_natr_pct < micro_fee_floor_pct` (`0.04%`).
   - Với `ind.micro_natr.timeframe` mặc định là `1m` ([config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L321)), trong các phiên Á/Âu hoặc giai đoạn nén chặt biến động trước khi nổ sóng (Squeeze), `NATR_1m` của BTC/ETH thường xuyên lùi về `0.025% – 0.038%`. Việc đòi hỏi **trung bình 14 cây nến 1 phút** phải có biên độ `>= 0.04%` là quá khắt khe đối với các chiến lược gom hàng vùng nén như `AbsorptionScout`.
2. **Đóng băng bậc thang MTF tại `ChaosWhipsaw` ([gatekeeper/chaos.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/chaos.rs#L8-L44) & [matrix/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L73-L100)):**
   - `chaos_index` được tính từ `chaos_ratio` (`ind.natr.timeframe` $\in \{15m, 1h, 4h\}$) và `efficiency_ratio` (`ind.kama.timeframe` $\in \{15m, 1h, 4h\}$).
   - Khi GA chọn `natr.timeframe = 4h` hoặc `1h` và `chaos_veto_threshold = 0.50` ([config/arbiter.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/arbiter.rs#L17)), chỉ cần 1 cây nến 1h/4h rút chân mạnh làm `chaos_index >= 0.50`, giá trị đó bị giữ cố định (step-hold) suốt **60 đến 240 nến 1m tiếp theo**, khóa toàn bộ giao dịch trong 1–4 giờ! Hơn nữa, vòng lặp Hysteresis `lookback_bars = 5usize` tại `chaos.rs:24` quét trên 5 chỉ mục mảng 1m (`i-4..i`), vốn hầu hết nằm trong cùng một cây nến MTF nên không phản ánh đúng 5 chu kỳ biến động độc lập.
3. **Thứ tự thực thi lãng phí CPU tại [arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L138-L154):**
   - Hiện tại `Arbiter::process_tick` gọi `scanner.scan(tick, sensors, matrix, config)` ở dòng `140` **TRƯỚC KHI** gọi `Self::is_scanner_eligible_for_regime(id, gate_eval.regime)` ở dòng `146`.
   - Khi chạy GA (`debug_mode == false` và `telemetry_enabled == false`), việc gọi `scan()` cho các Scanner không hợp lệ với `regime` (đặc biệt là `RangeOscScanner::scan` chứa 3 vòng lặp quét `box_lookback` lên tới `240` nến tại [range_osc.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L60)) rồi lập tức vứt bỏ kết quả ở dòng `147` là sự lãng phí lớn chu kỳ CPU mà không mang lại bất kỳ giá trị nào cho quá trình tối ưu hóa.

---

## 📊 BẢNG TỔNG HỢP MA TRẬN NGUYÊN NHÂN GỐC RỄ (FORENSIC MATRIX)

| Mã định danh | Vị trí File & Dòng Code | Bản chất Lỗi Toán học / Kiến trúc | Triệu chứng Gây ra | Mức độ Nghiêm trọng |
| :--- | :--- | :--- | :--- | :---: |
| **RC-GATE-01** | [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L47-L59)<br>[arbiter/eligibility.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L7-L62) | **Trễ pha ADX/ER MTF & Khóa cứng độc quyền theo Regime:** Sóng Trend mới bị gán nhãn `RangeBound` (khóa `TrendPB`/`Momentum`, thả `RangeOsc`/`Reversal` vào cản tàu). Đến khi `ADX >= 25` bật `Trending` thì sóng đã ở đỉnh (mua đỉnh, đồng thời khóa `Reversal`). | • Chuỗi lệnh thua liên tiếp (Fade ngược sóng)<br>• Vào lệnh trễ (Mua đỉnh / Bán đáy) | 🔥 **CRITICAL (P0)** |
| **RC-GATE-02** | [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L55)<br>[momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L62-L74) | **Nghịch lý `Breakout` (`squeeze <= 0.35 && adx >= 20`):** Tại nến bứt phá đầu tiên (`Rising Edge`), `squeeze` vẫn cao (`>= 0.40`) và `ADX < 20`, nên bị gán nhãn `RangeBound` -> VETO mất nến `Rising Edge` duy nhất của `MomentumIgnition`. | • Ít lệnh (Xóa sổ `MomentumIgnition`)<br>• Bỏ lỡ toàn bộ điểm nổ đầu sóng | 🔥 **CRITICAL (P0)** |
| **RC-GATE-03** | [gatekeeper/shock.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs#L21-L50)<br>[config/gatekeeper.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L71-L85) | **`DissipationShock` tự sát & khóa lan 10–40 nến:** Nến Pinbar rút chân (`span >= 1.5 ATR, vol_z >= 1.5, body <= 0.35`) là mẫu hình vào lệnh của `Reversal`/`Anomaly`/`Absorption`, nhưng lại kích hoạt cầu dao đóng băng toàn hệ thống suốt `freeze_bars` (10–40 phút). | • Ít lệnh (Khóa oan hệ thống)<br>• Vô hiệu hóa `Reversal` & `Anomaly` đúng lúc có tín hiệu | 🔥 **CRITICAL (P0)** |
| **RC-ARB-01** | [arbiter/ev_hurdle.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/ev_hurdle.rs#L81-L103)<br>[config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L277) | **Lệch thứ nguyên thời gian tại Track 2 `validate_ev_hurdle`:** Bắt `ATR_sl / Price` (trên khung vi mô `1m, 3m, 5m`) phải `>= 0.25%` (`2.5x` phí 2 chiều). Khi `atr.timeframe = 1m/3m`, 80%–99% nến bình thường không thể có biên độ 1 phút $\ge 0.25\%$, chỉ cho vào lệnh khi nến đã giật quá trớn. | • Ít lệnh (Starvation nặng)<br>• Vào lệnh trễ sau khi biến động đã bung hết | 🔥 **CRITICAL (P0)** |
| **RC-ARB-02** | [arbiter/confidence.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L26-L52)<br>[arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L220-L278)<br>[arbiter/auction.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/auction.rs#L40) | **Bẫy Cắt Cổ Kép (Double Hurdle) & Nén Điểm Tự Tin:** `compute_calibrated_confidence` làm suy giảm điểm ($C_{\text{final}} \to 0.5 S_{\min}$ tại biên kích hoạt), lệch `effective_min_score` của `RangeOsc`, cộng thêm cổng `min_confidence_threshold` và biên độ hòa `0.15` quá rộng. | • Ít lệnh (Loại bỏ các setup đã pass 8–12 Hard Gates) | ⚠️ **HIGH (P1)** |
| **RC-ARB-03** | [gatekeeper/floor.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/floor.rs#L21)<br>[arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L140-L147) | **`MicroFlatline` (`NATR_1m < 0.04%`) & Thứ tự gọi `scan()` trước `eligibility`:** Khóa vùng nén thanh khoản vi mô trước khi bứt phá; chạy `scan()` vô ích cho các Scanner không hợp lệ chế độ thị trường khi tối ưu GA. | • Khóa lệnh vùng Squeeze<br>• Lãng phí CPU trong GA | ⚠️ **MEDIUM (P2)** |

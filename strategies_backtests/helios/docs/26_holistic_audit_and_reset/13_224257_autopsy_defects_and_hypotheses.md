# 🩺 Tổng Hợp Lỗ Hổng, Nguyên Nhân Gốc & Giả Thuyết Kiểm Chứng Từ Log `224257`

> **Ngày lập:** 2026-12-14  
> **Nguồn thực nghiệm:** [run_walk_forward_smart_seed_20261213_224257](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/logs/run_walk_forward_smart_seed_20261213_224257) (`ETHUSDT 20x`, 75D fetch = 40D Train + 35D OOS, `50,351` nến `1m`, `60.00 -> 63.93 USD`, `+6.54%`, `Max DD 19.40%`, `38` trades: `12W/26L`, `PF 1.157`, `0` Long / `38` Short).  
> **Mục tiêu:** Liệt kê toàn diện mọi lỗ hổng hiện hữu xuyên 4 tầng, truy nguyên nhân gốc về từng dòng code, và đề xuất hệ giả thuyết kiểm chứng định lượng trên Python (đặc biệt kiểm chứng dứt điểm vai trò của **Breakeven** trên 6 bộ dữ liệu thay vì cảm tính).

---

## I. Danh Sách Đầy Đủ Các Lỗ Hổng Tồn Tại & Nguyên Nhân Gốc

### 1. Nhóm `Gatekeeper` & Khung Vĩ Mô (`config/indicators.rs`, `sensors/mod.rs`, `gatekeeper/mod.rs`)

- **`[V2-D01]` Mất cân bằng chiều (`LONG = 0` suốt 35 ngày) và độ trễ pha `12.5 ngày`:**
  - *Triệu chứng (`224257`):* Phân bổ `Regime` ghi nhận `Bull: 0 (0.0%) | Bear: 48,549 bars (96.4%)`. Kể cả trong nhịp `ETH` hồi **`+18.66%`** (`1273.6 -> 1511.3`, `12-06..12-13`), hệ thống không mở nổi 1 lệnh `LONG` nào mà tiếp tục đánh `5` lệnh `SHORT` thua sạch (`0W/5L`, `-$4.46`).
  - *Nguyên nhân gốc:* [config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs) cho GA tự chọn `macro_timeframe` lên tới `4h`, và `step_up_anchor_tf(4h)` tại [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L17-L26) đẩy khung neo lên `T6h` với `ema_slow = 39..59` (`~10..15` ngày trễ). GA chọn `4h` trong `56/63` lần Re-Opt (`88.9%`) để biến bộ lọc thành công tắc `Short-only` trên đoạn giảm `40D` In-Sample.
- **`[V2-D02]` `Dual-EMA Alignment` không phân biệt được `Xu hướng giảm thật` với `Đi ngang sau cú sập`:**
  - *Triệu chứng (`224257`):* Suốt `18` ngày `ETH` giằng co đi ngang trong biên `1478..1866` (`11-15..12-03`, khởi đầu `1765.9 ->` kết thúc `1614.0`, net `-8.60%`), hệ thống vào **`22` lệnh SHORT phá đáy giả**, thua **`19/22` lệnh (`-$14.45`)**, kéo tài khoản từ đỉnh `$75.66` về đáy `$60.98` (`Max DD 19.40%`).
  - *Nguyên nhân gốc:* [gatekeeper/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L272-L285) chỉ kiểm tra vị trí tĩnh `ef_m < es_m && ef_a < es_a` mà không kiểm tra độ hỗn loạn (`Choppiness`) hay độ mở/độ dốc xu hướng (`|ef - es| / ATR`). Sau cú sập, hai đường EMA đi ngang song song kẹp nhau vẫn thỏa mãn `ef < es`, nên vùng đi ngang bị dán nhầm nhãn `TRENDING BEAR`.
- **`[V2-D03]` Chưa có tầng `RangeBound` hoạt động khi cô lập `MomentumIgnition`:**
  - *Hiện trạng:* `RANGE_BOUND = 0.0%` và 4 scanner còn lại tạm cô lập. Nếu `Gatekeeper` không tách chuẩn `Trending` vs `Neutral` (đứng ngoài đi ngang), mọi lệnh thua ở hộp ngang đều dồn vào `MomentumIgnition`. *(Chỉ nên tái thiết & mở `RangeBound` sau khi tầng `Trending + Risk` ổn định).*

### 2. Nhóm `MomentumIgnition` & Khung Vi Mô (`config/indicators.rs`, `sensors/mod.rs`, `scanners/momentum_ignition.rs`)

- **`[V2-D04]` Dải `micro_tf` mở rộng (`1m..30m`) khiến GA tránh `30m` và tụt xuống `3m/5m/10m`, làm `1R` biến thiên `9.5x`:**
  - *Triệu chứng (`224257`):* GA chọn `15m` (`43` lần), `10m` (`11` lần, `1W/7L`, **`-$4.08`**), `5m` (`6` lần), `3m` (`2` lần, `0W/1L`, **`-$1.02`**), và chỉ chọn `30m` đúng **`1/63` lần** (`0` lệnh). Cùng lúc, `1R_ROE` biến động `9.5x` từ **`5.9%`** (`#0001`, `5m`) lên **`56.4%`** (`#0033`, `15m`).
  - *Nguyên nhân gốc:* Khác với mô phỏng Python thắng `6/6` vốn khóa cấu trúc `30m`, trên cửa sổ `40D` In-Sample các khung ngắn `10m/15m` tạo được nhiều lệnh hơn nên GA ưu tiên tần suất; đồng thời `period` (`8..30`) không quy đổi theo khung thời gian.
- **`[V2-D05]` `Soft Convex Score` chấm điểm cao hơn cho các cú phá đáy kiệt sức / nhiễu volume (`LOSSES_HI_MFE`):**
  - *Triệu chứng (`224257`):* Nhóm `13` lệnh thua có `MFE >= +15%` lại sở hữu **`avg Conf = 0.780`, `avg VolZ = +1.69`, `avg PZ_Trd = -2.34`**, cao hơn cả nhóm thắng (`Conf = 0.748`, `VolZ = +0.66`, `PZ_Trd = -1.97`).
  - *Nguyên nhân gốc:* [momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs) dùng `sat_unbounded` thưởng đơn điệu cho `VolZ` đột biến (baseline `vol_z_micro` chỉ tính trên `mom_p = 9..15` nến) và `break_dist`, đồng thời đã tắt cổng `Overextended`, khiến những cú xả volume cực đại khi giá đã đi xa cân bằng được chấm điểm rất cao nhưng nhanh chóng hụt lực bật ngược về SL. Ngoài ra `orderflow` đang lấy nến `1m` thay vì tích lũy trên `micro_tf`.

### 3. Nhóm `Risk Management` — `SL`, `Sizing`, `Trailing` & `Breakeven` (`risk/*.rs`, `config/risk.rs`)

- **`[V2-D06]` Khớp nối sai `1R` (`donchian_mid`) vào ngưỡng bật `arm_r` và đệm `trail_ratio`:**
  - *Triệu chứng (`224257`):* GA đẩy `arm_r` lên `1.27..2.99R` (trung vị `2.23R`) và `trail_ratio` lên `0.35..0.85` (`trail_buffer_r` trung vị `1.28R`, max `2.36R`). Kết quả: **`6` lệnh đã chạy `+1.12R..+1.58R` (`#0016 +53.4%`, `#0034 +55.4%`) vẫn chết `HARD_SL`**; và trên lệnh thắng ở `15m` có `1R` lớn (`#0033`: `1R = 56.4%`), `trail_buf = 1.11R` trả lại tới `64.1% ROE` (`+211.9% -> +147.8%`).
  - *Bằng chứng phản chứng Counterfactual trên `38` lệnh `224257`:* Khi thử hạ `arm_r` xuống `1.00..1.80` hoặc bật `BE 1.0R`, WR tăng `31.6% -> 47.4%` nhưng **Net PnL sập từ `+$3.91 -> -$2.41..-8.06`** vì các lệnh thắng lớn đều có nhịp retest sâu `1.26R..4.12R` sau `1R`.
  - *Nguyên nhân gốc:* `1R` cấu trúc kênh `Donchian` (`5.9%..56.4% ROE`) vừa không ổn định giữa các khung `mom_tf`, vừa nhảy bậc gián đoạn ở `arm_r`, và `trail_buffer_r` giữ cố định dù lãi đã phóng lên `4R..7R` thay vì siết dần hoặc tách theo `ATR`.
- **`[V2-D07]` Thiếu bằng chứng thực nghiệm đa tài sản về `Breakeven` (`Net_BE`):**
  - *Hiện trạng:* [risk/trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L179-L189) hiện không kéo `BE` trước `arm_r`, nhưng vẫn ép sàn `raw_dist.max(net_be_dist)` sau `arm_r`. Kết quả Counterfactual `-$2.41` mới đo trên `38` lệnh (bị nhiễm lỗi `macro 4h` + `15m`), chưa phải kết luận đủ mạnh cho toàn hệ thống 6 thị trường. **Cần kiểm định trực tiếp việc giữ hay bỏ hoàn toàn `Breakeven` bằng Python trên cả 6 tập dữ liệu.**
- **`[V2-D08]` Nghịch lý phân bổ vốn `Risk-Parity` trên `1R` dao động `9.5x` & Va chạm `StormFloor > Ceiling` ở khung nhỏ:**
  - *Triệu chứng (`224257`):* Lệnh `5m/10m` nhiễu được bơm `$118..$138` (`#0018`, `#0037`), trong khi hai lệnh sập mạnh `15m` (`#0032`, `#0033`) bị bóp Size còn `$43.0` và `$33.4`. Tại `Bar 57596` (`5m`), [initial_sl.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/initial_sl.rs#L139-L144) veto `Storm floor exceeds ceiling: 0.250% > 0.241%` vì `3.5 * atr_micro_5m < 2.5 * Friction`.
- **`[V2-D09]` Vẫn tồn tại độ lệch chuẩn sàn `SL` giữa Python (`max(..., 1.5 * atr)`) và Rust (`max(..., 1.0 * atr)`):**
  - [initial_sl.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/initial_sl.rs#L119-L121) dùng `sl_floor_atr_mult = 1.0`, trong khi `SL_Ceiling` (`3.0%` giá = `60% ROE` ở 20x) vẫn cho phép `1R = 56.4%` (`#0033`), đẩy Size về sát `min_notional`.

### 4. Nhóm `GA Optimizer`, `Bot Engine` & `Telemetry`

- **`[V2-D10]` Overfit cửa sổ `40D` In-Sample (`Initial Opt` bị WFE Reject `5/5`, thêm `5` lần `Flat Defense`):**
  - *Nguyên nhân gốc:* Không gian tìm kiếm cho phép `macro_tf` rộng (`15m..4h`) + `mom_tf` rộng (`1m..30m`) + `arm_r` tới `3.0R`, nên GA tối đa hóa lợi nhuận trên tập 40 ngày bằng cách biến bộ lọc thành "1 chiều `4h` + chốt cực xa `2.7R`", dẫn tới rớt WFE `3D` OOS (`-2.25%..-4.21%`).
- **`[V2-D11]` Bug `[D-12]` `compute_bars_held` trong `paper_trader.rs` chưa sửa:**
  - `#0034` giữ `2,198` phút báo `37 bars`; `#0005` `785` phút báo `64 bars` do trừ chỉ số bar giữa các chunk `fast_chunked` `720m`.
- **`[V2-D12]` Telemetry `NoRisingEdge` (`91.7%`) trộn `WaitingMicroBarClose` với `NoBreakout`:**
  - Không đo được tỷ lệ rớt thực tế trên các nến `micro_tf` đã đóng vì `93%` số tick `1m` nằm giữa nến bị ghi chung nhãn `NoRisingEdge`.
- **`[V2-D13]` Hạ tầng test nhanh `helios_stage_check.rs` (`[R2-00]` / `[D-11]`) vẫn tách đôi khỏi pipeline `walk_forward_smart_seed.rs`.**

---

## II. Hệ Thống Giả Thuyết & Ma Trận Kiểm Chứng Python (`6` Datasets)

Tất cả giả thuyết dưới đây sẽ được kiểm tra đồng thời trên **6 bộ dữ liệu** (`ETH_75D`, `ADA_75D`, `WIF_75D`, `BTC_75D`, `ETH_90D_Bull21`, `ETH_365D_2021Full`) bằng script Python mới (`research_py/13_224257_hypotheses_and_be_ablation.py`):

| Mã | Giả thuyết kiểm chứng | Cấu hình đối chứng A/B trong Python | Tiêu chí xác nhận / bác bỏ |
| :--- | :--- | :--- | :--- |
| **`H1`** | `macro_timeframe = 4h` (`4h+6h`) là nguyên nhân trực tiếp gây `0% LONG` & đánh nhầm hồi sóng. | So sánh cặp vĩ mô: `(15m+1h)`, `(30m+2h)`, `(1h+4h)`, `(4h+6h)`. | Đo `% Long/Short`, hiệu suất ở pha hồi (`ETH 75D`), pha Bull (`ETH 90D`), pha Sideway (`BTC 75D`). |
| **`H2`** | `Dual-EMA` cần thêm bộ lọc nhận diện `Đi ngang / Hết lực` để né chuỗi lỗ kiểu `11-15..12-03` (`-$14.45`). | A/B thêm cổng Gatekeeper: (a) `Choppiness Index (1h/macro) <= cap`, (b) `|EMA_f - EMA_s| / ATR_macro >= min_gap`, (c) `ADX_rolling >= min_adx`, vs (d) Không lọc. | Phải giảm Max DD & tăng PF ở `BTC_75D` và đoạn `11-15..12-03` mà **không** giết lãi ở `ETH_75D` & `ETH_365D`. |
| **`H3`** | `mom_tf = 15m/30m` bền vững hơn `5m/10m`; điểm `VolZ`/`Breakout` quá rướn là bẫy `LOSSES_HI_MFE`. | So sánh `10m` vs `15m` vs `30m`; và test giới hạn/phạt `Overextension` (`|PZ_Trd|` hoặc `break_dist / ATR > cap` hoặc `Orderflow micro_tf`). | Kiểm tra WR, PF, Net PnL trung bình trên `6/6` tập dữ liệu. |
| **`H4`** | **Kiểm chứng dứt khoát `Breakeven` (`Có bỏ BE hay không?`) & Mô hình Trailing:** | Chạy **4 biến thể Exit thuần** trên cùng tập tín hiệu sạch:<br>1) **No-BE Pure Chandelier:** Trailing mượt theo `ATR` / cấu trúc không cần `arm_r` và không ép `Net_BE`.<br>2) **Early BE Ladder:** Kéo `SL -> Net_BE` sớm ở `0.8R / 1.0R / 1.2R / 1.5R`, sau đó trail.<br>3) **T2-B hiện tại:** Chờ `arm_r` (`1.5 / 1.8 / 2.2`) rồi trail kèm `.max(net_be)`.<br>4) **Decaying / Two-Stage Trail (No-BE sớm):** Không kéo BE ở `1R`, dùng đệm rộng lúc đầu sóng (`1.5R..2.2R`) và siết dần đệm khi lãi `>= 3R..5R` (giảm `MFE - ROE`). | So sánh trực diện **Total Return, PF, Max DD, WinRate, MFE Capture Ratio (`Exit ROE / MFE`)** trên `6/6` datasets để kết luận có bỏ `Breakeven` hoàn toàn hay không! |
| **`H5`** | `Risk-Parity` chia theo `1R` (`donchian_mid`) làm méo Size; `ATR-Parity` hoặc `Fixed Margin Fraction` ổn định hơn. | So sánh `Risk-Parity (1R)` vs `Risk-Parity (ATR)` vs `Fixed Margin (5% / 10%)` có `SL_Ceiling`. | So sánh Max DD, Return và sự phân bố Size giữa lệnh `5m/15m/30m` trên cả `ETH, ADA, WIF`. |

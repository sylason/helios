# 🔬 Báo Cáo Giám Định Pháp Y (Root Cause Forensics #05): Cấu Hình Không Gian DNA (`src/config/`) & Động Cơ Tối Ưu Hóa Di Truyền (`Prospector` GA Optimizer)

> **Phạm vi kiểm toán:**
> - Toàn bộ cấu hình chiến lược & ánh xạ DNA: [`strategies_backtests/helios/src/config/`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs), [`matrix/config.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/config.rs), [`types/dna.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/types/dna.rs)
> - Procedural Macro ánh xạ gen: [`ferro_trade/ferro_trade_derive/src/lib.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/ferro_trade_derive/src/lib.rs) & [`ferro_trade/src/optimizer/params.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/optimizer/params.rs)
> - Động cơ Backtest & GA Core: [`ferro_trade/src/optimizer/prospector.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/optimizer/prospector.rs), [`ga_worker.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/optimizer/ga_worker.rs), [`engine.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs), [`early_termination.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/early_termination.rs)
> - Bộ điều phối Walk-Forward / Re-Optimization: [`trading_bot/bot_engine/src/optimizer/prospector_runner.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs) & [`helios_optimizer_config.json`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/examples/helios_optimizer_config.json)

---

## 🎯 Tóm Tắt Điều Hành (Executive Summary)

Qua đối chiếu từng dòng code (Line-by-Line Audit) từ tầng `#[derive(DnaMappableMacro)]` ngược lên các Scanners, Arbiter, RiskManager và bộ điều phối `ProspectorRunner`, chúng tôi xác nhận hiện tượng **"ít lệnh, lỗ nhiều, vào lệnh bị quét SL liên tục và mất khả năng sinh lời bền vững ở Out-Of-Sample (OOS / Demo)"** KHÔNG phải do ngẫu nhiên của thị trường, mà là kết quả tất yếu về mặt toán học của **9 Lỗi Cấu Trúc Cốt Tử (Critical Structural Flaws)** tại không gian DNA và động cơ GA:

1. **Lời Nguyền Số Chiều (`DNA_WIDTH = 139`) & 14.39% Gen Chết/Mồ Côi (`20/139` gen):** Không gian DNA thực tế đang phình to tới **139 chiều** (chứ không phải 104 chiều như comment cũ ghi nhận). Trong đó có **20 gen (14.39%) hoàn toàn không có tác dụng trong Backtest/GA** (bao gồm 8 gen Break-Even ATR bị bỏ qua bởi `_is_be_triggered`, 3 gen Hybrid TTP chưa từng được viết code, 7 gen chỉ báo dư thừa và 1 gen `bool` lọt lưới macro).
2. **Lỗi Lọt Lưới Macro `bool` (`enable_re_entry_cooldown`) Làm Tắt Ngầm Cooldown Khi Chạy Thực Tế:** `#[derive(DnaMappableMacro)]` tự động biến mọi biến `bool` không có `#[dna(skip)]` thành 1 gen DNA `[0.0, 1.0]`. Trong Backtest/GA, `HeliosStrategyV3` không hề kiểm tra `enable_re_entry_cooldown`, khiến GA đột biến biến này một cách mù quáng (xác suất 50/50 bằng `false`), dẫn đến khi nạp DNA thắng cuộc vào `AssetActor` (Live/Paper), **cơ chế Cooldown chống cào lệnh trả thù bị tắt ngầm 50% số chu kỳ!**
3. **Bẫy "Kẹp Giá SL Trước Khi Định Cỡ" (`clamp_sl_price` Phá Hủy Cơ Chế Giảm Đòn Bẩy `calculate_dynamic_size`):** Sau khi `TODO-AUDIT-NEW-37` tắt chốt chặn `StructuralRiskVeto` ở Arbiter để giao việc giảm size cho `RiskManager`, hàm [`strategy.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197-L219) lại gọi `clamp_sl_price` **TRƯỚC** `calculate_dynamic_size`. Tại đòn bẩy `20x`, dải DNA `max_initial_sl_pct` (`[0.04, 0.15]` ROE) ép cứng mọi SL cấu trúc về sát giá Entry từ **`0.20%` đến tối đa `0.75%` khoảng cách giá**, sau đó hàm `calculate_dynamic_size` thấy SL đã hẹp nên **luôn đánh kịch trần `max_cap_fraction = 25%` số dư (5x tài khoản)**! Hậu quả: Vị thế không những không được giảm size khi cấu trúc nến rộng, mà còn bị kéo SL vào sát nhiễu nến 1m với khối lượng tối đa -> **Quét SL liên hoàn và lỗ nặng**.
4. **Sự Bất Đối Xứng Đơn Vị Giữa `min_initial_sl_pct` (Price %) và `max_initial_sl_pct` (ROE %) Triệt Tiêu 83.5% Dải DNA:** `min_initial_sl_pct` được cấu hình theo % giá (`[0.0015, 0.040]` = `0.15%..4.0%` giá), trong khi `max_initial_sl_pct` tính theo ROE (`[0.04, 0.15]` ROE $\equiv$ `0.20%..0.75%` giá ở `20x`). Khi `min_initial_sl_pct > 0.0075` (**83.5% dải DNA**), điều kiện `effective_cap < min_pct` luôn xảy ra, làm sập hàm `calculate_safe_sl_distance` về `None` và ép `effective_min_pct = effective_cap * 0.50`.
5. **Xung Đột Tự Hủy Diệt Giữa `macro_regime.breakout_squeeze_threshold` (`0.35`) và `momentum.squeeze_threshold` (`[0.10, 0.90]`):** Gatekeeper chỉ cho phép chế độ `Breakout` khi `squeeze <= 0.35`, nhưng `MomentumIgnitionScanner` lại đòi hỏi `prior_squeeze >= squeeze_threshold` (mặc định `0.40`, dải tới `0.90`). Do đó, trong **72% dải DNA**, Scanner bứt phá xung lực bị khóa cứng ngay trong chính chế độ `Breakout`!
6. **"Hố Đen Warmup 5,760 Nến" (`WARMUP_SAFE_BARS`) Giết Chết Hàng Loạt Cá Thể Khung `4h` Ở Cổng OOS Validation:** Trong tập Train (38,880 nến), engine cho phép `warmup < 15,552` nến (`40%`), nên mọi bộ DNA chọn khung `4h` (240m) với `period` từ `25..64` (`warmup = 6,000..15,360` nến) đều hợp lệ và dễ dàng lọt vào Top-K Champion. Nhưng khi sang tập OOS Validation, `prospector_runner.rs` chỉ cắt đúng `WARMUP_SAFE_BARS = 5,760` nến đệm! Mọi Champion có `warmup > 5,760` bị `engine.rs:247` coi là `is_warmup_overflow = true`, **âm thầm hủy chạy OOS và trả về `0 trades, 0.0% return`**, khiến cổng WFE Gate loại bỏ oan uổng!
7. **Hàm Mục Tiêu (`Fitness Function`) Thiên Vị Cực Đoan Các Bộ Gen "Bắn Tỉa May Mắn Ít Lệnh" & Bỏ Quên `FitnessConfig`:** Hệ số phạt số lệnh $1 - e^{-N/4.0}$ bão hòa tới $86.5\%$ chỉ với $N = 8$ lệnh trong 27 ngày, trong khi toàn bộ struct `FitnessConfig` (`min_daily_frequency = 0.40`, `slippage_rate = 0.02%`) bị gán tiền tố gạch dưới `_cfg` và **bỏ qua 100%** tại [`prospector_runner.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L597-L600).
8. **Ràng Buộc `WarmupMinTrades` (`5,760` nến = 4 ngày đầu phải có $\ge 2$ lệnh) Gây Lệch Pha Thời Gian:** Bắt buộc cá thể phải khớp ít nhất 2 lệnh trong **4 ngày đầu tiên** của cửa sổ 27 ngày (tức cách thời điểm hiện tại 23–27 ngày!), nếu không sẽ bị giết sớm (`WarmupStagnant`), ép GA overfit vào dữ liệu cổ xưa nhất thay vì dữ liệu gần nhất.
9. **Nghịch Lý Cổng WFE Gate (`val_trades == 0` bị phạt) Kết Hợp `Cold Start Fallback` Tự Sát:** Khi cả 5 cá thể Top-K đều rớt cổng OOS (rất thường xảy ra do lỗi Hố Đen Warmup 5,760 nến hoặc thị trường OOS 3 ngày đi ngang), ở chu kỳ đầu (`Cold Start`), bot **nhắm mắt nạp thẳng Candidate #1 (đã bị chứng minh là lỗ hoặc liệt ở OOS!) vào chạy thật và lưu xuống SQLite**, sau đó ở các chu kỳ sau tiếp tục lấy chính bộ DNA lỗi đó làm `Smart Seed`!

---

## 🧬 Phần 1: Giải Phẫu Không Gian DNA (`DNA_WIDTH = 139`) & Danh Sách Gen Chết / Mồ Côi (`Dead/Orphaned Genes`)

### 1.1. Kiểm Toán Số Chiều Thực Tế (`DNA_WIDTH = 139`)
Trong [`ferro_trade/ferro_trade_derive/src/lib.rs`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/ferro_trade_derive/src/lib.rs#L110-L136), macro `#[derive(DnaMappableMacro)]` quyết định một trường (field) có được ánh xạ vào vector DNA hay không theo quy tắc:
```rust
let is_mappable = receiver.nest || has_metadata || has_options || is_enum || is_bool;
```
> [!WARNING]
> **Cơ chế ngầm nguy hiểm của Macro:** Bất kỳ trường nào có kiểu `bool` hoặc `enum` bên trong một struct có `#[derive(DnaMappableMacro)]` mà **quên gắn `#[dna(skip)]`** sẽ tự động bị biến thành 1 chiều DNA (ngay cả khi lập trình viên không hề viết `#[dna(min = ..., max = ...)]`)!

Dưới đây là bảng kiểm kê chính xác 100% số lượng gen DNA của [`HeliosConfigV3`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L17-L44):

| Nhóm Cấu Hình (`HeliosConfigV3`) | File Nguồn | Số Chiều (`DNA_WIDTH`) | Số Gen Hoạt Động Thực Sự | Số Gen Chết / Liệt Trong GA | Tỷ Lệ Nhiễu |
| :--- | :--- | :---: | :---: | :---: | :---: |
| **1. `indicators`** (`IndicatorsConfig`) | [`config/indicators.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L10-L53) | **50** | 43 | **7** | 14.0% |
| **2. `matrix`** (`MatrixConfig`) | [`matrix/config.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/config.rs#L6-L13) | **1** | 1 | **0** | 0.0% |
| **3. `arbiter`** (`ArbiterConfig`) | [`config/arbiter.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/arbiter.rs#L10-L32) | **3** | 3 | **0** | 0.0% |
| **4. `tactical_sniper`** (`TacticalSniperConfig`) | [`config/tactical.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L10-L26) | **54** | 54 | **0** *(nhưng bị nghẽn dải)* | 0.0% |
| **5. `risk_management`** (`RiskManagementConfig`) | [`config/risk.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L9-L17) | **25** | 12 *(+3 trùng hoán vị)* | **13** | **52.0%** |
| **6. `circuit_breaker`** (`FlashCrashBreakerConfig`) | [`config/gatekeeper.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L56-L85) | **6** | 6 | **0** | 0.0% |
| *(Đã skip: `macro_regime`, `risk_base`, `anomaly`, `stoch_range`, `rsi_anomaly`, `macd`, `vol_ma`)* | Nhiều file | *0* | *0* | *0* | — |
| **TỔNG CỘNG TOÀN HỆ THỐNG** | | **139 Gen** | **119 Gen** | **20 Gen Chết** | **14.39%** |

---

### 1.2. Danh Sách Chi Tiết 20 Gen DNA "Chết" (`Dead / Orphaned Genes`) & Bằng Chứng Dòng Code

Mọi đột biến hoặc lai ghép của GA rơi vào 20 chiều dưới đây đều tạo ra **đạo hàm Fitness bằng 0 ($\frac{\partial \text{Fitness}}{\partial g_i} \equiv 0$)**, làm loãng xác suất đột biến (`mut_gene_rate`) và phá hỏng bộ nhớ đệm `FitnessCache` (vì 2 cá thể giống hệt nhau ở 119 gen sống nhưng khác nhau ở 20 gen chết vẫn có hash/gene khác nhau trong quần thể!):

| STT | Tên Gen DNA Đầy Đủ | Số Gen | Vị Trí Khai Báo `#[dna]` | Bằng Chứng Pháp Y Trong Codebase (Tại Sao Gen Chết?) |
| :---: | :--- | :---: | :--- | :--- |
| **1–2** | `indicators.rsi_reversal.period`<br>`indicators.rsi_reversal.timeframe` | **2** | [`config/indicators.rs:17-18, 113-119`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L17-L18) | Được tính toán mỗi chu kỳ tại [`sensors/mod.rs:103-104`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L103-L104) và lưu vào [`SensorIndicators.rsi_reversal`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/indicators.rs#L18), nhưng **không có bất kỳ dòng code nào trong toàn bộ dự án đọc trường `rsi_reversal`** (bản thân [`scanners/reversal.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs) chỉ dùng `price_z_score`, `mfi`, `bb_pct_b`). |
| **3–4** | `indicators.vwma.period`<br>`indicators.vwma.timeframe` | **2** | [`config/indicators.rs:48-49, 376-382`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L376-L382) | Được tính toán tại [`sensors/mod.rs:132`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L132) và lưu vào `SensorIndicators.vwma`, nhưng đã bị gỡ bỏ khỏi `AbsorptionScanner` (xem comment tại [`scanners/absorption.rs:102`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L102): *"Loại bỏ các cổng phụ rườm rà (MFI, VWMA)..."*). Không nơi nào khác đọc `vwma`. |
| **5–7** | `indicators.stoch_trend.d_period`<br>`indicators.stoch_trend.d_ma_type`<br>`indicators.stoch_trend.zone` | **3** | [`config/indicators.rs:244-253`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L244-L253) | Tại [`sensors/mod.rs:110-118`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L110-L118), lệnh `let (stoch_trend_k, stoch_trend_d, _, _, _) = ctx.stoch(...)` vứt bỏ hoàn toàn 3 đầu ra của `zone` (`_, _, _`). Còn `stoch_trend_d` tuy được lưu vào struct nhưng **không bao giờ được đọc** (tại [`scanners/trend_pb.rs:55`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L55) chỉ đọc duy nhất `stoch_trend_k`). |
| **8–11** | `stop_management.be_buffer_atr_trend`<br>`stop_management.be_buffer_atr_absorption`<br>`stop_management.be_buffer_atr_range`<br>`stop_management.be_buffer_atr_volatile` | **4** | [`config/risk.rs:135, 143, 151, 159`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L131-L160) | Tại [`risk/trailing.rs:224`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L224), cả 4 biến này được gán vào biến cục bộ có dấu gạch dưới `_be_buffer_mult` và **bị bỏ rơi hoàn toàn**, không tham gia vào bất kỳ phép tính nào bên dưới. |
| **12–15** | `stop_management.be_atr_trigger_trend`<br>`stop_management.be_atr_trigger_absorption`<br>`stop_management.be_atr_trigger_range`<br>`stop_management.be_atr_trigger_volatile` | **4** | [`config/risk.rs:132, 140, 148, 156`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L131-L160) | Tại [`risk/trailing.rs:224-285`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L224-L285), 4 biến này tính ra `be_trigger_mult` $\to$ `atr_required_gain` $\to$ `required_price_gain` $\to$ `_is_be_triggered`, nhưng biến `_is_be_triggered` đã bị vô hiệu hóa (thêm dấu `_`) khi nâng cấp lên *Tiered Profit Ratchet* tại dòng 331–333 (`// Phá bỏ bẫy Cổng Chờ Kép is_be_triggered`). |
| **16–18** | `stop_management.ttp_activation_roe`<br>`stop_management.ttp_callback_atr`<br>`stop_management.dynamic_tp_min_gain_pct` | **3** | [`config/risk.rs:245-257`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L245-L257) | Được khai báo cho tính năng `[FLAW-TSL.1: HYBRID TTP]`, nhưng tìm kiếm trên toàn bộ workspace cho thấy **0 lần xuất hiện** ngoài `config/risk.rs`! Tại [`risk/trailing.rs:191`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L191) chỉ có dòng comment tiêu đề `// 🚀 [FLAW-TSL.1: HYBRID TTP - NHÁNH B...]` rồi nhảy thẳng sang tính Tiered Ratchet mà chưa hề viết code cho 3 biến này! |
| **19** | `stop_management.default_sl_roe_cap` | **1** | [`config/risk.rs:109-111`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L109-L111) | Chỉ là giá trị dự phòng (fallback) khi `winning_scanner == None` ([`strategy.rs:175`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L175)) hoặc lệnh không có tag ([`risk/trailing.rs:83, 86`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L83-L86)). Trong Backtest/GA, 100% lệnh mở ra đều đi qua 1 trong 5 Scanners có `playbook_max_sl_roe` riêng, nên gen này **không bao giờ được kích hoạt trong GA**. |
| **20** | `stop_management.enable_re_entry_cooldown` | **1** | [`config/risk.rs:215`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L215) | **Lỗi nghiêm trọng:** Kiểu `bool` không có `#[dna(skip)]` nên bị macro tự động ánh xạ thành 1 gen DNA. Trong Backtest/GA ([`strategy.rs:160-162`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L160-L162)), chiến lược không kiểm tra biến này (gen chết 100% khi tối ưu). Nhưng khi đưa DNA ra Live/Paper, [`asset_actor.rs:276, 690`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/actors/asset_actor.rs#L690) lại đọc `stop_cfg.enable_re_entry_cooldown`! Do GA đột biến ngẫu nhiên biến này mà không bị phạt, **50% số bộ DNA chiến thắng sẽ có `enable_re_entry_cooldown = false`, làm tê liệt hoàn toàn lá chắn Cooldown khi chạy thực tế!** |

---

### 1.3. Các Dị Tật Cấu Trúc Khác Trong Không Gian Cảm Biến & DNA

Ngoài 20 gen chết kể trên, quá trình truy vết dòng dữ liệu (Data Lineage) còn phát hiện **3 dị tật ngầm** liên quan trực tiếp đến các trường vừa rút khỏi DNA:

1. **Lỗi Nhánh Chết Vĩnh Viễn (`Dead Branch Bug`) Do Bóng Ma `anomaly.z_score_threshold`:**
   - Dù `AnomalyScanner` đã bị rút khỏi `strategy.rs` và `anomaly` đã được comment `// #[dna(nest)]` tại [`config/tactical.rs:22`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L22), nhưng tại [`risk/trailing.rs:67-69`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L67-L69) vẫn còn đoạn code:
     ```rust
     let anomaly_threshold = config.tactical_sniper.anomaly.z_score_threshold;
     let current_anomaly = matrix.chaos_index.get(i).copied().unwrap_or(0.0);
     let is_volatile = current_anomaly > anomaly_threshold;
     ```
   - **Chứng minh toán học:** `matrix.chaos_index` được chuẩn hóa trong đoạn **`[0.0, 1.0]`** ([`matrix/regime.rs:138`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L138): `.clamp(0.0, 1.0)`), trong khi `anomaly.z_score_threshold` mặc định là **`2.5` (đơn vị Sigma)** ([`config/tactical.rs:614`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L614))!
   - Bất đẳng thức $\text{chaos\_index} \in [0.0, 1.0] > 2.5$ **luôn luôn SAI (`is_volatile == false` vĩnh viễn)**! Toàn bộ nhánh xử lý biến động mạnh (`is_volatile`) trong `RiskManager` đã bị chết lâm sàng do so sánh sai thứ nguyên (`[0, 1]` vs `Z-Score Sigma`).
2. **Đốt CPU Vô Ích Cho Các Chỉ Báo Đã Chết (`stoch_range`, `rsi_reversal`, `vwma`, `bb_middle_slope_adj`):**
   - Trong [`sensors/mod.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L103-L193), mỗi lần khởi tạo cá thể GA (`init_sensors`), hệ thống vẫn tính toán mảng toàn thời gian cho `stoch_range` (dòng 121–129), `rsi_reversal` (dòng 103–104), `vwma` (dòng 132), và chạy vòng lặp tính `bb_middle_slope_adj` (dòng 175–193) rồi `.clone()` sang `Matrix` ([`matrix/regime.rs:106`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L106)), dù **không một Scanner hay Gatekeeper nào đọc 4 đại lượng này**!
3. **Sự Dư Thừa Hoán Vị $3! = 6$ Lần Ở Bộ Ba `tsl_atr_tight`, `tsl_atr_normal`, `tsl_atr_loose`:**
   - Tại [`config/risk.rs:165-174`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L165-L174), 3 biến này có dải chồng lấn (`[1.2, 3.0]`, `[1.8, 4.0]`, `[2.5, 5.5]`), sau đó hàm [`enforce_tsl_hierarchy()`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L263-L273) sắp xếp lại thứ tự `tight <= normal <= loose` sau khi nạp DNA. Cách làm này khiến nhiều tổ hợp vector DNA khác nhau ánh xạ về cùng một bộ 3 số, tạo ra các vùng phẳng (plateaus) làm giảm hiệu quả lai ghép của GA (thay vì biểu diễn bằng 1 biến gốc `tight` và 2 biến độ lệch dương `delta_normal >= 0`, `delta_loose >= 0`).

---

## ⚡ Phần 2: Xung Đột Dải Tham Số DNA (`Self-Sabotaging DNA Ranges`) & Các Bẫy Toán Học Nội Tại

### 2.1. Bẫy Kẹp SL Trước Khi Định Cỡ (`clamp_sl_price` vs `calculate_dynamic_size`) — Thủ Phạm Số 1 Gây "Quét SL Liên Tục & Lỗ Nặng"

Hãy quan sát chuỗi thực thi vào lệnh tại [`strategy.rs:196-219`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L196-L219):
```rust
let initial_sl = RiskManager::clamp_sl_price(
    price, raw_sl, is_long, &self.config.risk_management.stop_management,
    playbook_max_sl_roe, self.config.risk_management.risk_base.max_leverage,
);
...
let size = RiskManager::calculate_dynamic_size(
    &self.config.risk_management.risk_base, price, initial_sl,
    confidence, current_natr, is_volatile, &self.config.arbiter,
);
```
Và đối chiếu với dải tham số DNA tại đòn bẩy mặc định `max_leverage = 20.0`:
- `playbook.max_initial_sl_pct` (ở cả 5 Scanners trong [`config/tactical.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L32)): Dải DNA là **`[0.04, 0.15]` (4% đến 15% ROE)**.
- Ở đòn bẩy `20x`, khoảng cách giá tối đa cho phép là:
  $$\text{cap\_price\_pct} = \frac{\text{max\_initial\_sl\_pct}}{\text{leverage}} = \frac{[0.04,\ 0.15]}{20.0} = [0.0020,\ 0.0075] \quad (\text{tức } \mathbf{0.20\% \text{ đến } 0.75\% \text{ giá!}})$$
- Trong khi đó, `stop_management.min_initial_sl_pct` ([`config/risk.rs:105`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L105)) lại được định nghĩa theo **% khoảng cách giá** với dải DNA **`[0.0015, 0.040]` (tức `0.15%` đến `4.00%` giá $\equiv$ `3%` đến `80%` ROE ở 20x!)**.

**Hệ quả thảm khốc (3 tầng lỗi chồng lên nhau):**
1. **Triệt tiêu 83.5% dải DNA của `min_initial_sl_pct`:**
   Tại [`risk/liquidation.rs:68-71`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L68-L71), nếu `effective_cap < min_pct` thì hàm trả về `None`. Vì `effective_cap <= 0.0075` (0.75% giá), nên bất cứ khi nào GA chọn `min_initial_sl_pct` trong khoảng **`(0.0075, 0.0400]` (chiếm 83.5% độ rộng dải DNA!)**, hàm `calculate_safe_sl_distance` luôn trả về `None`! Khi đó, [`risk/clamp.rs:77-91`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L77-L91) ép `effective_cap = cap_price_pct` (`0.20%..0.75%`) và đè `effective_min_pct = effective_cap * 0.50` (`0.10%..0.375%`). Toàn bộ gen `min_initial_sl_pct` từ `0.0075` đến `0.040` bị vô hiệu hóa hoàn toàn!
2. **Phá hủy hoàn toàn cơ chế `Dynamic De-leveraging` (`TODO-AUDIT-NEW-37`):**
   Tại [`arbiter/mod.rs:216-236`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L216-L236), chốt chặn `StructuralRiskVeto` đã được gỡ bỏ với triết lý: *"Khi cấu trúc thị trường rộng (raw_sl xa), không được hủy lệnh mà phải giữ SL cấu trúc và để `RiskManager` tự động thu nhỏ khối lượng vào lệnh (De-leverage)"*.
   **NHƯNG** vì [`strategy.rs:197`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197) gọi `clamp_sl_price` **TRƯỚC** `calculate_dynamic_size`:
   - Giả sử thị trường đang biến động, Scanner đặt `raw_sl` chuẩn cấu trúc cách Entry `1.5%` giá.
   - `clamp_sl_price` nhảy vào **cắt cụt `raw_sl` từ `1.5%` xuống còn `0.20%..0.75%` giá** (`initial_sl`)!
   - Tiếp theo, `calculate_dynamic_size` ([`risk/sizing.rs:34-40`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L34-L40)) nhận vào `initial_sl` (đã bị bóp nghẹt về $\le 0.75\%$ giá, tức $\text{sl\_dist\_pct} \times \text{leverage} \le 0.15$) và tính:
     $$\text{target\_margin\_fraction} = \min\left(\frac{\text{risk\_pct}}{\text{sl\_dist\_pct} \times \text{leverage}},\ \text{max\_cap\_fraction}\right) = \min\left(\frac{0.20}{\le 0.15},\ 0.25\right) \equiv \mathbf{0.25}$$
   - Vì $\frac{0.20}{\text{max\_initial\_sl\_pct}} \ge \frac{0.20}{0.15} = 1.333 > 0.25$ với **MỌI giá trị trong dải DNA `[0.04, 0.15]`**, hàm `calculate_dynamic_size` **bị mù hoàn toàn trước độ rộng SL thực tế** và luôn cấp kịch trần `25%` Margin (`5x` tài khoản) trước khi nhân hệ số confidence/natr!
3. **Kéo SL vào vùng nhiễu 1m (`0.20%` giá):** Khi GA chọn `max_initial_sl_pct = 0.04` (4% ROE ở 20x), khoảng cách từ Entry đến SL chỉ còn đúng **`0.20%` giá** — chỉ cần 1 cây nến 1m giật nhẹ là quét SL với khối lượng lớn!

---

### 2.2. Xung Đột Giữa `macro_regime.breakout_squeeze_threshold` và `tactical_sniper.momentum.squeeze_threshold`

Hãy đối chiếu điều kiện mở cổng của Gatekeeper và điều kiện kích hoạt của `MomentumIgnitionScanner`:

| Thành Phần | Tham Số & Dải DNA | Điều Kiện Toán Học | Nguồn Code |
| :--- | :--- | :--- | :--- |
| **Gatekeeper (`MarketRegime::Breakout`)** | `macro_regime.breakout_squeeze_threshold = 0.35` *(Cố định, `#[dna(skip)]`)* | Yêu cầu độ nén hiện tại **thấp**:<br>$\text{squeeze}[i] \le \mathbf{0.35}$ (và $\text{ADX} \ge 20$) | [`gatekeeper/regime.rs:47-59`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L47-L59)<br>[`config/gatekeeper.rs:25, 47`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L25) |
| **Arbiter Eligibility** | Phân quyền Scanner theo Regime | `MomentumIgnition` chỉ được chạy trong `Trending` hoặc `Breakout` (bị cấm ở `RangeBound`) | [`arbiter/eligibility.rs:9-58`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L9-L58) |
| **`MomentumIgnitionScanner`** | `momentum.squeeze_threshold`<br>Dải DNA: **`[0.10, 0.90]`** *(Default: `0.40`)* | Yêu cầu độ nén nến trước **cao**:<br>$\text{prior\_squeeze} = \max(\text{squeeze}[i-1], \text{squeeze}[i-2]) \ge \text{squeeze\_threshold}$ | [`scanners/momentum_ignition.rs:62-66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L62-L66)<br>[`config/tactical.rs:175-177`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L175-L177) |

> [!IMPORTANT]
> **Mâu thuẫn tự khóa (Self-Locking Paradox):**
> - Vì `bbands` và `keltner` tính `squeeze_intensity` chạy trên khung MTF (`5m`, `15m`, `1h`, `4h`), giá trị `squeeze[i]` và `squeeze[i-1]` trên nến `1m` gần như bằng nhau trong suốt 5–240 phút!
> - Khi GA chọn `momentum.squeeze_threshold` trong đoạn **`(0.35, 0.90]` (chiếm 68.75% dải DNA, bao gồm cả mức mặc định `0.40`!)**:
>   - Để Gatekeeper bật chế độ `Breakout`, thị trường phải có $\text{squeeze} \le 0.35$.
>   - Nhưng để `MomentumIgnitionScanner` phát tín hiệu, nó lại đòi $\text{prior\_squeeze} \ge 0.40..0.90$!
>   - Hai tập hợp $\{\text{squeeze} \le 0.35\}$ và $\{\text{squeeze} \ge 0.40..0.90\}$ **rời nhau hoàn toàn** (trừ đúng 1 phút chuyển giao nến MTF hiếm hoi nếu độ nén sụt thẳng từ $>0.40$ xuống $\le 0.35$)! Kết quả là `MomentumIgnitionScanner` gần như bị tê liệt trong chính chế độ `Breakout`!

---

### 2.3. Xung Đột Giữa `arbiter.min_confidence_threshold` và `tactical_sniper.*.min_activation_score`

1. **Vô hiệu hóa cơ chế chuẩn hóa `Dual-Pillar Confidence` (`TODO-AUDIT-H-03`):**
   - Trong [`arbiter/confidence.rs:26-40`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L26-L40), hàm `compute_calibrated_confidence(raw_score, s_min)` tính:
     $$C_{\text{final}} = 0.50 \times S_{\text{raw}} + 0.50 \times \frac{S_{\text{raw}} - S_{\min}}{1.0 - S_{\min}}$$
   - Công thức này được thiết kế để tạo sân chơi công bằng khi mỗi Scanner có một ngưỡng `min_activation_score` ($S_{\min}$) khác nhau trong DNA.
   - Tuy nhiên, tại [`config/tactical.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L35), `min_activation_score` của cả 5 Scanners đều đã bị **gỡ bỏ thuộc tính `#[dna]` và đóng đinh ở hằng số `0.05`** (xem dòng 502: `let min_act = 0.05;`)!
   - Thay $S_{\min} = 0.05$ vào công thức trên:
     $$C_{\text{final}} = 0.50 S_{\text{raw}} + 0.50 \left(\frac{S_{\text{raw}} - 0.05}{0.95}\right) = 1.0263 S_{\text{raw}} - 0.0263 \approx S_{\text{raw}}$$
   - Toàn bộ tầng `compute_calibrated_confidence` trở thành phép biến đổi tuyến tính vô nghĩa ($C_{\text{final}} \approx S_{\text{raw}}$).
   - **Lỗi lệch chuẩn ở `RangeOscScanner`:** Riêng tại [`scanners/range_osc.rs:102-104`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L102-L104), Scanner tự tính ngưỡng nội bộ `effective_min_score = 0.5 * (dead_zone + min_clv)` (có thể lên tới `0.5 * (0.45 + 0.85) = 0.65`), nhưng khi trả tín hiệu về Arbiter, [`arbiter/confidence.rs:16`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L16) lại vẫn đọc `config.tactical_sniper.range.min_activation_score` (`= 0.05`)!
2. **Bẫy Bóp Nghẹt Lệnh Khi `arbiter.min_confidence_threshold` Lên Cao (`[0.05, 0.50]`):**
   - Các Scanners tính điểm thành phần bằng hàm bão hòa [`sat_unbounded(x, thresh) = x / (x + thresh)`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/helpers.rs). Tại đúng ngưỡng kích hoạt $x = \text{thresh}$, hàm này chỉ trả về giá trị **$0.50$** (và nếu có 1 thành phần yếu hơn ngưỡng thì trung bình lồi `convex_combine` lập tức tụt xuống $0.25 - 0.40$).
   - Do đó, khi GA đẩy `arbiter.min_confidence_threshold` lên vùng `0.40..0.50` ([`config/arbiter.rs:12`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/arbiter.rs#L12)), nó hoạt động như một **van khóa tổng** chặn gần hết mọi tín hiệu thông thường, chỉ để lọt 4–6 cú giật cực đoan trong 30 ngày nhằm tối đa hóa Winrate/Drawdown ảo trên tập In-Sample!

---

### 2.4. "Hố Đen Warmup 5,760 Nến" (`WARMUP_SAFE_BARS`) Giữa Khung Thời Gian `indicators.rs` và Cổng OOS Validation

Đây là một phát hiện pháp y cực kỳ nghiêm trọng giải thích tại sao rất nhiều bộ DNA đạt điểm cao ở In-Sample nhưng lại trả về **`0 Trades, +0.00% Return`** khi kiểm định ở OOS Validation:

1. **Trong `config/indicators.rs`:**
   - Có **11 chỉ báo** cho phép GA chọn `timeframe = 4h` ($\equiv 240$ nến `1m`): `kama`, `adx`, `rsi_trend`, `rsi_reversal`, `rsi_momentum`, `bbands`, `keltner`, `stoch_trend`, `natr`, `mfi`, `vwma`, `dow_structure`, `impulse_wave`, `cmo_trend_wave`, `cmf_trend`.
   - Chu kỳ (`period`) của hầu hết các chỉ báo này có dải DNA từ **`[8, 80]`** (step `1.0`).
   - Khi một chỉ báo bất kỳ chọn `timeframe = 4h` (240 phút) và `period = P`, số nến `1m` cần để warmup chỉ báo đó là:
     $$\text{warmup\_bars} = P \times 240$$
     Với $P \in [25, 80]$, ta có $\text{warmup\_bars} \in [\mathbf{6,000},\ \mathbf{19,200}]$ nến `1m`!
2. **Sự bất đối xứng chết người giữa In-Sample (`Train`) và Out-Of-Sample (`Validation`) tại [`engine.rs:245-254`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L245-L254) và [`prospector_runner.rs:267-273, 457`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L267-L273):**
   - Trong tập **In-Sample Train** ($38,880$ nến `1m` $\approx 27$ ngày): `self.eval_start_bar` là `None`, nên [`engine.rs:250`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L250) kiểm tra:
     $$\text{is\_warmup\_overflow} = \text{warmup} \ge (38,880 \times 40\%) = \mathbf{15,552\text{ nến}}$$
     $\Rightarrow$ Mọi cá thể có $P \in [25, 64]$ trên khung `4h` ($\text{warmup} \in [6,000,\ 15,360] < 15,552$) đều **HỢP LỆ 100% trong lúc chạy GA In-Sample**, thậm chí còn có lợi thế vì bỏ qua được tới 10 ngày đầu (rút ngắn thời gian chịu rủi ro Drawdown!), nên rất dễ leo lên Top-K Champion!
   - Nhưng ngay khi Top-K Champion này bước sang kiểm định **OOS Validation** tại [`prospector_runner.rs:267-273`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L267-L273):
     ```rust
     const WARMUP_SAFE_BARS: usize = 5760;
     let val_start_idx = candles.len().saturating_sub(WARMUP_SAFE_BARS + val_span_bars);
     let validation_slice = candles[val_start_idx..].to_vec();
     ```
     Và tại dòng 457: `let eval_start_bar = validation_slice.len().saturating_sub(val_span_bars);` $\Rightarrow$ **`eval_start_bar = 5,760` nến!**
   - Khi gọi `diagnostic_backtest_with_eval` với `eval_start_bar = Some(5760)`, [`engine.rs:247`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L247) kiểm tra:
     $$\text{is\_warmup\_overflow} = \text{warmup} > \text{eval\_start} \iff \text{warmup} > \mathbf{5,760}$$
   - **KẾT QUẢ:** Mọi Champion có $\text{warmup} \in (5,760,\ 15,552)$ (tức bất kỳ chỉ báo nào trong 11 chỉ báo MTF rơi vào khung `4h` với `period >= 25`, chiếm **70.5% dải period `[8, 80]`**!) lập tức bị `engine.rs:254-293` đánh dấu `InfeasibleIndicator`, **ngắt ngang không chạy 1 nến OOS nào và trả về `trades = 0, return = 0.0%`**!
   - Sau đó, [`prospector_runner.rs:473-482`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L473-L482) thấy `val_trades == 0` liền in log:
     `🚨 [WFE GATE: REJECTED - INVALID OR DORMANT] ... OOS Val Return: +0.00% (Max DD: 0.00%, Trades: 0)`!

---

## 🎯 Phần 3: Giải Phẫu Động Cơ GA Optimizer (`ferro_trade` & `prospector_runner.rs`) & Bẫy Overfitting

### 3.1. Giải Phẫu Hàm Mục Tiêu (`Fitness Function`) — Tại Sao GA Luôn Chọn Bộ Gen "Ít Lệnh & SL Siêu Hẹp"?

Tại [`prospector_runner.rs:597-634`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L597-L634), hàm chấm điểm cá thể có lãi (`ret > 0.0 && n > 0.0`) được viết như sau:
```rust
pub fn calculate_enhanced_fitness_with_leverage(
    stats: &BacktestStats,
    _leverage: f64,
    _cfg: &FitnessConfig,
) -> f64 {
    let ret = stats.return_pct;
    let dd = stats.max_drawdown_pct.abs();
    let n = stats.n_trades as f64;
    let wr = stats.win_rate_pct / 100.0;
    if n == 0.0 { return -2000.0; }
    if ret > 0.0 {
        let n_scale = 1.0 - (-n / 4.0).exp();
        let quality = (ret / (dd + 2.0)) * (0.50 + wr);
        quality * n_scale
    } else { ... }
}
```

Hãy mổ xẻ **4 lỗ hổng toán học** của hàm mục tiêu này:

1. **Toàn bộ `FitnessConfig` bị bỏ quên (`_cfg` Dead Parameter):**
   - Ở dòng 92–113 của [`prospector_runner.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L92-L113), struct `FitnessConfig` đã được thiết kế rất kỹ với `slippage_rate = 0.0002`, `min_daily_frequency = 0.40` (tối thiểu ~11 lệnh / 27 ngày), `max_daily_frequency = 1.50`.
   - Nhưng ở dòng 599–600, tham số truyền vào lại bị đặt tên là `_leverage` và `_cfg` (có dấu gạch dưới) và **không hề được sử dụng một chữ nào bên trong hàm**!
2. **Hệ số bão hòa số lệnh $n_{\text{scale}} = 1 - e^{-N/4.0}$ quá lỏng lẻo:**
   - Với hằng số衰减 $\tau = 4.0$ trên cửa sổ 27 ngày (~38,880 nến 1m):
     - Chỉ cần $N = 4$ lệnh / 27 ngày (1 lệnh / tuần): $n_{\text{scale}} = 1 - e^{-1} = \mathbf{0.632}$.
     - Chỉ cần $N = 8$ lệnh / 27 ngày (1 lệnh / 3.4 ngày): $n_{\text{scale}} = 1 - e^{-2} = \mathbf{0.865}$.
     - Với $N = 12$ lệnh / 27 ngày: $n_{\text{scale}} = 1 - e^{-3} = \mathbf{0.950}$.
   - Trong không gian 139 chiều, việc GA vặn chặt các ngưỡng filter (`min_confidence_threshold`, `min_natr_threshold`, `z_score_threshold`) để **chỉ khớp đúng 4–8 lệnh trúng đỉnh/đáy trong 27 ngày quá khứ** là cực kỳ dễ dàng!
3. **Bất đối xứng của mẫu số $\text{MaxDD\%} + 2.0$ và tử số $(0.50 + \text{WR})$:**
   - Theo định nghĩa chuỗi thời gian, $\text{MaxDD\%} = \max_{t \in [0, T]} \text{DD}(t)$ là một **hàm đơn điệu không giảm theo số lệnh $N$** (càng giao dịch nhiều lệnh thực chất, xác suất gặp chuỗi 2–3 lệnh thua liên tiếp làm tăng $\text{MaxDD\%}$ càng tiến về 1).
   - Giả sử Chiến lược A (Bền vững) đánh $N = 35$ lệnh trong 27 ngày, $\text{WinRate} = 55\%$, lãi $+25\%$, $\text{MaxDD} = 8.0\%$:
     $$\text{Fitness}_A = \frac{25.0}{8.0 + 2.0} \times (0.50 + 0.55) \times (1 - e^{-35/4}) = 2.5 \times 1.05 \times 0.9998 = \mathbf{2.62}$$
   - Giả sử Chiến lược B (Overfit Sniper + Warmup 10 ngày đầu) chỉ đánh $N = 5$ lệnh may mắn trong 17 ngày còn lại, thắng 4 thua 1 ($\text{WinRate} = 80\%$), nhờ SL siêu hẹp `0.20%` giá (`4%` ROE) nên 1 lệnh thua chỉ mất `-1%` tài khoản ($\text{MaxDD} = 1.0\%$), tổng lãi chỉ cần $+12\%$:
     $$\text{Fitness}_B = \frac{12.0}{1.0 + 2.0} \times (0.50 + 0.80) \times (1 - e^{-5/4}) = 4.0 \times 1.30 \times 0.7135 = \mathbf{3.71 > 2.62}$$
   - **Kết luận toán học:** Hàm Fitness chấm điểm Chiến lược B (5 lệnh ăn may, lãi 12%) cao hơn Chiến lược A (35 lệnh bền vững, lãi 25%) tới **+41.6%**! Đó là lý do GA luôn hội tụ về các bộ DNA **bóp nghẹt số lệnh và ép SL cực hẹp** để triệt tiêu mẫu số $\text{MaxDD\%}$!
4. **Ràng buộc `WarmupMinTrades` (`5,760` nến đầu phải có $\ge 2$ lệnh) làm méo mó mẫu huấn luyện:**
   - Tại [`prospector_runner.rs:51-52, 332-335`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L332-L335), cấu hình `EarlyTerminationConfig` đặt `warmup_bars = 5760` (4 ngày đầu tiên ngay sau `start_bar`), `min_trades = 2`.
   - Trong [`engine.rs:426-445`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L426-L445), đúng tại nến `i == start_bar + 5760`, nếu `closed_trades.len() < 2`, cá thể lập tức bị giết (`WarmupStagnant`) và nhận điểm phạt!
   - Điều này có nghĩa là: Một cá thể phải giao dịch ít nhất 2 lệnh trong **4 ngày cổ xưa nhất của cửa sổ Train** (cách thời điểm hiện tại 23–27 ngày!), sau đó trong **23 ngày gần nhất** có thể chỉ cần đánh thêm 2–3 lệnh nữa là vẫn đạt điểm Fitness cao ngất ngưởng! Khi mang ra chạy OOS / Live ở ngày thứ 31, bộ DNA đó thực chất đang được tối ưu cho trạng thái thị trường của **4 tuần trước**!

---

### 3.2. Sự Sụp Đổ Thống Kê Khi Quần Thể $P = 100 < D = 139$ (`helios_optimizer_config.json`)

Hãy kiểm tra thông số cấu hình GA tại [`helios_optimizer_config.json`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/examples/helios_optimizer_config.json#L1-L40):
- **Tầng Scout (`scout_config`):** `population_size = 30`, `n_generations = 4`, `enable_multi_fidelity = true`.
  - Đặc biệt, tại [`prospector.rs:677-756`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/optimizer/prospector.rs#L677-L756), khi `enable_multi_fidelity == true`, tầng Scout **không hề chạy tiến hóa GA (không lai ghép, không đột biến)**, mà chỉ lấy ngẫu nhiên $N_{\text{init}} = 30 \times 2 = 60$ mẫu LHS trên cửa sổ ngắn 25% dữ liệu, lọc lấy 30% (18 cá thể) chạy trên toàn bộ cửa sổ rồi chọn Hotspot!
  - Lấy **60 điểm ngẫu nhiên** trong không gian **139 chiều** ($D = 139$) thậm chí không đủ tạo thành một đơn hình (Simplex cần tối thiểu $D + 1 = 140$ đỉnh)! Mật độ phủ không gian trên mỗi chiều là $60^{1/139} \approx \mathbf{1.030}$ (tức không khác gì tung xúc xắc mù!).
- **Tầng Worker (`worker_config`):** `population_size = 100`, `n_generations = 8`, `max_stale_generations = 4`, `mut_gene_rate = 0.35`.
  - Với `population_size = 100` và chỉ chạy tối đa `4–8` thế hệ trước khi dừng, kết hợp với `AdaptiveDynamic` đẩy `mut_gene_rate` lên tới `0.35` (đột biến cùng lúc $0.35 \times 139 \approx \mathbf{49\text{ gen}}$ trong một cá thể!), quá trình tối ưu hóa không thể hội tụ theo gradient cấu trúc mà biến thành **Random Search có nhớ (Elitism Random Walk)** — cá thể nào vô tình trúng một tổ hợp ngưỡng lọc né được các cây nến thua trong quá khứ sẽ lập tức chiếm ngôi Champion.

---

### 3.3. Nghịch Lý Cổng `WFE Gate` & Cái Bẫy `Cold Start Fallback` Tự Sát (`prospector_runner.rs`)

Hãy xem xét luồng kiểm định Out-Of-Sample (OOS 10% $\approx 3$ ngày = 4,320 nến) tại [`prospector_runner.rs:465-582`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L465-L582):

```rust
let is_oos_failed = val_trades == 0 || val_ret < 0.0 || val_dd > 15.0;
```
1. **Vi phạm tiêu chuẩn `Do No Harm Gate` (Mục 6.3 `GEMINI.md`):**
   - Quy chuẩn hệ thống ghi rõ: *"Ở các cửa sổ OOS ngắn hạn ($T \le 5\text{ ngày}$), nếu thị trường không có cơ hội rõ ràng... việc đứng ngoài bảo toàn 100% vốn ($N = 0, \text{Max DD} = 0.0\%$) được coi là Hành vi phòng thủ thông minh đạt chuẩn (SOLID PASS)"*.
   - Thế nhưng code tại dòng 473 lại phạt `val_trades == 0` là `REJECTED`!
2. **Sự đồng nhất của Top-5 Candidates & Bẫy `Cold Start Fallback`:**
   - Do `Prospector` chỉ xuất ra danh sách `champions` từ một vài job hội tụ quanh cùng một vùng cực trị (hoặc cả 5 cá thể đều dính lỗi `warmup > 5,760` nến như đã chứng minh ở Mục 2.4!), cả 5 ứng viên Top-K rất thường xuyên **cùng rớt cổng WFE Gate một lúc**.
   - Khi cả 5 ứng viên đều rớt (`deployed == false`):
     - **Ở Chu kỳ 1 (`Cold Start`, dòng 536–573):** Hệ thống kích hoạt `COLD START FALLBACK`, **bất chấp kết quả OOS vừa báo lỗi, ép nạp thẳng Candidate #1 (vốn vừa bị chứng minh là thua lỗ nặng hoặc liệt ở OOS!) vào chạy thật** và lưu đè vào SQLite (`save_prospector_result`)!
     - **Ở Chu kỳ 2+ (`Re-Optimization`, dòng 574–581):** Khi 5 ứng viên mới rớt WFE Gate, hệ thống giữ nguyên bộ DNA cũ (chính là bộ DNA lỗi từ `Cold Start` hoặc bộ DNA đã quá hạn từ nhiều ngày trước!). Và đến chu kỳ kế tiếp, [`run_optimization_cycle_smart_seed`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L150) lại lôi chính bộ DNA đó từ SQLite lên làm hạt giống `Smart Seed`!

---

## 🛠️ Phần 4: Bảng Tổng Hợp Đối Chất & Ma Trận Giải Pháp Khắc Phục Định Lượng

Để giải quyết triệt để từ gốc rễ mà không phá vỡ kiến trúc hiện tại, dưới đây là bảng đối chất các hạng mục cần phẫu thuật theo thứ tự ưu tiên sinh tử:

| Mã Lỗi | Hạng Mục Tổn Thương | Vị Trí File & Dòng Code | Hậu Quả Thực Tế Hiện Tại | Giải Pháp Phẫu Thuật Định Lượng (Remediation) |
| :---: | :--- | :--- | :--- | :--- |
| **RC-01** | **Thứ tự `clamp_sl_price` trước `calculate_dynamic_size` & Xung đột đơn vị SL** | [`strategy.rs:197-219`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197-L219)<br>[`config/risk.rs:105`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L105)<br>[`config/tactical.rs:32`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L32) | Kéo SL cấu trúc về sát `0.20%..0.75%` giá rồi đánh full size `25%` margin $\to$ Quét SL liên hoàn, mất tác dụng giảm đòn bẩy (`TODO-AUDIT-NEW-37`) và làm liệt 83.5% dải `min_initial_sl_pct`. | 1. Tính `calculate_dynamic_size` dựa trên khoảng cách SL cấu trúc thực tế (`raw_sl` chỉ chặn sàn `min_initial_sl_pct` và trần thanh lý `safe_liq_dist`), **hoặc** mở rộng trần SL cấu trúc và để `sizing` tự co giãn khối lượng sao cho $\text{Account Risk} = \text{Size} \times \text{SL\_Dist}$ không đổi.<br>2. Đồng bộ đơn vị giữa `min_initial_sl_pct` và `max_initial_sl_pct` (cùng theo Price % hoặc cùng theo ROE %). |
| **RC-02** | **Hố Đen Warmup 5,760 nến ở OOS Validation** | [`prospector_runner.rs:267`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L267)<br>[`engine.rs:245-254`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/engine.rs#L245-L254)<br>[`config/indicators.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs) | Mọi DNA dùng khung `4h` với `period >= 25` (`warmup >= 6,000 > 5,760`) thắng ở Train nhưng bị `engine.rs` ngắt ngang trả về `0 trades` ở OOS Validation! | 1. Tăng `WARMUP_SAFE_BARS` trong `prospector_runner.rs` lên tối thiểu **`19,200` nến** (để chứa đủ `80 * 240` nến `4h`), **VÀ/HOẶC** đồng bộ trần warmup trong Train bằng đúng `WARMUP_SAFE_BARS` thay vì `40% full_len`.<br>2. Giới hạn trần `period` khi chọn khung `4h` để tránh ngốn 13 ngày warmup. |
| **RC-03** | **20 Gen DNA Chết & Lỗi Lọt Lưới `bool` (`enable_re_entry_cooldown`)** | [`config/risk.rs:109, 131-160, 215, 245-257`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L131-L160)<br>[`config/indicators.rs:17, 48, 244-253`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L17) | Làm phình không gian tìm kiếm lên 139 chiều vô ích; tự động tắt ngầm Cooldown trong Live/Paper 50% số chu kỳ! | 1. Gắn `#[dna(skip)]` ngay lập tức cho `enable_re_entry_cooldown` trong `config/risk.rs:215`.<br>2. Gỡ bỏ hoặc gắn `#[dna(skip)]` cho 19 gen chết còn lại (`rsi_reversal`, `vwma`, `stoch_trend.d_period/d_ma_type/zone`, 8 gen `be_*_atr_*`, 3 gen `ttp_*`, `default_sl_roe_cap`), kéo `DNA_WIDTH` từ **139 xuống 119 gen** (và dọn sạch các phép tính thừa trong `sensors/mod.rs`). |
| **RC-04** | **Lỗi Nhánh Chết `is_volatile` Do So Sánh `chaos_index` (`[0, 1]`) Với `z_score_threshold` (`2.5`)** | [`risk/trailing.rs:67-69`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L67-L69) | `is_volatile` luôn bằng `false` (vì $[0.0, 1.0] > 2.5$ vô nghiệm), làm liệt toàn bộ cơ chế phòng vệ biến động cao trong `RiskManager`. | Đổi ngưỡng so sánh của `current_anomaly` (`matrix.chaos_index`) sang ngưỡng chuẩn hóa trong đoạn `[0.0, 1.0]` (ví dụ dùng `config.arbiter.chaos_veto_threshold * 0.85` hoặc hằng số `0.70`), tách biệt hoàn toàn khỏi `anomaly.z_score_threshold` đã chết. |
| **RC-05** | **Xung Đột `breakout_squeeze_threshold` (`0.35`) vs `momentum.squeeze_threshold` (`[0.10, 0.90]`)** | [`gatekeeper/regime.rs:47-59`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L47-L59)<br>[`scanners/momentum_ignition.rs:62-66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L62-L66) | Khóa cứng `MomentumIgnitionScanner` trong 68.75% dải DNA khi thị trường ở chế độ `Breakout`. | Hạ dải DNA của `momentum.squeeze_threshold` xuống `[0.10, 0.35]` để khớp với định nghĩa giải phóng nén của `Breakout`, hoặc đo `prior_squeeze` trên cửa sổ trễ đủ xa (N nến MTF trước khi bung nén) thay vì `i-1, i-2` trên nến 1m. |
| **RC-06** | **Hàm Fitness Thiên Vị "Ít Lệnh" & Bỏ Quên `_cfg: &FitnessConfig`** | [`prospector_runner.rs:597-634`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L597-L634)<br>[`prospector_runner.rs:332-335`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L332-L335) | Chọn các bộ DNA chỉ đánh 4–8 lệnh ăn may trong 27 ngày hoặc chỉ đánh trong 4 ngày đầu tiên (`WarmupMinTrades`) rồi ngủ đông 23 ngày cuối. | 1. Kích hoạt lại `FitnessConfig` trong hàm Fitness: tăng hằng số bão hòa số lệnh từ `4.0` lên theo `min_daily_frequency * days` (ví dụ $\tau = 12.0 \sim 15.0$ cho 27 ngày) để ép mẫu thống kê đủ lớn.<br>2. Bỏ kiểm tra `WarmupMinTrades` cứng ở 4 ngày đầu cổ xưa; thay bằng kiểm tra phân bố lệnh đều giữa các nửa cửa sổ (Temporal Consistency) hoặc trọng số thời gian ưu tiên nửa sau cửa sổ Train. |
| **RC-07** | **Nghịch Lý `WFE Gate` (`val_trades == 0`) & `Cold Start Fallback`** | [`prospector_runner.rs:473, 536-573`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L473) | Phạt oan các bộ DNA đứng ngoài an toàn (`0 trades, 0% DD`) ở OOS ngắn hạn, nhưng khi cả 5 ứng viên đều trượt lại nạp bừa Candidate #1 (kể cả lỗ nặng ở OOS) khi Cold Start! | 1. Tuân thủ đúng Mục 6.3 `GEMINI.md` (`Do No Harm Gate`): Chấp nhận `val_trades == 0 && val_dd == 0.0` (khi **không** bị `is_warmup_overflow`) là trạng thái phòng thủ hợp lệ (nhưng xếp độ ưu tiên sau các ứng viên có `val_trades > 0 && val_ret >= 0.0`).<br>2. Ở `Cold Start Fallback`, tuyệt đối KHÔNG nạp mù Candidate #1 nếu Candidate #1 bị `is_warmup_overflow` hoặc `val_dd > 15%`; phải chọn ứng viên có thiệt hại OOS thấp nhất (`max(val_ret - val_dd)`). |

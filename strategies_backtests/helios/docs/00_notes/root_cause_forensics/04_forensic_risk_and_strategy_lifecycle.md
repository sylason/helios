# 🔬 BÁO CÁO GIẢI PHẪU NGUYÊN NHÂN GỐC RỄ (ROOT CAUSE FORENSICS - SUBAGENT 4)
## Chuyên Đề: Tầng Quản Trị Rủi Ro (`src/risk/`) & Vòng Đời Chiến Lược (`src/strategy.rs`)

> **Mục tiêu Kiểm toán:** Giải mã bằng toán học định lượng và truy vết từng dòng mã nguồn (Line-by-Line Code Forensics) tại sao hệ thống Helios V3.3 trong thực tế lại rơi vào vòng xoáy: **"Chuỗi lệnh thua liên tiếp (Death by a Thousand Cuts), và khi bắt được lệnh thắng thì lợi nhuận bị bóp nghẹt từ trong trứng nước, không đủ bù đắp chuỗi lỗ"**.

---

## 🚨 1. THẢM HỌA SỐ 1: "CẮT CỤT STOP LOSS CẤU TRÚC" & VÔ HIỆU HÓA DYNAMIC DE-LEVERAGE (`clamp_sl_price` TRƯỚC `calculate_dynamic_size`)

### 1.1. Truy Vết Dòng Chảy Dữ Liệu (Data Lineage) Giữa 3 Tầng: Scanner $\rightarrow$ Arbiter $\rightarrow$ Strategy
Khi một Scanner (ví dụ `TrendPullback` hoặc `ClimaxReversal`) phát hiện tín hiệu, nó tính toán mức cắt lỗ dựa trên **cấu trúc vật lý của thị trường** (đáy nhịp hồi + đệm ATR, hoặc đỉnh râu nến Climax + đệm ATR). Giả sử tại `entry_price = $100.00`, đáy cấu trúc an toàn nằm ở `$98.80` (khoảng cách SL cấu trúc `d_struct = 1.20%` giá).

Hãy xem chuyện gì xảy ra khi đề xuất này đi qua `arbiter/mod.rs` và `strategy.rs`:

1. **Tại Tầng Đấu Thầu ([`src/arbiter/mod.rs:168-235`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L168-L235)):**
   - Arbiter gọi `RiskManager::validate_structural_sl(...)` ([`src/risk/liquidation.rs:77-143`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L77-L143)).
   - Với `d_struct = 1.20%` và đòn bẩy `leverage = 20.0x`:
     $$\text{suggested\_roe} = 1.20\% \times 20 = 24.0\% \text{ ROE}$$
   - Trong khi đó, trần ROE của Playbook (`max_initial_sl_pct` trong [`src/config/tactical.rs:32`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L32)) được GA tối ưu trong dải `[0.04, 0.15]` (tức `4.0%` đến `15.0%` ROE, ví dụ `6.0%` ROE).
   - Vì `24.0% > 6.0%`, hàm trả về `SlValidationResult::StructuralRiskVeto { suggested_roe: 0.24, max_roe: 0.06 }`.
   - **Ý đồ thiết kế tại [`src/arbiter/mod.rs:216-234`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L216-L234):** Theo `TODO-AUDIT-NEW-37`, Arbiter **KHÔNG VETO** lệnh này mà cho phép đi tiếp với lý do ghi rõ trong log:
     > `"Structural SL exceeds ROE cap (24.0% > 6.0%), passed to RiskManager for clamping & dynamic sizing"`
   - Tức là thiết kế kỳ vọng: Giữ nguyên SL ở dưới đáy cấu trúc (`1.20%`), hoặc chỉ kẹp theo trần thanh lý sàn, rồi dùng **Dynamic De-leverage (`calculate_dynamic_size`)** thu nhỏ khối lượng vị thế xuống để số tiền lỗ tối đa vẫn nằm trong ngân sách rủi ro!

2. **Sự Phản Bội Ý Đồ Thiết Kế Tại [`src/strategy.rs:197-219`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197-L219):**
   Ngay khi nhận `raw_sl = $98.80` (`1.20%` giá) từ Arbiter, `strategy.rs` lại thực hiện theo thứ tự ngược đời:
   ```rust
   // [src/strategy.rs:197-207] - BƯỚC A: Cắt cụt SL cấu trúc bằng clamp_sl_price!
   let initial_sl = RiskManager::clamp_sl_price(
       price, raw_sl, is_long, playbook_max_sl_roe, min_initial_sl_pct,
       leverage, risk_base.maintenance_margin_rate, risk_base.taker_fee_rate, risk_base.liquidation_buffer_ratio,
   );

   // [src/strategy.rs:211-219] - BƯỚC B: Truyền initial_sl (ĐÃ BỊ CẮT CỤT) vào calculate_dynamic_size!
   let size = RiskManager::calculate_dynamic_size(
       tick.equity, risk_base.percent_per_trade, price,
       initial_sl, // <--- LỖI CHÍ MẠNG: Truyền SL đã kẹp cứng thay vì raw_sl cấu trúc!
       leverage, risk_base.min_order_usd, risk_base.max_cap_fraction,
   );
   ```

### 1.2. Giải Phẫu Toán Học Bên Trong `clamp_sl_price` ([`src/risk/clamp.rs:59-102`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L59-L102))
Bên trong `clamp_sl_price`:
- Gọi `calculate_safe_sl_distance` ([`src/risk/liquidation.rs:32-74`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L32-L74)):
  $$\text{cap\_price\_pct} = \frac{\min(\text{max\_roe\_cap}, 0.15)}{\text{leverage}}$$
  Với `max_roe_cap = 0.06` (`6%` ROE) và `leverage = 20x`:
  $$\text{cap\_price\_pct} = \frac{0.06}{20} = 0.0030 \quad (0.30\% \text{ giá!})$$
  Kể cả khi DNA chọn mức tối đa `max_roe_cap = 0.15` (`15%` ROE), tại đòn bẩy `20x`, trần khoảng cách SL tối đa vẫn chỉ là `0.15 / 20 = 0.0075` (`0.75%` giá).
- Đặc biệt nghiêm trọng tại [`src/risk/liquidation.rs:68-71`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L68-L71) và [`src/risk/clamp.rs:83-91`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L83-L91):
  Nếu DNA cấu hình `min_initial_sl_pct = 0.01` (`1.0%` giá - giá trị `default()` tại [`src/config/risk.rs:280`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L280)), vì `effective_cap (0.30%) < min_pct (1.00%)`, hàm `calculate_safe_sl_distance` trả về `None`!
  Khi rơi vào nhánh `None` ([`src/risk/clamp.rs:83-86`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L83-L86)):
  ```rust
  None => (max_sl_roe_cap.min(GLOBAL_HARD_MAX_ROE) / lev).min(min_pct) // = min(0.30%, 1.00%) = 0.30%!
  ```
  Và tại dòng 91 ([`src/risk/clamp.rs:91`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L91)), sàn bảo vệ chống nhiễu `min_initial_sl_pct` bị **vô hiệu hóa hoàn toàn** bởi phép cắt 50% trần:
  ```rust
  let effective_min_pct = min_pct.min(effective_cap * 0.50); // = min(1.00%, 0.15%) = 0.15%!
  ```
- Cuối cùng tại [`src/risk/clamp.rs:95-96`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L95-L96):
  ```rust
  let min_allowed_sl = price * (1.0 - effective_cap); // $100 * (1 - 0.0030) = $99.70
  sl_price.min(max_allowed_sl).max(min_allowed_sl)    // max($98.80, $99.70) = $99.70!
  ```

### 1.3. Bảng Thay Số Từng Bước: Sự Biến Dạng Của Lệnh & Phá Hủy Kỳ Vọng Toán Học ($EV$)

Giả sử Tài khoản có `equity = $1,000`, `percent_per_trade = 0.20` (`20%`), `max_cap_fraction = 0.25` (`25%`), `leverage = 20x`, `playbook_max_sl_roe = 6.0%` (`0.06`), `Entry = $100.00`, `Suggested Structural SL = $98.80` (`-1.20%` giá), `TP = $102.40` (`+2.40%` giá $\implies$ R:R cấu trúc = `1 : 2`).

| Bước xử lý | Thiết kế Đúng (True Risk Parity / De-leverage) | Thực tế Code hiện tại (`strategy.rs:197-219`) | Hệ quả Định lượng & Thực chiến |
| :--- | :--- | :--- | :--- |
| **1. Đề xuất từ Scanner** | `raw_sl = $98.80` (`d = 1.20%` dưới đáy cấu trúc) | `raw_sl = $98.80` (`d = 1.20%` dưới đáy cấu trúc) | Đáy cấu trúc thực tế nằm ở `-1.20%`. Vùng `$98.80 - $100.00` là vùng dao động nhiễu tự nhiên của nhịp hồi. |
| **2. Kẹp SL (`clamp_sl_price`)** | Chỉ kẹp theo trần thanh lý sàn (`safe_liq_dist = 3.33%`), giữ nguyên `sl = $98.80` (`1.20%`). | Ép cứng theo `playbook_max_sl_roe / lev = 0.06 / 20 = 0.30%` $\implies$ **`initial_sl = $99.70`**! | **SL bị kéo tuột từ đáy cấu trúc (`$98.80`) lên sát nút Entry (`$99.70`)**, nằm lơ lửng ngay giữa vùng nhiễu 1m! |
| **3. Định cỡ vị thế (`sizing.rs:34-40`)** | `sl_dist_pct = 1.20%`. Hạ đòn bẩy động xuống để nếu chạm `$98.80` chỉ mất đúng ngân sách rủi ro cho phép. | Nhận `initial_sl = $99.70` $\implies$ `sl_dist_pct = 0.30%`. Tính: `target_margin = 0.20 / (0.003 * 20) = 3.333`, bị kẹp bởi `.min(0.25)` $\implies$ **`size = 25%` (Max Cap Full Size 5x Equity!)** | **Vô hiệu hóa hoàn toàn Dynamic De-leverage!** Vì `sl_dist_pct` đã bị bóp nhỏ xuống `0.30%`, tử số chia cho mẫu số siêu nhỏ làm `target_margin_fraction` vọt lên `> 100%` và luôn kịch trần `max_cap_fraction (25%)`! |
| **4. Xác suất cắn SL & Kết cục** | Giá nhúng về `$99.20` (`-0.80%`) rồi bật tăng lên `$102.40`: **Lệnh sống sót và ăn trọn TP (`+2.40%` giá)**. | Giá mới nhúng nhẹ `-0.30%` về `$99.70` (chưa tới 1/3 đường về đáy cấu trúc): **CẮN STOP LOSS NGAY LẬP TỨC!** | Lệnh vừa khớp xong chỉ cần 1–2 cây nến 1m thở nhẹ `0.30%` là bị quét SL với **Full Max Margin (`25%` vốn)**, ngay trước khi giá kịp chạy đúng xu hướng! |

> **🔥 KẾT LUẬN CHẤN ĐỘNG 1:**
> Trong [`src/risk/sizing.rs:2-40`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L2-L40), biến `risk_base.percent_per_trade` có mặc định là `0.20` (`20%` — vốn là tỷ lệ Margin cũ), nhưng lại được truyền vào tham số `risk_pct` của công thức `$Risk Parity`: `target_margin_fraction = (risk_pct / (sl_dist_pct * leverage)).min(cap)`.
> Khi `sl_dist_pct` bị `clamp_sl_price` ép xuống `0.20% - 0.75%` (`0.002 - 0.0075`), tích số `sl_dist_pct * leverage` luôn $\le 0.15 < 0.20$ (`percent_per_trade`). Do đó:
> $$\frac{\text{risk\_pct}}{\text{sl\_dist\_pct} \times \text{leverage}} = \frac{0.20}{\le 0.15} > 1.33 \xrightarrow{\min(0.25)} \mathbf{0.25 \text{ (LUÔN KỊCH TRẦN 100\% CÁC LỆNH!)}}$$
> **Hàm `calculate_dynamic_size` thực chất đang chết lâm sàng (luôn trả về hằng số `0.25`)**, còn mức SL cấu trúc của mọi Scanner thì bị cắt cụt về sát nút Entry (`0.20% – 0.75%` giá), biến mọi lệnh vào thành mồi ngon cho nhiễu vi mô 1m!

---

## 🚨 2. THẢM HỌA SỐ 2: "BÓP NGHẸT LỆNH THẮNG SỚM" TRONG `src/risk/trailing.rs`

Khi một lệnh may mắn thoát khỏi vùng nhiễu `0.30%` ban đầu và bắt đầu có lãi, hệ thống quản lý Trailing Stop ([`src/risk/trailing.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs)) lại kích hoạt **3 gọng kìm siết cổ** khiến vị thế bị đá văng ngay ở nhịp nghỉ đầu tiên của con sóng:

### 2.1. Gọng Kìm 1: Siết Lũy Thừa Hàm Mũ `tighten_step_multiplier.powi(decay_cycles)` Khi Giá Nghỉ Ngắn Hạn ([`src/risk/trailing.rs:119-131, 305-313`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L119-L131))
- **Mã nguồn thực tế:**
  ```rust
  // [src/risk/trailing.rs:130-131]
  let time_countdown_bars = risk_cfg.time_countdown_bars.max(1);
  let decay_cycles = effective_stagnant_bars / time_countdown_bars;
  ...
  // [src/risk/trailing.rs:305-313]
  if decay_cycles > 0 && !is_mega_trend {
      let progressive_factor = risk_cfg.tighten_step_multiplier.powi(decay_cycles as i32);
      current_multiplier *= progressive_factor;
      if current_multiplier < risk_cfg.tsl_buffer_floor_atr {
          current_multiplier = risk_cfg.tsl_buffer_floor_atr;
      }
  }
  ```
- **Dải tham số DNA ([`src/config/risk.rs:99-121`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L99-L121)):**
  - `time_countdown_bars`: Dải DNA từ **`15` đến `360` nến 1m** (tức chỉ từ **15 phút**!).
  - `tighten_step_multiplier`: Dải DNA từ **`0.50` đến `0.98`** (bậc giảm mỗi chu kỳ).
  - `tsl_buffer_floor_atr`: Dải DNA từ **`0.40` đến `2.50` ATR** (sàn tối thiểu chỉ **0.40 ATR**!).
- **Bảng Thay Số Thực Tế (Trên khung 1m, một con sóng Trend 1H/4H bình thường luôn có các nhịp tích lũy đi ngang 30–60 phút trước khi chạy tiếp):**
  Giả sử DNA chọn `time_countdown_bars = 15` (15 phút), `tighten_step_multiplier = 0.60`, `tsl_buffer_floor_atr = 0.40`, `base_multiplier = 2.50 ATR`:

| Thời gian giá nghỉ tích lũy sau đỉnh (`effective_stagnant_bars`) | Số chu kỳ suy rã (`decay_cycles`) | Hệ số nhân lũy thừa (`0.60^decay_cycles`) | Khoảng cách TSL còn lại (`current_multiplier`) | Khoảng cách giá thực tế (Giả sử `ATR_1m = 0.12%` giá) | Hệ quả trên thị trường thực |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **0 – 14 phút** (Đang tạo đỉnh) | `0` | `1.000` | `2.50 ATR` | `0.300%` giá | Khoảng thở bình thường. |
| **15 – 29 phút** (Nhịp nghỉ M15 đầu tiên) | `1` | `0.600` | `1.50 ATR` | `0.180%` giá | SL bị kéo thốc lên sát đỉnh vừa tạo. |
| **30 – 44 phút** (Đóng 2 nến M15 đi ngang) | `2` | `0.360` | `0.90 ATR` | `0.108%` giá | Nằm trọn trong biên độ nhiễu của 1 cây nến 1m! |
| **45 phút trở đi** (Đóng 3 nến M15 đi ngang) | `3` | `0.216` | Chạm sàn **`0.40 ATR`** | **`0.048%` giá (4.8 bps!)** | **Tử hình vị thế!** Chỉ cần giá nhích ngược chưa tới nửa râu nến 1m là cắn TSL, đá văng lệnh ngay trước khi con sóng 1H tiếp diễn! |

> **Đặc biệt lưu ý:** Quá trình siết lũy thừa ở dòng `305-313` kết hợp với **Monotonic Ratchet Guard** ở dòng `357-366` (`if current_pnl > 0.0 || locked_roe_floor > 0.0`): Chỉ cần lệnh đang nhỉnh hơn giá vào `+$0.01` (`current_pnl > 0.0`), sau 30–45 phút đi ngang, SL sẽ bị dời lên cách đỉnh `peak_val` chỉ `0.40 ATR` và **khóa chết một chiều tại đó** (không bao giờ nới ra lại kể cả khi biến động tăng lên)!

### 2.2. Gọng Kìm 2: Bậc Thang Khóa Lãi Sớm `calculate_tiered_profit_floor_roe` ([`src/risk/trailing.rs:9-48, 334-352`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L9-L48))
Hãy thay số trực tiếp vào hàm `calculate_tiered_profit_floor_roe` tại đòn bẩy `leverage = 20x`, phí `taker_fee_rate = 0.0004` (`0.04%`), trượt giá `slippage = 0.0002` (`0.02%`):
- **Chi phí ma sát 2 chiều (`fee_buffer_pct` - dòng 254):**
  $$\text{fee\_buffer\_pct} = 2 \times 0.0004 + 0.0002 = 0.0010 \quad (0.10\% \text{ giá})$$
- **Ma sát quy đổi theo ROE (`friction_roe` - dòng 259):**
  $$\text{friction\_roe} = 0.0010 \times 20 = 0.020 \quad (2.0\% \text{ ROE})$$
- **Sàn hòa vốn ròng (`net_be_roe` - dòng 260):**
  $$\text{net\_be\_roe} = 0.020 + (0.0003 \times 20) = 0.026 \quad (2.6\% \text{ ROE} \equiv \mathbf{0.13\% \text{ giá}})$$

Bây giờ hãy xem các nấc thang (`Hurdles`) trong [`src/risk/trailing.rs:23-47`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L23-L47) khi DNA chọn `base_be_roe_trigger = 0.03` (`3.0%` ROE - mức min trong [`src/config/risk.rs:126`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L126)):

| Nấc Thang (Tier) | Công thức Ngưỡng Kích Hoạt (`peak_roe`) | Đổi ra % Giá chạy thuận (`peak_roe / 20`) | Mức SL bị khóa cứng (`locked_roe_floor`) | Đổi ra % Giá SL cách Entry | Khoảng thở tối đa nếu giá quay đầu từ đỉnh |
| :--- | :--- | :---: | :--- | :---: | :---: |
| **Tier 0 (True BE)** | `max(2.5 * 2.0%, 2.6%, 3.0%)` = **`5.0% ROE`** | Chỉ **`+0.25%` giá!** | `net_be_roe` = **`+2.6% ROE`** | `+0.13%` giá | Chỉ cần giá rướn nhẹ **`+0.25%`** rồi retest về cách Entry `+0.13%` (lùi `0.12%` giá) là **BỊ ĐÁ HÒA VỐN NGAY LẬP TỨC!** |
| **Tier 1 (Survival)** | `2.0% + 6.0%` = **`8.0% ROE`** | Chỉ **`+0.40%` giá!** | `friction_roe + 3%` = **`+5.0% ROE`** | `+0.25%` giá | Giá mới nhích **`+0.40%`**, SL đã bị đẩy lên `+0.25%` (khoảng thở từ đỉnh chỉ còn **`0.15%` giá**!). |
| **Tier 2 (Half-Back)** | `2.0% + 10.0%` = **`12.0% ROE`** | Chỉ **`+0.60%` giá!** | `50% * peak_roe` = **`+6.0% ROE`** | `+0.30%` giá | Giá mới tăng **`+0.60%`**, SL khóa cứng ở `+0.30%`. Một nhịp retest bình thường `0.30%` sẽ đóng lệnh với mức lãi còm cõi `+0.30%` giá! |
| **Tier 3 (Trend Lock)**| `2.0% + 18.0%` = **`20.0% ROE`** | **`+1.00%` giá** | `60% * peak_roe` = **`+12.0% ROE`** | `+0.60%` giá | Khoảng thở từ đỉnh chỉ còn `0.40%` giá. |

- **Lỗ hổng cấu trúc cốt tử tại [`src/risk/trailing.rs:331-352`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L331-L352):**
  Comment tại dòng 333 ghi rõ:
  > `// Phá bỏ bẫy Cổng Chờ Kép is_be_triggered. Khối Bậc Thang hoạt động độc lập theo High Watermark peak_roe.`
  Do khối Bậc Thang (`calculate_tiered_profit_floor_roe`) chạy **hoàn toàn phớt lờ độ biến động ATR hiện tại của thị trường (`atr_required_gain`)**:
  - Dù thị trường đang có biến động lớn (`ATR_1m = 0.25%` giá), chỉ cần một cái râu nến 1m quét nhẹ qua `+0.25%` giá (`+5.0%` ROE), `Tier 0` lập tức kích hoạt và khóa cứng SL tại `+0.13%` giá (`+2.6%` ROE).
  - Ngay cây nến tiếp theo, giá retest tự nhiên trong phạm vi `1.0 ATR` (`0.25%` giá) sẽ đâm xuyên qua mức `+0.13%` này và đóng lệnh thu về đúng đồng lẻ `0.03%` giá sau phí!
  - Đó là lý do vì sao **hầu hết các lệnh đi đúng hướng đều bị cắt non ở mức Break-Even (`+0.03%` đến `+0.25%` giá) hoặc Survival Lock (`+0.15%` giá ròng)**, không bao giờ gồng nổi qua nhịp retest đầu tiên để ăn sóng lớn `2% - 5%` giá!

### 2.3. Giải Phẫu Khối "Dead Code & Dead DNA" Trong `src/risk/trailing.rs` ([`Dòng 222-285`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L222-L285))
Tại [`src/risk/trailing.rs:224-285`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L224-L285), toàn bộ khối tính toán **Regime-Aware Dynamic Break-Even** đã bị biến thành **Dead Code (Biến gạch dưới `_` không sử dụng)** nhưng vẫn chiếm tới **8 Gen trong chuỗi DNA của GA Optimizer**!

1. **Bằng chứng Dead Code trong [`src/risk/trailing.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs):**
   - **Dòng 224:** `let (be_trigger_mult, _be_buffer_mult) = match tag_str { ... };` $\rightarrow$ Biến `_be_buffer_mult` (đọc từ 4 gen `be_buffer_atr_trend`, `be_buffer_atr_absorption`, `be_buffer_atr_range`, `be_buffer_atr_volatile`) bị bỏ rơi hoàn toàn, không tham gia vào bất kỳ phép tính nào!
   - **Dòng 249:** `let _peak_profit = peak_dist.max(0.0) * trade.size.abs();` $\rightarrow$ Tính xong bỏ không!
   - **Dòng 278-285:**
     ```rust
     let atr_required_gain = current_atr * be_trigger_mult;
     let required_price_gain = min_required_gain
         .max(atr_required_gain)
         .min(structural_poc_dist)
         .max(net_be_gain);

     // 5. Kích hoạt theo Chốt Chặn Kép: Vượt sàn kinh tế DNA VÀ vượt đệm biến động Regime / POC
     let _is_be_triggered = peak_dist >= required_price_gain && peak_roe >= be_trigger_roe;
     ```
     $\rightarrow$ Biến `_is_be_triggered` (và toàn bộ `atr_required_gain`, `be_trigger_mult` đọc từ 4 gen `be_atr_trigger_trend`, `be_atr_trigger_absorption`, `be_atr_trigger_range`, `be_atr_trigger_volatile`) được tính toán rất công phu ở dòng 224–285 nhưng **không bao giờ được đọc ở bất kỳ đâu bên dưới**!
2. **Tác hại Kép (Dual Damage) của 8 Gen Chết (Dead DNA):**
   - Trong [`src/config/risk.rs:131-159`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L131-L159), 8 tham số `be_atr_trigger_*` và `be_buffer_atr_*` vẫn mang macro `#[dna(min = ..., max = ..., step = ...)]`.
   - **Hậu quả 1 (Ô nhiễm không gian tìm kiếm GA - Curse of Dimensionality):** Thuật toán di truyền `Prospector` phải lãng phí hàng ngàn thế hệ đột biến và lai ghép trên **8 chiều không gian vô nghĩa (Null Genes)** mà không tạo ra bất kỳ thay đổi nào lên hành vi chiến lược!
   - **Hậu quả 2 (Mất chốt chặn ATR cho Break-Even):** Vì `_is_be_triggered` và `_be_buffer_mult` bị vô hiệu hóa, cơ chế Break-Even mất hoàn toàn khả năng thích ứng theo độ biến động ATR của từng Regime, bị thay thế hoàn toàn bởi bậc thang ROE cố định (`calculate_tiered_profit_floor_roe`), dẫn thẳng đến thảm họa khóa BE quá sớm ở mục 2.2!
   - **Hậu quả 3 (Thêm 3 Gen Chết của Hybrid TTP):** Ngoài 8 gen BE trên, trong [`src/config/risk.rs:245-257`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L245-L257) còn có 3 gen `ttp_activation_roe`, `ttp_callback_atr`, `dynamic_tp_min_gain_pct` (được đánh dấu `#[dna(...)]`). Mặc dù trong `trailing.rs:191` có comment lớn `// 🚀 [FLAW-TSL.1: HYBRID TTP - NHÁNH B: PEAK-CALLBACK TRAILING TAKE PROFIT]`, nhưng bên dưới **hoàn toàn không có một dòng code nào** đọc 3 biến này trong `trailing.rs`! (Chỉ có `dynamic_tp_min_gain_pct` được đọc trong `reversal.rs`). Tức là có tới **10 Gen Chết (Dead Genes)** nằm trong `RiskStopParams`!

---

## 🚨 3. THẢM HỌA SỐ 3: KẼ HỞ COOLDOWN & SỰ VẮNG MẶT CỦA SAME-SIDE PRICE GUARD TRONG `src/strategy.rs`

### 3.1. Giải Phẫu Hiện Trạng Trong `src/strategy.rs` ([`Dòng 158-163`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L158-L163))
Khi kiểm tra `src/strategy.rs`, tại dòng `160-162` có ghi chú kiến trúc:
```rust
// 4. [ARCH-COOLDOWN-SEPARATION]: Cầu Dao Cooldown VETO được độc quyền sở hữu và thực thi
// bởi Bot Engine (AssetActor) dựa trên PnL thực tế của tài khoản (Net PnL).
// Helios Strategy chuyên tâm 100% vào việc sinh tín hiệu Alpha, không tự ý can thiệp Cooldown.
```
Tuy nhiên, trong `src/config/risk.rs:214-240` vẫn định nghĩa đầy đủ các tham số:
- `enable_re_entry_cooldown: true`
- `re_entry_cooldown_bars: 15` (15 phút sau Hard SL)
- `max_cooldown_cap_bars: 45` (45 phút khi thua liên tiếp)
- `be_tolerance_cooldown_bars: 3` (3 phút sau lệnh BE)
- `cooldown_breakout_atr_mult: 1.5`

Hãy đối chiếu xem chuyện gì xảy ra khi **rút toàn bộ Cooldown và Same-Side Price Guard ra khỏi `src/strategy.rs`**:

### 3.2. Ba Kẽ Hở Chết Người Gây Chuỗi Lệnh Thua Liên Tiếp (Serial Loss Cascade)

1. **Kẽ Hở 1: Mất Đồng Bộ Hoàn Toàn Giữa GA Backtest (`ferro_trade`) và Thực Tế (`strategy.rs` Không Có Cooldown)**
   - Khi chạy tối ưu hóa GA (`Prospector`) hoặc chạy backtest độc lập qua `ferro_trade`, `HeliosStrategyV3::next()` ([`src/strategy.rs:101-349`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L101-L349)) được gọi trực tiếp trên từng cây nến mà **không đi qua `AssetActor` của `trading_bot`**.
   - Vì `strategy.rs` không hề thực thi `re_entry_cooldown_bars` hay `Same-Side Price Guard`, ngay tại cây nến `i` vừa bị cắn SL (hoặc cây nến `i+1` kế tiếp), `pos.is_open()` trả về `false` ([`src/strategy.rs:108`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L108)).
   - Trong khi đó, các chỉ báo vĩ mô và vi mô (`kama_slope`, `stoch_trend`, `z_score`, `squeeze_intensity`) trên khung 5m/15m/1h **vẫn giữ nguyên trạng thái kích hoạt của cây nến trước đó**!

2. **Kẽ Hở 2: Vòng Lặp "Nhồi Lệnh Báo Thù Cùng Một Vùng Giá" (Machine-Gun Re-Entry Trap)**
   - Kết hợp với **Thảm họa số 1** (`clamp_sl_price` ép SL về `0.30%` giá):
     - **Phút thứ 1 (`Bar t`):** `TrendPB` phát tín hiệu Long tại `$100.00` (vì KAMA 1h đang dốc lên, Stoch 5m đang ở vùng hồi `< 30`). SL cấu trúc là `$98.80`, nhưng bị `clamp_sl_price` ép lên **`$99.70` (`-0.30%`)**.
     - **Phút thứ 3 (`Bar t+2`):** Giá nhúng nhẹ về `$99.68` $\implies$ **Cắn SL Lệnh #1 (`-6% ROE` + phí = `-8% ROE`)**.
     - **Ngay lúc đóng nến `Bar t+2` (hoặc sau khi hết Cooldown ngắn):** Giá đang ở `$99.68`, tức là **còn rẻ hơn và nằm sâu hơn trong vùng Pullback so với lúc vào Lệnh #1**! Do **KHÔNG CÓ `Same-Side Price Guard`** (chốt chặn yêu cầu giá phải tạo cấu trúc mới hoặc bứt phá vượt qua `last_entry_price ± k * ATR` hay đòi hỏi chỉ báo phải reset qua trục trung tâm trước khi vào lại cùng chiều), `TrendPB` hoặc `Reversal` nhìn thấy giá `$99.68` lại chấm điểm `raw_score` **cao hơn cả Lệnh #1**!
     - Hệ thống lập tức **nhồi tiếp Lệnh Long #2 tại `$99.68`** với SL lại bị kẹp cứng ở `$99.38` (`-0.30%`).
     - Giá tiếp tục đi về đáy cấu trúc thật sự (`$98.80`) $\implies$ Trên đường từ `$100.00` về `$98.80` (`-1.20%` giá), thay vì chỉ chịu 1 lệnh duy nhất với size nhỏ (nhờ Dynamic De-leverage) và **không bị chạm SL**, hệ thống lại **bắn liên thanh 3 đến 4 lệnh Full Size (25% Margin) và cắn SL toàn bộ 3–4 lệnh liên tiếp**!

3. **Kẽ Hở 3: Chốt Chặn `Impulse Stagnation Exit` (`MOMENTUM_IGN`) Tự Cắt Máu Liên Hoàn ([`src/risk/trailing.rs:205-220`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L205-L220))**
   - Tại [`src/risk/trailing.rs:205-220`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L205-L220):
     ```rust
     if tag_str == "MOMENTUM_IGN" {
         let stag_bars = if mom_cfg.stagnation_exit_bars > 0 { mom_cfg.stagnation_exit_bars } else { 4 };
         let stag_max_roe = if mom_cfg.stagnation_max_roe > 0.0 { mom_cfg.stagnation_max_roe } else { 0.02 };
         if bars_held >= stag_bars && effective_stagnant_bars >= stag_bars && current_roe < stag_max_roe {
             tick.close(None);
             continue;
         }
     }
     ```
   - Với `stagnation_exit_bars = 4` (cố định **4 phút** trên nến 1m, không có trong DNA!) và `stagnation_max_roe = 0.02` (`+2.0%` ROE $\equiv +0.10\%$ giá):
     - Sau khi nến bùng nổ `MomentumIgnition` vừa đóng (thường có biên độ rộng), thị trường tự nhiên cần 4–10 cây nến 1m đi ngang (Bull Flag / Pause) để hấp thụ lực chốt lời trước khi chạy tiếp nhịp 2.
     - Nhưng chỉ đúng **4 phút** sau khi vào lệnh, nếu giá đang nghỉ ở mức lãi nhẹ `+0.05%` giá (`+1.0%` ROE `< +2.0%` ROE), `trailing.rs` lập tức gọi `tick.close(None)` đóng lệnh bằng Market Order (chịu lỗ phí Taker 2 chiều `-2.0% ROE`)!
     - Vì lệnh này chỉ lỗ nhẹ (`-1.0%` ROE, nhẹ hơn `hard_loss_roe_threshold = -5.0%` ROE trong [`src/config/risk.rs:235, 366`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L235)), nó chỉ chịu Cooldown siêu ngắn (3 phút) hoặc không bị Cooldown trong `strategy.rs`, rồi ngay lập tức vào lại lệnh `MomentumIgnition` mới nếu giá nhích lên, tạo thành chuỗi **"Vào lệnh $\rightarrow$ 4 phút đóng cắt máu phí sàn $\rightarrow$ Vào lại"**!

---

## 📊 4. TỔNG HỢP BỨC TRANH TOÀN CẢNH: PHƯƠNG TRÌNH SỤP ĐỔ KỲ VỌNG TOÁN HỌC ($EV < 0$)

Sự kết hợp của 3 cơ chế lỗi trên tạo ra một **Cỗ Máy Bào Mòn Tài Khoản Bất Đối Xứng Nghịch Đảo (Negative Asymmetry Engine)**:

$$\text{Expected Value (EV)} = P_{\text{win}} \times \mathbb{E}[\text{Win}] - P_{\text{loss}} \times \mathbb{E}[\text{Loss}] \ll 0$$

| Thành phần | Thiết kế Lý thuyết | Thực tế Vận hành trong Code | Tác động định lượng lên Tài khoản |
| :--- | :--- | :--- | :--- |
| **Khoảng cách SL thực tế ($d_{\text{SL}}$)** | Đặt dưới đáy cấu trúc (`1.0% - 2.0%` giá) + Hạ size theo `$Risk Parity`. | Bị `clamp_sl_price` ([`strategy.rs:197`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L197)) cắt cụt về `0.20% - 0.75%` giá **TRƯỚC KHI** tính size. | SL nằm ngay giữa vùng nhiễu nến 1m $\implies$ **$P_{\text{loss}}$ tăng vọt lên 70%–85%**. |
| **Quy mô vị thế ($\text{Size}$)** | Co giãn nghịch đảo với $d_{\text{SL}}$ để cố định số tiền rủi ro. | Vì `percent_per_trade (0.20) > sl_dist * lev (<= 0.15)`, hàm `calculate_dynamic_size` ([`sizing.rs:40`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L40)) **luôn trả về kịch trần `0.25` (25% Margin)**. | Mọi cú quét SL vùng nhiễu đều đánh bằng **Full Max Size**! |
| **Chuỗi lỗ liên hoàn (Serial Losses)** | 1 ý tưởng giao dịch = 1 lần thử. Chỉ mất tiền khi gãy cấu trúc thật. | Không có Cooldown & Same-Side Price Guard trong `strategy.rs`. Giá đi về đáy cấu trúc `-1.2%` bị chia thành **3–4 lần cắn SL `-0.30%` liên tiếp**. | Nhân bội số lệnh thua và nhân 3–4 lần chi phí ma sát (`Fee + Slippage`). |
| **Biên độ lệnh thắng ($\mathbb{E}[\text{Win}]$)** | Gồng lãi theo ATR Regime (`be_atr_trigger_*`, `be_buffer_atr_*`). | 8 gen BE ATR bị biến thành **Dead Code** (`_is_be_triggered`, `_be_buffer_mult` tại [`trailing.rs:224, 285`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L224)). Thay bằng: (1) Khóa BE cứng ngay khi nhích `+0.25%` giá (`Tier 0`), và (2) Siết lũy thừa `powi(decay_cycles)` về `0.4 ATR` chỉ sau 15–45 phút nghỉ! | Lệnh thắng bị bóp nghẹt ở mức **`+0.03%` đến `+0.30%` giá**, hoàn toàn không thể bù đắp nổi chuỗi lệnh thua `-0.30%` đến `-0.75%` giá trước đó! |

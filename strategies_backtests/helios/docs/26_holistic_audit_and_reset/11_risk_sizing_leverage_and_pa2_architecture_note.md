# 📝 [NOTES] Phương Trình Sizing, Đòn Bẩy (`20x–50x`), Tiền Cọc (`10%`) & Hiện Trạng `PA 2`

> **Trạng thái:** `[NOTES — Kiến thức nền tảng & Đối chiếu hiện trạng code trước khi bước vào Chặng 1]`  
> **Ngày ghi chú:** 2026-12-12  
> **Liên kết trước đó:** [06_notes_leverage_budget_sizing_and_nuke_idea.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/06_notes_leverage_budget_sizing_and_nuke_idea.md)

---

## 1. Phương trình kế toán bất biến (4 biến buộc phải cân nhau)

Dù bạn giao dịch Crypto Futures, Forex hay Cổ phiếu có Margin, luôn tồn tại **1 đẳng thức kế toán không thể phá vỡ** giữa 4 biến số:

```text
Notional (Giá trị lệnh) = Equity * Margin% * Leverage
PnL_Loss (Tiền lỗ 1R)   = Equity * Risk%
                        ≈ Notional * (SL_price_pct + Friction_pct)
                        = Equity * Margin% * Leverage * (SL_price_pct + Friction_pct)
```

Rút gọn `Equity` ở hai vế, ta có **Quy luật sắt**:

```text
Risk% ≈ Margin% * Leverage * (SL_price_pct + Friction_pct)
```

Trong đó:
- `Effective_Leverage = Margin% * Leverage = Notional / Equity` (ví dụ `10% * 20x = 2.0x` vốn tài khoản).
- `Friction_pct = 2 * taker_fee_rate + slippage + spread`. Với mặc định ở [risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L91-L92) (`0.0004 * 2 + 0.0002`), `Friction_pct = 0.0010` (`0.10%` giá).

**Ý nghĩa thực tế:** Trong 4 đại lượng (`Risk%`, `Margin%`, `Leverage`, `SL_price_pct`), bạn **chỉ được chọn tự do tối đa 3 đại lượng**, đại lượng thứ 4 **bắt buộc phải thả nổi** theo phương trình trên.

---

## 2. Nếu khóa cứng CẢ 3 biến: `Leverage = 20x` + `Margin = 10%` + `Risk%` cố định

Khi bạn chốt cứng `Margin% = 10%` và `Leverage = 20x`, thì `Effective_Leverage = 2.0x` (`Notional = 120 USD` trên `60 USD` vốn). Lúc đó **trần `SL_price_pct` tối đa cho phép sẽ tự động bị khóa cứng** (vượt quá là VETO hoặc buộc giảm `Margin%`):

| Mức lỗ ròng `Risk%` / lệnh | Tiền lỗ trên vốn `60 USD` | Trần `SL_price_pct` tối đa (đã trừ `0.10%` ma sát) | Tương đương `1R_ROE` ở `20x` | Đánh giá khả thi với biên độ thực tế |
| :--- | :--- | :--- | :--- | :--- |
| **`1.5%`** (mặc định hiện tại) | `0.90 USD` | **`0.65%`** giá | `13.0% ROE` | **Rất chật** với coin biến động mạnh (dễ bị VETO hàng loạt hoặc râu quét nếu dùng `15m ATR`) |
| **`2.5%`** | `1.50 USD` | **`1.15%`** giá | `23.0% ROE` | **Cân bằng tốt nhất** nếu giữ cọc cứng `10%` ở `20x` |
| **`3.0%`** | `1.80 USD` | **`1.40%`** giá | `28.0% ROE` | **Thoáng thở**, nhưng chuỗi `10 lệnh thua` làm tụt `-26%` tài khoản |

### Tại sao `Risk-Parity` hiện tại tự động giảm `Margin%` dưới `10%`?
Trong [sizing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L53-L58), khi `SL_price_pct` phình lên `2.0%..2.87%` giá (`40%..57.3% ROE` như trong log `230430`), để **lỗ vẫn chỉ đúng `1.5%` vốn (`0.90 USD`)**, công thức `risk_based_notional = 0.90 / (SL% + 0.10%)` **buộc phải thu nhỏ giá trị lệnh** xuống còn `30..43 USD` (tức cọc thực tế tự co về **`2.5%..3.6%`**, nhỏ hơn mức trần `10%`).
- Điểm tốt: Tài khoản không cháy khi `1R` bị phình.
- Điểm dở: Lệnh có `SL` xa bất thường làm **tỷ suất sinh lời trên vốn tổng bị loãng nặng**, thắng `2R` cũng chỉ lãi `3%` tài khoản (`1.80 USD`), trong khi phí + trượt giá ăn vào tương đối lớn hơn.

---

## 3. Hai phương án giữ `Risk%` cố định + `Margin <= 10%` + `20x` mà vẫn phòng thủ tốt

| Tiêu chí | PA 1: Khóa cứng `Size = 10% cọc` + Hạ `Risk%` hoặc chấp nhận `VETO` khi `SL > SL_max` | PA 2: Giữ `Risk-Parity` + Bật `max_effective_leverage` + Sửa gốc `Initial SL (1R)` |
| :--- | :--- | :--- |
| **Cách chạy** | Luôn đi đúng `10%` ký quỹ (`120 USD` ở `20x`). Nếu `SL` do thị trường đòi hỏi `> SL_max` (VD `> 1.15%`) thì **VETO bỏ qua lệnh**. | `Notional = min(Risk_Budget / Total_Risk_Dist, Equity * max_effective_leverage)`. Sửa `Initial SL` từ gốc để `1R` phản ánh đúng biên độ cấu trúc của khung vào lệnh (tránh phình vô lý `40%–57% ROE`). |
| **Số tiền lỗ mỗi lệnh** | Đồng đều chỉ với lệnh có `SL == SL_max`; lệnh `SL` nhỏ hơn vẫn đi full `10%` cọc nên lỗ ít hơn. | **Đồng đều tuyệt đối mọi lệnh** (`1R` luôn bằng đúng `1.5%` hoặc `2.0%` vốn), bất kể `BTC`, `ETH`, `ADA`, `WIF` hay `Forex`. |
| **Hành vi khi coin êm vs coin giật** | Coin giật mạnh (`ATR` cao) bị VETO nhiều hoặc phải đổi cấu hình `Risk%` thủ công từng coin. | Coin giật -> tự giảm nhẹ cọc từ `10%` xuống `7–8%` để giữ nguyên lỗ `1R`; Coin êm -> chặn trần `max_effective_leverage` không cho `Size` phình quá lớn. |
| **Mức độ Universal** | Kém hơn ở đa tài sản vì `SL_max` theo `% giá` khó khớp đồng thời `Forex` (biên độ `0.2%`) và `Memecoin` (biên độ `1.5%`). | **Chuẩn Universal Truth**: Tự thích nghi theo độ biến động thực của từng tài sản mà không đổi luật. |

---

## 4. Khi nâng `Normal Leverage` lên `30x`, `40x`, `50x` thì phải đổi gì?

Nguyên tắc bất biến: **Thị trường không bao giờ thu nhỏ độ nhiễu (`ATR`) chỉ vì bạn tăng đòn bẩy từ `20x` lên `50x`.** Do đó **tuyệt đối không co `SL` theo đòn bẩy một cách mù quáng**, mà phải thay đổi **4 thành phần bảo vệ**:

1. **Co trần `max_margin_pct` nghịch đảo với `Leverage` thông qua `max_effective_leverage`:**
   - Mục tiêu giữ nguyên **Đòn bẩy hiệu dụng tối đa (`Notional / Equity`)**, ví dụ khóa `max_effective_leverage = 2.0` (`2.0x` vốn tài khoản):
   - Công thức tự động: `Effective_Max_Margin% = max_effective_leverage / Leverage`.
2. **Co trần thanh lý an toàn `safe_liq_dist` (đã có trong [liquidation.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L65-L96)):**
   - Theo code hiện tại: `lev <= 20.0 -> MMR = 1.00%`; `lev > 20.0 -> MMR = 0.65%`; `buf_ratio = 15%`; `friction = 0.10%`.
   - `safe_liq_dist = ((1.0 / lev) - MMR - friction) * (1.0 - 0.15)`.
3. **Tăng `friction_roe` & `net_be_roe` tuyến tính theo `Leverage` (hệ thống tự làm nếu giữ đơn vị `% giá` rồi nhân đòn bẩy):**
   - Chi phí 2 chiều `0.10%` giá ở `20x` là `2.0% ROE`, nhưng ở `50x` đã là **`5.0% ROE`** ngay lúc bấm nút vào lệnh.
4. **Hạ `max_sl_price_pct` (hoặc kiểm trần `ROE`) + Cân nhắc hạ `risk_per_trade_pct` nhẹ nếu gặp trượt giá mạnh:**
   - Hiện tại `max_sl_price_pct = 0.05` (`5%` giá) tại [risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L84) tương ứng `-100% ROE` ở `20x` và `-250% ROE` ở `50x` — vô nghĩa ở đòn bẩy cao vì đã bị `safe_liq_dist` chặn trước, và ở `20x` vẫn quá lỏng.

### Bảng đối chiếu thông số khi đổi `Normal Leverage` (`Equity = 60 USD`, `max_effective_leverage = 2.0`, `Risk% = 1.5%`)

| Normal Leverage | `MMR` nội suy (`liquidation.rs`) | Trần an toàn `safe_liq_dist` (`% giá`) | `max_margin_pct` hiệu dụng (nếu bật `max_eff_lev = 2.0`) | `Notional` tối đa (`USD`) | Ma sát 2 chiều (`% ROE`) | Nhận xét vận hành |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **`20x`** (Mặc định) | `1.00%` | **`3.32%`** | `10.00%` (`6.00 USD` cọc) | `120 USD` | `2.0% ROE` | Thoáng, ít bị rủi ro thanh lý trên Isolated Margin |
| **`30x`** | `0.65%` | **`2.20%`** | `6.67%` (`4.00 USD` cọc) | `120 USD` | `3.0% ROE` | Khả thi tốt nếu `Initial SL` giữ quanh `0.5%–1.5%` giá |
| **`40x`** | `0.65%` | **`1.49%`** | `5.00%` (`3.00 USD` cọc) | `120 USD` | `4.0% ROE` | Bắt đầu chật cho coin biến động mạnh (`1.5%` gần bằng `1R`) |
| **`50x`** | `0.65%` | **`1.06%`** | `4.00%` (`2.40 USD` cọc) | `120 USD` | `5.0% ROE` | **Rất rủi ro với râu quét/trượt giá**: mọi lệnh cần `SL > 1.06%` sẽ bị VETO; phù hợp hơn cho chiến lược cực ngắn hoặc tài sản biên độ hẹp (`BTC`, `Forex`) |

> [!IMPORTANT]
> **Mất đồng bộ cần biết ở hiện tại (`PA 2` chưa chạy đủ trong code):**
> 1. **`Risk-Parity` (`1.5%`, trần `max_margin_pct = 10%`)**: **ĐÃ CÓ** trong [sizing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L50-L58).
> 2. **`max_effective_leverage`**: Trường cấu hình **ĐÃ CÓ** tại [risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L67-L68) và [sizing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L60-L62), **NHƯNG đang để mặc định `0.0` (TẮT)** tại [risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L114) và chưa được khai báo trong [`RuntimeMarketContext`](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/strategy.rs#L13-L32). Khi không bật nó, nếu sau này bạn nâng `Normal Leverage` lên `50x` mà giữ `max_margin_pct = 10%`, trần Notional sẽ tự vọt lên `5.0x` vốn (`300 USD` trên `60 USD`) thay vì giữ `2.0x` (`120 USD`)!
> 3. **Sửa gốc `Initial SL (1R)`**: **CHƯA CÓ** — hiện vẫn đang tính `bb_mom_mid (1m..10m) ± sl_buffer_atr * atr_sl (cứng 15m)` tại [initial_sl.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/initial_sl.rs#L66-L76) và [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L187), là nguyên nhân trực tiếp đẩy `1R` phình lên `24%–57.3% ROE`.

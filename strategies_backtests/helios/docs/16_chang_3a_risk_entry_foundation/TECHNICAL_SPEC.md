# 📘 Đặc Tả Kỹ Thuật Chặng 3A: Nền Móng Vào Lệnh Risk V4 (Cụm 1 + Cụm 2)

> **Trạng thái:** Đang triển khai (Chặng 3A — Entry Risk Foundation)  
> **Phạm vi:** `strategies_backtests/helios` (Cụm 1: Liquidation Guard & Sàn SL động + Cụm 2: `$Risk Parity` sau ma sát, `src/risk/entry.rs`, gỡ 6 gen DNA thừa `97 -> 91`, sửa `cards.rs`, đồng bộ 5 Scanners & Arbiter) + `bot_engine/examples` (giữ biên dịch xanh).

---

## 1. Mục Tiêu Kiến Trúc

1. **Hỗ trợ phổ quát mọi đòn bẩy (`1x..2000x`) và mọi thị trường** (Spot/Stocks `1x`, Crypto Futures `2x..125x`, Forex `200x..2000x`, Token mệnh giá siêu nhỏ `$0.000010`).
2. **Triệt tiêu sàn SL cứng `0.15%` (`0.0015`) và gen DNA thừa `min_initial_sl_pct` + 5 gen `max_initial_sl_pct`:**
   - Tổng chiều DNA (`HeliosConfigV3::DNA_WIDTH`): **`97 -> 91`**.
   - Sàn SL tối thiểu dùng 1 nguồn sự thật duy nhất (`min_sl_dist_pct`).
3. **Định cỡ vị thế `$Risk Parity` sau ma sát hoàn chỉnh:**
   - Số tiền mất khi chạm SL (bao gồm cả phí 2 chiều và trượt giá/spread) luôn khớp `equity * risk_per_trade_pct * defense_scale`.
   - Khóa cứng `size_fraction <= 0.99` để tương thích với quy ước half-open `(-1.0..1.0)` trong `ferro_trade/src/broker/broker.rs`.
4. **Tách `prepare_entry_order` ra khỏi `strategy.rs`** sang module độc lập `src/risk/entry.rs`.

---

## 2. Công Thức Toán Học & Bất Biến

### 2.1. Ma Sát Hiệu Dụng & Sàn SL Tối Thiểu (`src/risk/liquidation.rs`)

$$\text{effective\_friction} = \max\Big(0.0,\ 2 \times \text{taker\_fee\_rate} + \max(\text{slippage\_allowance\_pct},\ \text{live\_spread\_pct})\Big)$$

$$\text{min\_sl\_dist\_pct} = \max\Big(\text{effective\_friction},\ \text{exchange\_min\_sl\_pct},\ 10^{-6}\Big)$$

### 2.2. Nội Suy MMR Theo Đa Thị Trường (`resolve_effective_mmr`)

- Nếu `configured_mmr` hữu hạn và $> 0.0$ -> tôn trọng 100%.
- Nếu `leverage <= 1.0` -> `0.0` (Spot / Cổ phiếu `1x` không có thanh lý cưỡng bức).
- Nếu `leverage > 125.0` -> `0.50 / leverage` (quy chuẩn Stop-Out 50% của Forex `200x..2000x`).
- Nếu `1.0 < leverage <= 125.0` -> Bảng Tier 1 Binance Futures:
  - `lev > 100.0`: `0.0040` (`0.40%`)
  - `lev > 50.0`: `0.0050` (`0.50%`)
  - `lev > 20.0`: `0.0065` (`0.65%`)
  - `<= 20.0`: `0.0100` (`1.00%`)

### 2.3. Khoảng Cách Thanh Lý An Toàn (`calculate_safe_sl_distance`)

- Với `lev <= 1.0`: trả về `Some(0.99)`.
- Với `lev > 1.0`:

$$\text{raw\_liq} = \frac{1.0}{\text{lev}} - \text{effective\_mmr} - \text{effective\_friction}$$

- Nếu $\text{raw\_liq} \le 0.0$ -> `None` (cấu hình đòn bẩy/MMR tự sát, từ chối giao dịch).

$$\text{safe\_liq} = \text{raw\_liq} \times (1.0 - \text{buf\_ratio}), \quad \text{buf\_ratio} \in (0, 0.50]$$

- Nếu $\text{safe\_liq} \le \text{min\_sl\_dist\_pct}$ -> `None` (không còn khoảng thở an toàn lớn hơn sàn chống nhiễu/ma sát).
- Ngược lại -> `Some(safe_liq.min(0.99))`.

### 2.4. Bảng Kiểm Chứng Số Thực Tế

| Kịch bản | Lev | Effective MMR | Friction | `min_sl_dist_pct` | `safe_liq` | Khả dụng |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Spot / Cổ phiếu (`min_order = 0`) | `1x` | `0.00%` | `0.10%` | `0.10%` | `99.0%` | Mở bình thường, `size <= 0.99` |
| Crypto chuẩn (`Binance`) | `20x` | `1.00%` | `0.10%` | `0.10%` | `3.315%` (`3.90% * 0.85`) | Mở bình thường |
| BTC Nuke Tier 1 (`configured_mmr = 0.004`) | `100x` | `0.40%` | `0.10%` | `0.10%` | `0.425%` (`0.50% * 0.85`) | Mở bình thường (`0.425% > 0.10%`) |
| Altcoin `100x` (`MMR = 1.0%`) | `100x` | `1.00%` | `0.10%` | `0.10%` | `-0.10% -> None` | Veto an toàn (`LiquidationRiskVeto`) |
| Forex (`MMR = 0`, `fee = 0`, `spread = 0.0001`) | `500x` | `0.10%` (`0.5/500`) | `0.01%` | `0.01%` | `0.0765%` (`0.09% * 0.85`) | Mở bình thường (`0.0765% > 0.01%`) |

### 2.5. Định Cỡ `$Risk Parity` Sau Ma Sát (`calculate_dynamic_size`)

- Điều kiện đầu vào: `equity > 0`, `entry_price > 0`, `sl_price > 0`, `leverage >= 1.0`, `risk_per_trade_pct > 0`, `min_order_usd >= 0` (cho phép `0.0` ở Forex/Stocks), mọi giá trị phải `is_finite()`.
- Khoảng cách SL thực tế: `sl_dist_pct = (entry_price - sl_price).abs() / entry_price` (`> 1e-12`, bỏ kẹp `.max(0.001)`).
- Tổng chi phí rủi ro mỗi USD danh nghĩa:

$$\text{total\_risk\_dist} = \text{sl\_dist\_pct} + \text{effective\_friction}$$

- Ngân sách rủi ro USD:

$$\text{risk\_usd} = \text{equity} \times \text{risk\_per\_trade\_pct} \times \text{defense\_scale}$$

- Quy mô danh nghĩa & Ký quỹ mục tiêu:

$$\text{target\_notional} = \min\left(\frac{\text{risk\_usd}}{\text{total\_risk\_dist}},\ \text{equity} \times \min(\text{max\_margin\_pct}, 0.99) \times \text{lev}\right)$$

- Áp trần bổ sung nếu được cấu hình (`> 0.0`):
  - `max_effective_leverage > 0.0` -> `.min(equity * max_effective_leverage)`
  - `max_notional_usd > 0.0` -> `.min(max_notional_usd)`
- Hậu điều kiện:
  - Nếu `min_order_usd > 0.0 && target_notional < min_order_usd - 1e-4` -> trả `0.0`.
  - Trả `(target_notional / (equity * leverage)).min(0.99)`.

---

## 3. Quy Tắc Tương Thích Ngược Serde

- `RiskBaseParams`:
  - `max_margin_pct` có `#[serde(default = "default_max_margin_pct", alias = "max_cap_fraction")]`.
  - `risk_per_trade_pct` **KHÔNG** dùng `alias = "percent_per_trade"` để tránh hiểu nhầm giá trị cũ `0.20` (20% ký quỹ) thành rủi ro 20% vốn/lệnh.
  - Vì không bật `#[serde(deny_unknown_fields)]`, các file JSON Champion cũ chứa `percent_per_trade`, `nuke_leverage`, `sl_min_dist_pct`, `base_lot_size`, `min_initial_sl_pct`, `max_initial_sl_pct` vẫn deserialize sạch.

# 🏗️ 04. Bản Thiết Kế Tái Khởi Động (Helios Minimal V4), Kế Hoạch Ablation & TODO

> **Triết lý Cốt lõi:** Không tin vào bất kỳ giả định nào chưa có đối chứng thực nghiệm (**Null Hypothesis**). Phải chứng minh được **chiến lược tĩnh (Static DNA, không GA)** có lợi thế ròng sau phí trên khung thời gian đủ lớn trước khi cho phép GA Optimizer tham gia thích nghi.

---

## 1. Bảng Đối Chất Thiết Kế: Tiếp Tục Vá V3 (Round 6) vs Reset Về Helios Minimal V4

| Tiêu chí | Phương án A: Tiếp tục Vá V3 (Round 6) | Phương án B: Reset Về Helios Minimal V4 (Khuyến nghị) |
| :--- | :--- | :--- |
| **Ưu điểm** | Không phải viết lại cấu trúc; tận dụng ngay 247 unit tests hiện có. | Cắt đứt hoàn toàn vòng xoáy 68-DNA / 81 gates; giảm ma sát phí từ `23%–52%` xuống `5%–12%` của 1R; khôi phục `$Risk Parity`; sửa tận gốc WFE Overfit. |
| **Khuyết điểm** | Không giải quyết được 6 lỗi hệ thống; càng thêm chốt chặn càng giết hết lệnh hoặc đẩy GA overfit nặng hơn (đã chứng minh qua R3 -> R4 -> R5). | Tốn công dựng Ablation Baseline và viết lại lõi chiến lược tinh gọn (nhưng ít dòng code hơn V3 gấp 3–4 lần). |
| **Edge Cases & Rủi ro** | Mất thêm nhiều tuần chạy log nhưng OOS vẫn lỗ âm thầm; đánh mất niềm tin vào hệ thống. | Khung `5m/15m` sẽ có ít lệnh hơn khung `1m` $\rightarrow$ cần chạy kiểm chứng trên cửa sổ OOS dài (`30–60` ngày) và đa tài sản (`>= 3` coin) để đủ ý nghĩa thống kê. |

---

## 2. Kiến Trúc Đề Xuất: Helios Minimal V4

### 2.1. Khung Thời Gian & Kinh Tế Ma Sát (Execution Timeframe)
- **Đổi từ `1m` sang `5m` hoặc `15m`** (sẽ chốt bằng thực nghiệm Ablation ở Bước 1).
- **Mục tiêu kinh tế:** Khoảng `1R` (SL) trung bình đạt `0.8%–2.0%` giá $\rightarrow$ phí khứ hồi `0.10%` chỉ còn chiếm **`5%–12.5%` của `1R`** (thay vì `23%–52%` như ở `1m`).

### 2.2. Ngân Sách DNA Cứng: `<= 14–18` Gene Trực Giao
- **Macro Regime (3 gene):** `regime_period`, `trend_er_min`, `chaos_vol_max`.
- **Playbook 1 — Trend Continuation / Breakout (4–5 gene):** `trend_lookback`, `entry_pullback_or_breakout_z`, `vol_confirm_min`, `sl_atr_mult`.
- **Playbook 2 — Controlled Mean Reversion (4–5 gene):** `range_lookback`, `band_entry_z`, `min_box_atr`, `sl_atr_mult` *(tuyệt đối KHÔNG bắt dao rơi `-5σ` khi `Chaos` cao)*.
- **Trailing & Exit (3–4 gene):** `be_trigger_r`, `trail_atr_mult`, `max_stagnant_bars`.
- **Bất biến kinh tế (KHÔNG đưa vào DNA):** `RISK_PER_TRADE_PCT` (`1.0%–1.5%` vốn), `min_notional` (`\$21`), `friction_buffer`, `ISOLATED Margin`, `Monotonic Ratchet Guard`.

### 2.3. Quản Trị Rủi Ro Chuẩn `$Risk Parity`
- Khôi phục công thức định cỡ vị thế theo rủi ro đô la cố định:
  $$\text{Qty} = \frac{\text{Equity} \times \text{RISK\_PER\_TRADE\_PCT}}{\text{SL\_Distance\_Price}}$$
- **Fail-Closed Veto:** Nếu $\text{Qty} \times \text{Entry\_Price} < \text{min\_notional}$ (hoặc vượt trần ký quỹ Isolated) $\rightarrow$ **từ chối vào lệnh**, tuyệt đối không tự ý bóp size hay tăng rủi ro ngầm.
- **Sàn thở TSL:** Khoảng cách từ đỉnh giá đến TSL không bao giờ nhỏ hơn `1.0 * ATR` của khung thực thi (tránh lặp lại lỗi cắt non `#002`).

### 2.4. Sửa Tận Gốc Cỗ Máy Tối Ưu Hóa (`ProspectorRunner`)
- **Tách biệt chu kỳ Re-Opt:** Tăng từ `4h` lên **`24h–72h`** để phá vỡ mức trùng lặp dữ liệu `99.55%`.
- **Cửa sổ Validation WFE:** Tăng từ `3` ngày lên **`7` ngày** (hoặc `10` ngày với khung `15m`).
- **Bộ lọc & Chấm điểm WFE bắt buộc:**
  - Hard Gate: `val_trades >= 5` (triệt tiêu hoàn toàn hiện tượng 1-lệnh ăn may).
  - Score: $\text{OOS\_Score} = \frac{\text{val\_ret}}{\lvert \text{val\_dd} \rvert + \text{smooth}} \times \sqrt{\text{val\_trades}}$.
- **Kiểm soát Smart Seeding:** Tắt hoặc giảm mạnh khi cửa sổ dữ liệu còn overlap cao; sửa log banner hiển thị đúng tỷ lệ thực tế.

---

## 3. Kế Hoạch Thực Nghiệm Ablation Baseline (Bắt Buộc Chạy Trước Khi Code V4)

Mục tiêu: Chứng minh **tín hiệu gốc có thực sự tạo ra lợi nhuận hay không** trước khi đụng vào GA Optimizer.

| Thí nghiệm | Cấu hình | Biến số Đo lường | Điều kiện Đạt (Pass Gate) |
| :--- | :--- | :--- | :--- |
| **Exp 1: Null Hypothesis (Static DNA, NO GA)** | Giữ 1 bộ tham số trung tính cố định (không tối ưu hóa), chạy thuần trên `BTCUSDT`, `ETHUSDT`, `SOLUSDT` trong **60 ngày OOS**. | Net Return, Profit Factor, Max DD, số lệnh, `Friction / 1R`. | Xác định được khung thời gian (`1m` vs `5m` vs `15m`) có tỷ lệ `Friction / 1R <= 12%` và độ ổn định tốt nhất. |
| **Exp 2: Per-Playbook Isolation** | Chạy độc lập từng Playbook (`Trend` riêng, `Range/MeanRev` riêng) trên khung thời gian thắng ở Exp 1. | Winrate, Expectancy (`R`), phân phối MFE/MAE theo `R`. | Mỗi Playbook phải có Expectancy trước tối ưu không bị âm nặng và không có hiện tượng ngược pha Confidence. |
| **Exp 3: `$Risk Parity` vs Fixed Margin** | So sánh cùng bộ tín hiệu Exp 2 với `1.5%` `$Risk Parity` và `10%` Fixed Margin. | Max DD, phân tán lỗ/lệnh (`std` của PnL thua). | Lỗ mỗi lệnh `HARD_SL` đồng đều quanh mức `1.0R` (`~\$0.90`). |
| **Exp 4: Bật GA Đã Sửa WFE** | Bật `ProspectorRunner` mới (`val_trades >= 5`, `sqrt(N)`, Re-Opt `24h–72h`) với `<= 18` gene DNA. | Tỷ lệ chuyển hóa OOS/IS (WFE Ratio), độ ổn định trên 3 tài sản. | OOS vượt trội hoặc ổn định hơn Static Baseline ở Exp 1 mà không bị sập WR. |

---

## 4. Lộ Trình `TODO` (Baby Steps)

### Pha 0: Thống nhất Chiến lược & Đóng băng V3
- [ ] Người dùng duyệt báo cáo kiểm toán (`docs/26_holistic_audit_and_reset/`).
- [ ] Xác nhận dừng hẳn Vòng 6 vá víu trên bộ khung 68-DNA hiện tại.

### Pha 1: Dựng & Chạy Thực Nghiệm Ablation Baseline (Không GA)
- [ ] Viết harness kiểm chứng độc lập (Static DNA, so sánh `1m` vs `5m` vs `15m`, 60 ngày, 3 cặp `BTCUSDT`/`ETHUSDT`/`SOLUSDT`).
- [ ] Ghi nhận kết quả thực nghiệm (Null Hypothesis) và chọn khung thực thi chính thức (`5m` hay `15m`).

### Pha 2: Sửa Lỗi Hạ Tầng Đo Lường & Tối Ưu Hóa (Độc lập với Strategy)
- [ ] Sửa lỗi hiển thị `Position Size` ở [cards.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/telemetry/cards.rs#L287-L288) và thêm chỉ số `friction_to_1r_pct`, `risk_usd`.
- [ ] Sửa `ProspectorRunner`: thêm `val_trades >= 5`, nhân $\sqrt{N}$ vào `calculate_oos_quality_score`, sửa banner Smart Seeding, mở rộng Re-Opt `24h–72h` và WFE `7d`.
- [ ] Khôi phục `$Risk Parity` nối dây `RISK_PER_TRADE_PCT` vào `sizing.rs` kèm Fail-Closed Veto.

### Pha 3: Xây Dựng Helios Minimal V4 (`<= 14–18` DNA)
- [ ] Thiết kế đặc tả chi tiết & chạy `/helios-debate` + `/helios-audit` cho 2 Playbook trực giao (*Trend* + *Controlled Mean Reversion*) và TSL 3–4 gene.
- [ ] Triển khai theo từng bước nhỏ (Baby Steps), chạy full unit test (`cargo test --jobs 1`).
- [ ] Chạy Walk-Forward 60 ngày trên `BTCUSDT`, `ETHUSDT`, `SOLUSDT` đối chứng trực tiếp với Static Baseline của Pha 1.

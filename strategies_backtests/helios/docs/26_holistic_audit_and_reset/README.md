# 🩺 Báo Cáo Kiểm Toán Toàn Diện & Tái Thiết Kế Helios (Holistic Audit & Architectural Reset)

> **Ngày lập báo cáo:** 2026-12-01  
> **Phạm vi kiểm toán:** Log thực nghiệm Round 5 (`run_walk_forward_smart_seed_20261201_093716`), đối chiếu liên vòng **R3 -> R4 -> R5**, và soi chiếu toàn bộ mã nguồn `helios`, `prospector_runner.rs`, `ga_worker.rs`.  
> **Kết luận thẳng thắn (Anti-Sycophancy):** **DỪNG NGAY Vòng 6 vá víu.** Kết quả càng sửa càng tệ không phải do thiếu thêm bộ lọc, mà do hệ thống đang mắc **6 lỗi kiến trúc mang tính hệ thống** (68-DNA quá tải, cỗ máy Overfit 3 bánh răng ở WFE/GA, ma sát phí 1m ăn mất 23%–52% của 1R, mất cân bằng `$Risk Parity`, `Reversal` ngược pha, và 81 chốt chặn giết chết 2/5 scanner).

---

## 📊 1. Bảng Đối Chiếu Suy Thoái Qua 3 Vòng Thực Nghiệm (ETHUSDT, Base \$60, 20x, Fee 0.04%)

| Chỉ số Thực nghiệm | Round 3 (`20261129_201013`) | Round 4 (`20261130_155435`) | Round 5 (`20261201_093716`) | Chiều hướng |
| :--- | :---: | :---: | :---: | :--- |
| **Tổng lệnh đóng** | 26 (`13W / 13L`) | 6 (`1W / 5L`) | 8 (`2W / 6L`) + `#009` mở (`-\$0.54`) | Giảm tần suất mạnh |
| **Winrate (Closed)** | `50.0%` | `16.7%` | `25.0%` | Suy thoái nặng |
| **Net Realized PnL** | `-\$2.20` (`-3.67%`) | `-\$4.34` (`-7.23%`) | `-\$2.75` (`-4.59%`) | Lỗ liên tiếp 3 vòng |
| **Tổng Equity cuối** | `\$57.80` | `\$55.66` | `\$56.66` (`-5.57%`) | Mòn vốn đều |
| **Tỷ lệ dính `HARD_SL`** | `12 / 26` (`46.2%`) | `5 / 6` (`83.3%`) | `6 / 8` (`75.0%`) | Quá cao do SL 1m hẹp |
| **`ABSORPTION` Trades** | `4` (`4W`, `+\$4.33`) | Giảm mạnh | **`0` (Bị giết sạch)** | Mất nguồn lợi nhuận cũ |
| **`MOMENTUM_IGN` Trades** | Có tín hiệu | Giảm mạnh | **`0` (Bị giết sạch)** | Mất động cơ breakout |
| **`REVERSAL` Trades** | `0` | Có lệnh lỗ | `2` đóng (`0W/2L`, `-\$1.60`) + `#009` (`-\$0.54`) | Bắt dao rơi `-5σ` |
| **Arbiter Veto / Conflict / Liq Clamp** | `0 / 0 / 0` | `0 / 0 / 0` | `0 / 0 / 0` (`9/9` Sole proposal) | Dead code thực tế |

---

## 🔥 2. Tóm Tắt 6 Nguyên Nhân Gốc Rễ Mang Tính Hệ Thống

1. **Vòng Xoáy Vá Víu & Lời Nguyền 68 Chiều DNA:** `helios` hiện phình to thành **68 gene DNA** và **81 chốt chặn cứng `return None;`** trải khắp 5 scanner, cùng nhiều chỉ báo tính trùng lặp (`kama_trend/reversal`, `price_z_trend/reversal`, `bbands/bbands_momentum`, `atr_sl/atr_signal`). Với 15–100 lệnh In-Sample, tỷ lệ chỉ là **`0.22–1.5` lệnh/gene** (chuẩn định lượng cần $\ge 15\text{–}30$ lệnh/gene).
2. **Cỗ Máy Overfitting 3 Bánh Răng (`prospector_runner.rs` + `ga_worker.rs`):**
   - `calculate_oos_quality_score` không nhân trọng số số lệnh ($\sqrt{N}$) $\rightarrow$ **12/24 chu kỳ SOLID PASS (50%) ở R5 chỉ có đúng 1 lệnh OOS**.
   - In-Sample Fitness chỉ đòi `0.40` lệnh/ngày (`14.8` lệnh / 37 ngày cho 68 gene) $\rightarrow$ Avg IS **`+45.45%`** (đỉnh **`+101.68%`**, WR `87.5%`) nhưng OOS **`-4.59%`** (WR `25.0%`).
   - Re-Opt mỗi 4h trên cửa sổ 40 ngày (trùng **`99.55%`** dữ liệu) + Smart Seeding (`1.25%`) + đột biến 1 gene khi `stale == 0` biến 29 vòng Re-Opt thành leo đồi cục bộ ~200 thế hệ trên đúng 1 đoạn quá khứ.
3. **Ma Sát Khung `1m` Phá Hủy 1R & TSL Bóp Nghẹt Thở:** Phí + trượt giá 2 chiều `0.10%` ăn mất **`23%–52%` của 1R** khi SL khung 1m chỉ rộng `0.19%–0.44%`. Tổng phí (`~\$0.76`) chiếm **`27.6%`** tổng khoản lỗ R5. Ngoài ra, sàn TSL `2.0 * net_be_dist = 0.20%` (`trailing.rs:114`) bóp nghẹt lệnh `#002` khi chỉ để lại `0.10%` khoảng thở (< 1 nến 1m).
4. **Mất `$Risk Parity` & Cấu Hình Chết `RISK_PER_TRADE_PCT`:** `walk_forward_smart_seed.rs:58` cấu hình `RISK_PER_TRADE_PCT = 1.50%`, nhưng `sizing.rs:48-49` bỏ qua và đặt cố định `10%` margin (`\$120` notional). Hệ quả: lệnh `#001` rủi ro `\$0.32`, lệnh `#007` rủi ro `\$0.85` (gấp 2.7 lần), lệnh `#009` rủi ro `~\$1.05`.
5. **Hiệu Chuẩn Confidence Ngược Pha ở `ReversalScanner`:** Top 4 lệnh tự tin nhất R5 (`0.979`, `0.902`, `0.822`, `0.780`) **thua cả 4/4 (`-\$2.78`)**. `reversal.rs:228-235` thưởng `sat_unbounded(|Z|) -> 1.0` ngay giữa cú rơi tự do `-5σ` khi `Chaos = 0.42–0.57`.
6. **Siết Quá Tay Giết Chết Regime `TRENDING` & 2/5 Scanner:** Sàn `11B` Random Walk ER + cổng `ER && max(ADX, impulse)` khiến `TRENDING` chỉ xuất hiện **`1/119` nhịp (`0.8%`)** (`TREND_PB` chỉ được mở cổng `45/6421` nến = `0.7%`), trong khi `RANGE_BOUND` chiếm `94.1%`. `ABSORPTION` và `MOMENTUM_IGN` về tròn `0` lệnh.

---

## 🧭 3. Quyết Định Chiến Lược: Dừng Vá Víu, Thực Nghiệm Ablation & Reset Về Helios Minimal V4

- **KHÔNG** triển khai Vòng 6 để vá thêm vào bộ khung 68-DNA hiện tại.
- **Bước 1 (Bắt buộc — Khoa học Thực nghiệm):** Chạy **Ablation Baseline** (Giả thuyết Null: DNA tĩnh cố định **không có GA**, so sánh khung `1m` vs `5m` vs `15m`, tách riêng từng Playbook, đo trên OOS dài $\ge 30\text{–}60$ ngày trên $\ge 3$ tài sản `BTCUSDT`, `ETHUSDT`, `SOLUSDT`).
- **Bước 2 (Kiến trúc Sạch — Helios Minimal V4):** Chuyển khung thực thi lên `5m` hoặc `15m`, cắt giảm xuống **`<= 14–18` gene DNA**, chỉ giữ **2 Playbook trực giao** (*Trend Continuation/Breakout* + *Controlled Mean Reversion*), khôi phục **`$Risk Parity`** (Fail-Closed nếu `< min_order_usd`), TSL tối giản 3–4 gene, và sửa tận gốc WFE Gate trong `ProspectorRunner`.

---

## 🗂️ 4. Mục Lục Bộ Tài Liệu Kiểm Toán

1. [01_autopsy_r5_and_r3_r4_r5_comparison.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/01_autopsy_r5_and_r3_r4_r5_comparison.md) — Giải phẫu 7 khối Telemetry của log R5, sổ cái 9 lệnh chi tiết, phân tích TSL `#002`, bảng 29 chu kỳ WFE và đối chiếu R3 vs R4 vs R5.
2. [02_root_cause_analysis_and_overfitting_mechanics.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/02_root_cause_analysis_and_overfitting_mechanics.md) — Mổ xẻ toán học 6 nguyên nhân gốc rễ, cơ chế 3 bánh răng Overfit và ma sát khung 1m.
3. [03_module_by_module_audit_and_dead_layers.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/03_module_by_module_audit_and_dead_layers.md) — Bảng kiểm toán từng module (`Giữ / Đơn giản hóa / Xóa`) kèm đường dẫn và dòng code cụ thể.
4. [04_clean_slate_redesign_blueprint_and_TODO.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/04_clean_slate_redesign_blueprint_and_TODO.md) — Bản thiết kế **Helios Minimal V4**, bảng đối chất Ưu - Khuyết - Edge Cases, kế hoạch **Ablation Baseline** và lộ trình `TODO` từng bước.

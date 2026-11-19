# ✅ TODO & Test Cases — Chặng 2E: Tái Thiết Kế `TrendPullback`

## 📋 Checklist Triển Khai (Baby Steps)
- [x] **Bước 0:** Khởi tạo `docs/15_chang_2e_trend_pullback/TECHNICAL_SPEC.md` và `TODO.md`.
- [x] **Thành phần 1:** Dọn 7 chỉ báo độc quyền của `TrendPullback` (`-18` genes) khỏi `src/config/indicators.rs`, `src/config/mod.rs`, `src/sensors/indicators.rs`, `src/sensors/mod.rs` (giữ lại định nghĩa `struct RsiParams` cho `rsi_anomaly`).
- [x] **Thành phần 2:** Tái cấu trúc `TacticalPullbackParams` trong `src/config/tactical.rs` (`13 -> 7` genes trực giao `11–20` steps + giữ non-DNA `min_activation_score` và JSON alias `kama_slope_threshold`, `DNA_WIDTH: 121 -> 97`).
- [x] **Thành phần 3:** Đồng bộ `src/strategy.rs` (`ledger.on_trend_pb_tick(squeeze, 1.0, ...)`) và viết lại `src/scanners/trend_pb.rs` theo Phương Án E+ (4 bước KISS, `CLV` lưỡng cực `[-1, +1]`, giữ đáy 2 nến, `f_dist` 2 phía liên tục, `Orderflow` Soft Penalty, SL cấu trúc 2 nến với `struct_sl_buffer_atr.clamp(0.10, 2.50)`).
- [x] **Thành phần 4A:** Đồng bộ `tests/common/fixture.rs` và `tests/integration/test_live_protection_guards.rs` (xóa trường chỉ báo/config đã gỡ).
- [x] **Thành phần 4B:** Cập nhật `tests/integration/test_strategy_lifecycle.rs` (`DNA_WIDTH == 97`, xác minh phủ định xóa 7 chỉ báo + 6 gen `pullback` cũ, kiểm tra lưới `min/max/step` của đủ 7 gen `tactical_sniper.pullback.*`).
- [x] **Thành phần 4C:** Tái cấu trúc & bổ sung bộ Unit Tests trong `tests/scanner/test_trend_pb.rs`.
- [x] **Xác minh 1:** Chạy `cargo test --manifest-path ...\helios\Cargo.toml --lib --tests --jobs 1` — `229 passed; 0 failed; 0 warnings`.
- [x] **Xác minh 2:** Chạy `cargo check --manifest-path ...\bot_engine\Cargo.toml --lib --tests --jobs 1` — exit code `0`, `0 warnings`.
- [x] **Hoàn tất:** Cập nhật tài liệu, tạo `walkthrough_chang_2e_trend_pullback.md`, sẵn sàng `/helios-post-check`.

---

## 🧪 Danh Sách 8 Test Cases Trọng Tâm Đã Kiểm Chứng (`tests/scanner/test_trend_pb.rs`)
- [x] `test_trend_pb_long_and_short_pullback_and_sideways_pause`: Xác nhận cả Kiểu 1 (lùi về `KAMA`) lẫn Kiểu 2 (nghỉ đi ngang giữ cấu trúc 2 nến chờ `KAMA` dâng lên đón), `TP = None`, và chặn lực định hướng yếu `< min_directional_force`.
- [x] `test_trend_pb_bipolar_clv_allows_red_hammer_blocks_weak_close`: Kiểm chứng `CLV` lưỡng cực `[-1, +1]`: nến Hammer thân đỏ `CLV = +0.50` PASS, nến đỏ Marubozu và nến đóng ở 20% dưới đáy (`CLV = -0.60`) bị chặn.
- [x] `test_trend_pb_blocks_falling_knife_violating_prev_bar_structure`: Khi `close < prev_low` (Long) hoặc `close > prev_high` (Short) bị chặn dù `clv_dir >= min_clv`.
- [x] `test_trend_pb_two_bar_structural_sl_and_buffer_up_to_2_50`: Kiểm chứng SL neo dưới `low.min(prev_low) - buffer` (Long) / `high.max(prev_high) + buffer` (Short), không hút về `KAMA`, và hỗ trợ đầy đủ `struct_sl_buffer_atr` tới `2.50 ATR`.
- [x] `test_trend_pb_asymmetric_kama_zones_and_mtf_scale_invariance`: Kiểm chứng quy đổi `sqrt(T_kama / T_atr)` và khi `inval_floor (1.20) > max_dist (0.50)` với `delta_kama = -0.80` vẫn tính `f_dist > 0` và phát lệnh đúng.
- [x] `test_trend_pb_boundary_z_allows_strong_trend_blocks_climax`: Xác nhận `|z_score| = 1.20` trong trend khỏe vẫn PASS, `|z_score| = 1.80 > 1.60` bị chặn ở cả Long & Short.
- [x] `test_trend_pb_sub_cent_precision_and_safety_guards`: Token `$0.000010` (`ATR = 1e-7`) hợp lệ PASS & cú sập `-5 ATR` bị chặn chính xác; `matrix.directional_force[i] = NaN` tường minh bị chặn; `i == 0`, cảm biến rỗng, và `0-vol` trên sàn hoạt động bị chặn; cạn cung vẫn PASS.
- [x] `test_trend_pb_orderflow_soft_penalty_and_forex_zero_vol_fairness`: Forex (`vol = 0, flow = NaN`) ngang điểm tuyệt đối Crypto trung tính `50/50`; thuận dòng tăng điểm mượt; Taker xả ngược mạnh bị phạt mềm `(1 + flow_dir)^2` hạ điểm dưới `min_activation_score`.

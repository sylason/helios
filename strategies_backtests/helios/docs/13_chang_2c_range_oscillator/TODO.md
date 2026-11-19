# ✅ TODO & Test Cases — Chặng 2C: Tái Cấu Trúc `RangeOscillator`

## 📋 Checklist Triển Khai (Baby Steps)
- [x] **Bước 0:** Khởi tạo `docs/13_chang_2c_range_oscillator/TECHNICAL_SPEC.md` và `TODO.md`.
- [x] **Thành phần 1:** Dọn cảm biến ma `stoch_range` trong `src/config/indicators.rs`, `src/sensors/indicators.rs`, `src/sensors/mod.rs`.
- [x] **Thành phần 2:** Cập nhật `TacticalRangeParams` trong `src/config/tactical.rs` (xóa `max_boundary_touches`, thêm `max_squeeze_intensity`, cân chỉnh 9 gen DNA `11–22` bước, `DNA_WIDTH: 128 -> 129`).
- [x] **Thành phần 3:** Tái cấu trúc `src/scanners/range_osc.rs` theo Phương Án C+ (4 bước, 0 số ma thuật, `POC` recovery `t2 > t1`, Anti-Breakout `i - 1`, Pure `Orderflow` công bằng + Soft Penalty, SL ngoài vách hộp, chuẩn token `$0.000010` `<= 1e-12`, chặn trực tiếp `matrix.directional_force[i] = NaN`).
- [x] **Thành phần 4A:** Cập nhật `tests/integration/test_strategy_lifecycle.rs` (`DNA_WIDTH == 129`, xác minh xóa `stoch_range` & `max_boundary_touches`, kiểm tra 9 gen `tactical_sniper.range.*`).
- [x] **Thành phần 4B:** Gỡ gán `stoch_range_k/d` thừa trong `tests/integration/test_live_protection_guards.rs`.
- [x] **Thành phần 4C:** Cập nhật `tests/scanner/test_range.rs` (gỡ 5 chỗ gán `stoch_range_k/d`, thay bài test 4 chạm cũ bằng 5 unit tests mới).
- [x] **Xác minh 1:** Chạy `cargo test --manifest-path ...\helios\Cargo.toml --lib --tests --jobs 1` — `251 passed; 0 failed; 0 warnings`.
- [x] **Xác minh 2:** Chạy `cargo check --manifest-path ...\bot_engine\Cargo.toml --lib --tests --jobs 1` — exit code `0`, `0 warnings`.
- [x] **Hoàn tất:** Đọc kiểm tra lại code đã sửa, viết `walkthrough_chang_2c_range_oscillator.md`, sẵn sàng `/helios-post-check`.

---

## 🧪 Danh Sách Test Cases Mới Đã Kiểm Chứng (`tests/scanner/test_range.rs`)
- [x] `test_range_vetoes_when_market_squeezed`: Veto khi `squeeze_intensity > max_squeeze_intensity` hoặc `squeeze_intensity = NaN`; pass khi `squeeze <= max_squeeze_intensity`.
- [x] `test_range_vetoes_monotonic_staircase_without_poc_recovery`: Giá đi theo cầu thang 1 chiều không hồi chạm trục `POC` $\rightarrow$ veto dù nến cuối rút chân đẹp.
- [x] `test_range_vetoes_mid_air_entry_far_from_boundary`: Giá đóng ngoài `dead_zone` nhưng râu cụm nến không chạm vùng sát vách `edge_thresh` $\rightarrow$ veto.
- [x] `test_range_orderflow_boost_neutral_fairness_and_soft_penalty`: Crypto trung tính `50/50` bằng điểm Forex (`NaN`), thuận dòng tăng điểm mượt không bão hòa `1.00`, ngược dòng bị phạt mềm `(1 + flow_dir)^2`.
- [x] `test_range_sub_cent_token_precision_and_nan_dir_force_guard`: Token giá siêu nhỏ (`$0.000010`) tính đúng `CLV` & neo SL ngoài vách `VAL - buffer`, chặn an toàn `dir_force = NaN` và nến chết `volume = 0` khi `vol_sma > 0`.

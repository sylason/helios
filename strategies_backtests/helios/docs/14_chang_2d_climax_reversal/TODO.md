# ✅ TODO & Test Cases — Chặng 2D: Tái Cấu Trúc `ClimaxReversal`

## 📋 Checklist Triển Khai (Baby Steps)
- [x] **Bước 0:** Khởi tạo `docs/14_chang_2d_climax_reversal/TECHNICAL_SPEC.md` và `TODO.md`.
- [x] **Thành phần 1:** Dọn 4 gen ma `indicators.rsi_reversal` & `indicators.mfi` (`src/config/indicators.rs`, `src/config/mod.rs`, `src/sensors/indicators.rs`, `src/sensors/mod.rs`) và thay cột `MFI` bằng `Flow` (`Orderflow`) trong `src/telemetry/cards.rs`.
- [x] **Thành phần 2:** Cập nhật `TacticalReversalParams` trong `src/config/tactical.rs` (xóa 5 gen thừa + `max_chaos_index`, đưa `min_rr_ratio` vào DNA, cân chỉnh 8 gen `11–20` bước, `DNA_WIDTH: 129 -> 121`).
- [x] **Thành phần 3:** Tái cấu trúc `src/scanners/reversal.rs` theo Phương Án D+ (4 bước KISS, `.get(i)`, `<= 1e-12`, `disp_atr`, `|z_score| >= thresh`, `prev_*` finite guard, `CLV`, `dir_force`, `Orderflow` công bằng + thưởng Volume cụm 2 nến `1m`, SL cụm 2 nến, `R:R` DNA).
- [x] **Thành phần 4A:** Đồng bộ `tests/common/fixture.rs`, `tests/matrix.rs`, `tests/integration/test_live_protection_guards.rs`, `tests/scanner/test_absorption.rs` (gỡ `sensors.mfi` thừa).
- [x] **Thành phần 4B:** Cập nhật `tests/integration/test_strategy_lifecycle.rs` (`DNA_WIDTH == 121`, xác minh xóa `rsi_reversal`, `mfi` & 5 gen reversal cũ, kiểm tra đầy đủ 8 gen `tactical_sniper.reversal.*`).
- [x] **Thành phần 4C:** Cập nhật `tests/scanner/test_reversal.rs` (giữ 8 test hồi quy cốt lõi, thay 5 test lỗi thời bằng 5 unit tests mới).
- [x] **Xác minh 1:** Chạy `cargo test --manifest-path ...\helios\Cargo.toml --lib --tests --jobs 1` — `251 passed; 0 failed; 0 warnings`.
- [x] **Xác minh 2:** Chạy `cargo check --manifest-path ...\bot_engine\Cargo.toml --lib --tests --jobs 1` — exit code `0`, `0 warnings`.
- [x] **Hoàn tất:** Đọc kiểm tra lại code đã sửa, viết `walkthrough_chang_2d_climax_reversal.md`, sẵn sàng `/helios-post-check`.

---

## 🧪 Danh Sách 5 Test Cases Mới Đã Kiểm Chứng (`tests/scanner/test_reversal.rs`)
- [x] `test_reversal_requires_extreme_z_score_threshold`: Chặn khi `|z_score| < z_thresh` (không giẫm `RangeOscillator`), duyệt khi `|z_score| >= z_thresh`.
- [x] `test_reversal_dual_bar_climax_sl_and_strong_body_reclaim`: Nến `i-1` tạo đáy sâu & nổ Volume, nến `i` kéo thẳng thân xanh (`râu = 0%`, `CLV = 0.85`) $\rightarrow$ PASS, SL `< low[i-1]`, và điểm cao hơn khi không nổ Volume.
- [x] `test_reversal_forex_zero_vol_fairness_and_crypto_orderflow_soft_penalty`: Forex (`vol=0, flow=NaN`) bằng điểm tuyệt đối Crypto trung tính (`vol=1x, flow=0`); thuận dòng tăng điểm mượt; ngược dòng bị phạt `(1 + flow_dir)^2`.
- [x] `test_reversal_sub_cent_token_precision_and_safety_guards`: Token `$0.000010` pass đầy đủ (`f_disp` không bị `1e-5` bóp nát, `sl_dist` không bị `1e-6` giết); cảm biến rỗng không panic; `dir_force = NaN` tường minh bị veto; `max_adverse_force = 0.0` chặn đúng lực âm; nến chết `0-vol` khi `vol_sma > 0` bị veto.
- [x] `test_reversal_adaptive_min_rr_ratio_dna`: Cùng 1 setup `R:R = 1.0`, pass khi DNA `min_rr_ratio = 0.80` và veto khi `min_rr_ratio = 1.50`.

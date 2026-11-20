# ✅ Checklist Chặng 3B: Quản Lý Lệnh Mở Risk V4 (Cụm 3 + Cụm 4 `helios`)

## 1. Tài liệu & Hợp đồng Dữ liệu
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md`
- [x] Bổ sung `ScannerId::from_tag` trong `src/types/mod.rs`
- [x] Tinh giản `RiskStopParams` từ `24 -> 7` gen DNA trực giao (`DNA_WIDTH: 91 -> 74`) trong `src/config/risk.rs`, giữ 5 trường non-DNA Cooldown cho Chặng 3C
- [x] Đổi `TacticalMomentumParams::stagnation_max_roe` -> `stagnation_min_r` (`0.25` R) trong `src/config/tactical.rs`

## 2. Tái cấu trúc Lõi Quản Lý Lệnh Mở (`src/risk/trailing.rs` & `mod.rs`)
- [x] Viết `resolve_one_r` bất biến theo `trade.policy` + fallback an toàn
- [x] Viết `calculate_profit_lock_dist` trơn bậc nhất (phi thứ nguyên theo `1R` & `net_be_dist`)
- [x] Viết lại `manage_trailing_stop`: Fixed-TP Phương Án B (+ backup close `tp_price`), Open-Runner `T1`, vá lỗi `is_chaos`, chống Binance `-2021`, Monotonic Ratchet, Anti-Spam `0.05 * ATR` + ưu tiên nhát `Net BE` đầu tiên, Zombie `Z3+`, `Momentum` `0.25R`
- [x] Cập nhật facade `RiskManager` trong `src/risk/mod.rs`

## 3. Kiểm thử & Xác minh
- [x] Cập nhật `src/config/mod.rs` (default + legacy `RiskStopParams` JSON backward compatibility)
- [x] Cập nhật `tests/integration/test_strategy_lifecycle.rs` (`DNA_WIDTH == 74`, bảng 7 gen mới, xác nhận 17 gen đã gỡ)
- [x] Cập nhật `tests/integration/test_live_protection_guards.rs` (`test_tsl_hierarchy_enforcement_prevents_inversion`)
- [x] Viết lại `tests/risk/test_trailing_stop.rs` & `tests/risk/test_stagnant_release.rs` + đồng bộ `bot_engine/tests/trailing_sl_test.rs`
- [x] Chạy `cargo test --lib --tests --jobs 1` trên `helios` -> **193/193 passed, 0 failed, 0 warnings**
- [x] Chạy `cargo check --examples --jobs 1` trên `helios` -> **exit 0**
- [x] Chạy `cargo check --lib --tests --examples --jobs 1` (`exit 0`) và `cargo test --test trailing_sl_test --jobs 1` (`6/6 passed`) trên `bot_engine`

# TODO & TEST CHECKLIST — CHẶNG 4A (SENSORS, MATRIX, INDICATORS & `ferro_trade` KELTNER FIX)

## Step 0: Tài liệu & Checklist
- [x] Khởi tạo `TECHNICAL_SPEC.md` và `TODO.md` trong `docs/18_chang_4a_sensors_matrix_indicators/`.

## Step 1: Repo `ferro_trade` — Sửa lỗi `keltner_channel`
- [x] Sửa chỉ mục đầu ra `yata::KeltnerChannel` (`1=Upper`, `2=Lower`, `mid = 0.5*(u+l)`) trong `ferro_trade/src/indicators/calculate/bulk.rs`.
- [x] Bổ sung unit test hồi quy `keltner_channel` trong cả uptrend và downtrend mạnh (`upper >= mid >= lower`, `upper - lower > 0`).
- [x] Chạy `cargo test --manifest-path ferro_trade/Cargo.toml --lib --jobs 1` (`71 passed; 0 failed; 0 warnings` trên `src/`).

## Step 2: `helios` — Tầng `config` & `types`
- [x] `src/config/indicators.rs`: xóa `KeltnerParams`, `MicroNAtrParams`, `MaType` import; cập nhật dải DNA `KamaParams.short_period`, `AdxParams`, `BbandsParams`, `NAtrParams`.
- [x] `src/config/mod.rs`: xóa `WarmupConfig`; cập nhật & bổ sung unit tests cho `AdxParams`, `KamaParams`, `BbandsParams`, `NAtrParams`.
- [x] `src/types/mod.rs`: xóa `GateVetoReason::MicroFlatline`; cập nhật doc-comment `MarketRegime::VolatilityFlatline`.

## Step 3: `helios` — Tầng `sensors` & `normalizer`
- [x] `src/sensors/indicators.rs`: xóa `micro_natr`, `kc_upper`, `kc_lower`; thêm `chaos_er`, `bb_atr`, `bb_nbdev` (custom `Default` với `bb_nbdev: 2.0`).
- [x] `src/sensors/mod.rs`: cập nhật fail-fast guard (`bbands.nbdev`); nạp `chaos_er` theo `natr`, `efficiency_ratio` theo `adx`, `bb_atr` & `bb_nbdev` theo `bbands`; xóa nạp `micro_natr` & `keltner`.
- [x] `src/sensors/normalizer.rs`: xóa 8 hàm + `FenwickTree` chết; harden `sat_unbounded`, `sat_proximity`, `convex_combine` với `!is_finite()` & `<= 0.0`.

## Step 4: `helios` — Tầng `matrix`, `gatekeeper`, `strategy`, `scanners`, `arbiter`, `telemetry`
- [x] `src/matrix/regime.rs`: xóa `compute_trend_strength` & `bb_width_norm`; viết `compute_squeeze_intensity` (PA 3B+ + Honest `NaN`); nâng cấp `compute_directional_force_point` & `compute_chaos_index` (PA B + Honest `NaN`).
- [x] `src/matrix/mod.rs`: xóa `trend_strength`, `bb_width_norm`; sửa `directional_force_or` không nuốt `NaN` tường minh (Ticket #1).
- [x] `src/gatekeeper/floor.rs`: xóa `MicroFlatline`, giữ `check_economic_floor` sạch.
- [x] `src/gatekeeper/mod.rs`: xóa `micro_natr_pct`/`micro_fee_floor_pct`; đồng bộ `RiskManager::effective_friction`, sanitize `min_natr_threshold`, guard `!is_finite()`, `market_natr_pct < 0`, `price <= 0` (Ticket #4 & #4B).
- [x] `src/gatekeeper/chaos.rs`: thêm `if !val.is_finite() { break; }` trong lookback 5 nến (Ticket #1).
- [x] `src/gatekeeper/regime.rs`: bỏ `MicroFlatline`; đổi `.is_nan()` sang `!v.is_finite()` (Khớp nối #2).
- [x] `src/scanners/momentum_ignition.rs`: thêm `!prior_squeeze.is_finite()` (Ticket #1).
- [x] `src/strategy.rs`: xóa 2 dòng sync `keltner.timeframe`.
- [x] `src/arbiter/ev_hurdle.rs`: cập nhật comment bỏ `Micro NATR`.
- [x] `src/telemetry/cards.rs` & `defense_ledger.rs`: inline `trend_strength` từ `sensors.adx`, harden `micro_natr_pct` hiển thị, xóa nhánh `MicroFlatline`.

## Step 5: Unit/Integration Tests & Cross-Crate Verification
- [x] Cập nhật & bổ sung test trong `tests/matrix.rs` (PA B chaos, PA 3B+ `nbdev`-invariance, Honest `NaN`, flat bar `0.0`, token `$1e-10`).
- [x] Cập nhật & bổ sung test trong `tests/normalization.rs` (`±Inf`, `thresh <= 0`, `w = +Inf`).
- [x] Cập nhật & bổ sung test trong `tests/gatekeeper/test_chaos_hysteresis.rs` (bỏ `MicroFlatline`, thêm test squeeze 1m pass, `live_spread_pct`, `min_natr_threshold = NaN / < 0`, `±Inf / < 0 -> DataAnomaly`, token `1e-10`, chaos lookback `NaN`).
- [x] Cập nhật `tests/integration/test_strategy_lifecycle.rs` (`DNA_WIDTH == 69`, kiểm tra dải DNA mới & xóa `keltner`/`micro_natr`) và các test bị chạm field cũ (`test_live_protection_guards`, `test_auction`, `test_ev_hurdle`, `test_flash_crash_filter`, `test_position_sizing`, `test_range`, `test_reversal`, thêm `NaN` squeeze test tại `test_momentum.rs`).
- [x] Chạy `cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1` (`189 passed; 0 failed; 0 warnings`).
- [x] Chạy kiểm tra chéo `trading_bot/bot_engine` (`--lib --tests --jobs 1`: `81 + 80 + 7 passed; 0 failed; 0 warnings`; `--examples --jobs 1`).
- [x] Chạy `/helios-post-check`, viết Walkthrough và bàn giao lệnh commit cho 2 repo (`ferro_trade` & `helios`).

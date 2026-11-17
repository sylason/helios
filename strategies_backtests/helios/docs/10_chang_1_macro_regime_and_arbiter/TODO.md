# TODO - Chặng 1: Khung 2 Pha Nền `Gatekeeper`, Dọn `AnomalyFade` & Trọng Tài `Arbiter`

> **Tài liệu kỹ thuật:** [TECHNICAL_SPEC.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/10_chang_1_macro_regime_and_arbiter/TECHNICAL_SPEC.md)  
> **Quy trình:** Thực hiện từng bước nhỏ (Baby Steps) sau khi người dùng duyệt `/plan`. Bảo toàn `DNA_WIDTH = 137`.

---

## 📋 Danh sách Công việc (Baby Steps)

### Bước 1: Xóa Xác `AnomalyScanner`, `ScannerId::AnomalyFade` & `MarketRegime::Breakout`
- [x] `[C1.1]` Xóa file `src/scanners/anomaly.rs` và gỡ `pub mod anomaly;` trong [scanners/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/mod.rs).
- [x] `[C1.2]` Xóa `ScannerId::AnomalyFade` và `MarketRegime::Breakout` trong [types/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/types/mod.rs).
- [x] `[C1.3]` Gỡ nhánh `ScannerId::AnomalyFade` trong [strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs) và cập nhật chuỗi hiển thị `Eligible` trong [cards.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/cards.rs) & [defense_ledger.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs).

### Bước 2: Tinh Gọn `Gatekeeper` Về 2 Pha Nền (`Trending` Đồng Thuận Kép vs. `RangeBound`)
- [x] `[C1.4]` Tinh giản `MacroRegimeConfig` trong [config/gatekeeper.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs) (xóa `range_squeeze_threshold`, `breakout_squeeze_threshold`, `min_breakout_adx`).
- [x] `[C1.5]` Cập nhật `classify_macro_regime` trong [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs): `er >= cfg.min_trending_er && adx >= cfg.min_trending_adx` $\rightarrow$ `Trending`, ngược lại $\rightarrow$ `RangeBound`.

### Bước 3: Cập Nhật `Eligibility` (Mô Hình A), Pre-Filter & `Confidence` Trong `Arbiter`
- [x] `[C1.6]` Cập nhật `is_scanner_eligible_for_regime` trong [arbiter/eligibility.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs):
  - `Trending`: `TrendPullback`, `MomentumIgnition` (chặn `AbsorptionScout`, `RangeOscillator`, `ClimaxReversal`).
  - `RangeBound`: `RangeOscillator`, `AbsorptionScout`, `ClimaxReversal`, `MomentumIgnition` (chặn `TrendPullback`).
- [x] `[C1.7]` Đưa kiểm tra `is_scanner_eligible_for_regime` lên **TRƯỚC** `scanner.scan(...)` trong `HeliosArbiter::process_tick` tại [arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs).
- [x] `[C1.8]` Tối giản `compute_calibrated_confidence` và gỡ `ScannerId::AnomalyFade` trong [arbiter/confidence.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs).

### Bước 4: Đồng Bộ & Bổ Sung Unit / Integration Tests
- [x] `[C1.9]` Cập nhật [test_chaos_hysteresis.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/gatekeeper/test_chaos_hysteresis.rs) kiểm chứng phân loại 2 pha `Trending` (đồng thuận kép `ER && ADX`) vs `RangeBound`.
- [x] `[C1.10]` Cập nhật [test_auction.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/arbiter/test_auction.rs) (ma trận 5 scanners $\times$ 2 pha nền + thêm test xác minh scanner bị cấm theo regime không bao giờ bị gọi `scan()`).
- [x] `[C1.11]` Cập nhật [test_conflict_resolution.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/arbiter/test_conflict_resolution.rs) theo thang `compute_calibrated_confidence` trực tiếp + thêm test đối đầu `MomentumIgnition (Breakout)` vs `AbsorptionScout (Fakeout)` trong `RangeBound`.
- [x] `[C1.12]` Cập nhật [test_reversal.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/scanner/test_reversal.rs) (bỏ phần gọi `AnomalyScanner`) và [test_live_protection_guards.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/integration/test_live_protection_guards.rs) (cập nhật chuỗi `Eligible`).
- [x] `[C1.13]` Chạy toàn bộ test suite của `helios` (`cargo test --manifest-path strategies_backtests/helios/Cargo.toml --lib --tests --jobs 1`) xác nhận pass 100% (`245 passed; 0 failed`) và `DNA_WIDTH = 137` nguyên vẹn.

# ✅ TODO - Chặng 2A: Thiết Kế Lại `MomentumIgnition` (KISS + Pure Orderflow + 132 DNA)

> **Đặc tả kỹ thuật:** [TECHNICAL_SPEC.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/11_chang_2a_momentum_ignition/TECHNICAL_SPEC.md)  
> **Kế hoạch đã duyệt:** [plan_chang_2a_momentum_ignition.md](file:///C:/Users/PC/.gemini/antigravity/brain/f1034055-43b6-4972-9376-0a3d01f548b5/plan_chang_2a_momentum_ignition.md)

---

## 📋 Danh sách Công việc (Baby Steps)

### Bước 0: Tài Liệu Thiết Kế
- [x] `[C2A.0]` Lập `TECHNICAL_SPEC.md` và `TODO.md` cho Chặng 2A.

### Bước 1: Tầng `Sensors` (Orderflow Thuần Khiết & Gỡ `rsi_momentum`)
- [x] `[C2A.1]` Cập nhật [sensors/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/indicators.rs): gỡ `rsi_momentum`, thêm `orderflow_imbalance`, `orderflow_initialized`, hàm `compute_orderflow_imbalance_point` và helper $O(1)$ `orderflow_imbalance_or`.
- [x] `[C2A.2]` Cập nhật [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs): gỡ `rsi_momentum`, kiểm tra `"TakerBuyVolume"` **1 lần duy nhất tại `init_sensors`** (gọi từ `strategy.rs::init()`).

### Bước 2: Tầng `Config & DNA` (`DNA_WIDTH: 137 -> 132` & Cân Chỉnh `step`)
- [x] `[C2A.3]` Cập nhật [config/indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs): gỡ `rsi_momentum` khỏi `IndicatorsConfig` (-2 gen).
- [x] `[C2A.4]` Cập nhật [config/tactical.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs): gỡ `rsi_threshold`, `w_volume`, `min_mtf_headroom_rr` (-3 gen); giữ tạm `stagnation_exit_bars` & `stagnation_max_roe` (kèm `// TODO(Chặng 3)`); cập nhật dải & `step` cân bằng cho 9 gen cốt lõi.

### Bước 3: Tái Thiết Kế `MomentumIgnitionScanner`
- [x] `[C2A.5]` Cập nhật [momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs): viết lại logic gọn nhẹ (5 kiểm tra + cứu `Rising Edge` bằng `vol_sma 1m` + 2 trụ trực giao + Soft Orderflow Penalty + comment rõ mục đích từng khối).

### Bước 4: Đồng Bộ & Bổ Sung Unit / Integration Tests + Kiểm Chứng Chéo
- [x] `[C2A.6]` Cập nhật [config/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs) (bỏ assert `rsi_momentum`).
- [x] `[C2A.7]` Cập nhật [test_strategy_lifecycle.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/integration/test_strategy_lifecycle.rs) (`DNA_WIDTH == 132` và các dải/step mới).
- [x] `[C2A.8]` Cập nhật [test_live_protection_guards.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/integration/test_live_protection_guards.rs) (bỏ field `rsi_*` cũ).
- [x] `[C2A.9]` Cập nhật & bổ sung test mới trong [test_momentum.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/scanner/test_momentum.rs) (`Orderflow` thuần & `NaN`, Soft Penalty Bull Trap vs nhiễu `1m`, Forex `NaN` fallback, `vol_sma 1m` cứu `Rising Edge`).
- [x] `[C2A.10]` Chạy full `cargo test --lib --tests --jobs 1` trên `helios` (`245 passed; 0 failed`) và `cargo check --lib --tests --jobs 1` trên `bot_engine` (`0 errors, 0 warnings`).

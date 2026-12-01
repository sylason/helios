Analyzed mod.rs:L145-199
Analyzed chaos.rs:L1-135
Analyzed floor.rs:L1-45
Analyzed shock.rs:L1-129
Analyzed regime.rs:L1-164
Analyzed mod.rs:L1-77
Analyzed indicators.rs:L101-353
Analyzed mod.rs:L1-188
Analyzed config.rs:L1-23
Ran read effective_friction implementation
Analyzed liquidation.rs:L1-35
Ran check how RiskManager uses Gatekeeper chaos state
Analyzed risk.rs:L1-90
Analyzed indicators.rs:L1-120

Dưới đây là bản kiểm kê đầy đủ 100% toàn bộ cấu trúc, tính năng (features), business logic, cổng sàng lọc, DNA config, non-DNA config và các hằng số hardcode của tầng **Gatekeeper** (từ đầu vào Sensors/Matrix đến đầu ra Arbiter/Risk) theo đúng mã nguồn hiện tại:

---

### 1. Đầu Vào Nuôi Gatekeeper (Tầng 1 `Sensors` & Tầng 2 `Matrix`)

| Thành phần | Biến số trong Code | Khung thời gian | Công thức / Bản chất | Nguồn |
| :--- | :--- | :--- | :--- | :--- |
| **Dữ liệu nến cơ sở** | `open`, `high`, `low`, `close` | `Base` (`raw_data.base_bar_ms()`) | Giá OHLC tại nến `i` | [gatekeeper/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L88-L91) |
| **Thước Risk SL** | `sensors.atr_sl` | Khóa cứng `Base` | `ATR(atr_sl.period)` — chỉ kiểm tra `> 0` ở Gatekeeper; cũng là thước cho `shock.rs` | [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L183) |
| **Biến động Vĩ mô** | `sensors.natr` | `macro_timeframe` | `NATR(natr.period)` (%) | [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L97) |
| **Hiệu suất Xu hướng** | `sensors.efficiency_ratio` | `macro_timeframe` | Kaufman Efficiency Ratio `ER(adx.period)` thuộc `[0, 1]` | [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L100) |
| **Cường độ Xu hướng** | `sensors.adx`, `pdi`, `mdi` | `macro_timeframe` | Wilder `ADX`, `DI+`, `DI-` cùng `adx.period` | [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L101-L105) |
| **Lực định hướng ròng** | `matrix.directional_force` | `macro_timeframe` | `(pdi - mdi) / 100.0` kẹp vào `[-1.0, +1.0]` | [matrix/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L68-L74) |
| **Bộ 3 cảm biến Bão vi mô** | `micro_chaos_atr_short`, `micro_chaos_atr_long`, `micro_chaos_er` | `Base` | `ATR(mc_short)`, `ATR(mc_short * 10)`, `ER(mc_short)` | [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L130-L134) |
| **Chỉ số Bão vi mô** | `matrix.chaos_index` | `Base` | `tanh(((atr_short / max(atr_long, effective_friction * close)) - 1.0).max(0.0) * (1.0 - er_short))` thuộc `[0, 1]` | [matrix/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L94-L139) |
| **Ma sát sàn hiệu dụng** | `effective_friction` | Non-timeframe | `(2.0 * taker_fee_rate + max(slippage_allowance_pct, live_spread_pct)).max(0.0)` | [risk/liquidation.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L7-L24) |

*(Ghi chú: `squeeze_intensity` và `kama_trend`/`kama_reversal` **KHÔNG** tham gia vào Gatekeeper; [H-V3-18] đã gỡ `squeeze_intensity` khỏi `classify_macro_regime`.)*

---

### 2. Toàn Bộ Features & Các Cổng Sàng Lọc Tuần Tự (`evaluate_with_tracker`)

Gatekeeper tại [gatekeeper/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L61-L187) có **6 lớp xử lý tuần tự** (trong đó 1 lớp đang tắt mềm):

| Thứ tự | Feature / Cổng | Điều kiện & Business Logic | Kết quả nếu kích hoạt (`passed = false`) |
| :---: | :--- | :--- | :--- |
| **Cổng 1** | **Data & OHLC Sanity Guard** | Kiểm tra độ dài mảng `chaos_index`, `natr`, `atr_sl`; kiểm tra `is_finite`, `>= 0` (`chaos`, `natr`), `> 0` (`atr_sl`, `open`, `close`, `low`), và bất biến hình học `low <= open <= high`, `low <= close <= high`, `high >= low`. | `MarketRegime::DataAnomaly`, Veto `DataAnomaly` |
| **Sync** | **ChaosTracker `sync_and_update` (`10A-Sync`)** | Cập nhật Schmitt Trigger O(1) theo `matrix.chaos_index` và `t_enter`, `chaos_hysteresis_delta`. Tự replay các bar nhảy cóc (khi gặp `DataAnomaly`, `init()` ở Live, hoặc đang giữ vị thế mở). | Lưu kết quả `(chaos_veto, is_hyst)` để dùng ở Cổng 4 |
| **Cổng 2** | **Flash Crash & Liquidity Vacuum (`Soft-Lock`)** | **[ĐANG COMMENT OUT — TẮT MỀM tại `mod.rs:161-163`]** Logic gốc trong [shock.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs#L15-L129): quét ngược `freeze_bars` nến tìm `TR_1 / atr_base_1 >= threshold` hoặc cụm 2 nến `range_2 / (sqrt(2) * atr_base_2) >= threshold`. | *(Hiện không chạy)* Trước đây trả `TurbulentChaos` + `FlashCrashFreeze` |
| **Cổng 3** | **Sàn Kinh Tế Vĩ Mô (`MacroFlatline`)** | Quy đổi `raw_natr_pct` về khung tham chiếu `15m`: `market_natr_pct = raw_natr_pct / sqrt(macro_secs / 900.0)`. Tính ngưỡng `required_min_natr_pct = (effective_friction * 100.0) * max(min_natr_friction_mult, 1.0)`. Chặn nếu `market_natr_pct <= 0.0` hoặc `market_natr_pct < required_min_natr_pct`. | `VolatilityFlatline` + Veto `MacroFlatline` (hoặc `DataAnomaly` nếu NaN/âm) |
| **Cổng 4** | **Bão Hỗn Loạn Vi Mô (`ChaosWhipsaw` Schmitt Trigger)** | Bật bão khi `chaos_index >= t_enter`. Một khi đã bật, giữ trạng thái bão liên tục cho tới khi `chaos_index < t_exit` (với `t_exit = max(t_enter - delta, 0.01)`). Gặp `NaN`/âm thì giữ nguyên trạng thái bão cũ. | `TurbulentChaos` + Veto `ChaosWhipsaw` |
| **Cổng 5** | **Phân Loại Chế Độ Thị Trường (`classify_macro_regime`)** | Tính `impulse_power = |directional_force| * 100.0`, `trend_power = max(adx, impulse_power)`. Kiểm tra `er.is_finite()`, `adx.is_finite()`, `force.is_finite()`. So sánh đồng thời 2 điều kiện: `er >= max(min_trending_er, rw_floor)` **VÀ** `trend_power >= min_trending_adx`. | Nếu đạt: `Trending` (`passed = true`). Nếu không: `RangeBound` (`passed = true`). Nếu cảm biến NaN/âm: `DataAnomaly` |
| **Công tắc phụ (mới thêm)** | **`ActiveRegimes` Filter tại `Arbiter`** | Nằm ngoài `RegimeGatekeeper`, trong [arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L162). Kiểm tra `active_regimes.is_enabled(gate_eval.regime)` trước khi cho phép chạy Scanners. | Giữ `gate_eval` gốc để log/vẽ màu, nhưng `Arbiter` không cho quét lệnh |

**Lưu ý luồng thực thi khi đang mở vị thế ([strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L199-L273)):**
- Khi `pos.is_open() == true`, `HeliosStrategyV3::next()` **bỏ qua không gọi `RegimeGatekeeper::evaluate_with_tracker`** (chỉ đồng bộ `chaos_tracker.sync_and_update`). Khi bật `defense_ledger`, mới gọi riêng `floor::check_economic_floor` và `regime::classify_macro_regime` để ghi Heartbeat/HTML.

---

### 3. Toàn Bộ DNA Config & Non-DNA Config Liên Quan Gatekeeper

#### A. DNA Config (GA Optimizer có quyền thay đổi)
| Nhóm Config | Tên Field | Kiểu / Dải Giá Trị | Step | Default | Ghi chú & Ràng buộc |
| :--- | :--- | :--- | :---: | :---: | :--- |
| `IndicatorsConfig` | `macro_timeframe` | Subset: `"15m, 30m, 1h, 2h, 4h"` | Rời rạc | `T15m` | Bị `enforce_invariants_for_base` khóa `>= T15m` và `> base_tf` |
| `AdxParams` | `adx.period` | `8.0 .. 36.0` | `2.0` | `14` | Dùng chung cho `ADXR/ADX`, `DI+`, `DI-` và `ER` |
| `NAtrParams` | `natr.period` | `8.0 .. 60.0` | `2.0` | `14` | Chu kỳ tính `NATR` trên `macro_timeframe` |
| `MicroChaosParams` | `micro_chaos.period` | `3.0 .. 12.0` | `1.0` | `5` | `mc_short = period`, `mc_long = 10 * period` |
| `AtrSlParams` | `atr_sl.period` | `14.0 .. 60.0` | `2.0` | `14` | Khung `Base`; Gatekeeper kiểm tra `atr_sl > 0` tại Cổng 1 |
| `MacroRegimeConfig` | `min_trending_er` | `0.15 .. 0.50` | `0.05` | `0.35` | Bị kẹp dưới bởi sàn `rw_floor = 1 / sqrt(adx.period)` |
| `MacroRegimeConfig` | `min_trending_adx` | `15.0 .. 35.0` | `2.5` | `25.0` | So với `max(adx, |DI+ - DI-|)` |
| `MacroRegimeConfig` | `chaos_veto_threshold` | `0.30 .. 0.95` | `0.05` | `0.65` | Ngưỡng `t_enter` của `ChaosTracker` |
| `MacroRegimeConfig` | `min_natr_friction_mult` | `1.00 .. 10.00` | `0.25` | `2.25` | Bội số sàn `MacroFlatline` |

**Tổng số gene DNA thuộc Gatekeeper & đầu vào của Gatekeeper:** **9 genes**.

#### B. Non-DNA Config (Cố định ngoài GA)
| Nhóm Config | Tên Field | Default | Cách dùng ở Gatekeeper |
| :--- | :--- | :---: | :--- |
| `MacroRegimeConfig` | `chaos_hysteresis_delta` | `0.10` | Biên độ hạ ngưỡng thoát bão `t_exit = max(t_enter - delta, 0.01)` |
| `FlashCrashBreakerConfig` | `shock_atr_threshold` | `4.0` | `#[dna(skip)]` tại `HeliosConfigV3`, hiện bị comment out |
| `FlashCrashBreakerConfig` | `freeze_bars` | `20` | `#[dna(skip)]` tại `HeliosConfigV3`, hiện bị comment out |
| `RiskBaseParams` | `taker_fee_rate` | `0.0004` | Thành phần của `effective_friction` (nạp từ `RuntimeMarketContext`) |
| `RiskBaseParams` | `slippage_allowance_pct` | `0.0002` | Thành phần của `effective_friction` |
| `RiskBaseParams` | `live_spread_pct` | `0.0` | Thành phần của `effective_friction` |

---

### 4. Toàn Bộ Hằng Số Hardcode Trong Code

| Vị trí File & Dòng | Giá trị / Logic Hardcode | Ý nghĩa |
| :--- | :--- | :--- |
| [config/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L102-L108) | `Timeframe::T15m` | Khóa cứng `macro_timeframe >= T15m` và `> base_tf` |
| [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L131) | `mc_long = mc_short * 10` | Bội số `10` cố định giữa ATR ngắn và ATR dài của `MicroChaos` |
| [matrix/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L70) | `100.0`, `[-1.0, 1.0]` | Chuẩn hóa `(pdi - mdi) / 100.0` |
| [matrix/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L112-L135) | `effective_friction * close`, `(raw_chaos - 1.0).max(0.0)`, `tanh(...)` | Công thức sàn mẫu số & hàm nén phi tuyến `chaos_index` |
| [gatekeeper/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L96-L100) | `100.0`, `.max(1.0)`, fallback `1.0` | Kẹp tối thiểu `min_natr_friction_mult >= 1.0` |
| [gatekeeper/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L161-L163) | Comment out `shock::check_shock_freeze` | Tắt cứng cầu dao Flash Crash trên toàn hệ thống |
| [gatekeeper/floor.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/floor.rs#L14-L16) | `REF_15M_SECS = 900.0`, `.max(1e-6).sqrt()` | Chuẩn quy đổi NATR theo căn thời gian về mốc 15 phút |
| [gatekeeper/floor.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/floor.rs#L40) | `market_natr_pct <= 0.0` | Luôn veto `MacroFlatline` khi thị trường phẳng tuyệt đối |
| [gatekeeper/chaos.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/chaos.rs#L10-L12) | `.clamp(0.05, 0.99)`, fallback `0.65` | Biên hợp lệ của `chaos_veto_threshold` |
| [gatekeeper/chaos.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/chaos.rs#L113-L119) | Sàn `0.01` (`t_exit >= 0.01`), fallback delta `0.10` | Ngăn `t_exit <= 0` gây khóa bão vĩnh viễn |
| [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L50) | `100.0` | Quy đổi `|directional_force|` ngược lại thang `[0..100]` |
| [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L63-L67) | `rw_floor = (1.0 / (adx_period as f64).sqrt()).min(1.0)` | Sàn Random Walk `11B` chặn dưới `min_trending_er` |
| [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L70-L79) | `min_er` `[0.0, 1.0]` fallback `0.35`; `min_adx` `[0.0, 100.0]` fallback `25.0` | Biên sanitize của `classify_macro_regime` |
| [gatekeeper/shock.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs#L22-L27) | Fallback `4.0`, `.max(1.0)`, `SQRT_2` | Hằng số của `check_shock_freeze` (đang Soft-Lock) |
| [risk/liquidation.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L11-L21) | Fallback `0.0004`, `0.0002`, `0.0` | Giá trị dự phòng nếu fee/slippage/spread không hợp lệ |

---

### 5. Bảng Phân Luồng & Các Thành Phần Hạ Lưu Phụ Thuộc Gatekeeper

1. **Phân luồng Scanner ([arbiter/eligibility.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L6-L36)):**
   - `MarketRegime::Trending` $\rightarrow$ chỉ mở cho `TrendPullback`, `MomentumIgnition`, `ClimaxReversal`.
   - `MarketRegime::RangeBound` $\rightarrow$ chỉ mở cho `RangeOscillator`, `AbsorptionScout`, `ClimaxReversal`, `MomentumIgnition`.
   - `VolatilityFlatline` / `TurbulentChaos` / `DataAnomaly` $\rightarrow$ chặn tất cả 5 Scanner.
2. **Quản lý Trailing SL khi đang mở lệnh ([risk/trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L136)):**
   - **Không** dùng trạng thái bão nhị phân hay `MarketRegime` của Gatekeeper; chỉ đọc trực tiếp `matrix.chaos_index[i]` để tính `effective_lock_ratio`.
3. **Thống kê & Hiển thị ([telemetry/defense_ledger.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs)):**
   - Ghi nhận chuyển trạng thái bão, các vùng `zones`, `regime_zones`, Heartbeat 60 phút, và các mốc chặn `TrendPB` Boundary Guard (chỉ đếm khi `passed && regime == Trending`).
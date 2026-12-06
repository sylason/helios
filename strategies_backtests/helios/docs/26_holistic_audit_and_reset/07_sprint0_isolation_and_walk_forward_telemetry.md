# 🔧 SPRINT 0: HẠ TẦNG CÔ LẬP & ĐO LƯỜNG WALK-FORWARD

> [!NOTE]
> **Nguyên tắc bất di bất dịch của Sprint 0 (Đã chốt sau `/grill-me`):**
> - **KHÔNG thay đổi logic chiến thuật & KHÔNG dùng `#[dna(skip)]`:** Giữ nguyên 100% cấu trúc `HeliosConfigV3` (`DNA_WIDTH` không đổi), `Sensors`, `Gatekeeper` và `Risk`.
> - Mục tiêu duy nhất: dựng công tắc cô lập sạch, vẽ đủ 2 lớp màu đồ thị + thống kê từ [helios_stage_check.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/helios_stage_check.rs) sang [walk_forward_smart_seed.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs) để chạy lấy **Baseline Sprint 0**.

---

## 1. Phân Định Trách Nhiệm (Clean Ownership)

| Thành Phần | Thuộc Về | Trách Nhiệm | Có / Không Đặt Công Tắc |
| :--- | :--- | :--- | :--- |
| `ActiveScanners`, `ActiveRegimes` & `set_active_scanners`, `set_active_regimes` | `helios` ([arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs), [strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs)) | Chặn quét Scanner tắt và chặn mở lệnh mới ngoài Regime được phép. **Mặc định bật 100%** khi khởi tạo (`new` / `default`) cho Production Bot. | **CÓ (Gốc)** |
| Guard đếm Boundary & lọc nhãn `Eligible` | `helios` ([strategy.rs:314-325](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L314-L325), [telemetry/mod.rs:49](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/mod.rs#L49), [defense_ledger.rs:375](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs#L375), [cards.rs:350](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/cards.rs#L350)) | Chặn đếm veto ảo `on_trend_pb_tick` khi `TrendPullback` đang tắt; đồng bộ danh sách `Eligible` trên cả `Heartbeat` và `Thẻ Đỏ VETO`. | **CÓ (Bắt buộc)** |
| `DefenseLedger` (2 lớp tô màu + bộ đếm Regime) | `helios` ([defense_ledger.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs)) | Ghi nhận trung thực pha `REGIME_TRENDING`, `REGIME_RANGE_BOUND`, các Veto và các nến `Triggered` của Scanner (`SCANNER_*`) ra `export_zones_json()`. | Không lọc màu Gatekeeper |
| `Gatekeeper`, `Sensors`, `Risk` | `helios` | Giữ nguyên 100%: `Gatekeeper` phân loại thật để tô màu đúng, `Sensors` không bỏ init để tránh vector rỗng, `Trailing SL` luôn quản lý vị thế đang mở. | **KHÔNG** |
| Generic `S: Strategy` | `bot_engine` ([prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs), [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs)) | Truyền `IsolatedHeliosStrategy` vào cả GA Training lẫn WFE Validation Gate; Production vẫn giữ chữ ký cũ gọi `HeliosStrategyV3`. | Cầu nối trung lập |
| Lát cắt nghiên cứu & Báo cáo Walk-Forward | `bot_engine/examples` ([walk_forward_smart_seed.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs)) | Mặc định bật `Trending + MomentumIgnition`, hỗ trợ `--scanners=...` và `--regimes=...`; in bảng `%` Regime và block DNA; giữ `helios_stage_check.rs` biên dịch xanh. | **Nơi chọn lát cắt** |

---

## 2. Thiết Kế Chi Tiết Theo Từng Cụm File

### Cụm A — Công tắc cô lập & Bịt rò Telemetry trong `helios`
1. **Kiểu điều khiển (`helios/src/arbiter/`):**
   - Khôi phục `ActiveScanners` (`all()`, `only(ScannerId)`, `with(ScannerId, bool)`, `allows(ScannerId)`) và `ActiveRegimes` (`all()`, `only_trending()`, `only_range_bound()`, `with(...)`, `allows(MarketRegime)`), tái xuất công khai ở `arbiter/mod.rs` để khớp [helios_stage_check.rs:37](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/helios_stage_check.rs#L37).
   - Lưu `active_scanners` và `active_regimes` trong `HeliosArbiter` (mặc định đều `all()`) kèm setter/getter trên cả `HeliosArbiter` và `HeliosStrategyV3`.
2. **Lọc tại `HeliosArbiter::process_tick_with_tracker`:**
   - Sau khi `RegimeGatekeeper` cho qua (`gate_eval.passed == true`), nếu `!self.active_regimes.allows(gate_eval.regime)`: không gọi bất kỳ `.scan(...)` nào, ghi trạng thái `RegimeIneligible` nếu `capture_ledger` bật, trả về `is_approved = false`.
   - Trong vòng lặp `for scanner in &self.scanners`: kiểm tra `!self.active_scanners.allows(id)` trước `is_scanner_eligible_for_regime` và `scanner.scan(...)` để không chạy scanner bị tắt và không cộng `eligible` vào `scanner_funnel`.
   - Vị thế đang mở (`is_pos_open == true` ở [strategy.rs:198](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L198)) vẫn đi thẳng qua `RiskManager::manage_trailing_stop`, không bị khóa bởi công tắc mở lệnh mới.
3. **Bịt 2 chỗ rò ngoài `arbiter.rs`:**
   - [strategy.rs:314-325](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L314-L325): chỉ gọi `ledger.on_trend_pb_tick(...)` khi `self.arbiter.active_scanners().allows(ScannerId::TrendPullback)`.
   - [telemetry/mod.rs:49](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/mod.rs#L49): bổ sung `format_eligible_scanners_masked(regime, active_scanners)` (giữ `format_eligible_scanners(regime)` gọi sang `ActiveScanners::all()` để giữ nguyên unit test cũ), rồi dùng bản có mask tại [defense_ledger.rs:375](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs#L375) (`Heartbeat`) và [cards.rs:350](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/cards.rs#L350) (`Thẻ Đỏ VETO`).

### Cụm B — Đủ 2 lớp tô màu HTML & bộ đếm Regime trong `DefenseLedger`
1. **Bộ đếm tổng hợp trên `DefenseLedger` ([defense_ledger.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs)):**
   - Bổ sung `pub trending_bars: usize` và `pub range_bound_bars: usize` (cùng 4 bộ đếm Veto đã có: `chaos_whipsaw_bars`, `flash_crash_freeze_bars`, `volatility_flatline_bars`, `data_anomaly_bars`).
2. **Lớp Nền (Regime Shading) trong `export_zones_json()`:**
   - Khi `gate_eval.passed == true` ở `on_gatekeeper_tick` (đã bao gồm cả lúc đang giữ vị thế qua `on_open_position_tick`):
     - Tăng `trending_bars` hoặc `range_bound_bars` tương ứng theo `gate_eval.regime`.
     - Quản lý dải vùng `prev_regime_zone` với tên `"REGIME_TRENDING"` hoặc `"REGIME_RANGE_BOUND"` — tự khép dải cũ vào `zones` mỗi khi đổi giữa `Trending` ↔ `RangeBound` hoặc khi chuyển vào Veto; khép nốt dải đang mở ở cuối phiên khi gọi `export_zones_json()`.
   - Khớp 100% nhánh đọc sẵn có ở [visual_report.rs:280-282](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/telemetry/visual_report.rs#L280-L282).
3. **Lớp Làn Đáy (Scanner Ribbons — Chốt `/grill-me` #1):**
   - Trong `DefenseLedger` (ghi ở nhịp xử lý kết quả đấu thầu kèm `current_bar`, `current_ts` từ `strategy.rs`): mọi Scanner có tín hiệu kích hoạt (`Triggered` — bao gồm lệnh `Won`, `RunnerUp`, `LowConfidence`, hoặc bị `Structural/Liq/EV/Conflict` chặn) sẽ ghi nhận dải `"SCANNER_MOMENTUM_IGN"` / `"SCANNER_TREND_PB"` / `"SCANNER_RANGE_OSC"` / `"SCANNER_ABSORPTION"` / `"SCANNER_REVERSAL"` (khép gọn các nến liền kề hoặc từng nến kích hoạt).
   - Khớp 100% nhánh đọc 5 làn checkbox ở đáy biểu đồ tại [visual_report.rs:253-270](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/telemetry/visual_report.rs#L253-L270).

### Cụm C — Cầu nối Generic cho Optimizer & Diagnostic Backtest
- Trong [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs): tách lõi `diagnostic_backtest_with_context` thành `diagnostic_backtest_with_context_for::<S: Strategy>(...)`; hàm cũ giữ nguyên chữ ký gọi với `S = HeliosStrategyV3`.
- Trong [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs): tách lõi `run_optimization_cycle_range_with_context` thành `run_optimization_cycle_range_for_strategy::<S: Strategy + Send + Sync + 'static>(...)` áp dụng `S` cho cả `prospector.run::<S, _>` và WFE Gate; hàm cũ giữ nguyên gọi với `S = HeliosStrategyV3`.

### Cụm D — Nâng cấp [walk_forward_smart_seed.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs)
1. **Cấu hình cô lập Mặc định + CLI (Chốt `/grill-me` #3):**
   - Mặc định: `Trending + MomentumIgnition`.
   - Hỗ trợ tham số CLI `--scanners=<danh_sách|all>` và `--regimes=<danh_sách|all>` (lưu cấu hình dùng chung qua `OnceLock` cho wrapper `IsolatedHeliosStrategy`, đồng thời áp dụng cho `strategy_inst` ở cả `fast_chunked` và `parity_actor`).
2. **Xử lý `FLAT DEFENSE` theo trạng thái có DNA hay chưa (Chốt `/grill-me` #2):**
   - Trong `evaluate_flat_defense_chunk`:
     - Nếu `current_dna_vec.is_empty()` (chưa từng có DNA được WFE Gate phê duyệt): giữ nguyên nhảy qua, **không chạy `Gatekeeper`/`DefenseLedger` và không vẽ màu** bằng Default DNA chưa tối ưu.
     - Nếu `!current_dna_vec.is_empty()` (đã có DNA hợp lệ từ chu kỳ trước): vẫn đẩy nến qua `strategy_inst` (`Gatekeeper` + `DefenseLedger`) để có dữ liệu thực tế vẽ lên đồ thị HTML & bảng `%` Regime, trong khi vẫn **chặn cứng mọi `Action::Buy/Sell`** (và vẫn quản lý vị thế mở nếu có).
3. **Báo cáo chuyển từ `helios_stage_check.rs`:**
   - In bảng `📊 PHÂN BỔ REGIME GATEKEEPER` (`trending_bars`, `range_bound_bars`, các pha Veto và `%` trên tổng số bar thực tế mà `DefenseLedger` đã đánh giá).
   - In block `🧬 CHAMPION DNA (GATEKEEPER + MOMENTUM)` ở cuối phiên (từ cấu hình DNA đang active gần nhất nếu có) để soi đối chiếu trực tiếp với biểu đồ HTML.
   - Đảm bảo [helios_stage_check.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/helios_stage_check.rs) vẫn biên dịch xanh.

---

## 3. Kế Hoạch Kiểm Chứng (Verification Gate Sprint 0)

1. `cargo test --lib --jobs 1` tại `strategies_backtests/helios/`: toàn bộ test cũ phải xanh (mặc định bật 100%, không đổi hành vi), cộng thêm unit test mới cho:
   - `ActiveScanners` / `ActiveRegimes` (`all()` mặc định, `only()`, giữ nguyên `Trailing SL` khi đang mở lệnh dù Regime ngoài mask).
   - `DefenseLedger` ghi đúng `trending_bars` / `range_bound_bars`, xuất đủ `"REGIME_TRENDING"` / `"REGIME_RANGE_BOUND"` và `"SCANNER_*"` ribbons khi Scanner `Triggered`.
   - `strategy.rs:314` không đếm `trend_pb_boundary_*_vetos` khi tắt `TrendPullback`, và `format_eligible_scanners_masked` lọc đúng danh sách.
2. `cargo check --examples --jobs 1` tại `trading_bot/bot_engine/`: cả `walk_forward_smart_seed` và `helios_stage_check` biên dịch sạch.
3. Chạy `walk_forward_smart_seed` lấy **Baseline Sprint 0** (log + file HTML có đủ nền xanh/đỏ + vệt ribbon `MomentumIgnition`), trước khi sang Sprint 1.

---

## 4. Kết Quả Baseline Sprint 0 (Đã Nghiệm Thu & Khớp 1:1 Sau Vá `veto_last_ts`)

- **Phiên chạy chuẩn:** [trades.log](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/logs/run_walk_forward_smart_seed_20261207_010829/trades.log) | [report_oos.html](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/logs/run_walk_forward_smart_seed_20261207_010829/report_oos.html) (`ETHUSDT`, `40d Train / 5d OOS`, `Re-Opt 12h` = `9` lần).
- **Xác minh cô lập:** `ActiveScanners = only(MomentumIgnition)` + `ActiveRegimes = only_trending()`. 4 Scanner tắt giữ `0` ở mọi cột (`Eligible`, `Triggered`, `Won`, `Vetoed`); `TrendPB Boundary Guard = 0`. Riêng `MOMENTUM_IGN`: `Eligible: 2747 | Triggered: 12 | Won: 12 | Vetoed: 0`.
- **Đối chiếu 1:1 Sổ Cái vs Đồ thị HTML (`7,193` nến OOS):**
  - `TRENDING`: Sổ Cái `3,284` bars == HTML `3,284` bars (`45.7%`).
  - `RANGE_BOUND`: Sổ Cái `3,850` bars == HTML `3,850` bars (`53.5%`).
  - `CHAOS_WHIPSAW`: Sổ Cái `59` bars == HTML `59` bars (`0.8%`).
  - `momRibbonData`: `12` điểm == `12` lần `Triggered`.
- **Kết quả Paper Trade OOS:** `Balance: $60.00 -> $58.67` (**`-$1.33 / -2.21%`**), `11 closed trades` (**6 Win / 5 Loss**, Win Rate `54.5%`).
- **Tín hiệu mở đầu cho Sprint 1 (Tầng Risk):** Lệnh `#010` đạt `Peak ROE +10.7%` vẫn bị `[NET BE]` khóa sát (`+2.0% ROE`) quét ra ở `+$0.02 (+0.4% ROE)`; lệnh `#004, #005, #006` giữ nguyên `Hard SL` tới `-27.9%`, `-34.6%`, `-23.8% ROE` (`-$1.15..-$1.20`).

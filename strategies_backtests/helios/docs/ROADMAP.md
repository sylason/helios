# 🧭 ROADMAP HOÀN THIỆN HELIOS V3 (AGILE RESET)

> [!IMPORTANT]
> **Nguyên tắc điều hành Agile SDLC:**
> - **Môi trường kiểm chứng chính:** [walk_forward_smart_seed.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs) (GA + WFE Gate + Paper Trade thực tế trên nến gần hiện tại).
> - **Chiến lược cô lập (Isolation-First):** Bắt đầu với **100% chỉ `Trending` + `MomentumIgnition`**, đo kết quả thực tế sau mỗi Sprint rồi mới mở dần từng Scanner/Regime theo bằng chứng log.
> - **Báo cáo scan nền:** Xem [05_holistic_flaw_scan_helios.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/05_holistic_flaw_scan_helios.md) và ghi chú Sizing/Đòn bẩy tại [06_notes_leverage_budget_sizing_and_nuke_idea.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/06_notes_leverage_budget_sizing_and_nuke_idea.md).

---

## 📊 Tổng Quan Lộ Trình Các Sprint

| Sprint | Trọng Tâm | Phạm Vi Dự Án | Tiêu Chí Kết Thúc (Done) | Trạng Thái |
| :--- | :--- | :--- | :--- | :--- |
| **Sprint 0** | Hạ tầng cô lập & Đồ thị/Log Walk-Forward | `helios` + `bot_engine` (`walk_forward_smart_seed.rs`) | Khôi phục công tắc cô lập mặc định bật 100%, vẽ dải xanh/đỏ Regime trên HTML, chạy ra Baseline OOS cho `Trending + MomentumIgnition` | ✅ Hoàn tất (`2026-12-07`) |
| **Sprint 1** | **Bước 1:** Thiết kế lại hoàn chỉnh Tầng Risk | `helios/src/risk/` + `AssetActor` | Chốt 5 `/plan` Mảng 1–5 (`risk_per_trade_pct`, `InitialSlResolver` + `atr_sl 15m`, `G1+` `O(1)`, `TP-A`, `Zombie` từ `entry` & xóa `Cooldown` Lớp 1+2); triển khai & kiểm chứng bằng `walk_forward_smart_seed.rs` | 🟡 Đã khóa 5 `/plan` |
| **Sprint 2** | **Bước 2:** Dọn sạch `MomentumIgnition` & `Arbiter` | `helios/src/scanners/momentum_ignition.rs`, `arbiter/`, `config/tactical.rs` | Xử lý các biến/ngưỡng trùng hoặc thừa đã chứng minh ở lát cắt đang chạy, đo đối chứng trước/sau bằng OOS Paper Trade | ⬜ Chờ Sprint 1 |
| **Sprint 3** | **Bước 3:** Thu gọn Chỉ báo, `Gatekeeper` & Cầu nối `trading_bot` | `helios/src/sensors/`, `gatekeeper/`, `bot_engine` | Soi đồ thị `REGIME_TRENDING` + kiểm tra luật từ chối `FLAT DEFENSE` tại WFE Gate, dọn chỉ báo thừa, nối `@markPrice@1s` cho LIVE `AssetActor` | ⬜ Chờ Sprint 2 |
| **Sprint 4+** | Mở khóa & dọn tuần tự 4 Scanner còn lại | `trend_pb.rs`, `range_osc.rs`, `absorption.rs`, `reversal.rs` | Mở từng Scanner theo thứ tự (`TrendPullback` → `RangeOsc` → `Absorption` → `ClimaxReversal`), sửa từng lỗi đặc thù và đo lại Walk-Forward mỗi lần mở | ⬜ Chờ Sprint 3 |

---

## 🔍 Chi Tiết Từng Sprint

### ✅ Sprint 0 — Hạ Tầng Cô Lập & Đo Lường Walk-Forward *(Hoàn tất — Không đổi logic chiến thuật)*
- **Spec chi tiết:** [07_sprint0_isolation_and_walk_forward_telemetry.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/07_sprint0_isolation_and_walk_forward_telemetry.md).
- **Việc cần làm:**
  1. Khôi phục `ActiveScanners`, `ActiveRegimes` và `set_active_scanners` / `set_active_regimes` trong [helios/src/arbiter/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs) và [helios/src/strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs) (mặc định bật 100% cho Production).
  2. Nâng cấp [defense_ledger.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs) ghi nhận vùng `REGIME_TRENDING`, `REGIME_RANGE_BOUND` vào `export_zones_json()` và đếm `trending_bars`, `range_bound_bars` cùng các bộ đếm Veto để khớp trực tiếp với [visual_report.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/telemetry/visual_report.rs).
  3. Mở phiên bản generic nhận kiểu chiến lược `S: Strategy` ở [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs) và [helios_bridge.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs) (hàm cũ giữ nguyên gọi vào `HeliosStrategyV3`).
  4. Gắn chế độ cô lập `only_trending()` + `only(MomentumIgnition)` và log thống kê `%` từng trạng thái thị trường vào [walk_forward_smart_seed.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs), giữ [helios_stage_check.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/helios_stage_check.rs) biên dịch xanh.
  5. Chạy `walk_forward_smart_seed` để lấy **Baseline Sprint 0** trước khi sửa bất kỳ dòng Risk/Strategy nào.

---

### 🟡 Sprint 1 — Bước 1: Thiết Kế Lại Hoàn Chỉnh Tầng Risk *(Đã khóa 5 `/plan` Mảng 1–5; chờ triển khai `/swarm`)*
- **Phạm vi:** [helios/src/risk/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/mod.rs), [helios/src/config/risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs), [helios/src/strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs), [arbiter/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs), [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs).
- **Hạng mục đã chốt vào 5 `/plan` (chưa viết code Rust):**
  - **Mảng 1 (Sizing & `$21`):** Nối `risk_per_trade_pct = 0.015` từ `EngineConfig` → `sizing.rs` (Strict Fail-Closed), bỏ `max_margin_loss_ratio` / `defense_scale`, thống nhất tên `max_margin_pct` (`10%`), kiểm tra `$21` 2 tầng `AssetActor` + `entry.rs` (`BelowMinNotional`).
  - **Mảng 2 (`Initial SL` & `15m` ATR):** Chuẩn hóa `atr_sl` trượt `15m` (bỏ gen `timeframe`, gỡ check thừa ở `Gatekeeper`), gộp 5 gen `struct_sl_buffer_atr`/`wick_sl_buffer_atr` về `1` gen `sl_buffer_atr` tại Risk (`// TODO(Sprint-4+)`), áp Pipe & Filter (`Scanner sl_anchor` → `InitialSlResolver [SL_Floor..SL_Ceiling]` → `Arbiter` Veto thay cho `clamp` cắt cụt).
  - **Mảng 3 (`G1+` Trailing SL `O(1)`):** Thay công thức cũ bằng 1 bộ 3 gen `G1+` (`start_buffer_r`, `buffer_floor_r`, `scale_r`), giữ Monotonic Ratchet, chặn vùng chết lỗ phí `[entry, entry + friction)`, tách hàm thuần `evaluate_trailing_stop_o1`, **bỏ `chaos_tighten_strength`** & `zombie_tighten` (kèm `// TODO(Sprint-1-Verify)` kiểm chứng lại sau Sprint 1–3).
  - **Mảng 4 (`TP-A`):** Truyền thẳng `tp_price: decision.final_tp` từ `Arbiter` → `entry.rs` (Fail-Closed nếu TP sai phía), kẹp `G1+` Trailing SL cách `tp_price` tối thiểu `min_sl_dist`, gộp kiểm `Explicit TP` gọn trong `Arbiter`.
  - **Mảng 5 (`Zombie`, `Cooldown`, `Guard`):** Đếm `Zombie` từ `entry_time_ns` kèm điều kiện kép an toàn, xóa sạch `Cooldown` cả Lớp 2 lẫn Lớp 1 (`closed_intra_candle`) để Backtest = Paper = Live (`1:1`), đổi tên rõ 3 Chốt và chuyển `Anti-Spam` API về `OrderExecutor` (`trading_bot`).

---

### 🟡 Sprint 2 — Bước 2: Dọn Sạch `MomentumIgnition` & `Arbiter` *(Đã khóa `/plan` Bước 1; tiếp tục thảo luận Bước 2–3)*
- **Phạm vi:** [momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs), [arbiter/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs), [tactical.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs), [defense_ledger.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs).
- **Hạng mục trọng tâm (3 bước):**
  - **Bước 1 (`/plan` đã lập):** Dọn tham số chết `chaos_penalty` & hàm giả `compute_confidence` trên `Arbiter`, giữ tạm `min_activation_score = 0.05` tới Bước 3, thêm bảng phễu thống kê từng cổng rớt `MomentumIgnition` (`0` CPU GA) + `MomSqz` trên `Heartbeat`.
  - **Bước 2 (Tiếp theo):** Xử lý tham số `bbands_momentum.nbdev`, bỏ nhảy bậc MTF `1m..10m` & quy đổi `sqrt` tại `bbands_momentum` / `atr_signal`, và kiểm tra `atr_signal` vs `bb_mom_atr` vs `vol_sma(20)`.
  - **Bước 3:** Tái thiết bản chất vào lệnh `MomentumIgnition` (`max_adverse_force` vs hướng xu hướng, tỷ lệ nổ `0.44%`, `Effort vs. Result` mềm và chốt `min_activation_score`).

---

### ⬜ Sprint 3 — Bước 3: Thu Gọn Chỉ Báo, `Gatekeeper` & Cầu Nối `trading_bot`
- **Phạm vi:** [sensors/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs), [gatekeeper/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs), [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs), [binance_stream.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_stream.rs), [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs).
- **Hạng mục trọng tâm:**
  - Dùng đồ thị dải xanh/đỏ từ `walk_forward_smart_seed.rs` kiểm chứng độ chính xác phân loại `Trending` vs `RangeBound` của `Gatekeeper` (`adx`, `er`, `MacroFlatline`, `Chaos`).
  - Sửa lỗi `ChaosTracker::reset()` trong `init()` bị `HeliosBridge::evaluate_live_tick()` gọi lại mỗi nến làm mất Hysteresis ở Live, và nối `RuntimeMarketContext` vào `ProspectorRunner::run_optimization_cycle_smart_seed`.
  - Kiểm tra lại luật từ chối **`val_trades == 0` tại WFE Gate** ([prospector_runner.rs:519](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L519)) vốn đang kích hoạt `FLAT DEFENSE` liên tiếp ở log `20261204_111548`.
  - Gỡ chỉ báo/biến thừa chỉ khi có bằng chứng không cần thiết (không đụng phần đang dùng cho 4 Scanner khóa tạm ở Sprint 4+ trừ khi thống nhất bỏ hẳn).
  - **[Mảng 6 Risk — Lưu lại quay lại sau]:** Nối luồng **`@markPrice@1s` (`MarkPriceTick`)** vào LIVE `AssetActor` để siết Trailing SL nhanh bằng `evaluate_trailing_stop_o1` + bổ sung Anti-Spam API throttle tại `OrderExecutor` *(trong khi Paper Trade giữ nguyên nến đóng `1m`; tạm hoãn đến khi `Paper Trade` đạt chuẩn và có đủ bằng chứng thực nghiệm)*, và gộp logic trùng `check_insufficient_budget_for_entry`.

---

### ⬜ Sprint 4+ — Mở Khóa Tuần Tự 4 Scanner & Mảng 7 Đa Thị Trường *(Lưu lại quay lại sau)*
Mỗi lần chỉ mở thêm **1 Scanner** trên `walk_forward_smart_seed.rs` để tách bạch tác động (và đánh giá lại `1` gen `sl_buffer_atr` chung lẫn `G1+` 1 bộ 3 gen):
1. **`TrendPullback`** ([trend_pb.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs)) — mở cùng `Trending` (tối đa 2 Scanner chạy song song trong cùng Regime để kiểm tra `Arbiter`).
2. **`RangeOscillator`** ([range_osc.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs)) — bật thêm `RangeBound`; sửa lỗi dùng thô `atr_signal` tại dòng `196`, rà lại `suggested_tp` / `ev_hurdle`.
3. **`AbsorptionScout`** ([absorption.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs)) — tìm gốc rễ lý do `Triggered: 0` trong log thực tế và mâu thuẫn `bbands.nbdev` với `max_boundary_pct_b`.
4. **`ClimaxReversal`** ([reversal.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs)) — kiểm tra vùng đảo chiều theo `price_z_reversal`, `min_rr_ratio` (`0.50`), TP tĩnh `kama_mid` và `vol_z_score`.
5. **[Mảng 7 Risk — Lưu lại quay lại sau]:** Rà soát tổng thể kiến trúc đa thị trường (Crypto / Forex / Chứng khoán — Gap qua đêm, thông số hợp đồng) và ý tưởng `Ghost Nuke Leverage` *(tạm hoãn do chưa đủ cơ sở thực nghiệm từ Sprint 1–3)*.

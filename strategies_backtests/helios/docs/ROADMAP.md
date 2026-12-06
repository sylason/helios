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
| **Sprint 1** | **Bước 1:** Thiết kế lại hoàn chỉnh Tầng Risk | `helios/src/risk/` + `AssetActor` | Chốt lại bài toán Sizing/Đòn bẩy, nối `risk_per_trade_pct`, sửa kẹt `[NET BE]`, `Zombie`, kẹp SL, dọn Cooldown thừa, chạy A/B test trên `walk_forward_smart_seed.rs` | ⬜ Chờ Sprint 0 |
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

### ⬜ Sprint 1 — Bước 1: Thiết Kế Lại Hoàn Chỉnh Tầng Risk
- **Phạm vi:** [helios/src/risk/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/mod.rs), [helios/src/config/risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs), [helios/src/strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs), [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs).
- **Hạng mục trọng tâm (cần thảo luận & chốt spec trước khi code):**
  - Chốt bài toán **Position Sizing & Đòn bẩy** giữa đánh cố định `%` tiền cọc + hạ đòn bẩy khi biến động vs co giãn size theo khoảng cách SL (`risk_per_trade_pct` đang bị bỏ qua ở `update_market_context`, bỏ `max_margin_loss_ratio`, thống nhất `max_margin_pct` vs `max_capital_pct`).
  - Sửa hiện tượng **`[NET BE]` cắt non sớm** (như lệnh `#001` ở log `20261204_111548` đạt đỉnh lãi rồi thoát gần hòa vốn).
  - Rà soát **kẹp `[SL_Floor..SL_Ceiling]` & `Veto`**, điều kiện **`Zombie`** có xét thêm trạng thái lãi hiện tại so với lúc vào lệnh, và làm gọn tên/thứ tự `Guard 1/4/5` trong [trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs).
  - Dọn **4 trường Cooldown cũ** còn sót trong `RiskStopParams` cùng chỗ tham chiếu bên [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs).
  - Chạy **A/B Test** riêng cho `chaos_tighten_strength` để giữ hoặc bỏ dựa trên dữ liệu OOS thực tế.

---

### ⬜ Sprint 2 — Bước 2: Dọn Sạch `MomentumIgnition` & `Arbiter`
- **Phạm vi:** [momentum_ignition.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs), [arbiter/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs), [tactical.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs).
- **Hạng mục trọng tâm:**
  - Xử lý tham số trượt **`bbands_momentum.nbdev`** đang bị triệt tiêu trong công thức nội bộ (hoặc đổi cách đo nếu thực sự cần).
  - Sửa vùng chuyển tiếp MTF giữa khung Vi mô và Vĩ mô trong [indicators.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs) khi cấu hình step nhỏ hơn chuẩn.
  - Kiểm tra rạch ròi vai trò bộ thước **`atr_signal` vs `atr_sl` vs độ lệch chuẩn Bollinger** trong `MomentumIgnition` (chỉ sửa cái nào có bằng chứng gây nhiễu).
  - Dọn tham số chết `chaos_penalty` trên `Arbiter` và đánh giá lại ngưỡng `min_activation_score = 0.05`.

---

### ⬜ Sprint 3 — Bước 3: Thu Gọn Chỉ Báo, `Gatekeeper` & Cầu Nối `trading_bot`
- **Phạm vi:** [sensors/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs), [gatekeeper/](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs), [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs), [binance_stream.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_stream.rs), [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs).
- **Hạng mục trọng tâm:**
  - Dùng đồ thị dải xanh/đỏ từ `walk_forward_smart_seed.rs` kiểm chứng độ chính xác phân loại `Trending` vs `RangeBound` của `Gatekeeper` (`adx`, `er`, `MacroFlatline`, `Chaos`).
  - Kiểm tra lại luật từ chối **`val_trades == 0` tại WFE Gate** ([prospector_runner.rs:519](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L519)) vốn đang kích hoạt `FLAT DEFENSE` liên tiếp ở log `20261204_111548`.
  - Gỡ chỉ báo/biến thừa chỉ khi có bằng chứng không cần thiết (không đụng phần đang dùng cho 4 Scanner khóa tạm ở Sprint 4+ trừ khi thống nhất bỏ hẳn).
  - Nối luồng **`@markPrice@1s` (`MarkPriceTick`)** vào LIVE `AssetActor` để siết Trailing SL nhanh bằng hàm nhẹ `O(1)` (trong khi Paper Trade giữ nguyên nến đóng `1m`), và gộp logic trùng `check_insufficient_budget_for_entry`.

---

### ⬜ Sprint 4+ — Mở Khóa & Hoàn Thiện Tuần Tự 4 Scanner Còn Lại
Mỗi lần chỉ mở thêm **1 Scanner** trên `walk_forward_smart_seed.rs` để tách bạch tác động:
1. **`TrendPullback`** ([trend_pb.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs)) — mở cùng `Trending` (tối đa 2 Scanner chạy song song trong cùng Regime để kiểm tra `Arbiter`).
2. **`RangeOscillator`** ([range_osc.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs)) — bật thêm `RangeBound`; sửa lỗi dùng thô `atr_signal` tại dòng `196`, rà lại `suggested_tp` / `ev_hurdle`.
3. **`AbsorptionScout`** ([absorption.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs)) — tìm gốc rễ lý do `Triggered: 0` trong log thực tế và mâu thuẫn `bbands.nbdev` với `max_boundary_pct_b`.
4. **`ClimaxReversal`** ([reversal.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs)) — kiểm tra vùng đảo chiều theo `price_z_reversal` và quyết định có cần tách `vol_z_score` theo dữ liệu thực nghiệm hay không.

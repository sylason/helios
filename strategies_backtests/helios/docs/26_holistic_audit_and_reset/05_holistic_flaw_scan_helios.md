# 🩺 Báo Cáo Quét Toàn Cảnh Bất Cập Hệ Thống `helios` (Kèm Liên Đới `ferro_trade` & `trading_bot`)

> **Ngày lập báo cáo:** 2026-12-05  
> **Phạm vi kiểm tra:** Toàn bộ mã nguồn [`strategies_backtests/helios/src/`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/lib.rs) (`Sensors` → `Matrix` → `Gatekeeper` → `5 Scanners` → `Arbiter` → `Risk` → `Config` → `Strategy`), kèm các điểm giao tiếp trực tiếp với `ferro_trade` và `trading_bot`.  
> **Ghi chú thảo luận liên quan:** [06_notes_leverage_budget_sizing_and_nuke_idea.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/06_notes_leverage_budget_sizing_and_nuke_idea.md) — `[NOTES]` về `asset_budget`, 2 hướng tính `Size`, giới hạn `SL` theo đòn bẩy cơ bản và ý tưởng lệnh "Nuke".  
> **Nguyên tắc đọc báo cáo:** Không dùng công thức toán học; chỉ dùng **tên feature, tên biến, tên hàm, tên file** và mô tả **hành vi thực tế trên mã nguồn hiện tại**.

---

## 1. 🗑️ THỪA (Biến, Cấu hình, Bộ lọc & Vỏ Code Dư Thừa)

1. **Van `max_margin_loss_ratio`** ([config/risk.rs:73](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L73), [sizing.rs:54-62](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs#L54-L62)): Tính giới hạn lỗ theo phần trăm tiền cọc, thừa và xung đột khi quản lý rủi ro chuẩn theo phần trăm tổng tài khoản (`risk_per_trade_pct`).
2. **Cụm 4 biến Cooldown** (`enable_re_entry_cooldown`, `re_entry_cooldown_bars`, `max_cooldown_cap_bars`, `be_tolerance_cooldown_bars` tại [config/risk.rs:169-181](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L169-L181)): Đã thống nhất loại bỏ Cooldown (`false`), giữ lại chỉ làm rối cấu hình Risk.
3. **Cầu dao `FlashCrashBreakerConfig` & `shock::check_shock_freeze`** ([config/mod.rs:84-86](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L84-L86), [gatekeeper/mod.rs:160-162](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L160-L162), [shock.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs)): Đã bị chú thích tắt (`//`) và bỏ qua khỏi DNA (`#[dna(skip)]`), tồn tại như vỏ code chết trong Gatekeeper.
4. **Tham số chết của `chaos_penalty` tại Arbiter** ([confidence.rs:12](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L12), [arbiter/mod.rs:178](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L178)): Hàm `compute_confidence` vẫn nhận `_chaos_index`, `_max_chaos_penalty` dù không dùng, còn `chaos_penalty` luôn gán cứng bằng không.
5. **Sàn `min_activation_score = 0.05` trên cả 5 Scanner** ([config/tactical.rs:65-365](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L65-L365)): Gán cứng mức quá thấp (`0.05` trên thang `0..1`), hầu như không lọc nổi tín hiệu yếu nào.
6. **5 gen đệm SL rời ở 5 Scanner** (`struct_sl_buffer_atr` tại `Pullback`, `Momentum`, `Range`, `Absorption` và `wick_sl_buffer_atr` tại `Reversal` trong [config/tactical.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs)): Đẻ tới 5 biến DNA riêng chỉ để nhân với cùng một `atr_sl`.
7. **Biến `chaos_tighten_strength` trong Trailing SL** ([config/risk.rs:149](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L149), [trailing.rs:140](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L140)): Gen thừa lại kéo chỉ báo bão `1m` vào làm hỏng Trailing SL.

---

## 2. 🕳️ THIẾU (Chốt An Toàn Bỏ Trống, Biến Đứt Mạch & Thiếu API Liên Project)

1. **`risk_per_trade_pct` bị ngắt mạch hoàn toàn**:
   - [`RuntimeMarketContext`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L480) và [`helios_stage_check.rs:944`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/helios_stage_check.rs#L944) vẫn có trường `risk_per_trade_pct`.
   - Nhưng [`RiskBaseParams`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L19) đã xóa biến này, và [`HeliosStrategyV3::update_market_context`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L125-L167) bỏ qua hoàn toàn không đọc nó.
2. **Thiếu `SL_Floor` chống nhiễu và `SL_Ceiling` chống lỗ nặng**: [`liquidation.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs#L29-L104) chỉ chặn đáy `min_sl_dist_pct` theo tiền phí (`~0.10%`) và chặn trần tận vạch thanh lý `safe_liq_dist` (rất xa ở đòn bẩy `20x`).
3. **Thiếu cơ chế `Veto` kèo đuổi giá & bão lớn**: Khi `SL` vượt mức chịu đựng hoặc nhiễu thị trường vượt trần rủi ro, chưa có chốt hủy lệnh ở cửa vào.
4. **Liên đới `trading_bot` — Thiếu 2 hàm công tắc cô lập trên `HeliosStrategyV3`**: [`helios_stage_check.rs:1079-1080`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/helios_stage_check.rs#L1079-L1080) gọi `strategy.set_active_scanners(...)` và `strategy.set_active_regimes(...)`, nhưng 2 hàm này **không tồn tại** trong [`strategy.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs), gây gãy biên dịch example kiểm thử.
5. **Liên đới `trading_bot` — Thiếu luồng Trailing SL Realtime cho bản LIVE**:
   - [`binance_stream.rs:76-216`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_stream.rs#L76-L216) có struct `MarkPriceTick` (chỉ dùng trong unit test), còn stream chạy thật mới đẩy nến `1m` đã đóng (`k.x == Some(true)`).
   - [`AssetActor`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L131-L1005) chưa có kênh nhận `MarkPriceTick` và đang gọi [`HeliosBridge::evaluate_live_tick`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs#L150-L208) vốn khởi tạo lại toàn bộ `GlobalCache` và `IndicatorManager` trên hàng chục ngàn nến mỗi lần chạy — không thể chạy mỗi giây trên LIVE nếu `helios` chưa tách hàm Trailing gọn nhẹ độc lập.
6. **Liên đới `trading_bot` — Thiếu đồng bộ kiểm tra ngân sách tối thiểu (`21$`)**: `AssetActor::check_insufficient_budget_for_entry` ([asset_actor.rs:978](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L978)) chỉ nhân `max_capital_pct` với `leverage`, không tính đến `risk_per_trade_pct` và giới hạn `SL`.

---

## 3. ❌ SAI / BUGS / LỆCH TRỌNG TÂM & BUSINESS LOGIC

1. **Cú nhảy `BE` cắt non & Khoảng chết `-1R` (`trailing.rs:113-149`):** Trong [`calculate_profit_lock_details`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L113-L149), trước mốc kích hoạt `SL` đứng chết dí ở mức lỗ ban đầu (`-1R`), khiến lệnh vùng đi ngang đi được nửa đường quay đầu vẫn chịu nguyên `Hard SL`; vừa chạm mốc kích hoạt lại ép `SL` nhảy thẳng lên trên `net_be_dist`, khóa quá sát khiến lệnh chết non khi giá rung nhẹ.
2. **Siết chặt SL ngược chiều khi biến động tăng (`trailing.rs:140`):** `chaos_tighten_strength` lấy `chaos_index` khung `1m` để **kéo SL lên sát giá hơn** đúng lúc thị trường đang rung lắc mạnh, làm tăng xác suất bị râu quét văng giữa sóng tăng đẹp.
3. **Bỏ quên `suggested_tp` của `RangeOsc` & `ClimaxReversal` (`entry.rs:104`):** [`prepare_entry_order`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/entry.rs#L102-L105) ép cứng `tp_price: None` cho mọi lệnh, đẩy các lệnh đánh biên đi ngang vào cơ chế Trailing có khoảng chết ở trên nên vừa không chốt được ở biên, vừa hay tụt về `Hard SL`.
4. **Phân loại `RangeBound` thành nhóm mặc định chứa mọi trạng thái thừa (`gatekeeper/regime.rs:78-83`):** [`classify_macro_regime`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L78-L83) chỉ cần trượt đồng thuận `er` và `adx/impulse` là đẩy hết vào `RangeBound` (log Round 5 cho thấy `94.1%` thời gian là `RangeBound`, còn `Trending` chỉ còn `0.8%`).
5. **Nghịch lý cổng `Trending` với `TrendPBScanner`:** [`TrendPBScanner`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs) bắt nhịp giá hồi về `KAMA`, nhưng đúng lúc giá hồi đi ngang thì `efficiency_ratio` sụt giảm → `Gatekeeper` đóng luôn chế độ `Trending`, khóa cổng không cho `TrendPBScanner` chạy (chỉ mở `0.7%` số nến trong Round 5).
6. **Chấm điểm ngược pha thống kê ở `ReversalScanner` (`reversal.rs:209-240`):** Dùng `sat_unbounded` thưởng điểm tự tin tiến sát `1.0` khi độ lệch `z_score` càng cực đoan (`-5 sigma`) — thực tế biến các cú bắt dao rơi nguy hiểm nhất thành các lệnh có điểm tự tin cao nhất.
7. **Liên đới `trading_bot` — Bộ máy Overfit ở `ProspectorRunner`:**
   - [`calculate_enhanced_fitness_for_window`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L834) chỉ đòi hỏi trung bình `0.40` lệnh mỗi ngày cho không gian tới `68` gen DNA.
   - Đánh giá OOS cho phép chu kỳ chỉ phát sinh `1` lệnh OOS vẫn đỗ (`12/24` chu kỳ Round 5), khiến DNA học vẹt quá khứ.
8. **Liên đới `ferro_trade` — Thứ tự xử lý cuối nến `1m` ([broker.rs:350-377](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/broker/broker.rs#L350-L377)):** Trong mỗi nến `1m`, `process_intrinsic_sl_tp` kiểm tra chạm SL/TP trước, sau đó `update_peak` mới cập nhật `highest_favorable_price`, rồi `strategy.next` (`manage_trailing_stop`) mới dời SL ở cuối nến. Nếu sau này `LIVE` dời SL theo từng giây `MarkPrice`, hành vi giữa `Paper 1m` và `LIVE` sẽ có độ trễ khác nhau cần tính trước.

---

## 4. 🔀 SAI TRÁCH NHIỆM (Misplaced Responsibility)

1. **Scanner tự duyệt `R:R`, rồi Risk tự sửa `SL` & vứt `TP`:** `RangeOscScanner` ([range_osc.rs:338-354](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L338-L354)) và `ReversalScanner` ([reversal.rs:248-278](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L248-L278)) tự tính `suggested_sl`, `suggested_tp` và kiểm tra `min_rr_ratio`. Sau đó [`entry.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/entry.rs#L61-L105) lại sửa `initial_sl` qua `clamp_sl_price` (làm sai tỷ lệ Lời/Lỗ đã kiểm tra trước đó) rồi vứt `tp_price: None`.
2. **`clamp_sl_price` tự ý cắt cụt SL thay vì từ chối lệnh ([clamp.rs:57-79](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs#L57-L79)):** Đáng lẽ khi `SL` vượt giới hạn an toàn phải báo **Veto hủy kèo**, thì hàm này lại kéo ép SL về sát giá tại `safe_liq_dist`, làm SL mất hoàn toàn điểm tựa kỹ thuật.
3. **`MomentumIgnition` tự đo lại độ nén & đứng cả 2 chân ở `Trending` lẫn `RangeBound` ([eligibility.rs:12-27](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L12-L27), [momentum_ignition.rs:128](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L128)):** Tự tính `compute_squeeze_point` riêng trên `bbands_momentum` thay vì tách mạch rạch ròi vai trò nhận diện nén của tầng `Matrix`/`Gatekeeper`.
4. **Telemetry trong [`strategy.rs:237-245`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L237-L245) gọi lại logic Gatekeeper:** Khi có vị thế mở, khối ghi log lại tự gọi lại `check_economic_floor` và `classify_macro_regime` thay vì dùng trạng thái chuẩn hóa một lần.

---

## 5. 📡 CHỈ BÁO / TÍN HIỆU (Indicators & Signals) SAI HOẶC THỪA

1. **Tách đôi chỉ báo trùng bản chất trong [`IndicatorsConfig`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L19-L83):** Đẻ thành `kama_trend` vs `kama_reversal`, `price_z_trend` vs `price_z_reversal`, `bbands` vs `bbands_momentum`, `atr_sl` vs `atr_signal` — đẩy số lượng gen toàn cục lên `68` gen dù nhiều trục đo cùng một bản chất.
2. **Gen `AtrSlParams::timeframe` chọn tự do `1m, 3m, 5m, 10m` ([config/indicators.rs:209-217](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L209-L217)):** Làm độ rộng thước đo `atr_sl` thay đổi gấp nhiều lần mỗi khi GA đổi khung thời gian, gây nhảy nấc khi đóng nến MTF và phá vỡ cân bằng của `SL_Floor`/`SL_Ceiling`.
3. **Đưa `chaos_index` (`MicroChaos` khung `1m`) vào `manage_trailing_stop` ([trailing.rs:243](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L243)):** Chỉ báo đo nhiễu ngắn hạn ở `1m` hay nhảy gai đột ngột giữa xu hướng, không phù hợp để trực tiếp siết SL vị thế đang chạy.
4. **Nhiều tầng `ATR` quy đổi chồng chéo ở Scanner:** `atr_signal`, `bb_atr`, `bb_mom_atr`, `kama_trend_atr`, `kama_reversal_atr` cùng tồn tại song song ([sensors/mod.rs:118-187](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L118-L187)), trong đó `atr_signal` còn được các Scanner tự quy đổi ngược xuống khung cơ sở.

---

## 6. ⚔️ CHỒNG CHÉO TẠO NGHỊCH LÝ & VÁ VÍU

1. **Nghịch lý `EV Hurdle 2.5x` vs `tp_price = None`:** [`ev_hurdle.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/ev_hurdle.rs#L31-L89) và `RangeOsc`/`ClimaxReversal` bắt buộc `suggested_tp` phải đủ xa phí và đạt `min_rr_ratio`, nhưng [`entry.rs:104`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/entry.rs#L104) vứt bỏ `suggested_tp` (`tp_price: None`) → kiểm tra gắt ở cửa trước bằng một mục tiêu không dùng ở cửa sau.
2. **Nghịch lý `Zombie (Guard 5)` bóp chết lệnh thắng lớn ([trailing.rs:330-364](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L330-L364)):** Đếm thời gian đứng im từ `peak_timestamp` thay vì từ lúc vào lệnh; khi hết giờ mà lệnh đang lãi vẫn bật `zombie_tighten = true` kéo khóa lãi sát lên `max_profit_lock_ratio` → biến cơ chế giải phóng lệnh kẹt thành cơ chế siết lệnh thắng đang tích lũy.
3. **Nghịch lý 3 cửa kiểm soát SL & Vốn lệch pha nhau:** `Arbiter` kiểm tra `validate_structural_sl` theo `safe_liq_dist` (`3.315%` ở 20x), `entry.rs` nắn SL qua `clamp_sl_price`, còn `AssetActor` kiểm tra đủ `21$` theo `max_capital_pct` — ba nơi chạy ba thước đo khác nhau.
4. **Miếng vá chống nhảy bậc MTF ở `MomentumIgnition` ([momentum_ignition.rs:139-140](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L139-L140)):** Điều kiện `prev_close <= prev_bb_mom_u.min(bb_mom_u)` là miếng vá đối phó việc dải MTF nhảy nấc khi đóng nến, nhưng vẫn tạo tín hiệu phụ thuộc đúng phút đóng nến MTF.
5. **Miếng vá `enforce_invariants_for_base` ghi đè DNA ([config/mod.rs:100-143](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L100-L143)):** Âm thầm kẹp lại các giá trị `timeframe` và `long_period` sau khi GA giải mã DNA, làm nhiều bộ gen khác nhau cho ra cùng một cấu hình giống hệt nhau.
6. **Chồng chéo bộ đệm `box_shock_atr_threshold` trong `RangeOsc` với vỏ `FlashCrashBreaker`:** Tự tạo cơ chế cắt sốc riêng cho hộp (`range_osc.rs:136-165`) sau khi đã tắt cầu dao sốc chung ở Gatekeeper.

---

## 7. 🔗 DÙNG CHUNG BIẾN SAI CHỖ (Improper Sharing)

1. **`atr_sl` bị dùng chung cho 4 vai trò khác bản chất:** Đệm SL ban đầu ở 5 Scanner, Fallback `get_initial_sl`, Bước chống spam `0.05 * current_atr` của `Guard 4` ([trailing.rs:446](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L446)), và vỏ `FlashCrashBreaker` ([gatekeeper/mod.rs:160](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L160)). Trong khi Anti-Spam Trailing nên bám vào đơn vị rủi ro `one_r` của lệnh chứ không phụ thuộc khung thời gian của `atr_sl`.
2. **`max_profit_lock_ratio` dùng chung giữa `Trend`, `Reversion` và `Zombie` ([trailing.rs:272-387](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L272-L387)):** Dù đã tách riêng `trend_*` và `reversion_*` cho mốc BE và tốc độ khóa, nhưng trần khóa lời cao nhất lại ép chung 1 biến và còn bị `zombie_tighten` mượn lại.
3. **`vol_z_score` (`config/indicators.rs:341-346`) ép chung 1 chu kỳ lookback cho 4 Scanner khác hẳn nhau:** `MomentumIgnition` (bùng nổ phá nén), `Absorption` (hấp thụ trong nén), `RangeOsc` (kiểm tra breakout giả), và `ClimaxReversal` (cao trào cực hạn) đều dùng chung 1 biến `vol_z_score.lookback`.

---

## 8. 🏷️ LOẠN ĐẶT TÊN & ĐẶT TÊN SAI BẢN CHẤT

1. **Cùng 1 khái niệm tiền cọc nhưng 2 tên khác nhau:** [`RiskBaseParams::max_margin_pct`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L24) (còn mang alias `max_cap_fraction`) vs [`RuntimeMarketContext::max_capital_pct`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L479).
2. **Đặt tên đánh số nhảy cóc trong `trailing.rs`:** Có `Guard 1`, `Guard 4`, `Guard 5` ([trailing.rs:199-206](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L199-L206)), không hề có `Guard 2` và `Guard 3`.
3. **Tên `Guard 5` / `ZOMBIE RELEASE` sai hành vi nhánh lãi:** Nói là giải phóng lệnh chết đứng im, nhưng thực tế lại đếm từ đỉnh lãi `peak_timestamp` và siết cổ lệnh đang lãi to.
4. **Tên `suggested_tp` và `min_rr_ratio` ở `RangeOsc`/`ClimaxReversal` sai bản chất thực thi:** Gọi là Take Profit và tỷ lệ Lời/Lỗ nhưng thực tế `entry.rs` đặt `tp_price: None` (không hề chốt lời tại TP).
5. **Một struct hai tên giữa config và alias:** `MacroRegimeConfig` được đặt alias là `GatekeeperConfig` ([config/gatekeeper.rs:12,43](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L12-L43)); `max_profit_lock_ratio` mang alias `mega_trend_lock_ratio`; `min_directional_force` mang alias `kama_slope_threshold`.

---

## 🧭 Thứ Tự Gỡ Rối Từ Gốc (Không Vá Víu)

1. **Bước 1 — Hoàn thiện Tầng Risk (`helios/src/risk/` + đồng bộ `RiskBaseParams` / `AssetActor`):**
   - Khôi phục luồng `risk_per_trade_pct`, bỏ `max_margin_loss_ratio`, thống nhất 1 cửa Veto & kẹp SL `[SL_Floor .. SL_Ceiling]`, tách hàm Trailing thuần gọn nhẹ (bỏ `chaos_tighten_strength`, bỏ cú nhảy BE cắt non & Dead Gap, sửa `Zombie`), và chuẩn hóa tên gọi.
2. **Bước 2 — Dọn sạch Tầng Scanners & Arbiter (`scanners/` + `arbiter/`):**
   - Giải quyết dứt điểm mâu thuẫn `suggested_tp` / `ev_hurdle` / `min_rr_ratio` và 5 biến `struct_sl_buffer_atr`; xử lý lỗi bắt dao rơi ở `ReversalScanner` và phân tách rạch ròi vai trò của `MomentumIgnition` vs `Absorption` vs `RangeOsc`.
3. **Bước 3 — Thu gọn Chỉ báo, Gatekeeper & Cầu nối `trading_bot`:**
   - Gộp các chỉ báo trùng lặp ở `IndicatorsConfig` (giảm từ `68` gen xuống mức GA hội tụ được), sửa phân loại `Trending` vs `RangeBound`, đồng bộ `helios_stage_check` (`set_active_scanners/regimes`), và nối luồng `MarkPriceTick` cho LIVE `AssetActor` + sửa cửa kiểm tra OOS ở `ProspectorRunner`.

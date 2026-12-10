# 🔍 Báo Cáo Quét Toàn Cảnh Bất Cập Sprint 2: `MomentumIgnition`, Cảm Biến Vi Mô & `Arbiter`

> **Phạm vi kiểm tra:** Toàn bộ luồng dữ liệu từ tầng cấu hình (`config/indicators.rs`, `config/tactical.rs`, `config/mod.rs`), tầng cảm biến (`sensors/mod.rs`, `matrix/regime.rs`), `MomentumIgnitionScanner` (`scanners/momentum_ignition.rs`), `HeliosArbiter` (`arbiter/*.rs`), `HeliosStrategyV3` (`strategy.rs`) tới log thực nghiệm Sprint 0 (`run_walk_forward_smart_seed_20261207_010829/system.log`).

---

## 📊 Tóm Tắt Thực Trạng Từ Log Sprint 0
* Trong [system.log](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/logs/run_walk_forward_smart_seed_20261207_010829/system.log), khi cô lập chạy riêng `MomentumIgnition` trong chế độ `Trending`:
  * Tổng hợp phễu hoạt động: `Eligible: 2747 | Triggered: 12 | Won: 12 | Vetoed: 0` (tỷ lệ bóp cò chỉ ~`0.44%` tổng số nến hợp lệ; trung bình hơn `228` nến `Trending` mới phát `1` lệnh).
  * Cấu hình DNA Champion đang chọn ở cuối phiên: `bb_mom = (T10m, p=14, dev=2.50) | squeeze = 0.55 | vol_z = 2.30 | clv = 0.25 | max_ext = 3.40 | max_adv = 0.450`.
  * Xuất hiện các lệnh thua chuỗi `#004, #005, #006` và tỉ lệ kích hoạt quá thưa dù `Arbiter` không veto lệnh nào (`Vetoed: 0`) — cho thấy các điểm nghẽn và sai lệch nằm ngay trong cụm **Cảm biến Vi mô ↔ `MomentumIgnition` ↔ `Arbiter`**.

---

## 1. 🗑️ Thừa (Biến Chết, Tham Số Không Tác Dụng, Chốt Chặn Dư)
1. **Biến chết `chaos_penalty` & hàm giả `compute_confidence` trong `Arbiter`:**
   - [arbiter/mod.rs:72-74, 185, 218, 228, 460, 543, 588](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L72-L74), [arbiter/types.rs:52](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/types.rs#L52), [arbiter/confidence.rs:12-18](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L12-L18), [defense_ledger.rs:902](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/defense_ledger.rs#L902).
   - `chaos_penalty` luôn bị gán cứng `0.0`; hàm `compute_confidence` bỏ qua hai tham số `_chaos_index` và `_max_chaos_penalty`, không còn được `HeliosArbiter::process_tick_with_tracker` dùng nhưng vẫn kéo theo cả chục unit test cũ trong [test_conflict_resolution.rs:10-247](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/tests/arbiter/test_conflict_resolution.rs#L10-L247).
2. **`vol_sma` (`VolMaParams`, cố định `20` nến) dư thừa bên cạnh `vol_z_score` trong `MomentumIgnition`:**
   - [momentum_ignition.rs:219-239](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L219-L239), [indicators.rs:293-297](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L293-L297).
   - Đã có `vol_z_score` (lấy từ chu kỳ DNA động) đo độ đột biến khối lượng so với trung bình trượt, nhưng `MomentumIgnition` vẫn đọc thêm `vol_sma` cố định `20` nến để tính `vol_pen`. Việc nhận diện thị trường `0-vol` hoàn toàn có thể đọc trực tiếp từ dữ liệu hoặc `vol_z_score` mà không cần thêm một chỉ báo cố định `period = 20`.

---

## 2. 🕳️ Thiếu (Lỗ Hổng Guard, Thiếu Telemetry Soi Phễu Lọc)
1. **Thiếu kiểm tra sớm `prev_bb_mom_atr` ở cổng guard đầu hàm:**
   - [momentum_ignition.rs:104-125](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L104-L125).
   - Khối kiểm tra dữ liệu đầu vào chặn đủ `bb_mom_u`, `bb_mom_l`, `atr_signal`, `atr_sl` nhưng bỏ sót `prev_bb_mom_atr`, để lọt xuống tận bước tính `prior_mom_squeeze` (dòng `128-134`) mới loại.
2. **Mù thông tin vì sao `MomentumIgnition` rớt `99.56%` số nến hợp lệ (`2747` → `12`):**
   - [strategy.rs:327-341](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L327-L341).
   - `DefenseLedger` có thống kê lý do rớt cho `TrendPullback` (`on_trend_pb_tick`), nhưng hoàn toàn không ghi nhận tỷ lệ rớt theo từng cổng bên trong `MomentumIgnition` (`prior_mom_squeeze`, `Rising Edge`, `RegCLV`, `true_range`, `dir_force`, `min_activation_score`). Khi chỉnh sửa sẽ khó nhìn rõ cổng nào đang bóp nghẹt tín hiệu.

---

## 3. ❌ Sai / Bugs / Lệch Business Logic
1. **Đóng băng MTF `10` phút & lệch thang đo `sqrt` tại `bbands_momentum` và `atr_signal` (lặp lại lỗi `[H-V3-01]` của Sprint 1):**
   - [indicators.rs:185-230](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L185-L230), [momentum_ignition.rs:138-153](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L138-L153).
   - Trên nền nến `1m`, `bbands_momentum.timeframe` và `atr_signal.timeframe` đang cho phép GA nhảy lên `T3m, T5m, T10m` (Champion Sprint 0 chọn `T10m`!).
   - **Hậu quả 1:** Suốt `10` nến `1m` liên tiếp, biên `bb_mom_u/l` và `atr_signal` bị **đứng im thành bậc thang `10` phút**, khiến điều kiện cắt biên `Rising Edge` (`close > bb_mom_u && prev_close <= prev_bb_mom_u.min(bb_mom_u)`) phụ thuộc nặng vào khoảnh khắc đóng nến `10m` và mất khả năng phản ứng realtime từng phút.
   - **Hậu quả 2:** Để chữa cháy cho `atr_signal` khác khung `base_tf`, dòng `150` ép chia cho căn bậc hai chênh lệch thời gian (`base_equiv_atr`). Phép quy đổi này sai trên chuỗi giá có đuôi dày và tạo bước nhảy đột ngột mỗi khi GA đổi gen `timeframe`.
2. **Mâu thuẫn vai trò của `bbands_momentum.nbdev` (`1.5 .. 3.0`) giữa 2 dòng kế tiếp:**
   - [matrix/regime.rs:14-34](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L14-L34), [momentum_ignition.rs:128-140](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L128-L140).
   - Dòng `128-133` gọi `compute_squeeze_point(..., sensors.bb_mom_nbdev)` vốn **chia ngược cho `nbdev` nên triệt tiêu hoàn toàn ảnh hưởng của `nbdev`** ở bước đo độ nén `squeeze`.
   - Nhưng ngay dòng `139-140`, bước `Rising Edge` lại lấy nguyên biên `bb_mom_u / bb_mom_l` (vốn nhân thẳng theo `nbdev`) để quyết định có nổ breakout hay không. Tức `nbdev` không tắt hẳn mà lại kiểm soát độ khó phá biên ở một bước khác — nếu không nhận thức rõ, rất dễ hiểu nhầm là `nbdev` vô dụng hoàn toàn hoặc để dải trùng lắp với `squeeze_threshold`.
3. **Bẫy sụp đổ không gian gen trong `enforce_invariants_for_base` khi chạy trên khung `Base >= 3m`:**
   - [config/mod.rs:100-134](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L100-L134).
   - Khi chạy chiến lược trên nến gốc `5m`, các gen `timeframe` có dải `1m, 3m, 5m, 10m` của `bbands_momentum` và `atr_signal` bị ép lén về `5m` → nhiều gen khác nhau cho ra cùng 1 kết quả, làm nhiễu GA Optimizer.

---

## 4. 🔀 Sai Trách Nhiệm (Misplaced Responsibility)
1. **`MomentumIgnition` còn gánh logic Risk ở phần đặt SL cuối hàm:**
   - [momentum_ignition.rs:94, 121-122, 249-262](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L94).
   - Đọc `atr_sl` ngay cổng vào `L121` (trước cả kiểm tra mẫu hình!) và tự tính `sanitize_structural_sl`. *(Hạng mục này đã được đưa vào Plan Mảng 2 Sprint 1 để tách sạch về `InitialSlResolver` ở Tầng Risk).*
2. **`HeliosArbiter::process_tick_with_tracker` ôm luôn `RegimeGatekeeper` (Tầng 1):**
   - [arbiter/mod.rs:164-191](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L164-L191).
   - Trọng tài đấu thầu (Tầng 3) kiêm luôn việc gọi cầu dao thị trường (Tầng 1). Khi chỉ giữ 1 scanner ở Sprint 1–2, luồng đấu thầu gần như chỉ làm nhiệm vụ trung chuyển qua `ev_hurdle` (với `MomentumIgnition` là nhánh rỗng `None`) và bọc `Gatekeeper`.

---

## 5. 📡 Chỉ Báo / Tín Hiệu / Bộ Lọc Sai Hoặc Chồng Chéo
1. **Dùng hai bộ thước ATR vi mô lệch trục ngay bên trong cùng 1 Scanner (`bb_mom_atr` vs `atr_signal`):**
   - [sensors/mod.rs:148-157, 187](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L148-L157), [momentum_ignition.rs:128-172](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L128-L172).
   - Bước 1 dùng `bb_mom_atr` (theo chu kỳ & khung của `bbands_momentum`) để đo độ nén trước breakout.
   - Bước 2 trên **cùng cây nến breakout đó** lại dùng `atr_signal` (chu kỳ riêng + khung thời gian riêng + chia `sqrt`) để đo lực thân nến (`RegCLV`) và trần quá đà (`max_breakout_extension_atr`). Hai thước đo biên độ vi mô khác khung có thể lệch pha nhau đáng kể.

---

## 6. ⚔️ Chồng Chéo Tạo Nghịch Lý & Vá Víu
1. **Kiểm tra đúp `min_activation_score = 0.05` & bộ đếm chết `LowConfidence`:**
   - [momentum_ignition.rs:245-247](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L245-L247) ↔ [arbiter/mod.rs:293-294, 375](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/mod.rs#L293-L294) ↔ [arbiter/confidence.rs:25-37](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L25-L37).
   - Scanner đã loại `raw_score < min_act` ở bên trong trước khi tạo `Proposal`, nhưng ra tới `Arbiter` vẫn gọi `compute_calibrated_confidence(raw_score, min_act)` kiểm lại đúng điều kiện đó. Kết quả là `AuctionStatus::LowConfidence` không bao giờ được ghi nhận cho `MomentumIgnition`, trong khi ngưỡng `0.05` quá thấp không lọc được kèo điểm yếu lọt qua cổng.
2. **Lọt kèo đánh ngược xu hướng mạnh vì `max_adverse_force` mở tới `0.50` (`0.450` ở Champion Sprint 0):**
   - [tactical.rs:130-133](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L130-L133), [momentum_ignition.rs:184-188](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L184-L188).
   - Ở Champion Sprint 0, `max_adverse_force = 0.450` đồng nghĩa ngay cả khi `DI+` và `DI-` đang lệch ngược tới `45` điểm phần trăm (`Trending` rất rõ về một phía), chỉ cần một cây nến giật ngược phá dải vi mô là `MomentumIgnition` vẫn vào lệnh **đâm đầu ngược xu hướng vĩ mô**. Đây là câu hỏi nghiệp vụ cốt tử cho Sprint 2: `MomentumIgnition` trong `Trending` có được phép đi ngược `directional_force` mạnh hay nên tách/siết bản chất?

---

## 7. 🔗 Dùng Chung Biến Sai Chỗ
1. **Hiển thị nhầm trục `squeeze` trên Telemetry (`Matrix` vs `MomentumIgnition`):**
   - [strategy.rs:313-322](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs#L313-L322), [matrix/mod.rs:16, 53](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/mod.rs#L16).
   - `MarketMatrixV3::squeeze_intensity` tính từ `bbands` (phục vụ `AbsorptionScout` & `RangeOsc`), còn `MomentumIgnition` tính `prior_mom_squeeze` từ `bbands_momentum`. Khi cô lập chạy `MomentumIgnition`, `DefenseLedger` / `Heartbeat` vẫn in ra chỉ số `squeeze` của `bbands` chứ không phải độ nén thực tế mà `MomentumIgnition` vừa dùng để vào lệnh.

---

## 8. 🏷️ Loạn Đặt Tên & Đặt Tên Sai Bản Chất
1. **`ArbiterDecision::chaos_penalty` & `HeliosArbiter::compute_confidence`:** Tên mang nghĩa phạt điểm vì bão nhưng giá trị luôn là `0.0` và bỏ qua biến bão.
2. **`base_equiv_atr` trong `MomentumIgnition`:** Gợi cảm giác là ATR trên khung gốc `Base`, nhưng thực chất lấy từ `atr_signal` (có thể ở `T10m`) rồi chia căn bậc hai thời gian.

---

## 🧭 Thứ Tự Đề Xuất Để Thảo Luận Tái Thiết Sprint 2 Từ Gốc
1. **Bước 1 — Dọn dứt điểm `Arbiter` & Telemetry trước (nhẹ, không đụng chiến thuật):**
   - Xóa biến chết `chaos_penalty` / `compute_confidence` thừa; sửa trùng lặp kiểm `min_activation_score` hai lần (để Scanner trả `raw_score`, hoặc quy trách nhiệm rõ 1 nơi) và bổ sung bộ đếm lý do lọc cho `MomentumIgnition`.
2. **Bước 2 — Chuẩn hóa cụm Cảm biến Vi mô của `MomentumIgnition` (chữa tận gốc MTF & thước ATR):**
   - Quyết định dứt điểm bỏ gen `timeframe` nhảy bậc `1m..10m` trên `bbands_momentum` & `atr_signal` (chuyển về cửa sổ trượt trên `base_tf` tương tự cách làm `atr_sl` `15m` ở Sprint 1, bỏ chia `sqrt`), và quyết định có gom `bb_mom_atr` / `atr_signal` về 1 thước thống nhất hoặc giữ rạch ròi vai trò + dọn `vol_sma(20)` hay giữ lại.
3. **Bước 3 — Tái thiết bản chất vào lệnh `MomentumIgnition` (Cổng lọc vs Điểm chất lượng):**
   - Trả lời thẳng: Trong `Trending`, `MomentumIgnition` có được phép đánh ngược `directional_force` tới `0.45` không? Nên lọc cứng bằng `Rising Edge + squeeze + nbdev` quá chặt (`0.44%` nến) hay chuyển các ngưỡng phụ sang hàm chấm điểm mượt để không bóp chết cơ hội mà vẫn chặn kèo bắt dao rơi (`#0004–#0006`)?

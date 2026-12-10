

## 📋 2. Bảng Tổng Hợp Chi Tiết 7 Mảng Risk (Đã Bàn ↔ Code Thật ↔ Sprint 0)

### Mảng 1: Quản lý vốn (`asset_budget`), Sizing & Đòn bẩy (`Base` vs `Nuke`)

| Điểm đã thảo luận | Trạng thái thảo luận | Thực tế code hôm nay & Baseline Sprint 0 |
| :--- | :--- | :--- |
| **Luồng `risk_per_trade_pct` vs van `max_margin_loss_ratio`** | Ban đầu đã từng nghiêng về **PA S1 (Equity Risk-Parity)**: tính size sao cho thua 1 lệnh chỉ mất đúng `%` trên `asset_budget` (ví dụ `2.5%` của `$60` = `$1.50`), kẹp trần `10%` tiền cọc (`max_margin_pct`), **bỏ `max_margin_loss_ratio`**. | Trong [strategy.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy.rs), hàm `update_market_context` **đang bỏ qua `ctx.risk_per_trade_pct`**. Còn [sizing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/sizing.rs) vẫn dùng `max_margin_pct` (`10%`) rồi bóp size bằng `max_margin_loss_ratio` (`0.20`). |
| **Tranh luận mới: Cố định `10%` cọc + Hạ đòn bẩy (`Cách C`) vs Co giãn size theo SL** | **Chưa chốt** (đã lưu vào [06_notes_leverage_budget_sizing_and_nuke_idea.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/06_notes_leverage_budget_sizing_and_nuke_idea.md)). Bạn thích ý tưởng giữ `10%` cọc + hạ đòn bẩy (`Base Leverage = 20x`, cao nhất `30x–50x`, siết SL tối đa quanh `1.5%`) để đạt lãi kép và luôn vượt sàn `$21`, nhưng vẫn cân nhắc lợi thế đồng đều rủi ro của **PA S1**. | Ở Sprint 0 (`20x`, vốn `$60`): khi đánh đủ `10%` (`$6`) thì notional là `~$115–$122` (dư sàn `$21`); nhưng khi `max_margin_loss_ratio` bóp cọc còn `$3.41` (lệnh `#0005`), notional tụt về `$68.1`. Nếu vốn giảm thêm hoặc dùng đòn bẩy thấp, rất dễ chạm ngưỡng `min_order_usd ($21)`. |
| **Đồng bộ tên biến & kiểm tra `$21` ở Bot** | Nhất trí chuẩn hóa tên (`max_margin_pct` vs `max_capital_pct`) và đồng bộ logic kiểm tra đủ `$21` của [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs). | `check_insufficient_budget_for_entry` trong [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L360-L390) đang chỉ lấy `budget * max_capital_pct * leverage`, chưa đồng bộ với công thức bóp size thật của `helios`. |
| **Ý tưởng lệnh `Nuke` (`max_asset_leverage`)** | **Ghi nhận cho tương lai (`[NOTES]`):** Chỉ dùng khi Scanner đạt độ tin cậy cực cao, và **bắt buộc hoàn nguyên về `Base Leverage`** ngay khi đóng vị thế. Chưa đưa vào Sprint 1 do rủi ro thanh lý sát (`~0.3%–0.4%` ở `100x–125x` Isolated) và chưa chứng minh được tiêu chuẩn tín hiệu "hoàn hảo". | Chưa có trong code. |

---

### Mảng 2: Đặt `Initial SL`, chuẩn `1R`, Khung `[SL_Floor .. SL_Ceiling]` & `Veto`

| Điểm đã thảo luận | Trạng thái thảo luận | Thực tế code hôm nay & Baseline Sprint 0 |
| :--- | :--- | :--- |
| **`SL_Ceiling` (chống lỗ `-40%..-60% ROE`) & `Veto` kèo đuổi** | Đã phân biệt rõ **`% ROE vị thế`** vs **`% Equity`**. Thống nhất cần **`SL_Ceiling`** lấy mức chặt nhất giữa: giới hạn `% ROE` (như `25%–30% ROE` ở `20x` tương ứng `1.25%–1.50%` giá), giới hạn `%` giá (chặn đòn bẩy thấp `1x–5x`), và `safe_liq_dist` của [liquidation.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs). Nếu SL vượt trần → **Veto hủy kèo**, cấm cắt cụt gượng ép. | [clamp.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/clamp.rs) (`clamp_sl_price`) hiện **chỉ im lặng cắt ngắn SL** về `safe_liq_dist` (`3.315%` giá = `-66.3% ROE` ở `20x`), hoàn toàn **không có `SL_Ceiling` theo ROE** và **không Veto kèo đuổi giá**. |
| **`SL_Floor` (chống SL mỏng `0.13%` dính nhiễu)** | Thống nhất cần sàn tối thiểu vượt xa phí và nhiễu thị trường; nhưng trong `/helios-debate` bị cảnh báo **không để `SL_Floor > SL_Ceiling`** gây Veto sạch coin biến động mạnh ở đòn bẩy cố định hoặc đè chết trên Forex đòn bẩy cao (`500x`). | [liquidation.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs) (`min_sl_dist_pct`) mới chỉ chặn đáy theo `effective_friction` (`~0.10%` giá) / `exchange_min_sl_pct` — quá mỏng trước nhiễu nến `1m`. |
| **Nguồn `atr_sl` & 5 gen `struct_sl_buffer_atr` của Scanner** | `/helios-debate` chỉ ra `AtrSlParams.timeframe` cho GA nhảy tự do (`1m..10m`) làm `SL_Floor` biến dạng gấp ~3–4 lần và dễ đâm vỡ `SL_Ceiling`; 5 gen `struct_sl_buffer_atr` cũng làm phình SL trước khi xuống [entry.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/entry.rs). **Chưa chốt** cách chuẩn hóa `atr_sl` không bị bẫy quy đổi hay nến `0-vol`. | [config/risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs) dùng `base_sl_atr = 2.0` (`#[dna(skip)]`) làm fallback, còn lại nhận `suggested_sl` từ Scanner (tính bằng `atr_sl` đang có gen `timeframe` + `period` riêng). |

---

### Mảng 3: `Breakeven`, `Trailing SL` & `chaos_tighten_strength` — **[ĐÃ CHỐT & LẬP `/plan`]**

| Điểm đã thảo luận | Trạng thái thảo luận | Thực tế code hôm nay & Phương án chốt trong `/plan` |
| :--- | :--- | :--- |
| **Lỗi cú nhảy `[NET BE]` & Khoảng chết `-1R`** | **ĐÃ CHỐT (`G1+`):** Đồng thuận dùng **`G1+` thuần `1R`**, giữ **Monotonic Ratchet**, xóa sổ Dead Gap `-1R` và cú nhảy `[NET BE]` (`#0002`, `#0010`).<br>- Chặn vùng chết lỗ phí `[entry, entry + friction)`: giữ SL ngoài vùng này cho tới khi công thức vượt `>= net_be_dist` (tránh đụng `Guard 1`). | [trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs) (`calculate_profit_lock_details`) vẫn giữ bản cũ cho tới khi gộp Sprint 1 thực thi. |
| **Động cơ `Trailing SL` (`1` bộ `3` gen & Tách `O(1)`)** | **ĐÃ CHỐT (`Phương án B` + `O(1)`):**<br>1. Gom về **`1` bộ `3` gen chung** (`start_buffer_r [1.00..2.50]`, `buffer_floor_r [0.30..1.00]`, `scale_r [2.50..12.00]`), bảo đảm `buffer_floor_r <= 1.00 <= start_buffer_r` (**0% Phanh-Ga**) + gắn `// TODO(Sprint-4+)` kiểm chứng lại khi mở `RangeOsc`/`ClimaxReversal`.<br>2. Tách lõi **`evaluate_trailing_stop_o1`** không đọc `HeliosSensors`/`MarketMatrixV3` (`fallback_atr: Option<f64>` chỉ cho lệnh `adopted`), đổi `Guard 4` sang `0.05 * one_r`. *(Sẵn sàng cho `@markPrice@1s` LIVE ở Sprint 3).* | Cần sửa đồng bộ tại `config/risk.rs`, `config/mod.rs`, `risk/mod.rs`, `trailing.rs`, `asset_actor.rs:729-735` và 4 file test (`test_trailing_stop.rs`, `test_stagnant_release.rs`, `test_strategy_lifecycle.rs`, `trailing_sl_test.rs`). |
| **`chaos_tighten_strength` & ranh giới `zombie_tighten`** | **ĐÃ CHỐT:** **Bỏ hẳn `chaos_tighten_strength`** và **bỏ `zombie_tighten` / `max_profit_lock_ratio`** khỏi Trailing (lệnh đang lãi để `G1+` tự quản; giữ nhánh `close` hòa/lỗ chờ Mảng 5). **Bắt buộc gắn `// TODO(Sprint-1-Verify)`** trong code để kiểm chứng lại trên `walk_forward_smart_seed` / `paper_forward_test` sau Sprint 1–2–3. | Trong code cũ `trailing.rs:141-143, 350-387` vẫn còn dùng chung `max_profit_lock_ratio`; sẽ tháo sạch khi chạy Plan Mảng 3. |

---

### Mảng 4: Chốt lời `tp_price`, `EV Hurdle` & `min_rr_ratio` (Split-Brain Tầng 2 ↔ Tầng 3) — **[ĐÃ CHỐT & LẬP `/plan`]**

| Điểm đã thảo luận | Trạng thái thảo luận | Thực tế code hôm nay & Phương án chốt trong `/plan` |
| :--- | :--- | :--- |
| **`entry.rs` vứt `suggested_tp` (`tp_price: None`)** | **ĐÃ CHỐT (`TP-A` Dual-Track Trung Thực + 3 chốt nhánh `/grill-me`):**<br>1. `entry.rs` truyền thẳng **`tp_price: decision.final_tp`** + **Fail-Closed** nếu `Some(tp)` bị NaN/sai phía `price` (`asset_spec.rs` log `warn!` nếu rounding sàn rơi TP).<br>2. `G1+` Trailing SL trong `trailing.rs` kẹp `SL` luôn cách `tp_price` tối thiểu `min_sl_dist` (tránh SL đè sát/vượt TP trên cả lệnh mới lẫn vị thế `adopted` có TP).<br>3. Trong `Arbiter`, chỉ gọi kiểm `EV Hurdle` + `min_rr_ratio` (trên `resolved_sl`) khi `suggested_tp` là `Some(tp)`, gỡ vỏ `Track 2` cho `None`, sửa nhãn `cards.rs:218` thành `[Fixed TP + Trailing SL]`. *(Thẩm định lại `min_ev_hurdle_ratio`, `min_rr_ratio` & `kama_mid` TP lùi sang Sprint 4+ khi mở `RangeOsc`/`ClimaxReversal`, gắn `// TODO(Sprint-4+)`).* | [entry.rs:100-105](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/entry.rs#L100-L105) vẫn đang ép cứng `tp_price: None` và [cards.rs:218](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/telemetry/cards.rs#L218) vẫn in `[Trailing Only]` cho tới khi gộp Sprint 1 thực thi. |

---

### Mảng 5: `Zombie`, `Cooldown` & Hàng rào kỹ thuật (`Guard 1/4/5`) — **[ĐÃ CHỐT & LẬP `/plan`]**

| Điểm đã thảo luận | Trạng thái thảo luận | Thực tế code hôm nay & Phương án chốt trong `/plan` |
| :--- | :--- | :--- |
| **`Zombie` (`Stagnant Time-Stop`)** | **ĐÃ CHỐT:** Đếm thời gian sống từ **`entry_time` (`entry_bar`)** qua `dt` (miễn nhiễm nghỉ cuối tuần `48h`), và **chỉ đóng lệnh khi đồng thời hết giờ VÀ cả giá hiện tại lẫn `SL` đều chưa vượt qua vùng đủ bù phí (`net_be_dist`)**. Đã có lãi thực thì giữ nguyên cho `G1+` Trailing SL lo. *(Giữ nguyên gen `max_stagnant_hold_mins [15..720]`.)* | [trailing.rs:330-365](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L330-L365) vẫn đang đếm từ `peak_ts_opt` và bật `zombie_tighten`; sẽ đổi sang `entry_time` khi gộp Sprint 1. |
| **Xóa `Cooldown` cả Lớp 1 & Lớp 2 (khớp `1:1` Backtest ↔ Paper ↔ Live)** | **ĐÃ CHỐT:**<br>1. **Xóa sạch Lớp 2:** Gỡ bỏ `4` biến `Cooldown` thừa ở [config/risk.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L165-L182) và toàn bộ `EngineCooldownGuard` ở `AssetActor`.<br>2. **Xóa luôn Lớp 1 (`REVENGE RE-ENTRY BLOCKED` — `closed_intra_candle`):** Kiểm tra code phát hiện `ferro_trade` Backtest không có Lớp 1; xóa khỏi `AssetActor` để **Backtest = Paper = Live (`1:1`)**, xử lý chất lượng vào lệnh từ gốc `Gatekeeper` & `Entry`. | [asset_actor.rs:1041-1064](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L1041-L1064) vẫn còn giữ cả Lớp 1 và Lớp 2; sẽ gỡ sạch trong Plan Mảng 5. |
| **Đổi tên `3` Chốt & Chuyển `Anti-Spam` về `trading_bot`** | **ĐÃ CHỐT (Single Responsibility):**<br>1. Đổi tên rõ `3` chốt trong `trailing.rs`: **Chốt 1 (`Stagnant Time-Stop`)**, **Chốt 2 (`Exchange & TP Distance Guard`)**, **Chốt 3 (`Monotonic Ratchet`)**.<br>2. **Gỡ bỏ hẳn bước nén `Guard 4` (`0.05 * atr_sl`) khỏi `helios`** (chỉ giữ `Monotonic Ratchet` thuần); trách nhiệm chống spam API sàn (`tick_size * 0.5` hiện có + throttle `@markPrice@1s` ở Sprint 3) thuộc hẳn về **`trading_bot::OrderExecutor`** (`// TODO(Sprint-3)`). | `trailing.rs:432-446` vẫn còn `Guard 4` phụ thuộc `atr_sl`; `OrderExecutor` ([order_executor.rs:359-405](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/order_executor.rs#L359-L405)) đã sẵn lớp lọc `tick_size * 0.5`. |

---

### Mảng 6: Giám sát Realtime `MarkPrice` (`LIVE`) vs `1m` (`Paper`) & Độ trễ `Bot Engine` — **[ĐÃ LƯU SANG SPRINT 3 (`TODO` & `ROADMAP`)]**

| Điểm đã thảo luận | Trạng thái thảo luận | Thực tế code hôm nay |
| :--- | :--- | :--- |
| **Ranh giới Realtime (`LIVE`) vs `Base Timeframe` (`Paper`)** | Đã chốt nguyên lý vận hành: **LIVE giám sát giá realtime từng giây (`@markPrice@1s`)**, còn **Paper / `walk_forward_smart_seed` chạy trên `base_timeframe` (`1m`)**. Để LIVE chạy được từng giây, bắt buộc phải **tách hàm Trailing In-Trade thành hàm thuần `O(1)` độc lập khỏi `IndicatorManager`** (nếu không `HeliosBridge::evaluate_live_tick` sẽ dựng lại toàn bộ cache chỉ báo mỗi giây). | `binance_stream.rs` mới chỉ có `MarkPriceTick` trong unit test; [asset_actor.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs#L962-L995) chỉ chạy `HeliosBridge::evaluate_live_tick` **mỗi phút 1 lần khi đóng nến `1m`**. *(Hạng mục nối `@markPrice@1s` vào `AssetActor` đang nằm ở Sprint 3 của `ROADMAP.md`, nhưng phần tách hàm thuần `O(1)` trong `helios` có thể thiết kế sẵn ngay từ Sprint 1).* |

---

### Mảng 7: Kiến trúc đa thị trường (Crypto / Forex / Chứng khoán) — **[ĐÃ LƯU SANG SPRINT 4+ (`TODO` & `ROADMAP`)]**

| Điểm đã thảo luận | Trạng thái thảo luận | Thực tế code hôm nay |
| :--- | :--- | :--- |
| **Có nên dùng `Factory/Template Method` tách Risk theo từng thị trường?** | Đã thống nhất **KHÔNG tách class Risk riêng** cho Crypto/Forex/Chứng khoán (tránh nhân bản code `3x`). Toán học Risk (`1R`, `Trailing`, đếm `bar`) giữ **1 lõi Universal duy nhất**; sự khác nhau của sàn xử lý qua tham số hợp đồng (`MMR` nội suy theo `leverage`, `friction`, `exchange_min_sl_pct`, đếm nến thực tránh giờ nghỉ cuối tuần). Chỉ lưu ý ngoại lệ **Gap qua đêm** (Chứng khoán/Hàng hóa) không thể chống bằng Trailing SL. | `resolve_effective_mmr` và `min_sl_dist_pct` trong [liquidation.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/liquidation.rs) đã xử lý đa thị trường qua thông số hợp đồng. |

---

## 📌 GHI NHẬN BỔ SUNG TỪ PHẢN BIỆN MẢNG 2 (2026-12-08)

### A. Toàn bộ biến thể `ATR` hiện có trong `helios` — Phân tầng, Chỗ dùng sai & Lịch xử lý theo Mảng/Sprint

*(Nguồn code: [sensors/indicators.rs:79-126](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/indicators.rs#L79-L126), [sensors/mod.rs:101-188](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L101-L188), [gatekeeper/mod.rs:73,111](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L73))*

| Tầng đúng bản chất | Các biến đang có | Đang làm nhiệm vụ gì? | Chỗ sai mục đích hiện tại | Thuộc Mảng / Sprint nào xử lý? |
| :--- | :--- | :--- | :--- | :--- |
| **Macro (`15m..4h`)** | `natr`, `kama_trend_atr`, `kama_reversal_atr` | Sàn kinh tế `MacroFlatline` + chuẩn hóa KAMA (`0` gen DNA phụ). | Đúng tầng & đúng mục đích. | **Giữ nguyên.** |
| **Trung gian / Vi mô (`5m..1h`)** | `bb_atr`, `bb_mom_atr` | Tính độ nén `squeeze_intensity` & `prior_mom_squeeze` (`0` gen DNA phụ). | `bbands.timeframe` cho lên `1h` (chồng Macro); `bb_mom` nhảy bậc MTF. | **Sprint 2** (`Momentum`) & **Sprint 3** (`Chỉ báo / Gatekeeper`) & **Sprint 4** (`RangeOsc` / `Absorption`). |
| **Vi mô (`base_tf`: `1m` Paper/Live)** | `micro_chaos_atr_short`, `micro_chaos_atr_long` | Đo bão `chaos_index` trên `base_tf` cho Gatekeeper. | Bị kéo trái tầng vào `manage_trailing_stop` (`chaos_tighten_strength`). | **Mảng 3 / Sprint 1** (A/B Test giữ hay bỏ `chaos_tighten_strength` trong Trailing). |
| **Vi mô (`base_tf` / `1m..10m`)** | `atr_signal` | Thước hình thái nến, hộp, râu quét của 5 Scanner. | Scanner tự quy đổi ngược/lệch thang đo (vd `range_osc.rs:196`); nhảy nấc MTF. | **Sprint 2** (`Momentum`) & **Sprint 3** (`Chỉ báo`) & **Sprint 4** (`RangeOsc`). |
| **Vi mô (`base_tf`)** | `atr_sl` | Đệm `SL`, `SL_Floor`/`Ceiling`, Fallback SL, `Guard 4` Anti-Spam. | 1) Cho GA đổi `1m..10m` gây co giãn `3x–4x`.<br>2) `gatekeeper/mod.rs:73,111` vẫn check `atr_sl <= 0.0` dù `shock` đã tắt.<br>3) `Guard 4` dùng `atr_sl` thay vì `one_r`. | - Bỏ `timeframe` + chuẩn `15m` trượt + bỏ check thừa ở `gatekeeper`: **Mảng 2 (Sprint 1)**.<br>- Bỏ `atr_sl` khỏi `Guard 4` Anti-Spam: **Mảng 5 (Sprint 1)**. |
| **Realtime (`@markPrice@1s` LIVE)** | **Không có `ATR`** | Chỉ đọc giá tức thời `MarkPrice`. | Tuyệt đối không tính `ATR` trên tick `1s`; Pre-Trade vẫn chạy khi đóng nến `1m`, In-Trade `1s` thuần giá + `one_r` + thời gian. | **Mảng 3 (Sprint 1)** thiết kế hàm `O(1)`; **Sprint 3** nối `@markPrice@1s` vào `AssetActor`. |

---

### B. Design Pattern cho Vết nứt 2 & Cân nhắc DNA (`sl_buffer_atr` — Vết nứt 4)

* **Design Pattern (Pipe & Filter + Structural Anchor Contract) tách file sạch dưới `helios/src/risk/`:**
  1. **`Scanner` (`StructuralAnchorProducer`):** Chỉ xuất `sl_anchor` (điểm neo cấu trúc thuần) + `suggested_tp` (nếu có); không cộng buffer, không gọi `RiskManager`, không tự lọc `min_rr_ratio` bằng SL thô.
  2. **`Risk::InitialSlResolver`:** Cộng buffer động từ DNA (**không hardcode**), áp `[SL_Floor .. SL_Ceiling]`, Veto kèo đuổi/bão (xóa `clamp` cắt cụt), cung cấp 1 hàm chuẩn hóa duy nhất.
  3. **`Arbiter`:** Gọi `InitialSlResolver` **trước** bước kiểm `min_rr_ratio` / `EV Hurdle` và **trước** bước đấu thầu; truyền `ResolvedSl` xuống `entry.rs` (không tính lại 2 lần).
* **Quyết định DNA đã chốt kèm ghi chú kiểm tra lại ở Sprint 4+:**
  * Bỏ `atr_sl.timeframe` khỏi DNA (`-1` gen).
  * Gộp 5 gen `struct_sl_buffer_atr` / `wick_sl_buffer_atr` ở 5 Scanner về **`1` gen `sl_buffer_atr` chung tại Risk** (cần comment `// TODO(Sprint-4+)` trong code lúc triển khai Sprint 1 để kiểm tra lại khi mở `TrendPB`, `RangeOsc`, `Absorption`, `ClimaxReversal` xem dùng chung 1 đệm hay cần tách riêng).
* **5 điểm vá đã chốt cho Design Pattern (khóa Mảng 2 — sẵn sàng lập Plan riêng):**
  1. Kiểm soát lệch nghĩa `sl_anchor` giữa các Scanner (`Momentum` neo sát `low[i]` vs `RangeOsc` neo ngoài `VAL`) — giữ `// TODO(Sprint-4+)` theo dõi.
  2. Phân biệt rõ nhãn Veto mới trong `AuctionStatus` / `DefenseLedger` (như `RiskRewardVeto` khi `min_rr_ratio` rớt sau lúc nới `SL_Floor`, và `BelowMinNotional` ở `entry.rs`).
  3. Khóa biên `sl_anchor`: sai phía giá (`Long: anchor > close`, `Short: anchor < close`) → Veto ngay `StructuralRiskVeto` (Fail-Closed); `anchor == close` → cộng `sl_buffer` rồi kẹp tối thiểu `SL_Floor`.
  4. `Arbiter` truyền thẳng `resolved_sl` xuống `entry.rs` (0 tính lại 2 lần), và bỏ hẳn kiểm tra thừa `atr_sl` trong `gatekeeper/mod.rs:73,111`.
  5. Chạy `InitialSlResolver` chỉ khi `scan()` trả `Some(proposal)` và lưu chuỗi `atr_sl` trượt `15 phút` qua `GlobalCache` (`ctx.get_or_compute_custom_series`) để không làm chậm GA; phân rõ nhịp **Pre-Trade (`1m` đóng nến cả Paper & LIVE)** với **In-Trade (`1m` Paper vs `@markPrice@1s` 0-ATR LIVE)**.
* **Chiến lược triển khai & vòng kiểm chứng:** Tách `/plan` riêng cho Mảng 1 và Mảng 2 (chỉ thảo luận xong hết các mảng mới gom qua `swarm-planner` + `swarm` triển khai đồng bộ); sau khi hoàn tất Sprint 1–2–3 (tới tái thiết `MomentumIgnition`), chạy `walk_forward_smart_seed` kiểm chứng toàn diện — nếu lộ lỗ hổng mới thì quay vòng 2 rà soát tổng thể Sprint 1–4+.

---

### C. Tổng kiểm 4 điểm chồng chéo / nghịch lý còn lại để xử lý ở các Mảng sau

1. **`R:R` & `EV Hurdle 2.5x` vs `entry.rs` ép `tp_price = None`** → Mảng 4.
2. **`Zombie` (`Guard 5`) đếm từ `peak_timestamp` & bật `zombie_tighten` siết lệnh thắng lớn** → Mảng 5.
3. **`chaos_tighten_strength` (`1m`) siết SL ngược chiều & `Guard 4` phụ thuộc `0.05 * atr_sl`** → Mảng 3 & Mảng 5.
4. **`max_profit_lock_ratio` dùng chung 3 nơi (`Trend`/`Reversion`/`Zombie`), cụm 4 biến `Cooldown` cũ (`config/risk.rs` & `asset_actor.rs`), `Guard 1/4/5` loạn tên & `ChaosTracker::reset()` trong `evaluate_live_tick`** → Mảng 3, Mảng 5 (Sprint 1) & Sprint 3.
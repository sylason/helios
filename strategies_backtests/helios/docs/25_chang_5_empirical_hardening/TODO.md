# ✅ TODO Chặng 5: Kiểm Chứng Thực Nghiệm & Gia Cố Hệ Thống (`Empirical Hardening`)

> **Quy tắc vận hành:** Cập nhật `[x]` ngay sau khi hoàn thành và pass test từng tiểu mục. Mọi lỗi/edge case mới phát sinh trong quá trình chạy Walk-Forward hoặc review code đều được bổ sung trực tiếp vào đây (và ghi nguyên nhân gốc vào `Errors.md` nếu là lỗi toán học/logic).

---

## 🔹 Tiểu Chặng 5A: Thiết Bị Đo, Sizing Parity & Runtime Context (`PARTIAL — Quay lại hoàn thiện 5A-Complete sau 5E`)
### Pha 1: `5A-Clean` (✅ Hoàn tất Pha 1 — `2026-11-23`)
- [x] **5A-1:** Đồng bộ `MAX_CAPITAL_FRACTION = 0.10` (10% vốn gốc) tại `walk_forward_smart_seed.rs` và dẫn xuất `min_order_usd` động từ `MarketFilter` (`max(min_notional, min_qty * price) * 1.05`, xóa hardcode `$21`).
- [x] **5A-2:** Thêm `RuntimeMarketContext` (9 trường `Copy`, `Non-DNA`) + hook `Strategy::update_market_context` + `BacktestBuilder::market_context` vào `ferro_trade` & `helios`; truyền 1:1 xuống `ProspectorRunner` (GA + WFE), `HeliosBridge` (Diagnostic) và `AssetActor::sync_runtime_market_context()` (gọi tại `with_strategy`, sau đóng lệnh, và `apply_dna`). Giữ `Helios::sizing.rs` tinh khiết.
- [x] **5A-3a:** Bổ sung `StatItem::WinRatePct` vào `helios_bridge.rs:L440-444` để sửa lỗi `Win Rate: 0.0%` trên mọi chu kỳ WFE/Diagnostic.
- [x] **5A-3b:** Sửa `asset_actor.rs:L715-774` để không in nhầm thẻ `ORDER APPROVED` khi toàn bộ action bị `REVENGE RE-ENTRY` / `COOLDOWN` chặn (vẫn xả sạch telemetry buffer).
- [x] **5A-3c:** Thêm **1 dòng `Active DNA Snapshot`** trong `AssetActor::apply_dna` + nối `| Margin: $X (Y%)` trên dòng `[OPEN]` của `paper_trader.rs`.
- [x] **5A-3d:** Nâng cấp `visual_report.rs`: tô đủ 4 màu Regime (`FlashCrashFreeze`, `ChaosWhipsaw`, `VolatilityFlatline`, `DataAnomaly`), độ chính xác giá thích ứng mọi asset (BTC ➔ Forex ➔ Memecoin `< 1e-5`) + `priceFormat` JS, và thêm cột `MFE% / MAE%`.
- [x] **Test Cases 5A-Clean:**
  - [x] Unit tests trong `helios` cho `update_market_context` (`3/3` mới + tổng `212/212` pass, 0 lib warnings).
  - [x] Unit test trong `ferro_trade` xác nhận `BacktestBuilder::market_context` truyền context vào `run_with_dna` & `run_with_params` trước `init()` (`1/1` pass).
  - [x] Unit tests trong `bot_engine` (`83/83` pass, 0 warnings; `walk_forward_smart_seed` check exit 0): `AssetActor::sync_runtime_market_context` đẩy context vào strategy; `visual_report` render đủ `FlashCrashFreeze` + độ chính xác 8–10dp cho coin giá nhỏ (`0.00851234` / `0.00000812`) + cột `MFE%/MAE%`.

### Pha 2: `5A-Complete` (⏳ Chưa hoàn thiện — Quay lại sau khi xong `5E` và đọc lại codebase `trading_bot` Engine mới)
- [ ] **5A-4 (Sau 5E):** Đọc lại toàn bộ codebase `trading_bot` Engine sau khi người dùng tái thiết kế; nối bảng SQLite `asset_configs` đa-sàn `(exchange_id, market_type, symbol)`.
- [ ] **5A-5 (Sau 5E):** Kiểm toán & tích hợp **Pre-Flight Minimum Capital & Order-Size Validator** ở tầng `trading_bot` mới + xóa hardcode `notional < 5.0` ở `OrderExecutor` + nối `@bookTicker` vào `live_spread_pct`.
- [ ] **5A-6 (Sau 5E):** Chạy lại toàn bộ test tích hợp & Walk-Forward xác nhận sau khi ghép hoàn chỉnh `trading_bot` mới.

---

## 🔹 Tiểu Chặng 5B: Tầng Vĩ Mô (`MacroRegime`, `Chaos_Idx` & `Gatekeeper`) (✅ Hoàn tất — `2026-11-24`)
- [x] **5B-1:** Tách cảm biến bão `Chaos` sang cặp đồng khung `ind.natr.timeframe` & đồng chu kỳ **5 nến** (`chaos_ratio(tf, 5)` + `efficiency_ratio(tf, 5)`) tại `src/sensors/mod.rs` — khử lỗi làm mượt kép khi `NAtrParams.period = 30..60`, miễn nhiễm trôi mệnh giá `+500% / -80%`, khử lệch pha cửa sổ trên sóng lớn (`15:30 = 0.239`, `06:30 = 0.230 < 0.30`), và mở dải DNA `chaos_veto_threshold` thành `[0.30..0.95, step = 0.05]` (`src/config/arbiter.rs`).
- [x] **5B-2:** Giải phẫu 7.194 nến ca thực nghiệm `2026-11-20 15:00–20:37` (xác định gốc rễ là điểm mù đóng băng 239 phút của khung `4h`); cắt `"4h"` khỏi `AdxParams.timeframe` và `NAtrParams.timeframe` (`subset = "15m, 1h"`, `src/config/indicators.rs`), giữ nguyên công thức `4B-1` tinh khiết (0 số ma thuật) và giảm warmup từ `18.3 ngày` xuống `2.1 ngày`.
- [x] **5B-3:** Kiểm toán hành vi `FlashCrashFreeze` (`src/gatekeeper/shock.rs`) — giữ nguyên 100% chống over-engineering vì 17 cú đóng băng trước đó phát sinh do `ChaosWhipsaw` liệt (`0 nến`) và `MacroRegime` mù `4h`; sẽ kiểm chứng lại trên vòng Walk-Forward `5E`.
- [x] **Test Cases 5B:**
  - [x] Integration test `test_chaos_5b_same_window_5_bar_invariance_and_separation` (`tests/matrix.rs`, chạy trực tiếp `BacktestBuilder` với `NAtrParams.period = 50`): xác nhận đủ 3 chế độ — nền êm ả `< 0.15`, sóng nổ 1 chiều `< 0.30`, và bão whipsaw 2 chiều `> 0.65`.
  - [x] Integration test `test_macro_regime_5b2_15m_impulsive_drop_transitions_to_trending` (`tests/matrix.rs`, chạy `RegimeGatekeeper::evaluate` qua `BacktestBuilder`): xác nhận nền đi ngang ở `RangeBound`, sau 3 nến `15m` (45 phút) rơi `-4.5%` chuyển sang `Trending` kịp thời (khóa `ClimaxReversal`, mở `TrendPullback`).
  - [x] Cập nhật test ràng buộc DNA: `test_micro_sensors_timeframe_subset` (`src/config/mod.rs` xác nhận `NAtrParams`/`AdxParams` không chứa `"4h"`) và `test_strategy_lifecycle.rs` (`arbiter.chaos_veto_threshold` khớp `(0.30, 0.95, 0.05)`). Toàn bộ `helios` (`214/214 PASS`, 0 lib warnings) và `bot_engine` (`83/83 PASS`, 0 warnings).

---

## 🔹 Tiểu Chặng 5C: Entry Precision 5 Scanners & Kiểm Toán Toàn Bộ Dải DNA
- [x] **5C-1 (`5C1-Clean` — Hoàn tất `2026-11-24`):** Tái thiết kế đồng trục `ClimaxReversal` & `PriceZScore` realtime:
  - Đưa `PriceZScoreParams` về realtime khung cơ sở `Timeframe::T1m` (`lookback: 15..300, step = 15`, bỏ gen `timeframe` thừa `-1` DNA) khử trễ đóng băng 4 phút cho cả `ClimaxReversal` & `TrendPB`.
  - Quy đổi đa khung $\sqrt{\Delta t}$ đồng nhất (`kama_equiv_atr` DRY với `TrendPB` cho `disp_atr`; `base_equiv_atr` cho `peak_range_atr`).
  - Tách bạch 2 trục Cao trào trực giao cụm 2 nến `(i-1, i)`: thêm gen `min_climax_range_atr` (`1.00..3.40, step = 0.15`, `+1` DNA ➔ giữ **`DNA_WIDTH = 68`**) Universal Crypto/Forex/Stocks + hồi sinh `climax_vol_threshold` 100% thuần Volume khi `vol_sma > 0` (miễn trừ Forex `vol_sma <= 0/NaN`).
  - Nâng đáy `z_score_threshold` lên `1.80` (`1.80..4.50, step = 0.15`) tách hẳn `RangeOscillator`, và chuyển `peak_range_atr` + `peak_vol_ratio` sang Trụ 1 xóa triệt để bug `(1 - f_conv) = 0` nuốt Volume khi `CLV = 1.0`.
- [x] **5C-2 (`5C2-RegCLV` — Hoàn tất `2026-11-24`):** Gia cố `TrendPullback` & đồng bộ Vĩ mô `KamaParams` (`0` gen DNA mới — **`DNA_WIDTH = 68` giữ nguyên**, `0` số ma thuật, `0` vách đá cứng):
  - Chính quy hóa mẫu số `CLV` bằng `tr_span.max(base_equiv_atr)` (`trend_pb.rs`, quy đổi $\sqrt{\Delta t}$ DRY với `5C-1`) ➔ triệt tiêu lỗi khuếch đại nhiễu 1-tick (`#31: 0.16x -> 0.160 < 0.20`), bảo toàn mượt VCP (`#30: 0.64x -> 0.461`, `87.2%..93.4%` survival mọi `ATR period 5..60`), và giữ `CLV_reg ≡ CLV` 100% khi đấu thầu với `MomentumIgnition`.
  - Cắt điểm mù 239 phút `"4h"` khỏi `KamaParams.timeframe` (`subset = "15m, 1h"`, đồng bộ 100% với `AdxParams` & `NAtrParams`, lợi ích kép cho `TrendPB` & `ClimaxReversal`).
  - Cân chỉnh 2 biên vùng đón `KAMA`: `max_pullback_dist_atr` `[0.25..3.25, step 0.20]` & `invalidation_buffer_atr` `[0.00..1.00, step 0.10]`, và bịt lỗ hổng `NaN.clamp()` tường minh bằng `.is_finite()`.
  - Verification (`38/38` targeted tests PASS, 0 warnings): `config::tests` (6/6), `test_trend_pb` (10/10, gồm 2 regression tests mới `5C-2`), `test_reversal` (15/15), `test_strategy_lifecycle` (7/7).
- [ ] **5C-3:** Kiểm toán cụm lệnh `MomentumIgnition` điểm thấp (#01–#05, `Vol_Z < 0`, `Conf ~ 0.10`); tối ưu lọc nhiễu đầu sóng mà vẫn giữ nguyên khả năng bắt sóng lớn (#008, #014, #020).
- [ ] **5C-4:** Rà soát toàn diện `RangeOscillator`, `AbsorptionScout` và toàn bộ bảng `min–max–step` của 68 gen DNA đảm bảo bao phủ mọi trường hợp khả thi vật lý (Crypto/Forex/Stock/Memecoin), không có vùng chết vô nghĩa.
- [ ] **Test Cases 5C:**
  - [x] Regression tests `5C-1` (`tests/scanner/test_reversal.rs`: `test_reversal_5c1_blocks_slow_bleed_and_allows_two_bar_climax` & `test_reversal_5c1_scale_invariance_across_kama_and_atr_timeframes`, kèm `config::tests`, `test_trend_pb`, `test_strategy_lifecycle` — `36/36` targeted tests PASS, 0 warnings).
  - [ ] Boundary test toàn bộ DNA genes ở biên `min` và biên `max` (0 panic, 0 NaN/Inf, không vô hiệu hóa chốt chặn sinh tồn).

---

## 🔹 Tiểu Chặng 5D: Gia Cố `Risk V4` (Khóa Lãi Fixed-TP & Gồng Sóng Lớn)
- [ ] **5D-1:** Thiết kế & kiểm chứng cơ chế khóa lãi cho nhánh **Fixed-TP** (`RangeOsc` / `Reversal`) giải quyết triệt để ca #009 (`MFE +25.3% = 58% TP` ➔ đóng âm `-6.7%`) mà không siết nhầm nhiễu `+8%–10% ROE`.
- [ ] **5D-2:** Phân tích và tối ưu đệm Trailing Stop cho nhánh **Open-Runner** (`MomentumIgnition` / `TrendPB` / `Absorption`) trên sóng `Impulsive Trend` (ca #020 & #025) để gồng được sóng `+75%..+200% ROE`.
- [ ] **5D-3:** Chốt trạng thái `Cooldown` (mặc định tắt hoặc chỉ giữ làm tùy chọn bảo vệ cực đoan) và rà soát lại `Impulse Stagnation` / `Zombie Z3+`.
- [ ] **Test Cases 5D:**
  - [ ] Unit test Fixed-TP đạt ngưỡng `% TP` tự kéo SL lên `Net BE` (giữ nguyên Monotonic Ratchet & chống `-2021`).
  - [ ] Unit test lệnh Open-Runner trong sóng mở rộng không bị quét sớm bởi nhiễu bình thường và giữ lãi mượt khi sóng đảo chiều.

---

## 🔹 Tiểu Chặng 5E: Stress-Test Đa Tài Sản, OOS Dài Hạn & Nghiệm Thu Chặng 5
- [ ] **5E-1:** Chạy Walk-Forward OOS dài (**15–30 ngày**) trên `ETHUSDT` hoặc `BTCUSDT` + `/helios-autopsy` 7 khối.
- [ ] **5E-2:** Chạy Walk-Forward OOS trên Altcoin biến động cao (VD: `SOLUSDT` / `SUIUSDT`) + `/helios-autopsy`.
- [ ] **5E-3:** Chạy Walk-Forward OOS trên Coin mỏng / Memecoin (VD: `1000PEPEUSDT` / `DOGEUSDT`) + `/helios-autopsy`.
- [ ] **5E-4:** Kiểm tra đa đòn bẩy (`5x / 10x / 20x`), dữ liệu thiếu nến/gap, và nghiệm thu toàn bộ tiêu chí thoát Chặng 5 (sẵn sàng cho Chặng 6, mở rộng Scanner Pha 3 & tính năng `Nuke`).

---

## 📝 Nhật Ký Phát Sinh Mới (Cập Nhật Động Trong Quá Trình Test)
- *(Chưa có mục phát sinh ngoài danh sách 5A–5E; sẽ bổ sung ngay khi các vòng Walk-Forward tiếp theo phát hiện thêm hiện tượng mới.)*

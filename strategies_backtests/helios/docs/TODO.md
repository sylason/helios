# TO-DO LIST CỦA DỰ ÁN HELIOS

> [!NOTE]
> File này dùng để theo dõi liên tục tiến độ sửa lỗi và nâng cấp tính năng của Helios Strategy.

## 🐛 BUGS CẦN FIX GẤP (CRITICAL)
- [x] `[H-V2-01]` **MMR mặc định `0.01` đóng băng đòn bẩy `>= 100x` & Forex `200x–2000x`** (`src/config/risk.rs:81`, `src/risk/liquidation.rs:47-68`): Đổi `default_maintenance_margin_rate()` về `0.0` để bảng tự tính MMR hoạt động.
- [x] `[H-V2-02]` **Cổng 5 `-2021 Guard` cắt lệnh Market oan khi gặp râu 1m** (`src/risk/trailing.rs:458-478`): Chuyển sang Guard 1 kẹp trần SL mới dưới giá đóng cửa tối thiểu 1 `min_sl_dist`, cấm gọi `tick.close(None)`.
- [x] `[H-V2-03]` **Zombie đang lãi nhẹ dưới mốc BE bị Cổng 4 nuốt mất** (`src/risk/trailing.rs:350-366, 400-402`): Khi `zombie_tighten = true` (lãi thực `> net_be_dist`), ép sàn khóa lãi tối thiểu bằng `net_be_dist` để luôn siết SL thật; chỉ đóng Market khi lỗ hoặc dưới Hòa Vốn Ròng.
- [x] `[H-V2-04]` **Vá cờ Anti-Spam API 2 vế** (`src/risk/trailing.rs:497-508`): `is_first_be_move` chỉ miễn lọc `0.05 * ATR` khi cả `SL cũ < Net BE` VÀ `SL mới >= Net BE`.
- [x] `[H-V2-05]` **Chuyển Fail-Open sang Fail-Closed cho cấu hình lỗi** (`src/risk/sizing.rs:31-35`, `src/risk/liquidation.rs:74-78`, `src/risk/entry.rs:32-36`): Không tự bịa `0.10` / `1.0` khi `max_margin_pct` hoặc `leverage` là `<= 0` / `NaN`.
- [x] `[H-V2-06]` **Sửa cờ `was_sl_clamped_to_liq` báo sai ngược & thiếu `break` sau `tick.close(None)`** (`src/risk/entry.rs:56-57`, `src/risk/trailing.rs:239`).
- [x] `[H-V2-07]` **Guard 6 — Chốt cứng thanh khoản thật `Vol_Z` cho `ABSORPTION`** (`src/scanners/absorption.rs:196-246`): Khi `has_volume && raw_vol_z.is_finite()`, bắt buộc `raw_vol_z >= vol_z_threshold` (miễn trừ sạch Forex `0-vol` & dummy `vol == 1.0`).
- [x] `[H-V2-08]` **Guard 7 — Hộp sạch sau cú sốc cho `RANGE_OSC`** (`src/scanners/range_osc.rs:127-238`): Cắt bỏ phần quá khứ trước cây nến sốc vượt `shock_atr_threshold` trong cửa sổ dựng hộp.

## 🛠 NÂNG CẤP KIẾN TRÚC (REFACTORING)
- [x] `[H-V2-09]` **Cách B — Hợp nhất 1 động cơ `Trailing SL` duy nhất cho 5 Scanners (`DNA_WIDTH = 67`)** (`src/config/risk.rs`, `src/risk/entry.rs`, `src/risk/trailing.rs`): Đổi `tp_be_ratio` ➔ `range_be_trigger_r` (`0.40..1.20R`, alias `tp_be_ratio`), giữ `Arbiter::ev_hurdle` kiểm định `suggested_tp` nhưng xuất lệnh `tp_price: None`.
- [x] `[H-V2-10]` **Guard 8 — Khóa biên an toàn `MacroRegime` & `FlashCrashBreaker`** (`src/config/gatekeeper.rs`): `min_trending_er` trần `0.50`, `shock_atr_threshold` sàn `3.50`, `freeze_bars` sàn `10`.
- [x] `[H-V2-11]` **V2-4 Position Sizing (`src/risk/sizing.rs` — ĐÃ CHỐT `PA 3-Safe`)**: Đánh đúng `% cọc` người dùng chọn (`max_margin_pct`) + van phanh tùy chọn theo `%` của chính tiền cọc (`max_margin_loss_ratio`, mặc định `0.0` = TẮT, Fail-Closed khi `NaN/<0`, log minh bạch khi van bóp cọc; trả `0.0` nếu dưới `min_order_usd`).
- [x] `[H-V2-12]` **Ngân sách GA 67 chiều (`examples/helios_optimizer_config.json`)**: Nâng `population_size = 160`, `n_generations = 12` (PA GA-1) và bật block `fitness`.
- [ ] `[H-V2-13]` **Dọn 4 trường Cooldown cũ (`src/config/risk.rs:169-185`)**: Chỉ xóa **sau khi** `trading_bot/asset_actor.rs` đã gỡ tham chiếu (tránh lỗi biên dịch `bot_engine`).

---

## 🔍 CHẶNG 5 VÒNG 3 — ĐẠI PHẪU BUSINESS LOGIC & KIẾN TRÚC CẢM BIẾN (ĐANG THẢO LUẬN & LẬP PLAN ĐỘC LẬP)

### Chủ đề 1: Tách Vĩ mô vs Vi mô & Kiến trúc Indicator / DNA trên toàn dự án
- [ ] `[H-V3-01]` **Đóng băng MTF 59 phút & lẫn lộn tầng Vĩ mô–Vi mô** (`src/sensors/mod.rs:82-91`, `src/gatekeeper/regime.rs:28-89`, `ferro_trade/src/utils/resample.rs:58-63`): Khi `adx.tf = 1h` / `natr.tf = 1h`, toàn bộ `ER`, `ADX`, `dir_force`, `Chaos`, `NATR` đóng băng từ phút `:01..:59`, mù biến động vi mô & mất chốt chặn bắt dao rơi.
- [ ] `[H-V3-02]` **Trói chung `Chaos` vào `ind.natr.timeframe` (Catch-22)** (`src/sensors/mod.rs:82-84`): `MacroFlatline` (Vĩ mô) và `Chaos` (Vi mô/Trung mô) buộc chung 1 DNA timeframe, khiến GA không thể tối ưu đồng thời cả 2 nhiệm vụ.
- [ ] `[H-V3-03]` **Lệch thang đo `MacroFlatline` giữa `15m` và `1h`** (`src/gatekeeper/floor.rs`): `NATR(1h)` lớn gấp ~2 lần `NATR(15m)` nhưng cùng so với 1 ngưỡng `friction * mult`.
- [ ] `[H-V3-04]` **Macro Split-Brain 3 trục độc lập** (`src/config/indicators.rs:41,64,149`): `adx.tf`, `kama.tf`, `natr.tf` chọn `15m`/`1h` độc lập tạo 6/8 tổ hợp lệch pha Vĩ mô.
- [ ] `[H-V3-05]` **Độ rộng hộp & vùng hấp thụ trói vào `atr_sl` thô thay vì quy đổi chuẩn** (`src/scanners/range_osc.rs:172`, `src/scanners/absorption.rs:124`): `atr_sl` vừa làm thước SL vi mô vừa đo cấu trúc hộp/vùng thanh khoản, kéo 9 gen DNA lệ thuộc trực tiếp vào `atr.timeframe`.
- [ ] `[H-V3-06]` **Rà soát tách Indicator riêng + bộ DNA riêng theo từng vai trò (Vĩ mô vs Vi mô)** & phân vùng dải timeframe sạch để chống đảo lộn trên–dưới, đồng thời triệt tiêu cơ chế **đếm nến cứng** (`freeze_bars`, `stagnation`, v.v.).
  - *Đã chốt Nút A (`PA A1.5`):* 1 gen `macro_timeframe` chung cho `adx + kama + natr` (giữ `period` DNA riêng) + tách hẳn `micro_chaos` sang tầng Vi mô + hàm khóa bất biến `Vi mô (>= Base) < Vĩ mô`.
  - *Đã chốt Nút B:* Tách đôi độc lập **`atr_signal`** (Tầng Tín Hiệu) và **`atr_sl`** (Tầng Risk).
- [ ] `[H-V3-19]` **[CRITICAL] `RangeOscScanner` mượn trái phép `shock_atr_threshold` của `FlashCrashBreaker` & so nến quá khứ với ATR hiện tại `i`** (`src/scanners/range_osc.rs:132-142`): Phanh-Ga xuyên tầng Gatekeeper–Scanner; dùng `base_equiv_atr` tại bar hiện tại thay vì `atr[idx - 1]` và chỉ đo `h - l` thay vì `True Range`.
- [ ] `[H-V3-20]` **[CRITICAL] Dùng `atr_sl` Vi mô nội suy thước Vĩ mô `kama_equiv_atr`** (`src/scanners/trend_pb.rs:100-104`, `src/scanners/reversal.rs:102-106`): Vi phạm Mục 6.16 — thay bằng `sensors.kama_atr` đồng khung & chu kỳ KAMA tại `init()` (tốn 0 gen DNA).
- [ ] `[H-V3-21]` **[CRITICAL] `ReversalScanner` dùng raw `CLV` không sàn `base_equiv_atr`** (`src/scanners/reversal.rs:176`): Lệch pha với 4/5 scanner còn lại (`RegCLV`), dễ dính nhiễu nến 1-tick khi nến `i-1` lớn còn nến `i` siêu nhỏ.
- [ ] `[H-V3-22]` **[HIGH] 4 cảm biến đang bị các Scanner trái Regime/Mục đích dùng chung** (`src/config/indicators.rs`, `src/scanners/`):
  - `kama_mid`: `TrendPB` (`Trending`) vs `Reversal` (`RangeBound`).
  - `price_z_score`: `TrendPB` (phanh chặn đu đỉnh) vs `Reversal` (cò súng đảo chiều; lưu ý đồng bộ `strategy.rs:245` & `telemetry/cards.rs:78`).
  - `vol_z_score`: `Momentum` (thưởng mềm) vs `Absorption` (cổng cứng) vs `RangeOsc` (chặn phá hộp).
  - `bbands`: `Absorption` (biên `%B`) vs `RangeOsc` (công tắc rút lui khi nén).
- [ ] `[H-V3-23]` **[HIGH] Sai Ownership Config — `ArbiterConfig` ôm nhầm 3 tham số của Tầng 1 `Gatekeeper`** (`src/config/arbiter.rs:12-31`): `chaos_veto_threshold`, `min_natr_friction_mult`, `chaos_hysteresis_delta` đang nằm ở `ArbiterConfig` khiến cấu hình Gatekeeper bị xé ở 3 struct.
- [ ] `[H-V3-24]` **[HIGH] `VolMaParams` (`vol_sma`) bị khóa cứng `period = 20, 1m` (`0` DNA)** (`src/config/indicators.rs:162-191`, `src/scanners/reversal.rs:163-168`): Vừa kiểm tra `has_volume` + phạt mềm `vol_pen`, vừa làm cổng chặn cứng `climax_vol_threshold` ở `Reversal` (lệch pha với `vol_z_score`).
- [ ] `[H-V3-25]` **[MEDIUM] Hardcode `Timeframe::T1m` & `.to_minutes()`** (`src/sensors/mod.rs:121,146`, `src/config/indicators.rs:171`, 5 scanners): Chuyển `price_z_score`, `vol_z_score`, `vol_ma` sang `Base Timeframe` động và đổi `.to_minutes()` sang `.to_seconds()` để tương thích dữ liệu `< 1m` và `>= 15m`.
- [ ] `[H-V3-26]` **[MEDIUM] 5 chỗ vẫn đếm theo số nến cơ sở (`base_tf`) & Risk đọc chéo config Momentum** (`src/config/tactical.rs:133,187`, `src/config/gatekeeper.rs:47`, `src/config/risk.rs:160,181`, `src/risk/trailing.rs:273-295`): `momentum.stagnation_exit_bars`, `freeze_bars`, `range.box_lookback`, `max_stagnant_hold_bars`, và 3 trường `cooldown_bars`.
- [ ] `[H-V3-27]` **[MEDIUM] Hàm chuẩn hóa bất biến tập trung `enforce_invariants()`** (`src/strategy.rs:113,173`, `trading_bot/bot_engine/src/controller/asset_actor.rs:718-720`): Đồng bộ ép bất biến `Vi mô < Vĩ mô` & `TSL hierarchy` cho cả GA lẫn Live/Paper *(ghi chú: `ferro_trade` đang được viết lại optimization riêng, chưa đụng vào `ferro_trade_derive`)*.
- [ ] `[H-V3-28]` **[LOW] Dọn tàn dư chết (`Dead Config` & comment lệch)** (`src/config/risk.rs:24`, `src/config/tactical.rs:21-23,304-332`, `ferro_trade/src/indicators/factory/bulk.rs:66`): `risk_per_trade_pct` không còn được dùng trong `sizing.rs`; `TacticalAnomalyParams` không có scanner; comment `SMA(NATR, 100)` lệch thực tế `50`.

### Chủ đề 2: Nghiệp vụ `Gatekeeper` (`FlashCrash`, `Chaos`, `Eligibility`)
- [ ] `[H-V3-07]` **`FlashCrash` dùng `ATR` vi mô bị nén khi Squeeze & bỏ lọt sập thác nước 3–5 nến** (`src/gatekeeper/shock.rs`): Nến bứt phá sạch của `MOMENTUM_IGN` / `CLIMAX_REV` bị đóng băng oan 7–10h; ngược lại cú sập thác nước 3–5 nến liên tiếp trượt lọt hoàn toàn.
- [ ] `[H-V3-08]` **`Chaos` duyệt O(N) tới 4096 nến/tick, tự mở khóa giữa cơn bão & `NaN` khi 50 nến phẳng** (`src/gatekeeper/chaos.rs:44-70`, `ferro_trade/src/indicators/bulk.rs:1765`): Tự hết bão sau 16 nến MTF dù bão chưa tan; chia cho 0 khi 50 nến phẳng.
- [ ] `[H-V3-09]` **`eligibility.rs` cấm cứng `CLIMAX_REV` trong `Trending`** (`src/arbiter/eligibility.rs:15-18`) & trần `min_trending_adx = 45.0` cho phép GA tắt chết `TREND_PB`: Khiến `CLIMAX_REV` = 0 lệnh trên cả 2 log thực nghiệm.
- [ ] `[H-V3-10]` **Edge cases `Gatekeeper`** (`src/gatekeeper/floor.rs`, `src/gatekeeper/mod.rs`, `src/gatekeeper/shock.rs`): `floor.rs` cho qua `NATR == 0` khi `fee == 0`; `freeze_bars` tính theo số nến bị nhân dài 5–20h trên nến gốc `15m/1h`; `mod.rs` thiếu kiểm tra `open` & tính nhất quán OHLC.

### Chủ đề 3: Thiết kế lại `Trailing SL` & `Risk Management`
- [ ] `[H-V3-11]` **Lệch pha `TrailingStop` vs `Gatekeeper` khi đang cầm lệnh** (`src/strategy.rs:195-204`, `src/risk/trailing.rs:180-182`): Khi có vị thế mở, `strategy.rs` bỏ qua `Gatekeeper` ➔ lệnh mở mù hoàn toàn `FlashCrashFreeze`, mất bộ nhớ trễ bão (`Chaos Hysteresis`), và im lặng `DefenseLedger` / `Heartbeat`.
- [ ] `[H-V3-12]` **Vùng chết hòa vốn `+$0.02` & `Trailing SL` chia bậc 3 nấc cứng ngắc** (`src/risk/entry.rs:100-105`, `src/risk/trailing.rs:322-375`): `tsl_atr_tight` vừa quá rộng cho lệnh đánh hộp (`RANGE_OSC`/`CLIMAX_REV`) vừa bị ghép chung 3 vai trò (`Range` / `Chaos` / `Zombie`); thiếu cơ chế co giãn mượt theo cường độ dao động (nhỏ / vừa / lớn / cực lớn) và độ sạch xu hướng (`ER` / `Regime`).
- [ ] `[H-V3-13]` **Mở rộng dải min/max DNA trong `RiskStopParams`** (`src/config/risk.rs`): Các cận min hiện tại chưa đủ nhỏ và cận max chưa đủ lớn để phủ mọi kịch bản tài sản / biến động thực tế.
- [ ] `[H-V3-14]` **Thiếu phanh mặc định khi SL giãn rộng theo ATR** (`src/risk/sizing.rs:51-62`): Để `max_margin_loss_ratio = 0.0` khiến lệnh gặp ATR lớn (`#016`, SL `-1.24%`) lỗ `-$1.53` (`-26.3% ROE`), gấp 6 lần lệnh SL hẹp.

### Chủ đề 4: Lỗi `Fitness` Ảo & Các Bug Code Thuần Túy (`helios` + `ferro_trade`)
- [ ] `[H-V3-15]` **Bẫy Winrate ảo `+$0.02` trong `Fitness` của GA** (`trading_bot/bot_engine/src/optimizer/prospector_runner.rs:767`): `wr_bonus` đếm lệnh hòa vốn `+$0.02` thành thắng 100%, dạy GA farm winrate ảo thay vì ăn lãi thật.
- [ ] `[H-V3-16]` **Hardcode `Timeframe::T1m` & panic khi thiếu khung precompute** (`ferro_trade/src/backtest/context.rs:121-159`): Gây trễ 1 nến trên dữ liệu gốc `15m` và trả vector 1 phần tử `NaN` gây panic khi thiếu khung thời gian.
- [ ] `[H-V3-17]` **Sai hệ số quy đổi `kama_equiv_atr` (~3.87x) trên nến gốc `15m`** (`src/scanners/trend_pb.rs:100-105`, `src/scanners/reversal.rs:102-105`): Thiếu `atr_tf_mins.max(base_tf_mins)`.
- [ ] `[H-V3-18]` **Biến chết `squeeze_intensity` (`sq`) kích hoạt `DataAnomaly` oan** (`src/gatekeeper/regime.rs:29-46`): Kiểm tra biến không dùng làm chặn oan `TrendPB` / `Momentum` / `Reversal`.

## 🚀 TÍNH NĂNG MỚI (NEW FEATURES)

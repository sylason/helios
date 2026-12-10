# 📝 Ghi Chú Tổng Hợp Phát Hiện Lỗi, Bản Chất Regime–Scanner, Kiến Trúc `1m`/Live & Kiểm Toán `GEMINI.md`

> **Ngày lập:** 2026-12-10  
> **Phạm vi:** Tổng hợp toàn bộ các lỗ hổng đã phát hiện qua đọc mã nguồn hiện tại (`HEAD`), đối chiếu nhật ký thực nghiệm (`21/11–29/11` và `30/11–07/12`), lịch sử `git`, phản biện kiến trúc Regime–Scanner, chốt ranh giới `1m / Realtime`, ghi chú hạ tầng hoãn lại (`[DEFERRED]`), và kiểm toán chính tài liệu [GEMINI.md](file:///e:/Projects/Automations/trading_backtest/GEMINI.md).  
> **Trạng thái:** **Tài liệu ghi nhận & đối chất (Chưa sửa code `.rs`).** Tài liệu Risk riêng nằm tại [NOTEs_7_phases_risks.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/NOTEs_7_phases_risks.md).

---

## 1. Tổng Hợp Toàn Bộ Lỗi & Bất Cập Đã Phát Hiện Trên Toàn Hệ Thống

### 1.1. Tầng Dữ Liệu, Cảm Biến & `Rolling` (`Sensors` & `Matrix` + `ferro_trade`)
1. **`0/17` chỉ báo trong `helios` dùng API Rolling của `ferro_trade`:**
   * Toàn bộ trục vĩ mô (`natr`, `efficiency_ratio`, `adx`, `pdi`, `mdi`, `kama_trend`, `kama_reversal`) và cảm biến chiến thuật (`bbands`, `bbands_momentum`, `atr_sl`, `atr_signal`) tại [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L101-L189) vẫn đang chạy `MTF resample + ffill`. Khi `macro_timeframe` là `1h–4h`, hệ thống bị đóng băng từ `55–235` phút giữa hai nến đóng.
   * Dù commit `15c6f2a3` đã thêm `add_rolling_indicator_typed` và `rolling_bars_for` tại [context.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/context.rs#L62-L139) (và `1aec620b` thêm `log_z_score_volume`), `helios/src` chưa kết nối vào bất kỳ cảm biến nào.
2. **Bẫy thang đo khi đưa chỉ báo chuẩn lên `1m` bằng `rolling_bars_for`:**
   * `add_rolling_indicator_typed` chạy trực tiếp trên mảng `Base (1m)`. Nếu truyền thẳng `ER` hoặc `ADX` với số nến `1m` phóng đại (ví dụ `14 × 60 = 840` nến `1m`), nhiễu lên xuống từng phút ở mẫu số làm thang đo `ER` sập xuống quanh `0.03–0.12`, hỏng toàn bộ ngưỡng `[0.15..0.50]`.
   * Cần **1 lớp wrapper Rolling đúng bước khung** (tính chỉ báo chuẩn như `ER`, `ADX`, `ATR`, `NATR`, `BBands`, `KAMA` theo bước thời gian `Timeframe` do DNA chọn nhưng **trượt cập nhật mỗi nến `Base`**), vừa không đóng băng, vừa giữ nguyên thang đo và **xóa bỏ hoàn toàn mọi phép nhân/chia `sqrt(T_a / T_b)` vá víu** đang nằm rải rác ở 6 file.
3. **Phân mảnh / Nhân bản cảm biến & Bỏ phí dữ liệu sẵn có:**
   * Chia đôi trùng lặp: `kama_trend` vs `kama_reversal`, `price_z_trend` vs `price_z_reversal`, `bbands` vs `bbands_momentum`, và nhiều biến thể `ATR` (`natr`, `atr_sl`, `atr_signal`, `bb_atr`, `bb_mom_atr`, `kama_trend_atr`, `kama_reversal_atr`, `micro_chaos_atr`).
   * `vol_z_score` chưa dùng `LogZScore` (dễ bị 1 cây nến đột biến đẩy lệch chuẩn làm mù các nến sau).
   * `QuoteVolume` và `TradeCount` đã nạp trong `helios_bridge.rs` nhưng `Sensors` vẫn đo volume bằng số lượng coin (`volumes`), dễ lệch giá trị dòng tiền thật khi giá biến động theo chu kỳ dài.
   * Thiếu xử lý khoảng trống giữa phiên (`Session Gap`) cho thị trường chứng khoán trong `TR` chuẩn.

### 1.2. Tầng Cổng Gác Chế Độ (`Gatekeeper`)
1. **`RangeBound` không được định nghĩa — chỉ là thùng rác `!Trending`:**
   * Tại [regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L79-L83), cứ không thỏa `ER >= min_er && max(ADX, |DI+ - DI-|) >= min_adx` thì mọi trạng thái (nhịp hồi Pullback hợp lệ, pha giao thời lộn xộn, vừa gãy trend chưa thành hộp) đều bị ném vào `RangeBound`.
   * Không có vùng đệm **`Neutral / Transition`** và không có **`Hysteresis`**: làm `Trending` teo còn **`0.7%–3.7%`** (`01/12`, `29/11_201013`), cắt chết `TrendPullback` ngay khi giá hồi nhẹ.
2. **Bug mất trí nhớ `ChaosTracker::reset()` trong `init()`:**
   * [chaos.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/chaos.rs#L23-L83) dùng biến trạng thái `is_in_chaos` để giữ Hysteresis, nhưng `strategy.rs::init()` lại gọi `reset()` và `evaluate_live_tick()` chạy lại `init()` → xóa sạch trí nhớ mỗi lần đánh giá live.
3. **`MicroChaos` chớp tắt và chặn nhầm đầu sóng Breakout:**
   * Chu kỳ ngắn `[3..12]` phút rất nhạy với râu nến `1m` (nhảy trạng thái `128` lần trong log `07/12_005103`).
   * Chỉ đo tỷ lệ biến động ngắn/dài mà không phân biệt **giật râu 2 đầu (Whipsaw)** vs **nổ sóng đi thẳng 1 chiều (Breakout)**.
4. **`MacroFlatline` lệch do `sqrt` & GA lạm dụng thành công tắc tắt trade:**
   * [floor.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/floor.rs#L10-L18) chia `NATR(macro_tf)` cho `sqrt(macro_secs / 900)`, lại thiếu Hysteresis, và trong log `30/11–01/12` GA vặn `min_natr_friction_mult = 5.0` chặn `23%–44%` thị trường.
5. **`FlashCrashBreaker` (`shock.rs`) bị comment out (`PA T1 Soft-Lock`):** Tắt tạm ở `gatekeeper/mod.rs` vì trước đây ngưỡng thấp làm chết nhầm Breakout/Climax/Gap chứng khoán.

### 1.3. Tầng Chiến Thuật (`5 Scanners` & `Arbiter`)
1. **73 cổng cắt cứng `return None;` + Giả định Price Action 1m ngụy trang (`RegCLV`):**
   * Tăng dần từ `59 -> 71 -> 73` cổng sau chuỗi commit `25/11–29/11` (`6349360c`, `145f6b77`, `478d83f2`, `73150d5f`), bóp chết `AbsorptionScout` (`0/6376` ở `01/12`, `04/12`) và `MomentumIgnition` (`0` lệnh).
   * Cả 5 Scanner đều lấy **`RegCLV`** (vị trí đóng cửa bên trong biên High–Low của đúng 1 nến `1m`) hoặc cụm 2 nến làm điều kiện bắt buộc ([trend_pb.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/trend_pb.rs#L17-L25), [absorption.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/absorption.rs#L7-L19), [reversal.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/reversal.rs#L14-L18)) — vi phạm đúng tinh thần *"không soi mẫu hình nến"* trong `GEMINI.md`, khiến chất lượng vào lệnh nhạy râu `1m` và thiếu ổn định.
   * [range_osc.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/range_osc.rs#L1-L17) mang tên `RangeOscillator` nhưng lại không dùng chỉ báo Oscillator thực thụ nào (cũng không kiểm điểm đảo pha Oscillator).
2. **Chồng chéo phân quyền Regime & Kiểm tra trùng:**
   * [eligibility.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L8-L32) cho **`4/5` Scanner cùng chạy trong `RangeBound`** (`RangeOsc`, `Absorption`, `ClimaxReversal`, `MomentumIgnition`), triệt tiêu ý nghĩa phân loại Regime.
   * Cả 5 Scanner đều kiểm tra lại `|directional_force| = |DI+ - DI-|/100` từ khung `macro_tf` đóng băng và kiểm tra lại sàn phí, lặp lại công việc của `Gatekeeper`.
3. **Arbiter & Telemetry:** `chaos_penalty` / `compute_confidence` trừ trùng với Gatekeeper, thiếu telemetry phễu lọc từng bước của từng Scanner.

### 1.4. Tầng `Risk` (Tóm tắt đối chiếu với `NOTEs_7_phases_risks.md`)
* **Mảng 1–2 (Chưa lập Plan):** Mất `$Risk Parity` (đánh cố định `10%` tiền cọc bỏ qua `risk_per_trade_pct` và làm lệch rủi ro USD gấp 3–4x), `clamp_sl_price` cắt cụt SL sát thanh lý (`-66% ROE`) thay vì Veto theo `SL_Ceiling`, `SL_Floor` mỏng trước nhiễu, `atr_sl.timeframe` nhảy `1m..10m`, `5` gen `struct_sl_buffer_atr` trùng lặp.
* **Mảng 3–5 (Đã chốt & lập 5 Plan Sprint 1 nhưng chờ khớp nối thiết kế tổng thể):** Cú nhảy `[NET BE]`, khoảng chết `-1R`, 3 bộ TSL có khả năng Phanh-Ga, `entry.rs` vứt bỏ `tp_price`, `Zombie` đếm từ đỉnh và ép đóng cả lệnh đang lãi, `Cooldown` Lớp 1 & 2 gây lệch `Backtest ↔ Paper ↔ Live`, `Guard 4` Anti-Spam nằm sai chỗ.

### 1.5. Tầng Tối Ưu Hóa (`ProspectorRunner` / `WFE` / `DNA`) & Bất Đồng Bộ `Git`
1. **Lỗ hổng `WFE` khóa kẹt 1 lệnh (`1-Trade Lock-in`):**
   * Kết hợp `val_trades == 0 -> REJECT` (trái `GEMINI.md` 6.3) + `oos_score` không trọng số theo số lệnh (`sqrt(N)`) + `Cold-Start Fallback` lấy `Candidate #1` dù `0` lệnh OOS (xảy ra ở `4/4` chu kỳ sau `29/11`), dẫn đến chuỗi `12` chu kỳ `1-trade` liên tiếp ở `01/12`, `7/10` lần `Flat Defense` ở `04/12`, và GA đẩy max filter (`vol_z = 3.5`, `adv = 0.0`).
2. **DNA Float bị cắt thô & Lẫn lộn giữa "độ rộng dải" và "số chiều thừa":**
   * Dù [params.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/optimizer/params.rs#L37-L94) và [ferro_trade_derive/src/lib.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/ferro_trade_derive/src/lib.rs#L223-L261) đã hỗ trợ số thực `f64` liên tục (`step = None`), hầu hết gen `f64` của `Helios` bị gắn `step = 0.05/0.10/0.25`.
   * Cần phân biệt rõ: **Dải DNA (`min..max`) phải ĐỦ RỘNG & đúng Float thực** để cover mọi sàn/tài sản/đòn bẩy; cách chữa phình DNA (`68` gen) là **xóa cổng/biến trùng lặp**, tuyệt đối **không bóp hẹp dải của gen cốt lõi**.
3. **Sai lệch lịch sử `Git` đã phát hiện:**
   * Commit `d1f2c724` (`01/12`) ghi message Round 5 nhưng không chứa thay đổi nào trong `helios/src/`, và `37250260` (`04/12`) đã revert các trường log trong `asset_actor.rs`. Nên `helios/src` ở `HEAD` thực chất là Round 3 (`29/11`) + `cac6733e` (orderflow) + `a5d606e3` (Sprint 0 masks).

---

## 2. Chứng Minh Logic (Không Toán Học): Phân Công `Regime` ↔ `5 Scanners`

### Bằng chứng từ dữ liệu & code hiện tại
1. Tại [eligibility.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L8-L32), `RangeBound` đang mở cửa cho **4 trên 5 Scanner** (`RangeOsc`, `Absorption`, `ClimaxReversal`, `MomentumIgnition`).
2. Qua 6 log `21/11–29/11` (`121` lệnh):
   * **`MOMENTUM_IGN`** bắn **`38/38` lệnh trong `RangeBound`** → thắng `12`, thua `26` (`-$9.39`); riêng **Long thua `2W / 14L (12.5%, -$8.29)`** vì giật phá vỡ giả giữa vùng đi ngang.
   * **`REVERSAL`** bắn **`10/10` lệnh Long** (`3W / 7L`, `-$3.70`, MAE trung bình `-18.6%`), sang `01/12` R5 thua liên tiếp `2/2` đóng + `1` lệnh mở vì bắt dao rơi đúng cú sập mạnh.
   * **`ABSORPTION`** là scanner duy nhất có lãi ròng trong tập `21–29/11` (`14` lệnh: `9W / 5L`, `+$4.60`), trước khi bị bộ cổng bổ sung `29/11` bóp về `0` lệnh.

### Bản chất hành vi thị trường & Cách phân chia đúng (0% chồng chéo)
Thị trường chỉ có 3 trạng thái giao dịch có nghĩa (ngoài pha an toàn đóng cửa `Flatline / Chaos`):

1. **`RangeBound` (Giá dao động có trần–sàn rõ rệt, chưa hình thành xu hướng mới):**
   * *Khi biên độ đang **Nén chặt (`Squeeze`)**:* Lực mua bán dồn nén trước khi bứt phá, chỉ có tay to quét nhẹ ra mép hộp để gom thanh khoản rồi rút ngay vào lại bên trong phòng nén → **Chỉ mở `AbsorptionScout`**.
   * *Khi biên độ **Đủ rộng & Không nén (`No Squeeze`)**:* Giá chạy qua lại đều đặn giữa hỗ trợ (đáy hộp) và kháng cự (đỉnh hộp) quanh trục cân bằng → **Chỉ mở `RangeOscillator`**.
   * *Tại sao ĐÓNG 3 scanner còn lại ở đây?*
     * **`TrendPullback`**: Không có xu hướng thì không tồn tại khái niệm "hồi nhẹ để đi tiếp theo xu hướng".
     * **`MomentumIgnition`**: Đánh bứt phá giữa lòng hộp đi ngang sẽ liên tục đụng trần/sàn hộp và dính phá vỡ giả (đã chứng minh bởi `12W / 26L`). Khi cú phá vỡ đủ mạnh để thật sự thoát hộp và bước vào sóng mới, đó là khoảnh khắc **chuyển sang `Trending`** (hoặc vùng bứt phá đầu xu hướng).
     * **`ClimaxReversal`**: Ở vùng đi ngang, nếu một cây nến phóng cực mạnh xuyên thủng biên hộp thì đó nhiều khả năng là **khởi đầu của một xu hướng mới phá hộp**, KHÔNG phải điểm kiệt sức để đánh chặn đầu tàu! Cho `Reversal` đánh trong `RangeBound` dẫn trực tiếp tới lỗi bắt dao rơi khi giá phá đáy hộp.

2. **`Trending` (Có xu hướng & lực đẩy định hướng rõ ràng):**
   * *Đầu sóng / Thoát nền tích lũy (`Breakout Acceleration`):* Giá vừa phá vỡ cấu trúc nén hoặc nền tích lũy trong xu hướng kèm bùng nổ thanh khoản/dòng tiền → **`MomentumIgnition`**.
   * *Giữa sóng (`Pullback to Equilibrium`):* Giá đang trong xu hướng nhưng tạm nghỉ hoặc lùi nhẹ về đường cân bằng động (KAMA / hỗ trợ xu hướng) trước khi chạy tiếp → **`TrendPullback`**. *(Vì vậy Gatekeeper `Trending` bắt buộc phải có Hysteresis để không đá về `RangeBound` đúng lúc giá mới hồi nhẹ!)*
   * *Cuối sóng cao trào (`Overextended Exhaustion`):* Giá đã phóng quá xa đường cân bằng, volume và biên độ tăng vọt bất thường VÀ **có dấu hiệu hụt hơi / giảm tốc thật sự** → **`ClimaxReversal`**. *(Khuyến nghị R&D: theo `GEMINI.md` 6.12, tạm cô lập/tắt `ClimaxReversal` ở giai đoạn đầu cho tới khi nhóm Xu hướng & Đi ngang ổn định, vì đánh ngược sóng mạnh đòi hỏi bộ đo giảm tốc cực sạch.)*

3. **`Neutral / Transition` (Pha giao thời mờ nhạt / Vừa gãy cấu trúc chưa thành hộp):**
   * Không phải xu hướng sạch, cũng chưa thành hộp đi ngang ổn định → **Đứng ngoài bảo toàn vốn** (tránh bẫy chéo giữa `RangeOsc` và `TrendPB`).

---

## 3. Làm Rõ Hiểu Lầm Về `1m / base-timeframe / Realtime` & Ghi Chú Hạ Tầng `[DEFERRED]`

### 3.1. Phân biệt rạch ròi 2 lớp thời gian (Chốt kiến trúc tối ưu cho phần cứng hiện tại)
1. **Dữ liệu `1m` (`base-timeframe`) là ĐÚNG và ĐỦ cho toàn bộ tầng Phân tích Chỉ báo:**
   * Backtest (`ferro_trade`), `walk_forward_smart_seed` (Paper Trade), và Live Pre-Trade (`HeliosBridge`) **bắt buộc dùng chung 1 dòng nến nhỏ nhất là `1m` (`base-timeframe`)** (hoặc khung gốc tương ứng của file dữ liệu như `5m`, `15m`) kết hợp **Historical `1m` + WebSocket nến `1m`**.
   * Dùng `1m` (`base-timeframe`) làm lớp `Realtime / base-tf` là lựa chọn hợp lý nhất cho phần cứng phổ thông (SQLite + Rolling Buffer RAM), đảm bảo công thức khớp **1:1** giữa Backtest ↔ Paper ↔ Live.
2. **Luồng WebSocket Mili-giây (`@markPrice@1s` / Live Stream):**
   * **KHÔNG** dùng để tính chỉ báo nặng (`ER`, `ADX`, `BBands`, `KAMA`), mà **CHỈ dùng để giám sát vị thế đang mở (`Trailing SL O(1)` + Emergency Exit)** trên môi trường LIVE (`Sprint 3`).
3. **Điểm cần bỏ KHÔNG phải là "dữ liệu `1m`", mà là "soi dáng nến đơn lẻ (`RegCLV 1m`)":**
   * Phê bình trước đó nhắm vào việc **cả 5/5 Scanner đều lấy dáng đóng cửa rút râu `RegCLV` của đúng 1 cây nến `1m` làm cổng cắt cứng `return None;`** (một dạng Price Action ngụy trang, cực kỳ nhạy nhiễu micro).
   * Trên chính dữ liệu `1m` (`base-tf`), các phép đo **định lượng thực thụ** (bùng nổ khối lượng `LogZScore`, mất cân bằng mua/bán chủ động `TakerBuyVolume`, giá cắt biên cấu trúc/dải BBands, Oscillator quá mua/quá bán đổi pha, giảm tốc độ dốc) **hoàn toàn khả thi, nhẹ CPU, không cần tick sub-1m**.

### 3.2. Ghi chú Hạ tầng hoãn lại (`[DEFERRED — POST-DEMO]`)
* **Ý tưởng đã cân nhắc nhưng HOÃN vô thời hạn tới sau khi hoàn thành Demo 3 project & CV cá nhân:**
  * Dùng kết hợp **TimescaleDB local + SQLite** hoặc **gom (aggregate) trực tiếp luồng tick mili-giây WebSocket thành nến `1m`** trên nhiều cặp cùng lúc.
  * **Lý do hoãn:** Rủi ro quá tải CPU/HDD trên phần cứng hiện tại, tăng độ phức tạp hạ tầng không cần thiết (`YAGNI`) trong khi logic chiến thuật cốt lõi của `ferro_trade` + `helios` + `trading_bot` cần được chứng minh hiệu quả và đóng gói demo hoàn chỉnh trước tiên.

---

## 4. Kiểm Toán `GEMINI.md`: Bất Cập Hiện Có & Đề Xuất Bổ Sung

### 4.1. Các điểm Bất cập / Mâu thuẫn ngay bên trong [GEMINI.md](file:///e:/Projects/Automations/trading_backtest/GEMINI.md)
1. **Mục 6.15 (*"Cấm dùng chung cảm biến/DNA"*, [L320–L327](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L320-L327)) tự mâu thuẫn với Mục 6.1 (`KISS/DRY`) & làm phình 68 DNA:**
   * Quy định *"phải tạo các biến thể cảm biến độc lập với bộ cấu hình DNA riêng biệt"* cho từng scanner đã dẫn tới nhân bản vô nghĩa (`kama_trend` vs `kama_reversal`, `price_z_trend` vs `price_z_reversal`, `5` đệm SL rời rạc). Cần sửa để phân biệt rõ: **Dùng chung** cảm biến đo cùng 1 thực tại khách quan (`KAMA` vĩ mô, `Price Z-Score`), chỉ **tách** khi khác tầng/bản chất thật (`atr_sl` cho Risk vs `atr_signal` cho Entry).
2. **Thông tin lỗi thời so với hiện trạng code & định hướng mới:**
   * [L33, L81, L93](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L33): Vẫn mô tả MTF Resampling tĩnh (`5m, 15m, 1h, 4h`), chưa phản ánh hướng **Rolling trên `Base`** (`add_rolling_indicator_typed`).
   * [L38, L96–L101](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L96-L101): Vẫn liệt kê `Anomaly / anomaly.rs` vốn đã bị xóa khỏi `helios/src`.
3. **Kẽ hở `CLV` ở Mục 6.1 & 6.2 ([L181, L192](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L181-L192)):**
   * Một mặt cấm soi mẫu nến 1–2 cây (`Pinbar`, `Hammer`), mặt khác lại ghi `CLV` (vốn là thước đo dáng nến) vào tiêu chuẩn bất biến — tạo kẽ hở cho cả 5 Scanner lệ thuộc râu nến `1m`.
4. **Căng thẳng giữa Mục 3 ([L104](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L104)) vs Mục 6.2 ([L194](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L194)) về DNA:**
   * Chưa định nghĩa rõ tham số nào là **Bất biến sàn** vs **DNA thích nghi** (dẫn tới hay đề xuất thu hẹp DNA), và chưa quy định **dùng Float thực** cho `f64`.
5. **Mục 6.3 (`OOS N=0 = SOLID PASS`, [L207–L209](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L207-L209)) dễ tạo kẽ hở WFE nếu thiếu trọng số số lệnh:**
   * Nếu đứng ngoài hoàn toàn vẫn Pass, mà hàm WFE lại cho 1 lệnh ăn may đánh bại cá thể giao dịch ổn định, GA sẽ tiến hóa thành "né trade".
6. **Mục 6.7 & 6.13 ([L245–L303](file:///e:/Projects/Automations/trading_backtest/GEMINI.md#L245-L303)) hơi dài về ẩn dụ văn học (`Mahoraga`, `Zerg`, `Protoss–Terran–Zerg`),** dễ làm loãng các nguyên tắc kỹ thuật thực dụng (KISS, A/B testing).

### 4.2. Các Nguyên tắc QUAN TRỌNG đang THIẾU trong `GEMINI.md` (Nên cân nhắc bổ sung)
1. **Kiến trúc Thời gian 2 Luồng Thực Tế (`1m` Base-Timeframe cho Chỉ báo ↔ `@markPrice@1s` LIVE chỉ Giám sát Lệnh):** Khẳng định `Backtest = Paper = Live Pre-Trade` trên `base-timeframe` (`1m`), không ép hạ tầng lưu tick/TimescaleDB gây quá tải phần cứng.
2. **Luật Chống "Cổng AND Dây Chuyền (`return None;` Chain)":** Tối đa hóa tính mượt — chỉ giữ vài điều kiện cần cốt lõi cho đúng hiện tượng, phần còn lại đưa vào điểm tự tin liên tục (Continuous Scoring) để tránh hiện tượng `73` cổng bóp chết toàn bộ tín hiệu.
3. **Luật "Zero Overlap & Zero Double-Check" Giữa Gatekeeper ↔ Scanners ↔ Arbiter ↔ Risk:**
   * `Gatekeeper` đã phân loại/lọc xong thì `Scanners` **không lặp lại**.
   * `Scanner` chỉ đưa `sl_anchor` (& `suggested_tp` nếu có) -> **`Risk`** độc quyền tính `SL`/`TP`/Sizing/Trailing -> **`Arbiter`** dùng kết quả chuẩn hóa từ `Risk` để kiểm R:R & đấu thầu (bổ sung cho Mục 6.5).
4. **Luật `Single Truth Scale` (Rolling Chuẩn & Cấm Vá `sqrt`):** Cấm dùng `ffill` đóng băng và cấm quy đổi `sqrt(T_a / T_b)` chéo khung; dùng wrapper Rolling theo đúng `Timeframe` DNA.
5. **Kỷ Luật DNA (Dải Rộng + Float Thực + Giảm Chiều Bằng Cắt Gen Thừa):** Các gen số thực `f64` dùng kiểu Float liên tục (hoặc step siêu mịn nếu chỉ phục vụ cache), dải `min..max` đủ rộng cover mọi thị trường/sàn; không chữa bệnh logic bằng cách thu hẹp dải DNA.
6. **Quy Trình Kiểm Chứng A/B Chống Suy Thoái (Anti-Regression R&D Gate):** Mọi thay đổi kiến trúc lớn phải thiết kế từ trên xuống, đối chiếu với baseline thực nghiệm bằng telemetry định lượng trước khi gộp, không vá cục bộ từng dòng theo cảm tính log.
7. **Nguyên Tắc Phạm Vi Thực Dụng (Pragmatic Scope / Demo & CV First):** Ưu tiên ổn định lõi 3 project (`ferro_trade`, `helios`, `trading_bot`) đạt chuẩn sản phẩm Demo/CV hoàn chỉnh; các ý tưởng hạ tầng nặng (`TimescaleDB`, tối ưu đa máy...) chuyển về `[DEFERRED]`.

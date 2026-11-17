# 🔍 Rà Soát Toàn Cảnh: Những Thiết Kế Xung Quanh Đang "Chắp Vá" & Phạm Vi Tái Cấu Trúc Có Giới Hạn

> **Mục đích tài liệu:**
> Sau khi kiểm chứng `TASK-FORENSIC-06` (`/helios-verify`) và lùi lại rà soát toàn bộ kiến trúc `helios` từ Nguyên lý Gốc (First-Principles), tài liệu này tổng hợp lại **những mảng thiết kế xung quanh cũng đang mang hội chứng "chắp vá bề mặt"**, phân định rạch ròi **cái gì cần thiết kế lại từ gốc**, **cái gì chỉ cần sửa cục bộ**, và **cái gì đã ổn để giữ nguyên** nhằm giới hạn bán kính đập đi xây lại một cách kỷ luật.
>
> *Lưu ý tính trung thực nguồn:* Mọi trích dẫn dưới đây được đối chiếu trực tiếp từ mã nguồn hiện hành tại thời điểm lập báo cáo (`2026-11-14`), sau khi `TASK-FORENSIC-01`..`05` đã được triển khai.

---

## 1. Bản Chất Gốc Của Hội Chứng "Chắp Vá": Đặt Nhầm Tầng & Vá Triệu Chứng

Một hệ thống giao dịch định lượng (Quant) sạch phải tách bạch 3 câu hỏi ở 3 tầng khác nhau:
1. **Tầng Bối cảnh Vĩ mô (`Gatekeeper`):** *Thị trường hiện đang ở trạng thái nền nào (`RangeBound` hay `Trending`) và có an toàn để giao dịch không (`Unsafe`)?*
2. **Tầng Sự kiện & Tín hiệu (`Tactical Scanners`):** *Ngay tại nến đóng `i`, có thiết lập (Playbook) cụ thể nào xuất hiện đúng cấu trúc và vượt bộ lọc chất lượng (ví dụ: chống Fakeout / chống bắt dao rơi) không?*
3. **Tầng Phân xử & Quản trị Lệnh (`Arbiter` + `Risk`):** *Nếu nhiều kịch bản đụng nhau tại biên (ví dụ phe Breakout vs phe Range/Spring), ai thắng? Và khi đã vào lệnh, cấu trúc thoát lệnh tương ứng với Playbook đó là gì?*

Trong `helios` hiện tại, ranh giới 3 tầng này bị **chồng lấn và vá chồng nhiều lớp**, tạo ra 4 ổ "chắp vá" lớn xung quanh bài toán Breakout.

---

## 2. Bản Đồ Rà Soát Toàn Cảnh Các Thiết Kế Trong `helios`

### 🔴 Nhóm A: Chắp Vá Cấu Trúc (Vá ngưỡng số không có lối thoát — Cần thiết kế lại bản chất)

#### A1. `MarketRegime::Breakout` trong `Gatekeeper` & Cổng Cấm Cứng trong `Arbiter::Eligibility`
* **Vị trí mã nguồn:**
  * [`src/gatekeeper/regime.rs`](../../../src/gatekeeper/regime.rs#L47-L59) (`classify_macro_regime`)
  * [`src/config/gatekeeper.rs`](../../../src/config/gatekeeper.rs#L44-L48) (`MacroRegimeConfig`)
  * [`src/arbiter/eligibility.rs`](../../../src/arbiter/eligibility.rs#L7-L58) (`is_scanner_eligible_for_regime`)
  * [`src/arbiter/mod.rs`](../../../src/arbiter/mod.rs#L136-L152) (`process_tick`)
  * [`src/scanners/momentum_ignition.rs`](../../../src/scanners/momentum_ignition.rs#L62-L74)
  * [`src/scanners/absorption.rs`](../../../src/scanners/absorption.rs#L35-L100)
* **Hiện trạng chắp vá:**
  1. `Gatekeeper` định nghĩa `MarketRegime::Breakout` bằng chỉ báo vĩ mô (`squeeze <= 0.35 && adx >= 20.0`) — tức là trạng thái **đã bung nén**.
  2. `eligibility.rs` **cấm hoàn toàn** `MomentumIgnition` trong `RangeBound`, chỉ cho chạy trong `Breakout` và `Trending`.
  3. Nhưng `momentum_ignition.rs` (dòng 62–74) lại đòi `prior_squeeze >= min_squeeze` (tức nến ngay trước đó **vừa mới nén**) và bắt đúng **1 nến Rising Edge** cắt vượt `bb_mom_upper` / `bb_mom_lower`.
  4. Đồng thời `eligibility.rs` lại nhét `AbsorptionScout` (vốn dùng `squeeze` cao để chấm điểm trong `absorption.rs`) vào trong `Breakout` (`squeeze <= 0.35`).
  5. Về hiệu năng/luồng xử lý, `Arbiter::process_tick` (dòng 138) vẫn chạy `scanner.scan(...)` cho toàn bộ 6 scanner **trước** khi kiểm tra `is_scanner_eligible_for_regime` ở dòng 144.
* **Tại sao vá thêm sẽ hỏng thêm (Nyquist Dilemma):**
  * Bản chất **Breakout là một sự kiện chuyển pha (Phase Transition)** diễn ra ngay tại rìa của trạng thái nén `RangeBound` để mở đầu cho `Trending`, không phải một chế độ nền kéo dài.
  * Phương án trước đó trong [`07_grill_me_architectural_agreements.md`](./07_grill_me_architectural_agreements.md#L58-L64) (*Instant Velocity Regime Switch* ép `Gatekeeper` chuyển sang `Breakout`/`Trending` ngay khi giá giật mạnh `1m/5m`) thực chất vẫn là **vá triệu chứng**: mỗi lần có râu quét thanh khoản (`Fakeout` / Spring / UTAD), `Gatekeeper` lại bị giật pha sang `Breakout`, vô tình khóa mõm `RangeOscillator`, `ClimaxReversal` và `AnomalyFade` đúng thời điểm đáng ra chúng phải bắt cú quét giả đó!

#### A2. "Lẩu 5 Lớp" Chồng Chéo & Tự Triệt Tiêu Trong `Trailing Stop`
* **Vị trí mã nguồn:** [`src/risk/trailing.rs`](../../../src/risk/trailing.rs#L9-L368)
* **Hiện trạng chắp vá (các lớp đang đè lên nhau trong cùng hàm `manage_trailing_stop`):**
  1. **Nhánh chết `is_volatile` (dòng 67–69):** Lấy `matrix.chaos_index` (thang chuẩn hóa `[0, 1]`) so sánh với `config.tactical_sniper.anomaly.z_score_threshold` (mặc định `2.50` trên thang Z-Score) $\implies$ `current_anomaly > anomaly_threshold` **vĩnh viễn `false`**, nhánh nới lỏng trailing khi hỗn loạn bị chết hoàn toàn.
  2. **8 gen DNA Break-Even mồ côi (dòng 224–285):** Tính toán đầy đủ `be_trigger_mult`, `_be_buffer_mult`, `structural_poc_dist`, rồi gán vào biến **`_is_be_triggered` và không hề sử dụng**! `_be_buffer_mult` cũng không được dùng để đẩy SL lên hòa vốn.
  3. **Bảng `calculate_tiered_profit_floor_roe` hardcode `% ROE` (dòng 9–48, 334–352):** Áp các ngưỡng cứng `+6%`, `+10%`, `+18%`, `+35% ROE` đè trực tiếp lên `calculated_sl` bằng `.max(min_be_price)` / `.min(max_be_price)`. Ở đòn bẩy `20x+`, giá chỉ nhích `0.3%–0.5%` đã bị đóng cọc SL theo bậc `% ROE` bất chấp cấu trúc biến động `ATR`.
  4. **Siết dây xích theo thời gian `tighten_step_multiplier.powi(decay_cycles)` (dòng 130–131, 305–313):** Tiếp tục co `current_multiplier` theo số chu kỳ đi ngang kể từ đỉnh, đè tiếp lên `base_multiplier` (nhưng trừ khi `is_mega_trend`).
  5. **2 cơ chế cắt thời gian tách rời:**
     * `Stagnant Capital Release` (dòng 175–188): hardcode ngưỡng lãi miễn trừ `current_roe >= 0.05` (`+5% ROE`).
     * `Impulse Stagnation Exit` cho `MOMENTUM_IGN` (dòng 205–220): cắt ở giá thị trường nếu sau `stag_bars = 4` nến (4 phút) mà `current_roe < 0.02` (`+2% ROE`). Cơ chế này phản bội chính bản chất của Breakout vì một cú phá vỡ lành mạnh thường có nhịp **Retest / Throwback** kéo dài hơn 4 phút trước khi chạy tiếp.
  6. **Cú kẹp trần SL ở dòng 320–328:** Tự tính lại `min_long_sl` / `max_short_sl` bằng `playbook_max_sl_roe / leverage` sau khi lệnh đã mở (mặc dù `TASK-FORENSIC-01` đã sửa thứ tự ở lúc mở lệnh).
* **Tại sao cần dọn từ gốc:** Khi 5–6 công thức không cùng hệ quy chiếu (`% ROE` vs `ATR` vs `thời gian nến` vs `POC hộp`) cùng sửa một biến `calculated_sl`, GA Optimizer không thể tối ưu rành mạch vì phần lớn gen bị tầng khác đè mất tác dụng.

#### A3. Hai Scanner Bắt Râu Quá Độ Trùng Vai Nhưng Lệch Chuẩn (`ClimaxReversal` vs `AnomalyFade`)
* **Vị trí mã nguồn:**
  * [`src/scanners/reversal.rs`](../../../src/scanners/reversal.rs#L97-L145) (`ClimaxReversal`)
  * [`src/scanners/anomaly.rs`](../../../src/scanners/anomaly.rs#L40-L98) (`AnomalyFade`)
* **Hiện trạng chắp vá:**
  * Cả hai đều chỉ được chạy trong `RangeBound`, cùng săn các cú giật râu quá mức để đánh hồi quy (`Mean Reversion`).
  * Tuy nhiên, `ClimaxReversal` bị buộc hàng loạt điều kiện (`excess_wick_ratio >= 0.20`, `clv`, `mfi`, `adx/dir_force` chặn cản tàu, kiểm tra 2 nến — dù dòng 120 đang dính lỗi **Tautology** `low_price >= prev_low || clv >= min_clv` luôn bằng `true` vì dòng 109 đã kiểm tra `clv >= min_clv`).
  * Trong khi đó, `AnomalyFade` lại **bỏ qua hoàn toàn `_matrix: &MarketMatrixV3`** (biến gạch dưới ở dòng 40), chỉ đọc `price_z_score`, `atr_sl` và OHLC để chấm điểm `0.60 * f_wick + 0.40 * f_z`. Nó không hề kiểm tra `directional_force`, `adx`, `chaos_index` hay `clv` $\implies$ **trở thành cửa sau cho phép bắt dao rơi thẳng đứng** bất chấp mọi chốt an toàn của `ClimaxReversal`!

---

### 🟡 Nhóm B: Bệnh Cục Bộ Có Ảnh Hưởng Rộng (Cấu trúc vai trò đúng, nhưng logic nội tại xung đột — Sửa gọn trong từng module)

1. **`TrendPullback` xếp hơn 10 cổng `AND` tự triệt tiêu nhau ([`src/scanners/trend_pb.rs`](../../../src/scanners/trend_pb.rs#L106-L169)):**
   * Đòi `stoch_k <= stoch_pullback_thresh` (đang hồi quá bán), nhưng đồng thời lại cắt cứng `wave_cmo >= min_wave_cmo` và `cmf_trend >= min_cmf_trend`. Trong một nhịp pullback đủ sâu kéo giá sát `kama_mid`, các chỉ báo động lượng/dòng tiền ngắn hạn tất yếu bị kéo âm và tự VETO chính nhịp hồi hợp lệ.
2. **Đạo hàm bậc thang `i` vs `i-1` (`1m`) đặt lên chỉ báo `MTF` (`15m`):**
   * Xuất hiện ở `Absorption` (`TASK-FORENSIC-07`) và phần `prior_squeeze` / `bb_mom` của `MomentumIgnition` (chỉ mở cửa sổ đúng 1 nến `1m` tại thời điểm cắt).
3. **`RangeOscillator` bị trôi biên hộp (`Rolling Box Amnesia`, `TASK-FORENSIC-15`):**
   * `box_lookback` quá ngắn trên nến `1m` khiến biên hộp trượt theo đà giảm chậm (`rỉ máu`), dù đã có bộ lọc `Anti-Breakout Directional Volume Veto` tốt ở [dòng 154–169, 224–239](../../../src/scanners/range_osc.rs#L154-L169).
4. **Lỗi đồng bộ & gen chết (`TASK-FORENSIC-16, 17, 18`):**
   * Lệch khung thời gian trong `chaos_index` (`matrix/regime.rs`), `sat_proximity` sập về `0.0` ngay sát biên, khoảng 20 gen DNA chết/không dùng, và vùng đệm Warmup OOS `5,760` nến trong `prospector_runner.rs` làm rụng oan các Champion có chỉ báo `4h` (cần tới `~15,360` nến 1m).

---

### 🟢 Nhóm C: Nền Tảng Đã Sạch & Ổn Định (KHÔNG Đập Bỏ / Giữ Nguyên)

Các thành phần dưới đây đã được chuẩn hóa hoặc nằm ngoài vùng chắp vá, cần giữ nguyên để khống chế phạm vi chỉnh sửa:
1. **`Risk Sizing & Structural SL Preservation` (`TASK-FORENSIC-01`):** Đặt SL cấu trúc trước, tính size động theo % rủi ro sau, tự hạ đòn bẩy nếu vượt biên.
2. **`Cooldown Safety Invariant` (`TASK-FORENSIC-02`):** Cầu dao chống cào lệnh trả thù sau chuỗi thua.
3. **`Dual-Track EV Hurdle` ([`src/arbiter/ev_hurdle.rs`](../../../src/arbiter/ev_hurdle.rs#L17-L88), `TASK-FORENSIC-03`):** Tách rạch ròi Track 1 (`Explicit TP` kiểm tra đủ bù ma sát sàn) và Track 2 (`Dynamic TP` thả nổi).
4. **`DissipationShock Decoupling & 1m ATR Normalization` (`TASK-FORENSIC-04`):** Bảo vệ `Gatekeeper` khỏi nến giật thanh khoản mà không đóng băng nhầm chiến lược.
5. **`Linear Directional Force (DI+ - DI-)/100` (`TASK-FORENSIC-05`):** Thước đo lực hướng sạch bằng chỉ báo `kand`/`yata` chuẩn hóa.
6. **Khung hạ tầng `ferro_trade` và `trading_bot`:** Giữ nguyên hoàn toàn kiến trúc Engine Backtest, Actor Model, Cloud MarkPrice SL và Prospector Runner (ngoại trừ sửa phần Warmup OOS & Fallback ở `prospector_runner.rs` theo `TASK-FORENSIC-18`).

---

## 3. Nguyên Tắc Giới Hạn Phạm Vi Khi Tái Thiết Kế (Scope Containment)

Để tránh sa vào bẫy *"đập đi xây lại tất cả"* gây trễ tiến độ và gãy toàn bộ hệ thống kiểm thử:
* **KHÔNG viết lại từ đầu** tầng `Sensors` cơ bản, `ferro_trade`, `trading_bot`, hay các phần Nhóm C.
* **CHỈ tái cấu trúc đúng 3 điểm nút cốt tử đang khóa chéo lẫn nhau:**
  1. **Phân vai lại `Gatekeeper` + `Eligibility` + Vai trò `Breakout / Fakeout`** (dứt điểm mâu thuẫn tại nguồn).
  2. **Tinh gọn Scanners theo đúng vai trò duy nhất** (xử lý dứt điểm sự chồng chéo `ClimaxReversal` vs `AnomalyFade`, khóa `Absorption` về đúng bối cảnh nén, gỡ xung đột `TrendPB`).
  3. **Thay thế khối `Trailing Stop` 5 lớp bằng 1 cấu trúc thống nhất theo Playbook** (xóa bảng `% ROE` hardcode tranh quyền `ATR`, nối lại dây cho `be_atr_*` hoặc hợp nhất thành 1 cơ chế rõ ràng, sửa `Impulse Stagnation` để không giết nhầm nhịp Retest).

---

*Trạng thái tài liệu: Đã tổng hợp hiện trạng để làm căn cứ thảo luận chốt phương án thiết kế trước khi cập nhật `FORENSIC_ROADMAP_AND_TODO.md` và viết code.*

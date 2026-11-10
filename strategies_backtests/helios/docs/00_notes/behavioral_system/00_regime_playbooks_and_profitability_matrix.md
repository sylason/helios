# 🧭 NOTE 00: Bản Đồ Tổng Quan 3 Chế Độ Thị Trường, 5 Tactical Scanners & Ma Trận Phân Loại Hành Vi Thực Tế

> **Loại tài liệu:** Note nghiên cứu & đối chiếu thực trạng hệ thống (Working Note — chưa phải Document chính thức).
> **Mục tiêu cốt lõi:** Hệ thống hóa toàn bộ hành vi thị trường thực tế thành các nhóm chức năng rõ ràng cho **GA Optimizer**, đối chiếu chính xác với source code hiện tại (`gatekeeper.rs`, `arbiter.rs`, `risk.rs`, `scanners/*.rs`), và vạch trần các điểm **chồng chéo logic giữa Scanner và Risk tổng** để đưa bản Demo sang trạng thái **sinh lời ổn định ($+EV$)**.

---

## 1. Sự Thật Trong Source Code vs. Note Tạm Cũ (`structural_eligibility.md`)

Khi đối chiếu trực tiếp giữa [`structural_eligibility.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/structural_eligibility.md) và mã nguồn thực tế tại [`arbiter.rs:200-256`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L200-L256) cùng [`mod.rs:48-55`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/mod.rs#L48-L55):

| Chế Độ Vĩ Mô (`MarketRegime`) | Ghi Trong `structural_eligibility.md` (Cũ) | Thực Tế Trong `arbiter.rs:200-256` & `mod.rs:48-55` | Bản Chất Thị Trường Thực Tế |
| :--- | :--- | :--- | :--- |
| **1. `Trending`** | `TrendPB`, `Absorption` *(Thiếu `Momentum`)* | **`TrendPullback`**, **`MomentumIgnition`**, **`AbsorptionScout`** | Sóng xu hướng có cả nhịp hồi (`TrendPB`), nhịp hấp thụ đỡ giá (`Absorption`), VÀ **cú nổ tiếp diễn xu hướng (`MomentumIgnition`)**. Code trong `arbiter.rs:203` đã mở đúng cho cả 3! |
| **2. `RangeBound`** | `RangeOsc`, `Absorption`, `Reversal`, `Anomaly` | **`RangeOscillator`**, **`ClimaxReversal`**, **`AbsorptionScout`** *(Riêng `AnomalyFade` đã rút khỏi `mod.rs:48`)* | Thị trường đi ngang trong hộp giá: đánh biên hộp (`RangeOsc`), bắt cạn kiệt quá đà (`Reversal`), và bắt hấp thụ thanh khoản ở biên (`Absorption`). |
| **3. `Breakout`** | `Momentum`, `Absorption` | **`MomentumIgnition`**, **`AbsorptionScout`** | Pha bung nén thoát khỏi vùng tích lũy: bắt cây nến nổ xung lực (`MomentumIgnition`) hoặc nến hấp thụ lực xả ngay sát cản trước khi bứt phá (`Absorption`). |
| **4. Tử Địa (`Flatline` / `Chaos` / `DataAnomaly`)** | `Không cho phép bất kỳ playbook nào` | **Khóa 100% ở `Gatekeeper` (`passed = false`)** | Biến động nhỏ hơn phí sàn (`Macro/Micro Flatline`) hoặc bão quét râu 2 đầu (`ChaosWhipsaw`, `FlashCrashFreeze`, `DissipationShock`). |

---

## 2. Tại Sao Chọn GA Optimizer Thay Vì Machine Learning — Và Hệ Quả Lên Cách Phân Loại Hành Vi

* **Hạn chế của Machine Learning (ML):** Cần tập dữ liệu khổng lồ, huấn luyện chậm, hộp đen khó kiểm soát rủi ro đuôi (Fat-Tail), và dễ học vẹt (overfit) các mẫu nhiễu.
* **Lợi thế của GA Optimizer (`Prospector`):** Tối ưu hóa cực nhanh trên cửa sổ trượt 30 ngày (Walk-Forward), thích nghi trực tiếp với biến động và thanh khoản hiện tại của từng cặp tiền.
* **Điều kiện bắt buộc để GA thành công:** Không thể bắt GA "vào lệnh" ở cả 125+ hành vi thị trường. Nếu nhồi quá nhiều điều kiện vào Scanner, GA sẽ gặp **2 căn bệnh**:
  1. **Nổ số chiều DNA (Curse of Dimensionality):** Quá nhiều tham số khiến GA không tìm được cực trị toàn cục trong 30 ngày.
  2. **Chồng chéo logic (Logic Overlapping):** Scanner tự lọc rủi ro một kiểu, sang `Arbiter` lọc một kiểu, xuống `RiskManager` lại cắt/kẹp một kiểu $\to$ Các tầng tự triệt tiêu lẫn nhau.

### 🗂️ Khung Phân Loại 5 Nhóm Hành Vi Thực Tế (5-Bucket Taxonomy)

Trong bộ Note này, mọi hành vi thực tế của thị trường từ các phân tích trước đây (`notes/31..40`) được phân bổ rạch ròi vào **5 Nhóm Chức Năng** để không tầng nào giẫm chân tầng nào:

| Mã Nhóm | Tên Nhóm Hành Vi | Tầng Code Chịu Trách Nhiệm | Nguyên Tắc Xử Lý Trong Hệ Thống |
| :--- | :--- | :--- | :--- |
| **Nhóm B1** | **Hành Vi Bối Cảnh Vĩ Mô (Regime Context)** | `MarketMatrixV3` + `RegimeGatekeeper` + `Arbiter Eligibility` | Chỉ dùng để **nhận diện chế độ** (`Trending`, `RangeBound`, `Breakout`) hoặc **đóng cầu dao** (`Chaos`, `Flatline`). Scanner **KHÔNG** lặp lại việc kiểm tra chế độ vĩ mô! |
| **Nhóm B2** | **Hành Vi Kích Hỏa Điểm Vào ($+EV$ Entry Triggers)** | **5 `Tactical Scanners`** (`scan()`) | Mỗi Scanner chỉ tập trung bắt **2–3 mẫu hành vi có lợi thế thống kê ($EV > 0$) rõ nhất**. Chấm điểm tự tin liên tục (`raw_score`) dựa trên chất lượng hành vi. |
| **Nhóm B3** | **Hành Vi Bẫy & Cấm Chỉ Định (Traps & Hard Vetoes)** | **Chốt chặn nội bộ `Scanner` + `Arbiter Hurdle`** | Các hành vi nhìn giống điểm vào nhưng thực chất là bẫy (VD: Đứt gãy cấu trúc nổ Volume, FOMO cuối sóng, Cạn kiệt thanh khoản). Dùng để **Veto (`return None`)** ngay lập tức. |
| **Nhóm B4** | **Hành Vi Diễn Biến Sau Khi Mở Lệnh (Post-Entry & Risk Lifecycle)** | **`RiskManager`** (`Tiered Ratchet` + `Trailing SL` + `Stagnation Exit`) | Quản lý vị thế từ lúc khớp lệnh đến lúc đóng lệnh: Neo SL ban đầu, khóa lãi theo nấc thang (`Tiered Profit Ratchet`), nới/siết `Trailing SL`, và giải phóng vốn ngâm (`Stagnation`). |
| **Nhóm B5** | **Nhiễu Vi Cấu Trúc Sổ Lệnh L2/Tick (Unexploitable on 1m OHLCV)** | **Bỏ qua ở Scanner / Phòng vệ thụ động ở Execution** | Các hành vi diễn ra dưới 1 phút (Spoofing sổ lệnh, HFT ping-pong). Không đẻ code trong Scanner; phòng vệ bằng lệnh Cloud SL theo `MarkPrice` và đệm phí `min_initial_sl_pct`. |

---

## 3. Ma Trận Phối Hợp 5 Tactical Scanners Qua 3 Chế Độ Thị Trường

Bảng dưới đây tổng hợp vai trò độc lập của từng Scanner trong từng chế độ để đảm bảo **Tính Trực Giao (Orthogonality)** — không có 2 Scanner nào làm cùng một việc:

| Tactical Scanner | Trong `RangeBound` | Trong `Trending` | Trong `Breakout` | ĐiểmNeo SL & TP Khởi Tạo |
| :--- | :--- | :--- | :--- | :--- |
| **1. `RangeOsc`** *(Note 01)* | **Chủ công:** Mua đáy hộp ($VAL$ / Spring) - Bán đỉnh hộp ($VAH$ / UTAD) khi hộp >= 2 lần chạm. | ❌ Khóa | ❌ Khóa | **SL:** Cực trị cụm nến quét $[i-1..=i]$ + Buffer.<br>**TP:** Cố định tại biên đối diện ($VAH/VAL$). |
| **2. `Reversal`** *(Note 02)* | **Bắt cực trị giãn nở:** Bắt đảo chiều khi giá văng quá xa trung bình (`Price Z-Score` cực đại) kèm kiệt sức động lượng. | ❌ Khóa *(Chống bắt dao rơi ngược sóng lớn)* | ❌ Khóa *(Chống cản tàu khi bung nén)* | **SL:** Cực trị nến Climax + ATR Buffer.<br>**TP:** Hồi quy về đường trung bình (`KAMA` / Mean). |
| **3. `Absorption`** *(Note 03)* | **Hấp thụ biên hộp:** Nến nổ Volume lớn tại biên hộp nhưng bị chặn đứng (rút chân `CLV` cao, thân hẹp). | **Hấp thụ đỡ nhịp hồi:** Dòng tiền lớn chặn đứng nhịp xả điều chỉnh để giữ cấu trúc xu hướng. | **Hấp thụ trước/ngay điểm nổ:** Hấp thụ hết lực bán cản đường tại biên vùng nén. | **SL:** Dưới/trên râu nến hấp thụ.<br>**TP:** `None` (Thả theo `Tiered Ratchet` + `TSL`). |
| **4. `TrendPB`** *(Note 04)* | ❌ Khóa | **Chủ công:** Mua/Bán thuận xu hướng khi giá điều chỉnh (pullback) về vùng giá trị `KAMA` với áp lực ngược chiều suy yếu. | ❌ Khóa | **SL:** Đáy/đỉnh nhịp hồi hoặc cấu trúc Dow.<br>**TP:** `None` (Gồng sóng bằng `Tiered Ratchet` + `TSL`). |
| **5. `Momentum`** *(Note 05)* | ❌ Khóa *(Chống đu đỉnh/đáy giả trong vùng đi ngang)* | **Nổ tiếp diễn xu hướng:** Bứt phá khỏi vùng tích lũy ngắn (`Consolidation Box`) thuận chiều xu hướng lớn. | **Chủ công:** Bứt phá nổ Volume + thân nến lớn thoát khỏi vùng nén (`Squeeze`). | **SL:** Cực trị nến nổ / vùng nén.<br>**TP:** `None` (Gồng sóng + Chốt chặn `Impulse Stagnation Exit` 4 nến). |

---

## 4. Phát Hiện Sơ Bộ Về Sự Chồng Chéo Logic Giữa Scanner & Risk Tổng (Ghi Nhận Để Rà Soát Sau Khi Xong 6 Notes)

Đúng như nhận định của bạn, hệ thống `RiskManager` hiện tại ([`risk.rs:411-769`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L411-L769)) đã có kiến trúc **`Tiered Profit Ratchet` + `Adaptive Trailing SL`** rất mạnh và thích ứng tốt với cả thị trường thanh khoản thấp. Tuy nhiên, khi soi chiếu toàn hệ thống, có **4 điểm chồng chéo (Overlapping Business Logic)** giữa các tầng mà ta sẽ mổ xẻ chi tiết trong các Note tiếp theo:

1. **Chồng chéo trong chính `risk.rs:626-745` (Hai cơ chế Break-Even đè lên nhau):**
   * Tại [`risk.rs:626-687`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L626-L687), code vẫn tính toán bộ tham số `be_trigger_mult` (`be_atr_trigger_trend`, `be_atr_trigger_range`...) và `_be_buffer_mult`, `required_price_gain`, `_is_be_triggered`.
   * Nhưng ngay bên dưới tại [`risk.rs:736-744`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L736-L744), `Tiered Profit Ratchet` lại kích hoạt độc lập chỉ theo `peak_roe >= tier0_hurdle` (bỏ qua hoàn toàn `required_price_gain` theo ATR ở dòng 681!). Kết quả là các biến DNA `be_atr_trigger_*` và `be_buffer_atr_*` trong `params.rs` hiện đang bị **vô hiệu hóa ngầm (Dead DNA Genes)** — GA vẫn tốn công đột biến các biến này nhưng không làm thay đổi hành vi chạy thật!
2. **Chồng chéo kiểm tra chế độ vĩ mô giữa `Gatekeeper/Arbiter` và từng `Scanner`:**
   * `Gatekeeper` và `Arbiter` đã lọc chế độ (`Trending`, `RangeBound`, `Breakout`), nhưng bên trong code của một số Scanner vẫn tự kiểm tra lại các điều kiện vĩ mô bằng ngưỡng cứng hoặc ngưỡng lệch pha (ví dụ `TrendPB`, `Momentum`, `Absorption` tự kiểm tra lại KAMA/ADX/Chaos theo cách riêng), gây hiện tượng `Arbiter` mở cửa nhưng `Scanner` tự đóng cửa.
3. **Chồng chéo thẩm định SL giữa `Scanner` $\to$ `Arbiter` $\to$ `RiskManager`:**
   * Scanner tự tính SL và tự gọi `sanitize_structural_sl` (hoặc tự Veto nếu SL xa), lên `Arbiter` lại gọi `validate_structural_sl`, xuống `mod.rs` lại gọi `clamp_sl_price` và `calculate_dynamic_size`. Cần thống nhất rõ: khi nào là **lỗi cấu trúc phải Veto**, khi nào là **SL hợp lệ nhưng rộng nên dùng Dynamic Sizing giảm khối lượng**.
4. **Cảm biến mồ côi (`Orphaned Sensor & DNA`):**
   * Biến `stoch_range` trong [`mod.rs:204`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/mod.rs#L204) và `stoch_range_period` trong `params.rs` vẫn được tính toán mỗi tick dù `RangeOsc` đã chuyển hoàn toàn sang Hộp cấu trúc $VAH/VAL$.

---

## 5. Danh Mục Bộ 6 Notes Trong Thư Mục `behavioral_system/`

1. **[`00_regime_playbooks_and_profitability_matrix.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/behavioral_system/00_regime_playbooks_and_profitability_matrix.md)** *(File hiện tại — Bản đồ tổng quan)*.
2. **[`01_range_osc_behaviors_and_status.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/behavioral_system/01_range_osc_behaviors_and_status.md)** — Phân loại hành vi & hiện trạng `RangeOsc` (`range_osc.rs`).
3. **`02_reversal_behaviors_and_status.md`** — Phân loại hành vi & hiện trạng `Reversal` (`reversal.rs`).
4. **`03_absorption_behaviors_across_3_regimes.md`** — Phân loại hành vi & hiện trạng `Absorption` (`absorption.rs`) trong cả 3 chế độ.
5. **`04_trend_pb_behaviors_and_status.md`** — Phân loại hành vi & hiện trạng `TrendPB` (`trend_pb.rs`).
6. **`05_momentum_behaviors_in_breakout_and_trending.md`** — Phân loại hành vi & hiện trạng `MomentumIgnition` (`momentum_ignition.rs`) trong cả `Breakout` và `Trending`.

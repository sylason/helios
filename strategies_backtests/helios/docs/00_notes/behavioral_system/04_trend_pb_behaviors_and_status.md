# 📈 NOTE 04: Phân Loại Hệ Thống Hành Vi Thực Tế Của `TrendPullback` (`trend_pb.rs`)

> **Loại tài liệu:** Note nghiên cứu & kiểm toán thực trạng (Working Note).
> **Phạm vi hoạt động:** Chỉ được `Arbiter` cấp quyền trong chế độ **`MarketRegime::Trending`** ([`arbiter.rs:203`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L203)).
> **Nguồn đối chiếu:** [`notes/34`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/34_trend_pb_behavioral_ontology_and_scanner_gap_audit.md), [`notes/39`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/39_pure_trending_market_behavioral_ontology.md) và mã nguồn thực tế [`trend_pb.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs).

---

## 1. Bản Chất Vật Lý & Kinh Tế Học Của `TrendPullback`

* **Hiện tượng thị trường khai thác:** Trong một xu hướng bền vững (`Trending`), giá không đi theo đường thẳng mà di chuyển theo cấu trúc **Sóng Đẩy (Impulse Wave)** xen kẽ **Sóng Hồi Chốt Lời Tạm Thời (Corrective Pullback Wave)**. Điểm vào lệnh có lợi thế thống kê ($+EV$) cao nhất là khoảnh khắc nhịp hồi suy yếu quanh vùng giá trị động (`KAMA Midline`) và phe thuận xu hướng bắt đầu đẩy giá quay lại (`CLV` & `CMO` đảo chiều thuận xu hướng).
* **Phân vai với `MomentumIgnition` và `Absorption` trong cùng chế độ `Trending`:**
  * **`TrendPB`:** Bắt **đáy nhịp hồi (Buy the Dip / Sell the Rally)** quanh đường trung bình `KAMA` để có giá vốn tốt nhất và khoảng cách tới SL cấu trúc (`dow_floor` / `dow_ceiling`) tối ưu nhất.
  * **`MomentumIgnition`:** Bắt **điểm nổ vượt đỉnh/đáy tích lũy ngắn** khi xu hướng quá mạnh không thèm hồi sâu về `KAMA`.
  * **`Absorption`:** Bắt **cây nến nổ Volume đỡ giá** chặn đứng nhịp xả điều chỉnh.

---

## 2. Phân Loại Toàn Bộ 24 Hành Vi Thực Tế Của Sóng Xu Hướng & Nhịp Hồi (Theo 5 Nhóm Chức Năng)

Đối chiếu 24 hành vi thực tế từ [`notes/34`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/34_trend_pb_behavioral_ontology_and_scanner_gap_audit.md) & [`notes/39`](file:///e:/Projects/Automations/trading_backtest/strategies_backtest/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/39_pure_trending_market_behavioral_ontology.md) với code [`trend_pb.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs):

### 🏛️ Nhóm B1: Hành Vi Bối Cảnh Vĩ Mô (Điều Kiện Xu Hướng)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **TPB-B1.1** | **Xu hướng vĩ mô có trớn (`KER` hoặc `ADX` đạt chuẩn) & độ dốc `KAMA` rõ ràng (`|kama_slope| >= slope_thresh`):** | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`gatekeeper.rs:430-437`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/gatekeeper.rs#L430-L437) và [`trend_pb.rs:64-67`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L64-L67). |
| **TPB-B1.2** | **Bảo toàn Cấu trúc Bậc thang Dow (`Higher Low` cho Long / `Lower High` cho Short):** Nhịp hồi không được phép đóng cửa phá thủng đáy xoay chiều `dow_floor` (Long) hoặc đỉnh xoay chiều `dow_ceiling` (Short). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:114-117`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L114-L117) (Long) và [`196-199`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L196-L199) (Short). |
| **TPB-B1.3** | **Ngoại lệ Cờ Tiếp Diễn (`High-Tight Continuation Flag`):** Khi xu hướng cực mạnh (`|kama_slope| >= 2 * thresh`), cho phép vào lệnh ngay cả khi dải Bollinger tạm co hẹp (`squeeze` cao). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:76-81`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L76-L81). |

---

### 🎯 Nhóm B2: Hành Vi Kích Hỏa Điểm Vào Có $+EV$ (Entry Triggers)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **TPB-B2.1** | **Hồi Quy Về Vùng Giá Trị Động (`Dynamic KAMA Value Zone`):** Giá điều chỉnh về nằm trong khoảng `[-inval_floor, max_dist]` (tính theo `kama_equiv_atr` đa khung thời gian) quanh trục `kama_mid`. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:89-93, 150-153, 232-235`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L89-L93). |
| **TPB-B2.2** | **Hạ Nhiệt Dao Động Vi Mô (`Stochastic Pullback Cooling`):** Nhịp hồi đã giúp chỉ báo dao động ngắn hạn `stoch_trend_k` hạ nhiệt xuống dưới `stoch_pullback_thresh` (Long) hoặc lên trên `100 - thresh` (Short). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:161-164, 243-246`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L161-L164). |
| **TPB-B2.3** | **Nến Đảo Chiều Khởi Động Lại Sóng Đẩy (`Micro Turnaround Confirmation`):** Nến hiện tại đóng cửa thuận xu hướng với `CLV >= min_clv` và động lượng vi mô `cmo_micro` bắt đầu tăng lại (`cmo >= prev_cmo`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:167-169, 249-251`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L167-L169). |

---

### 🛑 Nhóm B3: Hành Vi Bẫy Thị Trường & Cấm Chỉ Định (Traps & Hard Vetoes)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **TPB-B3.1** | **Bẫy Đảo Chiều Thật Giả Dạng Nhịp Hồi (`Deep Retracement / Structural Breakdown`):** Nhịp hồi lún quá sâu vượt quá tỷ lệ hồi quy tối đa `max_retracement_ratio` của con sóng đẩy trước đó, hoặc đâm thủng sâu qua `KAMA` (`delta_kama < -inval_floor`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:120-130, 150-153`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L120-L130). |
| **TPB-B3.2** | **Bẫy Vận Tốc Sóng Hồi Dốc Đứng & Xả Hàng Độc Hại (`Waterfall Correction & Toxic Flow`):** Nhịp hồi rơi thẳng đứng với vận tốc lớn (`cmo_trend_wave < min_wave_cmo`) hoặc dòng tiền thoát hàng mạnh (`cmf_trend < min_cmf_trend`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:135-145, 217-227`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L135-L145). |
| **TPB-B3.3** | **Bẫy Đu Đỉnh Cuối Sóng (`Late-Stage Climax Exhaustion`):** Giá đã tăng quá nóng (`z_score > max_boundary_z` hoặc `rsi > rsi_max_cap`) — không còn là nhịp hồi an toàn mà là vùng phân phối đỉnh. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:156-163, 238-245`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L156-L163). |

---

### 🛡️ Nhóm B4: Hành Vi Quản Trị Vị Thế, Gồng Sóng & Nhồi Lệnh (`RiskManager` + `Roadmap`)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Khoảng Trống Chiến Lược |
| :--- | :--- | :--- | :--- |
| **TPB-B4.1** | **Neo SL Dưới Đáy Xoay Chiều Dow & Đáy Nến Vi Mô (`dow_floor.min(low) - buffer`):** | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`trend_pb.rs:178-179, 262-263`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L178-L179). |
| **TPB-B4.2** | **Gồng Lãi Theo `Tiered Profit Ratchet` + `tsl_atr_normal` / `Mega Trend Loose TSL`:** | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`risk.rs:482, 690-754`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L482). |
| **TPB-B4.3** | **Nhồi Lệnh Thuận Xu Hướng Phi Rủi Ro (`Risk-Free Pyramiding` — `TODO-AUDIT-NEW-208`):** Khi lệnh `TrendPB` đầu tiên đã khóa SL trên mức Hòa Vốn (`SL > Entry + Fee`), nếu sóng tăng tạo nhịp hồi thứ 2 đạt chuẩn `TrendPB`, nhồi thêm vị thế để nhân lãi kép trong siêu sóng mà rủi ro ròng vẫn $= 0$. | ⏳ **CHƯA CÓ** *(Nằm ở Giai đoạn 7 `ROADMAP.md:277`)* | Đây là vũ khí tấn công mạnh nhất giúp khuếch đại lợi nhuận trong sóng `Trending` để bù đắp hoàn toàn cho những giai đoạn thị trường đi ngang. |

---

## 3. Tổng Kết Kiểm Toán `trend_pb.rs` (Điểm Nghẽn Chồng Chéo Cần Lưu Ý Cho Demo)

1. **Chồng chéo 11 cổng lọc nối tiếp (`Filter Stacking`):**
   * Hiện tại trong [`trend_pb.rs:64-176`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/trend_pb.rs#L64-L176), một lệnh Long muốn phát tín hiệu phải đi qua **11 cổng `if ... return None` nối tiếp nhau**:
     `(1) kama_slope` $\to$ `(2) squeeze` $\to$ `(3) dow_floor` $\to$ `(4) retrace_ratio` $\to$ `(5) wave_cmo` $\to$ `(6) cmf_trend` $\to$ `(7) delta_kama` $\to$ `(8) z_score` $\to$ `(9) stoch_k` $\to$ `(10) rsi` $\to$ `(11) cmo >= prev_cmo && clv >= min_clv` $\to$ `(12) score >= min_activation_score`.
   * **Vấn đề thực tế:** Khi GA tối ưu 10 tham số ngưỡng của 11 cổng này cùng lúc, chỉ cần 1 trong 11 cổng bị lệch nhẹ ở Out-Of-Sample (Demo) là `TrendPB` **bị khóa mõm hoàn toàn (0 trades)** trong suốt con sóng Trend!
2. **Định hướng tinh giản (Sẽ rà soát sau khi hoàn tất bộ Note):**
   * Xem xét chuyển bớt các bộ lọc mang tính "đo độ đẹp" (như `wave_cmo` hoặc `cmf_trend`) từ **Cổng Veto nhị phân cứng (`return None`)** sang **Thành phần cộng/trừ điểm liên tục (`Score Modifier`)**, chỉ giữ lại các chốt chặn sinh tử (`dow_floor`, `retrace_ratio`, `delta_kama`, `clv`) làm Hard Veto.

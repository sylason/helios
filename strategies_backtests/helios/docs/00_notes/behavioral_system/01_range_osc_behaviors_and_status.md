# 📦 NOTE 01: Phân Loại Hệ Thống Hành Vi Thực Tế Của `RangeOscillator` (`range_osc.rs`)

> **Loại tài liệu:** Note nghiên cứu & kiểm toán thực trạng (Working Note).
> **Phạm vi hoạt động:** Chỉ được `Arbiter` cấp quyền trong chế độ **`MarketRegime::RangeBound`** ([`arbiter.rs:220`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L220)).
> **Nguồn đối chiếu:** [`notes/37`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/37_range_bound_market_ontology_and_oscillator_separation_audit.md), [`notes/38`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/38_pure_range_market_behavioral_ontology_and_quant_price_action.md) và mã nguồn [`range_osc.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs).

---

## 1. Bản Chất Vật Lý & Kinh Tế Học Của `RangeOscillator`

* **Hiện tượng thị trường khai thác:** Khi thị trường bước vào pha cân bằng cung cầu (Đi ngang / Tích lũy / Phân phối trong biên độ hộp $[VAL, VAH]$), các nhà tạo lập thị trường (Market Makers) đặt tường thanh khoản dày ở hai biên hộp để gom hàng giá thấp ($VAL$) và xả hàng giá cao ($VAH$), đồng thời thường xuyên tạo các cú rướn quét Stop Loss nhỏ lẻ ra ngoài biên (Spring / UTAD) trước khi kéo giá quay lại tâm hộp ($POC$).
* **Sự khác biệt trực giao với `Reversal` và `Absorption` trong cùng chế độ `RangeBound`:**
  * **`RangeOsc`:** Giao dịch dựa trên **Biên Độ Hộp Cấu Trúc Tĩnh Lặng ($VAH / VAL / POC$)** đã được kiểm chứng qua tối thiểu $N \ge 2$ cụm chạm lịch sử.
  * **`Reversal`:** Giao dịch dựa trên **Độ Giãn Nở Thống Kê Quá Đà (`Price Z-Score` cực đại + Cạn kiệt xung lực)** ngay cả khi chưa hình thành hộp đi ngang rõ rệt.
  * **`Absorption`:** Giao dịch dựa trên **Dấu Chân Dòng Tiền Khối Lượng Lớn (`Volume Z-Score` cao + Nến rút chân từ chối giá)** bất kể có hộp hay không.

---

## 2. Phân Loại Toàn Bộ 21 Hành Vi Thực Tế Của Thị Trường Đi Ngang (Theo 5 Nhóm Chức Năng)

Từ 21 hành vi thực tế trong [`notes/38`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/38_pure_range_market_behavioral_ontology_and_quant_price_action.md), ta phân loại rạch ròi hành vi nào dùng để vào lệnh, hành vi nào để chặn bẫy, và hành vi nào giao cho tầng khác:

### 🏛️ Nhóm B1: Hành Vi Bối Cảnh Vĩ Mô (Điều Kiện Để Hộp Tồn Tại)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **RNG-B1.1** | **Thị trường vô hướng (Low Efficiency Ratio & Low ADX):** Không có xu hướng vĩ mô áp đảo. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`gatekeeper.rs:430-442`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/gatekeeper.rs#L430-L442) (`classify_regime -> MarketRegime::RangeBound`). |
| **RNG-B1.2** | **Độ phẳng của đường trung bình vĩ mô (`KAMA Slope` ngang):** Nếu KAMA dốc mạnh thì hộp bị trôi (Drifting Channel) chứ không phải hộp ngang. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`range_osc.rs:50-53`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L50-L53) (`kama_slope >= max_kama_slope -> return None`). |
| **RNG-B1.3** | **Hình thành biên hộp $VAH$ (Kháng cự 90th percentile), $VAL$ (Hỗ trợ 10th percentile) và tâm $POC$:** Dùng phân vị thay vì Max/Min tuyệt đối để không bị 1 râu nến dị biệt làm méo hộp. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`range_osc.rs:56-85`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L56-L85). Đặc biệt đã cô lập cửa sổ hộp cơ sở `[i - lookback .. i - 1]` để nến quét $i-1$ không làm giãn hộp. |
| **RNG-B1.4** | **Kiểm định tối thiểu 2 cụm chạm độc lập (`Touch Clustering >= 2`):** Một vùng giá chỉ trở thành hộp thực sự khi đã bật nảy thành công ít nhất 2 lần cách nhau tối thiểu 3 nến. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`range_osc.rs:106-138`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L106-L138) (`val_touches >= 2` cho Long, `vah_touches >= 2` cho Short). |

---

### 🎯 Nhóm B2: Hành Vi Kích Hỏa Điểm Vào Có $+EV$ (Entry Triggers — Chỉ Bóp Cò Ở 3 Hành Vi Này!)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **RNG-B2.1** | **Chạm Biên Hộp Từ Chối Chuẩn (Standard Boundary Rejection):** Giá giảm chạm vùng đệm $VAL$ (hoặc tăng chạm $VAH$) rồi rút chân đóng cửa bên trong hộp với `CLV` thuận chiều mạnh. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`range_osc.rs:144-154`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L144-L154) (Long) và [`214-224`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L214-L224) (Short). |
| **RNG-B2.2** | **Quét Thanh Khoản Đơn Nến (Single-Bar Wyckoff Spring / UTAD Sweep):** Nến chọc râu xuyên thủng $VAL$ (hoặc $VAH$) trong phạm vi `< 1.5 ATR` để gom thanh khoản Stop Loss rồi rút chân đóng cửa ngược vào trong hộp (`close >= VAL` hoặc `close <= VAH`) kèm thưởng điểm tự tin `sweep_bonus`. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`range_osc.rs:149-165`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L149-L165) (Spring Long) và [`219-235`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L219-L235) (UTAD Short). |
| **RNG-B2.3** | **Đón Sóng Đa Nến Sau Đột Phá Giả (2-Bar Spring / UTAD Re-entry Protocol):** Nến $i-1$ vọt ra ngoài biên hộp (với volume không phải nổ bứt phá thật), và ngay nến $i$ kế tiếp bị đạp/kéo đóng cửa chui ngược vào trong hộp kèm xung lực `CLV` mạnh. | ✅ **ĐÃ CÓ 100%** *(Vừa hoàn thành Task 199)* | Xử lý thông qua việc cô lập hộp cơ sở `base_end = i - 1` tại [`range_osc.rs:58-63`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L58-L63) kết hợp điều kiện đóng cửa tái nhập hộp ở nến $i$. |

---

### 🛑 Nhóm B3: Hành Vi Bẫy Thị Trường & Cấm Chỉ Định (Market Traps & Hard Vetoes)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **RNG-B3.1** | **Bẫy Hộp Nghẹt Thở Phí Sàn (Economic Box Height Trap):** Hộp đi ngang quá hẹp khiến biên độ từ $VAL \to VAH$ không đủ trả 3.5 lần chi phí ma sát 2 chiều hoặc nhỏ hơn $1.2 \times ATR$. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`range_osc.rs:88-98`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L88-L98) (`box_height < min_box_height -> return None`). |
| **RNG-B3.2** | **Bẫy Bào Mòn Kháng Cự / Hỗ Trợ (Boundary Exhaustion > 5 Touches):** Khi một biên hộp bị đập đi đập lại quá nhiều lần (thường $> 5$ lần), tường lệnh Limit tại đó đã cạn kiệt và sắp thủng thật. | ✅ **ĐÃ CÓ 100%** | Xử lý bằng tham số DNA `max_range_touch_count` tại [`range_osc.rs:141, 211`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L141). |
| **RNG-B3.3** | **Bẫy Cản Tàu Đột Phá Thật & Cấm Bắt Đáy Nhịp Retest Sau Sập (True Breakout & Post-Breakout Retest Veto):** Nến hiện tại $i$ hoặc nến liền trước $i-1$ nổ Volume lớn (`vol_z >= breakout_vol_z_veto`) đóng cửaทะลุ ngoài biên hộp, hoặc nến hiện tại lao vào biên với thân đặc Momentum lớn (`body/atr > 1.2` và `CLV` ngược chiều). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`range_osc.rs:111-125`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L111-L125) và [`147-148, 217-218`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L147-L148). |
| **RNG-B3.4** | **Bẫy Lơ Lửng Giữa Hộp (Mid-Box No-Man's Land):** Giá nằm lưng chừng quanh $POC$ (tỷ lệ $R:R$ về biên đối diện chỉ đạt 1:1 và xác suất nhiễu 50/50). | ✅ **ĐÃ CÓ 100%** | Chặn tự nhiên vì giá phải chạm vùng biên `low <= val + touch_zone` hoặc `high >= vah - touch_zone`. |
| **RNG-B3.5** | **Bẫy Hộp Nén Lò Xo Chờ Nổ (Coiling Squeeze Pre-Breakout):** Biên độ hộp thu hẹp dần ở một phía (Ascending/Descending Triangle) báo hiệu sắp nổ Breakout chứ không phải Range bình thường. | ⚠️ **ĐÃ CÓ 80%** | Đã được `Gatekeeper` chuyển sang `MarketRegime::Breakout` khi `squeeze <= breakout_squeeze_threshold` và `adx >= min_breakout_adx`. |

---

### 🛡️ Nhóm B4: Hành Vi Quản Trị Vị Thế & Thoát Lệnh (`RiskManager` + `Proposal`)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **RNG-B4.1** | **Neo Stop Loss Dưới/Trên Cụm Nến Quét $[i-1..=i]$:** Tránh đặt SL ngay tại râu nến $i$ khi nến $i-1$ vừa tạo râu quét sâu hơn (2-Bar Spring/UTAD). | ✅ **ĐÃ CÓ 100%** *(Vừa hoàn thành Task 199)* | Xử lý tại [`range_osc.rs:182, 252`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L182) (`low.min(lows[prev_idx])` và `high.max(highs[prev_idx])`). |
| **RNG-B4.2** | **Chốt Lời Cố Định Tại Biên Đối Diện ($TP_0 = VAH$ cho Long, $VAL$ cho Short):** Bản chất của Range là bật từ biên này sang biên kia, không phải gồng vô cực. | ✅ **ĐÃ CÓ 100%** | Gắn trực tiếp vào `Proposal.suggested_tp` tại [`range_osc.rs:206, 276`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/range_osc.rs#L206). |
| **RNG-B4.3** | **Khóa Hòa Vốn (Break-Even) Khi Giá Vượt Qua Trung Điểm Hộp ($POC_0$):** Trong vùng đi ngang, $POC$ là nơi hay xảy ra đảo chiều giữa chừng. Khi giá đi được $50\%$ quãng đường tới $TP_0$, phải dời SL về bảo vệ hòa vốn sau phí (`net_be_roe`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`risk.rs:663-675`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L663-L675) (`structural_poc_dist = 0.50 * |TP0 - Entry|`) truyền vào `be_trigger_roe` của `Tiered Profit Ratchet`. |
| **RNG-B4.4** | **Trailing SL Chặt (`tsl_atr_tight`) & Thu Hẹp Theo Thời Gian (`Decay Tightening`):** Trong Range, nếu giá ngâm lâu không chạm được biên đối diện thì siết dần SL lại. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`risk.rs:479, 707-715`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L479). |

---

### 🔇 Nhóm B5: Nhiễu Vi Cấu Trúc Không Cần Đưa Vào Code Scanner
* **Tường lệnh ảo nhấp nháy (Spoofing Limit Walls) ở biên hộp trên sổ lệnh L2:** Đã được giải quyết gián tiếp nhưng triệt để bằng điều kiện **chờ đóng nến (`close >= VAL`) + `CLV` cao** và đếm số lần chạm lịch sử thực tế (`Touch Clustering >= 2`).

---

## 3. Đánh Giá Thực Trạng Code `range_osc.rs` & Phát Hiện Chồng Chéo Cần Lưu Ý

1. **Mức độ hoàn thiện của `range_osc.rs`:** **Đạt 98% — Là Scanner hoàn thiện và sạch nhất trong 5 Scanners hiện tại** sau chuỗi nâng cấp vừa qua (Hộp cấu trúc phân vị, Khung kinh tế $3.5\times$ phí, Đếm cụm chạm $\ge 2$, Chống nổ Breakout, Đón sóng 2-Bar UTAD/Spring, Chốt lời biên đối diện và khóa BE tại $POC$).
2. **2 Điểm Chồng Chéo / Dư Thừa Liên Quan Đến `RangeOsc` (Ghi nhận để dọn khi chốt hệ thống):**
   * **Cảm biến & Gene DNA mồ côi (`stoch_range`):** Trong [`mod.rs:204-212`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/mod.rs#L204-L212) và `params.rs`, hệ thống vẫn đang tính chỉ báo `stoch_range` và đưa `stoch_range_period` vào DNA để GA tối ưu, nhưng `range_osc.rs` **hoàn toàn không còn đọc biến `stoch_range` nữa**. Việc giữ một gene "chết" trong DNA làm nhiễu quá trình lai ghép của GA.
   * **Biến DNA `be_atr_trigger_range` và `be_buffer_atr_range` trong [`risk.rs:635-638`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L635-L638):** Được tính ra biến `_is_be_triggered` (dòng 687) nhưng không được sử dụng vì dòng 736 đã dùng thẳng `calculate_tiered_profit_floor_roe` theo `structural_poc_roe`.

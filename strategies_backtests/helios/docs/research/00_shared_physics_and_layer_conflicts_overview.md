# Tổng Quan Kiến Trúc Helios V3: Cơ Sở Phân Tích Chung & Phòng Chống Xung Đột Giữa Các Tầng

> **Định vị tài liệu:** Tài liệu chuẩn định hướng cho quá trình tái thiết 3 tầng `Gatekeeper -> MomentumIgnition -> Risk` và mở rộng đa Scanner sau này (đồng bộ với [TODO.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/TODO.md) và [Errors.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/Errors.md)).

---

## 1. Triết Lý Cốt Lõi: Phân Tích Định Lượng Hiện Tại (Không Dự Đoán Tương Lai, Không Loại Trừ Ngược)

1. **Không dự đoán tương lai — Chỉ phân loại trạng thái hiện tại theo thời gian thực:**
   Toàn bộ hệ thống từ `Sensors` đến `Gatekeeper` và `Scanners` chỉ đo lường điều đang diễn ra trên chuỗi dữ liệu quá khứ-đến-hiện tại (giá OHLCV, biên độ, độ nén, độ dốc, tốc độ khớp lệnh/tick volume, spread) để phân loại bối cảnh thị trường và xác suất lợi thế tại nến mới nhất.
2. **Nguyên tắc Bằng Chứng Khẳng Định Độc Lập (Positive Quantitative Proof):**
   * Tuyệt đối **không** dùng logic loại trừ ngược (*"không phải A thì suy ra B"*). Việc giá không thỏa điều kiện của `TrendPullback` không chứng minh nó là `MomentumIgnition` hay `ClimaxReversal` — phần lớn thời gian đó là vùng nhiễu vô định và quyết định đúng là **đứng ngoài (`None`)**.
   * Ngay cả `Gatekeeper` cũng áp dụng vùng đệm `Neutral` ở giữa: `Trending` cần bằng chứng khẳng định đủ thẳng & đủ lực; `RangeBound` cần bằng chứng khẳng định mất xu hướng; vùng giao tranh ở giữa rơi vào `Neutral` (cấm mở mới).
3. **Đồng tồn tại Tín hiệu vs Độc tôn Khớp lệnh (`Arbiter`):**
   * Tại một thời điểm chuyển pha, **2 Scanner trong cùng Regime có thể cùng lúc phát tín hiệu (Proposals)** vì hai hiện tượng định lượng khác nhau có thể giao nhau (ví dụ cuối hộp nén chạm biên trên).
   * Nhưng qua [arbiter/auction.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/auction.rs#L8-L71), hệ thống chỉ chọn **tối đa 1 lệnh duy nhất** (Two-Stage Auction: cùng chiều chọn 1 đại diện mạnh nhất; ngược chiều giằng co trong `conflict_margin` thì triệt tiêu cả hai — *Cash is King*).

---

## 2. Cơ Sở Chung (`Shared Market Physics`) vs Phần Chuyên Biệt Từng Scanner

Vì tất cả Regime và Scanners đều quan sát chung một thực thể (chuỗi nến OHLCV, Bid/Ask Spread, Volume), Helios không tách rời từng indicator riêng lẻ một cách manh mún mà tổ chức thành **2 tầng thước đo rõ ràng**:

| Tầng Kiến Trúc | Thành phần trong Code | Nhiệm vụ & Phạm vi |
| :--- | :--- | :--- |
| **Gốc Chung (Shared Foundation)** | [sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs)<br>[matrix/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/mod.rs) | Đo **4 trục vật lý phi thứ nguyên** dùng chung cho toàn bộ hệ thống để mọi asset (Crypto Tier 1/2/3 hay Forex) đều quy về cùng một hệ đơn vị:<br>1. **Định hướng & Tịnh tiến (`Directional Force`):** EMA vĩ mô liên tục, `|ER|` (Efficiency Ratio), `Slope / ATR_macro`.<br>2. **Thước đo biến động chuẩn hóa (`ATR / NATR`):** Quy đổi mọi khoảng cách giá thành bội số ATR (chống lệch thang giá 0.0001 của Forex vs 2000 của ETH).<br>3. **Độ nén biên độ (`Squeeze Intensity`):** Độ co thắt Bollinger / Keltner chuẩn hóa (`Absorption` cần nén cực đại, `MomentumIgnition` cần vừa bung khỏi nén, `RangeOsc` cần không bị nén chết).<br>4. **An toàn & Dòng tiền (`Chaos / Flatline / LogZ Volume`):** Lọc bão quét râu bất thường, lọc thị trường chết dưới ngưỡng ma sát sàn, và chuẩn hóa volume (tự bỏ qua an toàn khi Forex `0-vol`). |
| **Chuyên Biệt Chiến Thuật (Tactical Layer)** | Từng Scanner trong `src/scanners/` | Trên nền 4 trục gốc chung đó, mỗi Scanner chỉ gắn thêm **1–2 thước đo kích hoạt đúng bản chất hiện tượng của riêng mình**:<br>- `MomentumIgnition`: Kênh phá vỡ `Donchian` nến đóng + thực lực đóng nến `CLV` trên `mom_tf`.<br>- `TrendPullback` *(để dành)*: Độ sâu nhịp hồi về cân bằng xu hướng (`KAMA / EMA`).<br>- `RangeOsc` *(để dành)*: Dao động quá biên trong hộp không nén.<br>- `Absorption` *(để dành)*: Độ nén cực đại & bẫy thanh khoản tại biên.<br>- `ClimaxReversal` *(để dành)*: Giảm tốc sau quá độ cuối sóng. |

> **Lợi ích cốt lõi:** Khi dùng chung gốc vật lý ở Tầng 1–2, các tầng nói cùng một ngôn ngữ. Ví dụ `MomentumIgnition` có thể đo ngay độ giãn so với chính EMA vĩ mô và `ATR_macro` của `Gatekeeper` mà không phải tạo ra một hệ EMA song song tự mâu thuẫn với bộ phân vùng vĩ mô.

---

## 3. Hệ Phân Tích Chung Có Gây Xung Đột Giữa Các Tầng Không? — **CÓ, Nếu Không Khóa Ranh Giới Trách Nhiệm**

Dùng chung cơ sở phân tích là **đúng đắn và tiết kiệm**, nhưng nếu không phân định rạch ròi trách nhiệm giữa các tầng sẽ phát sinh **5 loại xung đột nguy hiểm** (tóm tắt nhanh kèm bằng chứng đã gặp trong Helios):

| Nguy cơ xung đột | Cơ chế gây lỗi | Bằng chứng đã từng gặp trong Helios | Quy tắc Hóa Giải Bắt Buộc |
| :--- | :--- | :--- | :--- |
| **1. Mù / Sai đồng loạt (`Correlated Blindness`)** | Một công thức ở Tầng `Sensors` bị đóng băng hoặc lệch đơn vị -> kéo toàn bộ `Gatekeeper`, `Matrix` và mọi `Scanner` sai theo cùng lúc. | `ERR-GK-02` (EMA/Chop đóng băng 2h–4h), `ERR-MAT-01` (fallback `* 50.0` theo `% giá` làm lệch Forex vs Memecoin). | Tầng `Sensors/Matrix` chỉ xuất các đại lượng **liên tục theo thời gian thực, phi thứ nguyên theo `ATR`**, cấm fallback theo `% giá`. |
| **2. Đếm lặp & Phanh-Ga triệt tiêu (`Double-Counting`)** | Hai tầng đọc chung 1 biến gốc nhưng đặt ngưỡng mâu thuẫn (vd `Gatekeeper` đòi giá bật đủ mạnh mới mở `Trending`, lúc đó `Momentum` dùng `max_ext_atr` cùng EMA lại chê "giãn quá xa" và chặn mất kèo). | Nếu `er_trend_min`/`slope_trend_min` siết chặt cùng lúc với `max_ext_atr` quá hẹp ở đầu sóng -> triệt tiêu lệnh `Trending`. | `Gatekeeper` chỉ phân vùng bối cảnh (`Trending / RangeBound / Neutral / Chaos / Flatline`); `Scanner` chỉ dùng biến vĩ mô làm **phanh biên độ cực đoan**, không lặp lại cổng phân vùng. |
| **3. Trói chung thước đo thời gian (`Timescale Coupling`)** | Dùng chung 1 biến `ATR` cố định (`atr_1h`) cho cả `mom_tf` lẫn `sl_tf` hoặc cho nhiều chiến thuật có vận tốc hoàn toàn khác nhau. | `ERR-RISK-01` & `EXP 11B`: `atr_1h * 1.5` ổn cho Crypto nhưng tạo SL `85 pips` trên `GBPJPY` (`03_gbpjpy_s2_pa1_window.png`), bóp nghẹt `MedMFE` FX còn `0.27R`. | Tách **`macro_tf`**, **`mom_tf`**, **`sl_tf`** làm các gen DNA **độc lập và trực giao** để GA tự khớp nhịp cho từng tài sản. |
| **4. Thiên vị điểm khi đấu thầu (`Apples-to-Oranges`)** | Khi mở nhiều Scanner, scanner có công thức cộng điểm hào phóng đè bẹp scanner khắt khe dù cùng đọc một gốc dữ liệu. | `ERR-ARB-01`: `compute_calibrated_confidence` hiện trả thẳng `raw_score` trong [confidence.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L9-L20). | Khi mở >1 Scanner ở giai đoạn sau, chuẩn hóa mức tự tin theo phần vượt ngưỡng `(raw - s_min) / (1 - s_min)`. |
| **5. Nhiễu dữ liệu không đồng đều (`Volume / 0-vol Bias`)** | Đưa `Volume / Orderflow 1m` vào lõi chung làm tài sản `0-vol` (Forex) và memecoin nhiễu thanh khoản bị lệch trọng số. | `ERR-MOM-03`: ép `40% vol_z` và `orderflow 1m` làm công thức bị đổi tỷ lệ trọng số trên Forex và nhiễu trên `WIF`. | Lõi chung chạy **100% trên OHLC thuần**; volume chỉ được cộng biên thưởng nhẹ (`<= 15%`) và tự bằng `0` khi không có volume. |

---

## 4. Hợp Đồng Ranh Giới Thiết Kế (Checklist Bắt Buộc)

Trước khi chốt bất kỳ thiết kế Scanner hay Risk nào mới:
1. **`Sensors & Matrix`:** Chỉ đo sự thật định lượng chuẩn hóa; **không** chứa ngưỡng vào lệnh hay logic kinh doanh chiến thuật.
2. **`Gatekeeper`:** Chỉ phân vùng vĩ mô (3 vùng giao dịch `Trending / RangeBound / Neutral` + cầu dao `Chaos / Flatline`); **không** can thiệp tín hiệu Long/Short vi mô của Scanner.
3. **`Scanner`:** Dùng thước chung ở mức bối cảnh tối thiểu + trigger đặc thù riêng; tối thiểu điều kiện cần cứng (`return None`), phần bổ trợ đưa vào điểm liên tục.
4. **`Risk`:** Độc lập hoàn toàn khỏi quy tắc tính điểm của Scanner (`sl_timeframe` tách riêng, Trailing SL theo cấu trúc giá/ATR, bảo toàn bất biến kinh tế `2.5x–3x Friction`).

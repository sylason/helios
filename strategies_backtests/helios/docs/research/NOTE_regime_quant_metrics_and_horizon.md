# [RESEARCH NOTE] Thước Đo Định Lượng Thực Tế, Thang Đo Regime & Định Hướng Tầm Nhìn Thời Gian

> **LƯU Ý QUAN TRỌNG — ĐÂY LÀ BẢN GHI CHÉP NGHIÊN CỨU (`NOTE`), KHÔNG PHẢI TÀI LIỆU THIẾT KẾ CHÍNH THỨC (`SPEC / DOCUMENT`).**
> Mục đích của Note này là lưu lại hệ thống thước đo định lượng đang thảo luận, đối chiếu với thực tế các quỹ Quant và ghi nhận các câu hỏi kiến trúc mở trước khi đo đạc dữ liệu thật và bước vào `/helios-ideate`.
> Liên kết: [01_regime_physics_and_research_framework.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/01_regime_physics_and_research_framework.md) | [00_shared_physics_and_layer_conflicts_overview.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/00_shared_physics_and_layer_conflicts_overview.md) | [TODO.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/TODO.md)

---

## 1. Xác nhận: "Noise-to-Signal & 4 Thước Đo Chuẩn Hóa" có dùng ngoài thực tế không?

**Câu trả lời ngắn: CÓ 100%.** Đây không phải thước đo tự chế riêng cho Helios, mà là các đại lượng kinh điển được dùng hàng ngày trong giao dịch định lượng thực tế (CTA Trend-Following, Statistical Arbitrage, Hedge Funds), chỉ khác cách gọi dễ hiểu:

| Tên gọi trong Helios | Tên chuẩn trong Quant thực tế | Nguồn / Thực tế ứng dụng | Có dùng cho Helios V2? |
| :--- | :--- | :--- | :--- |
| **`NATR (%)`** (`ATR / Close`) | `Normalized ATR` / `Volatility Targeting` | Chuẩn hóa kích thước sóng giữa mọi tài sản | **Bắt buộc** (`Flatline` & so phí) |
| **`Noise-to-Signal`** (`1 - ER`) | `Kaufman Efficiency Ratio` (1995) | Đo độ nhiễu đường giá vs bước tiến ròng | **Bắt buộc** (`Signal / Noise`) |
| **`Variance Ratio (VR)`** | `Lo & MacKinlay Variance Ratio` (1988) | Kiểm định quán tính vs hồi quy trung tâm | **Bắt buộc** (`Trend` vs `Range`) |
| **`LinReg Slope / ATR` & `T-Stat`** | `Vol-Adjusted Trend Strength` / $R^2$ | Đo độ dốc & độ tin cậy không trễ pha | **Bắt buộc** (thay `EMA 70h`) |
| **`Aroon / Donchian Age`** | `Channel Breakout / Age Oscillator` | Đo phe nào vừa kiểm soát đỉnh/đáy mới | **Cân nhắc** (đã thắng `EXP 11A`) |
| **`Short / Long ATR Ratio`** | `Volatility Spike / Regime Shift` | Phát hiện bão biến động bất thường | **Bắt buộc** (lọc `Chaos`) |
| **`Hysteresis + Dwell`** | Lấy tinh thần `HMM Persistence` | Giữ ổn định pha, không dùng ML hộp đen | **Bắt buộc** (chống mã vạch) |

### Vì sao phương pháp Tutorial Retail không có cơ sở khoa học?
- **`SMA / EMA Crossover` (`EMA_fast - EMA_slow`):** Trễ pha cố hữu xấp xỉ nửa hiệu số chu kỳ ($\approx (N_{\text{slow}} - N_{\text{fast}})/2$). Dùng `ema_slow = 12..72h` chỉ phản ánh xu hướng nửa ngày đến 1 ngày trước, không phải trạng thái hiện tại.
- **`Bollinger Bands` mặc định coi là `Range`:** Giả định phân phối chuẩn tĩnh ($\mu \pm k\sigma$), gãy hoàn toàn khi giá có đuôi béo (Fat Tails) và hiện tượng bám dải chạy xu hướng (*Band Walking*). `BBands` chỉ đo độ rộng phân tán, không đo cấu trúc xu hướng vs đi ngang.

---

## 2. Bộ Thang Đo Định Lượng Sơ Bộ Cần Lập Trước Khi Thiết Kế Gatekeeper V2

Mọi thước đo đều phải thỏa **3 nguyên tắc bất biến**: (1) **Không đoán tương lai** (chỉ đo chuỗi quá khứ-đến-hiện tại), (2) **Phi thứ nguyên 100%** (không dính giá tuyệt đối USD/pip hay Volume bắt buộc để chạy được cả Forex `0-vol`), (3) **Đo được trên từng tài sản riêng biệt** (`ETH`, `ADA`, `WIF`, `EURUSD`, `GBPUSD`, `GBPJPY`).

### Nhóm A: Thước đo Đặc tính Tài sản & Sinh tồn (Chống lệch thanh khoản / nhiễu)
1. **Biên độ chuẩn hóa (`NATR_macro %`):** `ATR_macro / Close * 100`. Dùng để đối chiếu với **Chi phí ma sát hiệu dụng** (phí 2 chiều + spread + trượt giá ước tính) nhằm phân định `VolatilityFlatline`.
2. **Độ nhiễu đường giá (`Noise-to-Signal = 1 - ER`):** Đo mức độ ziczac nội tại của từng asset (ví dụ `WIF` thường có biên độ `NATR` lớn nhưng độ nhiễu cao hơn `ETH`).
3. **Tỷ số Bão ngắn hạn (`Vol_Ratio` & `Noise_short`):** So sánh biến động ngắn hạn hiện tại (`ATR_short`) với nền ổn định (`ATR_long`) đi kèm độ giật 2 chiều (`1 - ER_short`) để nhận biết `TurbulentChaos`.

### Nhóm B: Thước đo Cấu trúc Thị trường (Tách `Trending` / `RangeBound` / `Neutral`)
*(Cần đo kiểm chứng trên Python để biết dải giá trị thực tế của từng loại tài sản trước khi chọn bộ tối giản cuối cùng)*

| Đại lượng | Dải giá trị toán học | Ý nghĩa vùng `Trending` | Ý nghĩa vùng `RangeBound` | Ý nghĩa vùng `Neutral` |
| :--- | :--- | :--- | :--- | :--- |
| **Độ thẳng quỹ đạo (`ER`)** | `[0.0 .. 1.0]` | Cao (giá tiến thẳng 1 mạch) | Thấp (đi tới rồi giật lùi) | Trung gian / lưỡng lự |
| **Quán tính phương sai (`VR`)** | `(0.0 .. +∞)` | `VR > 1` (bước sau nối bước trước) | `VR < 1` (đàn hồi quanh trung tâm) | `VR ≈ 1` (bước đi ngẫu nhiên) |
| **Độ dốc chuẩn hóa (`Slope / ATR`)** | `(-∞ .. +∞)` | Lớn và đồng nhất về 1 phía | Xấp xỉ `0` (trục ngang phẳng) | Đổi dấu hoặc yếu dần |
| **Độ tin cậy đường thẳng (`R²` / `T-Stat`)** | `R² ∈ [0..1]` | `R²` cao (giá bám sát trục dốc) | `R²` thấp (dao động quanh trục) | Mới gãy xu hướng cũ |
| **Tuổi đỉnh/đáy (`Aroon` / `Donchian Pos`)** | `[-100 .. +100]` | 1 phía tươi mới, phía kia cũ | Cả 2 cùng cũ hoặc đảo đều | Phá vỡ chưa xác nhận |

### Nhóm C: Thước đo Sức khỏe Phân loại (Tiêu chí chấm Gatekeeper trên biểu đồ)
1. **Không trễ đảo chiều (`Zero Phase Inversion`):** Khi giá tạo đáy bật lên sóng mới hoặc tạo đỉnh sập xuống, không còn gán nhãn ngược chiều kiểu `WIF` trong `run_232044`.
2. **Độ bền pha (`Anti-Barcode`):** Thời gian trung vị mỗi pha vĩ mô phải tương xứng tầm nhìn (tránh chớp 10–35 phút và nhảy 250–600 lần trong 13 ngày).
3. **Tỷ lệ `Neutral` hợp lý (`~15%–30%`):** `Neutral` là vùng giao mùa thực sự, không để trở thành "thùng rác" nuốt 53%–69% thời gian.

---

## 3. Câu Hỏi Kiến Trúc Đang Mở (Cần Thảo Luận & Định Hướng)

### Câu hỏi 1: Gatekeeper có dùng chung 1 `macro_tf` cho tất cả thước đo của nó không?
- **Nhóm Cấu trúc (`Trending / RangeBound / Neutral / Flatline`):** **Cần khóa chung 1 `macro_tf` VÀ cùng bề rộng cửa sổ quy đổi** (ví dụ cùng nhìn trên 1 cửa sổ `H_macro` thống nhất cho cả `ER`, `Slope`, `VR`, `Aroon`). Tuyệt đối tránh lỗi `ERR-GK-08` (`ER` nhìn `1 * macro_tf` = `1h`, còn `EMA` nhìn `12..72h`).
- **Nhóm Bão vi mô/chiến thuật (`TurbulentChaos`):** Theo bản chất là tỷ lệ **Ngắn hạn / Nền dài hạn**, nên không dùng 1 chu kỳ đơn mà phải đo sự phóng đại đột ngột so với nền, đồng thời cần khống chế nhịp lọc để không chớp tắt 1–5 phút phá nát biểu đồ regime.

### Câu hỏi 2: Gatekeeper (Vĩ mô) và Scanner (Vi mô) có dùng chung Indicator không?
Định hướng theo [00_shared_physics_and_layer_conflicts_overview.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/00_shared_physics_and_layer_conflicts_overview.md):
- **Nên chia sẻ ở mức "Tọa độ Bối cảnh" (`Shared Sensors`):** Scanner cần tham chiếu trục cân bằng vĩ mô & `ATR_macro` từ tầng cảm biến chung để phòng thủ (ví dụ `MomentumIgnition` hiện tại đọc `slope_norm` làm chốt chống bắt dao rơi `max_adverse_slope` và đọc `EMA_macro` làm phanh giãn `max_breakout_extension_atr`; `TrendPullback` sau này cần biết giá có hồi về gần cân bằng vĩ mô chưa).
- **Không dùng lặp cổng phân loại:** Scanner **không** kiểm tra lại điều kiện `Trending` hay `RangeBound` của Gatekeeper bằng ngưỡng khắt khe hơn (tránh xung đột Phanh–Ga).
- **Độc quyền ở "Cò súng Vi mô":** Mỗi Scanner dùng bộ chỉ báo riêng trên `mom_tf` (`Donchian`, `Squeeze`, `CLV_mom`, `KAMA`, `Oscillator`...) mà Gatekeeper không can thiệp.
- **Câu hỏi cần kiểm chứng thêm sau Bước 5.1:** Nếu Gatekeeper V2 bỏ `EMA slow/fast` (`12..72h`) để chuyển sang `LinReg Slope` hoặc `Aroon/VR`, thì chốt chống bắt dao rơi và phanh giãn của `MomentumIgnition` ở Chặng C sẽ bám theo tọa độ vĩ mô nào để hai tầng vẫn đồng bộ ngôn ngữ?

---

## 4. Kết Luận Sau Đo Đạc Thực Nghiệm (`EXP 13A` + `EXP 13B` Trên 6 Tài Sản Thật)

Dữ liệu kiểm chứng từ [exp_13a_regime_metrics_eda.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_13a_regime_metrics_eda.py) & [exp_13b_missing_metrics_and_synthesis.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_13b_missing_metrics_and_synthesis.py) (`ETH_75D`, `ADA_75D`, `WIF_75D`, `EURUSD_MT5`, `GBPUSD_MT5`, `GBPJPY_MT5`):

### A. Bộ 4 Trụ Cột Tinh Gọn (NÊN GIỮ — Độc lập nhau, công bằng mọi asset)
1. **`NATR / Ma sát sàn`** *(Phụ trách `Flatline`)*: Quy chuẩn biên độ về bội số phí+spread (`3.4..26x`), tương quan `r ≈ 0` với các thước khác.
2. **`Chaos Block 15m`** *(Phụ trách `TurbulentChaos`)*: Chuyển từ nến `1m` (bị mù `0.01–0.02` trên Forex) sang khối `15m` giúp cả 6 asset hoạt động đồng đều (`p95 = 0.39..0.49`).
3. **`Rolling Choppiness (14 × macro_tf)`** *(Phụ trách đo Hộp đi ngang trực tiếp)*: Bản interleaved liên tục triệt tiêu lỗi đóng băng 2h cũ, đường chạy mượt (không răng cưa), trung vị cực đều trên cả 6 tài sản (`47.5 .. 50.6`).
4. **`ER vĩ mô` + `ER ngắn (H/4)` (+ `LinReg Slope` hoặc `Aroon` làm trục hướng & `Hysteresis`):** Đo độ nhiễu `Noise-to-Signal = 1 - ER`, loại bỏ `EMA 24h` trễ pha (`ER_3.5h` bám sóng `2h` đạt `r = 0.728..0.743` vs `Old_EMA = 0.062..0.099`), và `ER_DongThuan` dập tắt "Bóng ma quá khứ 14h" khi giá vừa ngừng sóng để đi ngang.

### B. Các Thước Đo BỎ / THU GỌN (Chống Over-Engineer & Trùng Lặp)
- **Bỏ `Old EMA Crossover (12..72h)`:** Trễ 15–20h ở đảo chiều (`GBPJPY`) và ngược pha kéo dài (`WIF`).
- **Bỏ `BoxCao / ATR`:** Trùng **`r = -0.91`** với `Rolling Choppiness`.
- **Bỏ `BB/KC Squeeze Macro` khỏi Gatekeeper:** Trùng **`r = +0.84`** với `Rolling Choppiness` nhưng gợn răng cưa hơn; giữ `Squeeze` ở đúng Tầng B (`MomentumIgnition` / `Absorption`).
- **Không dùng cả `|Slope/ATR|` lẫn `R²` cùng lúc:** Trùng nhau **`r = 0.865`**.
- **Không ép `VR_unc >= 1.2` làm cổng cứng cho `Trending`:** Bỏ sót sóng tăng êm (`GBPJPY 210 pips` có `VR ~ 1.0`) và dễ lọc nhầm cú pump quá nóng (`Win 4h tiếp = 40.4%`). Chỉ cân nhắc `VR < 1` ở mức kiểm tra bổ trợ nếu cần khi sang `/helios-ideate`.

### Bước Tiếp Theo (`Bước 5.2`):
Dùng bộ 4 trụ cột tinh gọn ở trên bước vào `/helios-ideate` -> `/helios-debate` để dựng 3–4 kiến trúc Gatekeeper V2 cụ thể và thi đấu trong `EXP 13C`.

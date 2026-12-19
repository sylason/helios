# Bản Chất Market Regime, Thước Đo Vạn Năng & Mô Hình Research Chuẩn (Helios V3)

> **Mục đích tài liệu:** Khóa chặt nền tảng nhận thức toán học – tài chính (First-Principles) trước khi thiết kế lại **Tầng A (`Gatekeeper V2`)** và làm kim chỉ nam cho mọi thí nghiệm trong `research_py/` lẫn triển khai Rust.
> **Liên kết sổ theo dõi:** [TODO.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/TODO.md) | [Errors.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/Errors.md) | [00_shared_physics_and_layer_conflicts_overview.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/00_shared_physics_and_layer_conflicts_overview.md)

---

## 1. Tại sao Tutorial Retail (`SMA Crossover` & `BBands`) mang tính cảm tính, thiếu khoa học?

1. **`SMA / EMA Crossover` (`EMA_fast - EMA_slow`) làm phân loại Regime:**
   - Bộ lọc trung bình trượt có **độ trễ cấu trúc lớn** ($\approx \frac{N_{\text{slow}} - N_{\text{fast}}}{2}$). Khi dùng `ema_slow = 20h..70h`, nó không trả lời câu hỏi *"thị trường đang ở trạng thái nào?"*, mà trả lời câu hỏi *"12–36 tiếng trước giá đang nghiêng về đâu?"*.
   - **Hậu quả thực tế đã chứng kiến trong `run_232044` (`WIFUSDT`):** Khi `WIF` tạo đáy và bật tăng `+25%` (`0.106 -> 0.1325`), `EMA` chậm vẫn nằm trên `EMA` nhanh -> Gatekeeper báo **Đỏ (`BEAR`)** và xả lệnh Short cháy tài khoản. Khi giá tạo đỉnh và rơi xuống, `EMA` mới vừa cắt lên -> báo **Xanh (`BULL`)** đúng lúc giá sập.
2. **`Bollinger Bands` mặc định coi thị trường là `Range`:**
   - `BBands` giả định lợi nhuận tuân theo phân phối chuẩn quanh trung bình tĩnh ($\mu \pm k\sigma$). Nhưng thị trường tài chính có **đuôi béo (Fat Tails)** và **xu hướng tự củng cố ("Band Walking")** — giá có thể bám sát mép trên `BBands` đi lên hàng chục cây nến. `BBands` chỉ đo **độ phân tán**, không đo **cấu trúc xu hướng vs hồi quy**.

---

## 2. Noise-to-Signal & 4 Thước Đo Vạn Năng Cho Mọi Tài Sản (Universal Asset Metrics)

**Volume & Thanh khoản** giống như *độ rộng mặt đường* (ít bị kẹt hay trượt giá), còn **Noise-to-Signal** là *độ xóc ổ gà của mặt đường* từ điểm A tới điểm B. Để so sánh công bằng giữa `ETH` (êm), `WIF` (giật mạnh), và `EURUSD / GBPJPY` (Forex `0-volume`, có gap 48h cuối tuần), bắt buộc dùng **các đại lượng phi thứ nguyên từ giá OHLC thuần**:

| Đại lượng | Định nghĩa bản chất | Ý nghĩa định lượng |
| :--- | :--- | :--- |
| **`NATR (%)`** (`ATR / Close`) | Biên độ trung bình của 1 nến tính theo `%` giá | Chuẩn hóa mọi tài sản về cùng thang `%` để kiểm tra biên độ có đủ bù phí + spread không. |
| **`Efficiency Ratio (ER)`** (`\|ΔP\| / Σ\|ΔP_step\|`) | Tỷ lệ quãng đường tiến ròng trên tổng quãng đường ziczac (`0 -> 1`) | Thước đo trực tiếp **`Signal / (Signal + Noise)`**. Gần `1` = chạy mượt 1 mạch; gần `0` = giật 2 chiều tại chỗ. *(Bước `step` phải đủ thưa để lọc nhiễu `1m`.)* |
| **`Variance Ratio (VR)`** (`Var(r_L) / (q * Var(r_S))`) | So phương sai lợi nhuận khung lớn với `q` lần phương sai khung nhỏ | Kiểm định giả thuyết bước đi ngẫu nhiên (Lo & MacKinlay 1988): **`VR > 1`** = quán tính xu hướng; **`VR < 1`** = đàn hồi hồi quy (`RangeBound`); **`VR ≈ 1`** = nhiễu ngẫu nhiên. |
| **`LinReg Slope / ATR` & `T-Stat`** | Vận tốc xu hướng hồi quy tuyến tính chuẩn hóa theo `ATR` & sai số chuẩn | Đo độ dốc & độ tin cậy thống kê ngay trên cửa sổ hiện tại, **không trễ pha kiểu EMA crossover**. |

---

## 3. Bản Chất Đầy Đủ Của 6 Market Regime (Giữ Nguyên 6 Tên)

Không đẻ thêm tên trạng thái thừa (`WeakTrend`, `BreakoutRegime`...) vì 6 trạng thái đã phủ kín 100% thị trường và khớp 1:1 với 5 Scanners:

### Nhóm 1: Cầu Dao Sinh Tồn (Cấm mở vị thế mới)
1. **`DataAnomaly`:** Dữ liệu lỗi (`NaN`, `Inf`, `High < Low`, giá `<= 0`, đang warmup). Fail-closed tuyệt đối.
2. **`VolatilityFlatline`:** Biên độ vĩ mô `NATR_macro (%)` nhỏ hơn sàn chi phí giao dịch hiệu dụng (`Effective Friction × Mult`). Giao dịch lúc này chắc chắn lỗ phí.
3. **`TurbulentChaos`:** Sóng bão giật râu 2 chiều điên loạn — biến động ngắn hạn vọt gấp nhiều lần nền (`ATR_short / ATR_long`) **kèm** hiệu suất hướng thấp (`1 - ER_short` cao). *(Cần phân định lại tầm nhìn thời gian ở Tầng A để không chớp tắt vô nghĩa ở `1m`.)*

### Nhóm 2: Phân Loại Cấu Trúc Vĩ Mô (Điều phối đúng Scanner)
4. **`Trending` (`Bullish` / `Bearish`):**
   - *Bản chất:* Mất cân bằng cung–cầu có tổ chức qua nhiều nhịp; giá tịnh tiến rõ rệt về 1 phía, đỉnh/đáy dịch dần theo hướng sóng, lực đẩy áp đảo lực giật lùi.
   - *Phục vụ:* `TrendPullback`, `MomentumIgnition`.
   - *Định lượng đúng:* Phải đồng thời thỏa **Độ thẳng quỹ đạo** (`ER` bước thưa / $R^2$ / `VR > 1`) + **Vận tốc & Độ dốc hiện hành** (`LinReg Slope` / `Aroon` / cấu trúc không trễ 70h) + **Biên độ dịch chuyển có ý nghĩa** so với `ATR_macro`.
5. **`RangeBound`:**
   - *Bản chất:* Cung–cầu cân bằng tương đối trong hộp giới hạn (có trần & sàn). Giá dao động đàn hồi quanh vùng giá trị trung tâm — khác hẳn một cú đâm thẳng xuống rồi giật ngược chữ V.
   - *Phục vụ:* `RangeOscillator`, `AbsorptionScout`, `MomentumIgnition` (khi xả nén phá hộp).
   - *Định lượng đúng:* Độ dốc ròng & `|ER|` thấp **kèm** tính dao động hồi quy / chứa trong biên hộp ổn định (`VR < 1` / cấu trúc đỉnh-đáy không phá vỡ / biên hộp đủ bù phí để tách khỏi `Flatline`).
6. **`Neutral`:**
   - *Bản chất:* Vùng chuyển pha / giao mùa thực sự (xu hướng cũ vừa gãy, hộp mới chưa thành hình hoặc lực 2 phe lưỡng lự ở biên giới). Bot đứng ngoài chờ.
   - *Mục tiêu tỷ trọng:* Chỉ chiếm **~15%–30%** thị trường (tuyệt đối không để biến thành "thùng rác" chiếm `53%–69%` do lỗi lệch thước đo như `run_232044`).

---

## 4. 6 Nguyên Tắc Bất Biến Khi Thiết Kế Gatekeeper V2

1. **Cùng Tầm Nhìn Thời Gian (Coherent Horizon):** Mọi trục đo `Trending / RangeBound / Neutral` phải đứng trên cùng 1 cửa sổ vĩ mô, bước lấy mẫu đủ thưa để miễn nhiễu `1m`.
2. **Nowcasting Không Trễ Pha (Zero Lagging-EMA-Crossover):** Đo `Bull / Bear` bằng vận tốc/cấu trúc hiện hành trong cửa sổ, không chờ 2 EMA chậm `40–70h` cắt nhau.
3. **Phân Biệt `Range Thật` vs `Đảo Chiều Chữ V / Giao Thời Neutral`:** Chống cả under-engineer (`ER thấp -> mặc định là Range`) và over-engineer (`cổng AND chồng chéo nuốt 69% vào Neutral`).
4. **Định Vị Đúng `TurbulentChaos`:** Chặn bão thực chất ở cấp chiến thuật/vĩ mô, không chớp tắt cắt nát nền regime.
5. **Bất Biến Đa Thị Trường & Kẹp Gap 48h:** 100% phi thứ nguyên, không phụ thuộc Volume bắt buộc, kẹp gap cuối tuần Forex sạch ở tầng cảm biến.
6. **Gọn & Trực Giao Cho GA (`Compact DNA`):** Không hardcode ngưỡng fit 1 tài sản, chỉ dùng **5–7 gen trực giao** đủ để GA co giãn mượt giữa `ETH`, `WIF` và Forex.

---

## 5. Mô Hình Research 5 Bước & Lộ Trình A-B-C-D

```text
[1. Chốt KPI Độc Lập (Oracle Vật Lý)] -> KHÔNG dùng PnL Momentum để chấm Gatekeeper
        │
[2. Ideate & Debate (/helios-ideate -> /helios-debate)] -> 3-4 phương án tối giản
        │
[3. Giả Lập Đa DNA (/helios-lab: 48-64 LHS DNA x 6-8 Assets)] -> Quét Plateau + Lát cắt 232044 + Forex
        │
[4. Soi Đồ Thị X-Quang 15m/1h] -> Tô đủ 6 màu + Chỉ báo đè lên nến (Mắt thường xác nhận)
        │
[5. Cổng Vào Rust (/helios-solve -> /helios-audit -> /plan -> Suite A/B)]
```

- **Chặng A (Hiện tại):** Tái thiết độc lập `Gatekeeper V2` (`TODO` Bước 5.1 -> 5.3).
- **Chặng B:** Đưa `Gatekeeper V2` + sửa `visual_report.rs` tô màu `NEUTRAL` vào Rust, chạy đối chứng *Ceteris Paribus* với `run_232044`.
- **Chặng C:** Khi Tầng A đã sạch, mới đủ cơ sở thực nghiệm để quay lại kiểm toán & sửa `Momentum`, `ERR-RISK-03` (`StormFloor > Ceiling`, `HardSL / TSL` trên `WIF`) và `ERR-OPT-01` (GA kẹt DNA).
- **Chặng D:** Mở tiếp `TrendPullback` / `RangeOscillator` và bật full `3 Crypto + 3 Forex` (`EURUSD, GBPUSD, GBPJPY`).

---
name: helios-lab
description: "Phòng Thí Nghiệm Thực Nghiệm Khoa Học 2 Tốc Độ (Python Quick Probe & Confirming Trial): Kiểm định Strong Inference song song, Suy luận ngược (Ablation/Placebo/Inversion), Kiểm tra bình nguyên DNA & Đa thị trường (Crypto + Forex 0-vol/Gap 48h), tuân thủ 100% chuẩn helios-review & GEMINI.md trước khi vào code Rust."
category: verification
tools: [read_file, write_file, edit_file, run_command, ask_question]
---

# Helios Lab Protocol (Phòng Thí Nghiệm Thực Nghiệm Khoa Học Helios)

Kỹ năng này được kích hoạt khi người dùng gõ `/lab` hoặc `/helios-lab` để kiểm chứng giả thuyết/phương án bằng dữ liệu thực tế với Python trước khi đầu tư thời gian thiết kế và viết code Rust.

**Mục tiêu cốt lõi:** Giữ nguyên **tốc độ phản hồi cực nhanh** của thử nghiệm Python, nhưng loại bỏ hoàn toàn bẫy *tối ưu mò (overfitting)*, *vá cục bộ*, *chọn đỉnh nhọn để hardcode*, và *ngộ nhận dữ liệu 1 asset (`ETHUSDT`)*.

---

## NGUYÊN TẮC BẤT DI BẤT DỊCH

1. **Không Đẩy Kết Quả Probe Vào Code Rust:** Chia rõ **2 tốc độ**:
   - **`Quick Probe` (Thăm dò nhanh, 1–2 phút):** Dùng để soi EDA/Clustering, thử trực giác mới, kiểm tra nhanh xem giả thuyết có chết ngay không. Kết quả chỉ dùng để *định hướng nghiên cứu tiếp*, **CẤM dùng để chốt sửa code Rust**.
   - **`Confirming Trial` (Thực nghiệm Xác nhận):** Bắt buộc trước khi qua `/helios-debate` và `/plan`. Phải chạy đủ **Strong Inference + Falsification + Walk-Forward Splits + Plateau + Crypto/Forex Check**.
2. **Đo Đúng Tầng (Layer-Pure Oracle):**
   - **Cấm lấy tổng PnL của một bot giả lập sơ sài để chấm mọi tầng** (dễ che lấp lỗi đầu nguồn).
   - *Tầng A (Gatekeeper):* Đo khả năng tách biệt thực tế giữa `Trending` vs `RangeBound` vs `Neutral/Dead` (Autocorrelation, Variance Ratio, Directional Efficiency, độ sạch phân cụm EDA không look-ahead).
   - *Tầng B (Scanner):* Đo chất lượng điểm vào thuần túy (`MFE / MAE` theo trục thời gian thực $\Delta t$, Hit-First vs Stop-First trước khi qua Trailing).
   - *Tầng C (Risk):* Khóa cố định 1 tập tín hiệu vào chuẩn để đo thuần khả năng cắt lỗ đuôi (*Tail-Loss*) và giữ lãi (*Profit Capture*).
   - Chỉ ghép thử `A + B + C` trong bước *Integration Sanity Check* sau khi từng tầng đã đạt chuẩn.
3. **Cấm Chọn Số Đỉnh Nhọn Đem Hardcode (`GEMINI.md` Mục 6.2 & `helios-review`):**
   - Python **TUYỆT ĐỐI KHÔNG** dùng để tìm "con số vàng" (`period = 16`, `chop = 54`, `weights = [0.25, 0.35, 0.40]`) rồi đem hardcode hoặc bóp hẹp dải DNA trong Rust!
   - Python chỉ chứng minh **bình nguyên (`Plateau`)**: trên toàn dải DNA rộng dự kiến, công thức mới có ổn định và thắng $H_0$ ở phần lớn dải không gian hay không.
4. **Chống Nhìn Trộm Tương Lai & Sai Khác Sim-to-Rust (`Look-ahead` & `Parity`):**
   - Mọi tính toán trong Python phải chạy nhân quả 100% (*Rolling Horizon* từ quá khứ đến nến `i`, cấm `center=True`, cấm chuẩn hóa Z-score/Clustering toàn cục từ ngày 1 tới ngày 75).

---

## QUY TRÌNH THỰC NGHIỆM 5 BƯỚC (BƯỚC 0 ➔ BƯỚC 4)

### Bước 0: Cổng Bản Đồ Toàn Project & Hợp Đồng Xuyên Tầng (Chống Vá Cục Bộ)
Trước khi viết 1 dòng Python nào, đọc báo cáo **`/helios-review` mới nhất** (hoặc giả thuyết từ `/helios-ideate`) và khóa **4 dòng Hợp đồng**:
1. **Vị trí trên chuỗi `ferro_trade -> helios -> bot_engine`:** Thí nghiệm thuộc tầng nào?
2. **Tác động sang tính năng anh em:** Kết quả có làm đổi đầu vào/hành vi của 4 scanner còn lại, `eligibility.rs`, `Risk/Trailing`, `Prospector Fitness`, `Forex`, hay `Nuke` không?
3. **Ngõ cụt hay Tinh chỉnh:** Nếu đang thử trên một thiết kế bị nghi ngõ cụt, kiểm tra thẳng có cần dừng lại quay về `/helios-ideate` đập làm lại từ gốc không.
4. **Quy ước dữ liệu đầu vào:** Xác nhận sẽ kiểm chứng trên bộ dữ liệu đa thị trường nào (`Crypto` + `Forex`).

### Bước 1: Đăng Ký Trước Thí Nghiệm (*Pre-Registration* — Khóa Chống Tự Lừa)
Ghi rõ ra chat (và đầu file script) **TRƯỚC KHI CHẠY**:
- **Thí nghiệm chạy ở chế độ nào?** `Quick Probe` hay `Confirming Trial`?
- **Các đối thủ thi đấu (*Strong Inference*):**
  - `$H_0$` *(Baseline hiện hành hoặc Không lọc)*
  - `$H_{rand}$` *(Placebo / Tín hiệu ngẫu nhiên)*
  - `$H_1, H_2, ...$` *(Các giả thuyết ứng viên khác bản chất từ `/helios-ideate`)*
- **Tiêu chí Bác bỏ (*Kill Criteria*):** Điều kiện định lượng nào khiến ta thẳng tay loại bỏ giả thuyết mà không bào chữa.

### Bước 2: Xây Dựng & Chạy Thí Nghiệm Đúng Chuẩn `research_py/`
- **Tổ chức file sạch (chống rác 40 script trùng lặp):**
  - Tận dụng và chuẩn hóa hàm dùng chung trong `research_py/core/` (bám sát ngữ nghĩa Rolling Horizon, không `ffill`, không `.sqrt()`, mô phỏng đúng phí/spread/tick và gap cuối tuần Forex).
  - Đặt script mới gọn gàng trong `research_py/experiments/` theo mã thí nghiệm rõ ràng (ví dụ: `exp_01_gatekeeper_3regime.py`).
- **Với `Confirming Trial`, bắt buộc chia thời gian tuần tự (*Chronological Walk-Forward Splits*):** Kiểm tra ổn định qua nhiều cửa sổ thời gian liên tiếp, tuyệt đối không gom cả 75 ngày thành 1 con số trung bình rồi tin tưởng.

### Bước 3: Bắt Buộc Suy Luận Ngược & Phá Hủy (*Falsification-First* — Dành Cho `Confirming Trial`)
Mọi giả thuyết thắng ở Bước 2 đều phải sống sót qua **4 bài test phá hủy**:
1. **Ablation (Tháo từng linh kiện):** Tắt lần lượt từng điều kiện/cảm biến. Thành phần nào tắt đi mà kết quả **không giảm (hoặc tốt hơn)** → **Xóa bỏ vĩnh viễn** để giữ KISS.
2. **Placebo / Inversion (Đảo ngược & Ngẫu nhiên):** Thử đảo ngược logic hoặc trộn ngẫu nhiên thời điểm / dịch trễ 1–2 bước; tính khoảng tin cậy (*Bootstrap 95% CI*). Nếu thắng $H_{rand}$ mờ nhạt hoặc đảo ngược cũng ăn → **Giả thuyết giả, BÁC BỎ**.
3. **Plateau Check (Kiểm tra Bình Nguyên DNA):** Quét trên toàn dải rộng dự kiến (VD: 10–25 điểm mỗi chiều quan trọng). Nếu chỉ sáng ở 1–2 chấm hẹp → **OVERFIT — BÁC BỎ**.
4. **Adversarial & Multi-Market Stress:**
   - Test đồng thời trên **Crypto đa thanh khoản** (dày / trung / mỏng, coin giá siêu nhỏ, spike volume) **VÀ** **Forex** (`0-volume`, thiếu `TakerBuyVolume`, spread thực tế, **gap nghỉ 48h cuối tuần**). *(Nếu thiếu data FX trong cache thì ghi chú rõ khoảng trống kiểm chứng FX chứ không tuyên bố "đã Universal 100%"!).*
   - Stress-test kịch bản cực đoan: đi ngang biên hẹp, bão Flash Crash, tăng chi phí/spread `3x`.

### Bước 4: Cổng Kiểm Chéo `helios-review` & Ghi Sổ Tri Thức (`docs/research/`)
Trước khi kết luận ĐẠT, rà soát thẳng 5 câu hỏi Sim-to-Rust (vi phạm bất kỳ mục nào → **AUTO-FAIL THÍ NGHIỆM**, cấm đưa sang Rust):
- [ ] Công thức có chạy được **`O(1)` nhân quả trên `Rolling Horizon`** (0 `ffill`, 0 `.sqrt()`, 0 look-ahead) trong `ferro_trade`/`helios`?
- [ ] Có **đếm nến** hay quy đổi `*_hours` gãy trên Forex cuối tuần không?
- [ ] Có ẩn chứa **hardcode ngoài Bất biến kinh tế** hoặc **bóp hẹp dải DNA** không?
- [ ] Có **công bằng giữa Crypto và Forex `0-vol`** không?
- [ ] Có **chồng chéo trách nhiệm hoặc tạo Phanh-Ga** với tầng/scanner khác không?

**Lưu sổ tri thức (`strategies_backtests/helios/docs/research/`):**
- Ghi ngắn gọn kết quả vào nhật ký nghiên cứu (theo tuần hoặc theo chặng): **cả giả thuyết PASS lẫn giả thuyết BỊ BÁC BỎ** (nêu rõ lý do gãy) để tránh thử lặp lại đường cụt cũ.

---

🛑 **Tiếp theo:**
- Nếu kết quả **BỊ BÁC BỎ / PHÁT HIỆN NGÕ CỤT** ➔ Quay lại `/helios-ideate` (hoặc sửa giả thuyết cho vòng `/helios-lab` mới).
- Nếu **`Confirming Trial` PASS toàn diện** ➔ Gõ `/helios-debate` (phản biện kiến trúc xuyên tầng) ➔ `/helios-solve` (thiết kế code Rust) ➔ `/helios-audit` (16 chốt chặn) ➔ `/plan`.

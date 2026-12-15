---
name: helios-debate
description: "Biện luận & Chất vấn Phản Biện Toàn Diện (Socratic, Red-Team & First-Principles): Tấn công không thiên kiến vào phương án đề xuất trên toàn bộ Data Lineage, kiểm định Universal đa tài sản/thanh khoản/regime/scanner, chống giòn, chống vá víu/chồng chéo/hardcode/overfit log; nếu lộ lỗi tự động brainstorm phương án mới hoặc thiết kế lại từ gốc."
category: architecture
tools: [read_file, run_command]
---

# Helios Debate & Red-Team Challenge Protocol (Chất Vấn Phản Biện Toàn Diện)

Kỹ năng này được kích hoạt khi người dùng gõ `/debate`, `/helios-debate`, hoặc `/challenge` để mổ xẻ một ý tưởng hoặc **chất vấn khắc nghiệt một phương án vừa đề xuất** (kể cả phương án do chính AI vừa viết) trước khi đưa sang `/helios-audit` và `/plan`.

## NGUYÊN TẮC PHẢN BIỆN BẤT DI BẤT DỊCH
1. **Khách Quan Tuyệt Đối & Chống Thiên Kiến / Nịnh Bợ (Anti-Sycophancy & Anti-Confirmation-Bias):**
   - Tuyệt đối không khen ngợi sáo rỗng, không bảo vệ phương án cũ của chính mình, và cũng không bác bỏ mù quáng khi không có bằng chứng.
   - Mọi khẳng định (đạt hay lỗi) bắt buộc phải có **dẫn chứng mã nguồn thật (Data Lineage)**, **chứng minh toán học**, hoặc **kịch bản biên cụ thể**.
2. **Market-Physics First & Chống Bám Log Test (Anti-Log-Overfitting):**
   - Mọi thiết kế phải xuất phát từ **bản chất thực tế của thị trường, cấu trúc vi mô sàn, hành vi từng regime và từng scanner ngoài đời thực**.
   - Log backtest/walk-forward chỉ đóng vai trò **đèn pin phát hiện lỗi cơ chế**. Tuyệt đối cấm chế công thức hoặc chỉnh tham số chỉ để chiều theo một vài lệnh mẫu đơn lẻ trong 1 file log test!
3. **Review Toàn Diện Chuỗi Liên Quan (Zero Siloed Context):**
   - Bắt buộc đọc đầy đủ các file liên quan xuyên suốt luồng dữ liệu (`Sensors` ➔ `Matrix` ➔ `Gatekeeper` ➔ các `Scanners` cùng regime trong `eligibility.rs` ➔ `Arbiter` ➔ `Risk` ➔ `Config/DNA` ➔ `Bot Engine` nếu ảnh hưởng) để kiểm tra bán kính tác động ngang và dọc trước khi kết luận.

---

## QUY TRÌNH CHẤT VẤN 5 BƯỚC (BƯỚC 0 -> BƯỚC 4)

### Bước 0: Truy Nguồn Gốc Xuyên Tầng Toàn Project (Cross-Layer Root-Cause Gate — BẮT BUỘC TRƯỚC BƯỚC 1)
Trước khi đi vào chi tiết phương án mục tiêu, BẮT BUỘC lùi lại nhìn toàn project và trả lời thẳng **3 câu hỏi chống vòng xoáy vá cục bộ**:
1. **Bản chất vấn đề thực sự nằm ở đâu?** Hiện tượng/lỗi đang bàn là do chính module này sinh ra, hay đang bị lây nhiễm/cung cấp đầu vào méo từ tầng trước/tầng sau (VD: `1R` ở `Risk` bị phình do `Gatekeeper` trễ pha + `Momentum` chọn khung `BB` ngẫu nhiên)?
2. **Góc nhìn project toàn diện & liên kết feature:** Đặt phương án cạnh toàn bộ các feature khác (`Gatekeeper`, 5 `Scanners`, `Arbiter`, `Risk`, `GA/WFE`, `Bot Engine`/`Live`/`Paper`/`Nuke`), thiết kế có **liên kết trơn tru không chồng chéo, không chắp vá logic**, giải quyết **đúng đủ trọng tâm business logic**, và giữ cân bằng **không over-engineer / không under-engineer** chưa?
3. **Ta có nên thiết kế lại từ gốc không?** Hay đang cố vá thêm điều kiện trên một giả định/cấu trúc ban đầu đã sai bản chất? Nếu cần thiết kế lại cấu trúc phân quyền xuyên tầng, phải chốt kiến trúc tổng thể trước khi sửa chi tiết từng module.

### Bước 1: Kiểm Định 10 Chốt Phản Biện Khắc Nghiệt Trên Phương Án Mục Tiêu
Đặt phương án đang xét lên bàn mổ và trả lời sòng phẳng từng câu hỏi (ghi rõ **ĐẠT / LỖI / ĐIỂM MÙ** kèm bằng chứng):

1. **Chính xác & Đúng đủ trọng tâm:** Có giải quyết tận gốc bản chất thị trường và vấn đề cốt lõi của module/scanner không, hay đang giải sai bài toán?
2. **KISS, Hiệu quả & Tối ưu:** Thiết kế có gọn sạch (`O(1)` tại `next()`, `Pure init() Sensors`), không rườm rà, không sinh tính toán hoặc trạng thái thừa không?
3. **Cân bằng kỹ nghệ (Không Over-engineer / Không Under-engineer):** Có đẻ thêm tầng/cảm biến/gen thừa không? Hay ngược lại đang quá sơ sài, bỏ sót cơ chế bảo vệ cốt yếu?
4. **Không siết chặt & Không "giòn" (Anti-Fragility):** Có lạm dụng ngưỡng cắt cứng (`Hard Veto`) gây vách đá nhị phân, phải chống nạng bằng dải tham số để bù công thức sai thang đo, hay dễ vỡ khi thị trường đổi pha OOS không?
5. **Universal đa tài sản / sàn / regime / scanner & đa thanh khoản/volume:** Stress-test bắt buộc trên toàn phổ:
   - *Thanh khoản dày* (`BTC/ETH` Futures) vs *Altcoin trung bình* vs *Coin mỏng / Memecoin* (biến động mạnh, hay có spike volume `20x–50x` hoặc nhiều nến `0-vol`, giá `< \$0.00001`).
   - *Forex / CFD `0-volume` & thiếu `TakerBuyVolume`*.
   - *Chứng khoán / Hàng hóa có Gap qua đêm / nghỉ phiên*.
   - *Đa đòn bẩy & đa khung dữ liệu đầu vào (`1m`, `5m`, `15m`...)*.
6. **Thích nghi mọi tình huống thực tế & Ngân sách DNA:** DNA đã **đủ nhưng không thừa** chưa? Các gen có trực giao 100%, đủ dải & step mịn để GA thích nghi, hay có gen chết / gen kẹp nhau (`min > max`) / gen dùng chung gây **Phanh-Ga** giữa các scanner?
7. **Không chồng chéo logic & Ranh giới ngang/dọc:** Có giẫm chân lên scanner khác cùng `Trending` / `RangeBound`, hay làm thay việc của `Gatekeeper` / `Arbiter` / `RiskManager` không?
8. **Không vá víu, chắp vá & Không Hardcode / Số ma thuật:** Có sót miếng vá lịch sử, fallback hardcode rời rạc, `NaN.clamp()` bypass, hay con số ma thuật chưa chứng minh không?
9. **Edge Cases & Điểm mù cực đoan:** Kiểm tra `NaN / ±Inf`, chia cho `0`, nến phẳng `high == low`, `high < low`, cửa sổ warmup chưa đủ bar, nhảy bậc MTF ở phút đóng nến, ngủ đông thanh khoản nhiều phút liền.
10. **Tuân thủ 100% tiêu chí dự án & `GEMINI.md`:** Có vi phạm bất kỳ quy tắc định lượng nào tại Mục 6 của `GEMINI.md` (cấm Price Action đếm nến, Clean Data Lineage, Signal Fluidity, Economic Invariants...) không?

---

### Bước 2: Phân Loại Lỗi & Quyết Định Hướng Xử Lý
- **Nếu phát hiện lỗi nghiêm trọng, điểm mù kiến trúc, Phanh-Ga, hoặc sự "giòn":**
  - Liệt kê thẳng từng lỗi (ưu tiên từ chí mạng đến phụ), tuyệt đối không giấu hoặc nói giảm.
  - **BẮT BUỘC** kích hoạt nhánh **Brainstorm phương án thay thế tốt hơn** hoặc **Thiết kế lại hoàn toàn từ nguyên lý gốc (First-Principles)** — đảm bảo phương án mới không lặp lại lỗi cũ và tự soi trước các đánh đổi còn lại của chính nó.
- **Nếu không phát hiện lỗi chí mạng:** Vẫn phải chỉ rõ các **đánh đổi (trade-offs)** hoặc **giả định còn lại** để người dùng cân nhắc, không bao giờ tuyên bố "hoàn hảo 100%".

---

### Bước 3: Bảng Đối Chất Đa Phương Án (Khách Quan, Không Thiên Kiến)
So sánh sòng phẳng phương án đang bị chất vấn với các phương án thay thế / thiết kế lại theo bảng (không dùng ký tự `|` bên trong ô bảng):

| Tiêu chí | Phương án đang chất vấn | Phương án thay thế A (Tinh chỉnh / Nâng cấp) | Phương án thay thế B (Tái thiết kế First-Principles) |
| :--- | :--- | :--- | :--- |
| **Bản chất cơ chế** | ... | ... | ... |
| **Ưu điểm nổi bật** | ... | ... | ... |
| **Khuyết điểm / Đánh đổi** | ... | ... | ... |
| **Stress-test đa thanh khoản & Edge Cases** | Khi nào gãy? | Khi nào gãy? | Khi nào gãy? |
| **DNA, Phanh-Ga & Chống chồng chéo** | Số gen / Trực giao? | Số gen / Trực giao? | Số gen / Trực giao? |

---

### Bước 4: Khuyến Nghị Trung Lập & Câu Hỏi Chốt
- Đưa ra nhận định khách quan (nếu chưa đủ điều kiện chốt thì nói thẳng **CHƯA ĐỦ ĐIỀU KIỆN CHỐT**).
- Nêu 1–2 câu hỏi trọng tâm nhất để tiếp tục chất vấn sâu hoặc chuyển bước.

🛑 **Tiếp theo:** Gõ `/helios-debate` (chất vấn tiếp phương án mới) | `/helios-audit` (đóng dấu 16 tiêu chí độc lập khi đã cứng) | `/gears` (mổ xẻ toán học) | `/plan` (chỉ khi đã qua audit).

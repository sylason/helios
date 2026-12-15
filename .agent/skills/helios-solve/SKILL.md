---
name: helios-solve
description: "Chuyên thiết kế giải pháp kỹ thuật tối giản qua cơ chế Brainstorm Đa Phương Án Mở, tự phản biện 3 lượt tất định, đọc toàn diện codebase, khử số ma thuật, và kiểm soát ngân sách DNA."
category: architecture
tools: [read_file, view_file, run_command]
---

# Helios Solve Protocol (Brainstorm Mở, Thiết Kế Tối Giản & Tự Phản Biện Đa Lượt)

Kỹ năng này được kích hoạt khi người dùng gõ `/solve` hoặc `/helios-solve`, hoặc khi chạy lại để tinh chỉnh/nâng cấp phương án **đã rõ cơ chế và sẵn sàng chuyển sang thiết kế code Rust (Line-Level Diff)**.

> **Ranh giới với `/helios-ideate` & `/helios-lab`:** Nếu vấn đề đang ở mức kiến trúc mới, còn mơ hồ bản chất thị trường, hoặc bị `/helios-review` gắn cờ **`DEAD-END` (ngõ cụt kiến trúc)**, hãy chạy **`/helios-ideate`** (brainstorm toàn project) ➔ **`/helios-lab`** (kiểm chứng Python đa thị trường + suy luận ngược) ➔ **`/helios-debate`** **TRƯỚC**, rồi mới gọi `/helios-solve` để thiết kế code Rust sạch.

## NGUYÊN TẮC BẮT BUỘC TRƯỚC KHI BẮT ĐẦU:
1. **Codebase & Note Grounding Toàn Diện (Data Lineage & Spec Completeness):** Bắt buộc dùng `view_file` đọc kỹ mô tả task trong `ROADMAP.md`, `TODO.md`, các file `notes/*.md` liên quan, và truy vết toàn bộ các file trong luồng dữ liệu (Data Lineage) — bao gồm định nghĩa struct, sensors/matrix, config/DNA, scanners, arbiter, risk manager, hoặc bot engine tương ứng. Tuyệt đối cấm chỉ đọc phiến diện 1-2 file hoặc tự suy diễn biến số/logic trong chân không.
2. **Anti-Sycophancy Gate (Chống Cả Nể & Khẳng Định Ảo):** Tuyệt đối không được xin lỗi suông hay đổi ý mù quáng khi bị chất vấn. Không được vội vàng khẳng định "phương án đã 100% hoàn hảo" khi chưa chứng minh được qua kiểm thử biên cực trị toán học và đối chiếu mã nguồn thực tế.
3. **Cơ Chế Tái Thẩm Định (Khi Chạy Lại `/solve` Hoặc Nhận Thẻ Lỗi Từ `/audit`):**
   - Đem chính phương án trước đó soi chiếu lại với bộ câu hỏi kiểm soát khắt khe ở Lượt 2.
   - Bắt buộc chạy lại trọn vẹn chu trình 3 lượt (Lượt 1: Brainstorm Đa Phương Án Nâng Cấp ➔ Lượt 2: Tự phản biện khắt khe ➔ Lượt 3: Bản gọt giũa tối hậu mới) để đảm bảo không sinh ra lỗi mới.

## QUY TRÌNH TỰ PHẢN BIỆN 3 LƯỢT TẤT ĐỊNH (HIỂN THỊ ĐẦY ĐỦ TRONG 1 LẦN TRẢ LỜI)

Mọi câu trả lời của `/solve` bắt buộc phải tự thực hiện và hiển thị minh bạch 3 lượt sau:

### 🧠 LƯỢT 1: HỘI NGHỊ BRAINSTORM ĐA PHƯƠNG ÁN MỞ (Open-Paradigm Brainstorming)
- **Check Config/DNA-First:** Có thể giải quyết bài toán bằng cách tinh chỉnh dải min/max/step của DNA hiện có mà KHÔNG CẦN sửa code không?
- **Đa Dạng Hóa Trường Phái (Không Gán Nhãn Cứng):** Bắt buộc đề xuất **tối thiểu 2 đến 3 phương án khả dĩ hoàn toàn khác nhau về bản chất nguyên lý** (tùy thuộc vào bản chất bài toán: có thể là Tinh chỉnh không gian DNA, Tái cấu trúc hình học nến, Chuẩn hóa phi thứ nguyên & Soft-Scoring, Đồng bộ hóa Concurrency/Async Channels, hoặc Cơ chế vi cấu trúc sàn...).
- **Phân Tích Sơ Bộ Từng Phương Án:**
  * **Phương án A:** Cơ chế cốt lõi + Ưu điểm + Khuyết điểm + Kịch bản biên (Edge Cases).
  * **Phương án B:** Cơ chế cốt lõi + Ưu điểm + Khuyết điểm + Kịch bản biên (Edge Cases).
  * **Phương án C (nếu có):** Cơ chế đột phá / Tối giản hóa triệt để.
- **Nếu tiếp nhận phản hồi FAILED từ `/audit` hoặc người dùng yêu cầu cải tiến (Phản Hồi 2 Nhánh):**
  * *Nhánh A (Surgical Fix):* Sửa gọn gàng đúng điểm nghẽn/tiêu chí mà audit chỉ ra.
  * *Nhánh B (Holistic Breakthrough):* Đề xuất phương án đột phá/toàn diện hơn nếu trong quá trình suy ngẫm phát hiện cơ hội kiến trúc tốt hơn phương án cũ.

### ⚔️ LƯỢT 2: TỰ PHẢN BIỆN BỞI BỘ 12 CÂU HỎI KIỂM SOÁT (The Adversarial Attack)
AI tự đặt các phương án Lượt 1 lên ghế nóng và trả lời sòng phẳng 12 câu hỏi cốt tử:
1. *Đúng bản chất gốc rễ:* Đã xử lý đúng nguyên nhân gốc chưa hay chỉ vá víu phần ngọn?
2. *Cân bằng kỹ nghệ (Over vs Under):* Có đang over-engineer (đẻ thêm class, struct, cờ lệnh thừa) hay under-engineer (vá víu tạm bợ, bỏ sót trường hợp biên) không?
3. *Xung đột logic & Phân tầng:* Có xung đột logic với module khác không? Có vi phạm phân tầng trách nhiệm (Strategy vs Actor vs Risk) không?
4. *Bảo toàn Business Logic:* Có vô tình xóa nhầm hoặc làm vô hiệu hóa business logic quan trọng nào đang có không?
5. *Đối chất kịch bản biên (Edge Cases):* Liệt kê các edge cases có thể xảy ra và cách xử lý trọn vẹn.
6. *Khử Con Số Ma Thuật & Thứ Nguyên Vật Lý (Zero Magic Numbers):* Có hằng số nhân/chia tùy tiện nào (như 0.25, 4.0, hằng số cứng không chứng minh) bị nhét vào không? Mọi biến số có đúng thứ nguyên vật lý không?
7. *Ngân Sách DNA & Tính Độc Lập Trực Giao (DNA Budget & Single Responsibility):* Phương án này có đẻ thêm gen DNA nào không? Có thể tính toán cơ học từ phí sàn/nến/ATR mà không cần thêm gen DNA không? Đặc biệt: **CÓ BỊ DÙNG 1 GEN DNA CHO NHIỀU MỤC ĐÍCH KHÁC NHAU (Cross-purpose reuse) KHÔNG?** Tuyệt đối cấm dùng chung 1 tham số DNA cho 2 mục đích khác nhau (ví dụ: vừa làm ngưỡng kích hoạt vừa dùng tính SL, hoặc dùng chung cho 2 scanner khác nhau). Mỗi gen DNA bắt buộc phải phục vụ duy nhất 1 vai trò trực giao (orthogonal) để không làm tê liệt không gian tìm kiếm của GA Optimizer.
8. *Đồng Bộ Thang Đo Thực Nghiệm & Ngưỡng Hạ Lưu (Empirical Scale & Downstream Threshold Alignment):* Nếu phương án có thay đổi công thức chỉ báo/chuẩn hóa (như `chaos_index`, `squeeze_intensity`, `score`), phân phối giá trị thực tế `[P10, P50, P90]` trên dữ liệu nến thật (1m/MTF) có khớp với dải ngưỡng `threshold` (DNA `min..max` hoặc `Gatekeeper`) đang tiêu thụ ở hạ lưu không? Tuyệt đối cấm chỉ thử bằng số giả định trong Unit Test mà làm tê liệt chốt chặn hạ lưu ngoài đời thực.
9. *Đồng Bộ Chuỗi Task Phụ Thuộc ("Phanh & Ga" / Coupled Safety Gate):* Nếu giải pháp này mở khóa hoặc tăng độ nhạy cho một Scanner/Module ("Mở Ga"), các chốt chặn bảo vệ tương ứng ("Phanh" như Macro Trend/Chaos Veto, Hard Precondition, EV Hurdle) đã hoạt động đầy đủ trong file đó chưa hay cần xử lý đồng bộ ngay để tránh thảm họa bắn lệnh mù quáng?
10. *Khống Chế Lưu Lượng Tín Hiệu & Chống Bó Cứng Phanh (Signal Fluidity & Soft Penalty Gate):* Phương án có đang lạm dụng Hard Veto (`return None;`) để chặn đứng tín hiệu từ sớm không? Có thể chuyển sang Hệ số Trừ Điểm Tự Tin Mềm (Soft Penalty Factor $\in [0.1, 0.9]$) để tín hiệu vẫn được chuyển lên Arbiter đấu giá công bằng không?
11. *Phân Định Ranh Giới Vĩ Mô vs. Vi Mô (Macro-Micro Structural Duality - GEMINI.md Mục 6.16):* Phương án có bị lẫn lộn giữa nhận định xu hướng/trạng thái dài hạn (Macro Regime) với tín hiệu xung lực/căn điểm vào lệnh ngắn hạn (Micro Execution) không? Biến số vi mô có bị lạm quyền phán quyết cấu trúc vĩ mô không?
12. *Địa Hình GA Liên Tục & Bất Biến Kinh Tế vs. DNA (Continuous Fitness & Economic Invariants - GEMINI.md Mục 6.2, 6.10 & 6.13):* Giải pháp có tạo ra kẽ hở/vực thẳm làm méo mó hàm Fitness của GA không? Có nhầm lẫn giữa Bất biến kinh tế (như phí sàn, đệm ratchet, vốn bảo vệ -> phải code cứng) với con số ma thuật bốc thuốc không?

### 💎 LƯỢT 3: BẢN GỌT GIŨA TỐI HẬU & BẢN THẢO DIFF (The Minimalist Synthesis)
- Lựa chọn phương án tối ưu nhất từ Lượt 1 sau khi đã được gọt giũa qua 12 câu hỏi Lượt 2 (hoặc hợp nhất các ưu điểm vượt trội).
- **Bản thảo Line-Level Diff Dự Kiến:** Hiển thị đoạn code Rust dự kiến thay đổi (dưới 30 dòng) với đầy đủ kiểu dữ liệu rõ ràng.
- **Bảng Hành Vi, Cây Quyết Định `If-Else` & Thay Số Thực Tế (Concrete Behavior & Number Table):**
  * Trình bày bảng đối chiếu trực quan: **Tình huống thị trường thực tế (Đi ngang / Sóng chuẩn / Bão cực đoan, biên $0 \to \infty$) ➔ Con số đầu vào ➔ Đi vào nhánh `if-else` nào ➔ Giá trị đầu ra (so với `threshold` hạ lưu) ➔ Hành vi/Quyết định cuối cùng của Bot**.
  * Giữ giải trình ngắn gọn, đi thẳng vào hành vi quyết định (nếu người dùng muốn mổ xẻ sâu công thức toán học đằng sau sẽ gọi `/gears`).
- Trình bày thiết kế Unit Test cụ thể (Input -> Expected Output) để chứng minh giải pháp hoạt động.
- **Cam kết Hậu kiểm sau khi thực thi (Post-Implementation Self-Check):** Ngay sau khi viết code và chạy pass `cargo test`, nhắc người dùng gõ `/post-check` (hoặc tự động chạy `/post-check`) TRƯỚC KHI COMMIT để kiểm toán `git diff` (Zero Deleted Business Logic) và đối chiếu 100% `ROADMAP.md`/`TODO.md`/`notes/*.md`.

🛑 **Tiếp theo:** Gõ `/audit` (nghiệm thu 16 tiêu chí) | `/gears` (hiểu sâu bánh răng toán học đằng sau) | `/debate` (tranh luận/chỉnh sửa).

---
name: helios-verify
description: "Chuyên chứng minh lỗ hổng, lỗi, bug có tồn tại hay không tồn tại dựa trên mã nguồn thực tế tại commit mới nhất, kiểm tra business logic, và rà soát toàn diện bán kính tác động 2 chiều (dọc + ngang)."
category: verification
tools: [read_file, view_file, run_command]
---

# Helios Verify Protocol (Thẩm Tra Thực Nghiệm Khách Quan)

Kỹ năng này được kích hoạt khi người dùng gõ `/verify <task_id hoặc tên_lỗ_hổng_hoặc_file>`.

## NGUYÊN TẮC BẤT DI BẤT DỊCH
1. TUYỆT ĐỐI KHÔNG ĐƯỢC ĐỀ XUẤT CODE SỬA Ở BƯỚC NÀY.
2. Không chấp nhận tiền đề có sẵn từ các tài liệu audit cũ. Mọi nhận định phải được kiểm chứng lại trên mã nguồn thực tế ở commit hiện tại: **Chứng minh dứt khoát lỗ hổng/bug CÓ TỒN TẠI hay KHÔNG TỒN TẠI**.
3. Không trả lời chung chung: Bắt buộc phải trích dẫn đường dẫn file và số dòng code chính xác.

## QUY TRÌNH 5 BƯỚC THẨM ĐỊNH KHOA HỌC

### Bước 1: Mỏ Neo Mã Nguồn & Hồ Sơ Thiết Kế (Code & Spec Grounding)
- Tự động tra cứu nội dung task trong `ROADMAP.md`, `TODO.md` và đọc toàn văn file `notes/*.md` đính kèm (nếu có) để nắm trọn vẹn bối cảnh mà không chờ người dùng nhắc.
- Định vị file và khối logic mục tiêu được nêu trong task.
- Trích xuất chính xác đoạn code đang bị nghi vấn lỗi.
- Kiểm tra xem đoạn code này đã được xử lý/debug ngầm trong các đợt sửa trước hay chưa.

### Bước 2: Truy Vết Dòng Dữ Liệu Động (Dynamic Data Lineage & Physical Mapping)
- Truy vết dòng dữ liệu 2 chiều (Upstream Callers & Downstream Consumers) liên quan đến khối logic đang xét:
  Dữ liệu đầu vào sinh ra từ đâu? Được biến đổi thế nào? Dữ liệu đầu ra ảnh hưởng đến những quyết định nào tiếp theo?
- Đối chiếu với hiện tượng thị trường thực tế (theo chuẩn `GEMINI.md` Mục 6):
  Logic này ngoài thực tế đại diện cho hành vi thị trường / cấu trúc vi mô nào? Công thức có phản ánh trung thực bản chất vật lý của hiện tượng không hay chỉ là phép tính đại số gượng ép?

### Bước 3: Đánh Giá Business Logic, Cây Quyết Định `If-Else` & Toàn Bộ Edge Cases Thực Tế
- **Đánh giá Business Logic:** Logic nghiệp vụ hiện tại đã đúng bản chất hay chưa? Có bị hiểu sai quy luật cung cầu, cơ chế lệnh sàn, hay trạng thái vị thế không?
- **Bảng Hành Vi & Cây Quyết Định Thực Tế (Concrete Behavior & Decision Tree):** Trình bày rõ các nhánh `if-else` hiện tại đang xử lý thế nào bằng con số thực tế (Khi thị trường ở tình huống X -> Đi vào nhánh nào -> Hệ thống quyết định làm gì). Không sa đà giải thích công thức toán học trừu tượng ở bước này (nếu người dùng muốn đào sâu toán học đằng sau thì sẽ gọi `/gears`).
- Liệt kê toàn bộ các kịch bản biên và hành vi thị trường ngoài đời thật liên quan đến tính năng/scanner đang xét (không bỏ sót trường hợp nào).
- Soi chiếu mã nguồn hiện tại: Đoạn code này đã bao quát và xử lý tốt các tình huống vào lệnh, không thể vào lệnh, và các edge cases này chưa?

### Bước 4: Kết Luận Khả Bác (Falsifiable Verdict)
Đưa ra kết luận dứt khoát thuộc 1 trong 2 nhóm:
- 🟢 [BÁO ĐỘNG GIẢ / ĐÃ XỬ LÝ / KHÔNG TỒN TẠI]: Chỉ rõ dòng code chứng minh lỗi không tồn tại hoặc đã được xử lý. Báo cáo luận cứ rõ ràng và chờ người dùng xác nhận trước khi đánh dấu [x] vào TODO.md/ROADMAP.md.
- 🔴 [LỖI THỰC TẾ]: Chỉ rõ cơ chế gây hại, công thức toán học bị sai lệch, và hậu quả thực tế đo đếm được (về Drawdown, Lỗ phí sàn, hay Deadlock/Panic).

### Bước 5: Bán Kính Tác Động Toàn Diện (Blast Radius & Coupling Matrix)
Phải rà soát bán kính tác động theo cả 3 chiều:
- **5.1. Bán Kính Tác Động Chiều Dọc (Vertical Dependency & Coupled "Phanh - Ga"):**
  * Liệt kê các module/hàm khác ở hạ lưu đang phụ thuộc vào đoạn logic này.
  * Cảnh báo ngay nếu việc sửa logic này làm thay đổi phân phối giá trị đầu ra khiến ngưỡng `threshold` (DNA/Gatekeeper) ở hạ lưu bị lệch pha, hoặc nếu task này mở khóa luồng bắn lệnh ("Ga") trong khi chốt chặn an toàn vĩ mô/rủi ro ("Phanh") đang nằm ở một task khác chưa thực hiện.
- **5.2. Bán Kính Tác Động Chiều Ngang (Horizontal Coupling & Multi-Playbook Equilibrium):**
  * Đánh giá xem sự thay đổi ở Scanner/Module này có làm lệch cán cân đấu giá (Auction Distortion) với các scanner khác trong `Arbiter` hay không?
  * Có nguy cơ triệt tiêu hoàn toàn cơ hội của scanner khác hoặc gây bẫy "Nghiện 1 Playbook" (Playbook Addiction Bias) làm hỏng cân bằng đa chế độ (Multi-Regime Equilibrium - GEMINI.md Mục 6.6) không?
- **5.3. Cảnh Báo File Hạ Tầng Chung & Phòng Ngừa Xung Đột Đa Luồng (Cross-Conversation State Drift):**
  * Kiểm tra xem task có sửa vào các file hạ tầng mẫu số chung: `config.rs`, `matrix.rs`, `sensors.rs`, `mod.rs`.
  * Nếu có: Cảnh báo ngay về nguy cơ xung đột (State Drift) với các conversation song song khác; bắt buộc mọi thay đổi struct DNA hay chỉ báo phải đảm bảo tính trực giao, tương thích ngược và không làm gãy các nhánh khác.

🛑 **Tiếp theo:** Gõ `/solve` (thiết kế giải pháp) | `/gears` (hiểu sâu bánh răng toán học/cơ chế ngầm) | `/debate` (phản biện).

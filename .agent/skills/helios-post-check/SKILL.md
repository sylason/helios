---
name: helios-post-check
description: "Chốt chặn hậu kiểm bắt buộc TRƯỚC KHI COMMIT (Pre-Commit Gate): Tự động soi git diff từng dòng chống xóa nhầm business logic/comment, đối chiếu 1:1 với ROADMAP.md/TODO.md/notes/*.md, kiểm tra bảng hành vi if-else thực tế, chạy cargo test và xuất lệnh git commit."
category: verification
tools: [read_file, run_command, edit_file]
---

# Helios Post-Check Protocol (Chốt Chặn Nghiệm Thu Trước Khi Commit)

Kỹ năng này được kích hoạt khi người dùng gõ `/post-check` hoặc `/helios-post-check` ngay sau khi AI vừa viết/sửa code xong và **TRƯỚC KHI người dùng chạy `git commit`**.

## NGUYÊN TẮC BẤT DI BẤT DỊCH
1. **Chặn Trước Khi Commit (Pre-Commit Hard Gate):** Tuyệt đối không cho phép kết thúc task hay gợi ý commit nếu phát hiện bất kỳ dòng business logic/comment quan trọng nào bị xóa nhầm hoặc còn sót bất kỳ yêu cầu nào trong `ROADMAP.md`, `TODO.md`, `notes/*.md`.
2. **Tự Động Sửa Bù Ngay Lập Tức:** Nếu phát hiện thiếu sót trong quá trình hậu kiểm, AI bắt buộc phải tự sửa code/test bù ngay lập tức rồi kiểm tra lại cho đến khi đạt 100%.

## QUY TRÌNH 5 BƯỚC HẬU KIỂM TRƯỚC KHI COMMIT

### Bước 1: Kiểm Toán `git diff` Từng Dòng — Chống Xóa Nhầm Chức Năng, Business Logic, Hành Vi & Code Quan Trọng
- Bắt buộc chạy lệnh `git status --short` và `git diff` trên toàn bộ các file vừa chỉnh sửa (và đọc lại trực tiếp vùng code vừa sửa bằng `read_file`).
- **Cấm trả lời suông "Không xóa nhầm":** AI bắt buộc phải liệt kê mọi khối dòng code mang dấu `-` (bị xóa hoặc bị thay thế trong `git diff`) vào **Bảng Kiểm Toán Bảo Toàn Code & Hành Vi** dưới đây:

| File & Dòng | Đoạn Code / Hành Vi / Comment cũ bị xóa hoặc sửa (`-`) | Thay thế bằng gì (`+`)? | Kiểm định Bảo toàn (Có làm mất chức năng, business logic, chốt chặn an toàn hay comment quan trọng không?) |
| :--- | :--- | :--- | :--- |
| `file.rs:L...` | ... | ... | ✅ Bảo toàn / ❌ Mất logic (Phải khôi phục ngay!) |

- **4 Câu Hỏi Rà Soát Bắt Buộc ở Bước 1:**
  1. **Bảo toàn Chức năng & Business Logic:** Có vô tình xóa mất chức năng hiện hữu, điều kiện vào/thoát lệnh, cập nhật trạng thái (`state`, `defense_ledger`, `telemetry`), hay phép tính nghiệp vụ nào không liên quan đến bug đang sửa không?
  2. **Bảo toàn Hành vi & Chốt chặn Biên (Edge-Case Guards):** Có làm rơi rụng bất kỳ chốt chặn an toàn nào (`Safety Veto`, `NaN/Inf guard`, `.clamp()`, kiểm tra chia cho `0`, kiểm tra giới hạn mảng) khiến hành vi hệ thống bị suy thoái ở các trường hợp biên không?
  3. **Bảo toàn Luồng Dữ Liệu (Data Lineage Wiring):** Có xóa nhầm dòng truyền dữ liệu khiến một biến số ở hạ lưu bị mù hoặc nhận giá trị mặc định sai không?
  4. **Bảo toàn Comment & Lịch sử Kỹ thuật:** Có xóa mất comment giải thích nghiệp vụ/toán học hoặc chú thích `// 🛡️ TASK-...` quan trọng nào không? (Tuyệt đối cấm xóa comment có giá trị).
  5. **Ranh giới File:** Có chạm nhầm vào file nằm ngoài phạm vi được giao của Conversation không?

### Bước 2: Đối Chiếu 1:1 Với Hồ Sơ Thiết Kế (`ROADMAP.md` + `TODO.md` + `notes/*.md`)
- Mở lại mục tương ứng của Task trong `ROADMAP.md`, `TODO.md` và đọc lại file `notes/*.md` đính kèm.
- Lập **Bảng Nghiệm Thu Độ Hoàn Thiện 100%**:

| STT | Yêu cầu chi tiết trong `ROADMAP.md` / `TODO.md` / `notes/*.md` | Trạng thái (`DONE` / `MISSING`) | Bằng chứng File & Dòng Code thực tế |
| :---: | :--- | :---: | :--- |
| 1 | ... | ✅ DONE | `file.rs:L10-L25` |

### Bước 3: Kiểm Tra Bảng Hành Vi & Cây Quyết Định Thực Tế (Decision Tree & Concrete Behavior)
- Trình bày ngắn gọn **Bảng Hành Vi Thực Tế** của đoạn code vừa sửa (Không viết công thức toán học trừu tượng, tập trung vào hành vi `if-else` và con số thực tế):

| Tình huống thị trường thực tế | Giá trị đầu vào cụ thể | Nhánh `if-else` kích hoạt | Hành vi / Quyết định đầu ra của hệ thống |
| :--- | :--- | :--- | :--- |
| 1. Bình thường / Đi ngang | ... | ... | ... |
| 2. Đạt chuẩn tín hiệu / Xu hướng | ... | ... | ... |
| 3. Cực đoan / Bão Whipsaw / Dữ liệu lỗi | ... | ... | ... |

### Bước 4: Xác Minh `cargo test` & Zero Warnings
- Chạy `cargo test --lib` (hoặc test mục tiêu của crate vừa sửa) để xác nhận 100% Unit Tests đều `PASS` và không phát sinh cảnh báo `unused variable` / `dead_code`.

### Bước 5: Phán Quyết Pre-Commit & Xuất Lệnh Git
- 🔴 **Nếu còn bất kỳ điểm nào chưa đạt:** Tự động sửa ngay và chạy lại kiểm tra.
- 🟢 **Khi đạt chuẩn 100%:**
  * Đánh dấu `[x]` vào `TODO.md` và `ROADMAP.md` (nếu người dùng cho phép cập nhật tài liệu trong phiên này).
  * Xuất câu lệnh `git add` và `git commit -m "..."` chuẩn xác để người dùng tự chạy.

🛑 **Tiếp theo:** Gõ `/verify <Task_ID_kế_tiếp>` | `/autopsy <log_dir>` | `/gears` (nếu muốn giải thích sâu cơ chế toán học đằng sau).

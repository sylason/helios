---
name: helios-compass
description: "La bàn Quản trị Dự án & Điều phối Đa Luồng: Quét ROADMAP.md, TODO.md, Errors.md và git log để xác định vị trí tiến độ, lọc Critical Path (20% task cốt tử), phát hiện task phụ thuộc/phanh-ga và chia nhóm task cô lập theo file (Zero File-Collision)."
category: architecture
tools: [read_file, run_command]
---

# Helios Compass Protocol (La Bàn Quản Trị Dự Án & Điều Phối Tiến Độ)

Kỹ năng này được kích hoạt khi người dùng gõ `/compass` (hoặc `/helios-compass`, `/roadmap-sync`) để rà soát toàn cảnh dự án, xác định phương hướng ưu tiên, hoặc chia việc chạy song song nhiều conversation.

## NGUYÊN TẮC QUẢN TRỊ BẤT DI BẤT DỊCH
1. **Source Code Là Chân Lý:** Đối chiếu trạng thái task trong `TODO.md` / `ROADMAP.md` với mã nguồn và `git log` thực tế. Không tin tưởng mù quáng vào các dấu `[x]` cũ nếu code chưa phản ánh đúng.
2. **Quy Luật 80/20 (Critical Path First):** Luôn tách bạch những task "Sống Còn" (ảnh hưởng trực tiếp đến PnL, độ ổn định, chống cháy tài khoản) khỏi những task "Cải tiến thứ yếu".
3. **Cô Lập File Tuyệt Đối (Zero File-Collision):** Khi chia nhóm chạy đa luồng, mỗi nhóm conversation bắt buộc phải sở hữu độc quyền danh sách file riêng, không bao giờ để 2 nhóm sửa chung 1 file `.rs`.

## QUY TRÌNH 4 BƯỚC ĐIỀU HƯỚNG DỰ ÁN

### Bước 1: Quét Toàn Cảnh & Đo Độ Lệch Pha (Drift Audit)
- Đọc `ROADMAP.md`, `TODO.md`, `Errors.md` và chạy `git log -n 10 --oneline`.
- Báo cáo nhanh:
  * Số task đã hoàn thành `[x]` vs Số task còn tồn đọng `[ ]`.
  * Các task vừa được commit gần nhất.
  * Phát hiện lệch pha: Có task nào đánh dấu `[x]` nhưng code thật chưa có, hoặc code đã có mà tài liệu chưa tích?

### Bước 2: Xác Định Điểm Nghẽn & Dây Chuyền "Phanh - Ga" (Coupled Bottlenecks)
- Rà soát các cụm task liên đới:
  * Có task "Mở Ga" nào (tăng độ nhạy/tần suất scanner) đang bị chạy trước task "Phanh" (Macro Slope Veto, EV Hurdle, SL Clamp) không?
  * Cảnh báo nguy cơ nếu mở rộng tính năng mà thiếu chốt chặn bảo vệ tương ứng.

### Bước 3: Lập Danh Sách Critical Path (Hành Trình Ngắn Nhất Đến Mục Tiêu)
- Dựa trên mục tiêu hiện tại (ví dụ: Chạy ổn định 1 Asset Live Demo trong 5-7 ngày), lọc ra danh sách **Top 5 - 10 Task Cốt Tử** cần ưu tiên số 1.
- Gạt các task tối ưu hóa xa xôi hoặc đa tài sản (Multi-Asset Guardian, RangeBound full rewrite) sang giai đoạn sau.

### Bước 4: Chia Nhóm Công Việc Song Song (Multi-Conversation Dispatch)
- Nếu người dùng cần chia việc chạy nhiều conversation cùng lúc, xuất bảng phân công cô lập:
  * Nhóm | Tên Module | **File Độc Quyền Được Phép Sửa** | Danh Sách Task ID | Thứ tự chạy.

🛑 **Tiếp theo:** Gõ `/verify <Task_ID>` (bắt đầu làm task đầu tiên) | `/debate` (thảo luận lại độ ưu tiên) | `/post-check`.

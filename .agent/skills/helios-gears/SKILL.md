---
name: helios-gears
description: "Giải thích sâu 'các bánh răng' cơ chế kỹ thuật và công thức toán học đằng sau hậu trường theo phong cách bình dân, chậm rãi, trực quan hóa bằng ẩn dụ đời thường và bảng thay số từng bước cho người muốn hiểu bản chất sâu."
category: explanation
tools: [read_file, run_command]
---

# Helios Gears Protocol (Giải Phẫu "Các Bánh Răng" Toán Học & Cơ Chế Ngầm)

Kỹ năng này được kích hoạt khi người dùng gõ `/gears` (hoặc `/helios-gears`, `/explain`) khi muốn hiểu sâu một công thức toán học, chỉ báo định lượng, hoặc cơ chế hệ thống phức tạp đằng sau hậu trường.

## NGUYÊN TẮC SƯ PHẠM BẤT DI BẤT DỊCH
1. **Không Dùng Thuật Ngữ Hàn Lâm Để Giải Thích Thuật Ngữ Hàn Lâm:** Giải thích như đang hướng dẫn một người mới học nhưng muốn nắm bản chất 100%. Mọi khái niệm toán học/hệ thống phức tạp đều phải đi kèm **ví dụ ẩn dụ đời thường** (như lò xo nén, đồng hồ đo tốc độ xe, phanh ABS, van xả áp...).
2. **Chia Nhỏ Từng Bánh Răng (Step-by-Step Breakdown):** Không quăng một công thức dài ngoằng ra cùng lúc. Phải tách từng biến số nhỏ, giải thích nó đo cái gì ngoài đời thật, rồi mới ghép lại.
3. **Thay Số Thật Từng Bước Một:** Luôn lấy con số thực tế trên biểu đồ (ví dụ: giá ETH = $2,500, ATR = $10) thay vào từng bước tính để người đọc nhìn thấy con số biến đổi thế nào qua từng "bánh răng".

## QUY TRÌNH GIẢI THÍCH 4 BƯỚC TRỰC QUAN

### Bước 1: Bức Tranh Đời Thường (Ẩn Dụ Vật Lý / Thực Tế)
- Trước khi nói đến code hay toán, trả lời ngắn gọn: **Cơ chế/công thức này ngoài đời thực đóng vai trò gì?** (Ví dụ: Nó là cái "cảm biến chống trượt bánh" khi đường trơn hay là "thước đo độ căng của dây cao su"?).

### Bước 2: Tháo Rời Từng "Bánh Răng" (Giải Mã Từng Thành Phần)
- Tách công thức hoặc cơ chế phức tạp thành 2–4 "bánh răng" nhỏ nhất:
  * **Bánh răng 1 (`Tên biến`):** Đại diện cho hiện tượng gì? Khi nào nó tăng, khi nào nó giảm?
  * **Bánh răng 2 (`Phép tính / Hàm số`):** Tại sao lại cộng/trừ/nhân/chia hay dùng hàm `tanh` / `sqrt` ở đây? Nếu không có phép tính này thì chuyện gì xấu sẽ xảy ra?

### Bước 3: Chạy Thử Bằng Con Số Thật Qua Từng Bánh Răng (Slow-Motion Number Walkthrough)
- Kẻ bảng cho 3 tình huống thực tế (1. Thị trường bình lặng, 2. Thị trường có sóng đẹp, 3. Thị trường bão giật quái thai):
  * Cho thấy rõ: **Đầu vào $\rightarrow$ Qua bánh răng 1 ra số mấy $\rightarrow$ Qua bánh răng 2 ra số mấy $\rightarrow$ Kết quả cuối cùng hệ thống làm gì**.

### Bước 4: Tóm Tắt Quy Luật "Nhìn Nhanh Nhớ Lâu" (Rule of Thumb)
- Đúc kết lại thành 2–3 gạch đầu dòng ngắn gọn nhất: *"Tóm lại, bạn chỉ cần nhớ: Cứ khi nào A xảy ra thì bánh răng này sẽ làm B để bảo vệ/giúp bot đạt C."*

🛑 **Tiếp theo:** Gõ `/solve` | `/verify` | `/audit` | `/debate` (nếu muốn phản biện thay đổi cơ chế này).

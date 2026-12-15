---
name: helios-ideate
description: "Sáng tạo & Kiến tạo Phương án Toàn Project (Macro Ecosystem Lens + Architectural Dead-End Redesign + 4-Paradigm Brainstorming): Thiết kế ý tưởng/kiến trúc từ nguyên lý gốc trên toàn chuỗi ferro_trade -> helios -> bot_engine, tuân thủ chuẩn khoa học helios-review & GEMINI.md, đóng gói giả thuyết đa dạng cho /helios-lab kiểm chứng."
category: architecture
tools: [read_file, write_file, run_command, ask_question]
---

# Helios Ideate Protocol (Sáng Tạo Phương Án Toàn Project & Tái Thiết Từ Gốc)

Kỹ năng này được kích hoạt khi người dùng gõ `/ideate` hoặc `/helios-ideate`, hoặc khi `/helios-review` phát hiện một module/scanner đã đi vào **Ngõ Cụt Kiến Trúc (`DEAD-END`)** và cần thiết kế lại từ gốc thay vì vá víu.

---

## NGUYÊN TẮC BẤT DI BẤT DỊCH

1. **Nhìn Toàn Project Trước Khi Đẻ Ý Tưởng (Zero Siloed Ideation):**
   - Mọi phương án mới bắt buộc đặt trên bản đồ xuyên tầng `ferro_trade (Rolling / GA / Broker)` ➔ `helios (Sensors / Gatekeeper / 5 Scanners / Arbiter / Risk / DNA)` ➔ `bot_engine (Prospector / Paper / Live / Forex cTrader / Nuke)`.
   - Tuyệt đối không sinh ý tưởng chỉ để chiều theo 1 triệu chứng cục bộ hoặc 1 asset (`ETHUSDT`).
2. **Phát Hiện & Đập Bỏ Tiền Đề Ngõ Cụt (Dead-End Clean-Slate Rule):**
   - Nếu một thiết kế cũ (ví dụ `ClimaxReversal`, `Gatekeeper` hiện tại, hay một cơ chế `Trailing`) đã bộc lộ mâu thuẫn bản chất khiến dù có chỉnh tham số hay thêm điều kiện phụ vẫn không giải quyết được vấn đề gốc, **CẤM vá thêm lớp lên nó**. Bắt buộc lùi về tờ giấy trắng để kiến tạo kiến trúc mới từ nguyên lý thị trường (`First-Principles`).
3. **Tuân Thủ Tuyệt Đối Luật Khoa Học Của `helios-review` & `GEMINI.md`:**
   - Mọi ý tưởng đề xuất phải vượt qua 5 Trục Định Hướng (`GEMINI.md` Mục 6 & `helios-review`): Universal Crypto + Forex (`0-vol`, gap 48h cuối tuần), Anti-Candle-Counting, Rolling MTF thực thụ (0 `ffill`, 0 `.sqrt()`), DNA rộng & trực giao (0 hardcode ngoài Bất biến kinh tế), và Zero-Overlap 4 tầng.
4. **Không Nhảy Cóc Sang Code Rust:**
   - `/helios-ideate` chỉ sinh **Phương án Kiến trúc & Bộ Giả thuyết Kiểm chứng** bàn giao cho `/helios-lab` (hoặc `/helios-debate`). Tuyệt đối không viết code Rust diff ở bước này.

---

## QUY TRÌNH KIẾN TẠO 5 BƯỚC (BƯỚC 0 ➔ BƯỚC 4)

### Bước 0: Nạp Bản Đồ Toàn Project & Xác Nhận Vấn Đề / Ngõ Cụt
- Đọc báo cáo `/helios-review` mới nhất trong `strategies_backtests/helios/docs/review/` (và `/helios-autopsy` nếu được cung cấp).
- Đọc nhanh các file code liên quan ở tầng mục tiêu và tầng liền kề (Upstream / Downstream / Horizontal siblings trong `eligibility.rs`).
- Khai báo rõ **4 neo ngữ cảnh**:
  1. **Điểm đặt trên bản đồ project:** Thuộc tầng nào? Chạm tới crate/feature anh em nào (`4 scanner` khác, `Forex cTrader`, `Nuke` leverage, `Prospector` fitness, `ferro_trade` Rolling)?
  2. **Phán quyết tiền đề:** Vấn đề này là *Sửa sai cục bộ* hay **Ngõ Cụt Kiến Trúc (`DEAD-END`)** phải đập thiết kế lại từ gốc?
  3. **Mục tiêu đo lường thật:** Ngoài đời thực, cơ chế này phải giải quyết hiện tượng thị trường gì và sợ rủi ro nào nhất?
  4. **Ràng buộc biên:** Hoạt động được trên `Crypto 24/7` lẫn `Forex gap 48h / 0-vol`? Giữ được tốc độ `O(1)` trong vòng lặp GA?

### Bước 1: Lật Gốc & Chống Bẫy "Khớp Mẫu Mặc Định" (First-Principles Inversion)
Trả lời ngắn gọn 2 câu hỏi trước khi brainstorm:
- *"Nếu xóa sạch code tầng này viết lại từ con số 0, đâu là cách biểu diễn đơn giản và trung thực nhất với vật lý thị trường?"*
- *"Những giả định ngầm nào của thiết kế cũ đang tự mâu thuẫn hoặc kìm hãm các tầng khác?"*

### Bước 2: Brainstorm Đa Trường Phái (4 Lăng Kính Khác Bản Chất)
Bắt buộc đề xuất **tối thiểu 3 đến 4 phương án khác hẳn nhau về nguyên lý gốc** (cấm đẻ 3 phương án chỉ khác nhau ở tham số hoặc thêm bớt 1 ngưỡng cắt):

1. **Lăng kính 1 — Tái Kiến Trúc & Phân Quyền Hệ Thống:** Đổi lại ranh giới trách nhiệm giữa `Sensors`, `Gatekeeper`, `Scanners`, `Arbiter`, `Risk` (VD: chuyển từ lọc cứng sang định tuyến chế độ, tách/gộp vai trò tầng, thay đổi dòng dữ liệu đầu vào).
2. **Lăng kính 2 — Vật Lý Chuỗi Thời Gian & Kinh Tế Vi Mô:** Dùng công cụ định lượng sắc nét và đúng bản chất hơn (VD: *Efficiency Ratio, Variance Ratio, Autocorrelation, Volatility Compression, Dynamic Time-Axis, Market-Microstructure Spread/Liquidity*) thay cho chỉ báo trễ pha cổ điển.
3. **Lăng kính 3 — Xác Suất, Phân Phối & ML Khám Phá (EDA):** Chuẩn hóa theo phân vị trượt / phi thứ nguyên tự thích nghi giữa các tài sản khác độ ồn, hoặc dùng Unsupervised Clustering EDA (ở Python ngoài luồng) để soi cấu trúc tự nhiên của dữ liệu trước khi đặt luật `O(1)`.
4. **Lăng kính 4 — Tối Giản Triệt Để (Occam's Razor):** Phương án cắt bỏ bớt tầng/điều kiện/chỉ báo gây nhiễu nhất mà vẫn giữ nguyên hoặc tăng cường bản chất nghiệp vụ.

### Bước 3: Màng Lọc Khoa Học (`GEMINI.md` & `helios-review` Kill Gate)
Kiểm tra từng phương án ở Bước 2 qua 5 chốt loại thẳng tay (ghi rõ **PASS / CẢNH BÁO / LOẠI**):
- Có **đếm nến**, dùng `ffill` đóng băng, hay dùng `.sqrt()`? → **LOẠI / Sửa về Rolling chuẩn thời gian**.
- Có **bóp dải DNA** hay tạo **hardcode ngoài Bất biến kinh tế**? → **LOẠI**.
- Có gây **bất công giữa Crypto (có Volume/Orderflow) và Forex (`0-vol`, gap 48h)** không? → **LOẠI / Thiết kế nhánh trung lập chuẩn**.
- Có **giẫm chân lên tầng hoặc scanner anh em** (`Phanh-Ga` / chồng chéo `eligibility.rs`) không? → **LOẠI / Điều chỉnh ranh giới**.
- Có khả năng chạy **`O(1)` trong `ferro_trade`** và **hội tụ được với GA Prospector** không? → **LOẠI nếu quá nặng hoặc gây vực thẳm fitness**.

### Bước 4: Bảng Đối Chất & Đóng Gói Bàn Giao Cho `/helios-lab`
Trình bày **Bảng Đối Chất Đa Phương Án** (Bản chất — Liên kết toàn project — Ưu điểm — Khuyết điểm / Đánh đổi — Điểm chết biên & Đa thị trường — Ngân sách & Trực giao DNA).

Cuối phản hồi, **đóng gói ngay 2–3 Giả thuyết Ứng viên ($H_1, H_2, H_3$)** sẵn sàng cho **`/helios-lab`** kèm:
- **Thước đo thuần tầng** cần kiểm chứng bằng Python (không lấy PnL gộp làm thước đo mù).
- **Bài test phá hủy bắt buộc** cho từng giả thuyết (nó có thể gãy ở kịch bản nào?).
- **Câu hỏi chốt** để người dùng chọn hướng đưa sang phòng thí nghiệm `/helios-lab` hoặc phản biện sâu hơn.

🛑 **Tiếp theo:** Gõ `/helios-lab` (cho các giả thuyết ứng viên thi đấu & phá hủy nhanh trên Python đa thị trường) | `/helios-debate` (phản biện sâu kiến trúc) | `/helios-solve` (chỉ dùng khi cơ chế đã được kiểm chứng xong).

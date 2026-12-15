---
name: helios-review
description: "Tổng Kiểm Toán Định Hướng & Bất Cập Toàn Hệ Thống Helios (Code-as-Truth + Market-Physics + GEMINI.md Drift Check + 100% DNA Census): Rà soát toàn diện chuỗi ferro_trade -> helios -> bot_engine để phát hiện trượt hướng, bóp DNA, hardcode, đếm nến, fit 1 asset và 8 nhóm bất cập code; lưu báo cáo vào docs/review/."
category: verification
tools: [read_file, write_file, run_command]
---

# Helios Review Protocol (Tổng Kiểm Toán Định Hướng, DNA & Bất Cập Toàn Hệ Thống)

Kỹ năng này được kích hoạt khi người dùng gõ `/helios-review` để đánh giá toàn diện **lý thuyết thực tế + lý thuyết code** của hệ thống Helios và các điểm nối liên quan, kiểm tra xem project có đang **trượt khỏi định hướng `GEMINI.md`** hoặc tích tụ bất cập chồng chéo hay không.

## NGUYÊN TẮC BẤT DI BẤT DỊCH

1. **Lý Thuyết Thực Tế & Code-as-Truth Trước Tiên (Anti-Log-Overfitting):**
   - Đánh giá trực tiếp trên **mã nguồn thật tại commit mới nhất** và **bản chất vật lý thị trường thực tế** (`Market-Physics First`), đối chiếu 1:1 với các trụ cột trong `GEMINI.md`.
   - Tuyệt đối không tin `docs/` cũ hay lời giải thích trước đó nếu khác với code thật.
   - **Mặc định KHÔNG đọc log và đồ thị** để tránh bẫy overfit vào vài lệnh mẫu trên 1 asset/1 phiên chạy. Khi cần số liệu hành vi thực nghiệm, gọi riêng `/helios-autopsy`; chỉ đối chiếu log/đồ thị trong `/helios-review` nếu người dùng chủ động chỉ định kèm đường dẫn log (và chỉ dùng log làm bằng chứng phụ, cấm chế logic chiều theo log).
2. **Zero Siloed Context (Soi Toàn Chuỗi Xuyên Repo):**
   - Bắt buộc truy vết luồng dữ liệu xuyên tầng từ `ferro_trade` (Backtest/Broker/Optimizer) ➔ `helios` (`config/`, `sensors/`, `gatekeeper/`, `scanners/`, `arbiter/`, `risk/`) ➔ `trading_bot` (`prospector_runner`, `helios_bridge`, `paper_trader`, `asset_spec`).
3. **Thẳng Thắn Tuyệt Đối & Không Nể Nang Code Cũ:**
   - Phát hiện lỗi thiết kế, vi phạm `GEMINI.md`, hoặc dấu hiệu trượt hướng phải chỉ thẳng kèm `file:line`, tuyệt đối không vuốt ve hoặc hợp thức hóa miếng vá cũ.

---

## QUY TRÌNH KIỂM TOÁN 4 BƯỚC

### Bước 1: Thu Thập Code-as-Truth Toàn Chuỗi
- Đọc lại Mục 6 của `GEMINI.md` làm chuẩn tham chiếu bắt buộc.
- Đọc mã nguồn thật của các module đang bật và tầng nền:
  - `strategies_backtests/helios/src/config/*.rs` (100% struct DNA + default + bounds).
  - `sensors/`, `matrix/` (nếu có), `gatekeeper/`, các `scanners/` đang bật, `arbiter/`, `risk/`.
  - Các điểm nối ngoài: `ferro_trade/src/backtest/` & `broker/`, `trading_bot/bot_engine/src/optimizer/` & `execution/`.

### Bước 2: Kiểm Toán 5 Trục Định Hướng (`GEMINI.md` Strategic Drift Check)
Chấm rõ từng trục theo 3 mức: **`ĐÚNG HƯỚNG` / `CÓ DẤU HIỆU TRƯỢT` / `VI PHẠM LUẬT`**, kèm bằng chứng `file:line`:

1. **Trục 1 — Universal Đa Tài Sản / Đa Thanh Khoản vs Overfit 1 Asset (`ETHUSDT`):**
   - Logic/ngưỡng có đang ngầm thiết kế vừa vặn cho `ETHUSDT` hay vận hành trung thực trên đa thanh khoản Crypto (`ETH` / `ADA` / `WIF`), Forex (`EURUSD` / `GBPUSD` / `GBPJPY` `0-vol`/thiếu `TakerBuyVolume`), đa đòn bẩy (`20x`, sẵn sàng kiến trúc cho `Nuke`)?
2. **Trục 2 — Logic Hành Vi Chiến Lược vs Chỉnh Trọng Số / Bóp GA:**
   - Hệ thống đang sửa lỗi gốc ở *trading behavior logic* hay đang vá bằng cách vặn trọng số, hạ/nâng ngưỡng tay, hay cắt bớt quyền thích nghi của GA Optimizer (`GEMINI.md` Mục `6.2` & `6.15`)?
3. **Trục 3 — Chống Đếm Nến & Rolling Đa Khung Chuẩn (`GEMINI.md` Mục `6.1`, `6.8`, `6.16`):**
   - Soi toàn bộ biến `*_bars`, `*_hours`, `ffill`, phép vá `sqrt`, hình thái nến `1m` làm chốt chặn cứng `return None;`, hoặc dùng biến vi mô phán quyết cấu trúc vĩ mô và ngược lại.
4. **Trục 4 — Phân Quyền 4 Tầng & Zero Overlap (`GEMINI.md` Mục `6.5`):**
   - Kiểm tra ranh giới `Gatekeeper` → `Scanners` → `Arbiter` → `Risk`: có tầng nào làm thay, ghi đè, kiểm tra lặp lại, hay tự đánh triệt tiêu tầng khác không?
5. **Trục 5 — Cân Bằng Kỹ Nghệ & Quy Trình Thực Nghiệm (`GEMINI.md` Mục `6.12`):**
   - Có đang `over-engineer` (đẻ thêm tầng/cảm biến/DNA thừa) hay `under-engineer` (bỏ trống phanh bảo vệ)? Các chỉnh sửa có bám bản chất thị trường và được kiểm chứng đối chứng trước khi áp dụng không?

### Bước 3: Tổng Kiểm Kê 100% DNA & Hằng Số Hardcode (`DNA & Hardcode Census`)
Đọc toàn bộ `helios/src/config/*.rs` và các hằng số trong tầng tính toán, lập **Bảng Kiểm Kê Đầy Đủ 100% Tham Số** với phân loại bắt buộc:

| Tham số / Hằng số | Vị trí (`file:line`) | Hiện trạng (`DNA [min..max, step]` / `Hardcode`) | Vai trò thật trong code | Phân loại chuẩn |
| :--- | :--- | :--- | :--- | :--- |

Các nhãn phân loại chuẩn (chọn đúng 1 nhãn cho mỗi dòng):
- **`OK (Trực giao, dải rộng, đúng kiểu)`**
- **`BỊ BÓP DẢI / STEP THÔ`** *(kèm lý do tại sao dải hẹp bóp GA ở thị trường/asset khác)*
- **`HARDCODE SAI CHỖ`** *(tham số chỉ báo/ngưỡng thị trường bị đóng đinh thay vì giao cho GA)*
- **`ĐẾM NẾN NGẦM`** *(dùng số nến/giờ cố định trái Mục `6.8`)*
- **`THỪA / TRÙNG / PHANH-GA`** *(chết code, truyền vào config nhưng không nối vào logic, hoặc 2 gen kéo co)*
- **`BẤT BIẾN KINH TẾ HỢP LỆ`** *(chỉ được gán nhãn này cho phí sàn, đệm Ratchet, vốn sàn — Mục `6.2` & `6.13`)*

### Bước 4: Quét 8 Nhóm Bất Cập Code, Đánh Giá Ngõ Cụt Kiến Trúc & Xuất Báo Cáo Vào `docs/review/`
Rà soát toàn chuỗi liên quan theo 8 nhóm:
1. **🗑️ Thừa** (dead code, trường config/DNA không được dùng thật)
2. **🕳️ Thiếu** (khoảng trống edge case, chốt bảo vệ hở, config khai báo nhưng quên truyền)
3. **❌ Sai / Bugs / Lệch Business Logic**
4. **🔀 Sai trách nhiệm** (tầng này làm thay hoặc phá quyết định tầng khác)
5. **📡 Chỉ báo / Tín hiệu sai bản chất hoặc sai khung**
6. **⚔️ Chồng chéo Phanh-Ga & Vá víu lịch sử**
7. **🔗 Dùng chung biến/ngưỡng sai chỗ**
8. **🏷️ Loạn đặt tên & Đặt tên sai bản chất**

**Đánh giá Ngõ Cụt Kiến Trúc & Quyền Đề Xuất Đổi Thiết Kế Từ Gốc (`Architectural Dead-End Trigger`):**
- Sau khi soi đủ lý thuyết thị trường + mã nguồn + 5 trục `GEMINI.md`, với từng module/scanner đang có vấn đề, `helios-review` **BẮT BUỘC phân định rạch ròi** giữa 2 loại:
  1. **`FIXABLE (Sửa được trên kiến trúc hiện tại)`:** Thiết kế gốc đúng bản chất, chỉ bị lỗi cài đặt, thiếu Rolling, hay lệch ngưỡng/DNA.
  2. **`DEAD-END -> REDESIGN VIA /helios-ideate (Ngõ cụt kiến trúc)`:** Bản thân tiền đề hoặc cấu trúc hiện tại sai từ gốc (dù có chỉnh DNA, thay tham số hay vá thêm điều kiện vẫn không thể giải quyết triệt để vấn đề — ví dụ: một scanner như `ClimaxReversal` hay bộ phân loại `Gatekeeper` mà giả định cốt lõi không khớp thực tế thị trường). Khi gặp `DEAD-END`, **CẤM đề xuất vá cục bộ** — phải đề xuất thẳng **đổi hướng thiết kế từ đầu qua `/helios-ideate`** và nêu rõ phạm vi/bài toán cần đập đi xây lại.

**Xuất bản kết quả (Bắt buộc):**
1. **Lưu báo cáo chi tiết vào thư mục `docs/review/` của project đang kiểm toán** (với Helios là `strategies_backtests/helios/docs/review/review_<YYYYMMDD>_<pham_vi>.md`), gồm đủ 4 bước trên, xếp hạng lỗi từ **`P0 (Lệch hướng / Chí mạng)` → `P1 (Chồng chéo / Bóp DNA)` → `P2 (Dọn dẹp)`**, gắn nhãn rõ module nào **`DEAD-END -> /helios-ideate`**, kèm **Thứ tự gỡ rối từ gốc** (không tự ý sửa code khi chưa thảo luận chốt phương án).
2. **Trả lời ngắn gọn trên chat:** Đính kèm link tới file vừa lưu trong `docs/review/`, tóm tắt bảng điểm 5 Trục Định Hướng, con số kiểm kê DNA/Hardcode, Top lỗi P0–P1, danh sách module **Ngõ cụt cần đổi thiết kế từ đầu (nếu có)**, và câu hỏi chốt hướng đi tiếp.

🛑 **Tiếp theo:** `/helios-ideate` (sáng tạo kiến trúc mới cho các module ngõ cụt / cần tái thiết) | `/helios-lab` (kiểm chứng giả thuyết nhanh bằng Python đa thị trường) | `/helios-debate` (đối chất phương án tái thiết kế) | `/helios-autopsy <log_dir>` (nếu cần soi thêm hành vi log thực tế).

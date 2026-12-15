---
name: helios-audit
description: "Hội đồng giám định kỹ thuật độc lập 16 tiêu chí chuẩn GEMINI.md trước khi viết code, tự động so sánh đa phương án, khóa DNA Delta & Anti-Hardcode Ledger, soi chiếu line-level diff, bảo đảm Signal Fluidity, Clean Lineage, DNA Orthogonality và Phân Định Vĩ Mô vs Vi Mô."
category: verification
tools: [read_file, run_command]
---

# Helios Audit Protocol (Hội Đồng Giám Định Kỹ Thuật Độc Lập 16 Tiêu Chí Chuẩn GEMINI.md)

Kỹ năng này được kích hoạt khi người dùng gõ `/audit` hoặc `/helios-audit`.

## NGUYÊN TẮC HOẠT ĐỘNG
1. **Độc Lập Tuyệt Đối & Phản Biện Thù Địch (Hostile Verification Rule):** Không cần người dùng nhắc lại tiêu chuẩn. Đóng vai thanh tra độc lập mặc định coi phương án (kể cả vừa sinh ra từ `/solve` hoặc `/debate`) là **`FAIL`** cho tới khi chứng minh được từng tiêu chí bằng dòng code thật trong codebase và **trích dẫn chính xác điều khoản `GEMINI.md`**.
2. **Soi Chiếu Codebase Thật:** Bắt buộc mở lại toàn bộ các file liên quan trong luồng dữ liệu (Data Lineage) để kiểm tra tính tương thích của biến số, struct và logic hiện có.
3. **Phụng Sự Tiêu Chuẩn `GEMINI.md`:** Mọi phán quyết phải tuân thủ nghiêm ngặt các nguyên lý định lượng tại Mục 6 của `GEMINI.md`. Không cho phép hợp thức hóa hardcode, đếm nến hay thu hẹp dải DNA dưới danh nghĩa "dễ hội tụ" hay "khớp log".

---

## ⚖️ PHẦN 1: BẢNG SO SÁNH ĐA PHƯƠNG ÁN TỰ ĐỘNG (MULTI-OPTION MATRIX)

Trước khi chấm điểm tiêu chí, AI bắt buộc phải lập bảng đối chất sòng phẳng giữa các phương án khả dĩ:

| Tiêu Chí So Sánh | Phương Án Hiện Tại (Codebase) | Phương Án A (Solve/Debate) | Phương Án B (Solve/Debate) | Phương Án C (Solve/Brainstorm) |
| :--- | :--- | :--- | :--- | :--- |
| **Bản chất cơ chế** | ... | ... | ... | ... |
| **Ưu điểm vượt trội** | ... | ... | ... | ... |
| **Khuyết điểm / Chi phí** | ... | ... | ... | ... |
| **Kịch bản biên (Edge Cases)** | Khi nào vỡ trận? | Khi nào vỡ trận? | Khi nào vỡ trận? | Khi nào vỡ trận? |
| **Lưu lượng tín hiệu (Signal Fluidity)** | Có nguy cơ gây flatline? | Có nguy cơ gây flatline? | Có nguy cơ gây flatline? | Có nguy cơ gây flatline? |
| **Ngân sách & Trực giao DNA** | Dùng chung gen? | Độc lập trực giao? | Độc lập trực giao? | Độc lập trực giao? |

Sau khi so sánh, chỉ định rõ **Phương Án Ứng Viên Vượt Trội Nhất** để đưa vào khóa DNA Delta và thẩm định chi tiết 16 chốt chặn dưới đây.

---

## 🧬 PHẦN 1.5: KHÓA KIỂM TOÁN DNA DELTA & CHỐNG HARDCODE / ĐẾM NẾN (BẮT BUỘC NẾU CHẠM CONFIG HOẶC NGƯỠNG)

Nếu phương án có thêm, xóa, đổi `min..max`/`step` của bất kỳ gen DNA nào hoặc thay thế tham số bằng hằng số trong code, AI **BẮT BUỘC** xuất bảng đối chiếu dưới đây trước khi chấm 16 tiêu chí:

| Tham số / Hằng số | Trạng thái Trước (Code hiện tại) | Đề xuất Sau | Lý do vật lý thị trường & Điều khoản `GEMINI.md` | Phán quyết (Hợp lệ / Auto-FAIL) |
| :--- | :--- | :--- | :--- | :---: |

**Quy tắc `Auto-FAIL` bắt buộc (Chốt #6, #9, #14):**
1. **Thu hẹp dải `min..max` DNA** hoặc cắt bước `f64` thô trái Mục `6.15` vì lý do "cho GA dễ hội tụ" → **FAIL #14**.
2. **Hardcode tham số chỉ báo / ngưỡng thị trường** (`period`, `lookback`, `threshold`) mà không phải *Bất biến kinh tế* (phí sàn, đệm Ratchet, vốn sàn — Mục `6.2` & `6.13`) → **FAIL #6 & #14**.
3. **Đếm nến / quy đổi thời gian gượng ép** (`*_bars`, `*_hours` thay cho `Timeframe`/Rolling chuẩn Mục `6.8`) hoặc thiết kế chỉ để vừa 1 asset (`ETHUSDT`) / 1 vài lệnh log mẫu → **FAIL #6, #9, #10**.

---

## 🛡️ PHẦN 2: QUY TRÌNH GIÁM ĐỊNH 16 CHỐT CHẶN BẤT BIẾN

AI mở các file liên quan (kể cả `ROADMAP.md`, `TODO.md` và `notes/*.md` của task) và lập Bảng Đánh Giá 16 Tiêu Chí Toàn Diện:

| STT | Tiêu Chí Giám Định | Câu Hỏi Đánh Giá Theo Chuẩn `GEMINI.md` | Kết Quả (PASS/FAIL) | Luận Cứ & Bằng Chứng Code |
| :---: | :--- | :--- | :---: | :--- |
| 1 | **Root Cause Resolution** | Đã giải quyết tận gốc nguyên nhân gây lỗi chưa hay chỉ vá bề mặt? | [ ] | ... |
| 2 | **Business Logic Fidelity** | Có phản ánh đúng bản chất nghiệp vụ/toán học và không làm hỏng logic hiện có? | [ ] | ... |
| 3 | **Engineering Balance & Anti-Patchwork** | Có cân bằng tối giản (KISS / Occam's Razor) không? Có bị over-engineer (thêm tầng/struct/gen thừa), under-engineer, vá víu chắp vá, hay tạo xung đột Phanh-Ga kéo ngược module/scanner khác không? | [ ] | ... |
| 4 | **Conflict-Free & Playbook Equilibrium** | Có xung đột logic với scanner khác không? Có bảo toàn trạng thái cân bằng đa chế độ theo bối cảnh thực nghiệm (Conditional Multi-Regime Equilibrium - GEMINI.md Mục 6.6 & 6.12) hay làm lệch cán cân đấu thầu? | [ ] | ... |
| 5 | **Edge Case Robustness** | Đã xử lý trọn vẹn mọi tình huống cực đoan (chia 0, NaN, rớt mạng, thiếu nến) chưa? | [ ] | ... |
| 6 | **Zero Magic Numbers & Economic Invariants** | Có bất kỳ hằng số ma thuật tùy tiện nào (0.25, 4.0, đếm nến bói toán) lọt lưới không? Các bất biến kinh tế (Friction, Ratchet Buffer, Capital Floor) đã được bảo toàn trong Core và không bị đưa nhầm vào DNA (GEMINI.md Mục 6.2 & 6.13) chưa? | [ ] | ... |
| 7 | **Codebase Grounding** | Biến số, hàm, struct đề xuất có thực sự tồn tại trong code không? | [ ] | ... |
| 8 | **Line-Level Diff Safety** | Đoạn diff (< 30 dòng) có lỗi ép kiểu, lỗi borrow checker hay panic/hidden unwrap không? | [ ] | ... |
| 9 | **Universal Adaptability & Anti-Fragility** | Công thức có thích ứng đa tài sản & phổ thanh khoản rộng (BTC/ETH dày, Altcoin, Memecoin mỏng có spike 20x / nhiều nến 0-vol / giá siêu nhỏ, Forex `0-vol` thiếu `TakerBuyVolume`, Chứng khoán có Gap), không hardcode timeframe, không siết chặt / không "giòn" khi đổi pha OOS, không bói nến Price Action (GEMINI.md Mục 6.1 & 6.6)? | [ ] | ... |
| 10 | **Empirical Scale, Threshold Sync & Anti-Log-Overfitting** | Phân phối giá trị đầu ra thực tế `[P10, P50, P90]` trên dữ liệu nến thật (1m/MTF) có khớp với dải ngưỡng `threshold` (DNA `min..max`, Gatekeeper) hạ lưu không? Thiết kế có xuất phát từ bản chất thị trường thật (Market-Physics First) thay vì chế công thức/hardcode chiều theo 1 vài lệnh mẫu đơn lẻ trong file log test không? | [ ] | ... |
| 11 | **Coupled Safety & Spec Completeness** | Đã giải quyết 100% yêu cầu trong `ROADMAP.md`/`TODO.md`/`notes/` chưa? Nếu mở khóa luồng tín hiệu ("Ga"), các chốt chặn bảo vệ ("Phanh") tương ứng đã có mặt đồng bộ chưa? | [ ] | ... |
| 12 | **Signal Fluidity & Anti-Freeze Gate** | Có lạm dụng Hard Veto (`return None;`) cho các điều kiện nến/chỉ báo vi mô làm bóp chết dòng lệnh Day Trading không? Đã chuyển sang Hệ số Trừ Điểm Tự Tin Mềm (Soft Penalty Factor $\in [0.1, 0.9]$) để nhường quyền đấu thầu cho Arbiter chưa? | [ ] | ... |
| 13 | **Clean Data Lineage & No Cross-Pollution** | Mỗi biến số/chỉ báo ở tầng Sensors và Matrix có phục vụ đúng MỘT bản chất hiện tượng duy nhất không? Tuyệt đối cấm pha trộn các chỉ báo khác bản chất vào chung một biến số (GEMINI.md Mục 6.5). | [ ] | ... |
| 14 | **Strict Separation of Concerns & DNA Orthogonality** | 1. Scanner có làm thay việc của Risk Manager hay Arbiter không (cấm Scanner tự thẩm định SL/TP hay R:R)? <br/>2. Mỗi gen DNA có phục vụ duy nhất 1 vai trò trực giao (orthogonal) không? Tuyệt đối cấm dùng 1 gen DNA cho 2 mục đích khác nhau (GEMINI.md Mục 6.2 & 6.15). | [ ] | ... |
| 15 | **Macro-Micro Structural Duality** *(MỚI)* | Tầng Vĩ mô (Macro Perception: xu hướng lớn, Regime, kháng cự/hỗ trợ đa khung MTF) và Tầng Vi mô (Micro Execution: dao động ngắn hạn, căn điểm trigger, dynamic SL/TP vi mô) đã được phân định ranh giới độc lập chưa? Tuyệt đối cấm đánh tráo biến số vi mô để phán quyết cấu trúc vĩ mô, và ngược lại (GEMINI.md Mục 6.16). | [ ] | ... |
| 16 | **Continuous GA Fitness & Horizon Separation** *(MỚI)* | Mặt phẳng Fitness của GA có bảo đảm địa hình liên tục (gradient), không tạo vực thẳm bóp nghẹt cá thể không? Hình phạt $N = 0$ có được giới hạn nghiêm ngặt chỉ trong tập In-Sample dài hạn ($T \ge 30\text{ ngày}$) của GA và không lây nhiễm sang đánh trượt hành vi phòng thủ "Biết chờ" ở cửa sổ kiểm chứng OOS ngắn hạn ($T \le 5\text{ ngày}$) không (GEMINI.md Mục 6.3 & 6.10)? | [ ] | ... |

---

## 🏆 PHÁN QUYẾT CUỐI CÙNG

- 🔴 **KHI CÓ BẤT KỲ TIÊU CHÍ NÀO BỊ FAIL:**  
  Xuất **Thẻ Lỗi Kỹ Thuật (Defect Ticket)**:
  * *Tiêu chí bị vi phạm:* (Chỉ rõ số và tên tiêu chí).
  * *Điểm nghẽn cụ thể:* (Dẫn chứng tại sao không đạt trên mã nguồn thực tế).
  * *Yêu cầu cho vòng `/solve` kế tiếp:* (Chỉ dẫn cho Lượt 1 Nhánh A xử lý gọn điểm này, hoặc Nhánh B nếu muốn đột phá toàn diện).
  * 🛑 **Tiếp theo:** Gõ `/solve` (khắc phục thẻ lỗi) | `/gears` (giải thích sâu cơ chế/toán) | `/debate`.

- 🟢 **KHI TẤT CẢ 16 TIÊU CHÍ ĐỀU PASS:**  
  Khẳng định: **PHƯƠNG ÁN ĐẠT CHUẨN NGHIỆM THU TUYỆT ĐỐI (16/16 PASS)**.  
  Xuất bản tóm tắt sẵn sàng cho bước lập kế hoạch (kèm nhắc nhở chạy `/post-check` TRƯỚC KHI COMMIT ngay sau khi code xong).  
  🛑 **Tiếp theo:** Gõ `/plan` (lập kế hoạch viết code & test) | `/gears` (hiểu sâu bánh răng toán học đằng sau).

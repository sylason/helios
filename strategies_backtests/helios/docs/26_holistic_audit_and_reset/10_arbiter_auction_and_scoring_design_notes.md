# 📝 Note Nghiên Cứu & Thiết Kế Dự Phòng: Cơ Chế Chấm Điểm `raw_score` Và Đấu Thầu `Arbiter`

> **Ngày ghi nhận:** 2026-12-10  
> **Trạng thái:** `[DEFERRED TO VÒNG 2+ — GIỮ NGUYÊN CƠ CHẾ ĐẤU THẦU Ở VÒNG 1, CHỈ DỌN CODE CHẾT & TRÙNG LẶP]`  
> **Bối cảnh:** Kết quả kiểm chứng trực tiếp từ chuỗi log lịch sử `2026-11-21` đến `2026-11-29` và thảo luận phản biện kiến trúc toàn hệ thống trước khi chốt `Plan V1-C` (`MomentumIgnition`).

---

## 1. Bằng Chứng Thực Nghiệm Hiện Tại: Ta Có Đủ Cơ Sở Chứng Minh `Arbiter` Đấu Thầu Hiệu Quả Không?

**Kết luận khách quan: CHƯA.**

Khi đối chiếu trực tiếp toàn bộ `6` file `system.log` từ `run_walk_forward_smart_seed_20261121_094448` đến `run_walk_forward_smart_seed_20261129_201013`, thống kê phễu đấu thầu của `Arbiter` cho thấy:

| Thư mục Log | Tổng lượt `[WON]` | `Sole approved proposal` (Chỉ 1 ứng viên) | Đấu thầu đa scanner / `Conflict Deadlock` |
| :--- | :---: | :---: | :---: |
| `run_walk_forward_smart_seed_20261121_094448` | `14` | `14` (`100%`) | `0` |
| `run_walk_forward_smart_seed_20261123_111351` | `36` | `36` (`100%`) | `0` (`0` ticks `Conflict Deadlock`) |
| `run_walk_forward_smart_seed_20261125_143010` | `18` | `18` (`100%`) | `0` (`0` ticks `Conflict Deadlock`) |
| `run_walk_forward_smart_seed_20261126_174652` | `18` | `18` (`100%`) | `0` (`0` ticks `Conflict Deadlock`) |
| `run_walk_forward_smart_seed_20261129_161012` | `14` | `14` (`100%`) | `0` (`0` ticks `Conflict Deadlock`) |
| `run_walk_forward_smart_seed_20261129_201013` | `26` | `26` (`100%`) | `0` (`0` ticks `Conflict Deadlock`) |
| **Tổng cộng** | **`126`** | **`126` (`100%`)** | **`0`** |

### Ý nghĩa thực nghiệm
1. **Những lệnh vào đẹp (MFE cao) trong chuỗi log 21/11–29/11 KHÔNG chứng minh được cơ chế đấu thầu `Arbiter` hoạt động tốt**, bởi vì trong `100%` trường hợp vào lệnh đó, tại cây nến kích hoạt **chỉ có đúng 1 scanner thỏa điều kiện** (`Sole approved proposal`). `Arbiter` thực tế chỉ đóng vai trò chuyển tiếp proposal duy nhất sau khi `Gatekeeper` chia `Regime`.
2. Ta hiện **không có cả bằng chứng khẳng định lẫn bằng chứng bác bỏ** về chất lượng đấu thầu đa scanner của `Arbiter` trên thực tế, nên **không nên sửa cơ chế đấu thầu trong `auction.rs` ngay lúc này** theo suy đoán lý thuyết.

---

## 2. Cơ Sở Chấm Điểm `raw_score` Của Từng Scanner (Trong Bối Cảnh Hệ Thống Helios)

Do **Risk M1 (`Equity Risk-Parity`)** đã tách hoàn toàn việc tính khối lượng lệnh (`Sizing`) khỏi `raw_score`, điểm số của scanner không cần gánh vai "dự đoán % xác suất thắng tuyệt đối để đánh to/nhỏ".

Trong một `Regime` mà `Gatekeeper` đã phân loại, cơ sở hợp lý nhất cho `raw_score` ở Vòng 1 (`MomentumIgnition`) là **Thước đo Độ Đồng Thuận Đa Bằng Chứng (`Soft-AND`)**:
- **Tính trực giao:** Chỉ gộp các trục bằng chứng độc lập (với `MomentumIgnition` là `f_squeeze`, `f_flow`, `f_vol` trên `QuoteVolume LogZ`), không đếm lặp.
- **Tổng hợp công bằng + Phạt đối xứng:** Dùng `convex_combine` để các trục có tiếng nói ngang hàng (tránh công thức cộng dồn phần bù làm trục này che mất việc trục kia bằng `0`), và phạt đối xứng khi bằng chứng đi ngược bản chất (`flow_dir < 0` hoặc `QuoteVolume LogZ < 0`).
- **Ngưỡng sàn thích ứng bằng DNA:** `min_activation_score` nên là tham số Float DNA để GA tự tìm ngưỡng lọc hợp lý theo từng tài sản/đòn bẩy/phí thay vì chốt cứng `0.05`.

---

## 3. Phân Tích Rủi Ro Kiến Trúc Của "Đấu Thầu `raw_score`" Khi Nhiều Scanner Chạy Song Song (Cho Vòng 2+)

Ghi nhận sẵn **4 vấn đề tiềm ẩn** cần theo dõi khi sang Vòng 2+ (lúc mở đồng thời nhiều scanner trong cùng regime):

1. **Lỗi "So Táo với Cam" (`Commensurability Failure`):**
   - `compute_calibrated_confidence` hiện chỉ cắt dưới ngưỡng `min_activation`, không quy đổi điểm về cùng một thang xác suất thắng hay kỳ vọng lợi nhuận (EV). Điểm `0.75` của hai scanner khác bản chất không tương đương nhau.
2. **Bẫy "Lạm phát điểm" trong GA Optimizer (`Prospector`):**
   - Khi GA tối ưu cùng lúc DNA của nhiều scanner, GA có thể vô tình nới tham số để scanner A dễ đạt điểm cao hơn nhằm "cướp lệnh" của scanner B thay vì thực sự chọn kèo có Edge cao hơn.
3. **Xử lý chưa tối ưu hai tình huống trùng thời điểm:**
   - *Cùng hướng (`Long` + `Long`):* `Winner-Takes-All` dựa vào chênh lệch điểm nhỏ của hai công thức không cùng đơn vị, làm cấu trúc SL/R:R phụ thuộc may rủi.
   - *Ngược hướng (`Long` vs `Short`):* Trong cùng 1 regime mà hai scanner kết luận ngược nhau là dấu hiệu tranh chấp vi mô; vào theo bên điểm cao hơn có rủi ro đánh bạc giữa vùng nhiễu.
4. **Ràng buộc 1 vị thế ròng (`ISOLATED Margin` trên `AssetActor`):**
   - Trước khi ghép nhiều scanner, từng scanner bắt buộc phải chứng minh được Edge dương độc lập ở chế độ cô lập (`Isolation-First`).

---

## 4. Kế Hoạch Kiểm Chứng & Phương Án Thay Thế Nếu Vòng 2+ Chứng Minh `Arbiter` Đấu Thầu Kém Hiệu Quả

### A. Dữ liệu cần thu thập khi bước vào Vòng 2+
Khi chạy `walk_forward_smart_seed.rs` với >= 2 scanner cùng `Regime`, cần mở rộng theo dõi trên Telemetry (`DefenseLedger` / Log):
- Số lần phát sinh **đấu thầu thật** (>= 2 proposal hợp lệ ở cùng 1 tick).
- Hiệu suất thực tế (Winrate, PF, Expectancy) của nhóm lệnh **thắng đấu thầu** so với giả lập kết quả của **ứng viên bị `OUTBID`**.
- Số lần xảy ra **xung đột ngược hướng** trong cùng 1 regime và kết quả lệnh vào sau xung đột.
- Dấu hiệu 1 scanner chiếm toàn bộ `WON` bằng cách nâng điểm trung bình lên sát `1.0` trong Champion DNA.

### B. Phương án thiết kế lại dự phòng cho `Arbiter` (`auction.rs`) ở Vòng 2+ (Chỉ kích hoạt khi có bằng chứng)
Nếu thực nghiệm Vòng 2+ chứng minh cơ chế đấu thầu `raw_score` làm giảm chất lượng chọn lệnh hoặc gây xung đột GA, thay `auction.rs` theo **4 nguyên tắc Phân Tầng Rõ Ràng**:

1. **Tách Pha Vi Mô từ gốc (`Mutual Exclusion by Phase`):** Thiết kế điều kiện kích hoạt của từng scanner trong cùng regime sao cho chúng phụ trách các pha khác nhau (ví dụ trong `Trending`: `MomentumIgnition` = vừa thoát nén, `TrendPB` = xu hướng đã mở rộng và hồi về cân bằng) để triệt tiêu phần lớn xung đột ngay từ đầu.
2. **Veto Cứng khi Ngược Hướng (`Conflict Veto`):** Nếu vẫn xảy ra `Long` và `Short` ở cùng 1 tick -> hủy cả hai, đứng ngoài (chấm dứt thi điểm vào lệnh trong vùng tranh chấp). *(Lưu ý: `Gatekeeper 1C-Final` khóa `TrendDirection` đã triệt tiêu sẵn tình huống này cho các scanner thuận xu hướng trong `Trending`).*
3. **Chọn Cùng Hướng bằng Thứ Bậc Đặc Thù (`Specificity / Tactical Priority`) thay vì `raw_score`:** Khi hiếm hoi 2 scanner cùng hướng tại 1 nến, ưu tiên scanner gắn với sự kiện cấu trúc hiếm/đặc thù hơn (hoặc dùng trọng số/thứ tự Playbook theo từng tài sản), không so kè `raw_score` nội bộ.
4. **`raw_score` giữ vai trò duy nhất là `Soft-AND` nội bộ:** Mỗi scanner chỉ dùng `raw_score >= min_activation_score` để tự lọc chất lượng kèo của chính mình trước khi gửi `Proposal` lên `Arbiter`.

---

## 5. Quyết Định Hành Động Hiện Tại (Vòng 1)

- **KHÔNG** thay đổi logic đấu thầu đa scanner trong `auction.rs` ở Vòng 1.
- Tiếp tục tập trung hoàn tất **Plan V1-C (`MomentumIgnition` + dọn code chết/trùng lặp ở `Arbiter` + Telemetry phễu)** -> **Plan V1-D (`WFE` + đồng bộ Sprint 1 Risk)** -> **`/swarm-planner`** -> thực thi Vòng 1 để kiểm chứng thực nghiệm trước.

---

## 6. Phương Án Dự Phòng `M2-B` Cho Bộ Lọc Dòng Tiền Của `MomentumIgnition`

> **Bối cảnh:** Ở Vòng 1 (`Plan V1-C`), `MomentumIgnition` sử dụng phương án **M2-A (Ngưỡng Thẳng Minh Bạch)**:
> - Cổng Volume (Crypto): `current_vol > 0 && raw_vol_z >= vol_z_threshold` (`QuoteVolume LogZ`, dải DNA `[-0.50 .. +3.50]`).
> - Cổng Orderflow (khi có `TakerBuyVolume`): `flow_dir >= min_flow_dir` (`[-0.80 .. +0.50]`).

Nếu kết quả thực nghiệm Vòng 1 cho thấy **M2-A bị giòn** (ví dụ các cú breakout có `QuoteVolume` đột biến cực lớn nhưng bị rớt oan chỉ vì `Orderflow` hụt nhẹ dưới `min_flow_dir`, hoặc ngược lại), chuyển sang **phương án dự phòng `M2-B (Điểm Mềm 2 Trục Dòng Tiền)`**:
1. **Không trộn lại `f_squeeze`** (vì Mảnh 1 đã khóa cứng `prior_mom_squeeze >= squeeze_threshold`), và **không** dùng số ma thuật `0.5` hay lũy thừa `powi(2)` cũ.
2. Chỉ chuẩn hóa **2 trục dòng tiền trực giao**:
   - **Trục Volume (`f_vol`):** quy đổi `raw_vol_z` từ vùng sàn hợp lệ sang `[0.0 .. 1.0]` theo `vol_thresh`.
   - **Trục Orderflow (`f_flow`):** `(flow_dir + 1.0) * 0.5` (quy đổi thẳng từ `[-1.0 .. +1.0]` sang tỷ lệ Taker thuận chiều `[0% .. 100%]`).
3. Tổng hợp bằng `convex_combine(&[f_vol, f_flow], &[1.0, 1.0])` (Forex thiếu Orderflow tự động bỏ qua `f_flow` để chấm thuần trên `f_vol`; Forex `0-vol` cho qua `1.0`).
4. Giữ **1 nơi duy nhất** cắt ngưỡng `raw_score < min_activation_score` (Float DNA `[0.10 .. 0.85]`) tại `Arbiter::compute_calibrated_confidence` để tránh kiểm đúp và để bộ đếm `AuctionStatus::LowConfidence` hoạt động thật.

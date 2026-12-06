# 📝 [NOTES] Ý Tưởng & Định Hướng Thảo Luận: `asset_budget`, Đa Đòn Bẩy (`Base` vs `Nuke`) & Cách Tính `Size`

> **Trạng thái:** `[NOTES — Ý tưởng & Cân nhắc kiến trúc, CHƯA chốt triển khai code]`  
> **Ngày ghi chú:** 2026-12-05  
> **Liên kết báo cáo gốc:** [05_holistic_flaw_scan_helios.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/26_holistic_audit_and_reset/05_holistic_flaw_scan_helios.md)

---

## 1. Bối cảnh ngân sách & Đòn bẩy cơ bản (`Base Leverage`)

* **Phân bổ ngân sách độc lập (`asset_budget`):** Tổng vốn Futures trên sàn (ví dụ `1000$` trên Binance) được chia nhỏ cho từng cặp tiền (ví dụ cấp cho `ETHUSDT` ngân sách `100$` hoặc `60$`). Mỗi cặp tự chịu trách nhiệm tăng trưởng và bảo toàn trong phần ngân sách đó để hướng tới **hiệu ứng lãi kép**.
* **Đòn bẩy cơ bản cố định theo tài sản (`Base Leverage`):**
  * Mặc định đặt cứng trong cấu hình của `trading_bot` cho từng cặp là **`20x`** (hoặc các mức phổ thông cao nhất tầm **`30x` đến `50x`** tùy tài sản).
  * Người dùng có quyền chọn đòn bẩy cao hơn, **nhưng bắt buộc hệ thống phải tự động giới hạn khoảng cách `SL` tối đa có thể chịu được** (ví dụ tại `20x`, trần `SL` an toàn quanh `1.5%` giá để không bị quét gần điểm thanh lý và giữ lỗ tối đa tầm `25%–30% ROE`).

---

## 2. Hai hướng tính `Size` đang cân nhắc cho Tầng Risk

### Hướng 1: Giữ cố định `10%` tiền cọc + Hạ đòn bẩy khi coin biến động to (`Cách C`)
* **Cách vận hành:** Mỗi lệnh giữ nguyên mức cọc `10%` của `asset_budget` (ví dụ `10$` trên `100$`), hưởng lãi kép trực tiếp khi `asset_budget` tăng lên. Khi gặp thị trường hoặc đồng coin biến động quá mạnh vượt trần chịu đựng, **hạ chính nút đòn bẩy cơ bản xuống** (ví dụ từ `20x` xuống `10x` hoặc `5x`) thay vì cố giữ đòn bẩy cao.
* **Điểm mạnh:** Rất đơn giản, dễ kiểm soát giá trị lệnh (`120$` ở `20x` trên vốn `60$` luôn vượt sàn tối thiểu `21$` của Binance).
* **Điểm cần cân nhắc thêm:** Cùng một mức cọc `10%`, lệnh đặt `SL` gần (`0.5%` giá) mất ít tiền hơn hẳn lệnh đặt `SL` xa (`1.5%` giá) → rủi ro từng lệnh không đồng đều bằng Hướng 2.

### Hướng 2: Tự điều chỉnh `Size` theo độ rộng `SL` (`Equity Risk-Parity`) + Trần `10%` cọc
* **Cách vận hành:** Cố định mức lỗ tối đa cho phép trên mỗi lệnh theo phần trăm của `asset_budget` (ví dụ `2.5%` của `asset_budget`), đồng thời vẫn giữ trần tiền cọc không vượt `10%` `asset_budget`. Khi `asset_budget` lớn lên (`100$` → `200$`), quy mô lệnh cũng tự động tăng theo tỷ lệ thuận (**vẫn giữ nguyên hiệu ứng lãi kép**).
* **Điểm mạnh:** Dù `SL` đặt gần hay đặt xa, số tiền lỗ tối đa khi thua của mọi lệnh là **bằng nhau**, giúp đường tăng trưởng vốn mượt mà và an toàn hơn về dài hạn.
* **Điểm cần cân nhắc thêm:** Ở vốn quá nhỏ (`60$`) kết hợp với đòn bẩy thấp hoặc `SL` rộng, giá trị lệnh sau khi bị thu nhỏ có thể chạm ngưỡng tối thiểu `21$` của Binance nếu không có trần `SL_Ceiling` đi kèm.

---

## 3. Ý tưởng tương lai: Lệnh "Nuke" (`Max Asset Leverage` cho cơ hội cực đẹp)

* **Ý tưởng:** Không dùng một mức đòn bẩy cứng cho 100% mọi tình huống. Trong tương lai, đối với các **lệnh "Nuke"** — những tín hiệu đến từ Scanner đặc thù khi hội tụ **điều kiện phân tích cực kỳ hoàn hảo, độ tin cậy rất cao** — hệ thống sẽ tạm thời nâng đòn bẩy lên mức tối đa cho phép của cặp tiền đó (`max_asset_leverage`).
* **Quy tắc hoàn nguyên (Mandatory Leverage Reset):** Ngay sau khi lệnh Nuke kết thúc (đóng vị thế hoàn toàn), **đòn bẩy phải được trả ngay về `Base Leverage` (`20x` hoặc mức cơ bản đã cấu hình)** để giao dịch bình thường các lệnh kế tiếp.
* **Lưu ý & Rủi ro cần thảo luận kỹ trước khi thiết kế sau này:**
  1. Ở chế độ `Isolated Margin` với đòn bẩy kịch khung (`100x–125x` trên Binance), khoảng cách từ giá vào lệnh tới giá thanh lý của sàn rất hẹp (chỉ khoảng `0.3%–0.4%` giá). Nếu giữ nguyên `10%` tiền cọc trên vị thế Nuke, mọi điểm `SL` đều bắt buộc phải nằm rất sát và đối mặt rủi ro trượt giá khi có râu giật nhanh.
  2. Cần bàn kỹ cả cơ chế thực thi trên sàn thật (`LiveEngine` phải gọi API đổi `leverage` trước khi vào lệnh Nuke, xác nhận vị thế đang `Flat` sạch sẽ mới được đổi đòn bẩy, và đảm bảo đổi lại `Base Leverage` ngay cả khi bot restart hoặc rớt mạng giữa chừng).
  3. Cần chứng minh rõ tiêu chuẩn "tín hiệu hoàn hảo" bằng kiểm thử thực nghiệm OOS (tránh trường hợp như log Round 5: các lệnh có điểm tự tin `0.90–0.98` của `ReversalScanner` lại thua trắng `100%`).

---

## 4. Vị trí trong lộ trình hiện tại

* Ghi chú này sẽ được đưa ra mổ xẻ và chốt chính thức khi quay lại **Bước 3 (Tầng Risk & Cầu nối Bot)** theo lộ trình **Hướng B** (`Tầng 1 Chỉ báo & Gatekeeper` → `Tầng 2 Scanners & Arbiter` → `Tầng 3 Risk & Bot`).

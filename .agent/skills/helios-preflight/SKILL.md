---
name: helios-preflight
description: "Kiểm định 10 Chốt Chặn Sinh Tử Trước Khi Chạy Live/Demo (Binance Futures Pre-Flight Checklist): Kiểm toán an toàn vốn allocated_capital, ISOLATED Margin, làm tròn tick_size/step_size, MIN_NOTIONAL, Cloud STOP_MARKET bằng MarkPrice, Emergency Close và WeightMonitor."
category: verification
tools: [read_file, run_command]
---

# Helios Pre-Flight Protocol (Kiểm Định An Toàn Trước Giờ G Bật Live/Demo)

Kỹ năng này được kích hoạt khi người dùng gõ `/preflight` (hoặc `/helios-preflight`, `/safety-check`) trước khi kết nối API key và kích hoạt bot chạy trên môi trường tiền thật hoặc Live Demo (Testnet/Small Capital).

## NGUYÊN TẮC AN TOÀN TỐI THƯỢNG
1. **Không Bao Giờ Đặt Cược Toàn Bộ Ví Cho 1 Cặp Tiền:** Tuyệt đối cấm lấy `available_balance` toàn ví Binance để tính khối lượng vị thế.
2. **Không Vị Thế Nào Được Phép Không Có Stop Loss Sàn:** Nếu đặt/dời Cloud Stop Loss thất bại, phải kích hoạt đóng lệnh khẩn cấp (`Emergency Market Close`) ngay lập tức.
3. **Miễn Nhiễm Với Râu Quét Ảo:** Mọi lệnh Algo Stop Loss bắt buộc dùng giá đánh dấu `MarkPrice`.

## BẢNG KIỂM TRA 10 CHỐT CHẶN SINH TỬ TRƯỚC GIỜ G

AI bắt buộc phải mở các file thực thi tương ứng trong `trading_bot/bot_engine/src/execution/` và `controller/` để rà soát:

| STT | Chốt Chặn An Toàn | File Cần Kiểm Tra | Tiêu Chuẩn Bắt Buộc Trong Code | Kết Quả (PASS/FAIL) |
| :---: | :--- | :--- | :--- | :---: |
| 1 | **Cô lập vốn cấp phát** | `live_engine.rs` | `usable_capital = allocated_capital.min(available_balance)`. Không bao giờ all-in cả ví. | [ ] |
| 2 | **Chế độ Ký quỹ & Đòn bẩy** | `live_engine.rs` | Thiết lập rõ ràng `MarginType::ISOLATED` và `leverage` (ví dụ 20x) khi khởi tạo asset. | [ ] |
| 3 | **Cloud SL bằng MarkPrice** | `order_executor.rs` | Lệnh `STOP_MARKET` phải dùng `WorkingTypeEnum::MarkPrice` và `closePosition: true`. | [ ] |
| 4 | **Nguyên tử SL & Emergency Close**| `live_engine.rs` | Khi dời SL: Hủy SL cũ -> chờ 150ms -> Retry 3 lần đặt SL mới. Nếu thất bại sau 3 lần -> Bắn lệnh Market Close vị thế ngay. | [ ] |
| 5 | **Tiếp quản vị thế an toàn** | `live_engine.rs` | Cơ chế Adopt & Protect: Khi khởi động lại bot, không tự ý xả bừa vị thế có sẵn mà phải gắn ngay SL bảo vệ. | [ ] |
| 6 | **Làm tròn khối lượng (Step Size)** | `order_executor.rs` | Dùng `Floor Rounding` theo `step_size` từ `MarketFilter` (chống lỗi `-2019 Margin Insufficient`). | [ ] |
| 7 | **Sàn giá trị lệnh tối thiểu** | `live_engine.rs` | Kiểm tra giá trị vị thế $\ge \text{MIN\_NOTIONAL}$ (Binance yêu cầu $\ge \$20$, hệ thống đặt sàn an toàn $\ge \$21$). | [ ] |
| 8 | **Timeout Cờ Khóa Đặt Lệnh** | `live_engine.rs` | Cờ `is_submitting_order` phải có Watchdog Timeout 5 giây tự giải phóng chống kẹt khóa vĩnh viễn khi rớt mạng. | [ ] |
| 9 | **Kiểm soát Hạn ngạch API** | `weight_monitor.rs` | `WeightMonitor` có đặt chỗ nguyên tử (Pre-reservation) và tự động lùi lũy thừa khi gặp mã `HTTP 429 / 418`. | [ ] |
| 10 | **Chống vào lại cùng nến** | `asset_actor.rs` | `Same-Bar Re-entry Guard`: Sau khi vừa cắn SL/TP trong nến hiện tại, cấm mở lại lệnh ngay trên cùng cây nến đó. | [ ] |

## PHÁN QUYẾT PRE-FLIGHT
- 🔴 **NẾU CÓ BẤT KỲ CHỐT CHẶN NÀO FAIL:**  
  Cảnh báo đỏ: **TUYỆT ĐỐI CẤM BẬT LIVE/DEMO**. Liệt kê rõ chốt chặn bị vi phạm và file cần sửa trước.
- 🟢 **KHI TẤT CẢ 10/10 PASS:**  
  Xác nhận: **HỆ THỐNG ĐẠT CHUẨN AN TOÀN ĐẶT LỆNH THỰC TẾ**. Sẵn sàng kích hoạt với vốn nhỏ thử nghiệm.

🛑 **Tiếp theo:** Gõ `/autopsy <log_dir>` (khi theo dõi log chạy) | `/post-check` | `/compass`.

---
name: helios-autopsy
description: "Giải phẫu toàn diện Log chạy thực nghiệm (walk_forward_smart_seed, paper_forward_test, live): Bóc tách 7 khối Telemetry, tiến trình vốn Re-Opt, Capital Defense Matrix, Order Approved/Veto Cards, hành vi Risk/Trailing/Cooldown/WFE và truy vết thẳng về dòng code gây lỗi."
category: verification
tools: [read_file, run_command]
---

# Helios Log Autopsy Protocol (Giải Phẫu Toàn Diện Log Thực Nghiệm & Telemetry)

Kỹ năng này được kích hoạt khi người dùng gõ `/autopsy <đường_dẫn_thư_mục_log_hoặc_file_log>` hoặc `/helios-autopsy`.

## NGUYÊN TẮC HOẠT ĐỘNG
1. **Không Đọc Lướt Cảm Tính:** Bắt buộc dùng công cụ đọc/lọc toàn bộ các bảng thống kê trong `summary_report.txt` và `terminal_full.log` của phiên chạy.
2. **Tập Trung Vào Hành Vi & Cây Quyết Định Thực Tế:** Giải thích rõ hệ thống đã hành xử thế nào (khi nào thắng, khi nào thua, nhánh `if-else` nào đã mở/chặn lệnh) bằng con số cụ thể từ log, sau đó mới chỉ vào dòng code gây ra hành vi đó.

## QUY TRÌNH GIẢI PHẪU 7 KHỐI DỮ LIỆU TRONG LOG

### Khối 1: Đường Cong Vốn & Điểm Gãy (`📊 CUMULATIVE PAPER REPORT`)
- Lập bảng tiến trình qua từng mốc **`Period: Re-Opt Update`**:
  * `Time Window` | `Balance ($)` | `Net PnL ($ & %)` | `Trades (Win/Loss)` | `Win Rate (%)` | `Max DD (%)`.
- Chỉ đích danh **Điểm Gãy (Inflection Point)**: Chu kỳ Re-Opt nào hệ thống đạt đỉnh và từ chu kỳ nào bắt đầu trượt dốc thua lỗ?

### Khối 2: Sổ Cái Phòng Thủ Vốn (`🛡️ CAPITAL DEFENSE MATRIX: OBSERVABILITY & AUDIT LEDGER`)
- Bóc tách phân bố `%` thời gian của 6 chế độ `MarketRegime` (`Trending`, `RangeBound`, `Breakout`, `TurbulentChaos`, `VolatilityFlatline`, `DataAnomaly`).
  * Cảnh báo ngay nếu bất kỳ chế độ bảo vệ nào bị liệt `0.0%` (ví dụ `TurbulentChaos = 0.0%`) hoặc chiếm tỷ lệ bất thường.
- Thống kê các chốt chặn VETO:
  * Số lần `Gatekeeper` chặn (`ChaosWhipsaw`, `MacroFlatline`, `MicroFlatline`).
  * Số lần `TrendPB` bị chặn bởi `ChopZone` / `BoundaryGuard`.
  * Số lần `SniperGuard` / `LiquidationGuard` can thiệp hoặc kẹp SL (`CLAMPED: HARD ROE CAP 15%` / `PLAYBOOK CAP`).

### Khối 3: Kiểm Toán Thẻ Quyết Định Vào Lệnh & Từ Chối Lệnh (`🎯 QUANT DECISION TELEMETRY: ORDER APPROVED` & `🛑 VETO CARD`)
- Trích xuất mẫu các lệnh Thắng điển hình và các chuỗi lệnh Thua liên tiếp từ thẻ `ORDER APPROVED`:
  * **Tầng `MarketMatrix` lúc vào lệnh:** Giá trị thực tế của `KAMA_Slope_ATR`, `Chaos_Index`, `Squeeze_Intensity`, `Trend_Strength (ADX)`, `BB_Width`.
  * **Tầng `Sensors` lúc vào lệnh:** Giá trị `Price_Z`, `Vol_Z`, `RSI`, `Stoch K/D`, `MFI`, `CLV`.
  * **Tầng `Arbiter Auction`:** Điểm `Raw Score` vs `Confidence` giữa các Scanners; tại sao Scanner chiến thắng lại được duyệt (có bị lạm phát điểm hay vào lệnh khi `Price_Z` / `KAMA_Slope` chưa đủ điều kiện không?).

### Khối 4: Giải Phẫu Hiệu Suất Từng Playbook (`📈 [PAPER TRADER FINAL SUMMARY] TỔNG HỢP TOÀN BỘ GIAO DỊCH`)
- Kẻ bảng phân rã kết quả theo từng Scanner (`TREND_PB`, `REVERSAL`, `ABSORPTION`, `MOMENTUM_IGN`, `RANGE_OSC`, `ANOMALY`) và theo chiều `Long` vs `Short`:
  * `Scanner` | `Số lệnh` | `Win Rate` | `Avg Win ($)` | `Avg Loss ($)` | `Net PnL ($)` | `Nhận định hành vi`.
- Chỉ rõ hiện tượng **Mất Cân Bằng Playbook** (ví dụ: Scanner thuận xu hướng bị tê liệt `0 lệnh`, trong khi Scanner bắt đảo chiều cào lệnh liên tục).

### Khối 5: Hành Vi Quản Trị Rủi Ro (`RiskManager` Trailing, TP, Stagnant, Break-Even) & `Cooldown`
- Phân tích nguyên nhân đóng lệnh trên toàn bộ các giao dịch:
  * **Chết ngay tại `Initial Hard SL`:** Do bắt dao rơi ngược sóng vĩ mô hay do đặt SL quá hẹp?
  * **Hành vi `Trailing Stop` (Break-Even, Tier 1, Tier 2):** Có bao nhiêu lệnh đã có lãi khá (ROE 6%–19%) nhưng không được khóa lời rồi quay đầu chạm SL âm?
  * **Hành vi `Take Profit` & `Stagnant Exit`:** Có bị cắt non lệnh đang gồng lãi do `Stagnant Exit` hoặc chốt lời quá sớm không đủ bù phí sàn không?
  * **Hành vi `Exponential Cooldown`:** Sau chuỗi lệnh thua liên tiếp, `AssetActor` có kích hoạt nghỉ ngơi đúng thiết kế không?

### Khối 6: Sức Khỏe Bộ Tối Ưu `ProspectorRunner` & Cổng `WFE Gate`
- Thống kê qua các chu kỳ Re-Opt: Bao nhiêu lần `SOLID PASS` (Hot-Swap DNA mới thành công) vs bao nhiêu lần `REJECTED`?
- Kiểm tra bệnh **Zombie DNA**: Hệ thống có bị kẹt dùng lại một bộ DNA cũ suốt nhiều chu kỳ liên tiếp trong khi cấu trúc thị trường đã đổi chiều không?

### Khối 7: Truy Vết Nguyên Nhân Code (`git diff`) & Chỉ Định Task Khắc Phục
- Đối chiếu trực tiếp các triệu chứng ở Khối 1–6 với các commit gần nhất (`git log -n 5`) và mã nguồn thực tế.
- Lập bảng kết luận: **Triệu chứng trong Log ➔ Dòng code gây lỗi ➔ Mã Task ID trong `ROADMAP.md` / `TODO.md` cần thực hiện ngay**.

🛑 **Tiếp theo:** Gõ `/verify <Task_ID>` | `/gears` (hiểu sâu cơ chế/toán đằng sau lỗi) | `/debate` (tranh luận hướng xử lý).

---
name: helios-scanner-design
description: "La bàn chuyên môn thiết kế/tái cấu trúc TỪNG Tactical Scanner một cho Helios V3 từ bước thảo luận bản chất đến trước khi lập /plan: 1 scanner/lần, chống chồng chéo giữa các scanner cùng regime (Trending/RangeBound), quyết định Long/Short Có/Không sắc nét, Universal (Crypto + Forex + Chứng khoán + tài sản OHLCV tương tự), Pure init() Sensors, và cân chỉnh dải/step DNA."
category: architecture
tools: [read_file, run_command, ask_question]
---

# Helios Scanner Design Standards (1 Scanner / Lần)

Kích hoạt skill này khi bắt đầu thảo luận thiết kế mới hoặc tái cấu trúc một Tactical Scanner trong `helios` (`MomentumIgnition`, `AbsorptionScout`, `RangeOscillator`, `ClimaxReversal`, `TrendPullback`).

> **Ranh giới vận hành:** Skill này tập trung hoàn toàn vào **tư duy bản chất & tiêu chuẩn kỹ thuật của Scanner**. Người dùng sẽ tự kích hoạt `/helios-solve`, `/helios-debate`, `/helios-audit`, `/plan`, `/helios-post-check` theo nhu cầu để tránh chồng lấn giữa các skill.

---

## 1. 5 Nguyên Tắc Bất Biến Khi Thiết Kế Một Scanner

1. **Strict 1-Scanner-Per-Stage (Từng Scanner Một):**
   - Tuyệt đối chỉ xử lý **01 Scanner** trong một chặng/phiên. Khi kết thúc, luôn liệt kê đúng thứ tự các scanner còn lại (kể cả `TrendPullback`).
2. **Không Chồng Chéo Logic Giữa Các Scanner Cùng Regime (Non-Overlapping Boundaries):**
   - Dù thực tế thị trường có lúc chuyển pha đan xen, tại một cây nến xác định, điều kiện vào lệnh **Long / Short** của mỗi scanner phải có ranh giới **Có / Không (`Some` / `None`)** sắc nét và đúng bản chất thế đánh.
   - Khi thiết kế bất kỳ scanner nào, **BẮT BUỘC đọc các scanner cùng Regime trong `src/arbiter/eligibility.rs`** để chứng minh chúng không bắn trùng cùng một cơ hội với logic na ná nhau:
     * *Cùng `Trending`:* `TrendPullback` vs. `MomentumIgnition`.
     * *Cùng `RangeBound`:* `RangeOscillator` vs. `AbsorptionScout` vs. `ClimaxReversal` vs. `MomentumIgnition`.
3. **KISS & Đúng Chức Năng Ngoài Đời Thực:**
   - Scanner chỉ làm đúng 2 việc: **(a) nhận diện đúng thời điểm thế đánh** và **(b) tránh rủi ro trực tiếp của thế đánh đó**, xuất `raw_score` liên tục `[0, 1]` cho `Arbiter` đấu thầu.
   - Không làm thay việc của `Gatekeeper` (cấm trade vĩ mô/bão), `Arbiter` (R:R tổng quát) hay `RiskManager`.
   - Tránh suy luận phủ định chồng nhiều lớp `if ... return None` tự đá chân nhau gây liệt `0` lệnh; dùng điều kiện định danh đồng pha + **Soft Score / Soft Penalty** mượt (không tạo vách đá nhân tạo).
4. **1 Bản Universal Cho Mọi Thị Trường (Crypto + Forex + Chứng Khoán + Hàng Hóa + ...):**
   - Hoạt động đồng nhất trên mọi tài sản có dữ liệu `OHLCV` (Crypto Futures/Spot, Forex, Chứng khoán, Chỉ số, Vàng/Hàng hóa...).
   - Nếu tận dụng dữ liệu vi cấu trúc sàn (như `TakerBuyVolume`), **chỉ kiểm tra và tiền tính toán 1 lần duy nhất tại `strategy.rs::init()` -> `SensorManager::init_sensors()`**. Khi thị trường không có cột này, giữ mảng rỗng và trả `f64::NAN` ở `O(1)` trong `next()`, **tuyệt đối không pha tạp hình học nến (`CLV`) vào cảm biến `Orderflow`**.
5. **Chú Thích Rõ Mục Đích Chức Năng:**
   - Mọi hàm mới và từng bước logic chính trong Scanner đều phải có comment giải thích rõ **mục đích nghiệp vụ/hành vi thị trường** để người đọc dễ kiểm soát.

---

## 2. Checklist Thảo Luận Trước Khi Người Dùng Gõ `/solve` Hoặc `/plan`

1. **Đọc Codebase Thực Tế (Data Lineage):**
   - Đọc file Scanner mục tiêu, struct config trong `src/config/tactical.rs`, các cảm biến dùng trong `src/config/indicators.rs` & `src/sensors/`, bảng phân quyền trong `src/arbiter/eligibility.rs`, và các scanner cùng Regime.
2. **Bóc Tách 4 Điểm Trực Diện (Thân Thiện ADHD):**
   - *Ngoài đời thực:* Thế đánh này xảy ra khi nào và sợ rủi ro nào nhất?
   - *Ranh giới ngang:* Có giẫm chân hay trùng điều kiện với scanner nào cùng `Trending` / `RangeBound` không?
   - *Ranh giới dọc & Over-engineer:* Có dùng chỉ báo trễ pha (gây lỡ `1m` edge khi MTF chưa đóng nến), điều kiện tự mâu thuẫn, hay làm thay `Arbiter`/`RiskManager` không?
   - *DNA & Hardcode:*
     * Các gen còn lại phải mở dải `min..max` đủ rộng cho đa tài sản (`Crypto/Forex/Stocks`), đồng bộ `.clamp(...)` bên trong `scan()`.
     * Cân chỉnh `step` giữ số bước `(max - min) / step` quanh **10–25 bước** để `Prospector::SubspaceSplit` không bị dồn chia vào 1 chiều.
     * Chỉ ra thẳng các trường hardcode (nếu còn nằm ở `Risk/Trailing` để hẹn `// TODO` sang chặng Risk).
3. **Hội Thoại Chốt Từng Điểm (Khi Còn Điểm Mơ Hồ):**
   - Hỏi từng câu ngắn gọn (có đề xuất rõ ràng) cho đến khi thống nhất hoàn toàn cách xử lý, để người dùng chủ động gọi tiếp `/helios-solve`, `/helios-debate`, `/helios-audit`, hoặc `/plan`.

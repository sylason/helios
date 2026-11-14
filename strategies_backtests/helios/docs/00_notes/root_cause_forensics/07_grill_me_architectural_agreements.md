# 🎯 Biên Bản Thống Nhất Thiết Kế Kiến Trúc Sau Phản Biện (/grill-me #07)
*(Architectural Consensus: Dual-Terrain Ratchet, Anti-Stale Cleanup, Anti-Falling Knife Scanners, and Instant Velocity Regime Switch)*

> **Bối cảnh:**
> Sau phiên phỏng vấn đối chất chuyên sâu (`/grill-me`) 4 nhánh thiết kế, toàn bộ các mâu thuẫn giữa Trailing SL và Ratchet, các nghịch lý bắt dao rơi ở Scanners, và độ trễ chuyển pha của Gatekeeper/Arbiter đã được giải quyết dứt điểm và thống nhất 100% về mặt toán học và nghiệp vụ vi cấu trúc thị trường.

---

## 🏛️ 1. TỔNG HỢP 4 QUYẾT ĐỊNH THIẾT KẾ CỐT TỬ (THE 4 PILLARS)

### 🌟 Trụ Cột 1: Hệ Thống Khóa Lời & Trailing SL Tác Chiến Hai Địa Hình (`Dual-Terrain Ratchet Architecture`)
- **Vấn đề đã giải quyết:** Bảng `calculate_tiered_profit_floor_roe` hardcode `% ROE` cứng (`+6%, +10%, +18%...`) làm cho ở đòn bẩy `20x -> 100x`, giá vừa nhích `0.15% - 0.40%` đã bị đóng cọc SL sát nút, cắt cổ lệnh trước khi `ATR Trailing` kịp làm việc.
- **Giải pháp thống nhất:** Tự động nhận diện thẻ `trade.tag` để phân 2 địa hình độc lập:
  1. **Địa hình Hộp Hẹp (`RangeBound`: `RangeOsc`, `Reversal`, `Absorption`):**
     - Áp dụng **`Box-Progress Ratchet`**:
       + Khi giá đi được **`40%–50%` quãng đường hộp** (chạm trung điểm `POC` hoặc đạt `be_atr_trigger_range/absorption` $\approx 0.8 - 1.2\text{ ATR}$): Đẩy SL lên **`Net Break-Even` (+ phí sàn + `be_buffer_atr`)** $\implies$ **Bảo toàn 100% không bao giờ lỗ ngược** khi giá chạm `POC` dội ngược lại!
       + Khi giá tiến sát biên đối diện (**`65%–80%` quãng đường hộp**): Siết dây xích Trailing cực chặt (`tsl_atr_tight` $\to$ `tsl_buffer_floor_atr`) để khóa **`60%–75%`** thành quả.
       + Vẫn giữ chốt chặn `suggested_tp` tại mép hộp đối diện để chốt lời chủ động.
  2. **Địa hình Sóng Mở (`Trending` & `Breakout`: `TrendPullback`, `MomentumIgnition`):**
     - Áp dụng **`Elastic Wave Trailing`**:
       + Dùng đơn vị `ATR` / `R-Multiple` (thoát khỏi vùng nhiễu khởi tạo $\ge 1.8 - 2.5\text{ ATR}$ mới kéo SL hòa vốn).
       + Giữ khoảng thở rộng (`tsl_atr_normal` / `tsl_atr_loose`) khi sóng đang tạo đỉnh mới khỏe mạnh.
       + Khi bị **"Stale"** (ngâm vốn quá giờ) hoặc xuất hiện xung lực cạn kiệt ngược chiều: Tự động co rút dây xích về `tsl_buffer_floor_atr` để khóa thành quả.

---

### 🧹 Trụ Cột 2: Dọn Sạch & Hợp Nhất Hệ Thống Risk Trong `src/risk/trailing.rs`
- **Vấn đề đã giải quyết:** `trailing.rs` đang chứa 7 mảnh ghép đắp chồng lên nhau, làm chết 8 gen DNA `be_atr_*`, trong khi bảng `% ROE` hardcode dẫm đạp lên `ATR Trailing`.
- **Giải pháp thống nhất:**
  1. **Xóa bỏ hoàn toàn** bảng hardcode `% ROE` (`0.06, 0.10, 0.18, 0.35`) trong `calculate_tiered_profit_floor_roe`.
  2. **Nối lại dây điện cho 8 gen DNA `be_atr_trigger_*` và `be_buffer_atr_*`** (đã chia sẵn cho `Trend`, `Range`, `Absorption`, `Volatile`) kết hợp `structural_poc_dist` (giữa hộp `POC`) và `Mega Trend DNA`.
  3. **Xóa bỏ dòng 322–327 trong `trailing.rs`**: Không để code tự ý kẹp SL cấu trúc lùi về `entry_price * (1.0 - playbook_max_sl_roe / leverage)` ngay nến xanh đầu tiên.
  4. **Chuẩn hóa Chống Stale:**
     - Với `MomentumIgnition`: Nâng `stagnation_exit_bars` từ `4` nến lên `10–15` nến 1m (hoặc theo nhịp nến 5m/15m) để không bị tự cắt máu trong các nhịp retest bình thường.
     - Với `Stagnant Capital Release`: Giữ nguyên chức năng giải phóng vốn ngâm nhưng tính theo đơn vị `ATR/R-Multiple` thay vì ngưỡng hardcode `+5% ROE`.

---

### 🛡️ Trụ Cột 3: Phẫu Thuật 4 Tactical Scanners — Triệt Tiêu Bản Năng Bắt Dao Rơi
- **Vấn đề đã giải quyết:** Lỗi Tautology ở `reversal.rs`, trễ pha KAMA ở `trend_pb.rs`, gia tốc dương trên vận tốc âm ở `absorption.rs`, và trôi biên hộp ở `range_osc.rs`.
- **Giải pháp thống nhất:**
  1. **`reversal.rs` (Sửa dòng 120 & 178):**
     - Sửa lỗi Tautology: Thay `floor_held = low_price >= prev_low || clv >= min_clv;` thành kiểm tra Wyckoff Spring thực chất:
       $$\text{floor\_held} = (\text{low} \ge \text{prev\_low}) \quad \lor \quad (\text{low} < \text{prev\_low} \ \land\ \text{close} > \text{prev\_low})$$
     - Neo SL theo cực trị cả cụm 2 nến: `suggested_sl = low.min(prev_low) - buffer`.
  2. **`trend_pb.rs`:**
     - Đổi `slope_period = 1` tức thời cho `kama_slope` để khi KAMA gãy dốc là tắt cầu dao Long ngay.
     - Chuyển `wave_cmo` và `cmf_trend` sang kiểm tra **đạo hàm hồi phục ($\Delta \text{CMO} > 0$)** thay vì dùng ngưỡng âm cắt cứng triệt tiêu nhịp hồi đẹp.
  3. **`absorption.rs`:**
     - Thêm điều kiện chặn vận tốc rơi tự do: `curr_kama_slope >= -max_adverse_slope` (cấm bắt khi KAMA đang cắm đầu dốc đứng dù gia tốc có dương).
     - Thu hẹp về độc quyền `RangeBound`.
  4. **`range_osc.rs`:**
     - Thêm chốt chặn VETO độ phẳng trục hộp: `kama_slope.abs() <= max_adverse_slope` (cấm tuyệt đối bắt đáy Long khi KAMA dốc xuống $> 0.15$).
     - Neo chu kỳ hộp tối thiểu $\ge 2$ giờ để chống trôi biên `Rolling Box Amnesia` trong các đợt rỉ máu.

---

### ⚡ Trụ Cột 4: Cơ Chế Bẻ Pha Tức Thời Bằng Vận Tốc Vi Mô (`Instant Velocity Regime Switch`)
- **Vấn đề đã giải quyết:** `Gatekeeper` bị trễ 30–90 phút khi dùng `ADX/ER` MTF, khiến nửa đầu con sóng sập lại dán nhãn nhầm là `RangeBound` và thả `RangeOsc/Reversal` ra bắt dao rơi cản đầu xe tăng.
- **Giải pháp thống nhất:**
  - Bổ sung cơ chế **Bẻ Pha Khẩn Cấp (Emergency State Override)** ngay tại `gatekeeper/regime.rs`:
    $$\text{Nếu } |\text{kama\_slope\_atr}| \ge 0.35 \quad \lor \quad (|\text{price\_z\_score}| \ge 2.0 \ \land\ \text{vol\_ratio} \ge 2.0)$$
    $$\implies \mathbf{KHÔNG\ ĐƯỢC\ PHÉP\ GÁN\ NHÃN\ RangeBound!}$$
  - Lập tức chuyển trạng thái sang **`Breakout` hoặc `Trending`**, tự động khóa cứng `RangeOsc` và `ClimaxReversal`, mở đường cho `MomentumIgnition` đánh thuận chiều bứt phá!

---

## 🗺️ 2. ÁNH XẠ VÀO LỘ TRÌNH 18 TASKS (CRITICAL PATH MAPPING)

| Trụ Cột Thiết Kế Đã Chốt | Mã Task Trong `FORENSIC_ROADMAP_AND_TODO.md` | Module Mã Nguồn Tác Động |
| :--- | :--- | :--- |
| **Bảo Toàn SL Cấu Trúc & Dynamic De-leverage** | `TASK-FORENSIC-01` | `src/strategy.rs`, `src/risk/clamp.rs`, `src/risk/sizing.rs` |
| **Đồng Bộ Cooldown & Chặn Nhồi Cùng Nhịp** | `TASK-FORENSIC-02` | `src/config/risk.rs`, `src/strategy.rs` |
| **Instant Velocity Regime Switch & Chuẩn Hóa Arbiter** | `TASK-FORENSIC-03, 04, 08` | `src/arbiter/ev_hurdle.rs`, `src/gatekeeper/shock.rs`, `regime.rs` |
| **Thay `kama_slope` bằng Lực Định Hướng `(DI+ - DI-)/100` (`A1/A2/A3`)** | `TASK-FORENSIC-05` | `src/sensors/`, `src/matrix/`, `src/config/tactical.rs`, `src/scanners/` |
| **Phẫu Thuật 4 Scanners Chống Bắt Dao Rơi** | `TASK-FORENSIC-06, 07, 12, 13, 14, 15` | `src/scanners/` (`reversal`, `trend_pb`, `absorption`, `range_osc`) |
| **Hợp Nhất Dual-Terrain Ratchet & Dọn Sạch Trailing** | `TASK-FORENSIC-09, 10, 11` | `src/risk/trailing.rs`, `src/config/risk.rs` |
| **Dọn DNA Rác & Sửa Hố Đen Warmup OOS** | `TASK-FORENSIC-17, 18` | `src/config/`, `prospector_runner.rs` |

---

## 🔒 3. CẬP NHẬT THỎA THUẬN BỔ SUNG (`TASK-FORENSIC-05`)
- **A1 (Pure Linear Directional Force):** Trục đo lực xu hướng dùng `((DI+ - DI-) / 100.0).clamp(-1.0, 1.0)` lấy trực tiếp từ `ctx.adx(...)`; loại bỏ `ctx.kama_slope(...)` và xóa gen `matrix.kama_slope_scale_atr` (`DNA_WIDTH: 138 -> 137`).
- **A2 (Unified Naming & Serde Backward Alias):** Đổi sang `directional_force` / `min_directional_force` / `max_adverse_force`, giữ `#[serde(alias = "...")]` cho JSON cũ.
- **A3 (MTF Domain & Macro Phase Alignment):** `adx.timeframe` giữ tập `["5m", "15m", "1h", "4h"]`; `TrendPB::is_continuation_flag` giữ đồng pha `close >= kama_mid` / `close <= kama_mid`. Nới DNA `Momentum.max_adverse_force` lên `0.00..0.30` (default `0.15`).

# TECHNICAL SPECIFICATION — TIỂU CHẶNG 4B-2: CẦU DAO KHẨN CẤP `FlashCrashBreaker` (CÁCH 4C++)

- **Phạm vi:** `strategies_backtests/helios` (`src/config/gatekeeper.rs`, `src/sensors/indicators.rs`, `src/sensors/mod.rs`, `src/gatekeeper/shock.rs`, `src/gatekeeper/mod.rs`, `tests/gatekeeper/test_flash_crash_filter.rs`, `tests/integration/test_strategy_lifecycle.rs`).
- **Trạng thái kiểm định:** Đạt `16/16 /helios-audit PASS` + 2 vòng tự phản biện sâu.
- **Thay đổi DNA:** `HeliosConfigV3::DNA_WIDTH` giảm từ `71 -> 69` (`-2` gen do rút `FlashCrashBreakerConfig` từ 4 gen chồng chéo/lệch pha về 2 gen trực giao).

---

## 1. Công Thức Vật Lý Động Học Thuần (`Cách 4C++`)

- **Quy đổi thứ nguyên khung cơ sở `O(1)`:**
  - Tại `SensorManager::init_sensors`, suy ra `base_bar_secs` bằng **trung vị (`median`)** của tối đa `31` khoảng cách timestamp dương (`>= 1s`) trong `256` bar đầu (miễn nhiễm cả gap cuối tuần lẫn 1 dòng timestamp nhiễu nhỏ; fallback `60.0s` cho mock test `datetime = 0`).
  - Hệ số quy đổi theo giây:
    $$\text{atr\_tf\_scale} = \sqrt{\max\left(1.0,\ \frac{\text{atr\_timeframe.to\_seconds()}}{\text{base\_bar\_secs}}\right)}$$
- **Đo sốc 1 nến (`TR_1`, chống tự đầu độc bằng `atr_sl[j - 1]`):**
  - `TR_1[j] = max(H[j] - L[j], |H[j] - C[j - 1]|, |L[j] - C[j - 1]|)` (bắt cả cú sốc nhảy Gap).
  - Chia cho `atr_base_1 = atr_sl[j - 1] / atr_tf_scale` (fallback `atr_sl[j]` chỉ khi `j == 0` hoặc `atr_sl[j - 1]` chưa hợp lệ ở bar đầu warmup).
- **Đo sốc cụm 2 nến (`TR_2`, chống vắt ngang mốc phút & chống tự đầu độc bằng `atr_sl[j - 2]`):**
  - Chỉ chạy khi `j >= 1 && (j > start_shock_idx || j == i)` (bảo toàn bắt sốc 2 nến ngay cả khi `freeze_bars == 1`, đồng thời tuyệt đối không kéo dài `freeze_bars + 1` ở biên cửa sổ).
  - `TR_2[j] = max(H[j], H[j - 1], C[j - 2]) - min(L[j], L[j - 1], C[j - 2])`.
  - Chia cho `sqrt(2) * atr_base_2` với `atr_base_2 = atr_sl[j - 2] / atr_tf_scale` (fallback `atr_base_1`).

---

## 2. Dải DNA Trực Giao Universal (`FlashCrashBreakerConfig`)

- `shock_atr_threshold`: `min = 2.50, max = 10.00, step = 0.25` (**31 nấc chia hết**, Default `4.0`, `#[serde(alias = "vacuum_atr_threshold")]` giữ tương thích ngược JSON cũ).
- `freeze_bars`: `min = 2.0, max = 40.0, step = 2.0` (**20 nấc chia hết**, Default `20`).
- **Ghi chú kiểm toán cho Chặng 5 (Walk-Forward Autopsy):** Nếu `atr.period` chọn rất dài (`50..60` trên `5m`) gặp pha Volatility Regime Shift (biến động tăng bậc đột ngột), theo dõi `flash_crash_freeze_bars` cùng bộ `(atr.period, atr.timeframe, shock_atr_threshold)`.

---

## 3. Khóa Kín Edge Cases & Thứ Tự Ưu Tiên Gatekeeper

- Xóa bỏ hằng số ma thuật `1e-9` -> chỉ yêu cầu `atr_base.is_finite() && atr_base > 0.0` (an toàn tuyệt đối cho token `$1e-12`).
- Sanitize config bẩn: nếu `shock_atr_threshold` là `NaN`, `±Inf`, hoặc `<= 0.0` -> fallback `4.0`; nếu trong `(0.0, 1.0)` -> `.max(1.0)`; `freeze_bars.max(1)`.
- Tầng 1 `DataAnomaly` trong `gatekeeper/mod.rs`: chặn thêm `!high[i].is_finite() || !low[i].is_finite() || low[i] <= 0.0 || high[i] < low[i]`.
- Đảo **`2.1 ShockFreeze`** chạy trước **`2.2 EconomicFloor`** để cú Flash Crash đột ngột trong phiên phẳng lặng báo đúng `FlashCrashFreeze / TurbulentChaos` (và đặt `is_hysteresis_active: false, is_shock_freeze_active: true`).

# Chặng 1: Tái Cấu Trúc Khung Vĩ Mô (`Gatekeeper` 2 Pha) & Trọng Tài `Arbiter`

> **Trạng thái:** Đã chốt thiết kế qua `/grill-me` — Chờ duyệt `/plan` để triển khai  
> **Phạm vi:** `strategies_backtests/helios` (`types`, `gatekeeper`, `config/gatekeeper`, `arbiter`, `scanners/anomaly`, `telemetry`, `tests`)  
> **Không chạm tới:** Logic nội bộ của 5 Scanners còn lại (Chặng 2) và `risk/trailing.rs` (`DNA_WIDTH = 137` giữ nguyên)

---

## 1. Bối Cảnh & Mục Tiêu Cốt Lõi

1. **Xóa bỏ pha giả `MarketRegime::Breakout`:** Breakout và Fakeout là **2 sự kiện đối nghịch xảy ra tại mép vùng nén (`RangeBound`)**, không phải một chế độ nền kéo dài.
2. **Điều kiện KÉP cho `Trending` (`ER && ADX`):** Tránh bẫy phép `OR` cũ khiến `Gatekeeper` nhảy nhầm sang `Trending` ngay trong hộp đi ngang (khóa miệng phe bắt Fakeout đúng lúc giá chạm biên hộp) hoặc kẹt ở `Trending` do dư âm `ADX` trễ pha khi xu hướng đã gãy.
3. **Khai tử hoàn toàn `AnomalyFade` (`TODO-AUDIT-NEW-160`):** Vai trò phòng vệ trước nến dị thường đã thuộc về **Nhóm Cấm Trade của `Gatekeeper`** (`FlashCrashFreeze`, `ChaosWhipsaw`, `DataAnomaly`). Xóa bỏ hoàn toàn xác `AnomalyScanner` và `ScannerId::AnomalyFade`.
4. **Lọc `Eligibility` trước khi quét & Làm sạch `Confidence` (`TASK-FORENSIC-08`):** Không chạy `scanner.scan()` cho các scanner bị cấm bởi chế độ thị trường; bỏ công thức chặt đôi 50% điểm tại ngưỡng `min_activation`.

---

## 2. Sơ Đồ Luồng Quyết Định Mới (Chặng 1)

```mermaid
graph TD
    Tick["Nến đóng i"] --> Safety{"1. Cổng An Toàn Gatekeeper<br/>(NaN / Flatline / FlashCrash / Chaos)"}
    Safety -->|"Vi phạm"| Block["🛑 NHÓM CẤM TRADE<br/>(Đứng ngoài 100%)"]
    Safety -->|"An toàn"| Macro{"2. Phân Loại 2 Pha Nền<br/>ER >= 0.35 VÀ ADX >= 25.0?"}

    Macro -->|"Đúng (Đồng thuận kép)"| Trend["🟢 TRENDING<br/>Cho phép: TrendPB, MomIGN<br/>(Cấm: RangeOsc, AbsScout, Reversal)"]
    Macro -->|"Sai (Đang nén / Chuyển tiếp)"| Range["🟡 RANGE_BOUND<br/>Cho phép CẢ 2 PHE:<br/>• Breakout: MomIGN<br/>• Fakeout/Biên: RangeOsc, AbsScout, Reversal<br/>(Cấm: TrendPB)"]

    Trend & Range --> PreFilter["3. Arbiter Pre-Filter<br/>Chỉ gọi scan() cho Scanner hợp lệ"]
    PreFilter --> Conf["4. Pure Calibrated Confidence<br/>(raw_score >= s_min -> giữ nguyên raw_score)"]
    Conf --> Auction["5. Two-Stage Auction<br/>(|Long - Short| <= 0.15 -> Flat đứng ngoài)"]
```

---

## 3. Chi Tiết Thay Đổi Từng Thành Phần

### 3.1. Xóa `AnomalyFade` & `MarketRegime::Breakout` (`src/types/mod.rs`, `src/scanners/`)
- Xóa hẳn file `src/scanners/anomaly.rs` và dòng `pub mod anomaly;` trong `src/scanners/mod.rs`.
- Trong `src/types/mod.rs`:
  - `ScannerId` chỉ còn **5 Playbooks chủ lực**: `TrendPullback`, `MomentumIgnition`, `RangeOscillator`, `ClimaxReversal`, `AbsorptionScout`.
  - `MarketRegime` chỉ còn **5 trạng thái** (3 Cấm Trade: `VolatilityFlatline`, `TurbulentChaos`, `DataAnomaly` + 2 Pha Nền: `Trending`, `RangeBound`).
- *(Lưu ý an toàn phạm vi: Giữ nguyên struct `TacticalAnomalyParams` đã tắt `#[dna(nest)]` trong `config/tactical.rs` cho tới Chặng 3 khi dọn `risk/trailing.rs`, bảo đảm `DNA_WIDTH = 137` không đổi).*

### 3.2. Điều Kiện Kép `Trending` vs. `RangeBound` (`src/gatekeeper/regime.rs`, `src/config/gatekeeper.rs`)
- Trong `src/config/gatekeeper.rs`:
  - Tinh giản `MacroRegimeConfig` chỉ giữ 2 ngưỡng: `min_trending_er` (`0.35`) và `min_trending_adx` (`25.0`). Xóa 3 trường chết `range_squeeze_threshold`, `breakout_squeeze_threshold`, `min_breakout_adx`.
- Trong `src/gatekeeper/regime.rs`:
  ```rust
  if er >= cfg.min_trending_er && adx >= cfg.min_trending_adx {
      MarketRegime::Trending
  } else {
      MarketRegime::RangeBound
  }
  ```

### 3.3. Bảng Phân Quyền `Eligibility` Mới & Pre-Filter (`src/arbiter/eligibility.rs`, `src/arbiter/mod.rs`)
- Trong `src/arbiter/eligibility.rs`:
  - **`MarketRegime::Trending`:**
    - Hợp lệ (`true`): `TrendPullback`, `MomentumIgnition`.
    - Bị chặn (`false`): `RangeOscillator`, `ClimaxReversal`, `AbsorptionScout` *(thu hẹp `AbsorptionScout` về độc quyền `RangeBound` theo `TASK-FORENSIC-12`)*.
  - **`MarketRegime::RangeBound`:**
    - Hợp lệ (`true`): `RangeOscillator`, `AbsorptionScout`, `ClimaxReversal`, **`MomentumIgnition`**.
    - Bị chặn (`false`): `TrendPullback`.
- Trong `src/arbiter/mod.rs` (`process_tick`):
  - Kiểm tra `Self::is_scanner_eligible_for_regime(id, gate_eval.regime)` **ngay đầu vòng lặp** trước khi gọi `scanner.scan(...)`.
  - Nếu `!is_eligible`: ghi nhận ngay `(id, None, 0.0, false, Some(AuctionStatus::RegimeIneligible(gate_eval.regime)), ineligibility_reason.to_string())` vào `scanned_info` và `continue` (tiết kiệm CPU, giữ nguyên sổ cái Telemetry).

### 3.4. Làm Sạch Hàm `compute_calibrated_confidence` (`src/arbiter/confidence.rs`)
- Thay thế công thức chia đôi `0.5 * raw + 0.5 * excess` bằng hàm giữ nguyên điểm thực tế:
  ```rust
  #[inline]
  pub fn compute_calibrated_confidence(raw_score: f64, min_activation: f64) -> f64 {
      if raw_score.is_nan() || min_activation.is_nan() || raw_score <= 0.0 {
          return 0.0;
      }
      let clamped_score = raw_score.clamp(0.0, 1.0);
      let s_min = min_activation.clamp(0.0, 0.99);
      if clamped_score < s_min {
          0.0
      } else {
          clamped_score
      }
  }
  ```
- Giữ nguyên cơ chế đấu thầu 2 tầng trong `src/arbiter/auction.rs` (`|Long - Short| <= conflict_margin` $\rightarrow$ `Flat`).

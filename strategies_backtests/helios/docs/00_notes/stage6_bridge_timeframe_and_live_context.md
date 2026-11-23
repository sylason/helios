# Ghi Chú Dời Sang Chặng 6 — Kiến Trúc Cầu Nối (`ferro_trade` ↔ `helios` ↔ `trading_bot`)

> **Bối cảnh ghi nhận (2026-11-23):** Các Chặng 1–5 tập trung 100% vào tái thiết kế và kiểm chứng nội tại chiến lược `helios`. Các vấn đề đa-crate dưới đây được chốt **dời sang Chặng 6** để tránh vá chắp cục bộ và bảo đảm kiểm định 1:1 với `backtesting.py` / Polars trước khi thay đổi nền tảng.

---

## 1. Quản Lý Timeframe DRY & Không Hardcode (Thay thế danh sách lặp lại ở 5 nơi)
- **Hiện trạng rối & thiếu DRY:**
  - Danh sách timeframe đang bị khai báo lặp thủ công ở 5 chỗ rời rạc: `IndicatorsConfig` (`#[dna(subset)]`), `HELIOS_REQUIRED_TIMEFRAMES` (`helios_bridge.rs:L15-25`, đang thừa 3 khung `30m, 2h, 3h` so với `IndicatorsConfig` hiện tại), file JSON `prospector_config` (`available_timeframes`), `v3_run_helios.rs`, và `prospector_runner.rs`.
  - **Bẫy chết người tại `ferro_trade/src/backtest/context.rs:L135-141`:** Nếu `IndicatorsConfig` dùng một timeframe không được precompute trước, `ferro_trade` âm thầm trả về `vec![vec![f64::NAN; base_len]]` (chỉ **1 mảng** -> mù `NaN` với indicator 1 output, và **panic index out of bounds** với indicator 3 outputs như `ADX` hoặc `BBands`!).
- **Hướng xử lý ở Chặng 6 (Bắt buộc kiểm định 1:1 trước):**
  1. **Kiểm định toán học 1:1** hàm `ferro_trade::utils::resample::fast_resample_ohlcv` (thuần Rust O(N)) đối chiếu với Polars `resample_ohlcv` và Pandas/`backtesting.py` trên đầy đủ edge cases: nến thiếu (missing bars), weekend gaps (Forex/Stock), timestamp biên, và khung cơ sở khác `1m` (`5m`, `15m`, `1h`).
  2. Sau khi chứng minh khớp 1:1 tuyệt đối (hoặc dùng Polars lazy cache an toàn không deadlock DashMap): triển khai **Lazy On-Demand Resampling** trong `ferro_trade::InitContext` / `GlobalCache` (chỉ resample đúng các khung mà DNA hiện tại thực sự gọi, tự cache dùng chung cho toàn quần thể GA, không cần hardcode `HELIOS_REQUIRED_TIMEFRAMES`).
  3. Mở rộng thêm dải timeframe cho `IndicatorsConfig` để tăng độ thích ứng sau khi nền tảng Lazy Timeframe đã kiểm chứng vững chắc.
  4. Đồng thời sửa lỗi multi-output fallback trong `context.rs:L139` để không bao giờ panic khi thiếu dữ liệu.

---

## 2. Single Source Of Truth Cho Cấu Hình (`walk_forward_smart_seed.rs` ↔ `ProspectorRunner` ↔ `HeliosBridge`)
- **Hiện trạng lệch pha & hardcode:**
  - Đầu file `walk_forward_smart_seed.rs` khai báo `INITIAL_CASH, LEVERAGE, COMMISSION_RATE...` cấp cho `PaperEngine` & `HeliosStrategyV3`, nhưng:
    - `ProspectorRunner` lại đọc riêng `account.*` và `available_timeframes` từ file JSON `helios.json`.
    - `HeliosBridge::diagnostic_backtest(&window_candles, &dna)` ở `walk_forward_smart_seed.rs:L275` dùng ngầm `EngineConfig::default()` thay vì nhận `engine_config` từ đầu file!
  - `HeliosBridge::analyze()` (`helios_bridge.rs:L30-155`) là hàm chết (0 caller toàn workspace) và hardcode `leverage = 1.0, commission = 0.0`.
  - `HeliosBridge::evaluate_live_tick()` (`helios_bridge.rs:L199`) hardcode `if full_len < 200` dư thừa so với `full_len <= warmup` (L214), có nguy cơ chặn oan khung cơ sở lớn (`4h`).
  - `HeliosBridge::diagnostic_backtest_with_eval_and_config()` (`L453-458`) khởi tạo `Prospector::new` mở SQLite mặc định + phải khóa `DIAGNOSTIC_LOCK` chỉ để chạy `precompute_mtf_data`.
- **Hướng xử lý ở Chặng 6:**
  - Truyền thống nhất `EngineConfig` (và tùy chọn timeframe/account từ đầu file harness) xuống `ProspectorRunner`, `HeliosBridge::diagnostic_backtest_with_config`, và `AssetActor`.
  - Xóa hàm chết `HeliosBridge::analyze()`, bỏ hardcode `full_len < 200`, bỏ `Prospector::new` mở SQLite giả trong `diagnostic_backtest`.

---

## 3. [CHUYỂN LÊN CHẶNG 5] Nối Thông Ống Truyền Runtime Market Context (`dynamic_mmr` & `live_spread_pct`) Trên Live
> **Cập nhật lịch trình:** Đã chốt chuyển hạng mục này lên **Chặng 5** (cùng đợt chạy test, review log & debug tính năng/business logic — vì đây là chức năng an toàn vốn thực thi, không chỉ là refactor kiến trúc Chặng 6).

- **Hiện trạng nghiêm trọng cần lưu ý trước khi chạy Live coin mỏng / đòn bẩy cao:**
  - `AssetActor::sync_dynamic_mmr` (`trading_bot/bot_engine/src/controller/asset_actor.rs:L221`) tính `dynamic_mmr` theo bậc đòn bẩy sàn nhưng **chỉ ghi vào `self.helios_config`**, không truyền vào `self.strategy: Box<dyn Strategy + Send>`.
  - `live_spread_pct` (đã được hỗ trợ 100% trong `RiskManager::effective_friction`, Gatekeeper, `Absorption`, `RangeOsc`) chưa được `AssetActor` cập nhật vào `self.strategy`.
  - Hệ quả trên Live: `HeliosStrategyV3::next()` vẫn chạy bằng `maintenance_margin_rate = 0.004` mặc định và `live_spread_pct = 0.0`.
- **Hướng xử lý ở Chặng 5:**
  - Bổ sung 1 hook có default impl rỗng vào `ferro_trade::strategy::Strategy` (hoặc truyền struct `RuntimeMarketContext { dynamic_mmr, live_spread_pct, taker_fee_rate, ... }`), để `AssetActor` cập nhật trực tiếp vào `HeliosStrategyV3` — 1 nguồn sự thật duy nhất, loại bỏ bản sao `self.helios_config` lệch pha.

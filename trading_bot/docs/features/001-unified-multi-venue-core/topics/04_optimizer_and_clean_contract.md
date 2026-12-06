# Chủ Đề 04: Cầu Nối `OPT:Optimizer` Phase 3, `PriorityOptQueue` & Hợp Đồng Sạch Với `Helios`

> **Thuộc hồ sơ:** [`001-unified-multi-venue-core`](../spec.md)  
> **Trạng thái:** `Draft`

---

## 1. Mục Tiêu Nối Thông Với `OPT:Optimizer` Phase 3

Cuộc hội thoại [OPT:Optimizer](conversation://884bbf7c-6184-4eed-9d5f-f50f73119b24) đã chốt xong bản thiết kế **Phase 3 (`PA-3-Final`)** cho hệ thống Tiến hóa Liên tục (`elite_dna_archive`, tự xóa hạt giống lỗi thời bằng `GlobalFitnessCache`, Cold Start an toàn). Đợt 1 này hoàn thiện phần giao tiếp bên phía `bot_engine` để bên `OPT:Optimizer` viết code Phase 3 ngay trên nền tảng mới chuẩn xác, không bị sửa đi sửa lại.

---

## 2. Hợp Đồng `StrategyRepository` & `DbWorkerHandle` Trên `asset_id`

Thay thế kiểu gọi trực tiếp `db: Arc<SqliteStore>` với khóa thô `(symbol, strategy_id)` bằng hợp đồng bất đồng bộ đi qua `DbWorkerHandle`:

1. **`CandleRepository`** (nằm ở `repository.rs`, cài đặt cho `DbWorkerHandle` & `SqliteStore`):
   - Thao tác nến nhận **`spec_id`** (hoặc `MarketDataLookup { broker_id, connector_type, market_type, symbol }`) thay vì `&str symbol` trần.
   - Đọc/ghi trực tiếp vào bảng `base_candles` (không chứa khung đã resample).
2. **`StrategyRepository`**:
   - Cung cấp các hàm nhận **`asset_id`** (đã gắn với `broker_account` + `asset_specs`) + `strategy_id` + `trading_leverage`:
     - `save_active_dna(...)` & `get_active_dna_checked(..., expected_sig, expected_width)`: luôn kiểm tra `dna_signature` và `dna_width`; sai lệch hoặc JSON hỏng ➔ trả `Ok(None)` kèm log `warn!`, **không bao giờ nạp nhầm DNA lệch phiên bản Helios**.
     - `load_active_archive_seeds(..., current_bar_ms, archive_ttl_ms)`: dọn sẵn các dòng lệch `dna_signature` hoặc quá hạn `TTL` theo đồng hồ nến (`current_bar_ms - last_validated_bar_ms > archive_ttl_ms`), bỏ qua dòng tương lai nếu replay (`last_validated_bar_ms > current_bar_ms`).
     - `reconcile_archive_after_cycle(...)`: cập nhật kho đỉnh đa dạng `Role::EliteArchive` và xóa các seed được báo chết (`SeedFreshEval::Dead`) trong cùng 1 SQLite transaction nguyên tử.

---

## 3. Luồng `ProspectorRunner` ⇄ `PriorityOptQueue` (Mở Khóa Cold Start Retry)

Kết nối `PriorityOptQueue` (đã có từ `PLAN 10`) với kết quả đầu ra của `ProspectorRunner`:

```mermaid
flowchart TD
    START["PriorityOptQueue chạy job tối ưu cho asset_id"] --> RUN["ProspectorRunner chạy GA + WFE Gate"]
    RUN --> OUT{"Kết quả OptCycleOutcome?"}

    OUT -->|"ActiveDeployed"| WIN["1. Lưu ActiveChampion + cập nhật EliteArchive<br/>2. Gửi DnaChannelState::Active qua watch channel<br/>3. Xóa retry cooldown ➔ quay về lịch định kỳ 12h"]

    OUT -->|"WfeRejectedNeedsRetry"| FAIL{"Tài sản đang là Cold Start?<br/>(chưa có ActiveChampion hợp lệ)"}
    FAIL -->|"Đúng (Cold Start)"| COLD["1. CẤM trade mù bằng In-Sample #1 (trừ khi bật cờ benchmark)<br/>2. Gửi DnaChannelState::FlatDefense (đứng ngoài giữ tiền)<br/>3. Đặt lại lịch UrgentColdStart thử lại ngắn sau 1–2h"]
    FAIL -->|"Không (đã có DNA cũ đang dùng)"| KEEP["Giữ nguyên DNA cũ hoặc xử lý theo chính sách FlatDefense"]

    OUT -->|"InsufficientData"| DATA["Báo thiếu nến ➔ chờ lần đồng bộ nến tiếp theo"]
```

---

## 4. Hợp Đồng Sạch `bot_engine ↔ helios` (Chuẩn Bị Cho `PLAN 04` & `PLAN 09`)

Để tách hoàn toàn `bot_engine` khỏi chi tiết bên trong chiến lược `Helios`:
1. **`bot_engine` không giữ bản sao `HeliosConfigV3`** trong `AssetActor`, và không tự gọi hàm nội bộ của `Helios`.
2. **Dùng trait `Strategy` (`ferro_trade`) làm ranh giới duy nhất:**
   - Hỏi chiến lược thông tin metadata qua các hàm mặc định: `dna_width()`, `dna_signature()`, `required_timeframes()`, `format_dna_snapshot()`.
   - Đẩy luật sàn xuống qua `RuntimeMarketContext` được dựng **duy nhất từ `&AssetSpec`** (gồm `trading_leverage`, `taker_fee`, `maintenance_margin_rate`, `tick_size` guard).
   - Loại bỏ `EngineCooldownGuard` khỏi `AssetActor` theo đúng thiết kế thống nhất ở `PLAN 04 / 06 / 09`, để `AssetActor` và `evaluate_oos_chunk` hành xử giống nhau 100%.

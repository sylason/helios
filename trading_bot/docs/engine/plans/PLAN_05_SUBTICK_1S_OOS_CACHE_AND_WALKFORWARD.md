# ⏱️ PLAN 05: TẢI CACHE `continuousKlines (1s)` TỰ XÓA & MÔ PHỎNG `1s` OOS CHO `walk_forward_smart_seed`

> **Thuộc Chủ đề:** Chủ đề 2 (Phần C — OOS `1s` cho nghiên cứu `walk_forward_smart_seed` & Công tắc A/B test)
> **Wave thực thi (Swarm):** **Wave 3** *(Sau khi Plan 01 & Plan 04 xong)*
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md`](../TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md)
> **File Ownership độc quyền:**
> - `[NEW]` `trading_bot/bot_engine/src/data_engine/sub_tick_cache.rs` (tải REST `continuousKlines 1s`, cache đĩa tạm theo `(symbol, start_ts, end_ts)`, tự xóa theo TTL)
> - `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_engine.rs` (thêm `on_candle_with_subticks()` + `Bounding-Box Pruning` + `TrailingClockMode`)
> - `[MODIFY]` `trading_bot/bot_engine/examples/walk_forward_smart_seed.rs` (gắn cờ A/B test `--trailing-clock 1m|1s` + tự dọn cache tạm khi kết thúc)

---

## 1. Mục Tiêu

1. **Tải dữ liệu `1s` chính xác đúng cặp, đúng khoảng thời gian OOS:**
   - Gọi REST `GET /fapi/v1/continuousKlines?pair={SYMBOL}&contractType=PERPETUAL&interval=1s&startTime=...&endTime=...&limit=1000` (qua `WeightMonitor` để không vượt giới hạn IP 2400/phút).
   - Lưu tạm thành file nhị phân gọn (hoặc raw packed binary 32 bytes/tick) tại `storage/cache/subticks/{symbol}_{start_ts}_{end_ts}.bin` để chạy lại A/B test không phải tải lại nhiều lần, và **tự động xóa file cũ khi quá `subtick_cache_ttl_hours` hoặc khi kết thúc bài test (nếu bật `--cleanup-subticks`)**.
2. **Tích hợp `Bounding-Box Pruning` + `evaluate_position_risk()` vào `PaperExecutionEngine`:**
   - Khi chạy OOS `walk_forward_smart_seed` ở chế độ **`DualClock1s`**:
     - Nếu đang **Flat** (không có vị thế mở) ➔ **bỏ qua 100%** 60 tick `1s` (`0 ns`).
     - Nếu đang **có vị thế mở** ➔ kiểm tra Hộp Bao `1m` (`[low_1m, high_1m]` có chạm SL/TP hoặc vượt đỉnh mới không?); nếu KHÔNG ➔ **bỏ qua luôn** 60 tick `1s`.
     - Nếu CÓ ➔ duyệt tuần tự lát cắt `&sub_ticks[start..end]` theo `minute_offsets`:
       `Mỗi tick 1s ➔ (1) Liquidation Watchdog & khớp SL/TP ➔ (2) Cập nhật đỉnh & peak_timestamp ➔ (3) Gọi strategy.on_sub_tick(&sub_ctx) ➔ (4) Áp dụng UpdateSl / ClosePosition ngay cho giây kế tiếp!`
3. **Cung cấp Công tắc A/B Test (`TrailingClockMode::BarClose1m` vs `DualClock1s`):**
   - Cho phép chạy 2 bài `walk_forward_smart_seed` trên cùng 1 tập OOS để đo khách quan xem `1s` lời thêm bao nhiêu % và có bị Whipsaw trên coin mỏng hay không!

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### `[NEW]` `trading_bot/bot_engine/src/data_engine/sub_tick_cache.rs`
- Struct **`SubTickCacheManager`**:
  - `fetch_or_load_oos_subticks(symbol, start_ts_ms, end_ts_ms, minute_timestamps, weight_monitor, use_testnet) -> Result<Arc<SubTickSeries>>`
    - Xác thực `start_ts_ms < end_ts_ms`, chặn tải nhầm quá 10 ngày (bảo vệ API Weight — chỉ cho phép OOS ngắn hạn trừ khi override rõ ràng).
    - Nếu file cache đĩa khớp đúng `(symbol, start_ts_ms, end_ts_ms)` còn hạn TTL ➔ nạp thẳng từ đĩa trong `< 20 ms`.
    - Nếu chưa có ➔ phân trang tải từng lô `1000` nến `continuousKlines (1s)` qua `WeightMonitor` (weight = 5/req) ➔ xác thực tăng dần theo `timestamp`, khử trùng lặp ➔ đóng gói thành `SubTickSeries` với `minute_offsets` ➔ ghi cache đĩa.
  - `purge_expired_cache(ttl_hours: u64)` và `delete_cache_entry(symbol, start_ts_ms, end_ts_ms)` (xóa ngay sau khi chạy test nếu yêu cầu).

### `[MODIFY]` `trading_bot/bot_engine/src/execution/paper_engine.rs`
- Thêm enum `TrailingClockMode { BarClose1m, DualClock1s }`.
- Thêm hàm `on_candle_with_subticks(&mut self, candle_1m, bar_idx, sub_ticks: Option<&SubTickSeries>, strategy: &dyn Strategy, env_1m: Option<RiskEnvSnapshot>)`:
  - Khi `TrailingClockMode::BarClose1m` hoặc `sub_ticks.is_none()` ➔ gọi `on_candle_ctx()` như bình thường (100% tương thích ngược).
  - Khi `TrailingClockMode::DualClock1s` và có vị thế mở ➔ chạy **Bounding-Box Check** ➔ nếu cần thì lặp lát cắt `sub_ticks.slice_for_bar(bar_idx)` gọi `paper_trader.on_sub_tick(...)` + `strategy.on_sub_tick(...)`.

### `[MODIFY]` `trading_bot/bot_engine/examples/walk_forward_smart_seed.rs`
- Thêm tham số/env cấu hình:
  - `WF_TRAILING_CLOCK=1s` (mặc định `1m` để giữ baseline so sánh A/B).
  - `WF_CLEANUP_SUBTICKS=true` (tự động xóa file cache `1s` sau khi chạy xong).
- Chỉ tải `1s` cho **đúng khoảng thời gian OOS (3–7 ngày)**, tuyệt đối KHÔNG tải cho cửa sổ Train 30 ngày!

---

## 3. Edge Cases Cần Kiểm Tra

- Trong 1 cây nến `1m`: mở `1710`, giây thứ 20 vọt lên `1725` (vượt `be_trigger_r`), giây thứ 55 tụt về `1715`:
  - Chế độ `BarClose1m`: cuối phút chỉ thấy `1715` ➔ chưa kéo SL hoặc khớp sai.
  - Chế độ `DualClock1s`: giây 20 thấy `1725` ➔ kéo SL lên `1722` ➔ giây 40 giá rớt qua `1722` ➔ chốt gọn ở `1722`!
- Trong 1 cây nến `1m` có 15 giây không có giao dịch (missing seconds) ➔ `SubTickSeries` vẫn ghép đúng vào `bar_idx` mà không bị lệch giây sang phút kế tiếp.
- `delete_cache_entry` xóa sạch file tạm trên đĩa sau khi test hoàn tất.

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
1. `test_subtick_1s_catches_intrabar_spike_then_drop_vs_1m_baseline` (mô phỏng đúng ví dụ `1710 -> 1725 -> 1715`!).
2. `test_bounding_box_pruning_skips_flat_and_quiet_bars_with_identical_result`.
3. `test_subtick_cache_roundtrip_and_ttl_cleanup`.

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib data_engine::sub_tick_cache --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib execution::paper --jobs 1
```

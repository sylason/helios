# 🚀 PLAN 10: PRIORITY OPTIMIZER QUEUE (100+ ASSETS), FAST CHUNKED OOS & RE-OPT 12H–24H

> **Thuộc Chủ đề:** Nhóm 4 — Tối ưu hiệu năng `walk_forward_smart_seed`, tái cấu trúc điều phối GA cho quy mô `100+ assets` đa sàn/đa thị trường và loại bỏ I/O SQLite lặp lại.
> **Trạng thái:** 🟢 ĐÃ CHỐT THIẾT KẾ (Tách rõ Phần A/B **0% đụng WIP** và Phần C **Hậu-WIP `prospector_runner.rs`**)
> **Bằng chứng kiểm định đã xác minh trước khi lập Plan:**
> - `ferro_trade/src/utils/resample.rs:L7-L37` khóa cứng `closed='left', label='right'` (`if t_base >= resampled_times[j]`) ➔ `init()` 1 lần trên từng đoạn `[Warmup + Chunk OOS giữa 2 lần Re-Opt]` bảo đảm **0% Look-Ahead Bias** và khớp 1:1 với chạy từng nến.
> - `walk_forward_smart_seed.rs:L302-L338` đang chạy song song thừa `FEATURE B` (`diagnostic_backtest_with_context`) đọc lại SQLite mỗi chu kỳ.
> - Commit `5f638029` (`ProspectorRunner`) đã làm Zero-Clone slices cho WFE Split (`&candles[..split_idx]`, `infer_base_bar_ms`) & deprecated `opt_num_threads` để hướng về `OptimizerScheduler`, **nhưng** dòng `266` vẫn đang truy vấn lại toàn bộ `57,600` nến từ SQLite ở mỗi lần Re-Opt dù dữ liệu đã nằm sẵn trong RAM (giữ ở Phần C).
> - Commit `79dbd60` (`ferro_trade`) bổ sung `Multi-Island` + `Byte-Cap RAM` (`indicators_max_mb`) + `execute_in_scoped_pool(max_threads)` ("chỉ thu hẹp, không phình to"): tương thích sạch với `OptimizerScheduler` miễn `ProspectorConfig::max_threads` khớp `ga_worker_threads` hoặc để `None`.
>
> **File Ownership độc quyền:**
> - **Phần A (0% đụng WIP — Priority Queue cho `100+ assets`):**
>   - `[NEW]` `trading_bot/bot_engine/src/optimizer/opt_queue.rs`
>   - `[MODIFY]` `trading_bot/bot_engine/src/optimizer/scheduler.rs`
>   - `[MODIFY]` `trading_bot/bot_engine/src/optimizer/mod.rs`
> - **Phần B (0% đụng WIP — Fast Chunked OOS & dọn `walk_forward_smart_seed`):**
>   - `[MODIFY]` `trading_bot/bot_engine/src/optimizer/helios_bridge.rs`
>   - `[MODIFY]` `trading_bot/bot_engine/examples/walk_forward_smart_seed.rs`
> - **Phần C (Hậu-WIP — chỉ chạy sau khi `prospector_runner.rs` hết WIP):**
>   - `[MODIFY]` `trading_bot/bot_engine/src/optimizer/prospector_runner.rs`

---

## 1. Mục Tiêu

1. **Hàng đợi Ưu tiên (`PriorityOptQueue`) cho tầm nhìn `100+ assets` đa thị trường/đa sàn:**
   - Thay thế lịch hẹn giờ cứng (gây khoảng trống chết `Idle Gap`) và FIFO thuần (gây tắc nghẽn `3+ giờ` cho cặp mới bấm Start khi 100 cặp khác đang bảo trì).
   - Dùng `std::collections::BinaryHeap` gọn nhẹ trong file riêng `optimizer/opt_queue.rs` kết hợp `OptimizerScheduler` (`Semaphore` + Rayon pool + `MemoryGuard`).
   - Hỗ trợ **3 mức ưu tiên (`UrgentColdStart > AdaptiveRecovery > PeriodicRefresh`)**, chống bỏ đói theo **độ cũ (`Staleness-First`)** trong cùng mức ưu tiên, và móc nối **kiểm tra nhanh trước khi bung GA (`Conditional Skip`)**.
2. **Tăng tốc `walk_forward_smart_seed` lên ~200x–500x mà giữ nguyên 100% tính đúng đắn Walk-Forward:**
   - Chế độ mặc định **Fast Chunked OOS**: chỉ gọi `init()` **1 lần** cho mỗi đoạn giữa 2 lần Re-Opt (`[Warmup + Chunk OOS]`), sau đó chạy `next()` tuần tự từng nến đẩy `Action` sang `PaperTrader`.
   - Giữ tùy chọn `--parity-mode` (chạy qua `AssetActor` từng nến) để kiểm chứng đối chiếu 1:1 bất kỳ lúc nào.
   - Tắt mặc định `FEATURE B` (`diagnostic_backtest_with_context`) khi `ENABLE_PAPER_TRADE = true`, chỉ bật khi truyền `--with-diag-eval`.
3. **Chu kỳ Re-Opt linh hoạt (`12h–24h` thay vì hardcode `4h`):**
   - Đưa `REOPT_INTERVAL_MINS` ra biến cấu hình (env/CLI, mặc định `720` phút = `12h`, hỗ trợ thử nghiệm A/B `240` / `720` / `1440` phút) để tránh chạy lại GA trên 99.6% dữ liệu cũ và tránh DNA Churning.
4. **Truyền thẳng dữ liệu RAM (`&[Candle]` / `Arc<[Candle]>`) cho `ProspectorRunner` (Phần C):**
   - Triệt tiêu việc đọc lại `57,600` nến từ SQLite trên ổ cứng ở mỗi chu kỳ Re-Opt khi dữ liệu đã nằm sẵn trong RAM.

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### Phần A: `PriorityOptQueue` (File Riêng Sạch Kiến Trúc — 0% Đụng WIP)

#### `[NEW]` `trading_bot/bot_engine/src/optimizer/opt_queue.rs` & `[MODIFY]` `optimizer/mod.rs`
- Định nghĩa mức ưu tiên & metadata gọn sạch:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
  pub enum OptPriority {
      PeriodicRefresh = 1,
      AdaptiveRecovery = 2,
      UrgentColdStart = 3,
  }

  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct OptJobMeta {
      pub job_key: String,
      pub priority: OptPriority,
      pub last_opt_ts_ms: i64,   // Nhỏ hơn = lâu chưa opt nhất -> ưu tiên trước
      pub enqueued_at_ms: i64,   // Tie-breaker FIFO
  }
  ```
- Định nghĩa thứ tự `Ord` cho `BinaryHeap` (Max-Heap):
  1. `priority` cao hơn đứng trước (`UrgentColdStart > AdaptiveRecovery > PeriodicRefresh`).
  2. Nếu cùng `priority`: `last_opt_ts_ms` nhỏ hơn đứng trước (**Staleness-First**, không asset nào bị bỏ đói trên quy mô 100+ asset).
  3. Nếu vẫn bằng nhau: `enqueued_at_ms` nhỏ hơn đứng trước (FIFO công bằng).
- Định nghĩa kết quả thực thi hỗ trợ `Conditional Skip`:
  ```rust
  #[derive(Debug, Clone, PartialEq)]
  pub enum OptRunOutcome<T> {
      Executed(T),
      SkippedHealthy { reason: String },
  }
  ```
- Struct `PriorityOptQueue`:
  - Quản lý `BinaryHeap<QueuedItem>` + `HashMap<String, OptPriority>` (chống nộp trùng cùng `job_key` đang nằm trong hàng đợi; nếu đã có job `PeriodicRefresh` mà nhận yêu cầu `UrgentColdStart` cùng `job_key`, cho phép nâng cấp ưu tiên sạch sẽ mà không chạy 2 lần).
  - Giao tiếp với worker dispatcher qua `tokio::sync::Notify` + `OptimizerScheduler` (`Semaphore` + `MemoryGuard` + Rayon pool `ga-worker-*`).
  - Khi worker lấy 1 job ra khỏi heap:
    1. Kiểm tra `MemoryHealthState` (nếu `Warning`/`Critical` ➔ trả `SchedulerError::MemoryPressure`, không chiếm CPU/RAM).
    2. Nếu có gắn closure `health_check` (cho `PeriodicRefresh`) và trả về `true` (DNA hiện tại còn khỏe) ➔ trả ngay `OptRunOutcome::SkippedHealthy` trong `< 50ms`, nhường slot cho asset tiếp theo!
    3. Ngược lại ➔ chạy `task` trên `OptimizerScheduler` Rayon pool và giải phóng `job_key` bằng RAII `Drop` guard.

#### `[MODIFY]` `trading_bot/bot_engine/src/optimizer/scheduler.rs`
- Giữ nguyên 100% chữ ký `OptimizerScheduler::submit_job(...)` để tương thích ngược toàn bộ test cũ.
- Bổ sung helper cho phép `PriorityOptQueue` mượn/dùng chung `Semaphore`, `ThreadPool` (`ga-worker-*`) và `MemoryHealthState` một cách sạch sẽ (không nhân đôi Rayon pool hay `MemoryGuard`).
- Đồng bộ với `execute_in_scoped_pool` của `ferro_trade` (`79dbd60`): cung cấp helper/khuyến nghị khớp `ga_worker_threads` khi tạo `ProspectorConfig::max_threads` (tránh thu hẹp pool ngoài ý muốn hoặc tạo scoped pool lồng nhau thừa).

---

### Phần B: Fast Chunked OOS & Dọn `walk_forward_smart_seed` (0% Đụng WIP)

#### `[MODIFY]` `trading_bot/bot_engine/src/optimizer/helios_bridge.rs`
- Giữ nguyên `evaluate_live_tick()` cho chế độ Live / Parity Mode.
- Thêm hàm **`evaluate_oos_chunk(...)`** phục vụ `Fast Chunked OOS`:
  - Đầu vào: `window_candles: &[Candle]` (gồm `Warmup + Chunk OOS`), `oos_start_idx: usize`, `strategy: &mut dyn Strategy`, `paper_engine: &mut PaperExecutionEngine`.
  - Thực thi:
    1. Dựng `RawDataCache` + `DataView` + `GlobalCache` **1 lần duy nhất** cho cả chunk.
    2. Gọi `strategy.init(&mut init_context)` **1 lần duy nhất** (kiểm tra `has_infeasible_indicator` giống `evaluate_live_tick`).
    3. Chạy vòng lặp `for i in oos_start_idx..full_len`:
       - Cập nhật `paper_engine.on_candle_ctx(...)` (kiểm tra khớp SL/TP, cập nhật `highest_favorable_price` & `peak_timestamp`).
       - Tiêm vị thế hiện tại & `last_closed_trade` từ `paper_engine` vào `TickContext` tại chỉ số `i`.
       - Gọi `strategy.next(&mut tick_context)` lấy `actions_buffer`.
       - Thực thi `paper_engine.execute_action_ctx(...)` cho từng action.

#### `[MODIFY]` `trading_bot/bot_engine/examples/walk_forward_smart_seed.rs`
- Đọc cấu hình từ biến môi trường / CLI (có giá trị mặc định an toàn):
  - `REOPT_INTERVAL_MINS`: mặc định **`720`** (`12h`), cho phép đặt `240` (`4h`) hoặc `1440` (`24h`) để chạy A/B test.
  - `WALK_FORWARD_MODE`: mặc định `"fast_chunked"`, hỗ trợ `"parity_actor"` (chạy qua `AssetActor` cũ để đối chiếu).
  - `ENABLE_DIAG_EVAL` (`FEATURE B`): mặc định **`false`** khi `ENABLE_PAPER_TRADE = true` (bật lại bằng `ENABLE_DIAG_EVAL=true`).
- Ở chế độ `fast_chunked`: lặp qua từng đoạn `reopt_interval` ➔ gọi `HeliosBridge::evaluate_oos_chunk(...)` ➔ tới mốc Re-Opt thì chạy `ProspectorRunner` với Smart Seeding 0.5% ➔ cập nhật DNA mới rồi tiếp tục đoạn kế tiếp.

---

### Phần C: Truyền Slice RAM cho `ProspectorRunner` (Hậu-WIP)

#### `[MODIFY]` `trading_bot/bot_engine/src/optimizer/prospector_runner.rs`
- Tách logic tối ưu bên trong `run_optimization_cycle_range_internal` thành hàm nhận thẳng dữ liệu trên RAM:
  `pub async fn run_optimization_with_candles(..., candles: Arc<[Candle]>, ...)` (hoặc `&[Candle]`).
- Hàm cũ `run_optimization_cycle_range_internal` chỉ query SQLite `db.get_candles_by_range(...)` rồi gọi lại hàm trên (**chuẩn DRY**, không trùng code).
- Khi chạy từ `walk_forward_smart_seed` hoặc `AssetActor` Live, truyền thẳng slice trên RAM ➔ **0 lần đọc SQLite thừa** mỗi kỳ Re-Opt.

---

## 3. Edge Cases Cần Kiểm Tra

1. **Parity tuyệt đối giữa `Fast Chunked OOS` và `Tick-by-Tick (`evaluate_live_tick`)`:**
   - Chạy cùng 1 đoạn dữ liệu (`Warmup + 240 nến OOS`) với cùng 1 DNA cố định: tổng số lệnh, giá vào/ra, `ExitReason`, và `Final Equity` phải **khớp 100%** (xác nhận không có Look-Ahead Bias hay lệch `peak_timestamp`).
2. **Priority Queue trên kịch bản `100+ assets`:**
   - Khi có 100 job `PeriodicRefresh` đang xếp hàng chờ và 1 job `UrgentColdStart` được đẩy vào, job `UrgentColdStart` phải được thực thi **ngay sau job đang chạy xong** (không phải chờ 100 job kia).
   - Cùng tầng `PeriodicRefresh`: asset có `last_opt_ts_ms` nhỏ nhất (lâu chưa opt nhất) được bốc trước.
   - Đẩy trùng `job_key`: không bao giờ chạy 2 phiên GA cùng 1 symbol song song; khi bị `MemoryPressure` hoặc panic, `job_key` được dọn sạch khỏi set đang chạy.
3. **`Conditional Skip`:**
   - Khi `health_check` trả `true` cho job `PeriodicRefresh`, hệ thống bỏ qua chạy GA full (`OptRunOutcome::SkippedHealthy`) và nhường permit ngay lập tức.

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib optimizer:: --jobs 1
cargo check --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --examples --jobs 1
```
- Unit tests bắt buộc:
  1. `test_priority_queue_urgent_preempts_periodic_backlog`
  2. `test_priority_queue_staleness_first_fairness_within_same_priority`
  3. `test_priority_queue_dedup_and_memory_pressure_rejection`
  4. `test_priority_queue_conditional_skip_healthy_dna`
  5. `test_fast_chunked_oos_matches_evaluate_live_tick_parity`

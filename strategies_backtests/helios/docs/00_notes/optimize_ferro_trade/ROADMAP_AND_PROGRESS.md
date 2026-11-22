# 🗺️ MASTER ROADMAP & BẢNG GIÁM SÁT TIẾN ĐỘ TỐI ƯU HIỆU NĂNG `ferro_trade`

> **Mục tiêu:** Cải thiện toàn diện tốc độ thực thi (Time Performance) và hiệu quả bộ nhớ đệm (Cache/Memory Efficiency) của lõi `ferro_trade` theo quy trình **Baby Steps (13 Bước: Step 0 $\to$ Step 12)**, giữ nguyên **100% tính chính xác toán học (1:1 Parity)**.
> **Phạm vi:** Toàn bộ lõi `ferro_trade` và `ferro_trade_derive` (không đụng nội bộ thuật toán `src/optimizer/*`).

---

## 📊 1. BẢNG TỔNG HỢP TIẾN ĐỘ 13 BƯỚC (MASTER PROGRESS DASHBOARD)

| Bước | Tên Gói Công Việc (Baby Step) | Tài Liệu Chi Tiết | Phạm Vi File Chạm Tới | Độ Rủi Ro | Trạng Thái | Thời Gian Chạy (Trước $\to$ Sau) |
| :---: | :--- | :--- | :--- | :---: | :---: | :---: |
| **Step 0** | **Đo Baseline Benchmark, Flamegraph & Bộ Đếm Hit/Miss `GlobalCache`** | [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) | `global_cache.rs`, file example benchmark/flamegraph bám sát `walk_forward_smart_seed.rs` | 🟢 Rất thấp | `[ ] Chưa làm` | Baseline: `... ms/run` \| Hit rate: `...%` |
| **Step 1** | **Hạ Tầng Build, `mimalloc`, Logger/Webhook & Infeasible Fast-Abort** | [05_bottlenecks_build_data_logging.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/05_bottlenecks_build_data_logging.md) | `Cargo.toml`, `.cargo/config.toml`, `engine.rs`, `logger.rs`, `notification.rs` | 🟢 Rất thấp | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 2** | **Tối Ưu `DnaMappableMacro` (`ferro_trade_derive`)** | [01_bottlenecks_init_cache_macro.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/01_bottlenecks_init_cache_macro.md) | `ferro_trade_derive/src/lib.rs` | 🟢 Thấp | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 3** | **Khóa Đứt Cổ Chai `GlobalCache`, `Manager` & `InitContext`** | [01_bottlenecks_init_cache_macro.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/01_bottlenecks_init_cache_macro.md) | `global_cache.rs`, `manager.rs`, `context.rs`, `backtest/utils.rs` | 🟡 Trung bình | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 4** | **Dọn `Stats Engine` (Giữ Nguyên API `PackedStats`)** | [03_bottlenecks_stats_engine.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/03_bottlenecks_stats_engine.md) | `stats/core.rs`, `stats/types.rs`, `stats/math.rs` | 🟢 Thấp | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 5** | **Nạp CSV & Bật `fast_resample_ohlcv`** | [05_bottlenecks_build_data_logging.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/05_bottlenecks_build_data_logging.md) | `data.rs`, `data/cache.rs`, `utils/resample.rs`, `builder.rs` | 🟢 Thấp | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 6** | **Vòng Lặp `Engine` Ngoài `Broker`** | [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md) | `engine.rs`, `early_termination.rs`, `context.rs` (`TickContext`) | 🟡 Trung bình | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 7** | **`Broker` Phí, `DataView`, `tag` & Đóng Lệnh** | [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md) | `broker.rs`, `trade.rs`, `data.rs` (`DataView`), `risk.rs` | 🟡 Trung bình | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 8** | **Tái Cấu Trúc SL/TP Nội Sinh Trong `Trade` & `Order`** | [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md) | `broker.rs` (`process_orders`), `order.rs`, `trade.rs` | 🔴 Cao | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 9** | **Tối Ưu Sâu `Indicators` (`O(N)` & 0 Buffer Nháp — 3 Đợt 9a/9b/9c)** | [04_bottlenecks_indicators_and_mtf.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/04_bottlenecks_indicators_and_mtf.md) | `calculate/bulk.rs`, `factory/bulk.rs`, `identifier.rs` | 🟢–🟡 Theo đợt | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 10** | **Kiến Trúc `BacktestWorkspace` (Tái Sử Dụng Buffer Mỗi Luồng) & `OnlineStats`** | [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) | `engine.rs`, `broker.rs`, `manager.rs`, `stats/core.rs` | 🟠 Khá cao | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 11** | **Fast-Path Vị Thế Đơn `SinglePosition` (`!hedging`), Tách `ActiveTrade` & `OhlcBar`** | [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) | `broker.rs`, `trade.rs`, `data/cache.rs` | 🔴 Cao (Kiểm thử kỹ 1:1) | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |
| **Step 12** | **Đọc Chỉ Báo MTF Theo `Native-TF` (`MtfSeries` 0 Nhân Bản Mảng 43.200 Phần Tử)** | [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) | `manager.rs`, `context.rs`, `global_cache.rs` | 🟠 Khá cao | `[ ] Chưa làm` | `... ms` $\to$ `... ms` |

---

## 🔍 2. CHI TIẾT CÁC ĐIỂM NGHẼN & HẠNG MỤC CẦN SỬA THEO TỪNG BƯỚC

---

### 🏁 STEP 0: Đo Baseline Benchmark, Flamegraph & Bộ Đếm Hit/Miss `GlobalCache`
> **Mục tiêu:** Thiết lập đồng hồ đo tốc độ thực nghiệm và đo tỷ lệ Cache Hit/Miss trên đúng cấu hình chạy thật của `walk_forward_smart_seed.rs` trước khi sửa code tối ưu.

- [ ] **`[STEP0-01]` Bổ sung Bộ đếm Hit/Miss Nguyên Tử (`CacheTelemetry`) vào `GlobalCache`:**
  - **File:** [global_cache.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/data/global_cache.rs)
  - **Chi tiết sửa:** Thêm `indicator_hits: AtomicU64`, `indicator_misses: AtomicU64`, `custom_hits: AtomicU64`, `custom_misses: AtomicU64` (`Ordering::Relaxed`) cùng hàm `reset_telemetry()` và `telemetry_snapshot()` trả về số lượt Hit, Miss, tỷ lệ Hit Rate (%), `entry_count()` và `weighted_size()`.
- [ ] **`[STEP0-02]` Đồng bộ/Xây dựng file Benchmark & Flamegraph bám sát `walk_forward_smart_seed.rs`:**
  - **Phát hiện kiểm toán các file example hiện tại:**
    1. Trong `trading_bot/bot_engine/examples/`:
       - `walk_forward_smart_seed.rs`: File chuẩn mực đang được dùng thường xuyên (`ETHUSDT`, 40 ngày train = 57,600 nến 1m, 9 khung thời gian `HELIOS_REQUIRED_TIMEFRAMES`: `3m, 5m, 10m, 15m, 30m, 1h, 2h, 3h, 4h`, vốn `$60`, đòn bẩy `20x`, phí `0.04%`, `fractional_unit = 0.0001`, đầy đủ 3 cột `QuoteVolume`, `TakerBuyVolume`, `TradeCount`).
       - `live_demo_runner_non_opt.rs`: Chạy GA 1 lần đầu trên 30 ngày, sau đó cứ mỗi 15 phút gọi `HeliosBridge::diagnostic_backtest(&window_candles, &champion_dna)` (chưa phải file chuyên xuất Flamegraph/Benchmark).
       - `test_fast_resample_binance.rs`: Chỉ đo tốc độ `fast_resample_ohlcv` vs Polars, không chạy `HeliosStrategyV3`.
       - Ngoài ra, trong `HeliosBridge::diagnostic_backtest_with_eval_and_config` ([helios_bridge.rs:421-464](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs#L421-L464)), mỗi lần chạy backtest đơn lẻ đều gọi `BacktestBuilder::build()` (đã chạy `precompute_timeframes`) rồi ở dòng `453-458` lại tạo `Prospector::new` (mở kết nối SQLite `ferro_backlog.db`) và gọi `prospector.precompute_mtf_data(&backtest)` lần thứ 2!
    2. Trong `strategies_backtests/helios/examples/v3_run_helios.rs` & `ferro_trade/examples/benchmark.rs`:
       - `v3_run_helios.rs` đã **obsolete**: hardcode mảng `rank_1_dna` 110 gen cũ, chỉ nạp 5 timeframes từ CSV thiếu `QuoteVolume`/`TakerBuyVolume`/`TradeCount`, vốn `$1000`, `margin(1.0)` và bật `HELIOS_DEBUG=1`.
       - `ferro_trade/examples/benchmark.rs` chỉ chạy chiến thuật đồ chơi `SmaCrossProspector`.
  - **Chi tiết thực hiện:** Tạo/cập nhật công cụ đo chuẩn hóa (tách hoàn toàn bước nạp DB/Resample ra khỏi vùng đo `Instant::now()` của vòng lặp `run_with_dna`) với 2 bài đo:
    - **Benchmark 1 (Single DNA Hot-Loop — 1,000 vòng trên cùng 1 Champion DNA):** Đo tốc độ thuần của `init() + next() + stats()` khi Cache Hit 100%.
    - **Benchmark 2 (Multi-DNA LHS Batch — 1,000 DNA ngẫu nhiên sinh bằng Latin Hypercube Sampling):** Đo tốc độ thực tế của 1 thế hệ GA (vừa Cache Hit vừa Cache Miss) và in bảng thống kê `CacheTelemetry` + xuất Flamegraph.
- [ ] **`[STEP0-03]` Ghi nhận Baseline Số Liệu Gốc vào Bảng Tổng Hợp.**

---

### 🛠️ STEP 1: Hạ Tầng Build, `mimalloc`, Logger/Webhook & Infeasible Fast-Abort
> **Chi tiết tham chiếu:** [05_bottlenecks_build_data_logging.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/05_bottlenecks_build_data_logging.md)

- [ ] **`[STEP1-01]` Đồng bộ `rustflags = ["-C", "target-cpu=native"]` lên `.cargo/config.toml` phạm vi workspace / crate downstream (`helios`, `trading_bot`).**
- [ ] **`[STEP1-02]` Bật `release_max_level_info` cho `log` & `tracing`, nâng `lto = "fat"` ở `[profile.release]`, tỉa feature thừa của `polars` & `tokio` trong `ferro_trade/Cargo.toml`.**
- [ ] **`[STEP1-03]` Đấu nối `mimalloc` (`#[global_allocator]`) cho các binary/example chạy GA (tránh xung đột allocator ở `lib.rs`).**
- [ ] **`[STEP1-04]` Trong `engine.rs` nhánh `InfeasibleIndicator` (`L254-294`): trả về `PackedStats` trực tiếp $O(1)$, bỏ `equity_curve.fill()` và bỏ gọi `compute_stats`.**
- [ ] **`[STEP1-05]` Dọn `logger.rs` (thêm global filter, async stdout, chống format trùng 3–4 lần) và `utils/notification.rs` (chỉ dựng JSON ở background thread sau `try_send`).**
- [ ] **Kiểm chứng Step 1:** `cargo test --lib` (`ferro_trade`, `helios`), `cargo check` toàn workspace, đo benchmark trước/sau so với Step 0.

---

### 🧬 STEP 2: Tối Ưu `DnaMappableMacro` (`ferro_trade_derive`)
> **Chi tiết tham chiếu:** [01_bottlenecks_init_cache_macro.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/01_bottlenecks_init_cache_macro.md)

- [ ] **`[STEP2-01]` Cache mảng variant của Enum 1 lần bằng `OnceLock` hoặc hằng tĩnh lúc compile-time (thay cho `FromStr::from_str` và `IntoEnumIterator::iter().nth()` mỗi cá thể).**
- [ ] **`[STEP2-02]` Với trường `String`: dùng `.clear()` + `.push_str()` tái sử dụng buffer thay cho `.to_string()`.**
- [ ] **`[STEP2-03]` Precompute `const INV_STEP: f64 = 1.0 / #m_step;` để nhân thay vì chia float runtime.**
- [ ] **`[STEP2-04]` Kiểm tra `dna.len() >= Self::DNA_WIDTH` ở đầu `update_from_dna()` để triệt tiêu bounds-check lặp từng trường; cân nhắc `#[inline]`.**
- [ ] **Kiểm chứng Step 2:** `cargo test --test test_dna_macro --test test_dna_defaults --test test_dna_ma_type`, đo benchmark.

---

### 🗄️ STEP 3: Khóa Đứt Cổ Chai `GlobalCache`, `Manager` & `InitContext`
> **Chi tiết tham chiếu:** [01_bottlenecks_init_cache_macro.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/01_bottlenecks_init_cache_macro.md)

- [ ] **`[STEP3-01]` Bọc `GlobalCache::indicators` thành `Cache<CacheKey, Arc<IndicatorResult>>`, đổi `raw_values` sang `SmallVec`, dùng `.build_with_hasher(ahash::RandomState::new())`.**
- [ ] **`[STEP3-02]` Dùng cơ chế gộp key (`get_with`) cho pha Cache Miss để triệt tiêu Thundering Herd trên nhiều luồng Rayon và tích hợp với bộ đếm Hit/Miss `CacheTelemetry`.**
- [ ] **`[STEP3-03]` Đánh `#[repr(u8)]` cho `Timeframe` và thay 2 `RwLock<AHashMap>` của MTF bằng mảng `[OnceLock<Arc<...>>; 19]` lock-free $O(1)$.**
- [ ] **`[STEP3-04]` Sửa `IndicatorManager::add_raw_cached` gọi `register_indicator_with_warmup(..., result.warmup_counts[0])` (bỏ vòng quét lại `NaN` và `name.to_string()` khi hợp lệ).**
- [ ] **`[STEP3-05]` Tách fast-path 1-output / fixed-arity trên `InitContext` không qua `Vec` trung gian; truyền `&[DataColumn]` tĩnh từ `factory/bulk.rs`; move `indicator_type` thay cho `.clone()`.**
- [ ] **`[STEP3-06]` Tối ưu `map_indicator_to_base_tf` (RLE fill theo đoạn nến tăng dần & gộp 2–3 outputs trong 1 pass; suy ra `warmup_counts` từ mảng ngắn gốc).**
- [ ] **`[STEP3-07]` Thu gọn `DataColumn::Indicator` / bọc `Box` cho `IndicatorType::Custom`.**
- [ ] **Kiểm chứng Step 3:** `cargo test --lib` (`manager`, `factory`), `test_adx_di_parity`, `infeasible_warmup_guard_test`, đo benchmark & Cache Hit/Miss.

---

### 📊 STEP 4: Dọn `Stats Engine` (Giữ Nguyên API `PackedStats`)
> **Chi tiết tham chiếu:** [03_bottlenecks_stats_engine.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/03_bottlenecks_stats_engine.md)

- [ ] **`[STEP4-01]` Gộp `compute_weekend_ratio` vào lượt duyệt duy nhất của `compute_daily_annualized_metrics_streaming`; chỉ chạy sau khi check `freq_days`.**
- [ ] **`[STEP4-02]` Xóa `last_equity_of_day = equity_curve[i]` khỏi thân vòng lặp Stage 3 (chỉ đọc `equity_curve[i - 1]` tại nhánh đổi ngày); tối ưu fallback `ts < 0` & gộp `powf` thành `ann_factor * ann_factor`.**
- [ ] **`[STEP4-03]` Sửa phụ thuộc `StatMask`: gỡ `CAGR` khỏi `needs_daily_metrics`, bỏ `DAILY_RESAMPLE` khỏi `ALPHA`, gộp `EXPOSURE_TIME_PCT` vào Stage 1 (tách nhánh `#[cold]` cho unsorted), tách `AVG_DRAWDOWN_PCT` khỏi Duration trong `fast_path`.**
- [ ] **`[STEP4-04]` Truyền cờ chi tiết vào `compute_daily_annualized_metrics_streaming` và Stage 0.**
- [ ] **`[STEP4-05]` Dùng `plateau_min_equity` khử phép chia từng nến trong `compute_drawdown_metrics_streaming`, bỏ `f64 -> NS_IN_DAY -> i128` ở Full Path.**
- [ ] **`[STEP4-06]` Trong Stage 1: chỉ tính `pl` / `ret` (`t.pl_pct`) khi flag cần; đổi duration sang `i64`. Trong Stage 4: mang `prev_ln_e`/`prev_ln_m` hoặc `inv_n`.**
- [ ] **`[STEP4-07]` SIMD 4-lane cho `EQUITY_PEAK`, tối ưu `math.rs` (single-pass/tiling, `geometric_mean`), zero-alloc `Display for PackedStats`, `FromIterator<StatItem>`.**
- [ ] **Kiểm chứng Step 4:** Toàn bộ unit tests `stats::*` (`test_single_pass_trade_metrics_parity`, `test_threshold_daily_and_weekend_parity`, `test_streaming_benchmark_beta_alpha_parity`, `test_simd_math_epsilon_parity_vs_welford`, `test_compute_stats_*`).

---

### ⚡ STEP 5: Nạp CSV & Bật `fast_resample_ohlcv`
> **Chi tiết tham chiếu:** [05_bottlenecks_build_data_logging.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/05_bottlenecks_build_data_logging.md)

- [ ] **`[STEP5-01]` Trong `load_data`: truyền Schema rõ ràng (`Float64` cho OHLCV) thay cho đọc `String` 2 lượt; kiểm tra $O(N)$ trước khi `.sort()`.**
- [ ] **`[STEP5-02]` Trong `RawDataCache::new`: kiểm tra `standard_names` & `DataType::Float64` trước `.to_string()`, dùng `cont_slice()` khi không null và `AHashMap`.**
- [ ] **`[STEP5-03]` Trong `precompute_timeframes` & `BacktestBuilder::build`: bật `fast_resample_ohlcv` trực tiếp trên `RawDataCache`, `drop(df)` sớm, xóa field chết `strategy` khỏi `BacktestBuilder`.**
- [ ] **`[STEP5-04]` Trong `fast_resample_ohlcv`: thay `times[i] / step_ns` mỗi nến bằng mốc `next_bucket_end` và chỉnh công thức `est_cap`.**
- [ ] **Kiểm chứng Step 5:** `cargo test --test test_fast_resample_parity`, kiểm tra tốc độ nạp CSV & `BacktestBuilder::build`.

---

### 🔄 STEP 6: Vòng Lặp `Engine` Ngoài `Broker`
> **Chi tiết tham chiếu:** [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md)

- [ ] **`[STEP6-01]` Gói cập nhật `high_water_mark`, `current_dd_pct`, `worst_trade_pct`, `consecutive_losses` vào trong `if let Some(early_exit) = &self.early_termination`.**
- [ ] **`[STEP6-02]` Tiền chuẩn hóa ngưỡng `EarlyTermination` 1 lần trước vòng lặp; chỉ đọc `last_trade_pnl` và chỉ chạy rule trade-only khi `closed_trades` tăng.**
- [ ] **`[STEP6-03]` Tối ưu `broker.position()` từ biến tổng hợp $O(1)$ hoặc tính lười theo yêu cầu trong `TickContext`.**
- [ ] **`[STEP6-04]` Đổi `execute_actions(&mut self, actions: &mut SmallVec<[Action; 4]>)` dùng `.drain(..)` thay cho `std::mem::take`.**
- [ ] **`[STEP6-05]` Tiền tính `candle_interval_ms` một lần trước vòng lặp, gắn vào `TickContext`.**
- [ ] **`[STEP6-06]` Tối ưu `run_with_dna` (bỏ `S::new(&Default::default())` nếu khả thi) và kiểm tra call site `Backtest::run`.**
- [ ] **Kiểm chứng Step 6:** `cargo test --lib`, `test_incremental_equity_shadow`, các test `early_termination` và `helios`.

---

### 🏦 STEP 7: `Broker` Phí, `DataView`, `tag` & Đóng Lệnh
> **Chi tiết tham chiếu:** [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md)

- [ ] **`[STEP7-01]` Thay `Box<dyn Fn>` `CommissionFn` bằng `commission_rate: f64` inline và lưu `entry_commission` trên `Trade` (giảm 4 virtual calls/lệnh $\to$ 0).**
- [ ] **`[STEP7-02]` Trong `Broker`, đọc giá bằng `self.data.close_at(self.i)` thay `get_current_close()`; rà soát chuyển `DataView::current_len` khỏi `AtomicUsize` và giảm bọc kép `Arc` trong `SharedData`.**
- [ ] **`[STEP7-03]` Lưu timestamp `i64` thô trên `Trade` (`open_trade`, `close_trade_internal`), tính `NaiveDateTime` lười; chỉ tính `peak_timestamp` khi thực sự lập đỉnh mới trong `update_peak`.**
- [ ] **`[STEP7-04]` Truyền `tag: None` cho mọi lệnh con/lệnh đóng (`parent_trade_id.is_some()`), hoặc chuyển `tag` sang `Option<CompactString>` / `Option<Arc<str>>`.**
- [ ] **`[STEP7-05]` Sửa SL/TP tại chỗ khi `sl_changed` / `tp_changed`, bổ sung hysteresis ở `AtrTrailingHandler`.**
- [ ] **`[STEP7-06]` Bỏ cấp phát `Vec<usize>` heap khi đóng nhiều lệnh (`exclusive_orders`, `close_position`, `execute_actions`, `finalize_trades`); tối ưu `margin_available()` (`* margin_rate`, không gọi 2 lần trong `process_orders`) và `trade_on_close` (`close_at`).**
- [ ] **Kiểm chứng Step 7:** `cargo test --lib`, `test_incremental_equity_shadow`, bộ integration tests `backtest` và `helios`.

---

### 🎯 STEP 8: Tái Cấu Trúc SL/TP Nội Sinh Trong `Trade` & `Order`
> **Chi tiết tham chiếu:** [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md)

- [ ] **`[STEP8-01]` Thiết kế khớp SL/TP trực tiếp trên `Trade` đang mở thay vì đẩy/đảo contingent `Order` qua lại 2 `VecDeque` ở mọi nến.**
- [ ] **`[STEP8-02]` Bỏ đệ quy `process_orders()` khi vào lệnh market có SL/TP (xử lý hit cùng nến trực tiếp sau `open_trade` và tính `RiskPolicy` đúng 1 lần).**
- [ ] **`[STEP8-03]` Dọn 2 trường chết `sl_price`, `tp_price` trên `Order`; thu gọn `Option` trên `Order`/`Trade` bằng sentinel; thêm `Copy` cho `RiskPolicy`.**
- [ ] **Kiểm chứng Step 8:** Đối chiếu chặt chẽ 100% lệnh/giá khớp/PnL trên toàn bộ `ferro_trade --tests` và `helios` tests.

---

### 🧮 STEP 9: Tối Ưu Sâu `Indicators` (`O(N)` & 0 Buffer Nháp — 3 Đợt)
> **Chi tiết tham chiếu:** [04_bottlenecks_indicators_and_mtf.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/04_bottlenecks_indicators_and_mtf.md)

- [ ] **`[STEP9-A]` Đợt 9a ($O(N)$):** Viết lại `z_score` và `wma` theo cửa sổ trượt $O(N)$.
- [ ] **`[STEP9-B]` Đợt 9b (Cắt mảng nháp):** Khử mảng nháp cỡ `len` & multi-pass ở `mfi` (4 mảng), `bbands` (4 mảng), `kama_slope` (2 mảng), `chaos_ratio` (2 mảng), `adx` (buffer & vòng chia 2), `rsi`, `macd` (kèm validate param sớm), `stddev`, `natr`; chỉ fill `NaN` phần `0..lookback`.
- [ ] **`[STEP9-C]` Đợt 9c (Gỡ `yata` & hoàn thiện):** Thay `yata` trong `sma`, `vwma`, `linreg_slope/angle`, `stochastic_oscillator` (Lemire Deque $O(N)$), `keltner_channel`, `cmo`, `cmf`; lưu `(usize, f64)` trong deque `dow_structure_channel`; dọn `t3`/`tema`/`dema`/`supertrend`/`atr_sma`; gỡ `zone` khỏi `stoch` (đồng bộ caller `helios`).
- [ ] **Kiểm chứng Step 9:** Parity tuyệt đối (`< 1e-12` / bit-exact) từng chỉ báo trước & sau sửa + benchmark tốc độ từng chỉ báo trên 43.200 nến.

---

### 🔄 STEP 10: Kiến Trúc `BacktestWorkspace` (Tái Sử Dụng Vùng Nhớ Mỗi Luồng) & `OnlineStats`
> **Chi tiết tham chiếu:** [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) (Mục 1 & Mục 2)

- [ ] **`[STEP10-01]` Thiết kế `BacktestWorkspace` (Thread-Local Scratchpad trong 1 phiên tối ưu của 1 Asset):**
  - Gom các buffer (`orders`, `trades`, `closed_trades`, `indicator_series`, `actions_buffer`) vào `BacktestWorkspace` có hàm `.reset()` (chỉ `.clear()` giữ `capacity`), khử hàng trăm ngàn lần `malloc/free` khi chạy 20,000 cá thể GA và tự động giải phóng 100% RAM ngay khi phiên GA của Asset đó kết thúc.
- [ ] **`[STEP10-02]` Tích hợp `OnlineStats` (Streaming Peak, MaxDD, Welford Return/Sortino) khi chạy GA:**
  - Khi chạy GA (`record_equity_curve = false`), tính trực tiếp các chỉ số thống kê trên thanh ghi CPU ngay trong mỗi bước nến đóng mà không cần ghi và quét lại mảng `equity_curve` 43,200 phần tử (tiết kiệm 345 KB RAM/cá thể).
- [ ] **Kiểm chứng Step 10:** Kiểm chứng kết quả `OnlineStats` khớp 100% với `equity_curve` truyền thống trên toàn bộ test suite.

---

### 🚀 STEP 11: Fast-Path Vị Thế Đơn `SinglePosition` (`!hedging`), Tách `ActiveTrade` & Gộp `OhlcBar`
> **Chi tiết tham chiếu:** [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) (Mục 3 & Mục 4)

- [ ] **`[STEP11-01]` Triển khai `PositionStorage::Single(Option<ActiveTrade>)` Fast-Path khi `!hedging && exclusive_orders`:**
  - Tối ưu $O(1)$ cho chế độ vị thế đơn (Helios V3 / Binance One-Way Mode) nhưng vẫn bảo toàn nhánh `PositionStorage::Multi(Vec<ActiveTrade>)` cho chế độ hedging, khóa chặt mọi kịch bản biên (Partial Close, Reversal Order, SL/TP cùng nến).
- [ ] **`[STEP11-02]` Tách `ActiveTrade` (Hot $\le 64$ bytes vừa khít 1 Cache Line) và `ClosedTrade` (Cold).**
- [ ] **`[STEP11-03]` Bổ sung mảng `bars: Arc<Vec<OhlcBar>>` (`#[repr(C, align(32))]`) vào `RawDataCache` để `Broker::next` đọc cả 4 giá `Open, High, Low, Close` trong 1 lần nạp Cache Line.**
- [ ] **Kiểm chứng Step 11:** Chạy toàn bộ 14/14 Integration Parity Tests của `ferro_trade` và test suite `helios` đảm bảo 0 sai lệch.

---

### 🌐 STEP 12: Đọc Chỉ Báo MTF Theo `Native-TF` (`MtfSeries` 0 Nhân Bản Mảng 43.200 Phần Tử)
> **Chi tiết tham chiếu:** [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) (Mục 5)

- [ ] **`[STEP12-01]` Đóng gói `MtfSeries { values: Arc<Vec<f64>>, lookup: Option<Arc<Vec<usize>>> }` trong `IndicatorManager` & `GlobalCache`:**
  - Lưu trực tiếp mảng chỉ báo HTF ở độ dài gốc (`180` phần tử cho `4h`, `2,880` phần tử cho `15m`) trong `GlobalCache` thay vì bung ra mảng 43,200 phần tử (giảm dung lượng RAM cache từ 3–240 lần).
  - Gắn con trỏ `Arc::clone(&resampled_entry.lookup)` vào `MtfSeries` ứng với từng `Handle` ngay lúc `Strategy::init` đăng ký chỉ báo theo gen DNA Timeframe.
  - Trong `Strategy::next`, `indicator_val(handle, i)` tự động tra cứu `values[lookup[i]]` với độ chính xác tuyệt đối 100% bit-for-bit mà `Strategy` không cần quan tâm chỉ báo thuộc Timeframe nào.
- [ ] **Kiểm chứng Step 12:** Unit test đối chiếu bit-for-bit (`val_native.to_bits() == val_aligned.to_bits()`) trên toàn bộ 9 khung thời gian `HELIOS_REQUIRED_TIMEFRAMES` với `HeliosStrategyV3`.

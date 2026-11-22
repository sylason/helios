# ✅ TODO (Working Checklist): Tối Ưu Hóa Toàn Diện Lõi `ferro_trade`

> **Lưu ý:** Đây là **Working Checklist (bản nháp)** tương ứng với lộ trình 13 Baby Steps (Step 0 $\to$ Step 12) tại [`ROADMAP_AND_PROGRESS.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/ROADMAP_AND_PROGRESS.md), [`06_baby_step_roadmap_9_steps.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/06_baby_step_roadmap_9_steps.md) và [`07_advanced_architecture_and_crates.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md).

---

## 🏁 Step 0: Đo Baseline Benchmark, Flamegraph & Bộ Đếm Hit/Miss `GlobalCache`
- [ ] Bổ sung bộ đếm nguyên tử lock-free `CacheTelemetry` (`indicator_hits`, `indicator_misses`, `custom_hits`, `custom_misses` với `Ordering::Relaxed`) vào `GlobalCache`.
- [ ] Đồng bộ/Tạo mới file Benchmark & Flamegraph bám sát cấu hình thực tế của `walk_forward_smart_seed.rs` (`ETHUSDT`, 9 timeframes `HELIOS_REQUIRED_TIMEFRAMES`, vốn `$60`, đòn bẩy `20x`, phí `0.04%`, đầy đủ `QuoteVolume`/`TakerBuyVolume`/`TradeCount`), hỗ trợ cả **Single DNA Hot-Loop** và **Multi-DNA LHS Batch (1,000 DNA)**.
- [ ] Chạy và ghi nhận số liệu Baseline gốc (Thời gian ms/run, Tỷ lệ Cache Hit/Miss %, Top hàm tốn CPU trên Flamegraph) vào `ROADMAP_AND_PROGRESS.md`.

---

## 🪜 Step 1: Hạ Tầng Build, `mimalloc`, Logger/Webhook & Infeasible Fast-Abort
- [ ] Đồng bộ `rustflags = ["-C", "target-cpu=native"]` lên `.cargo/config.toml` phạm vi workspace / crate downstream (`helios`, `trading_bot`).
- [ ] Bật `release_max_level_info` cho `log` & `tracing`, nâng `lto = "fat"` ở `[profile.release]`, tỉa feature thừa của `polars` & `tokio` trong `ferro_trade/Cargo.toml`.
- [ ] Đấu nối `mimalloc` (`#[global_allocator]`) cho các binary/example chạy GA (tránh xung đột allocator ở `lib.rs`).
- [ ] Trong `engine.rs` nhánh `InfeasibleIndicator`: trả về `PackedStats` trực tiếp $O(1)$, bỏ `equity_curve.fill()` và bỏ gọi `compute_stats`.
- [ ] Dọn `logger.rs` (thêm global filter, async stdout, chống format trùng 3–4 lần) và `utils/notification.rs` (chỉ dựng JSON ở background thread sau `try_send`).
- **Kiểm chứng Step 1:** `cargo test --lib` (`ferro_trade`, `helios`), `cargo check` toàn workspace, đo benchmark trước/sau `mimalloc` + `target-cpu=native`.

---

## 🪜 Step 2: Tối Ưu `DnaMappableMacro` (`ferro_trade_derive`)
- [ ] Cache mảng variant của Enum 1 lần bằng `OnceLock` (thay cho `FromStr::from_str` và `IntoEnumIterator::iter().nth()` mỗi cá thể).
- [ ] Với trường `String`: dùng `.clear()` + `.push_str()` tái sử dụng buffer thay cho `.to_string()`.
- [ ] Precompute `const INV_STEP: f64 = 1.0 / #m_step;` để nhân thay vì chia float runtime.
- [ ] Kiểm tra `dna.len() >= Self::DNA_WIDTH` (hoặc slice) ở đầu `update_from_dna()` để triệt tiêu bounds-check lặp từng trường; cân nhắc `#[inline]` cho struct lớn.
- **Kiểm chứng Step 2:** `cargo test --test test_dna_macro --test test_dna_defaults --test test_dna_ma_type`, benchmark vòng lặp `update_from_dna`.

---

## 🪜 Step 3: Khóa Đứt Cổ Chai `GlobalCache`, `Manager` & `InitContext`
- [ ] Bọc `GlobalCache::indicators` thành `Cache<CacheKey, Arc<IndicatorResult>>`, đổi `raw_values` sang `SmallVec`, dùng `.build_with_hasher(ahash::RandomState::new())`.
- [ ] Dùng cơ chế gộp key (`get_with`) cho pha Cache Miss để triệt tiêu Thundering Herd trên nhiều luồng Rayon.
- [ ] Đánh `#[repr(u8)]` cho `Timeframe` và thay 2 `RwLock<AHashMap>` của MTF bằng mảng `[OnceLock<Arc<...>>; 19]` lock-free $O(1)$.
- [ ] Sửa `IndicatorManager::add_raw_cached` gọi `register_indicator_with_warmup(..., result.warmup_counts[0])` (bỏ vòng quét lại `NaN` và `name.to_string()` khi hợp lệ).
- [ ] Tách fast-path 1-output / fixed-arity trên `InitContext` không qua `Vec` trung gian; truyền `&[DataColumn]` tĩnh từ `factory/bulk.rs`; move `indicator_type` thay cho `.clone()`.
- [ ] Tối ưu `map_indicator_to_base_tf` (RLE fill theo đoạn nến tăng dần & gộp 2–3 outputs trong 1 pass; suy ra `warmup_counts` từ mảng ngắn gốc).
- [ ] Thu gọn `DataColumn::Indicator` / bọc `Box` cho `IndicatorType::Custom`.
- **Kiểm chứng Step 3:** `cargo test --lib` (`manager`, `factory`), `test_adx_di_parity`, `infeasible_warmup_guard_test`, kiểm tra đa luồng `GlobalCache`.

---

## 🪜 Step 4: Dọn `Stats Engine` (Giữ Nguyên API `PackedStats`)
- [ ] Gộp `compute_weekend_ratio` vào lượt duyệt duy nhất của `compute_daily_annualized_metrics_streaming`; chỉ chạy sau khi check `freq_days`.
- [ ] Xóa `last_equity_of_day = equity_curve[i]` khỏi thân vòng lặp Stage 3 (chỉ đọc `equity_curve[i - 1]` tại nhánh đổi ngày); tối ưu fallback `ts < 0` & gộp `powf` thành `ann_factor * ann_factor`.
- [ ] Sửa phụ thuộc `StatMask`: gỡ `CAGR` khỏi `needs_daily_metrics`, bỏ `DAILY_RESAMPLE` khỏi `ALPHA`, gộp `EXPOSURE_TIME_PCT` vào Stage 1 (tách nhánh `#[cold]` cho unsorted), tách `AVG_DRAWDOWN_PCT` khỏi Duration trong `fast_path`.
- [ ] Truyền cờ chi tiết vào `compute_daily_annualized_metrics_streaming` và Stage 0.
- [ ] Dùng `plateau_min_equity` khử phép chia từng nến trong `compute_drawdown_metrics_streaming`, bỏ `f64 -> NS_IN_DAY -> i128` ở Full Path.
- [ ] Trong Stage 1: chỉ tính `pl` / `ret` (`t.pl_pct`) khi flag cần; đổi duration sang `i64`. Trong Stage 4: mang `prev_ln_e`/`prev_ln_m` hoặc `inv_n`.
- [ ] SIMD 4-lane cho `EQUITY_PEAK`, tối ưu `math.rs` (single-pass/tiling, `geometric_mean`), zero-alloc `Display for PackedStats`, `FromIterator<StatItem>`. *(Tùy chọn cân nhắc struct `GaStats` siêu gọn).*
- **Kiểm chứng Step 4:** Toàn bộ unit tests `stats::*` (`test_single_pass_trade_metrics_parity`, `test_threshold_daily_and_weekend_parity`, `test_streaming_benchmark_beta_alpha_parity`, `test_simd_math_epsilon_parity_vs_welford`, `test_compute_stats_*`).

---

## 🪜 Step 5: Nạp CSV & Bật `fast_resample_ohlcv`
- [ ] Trong `load_data`: truyền Schema rõ ràng (`Float64` cho OHLCV) thay cho đọc `String` 2 lượt; kiểm tra $O(N)$ trước khi `.sort()`.
- [ ] Trong `RawDataCache::new`: kiểm tra `standard_names` & `DataType::Float64` trước `.to_string()`, dùng `cont_slice()` khi không null và `AHashMap`.
- [ ] Trong `precompute_timeframes` & `BacktestBuilder::build`: bật `fast_resample_ohlcv` trực tiếp trên `RawDataCache`, `drop(df)` sớm, xóa field chết `strategy` khỏi `BacktestBuilder`.
- [ ] Trong `fast_resample_ohlcv`: thay `times[i] / step_ns` mỗi nến bằng mốc `next_bucket_end` và chỉnh công thức `est_cap`.
- **Kiểm chứng Step 5:** `cargo test --test test_fast_resample_parity`, kiểm tra tốc độ nạp CSV & `BacktestBuilder::build`.

---

## 🪜 Step 6: Vòng Lặp `Engine` Ngoài `Broker`
- [ ] Gói cập nhật `high_water_mark`, `current_dd_pct`, `worst_trade_pct`, `consecutive_losses` vào trong `if let Some(early_exit) = &self.early_termination`.
- [ ] Tiền chuẩn hóa ngưỡng `EarlyTermination` 1 lần trước vòng lặp; chỉ đọc `last_trade_pnl` và chỉ chạy rule trade-only khi `closed_trades` tăng.
- [ ] Tối ưu `broker.position()` từ biến tổng hợp $O(1)$ hoặc tính lười theo yêu cầu trong `TickContext`.
- [ ] Đổi `execute_actions(&mut self, actions: &mut SmallVec<[Action; 4]>)` dùng `.drain(..)` thay cho `std::mem::take`.
- [ ] Tiền tính `candle_interval_ms` một lần trước vòng lặp, gắn vào `TickContext`.
- [ ] *(Thảo luận thêm)* Tối ưu `run_with_dna` (bỏ `S::new(&Default::default())`) và kiểm tra call site `Backtest::run`.
- **Kiểm chứng Step 6:** `cargo test --lib`, `test_incremental_equity_shadow`, các test `early_termination` và `helios`.

---

## 🪜 Step 7: `Broker` Phí, `DataView`, `tag` & Đóng Lệnh
- [ ] Thay `Box<dyn Fn>` `CommissionFn` bằng `commission_rate: f64` inline và lưu `entry_commission` trên `Trade` (giảm 4 virtual calls/lệnh $\rightarrow$ 0).
- [ ] Trong `Broker`, đọc giá bằng `self.data.close_at(self.i)` thay `get_current_close()`; rà soát chuyển `DataView::current_len` khỏi `AtomicUsize` và giảm bọc kép `Arc` trong `SharedData`.
- [ ] Lưu timestamp `i64` thô trên `Trade` (`open_trade`, `close_trade_internal`), tính `NaiveDateTime` lười; chỉ tính `peak_timestamp` khi thực sự lập đỉnh mới trong `update_peak`.
- [ ] Truyền `tag: None` cho mọi lệnh con/lệnh đóng (`parent_trade_id.is_some()`), hoặc chuyển `tag` sang `Option<Arc<str>>`.
- [ ] Sửa SL/TP tại chỗ khi `sl_changed` / `tp_changed`, bổ sung hysteresis ở `AtrTrailingHandler`.
- [ ] Bỏ cấp phát `Vec<usize>` heap khi đóng nhiều lệnh (`exclusive_orders`, `close_position`, `execute_actions`, `finalize_trades`); tối ưu `margin_available()` (`* margin_rate`, không gọi 2 lần trong `process_orders`) và `trade_on_close` (`close_at`).
- **Kiểm chứng Step 7:** `cargo test --lib`, `test_incremental_equity_shadow`, bộ integration tests `backtest` và `helios`.

---

## 🪜 Step 8: Tái Cấu Trúc SL/TP Nội Sinh Trong `Trade` & `Order`
- [ ] Thiết kế khớp SL/TP trực tiếp trên `Trade` đang mở thay vì đẩy/đảo contingent `Order` qua lại 2 `VecDeque` ở mọi nến.
- [ ] Bỏ đệ quy `process_orders()` khi vào lệnh market có SL/TP (xử lý hit cùng nến trực tiếp sau `open_trade` và tính `RiskPolicy` đúng 1 lần).
- [ ] Dọn 2 trường chết `sl_price`, `tp_price` trên `Order`; thu gọn `Option` trên `Order`/`Trade` bằng sentinel; thêm `Copy` cho `RiskPolicy`.
- **Kiểm chứng Step 8:** Đối chiếu chặt chẽ 100% lệnh/giá khớp/PnL trên toàn bộ `ferro_trade --tests` và `helios` tests.

---

## 🪜 Step 9: Tối Ưu Sâu `Indicators` (`O(N)` & 0 Buffer Nháp)
- [ ] **Đợt 9a ($O(N)$):** Viết lại `z_score` và `wma` theo cửa sổ trượt $O(N)$.
- [ ] **Đợt 9b (Cắt mảng nháp):** Khử mảng nháp cỡ `len` & multi-pass ở `mfi` (4 mảng), `bbands` (4 mảng), `kama_slope` (2 mảng), `chaos_ratio` (2 mảng), `adx` (buffer & vòng chia 2), `rsi`, `macd` (kèm validate param sớm), `stddev`, `natr`; chỉ fill `NaN` phần `0..lookback`.
- [ ] **Đợt 9c (Gỡ `yata` & hoàn thiện):** Thay `yata` trong `sma`, `vwma`, `linreg_slope/angle`, `stochastic_oscillator` (Lemire Deque $O(N)$), `keltner_channel`, `cmo`, `cmf`; lưu `(usize, f64)` trong deque `dow_structure_channel`; dọn `t3`/`tema`/`dema`/`supertrend`/`atr_sma`; gỡ `zone` khỏi `stoch` (đồng bộ caller `helios`).
- **Kiểm chứng Step 9:** Parity tuyệt đối (`< 1e-12` / bit-exact) từng chỉ báo trước & sau sửa + benchmark tốc độ từng chỉ báo trên 43.200 nến.

---

## 🔄 Step 10: Kiến Trúc `BacktestWorkspace` (Tái Sử Dụng Vùng Nhớ Mỗi Luồng) & `OnlineStats`
- [ ] Gom các buffer làm việc (`orders`, `trades`, `closed_trades`, `indicator_series`, `actions_buffer`) vào `BacktestWorkspace` có hàm `.reset()` để mỗi luồng Rayon tái sử dụng qua 20,000 cá thể DNA trong 1 phiên tối ưu của 1 Asset (và tự hủy sạch RAM khi phiên kết thúc).
- [ ] Tích hợp `OnlineStats` (Streaming Peak, MaxDD, Welford Return/Sortino) ngay trong bước tiến nến khi chạy GA (`record_equity_curve = false`), loại bỏ việc ghi và quét lại mảng `equity_curve` 43.200 phần tử.
- **Kiểm chứng Step 10:** Đối chiếu 1:1 giữa `OnlineStats` và `equity_curve` truyền thống trên toàn bộ test suite.

---

## 🚀 Step 11: Fast-Path Vị Thế Đơn `SinglePosition` (`!hedging`), Tách `ActiveTrade` & `OhlcBar`
- [ ] Triển khai `PositionStorage::Single(Option<ActiveTrade>)` Fast-Path $O(1)$ khi `!hedging && exclusive_orders` (giữ nguyên nhánh `Multi(Vec<ActiveTrade>)` cho chế độ hedging).
- [ ] Tách `ActiveTrade` (Hot $\le 64$ bytes vừa khít 1 CPU Cache Line) và `ClosedTrade` (Cold).
- [ ] Bổ sung mảng `bars: Arc<Vec<OhlcBar>>` (`#[repr(C, align(32))]`) vào `RawDataCache` để `Broker::next` nạp cả 4 giá `Open, High, Low, Close` trong 1 lần đọc Cache Line.
- **Kiểm chứng Step 11:** Chạy toàn bộ 14/14 bộ Integration Parity Tests của `ferro_trade` và test suite `helios` đảm bảo 0 sai lệch.

---

## 🌐 Step 12: Đọc Chỉ Báo MTF Theo `Native-TF` (`MtfSeries` 0 Nhân Bản Mảng 43.200 Phần Tử)
- [ ] Lưu mảng chỉ báo HTF ở độ dài gốc (`180`–`2.880` phần tử) trong `GlobalCache` thay vì bung ra mảng 43.200 phần tử (giảm dung lượng cache từ 3–240 lần).
- [ ] Đóng gói `MtfSeries { values: Arc<Vec<f64>>, lookup: Option<Arc<Vec<usize>>> }` trong `IndicatorManager` theo từng `Handle` lúc `Strategy::init` đăng ký chỉ báo với gen DNA Timeframe tương ứng.
- [ ] Trong `Strategy::next`, `indicator_val(handle, i)` tự động tra cứu `values[lookup[i]]` với độ chính xác 100% bit-for-bit mà không cần sửa code chiến thuật.
- **Kiểm chứng Step 12:** Unit test đối chiếu bit-for-bit (`val_native.to_bits() == val_aligned.to_bits()`) trên toàn bộ 9 khung thời gian `HELIOS_REQUIRED_TIMEFRAMES`.

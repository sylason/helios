# 🐝 SWARM EXECUTION BLUEPRINT — Tối Ưu Toàn Diện `ferro_trade` (8 Plans · 3 Waves · Zero Collision)

> **Tạo bởi:** `/swarm-planner` (2026-11-27)  
> **Tổng phạm vi:** 8 bản Plan độc lập (`A2`, `A3+A4`, `B1`, `B2`, `B3`, `B4`, `C1`, `C2`) được kiểm toán xung đột 3 cấp, chia thành **3 Wave tuần tự** (mỗi Wave có `1–4` Coder Workers + `1` Monitor, có cổng đo `benchmark_ferro_flamegraph` sau từng Wave).

---

## 1. Kiểm Tra Thứ Tự Phụ Thuộc (Dependency & Order Audit)

- **Phụ thuộc cứng 1:** `Plan A2` $\to$ `Plan A3+A4` và `Plan B3` (vì A3+A4 tiêu thụ `RawDataCache::with_custom_column` & Lazy `[OnceLock; 19]` của A2; còn B3 chỉnh tiếp `global_cache.rs` & `context.rs` ngay trên nền A2).
- **Phụ thuộc cứng 2:** `Plan B1` $\to$ `Plan A3+A4` và `Plan C1` (vì B1 chỉnh `ferro_trade/Cargo.toml` và `engine.rs` nhánh Infeasible; tách sang Wave 1 trước A3+A4 và C1 để triệt tiêu 100% xung đột `Cargo.toml` & `engine.rs`).
- **Phụ thuộc cứng 3:** `Plan C1` $\to$ `Plan C2` (cùng chỉnh lõi `broker.rs`, `trade.rs`, `order.rs`, `engine.rs`; bắt buộc pass 100% 14 bộ Integration Parity Tests sau C1 rồi mới mở Wave 3 cho C2).
- **Song song an toàn (Cấp 0 — 0% trùng file):**
  - **Wave 1:** `A2` + `B1` + `B2` + `B4` (**4/4 hoàn toàn độc lập file!**)
  - **Wave 2:** `A3+A4` + `B3` + `C1` (duy nhất 1 điểm giao interface `Broker::new` tại `helios_bridge.rs:69` được khóa bằng Hợp Đồng Merge).
  - **Wave 3:** `C2` + `verifier` (tập trung an toàn tuyệt đối cho tái cấu trúc SL/TP nội sinh).

---

## 2. Ma Trận Xung Đột 3 Cấp (File & Interface Collision Matrix)

| Tài nguyên / File | Các Plan chạm tới | Cấp xung đột | Cách xử lý bắt buộc |
| :--- | :--- | :---: | :--- |
| `ferro_trade_derive/src/lib.rs` | Chỉ `B2` | **Cấp 0 (Sạch)** | Độc quyền `worker-b2` ở Wave 1. |
| `indicators/calculate/bulk.rs` | Chỉ `B4` | **Cấp 0 (Sạch)** | Độc quyền `worker-b4` ở Wave 1. |
| `logger.rs`, `notification.rs`, `bot_engine/.cargo/config.toml` | Chỉ `B1` | **Cấp 0 (Sạch)** | Độc quyền `worker-b1` ở Wave 1. |
| `timeframe.rs`, `test_adx_di_parity.rs` | Chỉ `A2` | **Cấp 0 (Sạch)** | Độc quyền `worker-a2` ở Wave 1. |
| `global_cache.rs`, `context.rs` | `A2` $\to$ `B3` | **Cấp 2 (Đụng lõi)** | Tách Wave: `A2` (Wave 1) $\to$ Merge $\to$ `B3` (Wave 2). |
| `cache.rs`, `data.rs`, `builder.rs`, `resample.rs` | `A2` $\to$ `A3+A4` | **Cấp 2 (Đụng lõi)** | Tách Wave: `A2` (Wave 1) $\to$ Merge $\to$ `A3+A4` (Wave 2). |
| `ferro_trade/Cargo.toml` | `B1` $\to$ `A3+A4` | **Cấp 2 (Đụng file)** | Tách Wave: `B1` (Wave 1) $\to$ Merge $\to$ `A3+A4` (Wave 2). |
| `engine.rs` | `B1` $\to$ `C1` $\to$ `C2` | **Cấp 2 (Đụng lõi)** | Tách 3 Wave tuần tự: `B1` (W1) $\to$ `C1` (W2) $\to$ `C2` (W3). |
| `broker.rs`, `trade.rs`, `order.rs` | `C1` $\to$ `C2` | **Cấp 2 (Đụng lõi)** | Tách Wave: `C1` (Wave 2) $\to$ Merge & Test 14 parity suites $\to$ `C2` (Wave 3). |
| `helios_bridge.rs:69` (`Broker::new`) | `A3+A4` (sở hữu file) & `C1` (đổi chữ ký `Broker::new`) | **Cấp 1 (Giao interface)** | Hợp Đồng Merge Wave 2: `worker-c1` **CẤM sửa `helios_bridge.rs`**; Coordinator cập nhật đúng 1 dòng gọi `Broker::new(..., commission_rate)` trong `helios_bridge.rs` ngay khi gộp Wave 2! |

---

## 3. Bản Đồ Phân Cấp 3 Waves & Brief Mẫu Tự Đủ Ngữ Cảnh

### 🌊 WAVE 1 (4 Coder Workers + 1 Monitor — 100% Zero File-Collision)

1. **`worker-a2`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_a2_timeframe_lazy_mtf.md`
   - **File được sửa:** `ferro_trade/src/data/timeframe.rs`, `ferro_trade/src/data/cache.rs`, `ferro_trade/src/data.rs`, `ferro_trade/src/data/global_cache.rs`, `ferro_trade/src/utils/resample.rs`, `ferro_trade/src/backtest/context.rs`, `ferro_trade/src/backtest/builder.rs`, `ferro_trade/tests/test_adx_di_parity.rs`.
   - **File CẤM ĐỤNG:** `Cargo.toml`, `engine.rs`, `ferro_trade_derive/*`, `indicators/calculate/bulk.rs`, `logger.rs`, `notification.rs`, `trading_bot/*`, `helios/*`.
   - **Hợp đồng kỹ thuật:** Clamp `tf < base_tf` lên `base_tf`; Custom Serde `Timeframe` nhận `"15m"` & `"T15m"` và xuất `"15m"`; `[OnceLock<Arc<ResampledEntry>>; Timeframe::COUNT]`; `RawDataCache::with_custom_column` + `base_bar_ns` (Median `[i64; 65]`).
   - **Verify:** `cargo test --jobs 1 --lib` + `cargo test --jobs 1 --release --test test_fast_resample_parity --test test_adx_di_parity --test infeasible_warmup_guard_test`. Báo `[done] + tóm tắt diff + kết quả test`.

2. **`worker-b1`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_b1_infra_build.md`
   - **File được sửa:** `ferro_trade/Cargo.toml`, `trading_bot/bot_engine/.cargo/config.toml` (NEW), `trading_bot/bot_engine/Cargo.toml` (chỉ thêm `mimalloc`), `trading_bot/bot_engine/examples/benchmark_ferro_flamegraph.rs`, `trading_bot/bot_engine/examples/walk_forward_smart_seed.rs`, `ferro_trade/src/backtest/engine.rs` (CHỈ nhánh `InfeasibleIndicator` `L254-294`), `ferro_trade/src/logger.rs`, `ferro_trade/src/utils/notification.rs`.
   - **File CẤM ĐỤNG:** `data/*`, `utils/resample.rs`, `context.rs`, `builder.rs`, `ferro_trade_derive/*`, `indicators/*`, `broker/*`, `bot_engine/src/*`.
   - **Verify:** `cargo test --jobs 1 --lib` + `cargo test --jobs 1 --test infeasible_warmup_guard_test` trong `ferro_trade`. Báo `[done] + tóm tắt diff + kết quả test`.

3. **`worker-b2`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_b2_dna_macro.md`
   - **File được sửa:** `ferro_trade/ferro_trade_derive/src/lib.rs` (và thêm unit test `dna_signature` trong `ferro_trade/src/optimizer/params.rs` phần `#[cfg(test)]`).
   - **File CẤM ĐỤNG:** Toàn bộ các file khác ngoài `ferro_trade_derive/src/lib.rs` và `#[cfg(test)]` của `params.rs`.
   - **Verify:** `cargo test --jobs 1 --lib optimizer::params::tests` + `cargo test --jobs 1 --test test_dna_macro --test test_dna_defaults --test test_dna_ma_type`. Báo `[done] + tóm tắt diff + kết quả test`.

4. **`worker-b4`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_b4_zscore_on.md`
   - **File được sửa:** CHỈ hàm `z_score` và `#[cfg(test)]` tương ứng trong `ferro_trade/src/indicators/calculate/bulk.rs`.
   - **File CẤM ĐỤNG:** Mọi hàm `kand`/`yata` khác và mọi file khác trong workspace.
   - **Verify:** `cargo test --jobs 1 --lib indicators::calculate::bulk::tests::test_z_score` (đối chứng `< 1e-10` với bản Two-Pass cũ trên 20.000 nến, `$1e6`, `$1e-5`, flatline, `NaN`). Báo `[done] + tóm tắt diff + kết quả test`.

5. **`monitor`** (`workspace: "inherit"`): Load `swarm_monitor`, canh stall tự động.

> **Cổng Hậu Gộp Wave 1 (Coordinator):** Merge 4 nhánh $\to$ `cargo test --lib` (`ferro_trade`, `helios`) + `cargo check --all-targets` (`bot_engine`) $\to$ chạy `benchmark_ferro_flamegraph` xác nhận `Trades = 545 | Return = -54.26% | MaxDD = -58.64%` và ghi số liệu Wave 1 vào `ROADMAP_AND_PROGRESS.md`.

---

### 🌊 WAVE 2 (3 Coder Workers + 1 Monitor — Sau Khi Wave 1 Đã Merge & Pass 100%)

1. **`worker-a34`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_a3_a4_remove_polars.md`
   - **File được sửa:** `Cargo.toml` của 3 crate (gỡ `polars`, thêm `csv`), `cache.rs`, `data.rs`, `builder.rs`, `error.rs`, `resample.rs`, `prospector.rs`, `test_fast_resample_parity.rs`, `helios/examples/*`, `bot_engine/src/optimizer/helios_bridge.rs`, `prospector_runner.rs`, `bot_engine/examples/benchmark_ferro_flamegraph.rs`, `test_fast_resample_binance.rs`.
   - **File CẤM ĐỤNG:** `global_cache.rs`, `manager.rs`, `context.rs`, `broker/*`, `engine.rs` (trừ test `make_tiny_df` nếu cần — ưu tiên để Coordinator hoặc ghi rõ).
   - **Verify:** `cargo test --jobs 1 --lib` ở 3 crate + xác nhận `cargo tree` không còn `polars`.

2. **`worker-b3`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_b3_global_cache.md`
   - **File được sửa:** `ferro_trade/src/data/global_cache.rs`, `ferro_trade/src/backtest/manager.rs`, `ferro_trade/src/backtest/context.rs`, `ferro_trade/src/indicators/factory/bulk.rs`.
   - **File CẤM ĐỤNG:** `Cargo.toml`, `cache.rs`, `data.rs`, `builder.rs`, `resample.rs`, `broker/*`, `engine.rs`, `bot_engine/*`.
   - **Verify:** `cargo test --jobs 1 --lib backtest::manager::tests` + `cargo test --jobs 1 --test test_adx_di_parity --test infeasible_warmup_guard_test`.

3. **`worker-c1`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_c1_engine_broker_cleanup.md`
   - **File được sửa:** `ferro_trade/src/broker/broker.rs`, `ferro_trade/src/broker/trade.rs`, `ferro_trade/src/broker/order.rs`, `ferro_trade/src/backtest/engine.rs` (phần vòng lặp & `Broker::new`).
   - **File CẤM ĐỤNG:** `bot_engine/src/optimizer/helios_bridge.rs` (nhường `worker-a34`; Coordinator cập nhật đúng 1 dòng gọi `Broker::new(..., commission_rate)` lúc merge Wave 2!), `global_cache.rs`, `context.rs`, `manager.rs`.
   - **Verify:** `cargo test --jobs 1 --lib` + `cargo test --jobs 1 --release --tests` trong `ferro_trade`.

4. **`monitor`** (`workspace: "inherit"`): Canh stall tự động.

> **Cổng Hậu Gộp Wave 2 (Coordinator):** Merge 3 nhánh $\to$ đồng bộ 1 dòng `Broker::new` trong `helios_bridge.rs` $\to$ chạy test cả 3 crate + `benchmark_ferro_flamegraph` xác nhận `Trades = 545 | Return = -54.26% | MaxDD = -58.64%` và `0 polars`!

---

### 🌊 WAVE 3 (1 Coder Worker + 1 Verifier + 1 Monitor — Sau Khi Wave 2 Đã Merge & Pass 100%)

1. **`worker-c2`** (`workspace: "share"`):
   - **Plan:** `C:\Users\PC\.gemini\antigravity\brain\b4430ba2-b376-4456-9451-3cb7db3948c3\implementation_plan_c2_intrinsic_sltp_and_o1_pos.md`
   - **File được sửa:** `ferro_trade/src/broker/broker.rs`, `ferro_trade/src/broker/order.rs`, `ferro_trade/src/broker/policies.rs`, `ferro_trade/src/backtest/engine.rs`.
   - **Verify:** `cargo test --jobs 1 --lib` + `cargo test --jobs 1 --release --tests` trong `ferro_trade`.

2. **`verifier`** (`workspace: "inherit"`): Sau khi merge `worker-c2`, chạy trọn bộ test suite 3 crate (`ferro_trade`, `helios`, `bot_engine`) + chạy `benchmark_ferro_flamegraph` so sánh với Baseline gốc (`Setup: 39.68 ms`, `Cold: 118.49 ms`, `Warm: 58.59 ms`) và xác minh 100% Parity (`Trades = 545 | Return = -54.26% | MaxDD = -58.64%`).

3. **`monitor`** (`workspace: "inherit"`): Canh stall tự động.

> **Cổng Hậu Gộp Cuối (Coordinator):** Chạy `/helios-post-check` trước khi xuất lệnh `git commit` cho từng repo!

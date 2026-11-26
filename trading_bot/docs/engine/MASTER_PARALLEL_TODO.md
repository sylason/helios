# 🗺️ MASTER PARALLEL PLAN & TODO — `trading_bot::bot_engine`

> **Ngày lập:** 2026-11-21 | **Mốc Ground Truth Codebase:** Commit `6ffe5fc7` (đã hoàn thành Chặng 3C: `initial_sl_price` bất biến, `extract_tp_price`, Cooldown B1)  
> **Phạm vi:** Toàn bộ lõi `trading_bot/bot_engine` (khoan làm `bot_desktop_client` UI) + khớp nối kiến trúc **Multi-Asset / Multi-Broker (`cTrader` Forex & các sàn/đầu đọc dữ liệu tương lai)** từ [`bot_engine_forex`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/bot_engine_forex/00_INDEX_AND_MULTI_EXCHANGE_VISION.md).  
> **Nguyên tắc điều phối:** **Zero File-Collision (Cô lập file tuyệt đối)** — Mọi Track trong cùng 1 Đợt Sóng sở hữu danh sách file `.rs` độc quyền, có thể mở song song nhiều Conversation cùng lúc mà **0% xung đột mã nguồn**.

---

## 🔒 LUẬT CỨNG KHI CHẠY SONG SONG NHIỀU CONVERSATION (BẮT BUỘC ĐỌC)

Để 5–6 Conversation chạy đồng thời trên cùng 1 workspace mà không gây lỗi biên dịch hay ghi đè code của nhau:

1. **Khóa Hợp Đồng Giao Diện (Frozen Interfaces) trong Đợt Sóng 1:**
   - **KHÔNG** thay đổi chữ ký (signature) hiện có của các trait/struct dùng chung:
     - `ExecutionEngine` ([execution/engine.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/engine.rs))
     - `CandleRepository`, `StrategyRepository` ([models/repository.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/repository.rs))
     - `Candle`, `CandleExtras`, `AccountEvent`, `LivePositionState`
   - Nếu bắt buộc thêm hàm mới vào trait $\rightarrow$ **bắt buộc có default implementation** để không làm gãy compile các Track khác.
2. **Độc Quyền File Tuyệt Đối:** Mỗi Conversation chỉ được phép sửa các file nằm trong cột **File Độc Quyền** của Track mình. Nếu phát hiện lỗi ở file thuộc Track khác $\rightarrow$ chỉ ghi chú lại, **tuyệt đối không tự ý sửa lấn sân**.
3. **Không đụng `Cargo.toml` trong Sóng 1:** Sóng 1 dùng 100% dependencies hiện có (`tokio`, `rusqlite`, `polars`, `binance-sdk`, `rust_decimal`, `ferro_trade`, `helios`).
4. **Quy trình từng Track (Docs-First & Baby Steps):**
   - Trong mỗi Conversation: `(1) Đọc kỹ file độc quyền` $\rightarrow$ `(2) Thảo luận & chốt Spec ngắn vào trading_bot/docs/engine/tracks/<track_id>/SPEC.md` $\rightarrow$ `(3) Code + Unit/Integration Test` $\rightarrow$ `(4) Chạy cargo test --lib <module>` $\rightarrow$ `(5) Người dùng git add <file của track> && git commit riêng`.

---

## 📊 TỔNG QUAN 3 ĐỢT SÓNG TRIỂN KHAI (WAVE ARCHITECTURE)

```mermaid
flowchart LR
    subgraph W1 ["🌊 SÓNG 1: Vá Lõi & Làm Sạch Walk-Forward (Chạy Song Song 6 Conversations)"]
        T1A["🟦 Track 1A<br/>Optimizer & WFE Gate"]
        T1B["🟩 Track 1B<br/>Paper Execution Fidelity"]
        T1C["🟨 Track 1C<br/>Bridge Speed & Actor"]
        T1D["🟪 Track 1D<br/>SQLite & Network 24/7"]
        T1E["🟥 Track 1E<br/>Binance Live Safety"]
        T1F["🟧 Track 1F<br/>Docs + Forex Research"]
    end

    subgraph W2 ["🌊 SÓNG 2: Khung Multi-Asset & Multi-Broker (Song Song 3 Conversations)"]
        T2A["🔷 Track 2A<br/>Hexagonal Ports & Specs"]
        T2B["🔷 Track 2B<br/>EngineController + FSM + Shared WS"]
        T2C["🔷 Track 2C<br/>PortfolioGuardian & Capital Floor"]
    end

    subgraph W3 ["🌊 SÓNG 3: Cắm Sàn Forex cTrader & Mở Rộng (Song Song 3 Conversations)"]
        T3A["🟣 Track 3A<br/>cTrader Protobuf & Auth"]
        T3B["🟣 Track 3B<br/>Forex Feed & SessionGuard"]
        T3C["🟣 Track 3C<br/>cTrader Exec & Forex Paper"]
    end

    W1 --> W2 --> W3
```

---

## 🌊 ĐỢT SÓNG 1 — CHẠY SONG SONG NGAY LẬP TỨC (6 TRACKS ĐỘC LẬP)

> **Ưu tiên sống còn:** 3 Track đầu (**1A, 1B, 1C**) phục vụ trực tiếp cho việc **chạy Walk-Forward Test Helios V3 chính xác 100% và nhanh**. 3 Track sau (**1D, 1E, 1F**) chạy song song hoàn toàn độc lập để xây nền 24/7, khóa an toàn Live và dọn docs/nghiên cứu Forex.

---

### 🟦 TRACK 1A — Optimizer Integrity & WFE Gate (Ưu tiên #1 — Chặng 1)
- **Mục tiêu:** Đảm bảo GA Optimizer (`ProspectorRunner`) và cổng thẩm định OOS (`WFE Gate`) hoàn toàn đồng nhất về cấu hình tài khoản, không fail-open, không có tham số chết, sẵn sàng chạy đa cặp tiền.
- **Thư mục Spec:** `trading_bot/docs/engine/tracks/track_1a_optimizer_wfe/`
- **File `.rs` Độc Quyền:**
  - [`src/optimizer/prospector_runner.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs)
  - [`examples/walk_forward_smart_seed.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs) *(chỉ đồng bộ log stats key & config)*

#### Checklist Tasks (Track 1A)
- [ ] **`[BE-OPT-01]` [P0] Đồng nhất Config Tài Khoản giữa In-Sample Train & OOS WFE Gate:**
  - *Hiện trạng lỗi:* `prospector_runner.rs:305-316` đọc `account` từ JSON, nhưng dòng `458` gọi `diagnostic_backtest_with_eval()` dùng cứng `EngineConfig::default()` (\$60, 20x, 0.04%).
  - *Cần làm:* Convert `account_cfg` sang `EngineConfig` và gọi `diagnostic_backtest_with_eval_and_config()` để Train và OOS đánh trên cùng 1 tài khoản/phí/đòn bẩy.
- [ ] **`[BE-OPT-02]` [P0] Sửa lỗ hổng Fail-Open khi WFE Validation gặp lỗi:**
  - *Hiện trạng lỗi:* `prospector_runner.rs:493-497` khi `diagnostic_backtest_with_eval` trả `Err(e)` lại phê duyệt luôn Candidate đó đi deploy (`approved_champion = Some(candidate); break;`).
  - *Cần làm:* Đổi sang **Fail-Closed** (`warn!` + `continue` sang Candidate kế tiếp trong Top-K).
- [ ] **`[BE-OPT-03]` [P1] Chốt & đồng bộ chính sách WFE Gate ($N = 0$ OOS):**
  - *Mâu thuẫn:* `GEMINI.md` mục 6.3 xem OOS ngắn hạn $N=0$ là PASS phòng thủ, còn `prospector_runner.rs:473` REJECT `val_trades == 0`.
  - *Cần làm:* Thảo luận chốt 1 nguyên tắc duy nhất (kèm điều kiện tối thiểu $N$, $\text{MaxDD}$, $\text{Return}$), cập nhật đồng bộ cả code lẫn `GEMINI.md`.
- [ ] **`[BE-OPT-04]` [P1] Khử tham số giả `FitnessConfig` & sửa sai key thống kê `"Max DD %"`:**
  - *Hiện trạng lỗi:* `_cfg: &FitnessConfig` và `_leverage` ở `prospector_runner.rs:599-634` bị bỏ qua hoàn toàn; key lưu DB là `"Max DD %"` nhưng `walk_forward_smart_seed.rs:157` đọc `"max_drawdown"` -> luôn in `0.00%`.
  - *Cần làm:* Chuẩn hóa `FitnessConfig` (xóa field chết hoặc nối thật vào công thức fitness), chuẩn hóa hằng số stats keys dùng chung.
- [ ] **`[BE-OPT-05]` [P1] Staleness Watchdog, Seed Retirement & JIT `Semaphore(1)`:**
  - *Ref cũ:* `TODO-AUDIT-NEW-08`, `TODO-PROS-09`, `GA-02`.
  - *Cần làm:* Thêm `OptimizerScheduler` dùng `tokio::sync::Semaphore(1)` chống chạy đè nhiều GA song song; đếm số chu kỳ WFE bị reject liên tiếp -> kích hoạt cảnh báo Zombie DNA / tẩy não hạt giống cũ sau $K=3$ kỳ trượt liên tiếp; thêm hàm `check_dna_freshness(symbol, strategy_id, max_age_mins)`.
- [ ] **`[BE-OPT-06]` [P1] Bộ Unit Tests cho Failure Modes của Track 1A:**
  - Test: WFE validation `Err` không được deploy; Account config custom (vd \$500, 5x, fee 0.06%) truyền xuyên suốt từ Train -> OOS; Staleness counter & Seed Retirement sau 3 lần trượt; Semaphore chặn 2 job chạy đồng thời.

---

### 🟩 TRACK 1B — Paper Execution Fidelity (Ưu tiên #1 — Chặng 1)
- **Mục tiêu:** Đảm bảo `PaperTrader` & `PaperExecutionEngine` phản ánh trung thực cơ chế sàn thật (thanh lý MMR, làm tròn step size, min notional, exit reason chuẩn, funding rate) để kết quả Walk-Forward Test Helios V3 không bị ảo.
- **Thư mục Spec:** `trading_bot/docs/engine/tracks/track_1b_paper_fidelity/`
- **File `.rs` Độc Quyền:**
  - [`src/execution/paper_trader.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_trader.rs)
  - [`src/execution/paper_engine.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/paper_engine.rs)

#### Checklist Tasks (Track 1B)
- [ ] **`[BE-PPR-01]` [P0] Triển khai Liquidation / MMR Watchdog & Chặn mở lệnh khi cháy tài khoản:**
  - *Ref cũ:* `TODO-AUDIT-NEW-105`.
  - *Hiện trạng lỗi:* `PaperTrader::on_candle()` không kiểm tra thanh lý; khi `equity <= 0.0`, `open_position()` vẫn tính `trade_value <= 0` mở vị thế rác.
  - *Cần làm:* Tính giá thanh lý Isolated Margin dựa trên `leverage` + `MarketFilter::resolve_mmr_for_notional(notional)`. Trong `on_candle()`, kiểm tra liquidation **trước/cùng với SL** (nếu nến gap vượt giá thanh lý -> đóng cưỡng bức, ghi nhận `ExitReason::Liquidation`, kẹp `equity` về `0.0`). Chặn mở lệnh nếu `equity <= 0.0`.
- [ ] **`[BE-PPR-02]` [P1] Tích hợp `MarketFilter` vào `PaperTrader`:**
  - *Ref cũ:* `TODO-AUDIT-NEW-106`.
  - *Cần làm:* Nối `self.core.market_filter` từ `PaperExecutionEngine` vào `PaperTrader`. Khi mở lệnh: làm tròn `qty` theo `step_size` (`floor()`), làm tròn giá SL/TP theo `tick_size`, từ chối lệnh nếu `qty < min_qty` hoặc `notional < min_notional`.
- [ ] **`[BE-PPR-03]` [P1] Sửa lỗi đoán mò `ExitReason` cho `Action::ClosePosition`:**
  - *Hiện trạng lỗi:* `paper_trader.rs:640-652` cứ `pnl > 0` gắn `TrailingTakeProfit`, `pnl <= 0` gắn `StagnantDecay`.
  - *Cần làm:* Đổi fallback an toàn thành `ExitReason::StrategySignalClose` (chỉ gắn lý do chuyên biệt khi thực sự xác định được nguồn gốc hoặc khi strategy truyền rõ lý do); bổ sung `ExitReason::Liquidation`.
- [ ] **`[BE-PPR-04]` [P1] Sửa Telemetry `AccountEvent` & Giới hạn RAM `closed_trades`:**
  - *Ref cũ:* `TODO-AUDIT-NEW-108`, `TODO-AUDIT-NEW-111`, `TODO-AUDIT-NEW-112`.
  - *Cần làm:* Tính đúng `available_balance = (equity - margin_used).max(0.0)` và truyền `unrealized_profit` thật vào `broadcast_account_events()`. Bổ sung cấu hình `max_closed_trades_history: Option<usize>` (Walk-Forward để `None` giữ 100% để vẽ HTML report; Live Paper 24/7 đặt trần vd `2000` chống rò RAM). Tùy chọn cap lãi kép bảo vệ vốn sàn (không phình notional vô hạn trong backtest dài).
- [ ] **`[BE-PPR-05]` [P2] Mô phỏng Funding Rate 8h (00:00, 08:00, 16:00 UTC) & Hook `Slippage`:**
  - *Ref cũ:* `TODO-AUDIT-NEW-109`, `TODO-AUDIT-NEW-107`.
  - *Cần làm:* Trong `on_candle()`, nếu vị thế đi qua mốc 00/08/16 UTC -> khấu trừ funding mặc định cấu hình được (vd `0.01%` notional, tắt được bằng `0.0` để đối chiếu 1:1 `ferro_trade`). Tạo field `slippage_rate: f64` (mặc định `0.0` giữ nguyên parity, bật được để stress-test).
- [ ] **`[BE-PPR-06]` [P1] Bộ Unit Tests cho Track 1B:**
  - Test: Gap flash crash kích hoạt `ExitReason::Liquidation` & chặn mở lệnh khi `equity == 0`; lệnh nhỏ hơn `min_notional` bị từ chối; `step_size` floor chính xác; Funding 8h trừ đúng tại mốc UTC; `AccountEvent` trừ đúng `margin_used`.

---

### 🟨 TRACK 1C — Bridge Performance & `AssetActor` Correctness (Ưu tiên #1 — Chặng 1)
- **Mục tiêu:** Giải phóng nút thắt CPU/RAM khi chạy Walk-Forward & Live tick (`evaluate_live_tick`), khử deadlock `AssetActor`, vá toàn bộ lỗ hổng dữ liệu nến & `TickContext`.
- **Thư mục Spec:** `trading_bot/docs/engine/tracks/track_1c_bridge_actor/`
- **File `.rs` Độc Quyền:**
  - [`src/optimizer/helios_bridge.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/helios_bridge.rs)
  - [`src/controller/asset_actor.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/controller/asset_actor.rs)
  - [`src/models/models.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/models.rs) *(chỉ sửa `Asset::push_candle` & giữ nguyên fields của `Candle`)*
  - [`src/models/bus.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/bus.rs)
  - [`src/optimizer/context.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/context.rs) *(dọn dead code)*

#### Checklist Tasks (Track 1C)
- [ ] **`[BE-BRG-01]` [P0] Tối ưu `HeliosBridge::evaluate_live_tick()` & gỡ `DIAGNOSTIC_LOCK`:**
  - *Ref cũ:* `TODO-AUDIT-NEW-149`, `TODO-AUDIT-NEW-154`, `TODO-AUDIT-TB-03`.
  - *Hiện trạng lỗi:* Mỗi nến 1m đều dựng lại Polars `DataFrame` + resample 9 khung trên 43,200 nến; `dna_rx.changed()` gọi `diagnostic_backtest()` đồng bộ chặn Tokio worker và giữ `static DIAGNOSTIC_LOCK`.
  - *Cần làm:* Chuyển resampling trong `evaluate_live_tick` sang `ferro_trade::utils::resample::fast_resample_ohlcv` (thuần Rust, không tạo Polars DataFrame khi đánh tick); đưa `diagnostic_backtest` vào `tokio::task::spawn_blocking` và dùng `db_path` tạm riêng biệt (hoặc in-memory) để gỡ bỏ `static DIAGNOSTIC_LOCK`.
- [ ] **`[BE-ACT-01]` [P0] Khử Deadlock `status_tx` & Xóa Clone 43,200 Nến Thừa:**
  - *Ref cũ:* `TODO-AUDIT-NEW-145`.
  - *Hiện trạng lỗi:* `update_state()` gọi `status_tx.send().await` dễ treo Actor nếu không ai đọc `status_rx`; các dòng `414, 461, 603, 606, 748` gọi `self.asset.get_candles_vec()` (clone cả 43,200 nến!) chỉ để lấy `.last()` hoặc `.len()`.
  - *Cần làm:* Dùng `try_send()` (log `warn!` nếu đầy) hoặc `broadcast` cho `status_tx`; thêm helper `Asset::last_close()` / `Asset::len()` truy cập trực tiếp `self.ohlcv.back()` / `self.ohlcv.len()` trong $O(1)$.
- [ ] **`[BE-ACT-02]` [P0] Sửa `Asset::push_candle()` chống vứt bỏ nến Gap Filler & Lệch Counter:**
  - *Ref cũ:* `TODO-AUDIT-NEW-147`.
  - *Hiện trạng lỗi:* `push_candle` bỏ qua mọi nến có `ts <= last.ts`; `processed_candles_count` vẫn cộng `+1` kể cả khi nến bị bỏ qua.
  - *Cần làm:* Đổi `push_candle(&mut self, candle) -> bool` trả về `true` nếu thực sự chèn nến mới: nếu `ts > last.ts` -> `push_back`; nếu `ts < last.ts` (nến bù gap đến muộn) -> `binary_search` chèn đúng vị trí nếu chưa tồn tại (tránh mất dữ liệu & chống trùng lặp). Chỉ tăng `processed_candles_count` khi `push_candle` trả về `true`.
- [ ] **`[BE-ACT-03]` [P1] Vá lỗ hổng bypass Same-Bar Re-entry Guard trên Live:**
  - *Ref cũ:* `TODO-AUDIT-NEW-13`.
  - *Hiện trạng lỗi:* Khi SL khớp giữa nến qua `account_rx`, `sync_and_handle_closed_positions()` chạy trước `on_new_candle()` làm `closed_intra_candle = false`.
  - *Cần làm:* Lưu `last_closed_bar_idx: Option<usize>` trên `AssetActor`. Mọi lệnh đóng (từ `account_rx` hay `on_candle_ctx`) đều ghi `last_closed_bar_idx = Some(current_bar_idx)`. Tầng 1 chặn re-entry kiểm tra `self.last_closed_bar_idx == Some(current_bar_idx)`.
- [ ] **`[BE-BRG-02]` [P1] Hoàn thiện `TickContext` (`pnl`, `pnl_pct`, `last_closed_trade`) & Dọn Dead Code:**
  - *Ref cũ:* `TODO-AUDIT-NEW-150`, `TODO-AUDIT-NEW-151`, `TODO-AUDIT-NEW-203`.
  - *Cần làm:* Tính và bơm `pnl` & `pnl_pct` thật vào `live_position_snapshot`; sửa `closed_trade_snapshot` truyền đúng `size` thật (không hardcode `1.0/-1.0`); xóa 125 dòng mã chết `HeliosBridge::analyze()` và file `optimizer/context.rs`.
- [ ] **`[BE-ACT-04]` [P2] Đệm chuyển tiếp 1-bar sau DNA Hot-Swap & Unit Tests:**
  - *Ref cũ:* `TODO-AUDIT-NEW-168`.
  - *Cần làm:* Đảm bảo sau khi `apply_dna()`, reset sạch state nội bộ scanner (tránh đánh tín hiệu cũ trên cấu hình mới); viết unit test cho `push_candle` out-of-order gap merge, non-blocking `status_tx`, Same-Bar Re-entry khi đóng giữa nến qua `account_rx`, và `TickContext` PnL.

---

### 🟪 TRACK 1D — Storage (`SQLite`) & Network Resilience 24/7 (Chặng 2)
- **Mục tiêu:** Đảm bảo lưu trữ không chặn Async runtime, sẵn sàng schema cho đa sàn (`broker_id`), WebSocket không bao giờ chết lâm sàng 24/7, và `WeightMonitor` chống Ban IP tuyệt đối.
- **Thư mục Spec:** `trading_bot/docs/engine/tracks/track_1d_storage_network/`
- **File `.rs` Độc Quyền:**
  - [`src/data_engine/sqlite_impl.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/sqlite_impl.rs)
  - [`src/data_engine/binance_rest.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_rest.rs)
  - [`src/data_engine/binance_stream.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/binance_stream.rs) + [`src/data_engine/mod.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/data_engine/mod.rs)
  - [`src/execution/ws_manager.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/ws_manager.rs)
  - [`src/models/weight_monitor.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/weight_monitor.rs)
  - [`src/execution/rate_limit_monitor.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/rate_limit_monitor.rs) + [`src/execution/mod.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/mod.rs) *(chỉ gỡ `pub mod rate_limit_monitor;`)*

#### Checklist Tasks (Track 1D)
- [ ] **`[BE-DB-01]` [P0] Chống Treo Tokio Worker & Poison Lock trong `SqliteStore`:**
  - *Ref cũ:* `TODO-AUDIT-NEW-84`, `TODO-AUDIT-NEW-85`, `TODO-AUDIT-NEW-93`.
  - *Cần làm:* Bọc toàn bộ truy vấn Disk I/O trong `tokio::task::spawn_blocking`; xử lý lock bằng `map_err(|_| BotError::DatabaseError("Mutex poisoned"))` (bỏ `.unwrap()`); tự động tạo thư mục cha (`std::fs::create_dir_all(parent)`) trong `SqliteStore::new()`.
- [ ] **`[BE-DB-02]` [P0] Schema Migration, Multi-Broker Namespace & Chặn Nuốt Lỗi DNA:**
  - *Ref cũ:* `TODO-AUDIT-NEW-87`, `TODO-AUDIT-NEW-88`, và yêu cầu **Pha 1 của `bot_engine_forex`**.
  - *Cần làm:*
    - Bỏ `.unwrap_or_default()` ở `get_best_dna()` -> trả `Err(BotError::ParseError(...))` khi JSON bị corrupt.
    - Tạo bảng `schema_version` & chạy migration idempotent: tự kiểm tra & bổ sung các cột thiếu (`quote_volume`, `taker_buy_volume`, `trade_count`) cho DB cũ; **sẵn sàng cột `broker_id TEXT NOT NULL DEFAULT 'binance'`** để Sóng 2/3 lưu song song `binance` và `ctrader` mà không đè nhau!
- [ ] **`[BE-DB-03]` [P1] B-Tree Index & Mở rộng Bảng Kiểm Toán (`trade_history`, `active_positions`):**
  - *Ref cũ:* `TODO-AUDIT-NEW-86`, `TODO-AUDIT-NEW-91`, `TODO-RECOV-03`.
  - *Cần làm:* Thêm index cho `(symbol, timestamp)` trên `trade_history`; bổ sung cột `realized_pnl`, `fee`, `playbook_tag`, `exit_reason`; thêm bảng `active_positions` lưu `entry_timestamp`, `initial_sl_price`, `opening_playbook_tag`, `highest_favorable_price` phục vụ Restart Recovery.
- [ ] **`[BE-NET-01]` [P0] Chống WebSocket Chết Lâm Sàng & Sửa Bug Testnet Gap Filler:**
  - *Ref cũ:* `TODO-AUDIT-NEW-126`, `TODO-AUDIT-NEW-127`, `TODO-AUDIT-TB-02`.
  - *Hiện trạng lỗi:* `ws_manager.rs:127-129` rơi vào `loop { sleep(60s) }` vô tận không bắt disconnect; User Data Stream không tự reconnect khi Binance cắt sau 24h; dòng `99` gọi `InitialSync::new()` luôn dùng Mainnet dù `use_testnet = true`.
  - *Cần làm:* Đăng ký `subscribe_on_ws_events` bắt `Close`/`Error` + thêm **Heartbeat Liveness Watchdog** (nếu > 120s không nhận message trên Market Stream -> tự ngắt & reconnect + chạy `InitialSync::with_testnet(..., use_testnet)`). Với User Data Stream: bắt `Close`/`Error` và chủ động tái kết nối trước mốc 23h50m.
- [ ] **`[BE-NET-02]` [P0] Hợp nhất `WeightMonitor`, Atomic Pre-Reservation & HTTP 429/418 Backoff:**
  - *Ref cũ:* `TODO-AUDIT-NEW-146`, `TODO-AUDIT-NEW-129`, `TODO-AUDIT-NEW-124`.
  - *Cần làm:* Xóa file trùng thừa `execution/rate_limit_monitor.rs`; dùng `Ordering::SeqCst` + **Atomic Pre-Reserve (`fetch_add`)** trước khi gửi request (chống burst đa luồng); bổ sung xử lý HTTP `429` / `418` backoff trong `binance_rest.rs` đọc `Retry-After` hoặc ngủ khẩn cấp.
- [ ] **`[BE-NET-03]` [P1] Sửa `Gap Skip Trap` & Kiểm tra toàn vẹn chuỗi nến + Dọn `binance_stream.rs`:**
  - *Ref cũ:* `TODO-AUDIT-NEW-123`, `TODO-AUDIT-NEW-92`, `TODO-AUDIT-NEW-128`.
  - *Cần làm:* Không `break;` sớm khi gặp 1 cửa sổ rỗng (sàn bảo trì) mà tiến `current_start` qua cửa sổ đó cho tới `now`; trong `ensure_history()`, kiểm tra cả mốc thời gian đầu/cuối và lỗ hổng ở giữa thay vì chỉ `count_candles >= target`; chuyển `parse_ws_kline` sang `ws_manager.rs` (hoặc module parser chung) và xóa `data_engine/binance_stream.rs`.

---

### 🟥 TRACK 1E — Binance Live Execution Hardening (Chặng 3)
- **Mục tiêu:** Triệt tiêu 100% các lỗ hổng có thể gây cháy/mất tiền thật trên Binance Futures Live & Testnet.
- **Thư mục Spec:** `trading_bot/docs/engine/tracks/track_1e_live_safety/`
- **File `.rs` Độc Quyền:**
  - [`src/execution/account_manager.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/account_manager.rs)
  - [`src/execution/live_engine.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/live_engine.rs)
  - [`src/execution/order_executor.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/execution/order_executor.rs)
  - [`src/models/market_info.rs`](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/models/market_info.rs)

#### Checklist Tasks (Track 1E)
- [ ] **`[BE-LIV-01]` [P0] Xóa Bẫy "Clean Slate" -> Triển khai True "Adopt & Protect":**
  - *Ref cũ:* `TODO-AUDIT-NEW-03`, `TODO-STAB-10`, `TODO-AUDIT-NEW-143`.
  - *Hiện trạng lỗi:* `account_manager.rs:175-177` tự động hủy toàn bộ lệnh và bán tháo Market mọi vị thế đang mở lúc startup!
  - *Cần làm:* Gỡ bỏ lệnh gọi `cancel_all_orders` + `force_close_all_positions` trong `initialize_account()` (chỉ giữ hàm riêng cho nút Emergency Panic). Khi phát hiện vị thế đang mở trên sàn -> phát `PositionUpdate` + gọi `sync_active_algo_orders()` nạp đúng SL/TP đang có trên sàn (bảo vệ không tụt SL sau restart).
- [ ] **`[BE-LIV-02]` [P0] Khóa Cô Lập Vốn (`allocated_capital`) & Equity Riêng Từng Cặp:**
  - *Ref cũ:* `TODO-AUDIT-NEW-01`, `TODO-AUDIT-NEW-72`, `TODO-AUDIT-NEW-83`.
  - *Hiện trạng lỗi:* `live_engine.rs:139` lấy `available_balance` của cả ví tổng; dòng `215` trả `(wallet_balance + u_pnl).max(allocated_capital)`.
  - *Cần làm:* `usable_capital = self.core.allocated_capital.min(self.account_state.available_balance)` (đảm bảo không bao giờ tiêu vượt vốn cấp cho cặp đó); theo dõi `realized_pnl_cumulative` riêng cho từng symbol để `get_equity() = (allocated_capital + realized_pnl_cumulative + position_state.unrealized_profit).max(0.0)`.
- [ ] **`[BE-LIV-03]` [P0] Sửa Deadlock `is_submitting_order` & Closed-Loop SL Sync:**
  - *Ref cũ:* `TODO-AUDIT-NEW-76`, `TODO-AUDIT-NEW-06`, `TODO-AUDIT-NEW-73`, `TODO-AUDIT-NEW-120`.
  - *Hiện trạng lỗi:* `UpdateTradeSlTp` cũng khóa `is_submitting_order = true` và có thể kẹt vĩnh viễn; `current_sl_price` bị cập nhật lạc quan trước khi gửi sàn.
  - *Cần làm:* Chỉ bật cờ `submitting_since: Option<Instant>` cho lệnh mở/đóng vị thế (kèm timeout 10s tự mở khóa + cảnh báo); **chỉ cập nhật `live_position.current_sl_price`** khi `OrderExecutor` xác nhận đặt lệnh Algo lên sàn thành công (dùng kênh feedback hoặc đọc từ `executor.get_active_sl()`).
- [ ] **`[BE-LIV-04]` [P0] Atomic SL Replacement (Khử Naked SL Gap) & Hủy đúng `algo_id`:**
  - *Ref cũ:* `TODO-STAB-09`, `TODO-AUDIT-NEW-77`, `TODO-AUDIT-NEW-79`.
  - *Cần làm:* Khảo sát/triển khai đặt Algo SL mới (hoặc kiểm tra điều kiện sàn Binance với `closePosition=true`) sao cho không bao giờ để hở vị thế: nếu buộc phải hủy trước vì giới hạn `closePosition`, bắt buộc lưu `old_sl` và nếu đặt mới thất bại cả 3 lần -> **thử khôi phục ngay `old_sl`**, nếu khôi phục cũng thất bại -> **kích hoạt Emergency Panic Close** ngay lập tức (giống lúc mở lệnh). Không gọi `cancel_all_algo_open_orders` mù quáng khi đang có Algo TP.
- [ ] **`[BE-LIV-05]` [P0] Tự động đặt & quản lý Algo Take Profit (`TAKE_PROFIT_MARKET`) trên Binance:**
  - *Ref cũ:* `TODO-AUDIT-NEW-78`, `TODO-EXEC-04`.
  - *Cần làm:* Dùng `OrderExecutor::extract_tp_price(&action)` (đã có từ Chặng 3C!) để đặt lệnh `TAKE_PROFIT_MARKET` (`working_type: MarkPrice`, `closePosition: true`) sau khi khớp Entry, theo dõi riêng `active_tp_algo_ids`, hỗ trợ cập nhật khi `UpdateTradeSlTp` có `new_tp_price`, và hủy sạch khi vị thế đóng.
- [ ] **`[BE-LIV-06]` [P1] Làm tròn `FLOOR` cho Khối lượng, `min_notional` động, Khử `.unwrap()` & Chống Double-Flip:**
  - *Ref cũ:* `TODO-AUDIT-NEW-155`, `TODO-AUDIT-NEW-80`, `TODO-AUDIT-NEW-81`, `TODO-AUDIT-NEW-75`.
  - *Cần làm:* Đổi `MarketFilter::round_qty()` sang `floor()`; dùng `self.market_filter.min_notional` (bỏ hardcode `5.0`); thay `.unwrap()` trên `Decimal::from_f64` bằng `Result<Decimal, BotError>` kèm check `is_finite() && > 0.0`; tránh cộng dồn `target_qty + position_amt` khi flip nếu chưa xác nhận vị thế cũ đã đóng (ưu tiên 2 bước: Close -> Wait/Verify -> Open hoặc `reduceOnly` riêng); ghi nhận đúng `live_entry_bar`, `bars_held`, `mfe_pct`, `mae_pct` trong `BinanceLiveExecutionEngine`.

---

### 🟧 TRACK 1F — Docs Cleanup & Multi-Broker / Forex Research (0% đụng `src/`)
- **Mục tiêu:** Chấm dứt tình trạng tài liệu rối loạn; đồng bộ `ROADMAP.md` với sự thật code; hoàn tất nghiên cứu & chốt hợp đồng **Hexagonal Ports** với nhánh Forex (`cTrader`) để Sóng 2 & Sóng 3 ghép vào ăn khớp 100%.
- **File Độc Quyền:**
  - `trading_bot/docs/**`
  - `strategies_backtests/helios/docs/00_notes/bot_engine_forex/**` *(tiếp tục trực tiếp ở conversation **`Forex analyze`**)*
  - `strategies_backtests/helios/docs/unfinished_tasks/05_.../ROADMAP.md`

#### Checklist Tasks (Track 1F)
- [ ] **`[DOC-01]` Dọn dẹp & Quy hoạch `trading_bot/docs/engine/`:**
  - Chuyển các spec lỗi thời/mâu thuẫn (vd spec REST + sleep 150ms, spec DuckDB) vào `archive/`.
  - Cập nhật [FEATURE_INVENTORY.md](file:///e:/Projects/Automations/trading_backtest/trading_bot/docs/FEATURE_INVENTORY.md) và `ROADMAP.md` đánh dấu `[x]` các task đã thực sự xong (`NEW-10`, `NEW-16`, `NEW-82`, `NEW-89`, Chặng 3C `6ffe5fc7`).
- [ ] **`[DOC-02]` Chốt Hợp Đồng Kiến Trúc Đa Sàn (Multi-Broker Ports Spec) tại `bot_engine_forex`:**
  - Chốt 5 câu hỏi mở trong [`03_phased_roadmap_and_open_questions.md`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/bot_engine_forex/03_phased_roadmap_and_open_questions.md):
    1. Chuẩn hóa 3 Ports độc lập: `HistoricalCandleReader`, `RealtimeMarketStream`, `ExecutionEngine` (+ `CostModel`, `InstrumentSpec`, `SessionGuard`).
    2. Thiết kế luồng **Dual-Clock** (Tick `Bid/Ask` để trailing SL siêu nhanh vs Nến `1m` cho Helios Indicator).
    3. Thiết kế Multi-Data-Reader (đọc data từ nguồn A để chạy Optimizer, thực thi ở sàn B).
    4. Quy chuẩn cấu hình đa tài khoản / đa sàn (`BrokerProfile`).
- [ ] **`[DOC-03]` Probe Thực Nghiệm `cTrader Open API` (IC Markets Demo):**
  - Viết file thăm dò độc lập `examples/ctrader_demo_probe.rs` (không đụng `src/`) kiểm chứng OAuth2, `ProtoOAGetTrendbarsReq`, `ProtoOASpotEvent`, `ProtoOANewOrderReq`, `ProtoOAAmendPositionSLTPReq`, `ProtoOAReconcileReq`.

---

## 🌊 ĐỢT SÓNG 2 — KHUNG MULTI-ASSET & MULTI-BROKER (3 TRACKS SONG SONG)

> **Điều kiện bắt đầu:** Hoàn thành & merge các Track cốt lõi của Sóng 1 (**1A–1E**) và chốt bản thiết kế Ports từ **Track 1F**.

### 🔷 TRACK 2A — Hexagonal Ports & Multi-Broker Abstractions
- **File Độc Quyền:** `src/ports/` *(mới)*, `src/models/broker.rs` *(mới)*, `src/models/repository.rs`, `src/models/models.rs` *(mở rộng `CandleExtras` thêm `spread_close`, `spread_max`)*.
- **Tasks:**
  - [ ] **`[BE-MB-01]`** Định nghĩa `BrokerId`, `DataSourceId`, `InstrumentSpec` (hỗ trợ cả Crypto `step_size/notional` lẫn Forex `lot/pip/contract_size/quote_ccy`), `CostModel`, `SessionGuard`.
  - [ ] **`[BE-MB-02]`** Định nghĩa traits `HistoricalCandleReader` và `RealtimeMarketStream` (hỗ trợ cả `Candle 1m` và `TickQuote(bid, ask, ts)`).
  - [ ] **`[BE-MB-03]`** Bọc `InitialSync` & `WsManager` của Binance thành `BinanceHistoricalReader` & `BinanceRealtimeStream` implement đúng các Ports trên.
  - [ ] **`[BE-MB-04]`** Nâng cấp `CandleRepository` & `StrategyRepository` hỗ trợ composite key `(broker_id, symbol)` (tương thích ngược mặc định `"binance"`).

### 🔷 TRACK 2B — `EngineController`, Multi-Asset FSM & Shared `WsManager` $O(1)$
- **File Độc Quyền:** `src/controller/engine_controller.rs` *(mới)*, `src/controller/lifecycle.rs` *(mới)*, `src/interface/mod.rs`, `src/execution/ws_manager.rs` *(nâng cấp Combined Stream)*, `src/main.rs`.
- **Tasks:**
  - [ ] **`[BE-EC-01]`** Nâng cấp `WsManager` sang **Single Shared Combined Stream** + bảng định tuyến $O(1)$ `Arc<RwLock<HashMap<String, mpsc::Sender<Candle>>>>` + Dynamic `SUBSCRIBE` / `UNSUBSCRIBE` không ngắt kết nối.
  - [ ] **`[BE-EC-02]`** Nâng cấp `AssetState` lên **8 trạng thái đối xứng** (`Inactive`, `Starting(Syncing/Optimizing)`, `RunningActive`, `Paused`, `GracefulStopping`, `Stopped`, `Error`).
  - [ ] **`[BE-EC-03]`** Xây dựng `EngineController` quản lý `AssetActorRegistry` đa cặp tiền với đầy đủ 8 lệnh (`start_asset`, `cancel_start`, `pause_trading`, `resume_trading`, `graceful_stop`, `cancel_graceful_stop`, `force_stop_immediate`, `remove_asset`).
  - [ ] **`[BE-EC-04]`** Tích hợp **Fault Isolation** (lỗi 1 cặp tiền chỉ đưa cặp đó sang `Error`/`Paused`, không ảnh hưởng cặp khác) + **DNA Freshness Guard** (< 15 phút nạp ngay) + nối `OptimizerScheduler (Semaphore(1))`.
  - [ ] **`[BE-EC-05]`** Thay thế toàn bộ logic hardcode trong `src/main.rs` bằng lời gọi sạch qua `EngineController`.

### 🔷 TRACK 2C — `PortfolioGuardian` Tối Giản & Capital Compounding Floor
- **File Độc Quyền:** `src/controller/portfolio_guardian.rs` *(mới)*, `src/models/capital_ledger.rs` *(mới)*.
- **Tasks:**
  - [ ] **`[BE-PG-01]`** Xây dựng `PortfolioGuardian` với giao thức Handshake **Check-And-Reserve ký quỹ nguyên tử** (chống TOC/TOU khi nhiều cặp tiền cùng phát tín hiệu 1 lúc).
  - [ ] **`[BE-PG-02]`** Khống chế giới hạn số vị thế mở đồng thời toàn hệ thống + Cầu dao ngắt mạch lỗ ngày toàn cục (lưu bền vững xuống SQLite chống mất nhớ sau restart).
  - [ ] **`[BE-PG-03]`** Triển khai **Capital Compounding Floor** ($\text{Capital} = \max(\text{INITIAL\_BASE},\ \text{INITIAL\_BASE} + \sum \text{Realized PnL})$) và cơ chế **Capital Rebalancing An Toàn** (chờ lệnh kế tiếp vs đóng ngay).

---

## 🌊 ĐỢT SÓNG 3 — CẮM SÀN FOREX (`cTrader`) & MỞ RỘNG (3 TRACKS SONG SONG)

> **Điều kiện bắt đầu:** Xong Track **2A** (Hexagonal Ports). 100% mã nguồn mới trong `src/brokers/`, **0% đụng chạm Binance**.

### 🟣 TRACK 3A — `cTrader` Protocol & Auth Layer
- **File Độc Quyền:** `src/brokers/ctrader/proto/`, `transport.rs`, `auth.rs`, `rate_limiter.rs` *(100% mới)*.
- **Tasks:**
  - [ ] **`[BE-FX-01]`** Biên dịch Spotware OpenAPI `.proto` bằng `prost`, xây WebSocket Client + Correlation ID Router.
  - [ ] **`[BE-FX-02]`** Xây `CTraderAuthManager` (OAuth2 + Auto-Refresh token 30 ngày), Heartbeat $\le 10$s, Auto-Reconnect & `CTraderRateLimiter` (`5/s` hist, `50/s` gen).

### 🟣 TRACK 3B — Forex Data Feed & Session Guard
- **File Độc Quyền:** `src/brokers/ctrader/data.rs`, `src/brokers/forex/session.rs` *(100% mới)*.
- **Tasks:**
  - [ ] **`[BE-FX-03]`** Implement `HistoricalCandleReader` cho cTrader (`ProtoOAGetTrendbarsReq` chunked + giải mã integer Spotware).
  - [ ] **`[BE-FX-04]`** Xây `TickToM1Aggregator` (`ProtoOASpotEvent` -> nến `1m` + `spread_close`/`spread_max` + xử lý phút không có tick).
  - [ ] **`[BE-FX-05]`** Implement `ForexSessionGuard` (Weekend market-close blackout + Rollover 22:00 UTC spread spike guard).

### 🟣 TRACK 3C — Forex Execution, Position Sizer & Forex Paper Engine
- **File Độc Quyền:** `src/brokers/ctrader/execution.rs`, `src/brokers/forex/sizing.rs`, `src/execution/forex_paper_engine.rs` *(100% mới)*.
- **Tasks:**
  - [ ] **`[BE-FX-06]`** Xây `ForexPositionSizer` (Lots/Units + tỷ giá quy đổi cặp chéo -> Account Currency).
  - [ ] **`[BE-FX-07]`** Implement `CTraderExecutionEngine` (`ExecutionEngine`): đặt `relativeStopLoss` + `AmendPositionSLTP` (Zero Naked SL Gap), Bid/Ask Trailing Debouncer, `ProtoOAReconcileReq` (Adopt & Protect).
  - [ ] **`[BE-FX-08]`** Xây `ForexPaperEngine` mô phỏng khớp `Bid`/`Ask` + Spread động + Commission/100k + Swap qua đêm để chạy Walk-Forward Forex trên Helios V3.

---

## 🚀 GỢI Ý KHỞI TẠO CONVERSATION SONG SONG (COPY-PASTE NHANH)

Mỗi khi mở 1 Conversation mới để chạy 1 Track trong **Đợt Sóng 1**, bạn chỉ cần gửi lệnh mở đầu chuẩn theo mẫu sau:

```text
Đọc kế hoạch tại trading_bot/docs/engine/MASTER_PARALLEL_TODO.md và tập trung DUY NHẤT vào [TRACK 1X].
1. Tuyệt đối tuân thủ Luật Cứng Zero File-Collision: CHỈ đọc toàn diện để hiểu ngữ cảnh nhưng CHỈ được phép sửa các file độc quyền của [TRACK 1X], KHÔNG đổi chữ ký trait dùng chung.
2. Đọc kỹ mã nguồn hiện tại của các file thuộc [TRACK 1X].
3. Trước khi viết code, hãy trình bày phân tích business logic, bảng đối chất Ưu - Khuyết - Edge Cases cho từng task trong [TRACK 1X] và lập file SPEC.md + TODO.md trong thư mục spec của track để tôi duyệt.
```

---

## 📈 BẢNG THEO DÕI TIẾN ĐỘ TỔNG (DASHBOARD)

| Đợt Sóng | Track | Tên Phân Hệ | Trạng Thái | Ghi Chú |
| :---: | :---: | :--- | :---: | :--- |
| **Sóng 1** | **1A** | Optimizer Integrity & WFE Gate | `[ ]` Chưa bắt đầu | Ưu tiên #1 cho Walk-Forward Helios V3 |
| **Sóng 1** | **1B** | Paper Execution Fidelity | `[ ]` Chưa bắt đầu | Ưu tiên #1 cho Walk-Forward Helios V3 |
| **Sóng 1** | **1C** | Bridge Speed & `AssetActor` Correctness | `[ ]` Chưa bắt đầu | Ưu tiên #1 cho Walk-Forward Helios V3 |
| **Sóng 1** | **1D** | SQLite & Network Resilience 24/7 | `[ ]` Chưa bắt đầu | Nền móng 24/7 + sẵn sàng `broker_id` |
| **Sóng 1** | **1E** | Binance Live Execution Hardening | `[ ]` Chưa bắt đầu | Bắt buộc xong trước khi chạy Live tiền thật |
| **Sóng 1** | **1F** | Docs Cleanup & Multi-Broker/Forex Research | `[~]` Đang chạy | Song song trên conversation `Forex analyze` |
| **Sóng 2** | **2A** | Hexagonal Ports & Multi-Broker Abstractions | `[ ]` Chờ Sóng 1 | Chờ chốt thiết kế từ 1F |
| **Sóng 2** | **2B** | `EngineController`, FSM & Shared WS $O(1)$ | `[ ]` Chờ Sóng 1 | Chờ 1C + 1D xong |
| **Sóng 2** | **2C** | `PortfolioGuardian` & Capital Floor | `[ ]` Chờ Sóng 1 | Chờ 1E + 2B |
| **Sóng 3** | **3A–3C** | `cTrader` Forex Adapter & Forex Paper Engine | `[ ]` Chờ Track 2A | 100% file mới trong `src/brokers/` |

# 🔗 PLAN 09: TOÀN BỘ GIAO TIẾP `AssetActor ↔ StrategyBridge ↔ Helios` (DECOUPLED WIRING)

> **Thuộc Chủ đề:** Chủ đề 6 (Giao tiếp toàn diện giữa `bot_engine` và `helios`: `AssetActor`, `HeliosBridge ➔ StrategyBridge`, `StrategyRunner`, `DNA Hot-Swap`, Nhịp `1m` + `1s`)
> **Wave thực thi (Swarm):** **Wave 3** *(Sau khi Plan 02, 03, 04, 06 đã xong nền tảng — chạy song song với Plan 05, 07, 08, Zero File-Collision!)*
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md`](../TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md)
> **File Ownership độc quyền:**
> - `[MODIFY]` `trading_bot/bot_engine/src/strategy_runner/mod.rs` *(File hiện đang 0 bytes ➔ cài đặt `StrategyBridge` chuẩn hóa)*
> - `[MODIFY]` `trading_bot/bot_engine/src/optimizer/helios_bridge.rs` *(Rút gọn thành thin wrapper gọi `StrategyBridge` để không gãy examples cũ, sau đó dọn hẳn)*
> - `[DELETE]` `trading_bot/bot_engine/src/optimizer/context.rs` *(Xóa file stub chết 26 dòng không sử dụng)*
> - `[MODIFY]` `trading_bot/bot_engine/src/controller/asset_actor.rs` *(Cắt đứt 100% import `HeliosConfigV3`, nâng cấp vòng lặp 6 nhánh `select!`, FSM 8 pha, nối dây Nhịp `1m` + `1s` + `ExchangeOrderQueue` + `DbWorker`)*

---

## 1. Mục Tiêu & Bản Đồ Toàn Bộ Giao Tiếp 2 Chiều (`bot_engine ↔ helios`)

Hiện tại `AssetActor` và `HeliosBridge` đang **dính cứng trực tiếp vào ruột `HeliosConfigV3`** (giữ bản sao `self.helios_config`, hardcode `HeliosConfigV3::DNA_WIDTH`, hardcode 9 khung MTF `HELIOS_REQUIRED_TIMEFRAMES`, giả lập `commission` cho `Cooldown`, và mỗi phút clone lại 43,200 nến).

Plan này dọn sạch toàn bộ lớp dính cứng đó để **`bot_engine` KHÔNG import trực tiếp `HeliosConfigV3` ở bất kỳ chỗ nào trong lõi `AssetActor` / `StrategyBridge`**, chỉ giao tiếp qua **5 đường dây sạch** trên Trait `ferro_trade::strategy::Strategy`:

```text
                       ┌──────────────────────────────────────────────────────────┐
                       │         bot_engine (AssetActor + StrategyBridge)         │
                       └───────┬──────────────────────────▲───────────────────────┘
                               │                          │
      [1] Đẩy luật sàn xuống   │                          │ [4] Nhận lệnh & RiskEnvSnapshot ra
          update_market_context(&RuntimeMarketContext)    │     TickEvaluationOutput { actions, risk_env, telemetry }
                               │                          │
      [2] Đẩy DNA nóng xuống   │                          │ [5] Truy vấn metadata không dính cứng
          update_from_dna(&[f64])                         │     dna_width(), dna_signature(),
                               │                          │     required_timeframes(), format_dna_snapshot()
      [3] Gọi 2 nhịp chạy      │                          │
          • 1m: StrategyBridge::evaluate_1m_tick()        │
          • 1s: strategy.on_sub_tick(&SubTickContext)     │
                               ▼                          │
                       ┌──────────────────────────────────────────────────────────┐
                       │      Box<dyn Strategy + Send> (VD: HeliosStrategyV3)     │
                       └──────────────────────────────────────────────────────────┘
```

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### Phần A: Xây dựng `StrategyBridge` thay thế `HeliosBridge`
#### `[MODIFY]` `trading_bot/bot_engine/src/strategy_runner/mod.rs`
- Định nghĩa đầu ra chuẩn gọn **`TickEvaluationOutput`**:
  ```rust
  pub struct TickEvaluationOutput {
      pub actions: Vec<Action>,
      pub risk_env: Option<RiskEnvSnapshot>,
      pub decision_telemetry: Option<String>,
      pub warmup_period: usize,
  }
  ```
- Định nghĩa **`StrategyBridge::evaluate_1m_tick(...)`**:
  1. Nhận lát cắt cửa sổ động `&candles[start..]` theo `live_window = max(warmup * 2, resource_cfg.live_window_min_candles)` (KHÔNG ép 43,200 nến mỗi phút!).
  2. Lấy danh sách khung thời gian từ **`strategy.required_timeframes()`** (xóa hoàn toàn hằng số `HELIOS_REQUIRED_TIMEFRAMES` hardcode trong `bot_engine`!).
  3. Tiền tính toán MTF + gọi `strategy.init(&mut init_ctx)` *(sẵn sàng đổi sang `fast_resample_ohlcv` không Polars ngay khi `OPT:Ferro_trade` xong Step 5)*.
  4. Chuyển đổi trực tiếp `Option<&ActivePosition>` (từ Plan 02: `position` + `risk`) sang `Trade` / `Position` sạch cho `TickContext`.
  5. **Xóa hoàn toàn** đoạn giả lập `closed_trade_snapshot` & chế ngược `commission = gross_pnl - net_pnl` (vì `Cooldown` đã bị loại bỏ).
  6. Chạy `strategy.next(&mut tick_ctx)` ➔ đọc `strategy.latest_risk_env()` và `strategy.take_decision_telemetry()` ➔ trả về `TickEvaluationOutput`.

#### `[MODIFY]` `trading_bot/bot_engine/src/optimizer/helios_bridge.rs` & `[DELETE]` `optimizer/context.rs`
- Xóa file chết `optimizer/context.rs` (26 dòng stub chưa bao giờ dùng).
- Rút gọn `helios_bridge.rs` thành thin compatibility wrapper gọi `StrategyBridge` (giữ không gãy các file `examples/` đang dùng tạm).

---

### Phần B: Nâng Cấp `AssetActor` — Vòng Lặp 6 Nhánh `select!` & Cắt Đứt `HeliosConfigV3`
#### `[MODIFY]` `trading_bot/bot_engine/src/controller/asset_actor.rs`

1. **Xóa sạch 4 thành phần cũ gây dính cứng & nặng RAM:**
   - ❌ Xóa `self.helios_config: HeliosConfigV3` khỏi struct `AssetActor`!
   - ❌ Xóa `EngineCooldownGuard` & `last_closed_trade_for_bridge`!
   - ❌ Xóa lời gọi `self.asset.get_candles_vec().last()` (clone hàng chục nghìn phần tử) ➔ dùng `self.asset.last_candle()` và `self.asset.len()` tốn `O(1)` / 0 bytes!
   - ❌ Xóa `diagnostic_backtest()` chạy đồng bộ khóa luồng Tokio trong nhánh `dna_rx.changed()` (chỉ chạy qua `spawn_blocking` khi bật cờ chẩn đoán).

2. **Chuẩn hóa `apply_dna(&mut self, dna_slice, expected_sig, fitness, context)`:**
   - Kiểm tra bằng **`strategy.dna_width()`** và **`strategy.dna_signature()`** (KHÔNG dùng `HeliosConfigV3::DNA_WIDTH`!).
   - Chặn `NaN` / `Inf` trên từng gen.
   - Gọi `strategy.update_from_dna(dna_slice)` (tự `enforce_tsl_hierarchy()` bên trong `Helios`) ➔ gọi ngay `sync_runtime_market_context()` ➔ in log bằng **`strategy.format_dna_snapshot()`**!

3. **Vòng lặp chính `tokio::select!` chuẩn 6 nhánh đầy đủ (FSM 8 pha + Dual-Clock `1m` & `1s`):**
   ```text
   tokio::select! {
     [1] control_rx.recv() ➔ Xử lý Pause / Resume / GracefulStop / ForceStop / StreamReconnected
                             (Khi StreamReconnected: fill_gap + đối soát lại vị thế thật trên sàn!)
     [2] dna_rx.changed()  ➔ Hot-Swap DNA mới từ OptimizerScheduler (check dna_signature + apply_dna)
     [3] account_rx.recv() ➔ Cập nhật sự kiện khớp lệnh / số dư ➔ ghi ActivePosition & AssetCapitalLedger qua DbWorker
     [4] mark_price_rx.recv() [NHỊP NHANH 1s — CHỈ CHẠY KHI CÓ VỊ THẾ MỞ]
           ➔ Gọi execution.on_realtime_tick(exit_mark_price, ts_ms, strategy, self.latest_risk_env)
           ➔ Nếu có UpdateSl / ClosePosition ➔ đi qua sl_update_state + Debounce / reduceOnly!
     [5] sync_rx.recv()    ➔ Nến 1m đồng bộ có backpressure (Walk-Forward / Paper Simulation)
     [6] data_rx.recv()    ➔ Nến 1m đóng từ WebSocket Live
           ➔ Cập nhật Rolling Window (live_window)
           ➔ Gọi StrategyBridge::evaluate_1m_tick() ➔ cập nhật self.latest_risk_env
           ➔ Nếu Paused / GracefulStopping: CHỈ cho phép lệnh đóng & cập nhật SL, chặn mở lệnh mới!
           ➔ Nếu RunningActive & có Action::Buy/Sell: gửi OrderTicket vào ExchangeOrderQueue!
   }
   ```

4. **Cô lập lỗi (`Fault Isolation`) & Sửa `Asset::push_candle()`:**
   - Nếu `on_new_candle` hay API sàn lỗi nghiêm trọng ➔ chuyển riêng `AssetActor` này sang `AssetLifecycleState::ErrorIsolated { reason, retry_at }` và gửi `StatusUpdate` qua `try_send` (không block), các `AssetActor` khác tiếp tục chạy 100%.
   - Sửa `Asset::push_candle()`: nếu nến đến có `timestamp < last.timestamp` (từ `GapFiller`) ➔ chèn/merge đúng thứ tự thời gian theo `timestamp` và chỉ tăng `processed_candles_count` khi là nến mới hợp lệ.

---

## 3. Edge Cases Cần Kiểm Tra

- `AssetActor` nhận DNA từ DB cũ có `dna_signature` khác với `strategy.dna_signature()` (dù trùng `DNA_WIDTH`) ➔ từ chối sạch, giữ cấu hình an toàn và báo `OptimizerScheduler` train lại.
- Đang ở trạng thái `GracefulStopping` khi đang giữ 1 lệnh Long ➔ Nhịp `1s` và `1m` VẪN tiếp tục kéo Trailing SL bảo vệ lệnh; ngay khi lệnh Long tự chốt xong ➔ tự động chuyển sang `Inactive` và dừng Actor!
- `AssetActor` nhận 100 gói `MarkPriceTick` khi đang **Flat** (không có lệnh) ➔ bỏ qua ngay trong `O(1)`, không chạm `StrategyBridge` hay `Strategy`.
- Biên dịch `asset_actor.rs` **không có bất kỳ dòng `use helios::...` nào** ➔ chứng minh 100% đã tách rời `bot_engine` khỏi nội bộ chiến lược!

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
1. `test_strategy_bridge_evaluates_dynamic_live_window_and_returns_risk_env`
2. `test_asset_actor_apply_dna_rejects_mismatched_signature_without_helios_import`
3. `test_asset_actor_graceful_stop_keeps_trailing_sl_until_position_closes`
4. `test_asset_actor_push_candle_handles_out_of_order_gap_filler_candles`
5. `test_asset_actor_skips_mark_price_ticks_when_flat_and_dispatches_when_open`

Lệnh chạy kiểm chứng:
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib strategy_runner:: --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib controller::asset_actor --jobs 1
```

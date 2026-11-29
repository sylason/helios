# ⚡ PLAN 04: GOM 5 CỔNG RISK `1s` (`evaluate_position_risk`) & HỢP ĐỒNG GIAO TIẾP SẠCH (`Clean Contract`)

> **Thuộc Chủ đề:** Chủ đề 2 (Phần B — Lõi Toán `1s` Dùng Chung) + Chủ đề 6 (Clean Contract `bot_engine ↔ helios ↔ ferro_trade`)
> **Wave thực thi (Swarm):** **Wave 2** *(Sau khi Plan 02 xong)*
> **Tài liệu Spec gốc:** [`docs/engine/TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md`](../TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md)
> **File Ownership độc quyền (100% nằm trong `ferro_trade` & `helios` — KHÔNG đụng `bot_engine`!):**
> - `[NEW]` `ferro_trade/src/data/sub_tick.rs` (`SubTickSeries` + `minute_offsets` + `Bounding-Box` helper)
> - `[MODIFY]` `ferro_trade/src/strategy.rs` (thêm `SubTickContext`, `SubTickDecision`, `RiskEnvSnapshot`, hàm mặc định `on_sub_tick()`, `latest_risk_env()`, `dna_width()`, `dna_signature()`, `required_timeframes()`, `format_dna_snapshot()`)
> - `[MODIFY]` `ferro_trade/src/data.rs` (gắn `Option<Arc<SubTickSeries>>` tùy chọn vào `DataView`)
> - `[MODIFY]` `strategies_backtests/helios/src/risk/trailing.rs` (tách & gom 5 Cổng vào hàm thuần O(1) `evaluate_position_risk()`)
> - `[MODIFY]` `strategies_backtests/helios/src/risk/mod.rs` & `strategies_backtests/helios/src/strategy.rs` (implement trọn bộ Trait `Strategy` mới + tự `enforce_tsl_hierarchy()` trong `update_from_dna`)
>
> *(Ghi chú: Toàn bộ phía `bot_engine` gọi hợp đồng này — `StrategyBridge` & `AssetActor` — đã được tách gọn sang **[PLAN 09](./PLAN_09_STRATEGY_BRIDGE_AND_ACTOR_WIRING.md)** để 0% xung đột file!)*

---

## 1. Mục Tiêu

1. **1 Nguồn Sự Thật cho toàn bộ 5 Cổng Risk (`trailing.rs`):**
   - Tách logic 5 Cổng (`Fixed-TP`, `Impulse Stagnation` theo `ms`, `Zombie Z3+` theo `ms`, `Smooth 1R Profit-Lock + ATR Trail`, `-2021 Guard + Monotonic Ratchet`) thành **1 hàm thuần O(1) duy nhất: `evaluate_position_risk()`**.
   - `manage_trailing_stop()` (chạy trên nến `1m` trong GA `ferro_trade`) và `Strategy::on_sub_tick()` (chạy trên `1s` ở OOS & Live) **đều gọi chung đúng 1 hàm này** ➔ 0% trùng lặp logic!
   - Giữ `cached_atr` và `is_chaos` tính ở nhịp `1m+` (CẤM tính ATR/Chaos trên `1s`).
2. **Định nghĩa cấu trúc `SubTickSeries` chuẩn trong `ferro_trade`:**
   - Gọn 32 bytes/tick (`timestamps, highs, lows, closes`), ánh xạ sang nến `1m` bằng `minute_offsets: Vec<(u32, u32)>` theo `timestamp_ms` (chống `missing seconds` trên coin mỏng).
   - Cung cấp sẵn hàm `should_step_subticks()` (**Bounding-Box Pruning**) loại bỏ 85%–95% vòng lặp `1s` vô ích!
3. **Chuẩn hóa Hợp đồng Giao tiếp (`Clean Contract`):**
   - Xóa hoàn toàn **`EngineCooldownGuard`** (vì `Cooldown` đã bị loại bỏ khỏi thiết kế).
   - Cắt đứt truy cập thẳng `self.helios_config` từ `bot_engine`; chỉ giao tiếp qua `Box<dyn Strategy>` + `RuntimeMarketContext` + `Vec<Action>`.
   - Tính động `live_window = max(warmup_period * 2, cfg.live_window_min_candles)` (≥ `14_400` nến = 10 ngày = 60 nến 4h để `KAMA 4h` / `ADX 4h` hội tụ 100%).
   - Sizing `PA C+`: `Helios` Veto duy nhất 1 nơi dưới `min_order_usd`, không bump!

---

## 2. Chi Tiết Thay Đổi Đề Xuất

### Phần A: `ferro_trade` (Hợp đồng & Cấu trúc `SubTickSeries`)
#### `[NEW]` `ferro_trade/src/data/sub_tick.rs`
```rust
#[derive(Debug, Clone)]
pub struct SubTickSeries {
    pub timestamps: Vec<i64>,
    pub highs: Vec<f64>,
    pub lows: Vec<f64>,
    pub closes: Vec<f64>,
    /// Ánh xạ O(1): nến 1m thứ i -> lát cắt &sub_ticks[start..end] theo timestamp_ms
    pub minute_offsets: Vec<(u32, u32)>,
}
```
- Hàm `SubTickSeries::build_with_minute_timestamps(ticks, minute_timestamps_ms, bar_interval_ms)` dùng **Two-Pointer `O(N_1m + N_1s)`** (không dùng binary search lặp).
- Hàm `SubTickSeries::slice_for_bar(&self, bar_idx: usize) -> std::ops::Range<usize>`.

#### `[MODIFY]` `ferro_trade/src/strategy.rs`
- Thêm 3 struct `Copy` siêu nhẹ (Zero-Allocation trên stack):
  - `RiskEnvSnapshot { pub cached_atr: f64, pub is_chaos: bool, pub bar_interval_ms: i64 }`
  - `SubTickContext<'a>` (chứa `is_long`, `entry_price`, `entry_ts_ms`, `initial_sl_price`, `confirmed_sl_price`, `confirmed_tp_price`, `highest_favorable_price`, `peak_ts_ms`, `opening_tag`, `exit_mark_price`, `now_ts_ms`, `tick_size`, `env: RiskEnvSnapshot`)
  - `SubTickDecision`: `Hold`, `UpdateSl { new_sl: f64, is_first_be_move: bool }`, `ClosePosition { reason: SubTickCloseReason }` (`FixedTpBackup`, `ImpulseStagnation`, `ZombieZ3`, `BreachGuard2021`).
- Thêm các hàm mặc định vào Trait `Strategy` (100% tương thích ngược, giúp `bot_engine` KHÔNG phải import `HeliosConfigV3`):
  - `fn dna_width(&self) -> usize { 0 }`
  - `fn dna_signature(&self) -> u64 { 0 }`
  - `fn required_timeframes(&self) -> &'static [crate::data::Timeframe] { &[] }`
  - `fn format_dna_snapshot(&self) -> Option<String> { None }`
  - `fn latest_risk_env(&self) -> Option<RiskEnvSnapshot> { None }`
  - `fn on_sub_tick(&self, _ctx: &SubTickContext<'_>) -> SubTickDecision { SubTickDecision::Hold }`

### Phần B: `helios` (1 Hàm Thuần Duy Nhất Cho 5 Cổng Risk)
#### `[MODIFY]` `strategies_backtests/helios/src/risk/trailing.rs`
- Viết hàm thuần **`evaluate_position_risk(config: &HeliosConfigV3, ctx: &SubTickContext<'_>) -> SubTickDecision`**:
  - Chạy đúng thứ tự **5 Cổng** (đo `bars_held` & `effective_stagnant_bars` bằng `(now_ts_ms - peak_ts_ms) / bar_interval_ms`):
    1. Cổng 1: `Fixed-TP Backup Close`
    2. Cổng 2: `Impulse Stagnation` (`MomentumIgnition`)
    3. Cổng 3: `Zombie Z3+` (miễn tử Siêu Sóng + `zombie_tighten`)
    4. Cổng 4: `Smooth 1R Profit-Lock` + `ATR Trail` (dùng `ctx.env.cached_atr` & `ctx.env.is_chaos`)
    5. Cổng 5: `-2021 Guard` + `Monotonic Ratchet Guard` (dùng ngưỡng `ctx.tick_size.max(entry * 1e-12)`, **KHÔNG hardcode `1e-4`!**) + `Anti-Spam 0.05 * ATR` (bypass cho `is_first_be_move`).
- Tái cấu trúc `manage_trailing_stop()` để tạo `SubTickContext` từ nến `1m` và **gọi thẳng `evaluate_position_risk()`** ➔ đảm bảo 100.00% 1 nguồn sự thật toán học!

#### `[MODIFY]` `strategies_backtests/helios/src/strategy.rs`
- Lưu `last_risk_env: Option<RiskEnvSnapshot>` sau mỗi `next()`.
- Cài đặt `latest_risk_env()` và `on_sub_tick()` gọi thẳng `risk::evaluate_position_risk(&self.config, ctx)`.

### Phần C: `bot_engine` (`HeliosBridge` Sạch & Nhẹ)
#### `[MODIFY]` `trading_bot/bot_engine/src/optimizer/helios_bridge.rs`
- Nhận lát cắt cửa sổ động `&candles[start..]` theo `live_window = max(warmup * 2, cfg.live_window_min_candles)` thay vì luôn ép 43,200 nến.
- Xóa đoạn giả lập `commission = gross_pnl - net_pnl` (dòng 293–311) vì `Cooldown` đã bị loại bỏ.
- Cung cấp hàm trả về `(Vec<Action>, Option<RiskEnvSnapshot>)` để `AssetActor` lưu `RiskEnvSnapshot` (24 bytes) phục vụ Nhịp `1s`.

---

## 3. Edge Cases Cần Kiểm Tra

- **Parity 1:1 bắt buộc (Regression Test):** Chạy bộ test hiện có của `helios` sau khi gom `manage_trailing_stop()` sang gọi `evaluate_position_risk()` ➔ **100% các test cũ phải PASS y hệt** (0 sai lệch dù 1e-12!).
- Memecoin giá `$0.00001` với `tick_size = 1e-8`: `evaluate_position_risk()` phải phát lệnh `UpdateSl` bình thường (không bị `1e-4` nuốt mất!).
- `SubTickSeries` bị khuyết 25 giây trong 1 phút (coin thanh khoản mỏng) ➔ `minute_offsets` vẫn ánh xạ chính xác các giây còn lại theo `timestamp_ms`.

---

## 4. Kế Hoạch Kiểm Thử (Verification Plan)

### Automated Tests
```powershell
cargo test --manifest-path E:\Projects\Automations\trading_backtest\ferro_trade\Cargo.toml --lib data::sub_tick --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\strategies_backtests\helios\Cargo.toml --lib risk::trailing --jobs 1
cargo test --manifest-path E:\Projects\Automations\trading_backtest\trading_bot\bot_engine\Cargo.toml --lib optimizer::helios_bridge --jobs 1
```

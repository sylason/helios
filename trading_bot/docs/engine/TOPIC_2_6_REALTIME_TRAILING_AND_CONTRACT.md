# 📘 CHỦ ĐỀ 2 & 6: KIẾN TRÚC REALTIME TRAILING SL (1s) & HỢP ĐỒNG GIAO TIẾP SẠCH (`bot_engine ↔ helios ↔ ferro_trade`)

> **Trạng thái:** ✅ ĐÃ CHỐT THIẾT KẾ (Qua `/helios-debate` phản biện thực nghiệm)
> **Mục đích:** Tài liệu nghiên cứu chi tiết & làm đầu vào chuẩn để lập Plan độc lập (`/spec-crafter`) và chia luồng song song (`/swarm-planner`).
> **Cập nhật quan trọng:** Đã **loại bỏ hoàn toàn `Cooldown` (`EngineCooldownGuard`)** theo quan điểm thiết kế mới của `helios` và `bot_engine`.

---

## 1. Bối Cảnh & Kết Quả Kiểm Chứng Thực Nghiệm Dữ Liệu `1s`

Qua kiểm tra trực tiếp trên API thật của Binance (`fapi.binance.com` và `data.binance.vision`):

| Nguồn dữ liệu | Trạng thái thực tế | Kết luận sử dụng |
| :--- | :--- | :--- |
| `GET /fapi/v1/klines?interval=1s` | ❌ Lỗi `-1120 Invalid interval` | Không dùng được. |
| `data.binance.vision/.../futures/um/daily/klines/.../1s/` | ❌ `404 Not Found` (chỉ có cho Spot) | **Không dùng Spot `1s` thay cho Futures** (lệch giá Basis). |
| `GET /fapi/v1/continuousKlines?pair=BTCUSDT&contractType=PERPETUAL&interval=1s` | ✅ **HOẠT ĐỘNG THẬT** (hỗ trợ lùi ≥ 30 ngày) | Dùng tải cho **OOS `walk_forward_smart_seed` (3–7 ngày, ~50s, cache tạm tự xóa)**. **KHÔNG tải 30 ngày cho Live Re-Opt** (tốn 5.5 phút/cặp = 55 phút/10 cặp). |
| WebSocket `MarkPrice@1s` (Binance) / `SpotEvent Bid-Ask` (cTrader) | ✅ Realtime 1s, 0 API Weight | Dùng cho **LIVE Realtime** và **Live Paper Forward Test**. |

### Quy tắc phân chia đồng hồ theo môi trường
- **Train GA (`ProspectorRunner` 30 ngày):** Chạy trên nến **`1m`** (nhanh, nhẹ, không nghẽn API).
- **OOS (`walk_forward_smart_seed` 3–7 ngày):** Chạy **`1m` (Entry + ATR/Chaos) + `continuousKlines 1s` (Quản trị vị thế mở)** — dữ liệu `1s` tải đúng `(symbol, start_ts, end_ts)` vào thư mục cache tạm và **tự xóa sau khi hết hạn/test xong**.
- **LIVE Realtime:** Chạy **`1m` (Entry + ATR/Chaos) + WebSocket `1s` (`MarkPrice` / `Bid-Ask`)**.

---

## 2. Bảng Phân Loại 9 Thành Phần Hệ Thống Risk (`1s` vs `1m+`)

| # | Thành phần Risk | Dùng `1s`? | Lý do bản chất |
| :--- | :--- | :---: | :--- |
| 1 | **Cập nhật Đỉnh Thuận Lợi** (`highest_favorable_price` & `peak_timestamp`) | ✅ **BẮT BUỘC** | Ghi nhận đỉnh mới ngay tại giây giá vọt lên, chống mất trí nhớ đỉnh giữa phút. |
| 2 | **Cổng 4 — `Smooth 1R Profit-Lock` + `ATR Trail`** | ✅ **ƯU TIÊN SỐ 1** | Kéo Hòa Vốn (`Net BE`) / khóa lãi ngay ở giây giá phá `be_trigger_r`, chống bị sập ngược về `-1R` trong cùng 1 phút. |
| 3 | **Cổng 5 — `-2021 Guard` & `Monotonic Ratchet`** | ✅ **BẮT BUỘC** | Chống đặt SL xuyên giá hiện tại và khóa cứng nguyên tắc SL chỉ tiến không lùi. |
| 4 | **Cổng 1 — `Fixed-TP Backup Close`** | ✅ **NÊN DÙNG** | Chốt lời dự phòng tức thì khi chạm `tp_price` (đặc biệt trên Paper `1s` hoặc khi sàn chưa đặt xong TP đám mây). |
| 5 | **Giám sát Thanh lý Khẩn cấp (`Liquidation Watchdog`)** | ✅ **NÊN DÙNG** | Kiểm tra giá `1s` so với `liquidation_price` và kiểm tra mất SL trên sàn ➔ kích hoạt `Panic Close` ngay. |
| 6 | **Cổng 2 (`Impulse Stagnation`) & Cổng 3 (`Zombie Z3+`)** | 🟡 **Gom vào `1s`** | Bản chất là đồng hồ đếm `now_ts_ms - peak_ts_ms >= bars * 60_000`; gom chung vào 1 hàm giúp code gọn sạch không bị chia đôi. |
| 7 | **Tính `ATR` (`atr_sl`) & `Chaos Index`** | ❌ **CẤM DÙNG `1s`** | Trên `1s` nhiều giây `0-vol` (`ATR_1s ≈ 0`) và nhiễu lệnh lớn 1s ➔ làm co đệm SL về 0 hoặc báo bão giả. **Bắt buộc giữ ở `1m+`**. |
| 8 | **Risk lúc Vào Lệnh** (`prepare_entry_order`, `sizing`, `clamp_sl_price`) | ❌ **KHÔNG CẦN** | Chỉ chạy 1 lần lúc mở lệnh theo nhịp Entry `1m`. |
| 9 | **`FlashCrashBreaker`** (`Cooldown` đã bị xóa bỏ) | ❌ **KHÔNG CẦN** | Đo sập bất thường trên cấu trúc đa nến `1m+`. |

---

## 3. Kiến Trúc `PA 3+` (Dual-Clock An Toàn & Universal)

### Luồng thực thi 2 nhịp đồng hồ
```text
[Nhịp Chậm — 1m Bar Close]
  ➔ Tính ATR, Chaos, Scanners, Arbiter
  ➔ Nếu mở lệnh mới: Entry Risk (sizing, clamp_sl) ➔ đặt lệnh + Initial SL/TP
  ➔ Cập nhật bản chụp nhẹ 16 bytes: RiskEnvSnapshot { cached_atr, is_chaos }

[Nhịp Nhanh — 1s (OOS dùng SubTickSeries 1s | LIVE dùng WS MarkPrice / Bid-Ask)]
  ➔ CHỈ CHẠY KHI ĐANG CÓ LỆNH MỞ (Flat = 0 ns)
  ➔ 1. Kiểm tra Liquidation Watchdog & khớp SL/TP (Paper OOS)
  ➔ 2. Cập nhật đỉnh (highest_favorable_price, peak_timestamp)
  ➔ 3. Gọi 1 hàm thuần O(1) duy nhất: helios::evaluate_position_risk(&pos, &env_1m, exit_price, now_ts)
       (Gom gọn cả 5 Cổng: Fixed-TP ➔ Impulse Stagnation ➔ Zombie Z3+ ➔ Profit-Lock/ATR ➔ -2021/Ratchet)
  ➔ 4. Nếu có new_sl hợp lệ ➔ qua 3 chốt bảo vệ ➔ Đặt SL mới trước ➔ Hủy SL cũ!
```

### 6 Chốt An Toàn Kỹ Thuật Bắt Buộc Của `PA 3+`
1. **Hiệu năng OOS `1s` (`SubTickSeries` + `Bounding-Box Pruning`):**
   - `SubTickSeries` lưu gọn 32 bytes/tick (`ts, high, low, close`), ánh xạ với nến `1m` bằng `minute_offsets` theo `timestamp_ms` (**cấm chia cứng 60 phần tử/phút** vì coin mỏng có giây không có giao dịch).
   - **Cắt tỉa Hộp Bao (`Bounding-Box Check`):** Trước khi duyệt lát cắt `1s` của nến `1m`, kiểm tra 3 điều kiện trên `[low_1m, high_1m]` (có chạm SL/TP không? có phá đỉnh vượt `be_trigger_r`/`0.05*ATR` không?). Nếu tất cả đều KHÔNG ➔ **bỏ qua 100% 60 tick `1s` trong `O(1)`** (tiết kiệm 85–95% CPU!).
2. **Giá đầu vào chuẩn đa sàn (`exit_mark_price`):**
   - Binance Futures: `MarkPrice`.
   - Forex (`cTrader` / `MT5`): **`Bid` (cho Long)** và **`Ask` (cho Short)** để phản ánh đúng spread thật.
3. **Thay ngưỡng `1e-4` cứng trong `evaluate_ratchet_sl()`** bằng `tick_size.max(entry * 1e-12)` ➔ chạy chuẩn từ `BTC` tới Memecoin `$0.00001` tới `EURUSD`.
4. **Tách 2 trạng thái chờ sàn xác nhận độc lập (`is_entry_or_exit_pending` vs `sl_update_state`):**
   - `is_entry_or_exit_pending: bool`: Đang chờ sàn xác nhận lệnh mở/đóng vị thế (ưu tiên cao nhất; khi đóng lệnh sẽ xóa `queued_next_sl` và luôn dùng `reduceOnly = true`).
   - `sl_update_state: SlUpdateState`: `Idle` (rảnh) hoặc `WaitingExchangeAck { target_sl, sent_at }` (đang chờ phản hồi ACK từ API `algoOrder.place` / `AmendPositionSLTP`), kèm `queued_next_sl: Option<f64>` (mức SL mới nhất xếp hàng chờ gửi tiếp).
   - Chỉ cập nhật `confirmed_sl_price` **sau khi nhận phản hồi ACK thành công từ sàn** (triệt tiêu 100% Phantom SL Desync và Deadlock `is_submitting_order`).
5. **Debounce thích ứng theo `WeightMonitor`:**
   - Mặc định `min_interval_ms` theo sàn (Binance `2000ms`, cTrader `500ms`), tự giãn gấp đôi khi API Weight > 70%.
   - Riêng **nhát kéo Hòa Vốn đầu tiên** hoặc nguy cơ `-2021` được **bypass debounce** bắn ngay!
   - Luôn tuân thủ **`Zero Naked SL Gap`**: Đặt SL mới thành công ➔ mới Hủy SL cũ (hoặc `AmendPositionSLTP` 1 bước trên cTrader).
6. **Công tắc A/B Test (`TrailingClockMode`):** Cho phép chuyển đổi `BarClose1m` vs `DualClock1s` để đo thực nghiệm hiệu quả và phát hiện Whipsaw trên từng loại tài sản.

---

## 4. Bug Nóng Cần Vá Ngay Cho `walk_forward_smart_seed`

- **Vị trí:** `trading_bot/bot_engine/src/execution/paper_engine.rs` (hàm `PaperExecutionEngine::on_candle_ctx()`, dòng 120–133).
- **Nguyên nhân:** `paper_trader.on_candle()` đã cập nhật `highest_price_seen` / `lowest_price_seen` / `peak_timestamp`, nhưng `PaperExecutionEngine::on_candle_ctx()` **quên không chép lại** sang `self.live_position` khi lệnh chưa đóng.
- **Hậu quả:** `HeliosBridge::evaluate_live_tick()` đọc `self.live_position` bị **mất trí nhớ đỉnh (Peak Amnesia)** và sai thời điểm `peak_timestamp` ở các nến không phát sinh `Action`.
- **Cách vá:** Copy lại `highest_favorable_price` & `peak_timestamp` vào `self.live_position` ngay sau `paper_trader.on_candle()` nếu vị thế vẫn đang mở + viết 1 unit test xác minh.

---

## 5. Hợp Đồng Giao Tiếp Sạch (`Clean Contract`: `bot_engine ↔ helios ↔ ferro_trade`)

### Nguyên tắc kiến trúc: Giữ 3 Crate Độc Lập, Sửa Chiều Phụ Thuộc
- **`ferro_trade`:** Lõi toán học, `DataView`, `Option<Arc<SubTickSeries>>`, `Broker`, `Prospector GA`, Trait `Strategy` (thêm hàm mặc định `on_sub_tick()`), `RuntimeMarketContext`, `Action`.
- **`helios`:** Thuần toán (`Sensors`, `Matrix`, `Scanners`, `Arbiter`, `Risk` + hàm thuần `evaluate_position_risk()`). **Tuyệt đối không biết sàn, không gọi API, không biết DB.**
- **`bot_engine`:** Tải API / WebSocket, SQLite, `AssetActor`, `ExchangeOrderQueue`, Adapters (`Binance`, `cTrader`, `Paper`). **Chỉ giao tiếp với chiến lược qua `Box<dyn Strategy>`.**

### 4 Cải Tiến Cốt Lõi Của Hợp Đồng Mới
1. **Chia 2 Tầng Sizing (`PA C+` — 1 Nguồn Sự Thật, Không Bump `MIN_NOTIONAL`):**
   - **Tầng 1 (`Helios`):** Nhận `min_order_usd = max(exchange.min_notional, min_qty * price) * 1.05` qua `RuntimeMarketContext` ➔ tính `size_fraction` theo `$Risk Parity` ➔ dưới `min_order_usd` thì **Veto 1 nơi duy nhất (`0.0`)**.
   - **Tầng 2 (`Bot Engine / BrokerAdapter`):** Nhân `size_fraction` với `effective_budget = min(asset_budget, (wallet_available - pending_reserved) * 0.95)` ➔ quy đổi đơn vị sàn (Crypto: `/ mark_price`; Forex: `/ quote_to_account_rate`) ➔ **làm tròn xuống `floor()`** theo `step_size` ➔ dưới `min_qty`/`min_notional` thì **Veto sạch, không bump**.
2. **Tách Cửa Sổ Live khỏi Cửa Sổ GA (Cải thiện CPU/RAM nhưng không lệch `4h`):**
   - `Optimizer Window` (30 ngày = 43,200 nến): chỉ đọc từ SQLite khi `ProspectorRunner` chạy tối ưu định kỳ.
   - `Live Evaluation Window`: tính động **`live_window = max(warmup_period * 2, 14_400)`** (≥ 10 ngày = 60 nến 4h để `KAMA 4h` / `ADX 4h` hội tụ chuẩn 100%, giảm ~3x RAM/CPU so với 43,200 nến).
   - Khi `OPT:Ferro_trade` hoàn tất `fast_resample_ohlcv`, bỏ bước tạo Polars `DataFrame` trong `evaluate_live_tick()`.
3. **Cắt đứt móc ruột nội bộ:** Xóa `self.helios_config` khỏi `AssetActor`; chỉ đẩy cấu hình sàn qua `strategy.update_market_context(&ctx)`.
4. **Xóa sổ `EngineCooldownGuard` & cơ chế giả lập `commission` chắp vá:** Vì `Cooldown` đã bị loại bỏ khỏi thiết kế `helios` và `bot_engine`.

---

## 6. Danh Sách File Ownership Dự Kiến (Chuẩn Bị Cho `/swarm-planner`)

| Giai đoạn / Nhóm việc | Crate | Các file dự kiến tác động |
| :--- | :--- | :--- |
| **Vá nóng Peak Sync** | `bot_engine` | `src/execution/paper_engine.rs` |
| **Gom 5 Cổng Risk thuần O(1)** | `helios` | `src/risk/trailing.rs`, `src/risk/mod.rs`, `src/strategy.rs` |
| **Trait `on_sub_tick` & `SubTickSeries`** | `ferro_trade` | `src/strategy/mod.rs`, `src/data/sub_tick.rs` (mới), `src/backtest/broker.rs` |
| **Tải `continuousKlines 1s` + Cache TTL** | `bot_engine` | `src/data/sub_tick_cache.rs` (mới), `examples/walk_forward_smart_seed.rs` |
| **Dual-Clock Live + `sl_flight` + `tick_size`** | `bot_engine` | `src/execution/live_engine.rs`, `src/execution/order_executor.rs`, `src/controller/asset_actor.rs`, `src/optimizer/helios_bridge.rs` |

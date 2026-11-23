# 🗺️ Roadmap Chặng 5: Kiểm Chứng Thực Nghiệm, Gia Cố Độ Ổn Định & Chuẩn Hóa Entry/Risk (`Empirical Hardening`)

> **Trạng thái:** `IN_PROGRESS` (Khởi tạo: `2026-11-23` — Tài liệu sống, cập nhật liên tục mỗi khi phát hiện lỗi/edge case mới)  
> **Nền tảng đầu vào:** Commit `52582ddd` (Hoàn tất Chặng 1–4, `DNA_WIDTH = 68`, `209/209` unit/integration tests pass)  
> **Dữ liệu thực nghiệm gốc:** `run_walk_forward_smart_seed_20261123_111351` (`ETHUSDT`, 5 ngày OOS, 32 lệnh đóng, `+$0.46` / Equity `$60.19`, Max DD `-7.59%`, WFE Pass `28/31`)

---

## 🎯 Mục Tiêu Tối Thượng Của Chặng 5

1. **Loại bỏ hoàn toàn sự "giòn" (Fragility):** Mọi thành phần hiện hữu (Sensors, Matrix, MacroRegime, Gatekeeper, 5 Scanners, Arbiter, Risk V4, Bot Engine Bridge) phải vận hành trơn tru, nhất quán 100% giữa GA Backtest và Paper/Live, không còn lỗi âm thầm hay chốt chặn bị tê liệt.
2. **Đạt độ chuẩn xác cao cho Entry & Risk (Tiền đề bắt buộc cho `Nuke` & mở rộng Scanner sau này):** Thời điểm vào lệnh sắc nét, không bắt dao rơi, bảo vệ lãi thông minh theo loại lệnh, và đủ khả năng gồng sóng `Impulsive Trend` (`15m–vài tiếng`, `+75%..+200% ROE`).
3. **Tính phổ quát thực tế (Universal Adaptability):** Chứng minh qua thực nghiệm đa tài sản (BTC/ETH thanh khoản lớn, Altcoin trung bình, Memecoin biến động mạnh/thanh khoản mỏng), đa mức đòn bẩy, đa trạng thái thị trường.
4. **Kỷ luật phản biện bắt buộc trên mọi Tiểu Chặng:** Mọi phương án đề xuất đều phải vượt qua đối chất: *Chính xác — Đúng trọng tâm — KISS — Hiệu quả — Tối ưu — Universal — Không over-engineer / under-engineer / siết chặt — Không vá víu / hardcode / chồng chéo / bỏ sót edge case*.

---

## 🧭 Bản Đồ 5 Tiểu Chặng Của Chặng 5 (Thứ Tự Phụ Thuộc Chặt Chẽ)

```mermaid
flowchart LR
    S5A["5A: Thiết Bị Đo, Sizing Parity & Live Context"] --> S5B["5B: MacroRegime, Chaos_Idx & Gatekeeper"]
    S5B --> S5C["5C: Entry Precision 5 Scanners & DNA Bounds"]
    S5C --> S5D["5D: Risk V4 Fixed-TP & Gồng Sóng Lớn"]
    S5D --> S5E["5E: Multi-Asset & Long-OOS Stress-Test"]
```

### 🔹 Tiểu Chặng 5A: Thiết Bị Đo, Sizing Parity & Runtime Context (`PARTIAL — Quay lại hoàn thiện sau 5E`)
> **Trạng thái đặc biệt:** `5A` được chia làm 2 pha vì người dùng đang **tái thiết kế lại `trading_bot` Engine song song**. Ta triển khai gọn **Pha 1 (`5A-Clean`)** ngay bây giờ để đảm bảo toàn bộ vòng test `5B–5E` có số liệu trung thực 1:1 giữa GA ↔ WFE ↔ Paper; **KHÔNG đẩy phần còn lại sang Chặng 6**, mà đánh dấu **`5A` chưa hoàn thiện** và **sẽ quay lại đọc codebase `trading_bot` mới + hoàn thiện Pha 2 (`5A-Complete`) + chạy test kiểm định lại ngay sau khi hoàn tất `5E`**.

- **Pha 1 — `5A-Clean` (Thực hiện ngay):**
  - **5A-1 (Sizing Parity 10%):** Đồng bộ `MAX_CAPITAL_FRACTION = 0.10` ở `walk_forward_smart_seed.rs` (hiện đang là `0.25`) và tính `min_order_usd` động từ `MarketFilter` (`max(min_notional, min_qty * price) * 1.05`, xóa hardcode `$21`), khớp 100% giữa GA và Paper.
  - **5A-2 (`RuntimeMarketContext` Lõi `ferro_trade` ↔ `helios` + Truyền 1:1 xuống Harness):** Thêm struct `RuntimeMarketContext` (9 trường thuần túy, `Copy`, `Non-DNA`, 0-alloc trong GA: `leverage`, `max_capital_pct`, `risk_per_trade_pct`, `min_order_usd`, `taker_fee_rate`, `slippage_allowance_pct`, `maintenance_margin_rate`, `live_spread_pct`, `exchange_min_sl_pct`), hook `Strategy::update_market_context`, và `BacktestBuilder::market_context`. Truyền cùng 1 `RuntimeMarketContext` vào **GA (`ProspectorRunner`) + WFE + Diagnostic (`HeliosBridge`) + `AssetActor`**. Giữ `Helios::sizing.rs` tinh khiết (không thêm biến bump/ceiling vá víu).
  - **5A-3 (Làm sạch Thiết bị Đo, Log & Biểu đồ):**
    - Thêm `StatItem::WinRatePct` vào `helios_bridge.rs:L440-444` (sửa lỗi `Win Rate: 0.0%`).
    - Chặn in thẻ `ORDER APPROVED` giả trong `asset_actor.rs:L715-774` khi lệnh bị `REVENGE RE-ENTRY` / `COOLDOWN` chặn.
    - Thêm **1 dòng `Active DNA Snapshot`** khi `AssetActor::apply_dna` nạp DNA mới + nối gọn `| Margin: $X (Y%)` ngay trên dòng `[OPEN]` của `paper_trader.rs`.
    - Nâng cấp `visual_report.rs`: tô đủ 4 màu Regime (`FlashCrashFreeze`, `ChaosWhipsaw`, `VolatilityFlatline`, `DataAnomaly`), độ chính xác giá thích ứng mọi asset (BTC ➔ Forex ➔ Memecoin `< 1e-5`) + `priceFormat` JS, và thêm cột `MFE% / MAE%`.
- **Pha 2 — `5A-Complete` (⏳ Quay lại hoàn thiện & chạy test lại ngay sau khi xong `5E` và đọc lại `trading_bot` Engine mới):**
  - Kiến trúc Config Đa-Sàn / Đa-Asset lưu SQLite (`asset_configs` + cột `exchange_id` trên các bảng lịch sử/DNA/algo orders), tách biệt User Settings với từng cặp `(exchange_id, market_type, symbol)`.
  - Pre-Flight Minimum Capital & Order-Size Validator ở tầng `trading_bot` (tự phân tích vốn tối thiểu theo `MarketFilter` của sàn/tài sản và cảnh báo/điều chỉnh ở tầng cấu hình bot trước khi chạy Live, thay vì để `Helios::sizing.rs` phá luật rủi ro).
  - Xóa hardcode `notional < 5.0` ở `OrderExecutor` & nối luồng `@bookTicker` thật vào `live_spread_pct` trong `trading_bot` Engine mới, sau đó chạy lại toàn bộ bộ test kiểm định.

### 🔹 Tiểu Chặng 5B: Gia Cố Tầng Vĩ Mô (`MacroRegime`, Thang Đo `Chaos_Idx` & `Gatekeeper`)
*Lý do làm thứ hai:* Tầng vĩ mô quyết định Scanner nào được bật/tắt; sửa Scanner trên nền Regime trễ hoặc `Chaos_Idx` liệt sẽ dẫn tới vá víu cục bộ.
- **5B-1 (Hiệu chuẩn thang đo `Chaos_Idx`):** Khắc phục lỗi `Chaos_Idx` bị nén (`55%` thời gian `= 0.000`, cực đại `0.334 < min DNA 0.40` khiến `ChaosWhipsaw = 0 nến`). Đo phân phối thực tế đa tài sản và chuẩn hóa phi thứ nguyên trải đều `[0..1]`, mở dải `min–max` DNA bao phủ toàn miền khả thi.
- **5B-2 (Rút ngắn độ trễ chuyển pha `MacroRegime` trên sóng mạnh `15m–4h`):** Mổ xẻ ca thực nghiệm `2026-11-20 15:00–20:37` (ETH rơi `-8.5%` nhưng `MacroRegime` kẹt ở `RANGE_BOUND` suốt 5.5 tiếng, khóa `TrendPB` và thả `REVERSAL` bắt dao rơi). Thẩm định lại `Impulse Override` (4B-1) và thiết kế chuyển pha sớm, mượt, chống giật whipsaw.
- **5B-3 (Rà soát hành vi `FlashCrashFreeze`):** Kiểm toán xem đóng băng toàn phần ở các cú rơi đa nến (`11-21 03:11–04:08`) có hợp lý tối ưu hay cần tinh chỉnh pha chuyển giao `Freeze -> Post-Shock` để không bỏ lỡ sóng lớn và không kẹp nhầm `Impulsive Trend`.

### 🔹 Tiểu Chặng 5C: Chuẩn Hóa Độ Sắc Điểm Vào (`Entry Precision`) 5 Scanners & Kiểm Toán Dải DNA
*Lý do làm thứ ba:* Tiền đề sống còn cho độ ổn định và cho tính năng `Nuke` trong tương lai.
- **5C-1 (`ClimaxReversal` — Diệt bệnh bắt dao rơi):** Hiện có `AvgAdverse30m = 1.06%`, tỷ lệ Thuận/Ngược `0.54x`, thua 2 cụm `-$4.43` (#021–#023, #027–#028). Thiết kế điều kiện xác nhận hãm đà / kiệt lực định lượng (phi thứ nguyên, không Price Action đếm nến, universal mọi asset).
- **5C-2 (`TrendPullback` — Tinh chỉnh điểm vào nhịp hồi):** Hiện có tỷ lệ Thuận/Ngược `0.45x` (nhiều ca vào hơi sớm bị quét râu hồi sâu như #024 -> #025). Kiểm định lại sau khi `5B-2` mở khóa `Trending` sớm hơn.
- **5C-3 (`MomentumIgnition` — Lọc tín hiệu khởi phát yếu):** Soi cụm #01–#05 (`Conf 0.099–0.174`, `Vol_Z` âm) chết nhanh trong 4–5 nến; kiểm toán cơ chế `micro_vol_sma` rescue và sàn kích hoạt để giảm nhiễu đầu phiên mà không bỏ lỡ cú bứt phá thật (#008, #014, #020).
- **5C-4 (`RangeOscillator`, `AbsorptionScout` & Kiểm toán toàn bộ 68 chiều DNA):** Rà soát mọi gene `min–max–step` đảm bảo bao phủ toàn bộ miền khả thi vật lý trên mọi tài sản/sàn, không có vùng chết vô nghĩa và không có lỗ hổng làm tắt chốt chặn sinh tồn.

### 🔹 Tiểu Chặng 5D: Gia Cố `Risk V4` (Khóa Lãi Fixed-TP & Gồng Sóng Lớn `Impulsive Trend`)
*Lý do làm thứ tư:* Khi Entry đã sắc nét, tối ưu hóa khả năng giữ lãi và gồng trọn sóng `+75%..+200% ROE`.
- **5D-1 (Tách khóa lãi cho nhánh Fixed-TP — ca #009):** Xử lý lỗi lệnh Fixed-TP (`RangeOsc` / `Reversal`) đạt `MFE +25.3%` (`58%` đường tới TP) ngâm 358 nến rồi đóng âm `-6.7%`, **nhưng tuyệt đối không siết nhầm** vùng thở nhiễu `+8%–10% ROE` (`~0.4%` giá ở 20x).
- **5D-2 (Gồng sóng lớn cho nhánh Open-Runner — ca #020 & #025):** Mổ xẻ lý do #020 bị TSL đá ra sau 7 phút (`+32% ROE`) trước khi giá chạy tiếp `+150% ROE`, và #025 thoát trước đoạn rơi `+70.6% ROE`. Tối ưu cơ chế đệm thở theo xung lực sóng (`tsl_atr_loose / mega_trend_r / mega_trend_lock_ratio`) để gồng trọn con sóng `15m–vài tiếng`.
- **5D-3 (Chốt kiến trúc `Cooldown` & `Stagnant Decay`):** Giữ nguyên nguyên tắc không bật Cooldown mù thời gian (đã chứng minh làm lỗ thêm `-$1.88` vì bóp chết 5 lệnh thắng sau quét râu #08/#14/#17/#25/#29); kiểm toán lại ngưỡng `Impulse Stagnation` & `Zombie Z3+`.

### 🔹 Tiểu Chặng 5E: Kiểm Chứng Đa Tài Sản, OOS Dài Hạn & Chốt Chặn Tốt Nghiệp Chặng 5
*Mục tiêu:* Chứng minh hệ thống thực sự **ổn định, không giòn, và Universal** trước khi mở rộng tính năng mới.
- Chạy Walk-Forward OOS dài (**15–30 ngày**, đủ `N >= 80–150` lệnh có ý nghĩa thống kê) trên ít nhất **3 nhóm tài sản khác tính cách**:
  1. Thanh khoản lớn / chuẩn mực (`ETHUSDT` / `BTCUSDT`).
  2. Altcoin trung bình / biến động cao (`SOLUSDT` hoặc `SUIUSDT`).
  3. Coin mỏng / Memecoin biến động cực mạnh (`1000PEPEUSDT` / `DOGEUSDT` / `WIFUSDT`).
- Stress-test đa đòn bẩy (`5x / 10x / 20x`), edge cases dữ liệu thiếu/gap, và nghiệm thu toàn bộ 7 khối `/helios-autopsy`.

---

## 📦 Danh Mục Dời Sau Chặng 5 (Parking Lot — Chỉ Làm Khi Chặng 5 Đạt Ổn Định Hoàn Hảo)

1. **Chặng 6 (Clean Refactor Đa-Crate):** Lazy On-Demand Timeframes trong `ferro_trade` (sau kiểm định 1:1 Polars/`backtesting.py`), Single Source of Truth `EngineConfig` (`walk_forward_smart_seed` ↔ `ProspectorRunner` ↔ `HeliosBridge`), gom DRY `match ScannerId`, `TestEnvBuilder`.
2. **Mở Rộng Scanner (Lấp Khoảng Trống Pha 3):** Đánh giá bổ sung chế độ **Trend Continuation / Parabolic Expansion (Pha 3)** (hoặc nâng cấp `MomentumIgnition`) để ăn nối sóng khi sóng mạnh chạy thẳng không hồi sâu.
3. **Tính Năng `Nuke` (Đánh Lớn Siêu Chính Xác — Chọn Lọc Đặc Biệt):** Chỉ dành cho một số tình huống cực kỳ đặc thù với **cơ chế phân tích & xác nhận độ chính xác riêng biệt**; còn vận hành thông thường vẫn giao dịch ở các mức đòn bẩy kiểm soát rủi ro (ví dụ `20x`, `50x`). Chỉ thiết kế và kích hoạt sau khi Entry & Risk đã chứng minh độ chính xác và độ ổn định vượt chuẩn trên nhiều tài sản ở `5E`.
4. **Real-Time Risk Shield (`markPrice@1s` Watchdog ở `trading_bot`):** Giám sát rủi ro tức thời giữa nến 1m trên Live/Paper (bảo vệ khẩn cấp trong nến, giữ nguyên Entry trên nến đóng 1m để khớp 1:1 với GA Backtest).

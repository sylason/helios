# TO-DO LIST CỦA DỰ ÁN HELIOS

> [!NOTE]
> File này dùng để theo dõi liên tục tiến độ sửa lỗi và nâng cấp tính năng của Helios Strategy.

## 🐛 BUGS CẦN FIX GẤP (CRITICAL)
- [x] `[H-V2-01]` **MMR mặc định `0.01` đóng băng đòn bẩy `>= 100x` & Forex `200x–2000x`** (`src/config/risk.rs:81`, `src/risk/liquidation.rs:47-68`): Đổi `default_maintenance_margin_rate()` về `0.0` để bảng tự tính MMR hoạt động.
- [x] `[H-V2-02]` **Cổng 5 `-2021 Guard` cắt lệnh Market oan khi gặp râu 1m** (`src/risk/trailing.rs:458-478`): Chuyển sang Guard 1 kẹp trần SL mới dưới giá đóng cửa tối thiểu 1 `min_sl_dist`, cấm gọi `tick.close(None)`.
- [x] `[H-V2-03]` **Zombie đang lãi nhẹ dưới mốc BE bị Cổng 4 nuốt mất** (`src/risk/trailing.rs:350-366, 400-402`): Khi `zombie_tighten = true` (lãi thực `> net_be_dist`), ép sàn khóa lãi tối thiểu bằng `net_be_dist` để luôn siết SL thật; chỉ đóng Market khi lỗ hoặc dưới Hòa Vốn Ròng.
- [x] `[H-V2-04]` **Vá cờ Anti-Spam API 2 vế** (`src/risk/trailing.rs:497-508`): `is_first_be_move` chỉ miễn lọc `0.05 * ATR` khi cả `SL cũ < Net BE` VÀ `SL mới >= Net BE`.
- [x] `[H-V2-05]` **Chuyển Fail-Open sang Fail-Closed cho cấu hình lỗi** (`src/risk/sizing.rs:31-35`, `src/risk/liquidation.rs:74-78`, `src/risk/entry.rs:32-36`): Không tự bịa `0.10` / `1.0` khi `max_margin_pct` hoặc `leverage` là `<= 0` / `NaN`.
- [x] `[H-V2-06]` **Sửa cờ `was_sl_clamped_to_liq` báo sai ngược & thiếu `break` sau `tick.close(None)`** (`src/risk/entry.rs:56-57`, `src/risk/trailing.rs:239`).
- [x] `[H-V2-07]` **Guard 6 — Chốt cứng thanh khoản thật `Vol_Z` cho `ABSORPTION`** (`src/scanners/absorption.rs:196-246`): Khi `has_volume && raw_vol_z.is_finite()`, bắt buộc `raw_vol_z >= vol_z_threshold` (miễn trừ sạch Forex `0-vol` & dummy `vol == 1.0`).
- [x] `[H-V2-08]` **Guard 7 — Hộp sạch sau cú sốc cho `RANGE_OSC`** (`src/scanners/range_osc.rs:127-238`): Cắt bỏ phần quá khứ trước cây nến sốc vượt `shock_atr_threshold` trong cửa sổ dựng hộp.

## 🛠 NÂNG CẤP KIẾN TRÚC (REFACTORING)
- [x] `[H-V2-09]` **Cách B — Hợp nhất 1 động cơ `Trailing SL` duy nhất cho 5 Scanners (`DNA_WIDTH = 67`)** (`src/config/risk.rs`, `src/risk/entry.rs`, `src/risk/trailing.rs`): Đổi `tp_be_ratio` ➔ `range_be_trigger_r` (`0.40..1.20R`, alias `tp_be_ratio`), giữ `Arbiter::ev_hurdle` kiểm định `suggested_tp` nhưng xuất lệnh `tp_price: None`.
- [x] `[H-V2-10]` **Guard 8 — Khóa biên an toàn `MacroRegime` & `FlashCrashBreaker`** (`src/config/gatekeeper.rs`): `min_trending_er` trần `0.50`, `shock_atr_threshold` sàn `3.50`, `freeze_bars` sàn `10`.
- [x] `[H-V2-11]` **V2-4 Position Sizing (`src/risk/sizing.rs` — ĐÃ CHỐT `PA 3-Safe`)**: Đánh đúng `% cọc` người dùng chọn (`max_margin_pct`) + van phanh tùy chọn theo `%` của chính tiền cọc (`max_margin_loss_ratio`, mặc định `0.0` = TẮT, Fail-Closed khi `NaN/<0`, log minh bạch khi van bóp cọc; trả `0.0` nếu dưới `min_order_usd`).
- [x] `[H-V2-12]` **Ngân sách GA 67 chiều (`examples/helios_optimizer_config.json`)**: Nâng `population_size = 160`, `n_generations = 12` (PA GA-1) và bật block `fitness`.
- [ ] `[H-V2-13]` **Dọn 4 trường Cooldown cũ (`src/config/risk.rs:169-185`)**: Chỉ xóa **sau khi** `trading_bot/asset_actor.rs` đã gỡ tham chiếu (tránh lỗi biên dịch `bot_engine`).

## 🚀 TÍNH NĂNG MỚI (NEW FEATURES)

# 📘 Đặc Tả Kỹ Thuật Chặng 3B: Quản Lý Lệnh Mở Risk V4 (Cụm 3 + Cụm 4 `helios`)

> **Trạng thái:** Đang triển khai (Chặng 3B — Open Position Management)  
> **Phạm vi:** `strategies_backtests/helios` (`src/types/mod.rs`, `src/config/{risk.rs, tactical.rs, mod.rs}`, `src/risk/{trailing.rs, mod.rs}`, và toàn bộ test liên quan). Giữ nguyên biên dịch & test xanh cho `trading_bot/bot_engine` trước Chặng 3C.

---

## 1. Mục Tiêu Kiến Trúc

1. **Chuyển toàn bộ tầng Quản Lý Lệnh Mở sang đơn vị phi thứ nguyên `1R` + `ATR`:**
   - Gỡ bỏ hoàn toàn các mốc hardcode `20x` (`+6% / +10% / +18% / +35% ROE`, `0.05 ROE`, `0.50 ROE`, `0.0003 * lev`).
   - Trích `1R` bất biến từ `trade.policy` (`RiskPolicy::FixedPrice` / `FixedPercentage`), fallback `trade.sl_price` (chỉ khi SL nằm phía lỗ), và cuối cùng `current_atr * base_sl_atr`.
2. **Tinh giản `RiskStopParams` từ `24 -> 7` gen DNA sống 100% trực giao:**
   - Tổng `HeliosConfigV3::DNA_WIDTH`: **`91 -> 74` chiều** (`-17` gen chết / chồng chéo).
3. **2 nhánh quản lý rõ ràng & hàm khóa lãi trơn `calculate_profit_lock_dist`:**
   - **Fixed-TP (`trade.tp_price.is_some()` — `RangeOscillator`, `ClimaxReversal`, Phương Án B):** giữ `Initial_SL` tới `be_trigger_r`, sau đó nâng mượt theo `calculate_profit_lock_dist` (không bị ATR kéo sát cắn râu trừ ngoại lệ bão `Chaos`), kèm chốt lời dự phòng khi `close` chạm/vượt `tp_price`.
   - **Open-Runner (`trade.tp_price.is_none()` — `TrendPullback`, `MomentumIgnition`, `AbsorptionScout`, chính sách `T1`):** giữ `Initial_SL` tới `be_trigger_r`, sau đó lấy mức bảo vệ cao hơn giữa `ATR_trail` (theo Regime/Chaos/Mega) và `lock_price`.
4. **An toàn vận hành thực chiến:**
   - Sửa bug `Chaos` chết 100% (`chaos_index >= config.arbiter.chaos_veto_threshold`).
   - Chống lỗi Binance `-2021` (đóng lệnh chốt lời nếu SL vượt `current_close`, kẹp đệm `min_sl_dist` nếu quá sát).
   - Monotonic Ratchet Guard + Anti-Spam `0.05 * ATR` (ưu tiên nhát dời `Net BE` đầu tiên tức thì).
   - Zombie `Z3+` (đếm `effective_stagnant_bars` reset khi tạo đỉnh mới; miễn tử Siêu Sóng + siết `tsl_atr_tight`) và `MomentumIgnition` Impulse Stagnation theo `0.25R`.

---

## 2. Công Thức Toán Học & Bất Biến

### 2.1. Trích `1R` Bất Biến (`resolve_one_r`)

$$\text{one\_r} = \max\Big(\text{raw\_one\_r},\ \text{entry} \times \max(\text{min\_sl\_dist\_pct}, 10^{-6})\Big)$$

- Ưu tiên 1: `trade.policy` (`FixedPrice::sl_price` hoặc `FixedPercentage::sl_pct`).
- Ưu tiên 2: `trade.sl_price` (chỉ khi vẫn nằm phía lỗ so với `entry`).
- Ưu tiên 3: `current_atr * base_sl_atr.max(0.5)`.

### 2.2. Hàm Khóa Lãi Trơn (`calculate_profit_lock_dist`)

- Sàn kích hoạt kinh tế kép:
  $$\text{be\_activation\_dist} = \max\big(\text{be\_trigger\_r} \times \text{one\_r},\ 2.0 \times \text{net\_be\_dist}\big)$$
- Nếu $\text{peak\_dist} < \text{be\_activation\_dist}$ -> trả về `0.0` (giữ nguyên `Initial_SL`).
- Ngược lại:
  $$t = \text{clamp}\left(\frac{\text{peak\_r} - \text{be\_trigger\_r}}{\max(\text{mega\_trend\_r} - \text{be\_trigger\_r},\ 0.10)},\ 0.0,\ 1.0\right)$$
  $$\text{locked\_dist} = \max\big(\text{peak\_dist} \times t \times \text{mega\_trend\_lock\_ratio},\ \text{net\_be\_dist}\big)$$

### 2.3. 7 Gen DNA Trực Giao Của `RiskStopParams`

| STT | Tên gen | Dải (`min..=max`) | Step | Số bước | Mặc định | Vai trò |
| :---: | :--- | :---: | :---: | :---: | :---: | :--- |
| 1 | `be_trigger_r` | `0.60 ..= 1.80` | `0.10` | `12` | `1.20` | Ngưỡng R kích hoạt `Net BE` & bắt đầu khóa lãi |
| 2 | `mega_trend_r` | `2.50 ..= 6.50` | `0.25` | `16` | `3.50` | Ngưỡng R vào Siêu Sóng (tách biệt hẳn `be_trigger_r`) |
| 3 | `mega_trend_lock_ratio` | `0.30 ..= 0.75` | `0.05` | `9` | `0.55` | Tỷ lệ khóa đỉnh lãi tối đa tại Siêu Sóng |
| 4 | `tsl_atr_tight` | `0.50 ..= 4.00` | `0.25` | `14` | `1.50` | Đệm ATR siết chặt khi gặp `Chaos` hoặc Siêu Sóng đứng im |
| 5 | `tsl_atr_normal` | `0.50 ..= 5.00` | `0.25` | `18` | `2.50` | Đệm ATR chuẩn (`TrendPullback`, `AbsorptionScout`) |
| 6 | `tsl_atr_loose` | `0.50 ..= 6.00` | `0.25` | `22` | `3.50` | Đệm ATR rộng (`MomentumIgnition`, Siêu Sóng) |
| 7 | `max_stagnant_hold_bars` | `30 ..= 360` | `30` | `11` | `180` | Giới hạn số nến đứng im từ đỉnh gần nhất (Zombie `Z3+`) |

---

## 3. Tương Thích Ngược Serde & `bot_engine`

- Mọi trường trong `RiskStopParams` đều có `#[serde(default = "...")]` và không dùng `deny_unknown_fields`, nên JSON Champion cũ vẫn deserialize sạch.
- Giữ nguyên `base_sl_atr` cùng `5` trường non-DNA Cooldown (`enable_re_entry_cooldown`, `re_entry_cooldown_bars`, `max_cooldown_cap_bars`, `be_tolerance_cooldown_bars`, `hard_loss_roe_threshold`) cho tới Chặng 3C.

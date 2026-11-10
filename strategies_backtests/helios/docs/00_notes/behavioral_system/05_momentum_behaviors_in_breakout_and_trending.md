# 🚀 NOTE 05: Phân Loại Hệ Thống Hành Vi Thực Tế Của `MomentumIgnition` (`momentum_ignition.rs`) Trong `Breakout` & `Trending`

> **Loại tài liệu:** Note nghiên cứu & kiểm toán thực trạng (Working Note).
> **Phạm vi hoạt động:** Được `Arbiter` cấp quyền trong **cả 2 chế độ: `MarketRegime::Breakout` VÀ `MarketRegime::Trending`** ([`arbiter.rs:203, 234`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L203)).
> **Nguồn đối chiếu:** [`notes/31`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/31_momentum_ignition_behavioral_ontology_and_realtime_ev_feasibility.md), [`notes/39`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/39_pure_trending_market_behavioral_ontology.md) và mã nguồn thực tế [`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs).

---

## 1. Bản Chất Vật Lý Của `MomentumIgnition` Ở 2 Chế Độ: `Breakout` vs. `Trending`

Đúng như bạn đã nhấn mạnh: **`Momentum` tồn tại ở cả `Breakout` lẫn `Trending`**, nhưng bối cảnh vật lý của nó ở hai chế độ có sự khác biệt rất rõ:

| Chế Độ Thị Trường | Bản Chất Hành Vi Bứt Phá Thực Tế | Tiền Đề Nén Trước Khi Nổ |
| :--- | :--- | :--- |
| **1. Trong `Breakout`** *(Initial Volatility Expansion)* | Thị trường vừa trải qua giai đoạn nén chặt lò xo trên khung lớn (`matrix.squeeze_intensity` 15m cao), sau đó cây nến hiện tại nổ Volume + thân nến đặc đục thủng dải Bollinger vi mô (`bb_mom_upper` / `bb_mom_lower`) để **khởi tạo xu hướng mới**. | Nén vĩ mô (`15m Squeeze Intensity` ở nến $i-1$ cao). |
| **2. Trong `Trending`** *(Trend Continuation Ignition / Secondary Thrust)* | Thị trường **đã đang ở trong sóng xu hướng mạnh** (dải Bollinger 15m đã mở rộng nên `matrix.squeeze_intensity` 15m đã giảm thấp!). Giá chỉ đi ngang nghỉ lấy sức vài nến trên khung vi mô 5m làm dải `bb_momentum` 5m thu hẹp nhẹ, rồi **nổ tiếp một cây nến xung lực thuận chiều KAMA** để chạy tiếp sóng 2, sóng 3. | Nén vi mô / Nghỉ ngắn giữa sóng (`Micro Pause`), **KHÔNG nhất thiết có `15m Squeeze` cao**! |

---

## 2. Phát Hiện Cốt Tử Trong Code `momentum_ignition.rs` Hiện Tại: Tại Sao `Momentum` Bị Khóa Cứng Trong Sóng `Trending`?

Hãy nhìn vào dòng `60-66` của [`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L60-L66) kết hợp với [`gatekeeper.rs:430-440`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/gatekeeper.rs#L430-L440):

```rust
// 1. Trong gatekeeper.rs:438 — Điều kiện để vào MarketRegime::Breakout:
} else if squeeze <= cfg.breakout_squeeze_threshold && adx >= cfg.min_breakout_adx {
    MarketRegime::Breakout
}

// 2. Trong momentum_ignition.rs:62-66 — Điều kiện bắt buộc của Momentum:
let prior_squeeze = matrix.squeeze_intensity.get(prev_i).copied().unwrap_or(0.0);
let min_squeeze = mom_cfg.squeeze_threshold.clamp(0.05, 0.95);
if prior_squeeze < min_squeeze {
    return None;
}
```

### 🚨 Hai Mâu Thuẫn Logic Nghiêm Trọng Đang Kìm Hãm Lợi Nhuận Của `Momentum`:
1. **Trong chế độ `Trending`:**
   * Khi thị trường đã vào `MarketRegime::Trending` ([`gatekeeper.rs:430`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/gatekeeper.rs#L430): `squeeze < cfg.range_squeeze_threshold`), dải Bollinger 15m đã bung rộng nên `matrix.squeeze_intensity` (tính trên khung 15m) thường rất thấp (ví dụ $0.10 - 0.25$).
   * Nhưng [`momentum_ignition.rs:64`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L64) lại bắt buộc `prior_squeeze >= min_squeeze` (thường $0.40 - 0.65$)!
   * **Hệ quả:** Dù `Arbiter` ([`arbiter.rs:203`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/arbiter.rs#L203)) cho phép `Momentum` chạy trong `Trending`, nhưng chính dòng 64 của `momentum_ignition.rs` đã **tự chặn đứng hầu hết mọi cú nổ tiếp diễn xu hướng trong `Trending`**!
2. **Ngay trong chế độ `Breakout`:**
   * `Gatekeeper` chỉ phân loại là `Breakout` khi `squeeze[i] <= breakout_squeeze_threshold` (ví dụ $\le 0.35$).
   * Trong khi đó `momentum_ignition.rs` lại đòi `squeeze[i-1] >= mom_cfg.squeeze_threshold` (ví dụ $\ge 0.50$).
   * Vì `matrix.squeeze_intensity` được tính trên khung 15m (nến 1m được forward-fill từ 15m nên 14/15 cây nến 1m có `squeeze[i] == squeeze[i-1]`!), nên nếu `mom_cfg.squeeze_threshold > cfg.breakout_squeeze_threshold`, điều kiện `squeeze[i] <= 0.35` (của Gatekeeper) và `squeeze[i-1] >= 0.50` (của Momentum) **chỉ có thể đồng thời đúng tại duy nhất 1 phút chuyển giao nến 15m**! Ở 14 phút còn lại trong cây nến 15m, hai điều kiện này tự triệt tiêu nhau $100\%$!

---

## 3. Phân Loại Toàn Bộ 24 Hành Vi Thực Tế Của `MomentumIgnition` (Theo 5 Nhóm Chức Năng)

Đối chiếu 24 hành vi từ [`notes/31`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/unfinished_tasks/05_systemic_stability_and_quant_architecture_flaws/notes/31_momentum_ignition_behavioral_ontology_and_realtime_ev_feasibility.md) với code [`momentum_ignition.rs`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs):

### 🏛️ Nhóm B1: Hành Vi Bối Cảnh Vĩ Mô
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Đánh Giá |
| :--- | :--- | :--- | :--- |
| **MOM-B1.1** | **Tiền đề nén biến động trước khi bung (`Prior Squeeze` cho `Breakout` HOẶC `Active Trend` cho `Trending`):** | ⚠️ **ĐANG XUNG ĐỘT MTF** | Tại [`momentum_ignition.rs:62-66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L62-L66): Đang kiểm tra `matrix.squeeze_intensity[i-1]` (15m) cho mọi trường hợp, gây khóa lệnh trong `Trending` và xung đột 14/15 nến với `Gatekeeper::Breakout`. |
| **MOM-B1.2** | **Đồng thuận hướng xu hướng vĩ mô (`Macro KAMA Slope Guard`):** Cấm Long bứt phá khi KAMA đang dốc xuống và cấm Short khi KAMA đang dốc lên. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`momentum_ignition.rs:120-138`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L120-L138). |

---

### 🎯 Nhóm B2: Hành Vi Kích Hỏa Điểm Vào Có $+EV$ (Entry Triggers)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **MOM-B2.1** | **Cú Nổ Sườn Xung Đầu Tiên Vượt Dải Vi Mô (`Discrete Rising Edge Breakout`):** Nến $i-1$ nằm trong dải `bb_momentum` (`prev_close <= prev_bb_mom_u`) và nến $i$ đóng cửa bứt phá ra ngoài (`close > bb_mom_u`). Cấm nhồi lệnh trễ ở nến thứ 2, 3, 4. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`momentum_ignition.rs:70-74`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L70-L74). |
| **MOM-B2.2** | **Xung Lực Thân Nến Đặc & Đóng Cửa Áp Đảo (`Balance of Power BOP` + `CLV >= min_clv` + `Range >= min_range * ATR`):** Cây nến nổ phải có biên độ thực sự, thân đặc và đóng cửa sát đỉnh/đáy nến. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`momentum_ignition.rs:99-117, 161-166`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L99-L117). |
| **MOM-B2.3** | **Bùng Nổ Khối Lượng & Gia Tốc RSI (`Volume Z-Score > 0` & `RSI Momentum`):** Có dòng tiền thực sự đẩy giá. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`momentum_ignition.rs:94-96, 156-186`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L94-L96). |

---

### 🛑 Nhóm B3: Hành Vi Bẫy Thị Trường & Cấm Chỉ Định (Traps & Hard Vetoes)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **MOM-B3.1** | **Bẫy Đu Đỉnh Nến Phóng Quá Đà (`Over-Extension Exhaustion Trap`):** Cây nến nổ vọt quá xa khỏi dải `bb_momentum` (`dist > atr * max_breakout_extension_atr`), nếu nhảy vào sẽ dính ngay nhịp chốt lời ngắn hạn. | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`momentum_ignition.rs:142-153`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L142-L153). |
| **MOM-B3.2** | **Bẫy Tông Đầu Vào Tường Cản Vĩ Mô (`Macro MTF Headroom R:R Trap`):** Nến vi mô 5m vừa nổ lên nhưng ngay trên đầu là biên trên Bollinger vĩ mô 15m/1h (`bb_upper`) khiến dư địa tới cản vĩ mô nhỏ hơn rủi ro SL (`reward / risk < min_mtf_headroom_rr`). | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`momentum_ignition.rs:201-232`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L201-L232). |
| **MOM-B3.3** | **Bẫy Râu Quét Đột Phá Giả (`Wick Fakeout / Shooting Star Breakout`):** Giá vượt biên trong phiên nhưng bị đập ngược rút râu trước khi đóng nến. | ✅ **ĐÃ CÓ 100%** | Bị chặn bởi `close > bb_mom_u && clv >= min_clv` tại [`momentum_ignition.rs:70, 111`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L70). |

---

### 🛡️ Nhóm B4: Hành Vi Quản Trị Vị Thế & Thoát Lệnh (`RiskManager` + `Proposal`)
| Mã Hành Vi | Mô Tả Hành Vi Thực Tế | Trạng Thái Trong Code | Vị Trí Xử Lý & Giải Thích |
| :--- | :--- | :--- | :--- |
| **MOM-B4.1** | **Cắt Lỗ Tức Thì Khi Xung Lực Xịt (`Impulse Stagnation Exit`):** Sau khi vào lệnh Momentum, nếu quá $N$ nến (mặc định 4 nến) mà giá dậm chân tại chỗ không tạo được đỉnh mới và lãi chưa đạt `stagnation_max_roe` ($+2\%$), đóng lệnh ngay lập tức để thoát bẫy Fakeout trước khi giá quay về cắn full SL! | ✅ **ĐÃ CÓ 100%** | Xử lý rất chuẩn tại [`risk.rs:607-622`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L607-L622). |
| **MOM-B4.2** | **Neo SL Dưới/Trên Cây Nến Bùng Nổ (`low - buffer` / `high + buffer`) & Thả Diều Qua `tsl_atr_loose` + `Tiered Ratchet`:** | ✅ **ĐÃ CÓ 100%** | Xử lý tại [`momentum_ignition.rs:193-199`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L193-L199) và [`risk.rs:480`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk.rs#L480). |

---

## 4. Tổng Kết Kiểm Toán `momentum_ignition.rs` (Phát Hiện Vàng Cho Bản Demo!)

Phát hiện tại **Mục 2** của Note này giải thích trực tiếp vì sao hệ thống của bạn mất đi nguồn lợi nhuận bùng nổ lớn nhất:
* Trong [`momentum_ignition.rs:62-66`](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/momentum_ignition.rs#L62-L66), chốt chặn `if prior_squeeze < min_squeeze { return None; }` đang dùng `matrix.squeeze_intensity[i-1]` (cảm biến 15m forward-fill):
  1. Nó **xung đột trực tiếp** với điều kiện `squeeze <= breakout_squeeze_threshold` của `Gatekeeper::Breakout` trong 14/15 cây nến 1m.
  2. Nó **khóa chết `MomentumIgnition` khi thị trường đang ở `MarketRegime::Trending`** (vì khi đã vào sóng `Trending`, dải 15m đã mở rộng nên `prior_squeeze` luôn thấp, trừ khi ta miễn trừ điều kiện `prior_squeeze` khi xu hướng `kama_slope` đã đạt chuẩn `Trending`!).
* Chỉ cần giải phóng nút thắt chồng chéo giữa `Gatekeeper` và `momentum_ignition.rs:62-66` này, `MomentumIgnition` sẽ lập tức hoạt động đúng bản chất ở cả **`Breakout`** lẫn **`Trending`**!

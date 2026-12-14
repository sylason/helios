# 🔬 Kết Quả Kiểm Chứng `H6..H10`: Bình Nguyên `PA-D1a (SingleEMA + Chop)` & Bài Toán Leverage `20x..50x` / `Forex` / `Nuke`

> **Ngày thực nghiệm:** 2026-12-14  
> **Scripts:**
> - [18_h6_h7_plateau_and_alt_gatekeeper.py](file:///e:/Projects/Automations/trading_backtest/research_py/18_h6_h7_plateau_and_alt_gatekeeper.py) (`H6` Plateau `horizon_mins` + `H7` `SingleEMA` / `SuperTrend` / `15m+1h`)
> - [19_h8_h9_leverage_forex_and_alt_exit.py](file:///e:/Projects/Automations/trading_backtest/research_py/19_h8_h9_leverage_forex_and_alt_exit.py) (`H8` `20x..50x` & `Forex 500x` & `Nuke`, `H9` `RP_max(1R, 1.5*ATR)`, `H10` `Donchian Exit`)
> - [20_verify_pad1a_universal.py](file:///e:/Projects/Automations/trading_backtest/research_py/20_verify_pad1a_universal.py) (Kiểm chứng độ rộng bình nguyên `PA-D1a`)

---

## 1. Bước Đột Phá `PA-D1a`: `SingleEMA(macro_tf) + Choppiness(macro_tf)` (H7 + Script 20)

Loại bỏ tầng `anchor_tf` dư thừa (`step_up_anchor_tf`), dùng đúng **1 cặp EMA (`ema_fast, ema_slow`) chỉ hướng** + **`Choppiness(14)` lọc đi ngang** trên cùng `macro_timeframe`:

| Cấu hình (`RP_max(1R, 1.5A)`, `T2-B arm=1.8, tr=0.55`) | `ETH_35D_OOS` | `6/6` | `avg Ret` | `avg PF` | `max DD` | `ETH_365D` |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `PA-B`: `DualEMA(30m+2h) + Chop <= 52` (`0L/21S`) | `+32.9% DD4.4%` | `6/6` | `+20.8%` | `1.69` | `10.0%` | `+39.1%` |
| **`PA-D1a`: `SingleEMA(30m) + Chop <= 50`** | `+44.6% DD4.0%` | **`6/6`** | **`+24.0%`** | `1.59` | **`12.6%`** | `+55.1%` |
| **`PA-D1a`: `SingleEMA(30m) + Chop <= 52` (`7L/21S`)** | **`+41.2% DD4.0%`** | **`6/6`** | **`+27.1%`** | **`1.64`** | **`15.2%`** | **`+55.5%`** |
| **`PA-D1a`: `SingleEMA(30m) + Chop <= 54`** | **`+43.9% DD5.4%`** | **`6/6`** | **`+26.4%`** | `1.60` | **`16.4%`** | **`+44.0%`** |
| **`PA-D1a`: `SingleEMA(30m) + Chop <= 56`** | `+46.5% DD6.7%` | **`6/6`** | **`+19.2%`** | `1.43` | `26.1%` | `+17.7%` |
| `PA-D1a`: `SingleEMA(30m) + Chop <= 54, arm=2.0` | `+40.7% DD5.4%` | **`6/6`** | `+22.6%` | `1.54` | `22.8%` | `+32.3%` |
| `PA-D1a`: `SingleEMA(30m) + Chop <= 54, NoVolZ` | `+43.9% DD5.4%` | **`6/6`** | **`+26.9%`** | **`1.65`** | `16.4%` | `+48.0%` |
| `PA-D2a`: `SuperTrend(30m) + Chop <= 52` | `+20.6% DD4.6%` | `6/6` | `+8.0%` | `1.18` | `33.1%` | `+7.5%` |
| `PA-E`: `Donchian Exit (N=20 bars 30m)` | `+19.0% DD4.0%` | `5/6` | `+11.8%` | - | `20.6%` | `+35.2%` |

- **Bình nguyên cực rộng:** Trên `SingleEMA(30m) + 30m(10)`, `Chop <= 50..56` giữ **100% `6/6` dương**, `arm_r = 1.8..2.0` giữ **`6/6` dương**, và mở lại được **`7–8` lệnh `LONG`** ngay trong `ETH_35D_OOS` (trước đây là `0`).
- **Điểm đánh đổi thực tế (`H6`):** `10m` dù tăng `period` lên `18..36` chỉ đạt `2/6..4/6` (tối đa `+1.4%`); `15m(20)` trên nền `30m` đạt `4/6` (`ETH_365 -11%..-20%`) vì lệch nhịp với `30m`. Bình nguyên mạnh nhất nằm ở `micro_tf ∈ [15m, 30m]` và `horizon_mins ∈ [240..360]`.

---

## 2. Chứng Minh Bài Toán `20x..50x Normal` vs `Nuke` vs `Forex Cross-Margin` (`H8`)

Dựa trên đẳng thức gốc:
$$\text{Loss\_Ratio} = m \cdot L \cdot (s + f)$$
(với $m$: tỷ lệ margin, $L$: đòn bẩy sàn, $s$: khoảng cách SL theo %, $f = 0.10\%$ ma sát).

| Chế độ Size & SL | `OOS35` | `6/6` | `avg Ret` | `maxDD` | `MaxLoss / 1 Lệnh` | `EffLev` | Kết luận |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| **`M1` Fix 10% Margin + Siết `SL <= 0.65% @20x`** | `2t (v32)` `+16.5%` | `3/6` | `+4.5%` | `7.3%` | `-1.5%` | `2.0x` | Cắt mất 94% cơ hội vào lệnh |
| **`M1` Fix 10% Margin + Siết `SL <= 0.40% @30x`** | `0t (v35)` `+0.0%` | `1/6` | `-0.5%` | `7.0%` | `-1.4%` | `3.0x` | Gần như tê liệt hoàn toàn |
| **`M1` Fix 10% Margin + Siết `SL <= 0.20% @50x`** | `0t (v35)` `+0.0%` | **`0/6`** | **`+0.0%`** | `0.0%` | `0.0%` | `0.0x` | **Tê liệt 100% — bất khả thi!** |
| **`M2` Fix 10% Margin + `SL 3.0%` @20x** | `+44.4%` | `6/6` | `+32.9%` | `33.5%` | `-6.0%` | `2.0x` | Lỗ 1 lệnh tới 6% ví |
| **`M2` Fix 10% Margin + `SL 3.0%` @50x** | `+114.1%` | `5/6` | `+57.8%` | **`72.0%`** | **`-15.1%`** | `5.0x` | **1 lệnh mất 15%, `ETH_365 -19.5%`, cháy ví Forex 500x!** |
| **`M3` `RP max(1R, 1.5*ATR)` [Risk 1.5%] @20x** | `+32.2%` | **`6/6`** | **`+19.5%`** | **`13.4%`** | **`-1.5%`** | `2.0x` | Khóa lỗ chặt `<= 1.5%` ví |
| **`M3` `RP max(1R, 1.5*ATR)` [Risk 1.5%] @50x** | `+38.1%` | **`6/6`** | **`+20.9%`** | **`13.4%`** | **`-1.5%`** | `4.3x` | **Bất biến từ 20x -> 50x!** |
| **`M3` `RP max(1R, 1.5*ATR)` [`Forex 500x`]** | `+38.1%` | **`6/6`** | **`+20.9%`** | **`13.4%`** | **`-1.5%`** | `4.3x` | **An toàn tuyệt đối trên Cross-Margin (`Wipe = 0`)!** |
| **`M5` `NUKE` Fix `0.8%` Margin `@500x`** | `+91.4%` | **`6/6`** | `+52.2%` | `61.3%` | `-12.1%` | `4.0x` | Khả thi cho chế độ Nuke chuyên biệt |

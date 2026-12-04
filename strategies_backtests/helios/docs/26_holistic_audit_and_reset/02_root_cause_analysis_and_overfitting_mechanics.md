# 🧠 02. Phân Tích 6 Nguyên Nhân Gốc Rễ & Cơ Chế Cỗ Máy Overfitting

Tài liệu này truy vết thẳng vào mã nguồn hiện hành (commit `d1f2c724`) để chứng minh **tại sao việc tiếp tục vá từng scanner ở Vòng 6 là vô nghĩa về mặt toán học**.

---

## 1. Lời Nguyền 68 Chiều DNA & 81 Chốt Chặn Cứng (`Patchwork Spiral`)

Qua 5 vòng vá lỗi liên tiếp, `helios` đã tích tụ độ phức tạp vượt xa khả năng nhận diện tín hiệu của dữ liệu lịch sử:

- **Số chiều tự do (Degrees of Freedom):** `68` gene DNA ([dna.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/config/dna.rs)).
- **Mạng lưới 81 cổng `return None;` trong 5 Scanner:**
  - `range_osc.rs`: **`21`** chốt chặn cứng.
  - `reversal.rs`: **`17`** chốt chặn cứng.
  - `trend_pb.rs`: **`17`** chốt chặn cứng.
  - `momentum_ignition.rs`: **`14`** chốt chặn cứng.
  - `absorption.rs`: **`12`** chốt chặn cứng.
- **Trùng lặp cảm biến (Sensor Bloat):** Tính song song nhiều bản sao gần giống nhau như `kama_trend` vs `kama_reversal`, `price_z_trend` vs `price_z_reversal`, `bbands` vs `bbands_momentum`, `atr_sl` vs `atr_signal` ([sensors/mod.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/sensors/mod.rs)).

**Bằng chứng toán học:**
- Một chiến lược định lượng muốn tổng quát hóa được trên dữ liệu ngoài mẫu (OOS) cần tối thiểu **`15–30` giao dịch độc lập trên mỗi tham số tự do**.
- Với `68` gene DNA, hệ thống cần ít nhất **`1,020–2,040` giao dịch** trong tập In-Sample để tránh học vẹt.
- Thực tế ở Round 5, tập In-Sample 37 ngày chỉ sinh ra **`15–100` giao dịch**, tức tỷ lệ chỉ đạt **`0.22–1.5` lệnh/gene** — thấp hơn chuẩn an toàn từ **10 đến 100 lần**.

---

## 2. Cỗ Máy Overfitting 3 Bánh Răng (`prospector_runner.rs` + `ga_worker.rs`)

Ngay cả khi logic scanner hoàn hảo, bộ tối ưu hóa hiện tại vẫn sẽ ép DNA đi vào cực trị địa phương do 3 bánh răng ăn khớp chặt với nhau:

### Bánh răng 1: Điểm OOS WFE bỏ quên số lượng lệnh (`N`)
Tại [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L761-L768):
```rust
// Công thức hiện tại:
val_ret / (val_dd.abs() + smooth)
```
- Công thức **không có trọng số $\sqrt{N}$** và không có ngưỡng tối thiểu số lệnh OOS (`val_trades >= 5`).
- Hệ quả trực tiếp ở Round 5: Một DNA chỉ vào **đúng 1 lệnh thắng** trong 3 ngày Validation (`DD = 0%`) đạt điểm cao ngất ngưởng và đánh bại các DNA ổn định hơn. **`12/24` (`50%`) chu kỳ SOLID PASS ở R5 chỉ có đúng 1 lệnh OOS.**

### Bánh răng 2: Ngưỡng tần suất In-Sample quá thấp cho 68 chiều
Tại [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs#L813-L825) và [helios_optimizer_config.json](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/helios_optimizer_config.json#L15):
- `min_daily_frequency = 0.40` chỉ yêu cầu **`14.8` lệnh / 37 ngày**.
- GA dễ dàng dùng 68 nút vặn để "khắc" ra đúng 15–24 điểm vào lệnh đẹp nhất lịch sử $\rightarrow$ đẩy In-Sample Return lên **`+45.45%` trung bình (đỉnh `+101.68%`, WR `87.5%`)**, trong khi ngoài thực tế OOS lỗ **`-4.59%` (WR `25.0%`)**.

### Bánh răng 3: Trùng lặp dữ liệu `99.55%` + Smart Seeding + Đột biến 1-gene
- Cửa sổ dữ liệu `40` ngày (`960` giờ) nhưng Re-Opt chạy mỗi **`4` giờ** $\rightarrow$ hai chu kỳ liên tiếp trùng nhau **`956 / 960 = 99.58%`** dữ liệu (trên phần In-Sample trùng **`99.55%`**).
- Smart Seeding bơm Champion cũ vào thế hệ 0 (`1 / 80 = 1.25%`, mặc dù banner log vẫn in nhầm `0.5%`).
- Tại [ga_worker.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/optimizer/ga_worker.rs#L133-L154), `AdaptiveDynamicMutator` khi `stale == 0` chỉ đột biến **1 gene duy nhất**.
- **Hệ quả tổng hợp:** 29 lần Re-Opt không phải 29 lần thích nghi mới, mà biến thành **~200 thế hệ leo đồi cục bộ liên tục** trên cùng một đoạn dữ liệu quá khứ, khóa chặt hệ thống vào vùng quá khớp.

---

## 3. Ma Sát Khung `1m` Phá Hủy 1R & Sàn TSL Bóp Nghẹt Thở

Ở khung thời gian `1m` trên Binance Futures (phí Taker `0.04%` x 2 + trượt giá $\approx 0.10\%$ khứ hồi):

| Lệnh R5 | Khoảng SL (`1R` theo % giá) | Tỷ lệ Phí/Ma sát (`0.10%`) ăn mất trên `1R` | Hệ quả Toán học |
| :--- | :---: | :---: | :--- |
| `#001` (`TREND_PB`) | `0.19%` | **`52.6%` của 1R** | Thắng 1R chỉ cầm về `0.47R`, thua 1R mất `1.53R`. |
| `#008` (`RANGE_OSC`) | `0.22%` | **`45.5%` của 1R** | Yêu cầu Winrate > `68%` mới hòa vốn ở R:R = 1:1. |
| `#006` (`RANGE_OSC`) | `0.31%` | **`32.3%` của 1R** | Mòn dần lợi thế kỳ vọng ($EV$). |
| `#003` (`RANGE_OSC`) | `0.33%` | **`30.3%` của 1R** | Rất khó thắng dài hạn. |
| `#002` (`RANGE_OSC`) | `0.44%` | **`22.7%` của 1R** | Vẫn vượt xa mức chịu đựng lành mạnh (`< 10%`). |

- Tổng phí giao dịch trong R5 (`~\$0.76`) chiếm tới **`27.6%`** tổng số tiền thua lỗ.
- **Lỗ hổng TSL ở [trailing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk/trailing.rs#L114):** Công thức sàn `2.0 * net_be_dist = 0.20%` giá buộc lệnh `#002` (vừa chạm đỉnh `+0.395%`) phải kéo SL sát lên khóa `49.2%` đỉnh, chỉ để lại khoảng thở `0.10%` — nhỏ hơn 1 cây nến 1m nên bị đá ra ngay lập tức (`+\$0.10`).

---

## 4. Mất `$Risk Parity` & Cấu Hình Chết `RISK_PER_TRADE_PCT`

- Trong [walk_forward_smart_seed.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs#L58), người dùng cấu hình tường minh `RISK_PER_TRADE_PCT = 1.50%` (tức mỗi lệnh chỉ được phép rủi ro tối đa `\$0.90` trên vốn `\$60`).
- Tuy nhiên tại [sizing.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/risk/sizing.rs#L48-L49), bộ tính khối lượng bỏ qua thông số này và đánh cố định `10%` margin (`\$6` margin $\times 20\text{x} = \$120$ notional).
- **Hậu quả:**
  - Lệnh SL chặt (`#001`, `-0.19%`) chỉ rủi ro `\$0.32`.
  - Lệnh SL rộng (`#007`, `-0.65%`) rủi ro `\$0.85` (gấp **2.7 lần** `#001`).
  - Lệnh `#009` (`-0.85%`) rủi ro tới `~\$1.05` (vượt cả trần `1.50%` vốn).
  - Các lệnh bắt dao rơi SL rộng luôn đè bẹp tiền thắng của các lệnh chuẩn mực SL chặt.

---

## 5. Hiệu Chuẩn Confidence Ngược Pha Ở `ReversalScanner`

Tại [reversal.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/scanners/reversal.rs#L228-L235):
- Hàm tính điểm thưởng dùng `sat_unbounded(|price_z|)` — giá càng rơi sâu (`-5.08σ` ở `#005`, `-5.20σ` ở `#007`) thì điểm Confidence càng tiệm cận **`1.000`** (`0.902` và `0.979`).
- Cả hai cú rơi này xảy ra khi thị trường đang hỗn loạn (`Chaos = 0.418` và `0.571`), tức là **bắt dao rơi giữa cơn xả thanh khoản**, không phải vùng cạn kiệt có kiểm soát.
- Thực nghiệm R5 chứng minh thang Confidence đang phản tác dụng: **Top 4 lệnh tự tin nhất đều chạm `HARD_SL` (`4/4` thua, tổng `-\$2.78`)**.

---

## 6. Siết Gatekeeper Quá Tay Giết Chết `TRENDING` & 2/5 Scanner

- Sự cộng hưởng giữa:
  1. Sàn Random Walk `11B` (`ER >= 1 / sqrt(adx_period)`),
  2. Điều kiện hội tụ kép `ER && max(ADX, impulse)` trong [gatekeeper.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/strategy/core_v3/gatekeeper.rs),
  3. GA đẩy các ngưỡng lên cao (`ER >= 0.45`, `ADX >= 30`) để ép IS lên đẹp,
- Đã khiến trạng thái `TRENDING` chỉ còn xuất hiện **`1 / 119` nhịp (`0.8%`)** trong suốt 5 ngày chạy ETHUSDT (`RANGE_BOUND` chiếm `94.1%`).
- Hệ quả trực tiếp:
  - `TREND_PB` chỉ được phép nhìn thị trường đúng **`45 / 6,421` nến (`0.7%`)**.
  - `ABSORPTION` (từng ăn `4/4` lệnh `+\$4.33` ở R3) và `MOMENTUM_IGN` đều bị bóp xuống tròn **`0` lệnh**.
  - Toàn bộ tầng `Arbiter` (`arbiter.rs`) mất đối thủ cạnh tranh $\rightarrow$ **`0` Veto, `0` Conflict, `9/9` lệnh là `Sole approved proposal`**.

# TECHNICAL SPECIFICATION — TIỂU CHẶNG 4B-1: NÂNG CẤP PHÂN LOẠI `MacroRegime` (CÁCH 4B+)

- **Phạm vi:** `strategies_backtests/helios` (`src/config/gatekeeper.rs`, `src/config/mod.rs`, `src/gatekeeper/regime.rs`, `tests/gatekeeper/test_chaos_hysteresis.rs`, `tests/integration/test_strategy_lifecycle.rs`).
- **Trạng thái kiểm định:** Đạt `16/16 /helios-audit PASS`.
- **Thay đổi DNA:** `HeliosConfigV3::DNA_WIDTH` tăng từ `69 -> 71` (`+2` gen trực giao của `MacroRegimeConfig`).

---

## 1. Động Cơ & Thiết Kế Cốt Lõi (Cách 4B+)
- **Giữ vững đồng thuận kép `&&` của Chặng 1** (không quay lại lỗi `OR` cũ):
  $$\text{trend\_power} = \max\big(\text{ADX},\ |\text{directional\_force}| \times 100.0\big)$$
  $$\text{MarketRegime::Trending} \iff (\text{ER} \ge \text{min\_trending\_er}) \ \land\ (\text{trend\_power} \ge \text{min\_trending\_adx})$$
- **Ý nghĩa vật lý:**
  - `ADX` (2 lớp smoothing) bảo toàn trạng thái `Trending` trong suốt các nhịp hồi ngắn (Pullback) cho `TrendPullback`.
  - `|directional_force| * 100.0 = |DI+ - DI-|` (1 lớp smoothing, không bị bẫy chia mẫu số nhỏ như `DX`) bật ngay `Trending` tại nến 1–2 của cú sập/bơm mạnh (bài toán Autopsy ETH `-6%/1h`).
  - Trong cú xả rút râu hình chữ V hoặc Chop Zone sau sóng, `ER` tụt xuống dưới `min_trending_er` $\Rightarrow$ giữ `RangeBound` cho `ClimaxReversal` / `RangeOscillator` / `AbsorptionScout`.

## 2. Dải DNA Chuẩn Universal (`MacroRegimeConfig`)
- `min_trending_er`: `min = 0.15, max = 0.65, step = 0.05` (11 nấc chia hết, `Default = 0.35`) — phủ từ trend bò chậm (`SPY`/`EURUSD`, `adx.period = 36`) tới siêu sóng chọn lọc (`Altcoin`/`Memecoin`, `adx.period = 8`).
- `min_trending_adx`: `min = 15.0, max = 45.0, step = 2.5` (13 nấc chia hết, `Default = 25.0`) — sàn vật lý `15.0` tới sóng nóng `45.0`.

## 3. Khóa Kín Edge Cases (`gatekeeper/regime.rs`)
- Mảng `efficiency_ratio`, `adx`, hoặc `squeeze_intensity` bị `None` (thiếu độ dài), `!is_finite()`, hoặc `< 0.0` $\Rightarrow$ trả `MarketRegime::DataAnomaly`.
- Đọc `opt_force` ưu tiên từ `matrix.directional_force`, kế tiếp từ `sensors.pdi/mdi` (lệch độ dài hoặc `NaN`/`±Inf` $\Rightarrow$ `DataAnomaly`); chỉ fallback `0.0` khi cả 3 mảng `directional_force`/`pdi`/`mdi` đều rỗng hoàn toàn trong mock test tối giản.
- Sanitize config bẩn: `min_er = cfg.min_trending_er.clamp(0.0, 1.0)` (fallback `0.35` nếu `!is_finite()`); `min_adx = cfg.min_trending_adx.clamp(0.0, 100.0)` (fallback `25.0` nếu `!is_finite()`).

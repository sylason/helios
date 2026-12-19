# Sổ Theo Dõi Lỗi Nghiên Cứu & Kiến Trúc (Research Error Ledger — Helios V3)

> **Quy tắc giám sát:**
> - Mỗi ý lỗi cụ thể có hộp kiểm `[ ]` (chưa sửa trong nguồn đích) / `[~]` (đã chứng minh hướng sửa trong Python Lab, chưa đưa vào Rust) / `[x]` (đã hoàn tất sửa & xác minh).
> - Phân biệt rõ lỗi nằm trong **Code Rust hiện tại** hay **Python Research Lab (`research_py/`)** để tuyệt đối không nhầm lẫn hiện trạng.
> - Đồng bộ tiến độ thử nghiệm từng giai đoạn với [TODO.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/TODO.md).

---

## 1. Lỗi Kiến Trúc & Ranh Giới Toàn Hệ Thống (`ERR-ARCH`)

- [x] **`ERR-ARCH-01` — Xung đột vai trò `MomentumIgnition` giữa `Arbiter` và `MomentumIgnitionScanner`** *(Đã chốt & đưa vào Rust qua `PA 1`: MomentumIgnition chạy đa pha `Trending + RangeBound`)*
  - **Vị trí:** [eligibility.rs L23–28](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L23-L28) vs [momentum_ignition.rs L64–77](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L64-L77).
  - **Bản chất lỗi:** `Arbiter` liệt kê `MomentumIgnition` được phép chạy ở cả `Trending` và `RangeBound`, nhưng `MomentumIgnition` tự chặn `g.regime == MarketRegime::Trending` ở Cổng 1.
  - **Hướng chốt (`PA 1`, 2026-12-17):** Giữ 1 `MomentumIgnition` duy nhất làm **Squeeze-Exit / Transition Breakout** (nổ thoát nền nén tại `RangeBound` + đầu sóng `Trending` chưa giãn xa EMA vĩ mô).

---

## 2. Lỗi Tầng Gatekeeper (`ERR-GK` — Trọng tâm đang kiểm toán)

### 2.1. Sai lệch & Thiếu hụt Phân Loại Regime
- [x] **`ERR-GK-01` — Mù hoàn toàn trạng thái `RangeBound` trong code Rust** *(Đã bật `RangeBound` trong `G1_ER_Slope` & `suite_quick.json`/`suite_full.json`; xác nhận đạt `11.1%–43.6%` trong log `232044`)*

- [x] **`ERR-GK-02` — Đóng băng chỉ báo Gatekeeper `2h–4h` theo nến đóng MTF (`add_indicator_mtf_typed`)** *(Đã chuyển sang 1 dòng trượt liên tục trên `Base` tại `sensors/mod.rs`; và sửa thêm lỗi `H1`: `trend_atr` dùng `rolling_macro_atr_gap_clamped` trong `ferro_trade`)*

- [~] **`ERR-GK-03` — Dán nhầm nhãn thị trường & `ERR-GK-08` — Lệch tầm nhìn `er_window (1*macro_tf)` vs `EMA chậm (12..72h)` gây Mã Vạch & Ngược Pha (`232044`)**
  - **Vị trí:** [sensors/mod.rs L114–207](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L114-L207), [gatekeeper/regime.rs L96–103](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs#L96-L103).
  - **Bản chất lỗi phát hiện từ log & chart `232044`:**
    - Dù đã bỏ `Choppiness` đóng băng và sửa `trend_atr` (`H1`), Gatekeeper mới (`G1_ER_Slope`) vẫn dùng cặp `EMA_fast - EMA_slow` (`ema_slow = 20..70h`, trễ pha `12–36h`) ghép với `ContER_FIR` chỉ dài `1 * macro_tf` (`30m..6h`, quá ngắn) bằng điều kiện cứng `same_sign = (er * slope_norm) > 0.0`.
    - **Hậu quả thực tế trên OOS 13 ngày (`232044`):**
      1. Lật pha **"Mã Vạch"** liên tục: `ETH 246` lần (trung vị Bull `23.5m`), `ADA 459` lần (Bull `13.0m`, Range `12.0m`), `WIF 596` lần (Range `10.0m`).
      2. **`NEUTRAL` nuốt `52.8%–68.9%`** (biến `NEUTRAL` thành "thùng rác" chặn `70.6%–77.2%` cơ hội ở `NoDirectionOrNeutral`), bỏ lỡ sóng tăng ETH `12-05..12-07` (`+18.9%`) và `12-16..12-17`.
      3. **Báo ngược pha trên `WIFUSDT`:** Tô **Đỏ `BEAR`** suốt nhịp tăng `+25%` (`12-05..12-06`) -> chết `#001/#002 SHORT`; sau đỉnh mới chuyển **Xanh `BULL`** lúc giá rơi (`12-06..12-07`) -> chết `#003..#005 LONG`.

- [ ] **`ERR-GK-04` — Phân chia 3 vùng `Trending / RangeBound / Neutral` chưa sắc nét (Thiếu cấu trúc hộp vs chữ V & còn phụ thuộc ngưỡng cứng)**
  - **Vị trí:** [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs).
  - **Bản chất lỗi:** Cần tách bạch `RangeBound` (dao động cân bằng trong biên hộp thật) khỏi các cú giật chữ V / vùng chuyển pha `Neutral`, và đảm bảo `Neutral` chỉ giữ ~15%–30% thị trường.

### 2.2. Over-Engineer / Code Rác & Bug Phòng Thủ Trong Gatekeeper
- [ ] **`ERR-GK-05` — Xác code `regime.rs` (217 dòng) & `shock.rs` (129 dòng, còn `.sqrt()`) không còn nối luồng chính**
  - **Vị trí:** [gatekeeper/regime.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/regime.rs), [gatekeeper/shock.rs L33](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/shock.rs#L33).
  - **Bản chất lỗi:** `evaluate_bar` không gọi `regime.rs`; `shock.rs` đang tắt (`#[dna(skip)]`) nhưng vẫn giữ logic `atr_tf_scale = (...).sqrt()` và `3` gen `ER/LinReg/Hysteresis` bị `#[dna(skip)]` để treo trong struct. Cần dọn gọn khi tái thiết xong Tầng A.

- [ ] **`ERR-GK-06` — `MicroChaos` nhấp nháy chớp tắt `1–3 phút` trên `base_tf` (`1m`)**
  - **Vị trí:** [sensors/mod.rs L145–149](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L145-L149), [matrix/regime.rs L121–137](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/regime.rs#L121-L137), [gatekeeper/chaos.rs](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/chaos.rs).
  - **Bản chất lỗi:** `micro_chaos_atr_short` (`5–19` phút trên `1m`) rất nhạy với 1–2 nến râu ngắn -> trong log `20261214_173416` (`ETH` 34 lần, `ADA` 29 lần) `ChaosWhipsaw` bật `1–3 phút` rồi tắt lặp lại liên tục, không tương xứng làm cầu dao vĩ mô. Cần kiểm chứng lại bằng Ablation xem giữ ngưỡng/khung nào thực sự chống bão thật hay bỏ bớt sự nhạy thái quá.

- [~] **`ERR-GK-07` — `RollingHorizon` cũ gây răng cưa 60 phút & `ContADX` (Python Lab `exp_09`) bị trễ kép 56–100h**
  - **Vị trí:** [ferro_trade/src/backtest/rolling_horizon.rs](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/backtest/rolling_horizon.rs) (răng cưa 60m nếu dùng lại) & [exp_09 L87–96](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_09_phase_invariant_gatekeeper_mom_lab.py#L87-L96) (`ContADX` dùng `alpha = 1/(14*w)` **2 lần nối tiếp**).
  - **Bằng chứng `EXP 11A`, `EXP 11A-Fix`, `EXP 11A-Fix2` & `EXP 11B`:** `G1_ER_Slope` thắng áp đảo `GK_Rust_Old` (`B0 -> B1`: Crypto Plateau `57.0% -> 68.8%`, FX `18.7% -> 30.9%`, `PairedWinRate = 55.4% Cr / 62.2% FX`, Blind WF `+9.6R -> +34.4R`). Ngược lại `B4_G1VBrk_MomPA1` (`V-Break`) gãy với `PairedWinRate = 9.0% Cr / 4.0% FX` -> **Chốt giữ `G1_ER_Slope` thuần cho Plan 1**.

---

## 3. Lỗi Tầng Scanner `MomentumIgnition` (`ERR-MOM`)

- [x] **`ERR-MOM-01`, `ERR-MOM-02`, `ERR-MOM-03` — Đã đưa `MomentumIgnition PA 1` vào Rust** *(True Squeeze Release, `CLV_mom`, `max_ext_atr`, `max_adverse_slope`, `ResVol +15%`; ghi chú: vẫn chờ Tầng A sạch để đánh giá lại chất lượng entry trên WIF/ADA)*

---

## 4. Lỗi Tầng Risk, Optimizer, Trực Quan & Quy Trình Lab (`ERR-RISK`, `ERR-OPT`, `ERR-VIS`, `ERR-LAB`)

- [x] **`ERR-RISK-01`, `ERR-RISK-02` (Đợt 1) — Đã triển khai `Split atr_sl.timeframe` + `T2-B NoZombie` + `Obj1_RustUniversal` thuần trong Rust** *(Chứng minh `tsl_loss_count = 0` qua cả 2 lần chạy `201327` & `232044`)*

- [ ] **`ERR-RISK-03` — `StormFloorExceedsCeiling` ở 20x & Mất cân đối `HardSL` trên mid/low-cap (`201327` & `232044`)** *(Tạm hoãn sửa cho tới khi Tầng A sạch theo Ceteris Paribus)*
  - **Vị trí:** [initial_sl.rs L146–151](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/initial_sl.rs#L146-L151), [trailing.rs L277–288](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/trailing.rs#L277-L288).
  - **Bằng chứng log:** `ADA 201327` bị `6` lần `RISK-VETO` (`SL_Floor 3.86–4.54% > SL_Ceiling 3.315%`); `WIF 232044` bị `2` lần `RISK-VETO` (`SL_Floor 5.73–5.96% > 3.315%` gồm tín hiệu `Conf 0.971`). Trên `WIF 232044`, `HARD_SL` trung bình mất `-$0.82` trong khi `TSL_WIN` ăn `+$0.51` (nhiều lệnh đạt `MFE +28%..+48%` nhưng chưa chạm `arm_atr` rồi quay đầu chết `HARD_SL`).

- [ ] **`ERR-OPT-01` — DNA bị kẹt chu kỳ qua 11–18 Re-Opt liên tiếp (`Stuck / Frozen DNA` & thiếu mô phỏng trượt giá thanh khoản)**
  - **Vị trí:** [prospector_runner.rs](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/optimizer/prospector_runner.rs), [walk_forward_smart_seed.rs L1254–1256](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/walk_forward_smart_seed.rs#L1254-L1256).
  - **Bằng chứng log:** Trong `232044`, `ADA` kẹt DNA `#006..#014`, `WIF` kẹt DNA `#011..#021` (5.5 ngày), `ETH` kẹt `#002..#014` (`ema_slow = 63h`), làm bot không xoay kịp khi sóng đổi chiều.

- [ ] **`ERR-VIS-01` — `report_oos.html` tô `"transparent"` cho `NEUTRAL` gây vùng đen trống khó phân tích**
  - **Vị trí:** [visual_report.rs L385](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/src/telemetry/visual_report.rs#L385).
  - **Hướng sửa:** Tô xám nhạt rõ rệt cho `NEUTRAL` và thống kê `% NEUTRAL` ngay trên header legend của HTML (cùng tổng hợp nến dễ đọc hơn).

- [x] **`ERR-LAB-01` — `EXP 10` bị Confounding 4 biến cùng lúc; đã chuẩn hóa `MaximinLHS`, `Paired Win-Rate`, `Marginal Slice` & đồ thị Purity mới**
  - **Vị trí:** [dna_lab.py](file:///e:/Projects/Automations/trading_backtest/research_py/core/dna_lab.py), [visual_report.py](file:///e:/Projects/Automations/trading_backtest/research_py/core/visual_report.py).
  - **Trạng thái:** Đã nâng cấp và chạy kiểm chứng sạch qua `EXP 11A-Fix` (`exit code 0`).

---

## 5. Lỗi Tầng Arbiter & Matrix Phát Hiện Khi Kiểm Toán Mở Rộng (`ERR-ARB`, `ERR-MAT`)

- [ ] **`ERR-ARB-01` — `Arbiter` so sánh `raw_score` thô giữa các Scanner không chuẩn hóa (`Apples-to-Oranges Bias`)**
  - **Vị trí:** [arbiter/confidence.rs L9–20](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L9-L20), [arbiter/auction.rs L35–68](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/auction.rs#L35-L68).
  - **Bản chất lỗi:** `Two-Stage Auction` (Long vs Short đối đầu, ngang cơ thì `Cash is King`) là đúng bản chất, nhưng `compute_calibrated_confidence` trả thẳng `raw_score` chưa hiệu chỉnh vượt ngưỡng `(raw - s_min) / (1 - s_min)` và chưa có trọng số ưu tiên theo playbook -> khi bật nhiều scanner cùng lúc, scanner nào có công thức hào phóng (`0.85–0.95`) sẽ luôn đè bẹp scanner khắt khe (`0.55–0.65`) bất kể chất lượng thực tế. *(Sẽ xử lý ở Giai đoạn ghép đa Scanner sau khi xong `Gatekeeper + Momentum + Risk`.)*

- [x] **`ERR-MAT-01` — Đã bỏ fallback `* 50.0` và nối `trend_slope` + `trend_atr` (Rolling `macro_tf`) vào `MarketMatrixV3`** *(Đã sửa qua Plan 1 + bản vá H1)*

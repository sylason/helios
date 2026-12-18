# Sổ Theo Dõi Lỗi Nghiên Cứu & Kiến Trúc (Research Error Ledger — Helios V3)

> **Quy tắc giám sát:**
> - Mỗi ý lỗi cụ thể có hộp kiểm `[ ]` (chưa sửa trong nguồn đích) / `[~]` (đã chứng minh hướng sửa trong Python Lab, chưa đưa vào Rust) / `[x]` (đã hoàn tất sửa & xác minh).
> - Phân biệt rõ lỗi nằm trong **Code Rust hiện tại** hay **Python Research Lab (`research_py/`)** để tuyệt đối không nhầm lẫn hiện trạng.
> - Đồng bộ tiến độ thử nghiệm từng giai đoạn với [TODO.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/research/TODO.md).

---

## 1. Lỗi Kiến Trúc & Ranh Giới Toàn Hệ Thống (`ERR-ARCH`)

- [~] **`ERR-ARCH-01` — Xung đột vai trò `MomentumIgnition` giữa `Arbiter` và `MomentumIgnitionScanner`** *(Đã chốt định hướng `PA 1`; chờ kiểm chứng xong toàn chuỗi trước khi sửa Rust)*
  - **Vị trí:** [eligibility.rs L23–28](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/eligibility.rs#L23-L28) vs [momentum_ignition.rs L64–77](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L64-L77).
  - **Bản chất lỗi:** `Arbiter` liệt kê `MomentumIgnition` được phép chạy ở cả `Trending` và `RangeBound`, nhưng `MomentumIgnition` tự chặn `g.regime == MarketRegime::Trending` ở Cổng 1.
  - **Hướng chốt (`PA 1`, 2026-12-17):** Giữ 1 `MomentumIgnition` duy nhất làm **Squeeze-Exit / Transition Breakout** (nổ thoát nền nén tại `RangeBound` + đầu sóng `Trending` chưa giãn xa EMA vĩ mô).

---

## 2. Lỗi Tầng Gatekeeper (`ERR-GK` — Trọng tâm đang kiểm toán)

### 2.1. Sai lệch & Thiếu hụt Phân Loại Regime
- [ ] **`ERR-GK-01` — Mù hoàn toàn trạng thái `RangeBound` trong code Rust**
  - **Vị trí:** [gatekeeper/mod.rs L269–285](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L269-L285), [walk_forward_smart_seed.rs / trades.log L6](file:///e:/Projects/Automations/trading_backtest/trading_bot/bot_engine/examples/logs/run_walk_forward_smart_seed_20261214_173416/futures/ETHUSDT/trades.log#L6).
  - **Bản chất lỗi:** `evaluate_bar` chỉ trả về `Trending` hoặc `Neutral` (`RangeBound = 0.0%`). Không bật và không nhận diện được `RangeBound` khiến không thể phân tích hay kiểm chứng đúng các pha đi ngang.

- [ ] **`ERR-GK-02` — Đóng băng chỉ báo Gatekeeper `2h–4h` theo nến đóng MTF (`add_indicator_mtf_typed`)**
  - **Vị trí:** [sensors/mod.rs L113–116](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L113-L116), [ferro_trade/src/indicators/factory/bulk.rs L185–424](file:///e:/Projects/Automations/trading_backtest/ferro_trade/src/indicators/factory/bulk.rs#L185-L424).
  - **Bản chất lỗi:** `ema_fast_macro`, `ema_slow_macro`, `chop_macro` dùng `ctx.ema` / `ctx.choppiness` cập nhật bậc thang rời rạc mỗi `2h–4h` (thấy rõ ở đường cam vuông góc trên 4 PNG `EXP 11A` và `Dir_Force +0.32` bất động 4 tiếng trong `ETHUSDT/trades.log`). Khi giá đảo chiều hoặc đi ngang giữa chừng, Gatekeeper mù suốt nhiều giờ.

- [ ] **`ERR-GK-03` — Dán nhầm nhãn `Trending` cho thị trường đi ngang (Dùng sai indicator + thiếu Deadband/ER)**
  - **Vị trí:** [gatekeeper/mod.rs L270–285](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/gatekeeper/mod.rs#L270-L285), [config/gatekeeper.rs L28–46](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/gatekeeper.rs#L28-L46), [sensors/mod.rs L118–122](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L118-L122).
  - **Bản chất lỗi:**
    - Chỉ cần `ef_m != es_m` (0 Deadband) và `chop_m <= max_trending_chop` (cho phép tới **`68.0`**, WIF chọn `68.0`, ETH chọn `65.5` trong log `173416`) là kết luận `Trending`!
    - `min_trending_er` & `min_dir_force` đang bị `#[dna(skip)]` và comment out.
    - **Bằng chứng `EXP 11A`:** `GK_Rust_Old` phân loại **`74.1%`** thời gian là `Trending`, tô `100%` xanh/đỏ trên cả vùng đi ngang rõ rệt ([02_gk_wif75d_lowliq.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11a/02_gk_wif75d_lowliq.png), [03_gk_ada75d_midliq.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_11a/03_gk_ada75d_midliq.png)), dẫn tới độ chính xác hướng 4h sau đó chỉ **`48.3%` (`Drift = -0.013 ATR`)** — tệ hơn tung đồng xu.

- [ ] **`ERR-GK-04` — Phân chia 3 vùng `Trending / RangeBound / Neutral` chưa sắc nét (Thiếu trục trực giao & sai ranh giới `Neutral`)**
  - **Vị trí:** `gatekeeper/mod.rs` (hiện tại) & mô hình thử nghiệm `EXP 10 / 10A / 11A`.
  - **Bản chất lỗi:** Khi mở `Neutral` cho `Momentum` trong `EXP 10/10A`, các pha `ContADX > 30` nhưng `|ER|` tụt rơi vào `Neutral`, khiến `Momentum` đánh ngược xu hướng cũ (`Neutral` đốt `-20.6R` trên 125/176 lệnh Altcoin `S2`, ảnh [01_eth75d_s2_losing_window.png](file:///e:/Projects/Automations/trading_backtest/research_py/charts/exp_10a/01_eth75d_s2_losing_window.png)). Cần tách rạch ròi: `Trending` (tịnh tiến thẳng + đủ lực), `RangeBound` (thực sự mất xu hướng & dao động trong biên), `Neutral` (xung đột / chuyển tiếp -> **cấm mở mới**).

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

- [~] **`ERR-MOM-01` — `exp_signal` thưởng điểm tối đa cho lúc đã hết nén / cuối sóng** *(Đã sửa & chứng minh hướng trong Python Lab `EXP 11B`; chưa đưa vào Rust)*
  - **Vị trí:** [momentum_ignition.rs L200–202](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L200-L202).
  - **Bản chất lỗi & kết quả `EXP 11B`:** `exp_signal = (1.0 - curr_mom_squeeze).max(sq_drop / prior_mom_squeeze)` đạt `~0.95` khi không có nén `prior_mom_squeeze`. Thay bằng True Squeeze Release (`prev_sq >= prior_sq_min` & `curr_sq < prev_sq`) cùng `G1` giúp Crypto Plateau đạt **`70.0%` (`B3`)** và đảo dương `ETH_75D` (`-10.0R -> +1.1R`), `ADA_75D` (`-7.6R -> +3.9R/+6.1R`), nhưng **`WIF_75D` vẫn lỗ `-6.9R`** (cần kiểm chứng thêm).

- [~] **`ERR-MOM-02` — Thiếu phanh đuổi giá EMA vĩ mô (`#[dna(skip)]`), thiếu đo thực lực nến đóng `CLV_mom` & thiếu chống bắt dao rơi** *(Đã chứng minh hướng trong `EXP 11B`; chưa đưa vào Rust)*
  - **Vị trí:** [config/tactical.rs L122–124](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/tactical.rs#L122-L124), [momentum_ignition.rs L168–185](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L168-L185).
  - **Bản chất lỗi:** Cho phép vào lệnh ngay cả khi cây nến `mom_tf` đóng râu bị đè ngược và giá giãn xa cân bằng vĩ mô. Trong `EXP 11B`, bổ sung `min_clv`, `max_ext_atr`, `max_adverse_slope` làm gen DNA trực giao hoàn chỉnh.

- [~] **`ERR-MOM-03` — Hardcode trọng số `0.25/0.35/0.40` (ép 40% `vol_z_micro`) & lệch khung `orderflow_imbalance` `1m` thiên vị ETH** *(Đã kiểm chứng trong `EXP 11B`; chưa đưa vào Rust)*
  - **Vị trí:** [momentum_ignition.rs L203–225](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L203-L225), [sensors/mod.rs L95–104](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L95-L104).
  - **Bằng chứng `EXP 11B`:** Bỏ `orderflow 1m` và thay `40% vol_z` bằng `ResidualVol 15%` (`B3_G1_MomPA1_ResVol`) đạt Crypto Plateau `70.0%` (vs `66.3%` `PurePrice`) và `OOS Crypto = +40.6R` (`+0.0593R/trade`), không làm méo FX.

---

## 4. Lỗi Tầng Risk, Dải DNA & Quy Trình Lab (`ERR-RISK`, `ERR-LAB`)

- [~] **`ERR-RISK-01` — Đứt gãy `atr_sl (1h)` vs `atr_ref (15m)` & trần `SL_Ceiling (3.5x / 3.0%)` chém nhầm lệnh** *(Đã chứng minh hướng sửa `sl_timeframe` độc lập + cầu chì `20x` trong `EXP 11C`; chưa đưa vào Rust)*
  - **Vị trí:** [config/mod.rs L120–125](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L120-L125), [momentum_ignition.rs L246](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/scanners/momentum_ignition.rs#L246), [initial_sl.rs L135–159](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/risk/initial_sl.rs#L135-L159), [config/risk.rs L97–98](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L97-L98).
  - **Bằng chứng `EXP 11C`:** Tách `sl_tf` (`15..240m`) thành DNA độc lập (`C1_SplitSlTf`) đưa `Blind WF` từ `-48.8R -> +26.8R`, **`TopK_Med = +0.043R > 0`**, **`MT5_FX PairedWinRate = 65.3%` (`MedMFE 0.50R`)**, `MaxSL% = 3.76%` an toàn dưới `20x` (vs `C0 = 7.16%`).

- [~] **`ERR-RISK-02` — Hardcode mặc định `"Top Coins"` (`slippage = 0.02%`), bó dải `macro_tf` & `bbands_momentum.timeframe`, và lỗi chọn `Rank-1` khi chạy `T2-B` không Zombie** *(Đã chứng minh dứt điểm `T2-B NoZombie` + `Obj1/Obj3_FlatTop` vượt cổng `6/8` & `3x` phí trong `EXP 12`; sẵn sàng chốt Plan 3)*
  - **Vị trí:** [config/risk.rs L92](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/risk.rs#L92), [config/mod.rs L105–108](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/mod.rs#L105-L108), [config/indicators.rs L194](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/config/indicators.rs#L194).
  - **Bằng chứng `EXP 11C-Fix` & `EXP 12`:** Giữ đúng triết lý Rust `Exp-ZOff` (bỏ hẳn Zombie) + `T2-B` (`arm_r + trail_ratio`) với `Obj1_RustUniversal` đạt `6/8 (+28.6R)` & `3x` phí `+1.5R`; bổ sung chọn bình nguyên lân cận `Obj3_FlatTop_Plateau` vọt lên `6/8 (+46.7R)` và `3x` phí **`+18.3R`** (dương cả `Crypto +14.6R` & `FX +3.7R`).

- [x] **`ERR-LAB-01` — `EXP 10` bị Confounding 4 biến cùng lúc; đã chuẩn hóa `MaximinLHS`, `Paired Win-Rate`, `Marginal Slice` & đồ thị Purity mới**
  - **Vị trí:** [dna_lab.py](file:///e:/Projects/Automations/trading_backtest/research_py/core/dna_lab.py), [visual_report.py](file:///e:/Projects/Automations/trading_backtest/research_py/core/visual_report.py).
  - **Trạng thái:** Đã nâng cấp và chạy kiểm chứng sạch qua `EXP 11A-Fix` (`exit code 0`).

---

## 5. Lỗi Tầng Arbiter & Matrix Phát Hiện Khi Kiểm Toán Mở Rộng (`ERR-ARB`, `ERR-MAT`)

- [ ] **`ERR-ARB-01` — `Arbiter` so sánh `raw_score` thô giữa các Scanner không chuẩn hóa (`Apples-to-Oranges Bias`)**
  - **Vị trí:** [arbiter/confidence.rs L9–20](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/confidence.rs#L9-L20), [arbiter/auction.rs L35–68](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/arbiter/auction.rs#L35-L68).
  - **Bản chất lỗi:** `Two-Stage Auction` (Long vs Short đối đầu, ngang cơ thì `Cash is King`) là đúng bản chất, nhưng `compute_calibrated_confidence` trả thẳng `raw_score` chưa hiệu chỉnh vượt ngưỡng `(raw - s_min) / (1 - s_min)` và chưa có trọng số ưu tiên theo playbook -> khi bật nhiều scanner cùng lúc, scanner nào có công thức hào phóng (`0.85–0.95`) sẽ luôn đè bẹp scanner khắt khe (`0.55–0.65`) bất kể chất lượng thực tế. *(Sẽ xử lý ở Giai đoạn ghép đa Scanner sau khi xong `Gatekeeper + Momentum + Risk`.)*

- [ ] **`ERR-MAT-01` — Fallback `directional_force_or` nhân cứng `* 50.0` theo `% giá` thay vì chuẩn hóa `ATR`, gây lệch Forex vs Memecoin**
  - **Vị trí:** [matrix/mod.rs L75–90](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/matrix/mod.rs#L75-L90).
  - **Bản chất lỗi:** Khi `trend_slope` đang comment out ở [sensors/mod.rs L120–122](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/src/sensors/mod.rs#L120-L122), `directional_force_or` rơi về `(((ef - es) / es) * 50.0).tanh()` đọc từ EMA đóng băng `2h–4h` -> Forex (`0.2%`) ra `~0.10`, còn Memecoin (`4%`) ra `~0.96`. Do đó bật thêm `RangeOsc`/`Absorption` lúc này sẽ đọc trực tiếp tín hiệu sai lệch này.

# Nhật Ký Thực Nghiệm `/helios-lab` — EXP 02: Tầng A Vòng 2 (VR, Freshness, Comp-Exp, Gap-Clamp)

- **Ngày:** `2026-12-16`
- **Chế độ:** `Quick Probe v2` (Oracle nâng cấp `Fwd_VR` & `Fwd_ER_5m`, `H = 120m & 240m`)
- **Script:** [exp_02_gatekeeper_v2_ideation_lab.py](file:///e:/Projects/Automations/trading_backtest/research_py/experiments/exp_02_gatekeeper_v2_ideation_lab.py)
- **Dữ liệu:** `ETH_75D`, `ADA_75D`, `WIF_75D`, `BTC_75D` (dữ liệu thực) + `FX_ETH_75D`, `FX_ADA_75D` (**mô phỏng** gap 48h cuối tuần & `0-vol`, chưa có data cTrader thật).

---

## 1. Kết Quả Đấu & Phán Quyết Kill Criteria (`PHẦN 2`)

- **Cả 5 ứng viên (`H0_v2`, `H_A_VR12h`, `H_A2_VR24h`, `H_B_Fresh`, `H_C_CompExp`, `H_D_15m/2h`) ĐỀU KHÔNG ĐẠT Kill Criteria `VR_Sep > +0.05 & ER5_Sep > +0.025` đồng đều trên cả 4 asset:**
  - `VR_Sep` dao động `-0.086 .. +0.068` (phần lớn gần `0` hoặc âm nhẹ, chỉ `H_A_VR12h` dương ở `WIF S2` `+0.047/+0.068`, `H_B_Fresh` dương nhẹ ở `ADA S1/S2` `+0.021/+0.037` và `ETH S1 H240` `+0.036`).
  - `ER5_Sep` cao nhất chỉ đạt `+0.025 .. +0.036` (`H_B_Fresh`, `H_D_15m`, `H_C_CompExp`), không vượt ngưỡng `+0.025` ổn định qua cả `S1` lẫn `S2` của `ETH` và `BTC`.
  - `TBurstLift` & `ROscLift` sát `±1% .. 3%`, không ổn định giữa `S1` và `S2`.

---

## 2. Phát Hiện Khoa Học Cốt Tử Từ `exp_02` (Lật Ngược Tiền Đề Thử Nghiệm)

1. **TẠI SAO MỌI CHỈ BÁO VĨ MÔ ĐỀU CHO `VR_Sep ≈ 0` HOẶC ÂM Ở `H = 120m..240m`? (`PHẦN 1 & PHẦN 2`):**
   - Trong chuỗi thời gian thị trường, **trạng thái biến động tự hồi quy theo chu kỳ (`RangeBound -> Breakout -> Trending -> Exhaustion -> RangeBound`)**:
     - Khi nhìn ngược quá khứ thấy `VR` cao hoặc `ADX_4h` cao: `Spearman r` đối với **`|Ret|ATR` tương lai đều ÂM** trên `ADX_4h` (`-0.044 ETH, -0.071 ADA, -0.038 WIF, -0.033 BTC`) và trên `VR_60_10_24h` (`-0.037 ADA, -0.088 WIF, -0.071 BTC`).
     - Ngược lại, **tín hiệu tương quan DƯƠNG đồng nhất cả 4 tài sản về năng lượng chuyển động sắp tới (`|Ret|ATR`)** lại là **khung ngắn-trung + giãn nở biến động**: `ADX_15m` (`+0.017 .. +0.089`), `ER_15m` (`+0.020 .. +0.065`), và **`VolExp_30/4h` = `NATR(30m) / NATR(4h)`** (**`+0.059 ETH, +0.080 ADA, +0.094 WIF, +0.030 BTC`**).
   - **Hệ quả nhận thức luận quan trọng:**
     - Nếu bắt Gatekeeper dự đoán *"4 tiếng TỚI thị trường sẽ đi thẳng (`Fwd_VR > 1`)"* tại **mọi cây nến 1m ngẫu nhiên** đang được gắn nhãn `Trending`: điều này **trái vật lý chu kỳ** (vì cuối pha `Trending` là nơi quay đầu về `RangeBound`, còn cuối pha `RangeBound` nén lại là nơi nổ ra `Trending`!).
     - **Vai trò thực sự của `Gatekeeper` cho `Eligibility` (`TrendPB/MomIGN` vs `RangeOsc/AbsScout`) không phải là quả cầu pha lê đoán 4h tới ở mọi phút ngẫu nhiên**, mà là **bộ chia làn ngữ cảnh hiện tại** sao cho:
       - **Chiến thuật Thuận xu hướng (`Breakout / Pullback Bounce`)** khi chạy trong `Trending` phải có chất lượng vượt trội so với chạy trong `RangeBound`.
       - **Chiến thuật Đánh biên (`Mean-Reversion Edge Fade`)** khi chạy trong `RangeBound` phải thắng/an toàn hơn hẳn so với khi chạy ngược tàu trong `Trending`!

2. **Chứng Minh Thành Công 2 Sửa Lỗi Kỹ Thuật Quan Trọng (`PHẦN 2 & PHẦN 3`):**
   - **Sửa lỗi Flip Spike khi Chaos không xóa state Hysteresis (`min_dwell = 30m`):** `H_A_VR` & `H_C_CompExp` giảm nhảy nhãn từ `90–112` xuống còn **`23–48 lần / 100h`** (vẫn cần nâng `min_dwell` hoặc nới đệm Hysteresis thêm để đưa về `< 15 lần / 100h`).
   - **Sửa méo Gap 48h cuối tuần Forex (`PHẦN 3` — `sanitize_ohlc_session_gaps`):**
     - Trên `FX_ETH_75D`, sai lệch `DirRet` trong `6h` sáng Thứ 2 giảm mạnh ngay sau khi áp `Session-Gap Continuity Sanitization`: `H_B_Fresh` từ `-0.285` xuống **`-0.074`** (giảm **74%**), `H_C_CompExp` từ `-0.767` xuống **`-0.215`** (giảm **72%**), `H_D_2h` từ `-0.438` xuống **`-0.212`** (giảm **52%**).
     - Trên `FX_ADA_75D`, `H_B_Fresh` cũng cải thiện từ `-0.150` xuống **`-0.075`**.

---

## 3. Hướng Thí Nghiệm Tiếp Theo (`exp_03` — Đúng Bản Chất Vai Trò Gatekeeper)

- **Thay đổi thước đo Oracle của Tầng A từ "Đoán 4h ở mọi phút ngẫu nhiên" sang `Conditional Playbook-Separation Oracle`:**
  - Trên chính các bộ Gatekeeper ứng viên (`H0_ffill`, `H1_ChopEMA`, `H2_ST_Chop`, `H3_ADX_ER`, `H_B_Fresh`, `H_C_CompExp`, `H_V_VolExp`), kiểm tra **2 phép thử điều kiện thực chiến thuần túy**:
    1. **Playbook Trend (`Breakout` + `Pullback-Bounce` thuần OHLC):** Lệnh kích hoạt trong `Trending` có tách biệt dương rõ rệt (`MFE/MAE` & kỳ vọng `R`) so với cùng trigger đó nếu đánh trong `RangeBound` không?
    2. **Playbook Mean-Reversion (`BB/Z-Score Edge Fade` thuần OHLC):** Lệnh đánh ngược đầu biên trong `RangeBound` có an toàn/thắng vượt trội so với đánh trong `Trending` (nơi dễ bị cán xe lửa) không?
- Nếu 1 ứng viên tách được rành rẽ **cả 2 sân chơi `Trending` vs `RangeBound`** trên cả 4 tài sản `ETH, ADA, WIF, BTC` (`S1` & `S2`), đó mới chính là bộ cảm biến Tầng A xứng đáng đưa vào `Confirming Trial` & Rust.

# HỆ THỐNG HÓA CÁC CHIỀU DỮ LIỆU THỊ TRƯỜNG MỞ RỘNG (COMPREHENSIVE MARKET DATA TAXONOMY)
**File tài liệu:** `comprehensive_market_data_dimensions.md`  
**Thư mục lưu trữ:** `strategies_backtests/helios/docs/00_notes/`  
**Chuyên đề:** Nghiên Cứu Khai Thác Đa Chiều Dữ Liệu Thị Trường Để Tối Ưu Hóa Khả Năng Thích Ứng Của Helios Cho Từng Tài Sản & Chế Độ Thị Trường.  
**Tôn chỉ thiết kế:** Tuân thủ 100% [GEMINI.md](file:///E:/Projects/Automations/trading_backtest/GEMINI.md) — Chuẩn hóa phi thứ nguyên (Dimensionless), phân định ranh giới chức năng (Separation of Concerns), chặn bẫy số chiều (Anti-Curse of Dimensionality) và chống khớp mẫu cảm tính (Anti-Retail Dogma).

---

## 🏛️ PHẦN 1: BẢN CHẤT VẤN ĐỀ & KHOẢNG TRỐNG THÔNG TIN HIỆN TẠI

### 1. Giới Hạn Của Dữ Liệu OHLCV Thuần
Hiện tại, toàn bộ hệ sinh thái (`ferro_trade`, `helios`, `trading_bot`) chỉ tiêu thụ **chuỗi nến OHLCV truyền thống**:
$$\text{Candle} = \{ \text{Timestamp}, \text{Open}, \text{High}, \text{Low}, \text{Close}, \text{Volume} \}$$

Dù Helios đã nỗ lực chuẩn hóa toán học qua ATR, Z-Score, Tanh scaling, nhưng dữ liệu OHLCV thuần vẫn có một **"điểm mù vi cấu trúc"** cực lớn:
1. **Mù dòng lệnh chủ động (Blind to Aggressive Order Flow):** Không biết một cây nến tăng là do **phe mua chủ động càn quét sổ lệnh (Market Buy)** hay do **phe bán rút cạn lệnh chờ (Thin Liquidity Drift)**.
2. **Mù cơ chế phái sinh (Blind to Derivatives Mechanics):** Trong Crypto Futures, phần lớn các cú sập và bơm nến cực hạn ($10 \sim 20\%$) sinh ra từ **chuỗi kích hoạt thanh lý cưỡng bức (Liquidation Cascades / Squeezes)** chứ không phải do cung cầu tự nhiên.
3. **Mù chi phí ma sát và trượt giá (Blind to Slippage & Spread Friction):** Mỗi tài sản có cấu trúc sổ lệnh khác nhau. Một setup ăn $1.0\%$ trên BTC là lãi ròng lớn, nhưng trên một Altcoin thanh khoản mỏng (Spread $0.2\%$, Slippage $0.4\%$) sẽ là **lỗ ròng sau phí**.
4. **Mù môi trường vĩ mô liên tài sản (Blind to Cross-Asset Contagion):** Altcoin không thể duy trì xu hướng nếu Bitcoin bất ngờ xả lũ.

---

## 📊 PHẦN 2: TỔNG HỢP CÁC CHIỀU DỮ LIỆU CẦN THIẾT CHO HELIOS

Hệ thống hóa toàn bộ các loại dữ liệu thị trường cần mở rộng thành **5 Nhóm Chiều Dữ Liệu**:

```mermaid
graph TD
    subgraph G1 ["Nhóm 1: Vi Cấu Trúc Khối Lượng & Dòng Lệnh Nến"]
        D1["Taker Buy/Sell Volume (Volume Delta)"]
        D2["Quote Asset Volume (USD Liquidity Depth)"]
        D3["Trade Count & Average Trade Size (Whale vs Retail)"]
    end

    subgraph G2 ["Nhóm 2: Cơ Chế Hợp Đồng Phái Sinh & Ký Quỹ"]
        D4["Open Interest (OI) & OI Velocity (ΔOI)"]
        D5["Funding Rate & Predicted Funding (Cost-of-Carry)"]
        D6["Liquidation Volume & Liquidation Footprint"]
        D7["Top Trader Long/Short Ratio"]
    end

    subgraph G3 ["Nhóm 3: Sổ Lệnh & Ma Sát Khớp Lệnh (Orderbook Dynamics)"]
        D8["Top-of-Book Bid/Ask Spread"]
        D9["Orderbook Depth ±1%, ±2% (Slippage Model)"]
        D10["Orderbook Imbalance (Micro-Price)"]
        D11["Exchange Rules (Tick Size, Step Size, MMR Tier)"]
    end

    subgraph G4 ["Nhóm 4: Dòng Chảy Vĩ Mô Liên Tài Sản (Cross-Asset Macro)"]
        D12["BTC Lead-Lag Drag (Tốc độ & Biến động Bitcoin)"]
        D13["Market-Wide Aggregate OI & Stablecoin Flow"]
        D14["Sector Relative Strength (ETH/BTC, SOL/BTC, DeFi/Meme)"]
    end

    subgraph G5 ["Nhóm 5: Hồ Sơ Đặc Tính Tài Sản (Asset Physical Profile)"]
        D15["Kurtosis & Fat-tail Index (Tần suất nến quét > 3 ATR)"]
        D16["Poisson Jump Intensity (Xác suất biến động gián đoạn)"]
        D17["Noise-to-Signal Ratio & Fractal Dimension"]
    end
```

---

### BẢNG CHI TIẾT TỪNG CHIỀU DỮ LIỆU & NGUYÊN LÝ TOÁN HỌC

| STT | Chiều Dữ Liệu | Nguồn Thu Thập | Bản Chất Nghiệp Vụ / Công Thức Toán Học Chuẩn Hóa | Giá Trị Mang Lại Cho Quyết Định |
| :---: | :--- | :--- | :--- | :--- |
| **1** | **Taker Buy/Sell Volume (Volume Delta)** | Có sẵn trong Binance WebSocket Kline 1m (`k.V`, `k.Q`) | $$\text{Delta\_Ratio} = \frac{\text{TakerBuy} - \text{TakerSell}}{\text{TotalVol}} \in [-1.0, +1.0]$$ | Đo lường độ áp đảo của lệnh thị trường chủ động. Phân biệt bứt phá thật với bẫy thanh khoản. |
| **2** | **Quote Asset Volume (USD Volume)** | Có sẵn trong Binance Kline 1m (`k.q`) | $$\text{USD\_Volume} = \text{Close} \times \text{Volume}$$ (USDT/bar) | Chuẩn hóa thanh khoản thực tế xuyên tài sản. Loại bỏ rác thứ nguyên token (1 BTC vs 10M PEPE). |
| **3** | **Trade Count & Avg Trade Size** | Binance Kline 1m (`k.n`) | $$\text{Avg\_Size} = \frac{\text{Quote\_Volume}}{\text{Trade\_Count}}$$ | Đo chân dung dòng tiền: Lệnh to dồn dập (Whales/Smart Money) hay nến do retail giao dịch vụn vặt. |
| **4** | **Open Interest (OI) & OI Velocity** | Binance REST/WS Endpoint `openInterest` | $$\Delta OI = \frac{OI_t - OI_{t-1}}{OI_{t-1}},\quad Z_{OI} = \frac{\Delta OI - \mu_{\Delta OI}}{\sigma_{\Delta OI}}$$ | Xác thực tiền mới vào (Expansion) hay bẫy Short Squeeze (Thanh lý đóng vị thế). |
| **5** | **Funding Rate & Predicted Funding** | Binance Endpoint `fundingRate` | $$\text{Funding\_Z} = \frac{\text{Funding} - \mu_{F}}{\sigma_F},\ \text{Cost} = \text{Rate} \times \text{Lev}$$ | Nhận diện tâm lý đám đông lệch pha cực đoan (Crowded Trades) và tính chi phí ngâm vốn qua đêm. |
| **6** | **Liquidation Volume** | Binance WebSocket Stream `!forceOrder@arr` | $$\text{Liq\_Spike} = \frac{\text{LiqVol}_{1m}}{\text{TotalVol}_{1m}}$$ | Phát hiện bão quét lệnh thanh lý hai đầu để kích hoạt bẫy cạn kiệt (Exhaustion Reversal). |
| **7** | **Bid/Ask Spread** | Binance WebSocket `bookTicker` | $$\text{Spread\_Bps} = \frac{\text{Ask} - \text{Bid}}{\text{Mid}} \times 10,000$$ | Đo lường ma sát vào/thoát lệnh tức thời. Nếu Spread giãn nở bất thường $\implies$ Khóa lệnh ngay. |
| **8** | **Orderbook Depth ($\pm 1\%$)** | Binance WebSocket `depth5@100ms` / REST | $$\text{Imbalance} = \frac{\text{Depth}_{\text{Bid}} - \text{Depth}_{\text{Ask}}}{\text{Depth}_{\text{Bid}} + \text{Depth}_{\text{Ask}}} \in [-1.0, 1.0]$$ | Đo lường bức tường đỡ giá/chặn giá thụ động của Market Maker. Dự phóng trượt giá (Slippage). |
| **9** | **BTC Lead-Lag Drag** | WebSocket BTCUSDT Kline 1m | $$v_{\text{BTC}} = \frac{\Delta \text{Close}_{\text{BTC}}}{\text{ATR}_{\text{BTC}}},\quad \text{Chaos}_{\text{BTC}}$$ | Chốt chặn an toàn vĩ mô: Cấm Altcoin vào lệnh nếu Bitcoin đang rơi tự do hoặc bão biến động. |
| **10** | **Asset Physical Profile (Độ dày đuôi & Nhiễu)** | Tiền xử lý thống kê 30 ngày trong SQLite | $$\text{Kurtosis} = \frac{\mathbb{E}[(r - \mu)^4]}{\sigma^4},\ \text{Friction\_Hurdle}$$ | Phân cụm tài sản vào Tier 1 (Mega), Tier 2 (High-Beta), Tier 3 (Meme/Low-cap) để điều chỉnh dải DNA. |

---

## 🗺️ PHẦN 3: BẢN ĐỒ ÁNH XẠ KIẾN TRÚC — NƠI NÀO SẼ CẦN VÀ TIÊU THỤ?

Bảng đối soát chi tiết: **Phân hệ nào, File mã nguồn nào, và Tầng logic nào** sẽ tiêu thụ từng loại dữ liệu:

```mermaid
flowchart TD
    subgraph Data_Layer ["1. Tầng Thu Thập & Hạ Tầng (trading_bot & ferro_trade)"]
        WS["ws_manager.rs & binance_stream.rs<br/>(Đọc Taker Vol, Quote Vol, Spread, BTC)"]
        Rest["binance_rest.rs<br/>(Polling OI, Funding, Depth)"]
        Store["sqlite_impl.rs & data.rs<br/>(Lưu trữ & Cache nến đa trường)"]
    end

    subgraph Conditioning_Layer ["2. Tầng Tiền Xử Lý & Định Danh (AssetProfiler)"]
        Profiler["AssetProfiler (MỚI)<br/>(Phân nhóm Tier 1, 2, 3 & Tính Sàn Ma Sát)"]
        LHS_DNA["prospector.rs & lhs.rs<br/>(Thu hẹp Prior DNA Box theo Tier)"]
    end

    subgraph Defense_Layer ["3. Tầng Chốt Chặn Vĩ Mô (Helios Gatekeeper)"]
        GK_Macro["gatekeeper.rs<br/>(BTC Drag Veto, Extreme Funding Veto)"]
        GK_Squeeze["gatekeeper.rs<br/>(Liquidation Squeeze Filter từ OI)"]
    end

    subgraph Sensory_Layer ["4. Tầng Cảm Biến & Ma Trận (Helios Matrix & Sensors)"]
        Matrix_Sensors["matrix.rs & sensors.rs<br/>(Delta Volume Ratio, Z_OI, Normalized Spread)"]
    end

    subgraph Tactical_Layer ["5. Tầng Chiến Thuật (Helios Scanners)"]
        SC_Trend["trend_pb.rs: Xác thực Cạn Cung No-Supply qua Delta Vol"]
        SC_Mom["momentum_ignition.rs: Bứt phá đi kèm Taker Buy + OI tăng"]
        SC_Rev["reversal.rs: Cạn kiệt đà xả + Bão thanh lý Liquidation Climax"]
        SC_Abs["absorption.rs: Quote Vol lớn nhưng giá đứng yên + Book Imbalance"]
        SC_Range["range_osc.rs: Phân kỳ Volume Delta tại biên Range"]
    end

    subgraph Risk_Layer ["6. Tầng Quản Trị Rủi Ro & Sàn Giao Dịch (Arbiter & RiskManager)"]
        Arb_EV["arbiter.rs: Khóa sàn EV thích ứng theo Ma Sát Thực Tế"]
        Risk_Cost["risk.rs: Khấu trừ chi phí Funding vào Trailing SL & TP"]
    end

    Data_Layer --> Conditioning_Layer
    Data_Layer --> Sensory_Layer
    Sensory_Layer --> Defense_Layer
    Sensory_Layer --> Tactical_Layer
    Conditioning_Layer --> LHS_DNA
    Conditioning_Layer --> Risk_Layer
    Tactical_Layer --> Risk_Layer
    Defense_Layer --> Risk_Layer
```

---

### BẢNG PHÂN BỔ TRÁCH NHIỆM CHI TIẾT TRONG CODEBASE

| Phân Hệ / Module | File Mã Nguồn | Loại Dữ Liệu Tiêu Thụ | Hành Vi Logic & Quyết Định Cụ Thể |
| :--- | :--- | :--- | :--- |
| **`trading_bot::data_engine`** | `ws_manager.rs`, `binance_stream.rs` | Taker Volume, Quote Volume, `bookTicker` Spread, BTC Stream | Bóc tách đầy đủ các trường `k.V`, `k.q`, `k.n` từ WebSocket Binance gửi vào `data_tx` EventBus. |
| **`trading_bot::data_engine`** | `binance_rest.rs`, `sqlite_impl.rs` | Open Interest, Funding Rate, Orderbook Depth | Polling định kỳ 5–15 phút/lần, lưu vào SQLite và cập nhật vào RAM buffer. |
| **`ferro_trade::data`** | `data.rs`, `cache.rs`, `RawDataCache` | Bổ sung mảng `taker_volumes`, `quote_volumes`, `oi_series` | Mở rộng cấu trúc dữ liệu nến trong bộ đệm RAM để hỗ trợ backtest chuẩn xác đa chiều. |
| **`helios::AssetProfiler`** *(Đề xuất mới)* | `src/strategy/core_v3/profiler.rs` | USD Volume, Kurtosis, Spread, Tick/ATR | Phân loại tài sản vào 3 Cụm (Tier 1/2/3). Khống chế dải biên độ DNA cho GA `Prospector`. |
| **`helios::gatekeeper`** | `gatekeeper.rs` | BTC Velocity ($v_{\text{BTC}}$), Funding Rate Skew, OI Spike | **Phủ quyết toàn cục (Emergency Veto):** Cấm Long khi BTC gãy sóng; cấm Short khi Funding âm $-0.15\%$. |
| **`helios::matrix`** | `matrix.rs`, `sensors.rs` | Volume Delta Ratio, OI Z-Score, Normalized Spread | Chuẩn hóa phi thứ nguyên các đại lượng dòng tiền đưa vào ma trận thị trường. |
| **`helios::trend_pb`** | `scanners/trend_pb.rs` | Volume Delta, Quote Volume | Xác thực nhịp hồi cạn cung (No-Supply): Khối lượng USD thấp và Taker Sell kiệt quệ. |
| **`helios::momentum`** | `scanners/momentum_ignition.rs` | Taker Buy Volume, $\Delta OI > 0$ | Xác nhận bứt phá thật: Nến bùng nổ phải có dòng tiền chủ động Taker quét lệnh và tiền mới mở vị thế. |
| **`helios::reversal`** | `scanners/reversal.rs` | Liquidation Volume Spike, OI Drop, Extreme Funding | Nhận diện cao trào bán tháo (Selling Climax): Bão thanh lý bùng nổ, OI sụt giảm mạnh $\implies$ Bắt đáy đảo chiều. |
| **`helios::absorption`** | `scanners/absorption.rs` | Quote Volume, Orderbook Imbalance, Delta Vol | Nhận diện hấp thụ: Quote Volume khổng lồ nhưng giá nén chặt + lệnh chờ Limit nuốt trọn lệnh Market. |
| **`helios::arbiter`** | `arbiter.rs` | Friction Hurdle ($2 \times \text{Fee} + \text{Spread} + \text{Slippage}$) | Tính toán sàn kỳ vọng toán học ($EV$) động cho từng tài sản. Loại bỏ các lệnh có lợi nhuận $< 2.5 \times \text{Friction}$. |
| **`helios::risk`** | `risk.rs` | Funding Rate, Slippage Model | Khấu trừ tỷ lệ ăn mòn vốn Funding Rate vào khoảng cách chốt lời và trailing stop. |

---

## ⚖️ PHẦN 4: NGUYÊN TẮC BẢO VỆ KIẾN TRÚC (ARCHITECTURAL GUARDRAILS)

Để việc mở rộng dữ liệu không làm sụp đổ hệ thống, bắt buộc phải tuân thủ 3 nguyên tắc thép:

1. **Nguyên tắc "Zero DNA Explosion" (Cấm bùng nổ số chiều DNA):**
   * Tuyệt đối **không** tạo thêm hàng chục tham số DNA mới từ các dữ liệu này cho GA tối ưu.
   * Các dữ liệu này chủ yếu phục vụ:
     - **Bất biến kinh tế & Vi cấu trúc** (Được đóng cứng trong Strategy Core & Gatekeeper).
     - **Thu hẹp Prior Box của DNA hiện có** (Thông qua `AssetProfiler`).
2. **Nguyên tắc "Dimensionless & Scale-Free" (Phi thứ nguyên hóa 100%):**
   * Tuyệt đối không dùng số tuyệt đối: Không dùng $OI = 150,000$ contracts hay $\text{Volume} = 5,000,000$ USD.
   * Mọi đại lượng bắt buộc phải chuẩn hóa:
     - $\text{Volume Delta Ratio} \in [-1.0, 1.0]$.
     - $Z\text{-Score of OI Velocity} \sim \mathcal{N}(0, 1)$.
     - $\text{Spread in Basis Points (bps)} / \text{ATR}$.
3. **Nguyên tắc "Zero-Cost First" (Ưu tiên dữ liệu có sẵn không tốn tài nguyên):**
   * Khai thác triệt để **Taker Buy Volume** và **Quote Volume** đã có sẵn 100% trong WebSocket Kline 1m của Binance trước khi nghĩ đến việc tạo thêm kết nối hay polling REST API phức tạp.

---

## 📌 PHẦN 5: KẾT LUẬN & ĐỀ XUẤT LỘ TRÌNH THỰC THI

* **Bước 1 (Gia cố nền tảng):** Hoàn thành trọn vẹn task ổn định hệ thống hiện tại (**`TODO-AUDIT-TB-02`** — WebSocket Watchdog & Chống Zombie Connection).
* **Bước 2 (Khai thác tài nguyên sẵn có):** Bổ sung trích xuất `taker_buy_base_volume` và `quote_volume` trong `ws_manager.rs` và `Candle` model (0 chi phí API, 0 độ trễ).
* **Bước 3 (Module hóa AssetProfiler):** Thiết kế `AssetProfiler` phân cụm 3 nhóm tài sản (Mega-Cap, High-Beta, Meme/Low-Cap) để thu hẹp không gian tìm kiếm DNA của GA Prospector.
* **Bước 4 (Phái sinh & Vĩ mô):** Tích hợp luồng OI, Funding Rate và BTC Guardian vào tầng Gatekeeper.

*(Tài liệu này được lưu trữ vĩnh viễn trong `docs/00_notes/comprehensive_market_data_dimensions.md` làm kim chỉ nam cho các đợt nâng cấp năng lực phân tích tiếp theo).*

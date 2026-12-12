# 📝 NOTE THẢO LUẬN: KIẾN TRÚC ĐA SÀN – ĐA THỊ TRƯỜNG – ĐA TÀI SẢN (`bot_engine`)

> **Phân loại:** Note thảo luận kiến trúc dài hạn *(KHÔNG phải Spec/Docs chính thức — dùng làm điểm tựa tham khảo để sau này không phải đập đi xây lại khi cắm thêm cTrader / Forex / Chứng khoán).*  
> **Trạng thái:** Tạm chốt khung nền sơ bộ (giai đoạn hiện tại vẫn ưu tiên hoàn thiện lõi **Binance Futures**; phần Forex/cTrader giữ sẵn ổ cắm chờ nghiên cứu thực nghiệm sau).

---

## 1. Tư duy cốt lõi: Tách "Giao thức kết nối (`Connector`)" khỏi "Từng sàn cụ thể (`Broker`)"

- Một giao thức như **cTrader Open API** hoặc **MT5** có thể dùng chung cho nhiều sàn khác nhau (`IC Markets`, `Exness`, `Pepperstone`...), nhưng mỗi sàn vẫn có **nến lịch sử, phí, luật `AssetSpec`, ví tiền và vị thế riêng**.
- Bộ khóa 5 thành phần trong `AssetKey` tách làm 3 lớp khóa sử dụng:
  1. **`spec_id = (broker_id, connector_type, market_type, symbol)`:** Tách riêng kho nến và luật giao dịch của từng sàn/cặp tiền *(nhiều tài khoản cùng đánh 1 cặp trên cùng sàn dùng chung được `spec_id`)*.
  2. **`account_id` (`broker_accounts.id`):** Tách riêng **1 `WalletTreasury`**, 1 phiên kết nối tài khoản và bộ quản lý vị thế riêng cho **từng ví của từng thị trường trên từng sàn** *(không gộp chung Ví Spot với Ví Futures dù cùng tên sàn)*.
  3. **`asset_id` (`managed_assets.id`):** Tách riêng `AssetActor`, ngân sách được cấp (`current_allocated_capital`), lịch sử lệnh và bộ gen `strategy_dnas` (nên khóa hàng đợi `PriorityOptQueue` bằng `asset_id` thay vì `symbol`).

### Cách tổ chức thư mục mục tiêu (4 lớp)
```text
trading_bot/bot_engine/src/
├── ports/          # 4 Hợp đồng chuẩn (MarketDataPort, AccountPort, ExecutionPort, RateLimitPort)
├── core/           # Lõi nghiệp vụ trung lập (MarketSeriesStore RAM, WalletTreasury, OrderSizing, AssetActor, PaperTrader)
├── connectors/     # Code giao thức dùng chung (binance_fapi/, ctrader_openapi/, paper_sim/, driver_registry)
└── data_engine/    # Kho lưu trữ SQLite WAL qua 1 luồng nền DbWorkerHandle (5 nhóm bảng Cha-Con)
```

---

## 2. Phân ranh giới: Cái gì ĐỂ RIÊNG ở sàn vs Cái gì QUY VỀ CHUNG ở lõi?

**Nguyên tắc:** Không ép những bản chất tài chính khác nhau phải chạy chung công thức ở Adapter; chỉ quy về **4 giao tiếp tối thiểu** ở tầng `AssetActor`:

| ĐỂ RIÊNG trong Adapter từng sàn *(không ép giống)* | QUY VỀ CHUNG gửi lên `AssetActor` & `Helios` |
| :--- | :--- |
| Binance dùng `MarkPrice`, Forex dùng `Bid/Ask` + Spread biến thiên | **`LiveQuote`:** Chỉ đưa lên `exit_price_long` (giá bán ngay), `exit_price_short` (giá mua ngay), `mark_price`, `spread`. |
| Crypto chạy `24/7`, Forex nghỉ cuối tuần + nhảy spread giờ Rollover `22:00 UTC` | **`SessionStatus`:** `Open` / `CloseOnly` / `Closed` (sàn đóng cửa thì `AssetActor` không gửi lệnh). |
| Crypto Perp tính bằng USDT/margin; Forex cặp chéo (`EURGBP` ví `USD`) tính bằng Pip/Lot + Swap | **`usable_budget` + `quote_to_account_rate`:** Adapter tự cung cấp tỷ giá quy đổi về tiền gốc của ví trước bước Sizing. |
| Binance đặt `STOP_MARKET` rời (`Place-Before-Cancel`); cTrader sửa thẳng Position (`AmendSLTP`) | **`ExecutionPort` 3 lệnh:** `Mở lệnh` / `Cập nhật SL-TP` / `Đóng sạch về 0` (cách thực thi do từng Adapter tự lo bên trong). |

### Ý tưởng thử nghiệm sớm (`Read-Only Market Data Probe`)
- Nhờ tách **`MarketDataPort` + `RateLimitPort`** ra khỏi `ExecutionPort`, sau này có thể viết nhánh đọc dữ liệu cho `cTrader` trước (dùng App/tài khoản Demo miễn phí rỗng quyền giao dịch) để thử nghiệm tải nến `M1`, hứng `SpotEvent`, test lưu `base_candles` và đo Rate Limit **trước khi viết phần đặt lệnh hay phân tích chiến lược Forex**.

---

## 3. Bộ 5 Design Patterns Đúng Vai — Không Đẻ Tầng Thừa

1. **Ports & Adapters (Hexagonal):** `ports/` là 4 ổ cắm chuẩn; `connectors/` chuyển đổi giao thức riêng từng sàn sang 4 ổ cắm đó.
2. **Driver + Factory (`ConnectorFactory` + `BrokerProfile`):** Đọc hồ sơ từng sàn để lắp đúng bộ Driver dùng chung (1 code `ctrader_openapi` chạy được nhiều sàn Forex, nhiều cặp trên cùng tài khoản dùng chung 1 kết nối chia sẻ).
3. **Repository (`CandleRepository`, `StrategyRepository` ➔ `DbWorkerHandle`):** Che giấu SQLite sau `mpsc` queue trên 1 OS thread nền, không chặn async Tokio.
4. **Service Layer (`WalletTreasury`, `MarketSeriesStore`, `AssetActor`):** Chỉ xử lý logic tiền, RAM nến, FSM và gọi chiến lược qua Port/Repository.
5. **Extension Enum (`AssetSpec` + `MarketSpecExt`):** Bảng/struct cha giữ luật chung (`tick_size`, `step_size`, `min_notional`, `fees`), còn luật đặc thù từng thị trường (`CryptoPerp`, tương lai `ForexCfd`, `Stock`) nằm ở struct/bảng con 1:1.

---

## 4. Tổ chức Database 5 Nhóm Bảng (Cha – Con, Schema v3)

- **Nhóm 1:** `broker_accounts` ➔ `managed_assets` *(tách ví theo sàn + thị trường; mỗi cặp 1 ngân sách và `trading_leverage`)*.
- **Nhóm 2:** `asset_specs` ➔ `asset_spec_crypto_perp` *(tương lai cắm thêm bảng con `asset_spec_forex_cfd` / `asset_spec_stock` nối `spec_id`, không sửa bảng cũ)*.
- **Nhóm 3:** `active_positions` ➔ `active_protection_orders` + `trade_history` *(khóa `asset_id`, lưu được cả `AlgoId` Binance lẫn `PositionId` cTrader)*.
- **Nhóm 4:** `strategy_dnas` *(lưu `dna_json` + cột metadata lọc nhanh theo `asset_id`)*.
- **Nhóm 5:** `base_candles` *(khóa `(spec_id, open_time)`, có sẵn cột phụ cho phép `NULL` như `taker_buy_volume` cho Crypto hoặc `spread_avg` cho Forex)*.
- **Ghi chú mở rộng tương lai:** Khi quản lý nhiều kết nối/OAuth App cho cTrader, có thể bổ sung bảng/cột profile cấu hình kết nối trên `broker_accounts` mà không làm vỡ 5 nhóm bảng này.

---

## 5. Quản lý Dữ liệu Lịch sử & Realtime (RAM vs SQLite HDD — Không dùng Redis)

- **Không dùng Redis:** App chạy 1 tiến trình Rust trên Desktop/Server; chia sẻ `Arc` trên RAM nhanh hơn Redis rất nhiều và không cần cài service ngoài.
- **Chuỗi nến `1m` (`MarketSeriesStore` trên RAM, khóa theo `spec_id`):**
  - Warmup đọc SQLite `base_candles` **1 lần lúc khởi động** (hoặc khi cần cửa sổ Train dài hơn bộ đệm RAM).
  - Nến `1m` mới đóng ➔ đẩy vào RAM trước ➔ báo tới các `AssetActor` dùng chung `spec_id`, đồng thời ghi nền xuống SQLite qua `DbWorkerHandle`.
  - Khi tới lượt **GA Optimizer (`ProspectorRunner`)** ➔ lấy thẳng lát cắt `Arc<[Candle]>` từ RAM (tránh đọc lại 57k dòng SQLite từ đĩa).
- **Dữ liệu Realtime tốc độ cao (`MarkPrice`, `Bid/Ask`, `BookTicker`):**
  - Dùng kênh **giữ giá trị mới nhất (`tokio::sync::watch` / Atomic — bỏ tick cũ)**, không dùng hàng đợi FIFO (`mpsc`) để Trailing SL không bao giờ kéo bằng giá trễ từ vài giây trước khi mạng lag.

---

## 6. Quản lý Rate Limit Độc Lập Từng Sàn + Giám Sát Từ Trung Tâm

- **Không dùng Middleware ngoài (Nginx/Redis/Proxy):** Dùng **In-Process Client Gateway (`RateLimitPort`)** bọc ngay trước cửa gửi mạng của mỗi Connector.
- **Registry độc lập tại Trung tâm điều phối (`EngineController` / `ConnectorHub`):**
  - Lưu bản đồ `HashMap<RateLimitScope, Arc<dyn RateLimitPort>>`:
    - *Binance:* `BinanceWeightLimiter` đếm theo Weight/phút (`2400/phút` theo IP/tài khoản).
    - *cTrader:* `CTraderTokenBucket` đếm theo Request/giây (`50/s` thường, `5/s` historical theo Connection/App).
  - **Cô lập lỗi:** Sàn này đầy quota tự ngủ/giảm tốc riêng, **không làm chậm các sàn khác**.
  - **2 Làn ưu tiên:** Làn Khẩn cấp (`Close` / đặt SL bảo vệ lần đầu) đi trước; Làn Nền (`GapFiller`, `HistoricalSync`, giãn Debounce Trailing SL) tự lùi khi tải vượt `70% / 85%`.
  - **Trung tâm chỉ giám sát:** Đọc `% tải` từ từng Limiter để hiển thị UI và kích hoạt cầu dao tạm dừng sync khi gặp `429 / 418`.

---

## 📌 Việc Cần Nghiên Cứu & Chốt Tiếp Khi Quay Lại Chủ Đề Này
1. Thử nghiệm thực tế **cTrader Open API** (`connect_read_only` lấy `Trendbars M1` + `SpotEvent` + đo rate limit thật) bằng tài khoản Demo.
2. Nghiên cứu đặc thù dữ liệu **Forex / Chứng khoán** trước khi test Walk-Forward trên `Helios` (tác động của `Spread` biến thiên, giờ nghỉ phiên, `Swap`, cặp chéo).
3. Chốt chi tiết cấu trúc `BrokerProfile` & cơ chế lưu/làm mới OAuth token trong `broker_accounts`.

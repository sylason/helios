# 🚀 Tổng Quan & Bản Đồ Phụ Thuộc: Tối Ưu Hóa Toàn Diện Lõi `ferro_trade`

> [!NOTE]
> **Trạng thái tài liệu:** **Working Notes (Bản nháp thảo luận — còn điều chỉnh nhiều)**  
> - **Nguồn đối chiếu:** Kiểm toán trực tiếp mã nguồn `.rs` hiện hành của `ferro_trade` (ngày 2026-11-19), **không dựa vào tài liệu cũ**.
> - **Phạm vi:** Toàn bộ lõi thực thi `ferro_trade` (`Cargo.toml`, `ferro_trade_derive`, `backtest/`, `broker/`, `data/`, `indicators/`, `stats/`, `strategies/`, `utils/`, `logger.rs`).
> - **Ngoài phạm vi hiện tại:** Bỏ qua `src/optimizer/*` và bỏ qua các vấn đề Parity / Độ chính xác khớp lệnh.

---

## 🗺️ Bức Tranh Toàn Cảnh (Xếp Theo Tần Suất Chạy)

| Tầng | Chạy bao nhiêu lần? | Tổng số điểm nghẽn chính | Tác hại lớn nhất | Tài liệu chi tiết |
| :--- | :--- | :---: | :--- | :--- |
| **1. Macro DNA & Cache Hit (`init`)** | **Mọi cá thể GA** (hàng chục nghìn lần) | **7 điểm** | Clone `Vec`, parse lại Enum/String, tranh chấp `RwLock`/`SipHash`, quét lại `NaN` | [01_bottlenecks_init_cache_macro.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/01_bottlenecks_init_cache_macro.md) |
| **2. Vòng Lặp Khớp Lệnh (`Broker`/`Engine`)** | **Mọi thanh nến** (`43.200+` lần/cá thể) | **11 điểm** | Chia số thực vô ích, đảo `Order` SL/TP mỗi nến, đọc `Atomic`, cấp phát `Vec`/`String` | [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md) |
| **3. Động Cơ Thống Kê (`Stats`)** | **Cuối mỗi lần backtest** | **7 điểm** | Đọc thừa 99,9% `equity_curve`, quét kép `timestamps`, `CAGR` kéo theo `ln`/`powf` | [03_bottlenecks_stats_engine.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/03_bottlenecks_stats_engine.md) |
| **4. Chỉ Báo & MTF (`Indicators`)** | **Khi Cache Miss / Quét chu kỳ mới** | **6 điểm** | 2 hàm vẫn $O(N \times P)$, phình RAM MTF gấp nhiều lần, cấp phát mảng nháp thừa | [04_bottlenecks_indicators_and_mtf.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/04_bottlenecks_indicators_and_mtf.md) |
| **5. Build, Allocator, Nạp Dữ Liệu** | **Lúc build & khởi tạo** | **5 điểm** | Chưa gắn `mimalloc`, `.cargo` bị bỏ qua ở crate ngoài, resample còn qua Polars | [05_bottlenecks_build_data_logging.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/05_bottlenecks_build_data_logging.md) |

---

## 🧩 Bản Đồ Phần Độc Lập vs. Phần Đan Xen

```mermaid
flowchart LR
    subgraph ISO ["🟢 ĐỘC LẬP (Sửa lẻ từng cụm, không đụng nhau)"]
        B1["Build / Cargo / mimalloc"]
        B2["Logger & Notification"]
        B3["DNA Macro (ferro_trade_derive)"]
        B4["CSV Load & fast_resample_ohlcv"]
        B5["Từng hàm trong calculate/bulk.rs"]
        B6["Động cơ Stats (stats/*)"]
    end

    subgraph COUPLED_A ["🟡 ĐAN XEN NHÓM A: Đường Khởi Tạo & Cache"]
        A1["GlobalCache (moka + RwLock)"]
        A2["InitContext & IndicatorManager"]
        A3["CacheKey / BulkIndicatorFactory"]
        A4["helios callers (nếu đổi API)"]
        A1 <--> A2 <--> A3 -.-> A4
    end

    subgraph COUPLED_B ["🔴 ĐAN XEN NHÓM B: Vòng Lặp Khớp Lệnh"]
        E1["Backtest::run_logic & EarlyTermination"]
        E2["Broker::next / process_orders"]
        E3["Order / Trade / RiskPolicy"]
        E4["DataView (Atomic & Double-Arc)"]
        E1 <--> E2 <--> E3 <--> E4
    end
```

### Quy tắc cắt ranh giới (Anti-Chaos Boundary)
- **Nhóm Xanh (🟢):** Đứng riêng biệt; chỉ cần giữ nguyên chữ ký hàm bên ngoài là không làm ảnh hưởng module khác.
- **Nhóm Vàng (🟡) & Đỏ (🔴):** Đan xen chặt với nhau $\rightarrow$ bắt buộc đi **từ ngoài vào trong** (giữ nguyên hành vi bên ngoài trước, sau đó mới đổi cấu trúc dữ liệu lõi bên trong), hoàn thành 1 bước phải chạy kiểm thử khóa chốt trước khi sang bước kế.

---

## 📂 Mục Lục Bộ Notes (`optimize_ferro_trade/`)

0. [**ROADMAP_AND_PROGRESS.md**](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/ROADMAP_AND_PROGRESS.md) — **Bảng Giám Sát Tiến Độ Tổng Thể 13 Bước (Step 0 $\to$ Step 12)** & hồ sơ đo đạc thực nghiệm.
1. [00_overview_and_dependency_map.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/00_overview_and_dependency_map.md) — Bức tranh toàn cảnh & bản đồ phụ thuộc (file này).
2. [01_bottlenecks_init_cache_macro.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/01_bottlenecks_init_cache_macro.md) — Nhóm 1: Macro DNA, `GlobalCache`, `InitContext` & `IndicatorManager`.
3. [02_bottlenecks_broker_and_hotloop.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/02_bottlenecks_broker_and_hotloop.md) — Nhóm 2: Vòng lặp khớp lệnh `Backtest` & `Broker`.
4. [03_bottlenecks_stats_engine.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/03_bottlenecks_stats_engine.md) — Nhóm 3: Động cơ thống kê (`stats/*`).
5. [04_bottlenecks_indicators_and_mtf.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/04_bottlenecks_indicators_and_mtf.md) — Nhóm 4: Kho MTF & các hàm chỉ báo (`indicators/*`).
6. [05_bottlenecks_build_data_logging.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/05_bottlenecks_build_data_logging.md) — Nhóm 5: Hạ tầng Build, `mimalloc`, CSV, Resample, Logger & Notification.
7. [06_baby_step_roadmap_9_steps.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/06_baby_step_roadmap_9_steps.md) — Kế hoạch 9 Baby Steps nền tảng & phân tích ranh giới.
8. [07_advanced_architecture_and_crates.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/07_advanced_architecture_and_crates.md) — Kiến trúc nâng cao (`BacktestWorkspace`, `OnlineStats`, `SinglePosition`, `ActiveTrade`/`OhlcBar`, `Native-TF` `MtfSeries`, Bộ đếm Hit/Miss `GlobalCache` & 6 Tầng Checklist Hiệu Năng).
9. [TODO.md](file:///e:/Projects/Automations/trading_backtest/strategies_backtests/helios/docs/00_notes/optimize_ferro_trade/TODO.md) — Checklist công việc theo từng Baby Step (Step 0 $\to$ Step 12) & danh sách test kiểm chứng.

# 🏗️ BẢN THẢO KIẾN TRÚC MỚI HELIOS V3 (TEMPORARY STRUCTURE NOTES)

Tài liệu phác thảo cấu trúc module phân tầng chuẩn mực cho `strategies_backtests/helios/src/`, bảo đảm nguyên tắc Single Responsibility Principle (SRP), Clean Code, và Idiomatic Rust.

---

## 🗂️ SƠ ĐỒ CẤU TRÚC THƯ MỤC & MODULE

```text
strategies_backtests/helios/src/
├── lib.rs                               # Entry point xuất khẩu public API cho ferro_trade & trading_bot
├── types/                               # 📦 TẦNG 0: ĐỊNH NGHĨA DỮ LIỆU & TYPE SYSTEM
│   ├── mod.rs                           # Export Signal, Direction, PlaybookId, RegimeType
│   ├── market.rs                        # Candle, Timeframe, MTF types
│   └── dna.rs                           # DnaMappable trait & Vector gene mapping
│
├── sensors/                             # 📡 TẦNG 1: CẢM BIẾN DỮ LIỆU ĐA KHUNG THỜI GIAN (MTF)
│   ├── mod.rs                           # SensorManager: Đảm bảo Warmup & nạp nến
│   ├── indicators.rs                    # KAMA, BBands, ATR, MFI, Stoch (Tính toán thô)
│   └── normalizer.rs                    # Z-Score, Tanh scaling, Percentile (Phi thứ nguyên)
│
├── matrix/                              # 🧭 TẦNG 2: BẢN ĐỒ TRẠNG THÁI THỊ TRƯỜNG (MARKET REGIMES)
│   ├── mod.rs                           # MarketMatrix: Tính toán trạng thái toàn cục
│   ├── regime.rs                        # Trend, Squeeze, Volatility, Choppy, Chaos Index
│   └── config.rs                        # MatrixConfig & DNA hyperparams
│
├── scanners/                            # 🔍 TẦNG 3: BỘ QUÉT TÍN HIỆU CƠ HỘI (CHỈ QUAN SÁT & CHẤM ĐIỂM)
│   ├── mod.rs                           # Scanner trait & ScannerRegistry
│   ├── trend_pb.rs                      # Thuận xu hướng hồi quy (Trend Pullback)
│   ├── reversal.rs                      # 🎯 Cạn kiệt xu hướng (Mean Reversion)
│   ├── absorption.rs                    # 🎯 Hấp thụ khối lượng / thanh khoản
│   ├── momentum_ignition.rs             # Đột phá xung lực nến
│   ├── range_osc.rs                     # Dao động vùng biên hẹp
│   └── anomaly.rs                       # Dị thường giá & thanh khoản cực hạn
│
├── arbiter/                             # ⚖️ TẦNG 4: TÒA ÁN PHÂN XỬ & ĐẤU THẦU TÍN HIỆU (ARBITRATION)
│   ├── mod.rs                           # SignalArbiter: Đấu thầu điểm tự tin EV
│   ├── confidence.rs                    # Hai trụ cột (Động Lượng + Biên Độ Bền Vững)
│   ├── gatekeeper.rs                    # Chốt chặn vĩ mô, lọc nhiễu trước đấu thầu
│   └── conflict.rs                      # Inter-bar Flip-Flop Guard, giải quyết xung đột Long/Short
│
├── risk/                                # 🛡️ TẦNG 5: QUẢN TRỊ RỦI RO & BẢO TOÀN VỐN (CAPITAL DEFENSE)
│   ├── mod.rs                           # RiskManager: Điều phối bảo vệ vị thế
│   ├── sizing.rs                        # Dynamic Leverage, Position Size, MMR Guard
│   ├── trailing.rs                      # Trailing SL đám mây, Monotonic Ratchet Guard
│   └── stagnant.rs                      # Stagnant Capital Release (Giải phóng vốn ngâm)
│
└── telemetry/                           # 📊 TẦNG PHỤ TRỢ: QUAN SÁT & TRUY VẾT HÀNH VI
    ├── mod.rs
    ├── cards.rs                         # Order Approved / Veto Cards
    └── defense_ledger.rs                # Sổ cái phòng ngự (SL hits, Trailing updates)
```

---

## 🧭 PHÂN ĐỊNH TRÁCH NHIỆM 6 TẦNG KIẾN TRÚC

1. **Tầng 0 (`types/`):** Hệ thống kiểu dữ liệu bất biến, Data Transfer Objects (DTOs), trait `DnaMappable` và định nghĩa Enum.
2. **Tầng 1 (`sensors/`):** Quản lý nạp nến đa khung, khởi tạo chỉ báo thô và module toán học chuẩn hóa phi thứ nguyên.
3. **Tầng 2 (`matrix/`):** Tổng hợp trạng thái toàn cục (Regimes: Trending, RangeBound, Breakout, Chaos) cung cấp cho các tầng trên.
4. **Tầng 3 (`scanners/`):** 6 Tactical Scanners độc lập — **Chỉ quan sát thị trường và chấm điểm tự tin phi thứ nguyên**, không ra quyết định mua/bán.
5. **Tầng 4 (`arbiter/`):** Tiếp nhận Regime và tín hiệu scanners, thực thi **Structural Eligibility Gate** (khóa/mở playbook theo regime) và tổ chức đấu thầu tín hiệu (Two-Stage Auction).
6. **Tầng 5 (`risk/`):** Quản trị vốn, tính toán Sizing an toàn với MMR, giám sát Trailing Stop Loss đám mây và ngắt mạch (Circuit Breaker / Post-SL Cooldown).
7. **Tầng phụ trợ (`telemetry/`):** Truy vết minh bạch mọi quyết định (Approved/Veto Cards, Defense Ledger).

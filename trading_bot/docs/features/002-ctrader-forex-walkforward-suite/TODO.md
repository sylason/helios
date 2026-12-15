# 📋 TODO: Giai Đoạn 1 (PaperTrader FX Fix) & Giai Đoạn 2 (`002-ctrader-forex-walkforward-suite`)

> **Tài liệu kỹ thuật:** [`design.md`](./design.md)  
> **Thứ tự ưu tiên đã chốt:** Hoàn tất Giai đoạn 1 (`PaperTrader`) → Hoàn tất Giai đoạn 2 (cTrader util + Suite Multi-Market Forex/Crypto + `ProspectorRunner` cash parity) → Báo cáo & hỏi thời điểm quay lại 3 tầng Helios (`A-B-C`).

---

## ✅ GIAI ĐOẠN 1: Sửa Lỗi Tính PnL / Commission / ROE Đa Tài Sản trong `PaperTrader`

- [x] **P1-01:** Tạo helper chuẩn DRY trên [`paper_trader.rs`](../../../bot_engine/src/execution/paper_trader.rs): `position_value_multiplier()`, `position_notional_at(price)`, `position_margin_used()`.
- [x] **P1-02:** Áp dụng đồng bộ vào `get_unrealized_pnl`, `close_position` (`exit_value` & `margin_used`), `log_open_position`, và `open_position`.
- [x] **P1-03:** Viết 2 unit tests `test_paper_trader_forex_eurusd_contract_size_pnl_commission_roe` & `test_paper_trader_forex_gbpjpy_cross_quote_conversion` và chạy `cargo test --lib execution` (**70 passed, 0 failed, 1 ignored**).

---

## ✅ GIAI ĐOẠN 2: Utility cTrader Historical API & Multi-Market Walk-Forward Suite

### Nhóm A — `ProspectorRunner` Initial Cash Parity & Dependency
- [x] **P2-01:** Thêm `tokio-tungstenite = { version = "0.26", features = ["rustls-tls-native-certs"] }` vào `[dev-dependencies]` trong `trading_bot/bot_engine/Cargo.toml` (khớp `Cargo.lock`, không phình binary thư viện chính).
- [x] **P2-02:** Thêm `run_optimization_cycle_range_for_strategy_with_cash(..., initial_cash_override: Option<f64>)` và `resolve_effective_initial_cash(...)` trong `src/optimizer/prospector_runner.rs` để GA Backtest, WFE Gate và IS Breakdown nhận đúng `initial_cash` theo từng market/case.

### Nhóm B — Adapter Lịch Sử cTrader (`examples/common/ctrader_client.rs` & `.env.example`)
- [x] **P2-03:** Tạo `examples/.env.example` ghi rõ các biến `CTRADER_ENV`, `CTRADER_CLIENT_ID`, `CTRADER_CLIENT_SECRET`, `CTRADER_ACCESS_TOKEN`, `CTRADER_ACCOUNT_ID`, `CTRADER_BROKER_ID`, `CTRADER_RATE_LIMIT_MS`.
- [x] **P2-04:** Viết `examples/common/ctrader_client.rs`:
  - Kết nối WebSocket JSON (`5036`), xử lý `HeartbeatEvent (51)`, `ErrorRes (50 / 2142)`, Auth 2 tầng (`2100 -> 2101`, `2102 -> 2103`).
  - Cài đặt `CtraderRateLimiter` (pacer `<= 4 req/s < 5 req/s` + exponential backoff trên lỗi rate-limit).
  - Hàm thuần giải mã `ProtoTrendbar` (`low + deltaOpen/High/Low/Close` chia `100_000.0`, làm tròn `digits`, `utcTimestampInMinutes * 60_000`) & chuyển đổi `ProtoOASymbol` (`lotSize / 100.0`, `minVolume / lotSize`, `stepVolume / lotSize`, `tick_size`) sang `AssetSpec`.
  - Tải lịch sử phân trang chunk `<= 6 ngày`, chịu lỗi khoảng nghỉ cuối tuần FX, hỗ trợ `ensure_history_and_fill_gap` ghi vào `SqliteStore`, và tự tính `quote_to_account_rate` qua `USDJPY` cho `GBPJPY`.
- [x] **P2-05:** Viết 5 unit tests nội bộ cho giải mã `ProtoTrendbar`, `ProtoOASymbol -> AssetSpec`, tính `quote_to_account_rate`, chia chunk `<= 6 ngày`, rate-limit wait, và validate `.env` fail-closed.

### Nhóm C — Multi-Market Suite Config & `walk_forward_smart_seed.rs`
- [x] **P2-06:** Nâng cấp `examples/common/suite_config.rs`: chuẩn hóa `CryptoFutures` (`"crypto_futures"` + alias `"futures"`/`"binance_futures"`), bật `MarketKind::ForexCtrader.is_supported()`, thêm `market_enabled`, `market_defaults`, CLI `--market`, giải quyết độ ưu tiên `CLI > case > market_defaults > defaults`.
- [x] **P2-07:** Cập nhật `examples/suites/suite_quick.json` & `suite_full.json`: chuyển `market` sang `"crypto_futures"` cho `ETHUSDT / ADAUSDT / WIFUSDT` và bổ sung `EURUSD / GBPUSD / GBPJPY` + `market_defaults.forex_ctrader` (`initial_cash: 5000.0`, `leverage: 20.0`, `commission_rate: 0.000035`, `fractional_unit: 0.01`). Mặc định `market_enabled: { crypto_futures: true, forex_ctrader: false }`.
- [x] **P2-08:** Nối `walk_forward_smart_seed.rs` phân luồng Binance vs cTrader theo `cfg.market`, truyền `Some(cfg.initial_cash)` vào `ProspectorRunner`, và gỡ `PARITY WARNING` giả.

### Nhóm D — Kiểm Chứng (Verification Gate)
- [x] **P2-09:** Chạy `cargo test --lib` (**163 passed; 0 failed; 1 ignored**) và `cargo test --example walk_forward_smart_seed` (**10 passed; 0 failed**).
- [x] **P2-10a:** Chạy `--dry-run` với mặc định (`crypto_futures` 3 cases), `--market forex` (`EURUSD, GBPUSD, GBPJPY` 3 cases), và `--market crypto_futures,forex --only ETHUSDT,EURUSD` (2 cases) — pass 100%.
- [ ] **P2-10b (Chờ Token `.env` từ User):** Điền `CTRADER_CLIENT_ID`, `CTRADER_CLIENT_SECRET`, `CTRADER_ACCESS_TOKEN`, `CTRADER_ACCOUNT_ID` vào `examples/.env` rồi chạy thử `cargo run --example walk_forward_smart_seed -- --market forex --only EURUSD` để kiểm chứng kéo nến Demo thật từ Spotware.

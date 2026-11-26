# 🗄️ ĐẶC TẢ MODELS & SQLITE SCHEMA (`bot_engine` — CHỦ ĐỀ 4)

> **Trạng thái:** ✅ ĐÃ CHỐT THIẾT KẾ CỐT LÕI (Bản nháp nghiên cứu — sẵn sàng mở rộng khi bổ sung sàn Forex)
> **Nguyên tắc:**
> 1. **Universal Core + `extras_json`:** Mọi trường chung của mọi sàn tài chính (Crypto, Forex, CFD) đặt ở cột chính; thông số dị biệt từng sàn đặt trong JSON mở rộng.
> 2. **KHÔNG cần viết script Migrate phức tạp:** Dữ liệu chủ yếu phục vụ nghiên cứu & cache trượt 30 ngày. Dùng `PRAGMA user_version` — khi thay đổi cấu trúc bảng, tự động `DROP & CREATE` sạch sẽ và tải lại từ API.
> 3. **Hoãn `trade_history` (YAGNI):** Sàn đã lưu lịch sử giao dịch; chỉ bổ sung khi triển khai tính năng báo cáo thuế.

---

## Danh Sách Tài Liệu Spec Models

| File | Các Model bên trong | Lưu trữ |
| :--- | :--- | :--- |
| [`01_asset_key_and_exchange_spec.md`](./01_asset_key_and_exchange_spec.md) | `AssetKey` (bộ 5 khóa chính), `ExchangeAccountInfo`, `AssetSpec` | RAM + Cache SQLite (`asset_specs`) |
| [`02_market_data_and_dna.md`](./02_market_data_and_dna.md) | `Candle` (`candles_1m`), `SubTickSeries (1s)` (tạm/OOS), `OptimizedDna` (`optimized_dna`) | SQLite + Cache đĩa tạm (TTL) |
| [`03_position_and_capital.md`](./03_position_and_capital.md) | `ActivePosition` (3 struct con chống trùng tên), `AssetCapitalLedger` | SQLite (`active_positions`, `asset_capital_ledger`) |

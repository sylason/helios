# 🗂️ MỤC LỤC BỘ 9 PLAN ĐỘC LẬP — TÁI CẤU TRÚC `bot_engine` (SẴN SÀNG CHO `/swarm-planner` & `/swarm`)

> **Trạng thái:** 🟢 `PLAN 02`, `PLAN 03`, `PLAN 10 (Part A+B)` ĐÃ XONG | 🟡 **ĐANG BẮT ĐẦU LỘ TRÌNH 4 CHẶNG SẠCH** (không chắp vá đồ tạm) tại [`001-unified-multi-venue-core/tasks.md`](../../features/001-unified-multi-venue-core/tasks.md)!

---

## 📊 Sơ Đồ Phụ Thuộc & Phân Wave Song Song (Zero File-Collision)

```mermaid
flowchart TD
    P1["Wave 0: PLAN 01 - PaperEngine Peak Hotfix & Liquidation"]
    P2["Wave 1: PLAN 02 - 6 Models Đa Sàn + FNV-1a + DbWorker WAL"]
    P3["Wave 1: PLAN 03 - mimalloc + ResourceConfig + OptimizerScheduler + MemoryGuard"]
    P4["Wave 2: PLAN 04 - ferro_trade + helios 5-Gate Risk 1s & Strategy Trait"]
    P6["Wave 2: PLAN 06 - 4 Hexagonal Ports + ExchangeOrderQueue + WeightMonitor + Bus"]
    P5["Wave 3: PLAN 05 - continuousKlines 1s Cache TTL + OOS walk_forward_smart_seed"]
    P7["Wave 3: PLAN 07 - Adopt & Protect + SlUpdateState + Zero Naked SL + Live 1s"]
    P8["Wave 3: PLAN 08 - WsManager Heartbeat/Reconnect + MarkPrice 1s + GapFiller"]
    P9["Wave 3: PLAN 09 - Giao tiếp AssetActor <-> StrategyBridge <-> Helios (6-Branch Loop)"]

    P1 --> P5
    P2 --> P4
    P2 --> P6
    P2 --> P8
    P3 --> P9
    P4 --> P5
    P4 --> P7
    P4 --> P9
    P6 --> P7
    P6 --> P8
    P6 --> P9
```

---

## 📋 Danh Sách Đầy Đủ 9 Plan Độc Lập

| Wave | Plan | Chủ đề tương ứng | File Plan chi tiết |
| :---: | :--- | :--- | :--- |
| **Wave 0** | **Plan 01** | Chủ đề 2 (Phần A — Vá nóng ưu tiên) | [`PLAN_01_PAPER_ENGINE_HOTFIX_AND_LIQUIDATION.md`](./PLAN_01_PAPER_ENGINE_HOTFIX_AND_LIQUIDATION.md) |
| **Wave 1** | **Plan 02** | Chủ đề 4 (Models & SQLite) + Chủ đề 5 (`DbWorker`) | [`PLAN_02_CORE_MODELS_AND_SQLITE_SCHEMA.md`](./PLAN_02_CORE_MODELS_AND_SQLITE_SCHEMA.md) |
| **Wave 1** | **Plan 03** | Chủ đề 5 (RAM/CPU động, `mimalloc`, `OptimizerScheduler`, `MemoryGuard`) | [`PLAN_03_RESOURCE_GUARD_AND_OPTIMIZER_SCHEDULER.md`](./PLAN_03_RESOURCE_GUARD_AND_OPTIMIZER_SCHEDULER.md) |
| **Wave 2** | **Plan 04** | Chủ đề 2 (Phần B) + Chủ đề 6 (Phần lõi `ferro_trade` + `helios`) | [`PLAN_04_HELIOS_RISK_1S_AND_CLEAN_CONTRACT.md`](./PLAN_04_HELIOS_RISK_1S_AND_CLEAN_CONTRACT.md) |
| **Wave 2** | **Plan 06** | Chủ đề 1 (Lỗ hổng 3–4) + Chủ đề 3 (Phần A — Ports, Queue, Weight, Bus) | [`PLAN_06_HEXAGONAL_PORTS_AND_ORDER_QUEUE.md`](./PLAN_06_HEXAGONAL_PORTS_AND_ORDER_QUEUE.md) |
| **Wave 3** | **Plan 05** | Chủ đề 2 (Phần C — `continuousKlines 1s` OOS + A/B test) | [`PLAN_05_SUBTICK_1S_OOS_CACHE_AND_WALKFORWARD.md`](./PLAN_05_SUBTICK_1S_OOS_CACHE_AND_WALKFORWARD.md) |
| **Wave 3** | **Plan 07** | Chủ đề 3 (Phần B — An toàn tiền thật Live + `Adopt & Protect` + Live `1s`) | [`PLAN_07_LIVE_EXECUTION_SAFETY_AND_ADOPT_PROTECT.md`](./PLAN_07_LIVE_EXECUTION_SAFETY_AND_ADOPT_PROTECT.md) |
| **Wave 3** | **Plan 08** | Chủ đề 3 (Phần C — `WsManager` Heartbeat/Reconnect + `GapFiller`) | [`PLAN_08_WS_RESILIENCE_AND_GAP_FILLER.md`](./PLAN_08_WS_RESILIENCE_AND_GAP_FILLER.md) |
| **Wave 3** | **Plan 09** | Chủ đề 6 (Trọn bộ giao tiếp `AssetActor ↔ StrategyBridge ↔ Helios`) | [`PLAN_09_STRATEGY_BRIDGE_AND_ACTOR_WIRING.md`](./PLAN_09_STRATEGY_BRIDGE_AND_ACTOR_WIRING.md) |
| **Wave 4** | **Plan 10** | Nhóm 4 (`PriorityOptQueue` 100+ assets, Fast Chunked OOS, Re-Opt 12h–24h, In-Memory Slice) | [`PLAN_10_FAST_WALKFORWARD_AND_PRIORITY_OPT_QUEUE.md`](./PLAN_10_FAST_WALKFORWARD_AND_PRIORITY_OPT_QUEUE.md) |

---

## 📚 Tài Liệu Nghiên Cứu Nguồn Đã Hoàn Tất (Chủ Đề 1–6)

- Chủ đề 1: [`Description.md`](../../Description.md) & [`logic_flow.md`](../../logic_flow.md)
- Chủ đề 2 & 6: [`TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md`](../TOPIC_2_6_REALTIME_TRAILING_AND_CONTRACT.md)
- Chủ đề 3: [`TOPIC_3_MULTI_BROKER_ARCHITECTURE.md`](../TOPIC_3_MULTI_BROKER_ARCHITECTURE.md)
- Chủ đề 4: [`specs/models/README.md`](../specs/models/README.md)
- Chủ đề 5: [`TOPIC_5_MEMORY_CPU_ANTI_BSOD.md`](../TOPIC_5_MEMORY_CPU_ANTI_BSOD.md)

---

## 🔄 Trạng Thái Kế Hoạch Hiện Hành — Lộ Trình 4 Chặng Sạch (0% Chắp Vá)

| Chặng | Phạm vi hợp nhất & Plan liên quan | Kết quả dứt điểm khi xong chặng |
| :---: | :--- | :--- |
| **Đã xong** | **Plan 02, Plan 03, Plan 10 (Part A+B)** | Models đa sàn v2, `DbWorkerHandle`, `OptimizerScheduler`, `MemoryGuard`, `PriorityOptQueue`, `evaluate_oos_chunk` |
| **Chặng 1** *(Bắt đầu ngay)* | [`001.../tasks.md#CHẶNG-1`](../../features/001-unified-multi-venue-core/tasks.md) *(xóa `MarketFilter` & `margin_rate`, gộp Cụm 1 `PLAN 01`)* | Toàn `bot_engine` (`src/` + `examples/`) sạch 100% `MarketFilter` & `margin_rate` ➔ dùng duy nhất `AssetSpec`, `trading_leverage: u32`, 1 hàm Sizing, `OrderExecutionOutcome`, đóng về Flat chờ nến sau |
| **Chặng 2** | [`001.../tasks.md#CHẶNG-2`](../../features/001-unified-multi-venue-core/tasks.md) *(5 bảng DB sạch + Repo + `PriorityOptQueue`)* | Xóa `candles_1m` / `optimized_params` / `active_algo_orders` cũ ➔ dùng 5 bảng (`UPSERT` + `RESTRICT`) & `DbWorkerHandle`; **mở khóa sạch `OPT:Optimizer` Phase 3** |
| **Chặng 3** | **Plan 01 (Cụm 2–4) + Plan 06 + Plan 07** | Bỏ bug `b.cw`, dựng **4 Ports** + `WalletTreasury` + `Serial Entry Queue` + `PaperTrader` đủ Cụm 2–4 + `Adopt & Protect` + Live `1s` |
| **Chặng 4** | **Plan 04 + Plan 05 + Plan 08 + Plan 09** | `StrategyBridge` bỏ `HeliosConfigV3`/`Cooldown`, Risk `1s` dùng chung, `WsManager` GapFiller, `1s` OOS |

use crate::data_engine::sqlite_impl::SqliteStore;
use crate::models::asset_key::AssetKey;
use crate::models::error::BotError;
use crate::models::models::{Candle, OptimizedDna, OptimizedDnaRecord};
use crate::models::position_state::{ActivePosition, AssetCapitalLedger};
use crate::models::repository::{CandleRepository, StrategyRepository};
use async_trait::async_trait;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tokio::sync::{mpsc, oneshot};
use tracing::{error, info};

const DEFAULT_DB_QUEUE_CAPACITY: usize = 1024;

/// Các lệnh bất đồng bộ gửi tới luồng nền chuyên dụng `bot-db-worker`.
pub enum DbCommand {
    SaveCandle {
        candle: Candle,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    SaveCandles {
        candles: Vec<Candle>,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    LoadCandles {
        symbol: String,
        start: i64,
        end: i64,
        reply: oneshot::Sender<Result<Vec<Candle>, BotError>>,
    },
    GetLatestCandle {
        symbol: String,
        reply: oneshot::Sender<Result<Option<Candle>, BotError>>,
    },
    GetOldestCandle {
        symbol: String,
        reply: oneshot::Sender<Result<Option<Candle>, BotError>>,
    },
    CountCandles {
        symbol: String,
        reply: oneshot::Sender<Result<usize, BotError>>,
    },
    CleanupOldData {
        older_than: i64,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    SaveBestDna {
        dna: OptimizedDna,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    SaveBestDnaRecord {
        record: OptimizedDnaRecord,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    LoadBestDna {
        symbol: String,
        strategy_id: String,
        reply: oneshot::Sender<Result<Option<OptimizedDna>, BotError>>,
    },
    LoadBestDnaChecked {
        symbol: String,
        strategy_id: String,
        expected_sig: Option<u64>,
        expected_width: Option<usize>,
        reply: oneshot::Sender<Result<Option<OptimizedDnaRecord>, BotError>>,
    },
    SaveActivePosition {
        position: ActivePosition,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    LoadActivePosition {
        key: AssetKey,
        reply: oneshot::Sender<Result<Option<ActivePosition>, BotError>>,
    },
    DeleteActivePosition {
        key: AssetKey,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    SaveCapitalLedger {
        ledger: AssetCapitalLedger,
        reply: oneshot::Sender<Result<(), BotError>>,
    },
    LoadCapitalLedger {
        key: AssetKey,
        reply: oneshot::Sender<Result<Option<AssetCapitalLedger>, BotError>>,
    },
    RunDailyMaintenance {
        retention_days: u64,
        reply: oneshot::Sender<Result<usize, BotError>>,
    },
    Shutdown {
        reply: oneshot::Sender<Result<(), BotError>>,
    },
}

/// Handle giao tiếp non-blocking với OS thread SQLite chuyên dụng (`bot-db-worker`).
/// Mọi lệnh SQLite I/O đều chạy tuần tự trên OS thread riêng, tuyệt đối không block luồng Tokio.
#[derive(Clone)]
pub struct DbWorkerHandle {
    tx: mpsc::Sender<DbCommand>,
    join_handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl DbWorkerHandle {
    /// Khởi chạy `bot-db-worker` với `SqliteStore` và dung lượng hàng đợi mặc định (`1024`).
    pub fn new(store: Arc<SqliteStore>) -> Result<Self, BotError> {
        Self::with_capacity(store, DEFAULT_DB_QUEUE_CAPACITY)
    }

    /// Mở `SqliteStore` tại `db_path` và khởi chạy `bot-db-worker`.
    pub fn open(db_path: &str) -> Result<Self, BotError> {
        let store = Arc::new(SqliteStore::new(db_path)?);
        Self::new(store)
    }

    /// Khởi chạy `bot-db-worker` với dung lượng hàng đợi `capacity` tùy chỉnh.
    pub fn with_capacity(store: Arc<SqliteStore>, capacity: usize) -> Result<Self, BotError> {
        let (tx, mut rx) = mpsc::channel::<DbCommand>(capacity.max(1));

        let handle = std::thread::Builder::new()
            .name("bot-db-worker".into())
            .spawn(move || {
                info!("🧵 bot-db-worker OS thread started");
                while let Some(cmd) = rx.blocking_recv() {
                    if !execute_command(&store, cmd) {
                        break;
                    }
                }
                info!("🧵 bot-db-worker OS thread stopped cleanly");
            })
            .map_err(|e| {
                BotError::DatabaseError(format!("Failed to spawn bot-db-worker thread: {}", e))
            })?;

        Ok(Self {
            tx,
            join_handle: Arc::new(Mutex::new(Some(handle))),
        })
    }

    async fn dispatch<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<Result<T, BotError>>) -> DbCommand,
    ) -> Result<T, BotError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        let cmd = build(reply_tx);
        self.tx.send(cmd).await.map_err(|_| {
            BotError::DatabaseError("DbWorker channel closed; worker thread terminated".to_string())
        })?;
        reply_rx.await.map_err(|_| {
            BotError::DatabaseError("DbWorker dropped response channel unexpectedly".to_string())
        })?
    }

    pub async fn save_candle(&self, candle: Candle) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::SaveCandle { candle, reply })
            .await
    }

    pub async fn save_candles(&self, candles: Vec<Candle>) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::SaveCandles { candles, reply })
            .await
    }

    pub async fn load_candles(
        &self,
        symbol: impl Into<String>,
        start: i64,
        end: i64,
    ) -> Result<Vec<Candle>, BotError> {
        let symbol = symbol.into();
        self.dispatch(|reply| DbCommand::LoadCandles {
            symbol,
            start,
            end,
            reply,
        })
        .await
    }

    pub async fn get_latest_candle(
        &self,
        symbol: impl Into<String>,
    ) -> Result<Option<Candle>, BotError> {
        let symbol = symbol.into();
        self.dispatch(|reply| DbCommand::GetLatestCandle { symbol, reply })
            .await
    }

    pub async fn get_oldest_candle(
        &self,
        symbol: impl Into<String>,
    ) -> Result<Option<Candle>, BotError> {
        let symbol = symbol.into();
        self.dispatch(|reply| DbCommand::GetOldestCandle { symbol, reply })
            .await
    }

    pub async fn count_candles(&self, symbol: impl Into<String>) -> Result<usize, BotError> {
        let symbol = symbol.into();
        self.dispatch(|reply| DbCommand::CountCandles { symbol, reply })
            .await
    }

    pub async fn cleanup_old_data(&self, older_than: i64) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::CleanupOldData { older_than, reply })
            .await
    }

    pub async fn save_best_dna(&self, dna: OptimizedDna) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::SaveBestDna { dna, reply })
            .await
    }

    pub async fn save_best_dna_record(&self, record: OptimizedDnaRecord) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::SaveBestDnaRecord { record, reply })
            .await
    }

    pub async fn load_best_dna(
        &self,
        symbol: impl Into<String>,
        strategy_id: impl Into<String>,
    ) -> Result<Option<OptimizedDna>, BotError> {
        let symbol = symbol.into();
        let strategy_id = strategy_id.into();
        self.dispatch(|reply| DbCommand::LoadBestDna {
            symbol,
            strategy_id,
            reply,
        })
        .await
    }

    pub async fn load_best_dna_checked(
        &self,
        symbol: impl Into<String>,
        strategy_id: impl Into<String>,
        expected_sig: Option<u64>,
        expected_width: Option<usize>,
    ) -> Result<Option<OptimizedDnaRecord>, BotError> {
        let symbol = symbol.into();
        let strategy_id = strategy_id.into();
        self.dispatch(|reply| DbCommand::LoadBestDnaChecked {
            symbol,
            strategy_id,
            expected_sig,
            expected_width,
            reply,
        })
        .await
    }

    pub async fn save_active_position(&self, position: ActivePosition) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::SaveActivePosition { position, reply })
            .await
    }

    pub async fn load_active_position(
        &self,
        key: AssetKey,
    ) -> Result<Option<ActivePosition>, BotError> {
        self.dispatch(|reply| DbCommand::LoadActivePosition { key, reply })
            .await
    }

    pub async fn delete_active_position(&self, key: AssetKey) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::DeleteActivePosition { key, reply })
            .await
    }

    pub async fn save_capital_ledger(&self, ledger: AssetCapitalLedger) -> Result<(), BotError> {
        self.dispatch(|reply| DbCommand::SaveCapitalLedger { ledger, reply })
            .await
    }

    pub async fn load_capital_ledger(
        &self,
        key: AssetKey,
    ) -> Result<Option<AssetCapitalLedger>, BotError> {
        self.dispatch(|reply| DbCommand::LoadCapitalLedger { key, reply })
            .await
    }

    pub async fn run_daily_maintenance(&self, retention_days: u64) -> Result<usize, BotError> {
        self.dispatch(|reply| DbCommand::RunDailyMaintenance {
            retention_days,
            reply,
        })
        .await
    }

    /// Tắt luồng `bot-db-worker` êm đẹp (xử lý hết các lệnh đã xếp hàng trước đó) và chờ thread thoát.
    pub async fn shutdown(&self) -> Result<(), BotError> {
        let _ = self.dispatch(|reply| DbCommand::Shutdown { reply }).await;

        let handle = self
            .join_handle
            .lock()
            .map_err(|e| BotError::DatabaseError(format!("Join handle mutex poisoned: {}", e)))?
            .take();

        if let Some(jh) = handle {
            tokio::task::spawn_blocking(move || jh.join())
                .await
                .map_err(|e| BotError::DatabaseError(format!("Join task failed: {}", e)))?
                .map_err(|_| {
                    BotError::DatabaseError("bot-db-worker thread panicked during shutdown".into())
                })?;
        }
        Ok(())
    }
}

/// Thực thi 1 `DbCommand` trên OS thread SQLite. Trả về `false` nếu là lệnh `Shutdown`.
fn execute_command(store: &SqliteStore, cmd: DbCommand) -> bool {
    match cmd {
        DbCommand::SaveCandle { candle, reply } => {
            let _ = reply.send(store.save_candle_sync(&candle));
        }
        DbCommand::SaveCandles { candles, reply } => {
            let _ = reply.send(store.save_candles_sync(&candles));
        }
        DbCommand::LoadCandles {
            symbol,
            start,
            end,
            reply,
        } => {
            let _ = reply.send(store.get_candles_by_range_sync(&symbol, start, end));
        }
        DbCommand::GetLatestCandle { symbol, reply } => {
            let _ = reply.send(store.get_latest_candle_sync(&symbol));
        }
        DbCommand::GetOldestCandle { symbol, reply } => {
            let _ = reply.send(store.get_oldest_candle_sync(&symbol));
        }
        DbCommand::CountCandles { symbol, reply } => {
            let _ = reply.send(store.count_candles_sync(&symbol));
        }
        DbCommand::CleanupOldData { older_than, reply } => {
            let _ = reply.send(store.cleanup_old_data_sync(older_than));
        }
        DbCommand::SaveBestDna { dna, reply } => {
            let _ = reply.send(store.save_best_dna_sync(&dna));
        }
        DbCommand::SaveBestDnaRecord { record, reply } => {
            let _ = reply.send(store.save_best_dna_record(&record));
        }
        DbCommand::LoadBestDna {
            symbol,
            strategy_id,
            reply,
        } => {
            let res = store
                .get_best_dna_checked(&symbol, &strategy_id, None, None)
                .map(|opt| opt.map(|rec| rec.dna));
            let _ = reply.send(res);
        }
        DbCommand::LoadBestDnaChecked {
            symbol,
            strategy_id,
            expected_sig,
            expected_width,
            reply,
        } => {
            let _ = reply.send(store.get_best_dna_checked(
                &symbol,
                &strategy_id,
                expected_sig,
                expected_width,
            ));
        }
        DbCommand::SaveActivePosition { position, reply } => {
            let _ = reply.send(store.save_active_position(&position));
        }
        DbCommand::LoadActivePosition { key, reply } => {
            let _ = reply.send(store.load_active_position(&key));
        }
        DbCommand::DeleteActivePosition { key, reply } => {
            let _ = reply.send(store.delete_active_position(&key));
        }
        DbCommand::SaveCapitalLedger { ledger, reply } => {
            let _ = reply.send(store.save_capital_ledger(&ledger));
        }
        DbCommand::LoadCapitalLedger { key, reply } => {
            let _ = reply.send(store.load_capital_ledger(&key));
        }
        DbCommand::RunDailyMaintenance {
            retention_days,
            reply,
        } => {
            let _ = reply.send(store.run_daily_maintenance(retention_days));
        }
        DbCommand::Shutdown { reply } => {
            if let Err(e) = reply.send(Ok(())) {
                error!("Failed to send DbWorker shutdown ack: {:?}", e);
            }
            return false;
        }
    }
    true
}

#[async_trait]
impl CandleRepository for DbWorkerHandle {
    async fn save_candle(&self, candle: Candle) -> Result<(), BotError> {
        self.save_candle(candle).await
    }

    async fn save_candles(&self, candles: Vec<Candle>) -> Result<(), BotError> {
        self.save_candles(candles).await
    }

    async fn get_candles_by_range(
        &self,
        symbol: &str,
        start_time: i64,
        end_time: i64,
    ) -> Result<Vec<Candle>, BotError> {
        self.load_candles(symbol, start_time, end_time).await
    }

    async fn get_latest_candle(&self, symbol: &str) -> Result<Option<Candle>, BotError> {
        self.get_latest_candle(symbol).await
    }

    async fn get_oldest_candle(&self, symbol: &str) -> Result<Option<Candle>, BotError> {
        self.get_oldest_candle(symbol).await
    }

    async fn count_candles(&self, symbol: &str) -> Result<usize, BotError> {
        self.count_candles(symbol).await
    }

    async fn cleanup_old_data(&self, older_than_timestamp: i64) -> Result<(), BotError> {
        self.cleanup_old_data(older_than_timestamp).await
    }
}

#[async_trait]
impl StrategyRepository for DbWorkerHandle {
    async fn save_best_dna(&self, dna: OptimizedDna) -> Result<(), BotError> {
        self.save_best_dna(dna).await
    }

    async fn get_best_dna(
        &self,
        symbol: &str,
        strategy_id: &str,
    ) -> Result<Option<OptimizedDna>, BotError> {
        self.load_best_dna(symbol, strategy_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::models::{CandleExtras, DnaIntegrityMeta};
    use crate::models::position_state::{
        AssetLifecycleState, ExchangeOrderRefs, PositionCore, PositionRiskState, PositionSide,
    };
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::Duration;

    struct TempDbFile {
        path: PathBuf,
    }

    impl TempDbFile {
        fn new(name: &str) -> Self {
            let unique = format!(
                "bot_engine_worker_{}_{}_{}.db",
                name,
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
            );
            Self {
                path: std::env::temp_dir().join(unique),
            }
        }

        fn path_str(&self) -> &str {
            self.path.to_str().expect("valid UTF-8 temp path")
        }
    }

    impl Drop for TempDbFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
            let wal = PathBuf::from(format!("{}-wal", self.path.display()));
            let shm = PathBuf::from(format!("{}-shm", self.path.display()));
            let _ = std::fs::remove_file(wal);
            let _ = std::fs::remove_file(shm);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn test_db_worker_concurrent_reads_and_writes_no_deadlock() {
        let tmp = TempDbFile::new("concurrent");
        let worker = DbWorkerHandle::open(tmp.path_str()).expect("spawn DbWorkerHandle");

        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut tasks = Vec::new();

        // 1. Ghi & đọc nến song song từ nhiều task Tokio
        for worker_idx in 0..8 {
            let w = worker.clone();
            tasks.push(tokio::spawn(async move {
                let symbol = format!("SYM{}USDT", worker_idx);
                let batch: Vec<Candle> = (0..25)
                    .map(|i| Candle {
                        symbol: symbol.clone(),
                        timestamp: now_ms - (25 - i) * 60_000,
                        open: 100.0 + i as f64,
                        high: 102.0 + i as f64,
                        low: 99.0 + i as f64,
                        close: 101.0 + i as f64,
                        volume: 500.0,
                        extras: CandleExtras {
                            quote_volume: Some(50_000.0),
                            taker_buy_volume: Some(250.0),
                            trade_count: Some(10),
                        },
                    })
                    .collect();
                w.save_candles(batch).await.unwrap();
                let loaded = w
                    .load_candles(&symbol, 0, now_ms + 60_000)
                    .await
                    .unwrap();
                assert_eq!(loaded.len(), 25);
            }));
        }

        // 2. Ghi & kiểm định DNA song song
        for idx in 0..4 {
            let w = worker.clone();
            tasks.push(tokio::spawn(async move {
                let symbol = format!("DNA{}USDT", idx);
                let sig = 0xCAFE_BABE_0000_0000u64 + idx as u64;
                let record = OptimizedDnaRecord {
                    dna: OptimizedDna {
                        symbol: symbol.clone(),
                        strategy_id: "HELIOS_V3".to_string(),
                        dna: vec![1.0, 2.0, 3.0],
                        mapping: HashMap::from([("k".to_string(), 0)]),
                        fitness: 25.0 + idx as f64,
                        stats: HashMap::new(),
                        updated_at: now_ms,
                    },
                    meta: DnaIntegrityMeta {
                        dna_signature: Some(sig),
                        dna_width: Some(3),
                        named_params: HashMap::from([("k".to_string(), 1.0)]),
                        expires_at_ms: Some(now_ms + 900_000),
                    },
                };
                w.save_best_dna_record(record.clone()).await.unwrap();
                let loaded = w
                    .load_best_dna_checked(&symbol, "HELIOS_V3", Some(sig), Some(3))
                    .await
                    .unwrap()
                    .expect("DNA record");
                assert_eq!(loaded, record);
            }));
        }

        // 3. Ghi & đọc ActivePosition + AssetCapitalLedger + Maintenance song song
        {
            let w = worker.clone();
            tasks.push(tokio::spawn(async move {
                let key = AssetKey::binance_perp("live_main", "BTCUSDT");
                let pos = ActivePosition {
                    asset_key: key.clone(),
                    position: PositionCore {
                        side: PositionSide::Long,
                        qty: 0.1,
                        entry_price: 60_000.0,
                        break_even_price: Some(60_048.0),
                        entry_timestamp: now_ms,
                        margin_used: 300.0,
                        liquidation_price: Some(57_300.0),
                    },
                    risk: PositionRiskState {
                        initial_sl_price: Some(59_000.0),
                        confirmed_sl_price: Some(59_200.0),
                        confirmed_tp_price: None,
                        highest_favorable_price: 60_500.0,
                        peak_timestamp: now_ms,
                        opening_playbook_tag: Some("Momentum".to_string()),
                    },
                    exchange_refs: ExchangeOrderRefs::default(),
                };
                w.save_active_position(pos.clone()).await.unwrap();
                assert_eq!(w.load_active_position(key.clone()).await.unwrap(), Some(pos));

                let mut ledger = AssetCapitalLedger::new(key.clone(), 60.0, 20.0, now_ms);
                ledger.record_realized_pnl(12.0, now_ms);
                ledger.lifecycle_state = AssetLifecycleState::RunningActive;
                w.save_capital_ledger(ledger.clone()).await.unwrap();
                assert_eq!(
                    w.load_capital_ledger(key.clone()).await.unwrap(),
                    Some(ledger)
                );

                w.delete_active_position(key.clone()).await.unwrap();
                assert_eq!(w.load_active_position(key).await.unwrap(), None);

                let deleted = w.run_daily_maintenance(30).await.unwrap();
                assert_eq!(deleted, 0);
            }));
        }

        // Timeout 15s đảm bảo phát hiện ngay nếu có deadlock
        tokio::time::timeout(Duration::from_secs(15), async {
            for t in tasks {
                t.await.expect("worker task panicked");
            }
        })
        .await
        .expect("DbWorker concurrent tasks timed out (possible deadlock)");

        worker.shutdown().await.expect("graceful shutdown");
    }
}

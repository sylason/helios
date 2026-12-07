use crate::models::asset_key::{AssetKey, ConnectorType, MarketType};
use crate::models::asset_spec::{AssetSpec, MmrBracket, TradingStatus};
use crate::models::error::BotError;
use crate::models::models::{
    Candle, CandleExtras, DnaIntegrityMeta, OptimizedDna, OptimizedDnaRecord,
};
use crate::models::position_state::{
    ActivePosition, AssetCapitalLedger, AssetLifecycleState, ExchangeOrderRefs, PositionCore,
    PositionRiskState, PositionSide,
};
use crate::models::repository::{CandleRepository, StrategyRepository};
use async_trait::async_trait;
use rusqlite::{params, Connection, Row};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use tracing::{debug, error, info, warn};

const SCHEMA_VERSION: i64 = 2;
const CANDLES_SELECT_COLS: &str = "symbol, open_time, open, high, low, close, volume, quote_volume, taker_buy_volume, trade_count";
const CANDLES_UPSERT_SQL: &str = "INSERT OR REPLACE INTO candles_1m (symbol, open_time, open, high, low, close, volume, quote_volume, taker_buy_volume, trade_count) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)";

/// Ánh xạ 1 dòng kết quả SQLite sang `Candle` (giữ nguyên `NULL` -> `None` cho các trường mở rộng).
fn row_to_candle(row: &Row<'_>) -> rusqlite::Result<Candle> {
    let trade_count = row
        .get::<_, Option<i64>>(9)?
        .filter(|&n| n >= 0)
        .map(|n| n as u64);

    Ok(Candle {
        symbol: row.get(0)?,
        timestamp: row.get(1)?,
        open: row.get(2)?,
        high: row.get(3)?,
        low: row.get(4)?,
        close: row.get(5)?,
        volume: row.get(6)?,
        extras: CandleExtras {
            quote_volume: row.get(7)?,
            taker_buy_volume: row.get(8)?,
            trade_count,
        },
    })
}

fn db_err<E: std::fmt::Display>(err: E) -> BotError {
    BotError::DatabaseError(err.to_string())
}

fn parse_connector_type(raw: &str) -> Result<ConnectorType, BotError> {
    match raw {
        "binance_rest_ws" => Ok(ConnectorType::BinanceRestWs),
        "ctrader_openapi" => Ok(ConnectorType::CTraderOpenApi),
        "mt5_bridge" => Ok(ConnectorType::Mt5Bridge),
        "paper_sim" => Ok(ConnectorType::PaperSim),
        other => Err(BotError::DatabaseError(format!(
            "Unknown ConnectorType in SQLite: {}",
            other
        ))),
    }
}

fn parse_market_type(raw: &str) -> Result<MarketType, BotError> {
    match raw {
        "crypto_perp" => Ok(MarketType::CryptoPerp),
        "crypto_spot" => Ok(MarketType::CryptoSpot),
        "forex_cfd" => Ok(MarketType::ForexCfd),
        "stock_cfd" => Ok(MarketType::StockCfd),
        other => Err(BotError::DatabaseError(format!(
            "Unknown MarketType in SQLite: {}",
            other
        ))),
    }
}

fn position_side_as_str(side: PositionSide) -> &'static str {
    match side {
        PositionSide::Long => "Long",
        PositionSide::Short => "Short",
    }
}

fn parse_position_side(raw: &str) -> Result<PositionSide, BotError> {
    match raw {
        "Long" => Ok(PositionSide::Long),
        "Short" => Ok(PositionSide::Short),
        other => Err(BotError::DatabaseError(format!(
            "Unknown PositionSide in SQLite: {}",
            other
        ))),
    }
}

fn lifecycle_state_as_str(state: AssetLifecycleState) -> &'static str {
    match state {
        AssetLifecycleState::Inactive => "Inactive",
        AssetLifecycleState::Starting => "Starting",
        AssetLifecycleState::RunningActive => "RunningActive",
        AssetLifecycleState::Paused => "Paused",
        AssetLifecycleState::GracefulStopping => "GracefulStopping",
        AssetLifecycleState::ErrorIsolated => "ErrorIsolated",
    }
}

fn parse_lifecycle_state(raw: &str) -> Result<AssetLifecycleState, BotError> {
    match raw {
        "Inactive" => Ok(AssetLifecycleState::Inactive),
        "Starting" => Ok(AssetLifecycleState::Starting),
        "RunningActive" => Ok(AssetLifecycleState::RunningActive),
        "Paused" => Ok(AssetLifecycleState::Paused),
        "GracefulStopping" => Ok(AssetLifecycleState::GracefulStopping),
        "ErrorIsolated" => Ok(AssetLifecycleState::ErrorIsolated),
        other => Err(BotError::DatabaseError(format!(
            "Unknown AssetLifecycleState in SQLite: {}",
            other
        ))),
    }
}

/// Đọc danh sách tên cột hiện có của một bảng SQLite qua `PRAGMA table_info`.
fn table_columns(conn: &Connection, table_name: &str) -> Result<HashSet<String>, BotError> {
    let pragma_sql = format!("PRAGMA table_info({});", table_name);
    let mut stmt = conn.prepare(&pragma_sql).map_err(db_err)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_err)?;

    let mut cols = HashSet::new();
    for col in rows {
        cols.insert(col.map_err(db_err)?);
    }
    Ok(cols)
}

fn create_candles_table(conn: &Connection) -> Result<(), BotError> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS candles_1m (
            symbol TEXT,
            open_time BIGINT,
            open DOUBLE,
            high DOUBLE,
            low DOUBLE,
            close DOUBLE,
            volume DOUBLE,
            quote_volume DOUBLE,
            taker_buy_volume DOUBLE,
            trade_count BIGINT,
            taker_buy_quote_vol REAL,
            spread_avg REAL,
            PRIMARY KEY (symbol, open_time)
        );
        CREATE INDEX IF NOT EXISTS idx_candles_1m_symbol_time
            ON candles_1m (symbol, open_time);
        ",
    )
    .map_err(db_err)
}

fn create_asset_specs_table(conn: &Connection) -> Result<(), BotError> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS asset_specs (
            broker_id TEXT NOT NULL,
            connector_type TEXT NOT NULL,
            market_type TEXT NOT NULL,
            symbol TEXT NOT NULL,
            status TEXT NOT NULL,
            tick_size REAL NOT NULL,
            step_size REAL NOT NULL,
            min_qty REAL NOT NULL,
            max_qty REAL NOT NULL,
            min_notional REAL NOT NULL,
            max_leverage REAL NOT NULL,
            mmr_brackets_json TEXT NOT NULL,
            maker_fee REAL NOT NULL,
            taker_fee REAL NOT NULL,
            contract_size REAL NOT NULL,
            quote_to_account_rate REAL NOT NULL,
            price_precision INTEGER NOT NULL,
            qty_precision INTEGER NOT NULL,
            broker_limits_json TEXT,
            updated_at_ms BIGINT NOT NULL,
            PRIMARY KEY (broker_id, connector_type, market_type, symbol)
        );
        ",
    )
    .map_err(db_err)
}

fn ensure_state_tables(conn: &Connection) -> Result<(), BotError> {
    // 1. Tham số tối ưu (NEVER DROP - giữ lịch sử DNA tiền thật)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS optimized_params (
            symbol TEXT,
            strategy_id TEXT,
            dna TEXT,
            mapping TEXT,
            fitness DOUBLE,
            stats TEXT,
            updated_at BIGINT,
            dna_signature INTEGER,
            dna_width INTEGER,
            named_params TEXT,
            expires_at_ms INTEGER,
            PRIMARY KEY (symbol, strategy_id)
        )",
        [],
    )
    .map_err(db_err)?;

    let opt_cols = table_columns(conn, "optimized_params")?;
    for (col, col_type) in [
        ("dna_signature", "INTEGER"),
        ("dna_width", "INTEGER"),
        ("named_params", "TEXT"),
        ("expires_at_ms", "INTEGER"),
    ] {
        if !opt_cols.contains(col) {
            let sql = format!("ALTER TABLE optimized_params ADD COLUMN {} {};", col, col_type);
            conn.execute(&sql, []).map_err(db_err)?;
        }
    }

    // 2. Lịch sử giao dịch (NEVER DROP)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS trade_history (
            order_id TEXT PRIMARY KEY,
            symbol TEXT,
            side TEXT,
            price DOUBLE,
            qty DOUBLE,
            timestamp BIGINT
        )",
        [],
    )
    .map_err(db_err)?;

    // 3. Active Algo Orders (Stop Loss) — NEVER DROP (order_executor.rs dùng trực tiếp)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS active_algo_orders (
            symbol TEXT PRIMARY KEY,
            algo_id BIGINT NOT NULL,
            sl_price DOUBLE,
            updated_at BIGINT NOT NULL
        )",
        [],
    )
    .map_err(db_err)?;

    // 4. Active Positions đa sàn (NEVER DROP)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS active_positions (
            broker_id TEXT NOT NULL,
            connector_type TEXT NOT NULL,
            market_type TEXT NOT NULL,
            account_id TEXT NOT NULL,
            symbol TEXT NOT NULL,
            side TEXT NOT NULL,
            qty REAL NOT NULL,
            entry_price REAL NOT NULL,
            break_even_price REAL,
            entry_timestamp BIGINT NOT NULL,
            margin_used REAL NOT NULL,
            liquidation_price REAL,
            initial_sl_price REAL,
            confirmed_sl_price REAL,
            confirmed_tp_price REAL,
            highest_favorable_price REAL NOT NULL,
            peak_timestamp BIGINT NOT NULL,
            opening_playbook_tag TEXT,
            broker_position_id TEXT,
            sl_order_id TEXT,
            tp_order_id TEXT,
            sl_client_order_id TEXT,
            tp_client_order_id TEXT,
            extra_refs_json TEXT,
            PRIMARY KEY (broker_id, connector_type, market_type, account_id, symbol)
        )",
        [],
    )
    .map_err(db_err)?;

    // 5. Sổ cái vốn & lãi kép từng cặp (NEVER DROP)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS asset_capital_ledger (
            broker_id TEXT NOT NULL,
            connector_type TEXT NOT NULL,
            market_type TEXT NOT NULL,
            account_id TEXT NOT NULL,
            symbol TEXT NOT NULL,
            initial_base_capital REAL NOT NULL,
            realized_pnl_sum REAL NOT NULL,
            current_allocated_capital REAL NOT NULL,
            leverage REAL NOT NULL,
            lifecycle_state TEXT NOT NULL,
            updated_at_ms BIGINT NOT NULL,
            PRIMARY KEY (broker_id, connector_type, market_type, account_id, symbol)
        )",
        [],
    )
    .map_err(db_err)?;

    Ok(())
}

/// Nâng cấp an toàn lên Schema v2 qua `PRAGMA user_version`:
/// - Chỉ bảng cache (`asset_specs`, và `candles_1m` khi thiếu cột mới) được `DROP & CREATE`.
/// - Toàn bộ bảng trạng thái tiền thật (`optimized_params`, `active_algo_orders`, `trade_history`, `active_positions`, `asset_capital_ledger`) được bảo toàn 100%.
fn migrate_schema_v2(conn: &Connection) -> Result<(), BotError> {
    let user_version: i64 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .map_err(db_err)?;

    if user_version < SCHEMA_VERSION {
        // Chỉ DROP & CREATE lại các bảng cache thị trường có thể tải lại từ sàn
        conn.execute("DROP TABLE IF EXISTS asset_specs;", [])
            .map_err(db_err)?;
        create_asset_specs_table(conn)?;

        let candle_cols = table_columns(conn, "candles_1m")?;
        if !candle_cols.is_empty()
            && (!candle_cols.contains("taker_buy_quote_vol")
                || !candle_cols.contains("spread_avg"))
        {
            info!("🔄 Schema v2 migration: refreshing cache table candles_1m with microstructure columns");
            conn.execute("DROP TABLE IF EXISTS candles_1m;", [])
                .map_err(db_err)?;
        }
        create_candles_table(conn)?;

        // Bảo toàn bảng trạng thái tiền thật & bổ sung cột mới an toàn
        ensure_state_tables(conn)?;

        conn.execute_batch(&format!("PRAGMA user_version = {};", SCHEMA_VERSION))
            .map_err(db_err)?;
    } else {
        // Đảm bảo an toàn idempotent nếu bảng nào chưa tồn tại
        create_asset_specs_table(conn)?;
        create_candles_table(conn)?;
        ensure_state_tables(conn)?;
    }

    Ok(())
}

/// Lớp lưu trữ dữ liệu nến & trạng thái bot vào SQLite
pub struct SqliteStore {
    conn: Arc<Mutex<Connection>>,
}

impl SqliteStore {
    /// Khởi tạo SQLite, bật WAL + incremental auto_vacuum + busy_timeout và chạy Schema v2 an toàn.
    pub fn new(db_path: &str) -> Result<Self, BotError> {
        let conn = if db_path == ":memory:" {
            let c = Connection::open_in_memory().map_err(db_err)?;
            // `:memory:` dùng journal_mode=MEMORY sẵn, vẫn thiết lập auto_vacuum/synchronous/busy_timeout sạch sẽ
            c.execute_batch(
                "
                PRAGMA auto_vacuum = INCREMENTAL;
                PRAGMA synchronous = NORMAL;
                PRAGMA busy_timeout = 5000;
                ",
            )
            .map_err(db_err)?;
            c
        } else {
            let c = Connection::open(db_path).map_err(db_err)?;
            // Bật auto_vacuum trước khi tạo bảng mới, cùng WAL + synchronous NORMAL + busy_timeout
            c.execute_batch(
                "
                PRAGMA auto_vacuum = INCREMENTAL;
                PRAGMA journal_mode = WAL;
                PRAGMA synchronous = NORMAL;
                PRAGMA busy_timeout = 5000;
                ",
            )
            .map_err(db_err)?;
            c
        };

        migrate_schema_v2(&conn)?;

        info!("📂 SQLite initialized (schema v{}) at: {}", SCHEMA_VERSION, db_path);

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Khóa mutex kết nối SQLite an toàn (không panic nếu bị poisoned).
    fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>, BotError> {
        self.conn
            .lock()
            .map_err(|e| BotError::DatabaseError(format!("SQLite connection mutex poisoned: {}", e)))
    }

    /// Lưu lịch sử giao dịch (Trade History)
    pub fn save_trade_history(
        &self,
        order_id: &str,
        symbol: &str,
        side: &str,
        price: f64,
        qty: f64,
        timestamp: i64,
    ) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO trade_history (order_id, symbol, side, price, qty, timestamp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![order_id, symbol, side, price, qty, timestamp],
        )
        .map_err(db_err)?;

        debug!("💾 [{}] Trade {} saved to DB.", symbol, order_id);
        Ok(())
    }

    /// Lưu active algo order vào SQLite
    pub fn save_active_algo_order(
        &self,
        symbol: &str,
        algo_id: i64,
        sl_price: Option<f64>,
    ) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        let current_time = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "INSERT OR REPLACE INTO active_algo_orders (symbol, algo_id, sl_price, updated_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![symbol, algo_id, sl_price, current_time],
        )
        .map_err(db_err)?;

        debug!(
            "💾 [{}] Active Algo ID {} (SL: {:?}) saved to DB.",
            symbol, algo_id, sl_price
        );
        Ok(())
    }

    /// Lấy active algo order từ SQLite cho 1 symbol
    pub fn get_active_algo_order(&self, symbol: &str) -> Result<Option<(i64, Option<f64>)>, BotError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT algo_id, sl_price FROM active_algo_orders WHERE symbol = ?1")
            .map_err(db_err)?;

        let mut rows = stmt.query(params![symbol]).map_err(db_err)?;
        if let Some(row) = rows.next().map_err(db_err)? {
            let algo_id: i64 = row.get(0).map_err(db_err)?;
            let sl_price: Option<f64> = row.get(1).map_err(db_err)?;
            Ok(Some((algo_id, sl_price)))
        } else {
            Ok(None)
        }
    }

    /// Lấy tất cả active algo orders từ SQLite
    pub fn get_all_active_algo_orders(&self) -> Result<Vec<(String, i64, Option<f64>)>, BotError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT symbol, algo_id, sl_price FROM active_algo_orders")
            .map_err(db_err)?;

        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(db_err)?;

        let mut result = Vec::new();
        for r in rows {
            result.push(r.map_err(db_err)?);
        }
        Ok(result)
    }

    /// Xóa active algo order khỏi SQLite
    pub fn remove_active_algo_order(&self, symbol: &str) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM active_algo_orders WHERE symbol = ?1",
            params![symbol],
        )
        .map_err(db_err)?;

        debug!("💾 [{}] Active Algo order removed from DB.", symbol);
        Ok(())
    }

    /// Lưu 1 nến (sync helper dùng chung cho `CandleRepository` và `DbWorker`)
    pub fn save_candle_sync(&self, c: &Candle) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        let trade_count_i64 = c.extras.trade_count.and_then(|n| i64::try_from(n).ok());
        conn.execute(
            CANDLES_UPSERT_SQL,
            params![
                c.symbol,
                c.timestamp,
                c.open,
                c.high,
                c.low,
                c.close,
                c.volume,
                c.extras.quote_volume,
                c.extras.taker_buy_volume,
                trade_count_i64
            ],
        )
        .map_err(db_err)?;

        debug!("💾 [{}] Candle {} saved to DB.", c.symbol, c.timestamp);
        Ok(())
    }

    /// Lưu hàng loạt nến trong 1 transaction (sync helper)
    pub fn save_candles_sync(&self, candles: &[Candle]) -> Result<(), BotError> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(db_err)?;

        {
            let mut stmt = tx.prepare(CANDLES_UPSERT_SQL).map_err(db_err)?;
            for c in candles {
                let trade_count_i64 = c.extras.trade_count.and_then(|n| i64::try_from(n).ok());
                stmt.execute(params![
                    c.symbol,
                    c.timestamp,
                    c.open,
                    c.high,
                    c.low,
                    c.close,
                    c.volume,
                    c.extras.quote_volume,
                    c.extras.taker_buy_volume,
                    trade_count_i64
                ])
                .map_err(db_err)?;
            }
        }

        tx.commit().map_err(db_err)?;
        Ok(())
    }

    /// Truy vấn nến theo khoảng thời gian (sync helper)
    pub fn get_candles_by_range_sync(
        &self,
        symbol: &str,
        start: i64,
        end: i64,
    ) -> Result<Vec<Candle>, BotError> {
        let conn = self.lock_conn()?;
        let sql = format!(
            "SELECT {} FROM candles_1m WHERE symbol = ?1 AND open_time >= ?2 AND open_time <= ?3 ORDER BY open_time ASC",
            CANDLES_SELECT_COLS
        );
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let candle_iter = stmt
            .query_map(params![symbol, start, end], row_to_candle)
            .map_err(db_err)?;

        let mut results = Vec::new();
        for candle in candle_iter {
            results.push(candle.map_err(db_err)?);
        }
        Ok(results)
    }

    /// Lấy nến mới nhất (sync helper)
    pub fn get_latest_candle_sync(&self, symbol: &str) -> Result<Option<Candle>, BotError> {
        let conn = self.lock_conn()?;
        let sql = format!(
            "SELECT {} FROM candles_1m WHERE symbol = ?1 ORDER BY open_time DESC LIMIT 1",
            CANDLES_SELECT_COLS
        );
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let mut rows = stmt.query(params![symbol]).map_err(db_err)?;

        if let Some(row) = rows.next().map_err(db_err)? {
            Ok(Some(row_to_candle(row).map_err(db_err)?))
        } else {
            Ok(None)
        }
    }

    /// Lấy nến cũ nhất (sync helper)
    pub fn get_oldest_candle_sync(&self, symbol: &str) -> Result<Option<Candle>, BotError> {
        let conn = self.lock_conn()?;
        let sql = format!(
            "SELECT {} FROM candles_1m WHERE symbol = ?1 ORDER BY open_time ASC LIMIT 1",
            CANDLES_SELECT_COLS
        );
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let mut rows = stmt.query(params![symbol]).map_err(db_err)?;

        if let Some(row) = rows.next().map_err(db_err)? {
            Ok(Some(row_to_candle(row).map_err(db_err)?))
        } else {
            Ok(None)
        }
    }

    /// Đếm số lượng nến (sync helper)
    pub fn count_candles_sync(&self, symbol: &str) -> Result<usize, BotError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT COUNT(*) FROM candles_1m WHERE symbol = ?1")
            .map_err(db_err)?;
        let mut rows = stmt.query(params![symbol]).map_err(db_err)?;

        if let Some(row) = rows.next().map_err(db_err)? {
            let count: i64 = row.get(0).map_err(db_err)?;
            Ok(count.max(0) as usize)
        } else {
            Ok(0)
        }
    }

    /// Xóa nến cũ hơn mốc `older_than` (sync helper)
    pub fn cleanup_old_data_sync(&self, older_than: i64) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM candles_1m WHERE open_time < ?1",
            params![older_than],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Lưu `OptimizedDnaRecord` kèm metadata kiểm định (`dna_signature`, `dna_width`, `named_params`, `expires_at_ms`).
    pub fn save_best_dna_record(&self, record: &OptimizedDnaRecord) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        let d = &record.dna;
        let meta = &record.meta;

        let dna_json = serde_json::to_string(&d.dna)
            .map_err(|e| BotError::DatabaseError(format!("DNA serialization error: {}", e)))?;
        let mapping_json = serde_json::to_string(&d.mapping)
            .map_err(|e| BotError::DatabaseError(format!("Mapping serialization error: {}", e)))?;
        let stats_json = serde_json::to_string(&d.stats)
            .map_err(|e| BotError::DatabaseError(format!("Stats serialization error: {}", e)))?;
        let named_params_json = if meta.named_params.is_empty() {
            None
        } else {
            Some(
                serde_json::to_string(&meta.named_params).map_err(|e| {
                    BotError::DatabaseError(format!("Named params serialization error: {}", e))
                })?,
            )
        };

        // Bit-cast u64 <-> i64 để giữ nguyên toàn bộ 64-bit FNV-1a signature trong SQLite INTEGER
        let sig_i64 = meta.dna_signature.map(|s| s as i64);
        let width_i64 = meta
            .dna_width
            .or(Some(d.dna.len()))
            .and_then(|w| i64::try_from(w).ok());

        conn.execute(
            "INSERT OR REPLACE INTO optimized_params
             (symbol, strategy_id, dna, mapping, fitness, stats, updated_at, dna_signature, dna_width, named_params, expires_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                d.symbol,
                d.strategy_id,
                dna_json,
                mapping_json,
                d.fitness,
                stats_json,
                d.updated_at,
                sig_i64,
                width_i64,
                named_params_json,
                meta.expires_at_ms,
            ],
        )
        .map_err(db_err)?;

        info!(
            "🧬 [{}] DNA for strategy '{}' saved to DB (sig={:?}, width={:?}).",
            d.symbol, d.strategy_id, meta.dna_signature, width_i64
        );
        Ok(())
    }

    /// Lưu `OptimizedDna` (sync helper giữ tương thích ngược cho `StrategyRepository`)
    pub fn save_best_dna_sync(&self, d: &OptimizedDna) -> Result<(), BotError> {
        let record = OptimizedDnaRecord {
            dna: d.clone(),
            meta: DnaIntegrityMeta {
                dna_signature: None,
                dna_width: Some(d.dna.len()),
                named_params: HashMap::new(),
                expires_at_ms: None,
            },
        };
        self.save_best_dna_record(&record)
    }

    /// Nạp & kiểm định toàn vẹn DNA từ SQLite (kiểm tra parse JSON tường minh + đối chiếu `dna_signature` và `dna_width`).
    /// Trả về `Ok(None)` kèm log `error!` hoặc `warn!` khi JSON hỏng hoặc không khớp chữ ký/độ rộng.
    pub fn get_best_dna_checked(
        &self,
        symbol: &str,
        strategy_id: &str,
        expected_sig: Option<u64>,
        expected_width: Option<usize>,
    ) -> Result<Option<OptimizedDnaRecord>, BotError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT dna, mapping, fitness, stats, updated_at, dna_signature, dna_width, named_params, expires_at_ms
                 FROM optimized_params
                 WHERE symbol = ?1 AND strategy_id = ?2",
            )
            .map_err(db_err)?;

        let mut rows = stmt.query(params![symbol, strategy_id]).map_err(db_err)?;
        let Some(row) = rows.next().map_err(db_err)? else {
            return Ok(None);
        };

        let dna_json: String = row.get(0).map_err(db_err)?;
        let mapping_json: String = row.get(1).map_err(db_err)?;
        let fitness: f64 = row.get(2).map_err(db_err)?;
        let stats_json: String = row.get(3).map_err(db_err)?;
        let updated_at: i64 = row.get(4).map_err(db_err)?;
        let stored_sig_i64: Option<i64> = row.get(5).map_err(db_err)?;
        let stored_width_i64: Option<i64> = row.get(6).map_err(db_err)?;
        let named_params_json: Option<String> = row.get(7).map_err(db_err)?;
        let expires_at_ms: Option<i64> = row.get(8).map_err(db_err)?;

        let dna: Vec<f64> = match serde_json::from_str(&dna_json) {
            Ok(v) => v,
            Err(e) => {
                error!(
                    symbol = %symbol,
                    strategy_id = %strategy_id,
                    reason = %e,
                    "Corrupt DNA JSON in optimized_params; rejecting record"
                );
                return Ok(None);
            }
        };

        let mapping: HashMap<String, usize> = match serde_json::from_str(&mapping_json) {
            Ok(v) => v,
            Err(e) => {
                error!(
                    symbol = %symbol,
                    strategy_id = %strategy_id,
                    reason = %e,
                    "Corrupt mapping JSON in optimized_params; rejecting record"
                );
                return Ok(None);
            }
        };

        let stats: HashMap<String, f64> = match serde_json::from_str(&stats_json) {
            Ok(v) => v,
            Err(e) => {
                error!(
                    symbol = %symbol,
                    strategy_id = %strategy_id,
                    reason = %e,
                    "Corrupt stats JSON in optimized_params; rejecting record"
                );
                return Ok(None);
            }
        };

        let named_params: HashMap<String, f64> = match named_params_json {
            Some(ref raw) => match serde_json::from_str(raw) {
                Ok(v) => v,
                Err(e) => {
                    error!(
                        symbol = %symbol,
                        strategy_id = %strategy_id,
                        reason = %e,
                        "Corrupt named_params JSON in optimized_params; rejecting record"
                    );
                    return Ok(None);
                }
            },
            None => HashMap::new(),
        };

        let stored_sig = stored_sig_i64.map(|s| s as u64);
        let stored_width = stored_width_i64.and_then(|w| usize::try_from(w).ok());

        if let Some(exp_sig) = expected_sig {
            if stored_sig != Some(exp_sig) {
                warn!(
                    symbol = %symbol,
                    strategy_id = %strategy_id,
                    expected_sig = exp_sig,
                    stored_sig = ?stored_sig,
                    "DNA signature mismatch in SQLite; rejecting cached DNA"
                );
                return Ok(None);
            }
        }

        if let Some(exp_w) = expected_width {
            let meta_mismatch = stored_width.is_some_and(|w| w != exp_w);
            if meta_mismatch || dna.len() != exp_w {
                warn!(
                    symbol = %symbol,
                    strategy_id = %strategy_id,
                    expected_width = exp_w,
                    stored_width = ?stored_width,
                    actual_len = dna.len(),
                    "DNA width mismatch in SQLite; rejecting cached DNA"
                );
                return Ok(None);
            }
        }

        Ok(Some(OptimizedDnaRecord {
            dna: OptimizedDna {
                symbol: symbol.to_string(),
                strategy_id: strategy_id.to_string(),
                dna,
                mapping,
                fitness,
                stats,
                updated_at,
            },
            meta: DnaIntegrityMeta {
                dna_signature: stored_sig,
                dna_width: stored_width,
                named_params,
                expires_at_ms,
            },
        }))
    }

    /// Lưu vị thế đang mở nguyên tử (`ActivePosition`) vào bảng `active_positions`.
    pub fn save_active_position(&self, pos: &ActivePosition) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO active_positions (
                broker_id, connector_type, market_type, account_id, symbol,
                side, qty, entry_price, break_even_price, entry_timestamp, margin_used, liquidation_price,
                initial_sl_price, confirmed_sl_price, confirmed_tp_price, highest_favorable_price, peak_timestamp, opening_playbook_tag,
                broker_position_id, sl_order_id, tp_order_id, sl_client_order_id, tp_client_order_id, extra_refs_json
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16, ?17, ?18,
                ?19, ?20, ?21, ?22, ?23, ?24
             )",
            params![
                pos.asset_key.broker_id,
                pos.asset_key.connector_type.as_str(),
                pos.asset_key.market_type.as_str(),
                pos.asset_key.account_id,
                pos.asset_key.symbol,
                position_side_as_str(pos.position.side),
                pos.position.qty,
                pos.position.entry_price,
                pos.position.break_even_price,
                pos.position.entry_timestamp,
                pos.position.margin_used,
                pos.position.liquidation_price,
                pos.risk.initial_sl_price,
                pos.risk.confirmed_sl_price,
                pos.risk.confirmed_tp_price,
                pos.risk.highest_favorable_price,
                pos.risk.peak_timestamp,
                pos.risk.opening_playbook_tag,
                pos.exchange_refs.broker_position_id,
                pos.exchange_refs.sl_order_id,
                pos.exchange_refs.tp_order_id,
                pos.exchange_refs.sl_client_order_id,
                pos.exchange_refs.tp_client_order_id,
                pos.exchange_refs.extra_refs_json,
            ],
        )
        .map_err(db_err)?;

        Ok(())
    }

    /// Nạp `ActivePosition` theo `AssetKey` từ bảng `active_positions`.
    pub fn load_active_position(&self, key: &AssetKey) -> Result<Option<ActivePosition>, BotError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT
                    side, qty, entry_price, break_even_price, entry_timestamp, margin_used, liquidation_price,
                    initial_sl_price, confirmed_sl_price, confirmed_tp_price, highest_favorable_price, peak_timestamp, opening_playbook_tag,
                    broker_position_id, sl_order_id, tp_order_id, sl_client_order_id, tp_client_order_id, extra_refs_json
                 FROM active_positions
                 WHERE broker_id = ?1 AND connector_type = ?2 AND market_type = ?3 AND account_id = ?4 AND symbol = ?5",
            )
            .map_err(db_err)?;

        let mut rows = stmt
            .query(params![
                key.broker_id,
                key.connector_type.as_str(),
                key.market_type.as_str(),
                key.account_id,
                key.symbol,
            ])
            .map_err(db_err)?;

        let Some(row) = rows.next().map_err(db_err)? else {
            return Ok(None);
        };

        let side_str: String = row.get(0).map_err(db_err)?;
        let side = parse_position_side(&side_str)?;

        Ok(Some(ActivePosition {
            asset_key: key.clone(),
            position: PositionCore {
                side,
                qty: row.get(1).map_err(db_err)?,
                entry_price: row.get(2).map_err(db_err)?,
                break_even_price: row.get(3).map_err(db_err)?,
                entry_timestamp: row.get(4).map_err(db_err)?,
                margin_used: row.get(5).map_err(db_err)?,
                liquidation_price: row.get(6).map_err(db_err)?,
            },
            risk: PositionRiskState {
                initial_sl_price: row.get(7).map_err(db_err)?,
                confirmed_sl_price: row.get(8).map_err(db_err)?,
                confirmed_tp_price: row.get(9).map_err(db_err)?,
                highest_favorable_price: row.get(10).map_err(db_err)?,
                peak_timestamp: row.get(11).map_err(db_err)?,
                opening_playbook_tag: row.get(12).map_err(db_err)?,
            },
            exchange_refs: ExchangeOrderRefs {
                broker_position_id: row.get(13).map_err(db_err)?,
                sl_order_id: row.get(14).map_err(db_err)?,
                tp_order_id: row.get(15).map_err(db_err)?,
                sl_client_order_id: row.get(16).map_err(db_err)?,
                tp_client_order_id: row.get(17).map_err(db_err)?,
                extra_refs_json: row.get(18).map_err(db_err)?,
            },
        }))
    }

    /// Xóa `ActivePosition` theo `AssetKey` khỏi bảng `active_positions`.
    pub fn delete_active_position(&self, key: &AssetKey) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM active_positions
             WHERE broker_id = ?1 AND connector_type = ?2 AND market_type = ?3 AND account_id = ?4 AND symbol = ?5",
            params![
                key.broker_id,
                key.connector_type.as_str(),
                key.market_type.as_str(),
                key.account_id,
                key.symbol,
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Lưu sổ cái vốn & lãi kép (`AssetCapitalLedger`) vào bảng `asset_capital_ledger`.
    pub fn save_capital_ledger(&self, ledger: &AssetCapitalLedger) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO asset_capital_ledger (
                broker_id, connector_type, market_type, account_id, symbol,
                initial_base_capital, realized_pnl_sum, current_allocated_capital,
                leverage, lifecycle_state, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                ledger.asset_key.broker_id,
                ledger.asset_key.connector_type.as_str(),
                ledger.asset_key.market_type.as_str(),
                ledger.asset_key.account_id,
                ledger.asset_key.symbol,
                ledger.initial_base_capital,
                ledger.realized_pnl_sum,
                ledger.current_allocated_capital,
                ledger.leverage,
                lifecycle_state_as_str(ledger.lifecycle_state),
                ledger.updated_at_ms,
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Nạp `AssetCapitalLedger` theo `AssetKey` từ bảng `asset_capital_ledger`.
    pub fn load_capital_ledger(&self, key: &AssetKey) -> Result<Option<AssetCapitalLedger>, BotError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT
                    broker_id, connector_type, market_type, account_id, symbol,
                    initial_base_capital, realized_pnl_sum, current_allocated_capital,
                    leverage, lifecycle_state, updated_at_ms
                 FROM asset_capital_ledger
                 WHERE broker_id = ?1 AND connector_type = ?2 AND market_type = ?3 AND account_id = ?4 AND symbol = ?5",
            )
            .map_err(db_err)?;

        let mut rows = stmt
            .query(params![
                key.broker_id,
                key.connector_type.as_str(),
                key.market_type.as_str(),
                key.account_id,
                key.symbol,
            ])
            .map_err(db_err)?;

        let Some(row) = rows.next().map_err(db_err)? else {
            return Ok(None);
        };

        let connector_str: String = row.get(1).map_err(db_err)?;
        let market_str: String = row.get(2).map_err(db_err)?;
        let state_str: String = row.get(9).map_err(db_err)?;

        let mut ledger = AssetCapitalLedger {
            asset_key: AssetKey::new(
                row.get::<_, String>(0).map_err(db_err)?,
                parse_connector_type(&connector_str)?,
                parse_market_type(&market_str)?,
                row.get::<_, String>(3).map_err(db_err)?,
                row.get::<_, String>(4).map_err(db_err)?,
            ),
            initial_base_capital: row.get(5).map_err(db_err)?,
            realized_pnl_sum: row.get(6).map_err(db_err)?,
            current_allocated_capital: row.get(7).map_err(db_err)?,
            leverage: row.get(8).map_err(db_err)?,
            lifecycle_state: parse_lifecycle_state(&state_str)?,
            updated_at_ms: row.get(10).map_err(db_err)?,
        };
        ledger.recompute_allocated_capital();
        Ok(Some(ledger))
    }

    /// Lưu cache luật giao dịch `AssetSpec` vào bảng `asset_specs` (tùy chọn bổ trợ cho tầng cache).
    pub fn save_asset_spec(&self, spec: &AssetSpec, updated_at_ms: i64) -> Result<(), BotError> {
        let conn = self.lock_conn()?;
        let status_str = match spec.status {
            TradingStatus::Trading => "Trading",
            TradingStatus::Halted => "Halted",
            TradingStatus::Delisted => "Delisted",
        };
        let mmr_json = serde_json::to_string(&spec.mmr_brackets)
            .map_err(|e| BotError::DatabaseError(format!("MMR brackets serialization error: {}", e)))?;

        conn.execute(
            "INSERT OR REPLACE INTO asset_specs (
                broker_id, connector_type, market_type, symbol,
                status, tick_size, step_size, min_qty, max_qty, min_notional,
                max_leverage, mmr_brackets_json, maker_fee, taker_fee,
                contract_size, quote_to_account_rate, price_precision, qty_precision,
                broker_limits_json, updated_at_ms
             ) VALUES (
                ?1, ?2, ?3, ?4,
                ?5, ?6, ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14,
                ?15, ?16, ?17, ?18,
                ?19, ?20
             )",
            params![
                spec.asset_key.broker_id,
                spec.asset_key.connector_type.as_str(),
                spec.asset_key.market_type.as_str(),
                spec.asset_key.symbol,
                status_str,
                spec.tick_size,
                spec.step_size,
                spec.min_qty,
                spec.max_qty,
                spec.min_notional,
                spec.max_leverage,
                mmr_json,
                spec.maker_fee,
                spec.taker_fee,
                spec.contract_size,
                spec.quote_to_account_rate,
                i64::from(spec.price_precision),
                i64::from(spec.qty_precision),
                spec.broker_limits_json,
                updated_at_ms,
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Nạp `AssetSpec` từ bảng cache `asset_specs`.
    pub fn load_asset_spec(&self, key: &AssetKey) -> Result<Option<AssetSpec>, BotError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT
                    status, tick_size, step_size, min_qty, max_qty, min_notional,
                    max_leverage, mmr_brackets_json, maker_fee, taker_fee,
                    contract_size, quote_to_account_rate, price_precision, qty_precision,
                    broker_limits_json
                 FROM asset_specs
                 WHERE broker_id = ?1 AND connector_type = ?2 AND market_type = ?3 AND symbol = ?4",
            )
            .map_err(db_err)?;

        let mut rows = stmt
            .query(params![
                key.broker_id,
                key.connector_type.as_str(),
                key.market_type.as_str(),
                key.symbol,
            ])
            .map_err(db_err)?;

        let Some(row) = rows.next().map_err(db_err)? else {
            return Ok(None);
        };

        let status_str: String = row.get(0).map_err(db_err)?;
        let status = match status_str.as_str() {
            "Trading" => TradingStatus::Trading,
            "Halted" => TradingStatus::Halted,
            "Delisted" => TradingStatus::Delisted,
            other => {
                return Err(BotError::DatabaseError(format!(
                    "Unknown TradingStatus in SQLite: {}",
                    other
                )));
            }
        };
        let mmr_json: String = row.get(7).map_err(db_err)?;
        let mmr_brackets: Vec<MmrBracket> = serde_json::from_str(&mmr_json).map_err(|e| {
            BotError::DatabaseError(format!("Corrupt mmr_brackets_json in SQLite: {}", e))
        })?;
        let price_prec: i64 = row.get(12).map_err(db_err)?;
        let qty_prec: i64 = row.get(13).map_err(db_err)?;

        // TODO(Chặng 2 / 5-table DB): Nạp trực tiếp market_lot_step_size, base_interval_ms & spec_ext từ bảng con chuẩn
        Ok(Some(AssetSpec {
            asset_key: key.clone(),
            status,
            tick_size: row.get(1).map_err(db_err)?,
            step_size: row.get(2).map_err(db_err)?,
            min_qty: row.get(3).map_err(db_err)?,
            max_qty: row.get(4).map_err(db_err)?,
            min_notional: row.get(5).map_err(db_err)?,
            max_leverage: row.get(6).map_err(db_err)?,
            mmr_brackets,
            maker_fee: row.get(8).map_err(db_err)?,
            taker_fee: row.get(9).map_err(db_err)?,
            contract_size: row.get(10).map_err(db_err)?,
            quote_to_account_rate: row.get(11).map_err(db_err)?,
            price_precision: u32::try_from(price_prec.max(0)).unwrap_or(0),
            qty_precision: u32::try_from(qty_prec.max(0)).unwrap_or(0),
            is_exchange_synced: true,
            broker_limits_json: row.get(14).map_err(db_err)?,
            ..AssetSpec::default()
        }))
    }

    /// Dọn dữ liệu nến hết hạn (`open_time < now_ms - retention_days * 86_400_000`) và chạy `PRAGMA incremental_vacuum(500)`.
    pub fn run_daily_maintenance(&self, retention_days: u64) -> Result<usize, BotError> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let retention_ms_u128 = u128::from(retention_days).saturating_mul(86_400_000);
        let retention_ms = i64::try_from(retention_ms_u128).unwrap_or(i64::MAX);
        let cutoff_ms = now_ms.saturating_sub(retention_ms);

        let conn = self.lock_conn()?;
        let deleted = conn
            .execute(
                "DELETE FROM candles_1m WHERE open_time < ?1",
                params![cutoff_ms],
            )
            .map_err(db_err)?;

        conn.execute_batch("PRAGMA incremental_vacuum(500);")
            .map_err(db_err)?;

        info!(
            "🧹 SQLite daily maintenance completed: deleted {} expired candles (retention_days={}, cutoff_ms={})",
            deleted, retention_days, cutoff_ms
        );
        Ok(deleted)
    }
}

#[async_trait]
impl CandleRepository for SqliteStore {
    /// Lưu nến đơn lẻ
    async fn save_candle(&self, c: Candle) -> Result<(), BotError> {
        self.save_candle_sync(&c)
    }

    /// Lưu danh sách nến (Batch insert dùng Transaction)
    async fn save_candles(&self, candles: Vec<Candle>) -> Result<(), BotError> {
        self.save_candles_sync(&candles)
    }

    /// Truy vấn nến theo khoảng thời gian
    async fn get_candles_by_range(
        &self,
        symbol: &str,
        start: i64,
        end: i64,
    ) -> Result<Vec<Candle>, BotError> {
        self.get_candles_by_range_sync(symbol, start, end)
    }

    /// Lấy nến mới nhất
    async fn get_latest_candle(&self, symbol: &str) -> Result<Option<Candle>, BotError> {
        self.get_latest_candle_sync(symbol)
    }

    /// Lấy nến cũ nhất
    async fn get_oldest_candle(&self, symbol: &str) -> Result<Option<Candle>, BotError> {
        self.get_oldest_candle_sync(symbol)
    }

    /// Đếm số lượng nến
    async fn count_candles(&self, symbol: &str) -> Result<usize, BotError> {
        self.count_candles_sync(symbol)
    }

    /// Xóa dữ liệu cũ
    async fn cleanup_old_data(&self, older_than: i64) -> Result<(), BotError> {
        self.cleanup_old_data_sync(older_than)
    }
}

#[async_trait]
impl StrategyRepository for SqliteStore {
    async fn save_best_dna(&self, d: OptimizedDna) -> Result<(), BotError> {
        self.save_best_dna_sync(&d)
    }

    async fn get_best_dna(
        &self,
        symbol: &str,
        strategy_id: &str,
    ) -> Result<Option<OptimizedDna>, BotError> {
        Ok(self
            .get_best_dna_checked(symbol, strategy_id, None, None)?
            .map(|rec| rec.dna))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDbFile {
        path: PathBuf,
    }

    impl TempDbFile {
        fn new(name: &str) -> Self {
            let unique = format!(
                "bot_engine_test_{}_{}_{}.db",
                name,
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
            );
            let path = std::env::temp_dir().join(unique);
            Self { path }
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

    #[tokio::test]
    async fn test_sqlite_candle_operations() {
        // 1. Khởi tạo In-Memory DB
        let db = SqliteStore::new(":memory:").expect("Failed to create in-memory db");

        let c1 = Candle {
            symbol: "BTCUSDT".to_string(),
            timestamp: 1000,
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 100.0,
            extras: CandleExtras {
                quote_volume: Some(150.0),
                taker_buy_volume: Some(60.0),
                trade_count: Some(12),
            },
        };

        let c2 = Candle {
            symbol: "BTCUSDT".to_string(),
            timestamp: 2000,
            open: 1.5,
            high: 2.5,
            low: 1.0,
            close: 2.0,
            volume: 200.0,
            extras: CandleExtras {
                quote_volume: Some(400.0),
                taker_buy_volume: None,
                trade_count: None,
            },
        };

        // 2. Test Insert
        db.save_candle(c1.clone()).await.unwrap();
        db.save_candle(c2.clone()).await.unwrap();

        // 3. Test Get Latest (giữ nguyên NULL -> None thay vì ép 0.0)
        let latest = db.get_latest_candle("BTCUSDT").await.unwrap().unwrap();
        assert_eq!(latest.timestamp, 2000);
        assert_eq!(latest.extras.quote_volume, Some(400.0));
        assert_eq!(latest.extras.taker_buy_volume, None);
        assert_eq!(latest.extras.trade_count, None);

        // 4. Test Get Range
        let range = db.get_candles_by_range("BTCUSDT", 1000, 2000).await.unwrap();
        assert_eq!(range.len(), 2);

        // 5. Test Cleanup
        db.cleanup_old_data(1500).await.unwrap();
        let range_after = db.get_candles_by_range("BTCUSDT", 0, 5000).await.unwrap();
        assert_eq!(range_after.len(), 1);
        assert_eq!(range_after[0].timestamp, 2000);
    }

    #[tokio::test]
    async fn test_sqlite_active_algo_orders() {
        let db = SqliteStore::new(":memory:").expect("Failed to create in-memory db");

        // 1. Kiểm tra ban đầu rỗng
        assert_eq!(db.get_active_algo_order("BTCUSDT").unwrap(), None);
        assert_eq!(db.get_all_active_algo_orders().unwrap().len(), 0);

        // 2. Lưu active algo order cho BTCUSDT và ETHUSDT
        db.save_active_algo_order("BTCUSDT", 12345678, Some(59_000.0)).unwrap();
        db.save_active_algo_order("ETHUSDT", 87654321, Some(3_200.0)).unwrap();

        // 3. Đọc lại kiểm tra
        let btc = db.get_active_algo_order("BTCUSDT").unwrap().unwrap();
        assert_eq!(btc.0, 12345678);
        assert_eq!(btc.1, Some(59_000.0));

        let all = db.get_all_active_algo_orders().unwrap();
        assert_eq!(all.len(), 2);

        // 4. Xóa BTCUSDT
        db.remove_active_algo_order("BTCUSDT").unwrap();
        assert_eq!(db.get_active_algo_order("BTCUSDT").unwrap(), None);
        assert_eq!(db.get_all_active_algo_orders().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_sqlite_candle_storage_with_extras() {
        let db = SqliteStore::new(":memory:").expect("Failed to create in-memory db");

        let c1 = Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1000,
            open: 2000.0,
            high: 2010.0,
            low: 1990.0,
            close: 2005.0,
            volume: 5.0,
            extras: CandleExtras {
                quote_volume: Some(10025.5),
                taker_buy_volume: Some(3.25),
                trade_count: Some(18),
            },
        };

        // 1. Test single save & get
        db.save_candle(c1.clone()).await.unwrap();
        let latest = db.get_latest_candle("ETHUSDT").await.unwrap().unwrap();
        assert_eq!(latest.symbol, "ETHUSDT");
        assert_eq!(latest.timestamp, 1000);
        assert_eq!(latest.extras.quote_volume, Some(10025.5));
        assert_eq!(latest.extras.taker_buy_volume, Some(3.25));
        assert_eq!(latest.extras.trade_count, Some(18));

        // 2. Test batch save & range query (kết hợp có đầy đủ extras vs None)
        let c2 = Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 2000,
            open: 2005.0,
            high: 2020.0,
            low: 2000.0,
            close: 2015.0,
            volume: 8.0,
            extras: CandleExtras {
                quote_volume: Some(16120.0),
                taker_buy_volume: Some(0.0), // 100% lệnh bán chủ động -> phân biệt với None!
                trade_count: Some(25),
            },
        };
        let c3 = Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 3000,
            open: 2015.0,
            high: 2030.0,
            low: 2010.0,
            close: 2025.0,
            volume: 10.0,
            extras: CandleExtras::default(), // Toàn bộ extras là None -> lưu NULL
        };
        db.save_candles(vec![c2, c3]).await.unwrap();

        let range = db.get_candles_by_range("ETHUSDT", 1000, 3000).await.unwrap();
        assert_eq!(range.len(), 3);
        assert_eq!(range[0].extras.taker_buy_volume, Some(3.25));
        assert_eq!(range[1].extras.taker_buy_volume, Some(0.0));
        assert_eq!(range[2].extras, CandleExtras::default());

        let oldest = db.get_oldest_candle("ETHUSDT").await.unwrap().unwrap();
        assert_eq!(oldest.timestamp, 1000);
        assert_eq!(oldest.extras.quote_volume, Some(10025.5));
        assert_eq!(oldest.extras.trade_count, Some(18));
    }

    #[tokio::test]
    async fn test_sqlite_corrupt_dna_json_returns_none_with_no_silent_empty_vec() {
        let db = SqliteStore::new(":memory:").expect("Failed to create in-memory db");

        // Chèn trực tiếp JSON hỏng vào optimized_params (tình huống DB bị lỗi ghi/cũ)
        {
            let conn = db.lock_conn().unwrap();
            conn.execute(
                "INSERT INTO optimized_params (symbol, strategy_id, dna, mapping, fitness, stats, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    "BTCUSDT",
                    "HELIOS_V3",
                    "{corrupt_dna_json",
                    "{}",
                    12.5,
                    "{}",
                    1_700_000_000_000i64
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO optimized_params (symbol, strategy_id, dna, mapping, fitness, stats, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    "ETHUSDT",
                    "HELIOS_V3",
                    "[1.0, 2.0]",
                    "{corrupt_mapping",
                    10.0,
                    "{}",
                    1_700_000_000_000i64
                ],
            )
            .unwrap();
        }

        // Phải trả về Ok(None), tuyệt đối KHÔNG trả về Some(OptimizedDna { dna: vec![], .. })
        assert_eq!(db.get_best_dna("BTCUSDT", "HELIOS_V3").await.unwrap(), None);
        assert_eq!(
            db.get_best_dna_checked("BTCUSDT", "HELIOS_V3", None, None)
                .unwrap(),
            None
        );
        assert_eq!(db.get_best_dna("ETHUSDT", "HELIOS_V3").await.unwrap(), None);

        // Kiểm tra lưu bản ghi đầy đủ với FNV-1a MSB bật (u64 > i64::MAX) và kiểm định chữ ký/độ rộng
        let mut named = HashMap::new();
        named.insert("atr_period".to_string(), 14.0);
        let record = OptimizedDnaRecord {
            dna: OptimizedDna {
                symbol: "SOLUSDT".to_string(),
                strategy_id: "HELIOS_V3".to_string(),
                dna: vec![14.0, 2.5, 0.75],
                mapping: HashMap::from([("atr_period".to_string(), 0)]),
                fitness: 42.0,
                stats: HashMap::from([("sharpe".to_string(), 2.1)]),
                updated_at: 1_700_000_000_000,
            },
            meta: DnaIntegrityMeta {
                dna_signature: Some(0xFEDC_BA98_7654_3210u64),
                dna_width: Some(3),
                named_params: named,
                expires_at_ms: Some(1_700_086_400_000),
            },
        };
        db.save_best_dna_record(&record).unwrap();

        // Sai signature -> None
        assert_eq!(
            db.get_best_dna_checked("SOLUSDT", "HELIOS_V3", Some(0x1111_2222), Some(3))
                .unwrap(),
            None
        );
        // Sai width -> None
        assert_eq!(
            db.get_best_dna_checked("SOLUSDT", "HELIOS_V3", Some(0xFEDC_BA98_7654_3210u64), Some(4))
                .unwrap(),
            None
        );
        // Đúng signature + width -> khôi phục nguyên vẹn 100%
        let loaded = db
            .get_best_dna_checked("SOLUSDT", "HELIOS_V3", Some(0xFEDC_BA98_7654_3210u64), Some(3))
            .unwrap()
            .expect("valid DNA record");
        assert_eq!(loaded, record);
    }

    #[tokio::test]
    async fn test_sqlite_schema_v2_preserves_state_tables_and_refreshes_cache_tables() {
        let tmp = TempDbFile::new("schema_v2");

        // 1. Tạo DB legacy ở user_version = 0 với dữ liệu trong cả bảng cache và bảng trạng thái tiền thật
        {
            let legacy = Connection::open(tmp.path_str()).unwrap();
            legacy
                .execute_batch(
                    "
                    CREATE TABLE candles_1m (
                        symbol TEXT,
                        open_time BIGINT,
                        open DOUBLE,
                        high DOUBLE,
                        low DOUBLE,
                        close DOUBLE,
                        volume DOUBLE,
                        quote_volume DOUBLE,
                        taker_buy_volume DOUBLE,
                        trade_count BIGINT,
                        PRIMARY KEY (symbol, open_time)
                    );
                    INSERT INTO candles_1m VALUES ('BTCUSDT', 1000, 1.0, 2.0, 0.5, 1.5, 10.0, 15.0, 5.0, 2);

                    CREATE TABLE asset_specs (
                        symbol TEXT PRIMARY KEY,
                        legacy_col TEXT
                    );
                    INSERT INTO asset_specs VALUES ('BTCUSDT', 'old_cache');

                    CREATE TABLE optimized_params (
                        symbol TEXT,
                        strategy_id TEXT,
                        dna TEXT,
                        mapping TEXT,
                        fitness DOUBLE,
                        stats TEXT,
                        updated_at BIGINT,
                        PRIMARY KEY (symbol, strategy_id)
                    );
                    INSERT INTO optimized_params VALUES (
                        'BTCUSDT', 'HELIOS_V3', '[1.0, 2.0]', '{\"a\":0}', 15.0, '{\"winrate\":0.6}', 1700000000000
                    );

                    CREATE TABLE active_algo_orders (
                        symbol TEXT PRIMARY KEY,
                        algo_id BIGINT NOT NULL,
                        sl_price DOUBLE,
                        updated_at BIGINT NOT NULL
                    );
                    INSERT INTO active_algo_orders VALUES ('BTCUSDT', 999111222, 58500.0, 1700000000000);

                    CREATE TABLE trade_history (
                        order_id TEXT PRIMARY KEY,
                        symbol TEXT,
                        side TEXT,
                        price DOUBLE,
                        qty DOUBLE,
                        timestamp BIGINT
                    );
                    INSERT INTO trade_history VALUES ('ORD-1', 'BTCUSDT', 'BUY', 60000.0, 0.01, 1700000000000);
                    PRAGMA user_version = 0;
                    ",
                )
                .unwrap();
        }

        // 2. Mở qua SqliteStore::new -> chạy migration lên Schema v2
        let store = SqliteStore::new(tmp.path_str()).expect("migrate legacy DB to v2");

        {
            let conn = store.lock_conn().unwrap();
            let ver: i64 = conn
                .query_row("PRAGMA user_version;", [], |r| r.get(0))
                .unwrap();
            assert_eq!(ver, 2);

            let candle_cols = table_columns(&conn, "candles_1m").unwrap();
            assert!(candle_cols.contains("taker_buy_quote_vol"));
            assert!(candle_cols.contains("spread_avg"));

            let opt_cols = table_columns(&conn, "optimized_params").unwrap();
            assert!(opt_cols.contains("dna_signature"));
            assert!(opt_cols.contains("dna_width"));
            assert!(opt_cols.contains("expires_at_ms"));

            // Bảng cache asset_specs đã được làm mới (không còn dòng cũ)
            let spec_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM asset_specs", [], |r| r.get(0))
                .unwrap();
            assert_eq!(spec_count, 0);

            // Bảng trade_history được bảo toàn 100%
            let trade_count: i64 = conn
                .query_row("SELECT COUNT(*) FROM trade_history WHERE order_id = 'ORD-1'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(trade_count, 1);
        }

        // Bảng cache candles_1m đã được recreate sạch sẽ
        assert_eq!(store.count_candles("BTCUSDT").await.unwrap(), 0);

        // Bảng trạng thái tiền thật active_algo_orders & optimized_params được bảo toàn 100%
        assert_eq!(
            store.get_active_algo_order("BTCUSDT").unwrap(),
            Some((999111222, Some(58500.0)))
        );
        let preserved_dna = store
            .get_best_dna("BTCUSDT", "HELIOS_V3")
            .await
            .unwrap()
            .expect("preserved optimized_params row");
        assert_eq!(preserved_dna.dna, vec![1.0, 2.0]);
        assert_eq!(preserved_dna.fitness, 15.0);

        // Kiểm tra active_positions và asset_capital_ledger hoạt động đầy đủ
        let key = AssetKey::binance_perp("live_main", "BTCUSDT");
        let pos = ActivePosition {
            asset_key: key.clone(),
            position: PositionCore {
                side: PositionSide::Long,
                qty: 0.05,
                entry_price: 60_000.0,
                break_even_price: Some(60_048.0),
                entry_timestamp: 1_700_000_000_000,
                margin_used: 150.0,
                liquidation_price: Some(57_200.0),
            },
            risk: PositionRiskState {
                initial_sl_price: Some(59_000.0),
                confirmed_sl_price: Some(59_400.0),
                confirmed_tp_price: None,
                highest_favorable_price: 60_800.0,
                peak_timestamp: 1_700_000_120_000,
                opening_playbook_tag: Some("TrendPB".to_string()),
            },
            exchange_refs: ExchangeOrderRefs {
                sl_order_id: Some("999111222".to_string()),
                ..Default::default()
            },
        };
        store.save_active_position(&pos).unwrap();
        assert_eq!(store.load_active_position(&key).unwrap(), Some(pos));
        store.delete_active_position(&key).unwrap();
        assert_eq!(store.load_active_position(&key).unwrap(), None);

        let mut ledger = AssetCapitalLedger::new(key.clone(), 60.0, 20.0, 1_700_000_000_000);
        ledger.record_realized_pnl(15.5, 1_700_000_060_000);
        ledger.lifecycle_state = AssetLifecycleState::RunningActive;
        store.save_capital_ledger(&ledger).unwrap();
        assert_eq!(store.load_capital_ledger(&key).unwrap(), Some(ledger));
    }

    #[tokio::test]
    async fn test_sqlite_run_daily_maintenance_deletes_expired_candles() {
        let tmp = TempDbFile::new("daily_maintenance");
        let store = SqliteStore::new(tmp.path_str()).expect("create temp db");

        let now_ms = chrono::Utc::now().timestamp_millis();
        let day_ms = 86_400_000i64;
        let make_candle = |ts: i64| Candle {
            symbol: "BTCUSDT".to_string(),
            timestamp: ts,
            open: 100.0,
            high: 105.0,
            low: 95.0,
            close: 102.0,
            volume: 10.0,
            extras: CandleExtras::default(),
        };

        store
            .save_candles(vec![
                make_candle(now_ms - 45 * day_ms),
                make_candle(now_ms - 31 * day_ms),
                make_candle(now_ms - 10 * day_ms),
                make_candle(now_ms - 1 * day_ms),
            ])
            .await
            .unwrap();

        let deleted = store.run_daily_maintenance(30).unwrap();
        assert_eq!(deleted, 2);

        let remaining = store
            .get_candles_by_range("BTCUSDT", 0, now_ms + day_ms)
            .await
            .unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().all(|c| c.timestamp >= now_ms - 30 * day_ms));

        // Kiểm tra chống tràn số khi retention_days cực lớn
        assert_eq!(store.run_daily_maintenance(u64::MAX).unwrap(), 0);
    }
}

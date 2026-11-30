use tracing::{info, warn, error};
use rust_decimal::prelude::FromPrimitive;

use binance_sdk::derivatives_trading_usds_futures::websocket_api::{
    WebsocketApi,
    NewAlgoOrderParams as WsNewAlgoOrderParams,
    NewAlgoOrderAlgoTypeEnum as WsNewAlgoOrderAlgoTypeEnum,
    NewAlgoOrderSideEnum as WsNewAlgoOrderSideEnum,
    NewAlgoOrderTypeEnum as WsNewAlgoOrderTypeEnum,
    NewAlgoOrderWorkingTypeEnum as WsNewAlgoOrderWorkingTypeEnum,
    NewAlgoOrderClosePositionEnum as WsNewAlgoOrderClosePositionEnum,
    CancelAlgoOrderParams as WsCancelAlgoOrderParams,
    NewOrderParams as WsNewOrderParams,
    NewOrderSideEnum as WsNewOrderSideEnum,
    NewOrderTypeEnum as WsNewOrderTypeEnum,
    NewOrderReduceOnlyEnum as WsNewOrderReduceOnlyEnum,
};

use binance_sdk::derivatives_trading_usds_futures::rest_api::{
    RestApi,
    CancelAllAlgoOpenOrdersParams,
    CurrentAllAlgoOpenOrdersParams,
    MarkPriceParams,
    MarkPriceResponse,
    NewOrderParams as RestNewOrderParams,
    NewOrderSideEnum as RestNewOrderSideEnum,
    NewOrderTypeEnum as RestNewOrderTypeEnum,
    NewOrderReduceOnlyEnum as RestNewOrderReduceOnlyEnum,
};
use binance_sdk::config::ConfigurationRestApi;
use chrono::Utc;

use crate::models::account_state::AccountEvent;
use crate::models::market_info::MarketFilter;
use crate::error::BotError;
use ferro_trade::broker::actions::Action;
use ferro_trade::broker::policies::RiskPolicy;
use crate::data_engine::sqlite_impl::SqliteStore;
use crate::models::weight_monitor::WeightMonitor;
use std::sync::Arc;
use std::collections::HashMap;
use tokio::sync::{broadcast, RwLock};

/// [E-V2-03] Kết quả quyết định phục hồi của Guard 2 khi đặt Trailing SL mới gặp lỗi -2021 (MarkPrice trượt sát/thủng trigger)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrailingSlRecoveryAction {
    /// MarkPrice vẫn ở phía an toàn so với SL cũ -> Nới đệm tick hợp lệ và đặt lại SL ngay lập tức
    RePlaceAtSafePrice(f64),
    /// MarkPrice đã thủng hẳn SL cũ hoặc không còn biên đặt SL hợp lệ -> Đóng vị thế có kiểm soát ngay lập tức
    ControlledClose,
}

pub struct OrderExecutor {
    #[allow(dead_code)]
    rest_client: Option<RestApi>,
    pub ws_api: Arc<RwLock<Option<WebsocketApi>>>,
    pub active_algo_ids: Arc<RwLock<HashMap<String, i64>>>,
    pub active_tp_algo_ids: Arc<RwLock<HashMap<String, i64>>>,
    market_filter: MarketFilter,
    db_store: Arc<SqliteStore>,
    #[allow(dead_code)]
    monitor: Arc<WeightMonitor>,
    pub active_sl_prices: Arc<RwLock<HashMap<String, f64>>>,
    pub active_tp_prices: Arc<RwLock<HashMap<String, f64>>>,
    account_tx: Option<broadcast::Sender<AccountEvent>>,
}

impl OrderExecutor {
    fn from_parts(
        rest_client: Option<RestApi>,
        market_filter: MarketFilter,
        db_store: Arc<SqliteStore>,
        monitor: Arc<WeightMonitor>,
    ) -> Self {
        // 1. Phục hồi active algo orders từ SQLite nếu có (Persistence Guard sau khi restart bot)
        let (initial_algo_ids, initial_sl_prices) = match db_store.get_all_active_algo_orders() {
            Ok(list) => {
                let mut ids = HashMap::new();
                let mut sls = HashMap::new();
                for (sym, algo_id, sl_price) in list {
                    ids.insert(sym.clone(), algo_id);
                    if let Some(sl) = sl_price {
                        sls.insert(sym, sl);
                    }
                }
                (ids, sls)
            }
            Err(e) => {
                tracing::error!("❌ Không thể nạp active_algo_orders từ SQLite: {:?}", e);
                (HashMap::new(), HashMap::new())
            }
        };

        Self {
            rest_client,
            ws_api: Arc::new(RwLock::new(None)),
            active_algo_ids: Arc::new(RwLock::new(initial_algo_ids)),
            active_tp_algo_ids: Arc::new(RwLock::new(HashMap::new())),
            market_filter,
            db_store,
            monitor,
            active_sl_prices: Arc::new(RwLock::new(initial_sl_prices)),
            active_tp_prices: Arc::new(RwLock::new(HashMap::new())),
            account_tx: None,
        }
    }

    /// Khởi tạo OrderExecutor có kiểm soát lỗi (tránh panic khi build REST config)
    pub fn try_new(
        api_key: String,
        api_secret: String,
        use_testnet: bool,
        market_filter: MarketFilter,
        db_store: Arc<SqliteStore>,
        monitor: Arc<WeightMonitor>,
    ) -> Result<Self, BotError> {
        let rest_conf = ConfigurationRestApi::builder()
            .api_key(api_key)
            .api_secret(api_secret)
            .build()
            .map_err(|e| BotError::Internal(format!("Failed to build ConfigurationRestApi: {}", e)))?;

        let rest_client = if use_testnet {
            binance_sdk::derivatives_trading_usds_futures::DerivativesTradingUsdsFuturesRestApi::testnet(rest_conf)
        } else {
            binance_sdk::derivatives_trading_usds_futures::DerivativesTradingUsdsFuturesRestApi::production(rest_conf)
        };

        Ok(Self::from_parts(Some(rest_client), market_filter, db_store, monitor))
    }

    pub fn new(api_key: String, api_secret: String, use_testnet: bool, market_filter: MarketFilter, db_store: Arc<SqliteStore>, monitor: Arc<WeightMonitor>) -> Self {
        let rest_client = match ConfigurationRestApi::builder()
            .api_key(api_key)
            .api_secret(api_secret)
            .build()
        {
            Ok(rest_conf) => {
                let client = if use_testnet {
                    binance_sdk::derivatives_trading_usds_futures::DerivativesTradingUsdsFuturesRestApi::testnet(rest_conf)
                } else {
                    binance_sdk::derivatives_trading_usds_futures::DerivativesTradingUsdsFuturesRestApi::production(rest_conf)
                };
                Some(client)
            }
            Err(e) => {
                error!("❌ Không thể khởi tạo ConfigurationRestApi: {:?}", e);
                None
            }
        };

        Self::from_parts(rest_client, market_filter, db_store, monitor)
    }

    /// Gắn kênh broadcast AccountEvent để phát SlTpSynced / SlUpdateRejected
    pub fn with_account_tx(mut self, tx: broadcast::Sender<AccountEvent>) -> Self {
        self.account_tx = Some(tx);
        self
    }

    fn rest_client(&self) -> Result<&RestApi, BotError> {
        self.rest_client
            .as_ref()
            .ok_or_else(|| BotError::Internal("REST client unavailable (ConfigurationRestApi build failed)".to_string()))
    }

    async fn emit_sl_tp_synced(&self, symbol: &str) {
        if let Some(tx) = &self.account_tx {
            let sl_price = self.get_active_sl(symbol).await;
            let tp_price = self.get_active_tp(symbol).await;
            let sl_algo_id = self.get_active_algo_id(symbol).await;
            let tp_algo_id = self.get_active_tp_algo_id(symbol).await;
            let _ = tx.send(AccountEvent::SlTpSynced {
                symbol: symbol.to_string(),
                sl_price,
                tp_price,
                sl_algo_id,
                tp_algo_id,
            });
        }
    }

    fn emit_sl_update_rejected(&self, symbol: &str, reason: impl Into<String>) {
        if let Some(tx) = &self.account_tx {
            let _ = tx.send(AccountEvent::SlUpdateRejected {
                symbol: symbol.to_string(),
                reason: reason.into(),
            });
        }
    }

    /// Thiết lập hoặc cập nhật kết nối WebSocket API
    pub async fn set_ws_api(&self, client: Option<WebsocketApi>) {
        *self.ws_api.write().await = client;
    }

    /// Lấy algo_id đang hoạt động của một symbol
    pub async fn get_active_algo_id(&self, symbol: &str) -> Option<i64> {
        self.active_algo_ids.read().await.get(symbol).copied()
    }

    /// Lưu algo_id mới của một symbol (vào cả RAM và SQLite)
    pub async fn set_active_algo_id(&self, symbol: &str, algo_id: i64) {
        self.active_algo_ids.write().await.insert(symbol.to_string(), algo_id);
        let sl = self.active_sl_prices.read().await.get(symbol).copied();
        if let Err(e) = self.db_store.save_active_algo_order(symbol, algo_id, sl) {
            error!("❌ [{}] Lỗi lưu active_algo_id vào SQLite: {:?}", symbol, e);
        }
    }

    /// Xóa algo_id của một symbol (khỏi cả RAM và SQLite)
    pub async fn clear_active_algo_id(&self, symbol: &str) {
        self.active_algo_ids.write().await.remove(symbol);
        if let Err(e) = self.db_store.remove_active_algo_order(symbol) {
            error!("❌ [{}] Lỗi xóa active_algo_id khỏi SQLite: {:?}", symbol, e);
        }
    }

    /// Chờ WebSocket API sẵn sàng (In-Flight Retry Await cho Fast Reconnect)
    pub async fn wait_ws_ready(&self, max_wait_ms: u64) -> Option<WebsocketApi> {
        let start = tokio::time::Instant::now();
        let timeout = tokio::time::Duration::from_millis(max_wait_ms);
        while start.elapsed() < timeout {
            if let Some(ws) = self.ws_api.read().await.as_ref().cloned() {
                return Some(ws);
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
        }
        None
    }

    /// Lấy mức SL đang kích hoạt trên sàn của một symbol
    pub async fn get_active_sl(&self, symbol: &str) -> Option<f64> {
        self.active_sl_prices.read().await.get(symbol).copied()
    }

    /// Đặt mức SL đang kích hoạt trên sàn của một symbol (vào cả RAM và SQLite)
    pub async fn set_active_sl(&self, symbol: &str, sl: f64) {
        self.active_sl_prices.write().await.insert(symbol.to_string(), sl);
        if let Some(algo_id) = self.active_algo_ids.read().await.get(symbol).copied() {
            if let Err(e) = self.db_store.save_active_algo_order(symbol, algo_id, Some(sl)) {
                error!("❌ [{}] Lỗi lưu active_sl vào SQLite: {:?}", symbol, e);
            }
        }
    }

    /// Xóa mức SL đang kích hoạt trên sàn của một symbol
    pub async fn clear_active_sl(&self, symbol: &str) {
        self.active_sl_prices.write().await.remove(symbol);
    }

    /// Lấy mức TP đang kích hoạt trên sàn của một symbol
    pub async fn get_active_tp(&self, symbol: &str) -> Option<f64> {
        self.active_tp_prices.read().await.get(symbol).copied()
    }

    /// Đặt mức TP đang kích hoạt trên sàn của một symbol (RAM)
    pub async fn set_active_tp(&self, symbol: &str, tp: f64) {
        self.active_tp_prices.write().await.insert(symbol.to_string(), tp);
    }

    /// Xóa mức TP đang kích hoạt trên sàn của một symbol
    pub async fn clear_active_tp(&self, symbol: &str) {
        self.active_tp_prices.write().await.remove(symbol);
    }

    /// Lấy algo_id của lệnh Take Profit đang hoạt động cho một symbol
    pub async fn get_active_tp_algo_id(&self, symbol: &str) -> Option<i64> {
        self.active_tp_algo_ids.read().await.get(symbol).copied()
    }

    /// Lưu algo_id của lệnh Take Profit đang hoạt động cho một symbol
    pub async fn set_active_tp_algo_id(&self, symbol: &str, algo_id: i64) {
        self.active_tp_algo_ids.write().await.insert(symbol.to_string(), algo_id);
    }

    /// Xóa algo_id của lệnh Take Profit cho một symbol
    pub async fn clear_active_tp_algo_id(&self, symbol: &str) {
        self.active_tp_algo_ids.write().await.remove(symbol);
    }

    /// [TODO-STAB-06-RECONCILE] Truy vấn các lệnh Algo đang mở trên sàn Binance để đồng bộ vào RAM & DB
    /// Sử dụng khi bot khởi động lại (Adopt & Protect) hoặc khi phát hiện RAM bị mất algo_id
    pub async fn sync_active_algo_orders(&self, symbol: &str) -> Result<Option<i64>, BotError> {
        let params = CurrentAllAlgoOpenOrdersParams::builder()
            .symbol(symbol.to_string())
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;

        let rest = self.rest_client()?;
        self.monitor.wait_if_needed(1).await;
        match rest.current_all_algo_open_orders(params).await {
            Ok(resp) => {
                let orders = resp.data().await.map_err(|e| BotError::from(e))?;
                let mut found_sl_id: Option<i64> = None;
                let mut found_tp_id: Option<i64> = None;

                for o in orders {
                    if let Some(algo_id) = o.algo_id {
                        let trigger_price: Option<f64> = o.trigger_price.as_ref().and_then(|p| p.parse().ok());
                        let is_tp = matches!(
                            o.order_type.as_deref(),
                            Some("TAKE_PROFIT_MARKET") | Some("TAKE_PROFIT")
                        );
                        if is_tp {
                            if found_tp_id.is_none() {
                                info!("🔍 [{}] Đã đồng bộ Algo TP từ sàn Binance: algo_id={}, trigger_price={:?}", symbol, algo_id, trigger_price);
                                self.set_active_tp_algo_id(symbol, algo_id).await;
                                if let Some(price) = trigger_price {
                                    self.set_active_tp(symbol, price).await;
                                }
                                found_tp_id = Some(algo_id);
                            }
                        } else if found_sl_id.is_none() {
                            info!("🔍 [{}] Đã đồng bộ Algo SL từ sàn Binance: algo_id={}, trigger_price={:?}", symbol, algo_id, trigger_price);
                            self.set_active_algo_id(symbol, algo_id).await;
                            if let Some(price) = trigger_price {
                                self.set_active_sl(symbol, price).await;
                            }
                            found_sl_id = Some(algo_id);
                        }
                    }
                }

                if found_sl_id.is_none() {
                    self.clear_active_algo_id(symbol).await;
                    self.clear_active_sl(symbol).await;
                }
                if found_tp_id.is_none() {
                    self.clear_active_tp_algo_id(symbol).await;
                    self.clear_active_tp(symbol).await;
                }
                Ok(found_sl_id)
            }
            Err(e) => {
                warn!("⚠️ [{}] Không thể query open algo orders từ sàn Binance: {:?}", symbol, e);
                Err(BotError::from(e))
            }
        }
    }

    /// 🛡️ MONOTONIC RATCHET GUARD & NAKED POSITION GUARD (EX-11):
    /// Kiểm tra xem mức SL mới có hợp lệ và chặt hơn mức cũ hay không.
    /// Trả về Some(valid_new_sl) nếu cần cập nhật lên sàn Binance, hoặc None nếu bị chặn/không đổi.
    /// [E-V2-04] Dùng ngưỡng tương đối theo giá (`price * 1e-8`) khi không truyền `tick_size`.
    pub fn evaluate_ratchet_sl(
        is_long: bool,
        old_sl: Option<f64>,
        new_sl_price: Option<f64>,
        has_position: bool,
    ) -> Option<f64> {
        Self::evaluate_ratchet_sl_with_tick(is_long, old_sl, new_sl_price, has_position, 0.0)
    }

    /// 🛡️ [E-V2-04] Phiên bản nhận `tick_size` từ `MarketFilter` để chống đóng băng Trailing SL trên Memecoin
    /// đồng thời tránh spam API Weight khi thay đổi nhỏ hơn nửa tick.
    pub fn evaluate_ratchet_sl_with_tick(
        is_long: bool,
        old_sl: Option<f64>,
        new_sl_price: Option<f64>,
        has_position: bool,
        tick_size: f64,
    ) -> Option<f64> {
        // 1. Chống xóa sổ SL (Naked Position Guard): Có vị thế và đã có SL -> CẤM xóa bằng None!
        if has_position && old_sl.is_some() && new_sl_price.is_none() {
            warn!(
                "🛡️ [NAKED POSITION GUARD BLOCKED] Attempted to wipe out SL {} with None! Guarded & kept existing SL.",
                helios::telemetry::format_adaptive_price(old_sl.unwrap_or(0.0))
            );
            return None;
        }

        // Lọc giá không hợp lệ (NaN / Inf / <= 0)
        if let Some(new) = new_sl_price {
            if !new.is_finite() || new <= 0.0 {
                warn!("🛡️ [MONOTONIC RATCHET BLOCKED] Invalid new_sl_price: {}", new);
                return None;
            }
        }

        let calc_eps = |old: f64| -> f64 {
            let rel_eps = (old.abs() * 1e-8).max(1e-12);
            if tick_size.is_finite() && tick_size > 0.0 {
                (tick_size * 0.5).max(rel_eps)
            } else {
                rel_eps
            }
        };

        match (is_long, old_sl, new_sl_price) {
            // Long: new_sl không được thấp hơn old_sl - eps
            (true, Some(old), Some(new)) => {
                let eps = calc_eps(old);
                if new < old - eps {
                    warn!(
                        "🛡️ [MONOTONIC RATCHET BLOCKED] Long SL retracted from {} to {}. Guarded & kept tighter SL: {}",
                        helios::telemetry::format_adaptive_price(old),
                        helios::telemetry::format_adaptive_price(new),
                        helios::telemetry::format_adaptive_price(old)
                    );
                    None
                } else if (new - old).abs() <= eps {
                    // Mức giá không đổi đáng kể -> No-op, tiết kiệm 100% API Weight
                    None
                } else {
                    Some(new)
                }
            }
            // Short: new_sl không được cao hơn old_sl + eps
            (false, Some(old), Some(new)) => {
                let eps = calc_eps(old);
                if new > old + eps {
                    warn!(
                        "🛡️ [MONOTONIC RATCHET BLOCKED] Short SL retracted from {} to {}. Guarded & kept tighter SL: {}",
                        helios::telemetry::format_adaptive_price(old),
                        helios::telemetry::format_adaptive_price(new),
                        helios::telemetry::format_adaptive_price(old)
                    );
                    None
                } else if (new - old).abs() <= eps {
                    // Mức giá không đổi đáng kể -> No-op, tiết kiệm 100% API Weight
                    None
                } else {
                    Some(new)
                }
            }
            // Chưa có SL cũ mà có SL mới -> Cho phép đặt
            (_, None, Some(new)) => Some(new),
            _ => None,
        }
    }

    /// [E-V2-03] Nhận diện lỗi Binance `-2021` ("Order would immediately trigger") khi đặt STOP_MARKET
    pub fn is_immediate_trigger_error(err_str: &str) -> bool {
        err_str.contains("-2021") || err_str.to_lowercase().contains("would immediately trigger")
    }

    /// Nhận diện lỗi xung đột Algo Order / closePosition trên Binance (-4130, -4061, -4118, already exists)
    pub fn is_algo_conflict_error(err_str: &str) -> bool {
        let lower = err_str.to_lowercase();
        err_str.contains("-4130")
            || err_str.contains("-4061")
            || err_str.contains("-4118")
            || lower.contains("already exists")
    }

    /// [E-V2-03] Guard 2 Pure Decision: Quyết định nới đệm đặt lại SL hay đóng vị thế có kiểm soát khi dính `-2021`
    pub fn decide_trailing_sl_recovery(
        is_long: bool,
        mark_price: f64,
        old_sl: Option<f64>,
        tick_size: f64,
    ) -> TrailingSlRecoveryAction {
        if !mark_price.is_finite() || mark_price <= 0.0 {
            return TrailingSlRecoveryAction::ControlledClose;
        }

        // Nếu MarkPrice đã thủng hẳn mức SL cũ -> Đóng vị thế có kiểm soát ngay lập tức (không bao giờ để hở trần!)
        if let Some(old) = old_sl {
            if old.is_finite() && old > 0.0 {
                if is_long && mark_price <= old {
                    return TrailingSlRecoveryAction::ControlledClose;
                }
                if !is_long && mark_price >= old {
                    return TrailingSlRecoveryAction::ControlledClose;
                }
            }
        }

        // MarkPrice vẫn nằm phía an toàn so với SL cũ -> Tính đệm an toàn (tối thiểu 2 tick hoặc 5 bps) về phía hợp lệ
        let min_tick_buf = if tick_size.is_finite() && tick_size > 0.0 {
            tick_size * 2.0
        } else {
            0.0
        };
        let safe_buffer = min_tick_buf.max(mark_price * 0.0005);

        if is_long {
            let candidate = (mark_price - safe_buffer).max(old_sl.unwrap_or(0.0));
            if candidate.is_finite() && candidate > 0.0 && candidate < mark_price {
                TrailingSlRecoveryAction::RePlaceAtSafePrice(candidate)
            } else {
                TrailingSlRecoveryAction::ControlledClose
            }
        } else {
            let candidate = match old_sl {
                Some(old) if old.is_finite() && old > 0.0 => (mark_price + safe_buffer).min(old),
                _ => mark_price + safe_buffer,
            };
            if candidate.is_finite() && candidate > mark_price {
                TrailingSlRecoveryAction::RePlaceAtSafePrice(candidate)
            } else {
                TrailingSlRecoveryAction::ControlledClose
            }
        }
    }

    /// [E-V2-03] Đọc MarkPrice hiện tại từ Binance Futures REST API (Weight = 1)
    async fn fetch_mark_price(&self, symbol: &str) -> Option<f64> {
        let rest = self.rest_client().ok()?;
        let params = MarkPriceParams::builder()
            .symbol(symbol.to_string())
            .build()
            .ok()?;
        self.monitor.wait_if_needed(1).await;
        let resp = rest.mark_price(params).await.ok()?;
        let data = resp.data().await.ok()?;
        let price_str = match data {
            MarkPriceResponse::MarkPriceResponse1(single) => single.mark_price,
            MarkPriceResponse::MarkPriceResponse2(list) => list
                .into_iter()
                .find(|item| item.symbol.as_deref() == Some(symbol))
                .and_then(|item| item.mark_price),
            MarkPriceResponse::Other(val) => val
                .get("markPrice")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        };
        price_str
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|p| p.is_finite() && *p > 0.0)
    }

    fn build_conditional_algo_params(
        &self,
        symbol: &str,
        side: WsNewAlgoOrderSideEnum,
        order_type: WsNewAlgoOrderTypeEnum,
        trigger_price: rust_decimal::Decimal,
    ) -> Result<WsNewAlgoOrderParams, BotError> {
        WsNewAlgoOrderParams::builder(
            WsNewAlgoOrderAlgoTypeEnum::Conditional,
            symbol.to_string(),
            side,
            order_type,
        )
        .trigger_price(trigger_price)
        .close_position(Some(WsNewAlgoOrderClosePositionEnum::True))
        .working_type(WsNewAlgoOrderWorkingTypeEnum::MarkPrice)
        .build()
        .map_err(|e| BotError::Internal(e.to_string()))
    }

    async fn cancel_ws_algo_order(&self, ws: &WebsocketApi, symbol: &str, algo_id: i64, label: &str) -> bool {
        match WsCancelAlgoOrderParams::builder().algo_id(algo_id).build() {
            Ok(p_cancel) => match ws.cancel_algo_order(p_cancel).await {
                Ok(_) => {
                    info!("🧹 [{}] Đã hủy Algo {} (ID: {}) qua WebSocket API.", symbol, label, algo_id);
                    true
                }
                Err(e) => {
                    warn!("⚠️ [{}] Lỗi hủy Algo {} (ID: {}) qua WS: {:?}", symbol, label, algo_id, e);
                    false
                }
            },
            Err(e) => {
                warn!("⚠️ [{}] Không thể build WsCancelAlgoOrderParams cho {} (ID: {}): {:?}", symbol, label, algo_id, e);
                false
            }
        }
    }

    async fn cancel_all_rest_algo_orders(&self, symbol: &str) {
        let rest = match self.rest_client() {
            Ok(r) => r,
            Err(e) => {
                warn!("⚠️ [{}] Không thể dọn Algo Orders mồ côi qua REST: {:?}", symbol, e);
                return;
            }
        };
        match CancelAllAlgoOpenOrdersParams::builder(symbol.to_string()).build() {
            Ok(p_cancel) => {
                self.monitor.wait_if_needed(1).await;
                if let Err(e) = rest.cancel_all_algo_open_orders(p_cancel).await {
                    warn!("⚠️ [{}] Lỗi cancel_all_algo_open_orders qua REST: {:?}", symbol, e);
                }
            }
            Err(e) => {
                warn!("⚠️ [{}] Không thể build CancelAllAlgoOpenOrdersParams: {:?}", symbol, e);
            }
        }
    }

    /// Đặt hoặc thay thế lệnh TAKE_PROFIT_MARKET (MarkPrice, closePosition=true) theo cơ chế Place-Before-Cancel
    async fn place_or_replace_tp_algo(
        &self,
        ws: &WebsocketApi,
        symbol: &str,
        tp_side: WsNewAlgoOrderSideEnum,
        tp_price: f64,
    ) -> Result<(), BotError> {
        if !tp_price.is_finite() || tp_price <= 0.0 {
            return Err(BotError::MarketFilterError(format!("Invalid TP price: {}", tp_price)));
        }
        let rounded_tp = self.format_price_decimal(tp_price)?;
        let p_tp = self.build_conditional_algo_params(
            symbol,
            tp_side,
            WsNewAlgoOrderTypeEnum::TakeProfitMarket,
            rounded_tp,
        )?;

        let old_tp_id_opt = self.get_active_tp_algo_id(symbol).await;
        let mut conflict_cleared = false;

        for attempt in 1..=2 {
            match ws.new_algo_order(p_tp.clone()).await {
                Ok(resp) => {
                    info!(
                        "🎯 [{}] Đã đặt TAKE_PROFIT_MARKET (MarkPrice, closePosition=true) tại: {}",
                        symbol, rounded_tp
                    );
                    self.set_active_tp(symbol, tp_price).await;
                    let new_tp_id = resp.data().ok().and_then(|d| d.algo_id);
                    if let Some(id) = new_tp_id {
                        self.set_active_tp_algo_id(symbol, id).await;
                    } else if !conflict_cleared && old_tp_id_opt.is_some() {
                        self.clear_active_tp_algo_id(symbol).await;
                    }
                    if !conflict_cleared {
                        if let Some(old_id) = old_tp_id_opt {
                            if Some(old_id) != new_tp_id {
                                self.cancel_ws_algo_order(ws, symbol, old_id, "TP cũ").await;
                            }
                        }
                    }
                    return Ok(());
                }
                Err(e) => {
                    let err_str = e.to_string();
                    if attempt == 1 && Self::is_algo_conflict_error(&err_str) {
                        warn!(
                            "🔄 [{}] TP Place-Before-Cancel gặp xung đột ({}), hủy TP cũ trước khi đặt lại...",
                            symbol, err_str
                        );
                        let mut target_cancel_id = old_tp_id_opt;
                        if target_cancel_id.is_none() {
                            let _ = self.sync_active_algo_orders(symbol).await;
                            target_cancel_id = self.get_active_tp_algo_id(symbol).await;
                        }
                        if let Some(old_id) = target_cancel_id {
                            self.cancel_ws_algo_order(ws, symbol, old_id, "TP cũ").await;
                            self.clear_active_tp_algo_id(symbol).await;
                        }
                        conflict_cleared = true;
                        continue;
                    }
                    return Err(BotError::Internal(format!(
                        "Failed to place TAKE_PROFIT_MARKET at {}: {}",
                        rounded_tp, err_str
                    )));
                }
            }
        }

        Err(BotError::Internal(format!(
            "Failed to place TAKE_PROFIT_MARKET at {}",
            rounded_tp
        )))
    }

    async fn clear_tracked_sl_tp(&self, symbol: &str, ws_opt: Option<&WebsocketApi>) {
        if let Some(ws) = ws_opt {
            if let Some(sl_id) = self.get_active_algo_id(symbol).await {
                self.cancel_ws_algo_order(ws, symbol, sl_id, "SL cũ").await;
            }
            if let Some(tp_id) = self.get_active_tp_algo_id(symbol).await {
                self.cancel_ws_algo_order(ws, symbol, tp_id, "TP cũ").await;
            }
        }
        self.clear_active_sl(symbol).await;
        self.clear_active_algo_id(symbol).await;
        self.clear_active_tp(symbol).await;
        self.clear_active_tp_algo_id(symbol).await;
        self.emit_sl_tp_synced(symbol).await;
    }

    /// Gửi lệnh Market reduce_only=true (WS ưu tiên -> REST fallback) để đóng vị thế an toàn, tuyệt đối chống lật chiều
    async fn send_reduce_only_market_close(
        &self,
        symbol: &str,
        is_long: bool,
        qty_abs: f64,
        label: &str,
    ) -> Result<(), BotError> {
        let dec_qty = self.format_qty_decimal(qty_abs)?;
        let ws_close_side = if is_long {
            WsNewOrderSideEnum::Sell
        } else {
            WsNewOrderSideEnum::Buy
        };

        let close_params = WsNewOrderParams::builder(
            symbol.to_string(),
            ws_close_side,
            WsNewOrderTypeEnum::Market,
        )
        .quantity(dec_qty)
        .reduce_only(WsNewOrderReduceOnlyEnum::True)
        .build()
        .map_err(|e| BotError::Internal(e.to_string()))?;

        let mut closed_successfully = false;
        let ws_opt = self.wait_ws_ready(1000).await;
        if let Some(ws_panic) = &ws_opt {
            match ws_panic.new_order(close_params).await {
                Ok(res) => {
                    if let Ok(data) = res.data() {
                        error!(
                            "🚨 [{}] {} THÀNH CÔNG qua WebSocket (reduceOnly=true)! OrderID: {:?}",
                            symbol, label, data.order_id
                        );
                        closed_successfully = true;
                    }
                }
                Err(e) => {
                    warn!(
                        "⚠️ [{}] Lỗi gửi {} qua WebSocket: {:?}. Chuyển sang REST fallback...",
                        symbol, label, e
                    );
                }
            }
        }

        if !closed_successfully {
            warn!("⚠️ [{}] Kích hoạt Last-Resort REST {} (reduceOnly=true)...", symbol, label);
            let rest_side = if is_long {
                RestNewOrderSideEnum::Sell
            } else {
                RestNewOrderSideEnum::Buy
            };
            let rest_params = RestNewOrderParams::builder(
                symbol.to_string(),
                rest_side,
                RestNewOrderTypeEnum::Market,
            )
            .quantity(dec_qty)
            .reduce_only(RestNewOrderReduceOnlyEnum::True)
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;

            let rest = self.rest_client()?;
            self.monitor.wait_if_needed(1).await;
            match rest.new_order(rest_params).await {
                Ok(res) => {
                    if let Ok(data) = res.data().await {
                        error!(
                            "🚨 [{}] LAST-RESORT REST {} THÀNH CÔNG (reduceOnly=true)! OrderID: {:?}",
                            symbol, label, data.order_id
                        );
                        closed_successfully = true;
                    }
                }
                Err(e) => {
                    error!(
                        "💥 [CATASTROPHIC FAILURE] [{}] KHÔNG THỂ {} QUA CẢ WS LẪN REST: {:?}",
                        symbol, label, e
                    );
                    return Err(BotError::Internal(format!(
                        "Catastrophic failure closing position for {} ({}): {}",
                        symbol, label, e
                    )));
                }
            }
        }

        if closed_successfully {
            self.clear_tracked_sl_tp(symbol, ws_opt.as_ref()).await;
            Ok(())
        } else {
            Err(BotError::Internal(format!(
                "Failed to close position for {} ({})",
                symbol, label
            )))
        }
    }

    /// [E-V2-03] Đóng vị thế khẩn cấp có kiểm soát (WS ưu tiên -> REST fallback) nhằm triệt tiêu 100% Naked Position
    async fn controlled_close_position(
        &self,
        symbol: &str,
        is_long: bool,
        qty_abs: f64,
        reason: &str,
    ) -> Result<(), BotError> {
        let label = format!("CONTROLLED CLOSE ({})", reason);
        self.send_reduce_only_market_close(symbol, is_long, qty_abs, &label).await
    }

    /// [TODO-AUDIT-NEW-10] Trích xuất giá Stop Loss từ Action
    /// Ưu tiên trích xuất từ RiskPolicy::FixedPrice { sl_price, .. } (chuẩn Helios V3),
    /// fallback sang trường stop trực tiếp hoặc new_sl_price của UpdateTradeSlTp.
    pub fn extract_sl_price(action: &Action) -> Option<f64> {
        match action {
            Action::Buy { stop, policy, .. } | Action::Sell { stop, policy, .. } => {
                if let Some(RiskPolicy::FixedPrice { sl_price: Some(sl), .. }) = policy {
                    Some(*sl)
                } else {
                    *stop
                }
            }
            Action::UpdateTradeSlTp { new_sl_price, .. } => *new_sl_price,
            _ => None,
        }
    }

    /// Trích xuất giá Take Profit mục tiêu từ RiskPolicy::FixedPrice { tp_price, .. }
    /// hoặc từ trường new_tp_price của Action::UpdateTradeSlTp.
    pub fn extract_tp_price(action: &Action) -> Option<f64> {
        match action {
            Action::Buy { policy, .. } | Action::Sell { policy, .. } => {
                if let Some(RiskPolicy::FixedPrice { tp_price, .. }) = policy {
                    *tp_price
                } else {
                    None
                }
            }
            Action::UpdateTradeSlTp { new_tp_price, .. } => *new_tp_price,
            _ => None,
        }
    }

    /// Tính toán khối lượng giao dịch hợp lệ
    pub fn calculate_order_size(&self, risk_usdt: f64, current_price: f64, leverage: f64) -> Result<f64, BotError> {
        if !current_price.is_finite() || current_price <= 0.0 {
            return Err(BotError::Internal("Giá thị trường không hợp lệ".to_string()));
        }
        if !risk_usdt.is_finite() || risk_usdt <= 0.0 || !leverage.is_finite() || leverage <= 0.0 {
            return Err(BotError::MarketFilterError(format!(
                "Tham số khối lượng không hợp lệ (risk_usdt={}, leverage={})",
                risk_usdt, leverage
            )));
        }

        // Tính số lượng Coin (Qty)
        let raw_qty = (risk_usdt * leverage) / current_price;
        
        // Làm tròn theo Market Filter step_size
        let qty = self.market_filter.round_qty(raw_qty);

        // [E-V2-04] Kiểm tra min_qty & max_qty động từ MarketFilter
        if !qty.is_finite() || qty <= 0.0 || qty < self.market_filter.min_qty {
            return Err(BotError::MarketFilterError(format!(
                "Khối lượng lệnh ({}) nhỏ hơn Min Qty ({})",
                qty, self.market_filter.min_qty
            )));
        }
        if self.market_filter.max_qty > 0.0 && qty > self.market_filter.max_qty {
            return Err(BotError::MarketFilterError(format!(
                "Khối lượng lệnh ({}) vượt quá Max Qty ({})",
                qty, self.market_filter.max_qty
            )));
        }

        // [E-V2-04] Kiểm tra Min Notional động từ MarketFilter thay vì hardcode $5.0
        let min_notional = if self.market_filter.min_notional.is_finite() && self.market_filter.min_notional > 0.0 {
            self.market_filter.min_notional
        } else {
            5.0
        };
        let notional = qty * current_price;
        if notional < min_notional {
            return Err(BotError::MarketFilterError(format!(
                "Giá trị lệnh ({:.2} USDT) nhỏ hơn Min Notional ({:.2} USDT)",
                notional, min_notional
            )));
        }

        Ok(qty)
    }

    /// [E-V2-04] Làm tròn giá thành Decimal chuẩn theo tick_size của sàn (Fail-Closed, loại bỏ .unwrap())
    fn format_price_decimal(&self, price: f64) -> Result<rust_decimal::Decimal, BotError> {
        if !price.is_finite() || price <= 0.0 {
            return Err(BotError::MarketFilterError(format!(
                "Giá không hợp lệ để chuyển sang Decimal: {}",
                price
            )));
        }
        let rounded = self.market_filter.round_price(price);
        let decimals = MarketFilter::count_decimals(self.market_filter.tick_size);
        let dec = rust_decimal::Decimal::from_f64(rounded).ok_or_else(|| {
            BotError::MarketFilterError(format!(
                "Không thể chuyển đổi giá {} (rounded={}) sang Decimal",
                price, rounded
            ))
        })?;
        Ok(dec.round_dp(decimals))
    }

    /// [E-V2-04] Làm tròn khối lượng thành Decimal chuẩn theo step_size của sàn (Fail-Closed, loại bỏ .unwrap())
    fn format_qty_decimal(&self, qty: f64) -> Result<rust_decimal::Decimal, BotError> {
        if !qty.is_finite() || qty <= 0.0 {
            return Err(BotError::MarketFilterError(format!(
                "Khối lượng không hợp lệ để chuyển sang Decimal: {}",
                qty
            )));
        }
        let rounded = self.market_filter.round_qty(qty);
        let decimals = MarketFilter::count_decimals(self.market_filter.step_size);
        let dec = rust_decimal::Decimal::from_f64(rounded).ok_or_else(|| {
            BotError::MarketFilterError(format!(
                "Không thể chuyển đổi khối lượng {} (rounded={}) sang Decimal",
                qty, rounded
            ))
        })?;
        Ok(dec.round_dp(decimals))
    }

    /// Xử lý cập nhật Trailing SL (Place-Before-Cancel / Zero Naked SL Gap) và/hoặc TP
    async fn handle_update_trade_sl_tp(
        &self,
        symbol: &str,
        new_sl_price: Option<f64>,
        new_tp_price: Option<f64>,
        current_price: f64,
        position_amt: f64,
    ) -> Result<(), BotError> {
        let old_sl = self.get_active_sl(symbol).await;
        let has_position = position_amt.abs() > 0.0;
        let is_long = position_amt > 0.0;

        // 🛡️ Đánh giá qua Monotonic Ratchet Guard & Naked Position Guard (theo tick_size của cặp tài sản)
        let sl_to_place = Self::evaluate_ratchet_sl_with_tick(
            is_long,
            old_sl,
            new_sl_price,
            has_position,
            self.market_filter.tick_size,
        );

        let old_tp = self.get_active_tp(symbol).await;
        let tp_eps = if self.market_filter.tick_size.is_finite() && self.market_filter.tick_size > 0.0 {
            self.market_filter.tick_size * 0.5
        } else {
            1e-12
        };
        let mut tp_to_place = if has_position {
            new_tp_price.filter(|tp| {
                tp.is_finite()
                    && *tp > 0.0
                    && old_tp.map_or(true, |old| (*tp - old).abs() > tp_eps)
            })
        } else {
            None
        };

        if sl_to_place.is_none() && tp_to_place.is_none() {
            // Bị Ratchet chặn hoặc mức giá không đổi -> No-op, hoàn tất an toàn
            return Ok(());
        }

        // 1. Chờ kết nối WebSocket API sẵn sàng (tối đa 1500ms nếu đang Fast Reconnect)
        let ws = match self.wait_ws_ready(1500).await {
            Some(w) => w,
            None => {
                error!("❌ [{}] Không thể cập nhật SL/TP: WebSocket API không kết nối sau 1500ms!", symbol);
                if sl_to_place.is_some() {
                    self.emit_sl_update_rejected(symbol, "WebSocket Trade API unavailable");
                }
                return Err(BotError::Internal("WebSocket Trade API unavailable".to_string()));
            }
        };

        let close_algo_side = if is_long {
            WsNewAlgoOrderSideEnum::Sell
        } else {
            WsNewAlgoOrderSideEnum::Buy
        };

        // 2. Cập nhật Trailing SL theo Place-Before-Cancel (Zero Naked SL Gap)
        if let Some(sl_target_init) = sl_to_place {
            let mut old_algo_id_opt = self.get_active_algo_id(symbol).await;
            let mut target_sl = sl_target_init;
            let mut rounded_sl = match self.format_price_decimal(target_sl) {
                Ok(d) => d,
                Err(e) => {
                    self.emit_sl_update_rejected(symbol, e.to_string());
                    return Err(e);
                }
            };
            let mut p_sl = match self.build_conditional_algo_params(
                symbol,
                close_algo_side.clone(),
                WsNewAlgoOrderTypeEnum::StopMarket,
                rounded_sl,
            ) {
                Ok(p) => p,
                Err(e) => {
                    self.emit_sl_update_rejected(symbol, e.to_string());
                    return Err(e);
                }
            };

            let mut conflict_cleared = false;
            let mut success = false;
            // Tối đa 4 vòng: tối đa 1 lần clear conflict (-4130/-4061/-4118) + tối đa 3 lần đặt/phục hồi -2021
            for attempt in 1..=4 {
                match ws.new_algo_order(p_sl.clone()).await {
                    Ok(resp) => {
                        let old_sl_str = old_sl
                            .map(helios::telemetry::format_adaptive_price)
                            .unwrap_or_else(|| "None".to_string());
                        info!(
                            "🛡️ [TRAILING SL UPDATE WS] Symbol: {} | SL Ratchet: {} -> {}",
                            symbol,
                            old_sl_str,
                            helios::telemetry::format_adaptive_price(target_sl)
                        );
                        self.set_active_sl(symbol, target_sl).await;
                        let new_id_opt = resp.data().ok().and_then(|d| d.algo_id);
                        if let Some(new_id) = new_id_opt {
                            self.set_active_algo_id(symbol, new_id).await;
                            info!("📌 [{}] Đã lưu new algo_id = {} qua WebSocket API", symbol, new_id);
                        } else if !conflict_cleared && old_algo_id_opt.is_some() {
                            self.clear_active_algo_id(symbol).await;
                        }

                        // Place-Before-Cancel: CHỈ hủy old_algo_id SAU KHI new_algo_order đã khớp thành công
                        if !conflict_cleared {
                            if let Some(old_id) = old_algo_id_opt {
                                if Some(old_id) != new_id_opt {
                                    self.cancel_ws_algo_order(&ws, symbol, old_id, "SL cũ (Place-Before-Cancel)").await;
                                }
                            }
                        }

                        success = true;
                        break;
                    }
                    Err(e) => {
                        let err_str = e.to_string();
                        if !conflict_cleared && Self::is_algo_conflict_error(&err_str) {
                            warn!(
                                "🔄 [{}] Place-Before-Cancel gặp xung đột closePosition ({}), hủy SL cũ trước khi đặt lại ngay...",
                                symbol, err_str
                            );
                            if old_algo_id_opt.is_none() {
                                if let Ok(Some(synced_id)) = self.sync_active_algo_orders(symbol).await {
                                    old_algo_id_opt = Some(synced_id);
                                }
                            }
                            if let Some(old_id) = old_algo_id_opt {
                                self.cancel_ws_algo_order(&ws, symbol, old_id, "SL cũ (conflict fallback)").await;
                                self.clear_active_algo_id(symbol).await;
                                old_algo_id_opt = None;
                            } else {
                                // Không tìm thấy SL algo_id riêng -> dọn các algo mồ côi qua REST
                                let preserved_tp = self.get_active_tp(symbol).await;
                                self.cancel_all_rest_algo_orders(symbol).await;
                                self.clear_active_algo_id(symbol).await;
                                self.clear_active_tp_algo_id(symbol).await;
                                self.clear_active_tp(symbol).await;
                                if tp_to_place.is_none() && has_position {
                                    tp_to_place = preserved_tp;
                                }
                                info!("🧹 [{}] Đã dọn sạch Algo Orders mồ côi qua REST trước khi đặt SL mới.", symbol);
                            }
                            conflict_cleared = true;
                            continue;
                        } else if Self::is_immediate_trigger_error(&err_str) {
                            warn!(
                                "🚨 [GUARD 2: -2021 DETECTED] [{}] Trailing SL {} sẽ kích hoạt ngay theo MarkPrice (attempt {}/4). Đang đọc MarkPrice thực tế để xử lý...",
                                symbol, rounded_sl, attempt
                            );
                            let mark_price = self.fetch_mark_price(symbol).await.unwrap_or(current_price);
                            match Self::decide_trailing_sl_recovery(is_long, mark_price, old_sl, self.market_filter.tick_size) {
                                TrailingSlRecoveryAction::RePlaceAtSafePrice(safe_sl) => {
                                    let rounded_safe_f64 = self.market_filter.round_price(safe_sl);
                                    let still_valid_side = if is_long {
                                        rounded_safe_f64 > 0.0 && rounded_safe_f64 < mark_price
                                    } else {
                                        rounded_safe_f64.is_finite() && rounded_safe_f64 > mark_price
                                    };
                                    if still_valid_side {
                                        warn!(
                                            "🛡️ [GUARD 2 RE-PLACE] [{}] MarkPrice={} | Nới đệm SL an toàn {} -> {} và đặt lại ngay!",
                                            symbol,
                                            helios::telemetry::format_adaptive_price(mark_price),
                                            helios::telemetry::format_adaptive_price(target_sl),
                                            helios::telemetry::format_adaptive_price(rounded_safe_f64)
                                        );
                                        target_sl = rounded_safe_f64;
                                        rounded_sl = match self.format_price_decimal(target_sl) {
                                            Ok(d) => d,
                                            Err(fe) => {
                                                self.emit_sl_update_rejected(symbol, fe.to_string());
                                                return Err(fe);
                                            }
                                        };
                                        p_sl = match self.build_conditional_algo_params(
                                            symbol,
                                            close_algo_side.clone(),
                                            WsNewAlgoOrderTypeEnum::StopMarket,
                                            rounded_sl,
                                        ) {
                                            Ok(p) => p,
                                            Err(be) => {
                                                self.emit_sl_update_rejected(symbol, be.to_string());
                                                return Err(be);
                                            }
                                        };
                                        continue;
                                    } else if has_position {
                                        warn!(
                                            "🚨 [GUARD 2 CONTROLLED CLOSE] [{}] MarkPrice={} quá sát không thể đặt SL sau làm tròn ({}). Đóng vị thế có kiểm soát!",
                                            symbol,
                                            helios::telemetry::format_adaptive_price(mark_price),
                                            helios::telemetry::format_adaptive_price(rounded_safe_f64)
                                        );
                                        self.emit_sl_update_rejected(
                                            symbol,
                                            format!("Guard 2 (-2021 no valid tick room near MarkPrice={})", mark_price),
                                        );
                                        return self.controlled_close_position(
                                            symbol,
                                            is_long,
                                            position_amt.abs(),
                                            "Guard 2 (-2021 no valid tick room)",
                                        ).await;
                                    }
                                }
                                TrailingSlRecoveryAction::ControlledClose => {
                                    if has_position {
                                        warn!(
                                            "🚨 [GUARD 2 CONTROLLED CLOSE] [{}] MarkPrice={} đã thủng SL cũ ({:?}). Đóng vị thế có kiểm soát ngay lập tức để triệt tiêu Naked Position!",
                                            symbol,
                                            helios::telemetry::format_adaptive_price(mark_price),
                                            old_sl
                                        );
                                        self.emit_sl_update_rejected(
                                            symbol,
                                            format!("Guard 2 (-2021 MarkPrice={} breached old SL)", mark_price),
                                        );
                                        return self.controlled_close_position(
                                            symbol,
                                            is_long,
                                            position_amt.abs(),
                                            "Guard 2 (-2021 MarkPrice breached old SL)",
                                        ).await;
                                    }
                                    return Ok(());
                                }
                            }
                        } else {
                            warn!("⚠️ [{}] Thử lần {}/4 đặt Trailing SL qua WS thất bại ({}), thử lại sau 20ms...", symbol, attempt, err_str);
                            tokio::time::sleep(tokio::time::Duration::from_millis(20)).await;
                        }
                    }
                }
            }

            if !success {
                // Nếu chưa hề hủy old_algo_id trong Place-Before-Cancel -> SL cũ vẫn đang bảo vệ vị thế!
                if !conflict_cleared && old_algo_id_opt.is_some() {
                    let msg = format!("Failed to place new Trailing SL at {} (existing SL preserved)", rounded_sl);
                    error!("❌ [{}] {}", symbol, msg);
                    self.emit_sl_update_rejected(symbol, msg.clone());
                    return Err(BotError::Internal(msg));
                }

                // 🛡️ [E-V2-03] Guard 2 Last-Resort: Đã hủy SL cũ -> Tuyệt đối không bỏ mặc vị thế hở trần!
                if has_position {
                    if let Some(fallback_old_sl) = old_sl {
                        if let Ok(old_dec) = self.format_price_decimal(fallback_old_sl) {
                            if let Ok(p_restore) = self.build_conditional_algo_params(
                                symbol,
                                close_algo_side.clone(),
                                WsNewAlgoOrderTypeEnum::StopMarket,
                                old_dec,
                            ) {
                                if let Ok(resp) = ws.new_algo_order(p_restore).await {
                                    warn!(
                                        "🛡️ [GUARD 2 FALLBACK RESTORE] [{}] Đã khôi phục SL cũ {} thành công sau khi cập nhật SL mới thất bại!",
                                        symbol, old_dec
                                    );
                                    self.set_active_sl(symbol, fallback_old_sl).await;
                                    if let Ok(data) = resp.data() {
                                        if let Some(restored_id) = data.algo_id {
                                            self.set_active_algo_id(symbol, restored_id).await;
                                        }
                                    }
                                    self.emit_sl_tp_synced(symbol).await;
                                    return Ok(());
                                }
                            }
                        }
                    }
                    error!(
                        "🚨 [GUARD 2 CRITICAL] [{}] Không thể đặt SL mới ({}) lẫn khôi phục SL cũ -> Kích hoạt Controlled Close triệt tiêu Naked Position!",
                        symbol, rounded_sl
                    );
                    let _ = self.controlled_close_position(
                        symbol,
                        is_long,
                        position_amt.abs(),
                        "Guard 2 (Trailing SL failed & restore failed)",
                    ).await;
                }
                let msg = format!("Failed to place Trailing SL at {}", rounded_sl);
                error!("❌ [{}] {}", symbol, msg);
                self.emit_sl_update_rejected(symbol, msg.clone());
                return Err(BotError::Internal(msg));
            }
        }

        // 3. Cập nhật Take Profit nếu có (lỗi TP chỉ warn sạch, KHÔNG chặn hay làm hỏng SL)
        if let Some(tp_price) = tp_to_place {
            if let Err(e) = self.place_or_replace_tp_algo(
                &ws,
                symbol,
                close_algo_side,
                tp_price,
            ).await {
                warn!(
                    "⚠️ [{}] Không thể cập nhật TAKE_PROFIT_MARKET tại {}: {:?} (SL vẫn được giữ nguyên)",
                    symbol, tp_price, e
                );
            }
        }

        self.emit_sl_tp_synced(symbol).await;
        Ok(())
    }

    /// Thực thi tín hiệu giao dịch
    pub async fn execute_action(
        &self, 
        symbol: &str, 
        action: Action, 
        current_price: f64, 
        available_balance: f64,
        position_amt: f64,
        leverage: f64
    ) -> Result<(), BotError> {
        if let Action::UpdateTradeSlTp { new_sl_price, new_tp_price, .. } = &action {
            return self.handle_update_trade_sl_tp(
                symbol,
                *new_sl_price,
                *new_tp_price,
                current_price,
                position_amt,
            ).await;
        }

        let initial_sl = Self::extract_sl_price(&action);
        let initial_tp = Self::extract_tp_price(&action);
        let mut sl_price_to_set = None;
        let mut tp_price_to_set = None;
        let (side, is_close_all, risk_percentage) = match action {
            Action::Buy { size, .. } => {
                sl_price_to_set = initial_sl;
                tp_price_to_set = initial_tp;
                (WsNewOrderSideEnum::Buy, false, size)
            },
            Action::Sell { size, .. } => {
                sl_price_to_set = initial_sl;
                tp_price_to_set = initial_tp;
                (WsNewOrderSideEnum::Sell, false, size)
            },
            Action::ClosePosition { .. } | Action::CloseLongs { .. } | Action::CloseShorts { .. } => {
                // Đảo ngược vị thế hiện tại để đóng lệnh
                if position_amt > 0.0 {
                    (WsNewOrderSideEnum::Sell, true, 0.0)
                } else if position_amt < 0.0 {
                    (WsNewOrderSideEnum::Buy, true, 0.0)
                } else {
                    info!("ℹ️ [{}] Nhận tín hiệu Close nhưng đang không có vị thế mở.", symbol);
                    return Ok(());
                }
            },
            _ => {
                info!("ℹ️ [{}] Bỏ qua Action không hỗ trợ: {:?}", symbol, action);
                return Ok(());
            }
        };

        // Fail-closed pre-check SL price trước khi gửi Market Order vào sàn
        let preformatted_sl = match sl_price_to_set {
            Some(sl) => Some(self.format_price_decimal(sl)?),
            None => None,
        };

        let qty = if is_close_all {
            position_amt.abs()
        } else {
            let risk_usdt = available_balance * risk_percentage;
            let target_qty = self.calculate_order_size(risk_usdt, current_price, leverage)?;
            
            // Binance One-way Mode logic: to reverse a position, we must add the current position size
            match side {
                WsNewOrderSideEnum::Buy => {
                    if position_amt < 0.0 {
                        // Đang Short, muốn Buy -> Phải đóng Short trước rồi mới mở Long
                        target_qty + position_amt.abs()
                    } else {
                        target_qty
                    }
                }
                WsNewOrderSideEnum::Sell => {
                    if position_amt > 0.0 {
                        // Đang Long, muốn Sell -> Phải đóng Long trước rồi mới mở Short
                        target_qty + position_amt
                    } else {
                        target_qty
                    }
                }
            }
        };

        info!("🚀 [{}] Chuẩn bị gửi lệnh: {:?} Qty: {:.4} @ Market (WebSocket API)", symbol, side, qty);

        let dec_qty = self.format_qty_decimal(qty)?;

        let mut params_builder = WsNewOrderParams::builder(
            symbol.to_string(),
            side.clone(),
            WsNewOrderTypeEnum::Market
        )
        .quantity(dec_qty);
        if is_close_all {
            params_builder = params_builder.reduce_only(WsNewOrderReduceOnlyEnum::True);
        }
        let params = params_builder.build().map_err(|e| BotError::Internal(e.to_string()))?;

        let ws = match self.wait_ws_ready(1500).await {
            Some(w) => w,
            None => {
                error!("❌ [{}] Lỗi gửi Market Order: WebSocket API không kết nối sau 1500ms!", symbol);
                return Err(BotError::Internal("WebSocket Trade API unavailable".to_string()));
            }
        };

        match ws.new_order(params).await {
            Ok(res) => {
                let data = res.data().map_err(|e| BotError::Internal(e.to_string()))?;
                info!("✅ [{}] Khớp lệnh thành công qua WebSocket API! OrderID: {:?}", symbol, data.order_id);
                
                // Ghi log vào SQLite TradeHistory
                let order_id_str = data.order_id.map_or("UNKNOWN".to_string(), |id| id.to_string());
                let side_str = match side {
                    WsNewOrderSideEnum::Buy => "BUY",
                    WsNewOrderSideEnum::Sell => "SELL",
                };
                let current_time = Utc::now().timestamp_millis();
                
                if let Err(e) = self.db_store.save_trade_history(
                    &order_id_str,
                    symbol,
                    side_str,
                    current_price,
                    qty,
                    current_time
                ) {
                    error!("❌ [{}] Lỗi ghi log giao dịch vào SQLite: {:?}", symbol, e);
                }

                // Nếu Strategy có báo StopLoss ngay lúc vào lệnh, ta đặt luôn Algo Order qua WebSocket
                if let (Some(sl), Some(rounded_sl)) = (sl_price_to_set, preformatted_sl) {
                    let sl_side = match side {
                        WsNewOrderSideEnum::Buy => WsNewAlgoOrderSideEnum::Sell,
                        WsNewOrderSideEnum::Sell => WsNewAlgoOrderSideEnum::Buy,
                    };
                    let p_sl = self.build_conditional_algo_params(
                        symbol,
                        sl_side,
                        WsNewAlgoOrderTypeEnum::StopMarket,
                        rounded_sl,
                    )?;
                    
                    // [TODO-AUDIT-NEW-10] Thử lại tối đa 7 lần cho Hard SL qua WebSocket API với exponential backoff
                    const SL_RETRY_DELAYS_MS: [u64; 7] = [10, 20, 40, 80, 160, 320, 500];
                    let mut success = false;
                    for (attempt_idx, &delay_ms) in SL_RETRY_DELAYS_MS.iter().enumerate() {
                        let attempt = attempt_idx + 1;
                        match ws.new_algo_order(p_sl.clone()).await {
                            Ok(resp) => {
                                info!("🛡️ [{}] Đã đặt Hard SL bảo vệ qua WebSocket tại: {}", symbol, rounded_sl);
                                self.set_active_sl(symbol, sl).await;
                                if let Ok(data) = resp.data() {
                                    if let Some(new_id) = data.algo_id {
                                        self.set_active_algo_id(symbol, new_id).await;
                                    }
                                }
                                success = true;
                                break;
                            },
                            Err(e) => {
                                let err_str = e.to_string();
                                warn!("⚠️ [{}] Thử lần {}/7 đặt Hard SL qua WS thất bại ({}), thử lại sau {}ms...", symbol, attempt, err_str, delay_ms);

                                // Nếu dính lỗi trùng/xung đột lệnh Algo (-4130, -4061, -4118, already exists)
                                if Self::is_algo_conflict_error(&err_str) {
                                    warn!("🔄 [{}] Phát hiện lỗi trùng lệnh Algo ({}), đồng bộ và hủy lệnh cũ trước khi thử lại...", symbol, err_str);
                                    if let Ok(Some(existing_id)) = self.sync_active_algo_orders(symbol).await {
                                        self.cancel_ws_algo_order(&ws, symbol, existing_id, "SL cũ (hard SL conflict)").await;
                                        self.clear_active_algo_id(symbol).await;
                                    }
                                }

                                tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
                            }
                        }
                    }

                    if !success {
                        error!(
                            "🚨 [CRITICAL ALERT] [{}] Đã thử 7 lần nhưng THẤT BẠI đặt Hard SL tại {}! Kích hoạt EMERGENCY PANIC CLOSE để triệt tiêu Naked Position!",
                            symbol, rounded_sl
                        );
                        self.emit_sl_update_rejected(
                            symbol,
                            format!("EMERGENCY PANIC CLOSE: Failed to place Hard SL at {}", rounded_sl),
                        );

                        let is_long_entry = matches!(side, WsNewOrderSideEnum::Buy);
                        let _ = self.send_reduce_only_market_close(
                            symbol,
                            is_long_entry,
                            qty,
                            "EMERGENCY PANIC CLOSE",
                        ).await;

                        return Err(BotError::Internal(format!(
                            "EMERGENCY PANIC CLOSE TRIGGERED: Failed to place Hard SL for {} at {}",
                            symbol, rounded_sl
                        )));
                    }
                }

                // Nếu Strategy có báo Take Profit khi mở lệnh -> Đặt TAKE_PROFIT_MARKET (lỗi TP chỉ warn, không làm hỏng SL)
                if !is_close_all {
                    let tp_side = match side {
                        WsNewOrderSideEnum::Buy => WsNewAlgoOrderSideEnum::Sell,
                        WsNewOrderSideEnum::Sell => WsNewAlgoOrderSideEnum::Buy,
                    };
                    if let Some(tp) = tp_price_to_set {
                        if let Err(e) = self.place_or_replace_tp_algo(&ws, symbol, tp_side, tp).await {
                            warn!(
                                "⚠️ [{}] Không thể đặt TAKE_PROFIT_MARKET tại {}: {:?} (Hard SL vẫn được bảo vệ bình thường)",
                                symbol, tp, e
                            );
                        }
                    } else {
                        let is_reversal = match side {
                            WsNewOrderSideEnum::Buy => position_amt < 0.0,
                            WsNewOrderSideEnum::Sell => position_amt > 0.0,
                        };
                        if is_reversal {
                            if let Some(old_tp_id) = self.get_active_tp_algo_id(symbol).await {
                                self.cancel_ws_algo_order(&ws, symbol, old_tp_id, "TP cũ khi đảo chiều").await;
                                self.clear_active_tp_algo_id(symbol).await;
                            }
                            self.clear_active_tp(symbol).await;
                        }
                    }
                    self.emit_sl_tp_synced(symbol).await;
                }

                if is_close_all {
                    self.clear_active_sl(symbol).await;
                    self.clear_active_tp(symbol).await;
                    let old_sl_id = self.get_active_algo_id(symbol).await;
                    let old_tp_id = self.get_active_tp_algo_id(symbol).await;

                    if let Some(old_algo_id) = old_sl_id {
                        self.cancel_ws_algo_order(&ws, symbol, old_algo_id, "SL cũ khi đóng vị thế").await;
                        self.clear_active_algo_id(symbol).await;
                    }
                    if let Some(tp_algo_id) = old_tp_id {
                        self.cancel_ws_algo_order(&ws, symbol, tp_algo_id, "TP cũ khi đóng vị thế").await;
                        self.clear_active_tp_algo_id(symbol).await;
                    }
                    if old_sl_id.is_none() && old_tp_id.is_none() {
                        // 🛡️ RAM không có algo_id (sau khi bot restart) -> Dọn sạch toàn bộ Algo Order mồ côi qua REST
                        self.cancel_all_rest_algo_orders(symbol).await;
                        info!("🧹 [{}] Đã dọn sạch Algo Orders mồ côi qua REST khi đóng vị thế.", symbol);
                    }
                    self.emit_sl_tp_synced(symbol).await;
                }

                Ok(())
            },
            Err(e) => {
                error!("❌ [{}] Lỗi gửi lệnh qua WebSocket API: {:?}", symbol, e);
                Err(BotError::Internal(e.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_order_size_btc() {
        let filter = MarketFilter {
            tick_size: 0.1,
            step_size: 0.001,
            min_qty: 0.001,
            max_qty: 1000.0,
            min_notional: 5.0,
            ..Default::default()
        };
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        // Giả sử có 100 USDT, Risk 1.0 (100%), đòn bẩy x1, giá BTC = 60000.5
        // Qty mong muốn: 100 / 60000.5 = 0.001666...
        // Làm tròn floor theo step_size 0.001 -> 0.001
        let qty = executor.calculate_order_size(100.0, 60000.5, 1.0).unwrap();
        assert_eq!(qty, 0.001);
    }

    #[test]
    fn test_calculate_order_size_doge() {
        let filter = MarketFilter {
            tick_size: 0.00001,
            step_size: 1.0,
            min_qty: 1.0,
            max_qty: 10000000.0,
            min_notional: 5.0,
            ..Default::default()
        };
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        // Giả sử rủi ro 10 USDT, đòn bẩy x10 (thành 100 USDT), giá DOGE = 0.12345
        // Qty mong muốn: 100 / 0.12345 = 810.04455...
        // Làm tròn step_size 1.0 -> 810.0
        let qty = executor.calculate_order_size(10.0, 0.12345, 10.0).unwrap();
        assert_eq!(qty, 810.0);
    }

    #[test]
    fn test_calculate_order_size_min_notional_fail() {
        let filter = MarketFilter::default();
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        // Rủi ro chỉ 1 USDT, đòn bẩy x1, giá 60000
        // Qty = 0.000016 -> làm tròn thành 0.0 (không đủ min qty) hoặc 0.000
        // Notional = 0 < 5.0 -> lỗi MinNotional
        let res = executor.calculate_order_size(1.0, 60000.0, 1.0);
        assert!(res.is_err());
        match res {
            Err(BotError::MarketFilterError(_)) => (),
            _ => panic!("Phải trả về MarketFilterError"),
        }
    }

    #[tokio::test]
    #[ignore] // Chỉ chạy thủ công khi cần test với Testnet thật
    async fn test_integration_execute_order_testnet() {
        dotenv::dotenv().ok();
        let api_key = std::env::var("BINANCE_TESTNET_API_KEY").unwrap_or_default();
        let api_secret = std::env::var("BINANCE_TESTNET_SECRET_KEY").unwrap_or_default();
        
        if api_key.is_empty() || api_secret.is_empty() {
            println!("Skipping integration test due to missing BINANCE_TESTNET_API_KEY");
            return;
        }

        let filter = MarketFilter {
            tick_size: 0.00001,
            step_size: 1.0,
            min_qty: 1.0,
            max_qty: 10000000.0,
            min_notional: 5.0,
            ..Default::default()
        };
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new(api_key, api_secret, true, filter, db_store, monitor);

        let action = Action::Buy {
            size: 1.0, // Sử dụng 100% của mức rủi ro truyền vào
            limit: None,
            stop: None,
            policy: None,
            tag: None,
        };
        
        // Tăng vốn lên 100 USDT để đảm bảo Notional (Risk) > 5 USDT bất chấp giá Market thay đổi
        let res = executor.execute_action("DOGEUSDT", action, 0.12, 100.0, 0.0, 1.0).await;
        
        assert!(res.is_ok(), "Lỗi gửi lệnh E2E Testnet: {:?}", res.err());
    }

    #[test]
    fn test_monotonic_ratchet_long() {
        // 1. Long: Initial SL 1900.0, new SL 1950.0 (tighter) -> Cho phép
        let res = OrderExecutor::evaluate_ratchet_sl(true, Some(1900.0), Some(1950.0), true);
        assert_eq!(res, Some(1950.0));

        // 2. Long: Retracted SL 1920.0 từ 1950.0 -> Bị Monotonic Ratchet chặn (None)
        let res = OrderExecutor::evaluate_ratchet_sl(true, Some(1950.0), Some(1920.0), true);
        assert_eq!(res, None);

        // 3. Long: Same SL 1950.0 -> No-op (None) để tránh spam API
        let res = OrderExecutor::evaluate_ratchet_sl(true, Some(1950.0), Some(1950.0), true);
        assert_eq!(res, None);
    }

    #[test]
    fn test_monotonic_ratchet_short() {
        // 1. Short: Initial SL 2100.0, new SL 2050.0 (tighter) -> Cho phép
        let res = OrderExecutor::evaluate_ratchet_sl(false, Some(2100.0), Some(2050.0), true);
        assert_eq!(res, Some(2050.0));

        // 2. Short: Retracted SL 2080.0 từ 2050.0 -> Bị Monotonic Ratchet chặn (None)
        let res = OrderExecutor::evaluate_ratchet_sl(false, Some(2050.0), Some(2080.0), true);
        assert_eq!(res, None);

        // 3. Short: Same SL 2050.0 -> No-op (None) để tránh spam API
        let res = OrderExecutor::evaluate_ratchet_sl(false, Some(2050.0), Some(2050.0), true);
        assert_eq!(res, None);
    }

    #[test]
    fn test_naked_position_guard() {
        // Đang có vị thế với SL 1950.0, cố xóa SL bằng None -> Bị Naked Position Guard chặn (None)
        let res = OrderExecutor::evaluate_ratchet_sl(true, Some(1950.0), None, true);
        assert_eq!(res, None);
    }

    #[tokio::test]
    async fn test_order_executor_wait_ws_ready_timeout() {
        let filter = MarketFilter::default();
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        // Khi ws_api chưa được gán (None), wait_ws_ready phải trả về None sau thời gian chờ
        let ws = executor.wait_ws_ready(100).await;
        assert!(ws.is_none());
    }

    #[tokio::test]
    async fn test_order_executor_algo_id_tracking() {
        let filter = MarketFilter::default();
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        assert_eq!(executor.get_active_algo_id("BTCUSDT").await, None);

        executor.set_active_algo_id("BTCUSDT", 987654321).await;
        assert_eq!(executor.get_active_algo_id("BTCUSDT").await, Some(987654321));

        executor.clear_active_algo_id("BTCUSDT").await;
        assert_eq!(executor.get_active_algo_id("BTCUSDT").await, None);
    }

    #[tokio::test]
    async fn test_order_executor_persistence_recovery() {
        let filter = MarketFilter::default();
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));

        // 1. Giả lập phiên chạy trước đã lưu algo_id và SL vào SQLite
        db_store.save_active_algo_order("BTCUSDT", 11223344, Some(58_500.0)).unwrap();
        db_store.save_active_algo_order("ETHUSDT", 55667788, Some(3_100.0)).unwrap();

        // 2. Bot restart: Khởi tạo OrderExecutor mới với cùng db_store
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        // 3. Xác minh: Executor mới lập tức khôi phục 100% algo_id và SL từ SQLite vào RAM
        assert_eq!(executor.get_active_algo_id("BTCUSDT").await, Some(11223344));
        assert_eq!(executor.get_active_sl("BTCUSDT").await, Some(58_500.0));

        assert_eq!(executor.get_active_algo_id("ETHUSDT").await, Some(55667788));
        assert_eq!(executor.get_active_sl("ETHUSDT").await, Some(3_100.0));

        // 4. Xóa khi dời hoặc đóng lệnh -> SQLite cũng được xóa
        executor.clear_active_algo_id("BTCUSDT").await;
        assert_eq!(executor.get_active_algo_id("BTCUSDT").await, None);
        assert_eq!(executor.db_store.get_active_algo_order("BTCUSDT").unwrap(), None);
    }

    #[test]
    fn test_extract_sl_price_from_action() {
        // 1. Helios V3 style: Action::Buy với RiskPolicy::FixedPrice mang sl_price, stop là None
        let buy_action_v3 = Action::Buy {
            size: 1.0,
            limit: None,
            stop: None,
            policy: Some(RiskPolicy::FixedPrice {
                sl_price: Some(1950.0),
                tp_price: Some(2100.0),
            }),
            tag: Some("TREND_PB".to_string()),
        };
        assert_eq!(OrderExecutor::extract_sl_price(&buy_action_v3), Some(1950.0));

        // 2. Helios V3 style: Action::Sell với RiskPolicy::FixedPrice mang sl_price
        let sell_action_v3 = Action::Sell {
            size: 1.0,
            limit: None,
            stop: None,
            policy: Some(RiskPolicy::FixedPrice {
                sl_price: Some(2050.0),
                tp_price: None,
            }),
            tag: Some("REVERSAL".to_string()),
        };
        assert_eq!(OrderExecutor::extract_sl_price(&sell_action_v3), Some(2050.0));

        // 3. Fallback style: stop field trực tiếp khi policy là None
        let legacy_action = Action::Buy {
            size: 1.0,
            limit: None,
            stop: Some(1940.0),
            policy: None,
            tag: None,
        };
        assert_eq!(OrderExecutor::extract_sl_price(&legacy_action), Some(1940.0));

        // 4. Trailing SL style: Action::UpdateTradeSlTp
        let update_action = Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(1980.0),
            new_tp_price: None,
        };
        assert_eq!(OrderExecutor::extract_sl_price(&update_action), Some(1980.0));

        // 5. Action ClosePosition -> None
        let close_action = Action::ClosePosition { portion: 1.0 };
        assert_eq!(OrderExecutor::extract_sl_price(&close_action), None);
    }

    #[test]
    fn test_extract_tp_price_from_action() {
        let buy_v3 = Action::Buy {
            size: 1.0,
            limit: None,
            stop: None,
            policy: Some(RiskPolicy::FixedPrice { sl_price: Some(1950.0), tp_price: Some(2100.0) }),
            tag: None,
        };
        assert_eq!(OrderExecutor::extract_tp_price(&buy_v3), Some(2100.0));

        let update_sl_only = Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(1990.0),
            new_tp_price: None,
        };
        assert_eq!(OrderExecutor::extract_tp_price(&update_sl_only), None);

        let update_tp = Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: None,
            new_tp_price: Some(2150.0),
        };
        assert_eq!(OrderExecutor::extract_tp_price(&update_tp), Some(2150.0));
    }

    #[test]
    fn test_memecoin_ratchet_sl_with_tick_size() {
        // PEPEUSDT: tick_size = 0.00000001, giá ~0.00001000
        let tick = 0.00000001;
        // 1. Dời SL lên +5 ticks (5e-8 << 1e-4 cũ) -> PHẢI được chấp nhận (không bị đóng băng!)
        let res = OrderExecutor::evaluate_ratchet_sl_with_tick(true, Some(0.00001000), Some(0.00001005), true, tick);
        assert_eq!(res, Some(0.00001005));

        // 2. Lùi SL xuống -2 ticks -> PHẢI bị chặn
        let res = OrderExecutor::evaluate_ratchet_sl_with_tick(true, Some(0.00001005), Some(0.00001003), true, tick);
        assert_eq!(res, None);

        // 3. Thay đổi nhỏ hơn nửa tick -> No-op tiết kiệm API Weight
        let res = OrderExecutor::evaluate_ratchet_sl_with_tick(true, Some(0.00001005), Some(0.000010052), true, tick);
        assert_eq!(res, None);
    }

    #[test]
    fn test_calculate_order_size_dynamic_min_notional_and_min_qty() {
        let filter = MarketFilter {
            tick_size: 0.01,
            step_size: 0.1,
            min_qty: 1.0,
            max_qty: 1000.0,
            min_notional: 20.0, // Sàn yêu cầu tối thiểu $20 (không phải $5 hardcode)
            ..Default::default()
        };
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        // 1. Notional = $10 >= $5 cũ nhưng < min_notional $20 -> PHẢI lỗi MarketFilterError
        let err_notional = executor.calculate_order_size(10.0, 10.0, 1.0);
        assert!(matches!(err_notional, Err(BotError::MarketFilterError(_))));

        // 2. Qty = 0.5 < min_qty 1.0 (dù notional = $50 >= $20) -> PHẢI lỗi MarketFilterError
        let err_qty = executor.calculate_order_size(50.0, 100.0, 1.0);
        assert!(matches!(err_qty, Err(BotError::MarketFilterError(_))));

        // 3. Hợp lệ: qty = 2.5 >= 1.0, notional = $25 >= $20 -> Ok(2.5)
        let ok_qty = executor.calculate_order_size(25.0, 10.0, 1.0).unwrap();
        assert_eq!(ok_qty, 2.5);

        // 4. format_price_decimal / format_qty_decimal Fail-Closed trên NaN / Inf / <= 0 (không panic)
        assert!(executor.format_price_decimal(f64::NAN).is_err());
        assert!(executor.format_price_decimal(-10.0).is_err());
        assert!(executor.format_qty_decimal(f64::INFINITY).is_err());
        assert!(executor.format_qty_decimal(0.0).is_err());
    }

    #[test]
    fn test_guard_2_trailing_sl_recovery_on_2021() {
        assert!(OrderExecutor::is_immediate_trigger_error("API Error -2021: Order would immediately trigger."));
        assert!(OrderExecutor::is_immediate_trigger_error("Order would immediately trigger"));
        assert!(!OrderExecutor::is_immediate_trigger_error("API Error -4061: already exists"));

        // 1. Long: MarkPrice = 100.5 vẫn trên old_sl = 99.0 -> Nới đệm an toàn và đặt lại (không để hở trần)
        match OrderExecutor::decide_trailing_sl_recovery(true, 100.5, Some(99.0), 0.1) {
            TrailingSlRecoveryAction::RePlaceAtSafePrice(p) => {
                assert!(p >= 99.0 && p < 100.5, "SL mới ({}) phải nằm trong [old_sl=99.0, mark=100.5)", p);
            }
            other => panic!("Kỳ vọng RePlaceAtSafePrice, nhận {:?}", other),
        }

        // 2. Long: MarkPrice = 98.5 đã thủng hẳn old_sl = 99.0 -> ControlledClose ngay lập tức!
        assert_eq!(
            OrderExecutor::decide_trailing_sl_recovery(true, 98.5, Some(99.0), 0.1),
            TrailingSlRecoveryAction::ControlledClose
        );

        // 3. Short: MarkPrice = 99.5 vẫn dưới old_sl = 101.0 -> Nới đệm lên trên MarkPrice
        match OrderExecutor::decide_trailing_sl_recovery(false, 99.5, Some(101.0), 0.1) {
            TrailingSlRecoveryAction::RePlaceAtSafePrice(p) => {
                assert!(p > 99.5 && p <= 101.0, "SL Short mới ({}) phải nằm trong (mark=99.5, old_sl=101.0]", p);
            }
            other => panic!("Kỳ vọng RePlaceAtSafePrice, nhận {:?}", other),
        }

        // 4. Short: MarkPrice = 101.5 đã thủng hẳn old_sl = 101.0 -> ControlledClose ngay lập tức!
        assert_eq!(
            OrderExecutor::decide_trailing_sl_recovery(false, 101.5, Some(101.0), 0.1),
            TrailingSlRecoveryAction::ControlledClose
        );
    }

    #[test]
    fn test_is_algo_conflict_error() {
        assert!(OrderExecutor::is_algo_conflict_error("API Error -4130: An open stop or take profit order with GTE and closePosition in the direction is already existed."));
        assert!(OrderExecutor::is_algo_conflict_error("API Error -4061: Order's position side does not match user's setting."));
        assert!(OrderExecutor::is_algo_conflict_error("API Error -4118: ReduceOnly Order is rejected."));
        assert!(OrderExecutor::is_algo_conflict_error("Algo order ALREADY EXISTS on exchange"));
        assert!(!OrderExecutor::is_algo_conflict_error("API Error -2021: Order would immediately trigger."));
        assert!(!OrderExecutor::is_algo_conflict_error("API Error -2019: Margin is insufficient."));
    }

    #[tokio::test]
    async fn test_order_executor_tp_tracking() {
        let filter = MarketFilter::default();
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = OrderExecutor::new("".to_string(), "".to_string(), true, filter, db_store, monitor);

        assert_eq!(executor.get_active_tp("BTCUSDT").await, None);
        assert_eq!(executor.get_active_tp_algo_id("BTCUSDT").await, None);

        // SL và TP tracking phải hoàn toàn độc lập
        executor.set_active_sl("BTCUSDT", 95_000.0).await;
        executor.set_active_algo_id("BTCUSDT", 11111).await;
        executor.set_active_tp("BTCUSDT", 105_000.0).await;
        executor.set_active_tp_algo_id("BTCUSDT", 22222).await;

        assert_eq!(executor.get_active_sl("BTCUSDT").await, Some(95_000.0));
        assert_eq!(executor.get_active_algo_id("BTCUSDT").await, Some(11111));
        assert_eq!(executor.get_active_tp("BTCUSDT").await, Some(105_000.0));
        assert_eq!(executor.get_active_tp_algo_id("BTCUSDT").await, Some(22222));

        executor.clear_active_tp("BTCUSDT").await;
        executor.clear_active_tp_algo_id("BTCUSDT").await;
        assert_eq!(executor.get_active_tp("BTCUSDT").await, None);
        assert_eq!(executor.get_active_tp_algo_id("BTCUSDT").await, None);
        // SL không bị ảnh hưởng khi xóa TP
        assert_eq!(executor.get_active_sl("BTCUSDT").await, Some(95_000.0));
        assert_eq!(executor.get_active_algo_id("BTCUSDT").await, Some(11111));
    }

    #[tokio::test]
    async fn test_order_executor_with_account_tx_events() {
        let filter = MarketFilter::default();
        let db_store = Arc::new(SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let (tx, mut rx) = broadcast::channel(8);

        let executor = OrderExecutor::try_new(
            "".to_string(),
            "".to_string(),
            true,
            filter,
            db_store,
            monitor,
        )
        .unwrap()
        .with_account_tx(tx);

        executor.set_active_sl("ETHUSDT", 2_800.0).await;
        executor.set_active_algo_id("ETHUSDT", 3001).await;
        executor.set_active_tp("ETHUSDT", 3_400.0).await;
        executor.set_active_tp_algo_id("ETHUSDT", 3002).await;

        executor.emit_sl_tp_synced("ETHUSDT").await;
        let ev1 = rx.recv().await.unwrap();
        match ev1 {
            AccountEvent::SlTpSynced {
                symbol,
                sl_price,
                tp_price,
                sl_algo_id,
                tp_algo_id,
            } => {
                assert_eq!(symbol, "ETHUSDT");
                assert_eq!(sl_price, Some(2_800.0));
                assert_eq!(tp_price, Some(3_400.0));
                assert_eq!(sl_algo_id, Some(3001));
                assert_eq!(tp_algo_id, Some(3002));
            }
            other => panic!("Expected SlTpSynced, got {:?}", other),
        }

        executor.emit_sl_update_rejected("ETHUSDT", "Test rejection");
        let ev2 = rx.recv().await.unwrap();
        match ev2 {
            AccountEvent::SlUpdateRejected { symbol, reason } => {
                assert_eq!(symbol, "ETHUSDT");
                assert_eq!(reason, "Test rejection");
            }
            other => panic!("Expected SlUpdateRejected, got {:?}", other),
        }
    }
}

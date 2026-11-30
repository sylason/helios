use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, mpsc};
use tokio::time::{sleep, Duration, Instant, MissedTickBehavior};
use tracing::{info, warn, error, debug};
use binance_sdk::common::models::WebsocketEvent;
use binance_sdk::common::websocket::Subscription;
use binance_sdk::config::{ConfigurationWebsocketStreams, ConfigurationWebsocketApi, ConfigurationRestApi};
use binance_sdk::derivatives_trading_usds_futures::{
    DerivativesTradingUsdsFuturesWsStreams, 
    DerivativesTradingUsdsFuturesWsApi,
    DerivativesTradingUsdsFuturesRestApi,
    websocket_streams::{
        KlineCandlestickStreamsIntervalEnum, KlineCandlestickStreamsParams, WebsocketStreams,
        WebsocketStreamsHandle,
    },
    rest_api::RestApi,
};

const MARKET_HEARTBEAT_CHECK_SECS: u64 = 5;
const MARKET_HEARTBEAT_TIMEOUT_MS: i64 = 120_000;
const RECONNECT_BACKOFF_BASE_MS: u64 = 1_000;
const RECONNECT_BACKOFF_CAP_MS: u64 = 30_000;
const HEALTHY_CONNECTION_RESET_SECS: u64 = 5;

/// Tính backoff tái kết nối theo hàm mũ (`1s -> 2s -> 4s ...`, trần `30_000ms`).
pub fn compute_reconnect_backoff_ms(attempt: u32) -> u64 {
    let exp = attempt.min(16);
    let factor = 1u64.checked_shl(exp).unwrap_or(u64::MAX);
    RECONNECT_BACKOFF_BASE_MS
        .saturating_mul(factor)
        .min(RECONNECT_BACKOFF_CAP_MS)
}

/// Áp dụng Equal Jitter trong dải `[0.8 * base, base]` (luôn `<= 30_000ms`) để tránh thundering herd.
pub(crate) fn compute_reconnect_delay_with_jitter_ms(attempt: u32, entropy_ns: u64) -> u64 {
    let base = compute_reconnect_backoff_ms(attempt);
    let floor = (base * 4) / 5;
    let span = (base - floor).saturating_add(1);
    floor.saturating_add(entropy_ns % span)
}

/// Kiểm tra heartbeat stream có bị quá hạn im lặng hay không (`now_ms - last_msg_ms > timeout_ms`).
pub fn is_heartbeat_stale(last_msg_ms: i64, now_ms: i64, timeout_ms: i64) -> bool {
    if timeout_ms <= 0 {
        return false;
    }
    now_ms.saturating_sub(last_msg_ms) > timeout_ms
}

fn current_entropy_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() & 0xFFFF))
        .unwrap_or(0)
}

async fn sleep_reconnect_backoff(attempt: u32) -> u64 {
    let delay_ms = compute_reconnect_delay_with_jitter_ms(attempt, current_entropy_ns());
    sleep(Duration::from_millis(delay_ms)).await;
    delay_ms
}

fn build_ws_streams_client(use_testnet: bool) -> Result<WebsocketStreamsHandle, String> {
    let builder = if use_testnet {
        ConfigurationWebsocketStreams::builder().ws_url("wss://stream.binancefuture.com")
    } else {
        ConfigurationWebsocketStreams::builder()
    };
    let conf = builder.build().map_err(|e| format!("{:?}", e))?;
    Ok(if use_testnet {
        DerivativesTradingUsdsFuturesWsStreams::testnet(conf)
    } else {
        DerivativesTradingUsdsFuturesWsStreams::production(conf)
    })
}

fn subscribe_ws_disconnect_events(
    connection: &WebsocketStreams,
) -> (Subscription, mpsc::Receiver<String>) {
    let (tx, rx) = mpsc::channel(4);
    let sub = connection.subscribe_on_ws_events(move |event| match event {
        WebsocketEvent::Close(code, reason) => {
            let _ = tx.try_send(format!("Close(code={}, reason={})", code, reason));
        }
        WebsocketEvent::Error(err) => {
            let _ = tx.try_send(format!("Error({})", err));
        }
        _ => {}
    });
    (sub, rx)
}


fn parse_interval(tf: &str) -> KlineCandlestickStreamsIntervalEnum {
    match tf {
        "1m" => KlineCandlestickStreamsIntervalEnum::Interval1m,
        "3m" => KlineCandlestickStreamsIntervalEnum::Interval3m,
        "5m" => KlineCandlestickStreamsIntervalEnum::Interval5m,
        "15m" => KlineCandlestickStreamsIntervalEnum::Interval15m,
        "30m" => KlineCandlestickStreamsIntervalEnum::Interval30m,
        "1h" => KlineCandlestickStreamsIntervalEnum::Interval1h,
        "2h" => KlineCandlestickStreamsIntervalEnum::Interval2h,
        "4h" => KlineCandlestickStreamsIntervalEnum::Interval4h,
        "6h" => KlineCandlestickStreamsIntervalEnum::Interval6h,
        "8h" => KlineCandlestickStreamsIntervalEnum::Interval8h,
        "12h" => KlineCandlestickStreamsIntervalEnum::Interval12h,
        "1d" => KlineCandlestickStreamsIntervalEnum::Interval1d,
        "3d" => KlineCandlestickStreamsIntervalEnum::Interval3d,
        "1w" => KlineCandlestickStreamsIntervalEnum::Interval1w,
        "1M" => KlineCandlestickStreamsIntervalEnum::Interval1M,
        _ => KlineCandlestickStreamsIntervalEnum::Interval1m,
    }
}
use crate::models::weight_monitor::WeightMonitor;
use crate::data_engine::sqlite_impl::SqliteStore;
use crate::data_engine::binance_rest::InitialSync;
use crate::models::models::Candle;

use crate::models::account_state::AccountEvent;

pub struct WsManager {
    api_key: String,
    api_secret: String,
    use_testnet: bool,
    weight_monitor: Arc<WeightMonitor>,
    db_store: Arc<SqliteStore>,
    data_tx: broadcast::Sender<(Candle, bool)>,
    account_tx: broadcast::Sender<AccountEvent>,
}

impl WsManager {
    pub fn new(
        api_key: String, 
        api_secret: String, 
        use_testnet: bool, 
        weight_monitor: Arc<WeightMonitor>,
        db_store: Arc<SqliteStore>,
        data_tx: broadcast::Sender<(Candle, bool)>,
        account_tx: broadcast::Sender<AccountEvent>,
    ) -> Self {
        Self {
            api_key,
            api_secret,
            use_testnet,
            weight_monitor,
            db_store,
            data_tx,
            account_tx,
        }
    }

    /// Khởi động luồng Market Data (K-lines) với Heartbeat Watchdog & Exponential Backoff
    pub fn start_market_data_stream(&self, symbol: String, timeframe: String) {
        let symbol_lower = symbol.to_lowercase();
        let db_store = self.db_store.clone();
        let data_tx = self.data_tx.clone();
        let monitor_clone = self.weight_monitor.clone();
        let use_testnet = self.use_testnet;

        tokio::spawn(async move {
            let client = match build_ws_streams_client(use_testnet) {
                Ok(c) => c,
                Err(e) => {
                    error!("❌ Lỗi cấu hình WebSocket Market Data ({}): {}", symbol, e);
                    return;
                }
            };

            let mut reconnect_attempt: u32 = 0;

            loop {
                info!("Đang kết nối WebSocket Market Data ({}-{})...", symbol, timeframe);
                match client.connect().await {
                    Ok(connection) => {
                        let (ws_sub, mut disconnect_rx) = subscribe_ws_disconnect_events(&connection);

                        // [GAP FILLER] Chạy đồng bộ bù khoảng trống mỗi lần kết nối / tái kết nối
                        let syncer = InitialSync::with_testnet(
                            db_store.clone(),
                            monitor_clone.clone(),
                            use_testnet,
                        );
                        match syncer.fill_gap(&symbol, 30).await {
                            Ok(gap_candles) => {
                                for candle in gap_candles {
                                    let _ = data_tx.send((candle, true)); // is_historical = true
                                }
                            }
                            Err(e) => warn!("⚠️ Lỗi đồng bộ dữ liệu Gap Filler ({}): {}", symbol, e),
                        }

                        let interval = parse_interval(&timeframe);
                        let params = match KlineCandlestickStreamsParams::builder(symbol_lower.clone(), interval).build() {
                            Ok(p) => p,
                            Err(e) => {
                                error!("❌ Lỗi build tham số Kline stream ({}-{}): {:?}", symbol, timeframe, e);
                                connection.unsubscribe_from_ws_events(ws_sub);
                                let _ = connection.disconnect().await;
                                return;
                            }
                        };

                        match connection.kline_candlestick_streams(params).await {
                            Ok(stream) => {
                                info!("✅ Đã kết nối Market Data ({}-{})", symbol, timeframe);
                                let connected_at = Instant::now();
                                let last_msg_ts_ms = Arc::new(AtomicI64::new(
                                    chrono::Utc::now().timestamp_millis(),
                                ));

                                let tx = data_tx.clone();
                                let last_msg_writer = last_msg_ts_ms.clone();
                                stream.on_message(move |message| {
                                    last_msg_writer.store(
                                        chrono::Utc::now().timestamp_millis(),
                                        Ordering::Relaxed,
                                    );
                                    if let (Some(s), Some(k)) = (message.s.as_ref(), message.k.as_ref()) {
                                        if k.x == Some(true) {
                                            let candle = crate::data_engine::binance_stream::parse_ws_kline(s, k);

                                            debug!("📊 Nến mới đóng [WS]: {:?}", candle);
                                            let _ = tx.send((candle, false)); // is_historical = false
                                        }
                                    }
                                });

                                let mut watchdog_tick =
                                    tokio::time::interval(Duration::from_secs(MARKET_HEARTBEAT_CHECK_SECS));
                                watchdog_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
                                watchdog_tick.tick().await;

                                loop {
                                    tokio::select! {
                                        maybe_ev = disconnect_rx.recv() => {
                                            match maybe_ev {
                                                Some(reason) => warn!(
                                                    "🔌 Market Data WS ngắt kết nối ({}-{}): {}",
                                                    symbol, timeframe, reason
                                                ),
                                                None => warn!(
                                                    "🔌 Kênh sự kiện Market Data WS đã đóng ({}-{})",
                                                    symbol, timeframe
                                                ),
                                            }
                                            break;
                                        }
                                        _ = watchdog_tick.tick() => {
                                            let now_ms = chrono::Utc::now().timestamp_millis();
                                            let last_ms = last_msg_ts_ms.load(Ordering::Relaxed);
                                            let is_conn = connection.is_connected().await;
                                            if !is_conn || is_heartbeat_stale(last_ms, now_ms, MARKET_HEARTBEAT_TIMEOUT_MS) {
                                                warn!(
                                                    "⚠️ Market Data Watchdog ngắt kết nối ({}-{}): is_connected={}, silent_ms={}",
                                                    symbol,
                                                    timeframe,
                                                    is_conn,
                                                    now_ms.saturating_sub(last_ms)
                                                );
                                                break;
                                            }
                                            if connected_at.elapsed() >= Duration::from_secs(HEALTHY_CONNECTION_RESET_SECS) {
                                                reconnect_attempt = 0;
                                            }
                                        }
                                    }
                                }

                                if connected_at.elapsed() >= Duration::from_secs(HEALTHY_CONNECTION_RESET_SECS) {
                                    reconnect_attempt = 0;
                                }
                                connection.unsubscribe_from_ws_events(ws_sub);
                                stream.unsubscribe().await;
                                if let Err(e) = connection.disconnect().await {
                                    warn!("⚠️ Lỗi đóng kết nối Market Data WS ({}): {:?}", symbol, e);
                                }
                            }
                            Err(e) => {
                                error!("❌ Lỗi subscribe Market Data ({}-{}): {:?}", symbol, timeframe, e);
                                connection.unsubscribe_from_ws_events(ws_sub);
                                let _ = connection.disconnect().await;
                            }
                        }
                    }
                    Err(e) => error!("❌ Lỗi kết nối Market Data ({}-{}): {:?}", symbol, timeframe, e),
                }

                let delay_ms = compute_reconnect_delay_with_jitter_ms(reconnect_attempt, current_entropy_ns());
                warn!(
                    "♻️ Tái kết nối Market Data ({}-{}) sau {}ms (attempt={})...",
                    symbol, timeframe, delay_ms, reconnect_attempt
                );
                sleep(Duration::from_millis(delay_ms)).await;
                reconnect_attempt = reconnect_attempt.saturating_add(1);
            }
        });
    }

    /// Khởi động luồng User Data và tự động Keep-alive listenKey + Reconnect tức thời khi WS đứt
    pub fn start_user_data_stream(&self) {
        let api_key = self.api_key.clone();
        let api_secret = self.api_secret.clone();
        let use_testnet = self.use_testnet;
        let _weight_monitor = self.weight_monitor.clone();
        let account_tx = self.account_tx.clone();

        tokio::spawn(async move {
            let rest_conf_builder = if use_testnet {
                ConfigurationRestApi::builder()
                    .base_path("https://testnet.binancefuture.com")
                    .api_key(api_key.clone())
                    .api_secret(api_secret.clone())
            } else {
                ConfigurationRestApi::builder()
                    .api_key(api_key.clone())
                    .api_secret(api_secret.clone())
            };
            let rest_conf = match rest_conf_builder.build() {
                Ok(c) => c,
                Err(e) => {
                    error!("❌ Lỗi cấu hình REST cho User Data Stream: {:?}", e);
                    return;
                }
            };
            let rest_client = if use_testnet {
                DerivativesTradingUsdsFuturesRestApi::testnet(rest_conf)
            } else {
                DerivativesTradingUsdsFuturesRestApi::production(rest_conf)
            };

            let mut reconnect_attempt: u32 = 0;

            loop {
                // 1. Lấy listenKey
                let listen_key = match Self::get_listen_key(&rest_client).await {
                    Ok(key) if !key.is_empty() => key,
                    Ok(_) => {
                        error!("❌ Binance trả về listenKey rỗng");
                        let delay_ms = sleep_reconnect_backoff(reconnect_attempt).await;
                        warn!("♻️ Thử lấy lại listenKey sau {}ms...", delay_ms);
                        reconnect_attempt = reconnect_attempt.saturating_add(1);
                        continue;
                    }
                    Err(_) => {
                        let delay_ms = sleep_reconnect_backoff(reconnect_attempt).await;
                        warn!("♻️ Thử lấy lại listenKey sau {}ms...", delay_ms);
                        reconnect_attempt = reconnect_attempt.saturating_add(1);
                        continue;
                    }
                };

                // 2. Kết nối WS User Data
                let ws_client = match build_ws_streams_client(use_testnet) {
                    Ok(c) => c,
                    Err(e) => {
                        error!("❌ Lỗi cấu hình User Data WS: {}", e);
                        let delay_ms = sleep_reconnect_backoff(reconnect_attempt).await;
                        warn!("♻️ Thử lại User Data WS sau {}ms...", delay_ms);
                        reconnect_attempt = reconnect_attempt.saturating_add(1);
                        continue;
                    }
                };

                match ws_client.connect().await {
                    Ok(connection) => {
                        let (ws_sub, mut disconnect_rx) = subscribe_ws_disconnect_events(&connection);

                        match connection.user_data(listen_key.clone(), None).await {
                            Ok(stream) => {
                                info!("✅ Đã subscribe User Data Stream");
                                let connected_at = Instant::now();
                                let acc_tx = account_tx.clone();
                                stream.on_message(move |data| {
                                    let events = Self::parse_user_data_event(&data);
                                    for event in events {
                                        let _ = acc_tx.send(event);
                                    }
                                });

                                // 3. Đua sự kiện ngắt kết nối WS với Keep-alive mỗi 30 phút
                                let mut keepalive_interval =
                                    tokio::time::interval(Duration::from_secs(30 * 60));
                                keepalive_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
                                keepalive_interval.tick().await;

                                loop {
                                    tokio::select! {
                                        maybe_ev = disconnect_rx.recv() => {
                                            match maybe_ev {
                                                Some(reason) => warn!(
                                                    "🔌 User Data WS bị ngắt ({}): tái kết nối ngay với listenKey mới",
                                                    reason
                                                ),
                                                None => warn!(
                                                    "🔌 Kênh sự kiện User Data WS đã đóng: tái kết nối ngay"
                                                ),
                                            }
                                            break;
                                        }
                                        _ = keepalive_interval.tick() => {
                                            if let Err(e) = rest_client.keepalive_user_data_stream().await {
                                                error!("❌ Lỗi Keep-alive listenKey: {:?}", e);
                                                break;
                                            } else {
                                                info!("🔄 Đã keep-alive listenKey thành công");
                                                reconnect_attempt = 0;
                                            }
                                        }
                                    }
                                }

                                if connected_at.elapsed() >= Duration::from_secs(HEALTHY_CONNECTION_RESET_SECS) {
                                    reconnect_attempt = 0;
                                }
                                connection.unsubscribe_from_ws_events(ws_sub);
                                stream.unsubscribe().await;
                                if let Err(e) = connection.disconnect().await {
                                    warn!("⚠️ Lỗi đóng kết nối User Data WS: {:?}", e);
                                }
                            }
                            Err(e) => {
                                error!("❌ Lỗi subscribe User Data stream: {:?}", e);
                                connection.unsubscribe_from_ws_events(ws_sub);
                                let _ = connection.disconnect().await;
                            }
                        }
                    }
                    Err(e) => error!("❌ Lỗi kết nối User Data WS: {:?}", e),
                }

                let delay_ms = compute_reconnect_delay_with_jitter_ms(reconnect_attempt, current_entropy_ns());
                warn!(
                    "♻️ Tái kết nối User Data WS với listenKey mới sau {}ms (attempt={})...",
                    delay_ms, reconnect_attempt
                );
                sleep(Duration::from_millis(delay_ms)).await;
                reconnect_attempt = reconnect_attempt.saturating_add(1);
            }
        });
    }
    
    async fn get_listen_key(rest_client: &RestApi) -> Result<String, ()> {
        match rest_client.start_user_data_stream().await {
            Ok(res) => {
                let data = match res.data().await {
                    Ok(d) => d,
                    Err(e) => {
                        error!("❌ Lỗi giải mã phản hồi listenKey: {:?}", e);
                        return Err(());
                    }
                };
                match data.listen_key {
                    Some(key) if !key.trim().is_empty() => {
                        info!("🔑 Lấy listenKey thành công");
                        Ok(key)
                    }
                    _ => {
                        error!("❌ Phản hồi không chứa listenKey hợp lệ");
                        Err(())
                    }
                }
            }
            Err(e) => {
                error!("❌ Không lấy được listenKey: {:?}", e);
                Err(())
            }
        }
    }

    /// Khởi động luồng Trade API (WebSocket API siêu tốc) và gắn kết với OrderExecutor
    pub async fn start_trade_api_stream(&self, executor: Arc<crate::execution::order_executor::OrderExecutor>) {
        let api_key = self.api_key.clone();
        let api_secret = self.api_secret.clone();
        let use_testnet = self.use_testnet;

        tokio::spawn(async move {
            let mut reconnect_delay_ms = 100u64;
            loop {
                let conf = match ConfigurationWebsocketApi::builder()
                    .api_key(api_key.clone())
                    .api_secret(api_secret.clone())
                    .build()
                {
                    Ok(c) => c,
                    Err(e) => {
                        error!("❌ Lỗi cấu hình WebSocket Trade API: {:?}", e);
                        sleep(Duration::from_millis(reconnect_delay_ms)).await;
                        reconnect_delay_ms = (reconnect_delay_ms * 2).min(1000);
                        continue;
                    }
                };

                let client = if use_testnet {
                    DerivativesTradingUsdsFuturesWsApi::testnet(conf)
                } else {
                    DerivativesTradingUsdsFuturesWsApi::production(conf)
                };

                info!("Đang kết nối WebSocket Trade API...");
                match client.connect().await {
                    Ok(connection) => {
                        info!("✅ Đã kết nối Trade API (WebSocket API siêu tốc)");
                        executor.set_ws_api(Some(connection.clone())).await;
                        reconnect_delay_ms = 100; // Reset delay khi kết nối thành công

                        // Đăng ký bắt sự kiện ngắt kết nối
                        let (disconnect_tx, mut disconnect_rx) = tokio::sync::mpsc::channel(1);
                        let sub = connection.subscribe_on_ws_events(move |event| {
                            match event {
                                binance_sdk::common::models::WebsocketEvent::Close(code, reason) => {
                                    warn!("🔌 WebSocket Trade API bị ngắt: code={}, reason={}", code, reason);
                                    let _ = disconnect_tx.try_send(());
                                }
                                binance_sdk::common::models::WebsocketEvent::Error(err) => {
                                    error!("❌ WebSocket Trade API lỗi mạng: {}", err);
                                    let _ = disconnect_tx.try_send(());
                                }
                                _ => {}
                            }
                        });

                        // Chờ thông báo ngắt kết nối
                        let _ = disconnect_rx.recv().await;
                        connection.unsubscribe_from_ws_events(sub);
                        executor.set_ws_api(None).await;
                        warn!("⚠️ Đã hủy liên kết ws_api trên OrderExecutor do WebSocket bị ngắt.");
                    }
                    Err(e) => {
                        error!("❌ Lỗi kết nối Trade API: {:?}", e);
                        executor.set_ws_api(None).await;
                    }
                }

                warn!("♻️ Đang thử Fast Reconnect Trade API sau {}ms...", reconnect_delay_ms);
                sleep(Duration::from_millis(reconnect_delay_ms)).await;
                reconnect_delay_ms = (reconnect_delay_ms * 2).min(1000);
            }
        });
    }

    /// Tách logic phân tích JSON của User Data Stream thành một hàm riêng để dễ dàng Unit Test
    pub fn parse_user_data_event(data: &binance_sdk::derivatives_trading_usds_futures::websocket_streams::UserDataStreamEventsResponse) -> Vec<crate::models::account_state::AccountEvent> {
        use binance_sdk::derivatives_trading_usds_futures::websocket_streams::UserDataStreamEventsResponse;
        let mut events = Vec::new();

        match data {
            UserDataStreamEventsResponse::AccountUpdate(update) => {
                if let Some(ref a) = update.a {
                    // 1. Cập nhật Balances
                    if let Some(ref balances) = a.b_uppercase {
                        for b in balances {
                            if b.a.as_deref() == Some("USDT") {
                                let wallet_balance = b.wb.as_deref().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                                let available_balance = b.cw.as_deref().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                                
                                events.push(crate::models::account_state::AccountEvent::AccountUpdate {
                                    wallet_balance,
                                    available_balance,
                                });
                            }
                        }
                    }
                    // 2. Cập nhật Positions
                    if let Some(ref positions) = a.p_uppercase {
                        for p in positions {
                            let symbol = p.s.clone().unwrap_or_default();
                            let position_amt = p.pa.as_deref().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                            let entry_price = p.ep.as_deref().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                            let unrealized_profit = p.up.as_deref().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                            
                            events.push(crate::models::account_state::AccountEvent::PositionUpdate {
                                symbol,
                                position_amt,
                                entry_price,
                                unrealized_profit,
                            });
                        }
                    }
                }
            }
            UserDataStreamEventsResponse::OrderTradeUpdate(update) => {
                if let Some(ref o) = update.o {
                    let symbol = o.s.clone().unwrap_or_default();
                    let side = o.s_uppercase.clone().unwrap_or_default();
                    let order_type = o.o.clone().unwrap_or_default();
                    let order_status = o.x_uppercase.clone().unwrap_or_default();
                    let parse_f64 = |opt_s: &Option<String>| {
                        opt_s.as_ref().and_then(|str_val| str_val.parse::<f64>().ok()).unwrap_or(0.0)
                    };
                    let avg_price = parse_f64(&o.ap);
                    let orig_qty = parse_f64(&o.q);
                    let executed_qty = parse_f64(&o.z);
                    let client_order_id = o.c.clone().unwrap_or_default();
                    let order_id = o.i.unwrap_or(0);
                    let realized_pnl = parse_f64(&o.rp);

                    events.push(crate::models::account_state::AccountEvent::OrderTradeUpdate {
                        symbol,
                        side,
                        order_type,
                        order_status,
                        avg_price,
                        orig_qty,
                        executed_qty,
                        client_order_id,
                        order_id,
                        realized_pnl,
                    });
                }
            }
            _ => {}
        }
        
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binance_sdk::derivatives_trading_usds_futures::websocket_streams::UserDataStreamEventsResponse;
    use crate::models::account_state::AccountEvent;

    #[test]
    fn test_parse_account_update_json() {
        // Mô phỏng chuỗi JSON trả về từ Binance
        let json_str = r#"{
            "e": "ACCOUNT_UPDATE",
            "T": 1564745798939,
            "E": 1564745798940,
            "a": {
              "m": "ORDER",
              "B": [
                {
                  "a": "USDT",
                  "wb": "122624.12345678",
                  "cw": "100.12345678",
                  "bc": "50.0"
                },
                {
                  "a": "BUSD",
                  "wb": "1.0",
                  "cw": "0.0",
                  "bc": "0.0"
                }
              ],
              "P": [
                {
                  "s": "BTCUSDT",
                  "pa": "1.5",
                  "ep": "50000.0",
                  "cr": "200.0",
                  "up": "-100.0",
                  "mt": "isolated",
                  "iw": "0.0",
                  "ps": "BOTH",
                  "ma": "USDT"
                }
              ]
            }
        }"#;

        // Parse JSON thành Struct của SDK
        let parsed: UserDataStreamEventsResponse = serde_json::from_str(json_str)
            .expect("Không thể parse JSON từ Binance");
            
        // Chạy logic trích xuất Event
        let events = WsManager::parse_user_data_event(&parsed);
        
        // Phải có 2 events (1 cho Balance, 1 cho Position)
        assert_eq!(events.len(), 2);
        
        let mut has_acc_update = false;
        let mut has_pos_update = false;

        for event in events {
            match event {
                AccountEvent::AccountUpdate { wallet_balance, available_balance } => {
                    assert_eq!(wallet_balance, 122624.12345678);
                    assert_eq!(available_balance, 100.12345678);
                    has_acc_update = true;
                }
                AccountEvent::PositionUpdate { symbol, position_amt, entry_price, unrealized_profit } => {
                    assert_eq!(symbol, "BTCUSDT");
                    assert_eq!(position_amt, 1.5);
                    assert_eq!(entry_price, 50000.0);
                    assert_eq!(unrealized_profit, -100.0);
                    has_pos_update = true;
                }
                _ => {}
            }
        }

        assert!(has_acc_update, "Thiếu AccountUpdate event");
        assert!(has_pos_update, "Thiếu PositionUpdate event");
    }

    #[test]
    fn test_parse_order_trade_update_json() {
        let json_str = r#"{
            "e": "ORDER_TRADE_UPDATE",
            "E": 1568747495000,
            "T": 1568747495000,
            "o": {
                "s": "ETHUSDT",
                "c": "test-client-id-123",
                "S": "SELL",
                "o": "STOP_MARKET",
                "f": "GTC",
                "q": "1.000",
                "p": "0",
                "ap": "1847.23",
                "sp": "1847.23",
                "x": "TRADE",
                "X": "FILLED",
                "i": 99887766,
                "l": "1.000",
                "z": "1.000",
                "L": "1847.23",
                "n": "0.05",
                "N": "USDT",
                "T": 1568747495000,
                "wt": "MARK_PRICE",
                "ot": "STOP_MARKET",
                "rp": "-15.50"
            }
        }"#;

        let parsed: UserDataStreamEventsResponse = serde_json::from_str(json_str)
            .expect("Không thể parse ORDER_TRADE_UPDATE JSON từ Binance");

        let events = WsManager::parse_user_data_event(&parsed);
        assert_eq!(events.len(), 1);

        if let AccountEvent::OrderTradeUpdate { symbol, side, order_type, order_status, avg_price, orig_qty, executed_qty, client_order_id, order_id, realized_pnl } = &events[0] {
            assert_eq!(symbol, "ETHUSDT");
            assert_eq!(side, "SELL");
            assert_eq!(order_type, "STOP_MARKET");
            assert_eq!(order_status, "FILLED");
            assert_eq!(*avg_price, 1847.23);
            assert_eq!(*orig_qty, 1.0);
            assert_eq!(*executed_qty, 1.0);
            assert_eq!(client_order_id, "test-client-id-123");
            assert_eq!(*order_id, 99887766);
            assert_eq!(*realized_pnl, -15.50);
        } else {
            panic!("Event không phải là OrderTradeUpdate!");
        }
    }

    #[test]
    fn test_compute_reconnect_backoff_ms() {
        assert_eq!(compute_reconnect_backoff_ms(0), 1_000);
        assert_eq!(compute_reconnect_backoff_ms(1), 2_000);
        assert_eq!(compute_reconnect_backoff_ms(2), 4_000);
        assert_eq!(compute_reconnect_backoff_ms(3), 8_000);
        assert_eq!(compute_reconnect_backoff_ms(4), 16_000);
        assert_eq!(compute_reconnect_backoff_ms(5), 30_000);
        assert_eq!(compute_reconnect_backoff_ms(10), 30_000);
        assert_eq!(compute_reconnect_backoff_ms(u32::MAX), 30_000);
    }

    #[test]
    fn test_compute_reconnect_delay_with_jitter_ms_bounds() {
        for attempt in 0..=8 {
            let base = compute_reconnect_backoff_ms(attempt);
            let floor = (base * 4) / 5;
            for entropy in [0u64, 1, 17, 999, 123_456_789] {
                let d = compute_reconnect_delay_with_jitter_ms(attempt, entropy);
                assert!(d >= floor && d <= base && d <= 30_000, "attempt={}, d={}", attempt, d);
            }
        }
    }

    #[test]
    fn test_is_heartbeat_stale() {
        // Đúng biên 120_000ms chưa quá hạn (> 120_000ms mới stale)
        assert!(!is_heartbeat_stale(1_000_000, 1_120_000, 120_000));
        // Vượt 1ms -> stale
        assert!(is_heartbeat_stale(1_000_000, 1_120_001, 120_000));
        // Đồng hồ cục bộ nhảy lùi -> an toàn không false-positive
        assert!(!is_heartbeat_stale(1_000_000, 999_500, 120_000));
        // Timeout không hợp lệ <= 0 -> an toàn trả về false
        assert!(!is_heartbeat_stale(1_000_000, 2_000_000, 0));
        assert!(!is_heartbeat_stale(1_000_000, 2_000_000, -100));
    }
}

use binance_sdk::common::models::{Interval as BinanceInterval, RateLimitType, RestApiRateLimit};
use binance_sdk::config::ConfigurationRestApi;
use binance_sdk::derivatives_trading_usds_futures::rest_api::{
    AccountInformationV2Params, CancelAllAlgoOpenOrdersParams, CancelAllOpenOrdersParams,
    ChangeInitialLeverageParams, ChangeMarginTypeMarginTypeEnum, ChangeMarginTypeParams,
    CurrentAllAlgoOpenOrdersParams, CurrentAllAlgoOpenOrdersResponseInner, MarkPriceParams,
    MarkPriceResponse, NewAlgoOrderAlgoTypeEnum, NewAlgoOrderClosePositionEnum, NewAlgoOrderParams,
    NewAlgoOrderSideEnum, NewAlgoOrderTypeEnum, NewAlgoOrderWorkingTypeEnum, NewOrderParams,
    NewOrderSideEnum, NewOrderTypeEnum, NotionalAndLeverageBracketsParams,
    NotionalAndLeverageBracketsResponse, RestApi,
};
use binance_sdk::derivatives_trading_usds_futures::DerivativesTradingUsdsFuturesRestApi;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use std::sync::Arc;
use tokio::sync::broadcast;
use tracing::{error, info, warn};

use crate::error::BotError;
use crate::models::account_state::AccountEvent;
use crate::models::market_info::{BracketTier, MarketFilter};
use crate::models::weight_monitor::WeightMonitor;

/// Tóm tắt các lệnh Algo SL / TP đang mở trên sàn cho 1 symbol.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExistingAlgoSummary {
    pub sl_algo_id: Option<i64>,
    pub sl_price: Option<f64>,
    pub tp_algo_id: Option<i64>,
    pub tp_price: Option<f64>,
}

/// Kết quả quyết định thuần túy cho cơ chế Adopt & Protect khi bot khởi động có vị thế mở.
#[derive(Debug, Clone, PartialEq)]
pub enum AdoptProtectionPlan {
    /// Vị thế đã có lệnh SL Algo hợp lệ trên sàn -> giữ nguyên không đụng chạm, chỉ đồng bộ state.
    KeepExistingProtection {
        sl_price: Option<f64>,
        tp_price: Option<f64>,
        sl_algo_id: Option<i64>,
        tp_algo_id: Option<i64>,
    },
    /// Vị thế trần (Naked Position - không có SL) -> cần đặt ngay Emergency STOP_MARKET SL.
    PlaceEmergencySl {
        is_long: bool,
        emergency_sl_price: f64,
        existing_tp_price: Option<f64>,
        existing_tp_algo_id: Option<i64>,
    },
    /// Vị thế trần nhưng thiếu giá tham chiếu hợp lệ (mark_price & entry_price đều không hợp lệ).
    CannotProtect {
        reason: String,
        existing_tp_price: Option<f64>,
        existing_tp_algo_id: Option<i64>,
    },
}

/// Tính giá Stop Loss khẩn cấp theo khoảng cách an toàn bị chặn biên `[0.5%, 5.0%]`
/// dựa trên `leverage`: `distance = (1 / (max(leverage, 1) * 2)).clamp(0.005, 0.05)`.
pub fn compute_emergency_sl_price(is_long: bool, ref_price: f64, leverage: i32) -> Option<f64> {
    if !ref_price.is_finite() || ref_price <= 0.0 {
        return None;
    }

    let safe_leverage = leverage.max(1) as f64;
    let sl_dist_pct = (1.0 / (safe_leverage * 2.0)).clamp(0.005, 0.05);
    let sl_price = if is_long {
        ref_price * (1.0 - sl_dist_pct)
    } else {
        ref_price * (1.0 + sl_dist_pct)
    };

    if sl_price.is_finite() && sl_price > 0.0 {
        Some(sl_price)
    } else {
        None
    }
}

/// Phân tách danh sách Algo open orders từ Binance thành SL (`STOP_MARKET`/`STOP`) và TP (`TAKE_PROFIT_MARKET`/`TAKE_PROFIT`).
pub fn summarize_algo_orders(
    symbol: &str,
    orders: &[CurrentAllAlgoOpenOrdersResponseInner],
) -> ExistingAlgoSummary {
    let mut summary = ExistingAlgoSummary::default();

    for order in orders {
        if let Some(order_symbol) = order.symbol.as_deref() {
            if !order_symbol.eq_ignore_ascii_case(symbol) {
                continue;
            }
        }

        if let Some(status) = order.algo_status.as_deref() {
            let status_upper = status.trim().to_ascii_uppercase();
            if matches!(
                status_upper.as_str(),
                "CANCELED" | "CANCELLED" | "FINISHED" | "REJECTED" | "EXPIRED" | "TRIGGERED"
            ) {
                continue;
            }
        }

        let Some(algo_id) = order.algo_id else {
            continue;
        };

        let trigger_price = order
            .trigger_price
            .as_deref()
            .and_then(|p| p.trim().parse::<f64>().ok())
            .filter(|p| p.is_finite() && *p > 0.0);

        let order_type = order
            .order_type
            .as_deref()
            .map(|t| t.trim().to_ascii_uppercase());

        match order_type.as_deref() {
            Some("STOP_MARKET") | Some("STOP") => {
                if summary.sl_algo_id.is_none() {
                    summary.sl_algo_id = Some(algo_id);
                    summary.sl_price = trigger_price;
                }
            }
            Some("TAKE_PROFIT_MARKET") | Some("TAKE_PROFIT") => {
                if summary.tp_algo_id.is_none() {
                    summary.tp_algo_id = Some(algo_id);
                    summary.tp_price = trigger_price;
                }
            }
            _ => {}
        }
    }

    summary
}

/// Quyết định thuần túy cho cơ chế Adopt & Protect:
/// - Nếu đã có SL algo trên sàn -> giữ nguyên và đồng bộ.
/// - Nếu không có SL (naked position) -> ưu tiên `mark_price`, fallback `entry_price` để tính Emergency SL.
pub fn plan_adopt_protection(
    position_amt: f64,
    mark_price: Option<f64>,
    entry_price: f64,
    leverage: i32,
    existing: &ExistingAlgoSummary,
) -> AdoptProtectionPlan {
    if existing.sl_algo_id.is_some() {
        return AdoptProtectionPlan::KeepExistingProtection {
            sl_price: existing.sl_price,
            tp_price: existing.tp_price,
            sl_algo_id: existing.sl_algo_id,
            tp_algo_id: existing.tp_algo_id,
        };
    }

    if !position_amt.is_finite() || position_amt == 0.0 {
        return AdoptProtectionPlan::CannotProtect {
            reason: format!("Invalid or zero position_amt ({}) for Adopt & Protect", position_amt),
            existing_tp_price: existing.tp_price,
            existing_tp_algo_id: existing.tp_algo_id,
        };
    }

    let is_long = position_amt > 0.0;
    let ref_price_opt = mark_price
        .filter(|p| p.is_finite() && *p > 0.0)
        .or_else(|| Some(entry_price).filter(|p| p.is_finite() && *p > 0.0));

    let Some(ref_price) = ref_price_opt else {
        return AdoptProtectionPlan::CannotProtect {
            reason: format!(
                "Cannot compute emergency SL: invalid mark_price ({:?}) and entry_price ({})",
                mark_price, entry_price
            ),
            existing_tp_price: existing.tp_price,
            existing_tp_algo_id: existing.tp_algo_id,
        };
    };

    match compute_emergency_sl_price(is_long, ref_price, leverage) {
        Some(emergency_sl_price) => AdoptProtectionPlan::PlaceEmergencySl {
            is_long,
            emergency_sl_price,
            existing_tp_price: existing.tp_price,
            existing_tp_algo_id: existing.tp_algo_id,
        },
        None => AdoptProtectionPlan::CannotProtect {
            reason: format!(
                "Failed to compute emergency SL from ref_price={} and leverage={}",
                ref_price, leverage
            ),
            existing_tp_price: existing.tp_price,
            existing_tp_algo_id: existing.tp_algo_id,
        },
    }
}

fn infer_fallback_price_decimals(price: f64) -> u32 {
    if price >= 10_000.0 {
        1
    } else if price >= 100.0 {
        2
    } else if price >= 1.0 {
        4
    } else if price >= 0.01 {
        5
    } else {
        7
    }
}

/// Chuẩn hóa giá Emergency SL thành `Decimal` theo `tick_size` (hoặc heuristic fallback nếu chưa có `tick_size`).
pub fn format_sl_price_decimal(
    price: f64,
    tick_size: Option<f64>,
) -> Result<(rust_decimal::Decimal, f64), BotError> {
    if !price.is_finite() || price <= 0.0 {
        return Err(BotError::MarketFilterError(format!(
            "Invalid emergency SL price: {}",
            price
        )));
    }

    let (rounded, decimals) = match tick_size.filter(|t| t.is_finite() && *t > 0.0) {
        Some(ts) => {
            let filter = MarketFilter {
                tick_size: ts,
                ..Default::default()
            };
            (filter.round_price(price), MarketFilter::count_decimals(ts))
        }
        None => (price, infer_fallback_price_decimals(price)),
    };

    let dec = rust_decimal::Decimal::from_f64(rounded)
        .ok_or_else(|| {
            BotError::MarketFilterError(format!(
                "Cannot convert emergency SL price {} (rounded={}) to Decimal",
                price, rounded
            ))
        })?
        .round_dp(decimals);

    let formatted_f64 = dec
        .to_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(rounded);

    Ok((dec, formatted_f64))
}

pub struct AccountManager {
    rest_client: Option<RestApi>,
    account_tx: broadcast::Sender<AccountEvent>,
    monitor: Arc<WeightMonitor>,
    market_filter: Option<MarketFilter>,
}

impl AccountManager {
    fn build_rest_client(
        api_key: String,
        api_secret: String,
        use_testnet: bool,
    ) -> Result<RestApi, BotError> {
        let mut builder = ConfigurationRestApi::builder();
        if use_testnet {
            builder = builder.base_path("https://testnet.binancefuture.com");
        }
        let rest_conf = builder
            .api_key(api_key)
            .api_secret(api_secret)
            .build()
            .map_err(|e| BotError::Internal(format!("Failed to build ConfigurationRestApi: {}", e)))?;

        Ok(if use_testnet {
            DerivativesTradingUsdsFuturesRestApi::testnet(rest_conf)
        } else {
            DerivativesTradingUsdsFuturesRestApi::production(rest_conf)
        })
    }

    /// Khởi tạo `AccountManager` có kiểm soát lỗi (trả `Err` nếu build REST config thất bại).
    pub fn try_new(
        api_key: String,
        api_secret: String,
        use_testnet: bool,
        account_tx: broadcast::Sender<AccountEvent>,
        monitor: Arc<WeightMonitor>,
    ) -> Result<Self, BotError> {
        let rest_client = Self::build_rest_client(api_key, api_secret, use_testnet)?;
        Ok(Self {
            rest_client: Some(rest_client),
            account_tx,
            monitor,
            market_filter: None,
        })
    }

    pub fn new(
        api_key: String,
        api_secret: String,
        use_testnet: bool,
        account_tx: broadcast::Sender<AccountEvent>,
        monitor: Arc<WeightMonitor>,
    ) -> Self {
        let rest_client = match Self::build_rest_client(api_key, api_secret, use_testnet) {
            Ok(client) => Some(client),
            Err(e) => {
                error!("❌ Không thể khởi tạo ConfigurationRestApi trong AccountManager: {}", e);
                None
            }
        };

        Self {
            rest_client,
            account_tx,
            monitor,
            market_filter: None,
        }
    }

    /// Gắn `MarketFilter` tùy chọn để làm tròn giá Emergency SL chính xác theo `tick_size`.
    pub fn with_market_filter(mut self, filter: MarketFilter) -> Self {
        self.market_filter = Some(filter);
        self
    }

    fn rest_client(&self) -> Result<&RestApi, BotError> {
        self.rest_client.as_ref().ok_or_else(|| {
            BotError::Internal("REST client unavailable (ConfigurationRestApi build failed)".to_string())
        })
    }

    fn update_rate_limits(&self, rate_limits: Option<&[RestApiRateLimit]>) {
        if let Some(limits) = rate_limits {
            for limit in limits {
                if limit.rate_limit_type == RateLimitType::RequestWeight
                    && limit.interval == BinanceInterval::Minute
                {
                    self.monitor.update(limit.count);
                }
            }
        }
        self.monitor.report_status();
    }

    async fn fetch_mark_price(&self, rest: &RestApi, symbol: &str) -> Option<f64> {
        let params = MarkPriceParams::builder()
            .symbol(symbol.to_string())
            .build()
            .ok()?;

        self.monitor.wait_if_needed(1).await;
        let resp = rest.mark_price(params).await.ok()?;
        self.update_rate_limits(resp.rate_limits.as_deref());
        let data = resp.data().await.ok()?;

        let price_str = match data {
            MarkPriceResponse::MarkPriceResponse1(single) => single.mark_price,
            MarkPriceResponse::MarkPriceResponse2(list) => list
                .into_iter()
                .find(|item| item.symbol.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(symbol)))
                .and_then(|item| item.mark_price),
            MarkPriceResponse::Other(val) => val
                .get("markPrice")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        };

        price_str
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|p| p.is_finite() && *p > 0.0)
    }

    async fn fetch_symbol_tick_size(&self, rest: &RestApi, symbol: &str) -> Option<f64> {
        self.monitor.wait_if_needed(1).await;
        let resp = rest.exchange_information().await.ok()?;
        self.update_rate_limits(resp.rate_limits.as_deref());
        let info = resp.data().await.ok()?;

        let symbols = info.symbols?;
        for sym in symbols {
            if sym
                .symbol
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(symbol))
            {
                if let Some(filters) = sym.filters {
                    for f in filters {
                        if f.filter_type.as_deref() == Some("PRICE_FILTER") {
                            if let Some(tick) = f
                                .tick_size
                                .as_deref()
                                .and_then(|s| s.trim().parse::<f64>().ok())
                                .filter(|t| t.is_finite() && *t > 0.0)
                            {
                                return Some(tick);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn emit_adopt_rejection(&self, symbol: &str, reason: String) {
        error!("❌ [{}] Adopt & Protect thất bại: {}", symbol, reason);
        let _ = self.account_tx.send(AccountEvent::SlUpdateRejected {
            symbol: symbol.to_string(),
            reason,
        });
    }

    /// Thực thi Adopt & Protect cho vị thế đang mở khi bot khởi động (không Clean Slate).
    async fn adopt_and_protect_position(
        &self,
        rest: &RestApi,
        symbol: &str,
        position_amt: f64,
        entry_price: f64,
        leverage: i32,
    ) -> Result<(), BotError> {
        let algo_params = CurrentAllAlgoOpenOrdersParams::builder()
            .symbol(symbol.to_string())
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;

        self.monitor.wait_if_needed(1).await;
        let algo_resp = match rest.current_all_algo_open_orders(algo_params).await {
            Ok(resp) => resp,
            Err(e) => {
                let reason = format!("Failed to query open algo orders: {}", e);
                self.emit_adopt_rejection(symbol, reason);
                return Err(BotError::from(e));
            }
        };
        self.update_rate_limits(algo_resp.rate_limits.as_deref());

        let open_orders = match algo_resp.data().await {
            Ok(data) => data,
            Err(e) => {
                let reason = format!("Failed to parse open algo orders response: {}", e);
                self.emit_adopt_rejection(symbol, reason);
                return Err(BotError::from(e));
            }
        };

        let existing = summarize_algo_orders(symbol, &open_orders);
        let mark_price = if existing.sl_algo_id.is_none() {
            self.fetch_mark_price(rest, symbol).await
        } else {
            None
        };

        match plan_adopt_protection(position_amt, mark_price, entry_price, leverage, &existing) {
            AdoptProtectionPlan::KeepExistingProtection {
                sl_price,
                tp_price,
                sl_algo_id,
                tp_algo_id,
            } => {
                info!(
                    "🛡️ [{}] Adopt & Protect: Đã có sẵn SL Algo trên sàn (sl_algo_id={:?}, sl_price={:?}, tp_algo_id={:?}, tp_price={:?}). Giữ nguyên không can thiệp.",
                    symbol, sl_algo_id, sl_price, tp_algo_id, tp_price
                );
                let _ = self.account_tx.send(AccountEvent::SlTpSynced {
                    symbol: symbol.to_string(),
                    sl_price,
                    tp_price,
                    sl_algo_id,
                    tp_algo_id,
                });
                Ok(())
            }
            AdoptProtectionPlan::PlaceEmergencySl {
                is_long,
                emergency_sl_price,
                existing_tp_price,
                existing_tp_algo_id,
            } => {
                let tick_size = match self
                    .market_filter
                    .as_ref()
                    .map(|f| f.tick_size)
                    .filter(|t| t.is_finite() && *t > 0.0)
                {
                    Some(ts) => Some(ts),
                    None => self.fetch_symbol_tick_size(rest, symbol).await,
                };

                let (sl_decimal, sl_f64) = match format_sl_price_decimal(emergency_sl_price, tick_size) {
                    Ok(v) => v,
                    Err(e) => {
                        self.emit_adopt_rejection(symbol, e.to_string());
                        return Err(e);
                    }
                };

                let close_side = if is_long {
                    NewAlgoOrderSideEnum::Sell
                } else {
                    NewAlgoOrderSideEnum::Buy
                };

                let params = match NewAlgoOrderParams::builder(
                    NewAlgoOrderAlgoTypeEnum::Conditional,
                    symbol.to_string(),
                    close_side,
                    NewAlgoOrderTypeEnum::StopMarket,
                )
                .trigger_price(sl_decimal)
                .close_position(NewAlgoOrderClosePositionEnum::True)
                .working_type(NewAlgoOrderWorkingTypeEnum::MarkPrice)
                .build()
                {
                    Ok(p) => p,
                    Err(e) => {
                        let reason = format!("Failed to build emergency SL algo order params: {}", e);
                        self.emit_adopt_rejection(symbol, reason.clone());
                        return Err(BotError::Internal(reason));
                    }
                };

                self.monitor.wait_if_needed(1).await;
                warn!(
                    "🚨 [{}] Phát hiện NAKED POSITION (pos_amt={}, mark_price={:?}, entry={}). Đang đặt Emergency STOP_MARKET SL tại {} (MarkPrice, closePosition=true)...",
                    symbol, position_amt, mark_price, entry_price, sl_decimal
                );

                match rest.new_algo_order(params).await {
                    Ok(resp) => {
                        self.update_rate_limits(resp.rate_limits.as_deref());
                        match resp.data().await {
                            Ok(order_resp) => {
                                let sl_algo_id = order_resp.algo_id;
                                let synced_sl_price = order_resp
                                    .trigger_price
                                    .as_deref()
                                    .and_then(|s| s.trim().parse::<f64>().ok())
                                    .filter(|p| p.is_finite() && *p > 0.0)
                                    .unwrap_or(sl_f64);

                                info!(
                                    "✅ [{}] Đã bọc thép thành công Emergency SL (algo_id={:?}, trigger_price={})",
                                    symbol, sl_algo_id, synced_sl_price
                                );

                                let _ = self.account_tx.send(AccountEvent::SlTpSynced {
                                    symbol: symbol.to_string(),
                                    sl_price: Some(synced_sl_price),
                                    tp_price: existing_tp_price,
                                    sl_algo_id,
                                    tp_algo_id: existing_tp_algo_id,
                                });
                                Ok(())
                            }
                            Err(e) => {
                                let reason = format!("Emergency SL order placed/responded with parse error: {}", e);
                                self.emit_adopt_rejection(symbol, reason);
                                Err(BotError::from(e))
                            }
                        }
                    }
                    Err(e) => {
                        let reason = format!("Failed to place emergency STOP_MARKET SL at {}: {}", sl_decimal, e);
                        self.emit_adopt_rejection(symbol, reason);
                        Err(BotError::from(e))
                    }
                }
            }
            AdoptProtectionPlan::CannotProtect { reason, .. } => {
                self.emit_adopt_rejection(symbol, reason.clone());
                Err(BotError::Internal(reason))
            }
        }
    }

    /// Khởi tạo trạng thái ban đầu: Set đòn bẩy, Margin Type, đồng bộ số dư và Adopt & Protect vị thế mở.
    pub async fn initialize_account(&self, symbol: &str, leverage: i32) -> Result<(), BotError> {
        let rest = self.rest_client()?;
        info!("🔄 Đang khởi tạo tài khoản (Leverage: {}, Margin: ISOLATED) cho {}", leverage, symbol);

        // 1. Chỉnh Margin Type sang ISOLATED
        let margin_params = ChangeMarginTypeParams::builder(
            symbol.to_string(),
            ChangeMarginTypeMarginTypeEnum::Isolated,
        )
        .build()
        .map_err(|e| BotError::Internal(e.to_string()))?;

        self.monitor.wait_if_needed(1).await;
        match rest.change_margin_type(margin_params).await {
            Ok(resp) => {
                self.update_rate_limits(resp.rate_limits.as_deref());
                let _ = resp.data().await; // Lấy kết quả, lỗi thì bỏ qua (có thể do đã là ISOLATED)
                info!("✅ Đã đổi Margin Type sang ISOLATED (hoặc đã ở trạng thái ISOLATED)");
            }
            Err(e) => {
                let err_msg = e.to_string();
                if err_msg.contains("No need to change margin type") {
                    info!("✅ Margin Type đã là ISOLATED, bỏ qua");
                } else {
                    error!("❌ Lỗi đổi Margin Type: {}", err_msg);
                    return Err(BotError::from(e));
                }
            }
        }

        // 2. Chỉnh Leverage
        let leverage_params = ChangeInitialLeverageParams::builder(
            symbol.to_string(),
            leverage as i64,
        )
        .build()
        .map_err(|e| BotError::Internal(e.to_string()))?;

        self.monitor.wait_if_needed(1).await;
        match rest.change_initial_leverage(leverage_params).await {
            Ok(resp) => {
                self.update_rate_limits(resp.rate_limits.as_deref());
                match resp.data().await {
                    Ok(res) => {
                        if let Some(lev) = res.leverage {
                            info!("✅ Đã thiết lập đòn bẩy thành công: {}x", lev);
                        }
                    }
                    Err(e) => {
                        error!("❌ Lỗi data thiết lập đòn bẩy: {}", e);
                        return Err(BotError::from(e));
                    }
                }
            }
            Err(e) => {
                error!("❌ Lỗi gọi API thiết lập đòn bẩy: {}", e);
                return Err(e.into());
            }
        }

        // 3. Lấy Account Information (V2) để đồng bộ Balance, Position và thực hiện Adopt & Protect
        let acc_params = AccountInformationV2Params::builder()
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;
        self.monitor.wait_if_needed(5).await; // Account Info V2 tốn 5 weight
        match rest.account_information_v2(acc_params).await {
            Ok(resp) => {
                self.update_rate_limits(resp.rate_limits.as_deref());
                let acc_info = resp.data().await.map_err(BotError::from)?;

                if acc_info.can_trade == Some(false) {
                    warn!(
                        "⚠️ [{}] Tài khoản Binance Futures đang ở trạng thái can_trade=false (không thể đặt lệnh mới)!",
                        symbol
                    );
                }

                // Cập nhật Wallet Balance và Available Balance cho USDT
                if let Some(assets) = acc_info.assets {
                    for asset in assets {
                        if asset.asset.as_deref() == Some("USDT") {
                            let wallet_balance = asset
                                .wallet_balance
                                .as_deref()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0);
                            let available_balance = asset
                                .available_balance
                                .as_deref()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0);

                            let _ = self.account_tx.send(AccountEvent::AccountUpdate {
                                wallet_balance,
                                available_balance,
                            });
                            info!(
                                "💰 Cập nhật số dư USDT từ REST API: Wallet = {}, Available = {}",
                                wallet_balance, available_balance
                            );
                        }
                    }
                }

                // Cập nhật Position & Adopt & Protect nếu đang có vị thế mở
                if let Some(positions) = acc_info.positions {
                    for pos in positions {
                        if pos.symbol.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(symbol)) {
                            let position_amt = pos
                                .position_amt
                                .as_deref()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0);
                            let entry_price = pos
                                .entry_price
                                .as_deref()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0);
                            let unrealized_profit = pos
                                .unrealized_profit
                                .as_deref()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0);

                            let _ = self.account_tx.send(AccountEvent::PositionUpdate {
                                symbol: symbol.to_string(),
                                position_amt,
                                entry_price,
                                unrealized_profit,
                            });
                            info!(
                                "📊 Cập nhật vị thế ban đầu: Mở {} {}, Giá: {}, PNL: {}",
                                position_amt, symbol, entry_price, unrealized_profit
                            );

                            if position_amt != 0.0 {
                                self.adopt_and_protect_position(
                                    rest,
                                    symbol,
                                    position_amt,
                                    entry_price,
                                    leverage,
                                )
                                .await?;
                            }
                        }
                    }
                }
            }
            Err(e) => {
                error!("❌ Lỗi khi lấy thông tin tài khoản: {}", e);
                return Err(e.into());
            }
        }

        Ok(())
    }

    /// Thủ công / Khẩn cấp: Hủy tất cả các lệnh chờ (cả thường lẫn Algo).
    /// KHÔNG được gọi tự động trong `initialize_account`.
    pub async fn cancel_all_orders(&self, symbol: &str) -> Result<(), BotError> {
        let rest = self.rest_client()?;

        self.monitor.wait_if_needed(1).await;
        let p1 = CancelAllOpenOrdersParams::builder(symbol.to_string())
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;
        match rest.cancel_all_open_orders(p1).await {
            Ok(_) => info!("🧹 [{}] Đã hủy toàn bộ lệnh Limit/Stop chờ khớp.", symbol),
            Err(e) => error!("❌ [{}] Lỗi hủy lệnh thường: {}", symbol, e),
        }

        self.monitor.wait_if_needed(1).await;
        let p2 = CancelAllAlgoOpenOrdersParams::builder(symbol.to_string())
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;
        match rest.cancel_all_algo_open_orders(p2).await {
            Ok(_) => info!("🧹 [{}] Đã hủy toàn bộ lệnh Algo (Trailing SL/TP).", symbol),
            Err(e) => error!("❌ [{}] Lỗi hủy lệnh Algo: {}", symbol, e),
        }

        Ok(())
    }

    /// Thủ công / Khẩn cấp: Ép đóng vị thế đang mở.
    /// KHÔNG được gọi tự động trong `initialize_account`.
    pub async fn force_close_all_positions(&self, symbol: &str, position_amt: f64) -> Result<(), BotError> {
        let rest = self.rest_client()?;

        if position_amt == 0.0 {
            info!("✅ [{}] Không có vị thế mở, bàn cờ đã sạch sẽ.", symbol);
            return Ok(());
        }

        let side = if position_amt > 0.0 {
            NewOrderSideEnum::Sell
        } else {
            NewOrderSideEnum::Buy
        };

        let qty = rust_decimal::Decimal::from_f64(position_amt.abs())
            .ok_or_else(|| BotError::Internal("Lỗi parse khối lượng".to_string()))?;

        let params = NewOrderParams::builder(symbol.to_string(), side.clone(), NewOrderTypeEnum::Market)
            .quantity(qty)
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;

        self.monitor.wait_if_needed(1).await;
        info!("🧹 [{}] Đang ép đóng vị thế tồn đọng: {:?} {}", symbol, side, qty);
        match rest.new_order(params).await {
            Ok(_) => {
                self.monitor.report_status();
                info!("✅ [{}] Dọn dẹp thành công!", symbol);
                // Phát event reset vị thế về 0 cho internal state
                let _ = self.account_tx.send(AccountEvent::PositionUpdate {
                    symbol: symbol.to_string(),
                    position_amt: 0.0,
                    entry_price: 0.0,
                    unrealized_profit: 0.0,
                });
                Ok(())
            }
            Err(e) => {
                error!("❌ [{}] Lỗi ép đóng vị thế: {}", symbol, e);
                Err(e.into())
            }
        }
    }

    /// 🛡️ [TODO-AUDIT-NEW-32]: Truy vấn bảng quy định hạn mức và MMR (Notional and Leverage Brackets) của symbol từ Binance Futures
    pub async fn fetch_leverage_brackets(&self, symbol: &str) -> Result<Vec<BracketTier>, BotError> {
        let rest = self.rest_client()?;
        let params = NotionalAndLeverageBracketsParams::builder()
            .symbol(symbol.to_string())
            .build()
            .map_err(|e| BotError::Internal(e.to_string()))?;

        self.monitor.wait_if_needed(1).await;
        let resp = rest
            .notional_and_leverage_brackets(params)
            .await
            .map_err(|e| BotError::Internal(format!("Lỗi truy vấn leverage bracket: {}", e)))?;
        self.update_rate_limits(resp.rate_limits.as_deref());

        let data = resp
            .data()
            .await
            .map_err(|e| BotError::Internal(format!("Lỗi parse data leverage bracket: {}", e)))?;

        let mut bracket_tiers = Vec::new();
        if let NotionalAndLeverageBracketsResponse::NotionalAndLeverageBracketsResponse1(items) = data {
            for item in items {
                if let Some(brackets) = item.brackets {
                    for b in brackets {
                        bracket_tiers.push(BracketTier {
                            bracket: b.bracket.unwrap_or(1) as i32,
                            initial_leverage: b.initial_leverage.unwrap_or(20) as i32,
                            notional_cap: b.notional_cap.unwrap_or(50_000) as f64,
                            notional_floor: b.notional_floor.unwrap_or(0) as f64,
                            maint_margin_ratio: b
                                .maint_margin_ratio
                                .and_then(|d| ToPrimitive::to_f64(&d))
                                .unwrap_or(0.01),
                        });
                    }
                }
            }
        }

        info!(
            "📋 [{}] Đã tải thành công {} hạn mức Leverage Brackets từ Binance",
            symbol,
            bracket_tiers.len()
        );
        Ok(bracket_tiers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_algo_order(
        symbol: &str,
        algo_id: i64,
        order_type: &str,
        trigger_price: Option<&str>,
        algo_status: Option<&str>,
    ) -> CurrentAllAlgoOpenOrdersResponseInner {
        let mut o = CurrentAllAlgoOpenOrdersResponseInner::new();
        o.symbol = Some(symbol.to_string());
        o.algo_id = Some(algo_id);
        o.order_type = Some(order_type.to_string());
        o.trigger_price = trigger_price.map(|s| s.to_string());
        o.algo_status = algo_status.map(|s| s.to_string());
        o
    }

    #[test]
    fn test_compute_emergency_sl_price_bounds_and_invalid_inputs() {
        // Leverage 20 -> dist = 1/(20*2) = 0.025 (2.5%)
        let sl_long = compute_emergency_sl_price(true, 100.0, 20).expect("valid long SL");
        assert!((sl_long - 97.5).abs() < 1e-12);

        let sl_short = compute_emergency_sl_price(false, 100.0, 20).expect("valid short SL");
        assert!((sl_short - 102.5).abs() < 1e-12);

        // Leverage 1 & <= 0 -> clamped at upper bound 0.05 (5.0%)
        assert!((compute_emergency_sl_price(true, 200.0, 1).unwrap() - 190.0).abs() < 1e-12);
        assert!((compute_emergency_sl_price(false, 200.0, 0).unwrap() - 210.0).abs() < 1e-12);
        assert!((compute_emergency_sl_price(true, 200.0, -10).unwrap() - 190.0).abs() < 1e-12);

        // Leverage 200 -> 1/400 = 0.0025 -> clamped at lower bound 0.005 (0.5%)
        assert!((compute_emergency_sl_price(true, 1000.0, 200).unwrap() - 995.0).abs() < 1e-12);
        assert!((compute_emergency_sl_price(false, 1000.0, 200).unwrap() - 1005.0).abs() < 1e-12);

        // Invalid ref_price -> None
        assert_eq!(compute_emergency_sl_price(true, 0.0, 20), None);
        assert_eq!(compute_emergency_sl_price(true, -50.0, 20), None);
        assert_eq!(compute_emergency_sl_price(false, f64::NAN, 20), None);
        assert_eq!(compute_emergency_sl_price(false, f64::INFINITY, 20), None);
    }

    #[test]
    fn test_summarize_algo_orders_separates_sl_and_tp() {
        let orders = vec![
            // Wrong symbol -> ignored
            make_algo_order("ETHUSDT", 99, "STOP_MARKET", Some("2500.0"), Some("NEW")),
            // Canceled SL -> ignored
            make_algo_order("BTCUSDT", 100, "STOP_MARKET", Some("88000.0"), Some("CANCELED")),
            // Non-SL/TP algo type -> ignored
            make_algo_order("BTCUSDT", 101, "TRAILING_STOP_MARKET", Some("91000.0"), Some("NEW")),
            // Active TP
            make_algo_order("BTCUSDT", 201, "TAKE_PROFIT_MARKET", Some("105000.5"), Some("NEW")),
            // Active SL (STOP)
            make_algo_order("BTCUSDT", 301, "STOP", Some("92500.2"), Some("WORKING")),
            // Duplicate SL -> keeps first
            make_algo_order("BTCUSDT", 302, "STOP_MARKET", Some("91000.0"), Some("NEW")),
        ];

        let summary = summarize_algo_orders("BTCUSDT", &orders);
        assert_eq!(summary.sl_algo_id, Some(301));
        assert_eq!(summary.sl_price, Some(92500.2));
        assert_eq!(summary.tp_algo_id, Some(201));
        assert_eq!(summary.tp_price, Some(105000.5));
    }

    #[test]
    fn test_plan_adopt_protection_keeps_existing_sl_and_tp() {
        let existing = ExistingAlgoSummary {
            sl_algo_id: Some(1111),
            sl_price: Some(96000.0),
            tp_algo_id: Some(2222),
            tp_price: Some(110000.0),
        };

        let plan = plan_adopt_protection(0.25, Some(100000.0), 99000.0, 20, &existing);
        assert_eq!(
            plan,
            AdoptProtectionPlan::KeepExistingProtection {
                sl_price: Some(96000.0),
                tp_price: Some(110000.0),
                sl_algo_id: Some(1111),
                tp_algo_id: Some(2222),
            }
        );
    }

    #[test]
    fn test_plan_adopt_protection_naked_position_prefers_mark_price_then_entry_fallback() {
        let existing_with_tp_only = ExistingAlgoSummary {
            sl_algo_id: None,
            sl_price: None,
            tp_algo_id: Some(555),
            tp_price: Some(120.0),
        };

        // 1. Naked LONG with valid mark_price -> uses mark_price (100.0 -> 97.5), preserves TP
        let plan_mark = plan_adopt_protection(1.5, Some(100.0), 105.0, 20, &existing_with_tp_only);
        assert_eq!(
            plan_mark,
            AdoptProtectionPlan::PlaceEmergencySl {
                is_long: true,
                emergency_sl_price: 97.5,
                existing_tp_price: Some(120.0),
                existing_tp_algo_id: Some(555),
            }
        );

        // 2. Naked LONG when mark_price unavailable -> falls back to entry_price (100.0 -> 97.5)
        let plan_fallback =
            plan_adopt_protection(1.5, None, 100.0, 20, &ExistingAlgoSummary::default());
        assert_eq!(
            plan_fallback,
            AdoptProtectionPlan::PlaceEmergencySl {
                is_long: true,
                emergency_sl_price: 97.5,
                existing_tp_price: None,
                existing_tp_algo_id: None,
            }
        );

        // 3. Naked SHORT with valid mark_price -> uses mark_price (100.0 -> ~102.5)
        let plan_short =
            plan_adopt_protection(-2.0, Some(100.0), 95.0, 20, &ExistingAlgoSummary::default());
        match plan_short {
            AdoptProtectionPlan::PlaceEmergencySl {
                is_long,
                emergency_sl_price,
                existing_tp_price,
                existing_tp_algo_id,
            } => {
                assert!(!is_long);
                assert!((emergency_sl_price - 102.5).abs() < 1e-12);
                assert_eq!(existing_tp_price, None);
                assert_eq!(existing_tp_algo_id, None);
            }
            other => panic!("Expected PlaceEmergencySl for naked short, got {:?}", other),
        }

        // 4. Naked position with invalid mark_price and invalid entry_price -> CannotProtect
        let plan_invalid = plan_adopt_protection(
            1.0,
            Some(f64::NAN),
            0.0,
            20,
            &ExistingAlgoSummary::default(),
        );
        assert!(matches!(plan_invalid, AdoptProtectionPlan::CannotProtect { .. }));
    }

    #[test]
    fn test_format_sl_price_decimal_respects_tick_size_and_fallback() {
        let (dec_tick, f_tick) = format_sl_price_decimal(97500.149, Some(0.1)).expect("tick rounding");
        assert_eq!(dec_tick.to_string(), "97500.1");
        assert!((f_tick - 97500.1).abs() < 1e-9);

        let (dec_fallback, f_fallback) = format_sl_price_decimal(97.512345, None).expect("fallback");
        assert_eq!(dec_fallback.to_string(), "97.5123");
        assert!((f_fallback - 97.5123).abs() < 1e-9);

        assert!(format_sl_price_decimal(0.0, Some(0.1)).is_err());
        assert!(format_sl_price_decimal(f64::NAN, None).is_err());
    }

    #[tokio::test]
    async fn test_account_manager_no_panics_when_rest_unavailable() {
        let (tx, _rx) = broadcast::channel(16);
        let monitor = Arc::new(WeightMonitor::new(2400));

        // AccountManager::new should never panic even with empty strings
        let _mgr_testnet = AccountManager::new(String::new(), String::new(), true, tx.clone(), monitor.clone());
        let _mgr_prod = AccountManager::new("key".to_string(), "secret".to_string(), false, tx.clone(), monitor.clone());

        // Simulate unavailable rest_client (as when ConfigurationRestApi::build fails)
        let mgr_unavailable = AccountManager {
            rest_client: None,
            account_tx: tx,
            monitor,
            market_filter: None,
        };

        assert!(mgr_unavailable.initialize_account("BTCUSDT", 20).await.is_err());
        assert!(mgr_unavailable.cancel_all_orders("BTCUSDT").await.is_err());
        assert!(mgr_unavailable.force_close_all_positions("BTCUSDT", 0.5).await.is_err());
        assert!(mgr_unavailable.fetch_leverage_brackets("BTCUSDT").await.is_err());
    }

    #[test]
    fn test_initialize_account_does_not_call_clean_slate_methods() {
        let src = include_str!("account_manager.rs");
        let start = src
            .find("pub async fn initialize_account")
            .expect("initialize_account definition must exist");
        let after_start = &src[start..];
        let end = after_start
            .find("pub async fn cancel_all_orders")
            .expect("cancel_all_orders definition must exist");
        let init_body = &after_start[..end];

        assert!(
            !init_body.contains("cancel_all_orders"),
            "initialize_account must NOT call cancel_all_orders (no Clean Slate on startup)"
        );
        assert!(
            !init_body.contains("force_close_all_positions"),
            "initialize_account must NOT call force_close_all_positions (no Clean Slate on startup)"
        );
        assert!(
            init_body.contains("adopt_and_protect_position"),
            "initialize_account must invoke adopt_and_protect_position when position_amt != 0.0"
        );
    }
}

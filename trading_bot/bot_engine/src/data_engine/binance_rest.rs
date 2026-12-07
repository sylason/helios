use binance_sdk::common::models::{Interval as BinanceInterval, RateLimitType, RestApiRateLimit};
use binance_sdk::config::ConfigurationRestApi;
use binance_sdk::derivatives_trading_usds_futures::rest_api::{
    ExchangeInformationResponseSymbolsInner, KlineCandlestickDataIntervalEnum,
    KlineCandlestickDataItemInner, KlineCandlestickDataParams, RestApi,
};
use crate::models::asset_key::AssetKey;
use crate::models::asset_spec::{AssetSpec, CryptoPerpSpec, MarginModeSupported, MarketSpecExt, TradingStatus};
use crate::models::models::{sanitize_taker_buy_volume, Candle, CandleExtras};
use crate::models::repository::CandleRepository;
use crate::models::weight_monitor::WeightMonitor;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use tracing::{debug, error, info};

/// Giải mã 1 hàng dữ liệu Kline từ Binance Futures REST API (`/fapi/v1/klines`).
/// Indices chuẩn Binance: 0=open_time, 1=open, 2=high, 3=low, 4=close, 5=volume,
/// 7=quote_volume, 8=trade_count (`n`), 9=taker_buy_base_volume (`V`).
pub(crate) fn parse_rest_kline_row(symbol_upper: &str, row: &[KlineCandlestickDataItemInner]) -> Option<Candle> {
    let to_i64 = |item: &KlineCandlestickDataItemInner| -> Option<i64> {
        match item {
            KlineCandlestickDataItemInner::Integer(v) => Some(*v),
            KlineCandlestickDataItemInner::String(s) => s.parse().ok(),
            _ => None,
        }
    };

    let to_f64 = |item: &KlineCandlestickDataItemInner| -> Option<f64> {
        match item {
            KlineCandlestickDataItemInner::String(s) => s.parse::<f64>().ok().filter(|v| v.is_finite()),
            KlineCandlestickDataItemInner::Integer(v) => Some(*v as f64),
            _ => None,
        }
    };

    let t = row.first().and_then(to_i64)?;
    let o = row.get(1).and_then(to_f64)?;
    let h = row.get(2).and_then(to_f64)?;
    let l = row.get(3).and_then(to_f64)?;
    let c = row.get(4).and_then(to_f64)?;
    let v = row.get(5).and_then(to_f64)?;

    let quote_volume = row.get(7).and_then(to_f64).filter(|&val| val >= 0.0);
    let trade_count = row
        .get(8)
        .and_then(to_i64)
        .filter(|&n| n >= 0)
        .map(|n| n as u64);
    let taker_buy_volume = sanitize_taker_buy_volume(v, row.get(9).and_then(to_f64));

    Some(Candle {
        symbol: symbol_upper.to_string(),
        timestamp: t,
        open: o,
        high: h,
        low: l,
        close: c,
        volume: v,
        extras: CandleExtras {
            quote_volume,
            taker_buy_volume,
            trade_count,
        },
    })
}

/// Trích xuất Request Weight 1m từ `rate_limits` của SDK hoặc fallback sang HTTP header `X-MBX-USED-WEIGHT-1M`.
pub(crate) fn extract_used_weight_1m(
    rate_limits: Option<&[RestApiRateLimit]>,
    headers: &HashMap<String, String>,
) -> Option<u32> {
    if let Some(limits) = rate_limits {
        for limit in limits {
            if limit.rate_limit_type == RateLimitType::RequestWeight
                && limit.interval == BinanceInterval::Minute
                && limit.interval_num == 1
            {
                return Some(limit.count);
            }
        }
    }

    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("x-mbx-used-weight-1m"))
        .and_then(|(_, v)| v.trim().parse::<u32>().ok())
}

/// Tính độ lệch đồng hồ server Binance so với đồng hồ cục bộ (`server_time - local_time`).
#[inline]
pub(crate) fn compute_server_time_offset_ms(server_time_ms: i64, local_time_ms: i64) -> i64 {
    server_time_ms.saturating_sub(local_time_ms)
}

#[inline]
fn parse_opt_f64_with<F>(opt: &Option<String>, pred: F) -> Option<f64>
where
    F: FnOnce(f64) -> bool,
{
    opt.as_deref()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|&v| v.is_finite() && pred(v))
}

/// Giải mã toàn bộ filter của 1 symbol từ `exchangeInfo` sang `AssetSpec` chuẩn đa sàn.
pub(crate) fn parse_symbol_asset_spec(
    symbol_info: &ExchangeInformationResponseSymbolsInner,
    exchange_filters: Option<&[String]>,
) -> AssetSpec {
    let symbol_name = symbol_info
        .symbol
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "UNKNOWN".to_string());

    let mut spec = AssetSpec {
        asset_key: AssetKey::binance_perp("default", &symbol_name),
        is_exchange_synced: true,
        base_interval_ms: 60_000,
        spec_ext: Some(MarketSpecExt::CryptoPerp(CryptoPerpSpec {
            contract_type: symbol_info
                .contract_type
                .clone()
                .unwrap_or_else(|| "PERPETUAL".to_string()),
            margin_asset: symbol_info
                .margin_asset
                .clone()
                .unwrap_or_else(|| "USDT".to_string()),
            margin_mode: MarginModeSupported::Both,
            funding_interval_hours: 8,
            liqu_clearance_fee: 0.0,
        })),
        ..AssetSpec::default()
    };

    if let Some(pp) = symbol_info.price_precision.and_then(|v| u32::try_from(v).ok()) {
        spec.price_precision = pp;
    }
    if let Some(qp) = symbol_info.quantity_precision.and_then(|v| u32::try_from(v).ok()) {
        spec.qty_precision = qp;
    }

    if let Some(ref status) = symbol_info.status {
        let trimmed = status.trim().to_ascii_uppercase();
        spec.status = match trimmed.as_str() {
            "TRADING" => TradingStatus::Trading,
            "SETTLING" | "CLOSE" | "DELIVERING" => TradingStatus::Delisted,
            _ => TradingStatus::Halted,
        };
    }

    let mut percent_price_up: Option<f64> = None;
    let mut percent_price_down: Option<f64> = None;
    let mut max_num_algo_orders: Option<u32> = None;

    if let Some(ref filters) = symbol_info.filters {
        for f in filters {
            let Some(ref filter_type) = f.filter_type else {
                continue;
            };
            match filter_type.as_str() {
                "PRICE_FILTER" => {
                    if let Some(tick) = parse_opt_f64_with(&f.tick_size, |v| v > 0.0) {
                        spec.tick_size = tick;
                        spec.price_precision = AssetSpec::count_decimals(tick);
                    }
                }
                "LOT_SIZE" => {
                    if let Some(step) = parse_opt_f64_with(&f.step_size, |v| v > 0.0) {
                        spec.step_size = step;
                        spec.qty_precision = AssetSpec::count_decimals(step);
                    }
                    if let Some(min_qty) = parse_opt_f64_with(&f.min_qty, |v| v >= 0.0) {
                        spec.min_qty = min_qty;
                    }
                    if let Some(max_qty) = parse_opt_f64_with(&f.max_qty, |v| v > 0.0) {
                        spec.max_qty = max_qty;
                    }
                }
                "MIN_NOTIONAL" => {
                    if let Some(notional) = parse_opt_f64_with(&f.notional, |v| v >= 0.0) {
                        spec.min_notional = notional;
                    }
                }
                "MARKET_LOT_SIZE" => {
                    if let Some(market_step) = parse_opt_f64_with(&f.step_size, |v| v > 0.0) {
                        spec.market_lot_step_size = Some(market_step);
                    }
                }
                "PERCENT_PRICE" => {
                    if let Some(up) = parse_opt_f64_with(&f.multiplier_up, |v| v > 0.0) {
                        percent_price_up = Some(up);
                    }
                    if let Some(down) = parse_opt_f64_with(&f.multiplier_down, |v| v > 0.0) {
                        percent_price_down = Some(down);
                    }
                }
                "MAX_NUM_ALGO_ORDERS" => {
                    if let Some(limit) = f.limit.and_then(|v| u32::try_from(v).ok()) {
                        max_num_algo_orders = Some(limit);
                    }
                }
                _ => {}
            }
        }
    }

    // Fallback: một số cấu hình sàn có thể đặt MAX_NUM_ALGO_ORDERS trong `exchange_filters`.
    if max_num_algo_orders.is_none() {
        if let Some(ef_list) = exchange_filters {
            for raw in ef_list {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
                    if val.get("filterType").and_then(|v| v.as_str()) == Some("MAX_NUM_ALGO_ORDERS") {
                        if let Some(limit) = val.get("limit").and_then(|v| v.as_u64()).and_then(|v| u32::try_from(v).ok()) {
                            max_num_algo_orders = Some(limit);
                            break;
                        }
                    }
                }
            }
        }
    }

    if percent_price_up.is_some() || percent_price_down.is_some() || max_num_algo_orders.is_some() {
        let mut obj = serde_json::Map::new();
        if let Some(up) = percent_price_up {
            obj.insert("percent_price_multiplier_up".to_string(), serde_json::json!(up));
        }
        if let Some(down) = percent_price_down {
            obj.insert("percent_price_multiplier_down".to_string(), serde_json::json!(down));
        }
        if let Some(limit) = max_num_algo_orders {
            obj.insert("max_num_algo_orders".to_string(), serde_json::json!(limit));
        }
        spec.broker_limits_json = Some(serde_json::Value::Object(obj).to_string());
    }

    spec
}

pub struct InitialSync {
    rest_client: Option<RestApi>,
    db: Arc<dyn CandleRepository>,
    monitor: Arc<WeightMonitor>,
    use_testnet: bool,
    server_time_offset_ms: AtomicI64,
}

impl InitialSync {
    /// Khởi tạo InitialSync kết nối Binance Mainnet
    pub fn new(db: Arc<dyn CandleRepository>, monitor: Arc<WeightMonitor>) -> Self {
        Self::with_testnet(db, monitor, false)
    }

    /// Khởi tạo InitialSync với tùy chọn Testnet hoặc Production
    pub fn with_testnet(db: Arc<dyn CandleRepository>, monitor: Arc<WeightMonitor>, use_testnet: bool) -> Self {
        let rest_client = match ConfigurationRestApi::builder().build() {
            Ok(rest_conf) => {
                let client = if use_testnet {
                    binance_sdk::derivatives_trading_usds_futures::DerivativesTradingUsdsFuturesRestApi::testnet(rest_conf)
                } else {
                    binance_sdk::derivatives_trading_usds_futures::DerivativesTradingUsdsFuturesRestApi::production(rest_conf)
                };
                Some(client)
            }
            Err(e) => {
                error!("❌ Khởi tạo cấu hình REST thất bại (use_testnet={}): {:?}", use_testnet, e);
                None
            }
        };

        Self {
            rest_client,
            db,
            monitor,
            use_testnet,
            server_time_offset_ms: AtomicI64::new(0),
        }
    }

    /// Trả về độ lệch thời gian server Binance gần nhất đo được (`server_time - local_time`, đơn vị ms).
    pub fn server_time_offset_ms(&self) -> i64 {
        self.server_time_offset_ms.load(Ordering::Relaxed)
    }

    /// Cho biết instance đang trỏ tới Testnet hay Mainnet.
    pub fn is_testnet(&self) -> bool {
        self.use_testnet
    }

    fn client(&self) -> Result<&RestApi, Box<dyn std::error::Error>> {
        self.rest_client
            .as_ref()
            .ok_or_else(|| "REST client chưa được khởi tạo do lỗi cấu hình".into())
    }

    fn update_weight_monitor(
        &self,
        rate_limits: Option<&[RestApiRateLimit]>,
        headers: &HashMap<String, String>,
    ) {
        if let Some(weight) = extract_used_weight_1m(rate_limits, headers) {
            self.monitor.update(weight);
        }
    }


    /// Tải dữ liệu lịch sử nến 1m để lấp đầy khoảng trống (Gap Filler)
    pub async fn fill_gap(&self, symbol: &str, default_limit_days: i64) -> Result<Vec<Candle>, Box<dyn std::error::Error>> {
        let client = self.client()?;
        let symbol_upper = symbol.to_uppercase();
        let now = chrono::Utc::now().timestamp_millis();
        
        // Tìm nến cuối cùng trong DB
        let latest_candle = self.db.get_latest_candle(&symbol_upper).await?;
        
        let start_target = calculate_sync_start(latest_candle.as_ref().map(|c| c.timestamp), default_limit_days, now);
        if latest_candle.is_some() {
            info!("🔄 Tìm thấy nến cuối cùng. Đang tải dữ liệu lấp khoảng trống (Gap Filler) từ {}...", start_target);
        } else {
            info!("📥 Không có dữ liệu cũ. Đang đồng bộ {} ngày dữ liệu lịch sử cho {}...", default_limit_days, symbol_upper);
        }
        
        let mut current_start = start_target;
        let mut total_fetched = 0;
        let mut all_fetched_candles = Vec::new();

        loop {
            // 1. Kiểm tra Rate Limit trước khi gọi (Ước tính cost 5 cho klines)
            self.monitor.wait_if_needed(5).await;

            let params = KlineCandlestickDataParams::builder(
                symbol_upper.clone(),
                KlineCandlestickDataIntervalEnum::Interval1m,
            )
            .start_time(current_start)
            .limit(1000)
            .build()?;

            let response = client.kline_candlestick_data(params).await?;
            
            // 2. Cập nhật Weight Monitor nhất quán từ rate_limits & HTTP headers
            self.update_weight_monitor(response.rate_limits.as_deref(), &response.headers);

            let data = response.data().await?;
            if data.is_empty() { break; }

            let mut candles = Vec::new();
            let mut last_timestamp = 0;

            for item_array in data {
                if let Some(candle) = parse_rest_kline_row(&symbol_upper, &item_array) {
                    last_timestamp = candle.timestamp;
                    candles.push(candle);
                }
            }

            if candles.is_empty() { break; }

            let count = candles.len();
            
            // Push clone to all_fetched_candles
            all_fetched_candles.extend(candles.clone());
            
            if let Err(e) = self.db.save_candles(candles).await {
                error!("❌ Lỗi lưu batch nến vào DB: {}", e);
            }

            total_fetched += count;
            debug!("  + Đã tải {} nến. Tổng cộng: {}", count, total_fetched);
            self.monitor.report_status();

            current_start = last_timestamp + 60000;
            if current_start >= now { break; }
            
            // Không cần sleep cứng nữa, Guardian đã lo
        }

        info!("✅ Hoàn tất đồng bộ lịch sử về hiện tại. Tổng số nến: {}", total_fetched);
        Ok(all_fetched_candles)
    }

    /// Đảm bảo trong CSDL có đủ số ngày dữ liệu quá khứ. Nếu chưa đủ, fetch lùi về quá khứ.
    pub async fn ensure_history(&self, symbol: &str, target_days: i64) -> Result<(), Box<dyn std::error::Error>> {
        let client = self.client()?;
        let symbol_upper = symbol.to_uppercase();
        let target_candles = (target_days * 24 * 60) as usize; // 1m = 1440 candles / day
        
        // 1. Đếm số nến hiện tại
        let current_count = self.db.count_candles(&symbol_upper).await?;
        if current_count >= target_candles {
            info!("✅ [API] Dữ liệu lịch sử đã đủ ({} nến >= {} yêu cầu). Bỏ qua Backward Sync.", current_count, target_candles);
            return Ok(());
        }

        info!("📥 [API] Dữ liệu lịch sử chưa đủ ({} / {}). Bắt đầu đồng bộ lùi về quá khứ...", current_count, target_candles);

        // 2. Tìm nến cũ nhất để fetch ngược
        let oldest_candle = self.db.get_oldest_candle(&symbol_upper).await?;
        let now = chrono::Utc::now().timestamp_millis();
        
        let mut current_end_time = if let Some(oldest) = oldest_candle {
            oldest.timestamp - 60000 // Nến trước nến cũ nhất
        } else {
            now
        };

        // Target start time based on 'now'
        let absolute_start_target = now - (target_days * 24 * 60 * 60 * 1000);
        let mut total_fetched = 0;

        loop {
            if current_end_time <= absolute_start_target {
                break;
            }

            // Gọi tối đa 1000 nến lùi từ current_end_time
            let start_time = current_end_time - (1000 * 60 * 1000); // Lùi 1000 phút
            let fetch_start = std::cmp::max(start_time, absolute_start_target);

            self.monitor.wait_if_needed(5).await;

            let params = KlineCandlestickDataParams::builder(
                symbol_upper.clone(),
                KlineCandlestickDataIntervalEnum::Interval1m,
            )
            .start_time(fetch_start)
            .end_time(current_end_time)
            .limit(1000)
            .build()?;

            let response = client.kline_candlestick_data(params).await?;
            
            self.update_weight_monitor(response.rate_limits.as_deref(), &response.headers);

            let data = response.data().await?;
            if data.is_empty() { break; }

            let mut candles = Vec::new();
            let mut first_timestamp = current_end_time;

            for item_array in data {
                if let Some(candle) = parse_rest_kline_row(&symbol_upper, &item_array) {
                    if candle.timestamp < first_timestamp {
                        first_timestamp = candle.timestamp;
                    }
                    candles.push(candle);
                }
            }

            if candles.is_empty() { break; }

            let count = candles.len();
            if let Err(e) = self.db.save_candles(candles).await {
                error!("❌ Lỗi lưu batch nến Backward vào DB: {}", e);
            }

            total_fetched += count;
            debug!("  + Đã tải lùi {} nến. Tổng cộng: {}", count, total_fetched);
            self.monitor.report_status();

            current_end_time = first_timestamp - 60000;
        }

        info!("✅ [API] Hoàn tất Backward Sync. Đã kéo thêm: {} nến.", total_fetched);
        Ok(())
    }

    pub async fn fetch_asset_spec(&self, symbol: &str) -> Result<AssetSpec, Box<dyn std::error::Error>> {
        let client = self.client()?;
        self.monitor.wait_if_needed(1).await;
        
        let info = client.exchange_information().await?;
        self.update_weight_monitor(info.rate_limits.as_deref(), &info.headers);
        
        let response = info.data().await?;
        if let Some(server_time_ms) = response.server_time {
            let local_now_ms = chrono::Utc::now().timestamp_millis();
            self.server_time_offset_ms.store(
                compute_server_time_offset_ms(server_time_ms, local_now_ms),
                Ordering::Relaxed,
            );
        }

        let exchange_filters = response.exchange_filters.as_deref();
        let symbols = response.symbols.unwrap_or_default();
        let target_symbol = symbol.to_uppercase();
        
        for s in symbols {
            if let Some(s_name) = &s.symbol {
                if s_name.eq_ignore_ascii_case(&target_symbol) {
                    return Ok(parse_symbol_asset_spec(&s, exchange_filters));
                }
            }
        }
        
        Err(format!("Symbol {} not found in exchangeInfo", symbol).into())
    }
}
/// Tính toán thời điểm bắt đầu đồng bộ dựa vào nến cuối cùng trong DB
pub fn calculate_sync_start(latest_candle_time: Option<i64>, default_limit_days: i64, now_ms: i64) -> i64 {
    if let Some(timestamp) = latest_candle_time {
        timestamp + 60000 // Nến tiếp theo
    } else {
        now_ms - (default_limit_days * 24 * 60 * 60 * 1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_sync_start_with_gap() {
        let now = 1000000000; // Giả lập Now
        let latest = 999900000;
        
        // Nếu có nến cũ, nó phải cộng thêm 60,000ms
        let start = calculate_sync_start(Some(latest), 30, now);
        assert_eq!(start, 999960000);
    }

    #[test]
    fn test_calculate_sync_start_empty_db() {
        let now = 1000000000;
        let days = 1;
        
        // Nếu DB rỗng, nó lấy 1 ngày trước đó
        let start = calculate_sync_start(None, days, now);
        assert_eq!(start, now - (1 * 24 * 60 * 60 * 1000));
    }

    #[test]
    fn test_parse_rest_kline_row_full_and_edge_cases() {
        use KlineCandlestickDataItemInner::{Integer as I, String as S};

        // 1. Payload đầy đủ 12 phần tử chuẩn Binance Futures
        let row_full = vec![
            I(1700000000000),
            S("50000.0".into()),
            S("50200.0".into()),
            S("49800.0".into()),
            S("50100.0".into()),
            S("20.0".into()),
            I(1700000059999),
            S("1001500.0".into()),
            I(512),
            S("12.5".into()),
            S("625937.5".into()),
            S("0".into()),
        ];
        let c1 = parse_rest_kline_row("BTCUSDT", &row_full).unwrap();
        assert_eq!(c1.timestamp, 1700000000000);
        assert_eq!(c1.volume, 20.0);
        assert_eq!(c1.extras.quote_volume, Some(1001500.0));
        assert_eq!(c1.extras.trade_count, Some(512));
        assert_eq!(c1.extras.taker_buy_volume, Some(12.5));

        // 2. Thiếu trường 7/8/9 -> None, không điền nhầm 0.0
        let row_short = vec![
            I(1700000060000),
            S("100.0".into()),
            S("102.0".into()),
            S("99.0".into()),
            S("101.0".into()),
            S("10.0".into()),
        ];
        let c2 = parse_rest_kline_row("ETHUSDT", &row_short).unwrap();
        assert_eq!(c2.extras, CandleExtras::default());
        assert_eq!(c2.effective_quote_volume(), 1010.0);

        // 3. Taker buy volume vượt nhẹ volume do sai số float -> được kẹp về volume
        let row_overflow = vec![
            I(1700000120000),
            S("100.0".into()),
            S("102.0".into()),
            S("99.0".into()),
            S("101.0".into()),
            S("10.0".into()),
            I(1700000179999),
            S("1010.0".into()),
            I(40),
            S("10.0005".into()),
        ];
        let c3 = parse_rest_kline_row("ETHUSDT", &row_overflow).unwrap();
        assert_eq!(c3.extras.taker_buy_volume, Some(10.0));
        assert_eq!(c3.extras.trade_count, Some(40));
    }

    #[test]
    fn test_parse_symbol_asset_spec_full() {
        use binance_sdk::derivatives_trading_usds_futures::rest_api::ExchangeInformationResponseSymbolsInnerFiltersInner as FilterInner;

        let symbol = ExchangeInformationResponseSymbolsInner {
            symbol: Some("BTCUSDT".to_string()),
            status: Some("TRADING".to_string()),
            filters: Some(vec![
                FilterInner {
                    filter_type: Some("PRICE_FILTER".to_string()),
                    tick_size: Some("0.10".to_string()),
                    ..Default::default()
                },
                FilterInner {
                    filter_type: Some("LOT_SIZE".to_string()),
                    step_size: Some("0.001".to_string()),
                    min_qty: Some("0.001".to_string()),
                    max_qty: Some("1000".to_string()),
                    ..Default::default()
                },
                FilterInner {
                    filter_type: Some("MARKET_LOT_SIZE".to_string()),
                    step_size: Some("0.005".to_string()),
                    ..Default::default()
                },
                FilterInner {
                    filter_type: Some("MIN_NOTIONAL".to_string()),
                    notional: Some("5.0".to_string()),
                    ..Default::default()
                },
                FilterInner {
                    filter_type: Some("PERCENT_PRICE".to_string()),
                    multiplier_up: Some("1.0500".to_string()),
                    multiplier_down: Some("0.9500".to_string()),
                    ..Default::default()
                },
                FilterInner {
                    filter_type: Some("MAX_NUM_ALGO_ORDERS".to_string()),
                    limit: Some(10),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        };

        let spec = parse_symbol_asset_spec(&symbol, None);
        assert_eq!(spec.status, TradingStatus::Trading);
        assert!(spec.is_exchange_synced);
        assert_eq!(spec.tick_size, 0.1);
        assert_eq!(spec.step_size, 0.001);
        assert_eq!(spec.min_qty, 0.001);
        assert_eq!(spec.max_qty, 1000.0);
        assert_eq!(spec.min_notional, 5.0);
        assert_eq!(spec.market_lot_step_size, Some(0.005));
        let limits_str = spec.broker_limits_json.expect("broker_limits_json must be populated");
        let limits: serde_json::Value = serde_json::from_str(&limits_str).unwrap();
        assert_eq!(limits["percent_price_multiplier_up"].as_f64(), Some(1.05));
        assert_eq!(limits["percent_price_multiplier_down"].as_f64(), Some(0.95));
        assert_eq!(limits["max_num_algo_orders"].as_u64(), Some(10));
    }

    #[test]
    fn test_parse_symbol_asset_spec_inactive_and_exchange_filter_fallback() {
        let symbol = ExchangeInformationResponseSymbolsInner {
            symbol: Some("DELISTUSDT".to_string()),
            status: Some("SETTLING".to_string()),
            filters: None,
            ..Default::default()
        };
        let ef = vec![r#"{"filterType":"MAX_NUM_ALGO_ORDERS","limit":20}"#.to_string()];

        let spec = parse_symbol_asset_spec(&symbol, Some(&ef));
        assert_eq!(spec.status, TradingStatus::Delisted);
        assert!(spec.is_exchange_synced);
        assert_eq!(spec.market_lot_step_size, None);
        let limits_str = spec.broker_limits_json.expect("fallback broker_limits_json must exist");
        let limits: serde_json::Value = serde_json::from_str(&limits_str).unwrap();
        assert_eq!(limits["max_num_algo_orders"].as_u64(), Some(20));
    }

    #[test]
    fn test_extract_used_weight_1m_consistency() {
        let limits = vec![
            RestApiRateLimit {
                rate_limit_type: RateLimitType::Orders,
                interval: BinanceInterval::Minute,
                interval_num: 1,
                count: 5,
                retry_after: None,
            },
            RestApiRateLimit {
                rate_limit_type: RateLimitType::RequestWeight,
                interval: BinanceInterval::Minute,
                interval_num: 1,
                count: 42,
                retry_after: None,
            },
        ];
        let mut headers = HashMap::new();
        headers.insert("X-MBX-USED-WEIGHT-1M".to_string(), "99".to_string());

        // Ưu tiên rate_limits của SDK khi có
        assert_eq!(extract_used_weight_1m(Some(&limits), &headers), Some(42));
        // Fallback sang HTTP header (không phân biệt hoa/thường) khi rate_limits vắng mặt
        assert_eq!(extract_used_weight_1m(None, &headers), Some(99));

        let mut lower_headers = HashMap::new();
        lower_headers.insert("x-mbx-used-weight-1m".to_string(), "17".to_string());
        assert_eq!(extract_used_weight_1m(None, &lower_headers), Some(17));
        assert_eq!(extract_used_weight_1m(None, &HashMap::new()), None);
    }

    #[test]
    fn test_compute_server_time_offset_ms() {
        assert_eq!(compute_server_time_offset_ms(1_700_000_005_000, 1_700_000_000_000), 5_000);
        assert_eq!(compute_server_time_offset_ms(1_699_999_998_500, 1_700_000_000_000), -1_500);
    }
}

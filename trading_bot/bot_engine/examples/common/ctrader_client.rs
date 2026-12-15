// trading_bot/bot_engine/examples/common/ctrader_client.rs
//
// Utility ket noi Spotware cTrader Open API v2 (JSON WebSocket port 5036)
// phuc vu tai du lieu lich su nen M1 Forex, quan ly Rate Limit (<= 4 req/s < 5 req/s Spotware),
// dung AssetSpec ForexCfd va quy doi ty gia cross-pair (VD: GBPJPY qua USDJPY) cho walk_forward_smart_seed.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use tracing::{debug, info, warn};

use bot_engine::models::asset_key::{AssetKey, ConnectorType, MarketType};
use bot_engine::models::asset_spec::{AssetSpec, TradingStatus};
use bot_engine::models::models::{Candle, CandleExtras};
use bot_engine::models::repository::CandleRepository;

pub const DEFAULT_DEMO_WS_URL: &str = "wss://demo.ctraderapi.com:5036";
pub const DEFAULT_LIVE_WS_URL: &str = "wss://live.ctraderapi.com:5036";

// Spotware cTrader Open API v2 PayloadType IDs
pub const PROTO_ERROR_RES: u64 = 50;
pub const PROTO_HEARTBEAT_EVENT: u64 = 51;
pub const PROTO_OA_APPLICATION_AUTH_REQ: u64 = 2100;
pub const PROTO_OA_APPLICATION_AUTH_RES: u64 = 2101;
pub const PROTO_OA_ACCOUNT_AUTH_REQ: u64 = 2102;
pub const PROTO_OA_ACCOUNT_AUTH_RES: u64 = 2103;
pub const PROTO_OA_SYMBOLS_LIST_REQ: u64 = 2114;
pub const PROTO_OA_SYMBOLS_LIST_RES: u64 = 2115;
pub const PROTO_OA_SYMBOL_BY_ID_REQ: u64 = 2116;
pub const PROTO_OA_SYMBOL_BY_ID_RES: u64 = 2117;
pub const PROTO_OA_GET_TRENDBARS_REQ: u64 = 2137;
pub const PROTO_OA_GET_TRENDBARS_RES: u64 = 2138;
pub const PROTO_OA_ERROR_RES: u64 = 2142;

/// Spotware ProtoTrendbar bieu dien gia dang so nguyen nhan 10^5 (1/100,000 don vi gia).
const CTRADER_TRENDBAR_PRICE_SCALE: f64 = 100_000.0;
/// Spotware ProtoOASymbol bieu dien volume (lotSize, minVolume, stepVolume, maxVolume) theo don vi 0.01 base unit (cents).
const CTRADER_VOLUME_CENTS_DIVISOR: f64 = 100.0;
/// Gioi han Spotware cho M1 trendbars la 7 ngay (604,800,000 ms). Chia chunk <= 6 ngay de luon duoi tran.
pub const MAX_M1_CHUNK_MS: i64 = 6 * 24 * 60 * 60 * 1000;
/// Gioi han lich su Spotware la 5 req/s; mac dinh gian cach 250ms (= 4 req/s an toan).
pub const DEFAULT_MIN_REQUEST_INTERVAL_MS: u64 = 250;
const MIN_SAFE_REQUEST_INTERVAL_MS: u64 = 210;
const MAX_RETRY_ATTEMPTS: usize = 4;
const ONE_MINUTE_MS: i64 = 60_000;

/// Cau hinh ket noi cTrader Open API doc tu bien moi truong / file `examples/.env`.
#[derive(Debug, Clone)]
pub struct CtraderConfig {
    pub ws_url: String,
    pub broker_id: String,
    pub client_id: String,
    pub client_secret: String,
    pub access_token: String,
    pub account_id: i64,
    pub min_request_interval_ms: u64,
}

impl CtraderConfig {
    /// Nap thong so cTrader tu `.env` (khong ghi de bien moi truong he thong) va kiem tra Fail-Closed.
    pub fn from_env() -> Result<Self, String> {
        load_examples_env_if_present();
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Ham thuan doc cau hinh tu closure tra cuu (phuc vu unit test khong cham env toan cuc).
    pub fn from_lookup<F>(lookup: F) -> Result<Self, String>
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut missing = Vec::new();
        let req = |name: &str, missing_vec: &mut Vec<&'static str>, val_name: &'static str| -> String {
            match lookup(name) {
                Some(v) if !v.trim().is_empty() => v.trim().to_string(),
                _ => {
                    missing_vec.push(val_name);
                    String::new()
                }
            }
        };

        let client_id = req("CTRADER_CLIENT_ID", &mut missing, "CTRADER_CLIENT_ID");
        let client_secret = req("CTRADER_CLIENT_SECRET", &mut missing, "CTRADER_CLIENT_SECRET");
        let access_token = req("CTRADER_ACCESS_TOKEN", &mut missing, "CTRADER_ACCESS_TOKEN");
        let account_raw = req("CTRADER_ACCOUNT_ID", &mut missing, "CTRADER_ACCOUNT_ID");

        if !missing.is_empty() {
            return Err(format!(
                "Thieu thong tin xac thuc cTrader trong .env: [{}]. Hay khai bao day du theo mau tai trading_bot/bot_engine/examples/.env.example truoc khi bat forex_ctrader.",
                missing.join(", ")
            ));
        }

        let account_id = account_raw
            .parse::<i64>()
            .ok()
            .filter(|&id| id > 0)
            .ok_or_else(|| {
                format!(
                    "CTRADER_ACCOUNT_ID khong hop le ('{}'): bat buoc la so nguyen duong ctidTraderAccountId.",
                    account_raw
                )
            })?;

        let env_kind = lookup("CTRADER_ENV")
            .unwrap_or_else(|| "demo".to_string())
            .trim()
            .to_ascii_lowercase();
        let default_url = if env_kind == "live" {
            DEFAULT_LIVE_WS_URL
        } else {
            DEFAULT_DEMO_WS_URL
        };
        let ws_url = lookup("CTRADER_WS_URL")
            .filter(|v| !v.trim().is_empty())
            .map(|v| v.trim().to_string())
            .unwrap_or_else(|| default_url.to_string());

        let broker_id = lookup("CTRADER_BROKER_ID")
            .filter(|v| !v.trim().is_empty())
            .map(|v| v.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "ctrader".to_string());

        let min_request_interval_ms = lookup("CTRADER_RATE_LIMIT_MS")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_MIN_REQUEST_INTERVAL_MS)
            .max(MIN_SAFE_REQUEST_INTERVAL_MS);

        Ok(Self {
            ws_url,
            broker_id,
            client_id,
            client_secret,
            access_token,
            account_id,
            min_request_interval_ms,
        })
    }
}

fn load_examples_env_if_present() {
    for candidate in [
        "examples/.env",
        "trading_bot/bot_engine/examples/.env",
        ".env",
    ] {
        let path = Path::new(candidate);
        if path.exists() {
            let _ = dotenv::from_path(path);
        }
    }
}

/// Bo dieu tiet nhip gui request lich su cTrader (<= 4 req/s, an toan duoi tran 5 req/s cua Spotware).
#[derive(Debug, Clone)]
pub struct CtraderRateLimiter {
    min_interval_ms: u64,
    last_request_at: Option<tokio::time::Instant>,
}

impl CtraderRateLimiter {
    pub fn new(min_interval_ms: u64) -> Self {
        Self {
            min_interval_ms: min_interval_ms.max(MIN_SAFE_REQUEST_INTERVAL_MS),
            last_request_at: None,
        }
    }

    pub async fn wait_turn(&mut self) {
        if let Some(prev) = self.last_request_at {
            let elapsed_ms = prev.elapsed().as_millis() as u64;
            if elapsed_ms < self.min_interval_ms {
                let wait_ms = self.min_interval_ms - elapsed_ms;
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
        }
        self.last_request_at = Some(tokio::time::Instant::now());
    }
}

/// Ham thuan tinh thoi gian can cho (ms) giua 2 request de unit test khong phu thuoc dong ho that.
#[allow(dead_code)]
#[inline]
pub fn compute_rate_limit_wait_ms(now_ms: u64, last_req_ms: Option<u64>, min_interval_ms: u64) -> u64 {
    match last_req_ms {
        Some(prev) => min_interval_ms.saturating_sub(now_ms.saturating_sub(prev)),
        None => 0,
    }
}

/// Exponential backoff khi gap rate limit / loi tam thoi: 500ms -> 1s -> 2s -> 4s.
#[inline]
pub fn compute_retry_backoff_ms(attempt: usize) -> u64 {
    let shift = attempt.min(5) as u32;
    500_u64.saturating_mul(1_u64 << shift)
}

/// Chia khoang [start_ms, end_ms] thanh cac doan <= chunk_ms (mac dinh 6 ngay <= 7 ngay gioi han M1 Spotware).
pub fn plan_m1_fetch_chunks(start_ms: i64, end_ms: i64, chunk_ms: i64) -> Vec<(i64, i64)> {
    if start_ms >= end_ms || chunk_ms <= 0 {
        return Vec::new();
    }
    let step = chunk_ms.min(MAX_M1_CHUNK_MS);
    let mut chunks = Vec::new();
    let mut cursor = start_ms;
    while cursor < end_ms {
        let next_end = cursor.saturating_add(step).min(end_ms);
        chunks.push((cursor, next_end));
        if next_end == end_ms {
            break;
        }
        cursor = next_end;
    }
    chunks
}

/// Metadata ky thuat tu `ProtoOASymbol` (trong `PROTO_OA_SYMBOL_BY_ID_RES`).
#[derive(Debug, Clone, PartialEq)]
pub struct CtraderSymbolMeta {
    pub symbol_id: i64,
    #[allow(dead_code)]
    pub symbol_name: String,
    pub digits: i32,
    #[allow(dead_code)]
    pub pip_position: i32,
    pub lot_size_cents: f64,
    pub min_volume_cents: f64,
    pub step_volume_cents: f64,
    pub max_volume_cents: f64,
    #[allow(dead_code)]
    pub base_asset_id: Option<i64>,
    #[allow(dead_code)]
    pub quote_asset_id: Option<i64>,
}

impl CtraderSymbolMeta {
    pub fn from_json(val: &Value, fallback_name: &str) -> Result<Self, String> {
        let symbol_id = val
            .get("symbolId")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| format!("Thieu symbolId cho {} trong ProtoOASymbol", fallback_name))?;

        let digits = val
            .get("digits")
            .and_then(|v| v.as_i64())
            .unwrap_or(5)
            .clamp(0, 10) as i32;
        let pip_position = val
            .get("pipPosition")
            .and_then(|v| v.as_i64())
            .unwrap_or((digits - 1).max(0) as i64) as i32;

        let lot_size_cents = read_num_or(val, "lotSize", 10_000_000.0);
        let min_volume_cents = read_num_or(val, "minVolume", 100_000.0);
        let step_volume_cents = read_num_or(val, "stepVolume", 100_000.0);
        let max_volume_cents = read_num_or(val, "maxVolume", 1_000_000_000.0);

        Ok(Self {
            symbol_id,
            symbol_name: val
                .get("symbolName")
                .and_then(|v| v.as_str())
                .unwrap_or(fallback_name)
                .to_string(),
            digits,
            pip_position,
            lot_size_cents,
            min_volume_cents,
            step_volume_cents,
            max_volume_cents,
            base_asset_id: val.get("baseAssetId").and_then(|v| v.as_i64()),
            quote_asset_id: val.get("quoteAssetId").and_then(|v| v.as_i64()),
        })
    }
}

fn read_num_or(val: &Value, key: &str, default_val: f64) -> f64 {
    match val.get(key) {
        Some(Value::Number(n)) => n.as_f64().filter(|x| x.is_finite() && *x > 0.0).unwrap_or(default_val),
        Some(Value::String(s)) => s.parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0).unwrap_or(default_val),
        _ => default_val,
    }
}

/// Dựng `AssetSpec` chuẩn `MarketType::ForexCfd` từ `CtraderSymbolMeta` và tỷ giá quy đổi `quote_to_account_rate`.
pub fn build_forex_asset_spec(
    broker_id: &str,
    account_id: i64,
    symbol: &str,
    meta: &CtraderSymbolMeta,
    quote_to_account_rate: f64,
    taker_fee_override: Option<f64>,
) -> Result<AssetSpec, String> {
    if !meta.lot_size_cents.is_finite() || meta.lot_size_cents <= 0.0 {
        return Err(format!("lotSize khong hop le ({}) cho {}", meta.lot_size_cents, symbol));
    }
    if !quote_to_account_rate.is_finite() || quote_to_account_rate <= 0.0 {
        return Err(format!(
            "quote_to_account_rate khong hop le ({}) cho {}",
            quote_to_account_rate, symbol
        ));
    }

    let contract_size = meta.lot_size_cents / CTRADER_VOLUME_CENTS_DIVISOR;
    let tick_size = 10_f64.powi(-meta.digits);
    let step_size = (meta.step_volume_cents / meta.lot_size_cents).max(1e-6);
    let min_qty = (meta.min_volume_cents / meta.lot_size_cents).max(step_size);
    let max_qty = (meta.max_volume_cents / meta.lot_size_cents).max(min_qty);

    let price_precision = meta.digits.max(0) as u32;
    let qty_precision = AssetSpec::count_decimals(step_size);
    let fee = taker_fee_override
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.000035);

    Ok(AssetSpec {
        asset_key: AssetKey::new(
            broker_id,
            ConnectorType::CTraderOpenApi,
            MarketType::ForexCfd,
            account_id.to_string(),
            symbol,
        ),
        status: TradingStatus::Trading,
        tick_size,
        step_size,
        market_lot_step_size: Some(step_size),
        min_qty,
        max_qty,
        min_notional: 0.0,
        max_leverage: 500.0,
        maker_fee: fee,
        taker_fee: fee,
        contract_size,
        quote_to_account_rate,
        price_precision,
        qty_precision,
        base_interval_ms: ONE_MINUTE_MS,
        mmr_brackets: Vec::new(),
        broker_limits_json: None,
        is_exchange_synced: true,
        spec_ext: None,
    })
}

/// Ke hoach quy doi tien te quote cua mot cap Forex 6 ky tu sang dong tien vi USD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuoteConversionPlan {
    /// Cap co quote la USD (VD: EURUSD, GBPUSD) -> rate = 1.0.
    UsdQuote,
    /// Cap co base la USD (VD: USDJPY) -> rate = 1.0 / latest_close.
    BaseIsUsd,
    /// Cap cheo khong chua USD (VD: GBPJPY -> lay USDJPY de tinh 1 / USDJPY).
    CrossViaPair { pair: String, invert: bool },
}

pub fn resolve_quote_conversion_plan(symbol: &str) -> Result<QuoteConversionPlan, String> {
    let clean: String = symbol
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase();
    if clean.len() != 6 {
        return Err(format!(
            "Khong suy luan duoc cap quy doi quote->USD cho '{}': ky vong ma FX 6 ky tu (VD EURUSD, GBPJPY).",
            symbol
        ));
    }
    let base = &clean[0..3];
    let quote = &clean[3..6];
    if quote == "USD" {
        return Ok(QuoteConversionPlan::UsdQuote);
    }
    if base == "USD" {
        return Ok(QuoteConversionPlan::BaseIsUsd);
    }
    // Cap cheo (VD: GBPJPY -> USDJPY voi invert = true; EURGBP -> GBPUSD voi invert = false)
    match quote {
        "EUR" | "GBP" | "AUD" | "NZD" => Ok(QuoteConversionPlan::CrossViaPair {
            pair: format!("{}USD", quote),
            invert: false,
        }),
        _ => Ok(QuoteConversionPlan::CrossViaPair {
            pair: format!("USD{}", quote),
            invert: true,
        }),
    }
}

/// Giai ma 1 phan tu trong `ProtoOAGetTrendbarsRes.trendbar` sang `Candle`.
/// Luu y: Spotware JSON co the bo qua cac truong delta/volume bang 0 theo quy tac proto3 JSON.
pub fn decode_trendbar(symbol: &str, digits: i32, bar: &Value) -> Result<Candle, String> {
    let mins = bar
        .get("utcTimestampInMinutes")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| "Thieu utcTimestampInMinutes trong ProtoTrendbar".to_string())?;
    if mins <= 0 {
        return Err(format!("utcTimestampInMinutes khong hop le: {}", mins));
    }

    let low_int = bar
        .get("low")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| "Thieu truong 'low' trong ProtoTrendbar".to_string())?;
    let d_open = bar.get("deltaOpen").and_then(|v| v.as_i64()).unwrap_or(0);
    let d_high = bar.get("deltaHigh").and_then(|v| v.as_i64()).unwrap_or(0);
    let d_close = bar.get("deltaClose").and_then(|v| v.as_i64()).unwrap_or(0);
    let raw_vol = bar.get("volume").and_then(|v| v.as_f64()).unwrap_or(0.0);

    let factor = 10_f64.powi(digits.clamp(0, 10));
    let round_digits = |raw_scaled: i64| -> f64 {
        let val = (raw_scaled as f64) / CTRADER_TRENDBAR_PRICE_SCALE;
        (val * factor).round() / factor
    };

    let low = round_digits(low_int);
    let open = round_digits(low_int + d_open);
    let high = round_digits(low_int + d_high);
    let close = round_digits(low_int + d_close);

    if !(low.is_finite()
        && open.is_finite()
        && high.is_finite()
        && close.is_finite()
        && low > 0.0
        && high >= open.max(close).max(low))
    {
        return Err(format!(
            "ProtoTrendbar OHLC bat thuong cho {}: O={} H={} L={} C={}",
            symbol, open, high, low, close
        ));
    }

    Ok(Candle {
        symbol: symbol.to_string(),
        timestamp: mins * ONE_MINUTE_MS,
        open,
        high,
        low,
        close,
        volume: raw_vol.max(0.0),
        extras: CandleExtras::default(),
    })
}

/// Tim `symbolId` tu danh sach `ProtoOALightSymbol` (`2115`) uu tien khop chinh xac truoc, sau do bo dau `/`.
pub fn find_matching_symbol_id(symbols: &[Value], target_symbol: &str) -> Option<i64> {
    let target_norm = normalize_fx_symbol(target_symbol);
    for exact_pass in [true, false] {
        for item in symbols {
            if let Some(name) = item.get("symbolName").and_then(|v| v.as_str()) {
                let matched = if exact_pass {
                    name.eq_ignore_ascii_case(target_symbol)
                } else {
                    normalize_fx_symbol(name) == target_norm
                };
                if matched {
                    if let Some(id) = item.get("symbolId").and_then(|v| v.as_i64()) {
                        return Some(id);
                    }
                }
            }
        }
    }
    None
}

fn normalize_fx_symbol(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase()
}

fn is_retryable_ctrader_error(code: &str, desc: &str) -> bool {
    let up_code = code.to_ascii_uppercase();
    let up_desc = desc.to_ascii_uppercase();
    up_code.contains("FREQUENCY")
        || up_code.contains("RATE")
        || up_code.contains("LIMIT")
        || up_code.contains("BLOCKED_PAYLOAD_TYPE")
        || up_code.contains("TIMEOUT")
        || up_code.contains("UNAVAILABLE")
        || up_desc.contains("FREQUENCY")
        || up_desc.contains("TOO MANY")
}

/// Client dong bo lich su nen M1 & AssetSpec qua Spotware cTrader Open API JSON WebSocket.
pub struct CtraderHistoricalClient {
    config: CtraderConfig,
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    rate_limiter: CtraderRateLimiter,
    msg_seq: u64,
    light_symbols_cache: Option<Vec<Value>>,
    symbol_meta_cache: HashMap<i64, CtraderSymbolMeta>,
}

impl CtraderHistoricalClient {
    pub async fn connect_and_auth(config: CtraderConfig) -> Result<Self, String> {
        info!(
            "🌐 [cTrader] Dang ket noi WebSocket {} (account_id={})...",
            config.ws_url, config.account_id
        );
        let (ws, _) = connect_async(&config.ws_url)
            .await
            .map_err(|e| format!("Loi ket noi WS cTrader {}: {}", config.ws_url, e))?;

        let limiter = CtraderRateLimiter::new(config.min_request_interval_ms);
        let mut client = Self {
            config,
            ws,
            rate_limiter: limiter,
            msg_seq: 0,
            light_symbols_cache: None,
            symbol_meta_cache: HashMap::new(),
        };

        // 1. Application Auth (2100 -> 2101)
        let app_payload = json!({
            "clientId": client.config.client_id,
            "clientSecret": client.config.client_secret,
        });
        let (_, _) = client
            .request_once(
                PROTO_OA_APPLICATION_AUTH_REQ,
                Some(PROTO_OA_APPLICATION_AUTH_RES),
                app_payload,
                false,
            )
            .await
            .map_err(|e| format!("Xac thuc App cTrader that bai (AppAuth 2100): {}", e.message))?;

        // 2. Account Auth (2102 -> 2103)
        let acc_payload = json!({
            "ctidTraderAccountId": client.config.account_id,
            "accessToken": client.config.access_token,
        });
        let (_, _) = client
            .request_once(
                PROTO_OA_ACCOUNT_AUTH_REQ,
                Some(PROTO_OA_ACCOUNT_AUTH_RES),
                acc_payload,
                false,
            )
            .await
            .map_err(|e| format!("Xac thuc Account cTrader that bai (AccountAuth 2102): {}", e.message))?;

        info!("✅ [cTrader] Da xac thuc App & Trading Account thanh cong.");
        Ok(client)
    }

    fn next_msg_id(&mut self, prefix: &str) -> String {
        self.msg_seq = self.msg_seq.saturating_add(1);
        format!("{}_{}", prefix, self.msg_seq)
    }

    async fn send_envelope(
        &mut self,
        client_msg_id: &str,
        payload_type: u64,
        payload: &Value,
    ) -> Result<(), String> {
        let envelope = json!({
            "clientMsgId": client_msg_id,
            "payloadType": payload_type,
            "payload": payload,
        });
        self.ws
            .send(Message::Text(envelope.to_string().into()))
            .await
            .map_err(|e| format!("Loi gui frame WS cTrader: {}", e))
    }

    async fn request_with_retry(
        &mut self,
        payload_type: u64,
        expected_res_type: Option<u64>,
        payload: Value,
        is_historical: bool,
    ) -> Result<(u64, Value), String> {
        for attempt in 0..=MAX_RETRY_ATTEMPTS {
            match self
                .request_once(payload_type, expected_res_type, payload.clone(), is_historical)
                .await
            {
                Ok(res) => return Ok(res),
                Err(err) if attempt < MAX_RETRY_ATTEMPTS && err.retryable => {
                    let wait_ms = compute_retry_backoff_ms(attempt);
                    warn!(
                        "⚠️ [cTrader RateLimit/Retry {}/{}] {} -> cho {}ms...",
                        attempt + 1,
                        MAX_RETRY_ATTEMPTS,
                        err.message,
                        wait_ms
                    );
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                }
                Err(err) => return Err(err.message),
            }
        }
        Err("Vuot qua so lan retry cTrader Open API".to_string())
    }

    async fn request_once(
        &mut self,
        payload_type: u64,
        expected_res_type: Option<u64>,
        payload: Value,
        is_historical: bool,
    ) -> Result<(u64, Value), CtraderReqError> {
        if is_historical {
            self.rate_limiter.wait_turn().await;
        }
        let msg_id = self.next_msg_id("wf");
        self.send_envelope(&msg_id, payload_type, &payload)
            .await
            .map_err(CtraderReqError::retryable)?;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Err(CtraderReqError::retryable(format!(
                    "Timeout 30s cho phan hoi payloadType={} (msgId={})",
                    payload_type, msg_id
                )));
            }
            let remaining = deadline - now;
            let frame = tokio::time::timeout(remaining, self.ws.next())
                .await
                .map_err(|_| CtraderReqError::retryable("Timeout doc frame WS cTrader".to_string()))?;

            let Some(msg_res) = frame else {
                return Err(CtraderReqError::retryable(
                    "Ket noi WebSocket cTrader da dong dot ngot".to_string(),
                ));
            };
            let msg = msg_res.map_err(|e| CtraderReqError::retryable(format!("Loi doc WS: {}", e)))?;

            let text = match msg {
                Message::Text(txt) => txt.to_string(),
                Message::Ping(p) => {
                    let _ = self.ws.send(Message::Pong(p)).await;
                    continue;
                }
                Message::Close(c) => {
                    return Err(CtraderReqError::fatal(format!("cTrader dong WS: {:?}", c)));
                }
                _ => continue,
            };

            let parsed: Value = serde_json::from_str(&text)
                .map_err(|e| CtraderReqError::fatal(format!("JSON cTrader khong hop le: {}", e)))?;
            let res_type = parsed.get("payloadType").and_then(|v| v.as_u64()).unwrap_or(0);

            if res_type == PROTO_HEARTBEAT_EVENT {
                let hb_id = self.next_msg_id("hb");
                let _ = self.send_envelope(&hb_id, PROTO_HEARTBEAT_EVENT, &json!({})).await;
                continue;
            }

            let res_msg_id = parsed.get("clientMsgId").and_then(|v| v.as_str());
            if let Some(id) = res_msg_id {
                if id != msg_id {
                    debug!("Bo qua frame cTrader khac clientMsgId ({} != {})", id, msg_id);
                    continue;
                }
            }

            let inner = parsed.get("payload").cloned().unwrap_or_else(|| json!({}));
            if res_type == PROTO_ERROR_RES || res_type == PROTO_OA_ERROR_RES {
                let code = inner.get("errorCode").and_then(|v| v.as_str()).unwrap_or("UNKNOWN");
                let desc = inner
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Khong co mo ta loi");
                let msg_err = format!("cTrader ErrorRes [{}] ({}): {}", res_type, code, desc);
                if is_retryable_ctrader_error(code, desc) {
                    return Err(CtraderReqError::retryable(msg_err));
                }
                return Err(CtraderReqError::fatal(msg_err));
            }

            if let Some(exp) = expected_res_type {
                if res_type != exp {
                    return Err(CtraderReqError::fatal(format!(
                        "Phan hoi sai payloadType: ky vong {}, nhan {} (msgId={})",
                        exp, res_type, msg_id
                    )));
                }
            }

            return Ok((res_type, inner));
        }
    }

    pub async fn ensure_symbols_list(&mut self) -> Result<&[Value], String> {
        if self.light_symbols_cache.is_none() {
            let payload = json!({
                "ctidTraderAccountId": self.config.account_id,
                "includeArchivedSymbols": false,
            });
            let (_, res) = self
                .request_with_retry(
                    PROTO_OA_SYMBOLS_LIST_REQ,
                    Some(PROTO_OA_SYMBOLS_LIST_RES),
                    payload,
                    false,
                )
                .await?;
            let list = res
                .get("symbol")
                .and_then(|v| v.as_array())
                .cloned()
                .ok_or_else(|| "PROTO_OA_SYMBOLS_LIST_RES thieu mang 'symbol'".to_string())?;
            info!("📋 [cTrader] Da tai danh sach {} symbols tu broker.", list.len());
            self.light_symbols_cache = Some(list);
        }
        Ok(self.light_symbols_cache.as_deref().unwrap_or(&[]))
    }

    pub async fn fetch_symbol_meta(&mut self, symbol: &str) -> Result<CtraderSymbolMeta, String> {
        let list = self.ensure_symbols_list().await?.to_vec();
        let symbol_id = find_matching_symbol_id(&list, symbol)
            .ok_or_else(|| format!("Khong tim thay symbol '{}' tren tai khoan cTrader.", symbol))?;

        if let Some(cached) = self.symbol_meta_cache.get(&symbol_id) {
            return Ok(cached.clone());
        }

        let payload = json!({
            "ctidTraderAccountId": self.config.account_id,
            "symbolId": [symbol_id],
        });
        let (_, res) = self
            .request_with_retry(
                PROTO_OA_SYMBOL_BY_ID_REQ,
                Some(PROTO_OA_SYMBOL_BY_ID_RES),
                payload,
                false,
            )
            .await?;

        let raw_sym = res
            .get("symbol")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .ok_or_else(|| format!("PROTO_OA_SYMBOL_BY_ID_RES rong cho '{}' (id={})", symbol, symbol_id))?;

        let meta = CtraderSymbolMeta::from_json(raw_sym, symbol)?;
        self.symbol_meta_cache.insert(symbol_id, meta.clone());
        Ok(meta)
    }

    /// Tai nen M1 trong khoang [start_ms, end_ms] bang cach chia chunk <= 6 ngay va tu dong pacing <= 4 req/s.
    pub async fn fetch_m1_candles_range(
        &mut self,
        symbol: &str,
        meta: &CtraderSymbolMeta,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<Vec<Candle>, String> {
        let chunks = plan_m1_fetch_chunks(start_ms, end_ms, MAX_M1_CHUNK_MS);
        let mut dedup: BTreeMap<i64, Candle> = BTreeMap::new();

        for (idx, (from_ms, to_ms)) in chunks.iter().enumerate() {
            let payload = json!({
                "ctidTraderAccountId": self.config.account_id,
                "fromTimestamp": from_ms,
                "toTimestamp": to_ms,
                "period": "M1",
                "symbolId": meta.symbol_id,
            });
            let (_, res) = self
                .request_with_retry(
                    PROTO_OA_GET_TRENDBARS_REQ,
                    Some(PROTO_OA_GET_TRENDBARS_RES),
                    payload,
                    true,
                )
                .await?;

            if let Some(bars) = res.get("trendbar").and_then(|v| v.as_array()) {
                for b in bars {
                    let c = decode_trendbar(symbol, meta.digits, b)?;
                    if c.timestamp >= start_ms && c.timestamp <= end_ms {
                        dedup.insert(c.timestamp, c);
                    }
                }
            }
            debug!(
                "📥 [cTrader {}] Chunk {}/{} [{} -> {}]: tich luy {} nen M1.",
                symbol,
                idx + 1,
                chunks.len(),
                from_ms,
                to_ms,
                dedup.len()
            );
        }

        Ok(dedup.into_values().collect())
    }

    /// Dong bo lich su N ngay M1 vao `CandleRepository` (`SqliteStore`), ho tro ca DB trong lan gap fill
    /// va chiu dung khoang nghi cuoi tuan Forex ma khong lap vo han.
    pub async fn ensure_history_and_fill_gap(
        &mut self,
        db: &dyn CandleRepository,
        symbol: &str,
        fetch_days: i64,
        meta: &CtraderSymbolMeta,
    ) -> Result<(), String> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let target_start_ms = now_ms - (fetch_days.max(1) * 24 * 60 * 60 * 1000);
        let oldest = db
            .get_oldest_candle(symbol)
            .await
            .map_err(|e| e.to_string())?;
        let latest = db
            .get_latest_candle(symbol)
            .await
            .map_err(|e| e.to_string())?;

        // Cho phep dung sai 2 ngay cho kha nang target_start rơi dung vao cuoi tuan FX
        let weekend_tolerance_ms = 2 * 24 * 60 * 60 * 1000;
        let mut ranges_to_fetch: Vec<(i64, i64)> = Vec::new();

        match (oldest, latest) {
            (Some(old_c), Some(new_c)) => {
                if old_c.timestamp - target_start_ms > weekend_tolerance_ms {
                    ranges_to_fetch.push((target_start_ms, old_c.timestamp));
                }
                if now_ms - new_c.timestamp > ONE_MINUTE_MS * 2 {
                    ranges_to_fetch.push((new_c.timestamp + ONE_MINUTE_MS, now_ms));
                }
            }
            _ => {
                ranges_to_fetch.push((target_start_ms, now_ms));
            }
        }

        for (from_ms, to_ms) in ranges_to_fetch {
            info!(
                "📥 [cTrader Ingestion] Dang tai nen M1 {} tu {} -> {}...",
                symbol, from_ms, to_ms
            );
            let candles = self
                .fetch_m1_candles_range(symbol, meta, from_ms, to_ms)
                .await?;
            if !candles.is_empty() {
                info!("💾 [cTrader] Ghi {} nen M1 {} vao SQLite...", candles.len(), symbol);
                db.save_candles(candles)
                    .await
                    .map_err(|e| format!("Loi luu nen cTrader {}: {}", symbol, e))?;
            } else {
                warn!("⚠️ [cTrader] Khoang [{} -> {}] khong co nen moi cho {}.", from_ms, to_ms, symbol);
            }
        }

        Ok(())
    }

    /// Tinh ty gia quy doi dong quote -> USD (VD: EURUSD = 1.0, GBPJPY -> 1 / USDJPY).
    pub async fn resolve_quote_to_account_rate(&mut self, symbol: &str) -> Result<f64, String> {
        match resolve_quote_conversion_plan(symbol)? {
            QuoteConversionPlan::UsdQuote => Ok(1.0),
            QuoteConversionPlan::BaseIsUsd => {
                let meta = self.fetch_symbol_meta(symbol).await?;
                let close = self.fetch_latest_m1_close(symbol, &meta).await?;
                Ok(1.0 / close)
            }
            QuoteConversionPlan::CrossViaPair { pair, invert } => {
                let conv_meta = self.fetch_symbol_meta(&pair).await?;
                let close = self.fetch_latest_m1_close(&pair, &conv_meta).await?;
                let rate = if invert { 1.0 / close } else { close };
                info!(
                    "💱 [cTrader FX Rate] {} dung ty gia quy doi qua {} (close={:.5}) => quote_to_account_rate={:.6}",
                    symbol, pair, close, rate
                );
                Ok(rate)
            }
        }
    }

    async fn fetch_latest_m1_close(&mut self, symbol: &str, meta: &CtraderSymbolMeta) -> Result<f64, String> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        // Lay cua so 4 ngay gan nhat de bao trum ca dip cuoi tuan thi truong dong cua
        let lookback_ms = 4 * 24 * 60 * 60 * 1000;
        let bars = self
            .fetch_m1_candles_range(symbol, meta, now_ms - lookback_ms, now_ms)
            .await?;
        bars.last()
            .map(|c| c.close)
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| {
                format!(
                    "Khong lay duoc gia dong cua gan nhat cua {} trong 4 ngay qua de quy doi quote->USD.",
                    symbol
                )
            })
    }

    /// Tai day du lich su M1 + AssetSpec ForexCfd hoan chinh cho mot cap tien te.
    pub async fn sync_forex_case(
        &mut self,
        db: &dyn CandleRepository,
        symbol: &str,
        fetch_days: i64,
        commission_rate: f64,
    ) -> Result<AssetSpec, String> {
        let meta = self.fetch_symbol_meta(symbol).await?;
        self.ensure_history_and_fill_gap(db, symbol, fetch_days, &meta)
            .await?;
        let quote_rate = self.resolve_quote_to_account_rate(symbol).await?;
        build_forex_asset_spec(
            &self.config.broker_id,
            self.config.account_id,
            symbol,
            &meta,
            quote_rate,
            Some(commission_rate),
        )
    }
}

struct CtraderReqError {
    message: String,
    retryable: bool,
}

impl CtraderReqError {
    fn retryable(message: String) -> Self {
        Self {
            message,
            retryable: true,
        }
    }

    fn fatal(message: String) -> Self {
        Self {
            message,
            retryable: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_ctrader_config_from_lookup_fail_closed_and_defaults() {
        let empty = |_k: &str| -> Option<String> { None };
        let err = CtraderConfig::from_lookup(empty).unwrap_err();
        assert!(err.contains("CTRADER_CLIENT_ID"));
        assert!(err.contains("CTRADER_CLIENT_SECRET"));
        assert!(err.contains("CTRADER_ACCESS_TOKEN"));
        assert!(err.contains("CTRADER_ACCOUNT_ID"));

        let mut map: HashMap<&str, &str> = HashMap::from([
            ("CTRADER_CLIENT_ID", "app_123"),
            ("CTRADER_CLIENT_SECRET", "sec_456"),
            ("CTRADER_ACCESS_TOKEN", "tok_789"),
            ("CTRADER_ACCOUNT_ID", "424242"),
            ("CTRADER_RATE_LIMIT_MS", "50"), // Thap hon nguong an toan 210ms -> phai kep len 210ms
        ]);
        let cfg = CtraderConfig::from_lookup(|k| map.get(k).map(|s| s.to_string())).unwrap();
        assert_eq!(cfg.ws_url, DEFAULT_DEMO_WS_URL);
        assert_eq!(cfg.account_id, 424242);
        assert_eq!(cfg.min_request_interval_ms, MIN_SAFE_REQUEST_INTERVAL_MS);

        map.insert("CTRADER_ENV", "live");
        let cfg_live = CtraderConfig::from_lookup(|k| map.get(k).map(|s| s.to_string())).unwrap();
        assert_eq!(cfg_live.ws_url, DEFAULT_LIVE_WS_URL);
    }

    #[test]
    fn test_decode_trendbar_eurusd_and_gbpjpy_and_omitted_zero_deltas() {
        // 1. EURUSD 5 digits (1.10234..1.10268)
        let bar_eu = json!({
            "utcTimestampInMinutes": 29_000_000,
            "low": 110234,
            "deltaOpen": 10,
            "deltaHigh": 34,
            "deltaClose": 25,
            "volume": 48
        });
        let c_eu = decode_trendbar("EURUSD", 5, &bar_eu).unwrap();
        assert_eq!(c_eu.timestamp, 29_000_000 * 60_000);
        assert!((c_eu.low - 1.10234).abs() < 1e-8);
        assert!((c_eu.open - 1.10244).abs() < 1e-8);
        assert!((c_eu.high - 1.10268).abs() < 1e-8);
        assert!((c_eu.close - 1.10259).abs() < 1e-8);
        assert!((c_eu.volume - 48.0).abs() < 1e-8);

        // 2. GBPJPY 3 digits + proto3 JSON bo qua deltaOpen=0 & volume=0
        let bar_gj = json!({
            "utcTimestampInMinutes": 29_000_001,
            "low": 19_512_300,
            "deltaHigh": 4500,
            "deltaClose": 2100
        });
        let c_gj = decode_trendbar("GBPJPY", 3, &bar_gj).unwrap();
        assert!((c_gj.low - 195.123).abs() < 1e-8);
        assert!((c_gj.open - 195.123).abs() < 1e-8);
        assert!((c_gj.high - 195.168).abs() < 1e-8);
        assert!((c_gj.close - 195.144).abs() < 1e-8);
        assert_eq!(c_gj.volume, 0.0);
    }

    #[test]
    fn test_plan_m1_fetch_chunks_bounds_under_7_day_spotware_cap() {
        let day_ms = 86_400_000_i64;
        let start = 1_700_000_000_000_i64;
        let end = start + 15 * day_ms;
        let chunks = plan_m1_fetch_chunks(start, end, MAX_M1_CHUNK_MS);
        assert_eq!(chunks.len(), 3); // 6D + 6D + 3D
        assert_eq!(chunks[0], (start, start + 6 * day_ms));
        assert_eq!(chunks[1], (start + 6 * day_ms, start + 12 * day_ms));
        assert_eq!(chunks[2], (start + 12 * day_ms, end));
        for (a, b) in chunks {
            assert!(b - a <= 7 * day_ms);
        }
    }

    #[test]
    fn test_build_forex_asset_spec_eurusd_and_gbpjpy_and_conversion_plan() {
        let meta_eu = CtraderSymbolMeta::from_json(
            &json!({
                "symbolId": 1,
                "symbolName": "EURUSD",
                "digits": 5,
                "pipPosition": 4,
                "lotSize": 10000000,
                "minVolume": 100000,
                "stepVolume": 100000,
                "maxVolume": 1000000000
            }),
            "EURUSD",
        )
        .unwrap();
        let spec_eu = build_forex_asset_spec("ctrader", 101, "EURUSD", &meta_eu, 1.0, Some(0.000035)).unwrap();
        assert_eq!(spec_eu.asset_key.connector_type, ConnectorType::CTraderOpenApi);
        assert_eq!(spec_eu.asset_key.market_type, MarketType::ForexCfd);
        assert!((spec_eu.contract_size - 100_000.0).abs() < 1e-8);
        assert!((spec_eu.tick_size - 0.00001).abs() < 1e-12);
        assert!((spec_eu.min_qty - 0.01).abs() < 1e-8);
        assert!((spec_eu.step_size - 0.01).abs() < 1e-8);
        assert!((spec_eu.quote_to_account_rate - 1.0).abs() < 1e-8);
        assert!(spec_eu.is_exchange_synced);

        let meta_gj = CtraderSymbolMeta::from_json(
            &json!({
                "symbolId": 7,
                "symbolName": "GBPJPY",
                "digits": 3,
                "pipPosition": 2,
                "lotSize": 10000000,
                "minVolume": 100000,
                "stepVolume": 100000,
                "maxVolume": 500000000
            }),
            "GBPJPY",
        )
        .unwrap();
        let spec_gj = build_forex_asset_spec("ctrader", 101, "GBPJPY", &meta_gj, 1.0 / 150.0, None).unwrap();
        assert!((spec_gj.tick_size - 0.001).abs() < 1e-12);
        assert_eq!(spec_gj.price_precision, 3);
        assert!((spec_gj.quote_to_account_rate - (1.0 / 150.0)).abs() < 1e-9);

        assert_eq!(resolve_quote_conversion_plan("EURUSD").unwrap(), QuoteConversionPlan::UsdQuote);
        assert_eq!(resolve_quote_conversion_plan("GBPUSD").unwrap(), QuoteConversionPlan::UsdQuote);
        assert_eq!(
            resolve_quote_conversion_plan("GBPJPY").unwrap(),
            QuoteConversionPlan::CrossViaPair { pair: "USDJPY".to_string(), invert: true }
        );
        assert_eq!(resolve_quote_conversion_plan("USDJPY").unwrap(), QuoteConversionPlan::BaseIsUsd);
    }

    #[test]
    fn test_rate_limit_wait_and_symbol_matching() {
        assert_eq!(compute_rate_limit_wait_ms(1000, None, 250), 0);
        assert_eq!(compute_rate_limit_wait_ms(1100, Some(1000), 250), 150);
        assert_eq!(compute_rate_limit_wait_ms(1300, Some(1000), 250), 0);

        let list = vec![
            json!({ "symbolId": 10, "symbolName": "EUR/USD" }),
            json!({ "symbolId": 11, "symbolName": "GBPUSD.raw" }),
            json!({ "symbolId": 12, "symbolName": "GBPJPY" }),
        ];
        assert_eq!(find_matching_symbol_id(&list, "EURUSD"), Some(10));
        assert_eq!(find_matching_symbol_id(&list, "GBPJPY"), Some(12));
        assert_eq!(find_matching_symbol_id(&list, "AUDUSD"), None);
    }
}

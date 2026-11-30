use binance_sdk::config::ConfigurationWebsocketStreams;
use binance_sdk::derivatives_trading_usds_futures::{
    DerivativesTradingUsdsFuturesWsStreams,
    websocket_streams::{
        KlineCandlestickStreamsIntervalEnum,
        KlineCandlestickStreamsParams,
        KlineCandlestickStreamsResponseK,
    },
};
use binance_sdk::models::WebsocketEvent;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use tracing::{debug, error, info, warn};
use crate::models::models::{sanitize_taker_buy_volume, Candle, CandleExtras};

/// Chuỗi số `Option<String>` -> `Option<f64>` hữu hạn (loại bỏ `NaN`/`Inf` và chuỗi lỗi).
#[inline]
fn parse_opt_finite_f64(opt_s: &Option<String>) -> Option<f64> {
    opt_s
        .as_ref()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

/// Chuỗi số `Option<String>` -> `Option<f64>` hữu hạn và không âm (`>= 0.0`).
#[inline]
fn parse_opt_non_neg_f64(opt_s: &Option<String>) -> Option<f64> {
    parse_opt_finite_f64(opt_s).filter(|&v| v >= 0.0)
}

/// Giải mã `Value` (chuỗi hoặc số JSON) thành `f64` hữu hạn.
#[inline]
fn parse_json_finite_f64(val: Option<&Value>) -> Option<f64> {
    let v = val?;
    let parsed = match v {
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

/// Giải mã payload WebSocket Kline Binance Futures sang `Candle` (DRY helper dùng chung với `WsManager`).
pub(crate) fn parse_ws_kline(symbol: &str, k: &KlineCandlestickStreamsResponseK) -> Candle {
    let c_val = parse_opt_finite_f64(&k.c).unwrap_or(0.0);
    let v_val = parse_opt_finite_f64(&k.v).unwrap_or(0.0);
    let quote_volume = parse_opt_non_neg_f64(&k.q);
    let taker_buy_volume = sanitize_taker_buy_volume(v_val, parse_opt_finite_f64(&k.v_uppercase));
    let trade_count = k.n.filter(|&n| n >= 0).map(|n| n as u64);

    Candle {
        symbol: symbol.to_string(),
        timestamp: k.t.unwrap_or(0),
        open: parse_opt_finite_f64(&k.o).unwrap_or(0.0),
        high: parse_opt_finite_f64(&k.h).unwrap_or(0.0),
        low: parse_opt_finite_f64(&k.l).unwrap_or(0.0),
        close: c_val,
        volume: v_val,
        extras: CandleExtras {
            quote_volume,
            taker_buy_volume,
            trade_count,
        },
    }
}

/// Giải mã Taker Buy Quote Asset Volume (`Q`) từ payload WebSocket Kline.
/// Trả về `None` nếu trường `Q` bị thiếu, không phải số hữu hạn, hoặc âm.
#[allow(dead_code)]
pub(crate) fn parse_ws_taker_buy_quote_vol(k: &KlineCandlestickStreamsResponseK) -> Option<f64> {
    parse_opt_non_neg_f64(&k.q_uppercase)
}

/// Tick Mark Price (`@markPrice@1s`) đã chuẩn hóa từ luồng WebSocket Binance Futures.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkPriceTick {
    pub symbol: String,
    pub mark_price: f64,
    pub index_price: Option<f64>,
    pub funding_rate: Option<f64>,
    pub timestamp_ms: i64,
}

/// Giải mã JSON thô từ luồng `@markPrice@1s` (`markPriceUpdate`), hỗ trợ cả dạng payload trực tiếp
/// và dạng combined stream wrapper `{"stream": "...", "data": {...}}`.
/// Trả về `None` nếu JSON lỗi, sai sự kiện, thiếu `symbol` hợp lệ, `mark_price <= 0.0` / `NaN` / `Inf`,
/// hoặc `timestamp_ms <= 0`.
pub fn parse_ws_mark_price_json(raw_json: &str) -> Option<MarkPriceTick> {
    let root: Value = serde_json::from_str(raw_json).ok()?;
    let payload = match root.get("data") {
        Some(inner) if inner.is_object() => inner,
        Some(_) => return None,
        None => &root,
    };
    if !payload.is_object() {
        return None;
    }

    // Nếu payload có trường "e" (event type), bắt buộc phải là "markPriceUpdate"
    if let Some(event_val) = payload.get("e") {
        if event_val.as_str() != Some("markPriceUpdate") {
            return None;
        }
    }

    let symbol = payload
        .get("s")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();

    let mark_price = parse_json_finite_f64(payload.get("p")).filter(|&p| p > 0.0)?;
    let timestamp_ms = payload
        .get("E")
        .and_then(|v| v.as_i64())
        .filter(|&ts| ts > 0)?;

    let index_price = parse_json_finite_f64(payload.get("i")).filter(|&p| p >= 0.0);
    // Funding rate có thể âm, bằng 0 hoặc dương; chỉ yêu cầu hữu hạn
    let funding_rate = parse_json_finite_f64(payload.get("r"));

    Some(MarkPriceTick {
        symbol,
        mark_price,
        index_price,
        funding_rate,
        timestamp_ms,
    })
}

/// Khởi chạy luồng dữ liệu nến 1m cho ETHUSDT
pub async fn start_kline_stream(symbol: String, data_tx: broadcast::Sender<(Candle, bool)>) {
    let symbol_trimmed = symbol.trim();
    if symbol_trimmed.is_empty() {
        error!("❌ Không thể mở Kline Stream: symbol rỗng");
        return;
    }
    let symbol_lower = symbol_trimmed.to_lowercase();
    let symbol_upper = symbol_trimmed.to_uppercase();

    // 1. Cấu hình & Client
    let ws_conf = match ConfigurationWebsocketStreams::builder().build() {
        Ok(conf) => conf,
        Err(e) => {
            error!("❌ Lỗi cấu hình WebSocket Streams cho {}: {:?}", symbol_upper, e);
            return;
        }
    };
    let client = DerivativesTradingUsdsFuturesWsStreams::production(ws_conf);

    // 2. Kết nối
    let connection = match client.connect().await {
        Ok(conn) => conn,
        Err(e) => {
            error!("❌ Lỗi kết nối WS Binance cho {}: {:?}", symbol_upper, e);
            return;
        }
    };

    info!("👀 Đã kết nối WebSocket. Đang đăng ký Kline 1m cho {}", symbol_upper);

    // Đăng ký theo dõi sự kiện vòng đời kết nối (Close / Error) để tránh treo vô hạn
    let (ws_event_tx, mut ws_event_rx) = mpsc::unbounded_channel::<WebsocketEvent>();
    let ws_sub = connection.subscribe_on_ws_events(move |event| {
        if matches!(
            event,
            WebsocketEvent::Close(_, _) | WebsocketEvent::Error(_) | WebsocketEvent::Open
        ) {
            let _ = ws_event_tx.send(event);
        }
    });

    // 3. Đăng ký stream Kline 1m
    let params = match KlineCandlestickStreamsParams::builder(
        symbol_lower,
        KlineCandlestickStreamsIntervalEnum::Interval1m,
    )
    .build()
    {
        Ok(p) => p,
        Err(e) => {
            error!("❌ Lỗi build tham số Kline Stream cho {}: {:?}", symbol_upper, e);
            connection.unsubscribe_from_ws_events(ws_sub);
            let _ = connection.disconnect().await;
            return;
        }
    };

    let stream = match connection.kline_candlestick_streams(params).await {
        Ok(s) => s,
        Err(e) => {
            error!("❌ Không thể mở Kline Stream cho {}: {:?}", symbol_upper, e);
            connection.unsubscribe_from_ws_events(ws_sub);
            let _ = connection.disconnect().await;
            return;
        }
    };

    // 4. Xử lý tin nhắn (Bóc tách Option đa tầng)
    stream.on_message(move |message| {
        // Bóc lớp 1: Symbol và Kline Data chính
        if let (Some(symbol_str), Some(k)) = (message.s.as_ref(), message.k.as_ref()) {
            // Bóc lớp 2: Chỉ xử lý nếu trường x (is_final) tồn tại và là true
            if k.x == Some(true) {
                let candle = parse_ws_kline(symbol_str, k);

                debug!("📊 Nến mới đóng: {:?}", candle);

                // Gửi dữ liệu nến vào Hệ thần kinh (EventBus)
                if let Err(e) = data_tx.send((candle, false)) {
                    error!("❌ Lỗi gửi nến vào Bus: {}", e);
                }
            }
        }
    });

    // 5. Duy trì task và phản ứng tức thời khi WS đóng hoặc gặp lỗi nghiêm trọng
    info!("🚀 Market Data Stream ({}) đang chạy...", symbol_upper);
    let mut health_tick = tokio::time::interval(tokio::time::Duration::from_secs(30));
    health_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Bỏ qua tick tức thì đầu tiên ngay sau khi kết nối
    health_tick.tick().await;

    loop {
        tokio::select! {
            maybe_ev = ws_event_rx.recv() => {
                match maybe_ev {
                    Some(WebsocketEvent::Close(code, reason)) => {
                        warn!("🔌 WS Binance đóng kết nối ({}): code={}, reason='{}'", symbol_upper, code, reason);
                        if !connection.is_connected().await {
                            error!("❌ WS Binance mất kết nối sau close frame ({}), thoát stream.", symbol_upper);
                            break;
                        }
                    }
                    Some(WebsocketEvent::Error(err)) => {
                        error!("❌ Lỗi WS Binance ({}): {}", symbol_upper, err);
                        if err.contains("[CRITICAL]") || !connection.is_connected().await {
                            error!("❌ WS Binance lỗi nghiêm trọng / mất kết nối ({}), thoát stream.", symbol_upper);
                            break;
                        }
                    }
                    Some(WebsocketEvent::Open) => {
                        info!("🔗 WS Binance đã kết nối/tái kết nối ({})", symbol_upper);
                    }
                    Some(_) => {}
                    None => {
                        warn!("🔌 Kênh sự kiện WS đã đóng ({}), thoát stream.", symbol_upper);
                        break;
                    }
                }
            }
            _ = health_tick.tick() => {
                if !connection.is_connected().await {
                    warn!("⚠️ WS Binance không còn trạng thái kết nối ({}), thoát stream.", symbol_upper);
                    break;
                }
            }
        }
    }

    connection.unsubscribe_from_ws_events(ws_sub);
    stream.unsubscribe().await;
    if let Err(e) = connection.disconnect().await {
        warn!("⚠️ Lỗi khi dọn dẹp kết nối WS ({}): {:?}", symbol_upper, e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ws_kline_with_full_and_missing_extras() {
        let k_full = KlineCandlestickStreamsResponseK {
            t: Some(1700000000000),
            o: Some("50000.0".to_string()),
            h: Some("50100.0".to_string()),
            l: Some("49900.0".to_string()),
            c: Some("50050.0".to_string()),
            v: Some("10.0".to_string()),
            n: Some(345),
            q: Some("500500.0".to_string()),
            v_uppercase: Some("6.5".to_string()),
            x: Some(true),
            ..Default::default()
        };

        let c_full = parse_ws_kline("BTCUSDT", &k_full);
        assert_eq!(c_full.symbol, "BTCUSDT");
        assert_eq!(c_full.timestamp, 1700000000000);
        assert_eq!(c_full.extras.quote_volume, Some(500500.0));
        assert_eq!(c_full.extras.taker_buy_volume, Some(6.5));
        assert_eq!(c_full.extras.trade_count, Some(345));

        // Thiếu n và V -> None, đồng thời kẹp nếu V > v không xảy ra; test thiếu giữ None
        let k_minimal = KlineCandlestickStreamsResponseK {
            t: Some(1700000060000),
            o: Some("100.0".to_string()),
            h: Some("105.0".to_string()),
            l: Some("95.0".to_string()),
            c: Some("102.0".to_string()),
            v: Some("5.0".to_string()),
            q: None,
            n: None,
            v_uppercase: None,
            x: Some(true),
            ..Default::default()
        };
        let c_min = parse_ws_kline("ETHUSDT", &k_minimal);
        assert_eq!(c_min.extras.quote_volume, None);
        assert_eq!(c_min.extras.taker_buy_volume, None);
        assert_eq!(c_min.extras.trade_count, None);
        assert_eq!(c_min.effective_quote_volume(), 510.0);
    }

    #[test]
    fn test_parse_ws_taker_buy_quote_vol() {
        let k_valid = KlineCandlestickStreamsResponseK {
            q_uppercase: Some("325325.5".to_string()),
            ..Default::default()
        };
        assert_eq!(parse_ws_taker_buy_quote_vol(&k_valid), Some(325325.5));

        let k_zero = KlineCandlestickStreamsResponseK {
            q_uppercase: Some("0.0".to_string()),
            ..Default::default()
        };
        assert_eq!(parse_ws_taker_buy_quote_vol(&k_zero), Some(0.0));

        for invalid in [None, Some("-1.0"), Some("NaN"), Some("inf"), Some("abc")] {
            let k_bad = KlineCandlestickStreamsResponseK {
                q_uppercase: invalid.map(str::to_string),
                ..Default::default()
            };
            assert_eq!(parse_ws_taker_buy_quote_vol(&k_bad), None);
        }
    }

    #[test]
    fn test_parse_ws_mark_price_json_direct_payload() {
        let raw = r#"{
            "e": "markPriceUpdate",
            "E": 1700000000000,
            "s": "BTCUSDT",
            "p": "50123.45",
            "i": "50100.10",
            "P": "50110.00",
            "r": "-0.000125",
            "T": 1700006400000
        }"#;
        let tick = parse_ws_mark_price_json(raw).expect("valid direct markPriceUpdate");
        assert_eq!(
            tick,
            MarkPriceTick {
                symbol: "BTCUSDT".to_string(),
                mark_price: 50123.45,
                index_price: Some(50100.10),
                funding_rate: Some(-0.000125),
                timestamp_ms: 1700000000000,
            }
        );
    }

    #[test]
    fn test_parse_ws_mark_price_json_combined_stream_wrapper() {
        let raw = r#"{
            "stream": "ethusdt@markPrice@1s",
            "data": {
                "e": "markPriceUpdate",
                "E": 1700000005123,
                "s": "ETHUSDT",
                "p": "2850.75",
                "r": "0.0001"
            }
        }"#;
        let tick = parse_ws_mark_price_json(raw).expect("valid combined stream markPriceUpdate");
        assert_eq!(
            tick,
            MarkPriceTick {
                symbol: "ETHUSDT".to_string(),
                mark_price: 2850.75,
                index_price: None,
                funding_rate: Some(0.0001),
                timestamp_ms: 1700000005123,
            }
        );
    }

    #[test]
    fn test_parse_ws_mark_price_json_rejects_invalid_cases() {
        let invalid_payloads = [
            // Malformed JSON
            "{not_json",
            // Zero mark price
            r#"{"e":"markPriceUpdate","E":1700000000000,"s":"BTCUSDT","p":"0.0"}"#,
            // Negative mark price
            r#"{"e":"markPriceUpdate","E":1700000000000,"s":"BTCUSDT","p":"-10.5"}"#,
            // NaN / Inf mark price
            r#"{"e":"markPriceUpdate","E":1700000000000,"s":"BTCUSDT","p":"NaN"}"#,
            r#"{"e":"markPriceUpdate","E":1700000000000,"s":"BTCUSDT","p":"inf"}"#,
            // Non-numeric mark price
            r#"{"e":"markPriceUpdate","E":1700000000000,"s":"BTCUSDT","p":"invalid"}"#,
            // Empty or missing symbol
            r#"{"e":"markPriceUpdate","E":1700000000000,"s":"   ","p":"50000.0"}"#,
            r#"{"e":"markPriceUpdate","E":1700000000000,"p":"50000.0"}"#,
            // Missing / zero / negative timestamp
            r#"{"e":"markPriceUpdate","s":"BTCUSDT","p":"50000.0"}"#,
            r#"{"e":"markPriceUpdate","E":0,"s":"BTCUSDT","p":"50000.0"}"#,
            r#"{"e":"markPriceUpdate","E":-100,"s":"BTCUSDT","p":"50000.0"}"#,
            // Wrong event type
            r#"{"e":"kline","E":1700000000000,"s":"BTCUSDT","p":"50000.0"}"#,
            // Combined wrapper with non-object data (e.g. array)
            r#"{"stream":"!markPrice@arr@1s","data":[]}"#,
        ];

        for raw in invalid_payloads {
            assert_eq!(parse_ws_mark_price_json(raw), None, "expected None for: {}", raw);
        }
    }

    #[tokio::test]
    async fn test_start_kline_stream_empty_symbol_returns_without_panic() {
        let (tx, _rx) = broadcast::channel(4);
        start_kline_stream("   ".to_string(), tx).await;
    }
}

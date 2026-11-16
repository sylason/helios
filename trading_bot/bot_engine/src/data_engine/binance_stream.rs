use binance_sdk::config::ConfigurationWebsocketStreams;
use binance_sdk::derivatives_trading_usds_futures::{
    DerivativesTradingUsdsFuturesWsStreams,
    websocket_streams::{
        KlineCandlestickStreamsIntervalEnum,
        KlineCandlestickStreamsParams,
        KlineCandlestickStreamsResponseK,
    },
};
use tokio::sync::broadcast;
use tracing::{error, info, debug};
use crate::models::models::{sanitize_taker_buy_volume, Candle, CandleExtras};

/// Giải mã payload WebSocket Kline Binance Futures sang `Candle` (DRY helper dùng chung với `WsManager`).
pub(crate) fn parse_ws_kline(symbol: &str, k: &KlineCandlestickStreamsResponseK) -> Candle {
    let parse_opt_f64 = |opt_s: &Option<String>| -> Option<f64> {
        opt_s
            .as_ref()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };

    let c_val = parse_opt_f64(&k.c).unwrap_or(0.0);
    let v_val = parse_opt_f64(&k.v).unwrap_or(0.0);
    let quote_volume = parse_opt_f64(&k.q).filter(|&v| v >= 0.0);
    let taker_buy_volume = sanitize_taker_buy_volume(v_val, parse_opt_f64(&k.v_uppercase));
    let trade_count = k.n.filter(|&n| n >= 0).map(|n| n as u64);

    Candle {
        symbol: symbol.to_string(),
        timestamp: k.t.unwrap_or(0),
        open: parse_opt_f64(&k.o).unwrap_or(0.0),
        high: parse_opt_f64(&k.h).unwrap_or(0.0),
        low: parse_opt_f64(&k.l).unwrap_or(0.0),
        close: c_val,
        volume: v_val,
        extras: CandleExtras {
            quote_volume,
            taker_buy_volume,
            trade_count,
        },
    }
}

/// Khởi chạy luồng dữ liệu nến 1m cho ETHUSDT
pub async fn start_kline_stream(symbol: String, data_tx: broadcast::Sender<(Candle, bool)>) {
    let symbol_lower = symbol.to_lowercase();
    
    // 1. Cấu hình & Client
    let ws_conf = ConfigurationWebsocketStreams::builder().build().expect("Cấu hình WS lỗi");
    let client = DerivativesTradingUsdsFuturesWsStreams::production(ws_conf);

    // 2. Kết nối
    let connection = match client.connect().await {
        Ok(conn) => conn,
        Err(e) => {
            error!("❌ Lỗi kết nối WS Binance: {:?}", e);
            return;
        }
    };

    info!("👀 Đã kết nối WebSocket. Đang đăng ký Kline 1m cho {}", symbol.to_uppercase());

    // 3. Đăng ký stream Kline 1m
    let params = KlineCandlestickStreamsParams::builder(symbol_lower, KlineCandlestickStreamsIntervalEnum::Interval1m).build().unwrap();
    let stream = connection.kline_candlestick_streams(params).await.expect("Không thể mở Kline Stream");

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

    // 5. Duy trì task (Lắng nghe ngầm)
    info!("🚀 Market Data Stream đang chạy...");
    loop {
        tokio::time::sleep(tokio::time::Duration::from_secs(3600)).await;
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
}

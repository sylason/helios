use std::sync::Arc;
use polars::prelude::*;
use ferro_trade::broker::Broker;
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::backtest::context::{InitContext, TickContext};
use ferro_trade::strategy::Strategy;
use ferro_trade::broker::actions::Action;
use ferro_trade::stats::{Stats, StatsInput, compute_stats};
use ferro_trade::data::Timeframe;
use smallvec::SmallVec;
use crate::models::models::Candle;
use tracing::{debug, error};

/// Danh sách các khung thời gian tiêu chuẩn cho chiến lược Helios V3 (Bao gồm cả nến vi mô 3m)
pub const HELIOS_REQUIRED_TIMEFRAMES: [Timeframe; 9] = [
    Timeframe::T3m,
    Timeframe::T5m,
    Timeframe::T10m, // 👈 Thêm
    Timeframe::T15m,
    Timeframe::T30m, // 👈 Thêm
    Timeframe::T1h,
    Timeframe::T2h,  // 👈 Thêm
    Timeframe::T3h,  // 👈 Thêm
    Timeframe::T4h,
];

pub struct HeliosBridge;

impl HeliosBridge {
    pub fn analyze(
        _symbol: &str,
        candles: &[Candle],
        strategy: &mut dyn Strategy,
    ) -> (Vec<Action>, Option<Stats>) {
        if candles.is_empty() {
            return (Vec::new(), None);
        }

        // 1. Chuyển đổi dữ liệu sang DataFrame
        let df = match Self::candles_to_df(candles) {
            Ok(df) => df,
            Err(e) => {
                error!("❌ HeliosBridge: Lỗi chuyển đổi DataFrame: {}", e);
                return (Vec::new(), None);
            }
        };

        // 2. Chuẩn bị môi trường tính toán (Giống ferro_trade::backtest::engine)
        let cache = Arc::new(ferro_trade::data::global_cache::GlobalCache::new(ferro_trade::data::global_cache::CacheConfig::default()));
        let raw_cache = match ferro_trade::data::RawDataCache::new(&df) {
            Ok(c) => c,
            Err(e) => {
                error!("❌ HeliosBridge: Lỗi tạo RawDataCache: {}", e);
                return (Vec::new(), None);
            }
        };

        // 2.5 TIỀN TÍNH TOÁN MTF (Resampling) theo danh sách Timeframe chuẩn từ ferro_trade
        let tf_list: Vec<String> = HELIOS_REQUIRED_TIMEFRAMES
            .iter()
            .map(|tf| tf.as_polars_rule().to_string())
            .collect();
        let _ = ferro_trade::utils::resample::precompute_timeframes(&tf_list, &df, &cache, &raw_cache.datetime);

        let data_view = ferro_trade::data::DataView::new(raw_cache);
        drop(df);
        
        // 3. Khởi tạo Broker (Simulated)
        let mut broker = Broker::new(
            data_view.clone(),
            10000.0, // Initial Cash (không quan trọng cho việc lấy signal)
            1.0,     // Leverage
            1.0,     // Margin rate
            Box::new(|_, _| 0.0), // Zero commission cho simulation
            0.0,     // Spread
            true,    // trade_on_close: Chuẩn hóa true khớp 1:1 với GA Optimizer & diagnostic_backtest
            false,   // hedging
            true,    // exclusive_orders
            None,    // max_position_size
        );

        // 4. Khởi tạo Strategy và Indicators
        let mut indicator_manager = IndicatorManager::new();
        let mut init_context = InitContext {
            raw_data: broker.data.raw_cache(),
            data_view: &broker.data,
            cache: &cache,
            indicator_manager: &mut indicator_manager,
        };

        strategy.init(&mut init_context);

        let warmup = indicator_manager.warmup_period;
        let full_len = broker.data.total_len();
        
        if full_len <= warmup {
            debug!("⚠️ HeliosBridge: Dữ liệu chưa đủ thời gian Warmup ({} < {}).", full_len, warmup);
            return (Vec::new(), None);
        }

        // 5. Chạy mô phỏng từng cây nến từ warmup đến nến mới nhất
        let mut last_actions = Vec::new();
        let mut actions_buffer: SmallVec<[Action; 4]> = SmallVec::new();

        for i in warmup..full_len {
            broker.data.set_len(i + 1);
            let _ = broker.next(i);

            let position_snapshot = broker.position();
            let current_equity = broker.equity();
            actions_buffer.clear();
            
            {
                let mut tick_context = TickContext {
                    i,
                    equity: current_equity,
                    data_view: &broker.data,
                    indicator_manager: &indicator_manager,
                    trades: &broker.trades,
                    last_closed_trade: broker.closed_trades.last(),
                    actions: &mut actions_buffer,
                    position: position_snapshot,
                };
                strategy.next(&mut tick_context);
            }
            
            if !actions_buffer.is_empty() {
                // Nếu đây là nến cuối cùng, ta bắt lấy các action này!
                if i == full_len - 1 {
                    last_actions = actions_buffer.to_vec();
                }
                broker.execute_actions(std::mem::take(&mut actions_buffer));
            }
        }

        // 6. Tính toán thống kê trên toàn bộ dữ liệu (Diagnostic)
        broker.close_position(1.0);
        let _ = broker.next(full_len - 1);

        let stats_opt = if !broker.closed_trades.is_empty() {
            let input = StatsInput {
                initial_cash: broker.initial_cash,
                equity_curve: &broker.equity_curve,
                timestamps: broker.data.datetimes_slice(),
                close_prices: broker.data.closes_slice(),
                warmup_period: warmup,
                risk_free_rate: 0.0,
            };
            Some(compute_stats(&input, &broker.closed_trades, None))
        } else {
            None
        };

        (last_actions, stats_opt)
    }

    /// Đánh giá tín hiệu ở nến HIỆN TẠI (i = full_len - 1) với Vị thế thật từ Binance WebSocket
    pub fn evaluate_live_tick(
        _symbol: &str,
        candles: &[Candle],
        slice_start: usize,
        live_position: Option<&crate::controller::asset_actor::LivePositionState>,
        strategy: &mut dyn Strategy,
        current_equity: f64,
        last_closed_trade: Option<&crate::execution::paper_trader::PaperTradeRecord>,
    ) -> Vec<Action> {
        if candles.is_empty() {
            return Vec::new();
        }

        let df = match Self::candles_to_df(candles) {
            Ok(df) => df,
            Err(e) => {
                error!("❌ HeliosBridge: Lỗi chuyển đổi DataFrame: {}", e);
                return Vec::new();
            }
        };

        let cache = Arc::new(ferro_trade::data::global_cache::GlobalCache::new(ferro_trade::data::global_cache::CacheConfig::default()));
        let raw_cache = match ferro_trade::data::RawDataCache::new(&df) {
            Ok(c) => c,
            Err(e) => {
                error!("❌ HeliosBridge: Lỗi tạo RawDataCache trong evaluate_live_tick: {}", e);
                return Vec::new();
            }
        };

        // [CRITICAL FIX MTF] Tiền tính toán MTF tươi mới 100% trên toàn bộ cửa sổ nến hiện tại (khớp 1:1 với diagnostic_backtest)
        let tf_list: Vec<String> = HELIOS_REQUIRED_TIMEFRAMES
            .iter()
            .map(|tf| tf.as_polars_rule().to_string())
            .collect();
        let _ = ferro_trade::utils::resample::precompute_timeframes(&tf_list, &df, &cache, &raw_cache.datetime);

        let data_view = ferro_trade::data::DataView::new(raw_cache);
        drop(df);

        let full_len = data_view.total_len();
        if full_len < 200 {
            return Vec::new();
        }

        let mut indicator_manager = IndicatorManager::new();
        let mut init_context = InitContext {
            raw_data: data_view.raw_cache(),
            data_view: &data_view,
            cache: &cache,
            indicator_manager: &mut indicator_manager,
        };

        strategy.init(&mut init_context);

        let warmup = indicator_manager.warmup_period;
        if full_len <= warmup {
            return Vec::new();
        }

        let last_idx = full_len - 1;

        // Tiêm vị thế thật từ Binance vào TickContext
        let mut live_trades = Vec::new();
        let mut live_position_snapshot = ferro_trade::broker::position::Position::default();

        if let Some(pos) = live_position {
            if pos.position_amt != 0.0 {
                // Tìm vị trí cây nến mở lệnh thực tế theo Timestamp (bất biến trước mọi thao tác cắt tỉa buffer)
                let mapped_entry_bar = if pos.entry_timestamp > 0 {
                    if !candles.is_empty() && pos.entry_timestamp < candles[0].timestamp {
                        debug!(
                            "🛡️ [BUFFER SLICED POSITION] Symbol: {} | Entry ts: {} is older than Buffer Start: {} | State Accumulator preserves True High Watermark: {:.2}!",
                            _symbol, pos.entry_timestamp, candles[0].timestamp, pos.highest_favorable_price
                        );
                    }
                    match candles.binary_search_by_key(&pos.entry_timestamp, |c| c.timestamp) {
                        Ok(idx) => idx,
                        Err(idx) => idx.saturating_sub(1),
                    }
                } else {
                    pos.live_entry_bar.saturating_sub(slice_start)
                };

                let entry_time_opt = if pos.entry_timestamp > 0 {
                    chrono::DateTime::from_timestamp_millis(pos.entry_timestamp).map(|dt| dt.naive_utc())
                } else {
                    None
                };

                let mut trade = ferro_trade::broker::trade::Trade::new(
                    1,
                    pos.position_amt,
                    pos.entry_price,
                    mapped_entry_bar.min(last_idx),
                    entry_time_opt,
                    pos.opening_playbook_tag.clone(),
                );
                trade.sl_price = pos.current_sl_price;
                trade.tp_price = pos.current_tp_price;
                if pos.initial_sl_price.is_some() || pos.current_tp_price.is_some() {
                    trade.policy = Some(ferro_trade::broker::policies::RiskPolicy::FixedPrice {
                        sl_price: pos.initial_sl_price,
                        tp_price: pos.current_tp_price,
                    });
                }
                trade.sl_order_id = if pos.current_sl_price.is_some() { Some(1) } else { None };
                trade.tp_order_id = if pos.current_tp_price.is_some() { Some(2) } else { None };
                // 🛡️ [TODO-AUDIT-NEW-12] Chuyển tiếp trạng thái đỉnh tích lũy O(1) vào simulated Trade
                trade.highest_favorable_price = if pos.highest_favorable_price > 0.0 {
                    pos.highest_favorable_price
                } else {
                    pos.entry_price
                };
                trade.peak_timestamp = if pos.peak_timestamp > 0 {
                    Some(pos.peak_timestamp)
                } else if pos.entry_timestamp > 0 {
                    Some(pos.entry_timestamp)
                } else {
                    None
                };
                live_trades.push(trade);

                live_position_snapshot = ferro_trade::broker::position::Position {
                    size: pos.position_amt,
                    pnl: 0.0,
                    pnl_pct: 0.0,
                    is_long: pos.position_amt > 0.0,
                    is_short: pos.position_amt < 0.0,
                };
            }
        }

        let mut actions_buffer: SmallVec<[Action; 4]> = SmallVec::new();

        // 🎯 UNIFIED CLOSED-TRADE PIPELINE: Chuyển tiếp lệnh vừa đóng vào Strategy qua TickContext
        let closed_trade_snapshot = last_closed_trade.map(|t| {
            let is_long = t.pos_type == crate::execution::paper_trader::PositionType::Long;
            let size = if is_long { 1.0 } else { -1.0 };
            let mut trade = ferro_trade::broker::trade::Trade::new(
                t.id,
                size,
                t.entry_price,
                0, // entry_bar tượng trưng
                None,
                t.opening_playbook_tag.clone(),
            );
            trade.exit_price = Some(t.exit_price);
            trade.exit_bar = Some(last_idx);
            // Gán commission sao cho trade.pl(None) khớp chuẩn xác net_pnl
            let gross_pnl = (t.exit_price - t.entry_price) * size;
            trade.commission = gross_pnl - t.net_pnl;
            trade
        });

        {
            let mut tick_context = TickContext {
                i: last_idx,
                equity: current_equity,
                data_view: &data_view,
                indicator_manager: &indicator_manager,
                trades: &live_trades,
                last_closed_trade: closed_trade_snapshot.as_ref(),
                actions: &mut actions_buffer,
                position: live_position_snapshot,
            };
            strategy.next(&mut tick_context);
        }

        actions_buffer.to_vec()
    }

    /// Chuyển đổi danh sách Candle (shared model) sang DataFrame (ferro_trade format)
    pub fn candles_to_df(candles: &[Candle]) -> PolarsResult<DataFrame> {
        let n = candles.len();
        let mut dt_vec = Vec::with_capacity(n);
        let mut open_vec = Vec::with_capacity(n);
        let mut high_vec = Vec::with_capacity(n);
        let mut low_vec = Vec::with_capacity(n);
        let mut close_vec = Vec::with_capacity(n);
        let mut vol_vec = Vec::with_capacity(n);
        let mut quote_vol_vec = Vec::with_capacity(n);
        let mut taker_buy_vol_vec = Vec::with_capacity(n);
        let mut trade_count_vec = Vec::with_capacity(n);

        for c in candles {
            dt_vec.push(c.timestamp * 1_000_000);
            open_vec.push(c.open);
            high_vec.push(c.high);
            low_vec.push(c.low);
            close_vec.push(c.close);
            vol_vec.push(c.volume);
            quote_vol_vec.push(c.effective_quote_volume());
            taker_buy_vol_vec.push(c.extras.taker_buy_volume.unwrap_or(f64::NAN));
            trade_count_vec.push(c.extras.trade_count.map(|cnt| cnt as f64).unwrap_or(f64::NAN));
        }

        let s_dt = Series::new("Datetime".into(), dt_vec)
            .cast(&DataType::Datetime(TimeUnit::Nanoseconds, None))?;
        let s_open = Series::new("Open".into(), open_vec);
        let s_high = Series::new("High".into(), high_vec);
        let s_low = Series::new("Low".into(), low_vec);
        let s_close = Series::new("Close".into(), close_vec);
        let s_vol = Series::new("Volume".into(), vol_vec);
        let s_quote_vol = Series::new("QuoteVolume".into(), quote_vol_vec);
        let s_taker_buy_vol = Series::new("TakerBuyVolume".into(), taker_buy_vol_vec);
        let s_trade_count = Series::new("TradeCount".into(), trade_count_vec);

        DataFrame::new(vec![
            Column::from(s_dt),
            Column::from(s_open),
            Column::from(s_high),
            Column::from(s_low),
            Column::from(s_close),
            Column::from(s_vol),
            Column::from(s_quote_vol),
            Column::from(s_taker_buy_vol),
            Column::from(s_trade_count),
        ])
    }

    /// [DIAGNOSTIC] Chạy lại toàn bộ pipeline Backtest giống hệt như optimizer/v2_run_helios
    /// Sử dụng bộ DNA đã tối ưu và `BacktestBuilder` của `ferro_trade` để đảm bảo kết quả 1:1.
    pub fn diagnostic_backtest(
        candles: &[Candle],
        dna: &[f64],
    ) -> Result<ferro_trade::backtest::engine::BacktestResult, String> {
        Self::diagnostic_backtest_with_eval_and_config(candles, dna, None, &crate::models::config::EngineConfig::default())
    }

    /// [DIAGNOSTIC] Chạy lại pipeline Backtest với vị trí bắt đầu đánh giá eval_start_bar để cô lập 100% cửa sổ OOS
    pub fn diagnostic_backtest_with_eval(
        candles: &[Candle],
        dna: &[f64],
        eval_start_bar: Option<usize>,
    ) -> Result<ferro_trade::backtest::engine::BacktestResult, String> {
        Self::diagnostic_backtest_with_eval_and_config(candles, dna, eval_start_bar, &crate::models::config::EngineConfig::default())
    }

    /// [DIAGNOSTIC] Chạy lại toàn bộ pipeline Backtest với cấu hình EngineConfig động
    pub fn diagnostic_backtest_with_config(
        candles: &[Candle],
        dna: &[f64],
        config: &crate::models::config::EngineConfig,
    ) -> Result<ferro_trade::backtest::engine::BacktestResult, String> {
        Self::diagnostic_backtest_with_eval_and_config(candles, dna, None, config)
    }

    /// [DIAGNOSTIC] Chạy lại toàn bộ pipeline Backtest với eval_start_bar và EngineConfig động
    pub fn diagnostic_backtest_with_eval_and_config(
        candles: &[Candle],
        dna: &[f64],
        eval_start_bar: Option<usize>,
        config: &crate::models::config::EngineConfig,
    ) -> Result<ferro_trade::backtest::engine::BacktestResult, String> {
        Self::diagnostic_backtest_with_context(candles, dna, eval_start_bar, config, None)
    }

    /// [DIAGNOSTIC] Chạy lại toàn bộ pipeline Backtest kèm `RuntimeMarketContext` đồng bộ 1:1 với GA & Live/Paper
    pub fn diagnostic_backtest_with_context(
        candles: &[Candle],
        dna: &[f64],
        eval_start_bar: Option<usize>,
        config: &crate::models::config::EngineConfig,
        market_ctx: Option<ferro_trade::strategy::RuntimeMarketContext>,
    ) -> Result<ferro_trade::backtest::engine::BacktestResult, String> {
        if candles.is_empty() {
            return Err("Empty candles".into());
        }

        // Khóa Mutex đồng bộ hóa để tránh đụng độ IO lock file ferro_backlog.db khi nhiều luồng cùng gọi
        static DIAGNOSTIC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = DIAGNOSTIC_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        // 1. Chuyển đổi DataFrame
        let df = Self::candles_to_df(candles).map_err(|e| e.to_string())?;

        // 2. Khởi tạo Backtest giống hệt prospector_runner
        let available_tfs: Vec<String> = HELIOS_REQUIRED_TIMEFRAMES
            .iter()
            .map(|tf| tf.as_polars_rule().to_string())
            .collect();
        let mut builder = ferro_trade::backtest::BacktestBuilder::new()
            .data(df)
            .timeframes(&available_tfs)
            .cash(config.initial_cash)
            .commission(config.commission_rate)
            .margin(config.margin_rate)
            .fractional_unit(config.fractional_unit)
            .trade_on_close(true)
            .exclusive_orders(true)
            .hedging(false)
            .finalize_trades(true)
            .calculate_metrics(&[
                ferro_trade::stats::StatItem::ReturnPct,
                ferro_trade::stats::StatItem::TotalTrades,
                ferro_trade::stats::StatItem::WinRatePct,
                ferro_trade::stats::StatItem::MaxDrawdownPct,
            ]);

        if let Some(start) = eval_start_bar {
            builder = builder.eval_start_bar(start);
        }
        if let Some(ctx) = market_ctx {
            builder = builder.market_context(ctx);
        }

        let backtest = builder.build().map_err(|e| e.to_string())?;

        // 3. Tiền tính toán MTF bằng Prospector
        let mut prospector_config = ferro_trade::optimizer::prospector::ProspectorConfig::default();
        prospector_config.available_timeframes = available_tfs;
        let prospector = ferro_trade::optimizer::prospector::Prospector::new(prospector_config)
            .map_err(|e| e.to_string())?;
        
        prospector.precompute_mtf_data(&backtest);

        // 4. Run với DNA
        let result = backtest.run_with_dna::<helios::strategy::HeliosStrategyV3>(dna)
            .map_err(|e| e.to_string())?;

        Ok(result)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::models::CandleExtras;

    #[test]
    fn test_helios_bridge_quote_volume_dataframe_mapping() {
        let candles = vec![
            Candle {
                symbol: "BTCUSDT".to_string(),
                timestamp: 1600000000,
                open: 50000.0,
                high: 50100.0,
                low: 49900.0,
                close: 50050.0,
                volume: 2.5,
                extras: CandleExtras {
                    quote_volume: Some(125125.0), // 1:1 quote volume from Binance
                    taker_buy_volume: Some(1.75),
                    trade_count: Some(88),
                },
            },
            Candle {
                symbol: "BTCUSDT".to_string(),
                timestamp: 1600000060,
                open: 50050.0,
                high: 50200.0,
                low: 50000.0,
                close: 50100.0,
                volume: 1.0,
                extras: CandleExtras::default(), // Historical/legacy candle without extras -> QuoteVolume fallback, TBV/TradeCount -> NaN
            },
        ];

        let df = HeliosBridge::candles_to_df(&candles).expect("Conversion to DataFrame failed");
        assert_eq!(df.height(), 2);
        assert_eq!(df.width(), 9);

        // Check columns
        let quote_vol_col = df.column("QuoteVolume").expect("QuoteVolume column must exist");
        let qv_ca = quote_vol_col.f64().expect("QuoteVolume must be f64");
        assert_eq!(qv_ca.get(0).unwrap(), 125125.0);
        assert_eq!(qv_ca.get(1).unwrap(), 50100.0 * 1.0); // Fallback to close * volume

        let tbv_col = df.column("TakerBuyVolume").expect("TakerBuyVolume column must exist");
        let tbv_ca = tbv_col.f64().expect("TakerBuyVolume must be f64");
        assert_eq!(tbv_ca.get(0).unwrap(), 1.75);
        assert!(tbv_ca.get(1).unwrap().is_nan());

        let tc_col = df.column("TradeCount").expect("TradeCount column must exist");
        let tc_ca = tc_col.f64().expect("TradeCount must be f64");
        assert_eq!(tc_ca.get(0).unwrap(), 88.0);
        assert!(tc_ca.get(1).unwrap().is_nan());

        // Check RawDataCache integration
        let raw_cache = ferro_trade::data::RawDataCache::new(&df).expect("RawDataCache::new failed");
        assert!(raw_cache.custom_columns.contains_key("QuoteVolume"));
        assert!(raw_cache.custom_columns.contains_key("TakerBuyVolume"));
        assert!(raw_cache.custom_columns.contains_key("TradeCount"));
        let custom_qv = raw_cache.custom_columns.get("QuoteVolume").unwrap();
        assert_eq!(custom_qv[0], 125125.0);
        assert_eq!(custom_qv[1], 50100.0);
        let custom_tbv = raw_cache.custom_columns.get("TakerBuyVolume").unwrap();
        assert_eq!(custom_tbv[0], 1.75);
        assert!(custom_tbv[1].is_nan());
        let custom_tc = raw_cache.custom_columns.get("TradeCount").unwrap();
        assert_eq!(custom_tc[0], 88.0);
        assert!(custom_tc[1].is_nan());

        // Check DataView integration
        let data_view = ferro_trade::data::DataView::new(raw_cache);
        data_view.set_len(2);
        let slice = data_view.get_column_slice("QuoteVolume").expect("get_column_slice failed");
        assert_eq!(slice.len(), 2);
        assert_eq!(slice[0], 125125.0);
        assert_eq!(slice[1], 50100.0);
        let tbv_slice = data_view.get_column_slice("TakerBuyVolume").expect("get_column_slice TBV failed");
        assert_eq!(tbv_slice[0], 1.75);
        assert!(tbv_slice[1].is_nan());
    }

    #[test]
    fn test_candle_quote_volume_parsing_rest_and_ws() {
        // 1. Test deserialization of Candle with CandleExtras
        let json_with_extras = r#"{"symbol":"BTCUSDT","timestamp":1000,"open":100.0,"high":105.0,"low":95.0,"close":102.0,"volume":10.0,"extras":{"quote_volume":1020.0,"taker_buy_volume":6.0,"trade_count":55}}"#;
        let c1: Candle = serde_json::from_str(json_with_extras).unwrap();
        assert_eq!(c1.extras.quote_volume, Some(1020.0));
        assert_eq!(c1.extras.taker_buy_volume, Some(6.0));
        assert_eq!(c1.extras.trade_count, Some(55));
        assert_eq!(c1.effective_quote_volume(), 1020.0);

        // 2. Test backward compatibility: deserialization without extras defaults to None fields
        let json_without_extras = r#"{"symbol":"BTCUSDT","timestamp":1000,"open":100.0,"high":105.0,"low":95.0,"close":102.0,"volume":10.0}"#;
        let c2: Candle = serde_json::from_str(json_without_extras).unwrap();
        assert_eq!(c2.extras.quote_volume, None);
        assert_eq!(c2.effective_quote_volume(), 1020.0); // Fallback to 102.0 * 10.0

        // 3. Test Binance WS Kline event JSON extraction
        let ws_kline_json = r#"{
            "e": "kline",
            "E": 1638747660000,
            "s": "ETHUSDT",
            "k": {
                "t": 1638747600000,
                "T": 1638747659999,
                "s": "ETHUSDT",
                "i": "1m",
                "o": "4000.0",
                "c": "4010.0",
                "h": "4020.0",
                "l": "3990.0",
                "v": "25.0",
                "q": "100250.75",
                "x": true
            }
        }"#;
        let v: serde_json::Value = serde_json::from_str(ws_kline_json).unwrap();
        let k = &v["k"];
        let parse_f64 = |val: &serde_json::Value| -> f64 {
            val.as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0)
        };
        let qv = parse_f64(&k["q"]);
        assert_eq!(qv, 100250.75);

        // 4. Test Binance REST array parsing
        let rest_kline_json = r#"[
            1499040000000,
            "50000.00",
            "50200.00",
            "49800.00",
            "50150.00",
            "12.345",
            1499040059999,
            "618850.50",
            100,
            "6.0",
            "300900.0",
            "0"
        ]"#;
        let arr: Vec<serde_json::Value> = serde_json::from_str(rest_kline_json).unwrap();
        let rest_qv = arr[7].as_str().and_then(|s| s.parse::<f64>().ok()).unwrap();
        assert_eq!(rest_qv, 618850.50);
    }
}

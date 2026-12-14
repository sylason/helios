use std::sync::Arc;
use ferro_trade::broker::Broker;
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::backtest::context::{InitContext, TickContext};
use ferro_trade::strategy::Strategy;
use ferro_trade::broker::actions::Action;
use ferro_trade::stats::{Stats, StatsInput, compute_stats};
use smallvec::SmallVec;
use crate::execution::engine::ExecutionEngine;
use crate::models::models::Candle;
use tracing::{debug, warn};

/// Kết quả đánh giá Fast Chunked OOS trên một cửa sổ `[Warmup + Chunk OOS]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OosChunkReport {
    pub bars_evaluated: usize,
    pub actions_executed: usize,
    pub aborted_infeasible: bool,
}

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

        // 1. Chuyển đổi trực tiếp &[Candle] sang RawDataCache thuần Rust (Zero-Polars, Zero-Copy trung gian)
        // GlobalCache sẽ tự động Lazy On-Demand (OnceLock) resample đúng các khung MTF chiến lược thực sự dùng.
        let cache = Arc::new(ferro_trade::data::global_cache::GlobalCache::new(ferro_trade::data::global_cache::CacheConfig::default()));
        let raw_cache = Self::candles_to_raw_cache(candles);
        let data_view = ferro_trade::data::DataView::new(raw_cache);
        
        // 2. Khởi tạo Broker (Simulated)
        let mut broker = Broker::new(
            data_view.clone(),
            10000.0, // Initial Cash (không quan trọng cho việc lấy signal)
            1.0,     // Leverage
            1.0,     // Margin rate
            0.0,     // Zero commission cho simulation
            0.0,     // Spread
            true,    // trade_on_close: Chuẩn hóa true khớp 1:1 với GA Optimizer & diagnostic_backtest
            false,   // hedging
            true,    // exclusive_orders
            None,    // max_position_size
        );

        // 3. Khởi tạo Strategy và Indicators
        let mut indicator_manager = IndicatorManager::new();
        let mut init_context = InitContext {
            raw_data: broker.data.raw_cache(),
            data_view: &broker.data,
            cache: &cache,
            indicator_manager: &mut indicator_manager,
        };

        strategy.init(&mut init_context);

        if indicator_manager.has_infeasible_indicator {
            warn!(
                "⚠️ [P1-9] HeliosBridge::analyze({}): Phát hiện chỉ báo Infeasible ({:?}) -> Hủy đánh giá an toàn.",
                _symbol, indicator_manager.first_infeasible_name
            );
            return (Vec::new(), None);
        }

        let warmup = indicator_manager.warmup_period;
        let full_len = broker.data.total_len();
        
        if full_len <= warmup {
            debug!("⚠️ HeliosBridge: Dữ liệu chưa đủ thời gian Warmup ({} < {}).", full_len, warmup);
            return (Vec::new(), None);
        }

        // 4. Chạy mô phỏng từng cây nến từ warmup đến nến mới nhất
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
                broker.execute_actions(&mut actions_buffer);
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

        // Chuyển thẳng &[Candle] -> RawDataCache (Zero-Polars); InitContext tự động Lazy OnceLock resample đúng các khung MTF Helios dùng.
        let cache = Arc::new(ferro_trade::data::global_cache::GlobalCache::new(ferro_trade::data::global_cache::CacheConfig::default()));
        let raw_cache = Self::candles_to_raw_cache(candles);
        let data_view = ferro_trade::data::DataView::new(raw_cache);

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

        // 🛡️ [P1-9] Chặn đứng đánh giá Live tick nếu có chỉ báo 100% NaN / Infeasible
        if indicator_manager.has_infeasible_indicator {
            warn!(
                "⚠️ [P1-9] HeliosBridge::evaluate_live_tick({}): Phát hiện chỉ báo Infeasible ({:?}) -> Trả về rỗng để bảo vệ an toàn!",
                _symbol, indicator_manager.first_infeasible_name
            );
            return Vec::new();
        }

        let warmup = indicator_manager.warmup_period;
        if full_len <= warmup {
            return Vec::new();
        }

        let last_idx = full_len - 1;
        let (live_trades, live_position_snapshot, closed_trade_snapshot) =
            Self::build_tick_snapshots(
                _symbol,
                candles,
                slice_start,
                last_idx,
                live_position,
                last_closed_trade,
            );

        let mut actions_buffer: SmallVec<[Action; 4]> = SmallVec::new();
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

    /// Chuyển đổi trạng thái vị thế và lệnh vừa đóng từ Engine thành snapshot cho `TickContext`.
    /// Dùng chung giữa `evaluate_live_tick` và `evaluate_oos_chunk` để bảo đảm parity 1:1.
    fn build_tick_snapshots(
        symbol: &str,
        candles_up_to_bar: &[Candle],
        slice_start: usize,
        current_idx: usize,
        live_position: Option<&crate::controller::asset_actor::LivePositionState>,
        last_closed_trade: Option<&crate::execution::paper_trader::PaperTradeRecord>,
    ) -> (
        Vec<ferro_trade::broker::trade::Trade>,
        ferro_trade::broker::position::Position,
        Option<ferro_trade::broker::trade::Trade>,
    ) {
        let mut live_trades = Vec::new();
        let mut live_position_snapshot = ferro_trade::broker::position::Position::default();

        if let Some(pos) = live_position {
            if pos.position_amt != 0.0 {
                // Tìm vị trí cây nến mở lệnh thực tế theo Timestamp (bất biến trước mọi thao tác cắt tỉa buffer)
                let mapped_entry_bar = if pos.entry_timestamp > 0 {
                    if !candles_up_to_bar.is_empty() && pos.entry_timestamp < candles_up_to_bar[0].timestamp {
                        debug!(
                            "🛡️ [BUFFER SLICED POSITION] Symbol: {} | Entry ts: {} is older than Buffer Start: {} | State Accumulator preserves True High Watermark: {}!",
                            symbol,
                            pos.entry_timestamp,
                            candles_up_to_bar[0].timestamp,
                            helios::telemetry::format_adaptive_price(pos.highest_favorable_price)
                        );
                    }
                    match candles_up_to_bar.binary_search_by_key(&pos.entry_timestamp, |c| c.timestamp) {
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
                    mapped_entry_bar.min(current_idx),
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
            trade.exit_bar = Some(current_idx);
            // Gán commission sao cho trade.pl(None) khớp chuẩn xác net_pnl
            let gross_pnl = (t.exit_price - t.entry_price) * size;
            trade.commission = gross_pnl - t.net_pnl;
            trade
        });

        (live_trades, live_position_snapshot, closed_trade_snapshot)
    }

    /// Đánh giá Fast Chunked OOS trên một đoạn `[Warmup + Chunk OOS]`:
    /// - Khởi tạo `GlobalCache`, `RawDataCache`, `DataView`, `IndicatorManager` và gọi `strategy.init()` 1 lần duy nhất.
    /// - Khớp 1:1 theo từng nến với `AssetActor` + `evaluate_live_tick` + `PaperExecutionEngine` (0% look-ahead).
    pub async fn evaluate_oos_chunk(
        symbol: &str,
        window_candles: &[Candle],
        oos_start_idx: usize,
        strategy: &mut dyn Strategy,
        paper_engine: &mut crate::execution::paper_engine::PaperExecutionEngine,
    ) -> Result<OosChunkReport, String> {
        Self::evaluate_oos_chunk_with_policy(
            symbol,
            window_candles,
            oos_start_idx,
            strategy,
            paper_engine,
            false,
        )
        .await
    }

    /// Đánh giá Fast Chunked OOS kèm tùy chọn `block_new_entries` (chặn Buy/Sell khi `FLAT DEFENSE` nhưng vẫn cập nhật `DefenseLedger`).
    pub async fn evaluate_oos_chunk_with_policy(
        symbol: &str,
        window_candles: &[Candle],
        oos_start_idx: usize,
        strategy: &mut dyn Strategy,
        paper_engine: &mut crate::execution::paper_engine::PaperExecutionEngine,
        block_new_entries: bool,
    ) -> Result<OosChunkReport, String> {
        Self::evaluate_oos_chunk_with_policy_until_flat(
            symbol,
            window_candles,
            oos_start_idx,
            strategy,
            paper_engine,
            block_new_entries,
            false,
        )
        .await
    }

    /// Đánh giá Fast Chunked OOS kèm tùy chọn `stop_on_flat_transition`:
    /// Khi đang có `pending_dna` chờ vị thế đóng, dừng ngay ở nến vị thế chuyển `open -> flat`
    /// để caller áp dụng DNA mới ngay từ nến kế tiếp (đạt parity 1:1 với `AssetActor`).
    pub async fn evaluate_oos_chunk_with_policy_until_flat(
        symbol: &str,
        window_candles: &[Candle],
        oos_start_idx: usize,
        strategy: &mut dyn Strategy,
        paper_engine: &mut crate::execution::paper_engine::PaperExecutionEngine,
        block_new_entries: bool,
        stop_on_flat_transition: bool,
    ) -> Result<OosChunkReport, String> {
        if window_candles.is_empty() {
            return Err("evaluate_oos_chunk: window_candles is empty".into());
        }
        if oos_start_idx >= window_candles.len() {
            return Err(format!(
                "evaluate_oos_chunk: oos_start_idx ({}) >= window_candles.len() ({})",
                oos_start_idx,
                window_candles.len()
            ));
        }

        let cache = Arc::new(ferro_trade::data::global_cache::GlobalCache::new(
            ferro_trade::data::global_cache::CacheConfig::default(),
        ));
        let raw_cache = Self::candles_to_raw_cache(window_candles);
        let data_view = ferro_trade::data::DataView::new(raw_cache);
        let full_len = data_view.total_len();

        let mut indicator_manager = IndicatorManager::new();
        {
            let mut init_context = InitContext {
                raw_data: data_view.raw_cache(),
                data_view: &data_view,
                cache: &cache,
                indicator_manager: &mut indicator_manager,
            };
            strategy.init(&mut init_context);
        }

        if indicator_manager.has_infeasible_indicator {
            warn!(
                "⚠️ [P1-9] HeliosBridge::evaluate_oos_chunk({}): Phát hiện chỉ báo Infeasible ({:?}) -> Hủy đánh giá an toàn!",
                symbol, indicator_manager.first_infeasible_name
            );
            return Ok(OosChunkReport {
                aborted_infeasible: true,
                ..Default::default()
            });
        }

        let warmup = indicator_manager.warmup_period;
        if full_len <= warmup {
            debug!(
                "⚠️ HeliosBridge::evaluate_oos_chunk({}): Dữ liệu chưa đủ thời gian Warmup ({} <= {}).",
                symbol, full_len, warmup
            );
            return Ok(OosChunkReport::default());
        }

        let eval_start = oos_start_idx.max(warmup);
        if eval_start >= full_len {
            return Ok(OosChunkReport::default());
        }

        let mut report = OosChunkReport::default();
        let mut actions_buffer: SmallVec<[Action; 4]> = SmallVec::new();

        for i in eval_start..full_len {
            data_view.set_len(i + 1);
            let had_open_pos_at_start = paper_engine.get_position().is_some();

            paper_engine
                .on_candle_ctx(&window_candles[i], i)
                .await
                .map_err(|e| e.to_string())?;

            let current_equity = paper_engine.get_equity();
            let live_position = paper_engine.get_position();
            let last_closed_trade = paper_engine.paper_trader.take_last_closed_trade();

            let (live_trades, live_position_snapshot, closed_trade_snapshot) =
                Self::build_tick_snapshots(
                    symbol,
                    &window_candles[..=i],
                    0,
                    i,
                    live_position.as_ref(),
                    last_closed_trade.as_ref(),
                );

            actions_buffer.clear();
            {
                let mut tick_context = TickContext {
                    i,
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

            let closed_on_candle_with_pending = stop_on_flat_transition
                && had_open_pos_at_start
                && paper_engine.get_position().is_none();
            let mut suppressed_by_policy = false;
            let mut suppressed_by_execution = false;
            for action in &actions_buffer {
                if (block_new_entries || closed_on_candle_with_pending)
                    && matches!(
                        action,
                        ferro_trade::broker::actions::Action::Buy { .. }
                            | ferro_trade::broker::actions::Action::Sell { .. }
                    )
                {
                    suppressed_by_policy = true;
                    continue;
                }
                match paper_engine
                    .execute_action_ctx(
                        action,
                        window_candles[i].close,
                        window_candles[i].timestamp,
                        i,
                    )
                    .await
                {
                    Ok(crate::execution::engine::OrderExecutionOutcome::Executed) => {
                        report.actions_executed += 1;
                    }
                    Ok(crate::execution::engine::OrderExecutionOutcome::Vetoed { reason }) => {
                        suppressed_by_execution = true;
                        tracing::debug!(
                            "🛡️ [OOS VETO] Symbol: {} | Bar {} | Bỏ qua lệnh bị Veto và tiếp tục đánh giá OOS: {}",
                            symbol,
                            i,
                            reason
                        );
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
            if let Some(card) = strategy.take_decision_telemetry() {
                if !suppressed_by_policy && !suppressed_by_execution {
                    tracing::info!(target: "quant_telemetry", "\n{}", card);
                }
            }
            paper_engine
                .paper_trader
                .record_sl_snapshot(window_candles[i].timestamp);
            report.bars_evaluated += 1;

            if stop_on_flat_transition
                && had_open_pos_at_start
                && paper_engine.get_position().is_none()
            {
                break;
            }
        }

        Ok(report)
    }

    /// Chuyển trực tiếp &[Candle] sang RawDataCache thuần Rust (Zero-Polars, Zero-Copy trung gian).
    pub fn candles_to_raw_cache(candles: &[Candle]) -> ferro_trade::data::RawDataCache {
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

        ferro_trade::data::RawDataCache::from_vectors(
            dt_vec, open_vec, high_vec, low_vec, close_vec, vol_vec,
        )
        .with_custom_column("QuoteVolume", quote_vol_vec)
        .with_custom_column("TakerBuyVolume", taker_buy_vol_vec)
        .with_custom_column("TradeCount", trade_count_vec)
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
        Self::diagnostic_backtest_with_context_for::<helios::strategy::HeliosStrategyV3>(
            candles,
            dna,
            eval_start_bar,
            config,
            market_ctx,
        )
    }

    /// [DIAGNOSTIC] Phiên bản generic theo kiểu `S: Strategy` (dùng cho chế độ cô lập trong Walk-Forward & Probe).
    pub fn diagnostic_backtest_with_context_for<S: ferro_trade::strategy::Strategy>(
        candles: &[Candle],
        dna: &[f64],
        eval_start_bar: Option<usize>,
        config: &crate::models::config::EngineConfig,
        market_ctx: Option<ferro_trade::strategy::RuntimeMarketContext>,
    ) -> Result<ferro_trade::backtest::engine::BacktestResult, String> {
        if candles.is_empty() {
            return Err("Empty candles".into());
        }

        // 1. Chuyển đổi trực tiếp sang RawDataCache thuần Rust (Zero-Polars, không còn mở SQLite ferro_backlog.db)
        let raw_cache = Self::candles_to_raw_cache(candles);

        // 2. Khởi tạo Backtest giống hệt prospector_runner (GlobalCache tự động Lazy OnceLock resample MTF)
        let mut builder = ferro_trade::backtest::BacktestBuilder::new()
            .raw_data(raw_cache)
            .cash(config.initial_cash)
            .commission(config.commission_rate)
            .spread(if config.spread.is_finite() && config.spread > 0.0 { config.spread } else { 0.0 })
            .margin(config.margin_rate())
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

        // 3. Run với DNA trên đúng kiểu Strategy `S`
        let result = backtest.run_with_dna::<S>(dna)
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

        // Check RawDataCache direct mapping (Zero-Polars)
        let raw_cache = HeliosBridge::candles_to_raw_cache(&candles);
        assert_eq!(raw_cache.close.len(), 2);
        assert!(raw_cache.custom_columns.contains_key("QuoteVolume"));
        assert!(raw_cache.custom_columns.contains_key("TakerBuyVolume"));
        assert!(raw_cache.custom_columns.contains_key("TradeCount"));
        let custom_qv = raw_cache.custom_columns.get("QuoteVolume").unwrap();
        assert_eq!(custom_qv[0], 125125.0);
        assert_eq!(custom_qv[1], 50100.0 * 1.0); // Fallback to close * volume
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

    struct MockParityStrategy {
        warmup: usize,
        sma_1m: Arc<Vec<f64>>,
        sma_5m: Arc<Vec<f64>>,
        observations: Vec<(usize, f64, bool, Option<usize>, f64, f64)>,
        init_calls: usize,
        infeasible: bool,
        expect_bounded_slice: bool,
    }

    impl MockParityStrategy {
        fn new(warmup: usize, infeasible: bool, expect_bounded_slice: bool) -> Self {
            Self {
                warmup,
                sma_1m: Arc::new(Vec::new()),
                sma_5m: Arc::new(Vec::new()),
                observations: Vec::new(),
                init_calls: 0,
                infeasible,
                expect_bounded_slice,
            }
        }
    }

    impl Strategy for MockParityStrategy {
        fn new(_params: &std::collections::HashMap<String, ferro_trade::optimizer::params::ParamValue>) -> Self {
            Self::new(200, false, false)
        }

        fn init(&mut self, ctx: &mut InitContext) {
            self.init_calls += 1;
            if self.infeasible {
                let _ = ctx.add_indicator_mtf(
                    ferro_trade::data::Timeframe::T1m,
                    &["Close"],
                    "mock_infeasible",
                    &[1.0],
                    self.warmup,
                    |inputs| vec![vec![f64::NAN; inputs[0].len()]],
                );
                return;
            }
            self.sma_1m = ctx.add_indicator_mtf(
                ferro_trade::data::Timeframe::T1m,
                &["Close"],
                "mock_sma_1m",
                &[5.0],
                self.warmup,
                |inputs| {
                    let closes = inputs[0];
                    let mut out = vec![f64::NAN; closes.len()];
                    for idx in 4..closes.len() {
                        out[idx] = closes[idx - 4..=idx].iter().sum::<f64>() / 5.0;
                    }
                    vec![out]
                },
            );
            self.sma_5m = ctx.add_indicator_mtf(
                ferro_trade::data::Timeframe::T5m,
                &["Close"],
                "mock_sma_5m",
                &[3.0],
                self.warmup,
                |inputs| {
                    let closes = inputs[0];
                    let mut out = vec![f64::NAN; closes.len()];
                    for idx in 2..closes.len() {
                        out[idx] = closes[idx - 2..=idx].iter().sum::<f64>() / 3.0;
                    }
                    vec![out]
                },
            );
        }

        fn next(&mut self, tick: &mut TickContext) {
            if self.expect_bounded_slice {
                assert_eq!(
                    tick.data_view.closes_slice().len(),
                    tick.i + 1,
                    "DataView length must match current bar index + 1 (zero look-ahead)"
                );
            }
            let s1 = self.sma_1m[tick.i];
            let s5 = self.sma_5m[tick.i];
            assert!(s1.is_finite(), "1m indicator must be finite at bar {}", tick.i);
            assert!(s5.is_finite(), "5m indicator must be finite at bar {}", tick.i);

            self.observations.push((
                tick.i,
                tick.equity,
                tick.position.is_long,
                tick.last_closed_trade.map(|t| t.id),
                s1,
                s5,
            ));

            match tick.i {
                212 if !tick.position.is_long && !tick.position.is_short => {
                    tick.actions.push(Action::Buy {
                        size: 0.5,
                        limit: None,
                        stop: None,
                        policy: Some(ferro_trade::broker::policies::RiskPolicy::FixedPrice {
                            sl_price: Some(95.0),
                            tp_price: None,
                        }),
                        tag: Some("MOCK_LONG_1".to_string()),
                    });
                }
                216 if tick.position.is_long => {
                    let trade_id = tick.trades.first().map(|t| t.id).unwrap_or(1);
                    tick.actions.push(Action::UpdateTradeSlTp {
                        trade_id,
                        new_sl_price: Some(102.0),
                        new_tp_price: None,
                    });
                }
                219 if tick.position.is_long => {
                    tick.actions.push(Action::ClosePosition { portion: 1.0 });
                }
                222 if !tick.position.is_long && !tick.position.is_short => {
                    tick.actions.push(Action::Buy {
                        size: 0.4,
                        limit: None,
                        stop: None,
                        policy: Some(ferro_trade::broker::policies::RiskPolicy::FixedPrice {
                            sl_price: Some(104.0),
                            tp_price: None,
                        }),
                        tag: Some("MOCK_LONG_2_SL".to_string()),
                    });
                }
                230 if !tick.position.is_long && !tick.position.is_short => {
                    tick.actions.push(Action::Buy {
                        size: 0.3,
                        limit: None,
                        stop: None,
                        policy: Some(ferro_trade::broker::policies::RiskPolicy::FixedPrice {
                            sl_price: Some(98.0),
                            tp_price: None,
                        }),
                        tag: Some("MOCK_LONG_3_OPEN".to_string()),
                    });
                }
                _ => {}
            }
        }
    }

    fn build_deterministic_candles(count: usize) -> Vec<Candle> {
        let base_ts = 1_700_000_100_000_i64; // Chia hết cho 300_000 ms (mốc 5m)
        (0..count)
            .map(|i| {
                let close = match i {
                    0..=212 => 100.0 + (i % 5) as f64 * 0.1,
                    213..=219 => 101.0 + (i - 212) as f64 * 1.0, // Tăng dần để kéo SL & chốt lời
                    220..=224 => 107.0,
                    225 => 103.5, // Quét chạm SL = 104.0 của lệnh #2
                    226..=230 => 105.0,
                    _ => 105.0 + (i - 230) as f64 * 0.5,
                };
                let low = if i == 225 { 103.0 } else { close - 0.5 };
                let high = close + 0.5;
                Candle {
                    symbol: "BTCUSDT".to_string(),
                    timestamp: base_ts + (i as i64) * 60_000,
                    open: close - 0.1,
                    high,
                    low,
                    close,
                    volume: 10.0 + (i % 3) as f64,
                    extras: CandleExtras::default(),
                }
            })
            .collect()
    }

    fn make_test_paper_engine() -> crate::execution::paper_engine::PaperExecutionEngine {
        let mut spec = crate::models::asset_spec::AssetSpec::for_unit_test("BTCUSDT");
        spec.taker_fee = 0.0004;
        let core = crate::execution::engine::ExecutionCore::new(
            "BTCUSDT".to_string(),
            spec,
            1000.0,
            5.0,
        );
        crate::execution::paper_engine::PaperExecutionEngine::new(core, 1000.0, 0.0004, None)
    }

    #[tokio::test]
    async fn test_fast_chunked_oos_matches_evaluate_live_tick_parity() {
        let candles = build_deterministic_candles(240);
        let oos_start_idx = 210;

        // 1. Chạy Fast Chunked OOS (init() 1 lần duy nhất)
        let mut fast_strategy = MockParityStrategy::new(200, false, true);
        let mut fast_engine = make_test_paper_engine();
        let report = HeliosBridge::evaluate_oos_chunk(
            "BTCUSDT",
            &candles,
            oos_start_idx,
            &mut fast_strategy,
            &mut fast_engine,
        )
        .await
        .expect("evaluate_oos_chunk should succeed");

        assert_eq!(fast_strategy.init_calls, 1);
        assert_eq!(
            report,
            OosChunkReport {
                bars_evaluated: 30,
                actions_executed: 5,
                aborted_infeasible: false,
            }
        );

        // 2. Chạy đối chứng từng nến qua on_candle_ctx + evaluate_live_tick + execute_action_ctx
        let mut tick_strategy = MockParityStrategy::new(200, false, false);
        let mut tick_engine = make_test_paper_engine();
        for i in oos_start_idx..candles.len() {
            tick_engine
                .on_candle_ctx(&candles[i], i)
                .await
                .unwrap();
            let current_equity = tick_engine.get_equity();
            let live_position = tick_engine.get_position();
            let last_closed_trade = tick_engine.paper_trader.take_last_closed_trade();

            let actions = HeliosBridge::evaluate_live_tick(
                "BTCUSDT",
                &candles[..=i],
                0,
                live_position.as_ref(),
                &mut tick_strategy,
                current_equity,
                last_closed_trade.as_ref(),
            );
            for action in actions {
                tick_engine
                    .execute_action_ctx(&action, candles[i].close, candles[i].timestamp, i)
                    .await
                    .unwrap();
            }
        }

        // 3. Đối chiếu 1:1 toàn bộ kết quả
        assert_eq!(fast_strategy.observations, tick_strategy.observations);
        assert_eq!(fast_engine.paper_trader.closed_trades.len(), 2);
        assert_eq!(
            fast_engine.paper_trader.closed_trades.len(),
            tick_engine.paper_trader.closed_trades.len()
        );

        for (fast_tr, tick_tr) in fast_engine
            .paper_trader
            .closed_trades
            .iter()
            .zip(tick_engine.paper_trader.closed_trades.iter())
        {
            assert_eq!(fast_tr.id, tick_tr.id);
            assert_eq!(fast_tr.pos_type, tick_tr.pos_type);
            assert_eq!(fast_tr.entry_price, tick_tr.entry_price);
            assert_eq!(fast_tr.exit_price, tick_tr.exit_price);
            assert_eq!(fast_tr.entry_timestamp, tick_tr.entry_timestamp);
            assert_eq!(fast_tr.exit_timestamp, tick_tr.exit_timestamp);
            assert_eq!(fast_tr.bars_held, tick_tr.bars_held);
            assert_eq!(fast_tr.exit_reason, tick_tr.exit_reason);
            assert_eq!(fast_tr.opening_playbook_tag, tick_tr.opening_playbook_tag);
            assert_eq!(fast_tr.net_pnl, tick_tr.net_pnl);
            assert_eq!(fast_tr.equity_after, tick_tr.equity_after);
        }

        assert_eq!(
            fast_engine.paper_trader.closed_trades[0].exit_reason,
            crate::execution::paper_trader::ExitReason::StrategySignalClose
        );
        assert_eq!(
            fast_engine.paper_trader.closed_trades[1].exit_reason,
            crate::execution::paper_trader::ExitReason::HardStopLoss
        );
        assert_eq!(fast_engine.paper_trader.equity, tick_engine.paper_trader.equity);
        assert_eq!(fast_engine.get_equity(), tick_engine.get_equity());

        let fast_pos = fast_engine.get_position().expect("Trade #3 should remain open");
        let tick_pos = tick_engine.get_position().expect("Trade #3 should remain open");
        assert_eq!(fast_pos.position_amt, tick_pos.position_amt);
        assert_eq!(fast_pos.entry_price, tick_pos.entry_price);
        assert_eq!(fast_pos.entry_timestamp, tick_pos.entry_timestamp);
        assert_eq!(fast_pos.live_entry_bar, tick_pos.live_entry_bar);
        assert_eq!(fast_pos.initial_sl_price, tick_pos.initial_sl_price);
        assert_eq!(fast_pos.current_sl_price, tick_pos.current_sl_price);
        assert_eq!(fast_pos.current_tp_price, tick_pos.current_tp_price);
        assert_eq!(fast_pos.opening_playbook_tag, tick_pos.opening_playbook_tag);
        assert_eq!(fast_pos.highest_favorable_price, tick_pos.highest_favorable_price);
        assert_eq!(fast_pos.peak_timestamp, tick_pos.peak_timestamp);
    }

    #[tokio::test]
    async fn test_evaluate_oos_chunk_guards_and_infeasible() {
        let mut engine = make_test_paper_engine();
        let mut strat = MockParityStrategy::new(200, false, true);

        // Empty candles -> Err
        assert!(HeliosBridge::evaluate_oos_chunk("BTCUSDT", &[], 0, &mut strat, &mut engine)
            .await
            .is_err());

        // oos_start_idx out of bounds -> Err
        let candles = build_deterministic_candles(240);
        assert!(
            HeliosBridge::evaluate_oos_chunk("BTCUSDT", &candles, 240, &mut strat, &mut engine)
                .await
                .is_err()
        );

        // Infeasible indicator -> aborted_infeasible = true
        let mut bad_strat = MockParityStrategy::new(50, true, true);
        let report = HeliosBridge::evaluate_oos_chunk(
            "BTCUSDT",
            &candles,
            210,
            &mut bad_strat,
            &mut engine,
        )
        .await
        .expect("Infeasible indicator should return Ok with aborted_infeasible=true");
        assert_eq!(
            report,
            OosChunkReport {
                bars_evaluated: 0,
                actions_executed: 0,
                aborted_infeasible: true,
            }
        );

        // Insufficient warmup -> Ok(default)
        let short_candles = build_deterministic_candles(100);
        let mut warm_strat = MockParityStrategy::new(200, false, true);
        let short_report = HeliosBridge::evaluate_oos_chunk(
            "BTCUSDT",
            &short_candles,
            50,
            &mut warm_strat,
            &mut engine,
        )
        .await
        .expect("Insufficient warmup should gracefully return default report");
        assert_eq!(short_report, OosChunkReport::default());
    }

    #[tokio::test]
    async fn test_evaluate_oos_chunk_continues_cleanly_when_order_vetoed() {
        let candles = build_deterministic_candles(240);
        // Spec với min_notional rất lớn để ép lệnh Buy trong OOS bị Vetoed
        let mut strict_spec = crate::models::asset_spec::AssetSpec::for_unit_test("BTCUSDT");
        strict_spec.min_notional = 50_000.0;
        let core = crate::execution::engine::ExecutionCore::new(
            "BTCUSDT".to_string(),
            strict_spec,
            1000.0,
            5.0,
        );
        let mut engine = crate::execution::paper_engine::PaperExecutionEngine::new(core, 1000.0, 0.0004, None);
        let mut strat = MockParityStrategy::new(200, false, true);

        let report = HeliosBridge::evaluate_oos_chunk("BTCUSDT", &candles, 210, &mut strat, &mut engine)
            .await
            .expect("evaluate_oos_chunk must NOT abort when order is Vetoed by AssetSpec");
        assert!(!report.aborted_infeasible);
        assert_eq!(report.bars_evaluated, 30);
        assert_eq!(report.actions_executed, 0);
        assert_eq!(engine.paper_trader.closed_trades.len(), 0);
    }
}

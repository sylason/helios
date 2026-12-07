use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};
use tracing::{info, error, warn, debug};
use chrono::{TimeZone, Utc};
use crate::models::models::{Candle, AssetState, DnaChannelState, EmergencyCmd, TradeSignal, Asset, StatusUpdate};
use crate::models::repository::{CandleRepository, StrategyRepository};
use crate::optimizer::helios_bridge::HeliosBridge;
use ferro_trade::strategy::{RuntimeMarketContext, Strategy};
use ferro_trade::broker::actions::Action;
use ferro_trade::optimizer::DnaMappable;
use helios::config::HeliosConfigV3;
use helios::risk::RiskManager;
use crate::models::account_state::AccountEvent;
use crate::models::config::EngineConfig;
use crate::execution::engine::{ExecutionEngine, OrderExecutionOutcome};
use crate::execution::paper_trader::{ExitReason, PositionType};
use crate::error::BotError;

/// Tính tỷ suất biến động giá thô thuần túy (bất biến mệnh giá token, xử lý an toàn token < 1e-5 USD).
/// Trả về `0.0` nếu `entry_price` hoặc `exit_price` không hữu hạn / `entry_price <= 0.0`.
#[inline]
pub fn compute_price_return(is_long: bool, entry_price: f64, exit_price: f64) -> f64 {
    if !entry_price.is_finite() || entry_price <= 0.0 || !exit_price.is_finite() {
        return 0.0;
    }
    if is_long {
        (exit_price - entry_price) / entry_price
    } else {
        (entry_price - exit_price) / entry_price
    }
}

/// Trạng thái Vị thế Đang Mở (Live Position Snapshot)
/// Được chia sẻ giữa ExecutionEngine, AssetActor và Strategy
#[derive(Debug, Clone)]
pub struct LivePositionState {
    pub symbol: String,
    pub position_amt: f64,
    pub entry_price: f64,
    pub entry_timestamp: i64,
    pub live_entry_bar: usize,
    /// Mức Stop Loss khởi tạo bất biến khi mở lệnh (mỏ neo 1R = |entry - initial_sl|).
    /// Không bao giờ bị ghi đè khi Trailing SL dời lên Net BE hoặc khóa lãi.
    pub initial_sl_price: Option<f64>,
    pub current_sl_price: Option<f64>,
    pub current_tp_price: Option<f64>,
    pub opening_playbook_tag: Option<String>,
    /// [TODO-AUDIT-NEW-12] Giá đỉnh thuận lợi nhất đã đạt được kể từ khi mở vị thế (High Watermark O(1)).
    pub highest_favorable_price: f64,
    /// [TODO-AUDIT-NEW-12] Mốc thời gian Unix timestamp (ms) khi đạt đỉnh giá thuận lợi.
    pub peak_timestamp: i64,
}

impl LivePositionState {
    /// Cập nhật đỉnh thuận lợi (High Watermark) đơn điệu O(1) theo nến hiện tại
    #[inline(always)]
    pub fn update_peak(&mut self, high: f64, low: f64, timestamp: i64) {
        if self.position_amt > 0.0 {
            if high > self.highest_favorable_price {
                self.highest_favorable_price = high;
                self.peak_timestamp = timestamp;
            }
        } else if self.position_amt < 0.0 {
            if low < self.highest_favorable_price || self.highest_favorable_price == 0.0 {
                self.highest_favorable_price = low;
                self.peak_timestamp = timestamp;
            }
        }
    }
}

/// 🛡️ CẦU DAO BẢO VỆ TÀI KHOẢN (ACCOUNT CIRCUIT BREAKER - UNIVERSAL PURE TTL)
/// Bảo vệ tài khoản chống bẫy cào lệnh trả thù (Revenge Trading) và bẫy vả 2 đầu (Whipsaw)
/// sau chuỗi lệnh thua liên tiếp. Tự động mở khóa 100% khi hết hạn nến phạt (Pure TTL).
#[derive(Debug, Clone, Default)]
pub struct EngineCooldownGuard {
    pub locked_until_bar: usize,
    pub consecutive_losses: usize,
}

impl EngineCooldownGuard {
    /// Tính toán số nến cooldown phạt lũy tiến (Exponential Backoff) với trần tối đa max_cap
    #[inline]
    pub fn calculate_exponential_cooldown(base_bars: usize, consecutive_losses: usize, max_cap: usize) -> usize {
        if base_bars == 0 || consecutive_losses == 0 {
            return 0;
        }
        let streak_power = (consecutive_losses.saturating_sub(1)).min(2) as u32;
        let multiplier = 1usize << streak_power; // 1, 2, hoặc 4
        let penalty = base_bars.saturating_mul(multiplier);
        let cap = if max_cap == 0 { 45 } else { max_cap };
        penalty.min(cap)
    }

    /// Kiểm tra xem một Action (Buy/Sell) có bị chặn bởi Cầu Dao hay không (Universal Pure TTL)
    /// Trả về `true` nếu bị VETO (đang trong thời gian phạt), `false` nếu HỢP LỆ (hết hạn hoặc tắt cooldown)
    #[inline]
    pub fn should_veto(&self, current_bar_idx: usize, enable_cooldown: bool) -> bool {
        if !enable_cooldown {
            return false;
        }
        current_bar_idx < self.locked_until_bar
    }

    /// Phân loại lệnh thoát Hòa Vốn (True Break-Even) bất biến theo đòn bẩy (1x..2000x).
    /// So sánh tỷ suất giá ròng sau phí với vùng dung sai `2.0 * roundtrip_friction` (thay cho ngưỡng `-5% ROE` thiên vị 20x).
    #[inline]
    pub fn is_true_break_even(
        is_net_win: bool,
        exit_reason: Option<ExitReason>,
        net_price_ret: f64,
        roundtrip_friction: f64,
    ) -> bool {
        if is_net_win || exit_reason == Some(ExitReason::HardStopLoss) {
            return false;
        }
        let tolerance = 2.0 * roundtrip_friction.max(0.0);
        net_price_ret.is_finite() && net_price_ret > -tolerance
    }
}

/// Actor quản lý một Tài sản Giao dịch (AssetActor)
/// Đóng vai trò Bộ não Điều phối (Orchestrator), tích hợp Strategy và ủy quyền thực thi sang ExecutionEngine.
pub struct AssetActor {
    pub symbol: String,
    pub strategy_id: String,
    pub state: AssetState,
    pub asset: Asset,
    pub candle_repo: Arc<dyn CandleRepository>,
    pub strategy_repo: Arc<dyn StrategyRepository>,
    pub dna_rx: tokio::sync::watch::Receiver<DnaChannelState>,
    pub data_rx: broadcast::Receiver<(Candle, bool)>,
    pub sync_data_rx: Option<mpsc::Receiver<(Candle, bool)>>,
    pub account_rx: broadcast::Receiver<AccountEvent>,
    pub emergency_rx: mpsc::Receiver<EmergencyCmd>,
    pub status_tx: mpsc::Sender<StatusUpdate>,
    pub _trade_tx: Option<mpsc::Sender<TradeSignal>>,
    pub strategy: Option<Box<dyn Strategy + Send>>,
    pub execution_engine: Box<dyn ExecutionEngine>,
    pub config: EngineConfig,
    pub initial_sync_until: Option<i64>,
    /// Bộ DNA mới đang chờ nạp khi vị thế hiện tại đóng hoàn toàn (Lock DNA on Active Trade)
    pub pending_dna: Option<crate::models::models::OptimizedDna>,
    /// 🛡️ [E-V2-05 / Guard 9]: Cờ phòng thủ đứng ngoài thật khi WFE Gate từ chối toàn bộ Top-K.
    /// Khi `true`: vẫn quản lý SL/Trailing bình thường cho vị thế đang mở, nhưng chặn tuyệt đối mở lệnh mới (`Buy`/`Sell`)
    /// cho tới khi nhận được `DnaChannelState::Active(dna)` mới.
    pub is_flat_defense: bool,
    /// 🛡️ [E-V2-07]: Tỷ lệ tiền cọc tối đa trên mỗi lệnh do người dùng chọn (mặc định `0.10` = 10%).
    pub max_capital_pct: f64,
    /// 🛡️ [E-V2-07]: Cờ đánh dấu asset đã dừng mở lệnh mới do không đủ `min_notional` (tuyệt đối không tự nâng size).
    pub is_insufficient_budget_halted: bool,
    /// Chốt chặn Cooldown hai chiều tại Engine chống bẫy Alternating Whipsaw (Dual Sentinels)
    pub cooldown_guard: EngineCooldownGuard,
    /// Bộ đếm số lượng nến đơn điệu tăng dần (Monotonic Sequence Counter)
    /// Đảm bảo không bao giờ bị bão hòa trần khi bộ đệm trượt ohlcv đạt 43,200 nến
    pub processed_candles_count: usize,
    /// Bản sao cấu hình chiến lược Helios V3 để đọc động tham số DNA
    pub helios_config: HeliosConfigV3,
    /// Ảnh chụp vị thế chu kỳ trước phục vụ Unified Lifecycle Sentinel nhận diện đóng lệnh
    pub previous_position: Option<LivePositionState>,
    /// Bộ đệm tạm thời chứa lệnh vừa đóng để truyền vào HeliosBridge trong nến đóng vị thế
    pub last_closed_trade_for_bridge: Option<crate::execution::paper_trader::PaperTradeRecord>,
}

/// Kết quả xuất ra khi AssetActor kết thúc vòng đời chạy (phục vụ Audit & Visual Report)
#[derive(Debug, Clone, Default)]
pub struct ActorRunOutput {
    pub closed_trades: Vec<crate::execution::paper_trader::PaperTradeRecord>,
    pub gatekeeper_zones_json: Option<String>,
}

impl AssetActor {
    pub fn new(
        symbol: String,
        strategy_id: String,
        candle_repo: Arc<dyn CandleRepository>,
        strategy_repo: Arc<dyn StrategyRepository>,
        dna_rx: tokio::sync::watch::Receiver<DnaChannelState>,
        data_tx: broadcast::Sender<(Candle, bool)>,
        emergency_rx: mpsc::Receiver<EmergencyCmd>,
        status_tx: mpsc::Sender<StatusUpdate>,
        account_rx: broadcast::Receiver<AccountEvent>,
        execution_engine: Box<dyn ExecutionEngine>,
        config: EngineConfig,
    ) -> Self {
        let mut actor = Self {
            symbol: symbol.clone(),
            strategy_id,
            state: AssetState::InitialSync,
            asset: Asset::new_with_capacity(symbol, config.max_live_mem_candles),
            candle_repo,
            strategy_repo,
            dna_rx,
            data_rx: data_tx.subscribe(),
            sync_data_rx: None,
            account_rx,
            emergency_rx,
            status_tx,
            _trade_tx: None,
            strategy: None,
            execution_engine,
            config,
            initial_sync_until: None,
            pending_dna: None,
            is_flat_defense: false,
            max_capital_pct: 0.10,
            is_insufficient_budget_halted: false,
            cooldown_guard: EngineCooldownGuard::default(),
            processed_candles_count: 0,
            helios_config: HeliosConfigV3::default(),
            previous_position: None,
            last_closed_trade_for_bridge: None,
        };
        actor.sync_dynamic_mmr();
        actor
    }

    /// 🛡️ [TODO-AUDIT-NEW-32]: Đồng bộ MMR theo quy mô vị thế Notional từ AssetSpec vào HeliosConfig & Strategy
    pub fn sync_dynamic_mmr(&mut self) {
        self.sync_runtime_market_context(0.0);
    }

    /// 🛡️ [5A-Clean]: Đồng bộ duy nhất 1 nguồn `RuntimeMarketContext` từ `EngineConfig` & `AssetSpec`
    /// vào đồng thời `self.helios_config` và `self.strategy` (loại bỏ lệch pha 2 bản sao & lỗi thứ tự khởi tạo).
    // TODO(Chặng 4 / PLAN_09): Gỡ bỏ self.helios_config & EngineCooldownGuard khi nối StrategyBridge sạch
    pub fn sync_runtime_market_context(&mut self, ref_price: f64) {
        let leverage = if self.config.trading_leverage.is_finite() && self.config.trading_leverage >= 1.0 {
            self.config.trading_leverage.clamp(1.0, 2000.0)
        } else {
            self.helios_config.risk_management.risk_base.leverage.max(1.0)
        };
        let taker_fee_rate = if self.config.commission_rate.is_finite() && self.config.commission_rate >= 0.0 {
            self.config.commission_rate
        } else {
            self.helios_config.risk_management.risk_base.taker_fee_rate
        };

        let allocated = {
            let cap = self.execution_engine.get_allocated_capital();
            if cap > 0.0 {
                cap
            } else {
                self.config.initial_cash
            }
        };

        let mut dynamic_mmr: Option<f64> = None;
        let mut dynamic_min_order_usd: Option<f64> = None;
        let mut exchange_min_sl_pct: Option<f64> = None;

        if let Some(spec) = self.execution_engine.get_asset_spec() {
            let notional = allocated * leverage;
            dynamic_mmr = Some(spec.resolve_mmr_for_notional(notional));

            let effective_price = if ref_price.is_finite() && ref_price > 0.0 {
                ref_price
            } else {
                self.asset.ohlcv.back().map(|c| c.close).unwrap_or(0.0)
            };

            let raw_min_notional = spec.min_effective_notional(effective_price);
            if raw_min_notional.is_finite() && raw_min_notional > 0.0 {
                dynamic_min_order_usd = Some(raw_min_notional * 1.05);
            }

            if effective_price > 0.0 && spec.tick_size.is_finite() && spec.tick_size > 0.0 {
                let tick_guard = (2.0 * spec.tick_size) / effective_price;
                if tick_guard.is_finite() && tick_guard >= 0.0 && tick_guard < 0.20 {
                    exchange_min_sl_pct = Some(tick_guard);
                }
            }
        }

        let ctx = RuntimeMarketContext {
            leverage: Some(leverage),
            max_capital_pct: Some(self.max_capital_pct),
            risk_per_trade_pct: None,
            min_order_usd: dynamic_min_order_usd,
            taker_fee_rate: Some(taker_fee_rate),
            slippage_allowance_pct: None,
            maintenance_margin_rate: dynamic_mmr,
            live_spread_pct: None,
            exchange_min_sl_pct,
        };

        let rb = &mut self.helios_config.risk_management.risk_base;
        rb.leverage = leverage;
        rb.max_margin_pct = self.max_capital_pct;
        rb.taker_fee_rate = taker_fee_rate;
        if let Some(mmr) = dynamic_mmr {
            if mmr.is_finite() && (0.0..0.50).contains(&mmr) {
                rb.maintenance_margin_rate = mmr;
            }
        }
        if let Some(min_usd) = dynamic_min_order_usd {
            if min_usd.is_finite() && min_usd >= 0.0 {
                rb.min_order_usd = min_usd;
            }
        }
        if let Some(min_sl) = exchange_min_sl_pct {
            rb.exchange_min_sl_pct = min_sl;
        }

        if let Some(ref mut strategy) = self.strategy {
            strategy.update_market_context(&ctx);
        }
    }

    /// Thiết lập kênh nến đồng bộ có Backpressure (dành cho mô phỏng Walk-Forward)
    pub fn with_sync_data_rx(mut self, sync_rx: mpsc::Receiver<(Candle, bool)>) -> Self {
        self.sync_data_rx = Some(sync_rx);
        self
    }

    /// Thiết lập Strategy cho Actor (Dependency Injection)
    pub fn with_strategy(mut self, mut strategy: Box<dyn Strategy + Send>) -> Self {
        strategy.set_telemetry_enabled(true);
        self.strategy = Some(strategy);
        self.sync_runtime_market_context(0.0);
        self
    }

    /// Thiết lập mốc thời gian đồng bộ lịch sử ban đầu (phục vụ mô phỏng Forward Test)
    pub fn with_sync_until(mut self, until_ts: i64) -> Self {
        self.initial_sync_until = Some(until_ts);
        self
    }

    /// Thiết lập kênh TradeSignal (nếu cần)
    pub fn with_trade_tx(mut self, trade_tx: mpsc::Sender<TradeSignal>) -> Self {
        self._trade_tx = Some(trade_tx);
        self
    }

    /// Thiết lập cấu hình Động cơ (EngineConfig)
    pub fn with_config(mut self, config: EngineConfig) -> Self {
        self.asset.max_capacity = config.max_live_mem_candles;
        self.config = config;
        self
    }

    /// Thiết lập kích thước cửa sổ nến bộ nhớ tối đa
    pub fn with_max_mem_candles(mut self, max_candles: usize) -> Self {
        let cap = max_candles.max(1000);
        self.config.max_live_mem_candles = cap;
        self.asset.max_capacity = cap;
        self
    }

    /// 🛡️ [E-V2-07]: Thiết lập phần trăm tiền cọc tối đa trên mỗi lệnh (mặc định `0.10` = 10%) và đồng bộ sang Helios
    pub fn with_max_capital_pct(mut self, max_capital_pct: f64) -> Self {
        self.max_capital_pct = max_capital_pct;
        self.sync_runtime_market_context(0.0);
        self
    }

    /// 🛡️ [E-V2-07]: Kiểm tra ngân sách tối thiểu trước khi mở lệnh (`asset_budget * margin_pct * leverage < min_notional`).
    /// Tuyệt đối không nâng size! Trả về `Some((planned_notional, required_min_notional))` nếu không đủ kinh phí tối thiểu.
    // TODO(Chặng 3 / PLAN_06): Kết nối kiểm tra ngân sách trực tiếp với WalletTreasury + AssetCapitalLedger
    pub fn check_insufficient_budget_for_entry(&self, ref_price: f64) -> Option<(f64, f64)> {
        let budget = {
            let eq = self.execution_engine.get_equity();
            if self.execution_engine.get_position().is_none() && eq.is_finite() && eq >= 0.0 {
                // Khi đang Flat: Paper trả `self.equity`, Live trả `min(allocated_capital, available_balance)`
                eq
            } else {
                let cap = self.execution_engine.get_allocated_capital();
                if cap.is_finite() && cap > 0.0 {
                    cap
                } else if eq.is_finite() && eq > 0.0 {
                    eq
                } else {
                    self.config.initial_cash
                }
            }
        };
        let leverage = self.helios_config.risk_management.risk_base.leverage;
        let margin_pct = self.max_capital_pct;

        let required_min_notional = if let Some(spec) = self.execution_engine.get_asset_spec() {
            let effective_price = if ref_price.is_finite() && ref_price > 0.0 {
                ref_price
            } else {
                self.asset.ohlcv.back().map(|c| c.close).unwrap_or(0.0)
            };
            let raw_min = spec.min_effective_notional(effective_price);
            raw_min.max(self.helios_config.risk_management.risk_base.min_order_usd)
        } else {
            self.helios_config.risk_management.risk_base.min_order_usd
        };

        if !required_min_notional.is_finite() || required_min_notional <= 0.0 {
            return None;
        }

        let planned_notional = if budget.is_finite()
            && budget > 0.0
            && margin_pct.is_finite()
            && margin_pct > 0.0
            && leverage.is_finite()
            && leverage >= 1.0
        {
            budget * margin_pct * leverage
        } else {
            0.0
        };

        if planned_notional < (required_min_notional - 1e-4) {
            Some((planned_notional, required_min_notional))
        } else {
            None
        }
    }

    /// 🛡️ ĐIỂM CHỐT DUY NHẤT: ĐỒNG BỘ VÀ XỬ LÝ VỊ THẾ VỪA ĐÓNG (UNIFIED LIFECYCLE SENTINEL)
    /// Trả về true nếu vừa có vị thế đóng trong nhịp xử lý này.
    pub fn sync_and_handle_closed_positions(&mut self, current_bar_idx: usize, current_close: f64) -> bool {
        let current_pos = self.execution_engine.get_position();
        let pos_closed = self.previous_position.is_some() && current_pos.is_none();
        
        // NGUỒN 1: Kiểm tra xem ExecutionEngine có ClosedTrade hoàn chỉnh không (PaperTrader)
        let engine_closed_trade = self.execution_engine.take_last_closed_trade();

        if pos_closed || engine_closed_trade.is_some() {
            // 🎯 LƯU VẾT CHO HELIOS BRIDGE TRUYỀN VÀO STRATEGY QUA TICKCONTEXT
            if let Some(ref trade) = engine_closed_trade {
                self.last_closed_trade_for_bridge = Some(trade.clone());
            }

            let stop_cfg = &self.helios_config.risk_management.stop_management;
            let roundtrip_friction = RiskManager::effective_friction(&self.helios_config.risk_management.risk_base)
                .max(2.0 * self.config.commission_rate);

            // Phân định thắng/thua bất biến mệnh giá & đòn bẩy bằng tỷ suất biến động giá + ma sát sàn:
            let (is_net_win, is_true_be, pnl_display, side_str) = if let Some(ref trade) = engine_closed_trade {
                let is_win = trade.net_pnl > 0.0;
                let display = format!("{:+.2} USD ({:+.2}%)", trade.net_pnl, trade.pnl_pct);
                let side = format!("{:?}", trade.pos_type);
                let raw_ret = compute_price_return(
                    matches!(trade.pos_type, PositionType::Long),
                    trade.entry_price,
                    trade.exit_price,
                );
                let net_price_ret = raw_ret - roundtrip_friction;
                let is_be = EngineCooldownGuard::is_true_break_even(
                    is_win,
                    Some(trade.exit_reason),
                    net_price_ret,
                    roundtrip_friction,
                );
                (is_win, is_be, display, side)
            } else if let Some(ref prev) = self.previous_position {
                let is_long = prev.position_amt > 0.0;
                let side = if is_long { "LONG" } else { "SHORT" };
                let raw_ret = compute_price_return(is_long, prev.entry_price, current_close);
                let net_price_ret = raw_ret - roundtrip_friction;
                let is_win = net_price_ret > 0.0;
                let is_be = EngineCooldownGuard::is_true_break_even(
                    is_win,
                    None,
                    net_price_ret,
                    roundtrip_friction,
                );
                (is_win, is_be, format!("{:+.2}% Net", net_price_ret * 100.0), side.to_string())
            } else {
                (false, false, "0.00 (Unknown)".to_string(), "UNKNOWN".to_string())
            };

            if stop_cfg.enable_re_entry_cooldown {
                if is_net_win {
                    // KỊCH BẢN 1: THẮNG THỰC TẾ -> Reset toàn bộ streak & cooldown
                    self.cooldown_guard.consecutive_losses = 0;
                    self.cooldown_guard.locked_until_bar = 0;
                    info!(
                        "🎉 [COOLDOWN FULL RESET] Symbol: {} | Side: {} | PnL: {} > 0 -> Reset streak & Cooldown to 0!",
                        self.symbol, side_str, pnl_display
                    );
                } else if is_true_be {
                    // KỊCH BẢN 2: HÒA VỐN TRUE BREAK-EVEN / TRƯỢT GIÁ NHẸ -> Giữ nguyên streak, phạt nhẹ để nến ổn định
                    let be_penalty = stop_cfg.be_tolerance_cooldown_bars.max(1);
                    self.cooldown_guard.locked_until_bar = current_bar_idx + be_penalty;
                    info!(
                        "🛡️ [TRUE BE TOLERANCE] Symbol: {} | Side: {} | PnL: {} | Streak maintained: {} | Cooldown: {} bars | Locked until bar_idx: {}",
                        self.symbol, side_str, pnl_display, self.cooldown_guard.consecutive_losses, be_penalty, self.cooldown_guard.locked_until_bar
                    );
                } else {
                    // KỊCH BẢN 3: THUA NẶNG CẤU TRÚC / HARD SL -> Tăng streak & phạt lũy tiến đầy đủ với trần max_cap
                    self.cooldown_guard.consecutive_losses = self.cooldown_guard.consecutive_losses.saturating_add(1);
                    let effective_cooldown = EngineCooldownGuard::calculate_exponential_cooldown(
                        stop_cfg.re_entry_cooldown_bars,
                        self.cooldown_guard.consecutive_losses,
                        stop_cfg.max_cooldown_cap_bars,
                    );
                    self.cooldown_guard.locked_until_bar = current_bar_idx + effective_cooldown;
                    warn!(
                        "🛑 [CIRCUIT BREAKER ACTIVATED] Symbol: {} | Side: {} | PnL: {} <= 0 | Streak: {} | Penalty: {} bars | Locked until bar_idx: {}",
                        self.symbol, side_str, pnl_display, self.cooldown_guard.consecutive_losses, effective_cooldown, self.cooldown_guard.locked_until_bar
                    );
                }
            }

            // Tự động kích hoạt Pending DNA mới (nếu có)
            if let Some(pending) = self.pending_dna.take() {
                let fitness = pending.fitness;
                let dna_len = pending.dna.len();
                if self.apply_dna(&pending.dna, fitness, "Position Closed") {
                    info!(
                        "🔄 [PENDING DNA ACTIVATED] Symbol: {} | Position Closed -> Deployed new DNA (Fitness: {:.2}%, Dim: {})",
                        self.symbol, fitness, dna_len
                    );
                }
            }

            // Đồng bộ lại MMR / min_order_usd sau khi vốn lãi kép thay đổi vì vị thế vừa đóng
            self.sync_runtime_market_context(current_close);

            self.previous_position = current_pos;
            return true;
        }

        self.previous_position = current_pos;
        false
    }

    pub async fn run(mut self) -> ActorRunOutput {
        info!("🎬 Actor [{}] started with strategy '{}'.", self.symbol, self.strategy_id);

        // Báo cáo trạng thái khởi đầu
        self.update_state(AssetState::InitialSync, "Bắt đầu đồng bộ dữ liệu lịch sử...").await;

        // 1. Initial Handshake: Đồng bộ dữ liệu lịch sử
        if let Err(e) = self.sync_history().await {
            error!("❌ [{}] Initial Sync failed: {}", self.symbol, e);
            self.update_state(AssetState::Stopped, &format!("Lỗi đồng bộ: {}", e)).await;
            return ActorRunOutput::default();
        }

        // 2. Nạp tham số DNA tốt nhất từ Database (Nếu có)
        if let Err(e) = self.load_best_params().await {
            warn!("⚠️ [{}] Failed to load optimized DNA: {}. Using defaults.", self.symbol, e);
        }

        // 3. Chuyển sang trạng thái sẵn sàng Trading
        self.update_state(AssetState::Trading, "Hệ thống Helios đã sẵn sàng!").await;
        info!("✅ [{}] is now TRADING.", self.symbol);

        if let Some(ref mut strategy) = self.strategy {
            strategy.set_telemetry_enabled(true);
        }

        let has_sync_rx = self.sync_data_rx.is_some();
        let mut sync_rx = self.sync_data_rx.take();

        loop {
            tokio::select! {
                // Lắng nghe lệnh khẩn cấp (Ưu tiên cao nhất)
                Some(cmd) = self.emergency_rx.recv() => {
                    if self.handle_emergency(cmd).await { break; }
                }

                // Lắng nghe DNA mới từ Optimizer (3 trạng thái: Pending / Active / FlatDefense - Guard 9)
                Ok(_) = self.dna_rx.changed() => {
                    let dna_state = self.dna_rx.borrow().clone();
                    match dna_state {
                        DnaChannelState::Pending => {}
                        DnaChannelState::FlatDefense => {
                            self.is_flat_defense = true;
                            self.pending_dna = None;
                            warn!(
                                "🛡️ [FLAT DEFENSE ACTIVATED] Symbol: {} | WFE Gate rejected all Top-K candidates -> \
                                Chặn tuyệt đối mở lệnh mới (Buy/Sell) cho tới khi nhận Active DNA mới! Vị thế đang mở (nếu có) vẫn được quản lý SL/Trailing bình thường.",
                                self.symbol
                            );
                        }
                        DnaChannelState::Active(dna) => {
                            if self.is_flat_defense {
                                self.is_flat_defense = false;
                                info!(
                                    "✅ [FLAT DEFENSE CLEARED] Symbol: {} | Đã nhận Active DNA mới -> Mở khóa giao dịch trở lại.",
                                    self.symbol
                                );
                            }

                            // 🧬 SENSOR PROBE & LOCK DNA ON ACTIVE TRADE:
                            // Nếu đang có vị thế mở -> Khóa vị thế với DNA cũ, lưu DNA mới vào pending_dna để kích hoạt sau khi vị thế đóng.
                            if let Some(pos) = self.execution_engine.get_position() {
                                let side_str = if pos.position_amt > 0.0 { "LONG" } else { "SHORT" };
                                let current_bars = self.processed_candles_count.saturating_sub(pos.live_entry_bar);
                                warn!(
                                    "🔒 [LOCK DNA ON ACTIVE TRADE] Symbol: {} | Active Position: {} @ {:.2} (Age: {} bars) \
                                    | DNA HOT-SWAP RECEIVED MID-TRADE! Locking active trade with existing DNA. Storing new DNA (Fitness: {:.2}%, Dim: {}) in pending_dna!",
                                    self.symbol, side_str, pos.entry_price, current_bars, dna.fitness, dna.dna.len()
                                );
                                self.pending_dna = Some(dna.clone());
                            } else {
                                // Không có vị thế (Flat) -> Cập nhật trực tiếp vào strategy ngay lập tức
                                if self.apply_dna(&dna.dna, dna.fitness, "DNA Hot-Swap Flat") {
                                    self.pending_dna = None;
                                }
                            }

                            let candles_vec = self.asset.get_candles_vec();
                            let current_close = candles_vec.last().map(|c| c.close).unwrap_or(0.0);
                            let current_time_str = candles_vec.last()
                                .and_then(|c| Utc.timestamp_millis_opt(c.timestamp).single())
                                .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                                .unwrap_or_else(|| "N/A".to_string());

                            // 1. Xuất báo cáo Paper Trade tích lũy & Bảng trạng thái vị thế tại mốc Re-Opt này
                            self.log_paper_report(current_close, &format!("Re-Opt Update @ {}", current_time_str));
                            self.log_all_trades_report(current_close);

                            // 2. Chạy Backtest chẩn đoán 1 lần duy nhất khi nhận được DNA mới
                            match HeliosBridge::diagnostic_backtest(&candles_vec, &dna.dna) {
                                Ok(result) => {
                                    info!("📊 [DIAGNOSTIC BACKTEST] Window: 30D + Ticks | Return: {:.2}% | Max DD: {:.2}% | Trades: {} (Win Rate: {:.1}%)", 
                                        result.stats.return_pct, result.stats.max_drawdown_pct, result.stats.total_trades, result.stats.win_rate_pct);
                                }
                                Err(e) => {
                                    error!("❌ [DIAGNOSTIC BACKTEST] Failed to run: {}", e);
                                }
                            }
                        }
                    }
                }

                // Lắng nghe trạng thái tài khoản và vị thế
                Ok(acc_evt) = self.account_rx.recv() => {
                    self.execution_engine.on_account_event(&acc_evt).await;
                    let last_close = self.asset.get_candles_vec().last().map(|c| c.close).unwrap_or(0.0);
                    let bar_idx = self.processed_candles_count.saturating_sub(1);
                    self.sync_and_handle_closed_positions(bar_idx, last_close);
                }

                // Lắng nghe nến đồng bộ có Backpressure (MPSC - Walk-Forward / Fast Simulation)
                res = async {
                    if let Some(ref mut rx) = sync_rx {
                        rx.recv().await
                    } else {
                        std::future::pending().await
                    }
                }, if has_sync_rx => {
                    match res {
                        Some((candle, is_historical)) => {
                            if candle.symbol == self.symbol {
                                self.on_new_candle(candle, is_historical).await;
                            }
                        }
                        None => {
                            info!("ℹ️ [{}] sync_rx channel closed. Stopping AssetActor loop gracefully.", self.symbol);
                            break;
                        }
                    }
                }

                // Lắng nghe nến real-time từ Broadcast (Binance WebSocket - Live Trading)
                res = self.data_rx.recv(), if !has_sync_rx => {
                    match res {
                        Ok((candle, is_historical)) => {
                            if candle.symbol == self.symbol {
                                self.on_new_candle(candle, is_historical).await;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                            debug!("⚠️ [{}] AssetActor data_rx LAGGED! Dropped {} candles!", self.symbol, skipped);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            info!("ℹ️ [{}] data_rx channel closed. Stopping AssetActor loop.", self.symbol);
                            break;
                        }
                    }
                }
            }
        }

        self.update_state(AssetState::Stopped, "Actor đã dừng.").await;
        let last_price = self.asset.get_candles_vec().last().map(|c| c.close).unwrap_or(0.0);
        self.log_paper_report(last_price, "FINAL RUN SUMMARY");
        self.log_all_trades_report(last_price);
        self.log_final_summary(last_price);
        let gatekeeper_zones_json = self.strategy.as_ref().and_then(|s| s.get_gatekeeper_zones_json());
        let closed_trades = self.execution_engine.get_closed_trades();
        info!("🏁 Actor [{}] stopped.", self.symbol);
        ActorRunOutput {
            closed_trades,
            gatekeeper_zones_json,
        }
    }

    /// Áp dụng bộ DNA vào cả Strategy và helios_config với kiểm tra tính hợp lệ và số chiều an toàn tuyệt đối
    pub fn apply_dna(&mut self, dna_slice: &[f64], fitness: f64, context: &str) -> bool {
        let expected_dim = HeliosConfigV3::DNA_WIDTH;
        if dna_slice.len() != expected_dim {
            warn!(
                "⚠️ [{}] Bỏ qua DNA ({}) do không tương thích số chiều: {} gen != {} gen mong đợi! Giữ nguyên cấu hình an toàn.",
                self.symbol, context, dna_slice.len(), expected_dim
            );
            return false;
        }

        // Kiểm tra tính hợp lệ của số thực (chặn NaN / Inf - FLAW-7.5)
        for (idx, &val) in dna_slice.iter().enumerate() {
            if val.is_nan() || val.is_infinite() {
                warn!(
                    "⚠️ [{}] Bỏ qua DNA ({}) do chứa giá trị không hợp lệ (NaN/Inf) tại gen #{}: {}!",
                    self.symbol, context, idx, val
                );
                return false;
            }
        }

        if let Some(ref mut strategy) = self.strategy {
            strategy.update_from_dna(dna_slice);
        }
        self.helios_config.update_from_dna(dna_slice);
        // 🛡️ PA A1.5 & H-V3-27: Khóa bất biến tập trung cho bản sao helios_config (`Vi mô < Vĩ mô`, `KAMA short < long`)
        self.helios_config.enforce_invariants();
        // 🛡️ [TODO-AUDIT-NEW-32 / 5A-Clean]: Đồng bộ lại toàn bộ RuntimeMarketContext sau khi nạp DNA
        self.sync_runtime_market_context(0.0);
        let stop = &self.helios_config.risk_management.stop_management;
        let mr = &self.helios_config.macro_regime;
        let ind = &self.helios_config.indicators;
        let tac = &self.helios_config.tactical_sniper;
        info!(
            "✨ [{}] Áp dụng DNA thành công [{}]! (Fitness: {:.2}%, Dim: {})",
            self.symbol, context, fitness, dna_slice.len()
        );
        info!(
            "🧬 [ACTIVE DNA SNAPSHOT] BE(Trend:{:.2}R/Rev:{:.2}R) | LockR(Trend:{:.2}R/Rev:{:.2}R) | MaxLock: {:.0}% | ChaosTighten: {:.0}% | Stag: {:.0}m | Regime(ER>={:.2}, ADX>={:.1}, NATR>={:.2}x) | ChaosMax: {:.2} | Shock: OFF (OHLCV Soft-Lock)",
            stop.trend_be_trigger_r,
            stop.reversion_be_trigger_r,
            stop.trend_lock_r,
            stop.reversion_lock_r,
            stop.max_profit_lock_ratio * 100.0,
            stop.chaos_tighten_strength * 100.0,
            stop.max_stagnant_hold_mins,
            mr.min_trending_er,
            mr.min_trending_adx,
            mr.min_natr_friction_mult,
            mr.chaos_veto_threshold
        );
        info!(
            "🧬 [DNA INDICATORS] MacroTF: {} | NATR: {} | ADX: {} | KamaT: {}/{} | KamaR: {}/{} | BB: {}({}/{:.2}) | BBMom: {}({}/{:.2}) | AtrSL: Base({}) | AtrSig: {}({}) | MicroChaos: {} | PZ_T: {} | PZ_R: {} | VolZ: {} | Cooldown: {}",
            ind.macro_timeframe,
            ind.natr.period,
            ind.adx.period,
            ind.kama_trend.short_period,
            ind.kama_trend.long_period,
            ind.kama_reversal.short_period,
            ind.kama_reversal.long_period,
            ind.bbands.timeframe,
            ind.bbands.period,
            ind.bbands.nbdev,
            ind.bbands_momentum.timeframe,
            ind.bbands_momentum.period,
            ind.bbands_momentum.nbdev,
            ind.atr_sl.period,
            ind.atr_signal.timeframe,
            ind.atr_signal.period,
            ind.micro_chaos.period,
            ind.price_z_trend.lookback,
            ind.price_z_reversal.lookback,
            ind.vol_z_score.lookback,
            if stop.enable_re_entry_cooldown { "ON" } else { "OFF" }
        );
        info!(
            "🧬 [DNA SCANNERS] TPB(force:{:.3} dist:{:.2} inv:{:.2} maxZ:{:.2} clv:{:.2} sl:{:.2}) | MOM(volZ:{:.2} clv:{:.2} adv:{:.3} sqz:{:.2} ext:{:.2} sl:{:.2}) | RNG(sqz<={:.2} look:{} box:{:.2} dz:{:.2} clv:{:.2} volZ:{:.2} shk:{:.2} adv:{:.3} sl:{:.2}) | REV(Z:{:.2} disp:{:.2} rng:{:.2} volZ:{:.2} clv:{:.2} adv:{:.3} rr:{:.2} sl:{:.2}) | ABS(sqz:{:.2} volZ:{:.2} pctB:{:.3} w:{:.2} clv:{:.2} adv:{:.3} sl:{:.2})",
            tac.pullback.min_directional_force,
            tac.pullback.max_pullback_dist_atr,
            tac.pullback.invalidation_buffer_atr,
            tac.pullback.max_boundary_z,
            tac.pullback.min_clv,
            tac.pullback.struct_sl_buffer_atr,
            tac.momentum.vol_z_threshold,
            tac.momentum.min_clv,
            tac.momentum.max_adverse_force,
            tac.momentum.squeeze_threshold,
            tac.momentum.max_breakout_extension_atr,
            tac.momentum.struct_sl_buffer_atr,
            tac.range.max_squeeze_intensity,
            tac.range.box_lookback,
            tac.range.min_box_atr,
            tac.range.dead_zone_ratio,
            tac.range.min_clv,
            tac.range.breakout_vol_z,
            tac.range.box_shock_atr_threshold,
            tac.range.max_adverse_force,
            tac.range.struct_sl_buffer_atr,
            tac.reversal.z_score_threshold,
            tac.reversal.min_reversal_displacement,
            tac.reversal.min_climax_range_atr,
            tac.reversal.climax_vol_z_threshold,
            tac.reversal.min_reversal_clv,
            tac.reversal.max_adverse_force,
            tac.reversal.min_rr_ratio,
            tac.reversal.wick_sl_buffer_atr,
            tac.absorption.squeeze_threshold,
            tac.absorption.vol_z_threshold,
            tac.absorption.max_boundary_pct_b,
            tac.absorption.squeeze_weight,
            tac.absorption.min_clv,
            tac.absorption.max_adverse_force,
            tac.absorption.struct_sl_buffer_atr
        );
        true
    }

    /// Tải cấu hình DNA tốt nhất từ SQLite
    pub async fn load_best_params(&mut self) -> Result<(), BotError> {
        info!("🧬 [{}] Searching for best DNA in DB...", self.symbol);
        if let Some(optimized) = self.strategy_repo.get_best_dna(&self.symbol, &self.strategy_id).await? {
            if self.apply_dna(&optimized.dna, optimized.fitness, "DB Best DNA") {
                return Ok(());
            } else {
                warn!("⚠️ [{}] DNA trong DB không tương thích số chiều. Bỏ qua và sử dụng cấu hình mặc định.", self.symbol);
                return Ok(());
            }
        }
        warn!("⚠️ [{}] No saved DNA found. Using default parameters.", self.symbol);
        Ok(())
    }

    /// Cập nhật trạng thái và bắn event ra EventBus
    pub async fn update_state(&mut self, new_state: AssetState, reason: &str) {
        self.state = new_state.clone();
        let update = StatusUpdate {
            symbol: self.symbol.clone(),
            state: new_state,
            message: reason.to_string(),
        };
        let _ = self.status_tx.send(update).await;
    }

    /// Cập nhật bộ DNA cho chiến thuật hiện tại
    pub fn update_strategy_dna(&mut self, dna: &[f64]) {
        self.apply_dna(dna, 0.0, "Manual / Forward Test Update");
    }

    /// Kiểm tra và cập nhật DNA từ Receiver nếu có tín hiệu mới từ Re-Optimizer (3 trạng thái - Guard 9)
    pub fn check_and_update_dna(&mut self) {
        if self.dna_rx.has_changed().unwrap_or(false) {
            let dna_state = self.dna_rx.borrow_and_update().clone();
            match dna_state {
                DnaChannelState::Pending => {}
                DnaChannelState::FlatDefense => {
                    self.is_flat_defense = true;
                    self.pending_dna = None;
                    warn!(
                        "🛡️ [FLAT DEFENSE ACTIVATED] Symbol: {} | WFE Gate rejected all Top-K candidates -> \
                        Blocking new Buy/Sell entries until next Active DNA! Existing positions remain managed.",
                        self.symbol
                    );
                }
                DnaChannelState::Active(dna) => {
                    if self.is_flat_defense {
                        self.is_flat_defense = false;
                        info!(
                            "✅ [FLAT DEFENSE CLEARED] Symbol: {} | Received Active DNA -> Resuming entries.",
                            self.symbol
                        );
                    }
                    if let Some(pos) = self.execution_engine.get_position() {
                        let side_str = if pos.position_amt > 0.0 { "LONG" } else { "SHORT" };
                        let current_bars = self.processed_candles_count.saturating_sub(pos.live_entry_bar);
                        warn!(
                            "🔒 [LOCK DNA ON ACTIVE TRADE] Symbol: {} | Active Position: {} @ {:.2} (Age: {} bars) \
                            | Postponing DNA update (Fitness: {:.2}%) until position closes! Storing in pending_dna.",
                            self.symbol, side_str, pos.entry_price, current_bars, dna.fitness
                        );
                        self.pending_dna = Some(dna);
                    } else if self.apply_dna(&dna.dna, dna.fitness, "Re-Optimizer Check") {
                        self.pending_dna = None;
                    }
                }
            }
        }
    }

    /// Xử lý đồng bộ dữ liệu lịch sử đến mốc thời gian cụ thể
    pub async fn handle_initial_sync_until(&mut self, until_ts: i64) -> Result<(), BotError> {
        self.initial_sync_until = Some(until_ts);
        self.sync_history().await
    }

    /// Xuất báo cáo hiệu suất Paper Trading tích lũy
    pub fn log_paper_report(&self, current_price: f64, time_label: &str) {
        self.execution_engine.log_paper_report(current_price, time_label);
    }

    /// Xuất báo cáo danh sách tất cả các lệnh đã thực hiện của Paper Trading
    pub fn log_all_trades_report(&self, current_price: f64) {
        self.execution_engine.log_all_trades_report(current_price);
    }

    /// Xuất báo cáo tổng kết toàn diện 100% lịch sử giao dịch khi kết thúc phiên
    pub fn log_final_summary(&self, current_price: f64) {
        self.execution_engine.log_final_summary(current_price);
        if let Some(summary) = self.strategy.as_ref().and_then(|s| s.get_defense_summary()) {
            info!(target: "quant_telemetry", "\n{}", summary);
        }
    }

    /// Xử lý đồng bộ dữ liệu nến lịch sử vào bộ nhớ (Rolling Buffer)
    pub async fn sync_history(&mut self) -> Result<(), BotError> {
        let now = Utc::now().timestamp_millis();
        let target_sync_ts = self.initial_sync_until.unwrap_or(now);
        let sync_days = self.config.historical_sync_days.max(1) as i64;
        let start_time = target_sync_ts - (sync_days * 24 * 60 * 60 * 1000); // Lấy theo historical_sync_days được cấu hình

        info!("📥 [{}] Syncing history until timestamp {} into Rolling Buffer...", self.symbol, target_sync_ts);
        
        let candles = self.candle_repo.get_candles_by_range(&self.symbol, start_time, target_sync_ts).await?;
        let count = candles.len();
        for candle in candles {
            self.asset.push_candle(candle);
        }
        self.processed_candles_count = self.asset.get_candles_vec().len();

        info!("✅ [{}] Synchronized {} historical 1m candles into Rolling Buffer (Total buffer: {}).", 
            self.symbol, count, self.asset.get_candles_vec().len());
        Ok(())
    }

    pub async fn on_new_candle(&mut self, candle: Candle, is_historical: bool) {
        debug!("📬 [{}] Received new candle: {} (historical: {})", self.symbol, candle.timestamp, is_historical);
        
        // 1. Đẩy vào Rolling Buffer (Trí nhớ 30 ngày)
        self.asset.push_candle(candle.clone());
        self.processed_candles_count = self.processed_candles_count.saturating_add(1);

        let current_close = candle.close;

        // 2. Lưu nến vào Database nếu không phải nến lịch sử
        if !is_historical {
            if let Err(e) = self.candle_repo.save_candle(candle.clone()).await {
                error!("❌ [{}] Failed to save candle: {}", self.symbol, e);
            }
        }

        // 3. Nếu đang ở trạng thái Trading, thực thi chiến lược
        if self.state == AssetState::Trading {
            // 0. Đồng bộ AccountEvent dồn đọng từ WebSocket/sàn trước khi xử lý nến mới
            while let Ok(acc_evt) = self.account_rx.try_recv() {
                self.execution_engine.on_account_event(&acc_evt).await;
            }

            let full_buffer = self.asset.get_candles_vec();
            let live_position = self.execution_engine.get_position();
            let current_bar_idx = self.processed_candles_count.saturating_sub(1);
            
            // Cắt nến bộ nhớ: Đảm bảo cửa sổ luôn chứa nến mở vị thế (live_entry_bar) và padding an toàn
            let max_mem = if let Some(ref pos) = live_position {
                let pos_age = current_bar_idx.saturating_sub(pos.live_entry_bar);
                self.config.max_live_mem_candles.max(pos_age + self.config.buffer_padding_bars)
            } else {
                self.config.max_live_mem_candles
            };

            let slice_start = full_buffer.len().saturating_sub(max_mem);
            let rolling_buffer = &full_buffer[slice_start..];

            // BƯỚC 3.1: Quét nến real-time cho ExecutionEngine (Paper Trader tự kiểm tra Trailing SL/TP tại đây)
            let prev_side_before = self.execution_engine.get_position().map(|p| if p.position_amt > 0.0 { "LONG" } else { "SHORT" }.to_string());
            let _ = self.execution_engine.on_candle_ctx(&candle, current_bar_idx).await;
            let closed_intra_candle = self.sync_and_handle_closed_positions(current_bar_idx, current_close);
            let pos_after = self.execution_engine.get_position();

            // BƯỚC 3.2: Lấy số dư vốn thực tế và trạng thái vị thế mới nhất
            let current_equity = self.execution_engine.get_equity();
            let current_position = pos_after.clone();

            // 🛡️ [E-V2-07]: Nếu đang Flat và ngân sách không đủ min_notional (budget * margin_pct * leverage < min_notional),
            // phát cảnh báo rõ ràng cho người dùng & chuyển sang trạng thái Observing (dừng mở lệnh mới, tuyệt đối không nâng size).
            if current_position.is_none() {
                if let Some((planned_notional, required_min)) = self.check_insufficient_budget_for_entry(current_close) {
                    if !self.is_insufficient_budget_halted {
                        self.is_insufficient_budget_halted = true;
                        let msg = format!(
                            "Ngân sách dự kiến (${:.2} với cọc {:.1}% x {:.1}x) thấp hơn mức tối thiểu sàn (${:.2}). Dừng mở lệnh mới (không tự nâng size).",
                            planned_notional,
                            self.max_capital_pct * 100.0,
                            self.helios_config.risk_management.risk_base.leverage,
                            required_min
                        );
                        error!("🚨 [INSUFFICIENT BUDGET - ENTRY HALTED] Symbol: {} | {}", self.symbol, msg);
                        self.update_state(AssetState::Observing, &msg).await;
                    }
                    return;
                }
            }

            // BƯỚC 3.3: Gọi HeliosBridge::evaluate_live_tick để đánh giá tín hiệu và dời Trailing SL cho nến tiếp theo
            if let Some(ref mut strategy) = self.strategy {
                let actions = HeliosBridge::evaluate_live_tick(
                    &self.symbol,
                    rolling_buffer,
                    slice_start,
                    current_position.as_ref(),
                    strategy.as_mut(),
                    current_equity,
                    self.last_closed_trade_for_bridge.as_ref(),
                );
                self.last_closed_trade_for_bridge = None;

                // 🛡️ BƯỚC 2: CHỐT CHẶN FLAT DEFENSE, INSUFFICIENT BUDGET, REVENGE RE-ENTRY & COOLDOWN GUARD
                let mut valid_actions = Vec::new();
                let mut suppressed_by_actor = false;
                let mut insufficient_budget_notice: Option<String> = None;

                for action in actions {
                    match &action {
                        Action::Buy { .. } | Action::Sell { .. } => {
                            // TẦNG 0A (Guard 9): CHẶN TUYỆT ĐỐI MỞ LỆNH MỚI KHI ĐANG Ở FLAT DEFENSE
                            if self.is_flat_defense {
                                warn!(
                                    "🛡️ [FLAT DEFENSE VETO] Symbol: {} | Action {:?} BLOCKED (WFE FlatDefense đang kích hoạt)!",
                                    self.symbol, action
                                );
                                suppressed_by_actor = true;
                                continue;
                            }

                            // TẦNG 0B ([E-V2-07]): CHẶN MỞ LỆNH KHI KHÔNG ĐỦ KINH PHÍ TỐI THIỂU (TUYỆT ĐỐI KHÔNG NÂNG SIZE)
                            if let Some((planned_notional, required_min)) = self.check_insufficient_budget_for_entry(current_close) {
                                let msg = format!(
                                    "Ngân sách dự kiến (${:.2} với cọc {:.1}% x {:.1}x) thấp hơn mức tối thiểu sàn (${:.2}). Dừng mở lệnh mới (không tự nâng size).",
                                    planned_notional,
                                    self.max_capital_pct * 100.0,
                                    self.helios_config.risk_management.risk_base.leverage,
                                    required_min
                                );
                                error!("🚨 [INSUFFICIENT BUDGET VETO] Symbol: {} | Action {:?} BLOCKED! {}", self.symbol, action, msg);
                                self.is_insufficient_budget_halted = true;
                                if current_position.is_none() {
                                    insufficient_budget_notice = Some(msg);
                                }
                                suppressed_by_actor = true;
                                continue;
                            }

                            // TẦNG 1: CẤM TUYỆT ĐỐI MỞ LỆNH TRÊN CÙNG CÂY NẾN VỪA ĐÓNG VỊ THẾ (No Same-Bar Re-entry)
                            if closed_intra_candle {
                                let prev_side = prev_side_before.as_deref().unwrap_or("UNKNOWN");
                                warn!(
                                    "🛡️ [REVENGE RE-ENTRY BLOCKED] Symbol: {} | Position {} was closed intra-candle at bar_idx {} -> SUPPRESSED new order {:?} on the SAME candle!",
                                    self.symbol, prev_side, current_bar_idx, action
                                );
                                suppressed_by_actor = true;
                                continue;
                            }

                            // TẦNG 2: CẦU DAO BẢO VỆ TÀI KHOẢN (Pure TTL Circuit Breaker)
                            let stop_cfg = &self.helios_config.risk_management.stop_management;

                            if self.cooldown_guard.should_veto(current_bar_idx, stop_cfg.enable_re_entry_cooldown) {
                                let remaining = self.cooldown_guard.locked_until_bar.saturating_sub(current_bar_idx);
                                warn!(
                                    "🛡️ [ENGINE COOLDOWN VETO] Symbol: {} | Action {:?} BLOCKED by Circuit Breaker! \
                                    Locked until bar_idx: {} (Remaining: {} bars) | Streak: {}",
                                    self.symbol, action, self.cooldown_guard.locked_until_bar, remaining, self.cooldown_guard.consecutive_losses
                                );
                                suppressed_by_actor = true;
                                continue;
                            }

                            valid_actions.push(action);
                        }
                        _ => {
                            valid_actions.push(action);
                        }
                    }
                }
                
                if !valid_actions.is_empty() {
                    debug!("🎯 [{}] Executing {} valid actions on candle {}!", self.symbol, valid_actions.len(), current_close);
                    for action in valid_actions {
                        match self.execution_engine.execute_action_ctx(&action, current_close, candle.timestamp, current_bar_idx).await {
                            Ok(OrderExecutionOutcome::Executed) => {
                                // 🎯 QUANT DECISION TELEMETRY: Xuất thẻ kiểm toán quyết định / cảnh báo Gatekeeper / Heartbeat
                                // cho mọi action thực thi thành công (bao gồm cả UpdateSlTp và Close).
                                if let Some(card) = self.strategy.as_mut().and_then(|s| s.take_decision_telemetry()) {
                                    info!(target: "quant_telemetry", "\n{}", card);
                                }
                            }
                            Ok(OrderExecutionOutcome::Vetoed { reason }) => {
                                warn!(
                                    "🛡️ [EXECUTION VETO] Symbol: {} | Action {:?} bị chặn bởi AssetSpec/Execution: {}",
                                    self.symbol, action, reason
                                );
                                // Xả sạch telemetry buffer tránh in ORDER APPROVED giả hoặc rò sang nến sau
                                let _ = self.strategy.as_mut().and_then(|s| s.take_decision_telemetry());
                            }
                            Err(e) => {
                                error!("❌ [{}] Lỗi thực thi action {:?}: {:?}", self.symbol, action, e);
                                let _ = self.strategy.as_mut().and_then(|s| s.take_decision_telemetry());
                            }
                        }
                    }
                } else {
                    // 🛡️ QUANT DECISION TELEMETRY: Xuất Thẻ Đỏ VETO hoặc cảnh báo Chuyển đổi trạng thái bão nếu có.
                    // Luôn gọi take_decision_telemetry() để xả sạch buffer (tránh rò sang nến sau),
                    // nhưng KHÔNG in thẻ ORDER APPROVED giả nếu lệnh đã bị Actor chặn (REVENGE / COOLDOWN).
                    if let Some(card) = self.strategy.as_mut().and_then(|s| s.take_decision_telemetry()) {
                        if !suppressed_by_actor {
                            info!(target: "quant_telemetry", "\n{}", card);
                        }
                    }
                    debug!("🧠 [{}] Strategy evaluated. No actions executed on close {}.", self.symbol, current_close);
                }

                if let Some(msg) = insufficient_budget_notice {
                    self.update_state(AssetState::Observing, &msg).await;
                }
            }

            // Đồng bộ AccountEvent vừa phát ra ngay lập tức
            while let Ok(acc_evt) = self.account_rx.try_recv() {
                self.execution_engine.on_account_event(&acc_evt).await;
            }

            // Đồng bộ hóa trạng thái vị thế sau khi thực thi Action (Strategy ClosePosition / Sàn)
            self.sync_and_handle_closed_positions(current_bar_idx, current_close);
        }
    }

    /// Thanh lý khẩn cấp toàn bộ vị thế đang mở và hủy các lệnh Algo SL treo trước khi dừng Actor
    pub async fn emergency_liquidate_position(&mut self, reason: &str) {
        if let Some(pos) = self.execution_engine.get_position() {
            let current_price = self.asset
                .get_candles_vec()
                .last()
                .map(|c| c.close)
                .unwrap_or(pos.entry_price);

            warn!(
                "🚨 [{}] EMERGENCY CLOSE ({}): Liquidating active position (Amt: {:.4}, Entry: {:.2}) @ price {:.2}",
                self.symbol, reason, pos.position_amt, pos.entry_price, current_price
            );

            let action = Action::ClosePosition { portion: 1.0 };
            match self.execution_engine.execute_action(&action, current_price).await {
                Ok(OrderExecutionOutcome::Executed) => {
                    info!("✅ [{}] Emergency close action dispatched successfully.", self.symbol);
                }
                Ok(OrderExecutionOutcome::Vetoed { reason }) => {
                    warn!("🛡️ [{}] Emergency close bị Veto: {}", self.symbol, reason);
                }
                Err(e) => {
                    error!("❌ [{}] Failed to execute emergency close: {:?}", self.symbol, e);
                }
            }
        } else {
            info!("ℹ️ [{}] Emergency stop requested but position is already Flat.", self.symbol);
        }
    }

    async fn handle_emergency(&mut self, cmd: EmergencyCmd) -> bool {
        match cmd {
            EmergencyCmd::PanicCloseAll | EmergencyCmd::SystemShutdown => {
                warn!("🚨 [{}] PANIC / SYSTEM SHUTDOWN RECEIVED! Liquidating active positions...", self.symbol);
                self.emergency_liquidate_position("PANIC / SYSTEM SHUTDOWN").await;
                self.update_state(AssetState::Stopped, "Panic / System Shutdown executed").await;
                true
            }
            EmergencyCmd::StopAsset(s) if s == self.symbol => {
                info!("🛑 [{}] Stop requested for this asset. Liquidating active positions...", self.symbol);
                self.emergency_liquidate_position("STOP ASSET").await;
                self.update_state(AssetState::Stopped, "Stop requested").await;
                true
            }
            _ => false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::paper_trader::ExitReason;

    #[test]
    fn test_calculate_exponential_cooldown_with_hard_cap_45() {
        // Base bars = 15, Max Cap = 45
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(15, 0, 45), 0);
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(15, 1, 45), 15);
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(15, 2, 45), 30);
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(15, 3, 45), 45); // Chặn cứng tại Cap 45
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(15, 4, 45), 45); // Vẫn ở Cap 45
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(15, 10, 45), 45); // Không bao giờ vượt quá 45 bars

        // Base bars = 20, Max Cap = 60
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(20, 1, 60), 20);
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(20, 2, 60), 40);
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(20, 3, 60), 60);

        // Edge case: base_bars = 0
        assert_eq!(EngineCooldownGuard::calculate_exponential_cooldown(0, 5, 45), 0);
    }

    #[test]
    fn test_should_veto_pure_ttl() {
        let guard = EngineCooldownGuard {
            locked_until_bar: 100,
            consecutive_losses: 2,
        };

        // 1. Đang trong thời gian phạt (current_bar < locked_until_bar): Bị Veto
        assert!(
            guard.should_veto(95, true),
            "Bar 95 < 100 phải bị VETO!"
        );

        // 2. Chạm đúng mốc hết hạn (current_bar == locked_until_bar): Mở khóa
        assert!(
            !guard.should_veto(100, true),
            "Bar 100 >= 100 phải được MỞ KHÓA!"
        );

        // 3. Sau thời gian phạt (current_bar > locked_until_bar): Mở khóa
        assert!(
            !guard.should_veto(105, true),
            "Bar 105 > 100 phải được MỞ KHÓA!"
        );

        // 4. Khi enable_cooldown = false: Luôn mở khóa
        assert!(
            !guard.should_veto(95, false),
            "Khi enable_cooldown = false, không bao giờ được VETO!"
        );
    }

    #[test]
    fn test_pure_ttl_unlock_no_deadlock() {
        // Mô phỏng VULN-AA-09: kiểm tra tính bảo đảm không bị deadlock vĩnh viễn
        let guard = EngineCooldownGuard {
            locked_until_bar: 50,
            consecutive_losses: 3,
        };

        // Qua 50 bars, bảo đảm 100% được mở khóa bất kể giá thị trường
        assert!(!guard.should_veto(50, true));
        assert!(!guard.should_veto(51, true));
    }

    #[test]
    fn test_true_be_classification_logic() {
        let friction = 0.0014; // Chuẩn Crypto Futures mặc định (2 * (0.04% fee + 0.03% slippage))

        // Kịch bản A: Lệnh dính TrailingStopLoss ở sát Entry, lỗ nhẹ phí sàn (-0.09% giá)
        // Bất biến ở Spot 1x, Futures 20x lẫn 100x!
        let raw_ret_a = compute_price_return(true, 100.0, 100.05); // +0.05% giá
        let net_ret_a = raw_ret_a - friction; // -0.09% > -0.28% (2 * friction)
        assert!(
            EngineCooldownGuard::is_true_break_even(false, Some(ExitReason::TrailingStopLoss), net_ret_a, friction),
            "Phải nhận diện là True Break-Even bất biến theo đòn bẩy!"
        );

        // Kịch bản B: Lệnh dính HardStopLoss dù nhỏ hay lớn -> TUYỆT ĐỐI KHÔNG phải True BE
        assert!(
            !EngineCooldownGuard::is_true_break_even(false, Some(ExitReason::HardStopLoss), -0.001, friction),
            "HardStopLoss tuyệt đối không được coi là True BE!"
        );

        // Kịch bản C: Lỗ cấu trúc -0.8% giá (Spot 1x chỉ là -0.8% ROE, nhưng thực chất thua cấu trúc > 2*friction)
        assert!(
            !EngineCooldownGuard::is_true_break_even(false, Some(ExitReason::TrailingStopLoss), -0.008, friction),
            "Lỗ cấu trúc -0.8% giá trên Spot 1x phải bị phạt Streak, không được coi là True BE!"
        );

        // Kịch bản D: Lệnh thắng ròng -> Không phải True BE
        assert!(
            !EngineCooldownGuard::is_true_break_even(true, Some(ExitReason::TrailingStopLoss), 0.005, friction),
            "Lệnh thắng ròng phải đi nhánh reset streak!"
        );
    }

    #[test]
    fn test_compute_price_return_subcent_tokens_and_guards() {
        // Token mệnh giá siêu nhỏ ($0.000001) tăng +5% lên $0.00000105 (lỗi cũ .max(1e-5) sẽ tính ra +0.5%!)
        let long_ret = compute_price_return(true, 0.000001, 0.00000105);
        assert!((long_ret - 0.05).abs() < 1e-12, "Long sub-cent return phải đúng 5%, thực tế {}", long_ret);

        let short_ret = compute_price_return(false, 0.000001, 0.00000095);
        assert!((short_ret - 0.05).abs() < 1e-12, "Short sub-cent return phải đúng 5%, thực tế {}", short_ret);

        // Guard chống 0 / âm / NaN
        assert_eq!(compute_price_return(true, 0.0, 100.0), 0.0);
        assert_eq!(compute_price_return(true, f64::NAN, 100.0), 0.0);
        assert_eq!(compute_price_return(true, 100.0, f64::INFINITY), 0.0);
    }

    #[test]
    fn test_cooldown_b1_disabled_by_default() {
        let stop_cfg = helios::config::risk::RiskStopParams::default();
        assert!(
            !stop_cfg.enable_re_entry_cooldown,
            "Cooldown B1: mặc định phải TẮT (false) để đánh giá Walk-Forward 5 Scanner độc lập!"
        );
        let guard = EngineCooldownGuard {
            locked_until_bar: 999,
            consecutive_losses: 5,
        };
        assert!(!guard.should_veto(10, stop_cfg.enable_re_entry_cooldown));
    }

    #[test]
    fn test_monotonic_sequence_counter_cooldown_saturated_buffer() {
        // Mô phỏng TODO-ACT-01: Bộ đệm đã bão hòa ở ngưỡng 43,200 nến
        let mut processed_candles_count: usize = 43_200;
        let mut guard = EngineCooldownGuard::default();

        // Lệnh bị dính StopLoss tại cây nến 43,199 (current_bar_idx = processed_candles_count - 1)
        let current_bar_idx: usize = processed_candles_count.saturating_sub(1); // 43,199
        let cooldown_penalty: usize = 15;
        guard.locked_until_bar = current_bar_idx + cooldown_penalty; // 43,214

        // Tại các cây nến tiếp theo trong thời gian phạt: VETO phải chặn
        for _ in 0..15 {
            processed_candles_count += 1;
            let bar_idx = processed_candles_count.saturating_sub(1);
            if bar_idx < guard.locked_until_bar {
                assert!(guard.should_veto(bar_idx, true), "Phải chặn vào lệnh khi chưa hết cooldown");
            }
        }

        // Cây nến thứ 16 sau lệnh thua: bar_idx = 43,214 -> guard mở khóa hoàn toàn
        let unlock_bar_idx = processed_candles_count.saturating_sub(1);
        assert_eq!(unlock_bar_idx, 43_214);
        assert!(!guard.should_veto(unlock_bar_idx, true), "Cooldown phải tự giải phóng sau 15 nến!");
    }

    #[test]
    fn test_pos_age_calculation_monotonic_counter_saturated_buffer() {
        // Mô phỏng TODO-ACT-01: Tính tuổi vị thế khi buffer ohlcv đã bão hòa 43,200
        let buffer_len_capped: usize = 43_200;
        let mut processed_candles_count: usize = 50_000;

        // Vị thế được mở tại bar_idx = 50,000
        let live_entry_bar: usize = processed_candles_count;

        // Trôi qua 120 nến mới trong khi buffer ohlcv vẫn bị trần ở 43,200
        processed_candles_count += 120;
        let current_bar_idx: usize = processed_candles_count.saturating_sub(1); // 50,119

        // Logic cũ (lỗi): buffer_len_capped.saturating_sub(live_entry_bar) -> 43,200 - 50,000 = 0
        let old_broken_age = buffer_len_capped.saturating_sub(live_entry_bar);
        assert_eq!(old_broken_age, 0, "Logic cũ bị bug bóp nghẹt pos_age về 0!");

        // Logic mới (chuẩn): current_bar_idx.saturating_sub(live_entry_bar) -> 50,119 - 50,000 = 119
        let new_fixed_age = current_bar_idx.saturating_sub(live_entry_bar);
        assert_eq!(new_fixed_age, 119, "Logic mới phản ánh chuẩn xác 119 nến đã trôi qua!");
    }

    // =========================================================================
    // 🛡️ TODO-STAB-07: Unit Tests Cầu Dao Khẩn Cấp & Thanh Lý Vị Thế An Toàn
    // =========================================================================

    #[derive(Default)]
    struct MockExecutionEngine {
        position: Option<LivePositionState>,
        executed_actions: Vec<Action>,
    }

    #[async_trait::async_trait]
    impl ExecutionEngine for MockExecutionEngine {
        async fn execute_action(&mut self, action: &Action, _current_price: f64) -> Result<OrderExecutionOutcome, BotError> {
            self.executed_actions.push(action.clone());
            if let Action::ClosePosition { .. } = action {
                self.position = None;
            }
            Ok(OrderExecutionOutcome::Executed)
        }

        async fn on_candle(&mut self, _candle: &Candle) -> Result<(), BotError> {
            Ok(())
        }

        fn get_equity(&self) -> f64 {
            1000.0
        }

        fn get_position(&self) -> Option<LivePositionState> {
            self.position.clone()
        }

        async fn on_account_event(&mut self, _event: &AccountEvent) {}
    }

    fn create_test_actor(
        symbol: &str,
        position: Option<LivePositionState>,
    ) -> (AssetActor, mpsc::Receiver<StatusUpdate>) {
        let store = Arc::new(crate::data_engine::sqlite_impl::SqliteStore::new(":memory:").unwrap());
        let candle_repo: Arc<dyn CandleRepository> = store.clone();
        let strategy_repo: Arc<dyn StrategyRepository> = store;

        let (_dna_tx, dna_rx) = tokio::sync::watch::channel(DnaChannelState::Pending);
        let (data_tx, _) = broadcast::channel(16);
        let (_emergency_tx, emergency_rx) = mpsc::channel(16);
        let (status_tx, status_rx) = mpsc::channel(16);
        let (_account_tx, account_rx) = broadcast::channel(16);
        let config = EngineConfig::default();

        let mock_engine = Box::new(MockExecutionEngine {
            position,
            executed_actions: Vec::new(),
        });

        let actor = AssetActor::new(
            symbol.to_string(),
            "HELIOS_V3".to_string(),
            candle_repo,
            strategy_repo,
            dna_rx,
            data_tx,
            emergency_rx,
            status_tx,
            account_rx,
            mock_engine,
            config,
        );

        (actor, status_rx)
    }

    #[tokio::test]
    async fn test_handle_emergency_panic_close_all_liquidates_position() {
        let pos = LivePositionState {
            symbol: "BTCUSDT".to_string(),
            position_amt: 0.5,
            entry_price: 50_000.0,
            entry_timestamp: 1000,
            live_entry_bar: 10,
            initial_sl_price: Some(49_000.0),
            current_sl_price: Some(49_000.0),
            current_tp_price: None,
            opening_playbook_tag: Some("TREND_PB".to_string()),
            highest_favorable_price: 50_500.0,
            peak_timestamp: 1050,
        };

        let (mut actor, mut status_rx) = create_test_actor("BTCUSDT", Some(pos));
        assert!(actor.execution_engine.get_position().is_some());

        let stopped = actor.handle_emergency(EmergencyCmd::PanicCloseAll).await;
        assert!(stopped, "PanicCloseAll phải trả về true để thoát Actor loop");
        assert!(actor.execution_engine.get_position().is_none(), "Vị thế phải được thanh lý hoàn toàn (Zero Orphaned Position)!");
        assert_eq!(actor.state, AssetState::Stopped);

        let status = status_rx.try_recv().expect("Phải bắn status update lên EventBus");
        assert_eq!(status.state, AssetState::Stopped);
    }

    #[tokio::test]
    async fn test_handle_emergency_stop_asset_matching_symbol() {
        let pos = LivePositionState {
            symbol: "ETHUSDT".to_string(),
            position_amt: -2.0,
            entry_price: 3_000.0,
            entry_timestamp: 1000,
            live_entry_bar: 5,
            initial_sl_price: Some(3_100.0),
            current_sl_price: Some(3_100.0),
            current_tp_price: None,
            opening_playbook_tag: Some("REVERSAL".to_string()),
            highest_favorable_price: 2_950.0,
            peak_timestamp: 1030,
        };

        let (mut actor, mut status_rx) = create_test_actor("ETHUSDT", Some(pos));
        let stopped = actor.handle_emergency(EmergencyCmd::StopAsset("ETHUSDT".to_string())).await;
        assert!(stopped, "StopAsset với symbol khớp phải trả về true");
        assert!(actor.execution_engine.get_position().is_none(), "Vị thế phải được thanh lý khi StopAsset khớp symbol");
        assert_eq!(actor.state, AssetState::Stopped);

        let status = status_rx.try_recv().expect("Phải bắn status update lên EventBus");
        assert_eq!(status.state, AssetState::Stopped);
    }

    #[tokio::test]
    async fn test_handle_emergency_stop_asset_mismatched_symbol_ignored() {
        let pos = LivePositionState {
            symbol: "BTCUSDT".to_string(),
            position_amt: 0.5,
            entry_price: 50_000.0,
            entry_timestamp: 1000,
            live_entry_bar: 10,
            initial_sl_price: Some(49_000.0),
            current_sl_price: Some(49_000.0),
            current_tp_price: None,
            opening_playbook_tag: Some("TREND_PB".to_string()),
            highest_favorable_price: 50_500.0,
            peak_timestamp: 1050,
        };

        let (mut actor, mut status_rx) = create_test_actor("BTCUSDT", Some(pos));
        let stopped = actor.handle_emergency(EmergencyCmd::StopAsset("SOLUSDT".to_string())).await;
        assert!(!stopped, "StopAsset với symbol khác KHÔNG được làm dừng Actor hiện tại!");
        assert!(actor.execution_engine.get_position().is_some(), "Vị thế phải được giữ nguyên vẹn!");
        assert_ne!(actor.state, AssetState::Stopped);
        assert!(status_rx.try_recv().is_err(), "Không được bắn status update Stopped!");
    }

    #[tokio::test]
    async fn test_handle_emergency_system_shutdown() {
        let pos = LivePositionState {
            symbol: "BNBUSDT".to_string(),
            position_amt: 10.0,
            entry_price: 600.0,
            entry_timestamp: 1000,
            live_entry_bar: 2,
            initial_sl_price: Some(580.0),
            current_sl_price: Some(580.0),
            current_tp_price: None,
            opening_playbook_tag: Some("ABSORPTION".to_string()),
            highest_favorable_price: 610.0,
            peak_timestamp: 1020,
        };

        let (mut actor, mut status_rx) = create_test_actor("BNBUSDT", Some(pos));
        let stopped = actor.handle_emergency(EmergencyCmd::SystemShutdown).await;
        assert!(stopped, "SystemShutdown phải trả về true để dừng Actor");
        assert!(actor.execution_engine.get_position().is_none(), "Vị thế phải được thanh lý khi SystemShutdown!");
        assert_eq!(actor.state, AssetState::Stopped);

        let status = status_rx.try_recv().expect("Phải bắn status update");
        assert_eq!(status.state, AssetState::Stopped);
    }

    #[tokio::test]
    async fn test_handle_emergency_flat_position_transitions_cleanly() {
        let (mut actor, mut status_rx) = create_test_actor("BTCUSDT", None);
        assert!(actor.execution_engine.get_position().is_none());

        let stopped = actor.handle_emergency(EmergencyCmd::PanicCloseAll).await;
        assert!(stopped, "PanicCloseAll khi Flat vẫn phải dừng Actor an toàn");
        assert_eq!(actor.state, AssetState::Stopped);

        let status = status_rx.try_recv().expect("Phải bắn status update Stopped");
        assert_eq!(status.state, AssetState::Stopped);
    }

    #[tokio::test]
    async fn test_sync_runtime_market_context_propagates_to_strategy() {
        use std::sync::{Arc, Mutex};
        use ferro_trade::optimizer::params::ParamValue;
        use ferro_trade::strategy::{InitContext, TickContext};

        struct RecordingStrategy {
            captured: Arc<Mutex<Option<RuntimeMarketContext>>>,
        }
        impl Strategy for RecordingStrategy {
            fn new(_params: &std::collections::HashMap<String, ParamValue>) -> Self {
                Self { captured: Arc::new(Mutex::new(None)) }
            }
            fn init(&mut self, _ctx: &mut InitContext) {}
            fn next(&mut self, _tick: &mut TickContext) {}
            fn update_market_context(&mut self, ctx: &RuntimeMarketContext) {
                *self.captured.lock().unwrap() = Some(*ctx);
            }
        }

        let captured = Arc::new(Mutex::new(None));
        let strat = Box::new(RecordingStrategy { captured: captured.clone() });
        let (actor, _status_rx) = create_test_actor("BTCUSDT", None);
        let mut actor = actor.with_strategy(strat);
        actor.sync_runtime_market_context(90_000.0);

        let ctx = captured.lock().unwrap().expect("with_strategy & sync_runtime_market_context phải đẩy RuntimeMarketContext vào strategy!");
        assert!(ctx.leverage.unwrap_or(0.0) >= 1.0);
        assert!(ctx.taker_fee_rate.is_some());
        assert_eq!(ctx.max_capital_pct, Some(0.10), "Mặc định phải truyền max_capital_pct = 0.10 sang Helios");

        let mut actor = actor.with_max_capital_pct(0.25);
        actor.sync_runtime_market_context(90_000.0);
        let ctx2 = captured.lock().unwrap().expect("Phải cập nhật max_capital_pct mới");
        assert_eq!(ctx2.max_capital_pct, Some(0.25), "Phải truyền đúng max_capital_pct người dùng chọn");
    }

    #[tokio::test]
    async fn test_guard9_flat_defense_toggles_cleanly_via_dna_channel() {
        let store = Arc::new(crate::data_engine::sqlite_impl::SqliteStore::new(":memory:").unwrap());
        let candle_repo: Arc<dyn CandleRepository> = store.clone();
        let strategy_repo: Arc<dyn StrategyRepository> = store;

        let (dna_tx, dna_rx) = tokio::sync::watch::channel(DnaChannelState::Pending);
        let (data_tx, _) = broadcast::channel(16);
        let (_emergency_tx, emergency_rx) = mpsc::channel(16);
        let (status_tx, _status_rx) = mpsc::channel(16);
        let (_account_tx, account_rx) = broadcast::channel(16);
        let mock_engine = Box::new(MockExecutionEngine::default());

        let mut actor = AssetActor::new(
            "ETHUSDT".to_string(),
            "HELIOS_V3".to_string(),
            candle_repo,
            strategy_repo,
            dna_rx,
            data_tx,
            emergency_rx,
            status_tx,
            account_rx,
            mock_engine,
            EngineConfig::default(),
        );
        assert!(!actor.is_flat_defense, "Mặc định is_flat_defense phải là false");

        // 1. ProspectorRunner gửi FlatDefense khi ALL REJECTED
        dna_tx.send(DnaChannelState::FlatDefense).unwrap();
        actor.check_and_update_dna();
        assert!(actor.is_flat_defense, "Guard 9: Nhận FlatDefense phải bật is_flat_defense = true!");

        // 2. Chu kỳ sau nhận được Active DNA -> tự động tắt FlatDefense
        let dummy_dna = crate::models::models::OptimizedDna {
            symbol: "ETHUSDT".to_string(),
            strategy_id: "HELIOS_V3".to_string(),
            dna: vec![0.0; HeliosConfigV3::DNA_WIDTH],
            mapping: std::collections::HashMap::new(),
            fitness: 12.5,
            stats: std::collections::HashMap::new(),
            updated_at: 1000,
        };
        dna_tx.send(DnaChannelState::Active(dummy_dna)).unwrap();
        actor.check_and_update_dna();
        assert!(!actor.is_flat_defense, "Guard 9: Nhận Active(dna) mới phải tự động tắt is_flat_defense = false!");
    }

    #[tokio::test]
    async fn test_ev2_07_insufficient_budget_halts_entry_without_upsizing() {
        let (mut actor, mut status_rx) = create_test_actor("ETHUSDT", None);
        actor.state = AssetState::Trading;
        // Giả lập vốn nhỏ (initial_cash = 60, equity mock = 1000 -> kiểm tra bằng min_order_usd cao hơn planned notional)
        // Với equity = 1000, max_capital_pct = 0.01 (1%), leverage = 20x => planned_notional = 200 USD.
        // Đặt min_order_usd = 250 USD -> phải phát hiện thiếu ngân sách!
        actor = actor.with_max_capital_pct(0.01);
        actor.helios_config.risk_management.risk_base.min_order_usd = 250.0;

        let check = actor.check_insufficient_budget_for_entry(3000.0);
        assert!(check.is_some(), "Phải phát hiện planned_notional ($200) < min_order_usd ($250)!");
        let (planned, req) = check.unwrap();
        assert!((planned - 200.0).abs() < 1e-6);
        assert!((req - 250.0).abs() < 1e-6);

        // Chạy on_new_candle khi Flat -> phải chuyển sang Observing & bật is_insufficient_budget_halted
        let candle = Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 60_000,
            open: 3000.0,
            high: 3010.0,
            low: 2990.0,
            close: 3005.0,
            volume: 100.0,
            extras: Default::default(),
        };
        actor.on_new_candle(candle, true).await;
        assert!(actor.is_insufficient_budget_halted, "Phải bật cờ is_insufficient_budget_halted!");
        assert_eq!(actor.state, AssetState::Observing, "Phải chuyển sang trạng thái Observing dừng mở lệnh mới!");
        let status = status_rx.try_recv().expect("Phải phát cảnh báo lên status_tx cho người dùng!");
        assert_eq!(status.state, AssetState::Observing);
    }
}

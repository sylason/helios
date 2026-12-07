use async_trait::async_trait;
use std::sync::Arc;
use tokio::sync::broadcast;
use tracing::{info, warn, error};
use crate::error::BotError;
use crate::models::models::Candle;
use crate::models::account_state::{AccountState, PositionState, AccountEvent};
use crate::models::asset_spec::{AssetSpec, PreparedEntryResult};
use crate::controller::asset_actor::{compute_price_return, LivePositionState};
use crate::execution::engine::{ExecutionEngine, ExecutionCore, OrderExecutionOutcome};
use crate::execution::order_executor::OrderExecutor;
use ferro_trade::broker::actions::Action;

use crate::execution::paper_trader::{PaperTradeRecord, PositionType, ExitReason};

/// Watchdog timeout (ms) cho lệnh mở/đóng vị thế khi sự kiện WS bị rớt, tránh deadlock vĩnh viễn.
const ENTRY_OR_EXIT_TIMEOUT_MS: i64 = 15_000;
/// Watchdog timeout (ms) cho ACK cập nhật SL/TP từ sàn.
const SL_ACK_TIMEOUT_MS: i64 = 10_000;

/// Trạng thái đồng bộ cập nhật SL/TP với sàn (tách rời hoàn toàn khỏi luồng mở/đóng lệnh).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlUpdateState {
    Idle,
    WaitingExchangeAck { target_sl: f64, sent_at_ms: i64 },
}

/// Động cơ Thực thi Sàn thật / Testnet (Binance Live Execution Engine)
/// Gửi lệnh trực tiếp qua REST API và lắng nghe vị thế thời gian thực qua WebSocket.
pub struct BinanceLiveExecutionEngine {
    pub core: ExecutionCore,
    pub executor: Arc<OrderExecutor>,
    pub account_state: AccountState,
    pub position_state: PositionState,
    pub live_position: Option<LivePositionState>,
    /// Cờ khóa chỉ dành riêng cho lệnh mở/đóng vị thế (Buy/Sell/Close*), KHÔNG dùng cho UpdateTradeSlTp.
    pub is_entry_or_exit_pending: bool,
    /// Mốc thời gian (ms) gửi lệnh mở/đóng gần nhất để watchdog tự giải phóng sau 15s nếu rớt WS event.
    pub entry_or_exit_sent_at_ms: i64,
    /// Trạng thái cập nhật SL/TP bất đồng bộ (chống ghi đè Phantom SL trước khi sàn xác nhận).
    pub sl_update_state: SlUpdateState,
    /// Mức SL chặt hơn được xếp hàng trong lúc chờ sàn ACK.
    pub queued_next_sl: Option<f64>,
    /// Mức TP được xếp hàng trong lúc chờ sàn ACK.
    pub queued_next_tp: Option<f64>,
    pub account_tx: broadcast::Sender<AccountEvent>,
    /// Lưu trữ lệnh vừa đóng hoàn chỉnh để cung cấp cho AssetActor và Strategy
    pub recently_closed_trade: Option<PaperTradeRecord>,
    /// Mảnh 1: Ảnh chụp vị thế vừa chuyển từ có sang 0
    pub last_closed_pos_snapshot: Option<LivePositionState>,
    /// Mảnh 2: Thông tin fill từ OrderTradeUpdate (giá thoát, realized pnl, loại lệnh, timestamp)
    pub pending_closed_fill: Option<(f64, f64, String, i64)>,
    /// Nhãn chiến thuật đang chờ mở vị thế (phục vụ đồng bộ opening_playbook_tag khi mở lệnh live)
    pub pending_playbook_tag: Option<String>,
    /// [TODO-AUDIT-NEW-10] Giá Stop Loss ban đầu đang chờ đồng bộ từ Action mở lệnh (chống race condition khi PositionUpdate đến trước SL order)
    pub pending_initial_sl: Option<f64>,
    /// Giá Take Profit ban đầu đang chờ đồng bộ từ Action mở lệnh (phục vụ đồng bộ current_tp_price trên Live)
    pub pending_initial_tp: Option<f64>,
    /// [E-V2-02] Sàn vốn cơ sở bất biến (Base Floor Protection): allocated_capital không bao giờ tụt dưới ngưỡng này khi cộng dồn Realized PnL
    pub initial_base_capital: f64,
}

impl BinanceLiveExecutionEngine {
    pub fn new(
        core: ExecutionCore,
        executor: Arc<OrderExecutor>,
        account_tx: broadcast::Sender<AccountEvent>,
    ) -> Self {
        let symbol = core.symbol.clone();
        let initial_base_capital = core.allocated_capital.max(0.0);
        Self {
            core,
            executor,
            account_state: AccountState::default(),
            position_state: PositionState::new(&symbol),
            live_position: None,
            is_entry_or_exit_pending: false,
            entry_or_exit_sent_at_ms: 0,
            sl_update_state: SlUpdateState::Idle,
            queued_next_sl: None,
            queued_next_tp: None,
            account_tx,
            recently_closed_trade: None,
            last_closed_pos_snapshot: None,
            pending_closed_fill: None,
            pending_playbook_tag: None,
            pending_initial_sl: None,
            pending_initial_tp: None,
            initial_base_capital,
        }
    }

    /// Ghép 2 mảnh sự kiện (Vị thế về 0 + Lệnh khớp mang rp) để tạo thành ClosedTradeRecord hoàn chỉnh
    pub fn try_assemble_closed_trade(&mut self) {
        if let (Some(pos), Some((exit_price, realized_pnl, order_type, exit_ts))) = (
            self.last_closed_pos_snapshot.as_ref(),
            self.pending_closed_fill.as_ref(),
        ) {
            let is_long = pos.position_amt > 0.0;
            let pos_type = if is_long { PositionType::Long } else { PositionType::Short };
            let entry_price = pos.entry_price;
            let exit_p = *exit_price;
            let r_pnl = *realized_pnl;

            let raw_price_ret = compute_price_return(is_long, entry_price, exit_p);
            let leverage = self.core.leverage.max(1.0);
            let pnl_pct = raw_price_ret * leverage * 100.0;

            let exit_reason = match order_type.as_str() {
                "STOP_MARKET" => {
                    if r_pnl > 0.0 {
                        ExitReason::TrailingStopLoss
                    } else {
                        ExitReason::HardStopLoss
                    }
                }
                "TAKE_PROFIT_MARKET" | "TAKE_PROFIT" => ExitReason::TakeProfit,
                _ => ExitReason::StrategySignalClose,
            };

            // [E-V2-02] Hạch toán Realized PnL vào allocated_capital (Compounding) & giữ sàn Base Floor
            if r_pnl.is_finite() {
                self.core.allocated_capital = (self.core.allocated_capital + r_pnl).max(self.initial_base_capital);
            }

            let trade_record = PaperTradeRecord {
                id: 1,
                pos_type,
                entry_price,
                exit_price: exit_p,
                entry_timestamp: pos.entry_timestamp,
                exit_timestamp: *exit_ts,
                bars_held: 0,
                exit_reason,
                opening_playbook_tag: pos.opening_playbook_tag.clone(),
                net_pnl: r_pnl,
                pnl_pct,
                equity_after: self.core.allocated_capital,
                mfe_pct: 0.0,
                mae_pct: 0.0,
            };

            info!(
                "🎯 [BINANCE LIVE CLOSED TRADE ASSEMBLED] Symbol: {} | Side: {:?} | Entry: {} | Exit: {} | Net PnL: {:+.2} USDT ({:+.2}%) | Reason: {:?}",
                self.core.symbol,
                pos_type,
                helios::telemetry::format_adaptive_price(entry_price),
                helios::telemetry::format_adaptive_price(exit_p),
                r_pnl,
                pnl_pct,
                exit_reason
            );

            self.recently_closed_trade = Some(trade_record);
            self.last_closed_pos_snapshot = None;
            self.pending_closed_fill = None;
        }
    }

    /// Vốn khả dụng thực tế bị giới hạn bởi allocated_capital và available_balance của sàn.
    // TODO(Chặng 3 / PLAN_06): Thay bằng đọc trực tiếp từ WalletTreasury + Serial Entry Queue
    fn usable_capital(&self) -> f64 {
        if self.account_state.available_balance > 0.0 {
            self.core.allocated_capital.min(self.account_state.available_balance)
        } else {
            self.core.allocated_capital
        }
    }

    /// Khối lượng vị thế hiệu dụng (ưu tiên position_state từ WS, fallback live_position).
    fn effective_position_amt(&self) -> f64 {
        if self.position_state.position_amt != 0.0 {
            self.position_state.position_amt
        } else {
            self.live_position.as_ref().map(|p| p.position_amt).unwrap_or(0.0)
        }
    }

    /// Sai số tối thiểu theo tick_size để so sánh siết chặt SL đơn điệu.
    fn sl_price_epsilon(&self) -> f64 {
        let tick = self.core.asset_spec.tick_size;
        if tick.is_finite() && tick > 0.0 {
            (tick * 0.5).max(1e-12)
        } else {
            1e-12
        }
    }

    /// Kiểm tra `candidate` có chặt hơn hẳn `reference` theo chiều vị thế hay không.
    fn is_strictly_tighter_sl(&self, is_long: bool, candidate: f64, reference: f64) -> bool {
        if !candidate.is_finite() || candidate <= 0.0 || !reference.is_finite() || reference <= 0.0 {
            return false;
        }
        let eps = self.sl_price_epsilon();
        if is_long {
            candidate > reference + eps
        } else {
            candidate < reference - eps
        }
    }

    /// Chọn mức SL chặt hơn giữa 2 ứng viên hợp lệ.
    fn pick_tighter_sl(&self, is_long: bool, current: Option<f64>, candidate: Option<f64>) -> Option<f64> {
        match (current.filter(|v| v.is_finite() && *v > 0.0), candidate.filter(|v| v.is_finite() && *v > 0.0)) {
            (Some(a), Some(b)) => {
                if self.is_strictly_tighter_sl(is_long, b, a) {
                    Some(b)
                } else {
                    Some(a)
                }
            }
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    /// Watchdog tự giải phóng khóa entry/exit nếu WS event bị rớt quá 15 giây.
    fn refresh_entry_or_exit_watchdog(&mut self, now_ms: i64) -> bool {
        if self.is_entry_or_exit_pending
            && now_ms.saturating_sub(self.entry_or_exit_sent_at_ms) >= ENTRY_OR_EXIT_TIMEOUT_MS
        {
            warn!(
                "⏱️ [{}] Watchdog giải phóng `is_entry_or_exit_pending` sau {}ms không nhận phản hồi WS.",
                self.core.symbol,
                now_ms.saturating_sub(self.entry_or_exit_sent_at_ms)
            );
            self.is_entry_or_exit_pending = false;
            self.entry_or_exit_sent_at_ms = 0;
            return true;
        }
        false
    }

    /// Watchdog tự giải phóng trạng thái chờ ACK SL/TP nếu quá 10 giây.
    fn refresh_sl_ack_watchdog(&mut self, now_ms: i64) -> bool {
        if let SlUpdateState::WaitingExchangeAck { target_sl, sent_at_ms } = self.sl_update_state {
            if now_ms.saturating_sub(sent_at_ms) >= SL_ACK_TIMEOUT_MS {
                warn!(
                    "⏱️ [{}] Watchdog giải phóng `SlUpdateState::WaitingExchangeAck` (target_sl={}) sau {}ms.",
                    self.core.symbol,
                    target_sl,
                    now_ms.saturating_sub(sent_at_ms)
                );
                self.sl_update_state = SlUpdateState::Idle;
                return true;
            }
        }
        false
    }

    /// Điều phối bất đồng bộ `UpdateTradeSlTp` không chặn entry/exit và không ghi đè Phantom SL.
    fn dispatch_sl_tp_update(
        &mut self,
        new_sl_price: Option<f64>,
        new_tp_price: Option<f64>,
        current_price: f64,
    ) -> Result<(), BotError> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        self.refresh_sl_ack_watchdog(now_ms);

        let position_amt = self.effective_position_amt();
        if position_amt == 0.0 {
            return Ok(());
        }
        let is_long = position_amt > 0.0;

        let valid_sl = new_sl_price.filter(|v| v.is_finite() && *v > 0.0);
        let valid_tp = new_tp_price.filter(|v| v.is_finite() && *v > 0.0);
        if valid_sl.is_none() && valid_tp.is_none() {
            return Ok(());
        }

        if let SlUpdateState::WaitingExchangeAck { target_sl, .. } = self.sl_update_state {
            if let Some(cand_sl) = valid_sl {
                let is_tighter_than_inflight = if target_sl > 0.0 {
                    self.is_strictly_tighter_sl(is_long, cand_sl, target_sl)
                } else {
                    true
                };
                if is_tighter_than_inflight {
                    self.queued_next_sl = self.pick_tighter_sl(is_long, self.queued_next_sl, Some(cand_sl));
                }
            }
            if let Some(cand_tp) = valid_tp {
                self.queued_next_tp = Some(cand_tp);
            }
            return Ok(());
        }

        // Gộp với phần tồn đọng (nếu vừa tự giải phóng qua watchdog) theo hướng chặt hơn
        let prev_queued_sl = self.queued_next_sl.take();
        let merged_sl = self.pick_tighter_sl(is_long, prev_queued_sl, valid_sl);
        let merged_tp = valid_tp.or_else(|| self.queued_next_tp.take());
        if merged_sl.is_none() && merged_tp.is_none() {
            return Ok(());
        }

        let effective_target_sl = merged_sl.unwrap_or_else(|| {
            self.live_position
                .as_ref()
                .and_then(|p| p.current_sl_price)
                .unwrap_or(0.0)
        });
        self.sl_update_state = SlUpdateState::WaitingExchangeAck {
            target_sl: effective_target_sl,
            sent_at_ms: now_ms,
        };

        let action_clone = Action::UpdateTradeSlTp {
            trade_id: 0,
            new_sl_price: merged_sl,
            new_tp_price: merged_tp,
        };
        let usable_capital = self.usable_capital();
        let leverage = self.core.leverage;
        let symbol = self.core.symbol.clone();
        let executor_clone = self.executor.clone();
        let account_tx_clone = self.account_tx.clone();

        tokio::spawn(async move {
            match executor_clone
                .execute_action(&symbol, action_clone, current_price, usable_capital, position_amt, leverage)
                .await
            {
                Ok(OrderExecutionOutcome::Executed) => {
                    let sl_price = executor_clone.get_active_sl(&symbol).await;
                    let tp_price = executor_clone.get_active_tp(&symbol).await;
                    let sl_algo_id = executor_clone.get_active_algo_id(&symbol).await;
                    let tp_algo_id = executor_clone.get_active_tp_algo_id(&symbol).await;
                    let _ = account_tx_clone.send(AccountEvent::SlTpSynced {
                        symbol,
                        sl_price,
                        tp_price,
                        sl_algo_id,
                        tp_algo_id,
                    });
                }
                Ok(OrderExecutionOutcome::Vetoed { reason }) => {
                    let _ = account_tx_clone.send(AccountEvent::SlUpdateRejected { symbol, reason });
                }
                Err(e) => {
                    error!("❌ [{}] Lỗi cập nhật SL/TP API: {:?}", symbol, e);
                    let _ = account_tx_clone.send(AccountEvent::SlUpdateRejected {
                        symbol,
                        reason: format!("{:?}", e),
                    });
                }
            }
        });

        Ok(())
    }
}

#[async_trait]
impl ExecutionEngine for BinanceLiveExecutionEngine {
    async fn execute_action(&mut self, action: &Action, current_price: f64) -> Result<OrderExecutionOutcome, BotError> {
        if let Action::UpdateTradeSlTp { new_sl_price, new_tp_price, .. } = action {
            self.dispatch_sl_tp_update(*new_sl_price, *new_tp_price, current_price)?;
            return Ok(OrderExecutionOutcome::Executed);
        }

        let now_ms = chrono::Utc::now().timestamp_millis();
        self.refresh_entry_or_exit_watchdog(now_ms);
        let position_amt = self.position_state.position_amt;

        // Kiểm tra Exclusive Order cho Entry (Buy/Sell)
        match action {
            Action::Buy { .. } => {
                if position_amt > 0.0 || self.is_entry_or_exit_pending {
                    let reason = format!(
                        "[{}] Bỏ qua Action Buy: position_amt={}, is_entry_or_exit_pending={}",
                        self.core.symbol, position_amt, self.is_entry_or_exit_pending
                    );
                    info!("ℹ️ {}", reason);
                    return Ok(OrderExecutionOutcome::Vetoed { reason });
                }
            }
            Action::Sell { .. } => {
                if position_amt < 0.0 || self.is_entry_or_exit_pending {
                    let reason = format!(
                        "[{}] Bỏ qua Action Sell: position_amt={}, is_entry_or_exit_pending={}",
                        self.core.symbol, position_amt, self.is_entry_or_exit_pending
                    );
                    info!("ℹ️ {}", reason);
                    return Ok(OrderExecutionOutcome::Vetoed { reason });
                }
            }
            Action::ClosePosition { .. } | Action::CloseLongs { .. } | Action::CloseShorts { .. } => {
                // Thoát lệnh có ưu tiên cao nhất -> xóa ngay hàng đợi SL/TP cũ
                self.queued_next_sl = None;
                self.queued_next_tp = None;
            }
            _ => {}
        }

        // [E-V2-02] Khóa vốn thực thi theo đúng asset_budget (allocated_capital), kẹp không vượt available_balance thật trên sàn nếu > 0.0
        let usable_capital = self.usable_capital();
        let leverage = self.core.leverage;

        // Tiền kiểm đồng bộ trước khi bật is_entry_or_exit_pending cho lệnh mở vị thế mới từ Flat
        if position_amt == 0.0 {
            if let Action::Buy { size, .. } | Action::Sell { size, .. } = action {
                let is_long = matches!(action, Action::Buy { .. });
                let sl = OrderExecutor::extract_sl_price(action);
                let tp = OrderExecutor::extract_tp_price(action);
                if let PreparedEntryResult::Vetoed { reason } = self.core.asset_spec.prepare_entry_order(
                    is_long,
                    usable_capital,
                    *size,
                    current_price,
                    sl,
                    tp,
                    leverage.max(1.0),
                    true,
                    None,
                ) {
                    warn!("🛡️ [LIVE PRE-FLIGHT VETO] Symbol: {} | {}", self.core.symbol, reason);
                    return Ok(OrderExecutionOutcome::Vetoed { reason });
                }
            }
        }

        let symbol = self.core.symbol.clone();
        let action_clone = action.clone();
        let executor_clone = self.executor.clone();
        let account_tx_clone = self.account_tx.clone();

        self.is_entry_or_exit_pending = true;
        self.entry_or_exit_sent_at_ms = now_ms;

        // TODO(Chặng 3 / PLAN_06 & PLAN_07): Đẩy qua Serial Entry Queue & Live Dual-Clock 1s
        tokio::spawn(async move {
            match executor_clone.execute_action(&symbol, action_clone, current_price, usable_capital, position_amt, leverage).await {
                Ok(OrderExecutionOutcome::Executed) => {}
                Ok(OrderExecutionOutcome::Vetoed { reason }) => {
                    warn!("🛡️ [{}] Lệnh Live bị Veto trước khi gửi: {}", symbol, reason);
                    let _ = account_tx_clone.send(AccountEvent::OrderTradeUpdate {
                        symbol,
                        side: "".into(),
                        order_type: "".into(),
                        order_status: "REJECTED".into(),
                        avg_price: 0.0,
                        orig_qty: 0.0,
                        executed_qty: 0.0,
                        client_order_id: "".into(),
                        order_id: 0,
                        realized_pnl: 0.0,
                    });
                }
                Err(e) => {
                    error!("❌ [{}] Lỗi gửi lệnh API: {:?}", symbol, e);
                    // Bắn event REJECTED để reset cờ chống Deadlock
                    let _ = account_tx_clone.send(AccountEvent::OrderTradeUpdate {
                        symbol,
                        side: "".into(),
                        order_type: "".into(),
                        order_status: "REJECTED".into(),
                        avg_price: 0.0,
                        orig_qty: 0.0,
                        executed_qty: 0.0,
                        client_order_id: "".into(),
                        order_id: 0,
                        realized_pnl: 0.0,
                    });
                }
            }
        });

        Ok(OrderExecutionOutcome::Executed)
    }

    /// [TODO-STAB-06] Thực thi Action với ngữ cảnh nến để đồng bộ Stop Loss & Opening Playbook Tag
    async fn execute_action_ctx(
        &mut self,
        action: &Action,
        current_price: f64,
        _timestamp: i64,
        bar_idx: usize,
    ) -> Result<OrderExecutionOutcome, BotError> {
        match action {
            Action::UpdateTradeSlTp { new_sl_price, new_tp_price, .. } => {
                // Không ghi đè Phantom SL/TP vào live_position trước khi sàn xác nhận qua SlTpSynced
                self.dispatch_sl_tp_update(*new_sl_price, *new_tp_price, current_price)?;
                return Ok(OrderExecutionOutcome::Executed);
            }
            Action::ClosePosition { .. } | Action::CloseLongs { .. } | Action::CloseShorts { .. } => {
                self.queued_next_sl = None;
                self.queued_next_tp = None;
            }
            _ => {}
        }

        let outcome = self.execute_action(action, current_price).await?;
        if outcome == OrderExecutionOutcome::Executed {
            if let Action::Buy { tag, .. } | Action::Sell { tag, .. } = action {
                if self.position_state.position_amt == 0.0 {
                    self.pending_playbook_tag = tag.clone();
                    let initial_sl = OrderExecutor::extract_sl_price(action);
                    let initial_tp = OrderExecutor::extract_tp_price(action);
                    self.pending_initial_sl = initial_sl;
                    self.pending_initial_tp = initial_tp;
                    if let Some(ref mut pos) = self.live_position {
                        pos.live_entry_bar = bar_idx;
                        if tag.is_some() {
                            pos.opening_playbook_tag = tag.clone();
                        }
                        if initial_sl.is_some() && pos.initial_sl_price.is_none() {
                            pos.initial_sl_price = initial_sl;
                        }
                        if initial_tp.is_some() && pos.current_tp_price.is_none() {
                            pos.current_tp_price = initial_tp;
                        }
                    }
                }
            }
        }
        Ok(outcome)
    }

    async fn on_candle(&mut self, candle: &Candle) -> Result<(), BotError> {
        // [TODO-AUDIT-NEW-12] Cập nhật đỉnh thuận lợi (High Watermark) O(1) cho Live Position
        if let Some(ref mut pos) = self.live_position {
            pos.update_peak(candle.high, candle.low, candle.timestamp);
        }
        Ok(())
    }

    fn get_equity(&self) -> f64 {
        // [E-V2-02] Khóa equity theo đúng asset_budget (allocated_capital) của riêng cặp này,
        // kẹp trần theo số dư khả dụng của sàn khi đang flat (hoặc wallet_balance khi đang giữ lệnh) nếu > 0.0,
        // và kẹp sàn 0.0 theo cơ chế Isolated Margin.
        let has_open_pos = self.position_state.position_amt != 0.0;
        let u_pnl = if has_open_pos && self.position_state.unrealized_profit.is_finite() {
            self.position_state.unrealized_profit
        } else {
            0.0
        };
        let base_budget = if !has_open_pos && self.account_state.available_balance > 0.0 {
            self.core.allocated_capital.min(self.account_state.available_balance)
        } else if has_open_pos && self.account_state.wallet_balance > 0.0 {
            self.core.allocated_capital.min(self.account_state.wallet_balance)
        } else {
            self.core.allocated_capital
        };
        (base_budget + u_pnl).max(0.0)
    }

    fn get_position(&self) -> Option<LivePositionState> {
        self.live_position.clone()
    }

    async fn on_account_event(&mut self, event: &AccountEvent) {
        match event {
            AccountEvent::AccountUpdate { wallet_balance, available_balance } => {
                self.account_state.wallet_balance = *wallet_balance;
                self.account_state.available_balance = *available_balance;
                info!("💼 [{}] Live Wallet: {:.2} | Available: {:.2}", self.core.symbol, wallet_balance, available_balance);
            }
            AccountEvent::PositionUpdate { symbol, position_amt, entry_price, unrealized_profit } => {
                if symbol == &self.core.symbol {
                    self.position_state.position_amt = *position_amt;
                    self.position_state.entry_price = *entry_price;
                    self.position_state.unrealized_profit = *unrealized_profit;
                    self.is_entry_or_exit_pending = false;
                    self.entry_or_exit_sent_at_ms = 0;

                    if *position_amt != 0.0 {
                        if let Some(ref mut live_pos) = self.live_position {
                            live_pos.position_amt = *position_amt;
                            live_pos.entry_price = *entry_price;
                            if live_pos.opening_playbook_tag.is_none() {
                                live_pos.opening_playbook_tag = self.pending_playbook_tag.clone().or_else(|| Some("TREND_PB".to_string()));
                            }
                            if live_pos.current_sl_price.is_none() {
                                let mut sl = self.executor.get_active_sl(symbol).await;
                                if sl.is_none() {
                                    // 🛡️ [TODO-AUDIT-NEW-10] Ưu tiên lấy pending_initial_sl trước khi gọi REST sync
                                    if self.pending_initial_sl.is_some() {
                                        sl = self.pending_initial_sl;
                                    } else {
                                        let _ = self.executor.sync_active_algo_orders(symbol).await;
                                        sl = self.executor.get_active_sl(symbol).await;
                                    }
                                }
                                live_pos.current_sl_price = sl;
                            }
                            if live_pos.initial_sl_price.is_none() {
                                live_pos.initial_sl_price = live_pos.current_sl_price;
                            }
                            if live_pos.current_tp_price.is_none() {
                                live_pos.current_tp_price = self.executor.get_active_tp(symbol).await.or(self.pending_initial_tp);
                            }
                        } else {
                            let current_time = chrono::Utc::now().timestamp_millis();
                            let mark_price = if *position_amt != 0.0 {
                                *entry_price + (*unrealized_profit / *position_amt)
                            } else {
                                *entry_price
                            };
                            let init_peak = if *position_amt > 0.0 {
                                entry_price.max(mark_price)
                            } else {
                                entry_price.min(mark_price)
                            };

                            let mut active_sl = self.executor.get_active_sl(symbol).await;
                            if active_sl.is_none() {
                                // 🛡️ [TODO-AUDIT-NEW-10] Ưu tiên lấy pending_initial_sl trước khi gọi REST sync
                                if self.pending_initial_sl.is_some() {
                                    active_sl = self.pending_initial_sl;
                                } else {
                                    let _ = self.executor.sync_active_algo_orders(symbol).await;
                                    active_sl = self.executor.get_active_sl(symbol).await;
                                }
                            }
                            let active_tp = self.executor.get_active_tp(symbol).await.or(self.pending_initial_tp);
                            let tag = self.pending_playbook_tag.clone().or_else(|| Some("TREND_PB".to_string()));

                            self.live_position = Some(LivePositionState {
                                symbol: symbol.clone(),
                                position_amt: *position_amt,
                                entry_price: *entry_price,
                                entry_timestamp: current_time,
                                live_entry_bar: 0,
                                initial_sl_price: active_sl,
                                current_sl_price: active_sl,
                                current_tp_price: active_tp,
                                opening_playbook_tag: tag,
                                highest_favorable_price: init_peak,
                                peak_timestamp: current_time,
                            });
                        }
                    } else {
                        self.pending_playbook_tag = None;
                        self.pending_initial_sl = None;
                        self.pending_initial_tp = None;
                        self.sl_update_state = SlUpdateState::Idle;
                        self.queued_next_sl = None;
                        self.queued_next_tp = None;
                        if let Some(pos) = self.live_position.take() {
                            self.last_closed_pos_snapshot = Some(pos);
                            self.try_assemble_closed_trade();
                        }
                    }
                }
            }
            AccountEvent::OrderTradeUpdate { symbol, order_status, avg_price, order_type, realized_pnl, .. } => {
                if symbol == &self.core.symbol {
                    let is_conditional_algo_order = matches!(
                        order_type.as_str(),
                        "STOP_MARKET" | "TAKE_PROFIT_MARKET" | "STOP" | "TAKE_PROFIT"
                    );
                    if !is_conditional_algo_order || order_status == "FILLED" {
                        self.is_entry_or_exit_pending = false;
                        self.entry_or_exit_sent_at_ms = 0;
                    }
                    // Nếu lệnh mở bị từ chối/hủy khi đang flat -> dọn pending tránh nhiễm sang vị thế adopt sau này
                    if matches!(order_status.as_str(), "REJECTED" | "EXPIRED" | "CANCELED")
                        && self.live_position.is_none()
                    {
                        self.pending_playbook_tag = None;
                        self.pending_initial_sl = None;
                        self.pending_initial_tp = None;
                    }
                    // Nếu lệnh đóng khớp thành công (FILLED và có realized_pnl hoặc đang có/vừa có vị thế)
                    if order_status == "FILLED" && (*realized_pnl != 0.0 || self.live_position.is_some() || self.last_closed_pos_snapshot.is_some()) {
                        let now_ts = chrono::Utc::now().timestamp_millis();
                        self.pending_closed_fill = Some((*avg_price, *realized_pnl, order_type.clone(), now_ts));
                        self.try_assemble_closed_trade();
                    }
                }
            }
            AccountEvent::SlTpSynced { symbol, sl_price, tp_price, .. } => {
                if symbol == &self.core.symbol {
                    self.sl_update_state = SlUpdateState::Idle;

                    if let Some(ref mut live_pos) = self.live_position {
                        if let Some(sl) = sl_price {
                            if sl.is_finite() && *sl > 0.0 {
                                // Chỉ neo initial_sl_price khi chưa có (VD: vị thế trần được Adopt & Protect đặt SL khẩn cấp sau PositionUpdate)
                                if live_pos.initial_sl_price.is_none() {
                                    live_pos.initial_sl_price = Some(*sl);
                                }
                                live_pos.current_sl_price = Some(*sl);
                            }
                        }
                        if let Some(tp) = tp_price {
                            if tp.is_finite() && *tp > 0.0 {
                                live_pos.current_tp_price = Some(*tp);
                            }
                        }
                    }

                    // Nếu có mức SL chặt hơn đang xếp hàng trong lúc chờ ACK -> gửi nối tiếp ngay
                    let queued_sl = self.queued_next_sl.take();
                    let queued_tp = self.queued_next_tp.take();
                    let pos_amt = self.effective_position_amt();
                    if pos_amt != 0.0 {
                        let is_long = pos_amt > 0.0;
                        let confirmed_sl = sl_price
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .or_else(|| self.live_position.as_ref().and_then(|p| p.current_sl_price));

                        let next_sl_to_send = queued_sl.filter(|&cand| match confirmed_sl {
                            Some(curr) => self.is_strictly_tighter_sl(is_long, cand, curr),
                            None => cand.is_finite() && cand > 0.0,
                        });
                        let next_tp_to_send = queued_tp.filter(|&tp| {
                            tp.is_finite() && tp > 0.0 && Some(tp) != *tp_price
                        });

                        if next_sl_to_send.is_some() || next_tp_to_send.is_some() {
                            let ref_price = self
                                .live_position
                                .as_ref()
                                .map(|p| p.entry_price)
                                .unwrap_or(0.0);
                            let _ = self.dispatch_sl_tp_update(next_sl_to_send, next_tp_to_send, ref_price);
                        }
                    }
                }
            }
            AccountEvent::SlUpdateRejected { symbol, reason } => {
                if symbol == &self.core.symbol {
                    self.sl_update_state = SlUpdateState::Idle;
                    self.queued_next_sl = None;
                    self.queued_next_tp = None;
                    warn!(
                        "⚠️ [{}] SL update rejected: {} (giữ nguyên SL xác nhận cuối cùng: {:?})",
                        self.core.symbol,
                        reason,
                        self.live_position.as_ref().and_then(|p| p.current_sl_price)
                    );
                }
            }
        }
    }

    fn take_last_closed_trade(&mut self) -> Option<PaperTradeRecord> {
        self.recently_closed_trade.take()
    }

    fn get_asset_spec(&self) -> Option<AssetSpec> {
        Some(self.core.asset_spec.clone())
    }

    fn update_asset_spec(&mut self, spec: AssetSpec) {
        self.core.asset_spec = spec;
    }

    fn get_allocated_capital(&self) -> f64 {
        self.core.allocated_capital
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::asset_spec::AssetSpec;

    fn create_test_engine() -> BinanceLiveExecutionEngine {
        let spec = AssetSpec::for_unit_test("BTCUSDT");
        let core = ExecutionCore::new(
            "BTCUSDT".to_string(),
            spec.clone(),
            100.0,
            20.0,
        );
        let db_store = Arc::new(crate::data_engine::sqlite_impl::SqliteStore::new(":memory:").unwrap());
        let monitor = Arc::new(crate::models::weight_monitor::WeightMonitor::new(2400));
        let executor = Arc::new(OrderExecutor::new("dummy".into(), "dummy".into(), true, spec, db_store, monitor));
        let (account_tx, _) = broadcast::channel(100);
        BinanceLiveExecutionEngine::new(core, executor, account_tx)
    }

    #[tokio::test]
    async fn test_live_engine_assemble_closed_trade_order_after_position() {
        let mut engine = create_test_engine();

        // 1. Mở vị thế Long 1.0 @ 50,000
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 50_000.0,
            unrealized_profit: 0.0,
        }).await;
        assert!(engine.live_position.is_some());

        // 2. Kịch bản B: PositionUpdate(0.0) đến TRƯỚC
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.0,
            entry_price: 50_000.0,
            unrealized_profit: 0.0,
        }).await;
        assert!(engine.live_position.is_none());
        assert!(engine.recently_closed_trade.is_none(), "Chưa có mảnh fill -> Chưa hoàn tất đóng lệnh");

        // 3. OrderTradeUpdate(FILLED) với realized_pnl đến SAU
        engine.on_account_event(&AccountEvent::OrderTradeUpdate {
            symbol: "BTCUSDT".into(),
            side: "SELL".into(),
            order_type: "STOP_MARKET".into(),
            order_status: "FILLED".into(),
            avg_price: 49_000.0,
            orig_qty: 1.0,
            executed_qty: 1.0,
            client_order_id: "sl-123".into(),
            order_id: 999,
            realized_pnl: -20.0,
        }).await;

        // 4. Kiểm tra ClosedTradeRecord đã được ghép hoàn chỉnh
        let closed = engine.take_last_closed_trade();
        assert!(closed.is_some());
        let trade = closed.unwrap();
        assert_eq!(trade.pos_type, PositionType::Long);
        assert_eq!(trade.entry_price, 50_000.0);
        assert_eq!(trade.exit_price, 49_000.0);
        assert_eq!(trade.net_pnl, -20.0);
        assert_eq!(trade.exit_reason, ExitReason::HardStopLoss);

        // 5. Kiểm tra Drain semantics
        assert!(engine.take_last_closed_trade().is_none());
    }

    #[tokio::test]
    async fn test_live_engine_assemble_closed_trade_order_before_position() {
        let mut engine = create_test_engine();

        // 1. Mở vị thế Short -0.5 @ 3,000
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: -0.5,
            entry_price: 3_000.0,
            unrealized_profit: 0.0,
        }).await;

        // 2. Kịch bản A: OrderTradeUpdate(FILLED) đến TRƯỚC
        engine.on_account_event(&AccountEvent::OrderTradeUpdate {
            symbol: "BTCUSDT".into(),
            side: "BUY".into(),
            order_type: "STOP_MARKET".into(),
            order_status: "FILLED".into(),
            avg_price: 2_900.0,
            orig_qty: 0.5,
            executed_qty: 0.5,
            client_order_id: "tsl-456".into(),
            order_id: 888,
            realized_pnl: 50.0, // Chốt lãi Trailing SL
        }).await;

        // 3. PositionUpdate(0.0) đến SAU
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.0,
            entry_price: 3_000.0,
            unrealized_profit: 0.0,
        }).await;

        // 4. Kiểm tra ClosedTradeRecord
        let closed = engine.take_last_closed_trade();
        assert!(closed.is_some());
        let trade = closed.unwrap();
        assert_eq!(trade.pos_type, PositionType::Short);
        assert_eq!(trade.net_pnl, 50.0);
        assert_eq!(trade.exit_reason, ExitReason::TrailingStopLoss);
    }

    #[tokio::test]
    async fn test_live_engine_syncs_current_sl_price() {
        let mut engine = create_test_engine();

        // 1. Giả lập mở vị thế qua PositionUpdate
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;
        assert!(engine.live_position.is_some());
        assert_eq!(engine.get_position().unwrap().current_sl_price, None);

        // 2. Helios gửi Action::UpdateTradeSlTp qua execute_action_ctx
        let action = Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_000.0),
            new_tp_price: None,
        };
        let res = engine.execute_action_ctx(&action, 60_500.0, 1000, 10).await;
        assert!(res.is_ok());

        // 3. Zero Phantom SL: TRƯỚC khi sàn xác nhận qua SlTpSynced, current_sl_price PHẢI giữ nguyên None
        assert_eq!(engine.get_position().unwrap().current_sl_price, None);
        assert!(!engine.is_entry_or_exit_pending);
        assert!(matches!(
            engine.sl_update_state,
            SlUpdateState::WaitingExchangeAck { target_sl, .. } if (target_sl - 59_000.0).abs() < 1e-9
        ));

        // 4. Khi sàn xác nhận qua SlTpSynced -> current_sl_price mới được cập nhật và state về Idle
        engine.on_account_event(&AccountEvent::SlTpSynced {
            symbol: "BTCUSDT".into(),
            sl_price: Some(59_000.0),
            tp_price: None,
            sl_algo_id: Some(111),
            tp_algo_id: None,
        }).await;

        let pos = engine.get_position().unwrap();
        assert_eq!(pos.current_sl_price, Some(59_000.0));
        assert_eq!(engine.sl_update_state, SlUpdateState::Idle);
    }

    #[tokio::test]
    async fn test_live_engine_preserves_playbook_tag() {
        let mut engine = create_test_engine();

        // 1. Strategy phát lệnh Mua thuận xu hướng (TREND_PB) với initial SL 58,000
        let action = Action::Buy {
            size: 1.0,
            limit: None,
            stop: Some(58_000.0),
            policy: None,
            tag: Some("TREND_PB".to_string()),
        };
        let res = engine.execute_action_ctx(&action, 60_000.0, 1000, 25).await;
        assert!(res.is_ok());
        assert_eq!(engine.pending_playbook_tag, Some("TREND_PB".to_string()));

        // 2. Sàn Binance bắn sự kiện PositionUpdate xác nhận vị thế đã mở
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;

        // 3. Xác minh: Vị thế được bảo toàn 100% opening_playbook_tag và live_entry_bar
        let pos = engine.get_position().unwrap();
        assert_eq!(pos.opening_playbook_tag, Some("TREND_PB".to_string()));
    }

    #[tokio::test]
    async fn test_live_engine_adopt_position_with_active_sl() {
        let mut engine = create_test_engine();

        // 1. Giả lập sàn đã có SL từ trước trong OrderExecutor
        engine.executor.set_active_sl("BTCUSDT", 48_000.0).await;

        // 2. Bot khởi động lại và nhận PositionUpdate từ sàn (chưa có action trước)
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 2.0,
            entry_price: 50_000.0,
            unrealized_profit: 100.0,
        }).await;

        // 3. Xác minh: Vị thế được Adopt và gán SL từ sàn cùng nhãn an toàn TREND_PB
        let pos = engine.get_position().unwrap();
        assert_eq!(pos.current_sl_price, Some(48_000.0));
        assert_eq!(pos.opening_playbook_tag, Some("TREND_PB".to_string()));
    }

    #[tokio::test]
    async fn test_live_engine_initial_sl_from_policy() {
        let mut engine = create_test_engine();

        // 1. Strategy phát Action::Buy với RiskPolicy::FixedPrice mang sl_price, stop là None
        let action = Action::Buy {
            size: 1.0,
            limit: None,
            stop: None,
            policy: Some(ferro_trade::broker::policies::RiskPolicy::FixedPrice {
                sl_price: Some(58_500.0),
                tp_price: None,
            }),
            tag: Some("TREND_PB".to_string()),
        };

        // 2. Gọi execute_action_ctx
        let _ = engine.execute_action_ctx(&action, 60_000.0, 1000, 10).await;

        // Xác minh pending_initial_sl đã được ghi nhận ngay lập tức
        assert_eq!(engine.pending_initial_sl, Some(58_500.0));
        assert_eq!(engine.pending_playbook_tag, Some("TREND_PB".to_string()));

        // 3. Giả lập PositionUpdate từ sàn Binance đến trước phản hồi algo order
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;

        // 4. Xác minh vị thế live nhận đúng pending_initial_sl mà không bị mù hay None
        let pos = engine.get_position().unwrap();
        assert_eq!(pos.current_sl_price, Some(58_500.0));
        assert_eq!(pos.opening_playbook_tag, Some("TREND_PB".to_string()));

        // 5. Khi vị thế đóng về 0.0 -> pending_initial_sl & pending_initial_tp được dọn dẹp sạch sẽ
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;
        assert_eq!(engine.pending_initial_sl, None);
        assert_eq!(engine.pending_initial_tp, None);
        assert!(engine.get_position().is_none());
    }

    #[tokio::test]
    async fn test_live_engine_initial_sl_stays_immutable_and_preserves_tp() {
        let mut engine = create_test_engine();

        // 1. Mở vị thế Long với initial_sl = 58_500 và Fixed-TP = 63_000
        let open_action = Action::Buy {
            size: 1.0,
            limit: None,
            stop: None,
            policy: Some(ferro_trade::broker::policies::RiskPolicy::FixedPrice {
                sl_price: Some(58_500.0),
                tp_price: Some(63_000.0),
            }),
            tag: Some("TREND_PB".to_string()),
        };
        let _ = engine.execute_action_ctx(&open_action, 60_000.0, 1000, 10).await;

        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;

        let pos_open = engine.get_position().unwrap();
        assert_eq!(pos_open.initial_sl_price, Some(58_500.0));
        assert_eq!(pos_open.current_sl_price, Some(58_500.0));
        assert_eq!(pos_open.current_tp_price, Some(63_000.0));

        // 2. Gửi Trailing SL vượt Entry lên 60_200 với new_tp_price = None
        let update_action = Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(60_200.0),
            new_tp_price: None,
        };
        let _ = engine.execute_action_ctx(&update_action, 61_500.0, 2000, 15).await;

        // Trước ACK của sàn: SL vẫn giữ nguyên mức xác nhận 58_500 (Zero Phantom SL)
        assert_eq!(engine.get_position().unwrap().current_sl_price, Some(58_500.0));

        // Khi sàn xác nhận qua SlTpSynced: SL lên 60_200, initial_sl_price & Fixed-TP giữ nguyên bất biến
        engine.on_account_event(&AccountEvent::SlTpSynced {
            symbol: "BTCUSDT".into(),
            sl_price: Some(60_200.0),
            tp_price: Some(63_000.0),
            sl_algo_id: Some(222),
            tp_algo_id: Some(333),
        }).await;

        let pos_after = engine.get_position().unwrap();
        assert_eq!(pos_after.current_sl_price, Some(60_200.0), "SL động phải lên 60_200");
        assert_eq!(pos_after.initial_sl_price, Some(58_500.0), "initial_sl_price PHẢI giữ nguyên 58_500 bất biến!");
        assert_eq!(pos_after.current_tp_price, Some(63_000.0), "Fixed-TP KHÔNG được bị xóa khi cập nhật Trailing SL!");
    }

    #[tokio::test]
    async fn test_live_engine_subcent_token_closed_trade_pnl_pct() {
        let mut engine = create_test_engine();

        // Token mệnh giá siêu nhỏ $0.000001 -> tăng +5% lên $0.00000105 (đòn bẩy 20x -> +100% ROE)
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1_000_000.0,
            entry_price: 0.000001,
            unrealized_profit: 0.0,
        }).await;

        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.0,
            entry_price: 0.000001,
            unrealized_profit: 0.0,
        }).await;

        engine.on_account_event(&AccountEvent::OrderTradeUpdate {
            symbol: "BTCUSDT".into(),
            side: "SELL".into(),
            order_type: "STOP_MARKET".into(),
            order_status: "FILLED".into(),
            avg_price: 0.00000105,
            orig_qty: 1_000_000.0,
            executed_qty: 1_000_000.0,
            client_order_id: "tsl-pepe".into(),
            order_id: 1001,
            realized_pnl: 0.05,
        }).await;

        let closed = engine.take_last_closed_trade().expect("Phải lắp ghép thành công ClosedTrade!");
        assert!(
            (closed.pnl_pct - 100.0).abs() < 1e-6,
            "pnl_pct với token $0.000001 tăng 5% @ 20x phải là +100%, thực tế {}",
            closed.pnl_pct
        );
    }

    #[tokio::test]
    async fn test_live_engine_budget_isolation_and_base_floor() {
        let mut engine = create_test_engine(); // allocated_capital = 100.0, initial_base_capital = 100.0

        // 1. Ví tổng Binance có $10,000 nhưng asset_budget chỉ có $100 -> get_equity() PHẢI khóa tại $100
        engine.on_account_event(&AccountEvent::AccountUpdate {
            wallet_balance: 10_000.0,
            available_balance: 9_500.0,
        }).await;
        assert_eq!(engine.get_equity(), 100.0);

        // 2. Nếu available_balance thật trên sàn thấp hơn budget (VD: $60) -> kẹp theo $60
        engine.on_account_event(&AccountEvent::AccountUpdate {
            wallet_balance: 60.0,
            available_balance: 60.0,
        }).await;
        assert_eq!(engine.get_equity(), 60.0);

        // Phục hồi ví đủ tiền -> equity trở lại budget $100
        engine.on_account_event(&AccountEvent::AccountUpdate {
            wallet_balance: 10_000.0,
            available_balance: 9_500.0,
        }).await;

        // 3. Đóng lệnh lãi +$25 -> compounding allocated_capital lên $125
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 50_000.0,
            unrealized_profit: 25.0,
        }).await;
        assert_eq!(engine.get_equity(), 125.0);

        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.0,
            entry_price: 50_000.0,
            unrealized_profit: 0.0,
        }).await;
        engine.on_account_event(&AccountEvent::OrderTradeUpdate {
            symbol: "BTCUSDT".into(),
            side: "SELL".into(),
            order_type: "STOP_MARKET".into(),
            order_status: "FILLED".into(),
            avg_price: 50_025.0,
            orig_qty: 1.0,
            executed_qty: 1.0,
            client_order_id: "win-1".into(),
            order_id: 101,
            realized_pnl: 25.0,
        }).await;
        assert_eq!(engine.get_allocated_capital(), 125.0);
        assert_eq!(engine.get_equity(), 125.0);

        // 4. Đóng lệnh lỗ -$50 -> Base Floor bảo vệ không cho allocated_capital tụt dưới initial_base_capital ($100)
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 50_000.0,
            unrealized_profit: 0.0,
        }).await;
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.0,
            entry_price: 50_000.0,
            unrealized_profit: 0.0,
        }).await;
        engine.on_account_event(&AccountEvent::OrderTradeUpdate {
            symbol: "BTCUSDT".into(),
            side: "SELL".into(),
            order_type: "STOP_MARKET".into(),
            order_status: "FILLED".into(),
            avg_price: 49_950.0,
            orig_qty: 1.0,
            executed_qty: 1.0,
            client_order_id: "loss-1".into(),
            order_id: 102,
            realized_pnl: -50.0,
        }).await;
        assert_eq!(engine.get_allocated_capital(), 100.0, "Base Floor phải giữ allocated_capital >= initial_base_capital ($100)!");
        assert_eq!(engine.get_equity(), 100.0);
    }

    #[tokio::test]
    async fn test_live_engine_update_sl_tp_never_blocks_entry_or_exit() {
        let mut engine = create_test_engine();

        // Mở vị thế Long 1.0 @ 60_000 với SL ban đầu 58_000
        engine.executor.set_active_sl("BTCUSDT", 58_000.0).await;
        engine.executor.set_active_tp("BTCUSDT", 64_000.0).await;
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;
        assert_eq!(engine.get_position().unwrap().current_tp_price, Some(64_000.0));

        // Gửi UpdateTradeSlTp -> không bao giờ được bật is_entry_or_exit_pending
        let update_action = Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_200.0),
            new_tp_price: None,
        };
        engine.execute_action_ctx(&update_action, 61_000.0, 1000, 10).await.unwrap();
        assert!(!engine.is_entry_or_exit_pending, "UpdateTradeSlTp tuyệt đối không được khóa entry/exit!");
        assert_eq!(engine.get_position().unwrap().current_sl_price, Some(58_000.0));

        // Nếu bị sàn từ chối qua SlUpdateRejected -> giữ nguyên SL xác nhận 58_000 và giải phóng state về Idle
        engine.on_account_event(&AccountEvent::SlUpdateRejected {
            symbol: "BTCUSDT".into(),
            reason: "-2021 Order would immediately trigger".into(),
        }).await;
        assert_eq!(engine.sl_update_state, SlUpdateState::Idle);
        assert_eq!(engine.get_position().unwrap().current_sl_price, Some(58_000.0));

        // Lệnh ClosePosition vẫn gửi được bình thường ngay cả khi đang chờ SL ACK
        engine.execute_action_ctx(&update_action, 61_000.0, 2000, 11).await.unwrap();
        assert!(matches!(engine.sl_update_state, SlUpdateState::WaitingExchangeAck { .. }));
        engine.execute_action_ctx(&Action::ClosePosition { portion: 1.0 }, 61_000.0, 3000, 12).await.unwrap();
        assert!(engine.is_entry_or_exit_pending);
    }

    #[tokio::test]
    async fn test_live_engine_concurrent_sl_update_queues_only_tighter_sl() {
        let mut engine = create_test_engine();

        // Kịch bản 1: Vị thế Long (SL càng cao càng chặt)
        engine.executor.set_active_sl("BTCUSDT", 58_000.0).await;
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;

        // 1. Gửi mức 59_000 -> vào WaitingExchangeAck
        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_000.0),
            new_tp_price: None,
        }, 61_000.0, 1000, 10).await.unwrap();
        assert!(matches!(
            engine.sl_update_state,
            SlUpdateState::WaitingExchangeAck { target_sl, .. } if (target_sl - 59_000.0).abs() < 1e-9
        ));
        assert_eq!(engine.queued_next_sl, None);

        // 2. Trong lúc chờ ACK: gửi 59_500 (chặt hơn 59_000) -> được xếp hàng
        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_500.0),
            new_tp_price: None,
        }, 61_500.0, 2000, 11).await.unwrap();
        assert_eq!(engine.queued_next_sl, Some(59_500.0));

        // 3. Trong lúc chờ ACK: gửi 59_200 (lỏng hơn 59_500) -> KHÔNG được ghi đè 59_500
        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_200.0),
            new_tp_price: None,
        }, 61_300.0, 3000, 12).await.unwrap();
        assert_eq!(engine.queued_next_sl, Some(59_500.0));

        // 4. Trong lúc chờ ACK: gửi 59_800 (chặt hơn 59_500) -> cập nhật lên 59_800
        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_800.0),
            new_tp_price: None,
        }, 62_000.0, 4000, 13).await.unwrap();
        assert_eq!(engine.queued_next_sl, Some(59_800.0));

        // 5. Khi SlTpSynced(59_000) về -> cập nhật current_sl_price=59_000 và tự động dispatch 59_800!
        engine.on_account_event(&AccountEvent::SlTpSynced {
            symbol: "BTCUSDT".into(),
            sl_price: Some(59_000.0),
            tp_price: None,
            sl_algo_id: Some(100),
            tp_algo_id: None,
        }).await;
        assert_eq!(engine.get_position().unwrap().current_sl_price, Some(59_000.0));
        assert_eq!(engine.queued_next_sl, None);
        assert!(matches!(
            engine.sl_update_state,
            SlUpdateState::WaitingExchangeAck { target_sl, .. } if (target_sl - 59_800.0).abs() < 1e-9
        ));

        // Kịch bản 2: Vị thế Short (SL càng thấp càng chặt)
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;
        engine.executor.set_active_sl("BTCUSDT", 62_000.0).await;
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: -1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;

        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 2,
            new_sl_price: Some(61_000.0),
            new_tp_price: None,
        }, 59_000.0, 5000, 20).await.unwrap();
        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 2,
            new_sl_price: Some(60_500.0),
            new_tp_price: None,
        }, 58_800.0, 6000, 21).await.unwrap();
        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 2,
            new_sl_price: Some(60_800.0), // lỏng hơn 60_500 với Short
            new_tp_price: None,
        }, 58_900.0, 7000, 22).await.unwrap();
        assert_eq!(engine.queued_next_sl, Some(60_500.0));
    }

    #[tokio::test]
    async fn test_live_engine_entry_or_exit_watchdog_recovers_after_15s() {
        let mut engine = create_test_engine();
        let now_ms = chrono::Utc::now().timestamp_millis();

        // 1. Khi mới gửi cách đây 2s (< 15s) -> Buy mới phải bị chặn
        engine.is_entry_or_exit_pending = true;
        engine.entry_or_exit_sent_at_ms = now_ms - 2_000;
        let blocked_buy = Action::Buy {
            size: 1.0,
            limit: None,
            stop: Some(58_000.0),
            policy: None,
            tag: Some("BLOCKED_TAG".to_string()),
        };
        engine.execute_action_ctx(&blocked_buy, 60_000.0, 1000, 1).await.unwrap();
        assert_eq!(engine.pending_playbook_tag, None);
        assert!(engine.is_entry_or_exit_pending);

        // 2. Khi đã treo quá 15s (VD: 16s trước) -> Watchdog tự mở khóa và cho phép lệnh Buy mới đi tiếp
        engine.entry_or_exit_sent_at_ms = now_ms - 16_000;
        let recovered_buy = Action::Buy {
            size: 1.0,
            limit: None,
            stop: Some(58_500.0),
            policy: None,
            tag: Some("RECOVERED_TAG".to_string()),
        };
        engine.execute_action_ctx(&recovered_buy, 60_000.0, 2000, 2).await.unwrap();
        assert_eq!(engine.pending_playbook_tag, Some("RECOVERED_TAG".to_string()));
        assert_eq!(engine.pending_initial_sl, Some(58_500.0));
        assert!(engine.is_entry_or_exit_pending);
        assert!(engine.entry_or_exit_sent_at_ms >= now_ms - 1_000);
    }

    #[tokio::test]
    async fn test_live_engine_close_action_clears_queued_sl_tp() {
        let mut engine = create_test_engine();

        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 1.0,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;

        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_000.0),
            new_tp_price: Some(64_000.0),
        }, 61_000.0, 1000, 10).await.unwrap();
        engine.execute_action_ctx(&Action::UpdateTradeSlTp {
            trade_id: 1,
            new_sl_price: Some(59_500.0),
            new_tp_price: Some(65_000.0),
        }, 61_500.0, 2000, 11).await.unwrap();
        assert_eq!(engine.queued_next_sl, Some(59_500.0));
        assert_eq!(engine.queued_next_tp, Some(65_000.0));

        // ClosePosition phải xóa ngay queued_next_sl & queued_next_tp
        engine.execute_action_ctx(&Action::ClosePosition { portion: 1.0 }, 61_500.0, 3000, 12).await.unwrap();
        assert_eq!(engine.queued_next_sl, None);
        assert_eq!(engine.queued_next_tp, None);
        assert!(engine.is_entry_or_exit_pending);

        // Kiểm tra tương tự với CloseLongs / CloseShorts
        engine.queued_next_sl = Some(59_600.0);
        engine.queued_next_tp = Some(66_000.0);
        engine.execute_action(&Action::CloseLongs { portion: 1.0 }, 61_500.0).await.unwrap();
        assert_eq!(engine.queued_next_sl, None);
        assert_eq!(engine.queued_next_tp, None);

        engine.queued_next_sl = Some(59_700.0);
        engine.queued_next_tp = Some(67_000.0);
        engine.execute_action(&Action::CloseShorts { portion: 1.0 }, 61_500.0).await.unwrap();
        assert_eq!(engine.queued_next_sl, None);
        assert_eq!(engine.queued_next_tp, None);
    }

    #[tokio::test]
    async fn test_live_engine_adopt_naked_position_anchors_initial_sl_from_synced() {
        let mut engine = create_test_engine();

        // 1. AccountManager phát PositionUpdate trước khi kịp đặt Emergency SL (vị thế trần -> initial_sl_price = None)
        engine.on_account_event(&AccountEvent::PositionUpdate {
            symbol: "BTCUSDT".into(),
            position_amt: 0.5,
            entry_price: 60_000.0,
            unrealized_profit: 0.0,
        }).await;
        let pos_before = engine.get_position().unwrap();
        assert_eq!(pos_before.initial_sl_price, None);
        assert_eq!(pos_before.current_sl_price, None);

        // 2. Sau đó Adopt & Protect đặt Emergency SL và phát SlTpSynced(58_500.0)
        engine.on_account_event(&AccountEvent::SlTpSynced {
            symbol: "BTCUSDT".into(),
            sl_price: Some(58_500.0),
            tp_price: Some(65_000.0),
            sl_algo_id: Some(777),
            tp_algo_id: Some(888),
        }).await;
        let pos_after = engine.get_position().unwrap();
        assert_eq!(pos_after.initial_sl_price, Some(58_500.0));
        assert_eq!(pos_after.current_sl_price, Some(58_500.0));
        assert_eq!(pos_after.current_tp_price, Some(65_000.0));

        // 3. Trailing SL kéo tiếp lên 59_500.0 -> initial_sl_price vẫn bất biến ở 58_500.0!
        engine.on_account_event(&AccountEvent::SlTpSynced {
            symbol: "BTCUSDT".into(),
            sl_price: Some(59_500.0),
            tp_price: None,
            sl_algo_id: Some(778),
            tp_algo_id: None,
        }).await;
        let pos_trailing = engine.get_position().unwrap();
        assert_eq!(pos_trailing.initial_sl_price, Some(58_500.0));
        assert_eq!(pos_trailing.current_sl_price, Some(59_500.0));
    }
}

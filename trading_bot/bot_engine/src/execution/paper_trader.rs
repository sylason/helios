use tracing::{info, warn, error};
use ferro_trade::broker::actions::Action;
use crate::error::BotError;
use crate::execution::engine::OrderExecutionOutcome;
use crate::models::account_state::AccountEvent;
use crate::models::asset_spec::{AssetSpec, PreparedEntryResult};
use serde::{Serialize, Deserialize};
use std::sync::atomic::{AtomicUsize, Ordering};

/// [TYPE-SAFE EXIT REASON]
/// Phân loại chính xác 100% lý do đóng lệnh cho hệ thống thống kê Quant
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExitReason {
    /// 1. Chạm Trailing Stoploss (đã dời theo chiều có lợi)
    TrailingStopLoss,
    /// 2. Chạm Cắt Lỗ Cứng Ban Đầu (vừa vào lệnh bị giật ngược)
    HardStopLoss,
    /// 3. Chạm Chốt Lời Mục Tiêu (Take Profit)
    TakeProfit,
    /// 4. Cắt lỗ sớm do thời gian đi ngang (Stagnant Time Decay)
    StagnantDecay,
    /// 5. Đóng lệnh giải phóng vốn vì ngâm quá 4 chu kỳ (Zombie Trade Timeout)
    ZombieTimeout,
    /// 6. Chốt Lời Động Theo Đỉnh Siêu Sóng (Trailing Take Profit Callback)
    TrailingTakeProfit,
    /// 7. Chiến lược chủ động phát tín hiệu đóng lệnh
    StrategySignalClose,
}

impl ExitReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            ExitReason::TrailingStopLoss => "TSL",
            ExitReason::HardStopLoss => "HARD_SL",
            ExitReason::TakeProfit => "TP",
            ExitReason::StagnantDecay => "STAGNANT_DECAY",
            ExitReason::ZombieTimeout => "ZOMBIE_TIMEOUT",
            ExitReason::TrailingTakeProfit => "TTP",
            ExitReason::StrategySignalClose => "STRATEGY_CLOSE",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperTradeRecord {
    pub id: usize,
    pub pos_type: PositionType,
    pub entry_price: f64,
    pub exit_price: f64,
    pub entry_timestamp: i64,
    pub exit_timestamp: i64,
    pub bars_held: usize,
    pub exit_reason: ExitReason,
    pub opening_playbook_tag: Option<String>,
    pub net_pnl: f64,
    pub pnl_pct: f64,
    pub equity_after: f64,
    pub mfe_pct: f64,
    pub mae_pct: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PositionType {
    None,
    Long,
    Short,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct SlTrajectoryPoint {
    pub timestamp: i64,
    pub pos_type: PositionType,
    pub sl_price: Option<f64>,
}

pub struct PaperTrader {
    pub symbol: String,
    pub equity: f64,
    pub initial_equity: f64,
    pub position_type: PositionType,
    pub entry_price: f64,
    pub position_size: f64, // Số lượng coin đang giữ
    pub commission_rate: f64,
    pub entry_commission: f64, // Phí mở lệnh của vị thế hiện tại
    pub leverage: f64,
    pub asset_spec: AssetSpec,
    pub initial_sl_price: Option<f64>, // Mức giá StopLoss ban đầu khi mở lệnh
    pub current_sl_price: Option<f64>, // Mức giá Trailing StopLoss bảo vệ
    pub current_tp_price: Option<f64>, // Mức giá TakeProfit chốt lời
    pub entry_timestamp: i64,          // Thời điểm mở vị thế (ms)
    pub entry_bar_index: usize,        // Chỉ số nến mở vị thế
    pub opening_playbook_tag: Option<String>, // Tag Scanner mở lệnh
    pub total_trades: usize,           // Tích lũy tổng số giao dịch từ đầu
    pub winning_trades: usize,         // Số giao dịch thắng tích lũy từ đầu
    pub losing_trades: usize,          // Số giao dịch thua tích lũy từ đầu
    pub closed_trades: Vec<PaperTradeRecord>,
    pub last_closed_trade: Option<PaperTradeRecord>, // Lệnh vừa đóng gần nhất phục vụ Cầu Dao và hạch toán
    pub highest_price_seen: f64,       // Giá cao nhất đạt được trong vòng đời vị thế (MFE/MAE tracking)
    pub lowest_price_seen: f64,        // Giá thấp nhất đạt được trong vòng đời vị thế (MFE/MAE tracking)
    pub peak_timestamp: i64,           // [TODO-AUDIT-NEW-12] Mốc thời gian khi đạt đỉnh thuận lợi (ms)
    pub sl_trajectory: Vec<SlTrajectoryPoint>, // Quỹ đạo Trailing SL qua từng nến phục vụ đồ thị SuperTrend
    pub last_logged_trade_idx: AtomicUsize, // Vị trí trade cuối cùng đã log để chống lặp quadratic
}

impl PaperTrader {
    pub fn new_with_spec(symbol: String, initial_equity: f64, commission_rate: f64, asset_spec: AssetSpec) -> Self {
        Self {
            symbol,
            equity: initial_equity,
            initial_equity,
            position_type: PositionType::None,
            entry_price: 0.0,
            position_size: 0.0,
            commission_rate,
            entry_commission: 0.0,
            leverage: 1.0,
            asset_spec,
            initial_sl_price: None,
            current_sl_price: None,
            current_tp_price: None,
            entry_timestamp: 0,
            entry_bar_index: 0,
            opening_playbook_tag: None,
            total_trades: 0,
            winning_trades: 0,
            losing_trades: 0,
            closed_trades: Vec::new(),
            last_closed_trade: None,
            highest_price_seen: 0.0,
            lowest_price_seen: 0.0,
            peak_timestamp: 0,
            sl_trajectory: Vec::new(),
            last_logged_trade_idx: AtomicUsize::new(0),
        }
    }

    #[cfg(test)]
    pub fn new(symbol: String, initial_equity: f64, commission_rate: f64) -> Self {
        let mut spec = AssetSpec::for_unit_test(&symbol);
        // Hỗ trợ cả ETHUSDT ($2000) và Memecoin sub-cent ($0.00001045) trong unit test nội bộ
        spec.tick_size = 1e-8;
        spec.step_size = 1e-8;
        spec.min_qty = 1e-8;
        spec.max_qty = 1e12;
        spec.price_precision = 8;
        spec.qty_precision = 8;
        Self::new_with_spec(symbol, initial_equity, commission_rate, spec)
    }


    /// Ghi nhận trạng thái SL tại cuối mỗi cây nến phục vụ vẽ đường Trailing SL kiểu SuperTrend
    pub fn record_sl_snapshot(&mut self, timestamp: i64) {
        self.sl_trajectory.push(SlTrajectoryPoint {
            timestamp,
            pos_type: self.position_type,
            sl_price: if self.position_type == PositionType::None {
                None
            } else {
                self.current_sl_price.filter(|sl| sl.is_finite() && *sl > 0.0)
            },
        });
    }

    /// Quy đổi `1 đơn vị vị thế (coin / lot) * chênh lệch giá` sang tiền tệ ví tài khoản (USD).
    /// Crypto: `contract_size = 1.0, quote_to_account_rate = 1.0`.
    /// Forex/CFD (`EURUSD`, `GBPJPY`): `contract_size = 100_000.0, quote_to_account_rate = tỷ giá quote -> USD`.
    #[inline]
    fn position_value_multiplier(&self) -> f64 {
        let cs = self.asset_spec.contract_size;
        let rate = self.asset_spec.quote_to_account_rate;
        if cs.is_finite() && cs > 0.0 && rate.is_finite() && rate > 0.0 {
            let mult = cs * rate;
            if mult.is_finite() && mult > 0.0 {
                return mult;
            }
        }
        0.0
    }

    /// Giá trị danh nghĩa (notional) theo tiền tệ ví tài khoản tại mức giá `price`.
    #[inline]
    fn position_notional_at(&self, price: f64) -> f64 {
        price * self.position_size * self.position_value_multiplier()
    }

    /// Ký quỹ (margin) ban đầu theo tiền tệ ví tài khoản tại `entry_price`.
    #[inline]
    fn position_margin_used(&self) -> f64 {
        self.position_notional_at(self.entry_price) / self.leverage.max(1.0)
    }

    /// Cập nhật PnL nếu có vị thế đang mở (Unrealized PnL)
    pub fn get_unrealized_pnl(&self, current_price: f64) -> f64 {
        if self.position_type == PositionType::None {
            return 0.0;
        }

        let price_diff = if self.position_type == PositionType::Long {
            current_price - self.entry_price
        } else {
            self.entry_price - current_price
        };

        price_diff * self.position_size * self.position_value_multiplier()
    }

    /// Tính toán vốn hiện tại (Bao gồm Unrealized PnL)
    pub fn get_total_equity(&self, current_price: f64) -> f64 {
        self.equity + self.get_unrealized_pnl(current_price)
    }

    /// Báo cáo thống kê tích lũy toàn bộ thời gian (Cumulative All-Time Report)
    pub fn log_cumulative_report(&self, current_price: f64, time_label: &str) {
        let total_eq = self.get_total_equity(current_price);
        let net_profit = total_eq - self.initial_equity;
        let ret_pct = if self.initial_equity > 0.0 {
            (net_profit / self.initial_equity) * 100.0
        } else {
            0.0
        };
        let win_rate = if self.total_trades > 0 {
            (self.winning_trades as f64 / self.total_trades as f64) * 100.0
        } else {
            0.0
        };
        let pos_str = match self.position_type {
            PositionType::Long => format!(
                "LONG {:.4} @ {} (uPnL: ${:+.2})",
                self.position_size,
                helios::telemetry::format_adaptive_price(self.entry_price),
                self.get_unrealized_pnl(current_price)
            ),
            PositionType::Short => format!(
                "SHORT {:.4} @ {} (uPnL: ${:+.2})",
                self.position_size,
                helios::telemetry::format_adaptive_price(self.entry_price),
                self.get_unrealized_pnl(current_price)
            ),
            PositionType::None => "NONE (Đang chờ tín hiệu)".to_string(),
        };

        info!("╔══════════════════════════════════════════════════════════════════════════════════════════════════╗");
        info!("║ 📊 CUMULATIVE PAPER REPORT [{}] | Period: {:<50} ║", self.symbol, time_label);
        info!("╠══════════════════════════════════════════════════════════════════════════════════════════════════╣");
        info!("║ 💰 Balance: ${:.2} -> ${:.2} | Net PnL: ${:+.2} ({:+.2}%)", self.initial_equity, total_eq, net_profit, ret_pct);
        info!("║ 🎯 Trades: {} (Win: {}, Loss: {}) | Win Rate: {:.1}%", self.total_trades, self.winning_trades, self.losing_trades, win_rate);
        info!("║ 📈 Active Position: {}", pos_str);
        info!("╚══════════════════════════════════════════════════════════════════════════════════════════════════╝");
    }

    /// Broadcast sự kiện trạng thái vị thế và tài khoản ra EventBus
    fn broadcast_account_events(&self, account_tx: Option<&tokio::sync::broadcast::Sender<AccountEvent>>) {
        if let Some(tx) = account_tx {
            let position_amt = match self.position_type {
                PositionType::Long => self.position_size,
                PositionType::Short => -self.position_size,
                PositionType::None => 0.0,
            };
            let pos_evt = AccountEvent::PositionUpdate {
                symbol: self.symbol.clone(),
                position_amt,
                entry_price: self.entry_price,
                unrealized_profit: 0.0,
            };
            let acc_evt = AccountEvent::AccountUpdate {
                wallet_balance: self.equity,
                available_balance: self.equity,
            };

            let _ = tx.send(pos_evt);
            let _ = tx.send(acc_evt);
        }
    }

    /// Đóng vị thế hiện tại
    pub fn close_position(
        &mut self, 
        current_price: f64, 
        exit_reason: ExitReason,
        exit_timestamp: i64,
        exit_bar_index: usize,
        account_tx: Option<&tokio::sync::broadcast::Sender<AccountEvent>>
    ) {
        if self.position_type == PositionType::None {
            return;
        }

        let pnl = self.get_unrealized_pnl(current_price);
        let exit_value = self.position_notional_at(current_price);
        let exit_commission = exit_value * self.commission_rate;
        let old_position = self.position_type.clone();
        
        // PnL ròng sau khi trừ phí đóng lệnh (Equity đã bị trừ entry_commission trước đó)
        let net_pnl_realized = pnl - exit_commission;
        let total_commission = self.entry_commission + exit_commission;
        let net_pnl_trade = pnl - total_commission; // Net PnL hoàn chỉnh cả 2 chiều để lưu record

        let margin_used = self.position_margin_used();
        let pnl_pct = if margin_used > 0.0 { (net_pnl_trade / margin_used) * 100.0 } else { 0.0 };

        // Cập nhật Equity & Thống kê tích lũy toàn bộ thời gian
        self.equity += net_pnl_realized;
        self.total_trades += 1;
        if net_pnl_trade > 0.0 {
            self.winning_trades += 1;
        } else if net_pnl_trade < 0.0 {
            self.losing_trades += 1;
        }
        
        let bars_held = self.compute_bars_held(exit_timestamp, exit_bar_index);

        let (mfe_pct, mae_pct) = match old_position {
            PositionType::Long => {
                let mfe = if self.entry_price > 0.0 {
                    ((self.highest_price_seen.max(current_price) - self.entry_price) / self.entry_price) * 100.0 * self.leverage
                } else { 0.0 };
                let mae = if self.entry_price > 0.0 && self.lowest_price_seen > 0.0 {
                    ((self.lowest_price_seen.min(current_price) - self.entry_price) / self.entry_price) * 100.0 * self.leverage
                } else { 0.0 };
                (mfe, mae)
            },
            PositionType::Short => {
                let mfe = if self.entry_price > 0.0 && self.lowest_price_seen > 0.0 {
                    ((self.entry_price - self.lowest_price_seen.min(current_price)) / self.entry_price) * 100.0 * self.leverage
                } else { 0.0 };
                let mae = if self.entry_price > 0.0 {
                    ((self.entry_price - self.highest_price_seen.max(current_price)) / self.entry_price) * 100.0 * self.leverage
                } else { 0.0 };
                (mfe, mae)
            },
            PositionType::None => (0.0, 0.0),
        };

        let trade_record = PaperTradeRecord {
            id: self.total_trades,
            pos_type: old_position.clone(),
            entry_price: self.entry_price,
            exit_price: current_price,
            entry_timestamp: self.entry_timestamp,
            exit_timestamp,
            bars_held,
            exit_reason,
            opening_playbook_tag: self.opening_playbook_tag.clone(),
            net_pnl: net_pnl_trade,
            pnl_pct,
            equity_after: self.equity,
            mfe_pct,
            mae_pct,
        };

        self.last_closed_trade = Some(trade_record.clone());
        self.closed_trades.push(trade_record);

        let (icon, side_str) = match old_position {
            PositionType::Long => ("🔴 [CLOSE LONG] ", "LONG"),
            PositionType::Short => ("🟢 [CLOSE SHORT]", "SHORT"),
            PositionType::None => ("⚪ [CLOSE NONE] ", "NONE"),
        };
        let pnl_icon = if net_pnl_trade >= 0.0 { "💰" } else { "💸" };
        let tag_str = self.opening_playbook_tag.as_deref().unwrap_or("NORMAL");

        info!(
            "{} #{:03} [{}] [{}] Entry: {} -> Exit: {} [{}] | {} PnL: ${:+.2} ({:+.1}% ROE) | MFE: {:+.1}% | MAE: {:+.1}% | Held: {} bars | Fee: ${:.2} | Balance: ${:.2}",
            icon,
            self.total_trades,
            side_str,
            tag_str,
            helios::telemetry::format_adaptive_price(self.entry_price),
            helios::telemetry::format_adaptive_price(current_price),
            exit_reason.as_str(),
            pnl_icon,
            net_pnl_trade,
            pnl_pct,
            mfe_pct,
            mae_pct,
            bars_held,
            total_commission,
            self.equity
        );

        self.position_type = PositionType::None;
        self.entry_price = 0.0;
        self.position_size = 0.0;
        self.entry_commission = 0.0;
        self.initial_sl_price = None;
        self.current_sl_price = None;
        self.current_tp_price = None;
        self.entry_timestamp = 0;
        self.entry_bar_index = 0;
        self.opening_playbook_tag = None;
        self.highest_price_seen = 0.0;
        self.lowest_price_seen = 0.0;

        self.broadcast_account_events(account_tx);
    }

    /// Rút thông tin lệnh vừa đóng gần nhất (drain pattern)
    pub fn take_last_closed_trade(&mut self) -> Option<PaperTradeRecord> {
        self.last_closed_trade.take()
    }

    /// Định dạng các dòng lệnh trong bảng lịch sử giao dịch với giá thích ứng, giữ căn lề cột 10 ký tự.
    fn log_trade_table_rows(trades: &[PaperTradeRecord]) {
        for t in trades {
            let icon = if t.net_pnl >= 0.0 { "🟢" } else { "🔴" };
            let side = match t.pos_type {
                PositionType::Long => "LONG ",
                PositionType::Short => "SHORT",
                PositionType::None => "NONE ",
            };
            let tag = t.opening_playbook_tag.as_deref().unwrap_or("NORMAL");
            let open_time = chrono::DateTime::from_timestamp_millis(t.entry_timestamp)
                .map(|dt| dt.format("%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "--".to_string());
            let close_time = chrono::DateTime::from_timestamp_millis(t.exit_timestamp)
                .map(|dt| dt.format("%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "--".to_string());
            let held_str = format!("{} bars", t.bars_held);
            let entry_str = helios::telemetry::format_adaptive_price(t.entry_price);
            let exit_str = helios::telemetry::format_adaptive_price(t.exit_price);
            info!(
                "║ {:04} ║ {}{} ║ {:<12} ║ {:<12} ║ {:<12} ║ {:>8} ║ {:>10} ║ {:>10} ║ {:>+10.2} ║ {:>+7.1}% ║ {:>+7.1}% ║ {:>+7.1}% ║ {:<18} ║",
                t.id,
                icon,
                side,
                tag,
                open_time,
                close_time,
                held_str,
                entry_str,
                exit_str,
                t.net_pnl,
                t.pnl_pct,
                t.mfe_pct,
                t.mae_pct,
                t.exit_reason.as_str()
            );
        }
    }

    /// Ghi log trạng thái vị thế đang mở với giá thích ứng.
    fn log_open_position(&self, label: &str, current_price: f64) {
        if self.position_type == PositionType::None {
            return;
        }
        let u_pnl = self.get_unrealized_pnl(current_price);
        let margin_used = self.position_margin_used();
        let u_pnl_pct = if margin_used > 0.0 { (u_pnl / margin_used) * 100.0 } else { 0.0 };
        let pos_str = match self.position_type {
            PositionType::Long => "LONG ",
            PositionType::Short => "SHORT",
            PositionType::None => "NONE ",
        };
        let sl_str = self
            .current_sl_price
            .map(helios::telemetry::format_adaptive_price)
            .unwrap_or_else(|| "None".to_string());
        let tp_str = self
            .current_tp_price
            .map(helios::telemetry::format_adaptive_price)
            .unwrap_or_else(|| "None".to_string());
        let tag_str = self.opening_playbook_tag.as_deref().unwrap_or("NORMAL");
        let icon = if u_pnl >= 0.0 { "🟢" } else { "🔴" };
        info!(
            "📌 [{}] {} {} [{}] Entry: {} | Now: {} | Size: {:.4} | SL: {} | TP: {} | uPnL: ${:+.2} ({:+.1}% ROE)",
            label,
            icon,
            pos_str,
            tag_str,
            helios::telemetry::format_adaptive_price(self.entry_price),
            helios::telemetry::format_adaptive_price(current_price),
            self.position_size,
            sl_str,
            tp_str,
            u_pnl,
            u_pnl_pct
        );
    }

    /// In ra bảng log tóm tắt các lệnh MỚI đóng kể từ lần in trước (Chống quadratic log spam)
    pub fn log_all_trades(&self, current_price: f64) {
        let prev_idx = self.last_logged_trade_idx.swap(self.closed_trades.len(), Ordering::SeqCst);
        let total = self.closed_trades.len();

        if total == 0 {
            info!("📋 [PAPER TRADER] Hiện tại chưa có giao dịch nào hoàn tất trong kỳ.");
        } else if prev_idx >= total {
            info!("📋 [PAPER TRADER] Không có giao dịch mới đóng trong chu kỳ qua (Tổng số lệnh đã hoàn tất: {}).", total);
        } else {
            let new_trades = &self.closed_trades[prev_idx..total];
            info!("╔═══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗");
            info!("║ 📋 [PAPER TRADER] GIAO DỊCH MỚI ĐÓNG TRONG KỲ: {:<3} lệnh (Lũy kế: {}/{} lệnh)                                                                                      ║", new_trades.len(), prev_idx + 1, total);
            info!("╠══════╦═══════╦══════════════╦══════════════╦══════════════╦══════════╦════════════╦════════════╦════════════╦══════════╦══════════╦══════════╦════════════════════╣");
            info!("║  ID  ║ SIDE  ║ PLAYBOOK     ║  OPEN TIME   ║  CLOSE TIME  ║   HELD   ║   ENTRY    ║    EXIT    ║ NET PnL ($)║ ROE (%)  ║ MFE (%)  ║ MAE (%)  ║ EXIT REASON        ║");
            info!("╠══════╬═══════╬══════════════╬══════════════╬══════════════╬══════════╬════════════╬════════════╬════════════╬══════════╬══════════╬══════════╬════════════════════╣");
            Self::log_trade_table_rows(new_trades);
            info!("╚══════╩═══════╩══════════════╩══════════════╩══════════════╩══════════╩════════════╩════════════╩════════════╩══════════╩══════════╩══════════╩════════════════════╝");
        }

        self.log_open_position("OPEN POSITION", current_price);
    }

    /// In ra bảng log tổng kết toàn bộ 100% lịch sử giao dịch khi kết thúc bài test (Chỉ in 1 lần duy nhất)
    pub fn log_final_summary(&self, current_price: f64) {
        if self.closed_trades.is_empty() {
            info!("📋 [PAPER TRADER FINAL] Không có giao dịch nào được thực hiện trong toàn bộ phiên test.");
            return;
        }

        info!("╔═══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗");
        info!("║ 🏆 [PAPER TRADER FINAL SUMMARY] TỔNG HỢP TOÀN BỘ GIAO DỊCH (Tổng số: {:<3} lệnh)                                                                                 ║", self.closed_trades.len());
        info!("╠══════╦═══════╦══════════════╦══════════════╦══════════════╦══════════╦════════════╦════════════╦════════════╦══════════╦══════════╦══════════╦════════════════════╣");
        info!("║  ID  ║ SIDE  ║ PLAYBOOK     ║  OPEN TIME   ║  CLOSE TIME  ║   HELD   ║   ENTRY    ║    EXIT    ║ NET PnL ($)║ ROE (%)  ║ MFE (%)  ║ MAE (%)  ║ EXIT REASON        ║");
        info!("╠══════╬═══════╬══════════════╬══════════════╬══════════════╬══════════╬════════════╬════════════╬════════════╬══════════╬══════════╬══════════╬════════════════════╣");
        Self::log_trade_table_rows(&self.closed_trades);
        info!("╚══════╩═══════╩══════════════╩══════════════╩══════════════╩══════════╩════════════╩════════════╩════════════╩══════════╩══════════╩══════════╩════════════════════╝");
        for line in Self::format_closed_trades_breakdown(&self.closed_trades) {
            info!("{}", line);
        }

        self.log_open_position("FINAL OPEN POSITION", current_price);
    }

    fn format_closed_trades_breakdown(trades: &[PaperTradeRecord]) -> Vec<String> {
        let mut long_n = 0usize;
        let mut long_w = 0usize;
        let mut long_pnl = 0.0_f64;
        let mut short_n = 0usize;
        let mut short_w = 0usize;
        let mut short_pnl = 0.0_f64;

        let mut hard_n = 0usize;
        let mut hard_pnl = 0.0_f64;
        let mut tsl_w_n = 0usize;
        let mut tsl_w_pnl = 0.0_f64;
        let mut tsl_l_n = 0usize;
        let mut tsl_l_pnl = 0.0_f64;
        let mut other_n = 0usize;
        let mut other_pnl = 0.0_f64;

        for t in trades {
            let is_win = t.net_pnl > 0.0;
            match t.pos_type {
                PositionType::Long => {
                    long_n += 1;
                    if is_win {
                        long_w += 1;
                    }
                    long_pnl += t.net_pnl;
                }
                PositionType::Short => {
                    short_n += 1;
                    if is_win {
                        short_w += 1;
                    }
                    short_pnl += t.net_pnl;
                }
                PositionType::None => {}
            }
            match t.exit_reason {
                ExitReason::HardStopLoss => {
                    hard_n += 1;
                    hard_pnl += t.net_pnl;
                }
                ExitReason::TrailingStopLoss => {
                    if is_win {
                        tsl_w_n += 1;
                        tsl_w_pnl += t.net_pnl;
                    } else {
                        tsl_l_n += 1;
                        tsl_l_pnl += t.net_pnl;
                    }
                }
                _ => {
                    other_n += 1;
                    other_pnl += t.net_pnl;
                }
            }
        }

        let wr = |w: usize, n: usize| -> f64 {
            if n > 0 { (w as f64 / n as f64) * 100.0 } else { 0.0 }
        };
        vec![
            format!(
                "📊 [SIDE BREAKDOWN] LONG: {} trades ({}W, {:.1}% WR, {:+.2} USD) | SHORT: {} trades ({}W, {:.1}% WR, {:+.2} USD)",
                long_n, long_w, wr(long_w, long_n), long_pnl,
                short_n, short_w, wr(short_w, short_n), short_pnl
            ),
            format!(
                "📊 [EXIT BREAKDOWN] HARD_SL: {} ({:+.2}$) | TSL_WIN: {} ({:+.2}$) | TSL_LOSS: {} ({:+.2}$) | OTHER: {} ({:+.2}$)",
                hard_n, hard_pnl, tsl_w_n, tsl_w_pnl, tsl_l_n, tsl_l_pnl, other_n, other_pnl
            ),
        ]
    }

    // TODO(Chặng 3 / PLAN_01): Bổ sung Liquidation Watchdog thực tế trên MarkPrice cho PaperTrader

    /// Mở vị thế mới (Dùng chung hàm `AssetSpec::prepare_entry_order` với Live — dự trữ phí mở lệnh & Veto SL==Entry)
    pub fn open_position(
        &mut self, 
        pos_type: PositionType, 
        current_price: f64, 
        size_pct: Option<f64>,
        initial_sl: Option<f64>,
        initial_tp: Option<f64>,
        tag: Option<String>,
        entry_timestamp: i64,
        entry_bar_index: usize,
        account_tx: Option<&tokio::sync::broadcast::Sender<AccountEvent>>
    ) -> OrderExecutionOutcome {
        if self.position_type != PositionType::None {
            self.close_position(current_price, ExitReason::StrategySignalClose, entry_timestamp, entry_bar_index, account_tx);
            return OrderExecutionOutcome::Executed;
        }

        let is_long = match pos_type {
            PositionType::Long => true,
            PositionType::Short => false,
            PositionType::None => {
                return OrderExecutionOutcome::Vetoed {
                    reason: "Không thể mở vị thế với PositionType::None".to_string(),
                };
            }
        };
        let size_ratio = size_pct.filter(|&s| s > 0.0).unwrap_or(1.0);
        let prep = match self.asset_spec.prepare_entry_order(
            is_long,
            self.equity,
            size_ratio,
            current_price,
            initial_sl,
            initial_tp,
            self.leverage.max(1.0),
            true,
            Some(self.commission_rate),
        ) {
            PreparedEntryResult::Approved(p) => p,
            PreparedEntryResult::Vetoed { reason } => {
                warn!("🛡️ [PAPER VETO] Symbol: {} | {}", self.symbol, reason);
                return OrderExecutionOutcome::Vetoed { reason };
            }
        };

        let trade_value = prep.qty * prep.exec_price * self.position_value_multiplier();
        let commission = trade_value * self.commission_rate;
        self.entry_commission = commission;
        
        // Trừ phí mở lệnh
        self.equity = (self.equity - commission).max(0.0);
        
        // Cập nhật vị thế theo thông số đã làm tròn chuẩn sàn
        self.position_size = prep.qty;
        self.entry_price = prep.exec_price;
        self.position_type = pos_type;
        self.initial_sl_price = prep.sl_price;
        self.current_sl_price = prep.sl_price;
        self.current_tp_price = prep.tp_price;
        self.entry_timestamp = entry_timestamp;
        self.entry_bar_index = entry_bar_index;
        self.opening_playbook_tag = tag;
        self.highest_price_seen = prep.exec_price;
        self.lowest_price_seen = prep.exec_price;
        self.peak_timestamp = entry_timestamp;

        let (icon, side_str) = match self.position_type {
            PositionType::Long => ("🟢 [OPEN LONG] ", "LONG"),
            PositionType::Short => ("🔴 [OPEN SHORT]", "SHORT"),
            PositionType::None => ("⚪ [OPEN NONE] ", "NONE"),
        };
        let entry_display = helios::telemetry::format_adaptive_price(self.entry_price);
        let sl_display = self
            .current_sl_price
            .map(helios::telemetry::format_adaptive_price)
            .unwrap_or_else(|| "None".to_string());
        let tp_display = self
            .current_tp_price
            .map(helios::telemetry::format_adaptive_price)
            .unwrap_or_else(|| "None".to_string());
        let tag_display = self.opening_playbook_tag.as_deref().unwrap_or("NORMAL");
        let margin_used = self.position_margin_used();
        let margin_pct = if self.equity > 0.0 {
            (margin_used / self.equity) * 100.0
        } else {
            0.0
        };

        info!(
            "{} #{:03} [{}] @ {} | Size: {:.4} (${:.1}, {:.0}x) | Margin: ${:.2} ({:.1}%) | SL: {} | TP: {} | Tag: {}",
            icon,
            self.total_trades + 1,
            side_str,
            entry_display,
            self.position_size,
            trade_value,
            self.leverage,
            margin_used,
            margin_pct,
            sl_display,
            tp_display,
            tag_display
        );

        self.broadcast_account_events(account_tx);
        OrderExecutionOutcome::Executed
    }

    /// Tính số nến nắm giữ vị thế từ chênh lệch thời gian thực (ms, miễn nhiễm reset `bar_index` giữa các chunk `fast_chunked`);
    /// fallback về `bar_diff` cho các unit test không truyền timestamp. (Giả định nến cơ sở 1m = 60_000 ms).
    fn compute_bars_held(&self, exit_timestamp: i64, exit_bar_index: usize) -> usize {
        let duration = exit_timestamp.saturating_sub(self.entry_timestamp);
        if duration >= 60_000 {
            (duration / 60_000) as usize
        } else if duration >= 60 && self.entry_timestamp > 0 && self.entry_timestamp < 10_000_000_000 {
            (duration / 60) as usize
        } else {
            exit_bar_index.saturating_sub(self.entry_bar_index).max(1)
        }
    }

    /// Xác định giá khớp Stop Loss thực tế và ghi log cảnh báo nếu nến mở cửa nhảy gap vượt SL.
    fn resolve_sl_execution_price(&self, sl: f64, candle_open: f64) -> f64 {
        let (exec_sl, has_gap) = match self.position_type {
            PositionType::Long => if candle_open < sl { (candle_open, true) } else { (sl, false) },
            PositionType::Short => if candle_open > sl { (candle_open, true) } else { (sl, false) },
            PositionType::None => (sl, false),
        };
        if has_gap {
            let slip_diff = (candle_open - sl).abs();
            let slip_pct = if self.entry_price > 0.0 {
                (slip_diff / self.entry_price) * 100.0
            } else {
                0.0
            };
            warn!(
                "⚠️ [GAP SLIPPAGE HIT] Symbol: {} | Side: {:?} | Target SL: {} | Candle Open: {} \
                | Gap Slippage: {} ({:.2}%) | Executed at Open ({}) instead of SL price!",
                self.symbol,
                self.position_type,
                helios::telemetry::format_adaptive_price(sl),
                helios::telemetry::format_adaptive_price(candle_open),
                helios::telemetry::format_adaptive_price(slip_diff),
                slip_pct,
                helios::telemetry::format_adaptive_price(exec_sl)
            );
        }
        exec_sl
    }

    /// Quét nến real-time xem giá High/Low có chạm Trailing SL hay TP hay không
    pub fn on_candle(
        &mut self, 
        candle: &crate::models::models::Candle, 
        bar_index: usize,
        account_tx: Option<&tokio::sync::broadcast::Sender<AccountEvent>>
    ) -> bool {
        if self.position_type == PositionType::None {
            return false;
        }

        if candle.high > self.highest_price_seen {
            self.highest_price_seen = candle.high;
            if self.position_type == PositionType::Long {
                self.peak_timestamp = candle.timestamp;
            }
        }

        if self.lowest_price_seen == 0.0 || candle.low < self.lowest_price_seen {
            self.lowest_price_seen = candle.low;
            if self.position_type == PositionType::Short {
                self.peak_timestamp = candle.timestamp;
            }
        }

        let sl_opt = self.current_sl_price;
        let tp_opt = self.current_tp_price;

        let (is_sl_hit, is_tp_hit) = match self.position_type {
            PositionType::Long => (
                sl_opt.map_or(false, |sl| candle.low <= sl),
                tp_opt.map_or(false, |tp| candle.high >= tp),
            ),
            PositionType::Short => (
                sl_opt.map_or(false, |sl| candle.high >= sl),
                tp_opt.map_or(false, |tp| candle.low <= tp),
            ),
            PositionType::None => (false, false),
        };

        if is_sl_hit && is_tp_hit {
            // =========================================================================
            // 🛡️ CHUẨN HÓA MÔ HÌNH KHỚP LỆNH PESSIMISTIC (KHỚP 1:1 VỚI FERRO_TRADE BROKER)
            // =========================================================================
            // Trong ferro_trade::Broker (kế thừa 1:1 từ backtesting.py), lệnh Stop Loss luôn được
            // push_front vào đầu hàng đợi và duyệt trước Take Profit. Khi nến quét cả 2 mức SL & TP,
            // Stop Loss LUÔN ĐƯỢC KHỚP và Take Profit bị hủy ngay lập tức (Bảo thủ tuyệt đối).
            let sl = sl_opt.unwrap();
            let tp = tp_opt.unwrap();
            info!(
                "🛡️ [PESSIMISTIC DUAL-HIT MATCHED] Symbol: {} | Candle: {} | O: {}, H: {}, L: {}, C: {} \
                | Pos: {:?} @ {} | Both SL: {} and TP: {} hit -> EXECUTED STOP LOSS (1:1 with Backtest Broker)!",
                self.symbol,
                candle.timestamp,
                helios::telemetry::format_adaptive_price(candle.open),
                helios::telemetry::format_adaptive_price(candle.high),
                helios::telemetry::format_adaptive_price(candle.low),
                helios::telemetry::format_adaptive_price(candle.close),
                self.position_type,
                helios::telemetry::format_adaptive_price(self.entry_price),
                helios::telemetry::format_adaptive_price(sl),
                helios::telemetry::format_adaptive_price(tp)
            );

            let is_tsl = self.check_is_tsl(sl);
            let reason = if is_tsl { ExitReason::TrailingStopLoss } else { ExitReason::HardStopLoss };
            let exec_sl = self.resolve_sl_execution_price(sl, candle.open);
            self.close_position(exec_sl, reason, candle.timestamp, bar_index, account_tx);
            return true;
        } else if is_sl_hit {
            let sl = sl_opt.unwrap();
            let is_tsl = self.check_is_tsl(sl);
            let reason = if is_tsl { ExitReason::TrailingStopLoss } else { ExitReason::HardStopLoss };
            let exec_sl = self.resolve_sl_execution_price(sl, candle.open);
            self.close_position(exec_sl, reason, candle.timestamp, bar_index, account_tx);
            return true;
        } else if is_tp_hit {
            let tp = tp_opt.unwrap();
            let exec_tp = match self.position_type {
                PositionType::Long => if candle.open > tp { candle.open } else { tp },
                PositionType::Short => if candle.open < tp { candle.open } else { tp },
                PositionType::None => tp,
            };
            self.close_position(exec_tp, ExitReason::TakeProfit, candle.timestamp, bar_index, account_tx);
            return true;
        }

        false
    }

    /// Xử lý tín hiệu (Action) từ Strategy — thực thi Close-to-Flat khi đảo chiều để khớp 1:1 với Live.
    pub fn process_action(
        &mut self, 
        action: Action, 
        current_price: f64, 
        timestamp: i64,
        bar_index: usize,
        account_tx: Option<&tokio::sync::broadcast::Sender<AccountEvent>>
    ) -> Result<OrderExecutionOutcome, BotError> {
        use ferro_trade::broker::policies::RiskPolicy;

        match action {
            Action::Buy { size, policy, tag, .. } => {
                if self.position_type == PositionType::Short {
                    // Luật Đảo Chiều Close-to-Flat: Chỉ đóng Short về Flat và chờ nến mới
                    self.close_position(current_price, ExitReason::StrategySignalClose, timestamp, bar_index, account_tx);
                    return Ok(OrderExecutionOutcome::Executed);
                }
                if self.position_type == PositionType::None {
                    let (initial_sl, initial_tp) = match policy {
                        Some(RiskPolicy::FixedPrice { sl_price, tp_price }) => (sl_price, tp_price),
                        _ => (None, None),
                    };
                    return Ok(self.open_position(PositionType::Long, current_price, Some(size), initial_sl, initial_tp, tag, timestamp, bar_index, account_tx));
                }
                Ok(OrderExecutionOutcome::Executed)
            }
            Action::Sell { size, policy, tag, .. } => {
                if self.position_type == PositionType::Long {
                    // Luật Đảo Chiều Close-to-Flat: Chỉ đóng Long về Flat và chờ nến mới
                    self.close_position(current_price, ExitReason::StrategySignalClose, timestamp, bar_index, account_tx);
                    return Ok(OrderExecutionOutcome::Executed);
                }
                if self.position_type == PositionType::None {
                    let (initial_sl, initial_tp) = match policy {
                        Some(RiskPolicy::FixedPrice { sl_price, tp_price }) => (sl_price, tp_price),
                        _ => (None, None),
                    };
                    return Ok(self.open_position(PositionType::Short, current_price, Some(size), initial_sl, initial_tp, tag, timestamp, bar_index, account_tx));
                }
                Ok(OrderExecutionOutcome::Executed)
            }
            Action::CloseLongs { .. } => {
                if self.position_type == PositionType::Long {
                    self.close_position(current_price, ExitReason::StrategySignalClose, timestamp, bar_index, account_tx);
                }
                Ok(OrderExecutionOutcome::Executed)
            }
            Action::CloseShorts { .. } => {
                if self.position_type == PositionType::Short {
                    self.close_position(current_price, ExitReason::StrategySignalClose, timestamp, bar_index, account_tx);
                }
                Ok(OrderExecutionOutcome::Executed)
            }
            Action::ClosePosition { .. } => {
                if self.position_type != PositionType::None {
                    let pnl = self.get_unrealized_pnl(current_price);
                    let bars_held = self.compute_bars_held(timestamp, bar_index);
                    info!(
                        "📤 [STRATEGY SIGNAL CLOSE] StrategySignalClose | Held: {} bars | Entry: {} | Current: {} | uPnL: ${:+.2}",
                        bars_held,
                        helios::telemetry::format_adaptive_price(self.entry_price),
                        helios::telemetry::format_adaptive_price(current_price),
                        pnl
                    );
                    self.close_position(current_price, ExitReason::StrategySignalClose, timestamp, bar_index, account_tx);
                }
                Ok(OrderExecutionOutcome::Executed)
            }
            Action::UpdateTradeSlTp { new_sl_price, new_tp_price, .. } => {
                if new_sl_price.is_some() || new_tp_price.is_some() || self.current_sl_price.is_some() || self.current_tp_price.is_some() {
                    // 🚨 SENSOR PROBE: Bắt vi phạm Monotonic Ratchet (Lùi SL hoặc xóa sổ SL)
                    // [E-V2-04] Dùng ngưỡng tương đối theo giá (price * 1e-8) thay cho 1e-4 để không mất phanh trên Memecoin
                    if let (Some(old_sl), Some(new_sl)) = (self.current_sl_price, new_sl_price) {
                        let eps = Self::price_eps(old_sl);
                        let is_loosened = match self.position_type {
                            PositionType::Long => new_sl < old_sl - eps,
                            PositionType::Short => new_sl > old_sl + eps,
                            PositionType::None => false,
                        };
                        if is_loosened {
                            error!(
                                "🚨 [FLAW CONFIRMED: MONOTONIC RATCHET VIOLATION] Symbol: {} | Side: {:?} | Old SL: {} -> New SL: {} \
                                | STOP LOSS RETRACTED / LOOSENED BY {}! PaperTrader blind-overwriting protection!",
                                self.symbol,
                                self.position_type,
                                helios::telemetry::format_adaptive_price(old_sl),
                                helios::telemetry::format_adaptive_price(new_sl),
                                helios::telemetry::format_adaptive_price((new_sl - old_sl).abs())
                            );
                        }
                    } else if self.position_type != PositionType::None && new_sl_price.is_none() {
                        if let Some(old_sl) = self.current_sl_price {
                            error!(
                                "🚨 [CRITICAL: NAKED POSITION DANGER] Symbol: {} | Side: {:?} | Current SL was {} but new_sl_price is NONE! Protection wiped out!",
                                self.symbol,
                                self.position_type,
                                helios::telemetry::format_adaptive_price(old_sl)
                            );
                        }
                    }

                    // 🛡️ MONOTONIC RATCHET GUARD: Chốt chặn an toàn 1 chiều
                    // 1. Chống lùi SL (Monotonic Ratchet): Long chỉ dời tăng lên, Short chỉ dời giảm xuống.
                    // 2. Chống xóa sổ SL (Naked Position): Nếu đang có vị thế và đã có SL, không bao giờ cho phép new_sl_price = None.
                    let safe_sl_price = match (self.position_type, self.current_sl_price, new_sl_price) {
                        (PositionType::Long, Some(old_sl), Some(new_sl)) => {
                            let eps = Self::price_eps(old_sl);
                            if new_sl < old_sl - eps {
                                warn!(
                                    "🛡️ [MONOTONIC RATCHET BLOCKED] Symbol: {} | Long SL retracted from {} to {}. Guarded & kept tighter SL: {}",
                                    self.symbol,
                                    helios::telemetry::format_adaptive_price(old_sl),
                                    helios::telemetry::format_adaptive_price(new_sl),
                                    helios::telemetry::format_adaptive_price(old_sl)
                                );
                                Some(old_sl)
                            } else {
                                Some(new_sl)
                            }
                        }
                        (PositionType::Short, Some(old_sl), Some(new_sl)) => {
                            let eps = Self::price_eps(old_sl);
                            if new_sl > old_sl + eps {
                                warn!(
                                    "🛡️ [MONOTONIC RATCHET BLOCKED] Symbol: {} | Short SL retracted from {} to {}. Guarded & kept tighter SL: {}",
                                    self.symbol,
                                    helios::telemetry::format_adaptive_price(old_sl),
                                    helios::telemetry::format_adaptive_price(new_sl),
                                    helios::telemetry::format_adaptive_price(old_sl)
                                );
                                Some(old_sl)
                            } else {
                                Some(new_sl)
                            }
                        }
                        (PositionType::Long | PositionType::Short, Some(old_sl), None) => {
                            warn!(
                                "🛡️ [NAKED POSITION GUARD BLOCKED] Symbol: {} | Attempted to wipe out SL {} with None! Guarded & kept existing SL.",
                                self.symbol,
                                helios::telemetry::format_adaptive_price(old_sl)
                            );
                            Some(old_sl)
                        }
                        _ => new_sl_price,
                    };

                    if let Some(new_sl) = safe_sl_price {
                        let should_log = self.current_sl_price.map_or(true, |old_sl| (new_sl - old_sl).abs() > Self::price_eps(old_sl));
                        if should_log {
                            let old_sl_str = self
                                .current_sl_price
                                .map(helios::telemetry::format_adaptive_price)
                                .unwrap_or_else(|| "None".to_string());
                            let (sl_dist_pct, locked_roe) = if self.entry_price > 0.0 {
                                match self.position_type {
                                    PositionType::Long => {
                                        let dist = (new_sl - self.entry_price) / self.entry_price * 100.0;
                                        (dist, dist * self.leverage)
                                    }
                                    PositionType::Short => {
                                        let dist = (self.entry_price - new_sl) / self.entry_price * 100.0;
                                        (dist, dist * self.leverage)
                                    }
                                    PositionType::None => (0.0, 0.0),
                                }
                            } else {
                                (0.0, 0.0)
                            };

                            let peak_roe = if self.entry_price > 0.0 {
                                match self.position_type {
                                    PositionType::Long if self.highest_price_seen.is_finite() && self.highest_price_seen > 0.0 => {
                                        (self.highest_price_seen - self.entry_price) / self.entry_price * 100.0 * self.leverage
                                    }
                                    PositionType::Short if self.lowest_price_seen.is_finite() && self.lowest_price_seen > 0.0 => {
                                        (self.entry_price - self.lowest_price_seen) / self.entry_price * 100.0 * self.leverage
                                    }
                                    _ => 0.0,
                                }
                            } else {
                                0.0
                            };

                            let roundtrip_fee_roe = self.commission_rate * 2.0 * 100.0 * self.leverage;
                            let tier_tag = if locked_roe >= roundtrip_fee_roe + 1.0 {
                                " [PROFIT LOCK]"
                            } else if locked_roe >= roundtrip_fee_roe * 0.8 {
                                " [NET BE]"
                            } else if locked_roe > 0.0 {
                                " [PROFIT PROTECT]"
                            } else {
                                " [RISK REDUCTION]"
                            };

                            info!(
                                "🛡️ [TRAILING SL UPDATE] Symbol: {} | SL Ratchet: {} -> {} ({:+.2}% from Entry) | Locked ROE: {:+.1}% | Peak ROE: {:+.1}%{}",
                                self.symbol,
                                old_sl_str,
                                helios::telemetry::format_adaptive_price(new_sl),
                                sl_dist_pct,
                                locked_roe,
                                peak_roe,
                                tier_tag
                            );
                        }
                    }
                    self.current_sl_price = safe_sl_price;
                    self.current_tp_price = new_tp_price;
                    self.broadcast_account_events(account_tx);
                }
                Ok(OrderExecutionOutcome::Executed)
            }
        }
    }

    /// [E-V2-04] Ngưỡng so sánh giá tương đối (price * 1e-8) chống mất phanh Ratchet trên Memecoin / Forex
    #[inline]
    pub fn price_eps(price: f64) -> f64 {
        (price.abs() * 1e-8).max(1e-12)
    }

    /// Kiểm tra xem Stop Loss hiện tại có phải là Trailing Stop Loss (đã dời có lợi / giảm rủi ro / có lãi) không
    pub fn check_is_tsl(&self, sl: f64) -> bool {
        match self.position_type {
            PositionType::Long => {
                if let Some(init_sl) = self.initial_sl_price {
                    sl > init_sl + Self::price_eps(init_sl) || sl > self.entry_price
                } else {
                    sl > self.entry_price
                }
            }
            PositionType::Short => {
                if let Some(init_sl) = self.initial_sl_price {
                    sl < init_sl - Self::price_eps(init_sl) || sl < self.entry_price
                } else {
                    sl < self.entry_price
                }
            }
            PositionType::None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_paper_trader_long() {
        let mut trader = PaperTrader::new("BTCUSDT".to_string(), 1000.0, 0.001);

        let outcome = trader
            .process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy: None, tag: None }, 100.0, 1600000000, 0, None)
            .unwrap();
        assert_eq!(outcome, OrderExecutionOutcome::Executed);
        assert_eq!(trader.position_type, PositionType::Long);
        assert_eq!(trader.entry_price, 100.0);
        // Dự trữ 1x phí mở lệnh (0.1%): usable_margin = 1000 / 1.001 => qty = 9.99000999
        assert!((trader.position_size - 9.99000999).abs() < 1e-8);
        assert!((trader.equity - (1000.0 - trader.position_size * 100.0 * 0.001)).abs() < 1e-8);

        let expected_upnl = trader.position_size * 10.0;
        assert!((trader.get_unrealized_pnl(110.0) - expected_upnl).abs() < 1e-8);
        assert!((trader.get_total_equity(110.0) - (trader.equity + expected_upnl)).abs() < 1e-8);

        let _ = trader
            .process_action(Action::CloseLongs { portion: 1.0 }, 110.0, 1600000300, 5, None)
            .unwrap();
        assert_eq!(trader.position_type, PositionType::None);
        // Net sau 2 chiều phí (0.1% mở + 0.1% đóng trên 9.99000999 @ 100 -> 110): ~1097.8022
        assert!((trader.equity - 1097.8021978).abs() < 1e-4);
        assert_eq!(trader.closed_trades[0].bars_held, 5);
    }

    #[test]
    fn test_paper_trader_trailing_sl() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1900.0), tp_price: None });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None }, 2000.0, 1600000000, 0, None);
        assert_eq!(trader.current_sl_price, Some(1900.0));

        // Nến 1: Giá lên 2100, Trailing SL dời lên 2050
        let _ = trader.process_action(Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: Some(2050.0), new_tp_price: None }, 2100.0, 1600000060, 1, None);
        assert_eq!(trader.current_sl_price, Some(2050.0));

        // Nến 2: Giá rớt về 2040 -> chạm Trailing SL 2050
        let candle = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000120,
            open: 2060.0,
            high: 2070.0,
            low: 2040.0, // Chạm SL
            close: 2045.0,
            volume: 10.0,
            extras: Default::default(),
        };

        let sl_hit = trader.on_candle(&candle, 2, None);
        assert!(sl_hit);
        assert_eq!(trader.position_type, PositionType::None);
        assert_eq!(trader.equity, 1025.0); // (2050 - 2000) * 0.5 coin = +25$
        assert_eq!(trader.closed_trades.len(), 1);
        assert_eq!(trader.closed_trades[0].exit_reason, ExitReason::TrailingStopLoss);
        assert_eq!(trader.closed_trades[0].bars_held, 2);
    }

    #[test]
    fn test_paper_trader_block_naked_position_cancel() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1950.0), tp_price: None });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None }, 2000.0, 1600000000, 0, None);
        assert_eq!(trader.current_sl_price, Some(1950.0));

        // Cố tình hủy SL bằng cách truyền None -> Bị Naked Position Guard chặn đứng, bảo tồn SL 1950.0
        let _ = trader.process_action(Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: None, new_tp_price: None }, 2000.0, 1600000120, 2, None);
        assert_eq!(trader.current_sl_price, Some(1950.0), "Naked Position Guard phải giữ nguyên SL không cho phép xóa sổ để tránh rủi ro Naked Position!");

        let candle = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000180,
            open: 1990.0,
            high: 2010.0,
            low: 1940.0, // Thủng mức SL 1950.0
            close: 1960.0,
            volume: 10.0,
            extras: Default::default(),
        };

        // Do SL được bảo tồn ở 1950.0 nên vị thế vẫn được bảo vệ và cắt lỗ thành công
        let sl_hit = trader.on_candle(&candle, 3, None);
        assert!(sl_hit);
        assert_eq!(trader.position_type, PositionType::None);
    }

    #[test]
    fn test_paper_trader_take_profit() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1900.0), tp_price: Some(2100.0) });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None }, 2000.0, 1600000000, 0, None);
        assert_eq!(trader.current_sl_price, Some(1900.0));
        assert_eq!(trader.current_tp_price, Some(2100.0));

        let candle = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000240,
            open: 2050.0,
            high: 2120.0, // Chạm TP 2100
            low: 2040.0,
            close: 2110.0,
            volume: 10.0,
            extras: Default::default(),
        };

        let tp_hit = trader.on_candle(&candle, 4, None);
        assert!(tp_hit);
        assert_eq!(trader.position_type, PositionType::None);
        assert_eq!(trader.equity, 1050.0); // (2100 - 2000) * 0.5 coin = +50$
        assert_eq!(trader.closed_trades[0].bars_held, 4);
    }

    #[test]
    fn test_exit_reason_hard_sl() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1900.0), tp_price: None });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None }, 2000.0, 1600000000, 0, None);

        // SL chưa từng được dời (vẫn là 1900.0) -> chạm 1890.0
        let candle = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000060,
            open: 1950.0,
            high: 1960.0,
            low: 1890.0,
            close: 1910.0,
            volume: 10.0,
            extras: Default::default(),
        };
        let hit = trader.on_candle(&candle, 1, None);
        assert!(hit);
        assert_eq!(trader.closed_trades[0].exit_reason, ExitReason::HardStopLoss);
    }

    #[test]
    fn test_exit_reason_tsl_reduced_risk() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1900.0), tp_price: None });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None }, 2000.0, 1600000000, 0, None);

        // Dời SL lên 1950.0 để giảm rủi ro (vẫn dưới entry 2000.0)
        let _ = trader.process_action(Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: Some(1950.0), new_tp_price: None }, 2020.0, 1600000060, 1, None);

        // Giá quay đầu dính SL tại 1950.0
        let candle = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000120,
            open: 1970.0,
            high: 1980.0,
            low: 1940.0,
            close: 1945.0,
            volume: 10.0,
            extras: Default::default(),
        };
        let hit = trader.on_candle(&candle, 2, None);
        assert!(hit);
        assert_eq!(trader.closed_trades[0].exit_reason, ExitReason::TrailingStopLoss);
    }

    #[test]
    fn test_monotonic_ratchet_guard() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        // Long 1 ETH tại 2000, SL ban đầu 1900
        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1900.0), tp_price: None });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None }, 2000.0, 1600000000, 0, None);
        assert_eq!(trader.current_sl_price, Some(1900.0));

        // 1. Siết SL lên 1950 -> Hợp lệ, SL được nâng lên 1950
        let _ = trader.process_action(Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: Some(1950.0), new_tp_price: None }, 2020.0, 1600000060, 1, None);
        assert_eq!(trader.current_sl_price, Some(1950.0));

        // 2. Cố tình lùi/nới lỏng SL về 1920 -> BỊ MONOTONIC RATCHET CHẶN ĐỨNG! SL vẫn giữ 1950
        let _ = trader.process_action(Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: Some(1920.0), new_tp_price: None }, 2010.0, 1600000120, 2, None);
        assert_eq!(trader.current_sl_price, Some(1950.0), "Monotonic Ratchet Guard phải giữ mức SL chặt hơn (1950.0)!");

        // 3. Cố tình xóa sổ SL với None -> BỊ NAKED POSITION GUARD CHẶN ĐỨNG! SL vẫn giữ 1950
        let _ = trader.process_action(Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: None, new_tp_price: None }, 2010.0, 1600000180, 3, None);
        assert_eq!(trader.current_sl_price, Some(1950.0), "Naked Position Guard phải giữ nguyên SL không cho xóa sổ!");

        // 4. Siết tiếp SL lên 1980 -> Hợp lệ, SL lên 1980
        let _ = trader.process_action(Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: Some(1980.0), new_tp_price: None }, 2030.0, 1600000240, 4, None);
        assert_eq!(trader.current_sl_price, Some(1980.0));
    }

    #[test]
    fn test_pessimistic_dual_hit_sl_priority() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        // Long tại 2000, SL = 1950, TP = 2050
        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1950.0), tp_price: Some(2050.0) });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None }, 2000.0, 1600000000, 0, None);

        // Nến biến động cực mạnh quét cả TP (2060 > 2050) và SL (1940 < 1950).
        // Giá Open = 2045 (rất gần TP 2050, cách chỉ 5 điểm, trong khi cách SL 95 điểm).
        let candle = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000060,
            open: 2045.0,
            high: 2060.0,
            low: 1940.0,
            close: 1960.0,
            volume: 100.0,
            extras: Default::default(),
        };

        // Theo mô hình bảo thủ Pessimistic Matching (1:1 với ferro_trade::Broker):
        // Bắt buộc phải ưu tiên khớp Stop Loss trước!
        let hit = trader.on_candle(&candle, 1, None);
        assert!(hit);
        assert_eq!(trader.position_type, PositionType::None);
        assert_eq!(trader.closed_trades[0].exit_reason, ExitReason::HardStopLoss);
        assert_eq!(trader.closed_trades[0].exit_price, 1950.0);
    }

    #[test]
    fn test_mfe_mae_and_delta_logging() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);
        trader.leverage = 1.0;

        // Mở Long tại 2000, SL 1900, TP 2200
        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(1900.0), tp_price: Some(2200.0) });
        let _ = trader.process_action(Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: Some("TREND_PB".to_string()) }, 2000.0, 1600000000, 0, None);

        // Nến 1: Giá tăng lên High 2100, Low 1980 (MFE = +5%, MAE = -1%)
        let candle1 = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000060,
            open: 2000.0,
            high: 2100.0,
            low: 1980.0,
            close: 2050.0,
            volume: 10.0,
            extras: Default::default(),
        };
        trader.on_candle(&candle1, 1, None);

        // Nến 2: Giá tiếp tục chạm TP 2200
        let candle2 = crate::models::models::Candle {
            symbol: "ETHUSDT".to_string(),
            timestamp: 1600000120,
            open: 2050.0,
            high: 2210.0,
            low: 2040.0,
            close: 2205.0,
            volume: 10.0,
            extras: Default::default(),
        };
        let hit = trader.on_candle(&candle2, 2, None);
        assert!(hit);
        assert_eq!(trader.closed_trades.len(), 1);

        let trade = &trader.closed_trades[0];
        assert_eq!(trade.exit_reason, ExitReason::TakeProfit);
        // MFE phải >= 10% ((2210 - 2000) / 2000 = 10.5%)
        assert!(trade.mfe_pct >= 10.0, "MFE phải >= 10%: {}", trade.mfe_pct);
        // MAE phải là ((1980 - 2000) / 2000 = -1.0%)
        assert!((trade.mae_pct - (-1.0)).abs() < 1e-3, "MAE phải là -1%: {}", trade.mae_pct);

        // Kiểm tra Delta logging: Lần 1 in ra 1 trade, lần 2 không in lại
        assert_eq!(trader.last_logged_trade_idx.load(Ordering::SeqCst), 0);
        trader.log_all_trades(2200.0);
        assert_eq!(trader.last_logged_trade_idx.load(Ordering::SeqCst), 1);
        trader.log_all_trades(2200.0);
        assert_eq!(trader.last_logged_trade_idx.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn test_take_last_closed_trade_drain_semantics() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("BTCUSDT".to_string(), 1000.0, 0.0);

        // Ban đầu chưa có trade đóng nào
        assert!(trader.take_last_closed_trade().is_none());

        // Mở Long tại 50000, SL 49000
        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(49000.0), tp_price: None });
        let _ = trader.process_action(
            Action::Buy { size: 0.1, limit: None, stop: None, policy, tag: Some("TEST".to_string()) },
            50000.0,
            1600000000,
            10,
            None
        );

        // Đóng vị thế tại 51000
        trader.close_position(51000.0, ExitReason::StrategySignalClose, 1600000060, 11, None);

        // Lần gọi 1: Rút được trade record
        let trade_opt = trader.take_last_closed_trade();
        assert!(trade_opt.is_some(), "Phải lấy được trade vừa đóng");
        let trade = trade_opt.unwrap();
        assert_eq!(trade.pos_type, PositionType::Long);
        assert_eq!(trade.entry_price, 50000.0);
        assert_eq!(trade.exit_price, 51000.0);
        assert!(trade.net_pnl > 0.0, "Trade lãi ròng");

        // Lần gọi 2: Đã bị drain (tiêu thụ) nên trả về None
        assert!(trader.take_last_closed_trade().is_none(), "Lần gọi thứ 2 phải trả về None để chống bẫy kích hoạt 2 lần");
    }

    #[test]
    fn test_memecoin_monotonic_ratchet_guard_relative_eps() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("PEPEUSDT".to_string(), 1000.0, 0.0);

        // Memecoin giá $0.00001000, SL ban đầu $0.00000950
        let policy = Some(RiskPolicy::FixedPrice { sl_price: Some(0.00000950), tp_price: None });
        let _ = trader.process_action(
            Action::Buy { size: 1.0, limit: None, stop: None, policy, tag: None },
            0.00001000,
            1600000000,
            0,
            None,
        );

        // Siết SL lên $0.00000980 -> Hợp lệ
        let _ = trader.process_action(
            Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: Some(0.00000980), new_tp_price: None },
            0.00001050,
            1600000060,
            1,
            None,
        );
        assert_eq!(trader.current_sl_price, Some(0.00000980));

        // Cố tình lùi SL về $0.00000960 (chênh 2e-7 << 1e-4 cũ) -> PHẢI bị Monotonic Ratchet chặn đứng!
        let _ = trader.process_action(
            Action::UpdateTradeSlTp { trade_id: 0, new_sl_price: Some(0.00000960), new_tp_price: None },
            0.00001020,
            1600000120,
            2,
            None,
        );
        assert_eq!(
            trader.current_sl_price,
            Some(0.00000980),
            "Ngưỡng tương đối phải chặn đứng hành vi lùi SL trên Memecoin mệnh giá $0.00001!"
        );
        assert!(trader.check_is_tsl(0.00000980), "check_is_tsl phải nhận diện đúng TSL trên Memecoin!");
    }

    #[test]
    fn test_action_close_position_records_strategy_signal_close_for_profit_and_loss() {
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 1000.0, 0.0);

        // 1. Trường hợp pnl > 0.0: PHẢI ghi nhận StrategySignalClose (không đoán mò TrailingTakeProfit)
        let _ = trader.process_action(
            Action::Buy { size: 1.0, limit: None, stop: None, policy: None, tag: Some("TREND_PB".to_string()) },
            2000.0,
            1600000000,
            0,
            None,
        );
        let _ = trader.process_action(
            Action::ClosePosition { portion: 1.0 },
            2100.0,
            1600000300,
            5,
            None,
        );
        assert_eq!(trader.closed_trades.len(), 1);
        assert!(trader.closed_trades[0].net_pnl > 0.0);
        assert_eq!(trader.closed_trades[0].exit_reason, ExitReason::StrategySignalClose);
        assert_ne!(trader.closed_trades[0].exit_reason, ExitReason::TrailingTakeProfit);

        // 2. Trường hợp pnl <= 0.0: PHẢI ghi nhận StrategySignalClose (không đoán mò StagnantDecay)
        let _ = trader.process_action(
            Action::Sell { size: 1.0, limit: None, stop: None, policy: None, tag: Some("RANGE_OSC".to_string()) },
            2100.0,
            1600000600,
            10,
            None,
        );
        let _ = trader.process_action(
            Action::ClosePosition { portion: 1.0 },
            2150.0,
            1600000900,
            15,
            None,
        );
        assert_eq!(trader.closed_trades.len(), 2);
        assert!(trader.closed_trades[1].net_pnl <= 0.0);
        assert_eq!(trader.closed_trades[1].exit_reason, ExitReason::StrategySignalClose);
        assert_ne!(trader.closed_trades[1].exit_reason, ExitReason::StagnantDecay);
    }

    #[test]
    fn test_sub_cent_memecoin_adaptive_price_formatting_no_zero_truncation() {
        // Xác minh format_adaptive_price bảo toàn độ chính xác cho Memecoin sub-cent < 0.01 (không bị 0.00)
        let pepe_entry = 0.00001045;
        let pepe_exit = 0.00001120;
        let nano_price = 1.23e-9;

        let entry_fmt = helios::telemetry::format_adaptive_price(pepe_entry);
        let exit_fmt = helios::telemetry::format_adaptive_price(pepe_exit);
        let nano_fmt = helios::telemetry::format_adaptive_price(nano_price);

        assert_eq!(entry_fmt, "0.00001045");
        assert_eq!(exit_fmt, "0.00001120");
        assert_eq!(nano_fmt, "1.230e-9");
        assert_ne!(entry_fmt, "0.00");
        assert_ne!(exit_fmt, "0.00");

        // Chạy đầy đủ luồng PaperTrader trên giá Memecoin sub-cent để đảm bảo các hàm log không panic/mất dữ liệu
        let mut trader = PaperTrader::new("1000PEPEUSDT".to_string(), 1000.0, 0.0);
        let _ = trader.process_action(
            Action::Buy { size: 1.0, limit: None, stop: None, policy: None, tag: Some("MOM_IGN".to_string()) },
            pepe_entry,
            1600000000,
            0,
            None,
        );
        trader.log_cumulative_report(pepe_exit, "1m");
        trader.log_all_trades(pepe_exit);
        let _ = trader.process_action(Action::ClosePosition { portion: 1.0 }, pepe_exit, 1600000060, 1, None);
        trader.log_all_trades(pepe_exit);
        trader.log_final_summary(pepe_exit);

        assert_eq!(trader.closed_trades.len(), 1);
        assert_eq!(trader.closed_trades[0].exit_reason, ExitReason::StrategySignalClose);
        assert_eq!(
            helios::telemetry::format_adaptive_price(trader.closed_trades[0].entry_price),
            "0.00001045"
        );
        assert_eq!(
            helios::telemetry::format_adaptive_price(trader.closed_trades[0].exit_price),
            "0.00001120"
        );
    }

    #[test]
    fn test_paper_close_to_flat_reversal_waits_next_bar() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut trader = PaperTrader::new("BTCUSDT".to_string(), 1000.0, 0.0004);
        let long_policy = Some(RiskPolicy::FixedPrice {
            sl_price: Some(95.0),
            tp_price: None,
        });
        let open_res = trader
            .process_action(
                Action::Buy {
                    size: 1.0,
                    limit: None,
                    stop: None,
                    policy: long_policy,
                    tag: Some("TREND_PB".to_string()),
                },
                100.0,
                1_600_000_000,
                1,
                None,
            )
            .unwrap();
        assert_eq!(open_res, OrderExecutionOutcome::Executed);
        assert_eq!(trader.position_type, PositionType::Long);

        // Nhận tín hiệu Sell ngược chiều -> CHỈ đóng Long về Flat (không mở Short cùng nến)
        let short_policy = Some(RiskPolicy::FixedPrice {
            sl_price: Some(110.0),
            tp_price: None,
        });
        let rev_res = trader
            .process_action(
                Action::Sell {
                    size: 1.0,
                    limit: None,
                    stop: None,
                    policy: short_policy,
                    tag: Some("REVERSAL".to_string()),
                },
                105.0,
                1_600_000_060,
                2,
                None,
            )
            .unwrap();
        assert_eq!(rev_res, OrderExecutionOutcome::Executed);
        assert_eq!(trader.position_type, PositionType::None);
        assert_eq!(trader.closed_trades.len(), 1);
        assert_eq!(trader.closed_trades[0].exit_reason, ExitReason::StrategySignalClose);
    }

    #[test]
    fn test_paper_vetoed_when_sl_collides_with_exec_price() {
        use ferro_trade::broker::policies::RiskPolicy;
        let mut coarse_spec = AssetSpec::for_unit_test("COARSE");
        coarse_spec.tick_size = 1.0;
        coarse_spec.step_size = 0.001;
        coarse_spec.min_qty = 0.001;

        let mut trader = PaperTrader::new_with_spec("COARSE".to_string(), 100.0, 0.0004, coarse_spec);
        let policy = Some(RiskPolicy::FixedPrice {
            sl_price: Some(100.1),
            tp_price: None,
        });
        let outcome = trader
            .process_action(
                Action::Buy {
                    size: 1.0,
                    limit: None,
                    stop: None,
                    policy,
                    tag: Some("TIGHT_SL".to_string()),
                },
                100.2,
                1_600_000_000,
                1,
                None,
            )
            .unwrap();
        assert!(matches!(outcome, OrderExecutionOutcome::Vetoed { .. }));
        assert_eq!(trader.position_type, PositionType::None);
        assert_eq!(trader.equity, 100.0);
    }

    #[test]
    fn test_paper_trader_records_sl_trajectory_long_and_flat() {
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 100.0, 0.0004);
        trader.record_sl_snapshot(1_000_000);
        trader.open_position(
            PositionType::Long,
            2000.0,
            Some(0.10),
            Some(1960.0),
            None,
            Some("MOMENTUM_IGN".to_string()),
            1_060_000,
            1,
            None,
        );
        trader.record_sl_snapshot(1_060_000);
        trader.close_position(2040.0, ExitReason::TrailingStopLoss, 1_120_000, 2, None);
        trader.record_sl_snapshot(1_120_000);

        assert_eq!(trader.sl_trajectory.len(), 3);
        assert_eq!(trader.sl_trajectory[0].pos_type, PositionType::None);
        assert_eq!(trader.sl_trajectory[0].sl_price, None);
        assert_eq!(trader.sl_trajectory[1].pos_type, PositionType::Long);
        assert_eq!(trader.sl_trajectory[1].sl_price, Some(1960.0));
        assert_eq!(trader.sl_trajectory[2].pos_type, PositionType::None);
        assert_eq!(trader.sl_trajectory[2].sl_price, None);
    }

    #[test]
    fn test_format_closed_trades_breakdown_separates_side_and_tsl_win_loss() {
        let mk = |id: usize, pos_type: PositionType, exit_reason: ExitReason, net_pnl: f64| PaperTradeRecord {
            id,
            pos_type,
            entry_price: 2000.0,
            exit_price: 2010.0,
            entry_timestamp: 1_000_000,
            exit_timestamp: 1_060_000,
            bars_held: 1,
            exit_reason,
            opening_playbook_tag: Some("MOMENTUM_IGN".to_string()),
            net_pnl,
            pnl_pct: net_pnl,
            equity_after: 60.0 + net_pnl,
            mfe_pct: 20.0,
            mae_pct: -5.0,
        };
        let trades = vec![
            mk(1, PositionType::Long, ExitReason::HardStopLoss, -0.80),
            mk(2, PositionType::Short, ExitReason::TrailingStopLoss, 1.50),
            mk(3, PositionType::Short, ExitReason::TrailingStopLoss, -0.20),
        ];
        let lines = PaperTrader::format_closed_trades_breakdown(&trades);
        assert!(lines[0].contains("LONG: 1 trades (0W, 0.0% WR, -0.80 USD)"));
        assert!(lines[0].contains("SHORT: 2 trades (1W, 50.0% WR, +1.30 USD)"));
        assert!(lines[1].contains("HARD_SL: 1 (-0.80$) | TSL_WIN: 1 (+1.50$) | TSL_LOSS: 1 (-0.20$) | OTHER: 0 (+0.00$)"));
    }

    #[test]
    fn test_compute_bars_held_across_fast_chunk_reset() {
        let mut trader = PaperTrader::new("ETHUSDT".to_string(), 60.0, 0.0004);
        trader.entry_timestamp = 1_765_000_000_000;
        trader.entry_bar_index = 700;

        // Đóng lệnh ở chunk sau khi bar_index reset về 37, thời gian trôi 2,198 phút (131_880_000 ms)
        let exit_ts = trader.entry_timestamp + 2_198 * 60_000;
        assert_eq!(trader.compute_bars_held(exit_ts, 37), 2198);

        // Nếu mở ở bar 10 và đóng ở bar 737 (cách 727 bars) nhưng exit_bar nhỏ hơn không thể tạo bar_diff đúng:
        // vẫn phải ra đúng 2,198 theo duration! Và nếu timestamp bằng nhau (mock unit test không dùng ts), fallback bar_diff.
        assert_eq!(trader.compute_bars_held(trader.entry_timestamp, 705), 5);
    }

    #[test]
    fn test_paper_trader_forex_eurusd_contract_size_pnl_commission_roe() {
        use crate::models::asset_key::{AssetKey, ConnectorType, MarketType};
        use crate::models::asset_spec::TradingStatus;

        let spec = AssetSpec {
            asset_key: AssetKey::new("demo", ConnectorType::CTraderOpenApi, MarketType::ForexCfd, "demo_fx", "EURUSD"),
            status: TradingStatus::Trading,
            tick_size: 0.00001,
            step_size: 0.01,
            min_qty: 0.01,
            max_qty: 100.0,
            min_notional: 0.0,
            contract_size: 100_000.0,
            quote_to_account_rate: 1.0,
            price_precision: 5,
            qty_precision: 2,
            is_exchange_synced: true,
            ..Default::default()
        };
        let mut trader = PaperTrader::new_with_spec("EURUSD".to_string(), 5000.0, 0.000035, spec);
        trader.leverage = 20.0;

        // Budget margin 10% ($500) @ 20x -> ~10,000 USD notional -> 0.09 lot @ 1.10000 (= $9,900)
        let outcome = trader
            .process_action(
                Action::Buy { size: 0.1, limit: None, stop: None, policy: None, tag: None },
                1.10000,
                1_765_000_000_000,
                0,
                None,
            )
            .unwrap();
        assert_eq!(outcome, OrderExecutionOutcome::Executed);
        assert!((trader.position_size - 0.09).abs() < 1e-8);

        let entry_comm = 0.09 * 1.10000 * 100_000.0 * 0.000035;
        assert!((trader.entry_commission - entry_comm).abs() < 1e-8);
        assert!((trader.position_margin_used() - (9900.0 / 20.0)).abs() < 1e-8);

        // +50 pips (+0.00500): uPnL phải là 0.005 * 0.09 * 100_000 = +45.00 USD (không phải 0.00045 USD)
        let upnl = trader.get_unrealized_pnl(1.10500);
        assert!((upnl - 45.0).abs() < 1e-6, "Expected +45.0 USD, got {}", upnl);

        let _ = trader
            .process_action(Action::CloseLongs { portion: 1.0 }, 1.10500, 1_765_000_300_000, 5, None)
            .unwrap();
        assert_eq!(trader.position_type, PositionType::None);

        let exit_comm = 0.09 * 1.10500 * 100_000.0 * 0.000035;
        let expected_net = 45.0 - entry_comm - exit_comm;
        let expected_roe = (expected_net / (9900.0 / 20.0)) * 100.0;
        let rec = &trader.closed_trades[0];
        assert!((rec.net_pnl - expected_net).abs() < 1e-6);
        assert!((rec.pnl_pct - expected_roe).abs() < 1e-6);
        assert!((trader.equity - (5000.0 + expected_net)).abs() < 1e-6);
    }

    #[test]
    fn test_paper_trader_forex_gbpjpy_cross_quote_conversion() {
        use crate::models::asset_key::{AssetKey, ConnectorType, MarketType};
        use crate::models::asset_spec::TradingStatus;

        let jpy_to_usd = 1.0 / 150.0;
        let spec = AssetSpec {
            asset_key: AssetKey::new("demo", ConnectorType::CTraderOpenApi, MarketType::ForexCfd, "demo_fx", "GBPJPY"),
            status: TradingStatus::Trading,
            tick_size: 0.001,
            step_size: 0.01,
            min_qty: 0.01,
            max_qty: 100.0,
            min_notional: 0.0,
            contract_size: 100_000.0,
            quote_to_account_rate: jpy_to_usd,
            price_precision: 3,
            qty_precision: 2,
            is_exchange_synced: true,
            ..Default::default()
        };
        let mut trader = PaperTrader::new_with_spec("GBPJPY".to_string(), 5000.0, 0.0004, spec);
        trader.leverage = 20.0;

        // 1 lot @ 195.0 JPY = 195 * 100_000 / 150 = $130,000 -> ~$10,000 budget => 0.07 lot ($9,100)
        let outcome = trader
            .process_action(
                Action::Sell { size: 0.1, limit: None, stop: None, policy: None, tag: None },
                195.000,
                1_765_000_000_000,
                0,
                None,
            )
            .unwrap();
        assert_eq!(outcome, OrderExecutionOutcome::Executed);
        assert!((trader.position_size - 0.07).abs() < 1e-8);

        let entry_notional = 0.07 * 195.000 * 100_000.0 * jpy_to_usd; // $9,100
        let entry_comm = entry_notional * 0.0004; // $3.64
        assert!((trader.entry_commission - entry_comm).abs() < 1e-6);

        // Short giảm 1.000 JPY (195 -> 194): PnL = 1.0 * 0.07 * 100_000 / 150 = +46.666667 USD
        let upnl = trader.get_unrealized_pnl(194.000);
        let expected_gross = 1.0 * 0.07 * 100_000.0 * jpy_to_usd;
        assert!((upnl - expected_gross).abs() < 1e-6, "Expected +46.6667 USD, got {}", upnl);

        let _ = trader
            .process_action(Action::CloseShorts { portion: 1.0 }, 194.000, 1_765_000_300_000, 5, None)
            .unwrap();

        let exit_comm = (0.07 * 194.000 * 100_000.0 * jpy_to_usd) * 0.0004;
        let expected_net = expected_gross - entry_comm - exit_comm;
        let expected_roe = (expected_net / (entry_notional / 20.0)) * 100.0;
        let rec = &trader.closed_trades[0];
        assert!((rec.net_pnl - expected_net).abs() < 1e-6);
        assert!((rec.pnl_pct - expected_roe).abs() < 1e-6);
        assert!((trader.equity - (5000.0 + expected_net)).abs() < 1e-6);
    }
}


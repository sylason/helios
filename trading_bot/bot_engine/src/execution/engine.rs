use async_trait::async_trait;
use crate::error::BotError;
use crate::models::models::Candle;
use crate::models::asset_spec::AssetSpec;
use crate::controller::asset_actor::LivePositionState;
use ferro_trade::broker::actions::Action;
use crate::models::account_state::AccountEvent;

/// Kết quả thực thi có cấu trúc: phân biệt rõ lệnh đã thực thi với lệnh bị từ chối do quy chuẩn sàn / rủi ro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrderExecutionOutcome {
    Executed,
    Vetoed { reason: String },
}

/// Bản hợp đồng chung cho tất cả các Động cơ Thực thi lệnh (ExecutionEngine)
/// Cho phép đa hình hóa giữa Paper Trading (Local Simulation) và Live Trading (Binance REST/WS).
#[async_trait]
pub trait ExecutionEngine: Send + Sync {
    /// Thực thi một hành động giao dịch từ Strategy (Mua, Bán, Cập nhật SL/TP)
    async fn execute_action(&mut self, action: &Action, current_price: f64) -> Result<OrderExecutionOutcome, BotError>;

    /// Thực thi một hành động giao dịch với ngữ cảnh nến (timestamp, bar_index)
    async fn execute_action_ctx(
        &mut self, 
        action: &Action, 
        current_price: f64, 
        _timestamp: i64, 
        _bar_idx: usize
    ) -> Result<OrderExecutionOutcome, BotError> {
        self.execute_action(action, current_price).await
    }

    /// Quét nến mới (quét Trailing SL/TP local cho Paper, hoặc no-op cho Live)
    async fn on_candle(&mut self, candle: &Candle) -> Result<(), BotError>;

    /// Quét nến mới với chỉ số nến trong bộ đệm
    async fn on_candle_ctx(
        &mut self, 
        candle: &Candle, 
        _bar_idx: usize
    ) -> Result<(), BotError> {
        self.on_candle(candle).await
    }

    /// Lấy số dư vốn thực tế hiện tại (Equity)
    fn get_equity(&self) -> f64;

    /// Lấy ảnh chụp trạng thái vị thế hiện tại (Position Snapshot)
    fn get_position(&self) -> Option<LivePositionState>;

    /// Hook nhận sự kiện tài khoản từ EventBus (dành cho Live/Testnet engine cập nhật từ WS)
    async fn on_account_event(&mut self, event: &AccountEvent);

    /// Gán chỉ số nến mở vị thế chính xác (live_entry_bar) trong bộ đệm
    fn set_live_entry_bar(&mut self, _bar_idx: usize) {}

    /// Báo cáo tích lũy kết quả Paper Trading (No-op cho Live)
    fn log_paper_report(&self, _current_price: f64, _time_label: &str) {}

    /// Báo cáo chi tiết tất cả các lệnh đã đóng Paper Trading (No-op cho Live)
    fn log_all_trades_report(&self, _current_price: f64) {}

    /// Báo cáo tổng kết toàn diện 100% lịch sử Paper Trading (No-op cho Live)
    fn log_final_summary(&self, _current_price: f64) {}

    /// Rút thông tin lệnh vừa đóng gần nhất (nếu có) để phục vụ Cầu Dao và hạch toán PnL
    fn take_last_closed_trade(&mut self) -> Option<crate::execution::paper_trader::PaperTradeRecord> {
        None
    }

    /// Lấy toàn bộ danh sách các lệnh đã đóng (dành cho Paper Trading / Visual Report)
    fn get_closed_trades(&self) -> Vec<crate::execution::paper_trader::PaperTradeRecord> {
        Vec::new()
    }

    /// Ghi nhận ảnh chụp mức Trailing SL tại nến `timestamp` phục vụ vẽ đường SuperTrend
    fn record_sl_snapshot(&mut self, _timestamp: i64) {}

    /// Lấy toàn bộ quỹ đạo Trailing SL theo từng nến đã ghi nhận
    fn get_sl_trajectory(&self) -> Vec<crate::execution::paper_trader::SlTrajectoryPoint> {
        Vec::new()
    }

    /// Lấy `AssetSpec` hiện tại của Engine
    fn get_asset_spec(&self) -> Option<AssetSpec> {
        None
    }

    /// Cập nhật `AssetSpec` động cho Engine (ví dụ nạp MMR brackets từ sàn)
    fn update_asset_spec(&mut self, _spec: AssetSpec) {}

    /// 🛡️ [TODO-AUDIT-NEW-32]: Lấy mức vốn được cấp phát (Allocated Capital) của Engine
    fn get_allocated_capital(&self) -> f64 {
        0.0
    }
}

/// Thành phần cốt lõi dùng chung (ExecutionCore) cho các Engine
/// Đóng gói các logic làm tròn giá, khối lượng và kiểm tra ràng buộc sàn giao dịch.
#[derive(Debug, Clone)]
pub struct ExecutionCore {
    pub symbol: String,
    pub asset_spec: AssetSpec,
    pub allocated_capital: f64,
    pub leverage: f64,
}

impl ExecutionCore {
    pub fn new(
        symbol: String,
        asset_spec: AssetSpec,
        allocated_capital: f64,
        leverage: f64,
    ) -> Self {
        Self {
            symbol,
            asset_spec,
            allocated_capital,
            leverage,
        }
    }

    /// Làm tròn giá và khối lượng theo quy định `AssetSpec` của Sàn
    pub fn validate_and_format(&self, price: f64, qty: f64, is_market_order: bool) -> Result<(f64, f64), BotError> {
        self.asset_spec
            .validate_order(price, qty, is_market_order)
            .map_err(BotError::AssetSpecError)
    }
}

/// Nhà máy Khởi tạo Động cơ Thực thi (ExecutionEngineFactory)
pub struct ExecutionEngineFactory;

impl ExecutionEngineFactory {
    /// Tạo Động cơ Giả lập (Paper Execution Engine)
    pub fn create_paper(
        symbol: &str,
        allocated_capital: f64,
        leverage: f64,
        commission_rate: f64,
        asset_spec: AssetSpec,
        account_tx: Option<tokio::sync::broadcast::Sender<AccountEvent>>,
    ) -> Box<dyn ExecutionEngine> {
        let core = ExecutionCore::new(symbol.to_string(), asset_spec, allocated_capital, leverage);
        Box::new(crate::execution::paper_engine::PaperExecutionEngine::new(
            core,
            allocated_capital,
            commission_rate,
            account_tx,
        ))
    }

    /// Tạo Động cơ Sàn thật (Binance Live / Testnet Execution Engine)
    pub fn create_live(
        symbol: &str,
        allocated_capital: f64,
        leverage: f64,
        asset_spec: AssetSpec,
        executor: std::sync::Arc<crate::execution::order_executor::OrderExecutor>,
        account_tx: tokio::sync::broadcast::Sender<AccountEvent>,
    ) -> Box<dyn ExecutionEngine> {
        let core = ExecutionCore::new(symbol.to_string(), asset_spec, allocated_capital, leverage);
        Box::new(crate::execution::live_engine::BinanceLiveExecutionEngine::new(
            core,
            executor,
            account_tx,
        ))
    }
}


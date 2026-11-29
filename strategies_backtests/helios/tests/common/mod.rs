// strategies_backtests/helios/tests/common/mod.rs
#![allow(dead_code)]

pub mod fixture;

use std::collections::HashMap;
use std::sync::Arc;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::actions::Action;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::trade::Trade;
use ferro_trade::strategy::TickContext;
use smallvec::SmallVec;

/// Harness giả lập TickContext an toàn bộ nhớ và zero-boilerplate cho toàn bộ Integration Tests
pub struct MockContext {
    pub data_view: DataView,
    pub indicator_manager: IndicatorManager,
    pub actions: SmallVec<[Action; 4]>,
    pub trades: Vec<Trade>,
    pub position: Position,
    pub equity: f64,
}

impl MockContext {
    /// Khởi tạo môi trường test từ 4 chuỗi giá OHLC cơ bản
    pub fn new(opens: Vec<f64>, highs: Vec<f64>, lows: Vec<f64>, closes: Vec<f64>) -> Self {
        let len = closes.len();
        let cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };

        Self {
            data_view: DataView::new(cache),
            indicator_manager: IndicatorManager::new(),
            actions: SmallVec::new(),
            trades: Vec::new(),
            position: Position::default(),
            equity: 10_000.0,
        }
    }

    /// Khởi tạo nhanh với giá phẳng (Flat price) theo độ dài chỉ định
    pub fn new_flat(len: usize, price: f64) -> Self {
        Self::new(
            vec![price; len],
            vec![price; len],
            vec![price; len],
            vec![price; len],
        )
    }

    /// Trích xuất `TickContext` tại nến thứ `i`
    pub fn as_tick(&mut self, i: usize) -> TickContext<'_> {
        TickContext {
            i,
            equity: self.equity,
            data_view: &self.data_view,
            indicator_manager: &self.indicator_manager,
            actions: &mut self.actions,
            trades: &self.trades,
            position: self.position.clone(),
            last_closed_trade: None,
        }
    }
}

/// Helper thiết lập mock nến truyền thống (tương thích 100% với các test cũ)
pub fn setup_mock_tick(
    opens: Vec<f64>,
    highs: Vec<f64>,
    lows: Vec<f64>,
    closes: Vec<f64>,
    _i: usize,
) -> (DataView, IndicatorManager, SmallVec<[Action; 4]>, Vec<Trade>) {
    let len = closes.len();
    let cache = RawDataCache {
        datetime: Arc::new(vec![0i64; len]),
        open: Arc::new(opens),
        high: Arc::new(highs),
        low: Arc::new(lows),
        close: Arc::new(closes),
        volume: Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
    };
    (DataView::new(cache), IndicatorManager::new(), SmallVec::new(), Vec::new())
}

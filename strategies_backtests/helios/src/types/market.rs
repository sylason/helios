// strategies_backtests/helios/src/types/market.rs
use serde::{Deserialize, Serialize};

/// Hướng của xu hướng thị trường
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TrendDirection {
    Bullish,
    Bearish,
    #[default]
    Neutral,
}

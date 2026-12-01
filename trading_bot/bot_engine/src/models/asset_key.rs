use serde::{Deserialize, Serialize};
use std::fmt;

/// Giao thức / cổng kết nối với sàn giao dịch.
/// Tách biệt với `broker_id` vì cùng một sàn (VD: Exness) có thể kết nối qua MT5 hoặc cTrader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ConnectorType {
    BinanceRestWs,
    CTraderOpenApi,
    Mt5Bridge,
    PaperSim,
}

impl ConnectorType {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BinanceRestWs => "binance_rest_ws",
            Self::CTraderOpenApi => "ctrader_openapi",
            Self::Mt5Bridge => "mt5_bridge",
            Self::PaperSim => "paper_sim",
        }
    }
}

impl fmt::Display for ConnectorType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Phân loại thị trường (khác biệt về quy tắc ký quỹ, đòn bẩy và hợp đồng).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MarketType {
    CryptoPerp,
    CryptoSpot,
    ForexCfd,
    StockCfd,
}

impl MarketType {
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CryptoPerp => "crypto_perp",
            Self::CryptoSpot => "crypto_spot",
            Self::ForexCfd => "forex_cfd",
            Self::StockCfd => "stock_cfd",
        }
    }
}

impl fmt::Display for MarketType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Bộ 5 khóa định danh duy nhất cho một tài sản trên một tài khoản & sàn cụ thể.
/// Ngăn ngừa hoàn toàn xung đột khóa giữa đa sàn, đa cổng kết nối và Live/Demo/Paper.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AssetKey {
    pub broker_id: String,
    pub connector_type: ConnectorType,
    pub market_type: MarketType,
    pub account_id: String,
    pub symbol: String,
}

impl AssetKey {
    /// Khởi tạo `AssetKey` tổng quát cho bất kỳ sàn / cổng kết nối / tài khoản nào.
    pub fn new(
        broker_id: impl Into<String>,
        connector_type: ConnectorType,
        market_type: MarketType,
        account_id: impl Into<String>,
        symbol: impl Into<String>,
    ) -> Self {
        Self {
            broker_id: broker_id.into(),
            connector_type,
            market_type,
            account_id: account_id.into(),
            symbol: symbol.into(),
        }
    }

    /// Khởi tạo nhanh `AssetKey` cho Binance Futures Perpetual (USDS-M).
    pub fn binance_perp(account_id: impl Into<String>, symbol: impl Into<String>) -> Self {
        Self {
            broker_id: "binance".to_string(),
            connector_type: ConnectorType::BinanceRestWs,
            market_type: MarketType::CryptoPerp,
            account_id: account_id.into(),
            symbol: symbol.into(),
        }
    }

    /// Khóa dùng chung cho dữ liệu thị trường (không chứa `account_id` để tránh nhân bản dữ liệu giữa Live/Paper).
    #[inline]
    pub fn market_data_key(&self) -> (ConnectorType, MarketType, String) {
        (self.connector_type, self.market_type, self.symbol.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_asset_key_binance_perp_and_market_data_key() {
        let live_key = AssetKey::binance_perp("live_main", "BTCUSDT");
        let paper_key = AssetKey::binance_perp("paper_wf", "BTCUSDT");

        assert_eq!(live_key.broker_id, "binance");
        assert_eq!(live_key.connector_type, ConnectorType::BinanceRestWs);
        assert_eq!(live_key.market_type, MarketType::CryptoPerp);
        assert_eq!(live_key.account_id, "live_main");
        assert_eq!(live_key.symbol, "BTCUSDT");

        // Khóa đầy đủ phải phân biệt account_id khác nhau
        assert_ne!(live_key, paper_key);
        let mut set = HashSet::new();
        set.insert(live_key.clone());
        set.insert(paper_key.clone());
        assert_eq!(set.len(), 2);

        // Khóa dữ liệu thị trường phải trùng khớp giữa Live và Paper trên cùng cổng/thị trường/symbol
        assert_eq!(live_key.market_data_key(), paper_key.market_data_key());
        assert_eq!(
            live_key.market_data_key(),
            (
                ConnectorType::BinanceRestWs,
                MarketType::CryptoPerp,
                "BTCUSDT".to_string()
            )
        );
    }

    #[test]
    fn test_asset_key_multi_broker_isolation_and_serde() {
        let mt5_key = AssetKey::new(
            "exness",
            ConnectorType::Mt5Bridge,
            MarketType::ForexCfd,
            "demo_01",
            "EURUSD",
        );
        let ctrader_key = AssetKey::new(
            "exness",
            ConnectorType::CTraderOpenApi,
            MarketType::ForexCfd,
            "demo_01",
            "EURUSD",
        );
        assert_ne!(mt5_key, ctrader_key);
        assert_ne!(mt5_key.market_data_key(), ctrader_key.market_data_key());

        let json = serde_json::to_string(&mt5_key).expect("serialize AssetKey");
        let parsed: AssetKey = serde_json::from_str(&json).expect("deserialize AssetKey");
        assert_eq!(parsed, mt5_key);
    }
}

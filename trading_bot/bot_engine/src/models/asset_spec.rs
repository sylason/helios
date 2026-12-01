use serde::{Deserialize, Serialize};

use crate::models::asset_key::{AssetKey, ConnectorType, MarketType};
use crate::models::market_info::{BracketTier, MarketFilter};

/// Hồ sơ giới hạn tần suất gọi API của từng cổng kết nối / sàn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateLimitProfile {
    pub requests_per_minute: u32,
    #[serde(default)]
    pub orders_per_10s: Option<u32>,
    #[serde(default)]
    pub orders_per_minute: Option<u32>,
}

impl Default for RateLimitProfile {
    fn default() -> Self {
        Self {
            requests_per_minute: 2400,
            orders_per_10s: Some(300),
            orders_per_minute: Some(1200),
        }
    }
}

/// Thông tin tài khoản giao dịch đồng bộ từ sàn (lưu RAM + sync định kỳ).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExchangeAccountInfo {
    pub broker_id: String,
    pub connector_type: ConnectorType,
    pub market_type: MarketType,
    pub account_id: String,
    pub server_time_offset_ms: i64,
    pub can_trade: bool,
    pub account_currency: String,
    pub wallet_balance: f64,
    pub available_balance: f64,
    pub rate_limits: RateLimitProfile,
    #[serde(default)]
    pub extras_json: Option<String>,
}

impl Default for ExchangeAccountInfo {
    fn default() -> Self {
        Self {
            broker_id: "binance".to_string(),
            connector_type: ConnectorType::BinanceRestWs,
            market_type: MarketType::CryptoPerp,
            account_id: "default".to_string(),
            server_time_offset_ms: 0,
            can_trade: true,
            account_currency: "USDT".to_string(),
            wallet_balance: 0.0,
            available_balance: 0.0,
            rate_limits: RateLimitProfile::default(),
            extras_json: None,
        }
    }
}

/// Trạng thái giao dịch hiện hành của một cặp tài sản trên sàn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TradingStatus {
    #[default]
    Trading,
    Halted,
    Delisted,
}

/// Bậc tỷ lệ ký quỹ duy trì (Maintenance Margin Rate Bracket) theo quy mô vị thế.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MmrBracket {
    pub bracket: i32,
    pub initial_leverage: f64,
    pub notional_floor: f64,
    pub notional_cap: f64,
    pub maint_margin_ratio: f64,
    #[serde(default)]
    pub cum_maintenance_amount: f64,
}

impl From<&BracketTier> for MmrBracket {
    fn from(tier: &BracketTier) -> Self {
        Self {
            bracket: tier.bracket,
            initial_leverage: tier.initial_leverage as f64,
            notional_floor: tier.notional_floor,
            notional_cap: tier.notional_cap,
            maint_margin_ratio: tier.maint_margin_ratio,
            cum_maintenance_amount: 0.0,
        }
    }
}

/// Luật giao dịch chuẩn hóa đa sàn cho từng tài sản (nâng cấp tổng quát từ `MarketFilter`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetSpec {
    pub asset_key: AssetKey,
    pub status: TradingStatus,
    pub tick_size: f64,
    pub step_size: f64,
    pub min_qty: f64,
    pub max_qty: f64,
    pub min_notional: f64,
    pub max_leverage: f64,
    #[serde(default)]
    pub mmr_brackets: Vec<MmrBracket>,
    pub maker_fee: f64,
    pub taker_fee: f64,
    pub contract_size: f64,
    pub quote_to_account_rate: f64,
    pub price_precision: u32,
    pub qty_precision: u32,
    #[serde(default)]
    pub broker_limits_json: Option<String>,
}

impl Default for AssetSpec {
    fn default() -> Self {
        Self {
            asset_key: AssetKey::binance_perp("default", "BTCUSDT"),
            status: TradingStatus::Trading,
            tick_size: 0.1,
            step_size: 0.001,
            min_qty: 0.001,
            max_qty: 1_000_000.0,
            min_notional: 5.0,
            max_leverage: 20.0,
            mmr_brackets: Vec::new(),
            maker_fee: 0.0002,
            taker_fee: 0.0004,
            contract_size: 1.0,
            quote_to_account_rate: 1.0,
            price_precision: 1,
            qty_precision: 3,
            broker_limits_json: None,
        }
    }
}

impl AssetSpec {
    /// Làm tròn số chữ số thập phân sạch theo bước nhảy (`tick_size` hoặc `step_size`).
    #[inline]
    fn clean_step_precision(val: f64, step: f64) -> f64 {
        let decimals = MarketFilter::count_decimals(step);
        let factor = 10_f64.powi(decimals as i32);
        (val * factor).round() / factor
    }

    /// Làm tròn XUỐNG (`floor`) khối lượng theo `step_size` để không bao giờ vượt quá ký quỹ phân bổ.
    ///
    /// - Từ chối `!raw_qty.is_finite() || raw_qty <= 0.0` (và `step_size` không hợp lệ).
    /// - Cộng đệm `1e-9` trước `.floor()` để tránh lỗi IEEE-754 (VD: `0.3 / 0.1 = 2.9999999999999996`).
    /// - Trả về `None` nếu kết quả `<= 0.0` hoặc nhỏ hơn `min_qty`.
    pub fn floor_qty(&self, raw_qty: f64) -> Option<f64> {
        if !raw_qty.is_finite() || raw_qty <= 0.0 {
            return None;
        }
        if !self.step_size.is_finite() || self.step_size <= 0.0 {
            return None;
        }
        let steps = ((raw_qty / self.step_size) + 1e-9).floor();
        let floored = Self::clean_step_precision(steps * self.step_size, self.step_size);
        if !floored.is_finite() || floored <= 0.0 {
            return None;
        }
        if !self.min_qty.is_finite() || floored < self.min_qty {
            return None;
        }
        Some(floored)
    }

    /// Làm tròn giá về bội số gần nhất của `tick_size`.
    /// Trả về `None` nếu `raw_price` hoặc `tick_size` không hữu hạn / `<= 0.0`, hoặc giá sau làm tròn `<= 0.0`.
    pub fn round_price(&self, raw_price: f64) -> Option<f64> {
        if !raw_price.is_finite() || raw_price <= 0.0 {
            return None;
        }
        if !self.tick_size.is_finite() || self.tick_size <= 0.0 {
            return None;
        }
        let rounded = (raw_price / self.tick_size).round() * self.tick_size;
        let cleaned = Self::clean_step_precision(rounded, self.tick_size);
        if !cleaned.is_finite() || cleaned <= 0.0 {
            return None;
        }
        Some(cleaned)
    }

    /// Tính giá trị danh nghĩa tối thiểu hiệu dụng (quy về đơn vị tiền tệ ví tài khoản)
    /// bằng `max(min_notional, min_qty * contract_size * mark_price * quote_to_account_rate)`.
    pub fn min_effective_notional(&self, mark_price: f64) -> f64 {
        let base_min_notional = if self.min_notional.is_finite() && self.min_notional > 0.0 {
            self.min_notional
        } else {
            0.0
        };
        if !mark_price.is_finite()
            || mark_price <= 0.0
            || !self.min_qty.is_finite()
            || self.min_qty <= 0.0
            || !self.contract_size.is_finite()
            || self.contract_size <= 0.0
            || !self.quote_to_account_rate.is_finite()
            || self.quote_to_account_rate <= 0.0
        {
            return base_min_notional;
        }
        let min_qty_notional =
            self.min_qty * self.contract_size * mark_price * self.quote_to_account_rate;
        if min_qty_notional.is_finite() {
            base_min_notional.max(min_qty_notional)
        } else {
            base_min_notional
        }
    }

    /// Quy đổi giá trị danh nghĩa (`notional_usd` theo tiền tệ ví) sang khối lượng lệnh sàn (`qty` / `lots`)
    /// đã làm tròn xuống theo `step_size` và thỏa mãn cả `min_qty` lẫn `min_notional`.
    pub fn notional_to_broker_qty(&self, notional_usd: f64, mark_price: f64) -> Option<f64> {
        if !notional_usd.is_finite()
            || notional_usd <= 0.0
            || !mark_price.is_finite()
            || mark_price <= 0.0
            || !self.contract_size.is_finite()
            || self.contract_size <= 0.0
            || !self.quote_to_account_rate.is_finite()
            || self.quote_to_account_rate <= 0.0
        {
            return None;
        }
        let unit_notional = mark_price * self.contract_size * self.quote_to_account_rate;
        if !unit_notional.is_finite() || unit_notional <= 0.0 {
            return None;
        }
        let raw_qty = notional_usd / unit_notional;
        let floored_qty = self.floor_qty(raw_qty)?;
        let effective_notional = floored_qty * unit_notional;
        if self.min_notional.is_finite()
            && self.min_notional > 0.0
            && effective_notional + 1e-9 < self.min_notional
        {
            return None;
        }
        Some(floored_qty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_floor_qty_edge_cases_and_ieee754_drift() {
        let spec_tenth = AssetSpec {
            step_size: 0.1,
            min_qty: 0.1,
            ..Default::default()
        };
        // IEEE-754 drift: 0.3 / 0.1 = 2.9999999999999996 -> đệm 1e-9 phải giữ nguyên 0.3
        assert_eq!(spec_tenth.floor_qty(0.3), Some(0.3));
        assert_eq!(spec_tenth.floor_qty(0.39), Some(0.3));
        assert_eq!(spec_tenth.floor_qty(0.05), None); // < min_qty

        let spec = AssetSpec {
            step_size: 0.001,
            min_qty: 0.01,
            ..Default::default()
        };
        assert_eq!(spec.floor_qty(f64::NAN), None);
        assert_eq!(spec.floor_qty(f64::INFINITY), None);
        assert_eq!(spec.floor_qty(0.0), None);
        assert_eq!(spec.floor_qty(-1.5), None);
        assert_eq!(spec.floor_qty(0.0099), None); // floor -> 0.009 < min_qty 0.01
        assert_eq!(spec.floor_qty(0.1239), Some(0.123));
    }

    #[test]
    fn test_round_price_precision_and_guards() {
        let spec = AssetSpec {
            tick_size: 0.01,
            ..Default::default()
        };
        assert_eq!(spec.round_price(123.456), Some(123.46));
        assert_eq!(spec.round_price(123.454), Some(123.45));
        assert_eq!(spec.round_price(0.004), None); // làm tròn về 0.0 -> loại
        assert_eq!(spec.round_price(0.0), None);
        assert_eq!(spec.round_price(-10.0), None);
        assert_eq!(spec.round_price(f64::NAN), None);

        let micro_spec = AssetSpec {
            tick_size: 0.00001,
            ..Default::default()
        };
        assert_eq!(micro_spec.round_price(0.001234), Some(0.00123));
    }

    #[test]
    fn test_min_effective_notional_and_notional_to_broker_qty() {
        // CryptoPerp: min_qty = 0.001 BTC @ $100,000 => min_qty_notional = $100 > min_notional $5
        let btc_spec = AssetSpec {
            step_size: 0.001,
            min_qty: 0.001,
            min_notional: 5.0,
            contract_size: 1.0,
            quote_to_account_rate: 1.0,
            ..Default::default()
        };
        assert_eq!(btc_spec.min_effective_notional(100_000.0), 100.0);
        assert_eq!(btc_spec.notional_to_broker_qty(50.0, 100_000.0), None); // < min_qty
        assert_eq!(btc_spec.notional_to_broker_qty(150.0, 100_000.0), Some(0.001));
        assert_eq!(btc_spec.notional_to_broker_qty(250.0, 100_000.0), Some(0.002));

        // Đảm bảo kiểm tra min_notional sau khi floor
        let alt_spec = AssetSpec {
            step_size: 0.1,
            min_qty: 0.1,
            min_notional: 5.0,
            contract_size: 1.0,
            quote_to_account_rate: 1.0,
            ..Default::default()
        };
        assert_eq!(alt_spec.min_effective_notional(10.0), 5.0);
        assert_eq!(alt_spec.notional_to_broker_qty(4.5, 10.0), None); // 0.4 * 10 = 4.0 < 5.0
        assert_eq!(alt_spec.notional_to_broker_qty(5.0, 10.0), Some(0.5));

        // ForexCfd: EURUSD, contract_size = 100_000, min_qty = 0.01 lot
        let fx_spec = AssetSpec {
            asset_key: AssetKey::new(
                "exness",
                ConnectorType::CTraderOpenApi,
                MarketType::ForexCfd,
                "live_fx",
                "EURUSD",
            ),
            tick_size: 0.00001,
            step_size: 0.01,
            min_qty: 0.01,
            min_notional: 0.0,
            contract_size: 100_000.0,
            quote_to_account_rate: 1.0,
            price_precision: 5,
            qty_precision: 2,
            ..Default::default()
        };
        // $11,000 / (1.10 * 100_000) = 0.10 lot
        assert_eq!(fx_spec.notional_to_broker_qty(11_000.0, 1.10), Some(0.1));
        assert_eq!(fx_spec.min_effective_notional(1.10), 1_100.0);
    }
}

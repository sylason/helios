use serde::{Deserialize, Serialize};

use crate::models::asset_key::{AssetKey, ConnectorType, MarketType};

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

/// Chế độ ký quỹ được hỗ trợ trên hợp đồng phái sinh Crypto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarginModeSupported {
    IsolatedOnly,
    CrossOnly,
    Both,
}

/// Thông số đặc thù của hợp đồng vĩnh cửu Crypto (map vào bảng con `asset_specs_crypto_perp` ở Chặng 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CryptoPerpSpec {
    pub contract_type: String,
    pub margin_asset: String,
    pub margin_mode: MarginModeSupported,
    pub funding_interval_hours: u8,
    pub liqu_clearance_fee: f64,
}

/// Phần mở rộng đặc thù từng loại thị trường (Tagged Extension Enum).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MarketSpecExt {
    CryptoPerp(CryptoPerpSpec),
    // TODO(Chặng 2 / Multi-Venue): Bổ sung ForexCfd, Equity khi tích hợp cTrader / MT5
}

/// Kết quả tính toán khối lượng và tiền kiểm lệnh mở vị thế (1 nguồn duy nhất cho Paper & Live).
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedEntryOrder {
    pub exec_price: f64,
    pub qty: f64,
    pub sl_price: Option<f64>,
    pub tp_price: Option<f64>,
    pub est_entry_fee: f64,
}

/// Đầu ra phân loại rõ ràng giữa lệnh được duyệt và lệnh bị chặn do ràng buộc sàn / rủi ro.
#[derive(Debug, Clone, PartialEq)]
pub enum PreparedEntryResult {
    Approved(PreparedEntryOrder),
    Vetoed { reason: String },
}

/// Luật giao dịch chuẩn hóa đa sàn cho từng tài sản (Single Source of Truth thay thế `MarketFilter`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetSpec {
    pub asset_key: AssetKey,
    pub status: TradingStatus,
    pub tick_size: f64,
    pub step_size: f64,
    /// Bước nhảy khối lượng riêng cho lệnh Market (`MARKET_LOT_SIZE.stepSize` trên Binance Futures).
    #[serde(default)]
    pub market_lot_step_size: Option<f64>,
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
    /// Khung thời gian nến gốc (mặc định 60_000 ms = 1m).
    #[serde(default = "default_base_interval_ms")]
    pub base_interval_ms: i64,
    /// Cờ Fail-Closed: chỉ `true` khi thông số đã đồng bộ từ sàn (hoặc tạo qua `for_unit_test` trong `#[cfg(test)]`).
    #[serde(default)]
    pub is_exchange_synced: bool,
    #[serde(default)]
    pub spec_ext: Option<MarketSpecExt>,
    #[serde(default)]
    pub broker_limits_json: Option<String>,
}

fn default_base_interval_ms() -> i64 {
    60_000
}

impl Default for AssetSpec {
    fn default() -> Self {
        Self {
            asset_key: AssetKey::binance_perp("default", "BTCUSDT"),
            status: TradingStatus::Trading,
            tick_size: 0.1,
            step_size: 0.001,
            market_lot_step_size: None,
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
            base_interval_ms: default_base_interval_ms(),
            is_exchange_synced: false,
            spec_ext: None,
            broker_limits_json: None,
        }
    }
}

impl AssetSpec {
    /// Khởi tạo thông số sạch dùng riêng cho unit test offline (đã bật `is_exchange_synced = true`).
    #[cfg(test)]
    pub fn for_unit_test(symbol: &str) -> Self {
        Self {
            asset_key: AssetKey::binance_perp("test", symbol),
            is_exchange_synced: true,
            ..Self::default()
        }
    }

    /// Đếm số chữ số thập phân của bước nhảy giá/khối lượng, hỗ trợ tối đa 12 chữ số cho micro-ticks.
    pub fn count_decimals(val: f64) -> u32 {
        if !val.is_finite() || val >= 1.0 || val <= 0.0 {
            return 0;
        }
        let s = format!("{:.12}", val);
        let trimmed = s.trim_end_matches('0');
        if let Some(pos) = trimmed.find('.') {
            (trimmed.len() - pos - 1) as u32
        } else {
            0
        }
    }

    /// Tra cứu tỷ lệ ký quỹ duy trì (MMR) theo quy mô vị thế danh nghĩa (`notional`), fallback `0.01`.
    pub fn resolve_mmr_for_notional(&self, notional: f64) -> f64 {
        if notional.is_finite() && notional >= 0.0 {
            for b in &self.mmr_brackets {
                if notional >= b.notional_floor && notional <= b.notional_cap {
                    return b.maint_margin_ratio;
                }
            }
        }
        0.01
    }

    /// Làm tròn số chữ số thập phân sạch theo bước nhảy (`tick_size` hoặc `step_size`).
    #[inline]
    fn clean_step_precision(val: f64, step: f64) -> f64 {
        let decimals = Self::count_decimals(step);
        let factor = 10_f64.powi(decimals as i32);
        (val * factor).round() / factor
    }

    /// Bước nhảy khối lượng hiệu dụng: ưu tiên `market_lot_step_size` khi đánh lệnh Market.
    #[inline]
    pub fn effective_step_size(&self, is_market_order: bool) -> f64 {
        if is_market_order {
            if let Some(m_step) = self.market_lot_step_size {
                if m_step.is_finite() && m_step > 0.0 {
                    return m_step;
                }
            }
        }
        self.step_size
    }

    /// Làm tròn XUỐNG (`floor`) khối lượng theo bước nhảy của loại lệnh KHÔNG kiểm tra trần `min_qty`/`max_qty`
    /// (dùng riêng cho lệnh đóng vị thế `reduce_only = true` để tránh kẹt vị thế bụi dưới `min_qty`).
    pub fn floor_qty_unbounded(&self, raw_qty: f64, is_market_order: bool) -> Option<f64> {
        if !raw_qty.is_finite() || raw_qty <= 0.0 {
            return None;
        }
        let step = self.effective_step_size(is_market_order);
        if !step.is_finite() || step <= 0.0 {
            return None;
        }
        let steps = ((raw_qty / step) + 1e-9).floor();
        let floored = Self::clean_step_precision(steps * step, step);
        if !floored.is_finite() || floored <= 0.0 {
            return None;
        }
        Some(floored)
    }

    /// Làm tròn XUỐNG (`floor`) khối lượng theo bước nhảy chỉ định (`step`), kiểm tra `min_qty`.
    pub fn floor_qty_with_step(&self, raw_qty: f64, step: f64) -> Option<f64> {
        if !raw_qty.is_finite() || raw_qty <= 0.0 {
            return None;
        }
        if !step.is_finite() || step <= 0.0 {
            return None;
        }
        let steps = ((raw_qty / step) + 1e-9).floor();
        let floored = Self::clean_step_precision(steps * step, step);
        if !floored.is_finite() || floored <= 0.0 {
            return None;
        }
        if !self.min_qty.is_finite() || floored < self.min_qty {
            return None;
        }
        Some(floored)
    }

    /// Làm tròn XUỐNG (`floor`) khối lượng theo `step_size` (`LOT_SIZE`).
    ///
    /// - Từ chối `!raw_qty.is_finite() || raw_qty <= 0.0` (và `step_size` không hợp lệ).
    /// - Cộng đệm `1e-9` trước `.floor()` để tránh lỗi IEEE-754 (VD: `0.3 / 0.1 = 2.9999999999999996`).
    /// - Trả về `None` nếu kết quả `<= 0.0` hoặc nhỏ hơn `min_qty`.
    pub fn floor_qty(&self, raw_qty: f64) -> Option<f64> {
        self.floor_qty_with_step(raw_qty, self.step_size)
    }

    /// Làm tròn XUỐNG (`floor`) khối lượng có phân biệt Market (`MARKET_LOT_SIZE`) vs Limit (`LOT_SIZE`)
    /// và chặn vượt trần `max_qty`.
    pub fn floor_qty_for_order(&self, raw_qty: f64, is_market_order: bool) -> Option<f64> {
        let step = self.effective_step_size(is_market_order);
        let floored = self.floor_qty_with_step(raw_qty, step)?;
        if self.max_qty.is_finite() && self.max_qty > 0.0 && floored > self.max_qty {
            return None;
        }
        Some(floored)
    }

    /// Hàm thuần tĩnh làm tròn giá về bội số gần nhất của `tick_size`.
    pub fn round_price_with_tick(raw_price: f64, tick_size: f64) -> Option<f64> {
        if !raw_price.is_finite() || raw_price <= 0.0 {
            return None;
        }
        if !tick_size.is_finite() || tick_size <= 0.0 {
            return None;
        }
        let rounded = (raw_price / tick_size).round() * tick_size;
        let cleaned = Self::clean_step_precision(rounded, tick_size);
        if !cleaned.is_finite() || cleaned <= 0.0 {
            return None;
        }
        Some(cleaned)
    }

    /// Làm tròn giá về bội số gần nhất của `tick_size`.
    /// Trả về `None` nếu `raw_price` hoặc `tick_size` không hữu hạn / `<= 0.0`, hoặc giá sau làm tròn `<= 0.0`.
    pub fn round_price(&self, raw_price: f64) -> Option<f64> {
        Self::round_price_with_tick(raw_price, self.tick_size)
    }

    /// Kiểm tra bộ `(price, qty)` hợp lệ với quy chuẩn `AssetSpec` trước khi gửi lệnh.
    pub fn validate_order(&self, price: f64, qty: f64, is_market_order: bool) -> Result<(f64, f64), String> {
        let rounded_price = self
            .round_price(price)
            .ok_or_else(|| format!("Giá {} không hợp lệ với tick_size {}", price, self.tick_size))?;
        let step = self.effective_step_size(is_market_order);
        let rounded_qty = self
            .floor_qty_with_step(qty, step)
            .ok_or_else(|| format!("Khối lượng {} không đạt min_qty {} (step {})", qty, self.min_qty, step))?;
        if self.max_qty.is_finite() && self.max_qty > 0.0 && rounded_qty > self.max_qty {
            return Err(format!("Khối lượng {} vượt trần max_qty {}", rounded_qty, self.max_qty));
        }
        let notional = rounded_price * rounded_qty * self.contract_size * self.quote_to_account_rate;
        let min_req = self.min_effective_notional(rounded_price);
        if !notional.is_finite() || notional + 1e-9 < min_req {
            return Err(format!(
                "Giá trị danh nghĩa {:.4} nhỏ hơn ngưỡng tối thiểu {:.4}",
                notional, min_req
            ));
        }
        Ok((rounded_price, rounded_qty))
    }

    /// Hàm sizing & tiền kiểm DUY NHẤT (Single Source of Truth) cho cả Paper và Live:
    /// 1. Fail-Closed nếu `!is_exchange_synced` hoặc tài sản không ở trạng thái `Trading`.
    /// 2. Dự trữ 1 lần phí mở lệnh (`1 + leverage * taker_fee`) để không vượt vốn khả dụng / `-2019`.
    /// 3. Làm tròn `floor` theo `market_lot_step_size` (lệnh Market) hoặc `step_size` (lệnh Limit).
    /// 4. Veto ngay nếu `sl_price` sau làm tròn theo `tick_size` bị trùng hoặc sai phía so với `exec_price`.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_entry_order(
        &self,
        is_long: bool,
        budget: f64,
        margin_pct: f64,
        ref_price: f64,
        sl_price: Option<f64>,
        tp_price: Option<f64>,
        leverage: f64,
        is_market_order: bool,
        fee_override: Option<f64>,
    ) -> PreparedEntryResult {
        if !self.is_exchange_synced {
            return PreparedEntryResult::Vetoed {
                reason: format!(
                    "AssetSpec [{}] chưa đồng bộ từ sàn (is_exchange_synced = false)",
                    self.asset_key.symbol
                ),
            };
        }
        if self.status != TradingStatus::Trading {
            return PreparedEntryResult::Vetoed {
                reason: format!(
                    "Tài sản [{}] đang ở trạng thái {:?}, không cho phép mở lệnh mới",
                    self.asset_key.symbol, self.status
                ),
            };
        }
        if !budget.is_finite()
            || budget <= 0.0
            || !margin_pct.is_finite()
            || margin_pct <= 0.0
            || !leverage.is_finite()
            || leverage < 1.0
            || !self.contract_size.is_finite()
            || self.contract_size <= 0.0
            || !self.quote_to_account_rate.is_finite()
            || self.quote_to_account_rate <= 0.0
        {
            return PreparedEntryResult::Vetoed {
                reason: format!(
                    "Tham số sizing không hợp lệ (budget={}, margin_pct={}, leverage={})",
                    budget, margin_pct, leverage
                ),
            };
        }

        let Some(exec_price) = self.round_price(ref_price) else {
            return PreparedEntryResult::Vetoed {
                reason: format!(
                    "Giá tham chiếu {} không hợp lệ với tick_size {}",
                    ref_price, self.tick_size
                ),
            };
        };

        let fee_rate = fee_override
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or_else(|| self.taker_fee.max(0.0));
        let allocated_margin = budget * margin_pct.clamp(0.0, 1.0);
        // Dự trữ sẵn 1 lần phí mở lệnh để notional * (1/lev + fee) <= allocated_margin
        let usable_margin = allocated_margin / (1.0 + leverage * fee_rate);
        let notional_usd = usable_margin * leverage;
        let unit_notional = exec_price * self.contract_size * self.quote_to_account_rate;
        if !unit_notional.is_finite() || unit_notional <= 0.0 || !notional_usd.is_finite() {
            return PreparedEntryResult::Vetoed {
                reason: format!("Không tính được đơn vị danh nghĩa tại giá {}", exec_price),
            };
        }

        let raw_qty = notional_usd / unit_notional;
        let Some(qty) = self.floor_qty_for_order(raw_qty, is_market_order) else {
            return PreparedEntryResult::Vetoed {
                reason: format!(
                    "Khối lượng sau floor ({}) từ raw_qty={:.6} không đạt [min_qty={}, max_qty={}]",
                    self.effective_step_size(is_market_order),
                    raw_qty,
                    self.min_qty,
                    self.max_qty
                ),
            };
        };

        let effective_notional = qty * unit_notional;
        let min_req = self.min_effective_notional(exec_price);
        if effective_notional + 1e-9 < min_req {
            return PreparedEntryResult::Vetoed {
                reason: format!(
                    "Giá trị lệnh ({:.4} USDT) nhỏ hơn mức tối thiểu sàn ({:.4} USDT)",
                    effective_notional, min_req
                ),
            };
        }

        let rounded_sl = match sl_price {
            Some(sl) => {
                let Some(r_sl) = self.round_price(sl) else {
                    return PreparedEntryResult::Vetoed {
                        reason: format!(
                            "SL {} không hợp lệ sau làm tròn theo tick_size {}",
                            sl, self.tick_size
                        ),
                    };
                };
                if (is_long && r_sl >= exec_price) || (!is_long && r_sl <= exec_price) {
                    return PreparedEntryResult::Vetoed {
                        reason: format!(
                            "SL sau làm tròn ({}) {} exec_price ({}) do sai hướng hoặc tick_size={} quá thô",
                            r_sl,
                            if is_long { ">=" } else { "<=" },
                            exec_price,
                            self.tick_size
                        ),
                    };
                }
                Some(r_sl)
            }
            None => None,
        };

        let rounded_tp = tp_price.and_then(|tp| {
            self.round_price(tp).filter(|&r_tp| {
                if is_long {
                    r_tp > exec_price
                } else {
                    r_tp < exec_price
                }
            })
        });
        if let Some(raw_tp) = tp_price {
            if rounded_tp.is_none() {
                tracing::warn!(
                    "⚠️ [{}] TP ({}) bị hạ xuống None sau làm tròn theo tick_size {} hoặc sai phía so với exec_price ({}, is_long={})",
                    self.asset_key.symbol,
                    raw_tp,
                    self.tick_size,
                    exec_price,
                    is_long
                );
            }
        }

        PreparedEntryResult::Approved(PreparedEntryOrder {
            exec_price,
            qty,
            sl_price: rounded_sl,
            tp_price: rounded_tp,
            est_entry_fee: effective_notional * fee_rate,
        })
    }

    /// Tính giá trị danh nghĩa tối thiểu hiệu dụng để mở lệnh sạch trên sàn (`USD`),
    /// gồm mức tối thiểu sàn `min_effective_notional(ref_price)` cộng đệm `1` bước làm tròn
    /// khối lượng lệnh Market (`effective_step_size(true)`) và dự phòng phí mở lệnh
    /// `* (1.0 + leverage.max(1.0) * fee_rate)`, loại bỏ hoàn toàn hệ số ma thuật `* 1.05`.
    pub fn min_effective_order_usd(
        &self,
        ref_price: f64,
        leverage: f64,
        fee_override: Option<f64>,
    ) -> f64 {
        let raw_min = self.min_effective_notional(ref_price);
        if !raw_min.is_finite() || raw_min <= 0.0 {
            return 0.0;
        }
        let fee_rate = fee_override
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or_else(|| {
                if self.taker_fee.is_finite() && self.taker_fee >= 0.0 {
                    self.taker_fee
                } else {
                    0.0
                }
            });
        let eff_leverage = if leverage.is_finite() {
            leverage.max(1.0)
        } else {
            1.0
        };
        let unit_notional = if ref_price.is_finite()
            && ref_price > 0.0
            && self.contract_size.is_finite()
            && self.contract_size > 0.0
            && self.quote_to_account_rate.is_finite()
            && self.quote_to_account_rate > 0.0
        {
            ref_price * self.contract_size * self.quote_to_account_rate
        } else {
            0.0
        };
        let step = self.effective_step_size(true);
        let step_cushion = if step.is_finite() && step > 0.0 && unit_notional.is_finite() && unit_notional > 0.0 {
            step * unit_notional
        } else {
            0.0
        };
        let order_usd = (raw_min + step_cushion) * (1.0 + eff_leverage * fee_rate);
        if order_usd.is_finite() && order_usd > 0.0 {
            order_usd
        } else {
            0.0
        }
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

    #[test]
    fn test_count_decimals_and_mmr_resolution() {
        assert_eq!(AssetSpec::count_decimals(0.1), 1);
        assert_eq!(AssetSpec::count_decimals(0.00000001), 8);
        assert_eq!(AssetSpec::count_decimals(1.0), 0);
        assert_eq!(AssetSpec::count_decimals(10.0), 0);

        let mut spec = AssetSpec::for_unit_test("BTCUSDT");
        spec.mmr_brackets = vec![
            MmrBracket {
                bracket: 1,
                initial_leverage: 125.0,
                notional_floor: 0.0,
                notional_cap: 50_000.0,
                maint_margin_ratio: 0.004,
                cum_maintenance_amount: 0.0,
            },
            MmrBracket {
                bracket: 2,
                initial_leverage: 100.0,
                notional_floor: 50_000.0,
                notional_cap: 250_000.0,
                maint_margin_ratio: 0.005,
                cum_maintenance_amount: 50.0,
            },
        ];
        assert_eq!(spec.resolve_mmr_for_notional(10_000.0), 0.004);
        assert_eq!(spec.resolve_mmr_for_notional(100_000.0), 0.005);
        assert_eq!(spec.resolve_mmr_for_notional(9_000_000.0), 0.01);
    }

    #[test]
    fn test_prepare_entry_order_fail_closed_and_fee_buffer_and_sl_veto() {
        // 1. Fail-Closed khi dùng AssetSpec::default() (chưa sync sàn)
        let unsynced = AssetSpec::default();
        assert!(matches!(
            unsynced.prepare_entry_order(true, 100.0, 1.0, 100.0, Some(95.0), None, 20.0, true, None),
            PreparedEntryResult::Vetoed { .. }
        ));

        // 2. Dự trữ 1x phí mở lệnh & ưu tiên market_lot_step_size cho lệnh Market
        let mut spec = AssetSpec::for_unit_test("SOLUSDT");
        spec.tick_size = 0.01;
        spec.step_size = 0.001;
        spec.market_lot_step_size = Some(0.1);
        spec.min_qty = 0.1;
        spec.min_notional = 5.0;
        spec.taker_fee = 0.0004;

        // Budget $100, lev 20x -> usable_margin = 100 / (1 + 20 * 0.0004) = 99.2063 -> notional = 1984.127
        // @ $100 => raw_qty = 19.84127 -> market floor(0.1) = 19.8 (limit floor(0.001) = 19.841)
        let res_market = spec.prepare_entry_order(true, 100.0, 1.0, 100.0, Some(98.0), Some(105.0), 20.0, true, None);
        match res_market {
            PreparedEntryResult::Approved(prep) => {
                assert_eq!(prep.qty, 19.8);
                assert_eq!(prep.exec_price, 100.0);
                assert_eq!(prep.sl_price, Some(98.0));
                assert_eq!(prep.tp_price, Some(105.0));
            }
            other => panic!("Expected Approved market order, got {:?}", other),
        }

        let res_limit = spec.prepare_entry_order(true, 100.0, 1.0, 100.0, Some(98.0), None, 20.0, false, None);
        match res_limit {
            PreparedEntryResult::Approved(prep) => assert_eq!(prep.qty, 19.841),
            other => panic!("Expected Approved limit order, got {:?}", other),
        }

        // 3. Veto ngay khi SL sau làm tròn theo tick_size bị trùng vào exec_price
        let mut coarse_spec = AssetSpec::for_unit_test("COARSE");
        coarse_spec.tick_size = 1.0;
        coarse_spec.step_size = 0.001;
        // ref=100.2 -> exec=100.0, sl=100.1 -> sl_rounded=100.0 == exec_price -> VETO!
        assert!(matches!(
            coarse_spec.prepare_entry_order(true, 100.0, 1.0, 100.2, Some(100.1), None, 20.0, true, None),
            PreparedEntryResult::Vetoed { .. }
        ));
    }

    #[test]
    fn test_min_effective_order_usd_and_tp_rounding_drop() {
        // 1. Trả về 0.0 nếu min_effective_notional <= 0.0 hoặc non-finite
        let zero_min_spec = AssetSpec {
            min_notional: 0.0,
            min_qty: 0.0,
            ..AssetSpec::for_unit_test("ZERO")
        };
        assert_eq!(zero_min_spec.min_effective_order_usd(100.0, 20.0, None), 0.0);
        assert_eq!(zero_min_spec.min_effective_order_usd(f64::NAN, 20.0, None), 0.0);

        let nan_min_spec = AssetSpec {
            min_notional: f64::NAN,
            min_qty: 0.0,
            ..AssetSpec::for_unit_test("NANMIN")
        };
        assert_eq!(nan_min_spec.min_effective_order_usd(100.0, 20.0, None), 0.0);

        // 2. Bù 1 bước market_lot_step_size + phí mở lệnh theo đòn bẩy, đủ qua prepare_entry_order
        let mut spec = AssetSpec::for_unit_test("SOLUSDT");
        spec.tick_size = 0.01;
        spec.step_size = 0.001;
        spec.market_lot_step_size = Some(0.1);
        spec.min_qty = 0.1;
        spec.min_notional = 5.0;
        spec.taker_fee = 0.0004;

        // raw_min = max(5.0, 0.1 * 100) = 10.0; step_cushion = 0.1 * 100 = 10.0; lev = 20x, fee = 0.0004
        // expected = (10.0 + 10.0) * (1.0 + 20.0 * 0.0004) = 20.16
        let order_usd = spec.min_effective_order_usd(100.0, 20.0, None);
        assert!((order_usd - 20.16).abs() < 1e-9);

        let order_usd_override = spec.min_effective_order_usd(100.0, 20.0, Some(0.001));
        assert!((order_usd_override - 20.4).abs() < 1e-9);

        // Đảm bảo mức min_effective_order_usd vượt qua prepare_entry_order sạch sẽ (không bị veto vì floor/fee)
        let budget = order_usd / 20.0;
        assert!(matches!(
            spec.prepare_entry_order(true, budget, 1.0, 100.0, Some(98.0), None, 20.0, true, None),
            PreparedEntryResult::Approved(_)
        ));

        // leverage < 1.0 hoặc NaN được clamp về 1.0
        let order_usd_lev1 = spec.min_effective_order_usd(100.0, 0.5, None);
        assert!((order_usd_lev1 - 20.0 * (1.0 + 0.0004)).abs() < 1e-9);

        // 3. Risk M4: TP trùng exec_price sau làm tròn hoặc sai phía bị hạ sạch về None mà không chặn entry
        let res_tp_rounded_to_entry =
            spec.prepare_entry_order(true, 100.0, 1.0, 100.0, Some(98.0), Some(100.004), 20.0, true, None);
        match res_tp_rounded_to_entry {
            PreparedEntryResult::Approved(prep) => assert_eq!(prep.tp_price, None),
            other => panic!("Expected Approved with tp_price=None, got {:?}", other),
        }

        let res_tp_wrong_side =
            spec.prepare_entry_order(true, 100.0, 1.0, 100.0, Some(98.0), Some(99.0), 20.0, true, None);
        match res_tp_wrong_side {
            PreparedEntryResult::Approved(prep) => assert_eq!(prep.tp_price, None),
            other => panic!("Expected Approved with tp_price=None, got {:?}", other),
        }
    }
}

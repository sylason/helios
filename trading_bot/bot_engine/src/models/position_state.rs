use serde::{Deserialize, Serialize};

use crate::models::asset_key::AssetKey;

/// Hướng vị thế đang mở trên sàn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PositionSide {
    Long,
    Short,
}

/// Nhóm A: Thông tin cốt lõi thuần túy của vị thế đang mở.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionCore {
    pub side: PositionSide,
    pub qty: f64,
    pub entry_price: f64,
    pub break_even_price: Option<f64>,
    pub entry_timestamp: i64,
    pub margin_used: f64,
    pub liquidation_price: Option<f64>,
}

/// Nhóm B: Trạng thái phòng vệ & Trailing Stop Loss của chiến lược Helios.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PositionRiskState {
    pub initial_sl_price: Option<f64>,
    pub confirmed_sl_price: Option<f64>,
    pub confirmed_tp_price: Option<f64>,
    pub highest_favorable_price: f64,
    pub peak_timestamp: i64,
    pub opening_playbook_tag: Option<String>,
}

/// Nhóm C: Tham chiếu ID lệnh bảo vệ trên sàn (tách biệt để chống trùng tên trường).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExchangeOrderRefs {
    pub broker_position_id: Option<String>,
    pub sl_order_id: Option<String>,
    pub tp_order_id: Option<String>,
    pub sl_client_order_id: Option<String>,
    pub tp_client_order_id: Option<String>,
    #[serde(default)]
    pub extra_refs_json: Option<String>,
}

/// Vị thế đang mở đồng bộ nguyên tử gồm: khóa định danh + lõi vị thế + rủi ro + ID lệnh sàn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivePosition {
    pub asset_key: AssetKey,
    pub position: PositionCore,
    pub risk: PositionRiskState,
    pub exchange_refs: ExchangeOrderRefs,
}

/// Trạng thái vòng đời vận hành của một cặp tài sản trong sổ cái.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AssetLifecycleState {
    #[default]
    Inactive,
    Starting,
    RunningActive,
    Paused,
    GracefulStopping,
    ErrorIsolated,
}

/// Sổ cái vốn & lãi kép độc lập cho từng cặp tài sản (bất biến bảo vệ vốn sàn).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetCapitalLedger {
    pub asset_key: AssetKey,
    pub initial_base_capital: f64,
    pub realized_pnl_sum: f64,
    pub current_allocated_capital: f64,
    pub leverage: f64,
    pub lifecycle_state: AssetLifecycleState,
    pub updated_at_ms: i64,
}

impl AssetCapitalLedger {
    /// Khởi tạo sổ cái vốn mới với `current_allocated_capital = initial_base_capital`.
    pub fn new(
        asset_key: AssetKey,
        initial_base_capital: f64,
        leverage: f64,
        updated_at_ms: i64,
    ) -> Self {
        let base = if initial_base_capital.is_finite() && initial_base_capital > 0.0 {
            initial_base_capital
        } else {
            0.0
        };
        Self {
            asset_key,
            initial_base_capital: base,
            realized_pnl_sum: 0.0,
            current_allocated_capital: base,
            leverage,
            lifecycle_state: AssetLifecycleState::Inactive,
            updated_at_ms,
        }
    }

    /// Tính lại vốn phân bổ hiện hành theo bất biến bảo vệ vốn sàn (Base Floor Protection):
    /// `current_allocated_capital = max(initial_base_capital, initial_base_capital + realized_pnl_sum)`.
    pub fn recompute_allocated_capital(&mut self) {
        let base = if self.initial_base_capital.is_finite() && self.initial_base_capital > 0.0 {
            self.initial_base_capital
        } else {
            0.0
        };
        let pnl = if self.realized_pnl_sum.is_finite() {
            self.realized_pnl_sum
        } else {
            0.0
        };
        self.current_allocated_capital = base.max(base + pnl);
    }

    /// Ghi nhận PnL đã chốt và tự động cập nhật lại vốn phân bổ theo quy tắc lãi kép & sàn vốn.
    pub fn record_realized_pnl(&mut self, pnl: f64, timestamp_ms: i64) {
        if pnl.is_finite() {
            self.realized_pnl_sum += pnl;
            self.recompute_allocated_capital();
            self.updated_at_ms = timestamp_ms;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_capital_ledger_base_floor_protection_and_compounding() {
        let key = AssetKey::binance_perp("live_main", "BTCUSDT");
        let mut ledger = AssetCapitalLedger::new(key, 60.0, 20.0, 1_700_000_000_000);
        assert_eq!(ledger.current_allocated_capital, 60.0);

        // 1. Lỗ ròng -15.0 => vốn phân bổ vẫn phải được bảo vệ ở mức sàn 60.0 (không tụt xuống 45.0)
        ledger.record_realized_pnl(-15.0, 1_700_000_060_000);
        assert_eq!(ledger.realized_pnl_sum, -15.0);
        assert_eq!(ledger.current_allocated_capital, 60.0);

        // 2. Gỡ lại +10.0 (tổng -5.0) => vẫn giữ sàn 60.0
        ledger.record_realized_pnl(10.0, 1_700_000_120_000);
        assert_eq!(ledger.realized_pnl_sum, -5.0);
        assert_eq!(ledger.current_allocated_capital, 60.0);

        // 3. Lãi thêm +25.0 (tổng +20.0) => kích hoạt lãi kép lên 80.0
        ledger.record_realized_pnl(25.0, 1_700_000_180_000);
        assert_eq!(ledger.realized_pnl_sum, 20.0);
        assert_eq!(ledger.current_allocated_capital, 80.0);

        // 4. Bỏ qua NaN không làm hỏng sổ cái
        ledger.record_realized_pnl(f64::NAN, 1_700_000_240_000);
        assert_eq!(ledger.realized_pnl_sum, 20.0);
        assert_eq!(ledger.current_allocated_capital, 80.0);
    }

    #[test]
    fn test_active_position_split_structs_serde_roundtrip() {
        let pos = ActivePosition {
            asset_key: AssetKey::binance_perp("live_main", "ETHUSDT"),
            position: PositionCore {
                side: PositionSide::Long,
                qty: 0.5,
                entry_price: 3200.0,
                break_even_price: Some(3202.56),
                entry_timestamp: 1_700_000_000_000,
                margin_used: 80.0,
                liquidation_price: Some(3050.0),
            },
            risk: PositionRiskState {
                initial_sl_price: Some(3150.0),
                confirmed_sl_price: Some(3180.0),
                confirmed_tp_price: None,
                highest_favorable_price: 3240.0,
                peak_timestamp: 1_700_000_300_000,
                opening_playbook_tag: Some("TrendPB".to_string()),
            },
            exchange_refs: ExchangeOrderRefs {
                broker_position_id: None,
                sl_order_id: Some("99887766".to_string()),
                tp_order_id: None,
                sl_client_order_id: Some("helios_sl_1".to_string()),
                tp_client_order_id: None,
                extra_refs_json: None,
            },
        };

        let json = serde_json::to_string(&pos).expect("serialize ActivePosition");
        let parsed: ActivePosition =
            serde_json::from_str(&json).expect("deserialize ActivePosition");
        assert_eq!(parsed, pos);
    }
}

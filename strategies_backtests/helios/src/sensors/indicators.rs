// strategies_backtests/helios/src/sensors/indicators.rs

use std::sync::Arc;
use ferro_trade::strategy::TickContext;

/// Tính chênh lệch dòng tiền chủ động (Orderflow Imbalance) trong dải `[-1.0, +1.0]` tại 1 nến:
/// `(2 * TakerBuyVolume - Volume) / Volume = (TakerBuy - TakerSell) / TotalVolume`.
/// - Trả về `f64::NAN` trung thực nếu thiếu `TakerBuyVolume` (Forex / dữ liệu cũ), `NaN`, âm hoặc `Volume <= 1e-12`.
/// - Tuyệt đối không pha tạp hình học nến (`CLV`) để giữ trong sạch tầng `Sensors`.
#[inline]
pub fn compute_orderflow_imbalance_point(vol: f64, taker_buy_vol: Option<f64>) -> f64 {
    let Some(tbv) = taker_buy_vol.filter(|v| v.is_finite() && *v >= 0.0) else {
        return f64::NAN;
    };
    if !vol.is_finite() || vol <= 1e-12 {
        return f64::NAN;
    }
    ((2.0 * tbv - vol) / vol).clamp(-1.0, 1.0)
}

/// [LEVEL 1: RAW SENSORS]
/// Chứa các con trỏ dữ liệu thô (Raw Indicators) lấy trực tiếp từ Factory.
/// Đây là "Đôi mắt" của Helios V3.3, được trang bị hệ thống Cảm biến Độc lập Per-Playbook.
#[derive(Clone, Debug, Default)]
pub struct HeliosSensors {
    // --- Raw Price & Volume Data ---
    pub closes: Arc<Vec<f64>>, 
    pub highs: Arc<Vec<f64>>,
    pub lows: Arc<Vec<f64>>,
    pub volumes: Arc<Vec<f64>>,

    // --- Pure Market Microstructure Orderflow (Chặng 0 & 2A) ---
    /// Chênh lệch dòng tiền mua/bán chủ động `[-1.0, +1.0]` khởi tạo 1 lần tại `init()`.
    /// Giữ rỗng trên Forex / dữ liệu không có `TakerBuyVolume` (không pha tạp `CLV`).
    pub orderflow_imbalance: Arc<Vec<f64>>,
    /// Đánh dấu `SensorManager::init_sensors` đã kiểm tra cột `"TakerBuyVolume"` 1 lần lúc `init()`
    /// để vòng lặp `next()` trên Forex thoát sớm `O(1)` mà không phải tra `HashMap` mỗi nến.
    pub orderflow_initialized: bool,

    // --- Environment & Chaos ---
    pub natr: Arc<Vec<f64>>,
    pub micro_natr: Arc<Vec<f64>>,
    pub chaos_ratio: Arc<Vec<f64>>,
    pub efficiency_ratio: Arc<Vec<f64>>,
    pub mfi: Arc<Vec<f64>>,
    pub z_score: Arc<Vec<f64>>,
    pub vol_z_score: Arc<Vec<f64>>,
    
    // --- Trend & Regime (ADX / DI & KAMA Midline) ---
    pub adx: Arc<Vec<f64>>,
    pub pdi: Arc<Vec<f64>>,
    pub mdi: Arc<Vec<f64>>,
    pub kama_mid: Arc<Vec<f64>>,
    
    // --- Volatility & Squeeze ---
    pub bb_upper: Arc<Vec<f64>>,
    pub bb_middle: Arc<Vec<f64>>,
    pub bb_middle_slope_adj: Arc<Vec<f64>>,
    pub bb_lower: Arc<Vec<f64>>,
    pub kc_upper: Arc<Vec<f64>>,
    pub kc_lower: Arc<Vec<f64>>,
    pub bb_mom_upper: Arc<Vec<f64>>,
    pub bb_mom_lower: Arc<Vec<f64>>,

    // --- Dedicated Per-Playbook RSI Sensors ---
    pub rsi_trend: Arc<Vec<f64>>,
    pub rsi_reversal: Arc<Vec<f64>>,
    pub rsi_anomaly: Arc<Vec<f64>>,
    
    // --- Dedicated Per-Playbook Stochastic Sensors ---
    pub stoch_trend_k: Arc<Vec<f64>>,
    pub stoch_trend_d: Arc<Vec<f64>>,
    pub stoch_range_k: Arc<Vec<f64>>,
    pub stoch_range_d: Arc<Vec<f64>>,
    
    // --- Absorption Sensor (VWMA & Volume SMA) ---
    pub vwma: Arc<Vec<f64>>,
    pub vol_sma: Arc<Vec<f64>>,
    
    // --- MACD Sensors ---
    pub macd_main: Arc<Vec<f64>>,
    pub macd_signal: Arc<Vec<f64>>,
    pub macd_hist: Arc<Vec<f64>>,
    pub stoch_k: Arc<Vec<f64>>,
    
    // --- Risk & Execution ---
    pub atr_sl: Arc<Vec<f64>>,

    // --- Dow Structure & Micro CMO (TODO-AUDIT-NEW-52) ---
    pub dow_floor: Arc<Vec<f64>>,
    pub dow_ceiling: Arc<Vec<f64>>,
    pub cmo_micro: Arc<Vec<f64>>,

    // --- Orthogonal Wave Sensors (TODO-AUDIT-NEW-179 & TODO-AUDIT-NEW-180) ---
    pub impulse_floor: Arc<Vec<f64>>,
    pub impulse_ceiling: Arc<Vec<f64>>,
    pub cmo_trend_wave: Arc<Vec<f64>>,
    pub cmf_trend: Arc<Vec<f64>>,
}

impl HeliosSensors {
    /// Đọc áp lực mua/bán chủ động thuần túy `[-1.0, +1.0]` tại nến `i` với chi phí `O(1)`:
    /// 1. Nếu `orderflow_imbalance` đã được nạp trong `init()` (Crypto): đọc trực tiếp từ mảng.
    /// 2. Nếu `init()` đã chạy (`orderflow_initialized == true`) nhưng không có `TakerBuyVolume` (Forex / dữ liệu cũ):
    ///    trả ngay `f64::NAN` ở `O(1)` mà không phải tra `HashMap` trong vòng lặp `next()`.
    /// 3. Chỉ khi ở môi trường Mock Unit Test (`orderflow_initialized == false`, chưa chạy `init()`):
    ///    mới tra dự phòng từ `tick.data_view.raw_cache().custom_columns.get("TakerBuyVolume")`.
    #[inline]
    pub fn orderflow_imbalance_or(&self, i: usize, tick: &TickContext) -> f64 {
        if let Some(&val) = self.orderflow_imbalance.get(i) {
            return val;
        }
        if self.orderflow_initialized || !self.orderflow_imbalance.is_empty() {
            return f64::NAN;
        }
        let tbv = tick
            .data_view
            .raw_cache()
            .custom_columns
            .get("TakerBuyVolume")
            .and_then(|v| v.get(i).copied());
        let vol = tick.volumes().get(i).copied().unwrap_or(f64::NAN);
        compute_orderflow_imbalance_point(vol, tbv)
    }
}

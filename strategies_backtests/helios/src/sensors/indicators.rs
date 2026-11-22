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
/// Đây là "Đôi mắt" của Helios V3.3, với 3 trục Vĩ mô đồng khung trực giao & cụm Vi mô tách bạch.
#[derive(Clone, Debug)]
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

    // --- Macro Environment & Chaos (đồng trục NAtrParams: 15m..4h) ---
    pub natr: Arc<Vec<f64>>,
    pub chaos_ratio: Arc<Vec<f64>>,
    /// Kaufman Efficiency Ratio đồng khung & chu kỳ với `natr`/`chaos_ratio` cho `chaos_index` (Chặng 4A PA B)
    pub chaos_er: Arc<Vec<f64>>,

    // --- Micro Z-Scores ---
    pub z_score: Arc<Vec<f64>>,
    pub vol_z_score: Arc<Vec<f64>>,

    // --- Macro Trend & Regime (đồng trục AdxParams: 15m..4h) & KAMA Midline ---
    /// Kaufman Efficiency Ratio đồng khung & chu kỳ với `adx` phục vụ duy nhất `MacroRegime::Trending` (Chặng 4A PA 5E)
    pub efficiency_ratio: Arc<Vec<f64>>,
    pub adx: Arc<Vec<f64>>,
    pub pdi: Arc<Vec<f64>>,
    pub mdi: Arc<Vec<f64>>,
    pub kama_mid: Arc<Vec<f64>>,

    // --- Volatility & Squeeze (đồng trục BbandsParams: 5m..4h) ---
    pub bb_upper: Arc<Vec<f64>>,
    pub bb_middle: Arc<Vec<f64>>,
    pub bb_lower: Arc<Vec<f64>>,
    /// ATR đồng khung & chu kỳ với `bbands` thay thế hoàn toàn `KeltnerChannel` khi tính `squeeze_intensity` (Chặng 4A PA 3B+)
    pub bb_atr: Arc<Vec<f64>>,
    /// Độ lệch chuẩn `nbdev` đã dùng để sinh ra `bb_upper/bb_lower` (gắn liền 1:1 tránh lệch khi hot-swap DNA)
    pub bb_nbdev: f64,
    pub bb_mom_upper: Arc<Vec<f64>>,
    pub bb_mom_lower: Arc<Vec<f64>>,

    // --- Absorption Sensor (Volume SMA) ---
    pub vol_sma: Arc<Vec<f64>>,

    // --- Risk & Execution (Micro ATR Ruler: 1m..5m) ---
    pub atr_sl: Arc<Vec<f64>>,
}

impl Default for HeliosSensors {
    fn default() -> Self {
        Self {
            closes: Arc::default(),
            highs: Arc::default(),
            lows: Arc::default(),
            volumes: Arc::default(),
            orderflow_imbalance: Arc::default(),
            orderflow_initialized: false,
            natr: Arc::default(),
            chaos_ratio: Arc::default(),
            chaos_er: Arc::default(),
            z_score: Arc::default(),
            vol_z_score: Arc::default(),
            efficiency_ratio: Arc::default(),
            adx: Arc::default(),
            pdi: Arc::default(),
            mdi: Arc::default(),
            kama_mid: Arc::default(),
            bb_upper: Arc::default(),
            bb_middle: Arc::default(),
            bb_lower: Arc::default(),
            bb_atr: Arc::default(),
            bb_nbdev: 2.0,
            bb_mom_upper: Arc::default(),
            bb_mom_lower: Arc::default(),
            vol_sma: Arc::default(),
            atr_sl: Arc::default(),
        }
    }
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

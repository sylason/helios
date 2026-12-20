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

/// Suy luận khoảng thời gian của 1 thanh nến cơ sở (tính bằng giây) từ mảng `datetime` (nanoseconds):
/// - Quét tối đa 256 cặp liên tiếp để gom tối đa 31 khoảng cách dương `>= 1s` (`1_000_000_000 ns`) trên stack (0 Heap).
/// - Lấy trung vị (`median`) để miễn nhiễm cả khoảng trống nghỉ cuối tuần lẫn 1 vài dòng timestamp nhiễu/lỗi nhỏ.
/// - Trả mặc định `60.0` giây (`1m`) khi không có khoảng cách hợp lệ (VD mock unit test đặt `datetime = 0`).
pub fn infer_base_bar_secs(datetimes: &[i64]) -> f64 {
    const NS_PER_SEC: i64 = 1_000_000_000;
    const MAX_SAMPLES: usize = 31;
    let limit = datetimes.len().min(256);
    if limit < 2 {
        return 60.0;
    }

    let mut deltas = [0i64; MAX_SAMPLES];
    let mut count = 0usize;
    for k in 1..limit {
        let dt = datetimes[k].saturating_sub(datetimes[k - 1]);
        if dt >= NS_PER_SEC {
            deltas[count] = dt;
            count += 1;
            if count == MAX_SAMPLES {
                break;
            }
        }
    }

    if count == 0 {
        return 60.0;
    }

    let valid = &mut deltas[..count];
    valid.sort_unstable();
    let median_ns = valid[count / 2];
    ((median_ns as f64) / (NS_PER_SEC as f64)).max(1.0)
}

/// [LEVEL 1: RAW SENSORS]
/// Chứa các con trỏ dữ liệu thô (Raw Indicators) lấy trực tiếp từ Factory.
/// Đây là "Đôi mắt" của Helios V3.4 (PA A1.5, Bước 1 A+ & Bước 2 G-Clean 3):
/// - Vĩ mô đồng khung `macro_timeframe` (`natr`, `trend_slope`, `trend_atr`, `efficiency_ratio`, `kama_trend` + `kama_trend_atr`, `kama_reversal` + `kama_reversal_atr`).
/// - Vi mô `MicroChaos` chạy trực tiếp trên khung `Base` (thuần 3 mảng OHLC: `micro_chaos_atr_short`, `micro_chaos_atr_long`, `micro_chaos_er`).
/// - Tách đôi độc lập `atr_sl` (Tầng Risk, khung `base_tf` làm fallback tối thiểu) vs `atr_signal` (Tầng Tín Hiệu, khung `base_tf`), và `z_score_trend` vs `z_score_reversal`.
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

    // --- Macro Environment (đồng khung `macro_timeframe`) ---
    pub natr: Arc<Vec<f64>>,

    // --- MicroChaos Vi Mô (thuần 3 mảng OHLC trên khung `Base`, 1 gen `micro_chaos.period`) ---
    pub micro_chaos_atr_short: Arc<Vec<f64>>,
    pub micro_chaos_atr_long: Arc<Vec<f64>>,
    pub micro_chaos_er: Arc<Vec<f64>>,

    // --- Micro Z-Scores (trên khung `Base`, tách riêng TrendPB vs ClimaxReversal) ---
    pub z_score_trend: Arc<Vec<f64>>,
    pub z_score_reversal: Arc<Vec<f64>>,
    pub vol_z_score: Arc<Vec<f64>>,

    // --- Macro SingleEMA + Choppiness (đồng khung `macro_timeframe`, MTF closed-bar) ---
    pub ema_fast_macro: Arc<Vec<f64>>,
    pub ema_slow_macro: Arc<Vec<f64>>,
    /// Choppiness Index (14) MTF closed-bar trên `macro_timeframe` lọc thị trường đi ngang về `Neutral`
    pub chop_macro: Arc<Vec<f64>>,

    // --- Macro Trend & Regime cũ (G-Clean 3, tạm cô lập Sprint 4+) ---
    /// Kaufman Efficiency Ratio đồng khung & chu kỳ với `trend` phục vụ phân loại `MacroRegime::Trending`
    pub efficiency_ratio: Arc<Vec<f64>>,
    /// Độ dốc hồi quy tuyến tính (LinReg Slope) trên `macro_timeframe` với chu kỳ `trend.period`
    pub trend_slope: Arc<Vec<f64>>,
    /// ATR trên `macro_timeframe` đồng chu kỳ `trend.period` dùng chuẩn hóa `trend_slope / trend_atr`
    pub trend_atr: Arc<Vec<f64>>,

    // --- Gatekeeper V2.1 Coherent Macro Horizon (độc lập 100% với `macro_timeframe`, EXP 13F) ---
    /// Rolling Choppiness Index trên `horizon_hours` (gạch nội bộ `(H/12)` kẹp `15m..60m`)
    pub macro_choppiness: Arc<Vec<f64>>,
    /// Coherent signed Efficiency Ratio trên toàn tầm nhìn `horizon_hours`
    pub macro_er: Arc<Vec<f64>>,
    /// Exponential Signed Efficiency (`D5_ExpER`, 0 Boxcar Echo, kẹp gap cuối tuần)
    pub macro_exp_er: Arc<Vec<f64>>,
    /// Tổng độ dốc hồi quy tuyến tính qua `horizon_hours` (nối gap mượt)
    pub macro_linreg_slope: Arc<Vec<f64>>,
    /// ATR riêng của Gatekeeper V2.1 theo `gk_block_bars` (`DT-V21-01`, không mượn `trend_atr` của `macro_timeframe`)
    pub macro_gk_atr: Arc<Vec<f64>>,
    /// Đỉnh hộp Donchian `horizon_hours` nến quá khứ (dịch 1 nến, zero look-ahead) phục vụ `PA_A_FastEscape`
    pub macro_box_hi: Arc<Vec<f64>>,
    /// Đáy hộp Donchian `horizon_hours` nến quá khứ (dịch 1 nến, zero look-ahead) phục vụ `PA_A_FastEscape`
    pub macro_box_lo: Arc<Vec<f64>>,

    // --- Gatekeeper V3 (`DualER` 2-State + `SuperTrend` 1-Stream Closed-Bar Gap-Rebased) ---
    /// Signed FIR Efficiency Ratio chậm trên tầm nhìn `horizon_hours` (đã nối gap Forex 48h)
    pub gk_er_slow: Arc<Vec<f64>>,
    /// Signed FIR Efficiency Ratio nhanh trên tầm nhìn `horizon_hours / 4` (đã nối gap Forex 48h)
    pub gk_er_fast: Arc<Vec<f64>>,
    /// Hướng `SuperTrend` 1 luồng nến đóng `dir_block_tf` (`+1` Bull / `-1` Bear / `0` warmup)
    pub gk_st_dir: Arc<Vec<i8>>,
    /// Đường chặn `SuperTrend` thật (đã cộng bù `cum_shift` về giá gốc trên Forex) phục vụ `visual_report.rs`
    pub gk_st_line: Arc<Vec<f64>>,

    // --- Macro KAMA Midlines & Đồng Khung KAMA ATR (0 Gen DNA, tách riêng Trend vs Reversal) ---
    pub kama_trend: Arc<Vec<f64>>,
    pub kama_trend_atr: Arc<Vec<f64>>,
    pub kama_reversal: Arc<Vec<f64>>,
    pub kama_reversal_atr: Arc<Vec<f64>>,

    // --- Volatility & Squeeze (đồng trục BbandsParams) ---
    pub bb_upper: Arc<Vec<f64>>,
    pub bb_middle: Arc<Vec<f64>>,
    pub bb_lower: Arc<Vec<f64>>,
    /// ATR đồng khung & chu kỳ với `bbands` tính `squeeze_intensity` trực giao
    pub bb_atr: Arc<Vec<f64>>,
    /// Độ lệch chuẩn `nbdev` đã dùng để sinh ra `bb_upper/bb_lower` (gắn liền 1:1 tránh lệch khi hot-swap DNA)
    pub bb_nbdev: f64,
    pub bb_mom_upper: Arc<Vec<f64>>,
    pub bb_mom_middle: Arc<Vec<f64>>,
    pub bb_mom_lower: Arc<Vec<f64>>,
    /// ATR đồng khung & chu kỳ với `bbands_momentum` để tính `prior_mom_squeeze` & `SL_Ceiling` tại O(1)
    pub bb_mom_atr: Arc<Vec<f64>>,
    /// Độ lệch chuẩn `nbdev` đã dùng để sinh ra `bb_mom_upper/bb_mom_lower` (cố định 2.0 ở V2)
    pub bb_mom_nbdev: f64,
    // --- Kênh Donchian nến đóng dịch `k - 1` & Volume LogZ vi mô cho MomentumIgnition V2 / PA 1 ---
    pub donchian_prev_u: Arc<Vec<f64>>,
    pub donchian_prev_l: Arc<Vec<f64>>,
    pub mom_micro_close: Arc<Vec<f64>>,
    /// CLV nến đóng đồng pha `mom_tf` (`[-1.0, +1.0]`, 0 look-ahead) lọc nến rút râu quét giả
    pub mom_micro_clv: Arc<Vec<f64>>,
    pub mom_bar_seq: Arc<Vec<f64>>,
    pub vol_z_micro: Arc<Vec<f64>>,

    // --- Volume Baseline (trên khung `Base`, nhận diện sàn 0-vol & phạt mềm `vol_pen`) ---
    pub vol_sma: Arc<Vec<f64>>,

    // --- Tách Đôi Độc Lập ATR Risk vs ATR Tín Hiệu ---
    /// 🛡️ Thước ATR độc quyền 100% cho Tầng Risk (SL buffer, fallback SL, Trailing SL, Anti-Spam)
    pub atr_sl: Arc<Vec<f64>>,
    /// 🎯 Thước ATR độc quyền 100% cho Tầng Tín Hiệu (`RegCLV`, `climax_range`, `max_breakout_extension`, hộp `RangeOsc`, phòng nén `Absorption`)
    pub atr_signal: Arc<Vec<f64>>,

    // --- Base Timeframe Metadata (tính 1 lần ở init() -> O(1) tại next()) ---
    /// Thời lượng 1 cây nến dữ liệu cơ sở tính bằng giây (`60.0` cho `1m`, `300.0` cho `5m`, ...).
    /// Giá trị `0.0` biểu thị mock test chưa chạy `init()` -> `base_bar_secs_or` tự suy luận dự phòng.
    pub base_bar_secs: f64,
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
            micro_chaos_atr_short: Arc::default(),
            micro_chaos_atr_long: Arc::default(),
            micro_chaos_er: Arc::default(),
            z_score_trend: Arc::default(),
            z_score_reversal: Arc::default(),
            vol_z_score: Arc::default(),
            ema_fast_macro: Arc::default(),
            ema_slow_macro: Arc::default(),
            chop_macro: Arc::default(),
            efficiency_ratio: Arc::default(),
            trend_slope: Arc::default(),
            trend_atr: Arc::default(),
            macro_choppiness: Arc::default(),
            macro_er: Arc::default(),
            macro_exp_er: Arc::default(),
            macro_linreg_slope: Arc::default(),
            macro_gk_atr: Arc::default(),
            macro_box_hi: Arc::default(),
            macro_box_lo: Arc::default(),
            gk_er_slow: Arc::default(),
            gk_er_fast: Arc::default(),
            gk_st_dir: Arc::default(),
            gk_st_line: Arc::default(),
            kama_trend: Arc::default(),
            kama_trend_atr: Arc::default(),
            kama_reversal: Arc::default(),
            kama_reversal_atr: Arc::default(),
            bb_upper: Arc::default(),
            bb_middle: Arc::default(),
            bb_lower: Arc::default(),
            bb_atr: Arc::default(),
            bb_nbdev: 2.0,
            bb_mom_upper: Arc::default(),
            bb_mom_middle: Arc::default(),
            bb_mom_lower: Arc::default(),
            bb_mom_atr: Arc::default(),
            bb_mom_nbdev: 2.0,
            donchian_prev_u: Arc::default(),
            donchian_prev_l: Arc::default(),
            mom_micro_close: Arc::default(),
            mom_micro_clv: Arc::default(),
            mom_bar_seq: Arc::default(),
            vol_z_micro: Arc::default(),
            vol_sma: Arc::default(),
            atr_sl: Arc::default(),
            atr_signal: Arc::default(),
            base_bar_secs: 0.0,
        }
    }
}

impl HeliosSensors {
    /// Trả về thời lượng 1 cây nến cơ sở (giây) ở chi phí `O(1)` nếu đã nạp trong `init()`,
    /// hoặc tự suy luận dự phòng từ `datetime` trong môi trường Mock Unit Test.
    #[inline]
    pub fn base_bar_secs_or(&self, tick: &TickContext) -> f64 {
        if self.base_bar_secs.is_finite() && self.base_bar_secs >= 1.0 {
            return self.base_bar_secs;
        }
        infer_base_bar_secs(&tick.data_view.raw_cache().datetime)
    }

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

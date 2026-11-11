// strategies_backtests/helios/src/sensors/mod.rs
pub mod indicators;
pub mod normalizer;

pub use indicators::*;
pub use normalizer::*;

use std::sync::Arc;
use ferro_trade::strategy::InitContext;
use ferro_trade::data::Timeframe;
use ferro_trade::indicators::factory::BulkIndicatorFactory;
use crate::strategy::core_v3::config::IndicatorsConfig;

/// [SENSOR MANAGER]
/// Quản lý việc kiểm định chu kỳ chỉ báo (fail-fast) và nạp toàn bộ cảm biến MTF từ `InitContext`.
pub struct SensorManager;

impl SensorManager {
    /// Kiểm định và nạp các cảm biến thô từ ngữ cảnh khởi tạo chiến lược
    pub fn init_sensors(ctx: &mut InitContext, ind: &IndicatorsConfig) -> HeliosSensors {
        // 🛡️ [TODO-AUDIT-NEW-57 / H-MOD-07]: Khử bỏ Silent Abort, áp dụng Fail-Fast dứt khoát
        let is_zero_period = ind.natr.period == 0 || ind.micro_natr.period == 0 ||
            ind.mfi.period == 0 || ind.kama.short_period == 0 || ind.kama.long_period == 0 ||
            ind.adx.period == 0 || ind.bbands.period == 0 || ind.bbands_momentum.period == 0 || ind.atr.period == 0 ||
            ind.vol_ma.period == 0 || ind.vwma.period == 0 ||
            ind.price_z_score.lookback == 0 || ind.vol_z_score.lookback == 0 ||
            ind.rsi_trend.period == 0 || ind.rsi_reversal.period == 0 || ind.rsi_momentum.period == 0 ||
            ind.stoch_trend.period == 0 || ind.stoch_trend.k_period == 0 || ind.stoch_trend.d_period == 0 ||
            ind.stoch_range.period == 0 || ind.stoch_range.k_period == 0 || ind.stoch_range.d_period == 0 ||
            ind.dow_structure.period == 0 || ind.cmo_micro.period == 0;

        if is_zero_period {
            tracing::error!(
                "🚨 [HELIOS V3 FATAL] Critical indicator period/lookback is 0 in init()! \
                NATR: {}, MicroNATR: {}, MFI: {}, KAMA: ({},{}), ADX: {}, BB: {}, ATR: {}, VolMA: {}, VWMA: {}, \
                PriceZ: {}, VolZ: {}, RSI: (T:{},R:{},M:{}), StochTrend: ({},{},{}), StochRange: ({},{},{})",
                ind.natr.period, ind.micro_natr.period, ind.mfi.period, ind.kama.short_period, ind.kama.long_period,
                ind.adx.period, ind.bbands.period, ind.atr.period, ind.vol_ma.period, ind.vwma.period,
                ind.price_z_score.lookback, ind.vol_z_score.lookback, ind.rsi_trend.period, ind.rsi_reversal.period,
                ind.rsi_momentum.period, ind.stoch_trend.period, ind.stoch_trend.k_period, ind.stoch_trend.d_period,
                ind.stoch_range.period, ind.stoch_range.k_period, ind.stoch_range.d_period
            );
            panic!("🚨 [HELIOS V3 FATAL] Critical indicator period is 0 in init(). Aborting to prevent silent zero-trade failure!");
        }

        let mut s = HeliosSensors::default();
        
        s.closes = ctx.closes().clone();
        s.highs = ctx.highs().clone();
        s.lows = ctx.lows().clone();
        s.volumes = ctx.volumes().clone();

        s.natr = ctx.natr(ind.natr.timeframe, "NATR", ind.natr.period);
        s.micro_natr = ctx.natr(ind.micro_natr.timeframe, "NATR_Micro", ind.micro_natr.period);
        s.chaos_ratio = ctx.chaos_ratio(ind.natr.timeframe, "ChaosRatio", ind.natr.period);
        s.efficiency_ratio = ctx.efficiency_ratio(ind.kama.timeframe, "ER", ind.kama.short_period);

        let (mfi, _tp, _mf, _pmf, _nmf) = ctx.mfi(ind.mfi.timeframe, "MFI", ind.mfi.period);
        s.mfi = mfi;

        let (adx, _pdi, _mdi, _adxr) = ctx.adx(ind.adx.timeframe, "ADX", ind.adx.period);
        s.adx = adx;

        s.kama_mid = ctx.kama(ind.kama.timeframe, "KAMA", ind.kama.short_period, 2, ind.kama.long_period);
        
        // 🛡️ TASK-NEW-26: Chuẩn hóa bằng chu kỳ tự thân của KAMA (short_period), triệt tiêu ô nhiễm từ Stop Loss vi mô (ind.atr.period)
        let (_k_slope, k_slope_adj) = ctx.kama_slope(
            ind.kama.timeframe, "KAMA_Slope", 
            ind.kama.short_period, 2, ind.kama.long_period, 
            ind.kama.short_period, ind.kama.short_period
        );
        s.kama_slope_adj = k_slope_adj;

        let (bb_u, bb_m, bb_l, _bb_w, _bb_wp, _bb_sw, _bb_sq) = ctx.bbands(ind.bbands.timeframe, "BB", ind.bbands.period, ind.bbands.nbdev);
        s.bb_upper = bb_u;
        s.bb_middle = bb_m;
        s.bb_lower = bb_l;

        let (bb_mom_u, _, bb_mom_l, ..) = ctx.bbands(
            ind.bbands_momentum.timeframe, 
            "BB_Mom", 
            ind.bbands_momentum.period, 
            ind.bbands_momentum.nbdev
        );
        s.bb_mom_upper = bb_mom_u;
        s.bb_mom_lower = bb_mom_l;

        // 🛡️ TASK-MAT-05: Khóa cứng đồng bộ 100% Timeframe của Keltner Channel theo Bollinger Bands (Serde-Safe)
        let (kc_u, _kc_m, kc_l) = ctx.keltner(
            ind.bbands.timeframe, 
            "KC", 
            ind.keltner.period as u32, 
            ind.keltner.multiplier, 
            ind.keltner.ma_type.clone()
        );
        s.kc_upper = kc_u;
        s.kc_lower = kc_l;

        // DEDICATED PER-PLAYBOOK RSI SENSORS
        let (rsi_t, _, _) = ctx.rsi(ind.rsi_trend.timeframe, "RSI_Trend", ind.rsi_trend.period);
        s.rsi_trend = rsi_t;

        let (rsi_r, _, _) = ctx.rsi(ind.rsi_reversal.timeframe, "RSI_Rev", ind.rsi_reversal.period);
        s.rsi_reversal = rsi_r;

        let (rsi_m, _, _) = ctx.rsi(ind.rsi_momentum.timeframe, "RSI_Mom", ind.rsi_momentum.period);
        s.rsi_momentum = rsi_m;

        // DEDICATED PER-PLAYBOOK STOCHASTIC SENSORS
        let (st_t_k, st_t_d, _, _, _) = ctx.stoch(
            ind.stoch_trend.timeframe, "STOCH_Trend", 
            ind.stoch_trend.period as u32, 
            ind.stoch_trend.k_period as u32, ind.stoch_trend.k_ma_type.clone(),
            ind.stoch_trend.d_period as u32, ind.stoch_trend.d_ma_type.clone(),
            ind.stoch_trend.zone
        );
        s.stoch_trend_k = st_t_k;
        s.stoch_trend_d = st_t_d;

        // 🎯 [TODO-AUDIT-H-03] Kích hoạt cảm biến Stochastic cho RangeOscScanner
        let (st_r_k, st_r_d, _, _, _) = ctx.stoch(
            ind.stoch_range.timeframe, "STOCH_Range", 
            ind.stoch_range.period as u32, 
            ind.stoch_range.k_period as u32, ind.stoch_range.k_ma_type.clone(),
            ind.stoch_range.d_period as u32, ind.stoch_range.d_ma_type.clone(),
            ind.stoch_range.zone
        );
        s.stoch_range_k = st_r_k;
        s.stoch_range_d = st_r_d;

        // ABSORPTION VWMA SENSOR
        s.vwma = ctx.vwma(ind.vwma.timeframe, "VWMA", ind.vwma.period);
        s.vol_sma = ctx.volume_sma(ind.vol_ma.timeframe, "VolSMA", ind.vol_ma.period);
        s.z_score = ctx.z_score(ind.price_z_score.timeframe, "PriceZScore", ind.price_z_score.lookback);
        s.vol_z_score = ctx.z_score_volume(ind.vol_z_score.timeframe, "VolZScore", ind.vol_z_score.lookback);
        s.atr_sl = ctx.atr(ind.atr.timeframe, "ATR_SL", ind.atr.period);

        // 🏛️ [TODO-AUDIT-NEW-52] Kênh cấu trúc đỉnh/đáy bậc thang Dow Theory & CMO Vi mô
        let (dow_floor, dow_ceiling) = ctx.dow_structure(
            ind.dow_structure.timeframe,
            "DowStructure",
            ind.dow_structure.period,
        );
        s.dow_floor = dow_floor;
        s.dow_ceiling = dow_ceiling;

        s.cmo_micro = ctx.cmo(
            Timeframe::T1m,
            "CmoMicro",
            ind.cmo_micro.period,
        );

        // 🌊 [TODO-AUDIT-NEW-179 & NEW-180] Cảm biến sóng trực giao: Impulse Wave, CMO Trend Wave, CMF Trend
        let (imp_floor, imp_ceiling) = ctx.dow_structure(
            ind.impulse_wave.timeframe,
            "ImpulseWave",
            ind.impulse_wave.period,
        );
        s.impulse_floor = imp_floor;
        s.impulse_ceiling = imp_ceiling;

        s.cmo_trend_wave = ctx.cmo(
            ind.cmo_trend_wave.timeframe,
            "CmoTrendWave",
            ind.cmo_trend_wave.period,
        );

        s.cmf_trend = ctx.cmf(
            ind.cmf_trend.timeframe,
            "CmfTrend",
            ind.cmf_trend.period,
        );

        // 🛡️ FLAW-REG.10 & TODO-AUDIT-NEW-37: Tính độ dốc chuẩn hóa của trục giữa Bollinger Bands (SMA 20) qua ATR
        let k_bars = ind.bbands.timeframe.to_minutes().max(1) as usize;
        let bb_m_len = s.bb_middle.len();
        let mut bb_slope = Vec::with_capacity(bb_m_len);
        for idx in 0..bb_m_len {
            if idx < k_bars {
                bb_slope.push(0.0);
            } else {
                let m_curr = s.bb_middle[idx];
                let m_prev = s.bb_middle[idx - k_bars];
                let atr = if idx < s.atr_sl.len() { s.atr_sl[idx].max(1e-5) } else { 1.0 };
                if m_curr.is_nan() || m_prev.is_nan() || atr.is_nan() {
                    bb_slope.push(0.0);
                } else {
                    let raw_slope = (m_curr - m_prev) / (k_bars as f64 * atr);
                    bb_slope.push(raw_slope.clamp(-2.0, 2.0));
                }
            }
        }
        s.bb_middle_slope_adj = Arc::new(bb_slope);

        s
    }
}

// strategies_backtests/helios/src/sensors/mod.rs
pub mod indicators;
pub mod normalizer;

pub use indicators::*;
pub use normalizer::*;

#[cfg(test)]
use std::sync::Arc;
use ferro_trade::data::Timeframe;
use ferro_trade::strategy::InitContext;
use ferro_trade::indicators::factory::BulkIndicatorFactory;
use crate::config::IndicatorsConfig;

/// [SENSOR MANAGER]
/// Quản lý việc kiểm định chu kỳ chỉ báo (fail-fast) và nạp toàn bộ cảm biến MTF từ `InitContext`.
/// Thuần Tầng 1 OHLCV: không trộn ma sát phí hay logic Tầng 2 (`MarketMatrixV3`).
pub struct SensorManager;

impl SensorManager {
    /// Kiểm định và nạp các cảm biến thô từ ngữ cảnh khởi tạo chiến lược
    pub fn init_sensors(ctx: &mut InitContext, ind: &IndicatorsConfig) -> HeliosSensors {
        // 🛡️ Khử bỏ Silent Abort, áp dụng Fail-Fast dứt khoát cho mọi chu kỳ chỉ báo
        let is_zero_period = ind.natr.period == 0
            || ind.kama_trend.short_period == 0
            || ind.kama_trend.long_period == 0
            || ind.kama_reversal.short_period == 0
            || ind.kama_reversal.long_period == 0
            || ind.adx.period == 0
            || ind.bbands.period == 0
            || ind.bbands_momentum.period == 0
            || ind.atr_sl.period == 0
            || ind.atr_signal.period == 0
            || ind.micro_chaos.period == 0
            || ind.vol_ma.period == 0
            || ind.price_z_trend.lookback == 0
            || ind.price_z_reversal.lookback == 0
            || ind.vol_z_score.lookback == 0;

        if is_zero_period {
            tracing::error!(
                "🚨 [HELIOS V3 FATAL] Critical indicator period/lookback is 0 in init()! \
                NATR: {}, KAMA_Trend: ({},{}), KAMA_Rev: ({},{}), ADX: {}, BB: {}, BB_Mom: {}, \
                ATR_SL: {}, ATR_Signal: {}, MicroChaos: {}, VolMA: {}, PriceZ_T: {}, PriceZ_R: {}, VolZ: {}",
                ind.natr.period,
                ind.kama_trend.short_period, ind.kama_trend.long_period,
                ind.kama_reversal.short_period, ind.kama_reversal.long_period,
                ind.adx.period, ind.bbands.period, ind.bbands_momentum.period,
                ind.atr_sl.period, ind.atr_signal.period, ind.micro_chaos.period,
                ind.vol_ma.period, ind.price_z_trend.lookback, ind.price_z_reversal.lookback,
                ind.vol_z_score.lookback
            );
            panic!("🚨 [HELIOS V3 FATAL] Critical indicator period is 0 in init(). Aborting to prevent silent zero-trade failure!");
        }

        if !ind.bbands.nbdev.is_finite()
            || ind.bbands.nbdev <= 0.0
            || !ind.bbands_momentum.nbdev.is_finite()
            || ind.bbands_momentum.nbdev <= 0.0
        {
            tracing::error!(
                "🚨 [HELIOS V3 FATAL] Invalid BBands nbdev in init()! BB: {}, BB_Mom: {}",
                ind.bbands.nbdev, ind.bbands_momentum.nbdev
            );
            panic!("🚨 [HELIOS V3 FATAL] Invalid BBands nbdev (non-finite or <= 0.0) in init()!");
        }

        let mut s = HeliosSensors::default();

        s.closes = ctx.closes().clone();
        s.highs = ctx.highs().clone();
        s.lows = ctx.lows().clone();
        s.volumes = ctx.volumes().clone();
        s.base_bar_secs = infer_base_bar_secs(&ctx.raw_data.datetime);

        // [H-V3-25]: Bỏ hoàn toàn hardcode `Timeframe::T1m`, đọc khung cơ sở trực tiếp từ `raw_data.base_bar_ms()`.
        // Nếu khung cơ sở là khoảng tùy biến không nằm trong enum chuẩn, fallback `Timeframe::T1s` luôn <= `base_bar_ns`
        // nên `InitContext::compute_or_fetch_mtf_typed` chạy trực tiếp trên mảng raw gốc (0 resample thừa).
        let base_tf = Timeframe::from_ms_exact(ctx.raw_data.base_bar_ms()).unwrap_or(Timeframe::T1s);
        let macro_tf = ind.macro_timeframe;

        // 🚀 [CHẶNG 2A] Kiểm tra cột "TakerBuyVolume" 1 lần duy nhất tại init() trước vòng lặp next().
        // - Với Crypto (có TakerBuyVolume): tính sẵn toàn bộ chuỗi Orderflow Imbalance [-1.0, +1.0] và cache trong GlobalCache.
        // - Với Forex / dữ liệu lịch sử cũ (không có cột này): giữ vector rỗng (0 cấp phát RAM) và đánh dấu đã init.
        s.orderflow_initialized = true;
        if let Some(tbv_vec) = ctx.raw_data.custom_columns.get("TakerBuyVolume") {
            let volumes = &s.volumes;
            s.orderflow_imbalance = ctx.get_or_compute_custom_series("orderflow_imbalance", || {
                let mut imb = Vec::with_capacity(volumes.len());
                for (idx, &vol) in volumes.iter().enumerate() {
                    imb.push(compute_orderflow_imbalance_point(vol, tbv_vec.get(idx).copied()));
                }
                imb
            });
        }

        // =========================================================================
        // TẦNG VĨ MÔ ĐỒNG KHUNG `macro_timeframe` (PA A1.5 — 0 MACRO SPLIT-BRAIN)
        // =========================================================================
        // 1. Sàn kinh tế vĩ mô NATR
        s.natr = ctx.natr(macro_tf, "NATR", ind.natr.period);

        // 2. MacroRegime (ADX + ER đồng trục) & Directional Force
        s.efficiency_ratio = ctx.efficiency_ratio(macro_tf, "ER", ind.adx.period);
        let (adx, pdi, mdi) = ctx.adx(macro_tf, "ADX", ind.adx.period);
        s.adx = adx;
        s.pdi = pdi;
        s.mdi = mdi;

        // 3. KAMA Trend & KAMA Reversal độc lập + ATR đồng khung KAMA (0 gen DNA — [H-V3-17], [H-V3-20], [H-V3-22])
        s.kama_trend = ctx.kama(
            macro_tf,
            "KAMA_Trend",
            ind.kama_trend.short_period,
            2,
            ind.kama_trend.long_period,
        );
        s.kama_trend_atr = ctx.atr(macro_tf, "KAMA_Trend_ATR", ind.kama_trend.short_period);

        s.kama_reversal = ctx.kama(
            macro_tf,
            "KAMA_Rev",
            ind.kama_reversal.short_period,
            2,
            ind.kama_reversal.long_period,
        );
        s.kama_reversal_atr = ctx.atr(macro_tf, "KAMA_Rev_ATR", ind.kama_reversal.short_period);

        // =========================================================================
        // TẦNG VI MÔ (`MicroChaos` trên `base_tf` + Nén Chiến Thuật + Triggers)
        // =========================================================================
        // [H-V3-08]: MicroChaos Tầng 1 thuần OHLC trên khung `Base` (0 độ trễ MTF, 1 gen `period [3..12]`, nền dài `10 * period`)
        let mc_short = ind.micro_chaos.period.max(1);
        let mc_long = mc_short * 10;
        s.micro_chaos_atr_short = ctx.atr(base_tf, "MicroChaosATRShort", mc_short);
        s.micro_chaos_atr_long = ctx.atr(base_tf, "MicroChaosATRLong", mc_long);
        s.micro_chaos_er = ctx.efficiency_ratio(base_tf, "MicroChaosER", mc_short);

        // Trục Nén Chiến Thuật (BbandsParams): BBands + ATR đồng khung/chu kỳ + lưu gắn liền bb_nbdev
        let (bb_u, bb_m, bb_l) = ctx.bbands(ind.bbands.timeframe, "BB", ind.bbands.period, ind.bbands.nbdev);
        s.bb_upper = bb_u;
        s.bb_middle = bb_m;
        s.bb_lower = bb_l;
        s.bb_atr = ctx.atr(ind.bbands.timeframe, "ATR_BB", ind.bbands.period);
        s.bb_nbdev = ind.bbands.nbdev;

        // Dải Bollinger Vi Mô cho Momentum Ignition
        let (bb_mom_u, _, bb_mom_l) = ctx.bbands(
            ind.bbands_momentum.timeframe,
            "BB_Mom",
            ind.bbands_momentum.period,
            ind.bbands_momentum.nbdev,
        );
        s.bb_mom_upper = bb_mom_u;
        s.bb_mom_lower = bb_mom_l;
        s.bb_mom_atr = ctx.atr(ind.bbands_momentum.timeframe, "ATR_Mom", ind.bbands_momentum.period);
        s.bb_mom_nbdev = ind.bbands_momentum.nbdev;

        // Volume SMA & Z-Scores chạy realtime trên khung cơ sở `base_tf` (0 hardcode `T1m`)
        s.vol_sma = ctx.volume_sma(base_tf, "VolSMA", ind.vol_ma.period);
        s.z_score_trend = ctx.z_score(base_tf, "PriceZTrend", ind.price_z_trend.lookback);
        s.z_score_reversal = ctx.z_score(base_tf, "PriceZRev", ind.price_z_reversal.lookback);

        // Universal Guard (Forex 0-vol / Broker dummy const-vol): nếu toàn bộ chuỗi volume hằng số
        // (std == 0 -> z_score trả 100% NaN), KHÔNG đăng ký vào IndicatorManager để tránh kích hoạt
        // InfeasibleIndicator abort ở bar 0; giữ vector rỗng (0 cấp phát RAM -> scanner đọc NaN O(1)).
        let mut first_finite_vol: Option<f64> = None;
        let mut has_varying_volume = false;
        for &v in s.volumes.iter() {
            if v.is_finite() {
                match first_finite_vol {
                    None => first_finite_vol = Some(v),
                    Some(f) if (v - f).abs() > 0.0 => {
                        has_varying_volume = true;
                        break;
                    }
                    _ => {}
                }
            }
        }
        if has_varying_volume {
            s.vol_z_score = ctx.z_score_volume(base_tf, "VolZScore", ind.vol_z_score.lookback);
        }

        // Tách đôi độc lập thước ATR Risk (`atr_sl`) và thước ATR Tín Hiệu (`atr_signal`)
        s.atr_sl = ctx.atr(ind.atr_sl.timeframe, "ATR_SL", ind.atr_sl.period);
        s.atr_signal = ctx.atr(ind.atr_signal.timeframe, "ATR_Signal", ind.atr_signal.period);

        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::data::global_cache::{CacheConfig, GlobalCache};
    use ferro_trade::data::{DataView, RawDataCache};

    fn make_raw(n: usize, with_taker_buy: bool) -> RawDataCache {
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let datetime: Vec<i64> = (0..n).map(|i| start_ns + (i as i64) * 60_000_000_000).collect();
        let close: Vec<f64> = (0..n).map(|i| 100.0 + (i as f64) * 0.1).collect();
        let open = close.clone();
        let high: Vec<f64> = close.iter().map(|c| c + 0.5).collect();
        let low: Vec<f64> = close.iter().map(|c| c - 0.5).collect();
        let mut volume: Vec<f64> = (0..n).map(|i| 100.0 + (i % 17) as f64 * 10.0).collect();
        volume[0] = 0.0; // edge case Volume == 0 -> NaN

        let raw = RawDataCache::from_vectors(datetime, open, high, low, close, volume);
        if with_taker_buy {
            let mut tbv: Vec<f64> = (0..n).map(|i| 40.0 + (i % 13) as f64 * 8.0).collect();
            tbv[1] = f64::NAN; // edge case NaN
            tbv[2] = -5.0; // edge case âm -> NaN
            raw.with_custom_column("TakerBuyVolume", tbv)
        } else {
            raw
        }
    }

    #[test]
    fn test_orderflow_imbalance_cached_in_global_cache_and_parity() {
        let ind = IndicatorsConfig::default();

        // 1. Crypto (có cột TakerBuyVolume): kiểm tra parity 1:1 từng bit & dùng chung Arc trên GlobalCache
        let raw_crypto = make_raw(1200, true);
        let dv_crypto = DataView::new(raw_crypto.clone());
        let cache = GlobalCache::new(CacheConfig::default());

        let mut mgr1 = IndicatorManager::new();
        let mut ctx1 = InitContext {
            raw_data: &raw_crypto,
            data_view: &dv_crypto,
            cache: &cache,
            indicator_manager: &mut mgr1,
        };
        let s1 = SensorManager::init_sensors(&mut ctx1, &ind);

        let mut mgr2 = IndicatorManager::new();
        let mut ctx2 = InitContext {
            raw_data: &raw_crypto,
            data_view: &dv_crypto,
            cache: &cache,
            indicator_manager: &mut mgr2,
        };
        let s2 = SensorManager::init_sensors(&mut ctx2, &ind);

        assert!(s1.orderflow_initialized);
        assert!(s2.orderflow_initialized);
        assert!(
            Arc::ptr_eq(&s1.orderflow_imbalance, &s2.orderflow_imbalance),
            "Nhiều lần init_sensors trên cùng GlobalCache phải dùng chung đúng 1 Arc<Vec<f64>>!"
        );

        let tbv = raw_crypto.custom_columns.get("TakerBuyVolume").unwrap();
        assert_eq!(s1.orderflow_imbalance.len(), raw_crypto.volume.len());
        for (idx, (&vol, &got)) in raw_crypto.volume.iter().zip(s1.orderflow_imbalance.iter()).enumerate() {
            let expected = compute_orderflow_imbalance_point(vol, tbv.get(idx).copied());
            assert_eq!(
                got.to_bits(),
                expected.to_bits(),
                "Mismatch bit-for-bit tại bar {}",
                idx
            );
        }

        // 2. Forex (không có TakerBuyVolume): giữ rỗng (0 alloc) và orderflow_initialized = true
        let raw_fx = make_raw(1200, false);
        let dv_fx = DataView::new(raw_fx.clone());
        let cache_fx = GlobalCache::new(CacheConfig::default());
        let mut mgr_fx = IndicatorManager::new();
        let mut ctx_fx = InitContext {
            raw_data: &raw_fx,
            data_view: &dv_fx,
            cache: &cache_fx,
            indicator_manager: &mut mgr_fx,
        };
        let s_fx = SensorManager::init_sensors(&mut ctx_fx, &ind);
        assert!(s_fx.orderflow_initialized);
        assert!(s_fx.orderflow_imbalance.is_empty());
    }
}

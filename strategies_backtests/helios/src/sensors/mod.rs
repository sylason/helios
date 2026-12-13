// strategies_backtests/helios/src/sensors/mod.rs
pub mod indicators;
pub mod normalizer;

pub use indicators::*;
pub use normalizer::*;

#[cfg(test)]
use std::sync::Arc;
use ferro_trade::data::Timeframe;
use ferro_trade::strategy::InitContext;
use ferro_trade::indicators::factory::{BulkIndicatorFactory, RollingHorizonIndicatorFactory};
use crate::config::{IndicatorsConfig, MacroRegimeConfig};

/// Ánh xạ tất định khung neo vĩ mô cấp trên `anchor_tf = step_up_anchor_tf(macro_tf)`:
/// luôn thỏa `macro_tf < anchor_tf <= T6h` để vừa xác nhận đa khung vừa giữ warmup `< 40%` trên `40D`.
#[inline]
pub fn step_up_anchor_tf(macro_tf: Timeframe) -> Timeframe {
    match macro_tf {
        Timeframe::T15m => Timeframe::T1h,
        Timeframe::T30m => Timeframe::T2h,
        Timeframe::T1h => Timeframe::T4h,
        Timeframe::T2h | Timeframe::T3h | Timeframe::T4h => Timeframe::T6h,
        other if other < Timeframe::T15m => Timeframe::T1h,
        _ => Timeframe::T6h,
    }
}

/// [SENSOR MANAGER]
/// Quản lý việc kiểm định chu kỳ chỉ báo (fail-fast) và nạp toàn bộ cảm biến MTF từ `InitContext`.
/// Thuần Tầng 1 OHLCV: không trộn ma sát phí hay logic Tầng 2 (`MarketMatrixV3`).
pub struct SensorManager;

impl SensorManager {
    /// Kiểm định và nạp các cảm biến thô với `MacroRegimeConfig::default()` (wrapper cho unit test).
    pub fn init_sensors(ctx: &mut InitContext, ind: &IndicatorsConfig) -> HeliosSensors {
        Self::init_sensors_with_macro(ctx, ind, &MacroRegimeConfig::default())
    }

    /// Kiểm định và nạp các cảm biến thô từ ngữ cảnh khởi tạo chiến lược kèm `MacroRegimeConfig`.
    pub fn init_sensors_with_macro(
        ctx: &mut InitContext,
        ind: &IndicatorsConfig,
        macro_cfg: &MacroRegimeConfig,
    ) -> HeliosSensors {
        // 🛡️ Khử bỏ Silent Abort, áp dụng Fail-Fast dứt khoát cho mọi chu kỳ chỉ báo
        let is_zero_period = ind.natr.period == 0
            || ind.kama_trend.short_period == 0
            || ind.kama_trend.long_period == 0
            || ind.kama_reversal.short_period == 0
            || ind.kama_reversal.long_period == 0
            || ind.trend.period == 0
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
                NATR: {}, KAMA_Trend: ({},{}), KAMA_Rev: ({},{}), Trend: {}, BB: {}, BB_Mom: {}, \
                ATR_SL: {}, ATR_Signal: {}, MicroChaos: {}, VolMA: {}, PriceZ_T: {}, PriceZ_R: {}, VolZ: {}",
                ind.natr.period,
                ind.kama_trend.short_period, ind.kama_trend.long_period,
                ind.kama_reversal.short_period, ind.kama_reversal.long_period,
                ind.trend.period, ind.bbands.period, ind.bbands_momentum.period,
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
        // TẦNG VĨ MÔ (`macro_tf` & `anchor_tf = step_up_anchor_tf(macro_tf)`)
        // =========================================================================
        // 1. Sàn kinh tế vĩ mô NATR chạy trực tiếp trên `macro_tf` Rolling (bỏ hardcode T15m, 0 chia `sqrt`)
        s.natr = ctx.natr_rolling(macro_tf, ind.natr.period);

        // 2. Gatekeeper V2: Dual-EMA Alignment (MTF closed bars trên `macro_tf` & `anchor_tf <= T6h`)
        let anchor_tf = step_up_anchor_tf(macro_tf);
        let ema_fast = macro_cfg.ema_fast_period.max(2);
        let ema_slow = macro_cfg.ema_slow_period.max(ema_fast + 2).min(60);
        s.ema_fast_macro = ctx.ema(macro_tf, "ema_fast_macro", ema_fast);
        s.ema_slow_macro = ctx.ema(macro_tf, "ema_slow_macro", ema_slow);
        s.ema_fast_anchor = ctx.ema(anchor_tf, "ema_fast_anchor", ema_fast);
        s.ema_slow_anchor = ctx.ema(anchor_tf, "ema_slow_anchor", ema_slow);

        // TODO(Sprint-4+): Tạm cô lập cảm biến ER/LinRegSlope khi Gatekeeper dùng Dual-EMA
        // và 4 scanner cũ đang tạm tắt. Mở lại khi thiết kế lại TrendPB / RangeOsc / Absorption.
        // s.efficiency_ratio = ctx.efficiency_ratio_rolling(macro_tf, ind.trend.period);
        // s.trend_slope = ctx.linreg_slope_rolling(macro_tf, ind.trend.period);
        // s.trend_atr = ctx.atr_rolling(macro_tf, ind.trend.period);

        // 3. KAMA Trend & KAMA Reversal (tạm tắt Vòng 1, giữ nối R1 Rolling an toàn cho unit tests cũ)
        s.kama_trend = ctx.kama_rolling(
            macro_tf,
            ind.kama_trend.short_period,
            2,
            ind.kama_trend.long_period,
        );
        s.kama_trend_atr = ctx.atr_rolling(macro_tf, ind.kama_trend.short_period);

        s.kama_reversal = ctx.kama_rolling(
            macro_tf,
            ind.kama_reversal.short_period,
            2,
            ind.kama_reversal.long_period,
        );
        s.kama_reversal_atr = ctx.atr_rolling(macro_tf, ind.kama_reversal.short_period);

        // =========================================================================
        // TẦNG VI MÔ (`MicroChaos` trên `base_tf` + Nén Chiến Thuật + Triggers)
        // =========================================================================
        // [H-V3-08]: MicroChaos Tầng 1 thuần OHLC trên khung `Base` (quy đổi từ phút thực sang số nến)
        let mc_short_bars = ctx.rolling_bars_for_minutes(ind.micro_chaos.period);
        let mc_long_bars = mc_short_bars * 10;
        s.micro_chaos_atr_short = ctx.atr_rolling(base_tf, mc_short_bars);
        s.micro_chaos_atr_long = ctx.atr_rolling(base_tf, mc_long_bars);
        s.micro_chaos_er = ctx.efficiency_ratio_rolling(base_tf, mc_short_bars);

        // Trục Nén Chiến Thuật (BbandsParams — tạm tắt Vòng 1, giữ nối R1 Rolling an toàn cho unit tests cũ)
        let (bb_u, bb_m, bb_l) =
            ctx.bbands_rolling(ind.bbands.timeframe, ind.bbands.period, ind.bbands.nbdev);
        s.bb_upper = bb_u;
        s.bb_middle = bb_m;
        s.bb_lower = bb_l;
        s.bb_atr = ctx.atr_rolling(ind.bbands.timeframe, ind.bbands.period);
        s.bb_nbdev = ind.bbands.nbdev;

        // Dải Bollinger & Kênh Donchian Nến Đóng Vi Mô cho Momentum Ignition V2 (fixed nbdev = 2.0)
        let mom_tf = ind.bbands_momentum.timeframe;
        let mom_p = ind.bbands_momentum.period;
        let mom_nbdev = 2.0;
        let (bb_mom_u, bb_mom_m, bb_mom_l) = ctx.bbands(mom_tf, "bb_mom", mom_p, mom_nbdev);
        s.bb_mom_upper = bb_mom_u;
        s.bb_mom_middle = bb_mom_m;
        s.bb_mom_lower = bb_mom_l;
        s.bb_mom_atr = ctx.atr(mom_tf, "atr_mom", mom_p);
        s.bb_mom_nbdev = mom_nbdev;

        let (dc_u, dc_l, dc_close, dc_seq) = ctx.donchian_closed(mom_tf, "dc_mom", mom_p);
        s.donchian_prev_u = dc_u;
        s.donchian_prev_l = dc_l;
        s.mom_micro_close = dc_close;
        s.mom_bar_seq = dc_seq;

        // Volume SMA & Z-Scores chạy realtime trên khung cơ sở `base_tf` (0 hardcode `T1m`)
        s.vol_sma = ctx.volume_sma(base_tf, "VolSMA", ind.vol_ma.period);
        s.z_score_trend = ctx.z_score(base_tf, "PriceZTrend", ind.price_z_trend.lookback);
        s.z_score_reversal = ctx.z_score(base_tf, "PriceZRev", ind.price_z_reversal.lookback);

        // Universal Guard (Forex 0-vol / Broker dummy const-vol): ưu tiên `"QuoteVolume"` qua `LogZScore`
        // nếu tồn tại và biến thiên; fallback sang `Volume` khi thiếu/hằng số; nếu toàn bộ chuỗi hằng số
        // (std == 0 -> z_score trả 100% NaN), KHÔNG đăng ký vào IndicatorManager để tránh kích hoạt
        // InfeasibleIndicator abort ở bar 0; giữ vector rỗng (0 cấp phát RAM -> scanner đọc NaN O(1)).
        let has_quote_vol_col = ctx.raw_data.custom_columns.contains_key("QuoteVolume");
        let has_varying_quote_vol = ctx
            .raw_data
            .custom_columns
            .get("QuoteVolume")
            .is_some_and(|qv| has_varying_non_negative(qv));
        let has_varying_volume = has_varying_non_negative(&s.volumes);

        if has_varying_quote_vol {
            s.vol_z_score = ctx.log_z_score_custom("QuoteVolume", true, ind.vol_z_score.lookback);
        } else if has_varying_volume {
            if !has_quote_vol_col {
                s.vol_z_score = ctx.log_z_score_custom("QuoteVolume", true, ind.vol_z_score.lookback);
            } else {
                // Cột `QuoteVolume` tồn tại nhưng là hằng số/0: fallback trực tiếp sang `Volume`
                s.vol_z_score = ctx.log_z_score_volume(base_tf, "VolZScore", ind.vol_z_score.lookback);
            }
        }
        if has_varying_volume {
            s.vol_z_micro = ctx.log_z_score_volume(mom_tf, "VolZMicro", mom_p);
        }

        // Tách đôi độc lập thước ATR Risk (dự phòng trên `base_tf` Rolling, bỏ hardcode T15m) và thước ATR Tín Hiệu (`base_tf` Rolling)
        s.atr_sl = ctx.atr_rolling(base_tf, ind.atr_sl.period);
        s.atr_signal = ctx.atr_rolling(base_tf, ind.atr_signal.period);

        s
    }
}

/// Kiểm tra chuỗi có ít nhất 2 giá trị hợp lệ (`is_finite() && >= 0.0`) khác nhau
/// để tránh đăng ký `LogZScore` trên chuỗi hằng số hoặc Forex `0-vol`.
fn has_varying_non_negative(series: &[f64]) -> bool {
    let mut first_valid: Option<f64> = None;
    for &v in series {
        if v.is_finite() && v >= 0.0 {
            match first_valid {
                None => first_valid = Some(v),
                Some(f) if (v - f).abs() > 0.0 => return true,
                _ => {}
            }
        }
    }
    false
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

    #[test]
    fn test_vol_z_score_quote_volume_log_z_fallback_and_zero_vol_guard() {
        let ind = IndicatorsConfig::default();

        // 1. Có cột "QuoteVolume" biến thiên -> dùng LogZScore trên QuoteVolume
        let n = 1200;
        let base_raw = make_raw(n, false);
        let qv: Vec<f64> = (0..n).map(|i| 50_000.0 + ((i % 19) as f64).powi(2) * 1_500.0).collect();
        let raw_qv = base_raw.clone().with_custom_column("QuoteVolume", qv.clone());
        let dv_qv = DataView::new(raw_qv.clone());
        let cache_qv = GlobalCache::new(CacheConfig::default());
        let mut mgr_qv = IndicatorManager::new();
        let mut ctx_qv = InitContext {
            raw_data: &raw_qv,
            data_view: &dv_qv,
            cache: &cache_qv,
            indicator_manager: &mut mgr_qv,
        };
        let s_qv = SensorManager::init_sensors(&mut ctx_qv, &ind);
        let expected_qv = ferro_trade::indicators::calculate::bulk::log_z_score(&qv, ind.vol_z_score.lookback).unwrap();
        assert_eq!(s_qv.vol_z_score.len(), n);
        for i in 0..n {
            assert_eq!(s_qv.vol_z_score[i].to_bits(), expected_qv[i].to_bits());
        }

        // 2. Thiếu "QuoteVolume" -> fallback LogZScore trên Volume
        let dv_vol = DataView::new(base_raw.clone());
        let cache_vol = GlobalCache::new(CacheConfig::default());
        let mut mgr_vol = IndicatorManager::new();
        let mut ctx_vol = InitContext {
            raw_data: &base_raw,
            data_view: &dv_vol,
            cache: &cache_vol,
            indicator_manager: &mut mgr_vol,
        };
        let s_vol = SensorManager::init_sensors(&mut ctx_vol, &ind);
        let expected_vol =
            ferro_trade::indicators::calculate::bulk::log_z_score(&base_raw.volume, ind.vol_z_score.lookback).unwrap();
        assert_eq!(s_vol.vol_z_score.len(), n);
        for i in 0..n {
            assert_eq!(s_vol.vol_z_score[i].to_bits(), expected_vol[i].to_bits());
        }

        // 3. Forex 0-vol (Volume toàn 0.0, không QuoteVolume) -> giữ vector rỗng (0 panic)
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let datetime: Vec<i64> = (0..n).map(|i| start_ns + (i as i64) * 60_000_000_000).collect();
        let close: Vec<f64> = (0..n).map(|i| 1.1000 + (i as f64) * 0.0002).collect();
        let open = close.clone();
        let high: Vec<f64> = close.iter().map(|c| c + 0.0005).collect();
        let low: Vec<f64> = close.iter().map(|c| c - 0.0005).collect();
        let zero_vol = vec![0.0; n];
        let raw_fx = RawDataCache::from_vectors(datetime, open, high, low, close, zero_vol);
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
        assert!(s_fx.vol_z_score.is_empty());
    }

    #[test]
    fn test_g_clean3_sensors_use_macro_tf_and_atr_sl_uses_base_tf() {
        let mut ind = IndicatorsConfig::default();
        ind.macro_timeframe = Timeframe::T1h;
        ind.bbands_momentum.timeframe = Timeframe::T30m;
        ind.bbands_momentum.period = 10;
        ind.natr.period = 12;
        ind.atr_sl.period = 8;

        let mut macro_cfg = MacroRegimeConfig::default();
        macro_cfg.ema_fast_period = 10;
        macro_cfg.ema_slow_period = 20;

        let raw = make_raw(6000, false);
        let dv = DataView::new(raw.clone());
        let cache = GlobalCache::new(CacheConfig::default());
        let mut mgr = IndicatorManager::new();
        let mut ctx = InitContext {
            raw_data: &raw,
            data_view: &dv,
            cache: &cache,
            indicator_manager: &mut mgr,
        };
        let sensors = SensorManager::init_sensors_with_macro(&mut ctx, &ind, &macro_cfg);

        let mut mgr_ref = IndicatorManager::new();
        let mut ctx_ref = InitContext {
            raw_data: &raw,
            data_view: &dv,
            cache: &cache,
            indicator_manager: &mut mgr_ref,
        };
        let expected_natr_1h = ctx_ref.natr_rolling(Timeframe::T1h, 12);
        let expected_ef_1h = ctx_ref.ema(Timeframe::T1h, "ema_fast_macro", 10);
        let expected_es_4h = ctx_ref.ema(Timeframe::T4h, "ema_slow_anchor", 20);
        let expected_atr_sl_1m = ctx_ref.atr_rolling(Timeframe::T1m, 8);
        let (exp_dc_u, _, _, _) = ctx_ref.donchian_closed(Timeframe::T30m, "dc_mom", 10);

        assert!(Arc::ptr_eq(&sensors.natr, &expected_natr_1h));
        assert!(Arc::ptr_eq(&sensors.ema_fast_macro, &expected_ef_1h));
        assert!(Arc::ptr_eq(&sensors.ema_slow_anchor, &expected_es_4h));
        assert!(Arc::ptr_eq(&sensors.atr_sl, &expected_atr_sl_1m));
        assert!(Arc::ptr_eq(&sensors.donchian_prev_u, &exp_dc_u));
        assert!(sensors.trend_slope.is_empty(), "LinRegSlope đang tạm cô lập Sprint 4+");
    }

    #[test]
    #[should_panic(expected = "Critical indicator period is 0")]
    fn test_init_sensors_panics_when_trend_period_is_zero() {
        let mut ind = IndicatorsConfig::default();
        ind.trend.period = 0;

        let raw = make_raw(200, false);
        let dv = DataView::new(raw.clone());
        let cache = GlobalCache::new(CacheConfig::default());
        let mut mgr = IndicatorManager::new();
        let mut ctx = InitContext {
            raw_data: &raw,
            data_view: &dv,
            cache: &cache,
            indicator_manager: &mut mgr,
        };
        let _ = SensorManager::init_sensors(&mut ctx, &ind);
    }
}

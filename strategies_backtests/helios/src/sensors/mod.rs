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
use ferro_trade::indicators::identifier::{DataColumn, IndicatorType};
use crate::config::{IndicatorsConfig, MacroRegimeConfig};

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
        // TẦNG VĨ MÔ (`macro_tf` — SingleEMA + Choppiness(14) MTF closed-bar)
        // =========================================================================
        // 1. Sàn kinh tế vĩ mô NATR chạy trực tiếp trên `macro_tf` Rolling (bỏ hardcode T15m, 0 chia `sqrt`)
        s.natr = ctx.natr_rolling(macro_tf, ind.natr.period);

        // 2. Gatekeeper G1_ER_Slope: 1 dòng trượt liên tục trên `base_tf` (0 MTF ffill đóng băng, 0 gap explosion)
        let slow_hours = if macro_cfg.ema_slow_hours.is_finite() {
            macro_cfg.ema_slow_hours.clamp(12.0, 72.0)
        } else {
            24.0
        };
        let fast_ratio = if macro_cfg.ema_fast_ratio.is_finite() {
            macro_cfg.ema_fast_ratio.clamp(0.25, 0.60)
        } else {
            0.40
        };
        let slow_mins = (slow_hours * 60.0).round().max(1.0) as usize;
        let slow_bars = ctx.rolling_bars_for_minutes(slow_mins).max(4);
        let max_fast = slow_bars.saturating_sub(2).max(2) as f64;
        let fast_bars = (slow_bars as f64 * fast_ratio)
            .round()
            .clamp(2.0, max_fast) as usize;

        s.ema_fast_macro = ctx.add_rolling_indicator_typed(
            &[DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContEMA_Fast({fast_bars})"),
                params: Vec::new(),
            },
            fast_bars,
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::ema(inputs[0], fast_bars)
                        .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );
        s.ema_slow_macro = ctx.add_rolling_indicator_typed(
            &[DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContEMA_Slow({slow_bars})"),
                params: Vec::new(),
            },
            slow_bars,
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::ema(inputs[0], slow_bars)
                        .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        let datetimes = ctx.raw_data.datetime.clone();
        let macro_atr_window = ctx.rolling_bars_for(macro_tf).max(1);
        const MACRO_TREND_ATR_PERIOD: usize = 14;
        s.trend_atr = ctx.add_rolling_indicator_typed(
            &[DataColumn::High, DataColumn::Low, DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContMacroATR_GapClamped({macro_atr_window},{MACRO_TREND_ATR_PERIOD})"),
                params: Vec::new(),
            },
            macro_atr_window.saturating_mul(2),
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::rolling_macro_atr_gap_clamped(
                        &datetimes,
                        inputs[0],
                        inputs[1],
                        inputs[2],
                        macro_atr_window,
                        MACRO_TREND_ATR_PERIOD,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        let macro_mins = (macro_tf.to_minutes().max(1)) as usize;
        let d_step_mins = (macro_mins / 4).clamp(5, 15);
        let fir_step = ctx.rolling_bars_for_minutes(d_step_mins).max(1);
        let er_window = ctx.rolling_bars_for(macro_tf).max(fir_step * 4);
        s.efficiency_ratio = ctx.add_rolling_indicator_typed(
            &[DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContER_FIR({fir_step},{er_window})"),
                params: Vec::new(),
            },
            er_window,
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::efficiency_ratio_signed_fir(
                        inputs[0],
                        fir_step,
                        er_window,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        // --- Gatekeeper V2.1 Decoupled Macro Horizon (`horizon_hours` độc lập 100% với `macro_timeframe`, EXP 13F) ---
        let (h_mins, gk_block_mins) = macro_cfg.resolve_gk_horizon_mins();
        let gk_block_bars = ctx.rolling_bars_for_minutes(gk_block_mins).max(1);
        let h_bars = ctx
            .rolling_bars_for_minutes(h_mins)
            .max(gk_block_bars.saturating_mul(6));
        let h_blocks = (h_bars / gk_block_bars).max(6);
        let dt_for_v2 = ctx.raw_data.datetime.clone();
        let dt_for_er = ctx.raw_data.datetime.clone();
        let dt_for_gk_atr = ctx.raw_data.datetime.clone();

        s.macro_gk_atr = ctx.add_rolling_indicator_typed(
            &[DataColumn::High, DataColumn::Low, DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContMacroGkATR_GapClamped({gk_block_bars},14)"),
                params: Vec::new(),
            },
            gk_block_bars.saturating_mul(2),
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::rolling_macro_atr_gap_clamped(
                        &dt_for_gk_atr,
                        inputs[0],
                        inputs[1],
                        inputs[2],
                        gk_block_bars,
                        MACRO_TREND_ATR_PERIOD,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        s.macro_choppiness = ctx.add_rolling_indicator_typed(
            &[DataColumn::High, DataColumn::Low, DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContMacroChopBlock({gk_block_bars},{h_blocks})"),
                params: Vec::new(),
            },
            h_bars,
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::rolling_choppiness_block(
                        inputs[0],
                        inputs[1],
                        inputs[2],
                        gk_block_bars,
                        h_blocks,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        s.macro_er = ctx.add_rolling_indicator_typed(
            &[DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContMacroER({gk_block_bars},{h_bars})"),
                params: Vec::new(),
            },
            h_bars,
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::efficiency_ratio_signed_fir(
                        inputs[0],
                        gk_block_bars,
                        h_bars,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        let exp_step_mins = (gk_block_mins / 4).clamp(5, 15);
        let exp_step_bars = ctx.rolling_bars_for_minutes(exp_step_mins).max(1);
        let exp_span_bars = (h_bars / 3).max(4);
        s.macro_exp_er = ctx.add_rolling_indicator_typed(
            &[DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContMacroExpER({exp_step_bars},{exp_span_bars})"),
                params: Vec::new(),
            },
            exp_span_bars,
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::exp_signed_efficiency_gap_guarded(
                        &dt_for_er,
                        inputs[0],
                        exp_step_bars,
                        exp_span_bars,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        s.macro_linreg_slope = ctx.add_rolling_indicator_typed(
            &[DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContMacroLinRegSlope({h_bars})"),
                params: Vec::new(),
            },
            h_bars,
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::rolling_linreg_slope_gap_guarded(
                        &dt_for_v2,
                        inputs[0],
                        h_bars,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );

        s.macro_box_hi = ctx.add_rolling_indicator_typed(
            &[DataColumn::High],
            IndicatorType::Custom {
                name: format!("ContMacroBoxHiPrev({h_bars})"),
                params: Vec::new(),
            },
            h_bars,
            move |inputs| {
                let hi = inputs[0];
                let len = hi.len();
                let raw_hi = ferro_trade::backtest::rolling_horizon::sliding_window_max(hi, h_bars);
                let mut shifted = vec![f64::NAN; len];
                if len > h_bars {
                    shifted[h_bars..].copy_from_slice(&raw_hi[h_bars - 1..len - 1]);
                }
                vec![shifted]
            },
        );

        s.macro_box_lo = ctx.add_rolling_indicator_typed(
            &[DataColumn::Low],
            IndicatorType::Custom {
                name: format!("ContMacroBoxLoPrev({h_bars})"),
                params: Vec::new(),
            },
            h_bars,
            move |inputs| {
                let lo = inputs[0];
                let len = lo.len();
                let raw_lo = ferro_trade::backtest::rolling_horizon::sliding_window_min(lo, h_bars);
                let mut shifted = vec![f64::NAN; len];
                if len > h_bars {
                    shifted[h_bars..].copy_from_slice(&raw_lo[h_bars - 1..len - 1]);
                }
                vec![shifted]
            },
        );

        let ef_series = s.ema_fast_macro.clone();
        let es_series = s.ema_slow_macro.clone();
        s.trend_slope = ctx.get_or_compute_custom_series(
            &format!("ContTrendSlope({fast_bars},{slow_bars})"),
            || {
                ef_series
                    .iter()
                    .zip(es_series.iter())
                    .map(|(&ef, &es)| ef - es)
                    .collect()
            },
        );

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
        // [DT-V21-02 / EXP 13F]: `C3_0Dwell_30mBlk` khớp 1:1 (30m TR, EMA 75m/150m, ER 60m)
        // Dùng `rolling_macro_atr_gap_clamped` (alpha = 2 / (period * w + 1)) tương thích đa `base_tf` (1m/5m/15m/30m).
        let c3_block_bars = ctx.rolling_bars_for_minutes(30).max(1);
        let dt_for_c3_s = ctx.raw_data.datetime.clone();
        let dt_for_c3_l = ctx.raw_data.datetime.clone();
        s.micro_chaos_atr_short = ctx.add_rolling_indicator_typed(
            &[DataColumn::High, DataColumn::Low, DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContChaosC3Short_GapClamped({c3_block_bars},5)"),
                params: Vec::new(),
            },
            c3_block_bars.saturating_mul(2),
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::rolling_macro_atr_gap_clamped(
                        &dt_for_c3_s,
                        inputs[0],
                        inputs[1],
                        inputs[2],
                        c3_block_bars,
                        5,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );
        // [DT-V22 / Probe 6 assets]: Tỷ lệ chuẩn `1:10` (`5` vs `50` = EMA `75m` / `750m` trên `30m` TR)
        // để bung trọn thang `[0.0 .. 1.0]` khớp `chaos_veto_threshold ∈ [0.25..0.95]` (thay `1:2` cũ có Max=0.46!).
        s.micro_chaos_atr_long = ctx.add_rolling_indicator_typed(
            &[DataColumn::High, DataColumn::Low, DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContChaosC3Long_GapClamped({c3_block_bars},50)"),
                params: Vec::new(),
            },
            c3_block_bars.saturating_mul(2),
            move |inputs| {
                let len = inputs[0].len();
                vec![
                    ferro_trade::indicators::calculate::bulk::rolling_macro_atr_gap_clamped(
                        &dt_for_c3_l,
                        inputs[0],
                        inputs[1],
                        inputs[2],
                        c3_block_bars,
                        50,
                    )
                    .unwrap_or_else(|_| vec![f64::NAN; len]),
                ]
            },
        );
        let c3_er_step = ctx.rolling_bars_for_minutes(15).max(1);
        let c3_er_win = ctx
            .rolling_bars_for_minutes(60)
            .max(c3_er_step.saturating_mul(2));
        s.micro_chaos_er = ctx.add_rolling_indicator_typed(
            &[DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ContChaosC3AbsER({c3_er_step},{c3_er_win})"),
                params: Vec::new(),
            },
            c3_er_win,
            move |inputs| {
                let len = inputs[0].len();
                let signed = ferro_trade::indicators::calculate::bulk::efficiency_ratio_signed_fir(
                    inputs[0],
                    c3_er_step,
                    c3_er_win,
                )
                .unwrap_or_else(|_| vec![f64::NAN; len]);
                vec![signed.into_iter().map(f64::abs).collect()]
            },
        );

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

        const COL_HLC: &[DataColumn] = &[DataColumn::High, DataColumn::Low, DataColumn::Close];
        s.mom_micro_clv = ctx.add_indicator_mtf_typed(
            mom_tf,
            COL_HLC,
            IndicatorType::Custom {
                name: "MomMicroCLV".to_string(),
                params: Vec::new(),
            },
            1,
            |inputs| {
                let highs = inputs[0];
                let lows = inputs[1];
                let closes = inputs[2];
                let len = closes.len();
                let mut clv = Vec::with_capacity(len);
                for k in 0..len {
                    let h = highs[k];
                    let l = lows[k];
                    let c = closes[k];
                    let range = h - l;
                    if h.is_finite() && l.is_finite() && c.is_finite() && range > 1e-12 {
                        clv.push((((c - l) - (h - c)) / range).clamp(-1.0, 1.0));
                    } else {
                        clv.push(0.0);
                    }
                }
                vec![clv]
            },
        );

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
        // Khôi phục `vol_z_micro` đồng trục `mom_tf` & `mom_p` cho MomentumIgnition (an toàn bỏ qua trên Forex 0-vol)
        if has_varying_volume {
            s.vol_z_micro = ctx.log_z_score_volume(mom_tf, "VolZMicro", mom_p);
        }

        // Tách đôi độc lập thước ATR Risk (`ind.atr_sl.timeframe.max(base_tf)` — Plan 3 tháo khóa cứng T1h) và thước ATR Tín Hiệu (`base_tf` Rolling)
        let atr_sl_tf = ind.atr_sl.timeframe.max(base_tf);
        s.atr_sl = ctx.atr_rolling(atr_sl_tf, ind.atr_sl.period);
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
    fn test_2a_sensors_use_ema_hours_vol_z_micro_and_atr_sl_1h() {
        let mut ind = IndicatorsConfig::default();
        ind.macro_timeframe = Timeframe::T1h;
        ind.bbands_momentum.timeframe = Timeframe::T30m;
        ind.bbands_momentum.period = 10;
        ind.natr.period = 12;
        ind.atr_sl.timeframe = Timeframe::T15m;
        ind.atr_sl.period = 8;

        let mut macro_cfg = MacroRegimeConfig::default();
        macro_cfg.ema_slow_hours = 20.0;
        macro_cfg.ema_fast_ratio = 0.50;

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

        // Gọi lần 2 trên cùng GlobalCache phải tái sử dụng đúng 1 Arc
        let mut mgr2 = IndicatorManager::new();
        let mut ctx2 = InitContext {
            raw_data: &raw,
            data_view: &dv,
            cache: &cache,
            indicator_manager: &mut mgr2,
        };
        let sensors2 = SensorManager::init_sensors_with_macro(&mut ctx2, &ind, &macro_cfg);

        let mut mgr_ref = IndicatorManager::new();
        let mut ctx_ref = InitContext {
            raw_data: &raw,
            data_view: &dv,
            cache: &cache,
            indicator_manager: &mut mgr_ref,
        };
        let expected_natr_1h = ctx_ref.natr_rolling(Timeframe::T1h, 12);
        let expected_atr_sl_15m = ctx_ref.atr_rolling(Timeframe::T15m, 8);
        let locked_atr_sl_1h = ctx_ref.atr_rolling(Timeframe::T1h, 8);
        let expected_vz_30m = ctx_ref.log_z_score_volume(Timeframe::T30m, "VolZMicro", 10);
        let (exp_dc_u, _, _, _) = ctx_ref.donchian_closed(Timeframe::T30m, "dc_mom", 10);

        assert!(Arc::ptr_eq(&sensors.natr, &expected_natr_1h));
        assert!(Arc::ptr_eq(&sensors.ema_fast_macro, &sensors2.ema_fast_macro));
        assert!(Arc::ptr_eq(&sensors.ema_slow_macro, &sensors2.ema_slow_macro));
        assert!(Arc::ptr_eq(&sensors.trend_atr, &sensors2.trend_atr));
        assert!(Arc::ptr_eq(&sensors.efficiency_ratio, &sensors2.efficiency_ratio));
        assert!(Arc::ptr_eq(&sensors.trend_slope, &sensors2.trend_slope));
        assert!(Arc::ptr_eq(&sensors.atr_sl, &expected_atr_sl_15m));
        assert!(
            !Arc::ptr_eq(&sensors.atr_sl, &locked_atr_sl_1h),
            "Plan 3: atr_sl không được khóa cứng về T1h khi ind.atr_sl.timeframe = T15m!"
        );
        assert!(Arc::ptr_eq(&sensors.vol_z_micro, &expected_vz_30m));
        assert!(Arc::ptr_eq(&sensors.donchian_prev_u, &exp_dc_u));
        assert!(sensors.chop_macro.is_empty(), "Choppiness MTF đã được thay bằng G1_ER_Slope liên tục");

        // Kiểm chứng 1-stream liên tục không bị đóng băng ở phút :01/:02 (slow_bars = 1200, fast_bars = 600)
        let exp_ef = ferro_trade::indicators::calculate::bulk::ema(&raw.close, 600).unwrap();
        let exp_es = ferro_trade::indicators::calculate::bulk::ema(&raw.close, 1200).unwrap();
        let exp_atr = ferro_trade::indicators::calculate::bulk::rolling_macro_atr_gap_clamped(
            &raw.datetime,
            &raw.high,
            &raw.low,
            &raw.close,
            60,
            14,
        )
        .unwrap();
        let exp_atr_1m = ferro_trade::indicators::calculate::bulk::atr_gap_clamped(
            &raw.datetime,
            &raw.high,
            &raw.low,
            &raw.close,
            1200,
        )
        .unwrap();
        let exp_er = ferro_trade::indicators::calculate::bulk::efficiency_ratio_signed_fir(
            &raw.close,
            15,
            60,
        )
        .unwrap();

        assert_eq!(sensors.ema_fast_macro.len(), 6000);
        assert_eq!(sensors.ema_slow_macro.len(), 6000);
        assert_eq!(sensors.trend_atr.len(), 6000);
        assert_eq!(sensors.efficiency_ratio.len(), 6000);
        assert_eq!(sensors.trend_slope.len(), 6000);

        // Tại phút :01 và :02 sau mốc 1h (bar 1801, 1802), chuỗi liên tục PHẢI cập nhật mượt từng phút
        for bar in [1801usize, 1802, 1803] {
            assert!((sensors.ema_fast_macro[bar] - exp_ef[bar]).abs() < 1e-12);
            assert!((sensors.ema_slow_macro[bar] - exp_es[bar]).abs() < 1e-12);
            assert!((sensors.trend_atr[bar] - exp_atr[bar]).abs() < 1e-12);
            assert!(
                sensors.trend_atr[bar] > exp_atr_1m[bar] * 2.5,
                "trend_atr phải ở thang đo Rolling macro_tf (1h), không bị co nhỏ về 1m ATR: macro={} vs 1m={}",
                sensors.trend_atr[bar],
                exp_atr_1m[bar]
            );
            assert!((sensors.efficiency_ratio[bar] - exp_er[bar]).abs() < 1e-12);
            assert!(
                (sensors.trend_slope[bar] - (exp_ef[bar] - exp_es[bar])).abs() < 1e-12
            );
        }
        assert!(
            (sensors.ema_fast_macro[1801] - sensors.ema_fast_macro[1800]).abs() > 1e-6,
            "1-stream EMA nhanh không được đóng băng ffill giữa các phút :00/:01!"
        );
        assert!(
            (sensors.ema_slow_macro[1802] - sensors.ema_slow_macro[1801]).abs() > 1e-6,
            "1-stream EMA chậm không được đóng băng ffill giữa các phút :01/:02!"
        );
    }

    #[test]
    fn test_mom_micro_clv_closed_bar_alignment_and_zero_lookahead() {
        let mut ind = IndicatorsConfig::default();
        ind.bbands_momentum.timeframe = Timeframe::T5m;
        ind.bbands_momentum.period = 4;

        // 40 nến 1m (8 nến 5m: bars 0..5, 5..10, 10..15, ...)
        let n = 40usize;
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let datetime: Vec<i64> = (0..n).map(|i| start_ns + (i as i64) * 60_000_000_000).collect();
        let mut high = vec![102.0; n];
        let mut low = vec![98.0; n];
        let mut close = vec![100.0; n];
        let open = vec![100.0; n];
        let volume = vec![100.0; n];

        // Nến 5m #0 (phút 0..4): low=98, high=102, close ở đỉnh 102 -> CLV = +1.0
        high[4] = 102.0;
        low[4] = 98.0;
        close[4] = 102.0;

        // Nến 5m #1 (phút 5..9): phút 5 đóng ngay đáy 90 nhưng phút 9 đóng ở 101 -> CLV của nến 5m #1 tính khi đóng ở phút 9
        low[5] = 90.0;
        high[9] = 102.0;
        close[9] = 101.0; // range = 102 - 90 = 12 -> ((101 - 90) - (102 - 101)) / 12 = 10/12 = +5/6

        // Nến 5m #2 (phút 10..14): giả lập nến tương lai chưa đóng ở phút 10..13 với low=50 -> không được rò rỉ trước khi đóng
        low[10] = 50.0;
        high[10] = 110.0;
        close[14] = 50.0;

        let raw = RawDataCache::from_vectors(datetime, open, high, low, close, volume);
        let dv = DataView::new(raw.clone());
        let cache = GlobalCache::new(CacheConfig::default());
        let mut mgr = IndicatorManager::new();
        let mut ctx = InitContext {
            raw_data: &raw,
            data_view: &dv,
            cache: &cache,
            indicator_manager: &mut mgr,
        };
        let sensors = SensorManager::init_sensors(&mut ctx, &ind);

        assert_eq!(sensors.mom_micro_clv.len(), n);
        // Trước khi nến 5m #0 đóng (tại bar 0..4), không được biết CLV của nến 5m #0 (warmup NaN)
        for i in 0..5 {
            assert!(sensors.mom_micro_clv[i].is_nan(), "Bar {} không được look-ahead nến 5m #0!", i);
        }
        // Tại bar 5..9 (khi nến 5m #0 vừa đóng, nến 5m #1 đang chạy): phải đọc CLV của nến 5m #0 (+1.0)
        for i in 5..10 {
            assert!((sensors.mom_micro_clv[i] - 1.0).abs() < 1e-12, "Bar {} phải đọc CLV=+1.0 của nến 5m #0", i);
        }
        // Tại bar 10..14 (nến 5m #1 vừa đóng ở bar 9): phải đọc CLV của nến 5m #1 (10/12), không rò rỉ nến 5m #2
        let expected_clv_1 = ((101.0 - 90.0) - (102.0 - 101.0)) / (102.0 - 90.0);
        for i in 10..15 {
            assert!(
                (sensors.mom_micro_clv[i] - expected_clv_1).abs() < 1e-12,
                "Bar {} phải đọc CLV nến 5m #1 ({}), thực tế {}",
                i, expected_clv_1, sensors.mom_micro_clv[i]
            );
        }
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

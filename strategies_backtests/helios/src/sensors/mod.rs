// strategies_backtests/helios/src/sensors/mod.rs
pub mod indicators;
pub mod normalizer;

pub use indicators::*;
pub use normalizer::*;

use std::sync::Arc;
use ferro_trade::strategy::InitContext;
use ferro_trade::indicators::factory::BulkIndicatorFactory;
use crate::config::IndicatorsConfig;

/// [SENSOR MANAGER]
/// Quản lý việc kiểm định chu kỳ chỉ báo (fail-fast) và nạp toàn bộ cảm biến MTF từ `InitContext`.
pub struct SensorManager;

impl SensorManager {
    /// Kiểm định và nạp các cảm biến thô từ ngữ cảnh khởi tạo chiến lược
    pub fn init_sensors(ctx: &mut InitContext, ind: &IndicatorsConfig) -> HeliosSensors {
        // 🛡️ [TODO-AUDIT-NEW-57 / H-MOD-07 / Chặng 4A]: Khử bỏ Silent Abort, áp dụng Fail-Fast dứt khoát
        let is_zero_period = ind.natr.period == 0
            || ind.kama.short_period == 0
            || ind.kama.long_period == 0
            || ind.adx.period == 0
            || ind.bbands.period == 0
            || ind.bbands_momentum.period == 0
            || ind.atr.period == 0
            || ind.vol_ma.period == 0
            || ind.price_z_score.lookback == 0
            || ind.vol_z_score.lookback == 0;

        if is_zero_period {
            tracing::error!(
                "🚨 [HELIOS V3 FATAL] Critical indicator period/lookback is 0 in init()! \
                NATR: {}, KAMA: ({},{}), ADX: {}, BB: {}, BB_Mom: {}, \
                ATR: {}, VolMA: {}, PriceZ: {}, VolZ: {}",
                ind.natr.period, ind.kama.short_period, ind.kama.long_period,
                ind.adx.period, ind.bbands.period, ind.bbands_momentum.period,
                ind.atr.period, ind.vol_ma.period,
                ind.price_z_score.lookback, ind.vol_z_score.lookback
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

        // 🚀 [CHẶNG 2A] Kiểm tra cột "TakerBuyVolume" 1 lần duy nhất tại init() trước vòng lặp next().
        // - Với Crypto (có TakerBuyVolume): tính sẵn toàn bộ chuỗi Orderflow Imbalance [-1.0, +1.0].
        // - Với Forex / dữ liệu lịch sử cũ (không có cột này): giữ vector rỗng (0 cấp phát RAM) và đánh dấu đã init.
        s.orderflow_initialized = true;
        if let Some(tbv_vec) = ctx.raw_data.custom_columns.get("TakerBuyVolume") {
            let mut imb = Vec::with_capacity(s.volumes.len());
            for (idx, &vol) in s.volumes.iter().enumerate() {
                imb.push(compute_orderflow_imbalance_point(vol, tbv_vec.get(idx).copied()));
            }
            s.orderflow_imbalance = Arc::new(imb);
        }

        // Trục Vĩ mô 1 (NAtrParams):
        // - Sàn kinh tế `natr` dùng chu kỳ DNA `ind.natr.period` (trực giao 100%).
        // - Chỉ số bão `Chaos` (Tiểu chặng 5B-Final): đồng khung `ind.natr.timeframe` & đồng chu kỳ 5 nến
        //   (`NATR(5)/SMA50(NATR(5))` + `ER(5)`, tỷ lệ tách phổ 1:10): khử double-smoothing khi period=30..60,
        //   miễn nhiễm price-drift +500%/-80%, và khử lệch pha cửa sổ trên sóng bứt phá 1 chiều.
        s.natr = ctx.natr(ind.natr.timeframe, "NATR", ind.natr.period);
        s.chaos_ratio = ctx.chaos_ratio(ind.natr.timeframe, "ChaosRatio", 5);
        s.chaos_er = ctx.efficiency_ratio(ind.natr.timeframe, "ChaosER", 5);

        // Trục Vĩ mô 2 (AdxParams): MacroRegime (ADX + ER đồng trục) & Directional Force (Chặng 4A PA 5E)
        s.efficiency_ratio = ctx.efficiency_ratio(ind.adx.timeframe, "ER", ind.adx.period);
        let (adx, pdi, mdi) = ctx.adx(ind.adx.timeframe, "ADX", ind.adx.period);
        s.adx = adx;
        s.pdi = pdi;
        s.mdi = mdi;

        // Trục Vĩ mô 3 (KamaParams): Đường cân bằng động MTF độc lập cho TrendPullback & Reversal
        s.kama_mid = ctx.kama(ind.kama.timeframe, "KAMA", ind.kama.short_period, 2, ind.kama.long_period);

        // Trục Nén Chiến Thuật (BbandsParams): BBands + ATR đồng khung/chu kỳ + lưu gắn liền bb_nbdev (Chặng 4A PA 3B+)
        let (bb_u, bb_m, bb_l) = ctx.bbands(ind.bbands.timeframe, "BB", ind.bbands.period, ind.bbands.nbdev);
        s.bb_upper = bb_u;
        s.bb_middle = bb_m;
        s.bb_lower = bb_l;
        s.bb_atr = ctx.atr(ind.bbands.timeframe, "ATR_BB", ind.bbands.period);
        s.bb_nbdev = ind.bbands.nbdev;

        // Cụm Cảm Biến Vi Mô (Execution & Triggers)
        let (bb_mom_u, _, bb_mom_l) = ctx.bbands(
            ind.bbands_momentum.timeframe,
            "BB_Mom",
            ind.bbands_momentum.period,
            ind.bbands_momentum.nbdev
        );
        s.bb_mom_upper = bb_mom_u;
        s.bb_mom_lower = bb_mom_l;
        // Tiểu chặng 5C-3: Nạp ATR & nbdev đồng trục với `bbands_momentum` để tính `prior_mom_squeeze` O(1) không Split-Brain
        s.bb_mom_atr = ctx.atr(ind.bbands_momentum.timeframe, "ATR_Mom", ind.bbands_momentum.period);
        s.bb_mom_nbdev = ind.bbands_momentum.nbdev;

        s.vol_sma = ctx.volume_sma(ind.vol_ma.timeframe, "VolSMA", ind.vol_ma.period);
        // Tiểu chặng 5C-1: PriceZScore chạy realtime trên khung cơ sở `Timeframe::T1m` (raw_data),
        // triệt tiêu hoàn toàn độ trễ đóng băng 4 phút của MTF 5m cho cả ClimaxReversal & TrendPB Boundary Guard.
        s.z_score = ctx.z_score(
            ferro_trade::data::Timeframe::T1m,
            "PriceZScore",
            ind.price_z_score.lookback,
        );
        // Tiểu chặng 5C-3: VolZScore chạy realtime trên khung cơ sở `Timeframe::T1m` (raw_data),
        // triệt tiêu độ trễ đóng băng MTF cho cả MomentumIgnition & AbsorptionScout.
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
            s.vol_z_score = ctx.z_score_volume(
                ferro_trade::data::Timeframe::T1m,
                "VolZScore",
                ind.vol_z_score.lookback,
            );
        }
        s.atr_sl = ctx.atr(ind.atr.timeframe, "ATR_SL", ind.atr.period);

        s
    }
}

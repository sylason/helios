// trading_bot/bot_engine/examples/helios_stage_check.rs
//
// 🔬 FAST DIAGNOSTIC RUNNER CHO QUY TRÌNH BOTTOM-UP (CHẶNG A -> B -> C)
// - Dữ liệu 30 ngày (~43,200 nến 1m) lưu cache SQLite dùng lại nhiều lần.
// - Hỗ trợ 2 chế độ qua công tắc `ENABLE_GA`:
//   + `ENABLE_GA = false` (hoặc tắt sạch 5 Scanner ở Chặng A): Backtest tĩnh cực nhanh (< 100ms)
//     để soi thuần màu nền Gatekeeper (Xanh=Trending, Đỏ=RangeBound, Cam=Chaos).
//   + `ENABLE_GA = true` (Chặng B/C khi bật >= 1 Scanner): Chạy 1 vòng GA Optimizer (Prospector)
//     trên 30 ngày (KHÔNG OOS, KHÔNG Walk-Forward), ép GA tôn trọng đúng `ActiveScanners` &
//     `ActiveRegimes`, rồi lấy Champion chạy lại 1 lượt xuất duy nhất 1 báo cáo HTML.

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use ferro_trade::backtest::{BacktestBuilder, EarlyTermination, TerminationReason};
use ferro_trade::data::Timeframe;
use ferro_trade::indicators::identifier::{DataColumn, IndicatorType};
use ferro_trade::optimizer::params::{DnaMappable, ParamValue};
use ferro_trade::optimizer::prospector::Prospector;
use ferro_trade::stats::StatItem;
use ferro_trade::strategy::{InitContext, RuntimeMarketContext, Strategy, TickContext};

use bot_engine::data_engine::binance_rest::InitialSync;
use bot_engine::execution::paper_trader::{ExitReason, PaperTradeRecord, PositionType};
use bot_engine::models::repository::CandleRepository;
use bot_engine::optimizer::helios_bridge::HeliosBridge;
use bot_engine::optimizer::prospector_runner::{FullOptimizerConfig, ProspectorRunner};
use bot_engine::telemetry::visual_report::VisualReportGenerator;

use helios::arbiter::{ActiveRegimes, ActiveScanners, ScannerId};
use helios::strategy::HeliosStrategyV3;

#[path = "common/mod.rs"]
mod common;

const SYMBOL: &str = "ETHUSDT";
const STRATEGY_ID: &str = "helios_stage_check";
const SAVED_DNA_PATH: &str = "examples/helios_stage_check_champion_dna.json";
const FETCH_DAYS: i64 = 30; // 30 ngày (~43,200 nến 1m, đồng bộ với walk_forward_smart_seed)

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SavedStageDna {
    symbol: String,
    dna: Vec<f64>,
    macro_timeframe: Timeframe,
    min_natr_friction_mult: f64,
    micro_chaos_period: usize,
    chaos_veto_threshold: f64,
}
const INITIAL_CASH: f64 = 60.0;
const LEVERAGE: f64 = 20.0;
const COMMISSION_RATE: f64 = 0.0004;
const FRACTIONAL_UNIT: f64 = 0.0001;

// 🧬 CÔNG TẮC CHẠY GA OPTIMIZER TRÊN 30 NGÀY (KHÔNG OOS / KHÔNG WALK-FORWARD):
// - Chặng A (0 Scanner — chỉ soi Gatekeeper): để `false` (nếu quên để `true`, hệ thống tự bỏ qua).
// - Bước 2 / Chặng B (bật 1 Scanner `MomentumIgnition` + `only_trending`): để `true`.
const ENABLE_GA: bool = true;

static STAGE_ACTIVE_SCANNERS: OnceLock<ActiveScanners> = OnceLock::new();
static STAGE_ACTIVE_REGIMES: OnceLock<ActiveRegimes> = OnceLock::new();

/// Lớp bọc mỏng giúp `Prospector::run::<StageHeliosStrategy, _>` áp dụng đúng công tắc cô lập
/// `ActiveScanners` & `ActiveRegimes` cho mọi cá thể GA mà không sửa lõi `ferro_trade`.
#[derive(Clone, Debug)]
struct StageHeliosStrategy(HeliosStrategyV3);

impl Strategy for StageHeliosStrategy {
    fn new(params: &HashMap<String, ParamValue>) -> Self {
        let mut inner = HeliosStrategyV3::new(params);
        if let Some(&scanners) = STAGE_ACTIVE_SCANNERS.get() {
            inner.set_active_scanners(scanners);
        }
        if let Some(&regimes) = STAGE_ACTIVE_REGIMES.get() {
            inner.set_active_regimes(regimes);
        }
        Self(inner)
    }

    fn init(&mut self, ctx: &mut InitContext) {
        self.0.init(ctx);
    }

    fn next(&mut self, tick: &mut TickContext) {
        self.0.next(tick);
    }

    fn update_from_dna(&mut self, dna: &[f64]) {
        self.0.update_from_dna(dna);
    }

    fn update_market_context(&mut self, ctx: &RuntimeMarketContext) {
        self.0.update_market_context(ctx);
    }
}

/// Tính mảng True Range % theo từng nến gốc (`Base`) có lọc Gap nghỉ phiên theo khoảng thời gian thực:
/// - 2 nến liền kề bình thường (`dt <= 2 * base_bar_ns`): tính đầy đủ `True Range` (bắt trọn Liquidity Vacuum trong phiên).
/// - Nghỉ phiên / cuối tuần (`dt > 2 * base_bar_ns`): chỉ lấy biên độ nội nến `H - L` (miễn nhiễm 100% Gap mở phiên cổ phiếu).
fn compute_session_aware_tr_pct(
    datetime_ns: &[i64],
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    base_bar_ns: i64,
) -> Vec<f64> {
    let n = closes.len();
    let mut out = vec![f64::NAN; n];
    let gap_limit_ns = base_bar_ns.max(1).saturating_mul(2);
    for i in 0..n {
        let h = highs[i];
        let l = lows[i];
        let c = closes[i];
        if !h.is_finite() || !l.is_finite() || !c.is_finite() || c <= 0.0 || h < l {
            continue;
        }
        let is_contiguous = i > 0
            && datetime_ns.get(i).is_some()
            && datetime_ns.get(i - 1).is_some()
            && datetime_ns[i].saturating_sub(datetime_ns[i - 1]) <= gap_limit_ns
            && closes[i - 1].is_finite()
            && closes[i - 1] > 0.0;
        let tr = if is_contiguous {
            let pc = closes[i - 1];
            (h - l).max((h - pc).abs()).max((l - pc).abs())
        } else {
            h - l
        };
        out[i] = (tr / c) * 100.0;
    }
    out
}

/// Tạo chuỗi log-giá tích lũy đã khử Gap nghỉ phiên (bất biến mệnh giá `$0.00001` tới `$100k`, miễn nhiễm Gap cổ phiếu).
fn compute_gap_adjusted_log_close(
    datetime_ns: &[i64],
    opens: &[f64],
    closes: &[f64],
    base_bar_ns: i64,
) -> Vec<f64> {
    let n = closes.len();
    let mut out = vec![f64::NAN; n];
    if n == 0 {
        return out;
    }
    let gap_limit_ns = base_bar_ns.max(1).saturating_mul(2);
    let mut acc = 0.0_f64;
    for i in 0..n {
        let c = closes[i];
        if !c.is_finite() || c <= 0.0 {
            continue;
        }
        if i == 0 {
            acc = 0.0;
        } else {
            let is_contiguous = datetime_ns.get(i).is_some()
                && datetime_ns.get(i - 1).is_some()
                && datetime_ns[i].saturating_sub(datetime_ns[i - 1]) <= gap_limit_ns
                && closes[i - 1].is_finite()
                && closes[i - 1] > 0.0;
            if is_contiguous {
                acc += (c / closes[i - 1]).ln();
            } else if opens[i].is_finite() && opens[i] > 0.0 {
                acc += (c / opens[i]).ln();
            }
        }
        out[i] = acc;
    }
    out
}

/// Cửa sổ trượt Trung bình Cắt Tỉa `pct%` hai đầu trên chuỗi `tr_pct` (có khóa cửa sổ nhỏ >= 3 cắt ít nhất 1 đỉnh).
/// Nếu `scale_to_15m == true`: quy đổi về chuẩn `15m`; nếu `false`: giữ nguyên đơn vị 1 nến `Base`.
fn compute_rolling_trimmed_tr(
    tr_pct: &[f64],
    window: usize,
    base_bar_ms: i64,
    trimmed_pct: usize,
    scale_to_15m: bool,
) -> Vec<f64> {
    let n = tr_pct.len();
    let mut out = vec![f64::NAN; n];
    if window < 2 || n < window {
        return out;
    }
    const REF_15M_MS: f64 = 15.0 * 60.0 * 1000.0;
    let scale = if scale_to_15m {
        (REF_15M_MS / (base_bar_ms.max(1) as f64)).sqrt()
    } else {
        1.0
    };
    let trim = if window >= 3 {
        ((window * trimmed_pct) / 100).max(1).min((window - 1) / 2)
    } else {
        0
    };
    let mut buf = Vec::with_capacity(window);
    for i in (window - 1)..n {
        buf.clear();
        let mut has_nan = false;
        for &v in &tr_pct[(i + 1 - window)..=i] {
            if !v.is_finite() {
                has_nan = true;
                break;
            }
            buf.push(v);
        }
        if has_nan {
            continue;
        }
        buf.sort_unstable_by(|a, b| a.total_cmp(b));
        let slice = &buf[trim..(window - trim)];
        let mean = slice.iter().sum::<f64>() / (slice.len().max(1) as f64);
        out[i] = mean * scale;
    }
    out
}

/// Hồi quy tuyến tính trượt khử sai số trôi `f64` (dịch gốc `y0 = log_p[start]` mỗi cửa sổ):
/// Trả về 3 mảng: `(r2 [0..1], signed_drift_norm, resid_norm)` chuẩn hóa theo nền biến động `baseline_tr_pct`.
fn compute_rolling_regression_features(
    log_close: &[f64],
    baseline_tr_pct: &[f64],
    window: usize,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = log_close.len();
    let mut r2_vec = vec![f64::NAN; n];
    let mut drift_vec = vec![f64::NAN; n];
    let mut resid_vec = vec![f64::NAN; n];
    if window < 4 || n < window {
        return (r2_vec, drift_vec, resid_vec);
    }
    let wf = window as f64;
    let x_mean = 0.5 * (wf - 1.0);
    let var_x: f64 = (0..window).map(|k| (k as f64 - x_mean).powi(2)).sum();
    let sqrt_w = wf.sqrt();

    for i in (window - 1)..n {
        let start = i + 1 - window;
        let base_tr = baseline_tr_pct[i];
        let y0 = log_close[start];
        if !base_tr.is_finite() || base_tr <= 0.0 || !y0.is_finite() {
            continue;
        }
        let mut sum_y = 0.0;
        let mut sum_xy = 0.0;
        let mut has_nan = false;
        for k in 0..window {
            let y = log_close[start + k] - y0;
            if !y.is_finite() {
                has_nan = true;
                break;
            }
            sum_y += y;
            sum_xy += (k as f64) * y;
        }
        if has_nan {
            continue;
        }
        let y_mean = sum_y / wf;
        let cov_xy = sum_xy - wf * x_mean * y_mean;
        let slope = cov_xy / var_x;
        let intercept = y_mean - slope * x_mean;

        let mut ss_tot = 0.0;
        let mut ss_res = 0.0;
        for k in 0..window {
            let y = log_close[start + k] - y0;
            let y_hat = intercept + slope * (k as f64);
            let dy = y - y_mean;
            let err = y - y_hat;
            ss_tot += dy * dy;
            ss_res += err * err;
        }
        let r2 = if ss_tot > 1e-18 {
            (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let rw_scale = (base_tr / 100.0) * sqrt_w;
        let signed_drift_norm = (slope * (wf - 1.0)) / rw_scale;
        let resid_std = (ss_res / wf).sqrt();
        let resid_norm = resid_std / rw_scale;

        r2_vec[i] = r2;
        drift_vec[i] = signed_drift_norm;
        resid_vec[i] = resid_norm;
    }
    (r2_vec, drift_vec, resid_vec)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeRegime {
    Flatline,
    Whipsaw,
    Shock,
    Trending,
    RangeBound,
    Neutral,
}

impl ProbeRegime {
    fn zone_label(self) -> Option<&'static str> {
        match self {
            ProbeRegime::Trending => Some("REGIME_TRENDING"),
            ProbeRegime::RangeBound => Some("REGIME_RANGE_BOUND"),
            ProbeRegime::Whipsaw => Some("CHAOS_WHIPSAW"),
            ProbeRegime::Shock => Some("FLASH_CRASH_FREEZE"),
            ProbeRegime::Flatline | ProbeRegime::Neutral => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum V3Method {
    CPlusLean,
    ChannelProgress,
    DualEmaSep,
}

impl V3Method {
    fn label(self) -> &'static str {
        match self {
            V3Method::CPlusLean => "H1: PA C+ Tinh Gọn (Hồi quy)",
            V3Method::ChannelProgress => "H2: Kênh Trần-Sàn (Donchian)",
            V3Method::DualEmaSep => "H3: 2 Đường EMA Chuẩn Hóa",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            V3Method::CPlusLean => "probe_h1_c_plus_lean",
            V3Method::ChannelProgress => "probe_h2_channel",
            V3Method::DualEmaSep => "probe_h3_dual_ema",
        }
    }
}

/// Hướng 2: Kênh Trần-Sàn & Độ Tiến Giá (`progress`, `drift_norm`, `span_norm`) trên cửa sổ trượt `W`.
fn compute_rolling_channel_features(
    log_close: &[f64],
    baseline_tr_pct: &[f64],
    window: usize,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = log_close.len();
    let mut progress_vec = vec![f64::NAN; n];
    let mut drift_vec = vec![f64::NAN; n];
    let mut span_vec = vec![f64::NAN; n];
    if window < 4 || n < window {
        return (progress_vec, drift_vec, span_vec);
    }
    let sqrt_w = (window as f64).sqrt();
    for i in (window - 1)..n {
        let start = i + 1 - window;
        let base_tr = baseline_tr_pct[i];
        if !base_tr.is_finite() || base_tr <= 0.0 {
            continue;
        }
        let mut hi = f64::NEG_INFINITY;
        let mut lo = f64::INFINITY;
        let mut has_nan = false;
        for &v in &log_close[start..=i] {
            if !v.is_finite() {
                has_nan = true;
                break;
            }
            if v > hi { hi = v; }
            if v < lo { lo = v; }
        }
        if has_nan {
            continue;
        }
        let span = (hi - lo).max(0.0);
        let net = (log_close[i] - log_close[start]).abs();
        let rw_scale = (base_tr / 100.0) * sqrt_w;
        progress_vec[i] = if span > 1e-12 { (net / span).clamp(0.0, 1.0) } else { 0.0 };
        drift_vec[i] = net / rw_scale;
        span_vec[i] = span / rw_scale;
    }
    (progress_vec, drift_vec, span_vec)
}

/// Hướng 3: Khoảng cách 2 Đường EMA (nhanh `W/4` vs chậm `W`) chuẩn hóa theo biến động nền `O(N)`.
fn compute_rolling_dual_ema_features(
    log_close: &[f64],
    baseline_tr_pct: &[f64],
    window: usize,
) -> (Vec<f64>, Vec<f64>) {
    let n = log_close.len();
    let mut sep_vec = vec![f64::NAN; n];
    let mut dev_vec = vec![f64::NAN; n];
    if window < 8 || n < window {
        return (sep_vec, dev_vec);
    }
    let w_fast = (window / 4).max(5);
    let alpha_f = 2.0 / (w_fast as f64 + 1.0);
    let alpha_s = 2.0 / (window as f64 + 1.0);
    let rw_half = ((window as f64) * 0.5).sqrt();

    let mut ema_f = f64::NAN;
    let mut ema_s = f64::NAN;
    for i in 0..n {
        let v = log_close[i];
        if !v.is_finite() {
            continue;
        }
        if !ema_f.is_finite() {
            ema_f = v;
            ema_s = v;
        } else {
            ema_f = alpha_f * v + (1.0 - alpha_f) * ema_f;
            ema_s = alpha_s * v + (1.0 - alpha_s) * ema_s;
        }
        if i + 1 >= window {
            let base_tr = baseline_tr_pct[i];
            if base_tr.is_finite() && base_tr > 0.0 {
                let norm = (base_tr / 100.0) * rw_half;
                sep_vec[i] = (ema_f - ema_s).abs() / norm;
                dev_vec[i] = (v - ema_s).abs() / norm;
            }
        }
    }
    (sep_vec, dev_vec)
}

/// 🧪 PROBE SO SÁNH 3 HƯỚNG VÒNG 3 (CÙNG VÒNG 1 CÁCH 3 + VÒNG 2 PA 4 ĐÃ HẠ NGƯỠNG SHOCK 9x)
#[derive(Clone, Debug)]
struct UnifiedGatekeeperProbe {
    method: V3Method,
    macro_horizon: Timeframe,
    required_min_natr_pct: f64,
    effective_friction_pct: f64,
    chaos_short_mins: usize,
    chaos_veto_threshold: f64,
    init_elapsed_ms: f64,
    w_main: usize,

    flatline_natr_15m: std::sync::Arc<Vec<f64>>,
    whipsaw_chaos: std::sync::Arc<Vec<f64>>,
    shock_ratio: std::sync::Arc<Vec<f64>>,
    // Mảng đặc trưng Vòng 3 (tùy method)
    f1: std::sync::Arc<Vec<f64>>,
    f2: std::sync::Arc<Vec<f64>>,
    f3: std::sync::Arc<Vec<f64>>,
    f4: std::sync::Arc<Vec<f64>>,
    f5: std::sync::Arc<Vec<f64>>,

    is_flatline: bool,
    is_whipsaw: bool,
    is_shock: bool,
    is_trending: bool,
    is_range: bool,

    counts: [usize; 6],
    flips: usize,
    prev_regime: Option<ProbeRegime>,
    per_bar_regime: Vec<Option<ProbeRegime>>,
    zones: Vec<helios::telemetry::defense_ledger::GatekeeperZoneRecord>,
    active_label: Option<&'static str>,
    active_start_bar: usize,
    active_start_ts: i64,
}

impl UnifiedGatekeeperProbe {
    fn new_for(
        method: V3Method,
        macro_horizon: Timeframe,
        required_min_natr_pct: f64,
        effective_friction_pct: f64,
        chaos_short_mins: usize,
        chaos_veto_threshold: f64,
    ) -> Self {
        Self {
            method,
            macro_horizon,
            required_min_natr_pct,
            effective_friction_pct,
            chaos_short_mins: chaos_short_mins.max(2),
            chaos_veto_threshold: chaos_veto_threshold.clamp(0.30, 0.95),
            init_elapsed_ms: 0.0,
            w_main: 0,
            flatline_natr_15m: std::sync::Arc::default(),
            whipsaw_chaos: std::sync::Arc::default(),
            shock_ratio: std::sync::Arc::default(),
            f1: std::sync::Arc::default(),
            f2: std::sync::Arc::default(),
            f3: std::sync::Arc::default(),
            f4: std::sync::Arc::default(),
            f5: std::sync::Arc::default(),
            is_flatline: false,
            is_whipsaw: false,
            is_shock: false,
            is_trending: false,
            is_range: false,
            counts: [0; 6],
            flips: 0,
            prev_regime: None,
            per_bar_regime: Vec::new(),
            zones: Vec::new(),
            active_label: None,
            active_start_bar: 0,
            active_start_ts: 0,
        }
    }

    fn export_zones_json(&self, last_bar: usize, last_ts: i64) -> String {
        let mut all = self.zones.clone();
        if let Some(lbl) = self.active_label {
            all.push(helios::telemetry::defense_ledger::GatekeeperZoneRecord {
                start_bar: self.active_start_bar,
                end_bar: last_bar,
                start_ts: self.active_start_ts,
                end_ts: last_ts,
                reason: lbl.to_string(),
            });
        }
        serde_json::to_string(&all).unwrap_or_else(|_| "[]".to_string())
    }

    fn segment_stats(&self, target: ProbeRegime) -> (usize, usize, usize) {
        let mut lens = Vec::new();
        let mut short_gaps = 0usize;
        let mut cur_len = 0usize;
        let mut last_end: Option<usize> = None;
        for (i, r) in self.per_bar_regime.iter().enumerate() {
            if *r == Some(target) {
                if cur_len == 0 {
                    if let Some(le) = last_end {
                        if i - le - 1 <= 30 {
                            short_gaps += 1;
                        }
                    }
                }
                cur_len += 1;
            } else if cur_len > 0 {
                lens.push(cur_len);
                last_end = Some(i - 1);
                cur_len = 0;
            }
        }
        if cur_len > 0 {
            lens.push(cur_len);
        }
        if lens.is_empty() {
            return (0, 0, 0);
        }
        lens.sort_unstable();
        let median = lens[lens.len() / 2];
        (lens.len(), median, short_gaps)
    }
}

impl Strategy for UnifiedGatekeeperProbe {
    fn new(_params: &HashMap<String, ParamValue>) -> Self {
        Self::new_for(V3Method::DualEmaSep, Timeframe::T2h, 0.225, 0.10, 5, 0.65)
    }

    fn init(&mut self, ctx: &mut InitContext) {
        let t0 = Instant::now();
        let base_ms = ctx.raw_data.base_bar_ms();
        let base_ns = ctx.raw_data.base_bar_ns;
        let dt_arc = ctx.raw_data.datetime.clone();
        self.per_bar_regime = vec![None; ctx.raw_data.close.len()];

        let w_flat = ctx.rolling_bars_for(Timeframe::T30m);
        let w_short = ctx.rolling_bars_for_minutes(self.chaos_short_mins);
        let w_long = ctx.rolling_bars_for(Timeframe::T2h);
        let w_main = ctx.rolling_bars_for(self.macro_horizon);
        let w_fast = (w_main / 3).max(10);
        self.w_main = w_main;

        let friction_pct = self.effective_friction_pct;

        // Vòng 1 (Cách 3): Dùng chung GlobalCache cho cả 3 hướng
        let dt_v1 = dt_arc.clone();
        self.flatline_natr_15m = ctx.add_rolling_indicator_typed(
            &[DataColumn::High, DataColumn::Low, DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ProbeV1_TrimmedNatr15m_{}", w_flat),
                params: Vec::new(),
            },
            w_flat,
            move |cols| {
                let tr = compute_session_aware_tr_pct(&dt_v1, cols[0], cols[1], cols[2], base_ns);
                vec![compute_rolling_trimmed_tr(&tr, w_flat, base_ms, 15, true)]
            },
        );

        // Vòng 2 (PA 4): Dùng chung GlobalCache cho cả 3 hướng
        let dt_v2 = dt_arc.clone();
        let v2_pair = ctx.add_rolling_multi_indicator_typed(
            &[DataColumn::High, DataColumn::Low, DataColumn::Close],
            IndicatorType::Custom {
                name: format!("ProbeV2_ChaosShock_{}_{}", w_short, w_long),
                params: Vec::new(),
            },
            w_long,
            move |cols| {
                let tr = compute_session_aware_tr_pct(&dt_v2, cols[0], cols[1], cols[2], base_ns);
                let base_tr = compute_rolling_trimmed_tr(&tr, w_long, base_ms, 15, false);
                let n = tr.len();
                let mut whipsaw = vec![f64::NAN; n];
                let mut shock = vec![f64::NAN; n];
                let friction_floor_base = friction_pct / (900_000.0 / base_ms.max(1) as f64).sqrt();
                for i in w_long.max(w_short)..n {
                    let denom = base_tr[i].max(friction_floor_base);
                    if !denom.is_finite() || denom <= 0.0 {
                        continue;
                    }
                    let mut sum_tr = 0.0;
                    let mut max_tr = 0.0_f64;
                    let mut path_sum = 0.0;
                    let mut ok = true;
                    for k in (i + 1 - w_short)..=i {
                        let t = tr[k];
                        if !t.is_finite() || !cols[2][k].is_finite() || !cols[2][k - 1].is_finite() {
                            ok = false;
                            break;
                        }
                        sum_tr += t;
                        max_tr = max_tr.max(t);
                        path_sum += (cols[2][k] - cols[2][k - 1]).abs();
                    }
                    if !ok {
                        continue;
                    }
                    let short_mean = sum_tr / (w_short as f64);
                    let net_move = (cols[2][i] - cols[2][i - w_short]).abs();
                    let er_short = if path_sum > 0.0 { (net_move / path_sum).clamp(0.0, 1.0) } else { 0.0 };
                    let excess = ((short_mean / denom) - 1.0).max(0.0);
                    whipsaw[i] = (excess * (1.0 - er_short)).tanh().clamp(0.0, 1.0);
                    shock[i] = max_tr / denom;
                }
                vec![whipsaw, shock]
            },
        );
        self.whipsaw_chaos = v2_pair[0].clone();
        self.shock_ratio = v2_pair[1].clone();

        // Vòng 3 theo từng hướng
        match self.method {
            V3Method::CPlusLean => {
                let dt_m = dt_arc.clone();
                let v3_m = ctx.add_rolling_multi_indicator_typed(
                    &[DataColumn::Open, DataColumn::High, DataColumn::Low, DataColumn::Close],
                    IndicatorType::Custom { name: format!("ProbeH1_RegMain_{}", w_main), params: Vec::new() },
                    w_main,
                    move |cols| {
                        let tr = compute_session_aware_tr_pct(&dt_m, cols[1], cols[2], cols[3], base_ns);
                        let base_tr = compute_rolling_trimmed_tr(&tr, w_main, base_ms, 15, false);
                        let log_c = compute_gap_adjusted_log_close(&dt_m, cols[0], cols[3], base_ns);
                        let (r2, drift, resid) = compute_rolling_regression_features(&log_c, &base_tr, w_main);
                        vec![r2, drift, resid]
                    },
                );
                self.f1 = v3_m[0].clone();
                self.f2 = v3_m[1].clone();
                self.f3 = v3_m[2].clone();

                let dt_f = dt_arc;
                let v3_f = ctx.add_rolling_multi_indicator_typed(
                    &[DataColumn::Open, DataColumn::High, DataColumn::Low, DataColumn::Close],
                    IndicatorType::Custom { name: format!("ProbeH1_RegFast_{}", w_fast), params: Vec::new() },
                    w_fast,
                    move |cols| {
                        let tr = compute_session_aware_tr_pct(&dt_f, cols[1], cols[2], cols[3], base_ns);
                        let base_tr = compute_rolling_trimmed_tr(&tr, w_fast, base_ms, 15, false);
                        let log_c = compute_gap_adjusted_log_close(&dt_f, cols[0], cols[3], base_ns);
                        let (r2, drift, _) = compute_rolling_regression_features(&log_c, &base_tr, w_fast);
                        vec![r2, drift]
                    },
                );
                self.f4 = v3_f[0].clone();
                self.f5 = v3_f[1].clone();
            }
            V3Method::ChannelProgress => {
                let dt_c = dt_arc;
                let v3_c = ctx.add_rolling_multi_indicator_typed(
                    &[DataColumn::Open, DataColumn::High, DataColumn::Low, DataColumn::Close],
                    IndicatorType::Custom { name: format!("ProbeH2_Chan_{}", w_main), params: Vec::new() },
                    w_main,
                    move |cols| {
                        let tr = compute_session_aware_tr_pct(&dt_c, cols[1], cols[2], cols[3], base_ns);
                        let base_tr = compute_rolling_trimmed_tr(&tr, w_main, base_ms, 15, false);
                        let log_c = compute_gap_adjusted_log_close(&dt_c, cols[0], cols[3], base_ns);
                        let (prog, drift, span) = compute_rolling_channel_features(&log_c, &base_tr, w_main);
                        vec![prog, drift, span]
                    },
                );
                self.f1 = v3_c[0].clone();
                self.f2 = v3_c[1].clone();
                self.f3 = v3_c[2].clone();
            }
            V3Method::DualEmaSep => {
                let dt_e = dt_arc;
                let v3_e = ctx.add_rolling_multi_indicator_typed(
                    &[DataColumn::Open, DataColumn::High, DataColumn::Low, DataColumn::Close],
                    IndicatorType::Custom { name: format!("ProbeH3_DualEma_{}", w_main), params: Vec::new() },
                    w_main,
                    move |cols| {
                        let tr = compute_session_aware_tr_pct(&dt_e, cols[1], cols[2], cols[3], base_ns);
                        let base_tr = compute_rolling_trimmed_tr(&tr, w_main, base_ms, 15, false);
                        let log_c = compute_gap_adjusted_log_close(&dt_e, cols[0], cols[3], base_ns);
                        let (sep, dev) = compute_rolling_dual_ema_features(&log_c, &base_tr, w_main);
                        vec![sep, dev]
                    },
                );
                self.f1 = v3_e[0].clone();
                self.f2 = v3_e[1].clone();
            }
        }

        self.init_elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    }

    fn next(&mut self, tick: &mut TickContext) {
        let i = tick.i;
        let flat_val = self.flatline_natr_15m.get(i).copied().unwrap_or(f64::NAN);
        let whip_val = self.whipsaw_chaos.get(i).copied().unwrap_or(f64::NAN);
        let shock_val = self.shock_ratio.get(i).copied().unwrap_or(f64::NAN);
        let v1 = self.f1.get(i).copied().unwrap_or(f64::NAN);
        let v2 = self.f2.get(i).copied().unwrap_or(f64::NAN);

        if !flat_val.is_finite()
            || !whip_val.is_finite()
            || !shock_val.is_finite()
            || !v1.is_finite()
            || !v2.is_finite()
        {
            return;
        }

        // Vòng 1 Hysteresis (10%)
        if !self.is_flatline {
            if flat_val <= 0.0 || flat_val < self.required_min_natr_pct {
                self.is_flatline = true;
            }
        } else if flat_val >= self.required_min_natr_pct * 1.10 {
            self.is_flatline = false;
        }

        // Vòng 2A: Whipsaw 2 chiều (dùng ngưỡng từ DNA đã lưu, đệm hồi phục 0.10)
        let whip_enter = self.chaos_veto_threshold;
        let whip_exit = (whip_enter - 0.10).max(0.05);
        if !self.is_whipsaw {
            if whip_val >= whip_enter { self.is_whipsaw = true; }
        } else if whip_val < whip_exit {
            self.is_whipsaw = false;
        }

        // Vòng 2B: Shock 1 chiều cực đoan (t_enter=9.0x, t_exit=5.0x — chỉ thiên tai thật sự, không băm nát sóng Trend)
        if !self.is_shock {
            if shock_val >= 9.0 { self.is_shock = true; }
        } else if shock_val < 5.0 {
            self.is_shock = false;
        }

        // Vòng 3 theo từng hướng
        match self.method {
            V3Method::CPlusLean => {
                let r2_m = v1;
                let dr_m = v2;
                let res_m = self.f3.get(i).copied().unwrap_or(f64::NAN);
                let r2_f = self.f4.get(i).copied().unwrap_or(f64::NAN);
                let dr_f = self.f5.get(i).copied().unwrap_or(f64::NAN);
                if !res_m.is_finite() || !r2_f.is_finite() || !dr_f.is_finite() { return; }

                let main_trend = r2_m >= 0.30 && dr_m.abs() >= 1.10;
                let fast_trend = r2_f >= 0.45 && dr_f.abs() >= 1.40;
                let strong_opp = main_trend && r2_f >= 0.55 && dr_f.abs() >= 1.30 && (dr_m * dr_f < 0.0);

                if strong_opp {
                    self.is_trending = false;
                    self.is_range = false;
                } else {
                    let enter_t = main_trend || (r2_m < 0.30 && fast_trend);
                    let stay_t = (r2_m >= 0.20 && dr_m.abs() >= 0.80) || (r2_f >= 0.35 && dr_f.abs() >= 1.00);
                    if !self.is_trending {
                        if enter_t { self.is_trending = true; self.is_range = false; }
                    } else if !stay_t {
                        self.is_trending = false;
                    }
                    if !self.is_trending {
                        // Bỏ hẳn khóa cửa sổ phụ `r2_f` khỏi RangeBound để không giết hộp đi ngang có sóng con!
                        let enter_r = r2_m <= 0.25 && dr_m.abs() <= 0.85 && res_m <= 0.90;
                        let stay_r = r2_m <= 0.35 && dr_m.abs() <= 1.05 && res_m <= 1.05;
                        if !self.is_range {
                            if enter_r { self.is_range = true; }
                        } else if !stay_r {
                            self.is_range = false;
                        }
                    }
                }
            }
            V3Method::ChannelProgress => {
                let prog = v1;
                let drift = v2;
                let span = self.f3.get(i).copied().unwrap_or(f64::NAN);
                if !span.is_finite() { return; }

                if !self.is_trending {
                    if prog >= 0.50 && drift >= 1.10 {
                        self.is_trending = true;
                        self.is_range = false;
                    }
                } else if prog < 0.35 || drift < 0.75 {
                    self.is_trending = false;
                }
                if !self.is_trending {
                    if !self.is_range {
                        if prog <= 0.32 && drift <= 0.80 && span <= 2.40 {
                            self.is_range = true;
                        }
                    } else if prog > 0.42 || drift > 1.05 || span > 2.80 {
                        self.is_range = false;
                    }
                }
            }
            V3Method::DualEmaSep => {
                let sep = v1;
                let dev = v2;
                if !self.is_trending {
                    if sep >= 0.65 {
                        self.is_trending = true;
                        self.is_range = false;
                    }
                } else if sep < 0.45 {
                    self.is_trending = false;
                }
                if !self.is_trending {
                    if !self.is_range {
                        if sep <= 0.35 && dev <= 1.30 {
                            self.is_range = true;
                        }
                    } else if sep > 0.48 || dev > 1.65 {
                        self.is_range = false;
                    }
                }
            }
        }

        let regime = if self.is_flatline {
            ProbeRegime::Flatline
        } else if self.is_shock {
            ProbeRegime::Shock
        } else if self.is_whipsaw {
            ProbeRegime::Whipsaw
        } else if self.is_trending {
            ProbeRegime::Trending
        } else if self.is_range {
            ProbeRegime::RangeBound
        } else {
            ProbeRegime::Neutral
        };

        if i < self.per_bar_regime.len() {
            self.per_bar_regime[i] = Some(regime);
        }
        let idx = match regime {
            ProbeRegime::Trending => 0,
            ProbeRegime::RangeBound => 1,
            ProbeRegime::Neutral => 2,
            ProbeRegime::Whipsaw => 3,
            ProbeRegime::Shock => 4,
            ProbeRegime::Flatline => 5,
        };
        self.counts[idx] += 1;
        if let Some(prev) = self.prev_regime {
            if prev != regime {
                self.flips += 1;
            }
        }
        self.prev_regime = Some(regime);

        let ts_ms = tick.current_timestamp_ms().unwrap_or(0);
        let lbl = regime.zone_label();
        if self.active_label != lbl {
            if let Some(old_lbl) = self.active_label.take() {
                self.zones.push(helios::telemetry::defense_ledger::GatekeeperZoneRecord {
                    start_bar: self.active_start_bar,
                    end_bar: i,
                    start_ts: self.active_start_ts,
                    end_ts: ts_ms,
                    reason: old_lbl.to_string(),
                });
            }
            if let Some(new_lbl) = lbl {
                self.active_label = Some(new_lbl);
                self.active_start_bar = i;
                self.active_start_ts = ts_ms;
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let guard = common::init_logging(STRATEGY_ID)?;
    let (db_store, monitor) = common::setup_sqlite_and_monitor(STRATEGY_ID, 2400)?;

    let mut candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    let expected_min_bars = (FETCH_DAYS * 24 * 60) as usize * 80 / 100;
    if candles.len() < expected_min_bars {
        println!(
            "📥 [Data] Đang tải {} ngày {} từ Binance (chỉ tải 1 lần, lưu cache SQLite)...",
            FETCH_DAYS, SYMBOL
        );
        let syncer = InitialSync::new(db_store.clone(), monitor);
        let _ = syncer.ensure_history(SYMBOL, FETCH_DAYS).await;
        let _ = syncer.fill_gap(SYMBOL, FETCH_DAYS).await;
        candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    } else {
        println!(
            "⚡ [Data Cache] Nạp sẵn {} nến {} ({:.1} ngày) từ SQLite cache.",
            candles.len(),
            SYMBOL,
            candles.len() as f64 / 1440.0
        );
    }

    if candles.is_empty() {
        eprintln!("❌ Không có dữ liệu nến để chạy diagnostic!");
        return Ok(());
    }

    // 🔌 CÔNG TẮC CÔ LẬP SCANNER & REGIME:
    // - Bước 2 (GA 30 ngày): chỉ `MomentumIgnition` + chỉ `Trending`
    let stage_scanners = ActiveScanners::only(ScannerId::MomentumIgnition);
    let stage_regimes = ActiveRegimes::only_trending();

    let _ = STAGE_ACTIVE_SCANNERS.set(stage_scanners);
    let _ = STAGE_ACTIVE_REGIMES.set(stage_regimes);

    let market_ctx = RuntimeMarketContext {
        leverage: Some(LEVERAGE),
        max_margin_pct: Some(0.10),
        risk_per_trade_pct: Some(0.015),
        min_order_usd: Some(21.0),
        taker_fee_rate: Some(COMMISSION_RATE),
        ..Default::default()
    };

    let raw = HeliosBridge::candles_to_raw_cache(&candles);
    let train_window_days = (candles.len() as f64 / 1440.0).max(1.0);

    // 🧬 PHA TỐI ƯU NHANH (TÙY CHỌN QUA ENABLE_GA, KHÔNG OOS / KHÔNG WALK-FORWARD)
    let has_active_scanner = stage_scanners != ActiveScanners::all_disabled();
    let best_dna: Option<Vec<f64>> = if ENABLE_GA && !has_active_scanner {
        println!(
            "⚠️ [GA SKIPPED] ENABLE_GA = true nhưng đang tắt sạch cả 5 Scanner (Chặng A -> 0 lệnh). \
             Tự động bỏ qua GA và chạy kiểm tra tĩnh nhanh!"
        );
        None
    } else if ENABLE_GA {
        let config_path = common::resolve_strategy_config_path("helios");
        let file = File::open(&config_path)?;
        let reader = BufReader::new(file);
        let full_config: FullOptimizerConfig = serde_json::from_reader(reader)?;

        let prospector_db = format!("examples/storage/{}_prospector.db", STRATEGY_ID);
        let db_path = Path::new(&prospector_db);
        if db_path.exists() {
            if db_path.is_dir() {
                let _ = std::fs::remove_dir_all(db_path);
            } else {
                let _ = std::fs::remove_file(db_path);
            }
        }

        let mut prospector_config = full_config.prospector;
        prospector_config.db_path = prospector_db;
        let fitness_cfg = full_config.fitness.unwrap_or_default();
        let et_cfg = full_config.early_termination.unwrap_or_default();

        let ga_backtest = BacktestBuilder::new()
            .raw_data(raw.clone())
            .cash(INITIAL_CASH)
            .commission(COMMISSION_RATE)
            .margin(1.0 / LEVERAGE)
            .trade_on_close(true)
            .exclusive_orders(true)
            .hedging(false)
            .finalize_trades(true)
            .fractional_unit(Some(FRACTIONAL_UNIT))
            .cache_config(full_config.cache_config.unwrap_or_default())
            .calculate_metrics(&[
                StatItem::ReturnPct,
                StatItem::TotalTrades,
                StatItem::WinRatePct,
                StatItem::MaxDrawdownPct,
                StatItem::SharpeRatio,
                StatItem::SortinoRatio,
                StatItem::ProfitFactor,
                StatItem::AvgTradePct,
            ])
            .early_termination(EarlyTermination::Any(vec![
                EarlyTermination::MaxDrawdown(et_cfg.max_drawdown_pct),
                EarlyTermination::WarmupMinTrades {
                    after_bars: et_cfg.warmup_bars,
                    min_trades: et_cfg.min_trades,
                },
            ]))
            .early_termination_penalty(|term_info| match &term_info.reason {
                TerminationReason::MaxDrawdownExceeded { current_pct, .. } => -5000.0 - current_pct,
                TerminationReason::WarmupStagnant {
                    bars_checked,
                    trades_count,
                    ..
                } => {
                    let days = (*bars_checked as f64 / 1440.0).max(1.0);
                    let trades_per_day = *trades_count as f64 / days;
                    -2000.0 * (1.0 - trades_per_day)
                }
                _ => -5000.0 - (term_info.total_bars - term_info.bar_index) as f64 * 0.1,
            })
            .market_context(market_ctx.clone())
            .build()?;

        let mut prospector = Prospector::new(prospector_config)?;
        prospector.add_initial_job(helios::config::HeliosConfigV3::parameter_defs());

        println!(
            "🧬 [STAGE GA] Chạy 1 vòng GA Optimizer trên {:.1} ngày (ActiveScanners={:?}, ActiveRegimes={:?})...",
            train_window_days, stage_scanners, stage_regimes
        );
        let ga_t0 = Instant::now();
        let objective = move |stats: &ferro_trade::stats::Stats| {
            ProspectorRunner::calculate_enhanced_fitness_for_window(
                stats,
                LEVERAGE,
                &fitness_cfg,
                train_window_days,
            )
        };
        prospector.run::<StageHeliosStrategy, _>(ga_backtest, objective);
        println!("✅ [STAGE GA] Hoàn tất tối ưu nhanh sau {:?}.", ga_t0.elapsed());

        let champs = prospector.champions.read();
        if let Some(best) = champs.first() {
            println!(
                "🏆 [CHAMPION IN-SAMPLE] Fitness: {:.4} | Return: {:+.2}% | MaxDD: {:.2}% | Trades: {} | WR: {:.1}%",
                best.fitness,
                best.stats.return_pct,
                best.stats.max_drawdown_pct,
                best.stats.total_trades,
                best.stats.win_rate_pct
            );
            best.dna.clone()
        } else {
            println!("⚠️ [STAGE GA] Không tìm thấy Champion hợp lệ -> dùng DNA mặc định.");
            None
        }
    } else {
        None
    };

    // 🔬 CHẠY LẠI 1 LƯỢT BACKTEST CÓ TELEMETRY ĐỂ XUẤT 1 FILE HTML BÁO CÁO DUY NHẤT
    let backtest = BacktestBuilder::new()
        .raw_data(raw.clone())
        .cash(INITIAL_CASH)
        .commission(COMMISSION_RATE)
        .margin(1.0 / LEVERAGE)
        .trade_on_close(true)
        .exclusive_orders(true)
        .hedging(false)
        .finalize_trades(true)
        .fractional_unit(Some(FRACTIONAL_UNIT))
        .build()?;

    let mut strategy = HeliosStrategyV3::default();
    strategy.set_telemetry_enabled(true);
    strategy.set_active_scanners(stage_scanners);
    strategy.set_active_regimes(stage_regimes);
    strategy.update_market_context(&market_ctx);
    if let Some(ref dna) = best_dna {
        strategy.update_from_dna(dna);
    }

    let t0 = Instant::now();
    let result = backtest.run(&mut strategy)?;
    let elapsed = t0.elapsed();

    println!("\n=== HELIOS STAGE CHECK DIAGNOSTIC ({:?}) ===", elapsed);
    println!(
        "Mode: {} | ActiveScanners: {:?} | ActiveRegimes: {:?}",
        if best_dna.is_some() { "GA_CHAMPION_30D" } else { "STATIC_DEFAULT" },
        stage_scanners,
        stage_regimes
    );
    println!(
        "Trades: {} | Return: {:+.2}% | Max DD: {:.2}% | WinRate: {:.1}%",
        result.stats.total_trades,
        result.stats.return_pct,
        result.stats.max_drawdown_pct,
        result.stats.win_rate_pct
    );

    if let Some(ref ledger) = strategy.defense_ledger {
        let n = candles.len().max(1) as f64;
        println!("\n📊 PHÂN BỔ REGIME GATEKEEPER ({} nến):", candles.len());
        println!(
            "  🟢 TRENDING     : {:>6} bars ({:>5.1}%)",
            ledger.trending_bars,
            ledger.trending_bars as f64 * 100.0 / n
        );
        println!(
            "  🔴 RANGE_BOUND  : {:>6} bars ({:>5.1}%)",
            ledger.range_bound_bars,
            ledger.range_bound_bars as f64 * 100.0 / n
        );
        println!(
            "  🟠 CHAOS_WHIPSAW: {:>6} bars ({:>5.1}%)",
            ledger.chaos_whipsaw_bars,
            ledger.chaos_whipsaw_bars as f64 * 100.0 / n
        );
        println!(
            "  ⚪ FLATLINE     : {:>6} bars ({:>5.1}%)",
            ledger.volatility_flatline_bars,
            ledger.volatility_flatline_bars as f64 * 100.0 / n
        );
        println!(
            "  🟡 FLASH_CRASH  : {:>6} bars ({:>5.1}%)",
            ledger.flash_crash_freeze_bars,
            ledger.flash_crash_freeze_bars as f64 * 100.0 / n
        );
        println!(
            "  🟣 DATA_ANOMALY : {:>6} bars ({:>5.1}%)",
            ledger.data_anomaly_bars,
            ledger.data_anomaly_bars as f64 * 100.0 / n
        );
    }

    // In thông số DNA cốt lõi của Champion (Gatekeeper + MomentumIgnition) để đối chiếu trực tiếp với đồ thị HTML
    let ind = &strategy.config.indicators;
    let mr = &strategy.config.macro_regime;
    let mom = &strategy.config.tactical_sniper.momentum;
    let risk_stop = &strategy.config.risk_management.stop_management;
    println!("\n🧬 CHAMPION DNA (GATEKEEPER + MOMENTUM):");
    println!(
        "  Gatekeeper: macro_tf={:?} | ema_slow={:.1}h (fast_r={:.2}) | min_er={:.2} | min_dir_force={:.2} | range_r={:.2} | natr_p={} | natr_mult={:.2} | chaos_p={} | chaos_thr={:.2}",
        ind.macro_timeframe, mr.ema_slow_hours, mr.ema_fast_ratio, mr.min_trending_er, mr.min_dir_force,
        mr.range_threshold_ratio, ind.natr.period, mr.min_natr_friction_mult, ind.micro_chaos.period, mr.chaos_veto_threshold
    );
    println!(
        "  Momentum  : bb_mom=(tf={:?}, p={}, dev={:.2}) | act={:.2} | squeeze={:.2} | max_ext={:.2} | min_clv={:.2} | max_adv_sl={:.2}",
        ind.bbands_momentum.timeframe, ind.bbands_momentum.period, ind.bbands_momentum.nbdev,
        mom.min_activation_score, mom.squeeze_threshold,
        mom.max_breakout_extension_atr, mom.min_clv, mom.max_adverse_slope
    );
    println!(
        "  Risk 1R   : atr_sl=(tf={:?}, p={}) | sl_floor={:.2} | arm={:.2} | trail_r={:.2}",
        ind.atr_sl.timeframe, ind.atr_sl.period,
        risk_stop.sl_atr_floor_mult, risk_stop.arm_atr, risk_stop.trail_ratio
    );

    // 💾 LƯU CHAMPION DNA RA FILE JSON CÙNG THƯ MỤC `examples/` ĐỂ TÁI SỬ DỤNG CHO PROBE
    if let Some(ref dna) = best_dna {
        let saved = SavedStageDna {
            symbol: SYMBOL.to_string(),
            dna: dna.clone(),
            macro_timeframe: ind.macro_timeframe,
            min_natr_friction_mult: mr.min_natr_friction_mult,
            micro_chaos_period: ind.micro_chaos.period,
            chaos_veto_threshold: mr.chaos_veto_threshold,
        };
        let json_str = serde_json::to_string_pretty(&saved)?;
        std::fs::write(SAVED_DNA_PATH, json_str)?;
        println!("💾 [DNA SAVED] Đã lưu Champion DNA ra: {}", SAVED_DNA_PATH);
    }

    // Đọc lại bộ DNA đã lưu từ file JSON để chạy kiểm chứng Probe (nếu chưa có thì dùng mặc định)
    let probe_dna: Option<SavedStageDna> = std::fs::read_to_string(SAVED_DNA_PATH)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let (probe_macro_tf, probe_natr_mult, probe_chaos_p, probe_chaos_thr) = match probe_dna {
        Some(ref s) => {
            println!(
                "📂 [PROBE DNA LOADED] Nạp từ {} -> macro_tf={:?} | natr_mult={:.2} | chaos_p={} | chaos_thr={:.2}",
                SAVED_DNA_PATH, s.macro_timeframe, s.min_natr_friction_mult, s.micro_chaos_period, s.chaos_veto_threshold
            );
            (s.macro_timeframe, s.min_natr_friction_mult, s.micro_chaos_period, s.chaos_veto_threshold)
        }
        None => (Timeframe::T2h, 2.25, 5, 0.65),
    };

    // 🧪 ĐỐI CHỨNG KHÁCH QUAN 3 HƯỚNG VÒNG 3 CÙNG LÚC DÙNG ĐÚNG BỘ DNA ĐÃ LƯU
    let effective_friction_pct = (2.0 * COMMISSION_RATE + 0.0002) * 100.0; // 0.10%
    let required_min_natr_pct = effective_friction_pct * probe_natr_mult;

    // Tìm trước Top 5 sóng Trend 4h rõ nhất & Top 5 hộp Đi Ngang 4h sạch nhất trên 30 ngày để chấm điểm công bằng
    let w_eval = 240usize;
    let mut trend_windows: Vec<(f64, usize)> = Vec::new();
    let mut range_windows: Vec<(f64, usize)> = Vec::new();
    let mut idx_scan = 0usize;
    while idx_scan + w_eval <= candles.len() {
        let c0 = candles[idx_scan].close;
        let c1 = candles[idx_scan + w_eval - 1].close;
        let pct = (c1 - c0) / c0 * 100.0;
        let mut hi = f64::NEG_INFINITY;
        let mut lo = f64::INFINITY;
        for c in &candles[idx_scan..(idx_scan + w_eval)] {
            if c.high > hi { hi = c.high; }
            if c.low < lo { lo = c.low; }
        }
        let span = (hi - lo) / c0 * 100.0;
        let eff = if span > 0.0 { pct.abs() / span } else { 0.0 };
        if pct.abs() >= 2.5 && eff >= 0.60 {
            trend_windows.push((pct.abs(), idx_scan));
        }
        if pct.abs() <= 0.30 && (0.60..=1.80).contains(&span) {
            range_windows.push((pct.abs(), idx_scan));
        }
        idx_scan += 60;
    }
    trend_windows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut top5_trends: Vec<usize> = Vec::new();
    for &(_, st) in &trend_windows {
        if top5_trends.iter().all(|&p| st.abs_diff(p) >= w_eval) {
            top5_trends.push(st);
            if top5_trends.len() >= 5 { break; }
        }
    }
    range_windows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut top5_ranges: Vec<usize> = Vec::new();
    for &(_, st) in &range_windows {
        if top5_ranges.iter().all(|&p| st.abs_diff(p) >= w_eval) {
            top5_ranges.push(st);
            if top5_ranges.len() >= 5 { break; }
        }
    }

    println!(
        "\n🧪 SO SÁNH KHÁCH QUAN 3 HƯỚNG VÒNG 3 VỚI CHAMPION DNA (Tầm nhìn {:?} | natr_mult={:.2} -> {:.3}% | chaos_p={} | chaos_thr={:.2} | Shock=9x):",
        probe_macro_tf,
        probe_natr_mult,
        required_min_natr_pct,
        probe_chaos_p,
        probe_chaos_thr
    );
    let last_bar = candles.len().saturating_sub(1);
    let last_ts = candles.last().map(|c| c.timestamp).unwrap_or(0);
    for method in [V3Method::CPlusLean, V3Method::ChannelProgress, V3Method::DualEmaSep] {
        let mut probe = UnifiedGatekeeperProbe::new_for(
            method,
            probe_macro_tf,
            required_min_natr_pct,
            effective_friction_pct,
            probe_chaos_p,
            probe_chaos_thr,
        );
        let _ = backtest.run(&mut probe)?;
        let total = probe.counts.iter().sum::<usize>().max(1) as f64;
        let (t_segs, t_med, t_gaps) = probe.segment_stats(ProbeRegime::Trending);
        let (r_segs, r_med, _) = probe.segment_stats(ProbeRegime::RangeBound);

        let avg_top5_trend: f64 = if top5_trends.is_empty() {
            0.0
        } else {
            top5_trends.iter().map(|&st| {
                let hit = probe.per_bar_regime[st..(st + w_eval)]
                    .iter()
                    .filter(|&&r| r == Some(ProbeRegime::Trending))
                    .count();
                hit as f64 * 100.0 / (w_eval as f64)
            }).sum::<f64>() / (top5_trends.len() as f64)
        };
        let avg_top5_range: f64 = if top5_ranges.is_empty() {
            0.0
        } else {
            top5_ranges.iter().map(|&st| {
                let hit = probe.per_bar_regime[st..(st + w_eval)]
                    .iter()
                    .filter(|&&r| r == Some(ProbeRegime::RangeBound))
                    .count();
                hit as f64 * 100.0 / (w_eval as f64)
            }).sum::<f64>() / (top5_ranges.len() as f64)
        };

        let probe_dir = format!("{}/{}", guard.log_dir, method.folder());
        let _ = std::fs::create_dir_all(&probe_dir);
        let probe_zones_json = probe.export_zones_json(last_bar, last_ts);
        let p_html = VisualReportGenerator::generate(
            SYMBOL,
            &candles,
            &[],
            &[],
            Some(&probe_zones_json),
            INITIAL_CASH,
            &probe_dir,
        )?;

        println!("\n  🔹 {} (init {:.1}ms | {} lần đổi pha):", method.label(), probe.init_elapsed_ms, probe.flips);
        println!(
            "     Phân bổ: 🟢 TREND {:>4.1}% | 🔴 RANGE {:>4.1}% | ⚪ NEUTRAL {:>4.1}% | 🟠 WHIP {:>4.1}% | 🟡 SHOCK {:>4.1}% | ⬜ FLAT {:>4.1}%",
            probe.counts[0] as f64 * 100.0 / total,
            probe.counts[1] as f64 * 100.0 / total,
            probe.counts[2] as f64 * 100.0 / total,
            probe.counts[3] as f64 * 100.0 / total,
            probe.counts[4] as f64 * 100.0 / total,
            probe.counts[5] as f64 * 100.0 / total,
        );
        println!(
            "     Liền mạch: TREND {} mảnh (trung vị {}m, đứt đoạn ngắn <=30m: {} lần) | RANGE {} mảnh (trung vị {}m)",
            t_segs, t_med, t_gaps, r_segs, r_med
        );
        println!(
            "     🎯 ĐIỂM BẮT ĐÚNG: Top 5 Sóng Trend 4h = {:>5.1}% | Top 5 Hộp Range 4h = {:>5.1}%",
            avg_top5_trend, avg_top5_range
        );
        println!("     🎨 HTML: {}", p_html);
    }

    let mut running_eq = INITIAL_CASH;
    let paper_trades: Vec<PaperTradeRecord> = result
        .trades
        .iter()
        .enumerate()
        .map(|(idx, t)| {
            let is_long = t.size >= 0.0;
            let exit_price = t.exit_price.unwrap_or(t.entry_price);
            let raw_pnl = if is_long {
                (exit_price - t.entry_price) * t.size.abs()
            } else {
                (t.entry_price - exit_price) * t.size.abs()
            };
            let net_pnl = raw_pnl - t.commission;
            running_eq += net_pnl;
            let margin_used = (t.entry_price * t.size.abs() / LEVERAGE).max(1e-9);
            let pnl_pct = (net_pnl / margin_used) * 100.0;
            PaperTradeRecord {
                id: idx + 1,
                pos_type: if is_long {
                    PositionType::Long
                } else {
                    PositionType::Short
                },
                entry_price: t.entry_price,
                exit_price,
                entry_timestamp: t.entry_time_ns.unwrap_or(0) / 1_000_000,
                exit_timestamp: t.exit_time_ns.unwrap_or(0) / 1_000_000,
                bars_held: t.exit_bar.unwrap_or(t.entry_bar).saturating_sub(t.entry_bar),
                exit_reason: ExitReason::StrategySignalClose,
                opening_playbook_tag: t.tag.clone(),
                net_pnl,
                pnl_pct,
                equity_after: running_eq,
                mfe_pct: 0.0,
                mae_pct: 0.0,
            }
        })
        .collect();

    let zones_json = strategy.get_gatekeeper_zones_json();
    let html_path = VisualReportGenerator::generate(
        SYMBOL,
        &candles,
        &paper_trades,
        &[],
        zones_json.as_deref(),
        INITIAL_CASH,
        &guard.log_dir,
    )?;
    println!(
        "\n🎨 [VISUAL REPORT] Mở file HTML sau để soi trực quan Gatekeeper/Scanners:\n   {}",
        html_path
    );

    Ok(())
}

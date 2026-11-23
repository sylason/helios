// strategies_backtests/helios/tests/matrix.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;

use helios::strategy::sensors::HeliosSensors;
use helios::config::HeliosConfigV3;
use helios::matrix::MarketMatrixV3;

#[test]
fn test_orthogonal_matrix_honest_nan_propagation() {
    let mut sensors = HeliosSensors::default();
    let len = 10;
    // Giả lập dữ liệu có chứa NaN trong chaos_ratio, chaos_er, pdi/mdi, bb_atr
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.natr = Arc::new(vec![f64::NAN; len]);
    sensors.bb_upper = Arc::new(vec![105.0; len]);
    sensors.bb_lower = Arc::new(vec![95.0; len]);
    sensors.bb_middle = Arc::new(vec![100.0; len]);
    sensors.bb_atr = Arc::new(vec![f64::NAN; len]);
    sensors.adx = Arc::new(vec![f64::NAN; len]);
    sensors.pdi = Arc::new(vec![f64::NAN; len]);
    sensors.mdi = Arc::new(vec![f64::NAN; len]);
    sensors.chaos_ratio = Arc::new(vec![f64::NAN; len]);
    sensors.chaos_er = Arc::new(vec![f64::NAN; len]);
    sensors.efficiency_ratio = Arc::new(vec![f64::NAN; len]);
    sensors.z_score = Arc::new(vec![f64::NAN; len]);
    sensors.vol_z_score = Arc::new(vec![f64::NAN; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // Chặng 4A Honest NaN Policy: cả 3 trục đều truyền NaN trung thực về cho Gatekeeper::DataAnomaly
    for i in 0..len {
        assert!(matrix.directional_force[i].is_nan(), "NaN DI phải truyền NaN tại index {}", i);
        assert!(matrix.squeeze_intensity[i].is_nan(), "NaN bb_atr phải truyền NaN tại index {}", i);
        assert!(matrix.chaos_index[i].is_nan(), "NaN chaos phải truyền NaN tại index {}", i);
        // Ticket #1: directional_force_or KHÔNG được nuốt NaN tường minh trong matrix
        assert!(
            matrix.directional_force_or(i, &sensors).is_nan(),
            "directional_force_or phải giữ nguyên NaN tường minh tại index {}",
            i
        );
    }
}

#[test]
fn test_whipsaw_discrimination_chaos_index_no_ceiling_trap() {
    let mut sensors = HeliosSensors::default();
    let len = 50;
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.natr = Arc::new(vec![3.0; len]);
    sensors.bb_upper = Arc::new(vec![105.0; len]);
    sensors.bb_lower = Arc::new(vec![95.0; len]);
    sensors.bb_middle = Arc::new(vec![100.0; len]);
    sensors.bb_atr = Arc::new(vec![3.0; len]);
    sensors.adx = Arc::new(vec![12.0; len]);
    sensors.pdi = Arc::new(vec![20.0; len]);
    sensors.mdi = Arc::new(vec![20.0; len]);

    // Giả lập bão Whipsaw mạnh (chaos_ratio = 3.5, chaos_er = 0.25 => energy = 2.5 * 0.75 = 1.875 => tanh = 0.954 > 0.85!)
    // Công thức cũ bị kẹt trần 1 - ER = 0.75 nên không bao giờ chạm được DNA chaos_veto_threshold = 0.80..0.85!
    let mut chaos_vec = vec![0.8; len];
    let mut er_vec = vec![0.8; len];
    for k in (len - 15)..len {
        chaos_vec[k] = 3.5;
        er_vec[k] = 0.25;
    }
    sensors.chaos_ratio = Arc::new(chaos_vec);
    sensors.chaos_er = Arc::new(er_vec);
    // Cố tình đặt efficiency_ratio khác để chứng minh chaos_index chỉ dùng chaos_er (không bị ô nhiễm khung)
    sensors.efficiency_ratio = Arc::new(vec![1.0; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    for i in (len - 15)..len {
        let chaos = matrix.chaos_index[i];
        assert!(
            chaos > 0.85,
            "PA B: chaos_index ({:.4}) phải vượt trần cũ 1-ER=0.75 và phủ trọn DNA max 0.85!",
            chaos
        );
    }
}

#[test]
fn test_directional_force_asset_agnostic() {
    let mut sensors_eth = HeliosSensors::default();
    let mut sensors_doge = HeliosSensors::default();
    let len = 10;

    sensors_eth.closes = Arc::new(vec![2500.0; len]);
    sensors_eth.pdi = Arc::new(vec![35.0; len]);
    sensors_eth.mdi = Arc::new(vec![15.0; len]);

    sensors_doge.closes = Arc::new(vec![0.10; len]);
    sensors_doge.pdi = Arc::new(vec![35.0; len]);
    sensors_doge.mdi = Arc::new(vec![15.0; len]);

    let config = HeliosConfigV3::default();
    let matrix_eth = MarketMatrixV3::from_sensors(&config, &sensors_eth);
    let matrix_doge = MarketMatrixV3::from_sensors(&config, &sensors_doge);

    for i in 0..len {
        let force_eth = matrix_eth.directional_force[i];
        let force_doge = matrix_doge.directional_force[i];
        assert_eq!(force_eth, force_doge, "directional_force phải giống nhau bất kể thị giá");
        assert!((force_eth - 0.20).abs() < 1e-6);
    }
}

#[test]
fn test_super_trend_low_chaos() {
    // Super Trend: chaos_ratio rất lớn (4.0) nhưng chaos_er -> 1.0 (đi thẳng mượt) => chaos_index ~ 0.0
    let mut sensors = HeliosSensors::default();
    let len = 20;
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.chaos_ratio = Arc::new(vec![4.0; len]);
    sensors.chaos_er = Arc::new(vec![0.995; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    let last_idx = len - 1;
    assert!(
        matrix.chaos_index[last_idx] < 0.02,
        "Super Trend mượt (chaos_er = 0.995) phải cho chaos_index ({:.4}) < 0.02!",
        matrix.chaos_index[last_idx]
    );
}

#[test]
fn test_squeeze_continuous_and_nbdev_invariance() {
    // PA 3B+: squeeze_intensity = 1 / (1 + ((bb_w / nbdev) / (1.5 * bb_atr))^2)
    // Phải bất biến 100% khi thay đổi nbdev (1.5 vs 2.0 vs 3.0) cùng sigma & bb_atr!
    let len = 50;
    let sigma = 1.0; // 2 * sigma = 2.0
    let atr = 10.0 / 3.0; // 1.5 * atr = 5.0 => ratio = 2.0 / 5.0 = 0.4 => sqz = 1 / 1.16 ≈ 0.86207

    let mut results = Vec::new();
    for &nbdev in &[1.5_f64, 2.0, 2.5, 3.0] {
        let mut sensors = HeliosSensors::default();
        sensors.closes = Arc::new(vec![100.0; len]);
        sensors.bb_nbdev = nbdev;
        sensors.bb_upper = Arc::new(vec![100.0 + nbdev * sigma; len]);
        sensors.bb_lower = Arc::new(vec![100.0 - nbdev * sigma; len]);
        sensors.bb_atr = Arc::new(vec![atr; len]);

        let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);
        results.push(matrix.squeeze_intensity[0]);
    }

    let expected = 1.0 / (1.0 + 0.4_f64 * 0.4_f64);
    for (idx, &val) in results.iter().enumerate() {
        assert!(
            (val - expected).abs() < 1e-9,
            "Case {}: squeeze ({:.9}) phải bất biến theo nbdev và bằng {:.9}",
            idx, val, expected
        );
    }

    // Kiểm tra bung nén mở rộng: sigma tăng lớn => squeeze tụt xuống đáy (< 0.20)
    let mut sensors_wide = HeliosSensors::default();
    sensors_wide.closes = Arc::new(vec![100.0; 10]);
    sensors_wide.bb_nbdev = 2.0;
    sensors_wide.bb_upper = Arc::new(vec![115.5; 10]); // bb_w = 31 => bb_w/2 = 15.5
    sensors_wide.bb_lower = Arc::new(vec![84.5; 10]);
    sensors_wide.bb_atr = Arc::new(vec![10.0 / 3.0; 10]); // 1.5 * atr = 5.0 => ratio = 3.1
    let m_wide = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors_wide);
    assert!(m_wide.squeeze_intensity[9] < 0.20);
}

#[test]
fn test_squeeze_subcent_token_precision() {
    // Token giá siêu nhỏ $1e-10 (không còn bị floor 1e-9 cắt về 0.0!)
    let len = 5;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![1e-10; len]);
    sensors.bb_nbdev = 2.0;
    let sigma = 0.75e-12; // 2*sigma = 1.5e-12; 1.5*atr = 1.5e-12 => ratio = 1.0 => sqz = 0.50
    sensors.bb_upper = Arc::new(vec![1e-10 + 2.0 * sigma; len]);
    sensors.bb_lower = Arc::new(vec![1e-10 - 2.0 * sigma; len]);
    sensors.bb_atr = Arc::new(vec![1e-12; len]);

    let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);
    for i in 0..len {
        assert!(
            (matrix.squeeze_intensity[i] - 0.50).abs() < 1e-6,
            "Token giá siêu nhỏ $1e-10 phải tính đúng squeeze = 0.50, thực tế: {}",
            matrix.squeeze_intensity[i]
        );
    }
}

#[test]
fn test_matrix_invalid_inputs_return_honest_nan() {
    let len = 4;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.bb_nbdev = 2.0;
    // Bar 0: NaN, Bar 1: +Inf, Bar 2: bu < bl (dị tật âm), Bar 3: atr < 0
    sensors.bb_upper = Arc::new(vec![f64::NAN, f64::INFINITY, 95.0, 105.0]);
    sensors.bb_lower = Arc::new(vec![90.0, 90.0, 105.0, 95.0]);
    sensors.bb_atr = Arc::new(vec![2.0, 2.0, 2.0, -1.0]);
    sensors.pdi = Arc::new(vec![f64::NAN, f64::INFINITY, 20.0, 30.0]);
    sensors.mdi = Arc::new(vec![20.0, 10.0, f64::NEG_INFINITY, f64::NAN]);
    sensors.chaos_ratio = Arc::new(vec![f64::NAN, f64::INFINITY, -0.5, 1.5]);
    sensors.chaos_er = Arc::new(vec![0.5, 0.5, 0.5, f64::INFINITY]);

    let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);
    for i in 0..len {
        assert!(matrix.squeeze_intensity[i].is_nan(), "squeeze[{}] phải là NaN", i);
        assert!(matrix.directional_force[i].is_nan(), "dir_force[{}] phải là NaN", i);
        assert!(matrix.chaos_index[i].is_nan(), "chaos[{}] phải là NaN", i);
    }

    // bb_nbdev <= 0 hoặc NaN => toàn bộ squeeze_intensity phải là NaN
    sensors.bb_nbdev = 0.0;
    sensors.bb_upper = Arc::new(vec![105.0; len]);
    sensors.bb_lower = Arc::new(vec![95.0; len]);
    sensors.bb_atr = Arc::new(vec![2.0; len]);
    let m_bad_nbdev = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);
    assert!(m_bad_nbdev.squeeze_intensity.iter().all(|v| v.is_nan()));
}

#[test]
fn test_zero_volatility_flat_bars() {
    // Nến phẳng lì hợp lệ (atr == 0.0, bb_upper == bb_lower): không chia 0, trả đúng 0.0
    let len = 10;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.bb_upper = Arc::new(vec![100.0; len]);
    sensors.bb_lower = Arc::new(vec![100.0; len]);
    sensors.bb_atr = Arc::new(vec![0.0; len]);

    let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);
    for i in 0..len {
        assert_eq!(matrix.squeeze_intensity[i], 0.0, "Nến phẳng atr == 0.0 phải trả squeeze = 0.0");
    }
}

#[test]
fn test_squeeze_intensity_absolute_physical_no_drift() {
    let len = 50;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.bb_nbdev = 2.0;
    // bb_w = 2.0 => bb_w / 2 = 1.0; 1.5 * atr = 5.0 (atr = 10/3) => ratio = 0.20 => sqz = 1 / 1.04
    sensors.bb_upper = Arc::new(vec![101.0; len]);
    sensors.bb_lower = Arc::new(vec![99.0; len]);
    sensors.bb_atr = Arc::new(vec![10.0 / 3.0; len]);

    let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);
    let expected_sqz = 1.0 / (1.0 + 0.04);

    for i in 0..len {
        let actual = matrix.squeeze_intensity[i];
        assert!(
            (actual - expected_sqz).abs() < 1e-6,
            "Nến {} phải giữ nguyên độ nén ({:.4}), không thoái hóa về 0.50! Thực tế: {:.4}",
            i, expected_sqz, actual
        );
    }
}

#[test]
fn test_matrix_chaos_index_smooth_no_staircase_artifacts() {
    let len = 40;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);

    // chaos_ratio tăng đều từ 1.0 -> 2.95, chaos_er cố định 0.20 (noise = 0.80)
    let chaos_r: Vec<f64> = (0..len).map(|i| 1.0 + i as f64 * 0.05).collect();
    sensors.chaos_ratio = Arc::new(chaos_r);
    sensors.chaos_er = Arc::new(vec![0.20; len]);

    let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);

    assert_eq!(matrix.chaos_index[0], 0.0);
    for i in 1..len {
        let prev = matrix.chaos_index[i - 1];
        let curr = matrix.chaos_index[i];
        assert!(curr > prev, "chaos_index[{}] ({:.4}) phải > [{}] ({:.4})", i, curr, i - 1, prev);
        assert!(curr <= 1.0);
    }
}

#[test]
fn test_chaos_index_zero_when_market_flat() {
    let len = 50;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.chaos_ratio = Arc::new(vec![0.50; len]);
    sensors.chaos_er = Arc::new(vec![0.05; len]);

    let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);
    for i in 0..len {
        assert_eq!(matrix.chaos_index[i], 0.0);
    }
}

#[test]
fn test_directional_force_linear_bounds_and_fallback() {
    let mut sensors = HeliosSensors::default();
    let len = 5;
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.pdi = Arc::new(vec![10.0, 38.0, 12.0, 100.0, f64::NAN]);
    sensors.mdi = Arc::new(vec![4.0, 16.0, 52.0, 0.0, 20.0]);

    let matrix = MarketMatrixV3::from_sensors(&HeliosConfigV3::default(), &sensors);

    assert!((matrix.directional_force[0] - 0.06).abs() < 1e-6);
    assert!((matrix.directional_force[1] - 0.22).abs() < 1e-6);
    assert!((matrix.directional_force[2] - (-0.40)).abs() < 1e-6);
    assert!((matrix.directional_force[3] - 1.0).abs() < 1e-6);
    assert!(matrix.directional_force[4].is_nan(), "Honest NaN: warmup NaN DI phải trả về NaN");

    // Khi matrix rỗng -> directional_force_or fallback tính trực tiếp từ sensors
    let empty_matrix = MarketMatrixV3::default();
    assert!((empty_matrix.directional_force_or(1, &sensors) - 0.22).abs() < 1e-6);
    assert!(empty_matrix.directional_force_or(4, &sensors).is_nan());
}

#[test]
fn test_chaos_5b_same_window_5_bar_invariance_and_separation() {
    use ferro_trade::backtest::BacktestBuilder;
    use ferro_trade::data::Timeframe;
    use ferro_trade::strategy::Strategy;
    use helios::strategy::HeliosStrategyV3;
    use polars::prelude::*;

    // Tạo 75 nến 15m (= 1125 nến 1m) để vượt qua warmup 55 nến của chaos_ratio(5) + SMA(50).
    // Đặt NAtrParams.period = 50 (cực trị chậm) để chứng minh Chaos đồng chu kỳ 5:50 hoàn toàn
    // trực giao với NAtrParams.period và phân tách rõ Sóng nổ 1 chiều vs Bão Whipsaw 2 chiều!
    let build_df = |whipsaw_tail: bool| -> DataFrame {
        let mut ts = Vec::new();
        let mut opens = Vec::new();
        let mut highs = Vec::new();
        let mut lows = Vec::new();
        let mut closes = Vec::new();
        let mut vols = Vec::new();

        let base_ts: i64 = 1_700_000_000_000;
        let mut price: f64 = 1000.0;

        for bar_15m in 0..75usize {
            let (open_15, high_15, low_15, close_15) = if bar_15m < 68 {
                // Nền đi ngang biên độ nhỏ (±1.0 USD)
                let delta = if bar_15m % 2 == 0 { 1.0 } else { -1.0 };
                let c = price + delta;
                (price, price.max(c) + 0.5, price.min(c) - 0.5, c)
            } else if whipsaw_tail {
                // Bão Whipsaw 2 chiều cực mạnh (biên độ 4x nền, đảo liên tục lên/xuống triệt tiêu nhau)
                let delta = if bar_15m % 2 == 0 { 8.0 } else { -8.0 };
                let c = price + delta;
                (price, price.max(c) + 4.0, price.min(c) - 4.0, c)
            } else {
                // Sóng nổ 1 chiều sạch (Impulsive Breakout biên độ 4x nền, chạy thẳng cùng 1 hướng)
                let c = price + 8.0;
                (price, c + 1.0, price - 0.5, c)
            };

            // Trải đều ra 15 nến 1m sao cho OHLC sau khi resample 15m khớp chính xác
            for m in 0..15usize {
                let idx = bar_15m * 15 + m;
                ts.push(base_ts + (idx as i64) * 60_000);
                let frac0 = m as f64 / 15.0;
                let frac1 = (m + 1) as f64 / 15.0;
                let o = open_15 + (close_15 - open_15) * frac0;
                let c = open_15 + (close_15 - open_15) * frac1;
                let h = if m == 7 { high_15 } else { o.max(c) };
                let l = if m == 8 { low_15 } else { o.min(c) };
                opens.push(o);
                highs.push(h);
                lows.push(l);
                closes.push(c);
                vols.push(100.0);
            }
            price = close_15;
        }

        let dt = Series::new("Datetime".into(), &ts)
            .cast(&DataType::Datetime(TimeUnit::Milliseconds, None))
            .unwrap();
        DataFrame::new(vec![
            Column::from(dt),
            Column::from(Series::new("Open".into(), &opens)),
            Column::from(Series::new("High".into(), &highs)),
            Column::from(Series::new("Low".into(), &lows)),
            Column::from(Series::new("Close".into(), &closes)),
            Column::from(Series::new("Volume".into(), &vols)),
        ])
        .unwrap()
    };

    let run_chaos_calm_and_last = |whipsaw_tail: bool| -> (f64, f64) {
        let df = build_df(whipsaw_tail);
        let bt = BacktestBuilder::new()
            .data(df)
            .timeframes(&["15m", "1h", "5m"])
            .cash(1000.0)
            .commission(0.0004)
            .margin(0.05)
            .trade_on_close(true)
            .exclusive_orders(true)
            .hedging(false)
            .build()
            .unwrap();

        let mut strat = HeliosStrategyV3::default();
        strat.config.indicators.natr.timeframe = Timeframe::T15m;
        strat.config.indicators.natr.period = 50; // Cực trị chậm để chứng minh trực giao 100%
        strat.config.indicators.adx.timeframe = Timeframe::T15m;
        strat.config.indicators.kama.timeframe = Timeframe::T15m;
        strat.config.indicators.bbands.timeframe = Timeframe::T15m;

        let _ = bt.run(&mut strat).unwrap();
        // bar_15m = 66 (cuối vùng nền đi ngang, đã qua warmup 55 nến) -> index 1m = 67 * 15 - 1 = 1004
        let chaos_calm = strat.matrix.chaos_index[67 * 15 - 1];
        let chaos_last = *strat.matrix.chaos_index.last().unwrap();
        (chaos_calm, chaos_last)
    };

    let (chaos_calm, chaos_breakout) = run_chaos_calm_and_last(false);
    let (_, chaos_whipsaw) = run_chaos_calm_and_last(true);

    assert!(
        chaos_calm.is_finite() && chaos_calm < 0.15,
        "Vùng nền êm ả đi ngang phải giữ Chaos < 0.15, thực tế: {:.4}",
        chaos_calm
    );
    assert!(
        chaos_breakout.is_finite() && chaos_breakout < 0.30,
        "Sóng nổ 1 chiều sạch sau đi ngang phải giữ Chaos < 0.30 (không chặn nhầm Breakout), thực tế: {:.4}",
        chaos_breakout
    );
    assert!(
        chaos_whipsaw.is_finite() && chaos_whipsaw > 0.65,
        "Bão Whipsaw 2 chiều thật phải vọt Chaos > 0.65 ngay cả khi NAtrParams.period = 50, thực tế: {:.4}",
        chaos_whipsaw
    );
}

#[test]
fn test_macro_regime_5b2_15m_impulsive_drop_transitions_to_trending() {
    use ferro_trade::backtest::BacktestBuilder;
    use ferro_trade::data::Timeframe;
    use helios::strategy::HeliosStrategyV3;
    use helios::types::MarketRegime;
    use polars::prelude::*;

    // 157 nến 15m đi ngang dao động hẹp (vượt qua warmup 55 nến & trần warmup 40% của BacktestEngine)
    // -> 3 nến 15m cuối (45 phút) rơi thẳng -4.5% (-1.5%/nến).
    // Chứng minh trên khung 15m (sau khi 5B-2 cắt điểm mù 4h), công thức 4B-1 tinh khiết chuyển sang
    // MarketRegime::Trending kịp thời trong 45 phút mà không bị kẹt RangeBound!
    let mut ts = Vec::new();
    let mut opens = Vec::new();
    let mut highs = Vec::new();
    let mut lows = Vec::new();
    let mut closes = Vec::new();
    let mut vols = Vec::new();

    let base_ts: i64 = 1_700_000_000_000;
    let mut price: f64 = 1000.0;

    for bar_15m in 0..160usize {
        let (open_15, high_15, low_15, close_15, micro_wick) = if bar_15m < 157 {
            // Nền đi ngang có dao động nội bộ thực tế (biên 5m ~ 3.5 USD) để ở trạng thái RangeBound
            // mà không tạo nền 1m phẳng nhân tạo kích hoạt nhầm FlashCrashBreaker (3.5x ATR 5m)
            let delta = if bar_15m % 2 == 0 { 3.5 } else { -3.5 };
            let c = price + delta;
            (price, price.max(c) + 3.0, price.min(c) - 3.0, c, 2.5)
        } else {
            // Sóng rơi Impulsive Trend mượt -1.5% mỗi nến 15m (tổng ~-4.5% trong 45 phút, ~1.4x ATR 5m)
            let c = price * 0.985;
            (price, price + 0.5, c - 0.5, c, 0.5)
        };

        for m in 0..15usize {
            let idx = bar_15m * 15 + m;
            ts.push(base_ts + (idx as i64) * 60_000);
            let frac0 = m as f64 / 15.0;
            let frac1 = (m + 1) as f64 / 15.0;
            let o = open_15 + (close_15 - open_15) * frac0;
            let c = open_15 + (close_15 - open_15) * frac1;
            let h = if m == 7 {
                high_15
            } else if m % 5 == 2 {
                o.max(c) + micro_wick
            } else {
                o.max(c)
            };
            let l = if m == 8 {
                low_15
            } else if m % 5 == 3 {
                o.min(c) - micro_wick
            } else {
                o.min(c)
            };
            opens.push(o);
            highs.push(h);
            lows.push(l);
            closes.push(c);
            vols.push(100.0);
        }
        price = close_15;
    }

    let dt = Series::new("Datetime".into(), &ts)
        .cast(&DataType::Datetime(TimeUnit::Milliseconds, None))
        .unwrap();
    let df = DataFrame::new(vec![
        Column::from(dt),
        Column::from(Series::new("Open".into(), &opens)),
        Column::from(Series::new("High".into(), &highs)),
        Column::from(Series::new("Low".into(), &lows)),
        Column::from(Series::new("Close".into(), &closes)),
        Column::from(Series::new("Volume".into(), &vols)),
    ])
    .unwrap();

    let bt = BacktestBuilder::new()
        .data(df)
        .timeframes(&["15m", "1h", "5m"])
        .cash(1000.0)
        .commission(0.0004)
        .margin(0.05)
        .trade_on_close(true)
        .exclusive_orders(true)
        .hedging(false)
        .build()
        .unwrap();

    let mut strat = HeliosStrategyV3::default();
    strat.config.indicators.adx.timeframe = Timeframe::T15m;
    strat.config.indicators.adx.period = 14;
    strat.config.indicators.natr.timeframe = Timeframe::T15m;
    strat.config.indicators.kama.timeframe = Timeframe::T15m;
    strat.config.indicators.bbands.timeframe = Timeframe::T15m;

    struct RegimeProbe {
        inner: HeliosStrategyV3,
        calm_idx: usize,
        end_idx: usize,
        regime_at_calm: Option<MarketRegime>,
        regime_at_end: Option<MarketRegime>,
    }

    impl ferro_trade::strategy::Strategy for RegimeProbe {
        fn new(_params: &std::collections::HashMap<String, ferro_trade::optimizer::ParamValue>) -> Self {
            unreachable!("RegimeProbe chỉ chạy qua bt.run(&mut probe)")
        }
        fn init(&mut self, ctx: &mut ferro_trade::strategy::InitContext) {
            self.inner.init(ctx);
        }
        fn next(&mut self, tick: &mut ferro_trade::strategy::TickContext) {
            if tick.i == self.calm_idx || tick.i == self.end_idx {
                let eval = helios::gatekeeper::RegimeGatekeeper::evaluate(
                    tick,
                    &self.inner.sensors,
                    &self.inner.matrix,
                    &self.inner.config,
                );
                if tick.i == self.calm_idx {
                    self.regime_at_calm = Some(eval.regime);
                } else {
                    self.regime_at_end = Some(eval.regime);
                }
            }
            self.inner.next(tick);
        }
    }

    let mut probe = RegimeProbe {
        inner: strat,
        calm_idx: 157 * 15 - 1,
        end_idx: 160 * 15 - 1,
        regime_at_calm: None,
        regime_at_end: None,
    };
    let _ = bt.run(&mut probe).unwrap();

    // 1. Cuối vùng đi ngang phải ở RangeBound
    assert_eq!(
        probe.regime_at_calm,
        Some(MarketRegime::RangeBound),
        "Cuối vùng nền đi ngang 157 nến 15m phải phân loại là MarketRegime::RangeBound!"
    );

    // 2. Sau đúng 3 nến 15m (45 phút) rơi -4.5%, phải chuyển sang MarketRegime::Trending kịp thời
    assert_eq!(
        probe.regime_at_end,
        Some(MarketRegime::Trending),
        "Cuối sóng rơi -4.5% trong 45 phút trên khung 15m phải chuyển sang MarketRegime::Trending!"
    );

    // 3. Xác nhận phân luồng thẩm quyền ở Trending: khóa ClimaxReversal, mở TrendPullback
    assert!(
        !helios::arbiter::eligibility::is_scanner_eligible_for_regime(
            helios::types::ScannerId::ClimaxReversal,
            MarketRegime::Trending
        )
        .0,
        "Trending phải khóa ClimaxReversal chống bắt dao rơi!"
    );
    assert!(
        helios::arbiter::eligibility::is_scanner_eligible_for_regime(
            helios::types::ScannerId::TrendPullback,
            MarketRegime::Trending
        )
        .0,
        "Trending phải mở thẩm quyền cho TrendPullback!"
    );
}

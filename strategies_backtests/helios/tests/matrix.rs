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

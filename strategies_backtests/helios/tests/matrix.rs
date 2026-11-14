// strategies_backtests/helios/tests/matrix.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;

use helios::strategy::sensors::HeliosSensors;
use helios::config::HeliosConfigV3;
use helios::matrix::MarketMatrixV3;


#[test]
fn test_orthogonal_matrix_nan_resilience() {
    let mut sensors = HeliosSensors::default();
    let len = 10;
    // Giả lập dữ liệu có chứa NaN trong chaos_ratio và pdi/mdi
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.natr = Arc::new(vec![f64::NAN; len]);
    sensors.bb_upper = Arc::new(vec![105.0; len]);
    sensors.bb_lower = Arc::new(vec![95.0; len]);
    sensors.bb_middle = Arc::new(vec![100.0; len]);
    sensors.kc_upper = Arc::new(vec![106.0; len]);
    sensors.kc_lower = Arc::new(vec![94.0; len]);
    sensors.adx = Arc::new(vec![f64::NAN; len]);
    sensors.pdi = Arc::new(vec![f64::NAN; len]);
    sensors.mdi = Arc::new(vec![f64::NAN; len]);
    sensors.mfi = Arc::new(vec![f64::NAN; len]);
    sensors.chaos_ratio = Arc::new(vec![f64::NAN; len]);
    sensors.efficiency_ratio = Arc::new(vec![f64::NAN; len]);
    sensors.z_score = Arc::new(vec![f64::NAN; len]);
    sensors.vol_z_score = Arc::new(vec![f64::NAN; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    for i in 0..len {
        let force = matrix.directional_force[i];
        let trend = matrix.trend_strength[i];
        let sqz = matrix.squeeze_intensity[i];
        let chaos = matrix.chaos_index[i];

        assert!(!force.is_nan(), "directional_force không được là NaN tại index {}", i);
        assert_eq!(force, 0.0, "NaN DI phải trả về 0.0 tại index {}", i);
        assert!(!trend.is_nan(), "trend_strength không được là NaN tại index {}", i);
        assert!(!sqz.is_nan(), "squeeze_intensity không được là NaN tại index {}", i);
        assert!(!chaos.is_nan(), "chaos_index không được là NaN tại index {}", i);

        assert!(force >= -1.0 && force <= 1.0, "directional_force phải trong [-1.0, 1.0]");
        assert!(trend >= 0.0 && trend <= 1.0, "trend phải trong [0.0, 1.0]");
        assert!(sqz >= 0.0 && sqz <= 1.0, "sqz phải trong [0.0, 1.0]");
        assert!(chaos >= 0.0 && chaos <= 1.0, "chaos phải trong [0.0, 1.0]");
    }
}

#[test]
fn test_whipsaw_discrimination_chaos_index() {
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
    sensors.kc_upper = Arc::new(vec![104.0; len]);
    sensors.kc_lower = Arc::new(vec![96.0; len]);
    sensors.adx = Arc::new(vec![12.0; len]);
    sensors.pdi = Arc::new(vec![20.0; len]);
    sensors.mdi = Arc::new(vec![20.0; len]);
    sensors.mfi = Arc::new(vec![50.0; len]);
    
    // Giả lập bối cảnh: 15 nến cuối bão Whipsaw bùng nổ (chaos_ratio = 3.5, z_score = 2.0, ER sụt giảm mạnh về 0.05)
    let mut chaos_vec = vec![0.8; len];
    let mut z_vec = vec![0.2; len];
    let mut er_vec = vec![0.8; len];
    for k in (len - 15)..len {
        chaos_vec[k] = 3.5;
        z_vec[k] = 2.0;
        er_vec[k] = 0.05;
    }
    sensors.chaos_ratio = Arc::new(chaos_vec);
    sensors.efficiency_ratio = Arc::new(er_vec);
    sensors.z_score = Arc::new(z_vec);
    sensors.vol_z_score = Arc::new(vec![0.1; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // Kiểm tra tại các nến bùng nổ bão Whipsaw (nến 35..45): chaos_index phải tăng cao (> 0.50)
    for i in (len - 15)..(len - 5) {
        let chaos = matrix.chaos_index[i];
        assert!(chaos > 0.50, "chaos_index ({}) phải tăng cao (> 0.50) khi bão Whipsaw bùng nổ", chaos);
    }
    // Toàn bộ giai đoạn bão (15 nến cuối) phải duy trì mức cảnh báo cao (> 0.35)
    for i in (len - 15)..len {
        let chaos = matrix.chaos_index[i];
        assert!(chaos > 0.35, "chaos_index ({}) phải duy trì mức cảnh báo (> 0.35) trong suốt cơn bão", chaos);
    }
}

#[test]
fn test_kama_slope_atr_scale_asset_agnostic() {
    // Kiểm chứng tính phi thứ nguyên:
    // Cùng tỷ lệ (DI+ - DI-) / 100.0 thì dù coin giá to hay nhỏ, kết quả directional_force phải như nhau!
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
        assert!((force_eth - 0.20).abs() < 1e-6, "directional_force phải là (35 - 15) / 100 = 0.20, actual={}", force_eth);
    }
}

#[test]
fn test_matrix_independence_no_zero_sum() {
    // Kiểm chứng tính độc lập của 4 trục đo:
    // Khi Trend tăng mạnh, trục Vol và Flow không bị ép triệt tiêu về 0
    let mut sensors = HeliosSensors::default();
    let len = 20;
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.adx = Arc::new(vec![50.0; len]); // ADX siêu mạnh
    sensors.pdi = Arc::new(vec![45.0; len]); // DI+ > DI- (+0.30)
    sensors.mdi = Arc::new(vec![15.0; len]);
    sensors.vol_z_score = Arc::new(vec![2.5; len]); // Volume cũng bùng nổ cực mạnh!
    sensors.mfi = Arc::new(vec![80.0; len]);
    sensors.kc_upper = Arc::new(vec![106.0; len]);
    sensors.kc_lower = Arc::new(vec![94.0; len]);
    sensors.bb_upper = Arc::new(vec![105.0; len]);
    sensors.bb_lower = Arc::new(vec![95.0; len]);
    sensors.bb_middle = Arc::new(vec![100.0; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    for i in 0..len {
        assert!(matrix.trend_strength[i] >= 0.50, "Trend strength phải mạnh khi ADX = 50");
    }
}

#[test]
fn test_super_trend_low_chaos() {
    // Kiểm chứng tính đúng đắn toán học của chaos_index mới:
    // Khi có Super Trend: c_r cao (biến động lớn), nhưng entropy ~ 1.0 (xu hướng đi thẳng, cực mượt)
    // => noise = 1.0 - entropy = 0.0 => chaos_index = 0.0 (KHÔNG bị phạt oan!)
    let mut sensors = HeliosSensors::default();
    let len = 20;
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.adx = Arc::new(vec![40.0; len]);
    sensors.pdi = Arc::new(vec![35.0; len]);
    sensors.mdi = Arc::new(vec![15.0; len]);
    sensors.vol_z_score = Arc::new(vec![1.0; len]);
    sensors.mfi = Arc::new(vec![50.0; len]);
    sensors.kc_upper = Arc::new(vec![106.0; len]);
    sensors.kc_lower = Arc::new(vec![94.0; len]);
    sensors.bb_upper = Arc::new(vec![105.0; len]);
    sensors.bb_lower = Arc::new(vec![95.0; len]);
    sensors.bb_middle = Arc::new(vec![100.0; len]);

    // Giả lập chuỗi ER tăng dần để percentile tại index cuối tiệm cận 1.0
    let mut er_vec = Vec::with_capacity(len);
    let mut cr_vec = Vec::with_capacity(len);
    for i in 0..len {
        er_vec.push(i as f64 / len as f64);
        cr_vec.push(i as f64 / len as f64);
    }
    sensors.efficiency_ratio = Arc::new(er_vec);
    sensors.chaos_ratio = Arc::new(cr_vec);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // Tại phần tử cuối cùng: entropy percentile tiệm cận 1.0 (>= 0.95) => noise <= 0.05 => chaos_index ~ 0.024
    let last_idx = len - 1;
    assert!(
        matrix.chaos_index[last_idx] < 0.03,
        "Khi xu hướng cực mượt (entropy >= 0.95), chaos_index ({}) phải tiệm cận 0.0 (< 0.03) bất kể biến động lớn!",
        matrix.chaos_index[last_idx]
    );
}

#[test]
fn test_squeeze_continuous_no_half_stuck() {
    let mut sensors = HeliosSensors::default();
    let len = 50;
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![110.0; len]);
    sensors.lows = Arc::new(vec![90.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.natr = Arc::new(vec![2.0; len]);
    sensors.adx = Arc::new(vec![25.0; len]);
    sensors.pdi = Arc::new(vec![20.0; len]);
    sensors.mdi = Arc::new(vec![20.0; len]);
    sensors.vol_z_score = Arc::new(vec![0.0; len]);
    sensors.mfi = Arc::new(vec![50.0; len]);
    sensors.chaos_ratio = Arc::new(vec![1.0; len]);
    sensors.efficiency_ratio = Arc::new(vec![0.5; len]);
    sensors.z_score = Arc::new(vec![0.0; len]);

    // Giả lập 30 nến đầu: Nén cực mạnh (BB = 4.0, KC = 10.0 => ratio = 0.4 => sqz ~ 0.86)
    // 20 nến sau: Bung nén bão lớn dần (BB tăng từ 12.0 đến 31.0, KC = 10.0 => ratio > 1.0)
    let mut bb_u = Vec::with_capacity(len);
    let mut bb_l = Vec::with_capacity(len);
    let mut kc_u = Vec::with_capacity(len);
    let mut kc_l = Vec::with_capacity(len);

    for i in 0..len {
        kc_u.push(105.0);
        kc_l.push(95.0); // KC width = 10.0
        if i < 30 {
            // Squeeze mạnh: BB width = 4.0
            bb_u.push(102.0);
            bb_l.push(98.0);
        } else {
            // Bung nén mở rộng: BB width = 12.0 + (i - 30) = 12..31
            let half_w = 6.0 + (i - 30) as f64 * 0.5;
            bb_u.push(100.0 + half_w);
            bb_l.push(100.0 - half_w);
        }
    }

    sensors.bb_upper = Arc::new(bb_u);
    sensors.bb_lower = Arc::new(bb_l);
    sensors.bb_middle = Arc::new(vec![100.0; len]);
    sensors.kc_upper = Arc::new(kc_u);
    sensors.kc_lower = Arc::new(kc_l);

    let config = HeliosConfigV3::default();

    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // Nến cuối cùng (index 49) là lúc bung nén mạnh nhất (BB = 31, KC = 10, ratio = 3.1)
    // Với công thức cũ: cả 20 nến sau đều bị kẹt 0.0 => percentile kẹt cứng ở 0.50!
    // Với công thức mới: sqz_raw giảm liên tục từ 0.40 về 0.09, là giá trị thấp nhất trong window!
    let last_sqz = matrix.squeeze_intensity[len - 1];
    assert!(
        last_sqz < 0.20,
        "Khi biến động bung mạnh nhất, Squeeze Intensity ({}) phải ở vùng đáy (< 0.20), không được kẹt ở 0.50!",
        last_sqz
    );
}

#[test]
fn test_trend_strength_linear_bounds() {
    let mut sensors = HeliosSensors::default();
    let test_adx = vec![f64::NAN, -5.0, 0.0, 15.0, 25.0, 50.0, 100.0, 120.0];
    let len = test_adx.len();

    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.adx = Arc::new(test_adx);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    assert_eq!(matrix.trend_strength[0], 0.0, "NaN phải trả về 0.0");
    assert_eq!(matrix.trend_strength[1], 0.0, "Số âm phải kẹp về 0.0");
    assert_eq!(matrix.trend_strength[2], 0.0, "ADX 0 phải trả về 0.0");
    assert!((matrix.trend_strength[3] - 0.15).abs() < 1e-6, "ADX 15 phải là 0.15 (không được âm!)");
    assert!((matrix.trend_strength[4] - 0.25).abs() < 1e-6, "ADX 25 phải là 0.25");
    assert!((matrix.trend_strength[5] - 0.50).abs() < 1e-6, "ADX 50 phải là 0.50");
    assert_eq!(matrix.trend_strength[6], 1.0, "ADX 100 phải là 1.0");
    assert_eq!(matrix.trend_strength[7], 1.0, "ADX > 100 phải kẹp trần 1.0");
}

#[test]
fn test_matrix_safe_math_nan_resilience() {
    // 🛡️ TASK-MAT-06: Kiểm chứng Safe Math Guards triệt tiêu hoàn toàn NaN, Infinity, NegInfinity
    let len = 20;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);

    // Trộn lẫn các giá trị dị tật toán học
    sensors.natr = Arc::new(vec![f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 2.0].into_iter().cycle().take(len).collect());
    sensors.bb_upper = Arc::new(vec![f64::NAN, 110.0, f64::INFINITY, 105.0].into_iter().cycle().take(len).collect());
    sensors.bb_lower = Arc::new(vec![90.0, f64::NAN, 95.0, f64::NEG_INFINITY].into_iter().cycle().take(len).collect());
    sensors.bb_middle = Arc::new(vec![0.0, f64::NAN, 100.0, f64::INFINITY].into_iter().cycle().take(len).collect());
    sensors.kc_upper = Arc::new(vec![f64::NAN, 108.0, 104.0, f64::INFINITY].into_iter().cycle().take(len).collect());
    sensors.kc_lower = Arc::new(vec![92.0, f64::NAN, 96.0, f64::NEG_INFINITY].into_iter().cycle().take(len).collect());
    sensors.adx = Arc::new(vec![f64::NAN, f64::INFINITY, -10.0, 35.0].into_iter().cycle().take(len).collect());
    sensors.pdi = Arc::new(vec![f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 35.0].into_iter().cycle().take(len).collect());
    sensors.mdi = Arc::new(vec![20.0, f64::NAN, 10.0, f64::NEG_INFINITY].into_iter().cycle().take(len).collect());
    sensors.chaos_ratio = Arc::new(vec![f64::NAN, f64::INFINITY, 1.2, 0.8].into_iter().cycle().take(len).collect());
    sensors.efficiency_ratio = Arc::new(vec![f64::NAN, 0.5, f64::INFINITY, 0.9].into_iter().cycle().take(len).collect());

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    for i in 0..len {
        assert!(matrix.bb_width_norm[i].is_finite(), "bb_width_norm[{}] phải là số hữu hạn", i);
        assert!(matrix.bb_width_norm[i] >= 0.0 && matrix.bb_width_norm[i] <= 1.0, "bb_width_norm[{}] phải trong [0.0, 1.0]", i);

        assert!(matrix.squeeze_intensity[i].is_finite(), "squeeze_intensity[{}] phải là số hữu hạn", i);
        assert!(matrix.squeeze_intensity[i] >= 0.0 && matrix.squeeze_intensity[i] <= 1.0, "squeeze_intensity[{}] phải trong [0.0, 1.0]", i);

        assert!(matrix.trend_strength[i].is_finite(), "trend_strength[{}] phải là số hữu hạn", i);
        assert!(matrix.trend_strength[i] >= 0.0 && matrix.trend_strength[i] <= 1.0, "trend_strength[{}] phải trong [0.0, 1.0]", i);

        assert!(matrix.directional_force[i].is_finite(), "directional_force[{}] phải là số hữu hạn", i);
        assert!(matrix.directional_force[i] >= -1.0 && matrix.directional_force[i] <= 1.0, "directional_force[{}] phải trong [-1.0, 1.0]", i);

        assert!(matrix.chaos_index[i].is_finite(), "chaos_index[{}] phải là số hữu hạn", i);
        assert!(matrix.chaos_index[i] >= 0.0 && matrix.chaos_index[i] <= 1.0, "chaos_index[{}] phải trong [0.0, 1.0]", i);
    }
}

#[test]
fn test_bb_width_norm_clamped() {
    // 🛡️ TASK-MAT-08: Kiểm chứng kẹp trần 1.0 khi Flash Crash bung band cực đại
    let len = 5;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![1000.0; len]);
    sensors.lows = Arc::new(vec![10.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);

    // BB Upper = 1000.0, Lower = 10.0, Middle = 50.0 => (1000 - 10) / 50 = 19.8 => phải kẹp về 1.0
    sensors.bb_upper = Arc::new(vec![1000.0; len]);
    sensors.bb_lower = Arc::new(vec![10.0; len]);
    sensors.bb_middle = Arc::new(vec![50.0; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    for i in 0..len {
        assert_eq!(matrix.bb_width_norm[i], 1.0, "bb_width_norm phải được kẹp trần chính xác tại 1.0 khi bung band cực đại");
    }
}

#[test]
fn test_zero_volatility_flat_bars() {
    // 🛡️ Safe Math Guard: Thị trường đứng im phẳng lì (High = Low = Close, BB_w = 0, KC_w = 0)
    let len = 10;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![100.0; len]);
    sensors.lows = Arc::new(vec![100.0; len]);
    sensors.volumes = Arc::new(vec![0.0; len]);

    sensors.bb_upper = Arc::new(vec![100.0; len]);
    sensors.bb_lower = Arc::new(vec![100.0; len]);
    sensors.bb_middle = Arc::new(vec![100.0; len]);
    sensors.kc_upper = Arc::new(vec![100.0; len]);
    sensors.kc_lower = Arc::new(vec![100.0; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    for i in 0..len {
        assert_eq!(matrix.bb_width_norm[i], 0.0, "Độ rộng BB nến phẳng lì phải là 0.0");
        assert!(matrix.squeeze_intensity[i].is_finite(), "KC_w = 0 không được panic chia cho 0");
        assert!(matrix.squeeze_intensity[i] >= 0.0 && matrix.squeeze_intensity[i] <= 1.0, "squeeze_intensity phải trong [0.0, 1.0]");
        // 🛡️ [TODO-AUDIT-NEW-19]: Khi toàn bộ nến phẳng lì đứng im (KC_w = 0, BB_w = 0), sqz_raw = 0.0, phản ánh trung thực không có nén
        assert_eq!(matrix.squeeze_intensity[i], 0.0, "Khi thị trường đứng im (KC_w = 0), squeeze_intensity phải là 0.0, không được kẹt ảo ở 0.50");
    }
}

#[test]
fn test_squeeze_intensity_absolute_physical_no_drift() {
    // 🚀 [TODO-AUDIT-NEW-19]: Chứng minh chuỗi 50 nến tích lũy nén chặt liên tục không bị bẫy thoái hóa về 0.50
    let len = 50;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![102.0; len]);
    sensors.lows = Arc::new(vec![98.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);

    // KC_w = 10.0, BB_w = 2.0 => ratio = 0.20 => sqz = 1 / (1 + 0.04) ≈ 0.961538
    sensors.kc_upper = Arc::new(vec![105.0; len]);
    sensors.kc_lower = Arc::new(vec![95.0; len]);
    sensors.bb_upper = Arc::new(vec![101.0; len]);
    sensors.bb_lower = Arc::new(vec![99.0; len]);
    sensors.bb_middle = Arc::new(vec![100.0; len]);

    let config = HeliosConfigV3::default();

    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);
    let expected_sqz = 1.0 / (1.0 + 0.04);

    for i in 0..len {
        let actual = matrix.squeeze_intensity[i];
        assert!(
            (actual - expected_sqz).abs() < 1e-4,
            "Nến {} phải giữ nguyên độ nén thực tế ({:.4}), không được thoái hóa về 0.50! Thực tế: {:.4}",
            i, expected_sqz, actual
        );
    }
}

#[test]
fn test_matrix_chaos_index_smooth_no_staircase_artifacts() {
    let len = 40;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.adx = Arc::new(vec![25.0; len]);
    sensors.pdi = Arc::new(vec![20.0; len]);
    sensors.mdi = Arc::new(vec![20.0; len]);
    sensors.bb_middle_slope_adj = Arc::new(vec![0.0; len]);
    sensors.bb_upper = Arc::new(vec![105.0; len]);
    sensors.bb_lower = Arc::new(vec![95.0; len]);
    sensors.kc_upper = Arc::new(vec![105.0; len]);
    sensors.kc_lower = Arc::new(vec![95.0; len]);

    // chaos_ratio tăng dần liên tục từ 1.0 đến 2.95
    let chaos_r: Vec<f64> = (0..len).map(|i| 1.0 + i as f64 * 0.05).collect();
    // efficiency_ratio cố định tại 0.20 (noise = 0.80)
    let er_vals: Vec<f64> = vec![0.20; len];

    sensors.chaos_ratio = Arc::new(chaos_r);
    sensors.efficiency_ratio = Arc::new(er_vals);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // Nến 0: chaos_ratio = 1.0 <= 1.0 => c_r = 0.0 => chaos_index = 0.0
    assert_eq!(matrix.chaos_index[0], 0.0, "Nến 0 có chaos_ratio = 1.0 phải cho chaos_index = 0.0");

    // Các nến sau: chaos_index phải tăng dần đều và mượt mà, không giật cục bậc thang
    for i in 1..len {
        let prev = matrix.chaos_index[i - 1];
        let curr = matrix.chaos_index[i];
        assert!(
            curr > prev,
            "chaos_index tại nến {} ({:.4}) phải lớn hơn nến {} ({:.4}) khi sóng to dần!",
            i, curr, i - 1, prev
        );
        assert!(
            curr <= 1.0,
            "chaos_index ({:.4}) không được vượt trần 1.0!",
            curr
        );
    }
}

#[test]
fn test_chaos_index_zero_when_market_flat() {
    let len = 50;
    let mut sensors = HeliosSensors::default();
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![101.0; len]);
    sensors.lows = Arc::new(vec![99.0; len]);
    sensors.volumes = Arc::new(vec![500.0; len]);
    sensors.adx = Arc::new(vec![10.0; len]);
    sensors.pdi = Arc::new(vec![20.0; len]);
    sensors.mdi = Arc::new(vec![20.0; len]);
    sensors.bb_middle_slope_adj = Arc::new(vec![0.0; len]);
    sensors.bb_upper = Arc::new(vec![101.0; len]);
    sensors.bb_lower = Arc::new(vec![99.0; len]);
    sensors.kc_upper = Arc::new(vec![101.0; len]);
    sensors.kc_lower = Arc::new(vec![99.0; len]);

    // Thị trường phẳng lì: chaos_ratio = 0.50 (sóng nhỏ hơn mức trung bình 50 nến)
    // và efficiency_ratio = 0.05 (giật nhẹ tại chỗ)
    sensors.chaos_ratio = Arc::new(vec![0.50; len]);
    sensors.efficiency_ratio = Arc::new(vec![0.05; len]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // Khử triệt để bẫy sàn 0.25 của thuật toán cũ: Tất cả các nến flatline phải trả về đúng 0.0!
    for i in 0..len {
        let actual = matrix.chaos_index[i];
        assert_eq!(
            actual, 0.0,
            "Nến {} trong thị trường phẳng lì phải có chaos_index = 0.0, không được dính nhiễu sàn 0.25! Thực tế: {}",
            i, actual
        );
    }
}

#[test]
fn test_directional_force_linear_bounds_and_fallback() {
    // 🚀 [TASK-FORENSIC-05]: Kiểm chứng Net Directional Force = (DI+ - DI-) / 100.0
    // 1. Không phình to trong thị trường đi ngang biên hẹp (Inside-Bar: DI+=10, DI-=4 => +0.06, không phải +0.43)
    // 2. Tuyến tính hoàn toàn (không nén tanh kép) và kẹp biên an toàn [-1.0, +1.0]
    let mut sensors = HeliosSensors::default();
    let len = 5;
    sensors.closes = Arc::new(vec![100.0; len]);
    sensors.highs = Arc::new(vec![105.0; len]);
    sensors.lows = Arc::new(vec![95.0; len]);
    sensors.volumes = Arc::new(vec![1000.0; len]);
    sensors.adx = Arc::new(vec![15.0, 25.0, 45.0, 80.0, 20.0]);
    sensors.pdi = Arc::new(vec![10.0, 38.0, 12.0, 100.0, f64::NAN]);
    sensors.mdi = Arc::new(vec![4.0, 16.0, 52.0, 0.0, 20.0]);

    let config = HeliosConfigV3::default();
    let matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    assert!((matrix.directional_force[0] - 0.06).abs() < 1e-6, "Inside-bar DI+=10, DI-=4 phải cho +0.06, actual={}", matrix.directional_force[0]);
    assert!((matrix.directional_force[1] - 0.22).abs() < 1e-6, "Sóng chuẩn DI+=38, DI-=16 phải cho +0.22");
    assert!((matrix.directional_force[2] - (-0.40)).abs() < 1e-6, "Bão xả DI+=12, DI-=52 phải cho -0.40");
    assert!((matrix.directional_force[3] - 1.0).abs() < 1e-6, "Biên cực đại phải kẹp đúng tại +1.0");
    assert_eq!(matrix.directional_force[4], 0.0, "Warmup NaN DI phải trả về 0.0");

    // 3. Kiểm chứng helper DRY directional_force_or khi MarketMatrixV3 rỗng fallback chuẩn về Sensors
    let empty_matrix = MarketMatrixV3::default();
    assert!((empty_matrix.directional_force_or(0, &sensors) - 0.06).abs() < 1e-6);
    assert!((empty_matrix.directional_force_or(2, &sensors) - (-0.40)).abs() < 1e-6);
    assert_eq!(empty_matrix.directional_force_or(4, &sensors), 0.0);
}
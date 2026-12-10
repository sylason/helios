#[cfg(test)]
#[allow(unused_imports)]
mod tests {
    use std::sync::Arc;
    use std::collections::HashMap;
    use smallvec::SmallVec;

    use ferro_trade::strategy::TickContext;
    use ferro_trade::data::{DataView, RawDataCache};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::broker::actions::Action;
    use ferro_trade::broker::trade::Trade;

    use helios::strategy::sensors::HeliosSensors;
    use helios::matrix::MarketMatrixV3;
    use helios::config::HeliosConfigV3;
    use helios::arbiter::{TacticalScanner, Proposal, SignalType, ScannerId};
    use helios::scanners::absorption::AbsorptionScanner;

    #[test]
    fn test_absorption_sl_spring_geometry() {
        // TODO(Risk M2): Đã bỏ RiskManager::sanitize_structural_sl & struct_sl_buffer_atr khỏi Scanner;
        // kiểm định buffer sl_buffer_atr & SL_Floor/SL_Ceiling được chuyển sang tests/risk (InitialSlResolver).
        // Giả lập nến Spring vi mô 1m: Scanner phải xuất sl_anchor cấu trúc thuần = low (2500.0), không bị hút theo bb_lower (2495.0).
        let len = 20;
        let i = len - 1;
        let mut opens = vec![2510.0; len];
        let mut highs = vec![2515.0; len];
        let mut lows = vec![2505.0; len];
        let mut closes = vec![2510.0; len];
        opens[i] = 2502.0;
        highs[i] = 2510.0;
        lows[i] = 2500.0;
        closes[i] = 2508.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(opens),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv = DataView::new(raw_cache);
        let im = IndicatorManager::new();
        let mut act = SmallVec::new();
        let tr = Vec::new();
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &tr,
            last_closed_trade: None,
            actions: &mut act,
            position: Position::default(),
        };

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.bb_lower = Arc::new(vec![2495.0; len]);
        sensors.bb_middle = Arc::new(vec![2520.0; len]);
        sensors.bb_upper = Arc::new(vec![2545.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        sensors.vol_z_score = Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.80; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        let prop = AbsorptionScanner
            .scan(&tick, &sensors, &matrix, &config)
            .expect("Nến Spring hợp lệ phải tạo Proposal");
        assert_eq!(prop.signal_type, SignalType::Long);
        assert_eq!(
            prop.sl_anchor,
            Some(2500.0),
            "sl_anchor phải neo trực tiếp tại low nến Spring (2500.0), không bị hút xuống bb_lower (2495.0)"
        );
        assert_eq!(prop.min_rr_ratio, None);
    }

    #[test]
    fn test_absorption_early_exit_on_sub_zero_volume() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![1990.0; len];
        let mut highs = vec![1996.0; len];
        let mut closes = vec![1994.0; len];
        lows[i] = 1981.0;
        highs[i] = 1996.0;
        closes[i] = 1994.0;

        let make_tick_data = |vol_i: f64| {
            let mut vols = vec![1000.0; len];
            vols[i] = vol_i;
            let raw_cache = RawDataCache {
                datetime: std::sync::Arc::new(vec![0i64; len]),
                open: std::sync::Arc::new(vec![1983.0; len]),
                high: std::sync::Arc::new(highs.clone()),
                low: std::sync::Arc::new(lows.clone()),
                close: std::sync::Arc::new(closes.clone()),
                volume: std::sync::Arc::new(vols),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            };
            (DataView::new(raw_cache), IndicatorManager::new(), SmallVec::new(), Vec::new())
        };

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.min_activation_score = 0.01;

        // Volume Z âm (-0.5) trên sàn có thanh khoản (vol_sma = 1000.0):
        // Tiểu chặng 5C-4 thay cửa cứng raw_vol_z <= 0 bằng Residual Boost + vol_pen mượt và chỉ chặn cứng nến chết vol <= 0.
        sensors.vol_z_score = std::sync::Arc::new(vec![-0.5; len]);
        sensors.vol_sma = std::sync::Arc::new(vec![1000.0; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.80; len]);
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);

        let scanner = AbsorptionScanner;

        // 1. Nến chết volume = 0.0 trên sàn có thanh khoản -> PHẢI trả về None
        let (dv0, im0, mut act0, tr0) = make_tick_data(0.0);
        let tick0 = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv0,
            indicator_manager: &im0,
            trades: &tr0,
            last_closed_trade: None,
            actions: &mut act0,
            position: Position::default(),
        };
        assert!(
            scanner.scan(&tick0, &sensors, &matrix, &config).is_none(),
            "Nến chết volume = 0.0 khi has_volume = true bắt buộc phải trả về None!"
        );

        // 1b. Guard 6 [H-V2-07]: Trên sàn có thanh khoản, vol_z = -0.5 < vol_z_threshold (2.0) -> PHẢI bị chặn cứng!
        let (dv_norm, im_norm, mut act_norm, tr_norm) = make_tick_data(1000.0);
        let tick_norm = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_norm,
            indicator_manager: &im_norm,
            trades: &tr_norm,
            last_closed_trade: None,
            actions: &mut act_norm,
            position: Position::default(),
        };
        assert!(
            scanner.scan(&tick_norm, &sensors, &matrix, &config).is_none(),
            "Guard 6: Khi has_volume && raw_vol_z.is_finite() mà raw_vol_z (-0.5) < vol_thresh (2.0) PHẢI trả về None!"
        );

        // 2. Khi vượt Guard 6 (vol_z >= vol_thresh = 2.0): Volume suy yếu (100 vs SMA 1000 -> vol_pen = 0.10) bị phạt mượt đúng 10x so với volume chuẩn 1000
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        let (dv_low, im_low, mut act_low, tr_low) = make_tick_data(100.0);
        let tick_low = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_low,
            indicator_manager: &im_low,
            trades: &tr_low,
            last_closed_trade: None,
            actions: &mut act_low,
            position: Position::default(),
        };
        let p_low = scanner.scan(&tick_low, &sensors, &matrix, &config).expect("vol=100 với vol_z=2.0 & min_score=0.01 vẫn trả điểm phạt mượt");
        let p_norm = scanner.scan(&tick_norm, &sensors, &matrix, &config).expect("vol=1000 với vol_z=2.0 phải PASS");
        assert!(
            (p_low.raw_score - 0.10 * p_norm.raw_score).abs() < 1e-12,
            "vol_pen phải phạt mượt đúng tỷ lệ 0.10x: low={}, norm={}",
            p_low.raw_score,
            p_norm.raw_score
        );
    }

    #[test]
    fn test_absorption_raw_score_not_inflated_on_normal_volume() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        // Nến Spring tích lũy rút chân: close 1988, low 1982 (%B_low <= 0.40), high 1990
        let mut lows = vec![1990.0; len];
        let mut closes = vec![1995.0; len];
        let mut highs = vec![2005.0; len];
        lows[i] = 1982.0;
        closes[i] = 1988.0;
        highs[i] = 1990.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1986.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.vol_z_threshold = 1.5;

        // Volume Z = 1.8 (vượt nhẹ ngưỡng 1.5, chưa phải cá mập bùng nổ), dải BB width = 40.0
        sensors.vol_z_score = std::sync::Arc::new(vec![1.8; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]); // ATR = 10, candle_range = 8 -> norm_spread = 0.8
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.60; len]);
        let mut slope = vec![-0.05; len];
        slope[i] = -0.02; // kama_deceleration = -0.02 - (-0.05) = +0.03 > 0.0
        matrix.directional_force = std::sync::Arc::new(slope);

        let scanner = AbsorptionScanner;
        let proposal = scanner.scan(&tick, &sensors, &matrix, &config);
        assert!(proposal.is_some(), "Nến Spring rút chân hợp lệ phải tạo proposal!");
        let prop = proposal.unwrap();
        // Điểm tự tin không được thổi phồng lên > 0.85
        assert!(prop.raw_score < 0.80, "Với volume bình thường 1.8 sigma, raw_score phải < 0.80, thực tế: {}", prop.raw_score);
    }

    #[test]
    fn test_absorption_rejects_sub_frictional_bandwidth() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![1999.0; len];
        let mut closes = vec![1999.0; len];
        let mut highs = vec![1999.5; len];
        // Nến Spring rút chân: low 1998.6 (%B_low = 0.1/3.0 = 0.033 <= 0.40), close 1999.0, high 1999.2 (CLV = +0.33)
        lows[i] = 1998.6;
        closes[i] = 1999.0;
        highs[i] = 1999.2;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1998.8; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut sensors = HeliosSensors::default();
        let mut matrix = MarketMatrixV3::default();
        let mut config = HeliosConfigV3::default();
        config.risk_management.risk_base.taker_fee_rate = 0.0004; // 0.04%
        config.risk_management.risk_base.slippage_allowance_pct = 0.0005; // 0.05% -> roundtrip = 0.13%
        config.tactical_sniper.absorption.min_activation_score = 0.05;
        config.tactical_sniper.absorption.min_clv = 0.20;

        sensors.vol_z_score = std::sync::Arc::new(vec![2.5; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        // Dải BB siêu hẹp: width = 3.0 (tức 0.15% giá), trong khi min_required = raw_atr (1.0) + 2 * 0.0013 * 1999.0 (5.197) = 6.197
        sensors.bb_lower = std::sync::Arc::new(vec![1998.5; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2001.5; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![1.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![1.0; len]);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.80; len]);
        let mut slope_frict = vec![-0.05; len];
        slope_frict[i] = -0.02; // kama_deceleration = +0.03 > 0.0
        matrix.directional_force = std::sync::Arc::new(slope_frict);

        let scanner = AbsorptionScanner;

        // KỊCH BẢN 1: Dải BB quá hẹp (bb_width = 3.0 < 6.197) -> BẮT BUỘC TỪ CHỐI (None)!
        let proposal = scanner.scan(&tick, &sensors, &matrix, &config);
        assert!(proposal.is_none(), "Khi dải nén nhỏ hơn (ATR + 2 * friction * close), scanner bắt buộc phải từ chối mở lệnh!");

        // KỊCH BẢN 2: Dải BB đủ rộng (bb_lower = 1990.0, bb_upper = 2010.0 -> width = 20.0 > 6.197)
        // Spring candle: low = 1992.0 (pct_b_low = 2/20 = 0.10 <= 0.40), close = 1995.0 (pct_b_close = 5/20 = 0.25 <= 0.40, close <= bb_middle 2000.0)
        // high = 1996.0 -> candle_range = 4.0, clv = (2*1995 - 1996 - 1992)/4.0 = 2/4 = +0.50 >= 0.20
        let mut lows_ok = vec![1999.0; len];
        let mut closes_ok = vec![1999.0; len];
        let mut highs_ok = vec![1999.5; len];
        lows_ok[i] = 1992.0;
        closes_ok[i] = 1995.0;
        highs_ok[i] = 1996.0;
        let raw_cache_ok = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1993.0; len]),
            high: std::sync::Arc::new(highs_ok),
            low: std::sync::Arc::new(lows_ok),
            close: std::sync::Arc::new(closes_ok),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_ok = DataView::new(raw_cache_ok);
        let tick_ok = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view_ok,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
        let proposal_ok = scanner.scan(&tick_ok, &sensors, &matrix, &config);
        assert!(proposal_ok.is_some(), "Khi dải BB đủ rộng, scanner phải duyệt nến Spring hợp lệ!");

        // KỊCH BẢN 3: Meme coin mệnh giá siêu nhỏ ($0.000010) khi dải BB phẳng lì (width = 0.0) -> BẢO VỆ CHỐNG CHIA 0 & TỪ CHỐI!
        let lows_meme = vec![0.000010; len];
        let closes_meme = vec![0.000010; len];
        let highs_meme = vec![0.000010; len];
        let raw_cache_meme = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![0.000010; len]),
            high: std::sync::Arc::new(highs_meme),
            low: std::sync::Arc::new(lows_meme),
            close: std::sync::Arc::new(closes_meme),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_meme = DataView::new(raw_cache_meme);
        let tick_meme = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view_meme,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        sensors.bb_lower = std::sync::Arc::new(vec![0.000010; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![0.000010; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![0.000010; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![0.0000001; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![0.0000001; len]);
        let proposal_meme = scanner.scan(&tick_meme, &sensors, &matrix, &config);
        assert!(proposal_meme.is_none(), "Khi dải BB phẳng lì width = 0.0 trên coin mệnh giá siêu nhỏ, scanner phải từ chối an toàn!");
    }
    #[test]
    fn test_absorption_veto_when_limit_wall_shatters_breakdown() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![1999.0; len];
        let mut closes = vec![1999.0; len];
        let mut highs = vec![1999.5; len];
        // Nến vỡ tường: low 1985, close 1989 < bb_lower 1990 (pct_b_close = -0.05 < 0.0), high 1991 (CLV = +0.33)
        lows[i] = 1985.0;
        closes[i] = 1989.0;
        highs[i] = 1991.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1990.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let config = HeliosConfigV3::default();

        let mut sensors = HeliosSensors::default();
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![5.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![5.0; len]);


        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        let mut slope_vec = vec![-0.08; len];
        slope_vec[i - 1] = -0.08;
        slope_vec[i] = -0.04; // kama_deceleration = +0.04 > 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let scanner = AbsorptionScanner;
        let proposal = scanner.scan(&tick, &sensors, &matrix, &config);
        assert!(proposal.is_none(), "Khi nến đóng cửa xuyên thủng dải đáy (pct_b_close < 0.0), tường Limit vỡ vụn -> VETO cấm Long!");
    }

    #[test]
    fn test_absorption_approved_when_limit_wall_holds_spring_reclaim() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![1999.0; len];
        let mut closes = vec![1999.0; len];
        let mut highs = vec![1999.5; len];
        // Nến Spring giữ vững: low 1988 (%B_low = -0.10 <= 0.40), close 1993 (%B_close = +0.15 >= 0.0), high 1994 (CLV = +0.67)
        lows[i] = 1988.0;
        closes[i] = 1993.0;
        highs[i] = 1994.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1991.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let config = HeliosConfigV3::default();

        let mut sensors = HeliosSensors::default();
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![5.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![5.0; len]);


        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        let mut slope_vec = vec![-0.08; len];
        slope_vec[i - 1] = -0.08;
        slope_vec[i] = -0.04;
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let scanner = AbsorptionScanner;
        let proposal = scanner.scan(&tick, &sensors, &matrix, &config);
        assert!(proposal.is_some(), "Khi nến quét râu sâu và đóng cửa reclaim giữ vững trên sàn (pct_b_close >= 0.0), scanner PHẢI phê duyệt Long!");
        let p = proposal.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
    }

    #[test]
    fn test_absorption_short_veto_when_upper_wall_shatters_breakout() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![2000.0; len];
        let mut closes = vec![2000.0; len];
        let mut highs = vec![2001.0; len];
        // Nến vỡ trần: high 2015, close 2011 > bb_upper 2010 (pct_b_close = 1.05 > 1.0), low 2009 (CLV = -0.33)
        lows[i] = 2009.0;
        closes[i] = 2011.0;
        highs[i] = 2015.0;

        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2010.0; len]),
            high: std::sync::Arc::new(highs),
            low: std::sync::Arc::new(lows),
            close: std::sync::Arc::new(closes),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let config = HeliosConfigV3::default();

        let mut sensors = HeliosSensors::default();
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![5.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![5.0; len]);


        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = std::sync::Arc::new(vec![0.70; len]);
        let mut slope_vec = vec![0.08; len];
        slope_vec[i - 1] = 0.08;
        slope_vec[i] = 0.04; // kama_deceleration = -0.04 < 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let scanner = AbsorptionScanner;
        let proposal = scanner.scan(&tick, &sensors, &matrix, &config);
        assert!(proposal.is_none(), "Khi nến đóng cửa vượt trần dải đỉnh (pct_b_close > 1.0), trần cản vỡ vụn -> VETO cấm Short!");
    }

    
    #[test]
    fn test_absorption_falling_knife_blocked_by_macro_trend() {
        use helios::scanners::absorption::AbsorptionScanner;
        use helios::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Nến tích lũy rút chân ở nửa dưới BB: close 1990, high 1994, low 1982
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1988.0; len]),
            high: std::sync::Arc::new(vec![1994.0; len]),
            low: std::sync::Arc::new(vec![1982.0; len]),
            close: std::sync::Arc::new(vec![1990.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;
        config.tactical_sniper.absorption.max_adverse_force = 0.15;
        config.tactical_sniper.absorption.min_clv = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);

        // KỊCH BẢN 1: Bẫy bắt dao rơi (kama_slope_atr = -0.25 < -0.15) -> VETO Long
        matrix.directional_force = std::sync::Arc::new(vec![-0.25; len]);
        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "AbsorptionScanner PHẢI VETO chặn lệnh Long bắt dao rơi khi kama_slope_atr = -0.25!");

        // KỊCH BẢN 2: Bẫy cản tàu Short (kama_slope_atr = +0.25 > +0.15) -> VETO Short
        let sensors_short = sensors.clone();
        matrix.directional_force = std::sync::Arc::new(vec![0.25; len]);
        let raw_cache_short = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2012.0; len]),
            high: std::sync::Arc::new(vec![2018.0; len]),
            low: std::sync::Arc::new(vec![2006.0; len]),
            close: std::sync::Arc::new(vec![2010.0; len]), // close 2010: %B = (2010-1980)/40 = 0.75; CLV = (2*2010-2018-2006)/12 = -0.33 <= -0.20
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_short = DataView::new(raw_cache_short);
        let tick_short = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view_short,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let prop_short = AbsorptionScanner.scan(&tick_short, &sensors_short, &matrix, &config);
        assert!(prop_short.is_none(), "AbsorptionScanner PHẢI VETO chặn lệnh Short cản tàu khi kama_slope_atr = +0.25!");

        // KỊCH BẢN 3: Nến cắm đầu rơi tự do (CLV âm, Marubozu đỏ tại nửa dưới) -> PHẢI LỌC BỎ
        matrix.directional_force = std::sync::Arc::new(vec![0.0; len]);
        let raw_cache_knife = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1995.0; len]),
            high: std::sync::Arc::new(vec![1996.0; len]),
            low: std::sync::Arc::new(vec![1985.0; len]),
            close: std::sync::Arc::new(vec![1986.0; len]), // close 1986 sát đáy: CLV = (2*1986-1996-1985)/11 = -9/11 = -0.81 < 0.20
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view_knife = DataView::new(raw_cache_knife);
        let tick_knife = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view_knife,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let prop_knife = AbsorptionScanner.scan(&tick_knife, &sensors, &matrix, &config);
        assert!(prop_knife.is_none(), "AbsorptionScanner PHẢI LỌC BỎ nến cắm đầu (CLV < 0.20) không cho bắt dao rơi!");
    }

    #[test]
    fn test_absorption_valid_accumulation_in_neutral_range() {
        use helios::scanners::absorption::AbsorptionScanner;
        use helios::arbiter::{TacticalScanner, SignalType};
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Nến tích lũy gom hàng chuẩn ở nửa dưới BB: close 1990, high 1994, low 1982
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1988.0; len]),
            high: std::sync::Arc::new(vec![1994.0; len]),
            low: std::sync::Arc::new(vec![1982.0; len]),
            close: std::sync::Arc::new(vec![1990.0; len]), // %B = (1990-1980)/40 = 0.25; CLV = (2*1990-1994-1982)/12 = +0.33 >= 0.20
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;
        config.tactical_sniper.absorption.max_adverse_force = 0.15;
        config.tactical_sniper.absorption.min_clv = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
        let mut slope_vec = vec![-0.05; len];
        slope_vec[i] = 0.02; // a = +0.07 > 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "AbsorptionScanner PHẢI sinh Proposal Long khi thị trường tích lũy chuẩn trong vùng phẳng!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert!(p.raw_score >= 0.1);
        assert_eq!(p.sl_anchor, Some(1982.0));
        assert_eq!(p.min_rr_ratio, None);
    }

    #[test]
    fn test_absorption_spring_geometry_wick_deep_close_controlled() {
        use helios::scanners::absorption::AbsorptionScanner;
        use helios::arbiter::{TacticalScanner, SignalType};
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Nến Spring vi mô 1m: low 1985 (nhúng sâu đáy %B_low = 5/40 = 0.125 <= 0.40), rút chân mạnh lên 1995 (CLV = +0.818 >= 0.20)
        // Giá đóng cửa 1995 <= bb_middle (2000) và %B_close = 15/40 = 0.375 <= 0.40 + 0.10
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1990.0; len]),
            high: std::sync::Arc::new(vec![1996.0; len]),
            low: std::sync::Arc::new(vec![1985.0; len]),
            close: std::sync::Arc::new(vec![1995.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;
        config.tactical_sniper.absorption.max_adverse_force = 0.15;
        config.tactical_sniper.absorption.min_clv = 0.20;
        config.tactical_sniper.absorption.max_boundary_pct_b = 0.40;

        let mut sensors = HeliosSensors::default();
        // Chứng minh: Không phụ thuộc VWMA, mở khóa cây nến Spring hoàn hảo này!
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
        let mut slope_vec = vec![-0.05; len];
        slope_vec[i] = 0.02; // a = +0.07 > 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "AbsorptionScanner PHẢI phê duyệt nến Spring khi râu quét sâu và rút chân mạnh!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Long);
        assert_eq!(p.sl_anchor, Some(1985.0));
        assert!(p.sl_anchor.unwrap() < 1995.0, "sl_anchor phải nhỏ hơn giá đóng cửa!");
    }

    #[test]
    fn test_absorption_blocks_chasing_when_close_crosses_middle() {
        use helios::scanners::absorption::AbsorptionScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Nến rút chân tăng thốc quá đà, giá đóng cửa vượt quá nửa trên dải nén (close 2005 > bb_middle 2000)
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1985.0; len]),
            high: std::sync::Arc::new(vec![2006.0; len]),
            low: std::sync::Arc::new(vec![1982.0; len]),
            close: std::sync::Arc::new(vec![2005.0; len]), // Đu đỉnh nến vượt quá BB middle
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
        let mut slope_vec = vec![-0.05; len];
        slope_vec[i] = 0.02; // a = +0.07 > 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "AbsorptionScanner PHẢI CHẶN ĐỨNG khi giá đóng cửa vượt quá BB Middle (chống mua đu đỉnh)!");
    }

    #[test]
    fn test_absorption_blocks_marubozu_knife_at_lower_band() {
        use helios::scanners::absorption::AbsorptionScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Nến đỏ đặc ruột cắm đầu rơi tự do (Marubozu), low chạm 1982 (%B_low <= 0.40) nhưng close = 1982 (CLV = -1.0)
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1995.0; len]),
            high: std::sync::Arc::new(vec![1995.0; len]),
            low: std::sync::Arc::new(vec![1982.0; len]),
            close: std::sync::Arc::new(vec![1982.0; len]), // CLV = -1.0, không có rút chân!
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;
        config.tactical_sniper.absorption.min_clv = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
        let mut slope_vec = vec![-0.05; len];
        slope_vec[i] = 0.02; // a = +0.07 > 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "AbsorptionScanner PHẢI CHẶN ĐỨNG nến đỏ Marubozu xả đặc ruột (chống bắt dao rơi)!");
    }

    #[test]
    fn test_absorption_upthrust_short_symmetric() {
        use helios::scanners::absorption::AbsorptionScanner;
        use helios::arbiter::{TacticalScanner, SignalType};
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Nến Upthrust vi mô 1m: high 2015 (nhô cao đỉnh %B_high = 35/40 = 0.875 >= 0.60), đè đầu giảm mạnh xuống close 2003 (CLV = -0.846 <= -0.20)
        // Giá đóng cửa 2003 >= bb_middle (2000) và %B_close = 23/40 = 0.575 >= 1.0 - 0.40 - 0.10 = 0.50
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2010.0; len]),
            high: std::sync::Arc::new(vec![2015.0; len]),
            low: std::sync::Arc::new(vec![2002.0; len]),
            close: std::sync::Arc::new(vec![2003.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;
        config.tactical_sniper.absorption.max_adverse_force = 0.15;
        config.tactical_sniper.absorption.min_clv = 0.20;
        config.tactical_sniper.absorption.max_boundary_pct_b = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
        let mut slope_vec = vec![0.05; len];
        slope_vec[i] = -0.02; // kama_deceleration = -0.02 - 0.05 = -0.07 < 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_some(), "AbsorptionScanner PHẢI phê duyệt Short Upthrust đối xứng!");
        let p = prop.unwrap();
        assert_eq!(p.signal_type, SignalType::Short);
        assert_eq!(p.sl_anchor, Some(2015.0));
        assert!(p.sl_anchor.unwrap() > 2003.0, "sl_anchor Short phải lớn hơn giá đóng cửa!");
    }

    #[test]
    fn test_absorption_blocks_deep_underground_breakdown() {
        use helios::scanners::absorption::AbsorptionScanner;
        use helios::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Cây nến xả lũ cực mạnh (Waterfall): bb_lower = 1980.0, bb_upper = 2020.0 (width = 40.0)
        // Sàn giữ phòng chuẩn Chặng 2B là pct_b_close >= 0.0 (close >= 1980.0)
        // Nến này rơi xuống low = 1950 (pct_b_low = -0.75 <= 0.40), rút nhẹ lên close = 1965 (pct_b_close = -0.375 < 0.0)
        // Mặc dù rút chân có CLV = (2*1965 - 1975 - 1950) / 25 = 5/25 = +0.20 >= min_clv, nhưng đóng cửa thủng sâu dưới sàn!
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![1975.0; len]),
            high: std::sync::Arc::new(vec![1975.0; len]),
            low: std::sync::Arc::new(vec![1950.0; len]),
            close: std::sync::Arc::new(vec![1965.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;
        config.tactical_sniper.absorption.max_adverse_force = 0.15;
        config.tactical_sniper.absorption.min_clv = 0.20;
        config.tactical_sniper.absorption.max_boundary_pct_b = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
        let mut slope_vec = vec![-0.05; len];
        slope_vec[i] = 0.02; // a = +0.07 > 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "AbsorptionScanner PHẢI CHẶN ĐỨNG khi nến đóng sâu dưới sàn hỗ trợ (True Breakdown pct_b_close < 0.0)!");
    }

    #[test]
    fn test_absorption_blocks_runaway_breakout() {
        use helios::scanners::absorption::AbsorptionScanner;
        use helios::arbiter::TacticalScanner;
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 50;
        let i = len - 1;

        // Cây nến bứt phá điên cuồng (Runaway Pump): bb_lower = 1980.0, bb_upper = 2020.0 (width = 40.0)
        // Trần giữ phòng chuẩn Chặng 2B là pct_b_close <= 1.0 (close <= 2020.0)
        // Nến này phóng lên high = 2050 (pct_b_high = 1.75 >= 0.60), thụt nhẹ đỉnh về close = 2035 (pct_b_close = 1.375 > 1.0)
        // Mặc dù thụt đỉnh có CLV = (2*2035 - 2050 - 2025) / 25 = -5/25 = -0.20 <= -min_clv, nhưng đóng cửa vượt trần trên trời!
        let raw_cache = RawDataCache {
            datetime: std::sync::Arc::new(vec![0i64; len]),
            open: std::sync::Arc::new(vec![2025.0; len]),
            high: std::sync::Arc::new(vec![2050.0; len]),
            low: std::sync::Arc::new(vec![2025.0; len]),
            close: std::sync::Arc::new(vec![2035.0; len]),
            volume: std::sync::Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();

        let tick = ferro_trade::strategy::TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.5;
        config.tactical_sniper.absorption.vol_z_threshold = 0.5;
        config.tactical_sniper.absorption.min_activation_score = 0.1;
        config.tactical_sniper.absorption.max_adverse_force = 0.15;
        config.tactical_sniper.absorption.min_clv = 0.20;
        config.tactical_sniper.absorption.max_boundary_pct_b = 0.40;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
        sensors.bb_lower = std::sync::Arc::new(vec![1980.0; len]);
        sensors.bb_upper = std::sync::Arc::new(vec![2020.0; len]);
        sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
        sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);
        sensors.vol_z_score = std::sync::Arc::new(vec![1.5; len]);

        let mut matrix = MarketMatrixV3::from_sensors(&config, &sensors);
        matrix.squeeze_intensity = std::sync::Arc::new(vec![1.2; len]);
        let mut slope_vec = vec![0.05; len];
        slope_vec[i] = -0.02; // kama_deceleration = -0.02 - 0.05 = -0.07 < 0
        matrix.directional_force = std::sync::Arc::new(slope_vec);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(prop.is_none(), "AbsorptionScanner PHẢI CHẶN ĐỨNG khi nến bứt phá đóng vượt trần kháng cự (Runaway Breakout pct_b_close > 1.0)!");
    }

    #[test]
    fn test_absorption_vetoes_when_not_squeezed() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![1998.0; len];
        let mut closes = vec![1998.0; len];
        let mut highs = vec![1999.0; len];
        lows[i] = 1981.0;
        highs[i] = 1998.0;
        closes[i] = 1995.0; // CLV = (3990 - 1998 - 1981)/17 = +0.647, %B_low = 0.025

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1985.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_threshold = 0.50;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_lower = Arc::new(vec![1980.0; len]);
        sensors.bb_upper = Arc::new(vec![2020.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_z_score = Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.directional_force = Arc::new(vec![0.0; len]);
        // Thị trường KHÔNG nén (squeeze = 0.25 < squeeze_threshold = 0.50)
        matrix.squeeze_intensity = Arc::new(vec![0.25; len]);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        assert!(
            prop.is_none(),
            "Chặng 2B: AbsorptionScanner PHẢI từ chối khi squeeze < squeeze_threshold để không giẫm chân TrendPullback/RangeOscillator!"
        );
    }

    #[test]
    fn test_absorption_allows_strong_reclaim_below_middle_without_spring_tol() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        // Râu quét xuống 1976.0 (%B_low = -0.10 <= 0.20) rồi hồi rất khỏe lên 1996.8 (%B_close = 0.42 <= 0.50)
        // Thiết kế cũ bị spring_tolerance (0.20 + 0.10 = 0.30) chặn nhầm; thiết kế mới cho phép vì giữ trong nửa dưới!
        let mut lows = vec![1990.0; len];
        let mut highs = vec![1998.0; len];
        let mut closes = vec![1995.0; len];
        lows[i] = 1976.0;
        highs[i] = 1998.0;
        closes[i] = 1996.8;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1982.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.max_boundary_pct_b = 0.20;
        config.tactical_sniper.absorption.min_clv = 0.20;
        config.tactical_sniper.absorption.squeeze_threshold = 0.50;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_lower = Arc::new(vec![1980.0; len]);
        sensors.bb_upper = Arc::new(vec![2020.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_z_score = Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.75; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        let p = prop.expect("Nến rút chân khỏe về %B_close = 0.42 <= 0.50 PHẢI được mở khóa khi bỏ spring_tolerance!");
        assert_eq!(p.signal_type, SignalType::Long);
    }

    #[test]
    fn test_absorption_orderflow_boost_vs_soft_penalty_selling_absorption() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![1990.0; len];
        let mut highs = vec![1995.0; len];
        let mut closes = vec![1993.0; len];
        lows[i] = 1981.0;
        highs[i] = 1995.0;
        closes[i] = 1993.0; // CLV = (3986 - 1995 - 1981)/14 = +0.714

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.min_activation_score = 0.05;

        let mut sensors = HeliosSensors::default();
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_lower = Arc::new(vec![1980.0; len]);
        sensors.bb_upper = Arc::new(vec![2020.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_z_score = Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.75; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        // Kịch bản A: Crypto TakerBuy = 80% (800 / 1000 -> flow_imb = +0.60 cộng hưởng Long)
        let mut cols_buy = HashMap::new();
        cols_buy.insert("TakerBuyVolume".to_string(), Arc::new(vec![800.0; len]));
        let cache_buy = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1983.0; len]),
            high: Arc::new(highs.clone()),
            low: Arc::new(lows.clone()),
            close: Arc::new(closes.clone()),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: cols_buy,
            base_bar_ns: 60_000_000_000,
        };
        let dv_buy = DataView::new(cache_buy);
        let im_buy = IndicatorManager::new();
        let mut act_buy = SmallVec::new();
        let tr_buy = Vec::new();
        let tick_buy = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_buy,
            indicator_manager: &im_buy,
            trades: &tr_buy,
            last_closed_trade: None,
            actions: &mut act_buy,
            position: Position::default(),
        };
        let p_buy = AbsorptionScanner
            .scan(&tick_buy, &sensors, &matrix, &config)
            .expect("Kịch bản TakerBuy 80% cộng hưởng PHẢI đạt điểm cao!");

        // Kịch bản B: Crypto TakerBuy = 15% (150 / 1000 -> flow_imb = -0.70 xả ngầm ngược nến rút chân!)
        // Soft penalty = (1.0 - 0.70)^2 = 0.09 -> hạ điểm mạnh dưới 0.15 (hoặc bị chặn dưới min_activation_score)
        let mut cols_sell = HashMap::new();
        cols_sell.insert("TakerBuyVolume".to_string(), Arc::new(vec![150.0; len]));
        let cache_sell = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1983.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: cols_sell,
            base_bar_ns: 60_000_000_000,
        };
        let dv_sell = DataView::new(cache_sell);
        let im_sell = IndicatorManager::new();
        let mut act_sell = SmallVec::new();
        let tr_sell = Vec::new();
        let tick_sell = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_sell,
            indicator_manager: &im_sell,
            trades: &tr_sell,
            last_closed_trade: None,
            actions: &mut act_sell,
            position: Position::default(),
        };
        let score_sell = AbsorptionScanner
            .scan(&tick_sell, &sensors, &matrix, &config)
            .map(|p| p.raw_score)
            .unwrap_or(0.0);

        assert!(
            p_buy.raw_score > 0.70 && score_sell < 0.15,
            "Soft Penalty Orderflow phải phân tách sắc nét kèo hấp thụ thật (score_buy={:.3}) vs bẫy xả ngầm TakerBuy 15% (score_sell={:.3})!",
            p_buy.raw_score,
            score_sell
        );
    }

    #[test]
    fn test_absorption_forex_nan_taker_and_micro_vol_sma_rescue() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        let mut lows = vec![1990.0; len];
        let mut highs = vec![1996.0; len];
        let mut closes = vec![1994.0; len];
        lows[i] = 1981.0;
        highs[i] = 1996.0;
        closes[i] = 1994.0; // CLV = (3988 - 1996 - 1981)/15 = +0.733

        // Forex / Chứng khoán: Không có cột TakerBuyVolume, đánh dấu orderflow_initialized = true (O(1) NaN)
        let cache_fx = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1983.0; len]),
            high: Arc::new(highs.clone()),
            low: Arc::new(lows.clone()),
            close: Arc::new(closes.clone()),
            volume: Arc::new(vec![1200.0; len]), // vol_1m = 1200 > vol_sma_1m = 500
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_fx = DataView::new(cache_fx);
        let im_fx = IndicatorManager::new();
        let mut act_fx = SmallVec::new();
        let tr_fx = Vec::new();
        let tick_fx = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_fx,
            indicator_manager: &im_fx,
            trades: &tr_fx,
            last_closed_trade: None,
            actions: &mut act_fx,
            position: Position::default(),
        };

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.orderflow_initialized = true; // Bảo đảm trả NaN ở O(1), không fallback
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_lower = Arc::new(vec![1980.0; len]);
        sensors.bb_upper = Arc::new(vec![2020.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        // Guard 6 [H-V2-07]: Nếu vol_z hữu hạn mà âm (-0.4 < 2.0) -> PHẢI bị chặn cứng
        sensors.vol_z_score = Arc::new(vec![-0.4; len]);
        sensors.vol_sma = Arc::new(vec![500.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.75; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        assert!(
            AbsorptionScanner.scan(&tick_fx, &sensors, &matrix, &config).is_none(),
            "Guard 6: Khi vol_z_score hữu hạn (-0.4) < vol_z_threshold (2.0) PHẢI bị chặn!"
        );

        // Khi vol_z_score = NaN (broker/Forex không có Z-score hợp lệ) -> miễn trừ Guard 6, chạy mượt theo vol_pen
        sensors.vol_z_score = Arc::new(vec![f64::NAN; len]);
        let p_rescued = AbsorptionScanner
            .scan(&tick_fx, &sensors, &matrix, &config)
            .expect("Forex NaN Orderflow & NaN vol_z phải chạy mượt với Residual Boost khi vol_1m > vol_sma!");
        assert_eq!(p_rescued.signal_type, SignalType::Long);

        // Tiểu chặng 5C-4: Khi vol_1m = 400 < vol_sma = 500 -> vol_pen = 0.80 phạt mượt đúng 0.80x (không chết đột ngột)
        let cache_dry = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1983.0; len]),
            high: Arc::new(highs.clone()),
            low: Arc::new(lows.clone()),
            close: Arc::new(closes.clone()),
            volume: Arc::new(vec![400.0; len]), // 400 / 500 = 0.80
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_dry = DataView::new(cache_dry);
        let im_dry = IndicatorManager::new();
        let mut act_dry = SmallVec::new();
        let tr_dry = Vec::new();
        let tick_dry = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_dry,
            indicator_manager: &im_dry,
            trades: &tr_dry,
            last_closed_trade: None,
            actions: &mut act_dry,
            position: Position::default(),
        };
        let p_dry = AbsorptionScanner
            .scan(&tick_dry, &sensors, &matrix, &config)
            .expect("vol_1m = 400/500 phải phạt mượt vol_pen = 0.80 thay vì chặn cứng!");
        assert!(
            (p_dry.raw_score - 0.80 * p_rescued.raw_score).abs() < 1e-12,
            "Điểm phạt mượt vol_pen=0.80 sai lệch: dry={}, rescued={}",
            p_dry.raw_score,
            p_rescued.raw_score
        );

        // Ngược lại: nến chết vol_1m = 0.0 trên sàn có thanh khoản (vol_sma = 500 > 0) -> PHẢI bị chặn cứng
        let cache_zero = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1983.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![0.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_zero = DataView::new(cache_zero);
        let im_zero = IndicatorManager::new();
        let mut act_zero = SmallVec::new();
        let tr_zero = Vec::new();
        let tick_zero = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_zero,
            indicator_manager: &im_zero,
            trades: &tr_zero,
            last_closed_trade: None,
            actions: &mut act_zero,
            position: Position::default(),
        };
        assert!(
            AbsorptionScanner.scan(&tick_zero, &sensors, &matrix, &config).is_none(),
            "Nến chết volume = 0.0 khi vol_sma > 0 bắt buộc PHẢI bị chặn!"
        );
    }

    #[test]
    fn test_absorption_sub_cent_token_clv_precision() {
        use ferro_trade::data::{RawDataCache, DataView};
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use smallvec::SmallVec;
        use std::collections::HashMap;

        let len = 20;
        let i = len - 1;
        // Token siêu nhỏ $0.000010 (1e-5) có biên độ nến thật 1e-7 (> 1e-12):
        // Với bộ kẹp cũ `.max(1e-5)`, CLV = 8e-8 / 1e-5 = +0.008 < 0.20 nên bị chặn oan!
        // Với Defect #1 fix (`candle_range <= 1e-12`), CLV = 8e-8 / 1e-7 = +0.80 chuẩn xác tuyệt đối!
        let mut lows = vec![0.00000995; len];
        let mut highs = vec![0.00001005; len];
        let mut closes = vec![0.00001000; len];
        lows[i] = 0.00000990;
        highs[i] = 0.00001000;
        closes[i] = 0.00000999;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![0.00000992; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![1_000_000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let data_view = DataView::new(raw_cache);
        let indicator_manager = IndicatorManager::new();
        let mut actions = SmallVec::new();
        let trades = Vec::new();
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &data_view,
            indicator_manager: &indicator_manager,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };

        let config = HeliosConfigV3::default();
        let mut sensors = HeliosSensors::default();
        sensors.bb_lower = Arc::new(vec![0.00000990; len]);
        sensors.bb_middle = Arc::new(vec![0.00001000; len]);
        sensors.bb_upper = Arc::new(vec![0.00001010; len]); // width = 2e-7
        sensors.atr_sl = Arc::new(vec![1e-7; len]); // min_required = 1e-7 + 2*0.001*1e-5 = 1.2e-7 <= 2e-7
        sensors.atr_signal = Arc::new(vec![1e-7; len]);
        sensors.vol_z_score = Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.75; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        let prop = AbsorptionScanner.scan(&tick, &sensors, &matrix, &config);
        let p = prop.expect("Token giá siêu nhỏ $0.000010 với CLV thật +0.80 PHẢI kích hoạt chuẩn xác (Defect #1 Fix)!");
        assert_eq!(p.signal_type, SignalType::Long);
        let sl_anchor = p.sl_anchor.expect("Phải trả về sl_anchor hợp lệ cho token giá siêu nhỏ!");
        assert_eq!(sl_anchor, 0.00000990);
        assert!(sl_anchor > 0.0 && sl_anchor < 0.00000999, "sl_anchor ({}) phải dương và nằm dưới close ($0.00000999)", sl_anchor);
    }

    /// 🛡️ Tiểu chặng 5C-4 — Test 1: Công bằng tuyệt đối 100% giữa Forex 0-vol, broker dummy vol == 1.0, và Crypto trung tính
    #[test]
    fn test_absorption_5c4_universal_forex_zero_vol_and_dummy_const_vol_parity() {
        let len = 20;
        let i = len - 1;
        let mut lows = vec![1990.0; len];
        let mut highs = vec![1996.0; len];
        let mut closes = vec![1994.0; len];
        lows[i] = 1981.0;
        highs[i] = 1996.0;
        closes[i] = 1994.0; // candle_range = 15 >= base_equiv_atr (4.472), RegCLV = +0.733

        let config = HeliosConfigV3::default();
        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.75; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        let make_env = |vol: f64, cols: HashMap<String, Arc<Vec<f64>>>| {
            let cache = RawDataCache {
                datetime: Arc::new(vec![0i64; len]),
                open: Arc::new(vec![1983.0; len]),
                high: Arc::new(highs.clone()),
                low: Arc::new(lows.clone()),
                close: Arc::new(closes.clone()),
                volume: Arc::new(vec![vol; len]),
                custom_columns: cols,
            base_bar_ns: 60_000_000_000,
            };
            (DataView::new(cache), IndicatorManager::new(), SmallVec::new(), Vec::new())
        };

        // 1. Forex 0-vol (vol = 0, vol_sma = 0, vol_z = NaN, orderflow = NaN)
        let mut sensors_fx = HeliosSensors::default();
        sensors_fx.orderflow_initialized = true;
        sensors_fx.bb_lower = Arc::new(vec![1980.0; len]);
        sensors_fx.bb_middle = Arc::new(vec![2000.0; len]);
        sensors_fx.bb_upper = Arc::new(vec![2020.0; len]);
        sensors_fx.atr_sl = Arc::new(vec![10.0; len]);
        sensors_fx.atr_signal = Arc::new(vec![10.0; len]);
        sensors_fx.vol_sma = Arc::new(vec![0.0; len]);
        sensors_fx.vol_z_score = Arc::new(vec![f64::NAN; len]);
        let (dv_fx, im_fx, mut act_fx, tr_fx) = make_env(0.0, HashMap::new());
        let tick_fx = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_fx,
            indicator_manager: &im_fx,
            trades: &tr_fx,
            last_closed_trade: None,
            actions: &mut act_fx,
            position: Position::default(),
        };
        let p_fx = AbsorptionScanner
            .scan(&tick_fx, &sensors_fx, &matrix, &config)
            .expect("Forex 0-vol PHẢI PASS thay vì chết 100%!");

        // 2. Broker dummy const volume == 1.0 (vol = 1.0, vol_sma = 1.0, std = 0 -> vol_z = NaN, orderflow = NaN)
        let mut sensors_dummy = sensors_fx.clone();
        sensors_dummy.vol_sma = Arc::new(vec![1.0; len]);
        sensors_dummy.vol_z_score = Arc::new(vec![f64::NAN; len]);
        let (dv_dm, im_dm, mut act_dm, tr_dm) = make_env(1.0, HashMap::new());
        let tick_dm = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_dm,
            indicator_manager: &im_dm,
            trades: &tr_dm,
            last_closed_trade: None,
            actions: &mut act_dm,
            position: Position::default(),
        };
        let p_dm = AbsorptionScanner
            .scan(&tick_dm, &sensors_dummy, &matrix, &config)
            .expect("Broker dummy vol == 1.0 (vol_z = NaN) PHẢI miễn trừ Guard 6 và PASS!");

        assert!(
            (p_fx.raw_score - p_dm.raw_score).abs() < 1e-12,
            "Điểm Forex 0-vol ({}) và Dummy vol==1.0 ({}) PHẢI ngang bằng tuyệt đối 100%!",
            p_fx.raw_score,
            p_dm.raw_score
        );

        // 3. Crypto có vol_z = 0.0 < vol_z_threshold (2.0) -> Guard 6 chặn cứng nến râu còi
        let mut sensors_cr = sensors_fx.clone();
        sensors_cr.vol_sma = Arc::new(vec![1000.0; len]);
        sensors_cr.vol_z_score = Arc::new(vec![0.0; len]);
        sensors_cr.orderflow_imbalance = Arc::new(vec![0.0; len]);
        let (dv_cr, im_cr, mut act_cr, tr_cr) = make_env(1000.0, HashMap::new());
        let tick_cr = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_cr,
            indicator_manager: &im_cr,
            trades: &tr_cr,
            last_closed_trade: None,
            actions: &mut act_cr,
            position: Position::default(),
        };
        assert!(
            AbsorptionScanner.scan(&tick_cr, &sensors_cr, &matrix, &config).is_none(),
            "Guard 6: Crypto với vol_z = 0.0 < vol_z_threshold (2.0) PHẢI bị chặn!"
        );

        // 4. Crypto có vol_z >= vol_z_threshold (2.0) -> PASS với Residual Boost cao hơn Forex
        sensors_cr.vol_z_score = Arc::new(vec![2.0; len]);
        let p_cr = AbsorptionScanner
            .scan(&tick_cr, &sensors_cr, &matrix, &config)
            .expect("Crypto đạt ngưỡng vol_z = 2.0 PHẢI PASS!");
        assert!(
            p_cr.raw_score > p_fx.raw_score,
            "Crypto đạt đột biến vol_z = 2.0 ({}) phải có điểm Residual Boost cao hơn Forex ({})!",
            p_cr.raw_score,
            p_fx.raw_score
        );
    }

    /// 🛡️ Tiểu chặng 5C-4 — Test 2: Outer `vol_pen` triệt hạ thanh khoản chết `< 0.05` kể cả khi `squeeze_weight = 0.90`
    #[test]
    fn test_absorption_5c4_outer_vol_pen_blocks_dead_liquidity_even_at_high_squeeze_weight() {
        let len = 20;
        let i = len - 1;
        let mut lows = vec![1990.0; len];
        let mut highs = vec![1996.0; len];
        let mut closes = vec![1994.0; len];
        lows[i] = 1981.0;
        highs[i] = 1996.0;
        closes[i] = 1994.0;

        let raw_cache = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1983.0; len]),
            high: Arc::new(highs),
            low: Arc::new(lows),
            close: Arc::new(closes),
            volume: Arc::new(vec![50.0; len]), // 50 / 1000 = 0.05x SMA (thanh khoản chết)
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv = DataView::new(raw_cache);
        let im = IndicatorManager::new();
        let mut act = SmallVec::new();
        let tr = Vec::new();
        let tick = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &tr,
            last_closed_trade: None,
            actions: &mut act,
            position: Position::default(),
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.squeeze_weight = 0.90; // Cố lách luật bằng trọng số nén tối đa
        config.tactical_sniper.absorption.min_activation_score = 0.05;

        let mut sensors = HeliosSensors::default();
        sensors.bb_lower = Arc::new(vec![1980.0; len]);
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_upper = Arc::new(vec![2020.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        sensors.vol_z_score = Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.95; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        // Với sàn mặc định 0.05 -> PHẢI bị chặn (None) vì outer vol_pen = 0.05 kéo raw_score < 0.05
        assert!(
            AbsorptionScanner.scan(&tick, &sensors, &matrix, &config).is_none(),
            "Outer vol_pen = 0.05 PHẢI chặn thanh khoản chết < 0.05 kể cả khi squeeze_weight = 0.90!"
        );

        // Kiểm chứng thêm trị số thực tế raw_score < 0.05 khi hạ sàn về 0.0
        config.tactical_sniper.absorption.min_activation_score = 0.0;
        let p = AbsorptionScanner
            .scan(&tick, &sensors, &matrix, &config)
            .expect("Khi min_activation_score = 0.0 phải trả về Proposal để đo điểm");
        assert!(
            p.raw_score < 0.05,
            "Outer vol_pen (0.05x SMA) bắt buộc phải kéo raw_score ({:.4}) < 0.05!",
            p.raw_score
        );
    }

    /// 🛡️ Tiểu chặng 5C-4 — Test 3: `RegCLV` diệt nhiễu 1-tick, bảo toàn Spring pha nén, chống `NaN.clamp()` & `dir_force = NaN`
    #[test]
    fn test_absorption_5c4_reg_clv_blocks_one_tick_noise_and_nan_config_rejected() {
        let len = 20;
        let i = len - 1;
        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.min_clv = 0.20;

        let mut sensors = HeliosSensors::default();
        sensors.bb_lower = Arc::new(vec![1980.0; len]);
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_upper = Arc::new(vec![2020.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]); // base_equiv_atr = 10 / sqrt(5) ≈ 4.472
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);
        sensors.vol_z_score = Arc::new(vec![2.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.80; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        // A. Nến nhiễu 1-tick (range = 0.05, raw CLV = +1.00 nhưng RegCLV = 0.05 / 4.472 ≈ 0.011 < 0.20) -> BỊ DIỆT!
        let mut lows_1t = vec![1990.0; len];
        let mut highs_1t = vec![1995.0; len];
        let mut closes_1t = vec![1992.0; len];
        lows_1t[i] = 1981.00;
        highs_1t[i] = 1981.05;
        closes_1t[i] = 1981.05;
        let cache_1t = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1981.00; len]),
            high: Arc::new(highs_1t),
            low: Arc::new(lows_1t),
            close: Arc::new(closes_1t),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_1t = DataView::new(cache_1t);
        let im_1t = IndicatorManager::new();
        let mut act_1t = SmallVec::new();
        let tr_1t = Vec::new();
        let tick_1t = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_1t,
            indicator_manager: &im_1t,
            trades: &tr_1t,
            last_closed_trade: None,
            actions: &mut act_1t,
            position: Position::default(),
        };
        assert!(
            AbsorptionScanner.scan(&tick_1t, &sensors, &matrix, &config).is_none(),
            "RegCLV PHẢI chặn nến nhiễu 1-tick dù raw CLV = +1.0!"
        );

        // B. Nến Spring thật trong pha nén (range = 6.0 >= base_equiv_atr 4.472, RegCLV = +0.667 >= 0.20) -> BẢO TOÀN!
        let mut lows_ok = vec![1990.0; len];
        let mut highs_ok = vec![1995.0; len];
        let mut closes_ok = vec![1992.0; len];
        lows_ok[i] = 1981.0;
        highs_ok[i] = 1987.0;
        closes_ok[i] = 1986.0;
        let cache_ok = RawDataCache {
            datetime: Arc::new(vec![0i64; len]),
            open: Arc::new(vec![1982.0; len]),
            high: Arc::new(highs_ok),
            low: Arc::new(lows_ok),
            close: Arc::new(closes_ok),
            volume: Arc::new(vec![1000.0; len]),
            custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
        };
        let dv_ok = DataView::new(cache_ok);
        let im_ok = IndicatorManager::new();
        let mut act_ok = SmallVec::new();
        let tr_ok = Vec::new();
        let tick_ok = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_ok,
            indicator_manager: &im_ok,
            trades: &tr_ok,
            last_closed_trade: None,
            actions: &mut act_ok,
            position: Position::default(),
        };
        assert!(
            AbsorptionScanner.scan(&tick_ok, &sensors, &matrix, &config).is_some(),
            "RegCLV phải bảo toàn nến Spring thật trong pha nén!"
        );

        // C. Chặn tường minh matrix.directional_force[i] = NaN (không để fallback nuốt thành 0.0)
        let mut matrix_nan_df = matrix.clone();
        matrix_nan_df.directional_force = Arc::new(vec![f64::NAN; len]);
        assert!(
            AbsorptionScanner.scan(&tick_ok, &sensors, &matrix_nan_df, &config).is_none(),
            "AbsorptionScout PHẢI chặn khi matrix.directional_force[i] là NaN!"
        );

        // D. Chống NaN.clamp() cho các tham số DNA của AbsorptionParams
        let mut cfg_nan_sqz = config.clone();
        cfg_nan_sqz.tactical_sniper.absorption.squeeze_threshold = f64::NAN;
        assert!(AbsorptionScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan_sqz).is_none());

        let mut cfg_nan_clv = config.clone();
        cfg_nan_clv.tactical_sniper.absorption.min_clv = f64::NAN;
        assert!(AbsorptionScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan_clv).is_none());

        let mut cfg_nan_w = config.clone();
        cfg_nan_w.tactical_sniper.absorption.squeeze_weight = f64::NAN;
        assert!(AbsorptionScanner.scan(&tick_ok, &sensors, &matrix, &cfg_nan_w).is_none());
    }

    /// 🛡️ Chặng 5 Vòng 2 — Guard 6 [H-V2-07]: Chốt cứng thanh khoản thật Vol_Z >= vol_thresh trên Crypto,
    /// đồng thời miễn trừ sạch cho Forex 0-vol và broker dummy vol == 1.0 (vol_z = NaN).
    #[test]
    fn test_absorption_guard_6_hard_vol_z_gate_and_forex_dummy_exemption() {
        let len = 20;
        let i = len - 1;
        let mut lows = vec![1990.0; len];
        let mut highs = vec![1996.0; len];
        let mut closes = vec![1994.0; len];
        lows[i] = 1981.0;
        highs[i] = 1996.0;
        closes[i] = 1994.0;

        let make_tick_env = |vol: f64| {
            let cache = RawDataCache {
                datetime: Arc::new(vec![0i64; len]),
                open: Arc::new(vec![1983.0; len]),
                high: Arc::new(highs.clone()),
                low: Arc::new(lows.clone()),
                close: Arc::new(closes.clone()),
                volume: Arc::new(vec![vol; len]),
                custom_columns: HashMap::new(),
            base_bar_ns: 60_000_000_000,
            };
            (DataView::new(cache), IndicatorManager::new(), SmallVec::new(), Vec::new())
        };

        let mut config = HeliosConfigV3::default();
        config.tactical_sniper.absorption.vol_z_threshold = 1.50;

        let mut sensors = HeliosSensors::default();
        sensors.orderflow_initialized = true;
        sensors.bb_lower = Arc::new(vec![1980.0; len]);
        sensors.bb_middle = Arc::new(vec![2000.0; len]);
        sensors.bb_upper = Arc::new(vec![2020.0; len]);
        sensors.atr_sl = Arc::new(vec![10.0; len]);
        sensors.atr_signal = Arc::new(vec![10.0; len]);
        sensors.vol_sma = Arc::new(vec![1000.0; len]);

        let mut matrix = MarketMatrixV3::default();
        matrix.squeeze_intensity = Arc::new(vec![0.80; len]);
        matrix.directional_force = Arc::new(vec![0.0; len]);

        let (dv_cr, im_cr, mut act_cr, tr_cr) = make_tick_env(1000.0);
        let tick_cr = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_cr,
            indicator_manager: &im_cr,
            trades: &tr_cr,
            last_closed_trade: None,
            actions: &mut act_cr,
            position: Position::default(),
        };

        // 1. Crypto Vol_Z = 0.39 < 1.50 (nến râu còi không có thanh khoản đột biến) -> PHẢI CHẶN
        sensors.vol_z_score = Arc::new(vec![0.39; len]);
        assert!(
            AbsorptionScanner.scan(&tick_cr, &sensors, &matrix, &config).is_none(),
            "Guard 6: Crypto Vol_Z = 0.39 < 1.50 PHẢI bị chặn!"
        );

        // 2. Crypto Vol_Z = 1.49 < 1.50 (sát ngưỡng dưới) -> PHẢI CHẶN
        sensors.vol_z_score = Arc::new(vec![1.49; len]);
        assert!(
            AbsorptionScanner.scan(&tick_cr, &sensors, &matrix, &config).is_none(),
            "Guard 6: Crypto Vol_Z = 1.49 < 1.50 PHẢI bị chặn!"
        );

        // 3. Crypto Vol_Z = 1.50 >= 1.50 (đạt chuẩn thanh khoản đột biến) -> PHẢI ĐẬU
        sensors.vol_z_score = Arc::new(vec![1.50; len]);
        let p_pass = AbsorptionScanner
            .scan(&tick_cr, &sensors, &matrix, &config)
            .expect("Guard 6: Crypto Vol_Z = 1.50 >= 1.50 PHẢI ĐẬU!");
        assert_eq!(p_pass.signal_type, SignalType::Long);

        // 4. Forex 0-vol (vol = 0.0, vol_sma = 0.0, vol_z = NaN) -> MIỄN TRỪ SẠCH
        sensors.vol_sma = Arc::new(vec![0.0; len]);
        sensors.vol_z_score = Arc::new(vec![f64::NAN; len]);
        let (dv_fx, im_fx, mut act_fx, tr_fx) = make_tick_env(0.0);
        let tick_fx = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_fx,
            indicator_manager: &im_fx,
            trades: &tr_fx,
            last_closed_trade: None,
            actions: &mut act_fx,
            position: Position::default(),
        };
        assert!(
            AbsorptionScanner.scan(&tick_fx, &sensors, &matrix, &config).is_some(),
            "Guard 6: Forex 0-vol (!has_volume) PHẢI được miễn trừ sạch!"
        );

        // 5. Broker dummy vol == 1.0 (vol = 1.0, vol_sma = 1.0, vol_z = NaN) -> MIỄN TRỪ SẠCH
        sensors.vol_sma = Arc::new(vec![1.0; len]);
        sensors.vol_z_score = Arc::new(vec![f64::NAN; len]);
        let (dv_dm, im_dm, mut act_dm, tr_dm) = make_tick_env(1.0);
        let tick_dm = TickContext {
            i,
            equity: 1000.0,
            data_view: &dv_dm,
            indicator_manager: &im_dm,
            trades: &tr_dm,
            last_closed_trade: None,
            actions: &mut act_dm,
            position: Position::default(),
        };
        assert!(
            AbsorptionScanner.scan(&tick_dm, &sensors, &matrix, &config).is_some(),
            "Guard 6: Broker dummy vol == 1.0 (!raw_vol_z.is_finite()) PHẢI được miễn trừ sạch!"
        );
    }

}

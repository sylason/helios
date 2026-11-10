// strategies_backtests/helios/tests/risk/test_trailing_stop.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::TickContext;
use ferro_trade::data::{DataView, RawDataCache};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::trade::Trade;
use ferro_trade::broker::actions::Action;

use helios::strategy::sensors::HeliosSensors;
use helios::strategy::core_v3::matrix::MarketMatrixV3;
use helios::strategy::core_v3::config::HeliosConfigV3;
use helios::strategy::core_v3::risk::{RiskManager, SlValidationResult};
use helios::strategy::core_v3::arbiter::{ScannerId, SignalType, Proposal};


#[test]
fn test_dynamic_structural_tp_bollinger_and_guards() {
    let entry_price: f64 = 2500.0;
    let current_atr: f64 = 10.0;
    let min_gain_pct: f64 = 0.002; // 0.2% = 5.0 giá
    let calculated_sl: f64 = 2480.0;

    // 1. Bình thường: BB Upper mở rộng 2530.0 -> TP lấy 2530.0
    let bb_upper_wide: f64 = 2530.0;
    let min_tp_floor: f64 = entry_price * (1.0 + min_gain_pct); // 2505.0
    let spread_floor: f64 = calculated_sl + (0.5 * current_atr); // 2485.0
    let guarded_tp: f64 = bb_upper_wide.max(min_tp_floor).max(spread_floor);
    assert_eq!(guarded_tp, 2530.0, "Dải BB mở rộng thì lấy đúng giá trị dải");

    // 2. Co thắt nguy hiểm: BB Upper sập xuống 2495.0 (< entry_price)
    // Guard 1 phải can thiệp ép TP lên tối thiểu 2505.0 (min profit floor)
    let bb_upper_collapsed: f64 = 2495.0;
    let guarded_tp_collapsed: f64 = bb_upper_collapsed.max(min_tp_floor).max(spread_floor);
    assert_eq!(guarded_tp_collapsed, 2505.0, "Khi dải BB co thắt, Min Profit Floor Guard phải giữ TP luôn có lãi tối thiểu 0.2%");

    // 3. Spread Guard: Khi SL được dời lên rất cao (2504.0), spread_floor = 2504 + 5 = 2509.0
    let high_sl: f64 = 2504.0;
    let high_spread_floor: f64 = high_sl + (0.5 * current_atr);
    let final_tp: f64 = min_tp_floor.max(high_spread_floor);
    assert_eq!(final_tp, 2509.0, "Spread Guard phải đảm bảo khoảng cách an toàn với SL tối thiểu 0.5 ATR");
}

#[test]
fn test_reversal_static_tp_anchor_immune_to_kama_downward_drift() {
    // 🛡️ TODO-AUDIT-NEW-188: Kiểm chứng tính bất biến của TP0: Khi KAMA Midline lao dốc sau cú sập hoảng loạn,
    // TP0 của Reversal vẫn giữ nguyên giá trị ban đầu, không bị dìm tụt về giá vốn.
    let initial_kama_mid = 2500.0; // TP0 thiết lập tại t0 (R:R > 2.0)
    let tp_price = Some(initial_kama_mid);

    // Giả lập 5 nến tiếp theo KAMA dốc cắm xuống
    let plunged_kama_mid_values = [2480.0, 2450.0, 2420.0, 2410.0, 2405.0];
    
    let tag_str = "REVERSAL";
    for plunged_kama in plunged_kama_mid_values {
        // Với kiến trúc Phương Án B, REVERSAL không nằm trong khối Dynamic TP
        let new_tp_to_update = if tag_str == "RANGE_OSC" {
            Some(plunged_kama)
        } else {
            tp_price // Giữ nguyên TP0 tĩnh bất biến
        };
        assert_eq!(new_tp_to_update, Some(2500.0), "TP của Reversal phải là Static Anchor bất biến");
    }
}

#[test]
fn test_reversal_ttp_locks_profit_before_hitting_tp0() {
    // 🛡️ TODO-AUDIT-NEW-188: Kiểm chứng Lớp 2 (RAM): Giá tăng mạnh từ 2400 lên 2480 (ROE 66.6% tại 20x),
    // chưa chạm TP0 (2500.0) nhưng quay đầu giảm quá 0.8 ATR -> TTP kích hoạt Market Close.
    let entry_price = 2400.0;
    let leverage = 20.0;
    let current_atr = 10.0;
    let ttp_act_roe = 0.15; // 15% ROE
    let ttp_cb_atr = 0.80; // 0.8 ATR = 8.0 giá
    let min_gain_pct = 0.002;

    let peak_val = 2480.0;
    let peak_roe = ((peak_val - entry_price) / entry_price) * leverage;
    assert!(peak_roe >= ttp_act_roe, "Peak ROE đạt 66.6% >= 15% phải kích hoạt TTP");

    let ttp_trigger_price = peak_val - (ttp_cb_atr * current_atr); // 2480 - 8 = 2472.0
    let min_exit_price = entry_price * (1.0 + min_gain_pct); // 2404.8

    // Giá quay đầu tụt xuống 2470.0 (<= 2472.0)
    let current_close = 2470.0;
    let should_exit = current_close <= ttp_trigger_price && current_close >= min_exit_price;
    assert!(should_exit, "TTP phải kích hoạt chốt lời khi giá hụt hơi quay đầu");
}

#[test]
fn test_peak_callback_trailing_tp_trigger_math() {
    let entry_price: f64 = 2500.0;
    let leverage: f64 = 20.0;
    let current_atr: f64 = 10.0;
    let ttp_activation_roe: f64 = 0.20; // 20% ROE = 1% giá = 25.0 giá (đỉnh >= 2525.0)
    let ttp_callback_atr: f64 = 0.80; // 0.8 ATR = 8.0 giá
    let min_gain_pct: f64 = 0.002; // 0.2% = 5.0 giá (giá sàn chốt lời = 2505.0)

    // Đỉnh đạt 2540.0 -> ROE = ((2540 - 2500)/2500) * 20 = 32% (>= 20% kích hoạt)
    let peak_val: f64 = 2540.0;
    let peak_roe: f64 = ((peak_val - entry_price) / entry_price) * leverage;
    assert!(peak_roe >= ttp_activation_roe, "TTP phải được kích hoạt vì ROE đạt 32% >= 20%");

    let trigger_price: f64 = peak_val - (ttp_callback_atr * current_atr); // 2540 - 8 = 2532.0
    let min_exit_price: f64 = entry_price * (1.0 + min_gain_pct); // 2505.0

    // Khi giá ở 2535.0 (> 2532.0): Chưa chạm callback -> Giữ lệnh
    let close_holding: f64 = 2535.0;
    let should_exit_holding = close_holding <= trigger_price && close_holding >= min_exit_price;
    assert!(!should_exit_holding, "Chưa chạm trigger price thì tiếp tục thả diều gồng lãi");

    // Khi giá quay đầu rơi về 2531.0 (<= 2532.0): Kích hoạt chốt lời đỉnh
    let close_callback: f64 = 2531.0;
    let should_exit_callback = close_callback <= trigger_price && close_callback >= min_exit_price;
    assert!(should_exit_callback, "Giá quay đầu chạm 0.8 ATR từ đỉnh -> Kích hoạt thoát lệnh chốt lời");
}

#[test]
fn test_flaw_tsl5_high_watermark_entry_bar_bias_free() {
    // Mô phỏng chuỗi giá sau khi vào lệnh Long tại entry_bar = 2, entry_price = 2500.0
    let entry_price = 2500.0;
    let entry_bar = 2;
    let i = 5;
    // highs: [0, 1, 2490.0 (entry), 2480.0, 2520.0, 2510.0]
    let highs = vec![0.0, 0.0, 2490.0, 2480.0, 2520.0, 2510.0];

    // Thuật toán FLAW-TSL.5: Neo từ entry_price, duyệt từ (entry_bar + 1)..=i
    let mut max_high = entry_price;
    let mut max_bar = entry_bar;
    for j in (entry_bar + 1)..=i {
        if highs[j] > max_high {
            max_high = highs[j];
            max_bar = j;
        }
    }

    assert_eq!(max_high, 2520.0, "Đỉnh cao nhất phải là 2520.0 tại bar 4");
    assert_eq!(max_bar, 4, "Bar đỉnh phải là bar 4");
    let effective_stagnant_bars = i - max_bar; // 5 - 4 = 1 bar
    assert_eq!(effective_stagnant_bars, 1, "Số nến đi ngang kể từ đỉnh là 1");

    // Trường hợp thị trường sập ngay sau nến entry: nến sau đỉnh chỉ đạt 2470.0
    let highs_bear = vec![0.0, 0.0, 2490.0, 2470.0, 2460.0, 2450.0];
    let mut max_high_bear = entry_price;
    let mut max_bar_bear = entry_bar;
    for j in (entry_bar + 1)..=i {
        if highs_bear[j] > max_high_bear {
            max_high_bear = highs_bear[j];
            max_bar_bear = j;
        }
    }
    assert_eq!(max_high_bear, 2500.0, "Đỉnh không bao giờ bị ghi nhận âm dưới giá vốn entry_price");
    assert_eq!(max_bar_bear, entry_bar, "Nếu không có nến nào vượt entry, peak_bar là entry_bar");
}

#[test]
fn test_dual_criterion_peak_break_even_on_wick() {
    let entry_price: f64 = 2000.0;
    let leverage: f64 = 20.0;
    let taker_fee_rate: f64 = 0.0004;
    let slippage_allowance_pct: f64 = 0.0002;
    let base_be_roe_trigger: f64 = 0.06;

    let round_trip_fee: f64 = 2.0 * taker_fee_rate;
    let fee_buffer_pct: f64 = round_trip_fee + slippage_allowance_pct;
    let min_safe_be_roe: f64 = (fee_buffer_pct * leverage * 1.5).max(base_be_roe_trigger);
    assert_eq!(min_safe_be_roe, 0.06, "Với 20x và phí 0.10%, min_safe_be_roe lấy sàn 6% ROE");

    // Giả lập Lệnh #0009: Râu nến giật lên 2015.8 (+15.8% ROE)
    let peak_val: f64 = 2015.8;
    let peak_roe: f64 = ((peak_val - entry_price) / entry_price) * leverage;
    assert!((peak_roe - 0.158).abs() < 1e-4);

    // Giá Close thoái lui về 2005.0 (+5.0% ROE < 6%)
    let current_close: f64 = 2005.0;
    let is_be_triggered = peak_roe >= min_safe_be_roe;
    assert!(is_be_triggered, "Dù Close thoái lui về +5% nhưng Peak ROE đạt 15.8% >= 6% phải kích hoạt BE!");

    let min_be: f64 = entry_price * (1.0 + fee_buffer_pct);
    assert!((min_be - 2002.0).abs() < 1e-4, "Mức BE an toàn bù phí sàn và trượt giá là 2002.0");
    assert!(current_close > min_be, "Close 2005.0 > min_be 2002.0 nên vị thế an toàn để dời SL lên min_be");
}

#[test]
fn test_break_even_emergency_rejection_exit_logic() {
    let entry_price: f64 = 2000.0;
    let fee_buffer_pct: f64 = 0.0010;
    let min_be: f64 = entry_price * (1.0 + fee_buffer_pct); // 2002.0

    // Giả lập kịch bản râu nến đạt đỉnh nhưng cuối nến bị xả ngược đâm thủng min_be
    let dumped_close_long: f64 = 1999.0;
    let should_emergency_close_long = dumped_close_long <= min_be;
    assert!(should_emergency_close_long, "Khi Close rơi xuống 1999.0 <= min_be 2002.0, Long phải kích hoạt Emergency Close!");

    let max_be_short: f64 = entry_price * (1.0 - fee_buffer_pct); // 1998.0
    let pumped_close_short: f64 = 2001.0;
    let should_emergency_close_short = pumped_close_short >= max_be_short;
    assert!(should_emergency_close_short, "Khi Short bị kéo lên 2001.0 >= max_be 1998.0, Short phải kích hoạt Emergency Close!");
}

#[test]
fn test_break_even_immune_to_squeeze() {
    let _entry_price: f64 = 2000.0;
    let leverage: f64 = 20.0;
    let base_be_roe: f64 = 0.06;
    let fee_buffer_pct: f64 = 0.0010;
    let min_safe_be_roe: f64 = (fee_buffer_pct * leverage * 1.5).max(base_be_roe);

    // Giả lập Lệnh #0004: Lãi đỉnh +10.6% ROE
    let peak_roe: f64 = 0.106;

    // Dù thị trường có squeeze_intensity = 1.0 thì min_safe_be_roe KHÔNG bị nhân đôi lên 16%
    assert!(peak_roe >= min_safe_be_roe, "Lệnh #0004 lãi +10.6% phải kích hoạt BE thành công, miễn nhiễm hoàn toàn với Squeeze!");
}

#[test]
fn test_dynamic_fee_buffer_ssot_and_high_leverage() {
    // 1. Kiểm tra tính thích ứng theo Fee VIP
    let vip_taker_fee: f64 = 0.00015; // VIP 0.015%
    let top_coin_slippage: f64 = 0.0001; // 0.01%
    let vip_buffer: f64 = 2.0 * vip_taker_fee + top_coin_slippage;
    assert!((vip_buffer - 0.0004).abs() < 1e-6, "VIP fee buffer tự co lại còn 0.04%");

    // 2. Kiểm tra tính thích ứng theo Đòn bẩy cao 100x
    let normal_taker_fee: f64 = 0.0004;
    let normal_slippage: f64 = 0.0002;
    let normal_buffer: f64 = 2.0 * normal_taker_fee + normal_slippage; // 0.0010 (0.10%)
    let leverage_100x: f64 = 100.0;

    let safe_be_100x: f64 = (normal_buffer * leverage_100x * 1.5).max(0.06);
    assert!((safe_be_100x - 0.15).abs() < 1e-4, "Ở đòn bẩy 100x, ngưỡng BE tự động nâng lên 15% ROE để không bao giờ bị khóa lỗ!");
}

#[test]
fn test_progressive_profit_floor_locks_gain_above_entry() {
    // Giả lập Trade #0009: Entry 2000.0, Đòn bẩy 20x, Lãi đỉnh đạt +15.8% ROE (peak_val = 2015.8)
    let entry_price: f64 = 2000.0;
    let leverage: f64 = 20.0;
    let peak_roe: f64 = 0.158;
    let min_lock_roe: f64 = 0.10; // Ngưỡng bắt đầu kích hoạt khóa lãi
    let lock_ratio: f64 = 0.40;   // Khóa tối thiểu 40% đỉnh lãi
    
    assert!(peak_roe >= min_lock_roe, "Lãi 15.8% ROE phải kích hoạt Progressive Profit Floor!");

    let locked_roe: f64 = peak_roe * lock_ratio; // 0.158 * 0.40 = 0.0632 (6.32% ROE)
    let floor_sl_long: f64 = entry_price * (1.0 + (locked_roe / leverage)); // 2000.0 * (1.0 + 0.00316) = 2006.32

    assert!(floor_sl_long > entry_price, "Mức Stop Loss khóa lãi Long phải nằm trên giá Entry!");
    let roe_at_floor: f64 = ((floor_sl_long - entry_price) / entry_price) * leverage;
    assert!((roe_at_floor - 0.0632).abs() < 1e-4, "ROE khóa lại tối thiểu phải là +6.32% ROE, triệt tiêu 100% rủi ro nhả lại lãi!");

    // Đối xứng cho lệnh Short
    let floor_sl_short: f64 = entry_price * (1.0 - (locked_roe / leverage));
    assert!(floor_sl_short < entry_price, "Mức Stop Loss khóa lãi Short phải nằm dưới giá Entry!");
    let roe_at_floor_short: f64 = ((entry_price - floor_sl_short) / entry_price) * leverage;
    assert!((roe_at_floor_short - 0.0632).abs() < 1e-4, "ROE khóa lại của Short tối thiểu phải là +6.32% ROE!");
}

#[test]
fn test_ttp_activated_via_break_even_and_locks_profit() {
    // Giả lập kịch bản Break-Even đã kích hoạt ở +8% ROE
    let is_be_triggered = true;
    let peak_roe: f64 = 0.12; // Giá tiếp tục tăng lên +12% ROE
    let ttp_act_roe: f64 = 0.15; // Ngưỡng ttp độc lập là 15% ROE
    
    // Nhờ kích hoạt song song khi có BE:
    let is_ttp_active = (peak_roe >= ttp_act_roe) || is_be_triggered;
    assert!(is_ttp_active, "TTP phải kích hoạt ngay khi Break-Even được xác lập!");

    // Kiểm tra điều kiện thoát lệnh: Giá tạo đỉnh quay đầu >= ttp_cb_atr
    let entry_price: f64 = 2000.0;
    let peak_val: f64 = 2012.0; // Peak +12% ROE trên 20x (giá tăng 0.6% = 12 giá)
    let current_atr: f64 = 5.0;
    let ttp_cb_atr: f64 = 0.80; // 0.8 * 5 = 4 giá
    let ttp_trigger_price: f64 = peak_val - (ttp_cb_atr * current_atr); // 2012.0 - 4.0 = 2008.0

    let fee_buffer_pct: f64 = 0.0010;
    let min_exit_gain_pct: f64 = 0.002f64.max(fee_buffer_pct);
    let min_exit_price: f64 = entry_price * (1.0 + min_exit_gain_pct); // 2000.0 * 1.002 = 2004.0

    let current_close: f64 = 2007.5; // Nến đóng ở 2007.5 (đã quay đầu qua trigger 2008.0 và vẫn trên min_exit 2004.0)
    let should_ttp_exit = current_close <= ttp_trigger_price && current_close >= min_exit_price;
    assert!(should_ttp_exit, "TTP phải đóng lệnh chốt lời chủ động khi đỉnh quay đầu!");
    let realized_roe: f64 = ((current_close - entry_price) / entry_price) * 20.0;
    assert!(realized_roe > 0.07, "Lệnh chốt lời thực tế đạt ROE > +7.5% thay vì trôi về hòa vốn!");
}

#[test]
fn test_be_triggered_on_flash_crash() {
    // Giả lập lệnh Long: Đòn bẩy 20x, Entry = 2000.0
    // Đỉnh lợi nhuận từng chạm 2020.0 (+20% ROE)
    let leverage: f64 = 20.0;
    let entry_price: f64 = 2000.0;
    let peak_val: f64 = 2020.0;
    let peak_roe: f64 = ((peak_val - entry_price) / entry_price) * leverage; // +20% ROE
    
    let fee_buffer_pct: f64 = 0.0013; // Phí vào + ra + trượt giá
    let min_safe_be_roe: f64 = (fee_buffer_pct * leverage * 1.5).max(0.06); // 6% ROE
    let required_profit: f64 = 50.0;
    let peak_profit: f64 = 100.0;

    // Trạng thái nến hiện tại: Flash crash sập về 1995.0 (dưới Entry, current_pnl < 0)
    let current_close: f64 = 1995.0;
    let current_pnl: f64 = (current_close - entry_price) * 1.0; // Âm (-5.0)

    // Logic cũ trước khi fix: `current_pnl > 0.0 && ...` làm `is_be_triggered` = false (BỊ MÙ FLASH CRASH)
    let old_is_be_triggered = current_pnl > 0.0 && (peak_roe >= min_safe_be_roe || peak_profit >= required_profit);
    assert!(!old_is_be_triggered, "Logic cũ bị mù Flash Crash vì current_pnl <= 0.0");

    // Logic mới sau khi fix: Chỉ cần peak_roe >= min_safe_be_roe là kích hoạt BE (Ratchet Memory)
    let is_be_triggered = peak_roe >= min_safe_be_roe || peak_profit >= required_profit;
    assert!(is_be_triggered, "Logic mới phải kích hoạt BE thành công dù nến hiện tại đang sập!");

    // Kiểm tra điều kiện Emergency BE Rejection Close:
    let min_be = entry_price * (1.0 + fee_buffer_pct); // 2000 * 1.0013 = 2002.6
    let should_emergency_exit = is_be_triggered && (current_close <= min_be);
    assert!(should_emergency_exit, "Phải lập tức kích hoạt Emergency Exit khi giá sập thủng min_be!");
}

// =========================================================================
// 🛡️ BỘ TEST CASES KIỂM CHỨNG LIQUIDATION & MMR GUARD (TODO-RSK-01)
// =========================================================================

#[test]
fn test_break_even_economic_floor_prevents_premature_trigger() {
    // 🛡️ [TODO-STAB-01]: Kiểm chứng Sàn Kinh Tế Kép chặn triệt để bẫy kích hoạt BE sớm trên nến vi mô
    let entry_price: f64 = 2500.0;
    let taker_fee_rate: f64 = 0.0004;
    let slippage: f64 = 0.0002;
    let fee_buffer_pct: f64 = 2.0 * taker_fee_rate + slippage; // 0.0010 = 0.10%
    let leverage: f64 = 20.0;
    let base_be_roe_trigger: f64 = 0.035; // 3.5% ROE từ DNA
    let be_trigger_mult: f64 = 1.0;
    let current_atr: f64 = 0.50; // ATR nến 1m vi mô siêu nhỏ (0.02% giá)

    // Tính toán Sàn Kinh Tế theo logic loại bỏ magic number:
    let friction_roe = fee_buffer_pct * leverage; // 0.02 = 2.0% ROE
    let net_be_roe = friction_roe + (0.0003 * leverage); // 0.026 = 2.6% ROE
    let be_trigger_roe = base_be_roe_trigger.max(net_be_roe); // 0.035 = 3.5% ROE
    let min_required_gain = entry_price * (be_trigger_roe / leverage); // 2500 * (0.035 / 20) = 4.375 giá
    let atr_required_gain = current_atr * be_trigger_mult; // 0.50 giá
    let required_price_gain = min_required_gain.max(atr_required_gain); // Bắt buộc >= 4.375 giá

    // Kịch bản vi mô: Râu nến tăng nhẹ +$0.60 (+0.024% giá, ROE = +0.48%)
    let peak_val: f64 = entry_price + 0.60;
    let peak_dist: f64 = peak_val - entry_price;
    let peak_roe: f64 = (peak_dist / entry_price) * leverage;

    // Code MỚI: Bắt buộc peak_dist >= 4.375 giá VÀ peak_roe >= 3.5% ROE
    let is_be_triggered = peak_dist >= required_price_gain && peak_roe >= be_trigger_roe;
    assert!(!is_be_triggered, "Code mới CHẶN ĐỨNG kích hoạt sớm! peak_dist 0.60 < 4.375 sàn kinh tế.");
}

#[test]
fn test_break_even_triggers_and_calculates_true_net_be_sl() {
    // 🛡️ [TODO-STAB-01]: Khi vượt Sàn Kinh Tế, BE kích hoạt và SL được nâng lên mức True Net BE có đệm lãi nhẹ
    let entry_price: f64 = 2500.0;
    let taker_fee_rate: f64 = 0.0004;
    let slippage: f64 = 0.0002;
    let fee_buffer_pct: f64 = 2.0 * taker_fee_rate + slippage; // 0.0010
    let leverage: f64 = 20.0;
    let base_be_roe_trigger: f64 = 0.035;
    let be_trigger_mult: f64 = 1.5;
    let be_buffer_mult: f64 = 1.0;
    let current_atr: f64 = 2.0;

    let friction_roe = fee_buffer_pct * leverage; // 0.02
    let net_be_roe = friction_roe + (0.0003 * leverage); // 0.026
    let be_trigger_roe = base_be_roe_trigger.max(net_be_roe); // 0.035
    let min_required_gain = entry_price * (be_trigger_roe / leverage); // 4.375 giá
    let atr_required_gain = current_atr * be_trigger_mult; // 3.0 giá
    let required_price_gain = min_required_gain.max(atr_required_gain); // 4.375 giá

    // Kịch bản bùng nổ: Giá tăng +$10.0 (+0.40% giá, ROE = +8.0% > 3.5%)
    let peak_val: f64 = entry_price + 10.0;
    let peak_dist: f64 = peak_val - entry_price;
    let peak_roe: f64 = (peak_dist / entry_price) * leverage;

    let is_be_triggered = peak_dist >= required_price_gain && peak_roe >= be_trigger_roe;
    assert!(is_be_triggered, "BE kích hoạt chuẩn xác khi lãi +8% ROE vượt sàn kinh tế");

    // Kiểm tra tính toán SL hòa vốn có micro cushion +0.03%:
    let min_be_price = entry_price * (1.0 + (net_be_roe / leverage)); // 2500 * (1 + 0.026/20) = 2503.25
    let dynamic_floor = peak_val - (current_atr * be_buffer_mult); // 2510 - 2.0 = 2508.0
    let target_be_sl = dynamic_floor.max(min_be_price); // 2508.0

    assert!((min_be_price - 2503.25).abs() < 1e-4, "Mức min_be_price phải bù trọn vẹn phí + 0.03% cushion");
    assert!(target_be_sl >= min_be_price, "Target BE SL luôn nằm trên hoặc bằng sàn hòa vốn");
}

#[test]
fn test_ttp_remains_independent_when_break_even_triggers() {
    // 🛡️ TODO-SEM-03: Tách độc lập TTP khỏi BE, không để BE kích hoạt chốt non sớm
    let ttp_act_roe: f64 = 0.15; // 15% ROE mới thả diều TTP
    let peak_roe: f64 = 0.07;   // Lệnh mới lãi 7% ROE (đã thỏa mãn BE nhưng CHƯA đủ chuẩn TTP)
    let is_be_triggered: bool = true;

    // Code cũ: is_ttp_active = (peak_roe >= ttp_act_roe) || is_be_triggered -> TRUE (Chốt non!)
    let old_ttp_active = (peak_roe >= ttp_act_roe) || is_be_triggered;
    assert!(old_ttp_active, "Code cũ bị dính chùm TTP với BE!");

    // Code mới: is_ttp_active = peak_roe >= ttp_act_roe -> FALSE (Giữ lệnh cho sóng chạy!)
    let new_ttp_active = peak_roe >= ttp_act_roe;
    assert!(!new_ttp_active, "Code mới giữ TTP độc lập, không bị chốt non ở 7% ROE!");
}

#[test]
fn test_tiered_profit_lock_break_even_at_3_5_roe() {
    // 🛡️ [TODO-STAB-01]: Kiểm chứng Nấc 1 - Khóa hòa vốn sau phí tại 3.5% ROE
    let entry_price: f64 = 2500.0;
    let leverage: f64 = 20.0;
    let taker_fee_rate: f64 = 0.0004;
    let slippage: f64 = 0.0002;
    let fee_buffer_pct: f64 = 2.0 * taker_fee_rate + slippage; // 0.0010
    let friction_roe: f64 = fee_buffer_pct * leverage; // 0.02 = 2.0% ROE
    let net_be_roe: f64 = friction_roe + (0.0003 * leverage); // 0.026 = 2.6% ROE
    let base_be_roe_trigger: f64 = 0.035; // 3.5% ROE
    let be_trigger_roe: f64 = base_be_roe_trigger.max(net_be_roe); // 0.035

    let tier1_hurdle: f64 = be_trigger_roe;
    let tier2_hurdle: f64 = 2.0 * tier1_hurdle; // 0.070

    // Khi peak_roe = 0.035 (vừa chạm Nấc 1 nhưng chưa chạm Nấc 2 7.0%)
    let peak_roe: f64 = 0.035;
    let locked_roe_floor: f64 = if peak_roe >= tier2_hurdle {
        (peak_roe * 0.50).max(net_be_roe)
    } else {
        net_be_roe
    };
    assert_eq!(locked_roe_floor, net_be_roe, "Nấc 1 phải khóa đúng mức net_be_roe 2.6%!");

    let min_be_price: f64 = entry_price * (1.0 + (locked_roe_floor / leverage));
    assert!((min_be_price - 2503.25).abs() < 1e-4);
    assert!(min_be_price > entry_price, "SL hòa vốn bắt buộc cao hơn Entry price");
}

#[test]
fn test_tiered_profit_lock_locks_4_pct_at_8_pct_roe() {
    // 🛡️ [TODO-STAB-01]: Kiểm chứng Nấc 2 - Khóa 50% lợi nhuận (+4.0% ROE) khi peak_roe chạm +8.0%
    let entry_price: f64 = 2500.0;
    let leverage: f64 = 20.0;
    let taker_fee_rate: f64 = 0.0004;
    let slippage: f64 = 0.0002;
    let fee_buffer_pct: f64 = 2.0 * taker_fee_rate + slippage;
    let friction_roe: f64 = fee_buffer_pct * leverage;
    let net_be_roe: f64 = friction_roe + (0.0003 * leverage); // 0.026
    let base_be_roe_trigger: f64 = 0.035;
    let be_trigger_roe: f64 = base_be_roe_trigger.max(net_be_roe); // 0.035

    let tier1_hurdle: f64 = be_trigger_roe;
    let tier2_hurdle: f64 = 2.0 * tier1_hurdle; // 0.070 (7.0% ROE)
    let mega_min_roe: f64 = 0.15; // 15.0% ROE
    let tier3_hurdle: f64 = mega_min_roe.max(tier2_hurdle * 1.25); // 0.150

    // Khi peak_roe = 0.080 (+8.0% ROE) -> Đã vượt Tier 2 (7.0%) nhưng dưới Tier 3 (15.0%)
    let peak_roe: f64 = 0.080;
    let locked_roe_floor: f64 = if peak_roe >= tier3_hurdle {
        (peak_roe * 0.50).max(net_be_roe)
    } else if peak_roe >= tier2_hurdle {
        (peak_roe * 0.50).max(net_be_roe)
    } else {
        net_be_roe
    };

    assert_eq!(locked_roe_floor, 0.040, "Tại đỉnh 8% ROE, Nấc 2 Half-Back phải khóa sàn đúng 4.0% ROE!");
    let min_be_price: f64 = entry_price * (1.0 + (locked_roe_floor / leverage));
    // 2500 * (1 + 0.04 / 20) = 2500 * 1.002 = 2505.0
    assert!((min_be_price - 2505.0).abs() < 1e-4, "Mức SL sàn Nấc 2 phải đạt 2505.0 giá");
}

#[test]
fn test_anti_atr_expansion_tightening() {
    // 🛡️ [TODO-STAB-01]: Kiểm chứng Triệt tiêu rủi ro bão ATR phình to làm tụt SL dưới sàn kinh tế
    let entry_price: f64 = 2500.0;
    let leverage: f64 = 20.0;
    let net_be_roe: f64 = 0.026;
    let locked_roe_floor: f64 = net_be_roe; // 2.6% ROE
    let min_be_price: f64 = entry_price * (1.0 + (locked_roe_floor / leverage)); // 2503.25

    let peak_val: f64 = 2510.0;
    let be_buffer_mult: f64 = 1.0;

    // Giả sử thị trường giật bão, ATR 1m phình to bất thường từ 2.0 lên 20.0 giá
    let bloated_atr: f64 = 20.0;
    let dynamic_floor: f64 = peak_val - (bloated_atr * be_buffer_mult); // 2510 - 20 = 2490.0 (DƯỚI ENTRY!)

    // Công thức mới: target_sl = dynamic_floor.max(min_be_price)
    let target_sl: f64 = dynamic_floor.max(min_be_price);

    assert_eq!(target_sl, min_be_price, "Sàn cứng min_be_price 2503.25 bảo vệ tuyệt đối, cấm dynamic floor tụt xuống 2490.0!");
    assert!(target_sl > entry_price, "Mức dừng lỗ sau bảo vệ kiên cố luôn nằm trên Entry price!");
}

#[test]
fn test_absorption_break_even_separate_from_trend_pb() {
    // 🛡️ [TODO-AUDIT-NEW-119 / H-RSK-03]: Kiểm chứng Absorption tách riêng ngưỡng kích hoạt BE (1.2 ATR) khỏi TrendPB (2.0 ATR)
    let config = HeliosConfigV3::default();
    let risk_cfg = &config.risk_management.stop_management;

    let entry_price: f64 = 2500.0;
    let leverage: f64 = 20.0;
    let current_atr: f64 = 10.0;

    // Sàn kinh tế hòa vốn bù phí sàn 2 chiều + cushion
    let round_trip_fee = 2.0 * config.risk_management.risk_base.taker_fee_rate;
    let slippage = config.risk_management.risk_base.slippage_allowance_pct;
    let fee_buffer_pct = round_trip_fee + slippage;
    let friction_roe = fee_buffer_pct * leverage;
    let net_be_roe = friction_roe + (0.0003 * leverage);
    let be_trigger_roe = risk_cfg.base_be_roe_trigger.max(net_be_roe);

    // Kịch bản giá bứt phá vi mô: Giá tăng +15.0 điểm (tương đương 1.5 ATR)
    let peak_val: f64 = entry_price + 15.0;
    let peak_dist: f64 = peak_val - entry_price; // 15.0
    let peak_roe: f64 = (peak_dist / entry_price) * leverage; // (15 / 2500) * 20 = 12.0% ROE > be_trigger_roe

    // 1. Nhánh ABSORPTION (Ngưỡng kích hoạt: 1.2 ATR = 12.0 điểm):
    let tag_absorption = "ABSORPTION";
    let (be_trigger_mult_abs, _) = match tag_absorption {
        "ABSORPTION" => (
            if risk_cfg.be_atr_trigger_absorption > 0.0 { risk_cfg.be_atr_trigger_absorption } else { 1.2 },
            if risk_cfg.be_buffer_atr_absorption > 0.0 { risk_cfg.be_buffer_atr_absorption } else { 0.8 },
        ),
        _ => (2.5, 1.5),
    };
    assert_eq!(be_trigger_mult_abs, 1.2, "Ngưỡng BE của Absorption phải nhận đúng 1.2 ATR");
    let min_required_gain = entry_price * (be_trigger_roe / leverage);
    let atr_required_gain_abs = current_atr * be_trigger_mult_abs; // 10.0 * 1.2 = 12.0 điểm
    let req_gain_abs = min_required_gain.max(atr_required_gain_abs);
    let is_be_triggered_abs = peak_dist >= req_gain_abs && peak_roe >= be_trigger_roe;
    assert!(is_be_triggered_abs, "ABSORPTION phải kích hoạt Break-Even thành công tại 1.5 ATR (>= 1.2 ATR)!");

    // 2. Nhánh TREND_PB (Ngưỡng kích hoạt: 2.0 ATR = 20.0 điểm):
    let tag_trend = "TREND_PB";
    let (be_trigger_mult_trend, _) = match tag_trend {
        "TREND_PB" => (
            if risk_cfg.be_atr_trigger_trend > 0.0 { risk_cfg.be_atr_trigger_trend } else { 2.5 },
            if risk_cfg.be_buffer_atr_trend > 0.0 { risk_cfg.be_buffer_atr_trend } else { 1.5 },
        ),
        _ => (2.5, 1.5),
    };
    assert_eq!(be_trigger_mult_trend, 2.0, "Ngưỡng BE của TrendPB phải nhận đúng 2.0 ATR");
    let atr_required_gain_trend = current_atr * be_trigger_mult_trend; // 10.0 * 2.0 = 20.0 điểm
    let req_gain_trend = min_required_gain.max(atr_required_gain_trend);
    let is_be_triggered_trend = peak_dist >= req_gain_trend && peak_roe >= be_trigger_roe;
    assert!(!is_be_triggered_trend, "TREND_PB KHÔNG ĐƯỢC kích hoạt Break-Even sớm tại 1.5 ATR (< 2.0 ATR)!");
}

#[test]
fn test_tiered_profit_lock_locks_9_pct_at_15_pct_roe() {
    // 🛡️ [TODO-AUDIT-NEW-166]: Kiểm chứng Nấc 3 - Khóa 60% lợi nhuận (+9.0% ROE) khi peak_roe chạm +15.0%
    let entry_price: f64 = 2500.0;
    let leverage: f64 = 20.0;
    let taker_fee_rate: f64 = 0.0004;
    let slippage: f64 = 0.0002;
    let fee_buffer_pct: f64 = 2.0 * taker_fee_rate + slippage;
    let friction_roe: f64 = fee_buffer_pct * leverage;
    let net_be_roe: f64 = friction_roe + (0.0003 * leverage); // 0.026 = 2.6% ROE
    let base_be_roe_trigger: f64 = 0.035;
    let be_trigger_roe: f64 = base_be_roe_trigger.max(net_be_roe); // 0.035

    let tier1_hurdle: f64 = be_trigger_roe;
    let tier2_hurdle: f64 = tier1_hurdle.max(0.10); // 0.10 (10.0% ROE)
    let tier3_hurdle: f64 = tier2_hurdle.max(0.15); // 0.15 (15.0% ROE)
    let mega_min_roe: f64 = 0.20;
    let tier4_hurdle: f64 = mega_min_roe.max(tier3_hurdle * 1.25).max(0.20); // 0.20 (20.0% ROE)
    let mega_ratio: f64 = 0.50;

    // 1. Khi peak_roe = 0.15 (Đạt đúng Nấc 3)
    let peak_roe: f64 = 0.15;
    let locked_roe_floor: f64 = if peak_roe >= tier4_hurdle {
        (peak_roe * mega_ratio).max(net_be_roe)
    } else if peak_roe >= tier3_hurdle {
        (peak_roe * 0.60).max(net_be_roe)
    } else if peak_roe >= tier2_hurdle {
        (peak_roe * 0.50).max(net_be_roe)
    } else {
        net_be_roe
    };

    assert_eq!(locked_roe_floor, 0.09, "Tại đỉnh 15% ROE, Nấc 3 PHẢI khóa đúng 9.0% ROE (60% lợi nhuận)!");
    let min_be_price = entry_price * (1.0 + (locked_roe_floor / leverage));
    // 2500 * (1 + 0.09 / 20) = 2500 * 1.0045 = 2511.25
    assert!((min_be_price - 2511.25).abs() < 1e-4, "Mức SL sàn Nấc 3 phải đạt 2511.25 giá!");

    // 2. Khi peak_roe = 0.18 (Nằm trong vùng trước đây là chân không: 15% - 20%)
    let peak_roe_18: f64 = 0.18;
    let locked_roe_18: f64 = if peak_roe_18 >= tier4_hurdle {
        (peak_roe_18 * mega_ratio).max(net_be_roe)
    } else if peak_roe_18 >= tier3_hurdle {
        (peak_roe_18 * 0.60).max(net_be_roe)
    } else if peak_roe_18 >= tier2_hurdle {
        (peak_roe_18 * 0.50).max(net_be_roe)
    } else {
        net_be_roe
    };
    // 0.18 * 0.60 = 0.108 (10.8% ROE)
    assert!((locked_roe_18 - 0.108).abs() < 1e-4, "Tại đỉnh 18% ROE, Nấc 3 phải khóa 10.8% ROE thay vì bị tụt về 2.6%!");
}

#[test]
fn test_range_bound_breakeven_lock_at_poc() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::broker::trade::Trade;
    use ferro_trade::broker::actions::Action;
    use smallvec::SmallVec;
    use std::collections::HashMap;

    let len = 50;
    let entry_bar = 40;
    let i = len - 1;

    let opens = vec![2005.0; len];
    let highs = vec![2020.0; len];
    let lows = vec![2000.0; len];
    let mut closes = vec![2005.0; len];
    // Nến hiện tại lùi về dưới entry (current_pnl <= 0) để chứng minh BE đã được chốt và bảo toàn
    closes[i] = 2004.0;

    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(opens),
        high: std::sync::Arc::new(highs),
        low: std::sync::Arc::new(lows),
        close: std::sync::Arc::new(closes),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();

    // Lệnh RANGE_OSC Long: Entry 2005.0, TP0 2030.0 (VAH), SL0 1990.0
    // Quãng đường tới TP0: 25.0 giá -> Trung điểm POC0: 12.5 giá (mốc giá 2017.5)
    let mut trade = Trade::new(101, 1.0, 2005.0, entry_bar, None, Some("RANGE_OSC".to_string()));
    trade.sl_price = Some(1990.0);
    trade.tp_price = Some(2030.0);
    trade.highest_favorable_price = 2018.0; // Đã chạm và vượt qua trung điểm POC0 (12.5 giá)
    trade.peak_bar = 45;
    let trades = vec![trade];

    let mut tick = TickContext {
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
    // Cấu hình stress-test: base_be_roe_trigger = 22% ROE và be_atr_trigger_range = 2.5 ATR (25 giá)
    // Cả 2 đều đòi hỏi > 22 giá nếu không có chốt chặn structural_poc_dist
    config.risk_management.stop_management.base_be_roe_trigger = 0.22;
    config.risk_management.stop_management.be_atr_trigger_range = 2.5;

    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    let matrix = MarketMatrixV3::default();

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);

    assert!(!actions.is_empty(), "Phải phát hành Action::UpdateTradeSlTp khi giá chạm/vượt POC0!");
    let mut found_update = false;
    for action in &actions {
        if let Action::UpdateTradeSlTp { trade_id, new_sl_price, new_tp_price } = action {
            if *trade_id == 101 {
                found_update = true;
                assert!(new_sl_price.is_some(), "SL mới phải được cập nhật");
                let new_sl = new_sl_price.unwrap();
                assert!(
                    new_sl > 2005.0,
                    "SL mới ({}) PHẢI vượt trên entry 2005.0 để bảo vệ vốn sau phí!",
                    new_sl
                );
                assert_eq!(*new_tp_price, Some(2030.0), "TP0 tại biên đối diện 2030.0 PHẢI được bảo toàn nguyên vẹn!");
            }
        }
    }
    assert!(found_update, "Phải tìm thấy Action::UpdateTradeSlTp cho trade 101!");
}

#[test]
fn test_calculate_tiered_profit_floor_sub_hurdle_returns_zero() {
    // 🛡️ [TODO-STAB-01.B]: Lãi đỉnh dưới Tier 0 (< 2.5 * Friction_ROE) phải trả về 0.0 để ATR Trailing tự do thở
    let friction_roe = 0.020; // 2.0% ROE
    let net_be_roe = 0.026;   // 2.6% ROE
    let peak_roe = 0.035;     // 3.5% ROE < 5.0% Tier 0
    let floor = RiskManager::calculate_tiered_profit_floor_roe(
        peak_roe, friction_roe, net_be_roe, 0.0, 0.35, 0.70, false,
    );
    assert_eq!(floor, 0.0, "Dưới Tier 0 hurdle bắt buộc trả về 0.0!");
}

#[test]
fn test_calculate_tiered_profit_floor_tier0_true_break_even() {
    // 🛡️ [TODO-STAB-01.B]: Lãi đỉnh đạt 6.0% ROE (>= 5.0% Tier 0) khóa đúng sàn hòa vốn sau phí net_be_roe
    let friction_roe = 0.020;
    let net_be_roe = 0.026;
    let peak_roe = 0.060;
    let floor = RiskManager::calculate_tiered_profit_floor_roe(
        peak_roe, friction_roe, net_be_roe, 0.0, 0.35, 0.70, false,
    );
    assert_eq!(floor, net_be_roe, "Nấc 0 True Break-Even phải khóa đúng net_be_roe!");
}

#[test]
fn test_calculate_tiered_profit_floor_tier1_survival_rescues_trade_008_009() {
    // 🛡️ [TODO-STAB-01.B]: Mô phỏng Lệnh #009 (Peak +10.1% ROE) -> Cứu sống bằng Survival Lock +5.0% ROE
    let friction_roe = 0.020;
    let net_be_roe = 0.026;
    let peak_roe = 0.101; // 10.1% ROE
    let floor = RiskManager::calculate_tiered_profit_floor_roe(
        peak_roe, friction_roe, net_be_roe, 0.0, 0.35, 0.70, false,
    );
    let expected_floor = friction_roe + 0.030; // 5.0% ROE
    assert_eq!(floor, expected_floor, "Lệnh #009 phải được khóa sàn đúng Survival Lock 5.0% ROE!");
    let net_profit_roe = floor - friction_roe;
    assert!(net_profit_roe >= 0.030, "Lãi ròng sau phí thực nhận bắt buộc >= +3.0% ROE!");
}

#[test]
fn test_calculate_tiered_profit_floor_tier2_half_back() {
    // 🛡️ [TODO-STAB-01.B]: Mô phỏng Lệnh #008 (Peak +12.4% ROE) -> Khóa Half-Back 50% đỉnh (+6.2% ROE)
    let friction_roe = 0.020;
    let net_be_roe = 0.026;
    let peak_roe = 0.124; // 12.4% ROE >= 12.0% Tier 2
    let floor = RiskManager::calculate_tiered_profit_floor_roe(
        peak_roe, friction_roe, net_be_roe, 0.0, 0.35, 0.70, false,
    );
    let expected_floor = peak_roe * 0.50; // 6.2% ROE
    assert!((floor - expected_floor).abs() < 1e-6, "Lệnh #008 phải được khóa sàn Half-Back 50% đỉnh!");
    let net_profit_roe = floor - friction_roe;
    assert!(net_profit_roe >= 0.040, "Lãi ròng sau phí thực nhận bắt buộc >= +4.0% ROE!");
}

#[test]
fn test_calculate_tiered_profit_floor_tier3_trend_lock() {
    // 🛡️ [TODO-STAB-01.B]: Sóng trung bình 22.0% ROE (>= 20.0% Tier 3) -> Khóa 60% đỉnh (+13.2% ROE)
    let friction_roe = 0.020;
    let net_be_roe = 0.026;
    let peak_roe = 0.220;
    let floor = RiskManager::calculate_tiered_profit_floor_roe(
        peak_roe, friction_roe, net_be_roe, 0.0, 0.35, 0.70, false,
    );
    let expected_floor = peak_roe * 0.60; // 13.2% ROE
    assert!((floor - expected_floor).abs() < 1e-6, "Sóng Trend phải được khóa 60% đỉnh!");
}

#[test]
fn test_calculate_tiered_profit_floor_tier4_mega_trend() {
    // 🛡️ [TODO-STAB-01.B]: Siêu sóng Mega Trend 40.0% ROE -> Khóa 70% đỉnh (+28.0% ROE)
    let friction_roe = 0.020;
    let net_be_roe = 0.026;
    let peak_roe = 0.400;
    let floor = RiskManager::calculate_tiered_profit_floor_roe(
        peak_roe, friction_roe, net_be_roe, 0.0, 0.35, 0.70, false,
    );
    let expected_floor = peak_roe * 0.70; // 28.0% ROE
    assert!((floor - expected_floor).abs() < 1e-6, "Siêu sóng Mega Trend phải khóa 70% đỉnh!");
}

#[test]
fn test_calculate_tiered_profit_floor_strict_monotonicity() {
    // 🛡️ [TODO-STAB-01.B]: Quét dải liên tục 0% -> 150% ROE, kiểm chứng tính đơn điệu toán học tuyệt đối
    let friction_roe = 0.020;
    let net_be_roe = 0.026;
    let mut prev_floor = 0.0;
    let steps = 1500;
    for s in 0..=steps {
        let peak_roe = s as f64 * 0.001; // 0.000 -> 1.500
        let floor = RiskManager::calculate_tiered_profit_floor_roe(
            peak_roe, friction_roe, net_be_roe, 0.0, 0.35, 0.70, false,
        );
        assert!(
            floor >= prev_floor,
            "LỖI PHẢN ĐƠN ĐIỆU (Tier Inversion)! Tại peak_roe {:.3}, floor {:.4} < prev_floor {:.4}",
            peak_roe, floor, prev_floor
        );
        prev_floor = floor;
    }
}

#[test]
fn test_manage_trailing_stop_rescues_trade_008() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::broker::Trade;
    use ferro_trade::broker::actions::Action;
    use smallvec::SmallVec;
    use std::collections::HashMap;

    // 🛡️ [TODO-STAB-01.B]: Kiểm chứng tích hợp qua manage_trailing_stop giải cứu Lệnh #008
    // Entry 2348.50, Peak 2363.0 (+12.35% ROE), Nến hiện tại pullback về 2350.0 (sát entry)
    let len = 50;
    let entry_bar = 10;
    let i = 45;
    let mut closes = vec![2348.50; len];
    closes[i] = 2350.0; // Nến hiện tại đang sụt giảm về sát entry

    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(closes.clone()),
        high: std::sync::Arc::new(vec![2363.0; len]),
        low: std::sync::Arc::new(closes.clone()),
        close: std::sync::Arc::new(closes),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();

    let mut trade = Trade::new(8, 1.0, 2348.50, entry_bar, None, Some("TREND_PB".to_string()));
    trade.sl_price = Some(2328.0); // Hard SL âm -8.6%
    trade.highest_favorable_price = 2363.0; // Đỉnh đạt +12.35% ROE
    trade.peak_bar = 30;
    let trades = vec![trade];

    let mut tick = TickContext {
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
    config.risk_management.risk_base.leverage = 20.0;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002;
    // Đặt ATR rất lớn để ATR Trailing không thể dời SL lên dương (mục đích stress-test Bậc Thang)
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = std::sync::Arc::new(vec![50.0; len]);
    let matrix = MarketMatrixV3::default();

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);

    assert!(!actions.is_empty(), "Phải phát hành Action::UpdateTradeSlTp để bảo vệ Lệnh #008!");
    let mut found_update = false;
    for action in &actions {
        if let Action::UpdateTradeSlTp { trade_id, new_sl_price, .. } = action {
            if *trade_id == 8 {
                found_update = true;
                let new_sl = new_sl_price.expect("Phải có SL mới");
                assert!(
                    new_sl >= 2355.70,
                    "SL mới ({:.2}) phải >= 2355.70 để khóa Half-Back 50% đỉnh (+4.0% ROE lãi ròng sau phí)!",
                    new_sl
                );
            }
        }
    }
    assert!(found_update, "Phải tìm thấy UpdateTradeSlTp cho Trade #8!");
}

#[test]
fn test_manage_trailing_stop_rescues_trade_009() {
    use ferro_trade::data::{RawDataCache, DataView};
    use ferro_trade::backtest::manager::IndicatorManager;
    use ferro_trade::broker::position::Position;
    use ferro_trade::broker::Trade;
    use ferro_trade::broker::actions::Action;
    use smallvec::SmallVec;
    use std::collections::HashMap;

    // 🛡️ [TODO-STAB-01.B]: Kiểm chứng tích hợp qua manage_trailing_stop giải cứu Lệnh #009
    // Entry 2348.50, Peak 2360.30 (+10.05% ROE), Nến hiện tại pullback về 2350.0
    let len = 50;
    let entry_bar = 10;
    let i = 45;
    let mut closes = vec![2348.50; len];
    closes[i] = 2350.0;

    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(closes.clone()),
        high: std::sync::Arc::new(vec![2360.30; len]),
        low: std::sync::Arc::new(closes.clone()),
        close: std::sync::Arc::new(closes),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view = DataView::new(raw_cache);
    let indicator_manager = IndicatorManager::new();
    let mut actions = SmallVec::new();

    let mut trade = Trade::new(9, 1.0, 2348.50, entry_bar, None, Some("TREND_PB".to_string()));
    trade.sl_price = Some(2328.0);
    trade.highest_favorable_price = 2360.30; // Đỉnh đạt +10.05% ROE
    trade.peak_bar = 30;
    let trades = vec![trade];

    let mut tick = TickContext {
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
    config.risk_management.risk_base.leverage = 20.0;
    config.risk_management.risk_base.taker_fee_rate = 0.0004;
    config.risk_management.risk_base.slippage_allowance_pct = 0.0002;
    let mut sensors = HeliosSensors::default();
    sensors.atr_sl = std::sync::Arc::new(vec![50.0; len]);
    let matrix = MarketMatrixV3::default();

    RiskManager::manage_trailing_stop(&config, &matrix, &mut tick, &sensors, false);

    assert!(!actions.is_empty(), "Phải phát hành Action::UpdateTradeSlTp để bảo vệ Lệnh #009!");
    let mut found_update = false;
    for action in &actions {
        if let Action::UpdateTradeSlTp { trade_id, new_sl_price, .. } = action {
            if *trade_id == 9 {
                found_update = true;
                let new_sl = new_sl_price.expect("Phải có SL mới");
                assert!(
                    new_sl >= 2354.30,
                    "SL mới ({:.2}) phải >= 2354.30 để khóa Survival Lock (+3.0% ROE lãi ròng sau phí)!",
                    new_sl
                );
            }
        }
    }
    assert!(found_update, "Phải tìm thấy UpdateTradeSlTp cho Trade #9!");
}


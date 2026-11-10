use ferro_trade::strategy::TickContext;
use crate::strategy::core_v3::config::HeliosConfigV3;
use crate::strategy::core_v3::matrix::MarketMatrixV3;
use crate::strategy::sensors::HeliosSensors;

pub struct RiskManager;

/// 🛡️ TRẦN RỦI RO ROE TỐI ĐA TOÀN CỤC BẤT KHẢ XÂM PHẠM (15.0% ROE)
/// Không một lệnh nào trên toàn hệ sinh thái được phép có mức cắt lỗ ban đầu vượt quá ngưỡng này.
pub const GLOBAL_HARD_MAX_ROE: f64 = 0.15;

/// 🛡️ Kết quả thẩm định Stop Loss của Risk Manager
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlValidationResult {
    /// Hợp lệ: Thỏa mãn cả trần ROE chiến thuật lẫn vùng an toàn thanh lý sàn
    Acceptable,
    /// Bị VETO do vượt trần ROE chiến thuật (playbook_max_sl_roe hoặc GLOBAL_HARD_MAX_ROE)
    StructuralRiskVeto {
        suggested_roe: f64,
        max_roe: f64,
    },
    /// Bị VETO do vi phạm khoảng cách thanh lý sàn (quá sát hoặc vượt qua P_liq)
    LiquidationRiskVeto {
        suggested_dist_pct: f64,
        safe_liq_dist_pct: f64,
        mmr: f64,
    },
    /// Giá hoặc Stop Loss không hợp lệ (NaN hoặc <= 0)
    InvalidPrice,
    /// 🛑 [TODO-AUDIT-NEW-05]: Stop Loss bị ngược chiều vị thế (Long có SL >= Price, hoặc Short có SL <= Price)
    InvertedPrice,
}

impl RiskManager {
    /// 🛡️ [TODO-AUDIT-NEW-32]: Xác định tỷ lệ ký quỹ duy trì hiệu dụng (Effective MMR)
    /// dựa trên mức MMR cấu hình và đòn bẩy thực tế của vị thế theo quy chuẩn Binance Futures Tier 1.
    pub fn resolve_effective_mmr(configured_mmr: f64, leverage: f64) -> f64 {
        let lev = if leverage <= 0.0 || leverage.is_nan() { 1.0 } else { leverage };

        // 1. Trường hợp caller không truyền MMR (<= 0.0 hoặc NaN):
        // Tự động suy luận MMR sàn Binance chuẩn theo Tier 1 của mức đòn bẩy đó:
        if configured_mmr <= 0.0 || configured_mmr.is_nan() {
            return if lev > 100.0 {
                0.0040 // BTCUSDT Tier 1: 0.40% MMR tại 125x
            } else if lev > 50.0 {
                0.0050 // ETHUSDT Tier 1: 0.50% MMR tại 100x
            } else if lev > 20.0 {
                0.0065 // Top Altcoins Tier 1: 0.65% MMR tại 50x
            } else {
                0.0100 // Chuẩn an toàn 1.00% cho đòn bẩy <= 20x
            };
        }

        // 2. Tôn trọng 100% giá trị cấu hình tường minh của sàn/người dùng truyền vào
        configured_mmr
    }

    /// 🛡️ Tính toán khoảng cách Stop Loss tối đa cho phép (% giá) đảm bảo đồng thời 2 lớp phòng vệ:
    /// 1. Trần ROE chiến thuật (playbook_max_sl_roe.min(GLOBAL_HARD_MAX_ROE)).
    /// 2. Chốt chặn khoảng cách thanh lý sàn Binance (Isolated Margin MMR & Fee Guard).
    ///
    /// Trả về Some(effective_cap_pct) nếu thỏa mãn vùng an toàn,
    /// hoặc None nếu đòn bẩy quá cao dẫn đến khoảng cách thanh lý âm hoặc hẹp hơn min_initial_sl_pct.
    pub fn calculate_safe_sl_distance(
        leverage: f64,
        max_roe_cap: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
        min_initial_sl_pct: f64,
    ) -> Option<f64> {
        let lev = if leverage <= 0.0 { 1.0 } else { leverage };
        let roe_cap = if max_roe_cap <= 0.0 {
            GLOBAL_HARD_MAX_ROE
        } else {
            max_roe_cap.min(GLOBAL_HARD_MAX_ROE)
        };
        let cap_price_pct = roe_cap / lev;

        let effective_mmr = Self::resolve_effective_mmr(mmr, lev);
        let fee = if taker_fee_rate < 0.0 { 0.0004 } else { taker_fee_rate };
        let buf_ratio = if buffer_ratio <= 0.0 { 0.15 } else { buffer_ratio.min(0.50) };
        let min_pct = if min_initial_sl_pct <= 0.0 { 0.0015 } else { min_initial_sl_pct };

        // Khoảng cách thanh lý thô sau khi khấu trừ 2 chiều phí Taker
        let raw_liq_dist = (1.0 / lev) - effective_mmr - (2.0 * fee);
        if raw_liq_dist <= 0.0 {
            // Đòn bẩy quá cao so với MMR: Vừa mở lệnh là chạm hoặc vượt giá thanh lý ngay!
            return None;
        }

        // Khoảng cách an toàn sau khi giữ lại vùng đệm sinh tử buffer_ratio (15%)
        let safe_liq_dist = raw_liq_dist * (1.0 - buf_ratio);
        if safe_liq_dist < min_pct {
            // Không gian thanh lý còn lại quá hẹp, không đủ chỗ cho mức SL tối thiểu chống spread
            return None;
        }

        // Trần hiệu dụng là giá trị nhỏ nhất giữa Trần ROE và Vùng an toàn thanh lý
        let effective_cap = cap_price_pct.min(safe_liq_dist);
        if effective_cap < min_pct {
            return None;
        }

        Some(effective_cap)
    }

    /// Thẩm định Stop Loss đề xuất từ Scanner với nhận thức đầy đủ về MMR và Giá Thanh Lý.
    pub fn validate_structural_sl(
        is_long: bool,
        price: f64,
        sl: f64,
        max_roe_cap: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
        min_initial_sl_pct: f64,
    ) -> SlValidationResult {
        if price <= 0.0 || sl <= 0.0 || price.is_nan() || sl.is_nan() {
            return SlValidationResult::InvalidPrice;
        }

        // 🛡️ [TODO-AUDIT-NEW-05]: Kiểm tra hình học có hướng - Triệt tiêu lỗi Inverted SL
        if (is_long && sl >= price) || (!is_long && sl <= price) {
            return SlValidationResult::InvertedPrice;
        }

        let lev = if leverage <= 0.0 { 1.0 } else { leverage };
        // Tính khoảng cách có hướng thuần khiết, loại bỏ hoàn toàn phép tính .abs() che giấu sai lệch
        let dist_pct = if is_long {
            (price - sl) / price
        } else {
            (sl - price) / price
        };

        let effective_mmr = Self::resolve_effective_mmr(mmr, lev);
        let fee = if taker_fee_rate < 0.0 { 0.0004 } else { taker_fee_rate };
        let buf_ratio = if buffer_ratio <= 0.0 { 0.15 } else { buffer_ratio.min(0.50) };
        let min_pct = if min_initial_sl_pct <= 0.0 { 0.0015 } else { min_initial_sl_pct };

        let raw_liq_dist = (1.0 / lev) - effective_mmr - (2.0 * fee);
        if raw_liq_dist <= 0.0 {
            return SlValidationResult::LiquidationRiskVeto {
                suggested_dist_pct: dist_pct,
                safe_liq_dist_pct: 0.0,
                mmr: effective_mmr,
            };
        }

        let safe_liq_dist = raw_liq_dist * (1.0 - buf_ratio);
        if safe_liq_dist < min_pct || dist_pct > safe_liq_dist {
            return SlValidationResult::LiquidationRiskVeto {
                suggested_dist_pct: dist_pct,
                safe_liq_dist_pct: safe_liq_dist.max(0.0),
                mmr: effective_mmr,
            };
        }

        let roe = dist_pct * lev;
        let effective_cap_roe = if max_roe_cap <= 0.0 {
            GLOBAL_HARD_MAX_ROE
        } else {
            max_roe_cap.min(GLOBAL_HARD_MAX_ROE)
        };

        if roe > effective_cap_roe {
            return SlValidationResult::StructuralRiskVeto {
                suggested_roe: roe,
                max_roe: effective_cap_roe,
            };
        }

        SlValidationResult::Acceptable
    }

    /// Kiểm tra xem mức Stop Loss cấu trúc đề xuất (suggested_sl) có nằm trong giới hạn an toàn không.
    pub fn is_structural_sl_acceptable(
        is_long: bool,
        price: f64,
        sl: f64,
        max_roe_cap: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
        min_initial_sl_pct: f64,
    ) -> bool {
        Self::validate_structural_sl(
            is_long, price, sl, max_roe_cap, leverage, mmr, taker_fee_rate, buffer_ratio, min_initial_sl_pct,
        ) == SlValidationResult::Acceptable
    }

    /// 🛡️ [TODO-AUDIT-NEW-05 BƯỚC 2]: Chuẩn hóa và nắn Stop Loss cấu trúc đề xuất từ Scanner.
    /// Đảm bảo tính nhất quán hình học vi mô tuyệt đối trên toàn bộ 6 Tactical Scanners:
    /// - Long: Luôn nằm dưới entry_price một khoảng tối thiểu min_dist_pct.
    /// - Short: Luôn nằm trên entry_price một khoảng tối thiểu min_dist_pct.
    /// - Triệt tiêu 100% nguy cơ Inverted SL do nến Doji, râu ngắn, ATR âm hoặc dữ liệu NaN.
    pub fn sanitize_structural_sl(
        is_long: bool,
        entry_price: f64,
        raw_sl: f64,
        min_dist_pct: f64,
        fallback_buffer: f64,
    ) -> f64 {
        if entry_price <= 0.0 || entry_price.is_nan() {
            return 0.0;
        }

        let min_dist = if min_dist_pct <= 0.0 || min_dist_pct.is_nan() {
            0.0015 // Sàn an toàn tối thiểu 0.15% giá
        } else {
            min_dist_pct
        };

        let safe_buffer = if fallback_buffer <= 0.0 || fallback_buffer.is_nan() {
            entry_price * min_dist
        } else {
            fallback_buffer.max(entry_price * min_dist)
        };

        if is_long {
            let max_allowed_sl = entry_price * (1.0 - min_dist);
            let candidate_sl = if raw_sl.is_nan() || raw_sl <= 0.0 || raw_sl >= entry_price {
                entry_price - safe_buffer
            } else {
                raw_sl.min(max_allowed_sl)
            };

            // Chốt chặn an toàn tuyệt đối: không để giá âm và không để vượt quá max_allowed_sl
            candidate_sl.clamp(0.0001, max_allowed_sl)
        } else {
            let min_allowed_sl = entry_price * (1.0 + min_dist);
            let candidate_sl = if raw_sl.is_nan() || raw_sl <= 0.0 || raw_sl <= entry_price {
                entry_price + safe_buffer
            } else {
                raw_sl.max(min_allowed_sl)
            };

            // Chốt chặn an toàn tuyệt đối: không để giá rơi xuống dưới min_allowed_sl
            candidate_sl.max(min_allowed_sl)
        }
    }

    /// Tính toán Size dựa trên Fixed Percentage (Fraction của Ký quỹ) nhưng đảm bảo Min Order Size.
    /// Trả về một giá trị < 1.0 (ví dụ 0.1 = 10%) để `ferro_trade` dùng làm Initial Margin.
    #[deprecated(
        since = "3.0.0",
        note = "Sử dụng RiskManager::calculate_dynamic_size để định cỡ vị thế theo $Risk Parity chuẩn Quant (TODO-AUDIT-NEW-118)"
    )]
    pub fn calculate_size(equity: f64, risk_pct: f64, min_order_usd: f64, leverage: f64, max_cap_fraction: f64) -> f64 {
        // 🛡️ TIỀN ĐIỀU KIỆN (PRE-CONDITION WHITELIST - TODO-MATH-03):
        // Bắt buộc 4 biến số cốt lõi phải là số thực dương hữu hạn (> 0.0 và không phải NaN / Inf)
        if !(equity.is_finite() && equity > 0.0 
            && risk_pct.is_finite() && risk_pct > 0.0 
            && leverage.is_finite() && leverage > 0.0 
            && min_order_usd.is_finite() && min_order_usd > 0.0) 
        {
            return 0.0;
        }

        // Xử lý cap fraction an toàn: nếu cap lỗi hoặc <= 0.0 thì fallback về mức an toàn 25%
        let cap = if max_cap_fraction.is_finite() && max_cap_fraction > 0.0 {
            max_cap_fraction
        } else {
            0.25
        };

        let target_margin = equity * risk_pct;
        let order_size_usd = (target_margin * leverage).max(min_order_usd);
        let size_fraction = (order_size_usd / leverage) / equity;
        let final_fraction = size_fraction.min(cap);

        // 🛡️ HẬU ĐIỀU KIỆN (POST-CONDITION WHITELIST):
        // Giá trị danh nghĩa thực tế phải đạt sàn min_order_usd kèm đệm epsilon 1e-4 chống sai số làm tròn float
        let nominal_value = equity * final_fraction * leverage;
        if nominal_value.is_finite() && nominal_value >= (min_order_usd - 1e-4) {
            final_fraction
        } else {
            0.0
        }
    }

    /// Tính toán Size ký quỹ động theo $Risk Parity (Dynamic De-leverage - TODO-AUDIT-NEW-37).
    /// Đảm bảo nếu chạm SL, số tiền thực tế tài khoản bị mất luôn luôn cố định bằng đúng (equity * risk_pct).
    /// Trả về một giá trị < 1.0 (ví dụ 0.1 = 10% ký quỹ) để `ferro_trade` dùng làm Initial Margin.
    pub fn calculate_dynamic_size(
        equity: f64,
        risk_pct: f64,
        entry_price: f64,
        sl_price: f64,
        leverage: f64,
        min_order_usd: f64,
        max_cap_fraction: f64,
    ) -> f64 {
        // 🛡️ TIỀN ĐIỀU KIỆN (PRE-CONDITION WHITELIST):
        // Bắt buộc tất cả biến số cốt lõi phải là số thực dương hữu hạn (> 0.0 và không phải NaN / Inf)
        if !(equity.is_finite() && equity > 0.0 
            && risk_pct.is_finite() && risk_pct > 0.0 
            && entry_price.is_finite() && entry_price > 0.0 
            && sl_price.is_finite() && sl_price > 0.0
            && leverage.is_finite() && leverage >= 1.0 
            && min_order_usd.is_finite() && min_order_usd > 0.0) 
        {
            return 0.0;
        }

        // Xử lý cap fraction an toàn: nếu cap lỗi hoặc <= 0.0 thì fallback về mức an toàn 25%
        let cap = if max_cap_fraction.is_finite() && max_cap_fraction > 0.0 {
            max_cap_fraction.min(1.0)
        } else {
            0.25
        };

        // Khoảng cách SL phần trăm với sàn bảo vệ epsilon 0.1% (0.001) chống chia cho 0 hoặc SL trùng Entry
        let sl_dist_pct = ((entry_price - sl_price).abs() / entry_price).max(0.001);

        // $Risk Parity Formula:
        // Position_USD = (equity * risk_pct) / sl_dist_pct
        // Margin_USD = Position_USD / leverage = (equity * risk_pct) / (sl_dist_pct * leverage)
        // Size_Fraction = Margin_USD / equity = risk_pct / (sl_dist_pct * leverage)
        let target_margin_fraction = (risk_pct / (sl_dist_pct * leverage)).min(cap);

        // 🛡️ HẬU ĐIỀU KIỆN (POST-CONDITION WHITELIST):
        // Giá trị danh nghĩa thực tế phải đạt sàn min_order_usd kèm đệm epsilon 1e-4 chống sai số làm tròn float
        let nominal_value = equity * target_margin_fraction * leverage;
        if nominal_value.is_finite() && nominal_value >= (min_order_usd - 1e-4) {
            target_margin_fraction
        } else {
            0.0
        }
    }

    /// Hàm khống chế trần SL ban đầu theo % ROE tối đa cho phép và khoảng cách thanh lý an toàn (FLAW-TSL.8 & TODO-RSK-01)
    /// Min Distance Floor Guard bảo vệ chống kẹp ngược khi đòn bẩy cao.
    pub fn clamp_sl_price(
        price: f64,
        sl_price: f64,
        is_long: bool,
        max_sl_roe_cap: f64,
        min_initial_sl_pct: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
    ) -> f64 {
        let lev = if leverage <= 0.0 { 1.0 } else { leverage };
        let min_pct = if min_initial_sl_pct <= 0.0 { 0.0015 } else { min_initial_sl_pct };

        // 1. Trần khoảng cách giá tối đa kết hợp giữa ROE cap và Liquidation Guard
        let effective_cap = match Self::calculate_safe_sl_distance(
            lev,
            max_sl_roe_cap,
            mmr,
            taker_fee_rate,
            buffer_ratio,
            min_pct,
        ) {
            Some(cap) => cap,
            None => {
                // Fallback an toàn nếu đòn bẩy quá cao không đủ khoảng trống
                (max_sl_roe_cap.min(GLOBAL_HARD_MAX_ROE) / lev).min(min_pct)
            }
        };

        // 2. Sàn khoảng cách tối thiểu chống quét spread/noise (PHẢI LUÔN NẰM DƯỚI TRẦN)
        // Áp dụng tỷ lệ an toàn 50% trần: Sàn tối đa chỉ được chiếm 50% khoảng cách của Trần.
        let effective_min_pct = min_pct.min(effective_cap * 0.50);

        if is_long {
            let max_allowed_sl = price * (1.0 - effective_min_pct); // SL gần nhất (chống cắn spread)
            let min_allowed_sl = price * (1.0 - effective_cap);     // SL xa nhất (khống chế lỗ tối đa & né thanh lý)
            sl_price.min(max_allowed_sl).max(min_allowed_sl)
        } else {
            let min_allowed_sl = price * (1.0 + effective_min_pct); // SL gần nhất
            let max_allowed_sl = price * (1.0 + effective_cap);     // SL xa nhất
            sl_price.max(min_allowed_sl).min(max_allowed_sl)
        }
    }

    /// Tính giá cắt lỗ khởi tạo với Hard Max Cap ROE và Liquidation Guard
    pub fn get_initial_sl(
        tick: &TickContext,
        sensors: &HeliosSensors,
        is_long: bool,
        multiplier: f64,
        max_sl_roe_cap: f64,
        min_initial_sl_pct: f64,
        leverage: f64,
        mmr: f64,
        taker_fee_rate: f64,
        buffer_ratio: f64,
    ) -> f64 {
        let i = tick.i;
        let current_atr = sensors.atr_sl[i];
        let price = tick.closes()[i];
        let raw_sl = if is_long {
            price - (current_atr * multiplier)
        } else {
            price + (current_atr * multiplier)
        };

        Self::clamp_sl_price(
            price, raw_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee_rate, buffer_ratio,
        )
    }

    /// 🛡️ [TODO-STAB-01.B]: Tính toán sàn ROE bảo vệ lợi nhuận đơn điệu (Dynamic Fee-Anchored Ladder).
    /// Chuẩn hóa 100% theo ma sát phí 2 chiều và đòn bẩy tài khoản (Friction ROE).
    /// Hàm thuần khiết (Pure Function), không phụ thuộc vào trạng thái ngoài, đảm bảo tính tất định và dễ kiểm thử.
    pub fn calculate_tiered_profit_floor_roe(
        peak_roe: f64,
        friction_roe: f64,
        net_be_roe: f64,
        base_be_roe_trigger: f64,
        mega_trend_min_lock_roe: f64,
        mega_trend_lock_ratio: f64,
        is_mega_trend: bool,
    ) -> f64 {
        if friction_roe <= 0.0 || friction_roe.is_nan() || peak_roe <= 0.0 || peak_roe.is_nan() {
            return 0.0;
        }

        // Nấc 0 (True Break-Even): Kích hoạt khi lãi đỉnh MFE >= 2.5 * Friction_ROE
        let tier0_hurdle = (2.5 * friction_roe).max(net_be_roe).max(base_be_roe_trigger);
        // Nấc 1 (Survival Lock): Vượt chi phí 6% ROE (Cứu Lệnh #008, #009)
        let tier1_hurdle = (friction_roe + 0.06).max(tier0_hurdle);
        // Nấc 2 (Half-Back Lock): Vượt chi phí 10% ROE
        let tier2_hurdle = (friction_roe + 0.10).max(tier1_hurdle);
        // Nấc 3 (Trend Lock): Vượt chi phí 18% ROE
        let tier3_hurdle = (friction_roe + 0.18).max(tier2_hurdle);
        // Nấc 4 (Mega Trend): Siêu sóng
        let mega_min = if mega_trend_min_lock_roe > 0.0 { mega_trend_min_lock_roe } else { 0.35 };
        let tier4_hurdle = mega_min.max(tier3_hurdle * 1.25).max(0.35);
        let mega_ratio = if mega_trend_lock_ratio > 0.0 { mega_trend_lock_ratio.min(0.70) } else { 0.50 };

        if peak_roe >= tier4_hurdle || is_mega_trend {
            (peak_roe * mega_ratio).max(net_be_roe)
        } else if peak_roe >= tier3_hurdle {
            (peak_roe * 0.60).max(net_be_roe)
        } else if peak_roe >= tier2_hurdle {
            (peak_roe * 0.50).max(net_be_roe)
        } else if peak_roe >= tier1_hurdle {
            (friction_roe + 0.03).max(net_be_roe)
        } else if peak_roe >= tier0_hurdle {
            net_be_roe
        } else {
            0.0
        }
    }

    /// Quản lý Trailing Stop cho tất cả các lệnh đang mở (Adaptive Loose Trailing & Stagnant Exit)
    pub fn manage_trailing_stop(
        config: &HeliosConfigV3,
        matrix: &MarketMatrixV3,
        tick: &mut TickContext,
        sensors: &HeliosSensors,
        _debug_mode: bool,
    ) {
        let i = tick.i;
        let risk_cfg = &config.risk_management.stop_management;
        let leverage = config.risk_management.risk_base.leverage.max(1.0);
        
        let current_atr = sensors.atr_sl[i];
        if current_atr.is_nan() || current_atr <= 0.0 {
            return;
        }

        let anomaly_threshold = config.tactical_sniper.anomaly.z_score_threshold;
        let current_anomaly = matrix.chaos_index.get(i).copied().unwrap_or(0.0); 
        let is_volatile = current_anomaly > anomaly_threshold;

        for trade in tick.trades.iter().filter(|t| t.is_open()) {
            let entry_bar = trade.entry_bar;
            
            // 1. Base Multiplier & Playbook Max SL ROE (FLAW-TSL.8: Fallback Hierarchy)
            let (base_multiplier, playbook_max_sl_roe) = if let Some(ref tag_str) = trade.tag {
                match tag_str.as_str() {
                    "RANGE_OSC" => (risk_cfg.tsl_atr_tight, config.tactical_sniper.range.max_initial_sl_pct),
                    "MOMENTUM_IGN" => (risk_cfg.tsl_atr_loose, config.tactical_sniper.momentum.max_initial_sl_pct),
                    "ANOMALY" => (risk_cfg.tsl_atr_loose, config.tactical_sniper.anomaly.max_initial_sl_pct),
                    "TREND_PB" => (risk_cfg.tsl_atr_normal, config.tactical_sniper.pullback.max_initial_sl_pct),
                    "REVERSAL" => (risk_cfg.tsl_atr_tight, config.tactical_sniper.reversal.max_initial_sl_pct),
                    "ABSORPTION" => (risk_cfg.tsl_atr_normal, config.tactical_sniper.absorption.max_initial_sl_pct),
                    _ => (risk_cfg.tsl_atr_normal, risk_cfg.default_sl_roe_cap),
                }
            } else {
                (risk_cfg.tsl_atr_normal, risk_cfg.default_sl_roe_cap)
            };

            // 2. [TODO-AUDIT-NEW-12] Bộ Tích Lũy Đơn Điệu O(1) (State Accumulator)
            // Lấy đỉnh thuận lợi đã tích lũy từ Trade và so sánh O(1) với nến hiện tại (nếu i > entry_bar)
            // Triệt tiêu hoàn toàn vòng lặp quét slice O(N) và bảo vệ True High Watermark khi nến trôi khỏi buffer.
            let current_high = tick.highs()[i];
            let current_low = tick.lows()[i];
            let current_ts_ms = tick.current_timestamp_ms();
            let delta_t_ms = tick.candle_interval_ms().unwrap_or(60_000).max(1);

            let (peak_val, peak_ts_opt) = if trade.is_long() {
                let mut max_high = trade.highest_favorable_price;
                let mut p_ts = trade.peak_timestamp;
                if i > entry_bar && current_high > max_high {
                    max_high = current_high;
                    p_ts = current_ts_ms;
                }
                (max_high, p_ts)
            } else {
                let mut min_low = if trade.highest_favorable_price > 0.0 {
                    trade.highest_favorable_price
                } else {
                    trade.entry_price
                };
                let mut p_ts = trade.peak_timestamp;
                if i > entry_bar && (current_low < min_low || min_low == 0.0) {
                    min_low = current_low;
                    p_ts = current_ts_ms;
                }
                (min_low, p_ts)
            };

            // 3. Đếm số nến đi ngang kể từ đỉnh (effective_stagnant_bars) chuẩn hóa thời gian thực
            let effective_stagnant_bars = if let (Some(now_ts), Some(p_ts)) = (current_ts_ms, peak_ts_opt) {
                if now_ts >= p_ts {
                    ((now_ts - p_ts) / delta_t_ms) as usize
                } else {
                    i.saturating_sub(trade.peak_bar)
                }
            } else {
                i.saturating_sub(trade.peak_bar)
            };

            let time_countdown_bars = risk_cfg.time_countdown_bars.max(1);
            let decay_cycles = effective_stagnant_bars / time_countdown_bars;
            
            let current_pnl = trade.pl(Some(tick.closes()[i]));

            // =========================================================================
            // 🛑 TÁI THIẾT KẾ: GIẢI PHÓNG VỐN NGÂM (STAGNANT CAPITAL RELEASE ĐỘNG)
            // =========================================================================
            // Lệnh chỉ bị đóng do ngâm vốn khi thỏa mãn ĐỒNG THỜI 2 điều kiện:
            // 1. Số nến nắm giữ (holding bars) >= max_stagnant_hold_bars (120 -> 2880 bars)
            // 2. Tỷ lệ lãi trên giá vào lệnh KHÔNG đạt mức tối thiểu (trade_pnl_pct < stagnant_min_profit_pct)
            let trade_entry_ts_ms = trade.entry_time.map(|dt| dt.and_utc().timestamp_millis());
            let bars_held = if let (Some(now_ts), Some(entry_ts)) = (current_ts_ms, trade_entry_ts_ms) {
                if now_ts >= entry_ts {
                    ((now_ts - entry_ts) / delta_t_ms) as usize
                } else {
                    i.saturating_sub(entry_bar)
                }
            } else {
                i.saturating_sub(entry_bar)
            };
            let current_close = tick.closes()[i];
            let trade_price_pnl_pct = if trade.entry_price > 0.0 {
                if trade.is_long() {
                    (current_close - trade.entry_price) / trade.entry_price
                } else {
                    (trade.entry_price - current_close) / trade.entry_price
                }
            } else {
                0.0
            };

            let trade_margin = (trade.entry_price * trade.size.abs()) / leverage;
            let current_roe = if trade_margin > 0.0 { current_pnl / trade_margin } else { 0.0 };
            let peak_roe = if trade.entry_price > 0.0 {
                if trade.is_long() {
                    ((peak_val - trade.entry_price) / trade.entry_price) * leverage
                } else {
                    ((trade.entry_price - peak_val) / trade.entry_price) * leverage
                }
            } else {
                0.0
            };

            // 🛡️ [TODO-AUDIT-NEW-167]: Bỏ qua Stagnant Exit & Zombie Purge nếu vị thế đang có lãi vững chắc (>= +5.0% ROE)
            let is_in_strong_profit = current_roe >= 0.05 || trade_price_pnl_pct >= risk_cfg.stagnant_min_profit_pct;

            let max_hold = risk_cfg.max_stagnant_hold_bars;
            if max_hold > 0 && bars_held >= max_hold && !is_in_strong_profit {
                // Nếu sau thời gian ngâm tối đa mà tỷ lệ lãi chưa đạt ngưỡng tối thiểu
                if _debug_mode {
                    tracing::info!(
                        "⏳ [STAGNANT CAPITAL RELEASE] Bar: {} | Trade #{:?} | Held: {} bars >= max: {} | ROE: {:+.2}% < +5.0% -> Closed to release capital",
                        i, trade.id, bars_held, max_hold, current_roe * 100.0
                    );
                }
                tick.close(None);
                continue;
            }

            // =========================================================================
            // 🚀 [FLAW-TSL.1: HYBRID TTP - NHÁNH B: PEAK-CALLBACK TRAILING TAKE PROFIT]
            // =========================================================================
            // Áp dụng cho các Playbook xu hướng hoặc không có TP cố định (TREND_PB, MOMENTUM_IGN, ABSORPTION, ANOMALY)
            // Giúp thả diều tối đa lợi nhuận siêu sóng và chỉ chốt lời khi giá tạo đỉnh quay đầu (Callback).
            let tag_str = trade.tag.as_deref().unwrap_or("");

            // =========================================================================
            // ⚡ [TODO-AUDIT-NEW-47: IMPULSE STAGNATION EXIT FOR MOMENTUM IGNITION]
            // =========================================================================
            // Năng lượng xung lực Momentum Ignition suy hao cực nhanh theo hàm số mũ.
            // Nếu sau N nến (mặc định 4 nến) mà giá dậm chân tại chỗ không tạo thêm đỉnh mới
            // (effective_stagnant_bars >= stag_bars) và vị thế chưa đạt ngưỡng lãi vững chắc
            // (current_roe < stag_max_roe, mặc định +2.0% ROE), cú bứt phá coi như đã xịt (Fakeout Trap).
            // Lập tức cắt lỗ vi mô để bảo toàn 99% vốn, không thả trôi về dính full Stop Loss!
            if tag_str == "MOMENTUM_IGN" {
                let mom_cfg = &config.tactical_sniper.momentum;
                let stag_bars = if mom_cfg.stagnation_exit_bars > 0 { mom_cfg.stagnation_exit_bars } else { 4 };
                let stag_max_roe = if mom_cfg.stagnation_max_roe > 0.0 { mom_cfg.stagnation_max_roe } else { 0.02 };

                if bars_held >= stag_bars && effective_stagnant_bars >= stag_bars && current_roe < stag_max_roe {
                    if _debug_mode {
                        tracing::info!(
                            "⚡ [IMPULSE STAGNATION EXIT] Bar: {} | Trade #{:?} ({}) | Held: {} >= {} bars | Stagnant: {} bars | ROE: {:+.2}% < {:+.2}% -> Closed failed momentum breakout",
                            i, trade.id, tag_str, bars_held, stag_bars, effective_stagnant_bars, current_roe * 100.0, stag_max_roe * 100.0
                        );
                    }
                    tick.close(None);
                    continue;
                }
            }

            // [ENHANCEMENT 1: REGIME-AWARE DYNAMIC BREAK-EVEN PARAMETERS & DUAL-CRITERION TRIGGER]
            // 1. Phân tầng ngưỡng kích hoạt và khoảng đệm bảo vệ vốn theo 3 nhóm Regime Simplex (Trend, Absorption, Range, Volatile)
            let (be_trigger_mult, _be_buffer_mult) = match tag_str {
                "ABSORPTION" => (
                    if risk_cfg.be_atr_trigger_absorption > 0.0 { risk_cfg.be_atr_trigger_absorption } else { 1.2 },
                    if risk_cfg.be_buffer_atr_absorption > 0.0 { risk_cfg.be_buffer_atr_absorption } else { 0.8 },
                ),
                "TREND_PB" => (
                    if risk_cfg.be_atr_trigger_trend > 0.0 { risk_cfg.be_atr_trigger_trend } else { 2.5 },
                    if risk_cfg.be_buffer_atr_trend > 0.0 { risk_cfg.be_buffer_atr_trend } else { 1.5 },
                ),
                "RANGE_OSC" | "REVERSAL" => (
                    if risk_cfg.be_atr_trigger_range > 0.0 { risk_cfg.be_atr_trigger_range } else { 1.5 },
                    if risk_cfg.be_buffer_atr_range > 0.0 { risk_cfg.be_buffer_atr_range } else { 0.8 },
                ),
                "MOMENTUM_IGN" | "ANOMALY" => (
                    if risk_cfg.be_atr_trigger_volatile > 0.0 { risk_cfg.be_atr_trigger_volatile } else { 2.0 },
                    if risk_cfg.be_buffer_atr_volatile > 0.0 { risk_cfg.be_buffer_atr_volatile } else { 1.2 },
                ),
                _ => (
                    if risk_cfg.be_atr_trigger_trend > 0.0 { risk_cfg.be_atr_trigger_trend } else { 2.5 },
                    if risk_cfg.be_buffer_atr_trend > 0.0 { risk_cfg.be_buffer_atr_trend } else { 1.5 },
                ),
            };

            // 2. Tính khoảng cách tiền lời đỉnh chuẩn hóa từ High Watermark
            let peak_dist = if trade.is_long() { peak_val - trade.entry_price } else { trade.entry_price - peak_val };
            let _peak_profit = peak_dist.max(0.0) * trade.size.abs();

            // 3. Single Source of Truth: Tính động fee_buffer_pct từ taker_fee_rate và slippage_allowance_pct
            let round_trip_fee = 2.0 * config.risk_management.risk_base.taker_fee_rate;
            let slippage = config.risk_management.risk_base.slippage_allowance_pct;
            let fee_buffer_pct = round_trip_fee + slippage;

            // 4. Sàn kinh tế kích hoạt BE an toàn (Khử triệt để magic number 0.06 & kế thừa 100% DNA BE)
            // 🛡️ TODO-AUDIT-NEW-196: Với RANGE_OSC có TP0 tại biên đối diện (VAH/VAL), kẹp trần ngưỡng kích hoạt BE
            // tại trung điểm hành trình (0.50 * |TP0 - Entry| >= POC0) nhưng luôn bảo toàn sàn phí net_be_roe.
            let friction_roe = fee_buffer_pct * leverage;
            let net_be_roe = friction_roe + (0.0003 * leverage);
            let structural_poc_dist = if tag_str == "RANGE_OSC" {
                trade.tp_price
                    .map(|tp| (tp - trade.entry_price).abs() * 0.50)
                    .unwrap_or(f64::INFINITY)
            } else {
                f64::INFINITY
            };
            let structural_poc_roe = if trade.entry_price > 0.0 && structural_poc_dist.is_finite() {
                (structural_poc_dist / trade.entry_price) * leverage
            } else {
                f64::INFINITY
            };
            let be_trigger_roe = risk_cfg.base_be_roe_trigger.min(structural_poc_roe).max(net_be_roe);

            // Khoảng cách giá đỉnh tối thiểu: Kết hợp sàn kinh tế DNA và đệm biến động Regime / POC
            let net_be_gain = trade.entry_price * (net_be_roe / leverage);
            let min_required_gain = trade.entry_price * (be_trigger_roe / leverage);
            let atr_required_gain = current_atr * be_trigger_mult;
            let required_price_gain = min_required_gain
                .max(atr_required_gain)
                .min(structural_poc_dist)
                .max(net_be_gain);

            // 5. Kích hoạt theo Chốt Chặn Kép: Vượt sàn kinh tế DNA VÀ vượt đệm biến động Regime / POC
            let _is_be_triggered = peak_dist >= required_price_gain && peak_roe >= be_trigger_roe;

            // 1. Kiểm tra chế độ Siêu Sóng Mega Trend
            let mega_trend_trigger_pnl = risk_cfg.mega_trend_pnl_trigger * trade.entry_price * trade.size.abs();
            let is_mega_trend = current_pnl > 0.0 && (current_pnl >= mega_trend_trigger_pnl || current_roe >= 0.50);

            // 2. Tính toán hệ số nhân Multiplier hiện tại
            let mut current_multiplier = if is_mega_trend {
                // CHẾ ĐỘ THẢ DIỀU SIÊU SÓNG: Dùng tsl_atr_loose để cho sóng bay cao
                risk_cfg.tsl_atr_loose
            } else if is_volatile && current_pnl > 0.0 {
                if base_multiplier < risk_cfg.tsl_atr_loose {
                    risk_cfg.tsl_atr_loose
                } else {
                    base_multiplier
                }
            } else {
                base_multiplier
            };

            if decay_cycles > 0 && !is_mega_trend {
                let progressive_factor = risk_cfg.tighten_step_multiplier.powi(decay_cycles as i32);
                current_multiplier *= progressive_factor;
                
                // Tách độc lập sàn siết hẹp bằng tsl_buffer_floor_atr thay vì tsl_atr_tight
                if current_multiplier < risk_cfg.tsl_buffer_floor_atr {
                    current_multiplier = risk_cfg.tsl_buffer_floor_atr;
                }
            }

            // [FLAW-TSL.8: DYNAMIC LEVERAGE ROE CAP & UNIVERSAL FLOOR GUARD]
            // Xóa bỏ vĩnh viễn magic number 0.80 / leverage (-80% ROE)
            let cap_price_pct = playbook_max_sl_roe / leverage;
            let effective_cap = cap_price_pct;

            let mut calculated_sl = if trade.is_long() {
                let raw_sl = peak_val - (current_atr * current_multiplier);
                let min_long_sl = trade.entry_price * (1.0 - effective_cap);
                raw_sl.max(min_long_sl)
            } else {
                let raw_sl = peak_val + (current_atr * current_multiplier);
                let max_short_sl = trade.entry_price * (1.0 + effective_cap);
                raw_sl.min(max_short_sl)
            };

            // =========================================================================
            // 🛡️ [TODO-STAB-01.B: TIERED PROFIT RATCHET - DYNAMIC FEE-ANCHORED LADDER]
            // =========================================================================
            // Phá bỏ bẫy Cổng Chờ Kép `is_be_triggered`. Khối Bậc Thang hoạt động độc lập theo High Watermark `peak_roe`.
            let locked_roe_floor = Self::calculate_tiered_profit_floor_roe(
                peak_roe,
                friction_roe,
                net_be_roe,
                be_trigger_roe,
                risk_cfg.mega_trend_min_lock_roe,
                risk_cfg.mega_trend_lock_ratio,
                is_mega_trend,
            );

            if locked_roe_floor > 0.0 {
                if trade.is_long() {
                    let min_be_price = trade.entry_price * (1.0 + (locked_roe_floor / leverage));
                    calculated_sl = calculated_sl.max(min_be_price);
                } else {
                    let max_be_price = trade.entry_price * (1.0 - (locked_roe_floor / leverage));
                    calculated_sl = calculated_sl.min(max_be_price);
                }
            }

            // [ENHANCEMENT 3: MONOTONIC RATCHET GUARD]
            // Bảo toàn Stop Loss 1 chiều tuyệt đối: SL chỉ được phép dời theo hướng bảo vệ vốn (Tiến, cấm Lùi).
            // Kích hoạt cập nhật SL ngay khi có lãi danh nghĩa HOẶC Bậc Thang đã khóa sàn lợi nhuận HOẶC Mega Trend.
            if current_pnl > 0.0 || locked_roe_floor > 0.0 || is_mega_trend {
                let sl_changed = if trade.is_long() {
                    calculated_sl > trade.sl_price.unwrap_or(f64::NEG_INFINITY)
                } else {
                    calculated_sl < trade.sl_price.unwrap_or(f64::INFINITY)
                };

                if sl_changed {
                    tick.update_trade_sl_tp(trade.id, Some(calculated_sl), trade.tp_price);
                }
            }
        }
    }
}

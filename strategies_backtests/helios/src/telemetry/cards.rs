// strategies_backtests/helios/src/telemetry/cards.rs

//! # 🎴 Decision & Defense Telemetry Cards Formatter
//!
//! Mô-đun chuyên biệt định dạng các thẻ kiểm toán quyết định (Audit Cards):
//! 1. `format_approved_card`: Thẻ xanh khi lệnh được Arbiter & Risk Manager phê duyệt.
//! 2. `format_veto_card`: Thẻ đỏ cảnh báo khi proposal bị Ma Trận Phòng Thủ Vốn hoặc Arbiter VETO.
//!
//! Tách biệt 100% tầng trình diễn (Presentation Layer) khỏi tầng logic chiến lược (Domain Core).

use ferro_trade::strategy::TickContext;
use crate::arbiter::{ArbiterDecision, AuctionStatus, SignalType};
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::types::ScannerId;
use crate::telemetry::{format_adaptive_price, format_eligible_scanners_masked};

pub struct DecisionCardFormatter;

impl DecisionCardFormatter {
    /// Trích xuất mốc thời gian UTC từ `raw_cache.datetime` (ns).
    /// Chặn `ts <= 0` để tránh in `1970-01-01 00:00:00` giả hoặc wrap âm sang `u32`.
    fn format_bar_time(tick: &TickContext) -> String {
        let i = tick.i;
        tick.data_view
            .raw_cache()
            .datetime
            .get(i)
            .filter(|ts| **ts > 0)
            .and_then(|ts| {
                let secs = ts / 1_000_000_000;
                let nsecs = (ts % 1_000_000_000) as u32;
                chrono::DateTime::from_timestamp(secs, nsecs)
            })
            .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_else(|| format!("Bar #{}", i))
    }

    /// Ghi danh sách biên bản đấu thầu 5 Scanners dùng chung cho cả Thẻ Xanh và Thẻ Đỏ (DRY)
    fn push_auction_ledger(lines: &mut Vec<String>, decision: &ArbiterDecision) {
        for candidate in &decision.auction_ledger {
            let tag = match candidate.status {
                AuctionStatus::Won => "🏆 [WON]          ",
                AuctionStatus::RunnerUp => "🥈 [RUNNER-UP]    ",
                AuctionStatus::LowConfidence => "❌ [LOW-CONF]     ",
                AuctionStatus::ConflictEliminated => "⚔️ [CONFLICT-FLAT]",
                AuctionStatus::StructuralRiskVeto => "🛑 [RISK-VETO]    ",
                AuctionStatus::LiquidationRiskVeto => "💀 [LIQ-VETO]     ",
                AuctionStatus::FrictionalHurdleVeto => "💰 [FRICTION-VETO]",
                AuctionStatus::RiskRewardVeto => "📉 [R:R-VETO]     ",
                AuctionStatus::RegimeIneligible(_) => "🧭 [REGIME-VETO]  ",
                AuctionStatus::NotTriggered => "⚪ [NOT-TRIGGERED]",
            };
            let side_str = candidate
                .signal_type
                .map(|s| format!("{:?}", s))
                .unwrap_or_else(|| "None".to_string());
            lines.push(format!(
                "║   {} {:<12} | Side: {:<5} | Raw: {:.3} | Conf: {:.3} | {:<28} ║",
                tag,
                candidate.scanner_id.as_str(),
                side_str,
                candidate.raw_score,
                candidate.confidence,
                candidate.reason
            ));
        }
    }

    /// Ghi khối Sensors Snapshot & Matrix State dùng chung (DRY, chuẩn đa tài sản sub-cent & Forex 5 số)
    fn push_sensors_and_matrix(
        lines: &mut Vec<String>,
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        price: f64,
        trailing_metric: &str,
        winning_scanner: Option<ScannerId>,
    ) {
        let i = tick.i;
        let (pz_label, price_z) = if winning_scanner == Some(ScannerId::ClimaxReversal) {
            ("PZ_Rev", sensors.z_score_reversal.get(i).copied().unwrap_or(0.0))
        } else {
            ("PZ_Trd", sensors.z_score_trend.get(i).copied().unwrap_or(0.0))
        };
        let vol_z = sensors.vol_z_score.get(i).copied().unwrap_or(0.0);
        let flow_imb = sensors.orderflow_imbalance_or(i, tick);
        let flow_str = if flow_imb.is_finite() {
            format!("{:+.2}", flow_imb)
        } else {
            "N/A".to_string()
        };
        let market_natr_pct = sensors.natr.get(i).copied().unwrap_or(0.0);
        let atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(0.0);
        let micro_natr_pct = if price.is_finite() && price > 0.0 && atr_sl.is_finite() {
            (atr_sl / price) * 100.0
        } else {
            0.0
        };

        let dir_force_atr = matrix.directional_force_or(i, sensors);
        let squeeze_intensity = matrix.squeeze_intensity.get(i).copied().unwrap_or(0.0);
        let mom_squeeze_opt = if winning_scanner == Some(ScannerId::MomentumIgnition) {
            let sq_idx = i.saturating_sub(1);
            let bu = sensors.bb_mom_upper.get(sq_idx).copied().unwrap_or(f64::NAN);
            let bl = sensors.bb_mom_lower.get(sq_idx).copied().unwrap_or(f64::NAN);
            let b_atr = sensors.bb_mom_atr.get(sq_idx).copied().unwrap_or(f64::NAN);
            let mom_sqz = crate::matrix::regime::compute_squeeze_point(bu, bl, b_atr, sensors.bb_mom_nbdev);
            if mom_sqz.is_finite() {
                Some(mom_sqz)
            } else {
                None
            }
        } else {
            None
        };
        let trend_strength = if dir_force_atr.is_finite() {
            dir_force_atr.abs().clamp(0.0, 1.0)
        } else {
            0.0
        };
        let chaos_index = matrix.chaos_index.get(i).copied().unwrap_or(0.0);

        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 📊 SENSORS SNAPSHOT:                                                                                  ║".to_string());
        let sensor_l1 = format!(
            "Price: {} | {}: {:+.2} | Vol_Z: {:+.2} | Flow: {} | {}",
            format_adaptive_price(price),
            pz_label,
            price_z,
            vol_z,
            flow_str,
            trailing_metric
        );
        let sensor_l2 = format!(
            "NATR (Regime): {:.2}% | NATR_Micro: {:.2}% | ATR_SL: {}",
            market_natr_pct,
            micro_natr_pct,
            format_adaptive_price(atr_sl)
        );
        lines.push(format!("║   {:<99} ║", sensor_l1));
        lines.push(format!("║   {:<99} ║", sensor_l2));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 🧭 MATRIX STATE:                                                                                      ║".to_string());
        let matrix_line = if let Some(mom_sqz) = mom_squeeze_opt {
            format!(
                "Dir_Force_ATR: {:+.2} | Macro_Sqz: {:.2} | Mom_Sqz(i-1): {:.2} | Trend_Str: {:.2} | Chaos_Idx: {:.2}",
                dir_force_atr, squeeze_intensity, mom_sqz, trend_strength, chaos_index
            )
        } else {
            format!(
                "Dir_Force_ATR: {:+.2} | Macro_Sqz: {:.2} | Trend_Str: {:.2} | Chaos_Idx: {:.2}",
                dir_force_atr, squeeze_intensity, trend_strength, chaos_index
            )
        };
        lines.push(format!("║   {:<99} ║", matrix_line));
    }

    /// Định dạng thẻ kiểm toán quyết định phê duyệt mở lệnh (ORDER APPROVED)
    pub fn format_approved_card(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        signal: SignalType,
        decision: &ArbiterDecision,
        price: f64,
        initial_sl: f64,
        size: f64,
        leverage: f64,
        sl_clamped_note: Option<&str>,
    ) -> String {
        let i = tick.i;
        let is_long = signal == SignalType::Long;
        let action_str = if is_long { "BUY (LONG)" } else { "SELL (SHORT)" };
        let time_str = Self::format_bar_time(tick);

        let winner_str = decision
            .winning_scanner
            .map(|s| s.as_str())
            .unwrap_or("UNKNOWN");
        let winner_candidate = decision
            .auction_ledger
            .iter()
            .find(|c| c.status == AuctionStatus::Won);
        let raw_score = winner_candidate
            .map(|c| c.raw_score)
            .unwrap_or(decision.final_confidence);

        let sl_dist_pct = if price.is_finite() && price > 0.0 && initial_sl.is_finite() {
            if is_long {
                (initial_sl - price) / price * 100.0
            } else {
                (price - initial_sl) / price * 100.0
            }
        } else {
            0.0
        };
        let sl_roe_pct = if leverage.is_finite() {
            sl_dist_pct * leverage
        } else {
            0.0
        };

        let tp_str = decision
            .final_tp
            .filter(|tp| tp.is_finite() && *tp > 0.0)
            .map(|tp| {
                let dist = if price.is_finite() && price > 0.0 {
                    if is_long {
                        (tp - price) / price * 100.0
                    } else {
                        (price - tp) / price * 100.0
                    }
                } else {
                    0.0
                };
                format!("{} ({:+.2}%) [Fixed TP + Trailing SL]", format_adaptive_price(tp), dist)
            })
            .unwrap_or_else(|| "Dynamic Trailing (No Fixed TP)".to_string());

        let raw_notional = tick.equity * size * leverage;
        let notional_usd = if raw_notional.is_finite() { raw_notional } else { 0.0 };

        // Tính CLV an toàn biên (không dùng indexing trực tiếp `[]`, chặn chia 0 & clamp [-1, +1])
        let high = tick.highs().get(i).copied().unwrap_or(f64::NAN);
        let low = tick.lows().get(i).copied().unwrap_or(f64::NAN);
        let candle_range = high - low;
        let clv = if candle_range.is_finite() && candle_range > 0.0 && price.is_finite() {
            ((2.0 * price - high - low) / candle_range).clamp(-1.0, 1.0)
        } else {
            0.0
        };

        let mut lines = Vec::new();
        lines.push("╔═══════════════════════════════════════════════════════════════════════════════════════════════════════╗".to_string());
        lines.push("║ 🎯 QUANT DECISION TELEMETRY: ORDER APPROVED                                                          ║".to_string());
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push(format!(
            "║ Bar: {:<6} | Time: {:<19} | Action: {:<18}                              ║",
            i, time_str, action_str
        ));
        lines.push(format!(
            "║ Winner: {:<14} | Side: {:<5}                                                                ║",
            winner_str, format!("{:?}", signal)
        ));
        let conf_line = format!(
            "Decision Confidence: {:.3} (Raw: {:.3} | Gatekeeper: PASS | Chaos: {:.3})",
            decision.final_confidence, raw_score, decision.chaos_val
        );
        lines.push(format!("║ {:<99} ║", conf_line));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ ⚖️ ARBITER AUCTION LEDGER:                                                                            ║".to_string());
        Self::push_auction_ledger(&mut lines, decision);

        let clv_tag = if decision.winning_scanner == Some(ScannerId::MomentumIgnition) {
            let clv_mom = sensors.mom_micro_clv.get(i).copied().unwrap_or(f64::NAN);
            let clv_mom_str = if clv_mom.is_finite() {
                format!("{:+.2}", clv_mom)
            } else {
                "N/A".to_string()
            };
            let ef = sensors.ema_fast_macro.get(i).copied().unwrap_or(f64::NAN);
            let atr_mac = sensors.trend_atr.get(i).copied().unwrap_or(f64::NAN);
            let side = if is_long { 1.0 } else { -1.0 };
            let ext_str = if price.is_finite() && ef.is_finite() && atr_mac.is_finite() && atr_mac > 0.0 {
                format!("{:+.2}", ((price - ef) * side) / atr_mac)
            } else {
                "N/A".to_string()
            };
            format!("CLV1m: {:+.2} CLVm: {} Ext: {}", clv, clv_mom_str, ext_str)
        } else {
            format!("CLV: {:+.2}", clv)
        };
        Self::push_sensors_and_matrix(
            &mut lines,
            tick,
            sensors,
            matrix,
            price,
            &clv_tag,
            decision.winning_scanner,
        );

        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 🛡️ RISK PARAMETERS:                                                                                   ║".to_string());

        let entry_str = format_adaptive_price(price);
        let sl_str = format_adaptive_price(initial_sl);
        let sl_line = if let Some(note) = sl_clamped_note {
            format!(
                "║   Entry: {} | Initial SL: {} ({:+.2}% / ROE: {:+.1}%) [{}] | Ref_Target: {} ║",
                entry_str, sl_str, sl_dist_pct, sl_roe_pct, note, tp_str
            )
        } else {
            format!(
                "║   Entry: {} | Initial SL: {} ({:+.2}% / ROE: {:+.1}%) | Ref_Target: {:<22} ║",
                entry_str, sl_str, sl_dist_pct, sl_roe_pct, tp_str
            )
        };
        lines.push(sl_line);

        lines.push(format!(
            "║   Position Size: {:.4} (${:.2}) | Leverage: {:.0}x | Margin Mode: ISOLATED                           ║",
            size, notional_usd, leverage
        ));
        lines.push("╚═══════════════════════════════════════════════════════════════════════════════════════════════════════╝".to_string());

        lines.join("\n")
    }

    /// Định dạng thẻ đỏ cảnh báo khi proposal bị Ma Trận Phòng Thủ Vốn hoặc Arbiter VETO (ORDER DEFENSE VETO)
    pub fn format_veto_card(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        decision: &ArbiterDecision,
        price: f64,
        leverage: f64,
    ) -> String {
        let i = tick.i;
        let time_str = Self::format_bar_time(tick);

        // Thứ tự ưu tiên chuẩn (Tiểu chặng 4C-3): ưu tiên các cú VETO thật trên proposal đã trigger
        // trước `RegimeIneligible` (vốn luôn xuất hiện ở mọi cây nến thật trên các scanner khác regime).
        let veto_tier_str = if decision.gate_veto.is_some() {
            "TIER 1 (REGIME GATEKEEPER)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::LiquidationRiskVeto) {
            "TIER 3 (LIQUIDATION GUARD)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::StructuralRiskVeto) {
            "TIER 3 (SNIPER ENTRY GUARD)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::FrictionalHurdleVeto) {
            "TIER 2.5 (EV FRICTION HURDLE GATE)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::RiskRewardVeto) {
            "TIER 2.5 (RISK-REWARD RATIO GATE)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::ConflictEliminated) {
            "TIER 2 (ARBITER CONFLICT DEADLOCK)"
        } else if decision.auction_ledger.iter().any(|c| matches!(c.status, AuctionStatus::RegimeIneligible(_))) {
            "TIER 1.5 (STRUCTURAL ELIGIBILITY ROUTING)"
        } else {
            "ARBITER AUCTION FILTER"
        };

        let market_natr_pct = sensors.natr.get(i).copied().unwrap_or(0.0);
        let atr_sl = sensors.atr_sl.get(i).copied().unwrap_or(0.0);
        let micro_natr_pct = if price.is_finite() && price > 0.0 && atr_sl.is_finite() {
            (atr_sl / price) * 100.0
        } else {
            0.0
        };

        let mut lines = Vec::new();
        lines.push("╔═══════════════════════════════════════════════════════════════════════════════════════════════════════╗".to_string());
        lines.push("║ 🛡️ QUANT DECISION TELEMETRY: ORDER DEFENSE VETO                                                      ║".to_string());
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push(format!(
            "║ Bar: {:<6} | Time: {:<19} | Veto Tier: {:<45} ║",
            i, time_str, veto_tier_str
        ));

        if let Some(gate_veto) = decision.gate_veto {
            let veto_info = format!(
                "GATEKEEPER VETO: {:<18} | Chaos: {:.3} | NATR: {:.2}% | NATR_Micro: {:.2}%",
                gate_veto.as_str(), decision.chaos_val, market_natr_pct, micro_natr_pct
            );
            lines.push(format!("║ 🛑 {:<97} ║", veto_info));
        }

        let regime_str = decision.gate_eval.regime.as_str();
        let eligible_str =
            format_eligible_scanners_masked(decision.gate_eval.regime, decision.active_scanners);
        let regime_info = format!("Macro Regime: {:<17} | Eligible: {:<40}", regime_str, eligible_str);
        lines.push(format!("║ 🧭 {:<97} ║", regime_info));

        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ ⚖️ VETOED CANDIDATES & AUCTION LEDGER:                                                                ║".to_string());
        Self::push_auction_ledger(&mut lines, decision);

        let lev_tag = format!("Lev: {:.0}x", leverage);
        Self::push_sensors_and_matrix(&mut lines, tick, sensors, matrix, price, &lev_tag, None);
        lines.push("╚═══════════════════════════════════════════════════════════════════════════════════════════════════════╝".to_string());

        lines.join("\n")
    }
}

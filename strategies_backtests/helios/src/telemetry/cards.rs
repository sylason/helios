// strategies_backtests/helios/src/telemetry/cards.rs

//! # 🎴 Decision & Defense Telemetry Cards Formatter
//!
//! Mô-đun chuyên biệt định dạng các thẻ kiểm toán quyết định (Audit Cards):
//! 1. `format_approved_card`: Thẻ xanh khi lệnh được Arbiter & Risk Manager phê duyệt.
//! 2. `format_veto_card`: Thẻ đỏ cảnh báo khi proposal bị Ma Trận Phòng Thủ Vốn (Tầng 1 hoặc Tầng 3) VETO.
//!
//! Tách biệt 100% tầng trình diễn (Presentation Layer) khỏi tầng logic chiến lược (Domain Core).

use ferro_trade::strategy::TickContext;
use crate::arbiter::{ArbiterDecision, AuctionStatus, SignalType};
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;

pub struct DecisionCardFormatter;

impl DecisionCardFormatter {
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
        let time_str = tick
            .data_view
            .raw_cache()
            .datetime
            .get(i)
            .and_then(|ts| {
                let secs = ts / 1_000_000_000;
                let nsecs = (ts % 1_000_000_000) as u32;
                chrono::DateTime::from_timestamp(secs, nsecs)
            })
            .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_else(|| format!("Bar #{}", i));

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

        let sl_dist_pct = if is_long {
            (initial_sl - price) / price * 100.0
        } else {
            (price - initial_sl) / price * 100.0
        };
        let sl_roe_pct = sl_dist_pct * leverage;

        let tp_str = decision
            .final_tp
            .map(|tp| {
                let dist = if is_long {
                    (tp - price) / price * 100.0
                } else {
                    (price - tp) / price * 100.0
                };
                format!("{:.2} ({:+.2}%)", tp, dist)
            })
            .unwrap_or_else(|| "Dynamic / Structural KAMA TP".to_string());

        let notional_usd = tick.equity * size * leverage;

        // Sensors snapshot
        let high = tick.highs()[i];
        let low = tick.lows()[i];
        let candle_range = high - low;
        let clv = if candle_range.is_finite() && candle_range > 0.0 {
            (2.0 * price - high - low) / candle_range
        } else {
            0.0
        };

        let price_z = sensors.z_score.get(i).copied().unwrap_or(0.0);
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

        // Matrix snapshot
        let dir_force_atr = matrix.directional_force_or(i, sensors);
        let squeeze_intensity = matrix.squeeze_intensity.get(i).copied().unwrap_or(0.0);
        let trend_strength = sensors
            .adx
            .get(i)
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v / 100.0).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let chaos_index = matrix.chaos_index.get(i).copied().unwrap_or(0.0);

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

        for candidate in &decision.auction_ledger {
            let tag = match candidate.status {
                AuctionStatus::Won => "🏆 [WON]          ",
                AuctionStatus::RunnerUp => "🥈 [RUNNER-UP]    ",
                AuctionStatus::LowConfidence => "❌ [LOW-CONF]     ",
                AuctionStatus::ConflictEliminated => "⚔️ [CONFLICT-FLAT]",
                AuctionStatus::StructuralRiskVeto => "🛑 [RISK-VETO]    ",
                AuctionStatus::LiquidationRiskVeto => "💀 [LIQ-VETO]     ",
                AuctionStatus::FrictionalHurdleVeto => "💰 [FRICTION-VETO]",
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

        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 📊 SENSORS SNAPSHOT:                                                                                  ║".to_string());
        let sensor_l1 = format!(
            "Price: {:.2} | Price_Z: {:+.2} | Vol_Z: {:+.2} | Flow: {} | CLV: {:+.2}",
            price, price_z, vol_z, flow_str, clv
        );
        let sensor_l2 = format!(
            "NATR (Regime): {:.2}% | NATR_Micro: {:.2}% | ATR_SL: {:.4}",
            market_natr_pct, micro_natr_pct, atr_sl
        );
        lines.push(format!("║   {:<99} ║", sensor_l1));
        lines.push(format!("║   {:<99} ║", sensor_l2));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 🧭 MATRIX STATE:                                                                                      ║".to_string());
        lines.push(format!(
            "║   Dir_Force_ATR: {:+.2}  | Squeeze: {:.2} | Trend_Str: {:.2} | Chaos_Idx: {:.2}                      ║",
            dir_force_atr, squeeze_intensity, trend_strength, chaos_index
        ));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 🛡️ RISK PARAMETERS:                                                                                   ║".to_string());
        
        let sl_line = if let Some(note) = sl_clamped_note {
            format!(
                "║   Entry: {:.2} | Initial SL: {:.2} ({:+.2}% / ROE: {:+.1}%) [{:<20}]      ║",
                price, initial_sl, sl_dist_pct, sl_roe_pct, note
            )
        } else {
            format!(
                "║   Entry: {:.2} | Initial SL: {:.2} ({:+.2}% / ROE: {:+.1}%) | Dynamic TP: {:<27} ║",
                price, initial_sl, sl_dist_pct, sl_roe_pct, tp_str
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

    /// Định dạng thẻ đỏ cảnh báo khi proposal bị Ma Trận Phòng Thủ Vốn VETO (ORDER DEFENSE VETO)
    pub fn format_veto_card(
        tick: &TickContext,
        sensors: &HeliosSensors,
        matrix: &MarketMatrixV3,
        decision: &ArbiterDecision,
        price: f64,
        leverage: f64,
    ) -> String {
        let i = tick.i;
        let time_str = tick
            .data_view
            .raw_cache()
            .datetime
            .get(i)
            .and_then(|ts| {
                let secs = ts / 1_000_000_000;
                let nsecs = (ts % 1_000_000_000) as u32;
                chrono::DateTime::from_timestamp(secs, nsecs)
            })
            .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_else(|| format!("Bar #{}", i));

        let veto_tier_str = if decision.gate_veto.is_some() {
            "TIER 1 (REGIME GATEKEEPER)"
        } else if decision.auction_ledger.iter().any(|c| matches!(c.status, AuctionStatus::RegimeIneligible(_))) {
            "TIER 1.5 (STRUCTURAL ELIGIBILITY ROUTING)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::FrictionalHurdleVeto) {
            "TIER 2.5 (EV FRICTION HURDLE GATE)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::LiquidationRiskVeto) {
            "TIER 3 (LIQUIDATION GUARD)"
        } else if decision.auction_ledger.iter().any(|c| c.status == AuctionStatus::StructuralRiskVeto) {
            "TIER 3 (SNIPER ENTRY GUARD)"
        } else {
            "ARBITER AUCTION FILTER"
        };

        // Sensors snapshot
        let price_z = sensors.z_score.get(i).copied().unwrap_or(0.0);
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

        // Matrix snapshot
        let dir_force_atr = matrix.directional_force_or(i, sensors);
        let squeeze_intensity = matrix.squeeze_intensity.get(i).copied().unwrap_or(0.0);
        let trend_strength = sensors
            .adx
            .get(i)
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v / 100.0).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let chaos_index = matrix.chaos_index.get(i).copied().unwrap_or(0.0);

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
        let eligible_str = match decision.gate_eval.regime {
            crate::gatekeeper::MarketRegime::Trending => "[TrendPB, MomIGN]",
            crate::gatekeeper::MarketRegime::RangeBound => "[RangeOsc, ClimaxRev, AbsScout, MomIGN]",
            _ => "[] (All Blocked)",
        };
        let regime_info = format!("Macro Regime: {:<17} | Eligible: {:<40}", regime_str, eligible_str);
        lines.push(format!("║ 🧭 {:<97} ║", regime_info));

        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ ⚖️ VETOED CANDIDATES & AUCTION LEDGER:                                                                ║".to_string());

        for candidate in &decision.auction_ledger {
            let tag = match candidate.status {
                AuctionStatus::Won => "🏆 [WON]          ",
                AuctionStatus::RunnerUp => "🥈 [RUNNER-UP]    ",
                AuctionStatus::LowConfidence => "❌ [LOW-CONF]     ",
                AuctionStatus::ConflictEliminated => "⚔️ [CONFLICT-FLAT]",
                AuctionStatus::StructuralRiskVeto => "🛑 [RISK-VETO]    ",
                AuctionStatus::LiquidationRiskVeto => "💀 [LIQ-VETO]     ",
                AuctionStatus::FrictionalHurdleVeto => "💰 [FRICTION-VETO]",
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

        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 📊 SENSORS SNAPSHOT:                                                                                  ║".to_string());
        let sensor_l1 = format!(
            "Price: {:.2} | Price_Z: {:+.2} | Vol_Z: {:+.2} | Flow: {} | Lev: {:.0}x",
            price, price_z, vol_z, flow_str, leverage
        );
        let sensor_l2 = format!(
            "NATR (Regime): {:.2}% | NATR_Micro: {:.2}% | ATR_SL: {:.4}",
            market_natr_pct, micro_natr_pct, atr_sl
        );
        lines.push(format!("║   {:<99} ║", sensor_l1));
        lines.push(format!("║   {:<99} ║", sensor_l2));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 🧭 MATRIX STATE:                                                                                      ║".to_string());
        lines.push(format!(
            "║   Dir_Force_ATR: {:+.2}  | Squeeze: {:.2} | Trend_Str: {:.2} | Chaos_Idx: {:.2}                         ║",
            dir_force_atr, squeeze_intensity, trend_strength, chaos_index
        ));
        lines.push("╚═══════════════════════════════════════════════════════════════════════════════════════════════════════╝".to_string());

        lines.join("\n")
    }
}
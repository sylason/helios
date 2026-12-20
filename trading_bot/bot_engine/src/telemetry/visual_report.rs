// trading_bot/bot_engine/src/telemetry/visual_report.rs
//
// 📊 ZERO-DEPENDENCY INTERACTIVE OOS VISUAL REPORT GENERATOR
// Renders TradingView Lightweight Charts (v4.2) canvas 60fps HTML report.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::execution::paper_trader::{ExitReason, PaperTradeRecord, PositionType, SlTrajectoryPoint};
use crate::models::models::Candle;
use helios::telemetry::ActiveDnaField;

#[derive(Debug, Clone, Default)]
pub struct VisualReportTelemetry<'a> {
    pub sl_trajectory: &'a [SlTrajectoryPoint],
    pub active_dna_fields: &'a [ActiveDnaField],
    pub reopt_dna_history: &'a [(i64, String, Vec<ActiveDnaField>)],
}

fn html_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatekeeperZoneInput {
    pub start_bar: usize,
    pub end_bar: usize,
    pub start_ts: i64,
    pub end_ts: i64,
    pub reason: String,
    #[serde(default)]
    pub value: Option<f64>,
}

pub struct VisualReportGenerator;

impl VisualReportGenerator {
    /// Độ chính xác thập phân thích ứng theo biên độ giá tài sản (BTC -> Altcoin/Forex -> Memecoin < 1e-5)
    pub fn adaptive_price_precision(ref_price: f64) -> usize {
        let p = ref_price.abs();
        if !p.is_finite() || p == 0.0 || p >= 100.0 {
            2
        } else if p >= 10.0 {
            3
        } else if p >= 0.01 {
            5
        } else if p >= 1e-5 {
            8
        } else {
            10
        }
    }

    pub fn generate(
        symbol: &str,
        candles: &[Candle],
        trades: &[PaperTradeRecord],
        reopt_events: &[(i64, String)],
        zones_json: Option<&str>,
        initial_cash: f64,
        output_dir: &str,
    ) -> Result<String, std::io::Error> {
        Self::generate_with_telemetry(
            symbol,
            candles,
            trades,
            reopt_events,
            zones_json,
            initial_cash,
            output_dir,
            &VisualReportTelemetry::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn generate_with_telemetry(
        symbol: &str,
        candles: &[Candle],
        trades: &[PaperTradeRecord],
        reopt_events: &[(i64, String)],
        zones_json: Option<&str>,
        initial_cash: f64,
        output_dir: &str,
        telemetry: &VisualReportTelemetry<'_>,
    ) -> Result<String, std::io::Error> {
        if candles.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Candles slice is empty, cannot generate report",
            ));
        }

        let ref_price = candles
            .iter()
            .find(|c| c.close.is_finite() && c.close > 0.0)
            .map(|c| c.close)
            .unwrap_or(100.0);
        let price_prec = Self::adaptive_price_precision(ref_price);
        let min_move_val = 10_f64.powi(-(price_prec as i32));
        let min_move_str = format!("{:.prec$}", min_move_val, prec = price_prec);

        // 1. Phân tích vùng bảo vệ từ JSON
        let zones: Vec<GatekeeperZoneInput> = zones_json
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default();

        let flatline_zones_count = zones
            .iter()
            .filter(|z| z.reason.contains("Flatline") || z.reason.contains("FLATLINE"))
            .count();
        let flash_crash_zones_count = zones
            .iter()
            .filter(|z| z.reason.contains("FlashCrash") || z.reason.contains("FLASH_CRASH"))
            .count();

        // 2. Thống kê số liệu tài khoản & giao dịch
        let final_equity = trades.last().map(|t| t.equity_after).unwrap_or(initial_cash);
        let net_pnl = final_equity - initial_cash;
        let return_pct = (net_pnl / initial_cash.max(1e-5)) * 100.0;
        let total_trades = trades.len();
        let winning_trades = trades.iter().filter(|t| t.net_pnl > 0.0).count();
        let losing_trades = trades.iter().filter(|t| t.net_pnl <= 0.0).count();
        let win_rate = if total_trades > 0 {
            (winning_trades as f64 / total_trades as f64) * 100.0
        } else {
            0.0
        };

        let start_time_str = Utc
            .timestamp_millis_opt(candles.first().unwrap().timestamp)
            .unwrap()
            .format("%Y-%m-%d %H:%M UTC")
            .to_string();
        let end_time_str = Utc
            .timestamp_millis_opt(candles.last().unwrap().timestamp)
            .unwrap()
            .format("%Y-%m-%d %H:%M UTC")
            .to_string();

        // 3. Chuẩn bị dữ liệu Candlestick (Lightweight Charts format - Adaptive Price Precision)
        let mut candle_data_json = String::with_capacity(candles.len() * 80);
        candle_data_json.push('[');
        for (idx, c) in candles.iter().enumerate() {
            if idx > 0 {
                candle_data_json.push(',');
            }
            candle_data_json.push_str(&format!(
                "{{\"time\":{},\"open\":{:.prec$},\"high\":{:.prec$},\"low\":{:.prec$},\"close\":{:.prec$}}}",
                c.timestamp / 1000,
                c.open,
                c.high,
                c.low,
                c.close,
                prec = price_prec
            ));
        }
        candle_data_json.push(']');

        // 4. Chuẩn bị Volume Data
        let mut volume_data_json = String::with_capacity(candles.len() * 75);
        volume_data_json.push('[');
        for (idx, c) in candles.iter().enumerate() {
            if idx > 0 {
                volume_data_json.push(',');
            }
            let color = if c.close >= c.open {
                "rgba(8, 153, 129, 0.35)"
            } else {
                "rgba(242, 54, 69, 0.35)"
            };
            volume_data_json.push_str(&format!(
                "{{\"time\":{},\"value\":{:.2},\"color\":\"{}\"}}",
                c.timestamp / 1000,
                c.volume,
                color
            ));
        }
        volume_data_json.push(']');

        // 5. Chuẩn bị Markers (Entry / Exit / Re-Opt)
        #[derive(Serialize)]
        struct ChartMarker {
            time: i64,
            position: &'static str,
            color: &'static str,
            shape: &'static str,
            text: String,
        }

        let mut markers: Vec<ChartMarker> = Vec::with_capacity(trades.len() * 2 + reopt_events.len());

        for t in trades {
            let is_long = t.pos_type == PositionType::Long;
            let side_str = if is_long { "LONG" } else { "SHORT" };
            let playbook_tag = t.opening_playbook_tag.as_deref().unwrap_or("STD");

            // Entry marker
            markers.push(ChartMarker {
                time: t.entry_timestamp / 1000,
                position: if is_long { "belowBar" } else { "aboveBar" },
                color: if is_long { "#089981" } else { "#f23645" },
                shape: if is_long { "arrowUp" } else { "arrowDown" },
                text: format!("#{}: {} @ {:.prec$} [{}]", t.id, side_str, t.entry_price, playbook_tag, prec = price_prec),
            });

            // Exit marker
            let exit_color = if t.net_pnl > 0.0 {
                "#22c55e"
            } else if t.exit_reason == ExitReason::HardStopLoss {
                "#ef4444"
            } else {
                "#f59e0b"
            };

            markers.push(ChartMarker {
                time: t.exit_timestamp / 1000,
                position: if is_long { "aboveBar" } else { "belowBar" },
                color: exit_color,
                shape: "circle",
                text: format!(
                    "#{}: Exit {:.prec$} ({:+.2}%) [{}]",
                    t.id,
                    t.exit_price,
                    t.pnl_pct,
                    t.exit_reason.as_str(),
                    prec = price_prec
                ),
            });
        }

        for (ts, label) in reopt_events {
            markers.push(ChartMarker {
                time: ts / 1000,
                position: "aboveBar",
                color: "#3b82f6",
                shape: "square",
                text: label.clone(),
            });
        }

        markers.sort_by_key(|m| m.time);
        let markers_json = serde_json::to_string(&markers).unwrap_or_else(|_| "[]".to_string());

        // 6. Chuẩn bị Regime Shading Data (Lớp Nền toàn chiều cao) & 5 Làn Nested-In Scanner Ribbons (Sparse)
        // Dùng thuật toán gán theo mảng chỉ số O(N + Z) thay vì quét lồng O(N * Z).
        let n_bars = candles.len();
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum BgKind {
            None,
            FlashCrash,
            Chaos,
            Flatline,
            Anomaly,
            Trending,
            RangeBound,
            Neutral,
        }
        impl BgKind {
            fn priority(self) -> u8 {
                match self {
                    BgKind::FlashCrash => 6,
                    BgKind::Chaos => 5,
                    BgKind::Flatline => 4,
                    BgKind::Anomaly => 3,
                    BgKind::Trending | BgKind::RangeBound => 2,
                    BgKind::Neutral => 1,
                    BgKind::None => 0,
                }
            }
        }

        let mut bg_kinds = vec![BgKind::None; n_bars];
        let mut dir_states = vec![0i8; n_bars];
        let mut dir_line_vals = vec![f64::NAN; n_bars];
        let mut scanner_active_bars: [Vec<bool>; 5] = [
            vec![false; n_bars],
            vec![false; n_bars],
            vec![false; n_bars],
            vec![false; n_bars],
            vec![false; n_bars],
        ];

        for z in &zones {
            let start_idx = candles.partition_point(|c| c.timestamp < z.start_ts);
            let end_idx = candles.partition_point(|c| c.timestamp <= z.end_ts);
            if start_idx >= end_idx || start_idx >= n_bars {
                continue;
            }
            let r = z.reason.as_str();
            if let Some(s_idx) = if r == "SCANNER_MOMENTUM_IGN" {
                Some(0)
            } else if r == "SCANNER_TREND_PB" {
                Some(1)
            } else if r == "SCANNER_RANGE_OSC" {
                Some(2)
            } else if r == "SCANNER_ABSORPTION" {
                Some(3)
            } else if r == "SCANNER_REVERSAL" {
                Some(4)
            } else {
                None
            } {
                for flag in &mut scanner_active_bars[s_idx][start_idx..end_idx] {
                    *flag = true;
                }
                continue;
            }

            // Direction bias độc lập (vẽ bằng 2 đường SuperTrend, KHÔNG trộn vào màu nền Regime)
            if r == "DIR_LINE" {
                if let Some(v) = z.value.filter(|v| v.is_finite()) {
                    for slot in &mut dir_line_vals[start_idx..end_idx] {
                        *slot = v;
                    }
                }
                continue;
            }
            if r == "DIR_BULL" {
                for d in &mut dir_states[start_idx..end_idx] {
                    *d = 1;
                }
                continue;
            } else if r == "DIR_BEAR" {
                for d in &mut dir_states[start_idx..end_idx] {
                    *d = -1;
                }
                continue;
            }

            let kind = if r.contains("FlashCrash") || r.contains("FLASH_CRASH") {
                BgKind::FlashCrash
            } else if r.contains("Chaos") || r.contains("CHAOS") {
                BgKind::Chaos
            } else if r.contains("Flatline") || r.contains("FLATLINE") {
                BgKind::Flatline
            } else if r.contains("Anomaly") || r.contains("ANOMALY") {
                BgKind::Anomaly
            } else if r == "REGIME_TRENDING_BULL" {
                for d in &mut dir_states[start_idx..end_idx] {
                    *d = 1;
                }
                BgKind::Trending
            } else if r == "REGIME_TRENDING_BEAR" {
                for d in &mut dir_states[start_idx..end_idx] {
                    *d = -1;
                }
                BgKind::Trending
            } else if r == "REGIME_TRENDING" {
                BgKind::Trending
            } else if r == "REGIME_RANGE_BOUND" {
                BgKind::RangeBound
            } else if r == "REGIME_NEUTRAL" {
                BgKind::Neutral
            } else {
                BgKind::None
            };

            if kind != BgKind::None {
                for slot in &mut bg_kinds[start_idx..end_idx] {
                    if kind.priority() >= slot.priority() {
                        *slot = kind;
                    }
                }
            }
        }

        let mut regime_data_json = String::with_capacity(n_bars * 65);
        regime_data_json.push('[');
        let mut flatline_bar_count = 0usize;
        let mut chaos_bar_count = 0usize;
        let mut flash_crash_bar_count = 0usize;
        let mut anomaly_bar_count = 0usize;
        let mut trending_bar_count = 0usize;
        let mut range_bound_bar_count = 0usize;
        let mut neutral_bar_count = 0usize;
        let mut dir_bull_bar_count = 0usize;
        let mut dir_bear_bar_count = 0usize;

        for (idx, c) in candles.iter().enumerate() {
            if idx > 0 {
                regime_data_json.push(',');
            }
            let (val, color) = match bg_kinds[idx] {
                BgKind::FlashCrash => {
                    flash_crash_bar_count += 1;
                    (1, "rgba(245, 158, 11, 0.30)")
                }
                BgKind::Chaos => {
                    chaos_bar_count += 1;
                    (1, "rgba(249, 115, 22, 0.30)")
                }
                BgKind::Flatline => {
                    flatline_bar_count += 1;
                    (1, "rgba(30, 41, 59, 0.45)")
                }
                BgKind::Anomaly => {
                    anomaly_bar_count += 1;
                    (1, "rgba(168, 85, 247, 0.30)")
                }
                BgKind::Trending => {
                    trending_bar_count += 1;
                    (1, "rgba(124, 58, 237, 0.20)")
                }
                BgKind::RangeBound => {
                    range_bound_bar_count += 1;
                    (1, "rgba(14, 165, 233, 0.18)")
                }
                BgKind::Neutral => {
                    neutral_bar_count += 1;
                    (1, "rgba(100, 116, 139, 0.18)")
                }
                BgKind::None => (0, "transparent"),
            };
            regime_data_json.push_str(&format!(
                "{{\"time\":{},\"value\":{},\"color\":\"{}\"}}",
                c.timestamp / 1000,
                val,
                color
            ));
        }
        regime_data_json.push(']');

        // 6a. Hai đường Direction Bias kiểu SuperTrend (Xanh #22c55e dưới nến = Bull, Đỏ #f43f5e trên nến = Bear)
        let mut dir_bull_json = String::with_capacity(n_bars * 28);
        let mut dir_bear_json = String::with_capacity(n_bars * 28);
        dir_bull_json.push('[');
        dir_bear_json.push('[');
        let mut atr_acc = 0.0f64;
        const DIR_ATR_ALPHA: f64 = 2.0 / 15.0; // EMA-14 True Range cục bộ để ôm nến mượt, không kéo giãn trục giá
        for (idx, c) in candles.iter().enumerate() {
            let prev_close = if idx > 0 { candles[idx - 1].close } else { c.open };
            let tr = (c.high - c.low)
                .max((c.high - prev_close).abs())
                .max((c.low - prev_close).abs());
            atr_acc = if idx == 0 {
                tr
            } else {
                DIR_ATR_ALPHA * tr + (1.0 - DIR_ATR_ALPHA) * atr_acc
            };
            let band = (atr_acc * 1.2).max(c.close.abs() * 0.0004);
            let t_sec = c.timestamp / 1000;
            if idx > 0 {
                dir_bull_json.push(',');
                dir_bear_json.push(',');
            }
            match dir_states[idx] {
                1 => {
                    dir_bull_bar_count += 1;
                    let y = if dir_line_vals[idx].is_finite() {
                        dir_line_vals[idx]
                    } else {
                        c.low - band
                    };
                    dir_bull_json.push_str(&format!(
                        "{{\"time\":{},\"value\":{:.prec$}}}",
                        t_sec,
                        y,
                        prec = price_prec
                    ));
                    dir_bear_json.push_str(&format!("{{\"time\":{}}}", t_sec));
                }
                -1 => {
                    dir_bear_bar_count += 1;
                    let y = if dir_line_vals[idx].is_finite() {
                        dir_line_vals[idx]
                    } else {
                        c.high + band
                    };
                    dir_bull_json.push_str(&format!("{{\"time\":{}}}", t_sec));
                    dir_bear_json.push_str(&format!(
                        "{{\"time\":{},\"value\":{:.prec$}}}",
                        t_sec,
                        y,
                        prec = price_prec
                    ));
                }
                _ => {
                    dir_bull_json.push_str(&format!("{{\"time\":{}}}", t_sec));
                    dir_bear_json.push_str(&format!("{{\"time\":{}}}", t_sec));
                }
            }
        }
        dir_bull_json.push(']');
        dir_bear_json.push(']');

        let build_sparse_ribbon_json = |flags: &[bool]| -> String {
            let mut s = String::from("[");
            let mut first = true;
            for (idx, c) in candles.iter().enumerate() {
                if flags[idx] {
                    if !first {
                        s.push(',');
                    }
                    first = false;
                    s.push_str(&format!("{{\"time\":{},\"value\":1}}", c.timestamp / 1000));
                }
            }
            s.push(']');
            s
        };
        let mom_ribbon_json = build_sparse_ribbon_json(&scanner_active_bars[0]);
        let trend_pb_ribbon_json = build_sparse_ribbon_json(&scanner_active_bars[1]);
        let range_ribbon_json = build_sparse_ribbon_json(&scanner_active_bars[2]);
        let abs_ribbon_json = build_sparse_ribbon_json(&scanner_active_bars[3]);
        let rev_ribbon_json = build_sparse_ribbon_json(&scanner_active_bars[4]);

        // 6b. Chuẩn bị Quỹ Đạo Trailing SL kiểu SuperTrend (2 đường rời rạc Long Xanh / Short Đỏ)
        let first_ts_sec = candles.first().map(|c| c.timestamp / 1000).unwrap_or(i64::MIN);
        let last_ts_sec = candles.last().map(|c| c.timestamp / 1000).unwrap_or(i64::MAX);
        let mut tsl_long_entries: Vec<String> = Vec::with_capacity(telemetry.sl_trajectory.len());
        let mut tsl_short_entries: Vec<String> = Vec::with_capacity(telemetry.sl_trajectory.len());
        let mut prev_sl_time_sec: Option<i64> = None;

        for pt in telemetry.sl_trajectory {
            let t_sec = pt.timestamp / 1000;
            if t_sec < first_ts_sec || t_sec > last_ts_sec {
                continue;
            }
            let valid_sl = pt.sl_price.filter(|sl| sl.is_finite() && *sl > 0.0);
            let long_item = match (pt.pos_type, valid_sl) {
                (PositionType::Long, Some(sl)) => format!("{{\"time\":{},\"value\":{:.prec$}}}", t_sec, sl, prec = price_prec),
                _ => format!("{{\"time\":{}}}", t_sec),
            };
            let short_item = match (pt.pos_type, valid_sl) {
                (PositionType::Short, Some(sl)) => format!("{{\"time\":{},\"value\":{:.prec$}}}", t_sec, sl, prec = price_prec),
                _ => format!("{{\"time\":{}}}", t_sec),
            };
            if prev_sl_time_sec == Some(t_sec) {
                if let Some(last) = tsl_long_entries.last_mut() {
                    *last = long_item;
                }
                if let Some(last) = tsl_short_entries.last_mut() {
                    *last = short_item;
                }
            } else {
                prev_sl_time_sec = Some(t_sec);
                tsl_long_entries.push(long_item);
                tsl_short_entries.push(short_item);
            }
        }
        let tsl_long_json = format!("[{}]", tsl_long_entries.join(","));
        let tsl_short_json = format!("[{}]", tsl_short_entries.join(","));

        // 6c. Chuẩn bị Khối HTML Active DNA & Lịch sử Re-Opt DNA (Auto-rendered)
        let active_dna_section_html = if telemetry.active_dna_fields.is_empty() && telemetry.reopt_dna_history.is_empty() {
            String::new()
        } else {
            let mut active_cards = String::new();
            for field in telemetry.active_dna_fields {
                active_cards.push_str(&format!(
                    "<div class=\"dna-chip\"><span class=\"dna-k\">{}</span><span class=\"dna-v\">{}</span></div>",
                    html_escape(&field.key),
                    html_escape(&field.value)
                ));
            }
            let mut history_rows = String::new();
            for (ts_ms, label, fields) in telemetry.reopt_dna_history {
                let ts_str = Utc
                    .timestamp_millis_opt(*ts_ms)
                    .single()
                    .map(|dt| dt.format("%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| ts_ms.to_string());
                let kv_list: Vec<String> = fields
                    .iter()
                    .map(|f| format!("<code>{}={}</code>", html_escape(&f.key), html_escape(&f.value)))
                    .collect();
                history_rows.push_str(&format!(
                    "<tr><td>{}</td><td><b>{}</b></td><td class=\"dna-hist-vals\">{}</td></tr>\n",
                    ts_str,
                    html_escape(label),
                    kv_list.join(" ")
                ));
            }
            format!(
                "<div class=\"table-box\" style=\"margin-bottom:20px;\">\n\
                    <div class=\"chart-title\"><span>🧬 ACTIVE CHAMPION DNA ({} GENES) &amp; RE-OPT HISTORY</span></div>\n\
                    <div class=\"dna-grid\">{}</div>\n\
                    {}\n\
                </div>",
                telemetry.active_dna_fields.len(),
                if active_cards.is_empty() {
                    "<span class=\"meta\">Không có Active DNA cuối phiên.</span>".to_string()
                } else {
                    active_cards
                },
                if history_rows.is_empty() {
                    String::new()
                } else {
                    format!(
                        "<details style=\"margin-top:12px;\"><summary style=\"cursor:pointer;color:#38bdf8;font-size:13px;font-weight:600;\">Xem lịch sử DNA qua {} chu kỳ Re-Opt / Kích hoạt</summary>\n\
                        <table style=\"margin-top:8px;\"><thead><tr><th>Time UTC</th><th>Event</th><th>Active Parameters</th></tr></thead><tbody>{}</tbody></table></details>",
                        telemetry.reopt_dna_history.len(),
                        history_rows
                    )
                }
            )
        };

        // 7. Chuẩn bị Equity Curve (Step-wise qua từng trade)
        #[derive(Serialize)]
        struct EquityPoint {
            time: i64,
            value: f64,
        }
        let mut equity_points: Vec<EquityPoint> = Vec::with_capacity(trades.len() + 2);
        equity_points.push(EquityPoint {
            time: candles.first().unwrap().timestamp / 1000,
            value: initial_cash,
        });

        for t in trades {
            equity_points.push(EquityPoint {
                time: t.exit_timestamp / 1000,
                value: t.equity_after,
            });
        }

        if let Some(last_c) = candles.last() {
            let last_t = last_c.timestamp / 1000;
            if equity_points.last().map(|p| p.time).unwrap_or(0) < last_t {
                equity_points.push(EquityPoint {
                    time: last_t,
                    value: final_equity,
                });
            }
        }
        let equity_data_json = serde_json::to_string(&equity_points).unwrap_or_else(|_| "[]".to_string());

        // 8. Chuẩn bị Trade Ledger Table rows
        let mut table_rows_html = String::new();
        for t in trades {
            let is_win = t.net_pnl > 0.0;
            let badge_class = if is_win { "badge-win" } else { "badge-loss" };
            let entry_time = Utc
                .timestamp_millis_opt(t.entry_timestamp)
                .unwrap()
                .format("%m-%d %H:%M")
                .to_string();
            let exit_time = Utc
                .timestamp_millis_opt(t.exit_timestamp)
                .unwrap()
                .format("%m-%d %H:%M")
                .to_string();
            let playbook_tag = t.opening_playbook_tag.as_deref().unwrap_or("STD");
            let side_str = if t.pos_type == PositionType::Long { "LONG" } else { "SHORT" };
            let side_color = if t.pos_type == PositionType::Long { "#089981" } else { "#f23645" };

            table_rows_html.push_str(&format!(
                "<tr onclick=\"zoomToTrade({}, {})\" style=\"cursor:pointer;\">\
                    <td><b>#{}</b></td>\
                    <td style=\"color:{};font-weight:bold;\">{}</td>\
                    <td><span class=\"playbook-tag\">{}</span></td>\
                    <td>{}</td>\
                    <td>${:.prec$}</td>\
                    <td>{}</td>\
                    <td>${:.prec$}</td>\
                    <td>{}</td>\
                    <td><code>{}</code></td>\
                    <td class=\"{}\">{:+.2} USD</td>\
                    <td class=\"{}\">{:+.2}%</td>\
                    <td class=\"val-positive\">{:+.1}%</td>\
                    <td class=\"val-negative\">{:+.1}%</td>\
                    <td><b>${:.2}</b></td>\
                </tr>\n",
                t.entry_timestamp / 1000,
                t.exit_timestamp / 1000,
                t.id,
                side_color,
                side_str,
                playbook_tag,
                entry_time,
                t.entry_price,
                exit_time,
                t.exit_price,
                t.bars_held,
                t.exit_reason.as_str(),
                badge_class,
                t.net_pnl,
                badge_class,
                t.pnl_pct,
                t.mfe_pct,
                t.mae_pct,
                t.equity_after,
                prec = price_prec
            ));
        }

        // 9. Lắp ráp toàn bộ HTML template hoàn chỉnh
        let html_content = format!(
r#"<!DOCTYPE html>
<html lang="vi">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Helios V3 OOS Telemetry Report - {symbol}</title>
    <script src="https://unpkg.com/lightweight-charts@4.2.0/dist/lightweight-charts.standalone.production.js"></script>
    <style>
        * {{ box-sizing: border-box; margin: 0; padding: 0; }}
        body {{
            background-color: #0f172a;
            color: #e2e8f0;
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif;
            padding: 20px;
        }}
        .header {{
            display: flex;
            justify-content: space-between;
            align-items: center;
            background: #1e293b;
            padding: 16px 24px;
            border-radius: 12px;
            border: 1px solid #334155;
            margin-bottom: 20px;
        }}
        .header h1 {{ font-size: 20px; font-weight: 700; color: #f8fafc; }}
        .header .meta {{ font-size: 13px; color: #94a3b8; margin-top: 4px; }}
        .badge-regime {{
            display: inline-flex;
            gap: 12px;
            align-items: center;
            font-size: 13px;
        }}
        .dot {{ width: 10px; height: 10px; border-radius: 50%; display: inline-block; margin-right: 4px; }}
        .dot-trending {{ background-color: #7c3aed; }}
        .dot-rangebound {{ background-color: #0ea5e9; }}
        .dot-neutral {{ background-color: #64748b; }}
        .dot-bull {{ background-color: #22c55e; }}
        .dot-bear {{ background-color: #f43f5e; }}
        .dna-grid {{
            display: grid;
            grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
            gap: 8px;
        }}
        .dna-chip {{
            background: #0f172a;
            border: 1px solid #334155;
            border-radius: 6px;
            padding: 6px 10px;
            display: flex;
            justify-content: space-between;
            gap: 8px;
            font-size: 12px;
        }}
        .dna-k {{ color: #94a3b8; word-break: break-all; }}
        .dna-v {{ color: #38bdf8; font-weight: 700; white-space: nowrap; }}
        .dna-hist-vals {{ font-size: 11px; line-height: 1.6; }}
        .dna-hist-vals code {{ background: #0f172a; padding: 1px 4px; border-radius: 3px; color: #cbd5e1; }}
        .dot-flatline {{ background-color: #1e293b; border: 1px solid #64748b; }}
        .dot-chaos {{ background-color: #f97316; }}
        .dot-flashcrash {{ background-color: #f59e0b; }}
        .dot-anomaly {{ background-color: #a855f7; }}
        .dot-trade {{ background-color: #22c55e; }}
        .layer-toggles {{
            display: flex;
            flex-wrap: wrap;
            gap: 14px;
            align-items: center;
            font-size: 12px;
            color: #cbd5e1;
            margin-bottom: 10px;
            padding: 8px 12px;
            background: #0f172a;
            border-radius: 8px;
            border: 1px solid #334155;
        }}
        .layer-toggles label {{
            display: inline-flex;
            align-items: center;
            gap: 5px;
            cursor: pointer;
            user-select: none;
        }}

        .stats-grid {{
            display: grid;
            grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
            gap: 12px;
            margin-bottom: 20px;
        }}
        .stat-card {{
            background: #1e293b;
            border: 1px solid #334155;
            padding: 14px 18px;
            border-radius: 10px;
        }}
        .stat-card .label {{ font-size: 12px; color: #94a3b8; text-transform: uppercase; font-weight: 600; }}
        .stat-card .value {{ font-size: 20px; font-weight: 700; margin-top: 4px; }}
        .val-positive {{ color: #22c55e; }}
        .val-negative {{ color: #ef4444; }}

        .chart-box {{
            background: #1e293b;
            border: 1px solid #334155;
            border-radius: 12px;
            padding: 16px;
            margin-bottom: 20px;
        }}
        .chart-title {{
            font-size: 14px;
            font-weight: 600;
            color: #cbd5e1;
            margin-bottom: 12px;
            display: flex;
            justify-content: space-between;
        }}
        #candlestickChart {{ height: 550px; width: 100%; }}
        #equityChart {{ height: 180px; width: 100%; margin-top: 10px; }}

        .table-box {{
            background: #1e293b;
            border: 1px solid #334155;
            border-radius: 12px;
            padding: 16px;
            overflow-x: auto;
        }}
        table {{
            width: 100%;
            border-collapse: collapse;
            font-size: 13px;
        }}
        th {{
            background: #0f172a;
            color: #94a3b8;
            text-align: left;
            padding: 10px 12px;
            font-weight: 600;
            border-bottom: 1px solid #334155;
        }}
        td {{
            padding: 10px 12px;
            border-bottom: 1px solid #334155;
        }}
        tr:hover td {{ background: #334155; }}
        .badge-win {{ color: #22c55e; font-weight: 700; }}
        .badge-loss {{ color: #ef4444; font-weight: 700; }}
        .playbook-tag {{
            background: #0284c7;
            color: #fff;
            padding: 2px 6px;
            border-radius: 4px;
            font-size: 11px;
            font-weight: 600;
        }}
    </style>
</head>
<body>
    <div class="header">
        <div>
            <h1>🛡️ HELIOS V3 QUANT EXECUTION AUDIT: OOS TELEMETRY REPORT</h1>
            <div class="meta">Asset: <b>{symbol}</b> | OOS Span: <b>{start_time_str}</b> &rarr; <b>{end_time_str}</b> | Bars: <b>{candles_len}</b></div>
        </div>
        <div class="badge-regime">
            <span><span class="dot dot-trending"></span>Trending ({trending_bar_count} bars / {trending_pct:.1}%)</span>
            <span><span class="dot dot-rangebound"></span>RangeBound ({range_bound_bar_count} bars / {range_bound_pct:.1}%)</span>
            <span><span class="dot dot-neutral"></span>Neutral ({neutral_bar_count} bars / {neutral_pct:.1}%)</span>
            <span><span class="dot dot-bull"></span>Dir Bull ({dir_bull_bar_count} bars / {dir_bull_pct:.1}%)</span>
            <span><span class="dot dot-bear"></span>Dir Bear ({dir_bear_bar_count} bars / {dir_bear_pct:.1}%)</span>
            <span><span class="dot dot-flashcrash"></span>FlashCrash Frozen ({flash_crash_bar_count} bars / {flash_crash_hours:.1}h)</span>
            <span><span class="dot dot-flatline"></span>Flatline Protected ({flatline_bar_count} bars / {flatline_hours:.1}h)</span>
            <span><span class="dot dot-chaos"></span>Chaos Whipsaw ({chaos_bar_count} bars / {chaos_hours:.1}h)</span>
            <span><span class="dot dot-anomaly"></span>Data Anomaly ({anomaly_bar_count} bars)</span>
            <span><span class="dot dot-trade"></span>Executed Trades ({total_trades})</span>
        </div>
    </div>

    <div class="stats-grid">
        <div class="stat-card">
            <div class="label">Initial Cash</div>
            <div class="value">${initial_cash:.2}</div>
        </div>
        <div class="stat-card">
            <div class="label">Final Equity</div>
            <div class="value">${final_equity:.2}</div>
        </div>
        <div class="stat-card">
            <div class="label">Net Realized PnL</div>
            <div class="value {pnl_class}">{net_pnl:+.2} USD ({return_pct:+.2}%)</div>
        </div>
        <div class="stat-card">
            <div class="label">Total Trades / Win Rate</div>
            <div class="value">{total_trades} ({win_rate:.1}%)</div>
        </div>
        <div class="stat-card">
            <div class="label">Win / Loss Count</div>
            <div class="value"><span class="val-positive">{winning_trades}W</span> / <span class="val-negative">{losing_trades}L</span></div>
        </div>
        <div class="stat-card">
            <div class="label">FlashCrash Protection</div>
            <div class="value">{flash_crash_bar_count} bars ({flash_crash_zones_count} zones)</div>
        </div>
        <div class="stat-card">
            <div class="label">Flatline Protection</div>
            <div class="value">{flatline_bar_count} bars ({flatline_zones_count} zones)</div>
        </div>
    </div>

    <div class="chart-box">
        <div class="chart-title">
            <span>📈 OOS CANDLESTICK CANVAS, REGIME SHADING & TRADE ORDERS</span>
            <span style="font-size:12px;color:#94a3b8;">Click vào dòng lệnh ở bảng bên dưới để Zoom nhanh đến lệnh</span>
        </div>
        <div class="layer-toggles">
            <span><b>Lớp màu:</b></span>
            <label><input type="checkbox" checked onchange="regimeSeries.applyOptions({{visible: this.checked}})"> Nền Regime (Tím=Trend, Lam=Range, Xám=Neutral, Cam=Chaos)</label>
            <label style="color:#22c55e;"><input type="checkbox" checked onchange="dirBullSeries.applyOptions({{visible: this.checked}}); dirBearSeries.applyOptions({{visible: this.checked}});"> Chiều Bull/Bear (SuperTrend nét liền)</label>
            <label style="color:#facc15;"><input type="checkbox" checked onchange="tslLongSeries.applyOptions({{visible: this.checked}}); tslShortSeries.applyOptions({{visible: this.checked}});"> Trailing SL (Vàng/Xanh dương nét đứt)</label>
            <label style="color:#38bdf8;"><input type="checkbox" checked onchange="momSeries.applyOptions({{visible: this.checked}})"> Momentum</label>
            <label style="color:#2dd4bf;"><input type="checkbox" checked onchange="tpbSeries.applyOptions({{visible: this.checked}})"> TrendPB</label>
            <label style="color:#f472b6;"><input type="checkbox" checked onchange="rngSeries.applyOptions({{visible: this.checked}})"> RangeOsc</label>
            <label style="color:#a3e635;"><input type="checkbox" checked onchange="absSeries.applyOptions({{visible: this.checked}})"> Absorption</label>
            <label style="color:#c084fc;"><input type="checkbox" checked onchange="revSeries.applyOptions({{visible: this.checked}})"> Reversal</label>
        </div>
        <div id="candlestickChart"></div>
        <div class="chart-title" style="margin-top:16px;">
            <span>💰 SUBPLOT: COMPOUNDING EQUITY CURVE (${initial_cash:.2} &rarr; ${final_equity:.2})</span>
        </div>
        <div id="equityChart"></div>
    </div>

    {active_dna_section_html}

    <div class="table-box">
        <div class="chart-title">📋 AUDITED TRADES LEDGER ({total_trades} TRADES)</div>
        <table>
            <thead>
                <tr>
                    <th>#ID</th>
                    <th>Type</th>
                    <th>Playbook</th>
                    <th>Entry Time</th>
                    <th>Entry Price</th>
                    <th>Exit Time</th>
                    <th>Exit Price</th>
                    <th>Bars Held</th>
                    <th>Exit Reason</th>
                    <th>Net PnL</th>
                    <th>ROE %</th>
                    <th>MFE %</th>
                    <th>MAE %</th>
                    <th>Equity After</th>
                </tr>
            </thead>
            <tbody>
                {table_rows_html}
            </tbody>
        </table>
    </div>

    <script>
        const candleData = {candle_data_json};
        const volumeData = {volume_data_json};
        const regimeData = {regime_data_json};
        const dirBullData = {dir_bull_json};
        const dirBearData = {dir_bear_json};
        const momRibbonData = {mom_ribbon_json};
        const tpbRibbonData = {trend_pb_ribbon_json};
        const rngRibbonData = {range_ribbon_json};
        const absRibbonData = {abs_ribbon_json};
        const revRibbonData = {rev_ribbon_json};
        const markersData = {markers_json};
        const tslLongData = {tsl_long_json};
        const tslShortData = {tsl_short_json};
        const equityData = {equity_data_json};

        // 1. Tạo Main Candlestick Chart
        const mainContainer = document.getElementById('candlestickChart');
        const mainChart = LightweightCharts.createChart(mainContainer, {{
            layout: {{
                background: {{ color: '#1e293b' }},
                textColor: '#94a3b8',
            }},
            grid: {{
                vertLines: {{ color: '#334155' }},
                horzLines: {{ color: '#334155' }},
            }},
            crosshair: {{
                mode: LightweightCharts.CrosshairMode.Normal,
            }},
            rightPriceScale: {{
                borderColor: '#334155',
            }},
            timeScale: {{
                borderColor: '#334155',
                timeVisible: true,
                secondsVisible: false,
            }},
        }});

        // Regime Shading Band (Background Histogram Overlay)
        const regimeSeries = mainChart.addHistogramSeries({{
            priceScaleId: 'regime_overlay',
            priceFormat: {{ type: 'custom', formatter: () => '' }},
        }});
        mainChart.priceScale('regime_overlay').applyOptions({{
            scaleMargins: {{ top: 0, bottom: 0 }},
            visible: false,
        }});
        regimeSeries.setData(regimeData);

        // 5 Làn Nested-In Scanner Ribbons (mảnh 4% ở đáy chart, không che nền Regime)
        function addRibbonSeries(id, color, topMargin, bottomMargin, data) {{
            const s = mainChart.addHistogramSeries({{
                priceScaleId: id,
                color: color,
                priceFormat: {{ type: 'custom', formatter: () => '' }},
            }});
            mainChart.priceScale(id).applyOptions({{
                scaleMargins: {{ top: topMargin, bottom: bottomMargin }},
                visible: false,
            }});
            s.setData(data);
            return s;
        }}
        const momSeries = addRibbonSeries('rib_mom', 'rgba(56, 189, 248, 0.85)', 0.78, 0.17, momRibbonData);
        const tpbSeries = addRibbonSeries('rib_tpb', 'rgba(45, 212, 191, 0.85)', 0.83, 0.12, tpbRibbonData);
        const rngSeries = addRibbonSeries('rib_rng', 'rgba(244, 114, 182, 0.85)', 0.88, 0.07, rngRibbonData);
        const absSeries = addRibbonSeries('rib_abs', 'rgba(163, 230, 53, 0.85)', 0.93, 0.03, absRibbonData);
        const revSeries = addRibbonSeries('rib_rev', 'rgba(192, 132, 252, 0.85)', 0.97, 0.00, revRibbonData);

        // Candlestick Series (Adaptive priceFormat cho mọi asset từ BTC -> Forex -> Memecoin)
        const candleSeries = mainChart.addCandlestickSeries({{
            upColor: '#089981',
            downColor: '#f23645',
            borderVisible: false,
            wickUpColor: '#089981',
            wickDownColor: '#f23645',
            priceFormat: {{
                type: 'price',
                precision: {price_prec},
                minMove: {min_move_str},
            }},
        }});
        candleSeries.setData(candleData);
        candleSeries.setMarkers(markersData);

        // Helper tách các đoạn liên tục thành nhiều LineSeries rời để LightweightCharts v4.2
        // TUYỆT ĐỐI không nối dây thẳng xuyên qua khoảng nghỉ (fix bug Bull/Bear & Trailing SL kéo ngang).
        function addSegmentedLines(data, options) {{
            const segs = [];
            let cur = [];
            for (let i = 0; i < data.length; i++) {{
                const pt = data[i];
                if (pt && pt.value !== undefined && pt.value !== null && Number.isFinite(pt.value)) {{
                    cur.push(pt);
                }} else if (cur.length > 0) {{
                    const s = mainChart.addLineSeries(options);
                    s.setData(cur);
                    segs.push(s);
                    cur = [];
                }}
            }}
            if (cur.length > 0) {{
                const s = mainChart.addLineSeries(options);
                s.setData(cur);
                segs.push(s);
            }}
            return {{
                applyOptions: (opts) => segs.forEach(s => s.applyOptions(opts)),
            }};
        }}

        // Direction Bias SuperTrend Lines (Xanh #22c55e dưới nến = Bull, Đỏ #f43f5e trên nến = Bear, nét liền bậc thang)
        const dirBullSeries = addSegmentedLines(dirBullData, {{
            color: '#22c55e',
            lineWidth: 2,
            lineType: LightweightCharts.LineType.WithSteps,
            priceLineVisible: false,
            lastValueVisible: false,
            priceFormat: {{
                type: 'price',
                precision: {price_prec},
                minMove: {min_move_str},
            }},
        }});

        const dirBearSeries = addSegmentedLines(dirBearData, {{
            color: '#f43f5e',
            lineWidth: 2,
            lineType: LightweightCharts.LineType.WithSteps,
            priceLineVisible: false,
            lastValueVisible: false,
            priceFormat: {{
                type: 'price',
                precision: {price_prec},
                minMove: {min_move_str},
            }},
        }});

        // Trailing SL Lines (Vàng nét đứt = Long, Xanh dương nét đứt = Short — tách hẳn khỏi DIR_LINE xanh/đỏ)
        const tslLongSeries = addSegmentedLines(tslLongData, {{
            color: '#facc15',
            lineWidth: 2,
            lineStyle: LightweightCharts.LineStyle.Dashed,
            lineType: LightweightCharts.LineType.WithSteps,
            priceLineVisible: false,
            lastValueVisible: false,
            priceFormat: {{
                type: 'price',
                precision: {price_prec},
                minMove: {min_move_str},
            }},
        }});

        const tslShortSeries = addSegmentedLines(tslShortData, {{
            color: '#38bdf8',
            lineWidth: 2,
            lineStyle: LightweightCharts.LineStyle.Dashed,
            lineType: LightweightCharts.LineType.WithSteps,
            priceLineVisible: false,
            lastValueVisible: false,
            priceFormat: {{
                type: 'price',
                precision: {price_prec},
                minMove: {min_move_str},
            }},
        }});

        // Volume Series
        const volumeSeries = mainChart.addHistogramSeries({{
            priceFormat: {{ type: 'volume' }},
            priceScaleId: 'volume',
        }});
        mainChart.priceScale('volume').applyOptions({{
            scaleMargins: {{ top: 0.82, bottom: 0 }},
            visible: false,
        }});
        volumeSeries.setData(volumeData);

        // 2. Tạo Subplot Equity Chart
        const eqContainer = document.getElementById('equityChart');
        const eqChart = LightweightCharts.createChart(eqContainer, {{
            layout: {{
                background: {{ color: '#1e293b' }},
                textColor: '#94a3b8',
            }},
            grid: {{
                vertLines: {{ color: '#334155' }},
                horzLines: {{ color: '#334155' }},
            }},
            rightPriceScale: {{
                borderColor: '#334155',
            }},
            timeScale: {{
                borderColor: '#334155',
                timeVisible: true,
                secondsVisible: false,
            }},
        }});

        const eqSeries = eqChart.addAreaSeries({{
            topColor: 'rgba(56, 189, 248, 0.45)',
            bottomColor: 'rgba(56, 189, 248, 0.02)',
            lineColor: '#38bdf8',
            lineWidth: 2,
        }});
        eqSeries.setData(equityData);

        // Đồng bộ hóa TimeScale giữa 2 biểu đồ
        mainChart.timeScale().subscribeVisibleLogicalRangeChange(range => {{
            if (range) eqChart.timeScale().setVisibleLogicalRange(range);
        }});
        eqChart.timeScale().subscribeVisibleLogicalRangeChange(range => {{
            if (range) mainChart.timeScale().setVisibleLogicalRange(range);
        }});

        window.addEventListener('resize', () => {{
            mainChart.applyOptions({{ width: mainContainer.clientWidth }});
            eqChart.applyOptions({{ width: eqContainer.clientWidth }});
        }});

        function zoomToTrade(entryTs, exitTs) {{
            const buffer = 3600; // 1 giờ trước và sau lệnh
            mainChart.timeScale().setVisibleRange({{
                from: entryTs - buffer,
                to: exitTs + buffer,
            }});
        }}
    </script>
</body>
</html>"#,
            symbol = symbol,
            start_time_str = start_time_str,
            end_time_str = end_time_str,
            candles_len = candles.len(),
            trending_bar_count = trending_bar_count,
            trending_pct = if n_bars > 0 { (trending_bar_count as f64 / n_bars as f64) * 100.0 } else { 0.0 },
            range_bound_bar_count = range_bound_bar_count,
            range_bound_pct = if n_bars > 0 { (range_bound_bar_count as f64 / n_bars as f64) * 100.0 } else { 0.0 },
            neutral_bar_count = neutral_bar_count,
            neutral_pct = if n_bars > 0 { (neutral_bar_count as f64 / n_bars as f64) * 100.0 } else { 0.0 },
            dir_bull_bar_count = dir_bull_bar_count,
            dir_bull_pct = if n_bars > 0 { (dir_bull_bar_count as f64 / n_bars as f64) * 100.0 } else { 0.0 },
            dir_bear_bar_count = dir_bear_bar_count,
            dir_bear_pct = if n_bars > 0 { (dir_bear_bar_count as f64 / n_bars as f64) * 100.0 } else { 0.0 },
            flatline_bar_count = flatline_bar_count,
            flatline_hours = flatline_bar_count as f64 / 60.0,
            chaos_bar_count = chaos_bar_count,
            chaos_hours = chaos_bar_count as f64 / 60.0,
            flash_crash_bar_count = flash_crash_bar_count,
            flash_crash_hours = flash_crash_bar_count as f64 / 60.0,
            flash_crash_zones_count = flash_crash_zones_count,
            anomaly_bar_count = anomaly_bar_count,
            price_prec = price_prec,
            min_move_str = min_move_str,
            total_trades = total_trades,
            initial_cash = initial_cash,
            final_equity = final_equity,
            net_pnl = net_pnl,
            return_pct = return_pct,
            pnl_class = if net_pnl >= 0.0 { "val-positive" } else { "val-negative" },
            win_rate = win_rate,
            winning_trades = winning_trades,
            losing_trades = losing_trades,
            flatline_zones_count = flatline_zones_count,
            active_dna_section_html = active_dna_section_html,
            table_rows_html = table_rows_html,
            candle_data_json = candle_data_json,
            volume_data_json = volume_data_json,
            regime_data_json = regime_data_json,
            dir_bull_json = dir_bull_json,
            dir_bear_json = dir_bear_json,
            mom_ribbon_json = mom_ribbon_json,
            trend_pb_ribbon_json = trend_pb_ribbon_json,
            range_ribbon_json = range_ribbon_json,
            abs_ribbon_json = abs_ribbon_json,
            rev_ribbon_json = rev_ribbon_json,
            markers_json = markers_json,
            tsl_long_json = tsl_long_json,
            tsl_short_json = tsl_short_json,
            equity_data_json = equity_data_json,
        );

        let out_path = Path::new(output_dir).join("report_oos.html");
        let mut file = File::create(&out_path)?;
        file.write_all(html_content.as_bytes())?;

        Ok(out_path.to_string_lossy().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_visual_report_generation() {
        let temp_dir = std::env::temp_dir();
        let dummy_candles = vec![
            Candle {
                symbol: "ETHUSDT".to_string(),
                timestamp: 1728000000000,
                open: 2500.0,
                high: 2510.0,
                low: 2490.0,
                close: 2505.0,
                volume: 100.0,
                extras: Default::default(),
            },
            Candle {
                symbol: "ETHUSDT".to_string(),
                timestamp: 1728000060000,
                open: 2505.0,
                high: 2515.0,
                low: 2500.0,
                close: 2510.0,
                volume: 120.0,
                extras: Default::default(),
            },
        ];

        let dummy_trades = vec![PaperTradeRecord {
            id: 1,
            pos_type: PositionType::Long,
            entry_price: 2500.0,
            exit_price: 2510.0,
            entry_timestamp: 1728000000000,
            exit_timestamp: 1728000060000,
            bars_held: 1,
            exit_reason: ExitReason::TakeProfit,
            opening_playbook_tag: Some("TREND_PB".to_string()),
            net_pnl: 1.50,
            pnl_pct: 2.50,
            equity_after: 61.50,
            mfe_pct: 3.0,
            mae_pct: -0.5,
        }];

        let reopt_events = vec![(1728000000000, "Re-Opt #0001".to_string())];
        let zones_json = r#"[{"start_bar":0,"end_bar":1,"start_ts":1728000000000,"end_ts":1728000060000,"reason":"VOLATILITY_FLATLINE"}]"#;

        let res = VisualReportGenerator::generate(
            "ETHUSDT",
            &dummy_candles,
            &dummy_trades,
            &reopt_events,
            Some(zones_json),
            60.0,
            temp_dir.to_str().unwrap(),
        );

        assert!(res.is_ok());
        let path = res.unwrap();
        assert!(std::path::Path::new(&path).exists());
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("LightweightCharts"));
        assert!(content.contains("ETHUSDT"));
        assert!(content.contains("TREND_PB"));
        assert!(content.contains("Flatline Protected"));
        assert!(content.contains("+3.0%"));
        assert!(content.contains("-0.5%"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn test_visual_report_flash_crash_and_memecoin_precision() {
        let out_dir = std::env::temp_dir().join("helios_5a_visual_report_memecoin");
        let _ = std::fs::create_dir_all(&out_dir);

        let candles = vec![
            Candle {
                symbol: "1000PEPEUSDT".to_string(),
                timestamp: 1728000000000,
                open: 0.00851234,
                high: 0.00861234,
                low: 0.00841234,
                close: 0.00855678,
                volume: 1_000_000.0,
                extras: Default::default(),
            },
            Candle {
                symbol: "1000PEPEUSDT".to_string(),
                timestamp: 1728000060000,
                open: 0.00855678,
                high: 0.00859000,
                low: 0.00830000,
                close: 0.00842000,
                volume: 2_000_000.0,
                extras: Default::default(),
            },
        ];
        let trades = vec![PaperTradeRecord {
            id: 1,
            pos_type: PositionType::Short,
            entry_price: 0.00855678,
            exit_price: 0.00842000,
            entry_timestamp: 1728000000000,
            exit_timestamp: 1728000060000,
            bars_held: 1,
            exit_reason: ExitReason::TrailingStopLoss,
            opening_playbook_tag: Some("MOMENTUM_IGN".to_string()),
            net_pnl: 0.80,
            pnl_pct: 16.0,
            equity_after: 60.80,
            mfe_pct: 22.4,
            mae_pct: -1.8,
        }];
        let zones_json = r#"[{"start_bar":0,"end_bar":1,"start_ts":1728000000000,"end_ts":1728000060000,"reason":"FlashCrashFreeze"}]"#;

        let path = VisualReportGenerator::generate(
            "1000PEPEUSDT",
            &candles,
            &trades,
            &[],
            Some(zones_json),
            60.0,
            out_dir.to_str().unwrap(),
        )
        .unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(VisualReportGenerator::adaptive_price_precision(0.00855678), 8);
        assert_eq!(VisualReportGenerator::adaptive_price_precision(0.00000812), 10);
        assert_eq!(VisualReportGenerator::adaptive_price_precision(1.08425), 5);
        assert!(content.contains("0.00851234"), "Candle JSON phải giữ đủ 8 chữ số thập phân cho Memecoin");
        assert!(content.contains("precision: 8"), "Lightweight Charts phải nhận precision: 8");
        assert!(content.contains("minMove: 0.00000001"), "Lightweight Charts phải nhận minMove cố định");
        assert!(content.contains("rgba(245, 158, 11, 0.30)"), "Phải tô màu nền FlashCrashFreeze");
        assert!(content.contains("FlashCrash Frozen (2 bars"), "Header legend phải đếm đúng số bar FlashCrash");
        assert!(content.contains("+22.4%"), "Bảng lệnh phải hiển thị cột MFE%");
        assert!(content.contains("-1.8%"), "Bảng lệnh phải hiển thị cột MAE%");

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn test_visual_report_supertrend_sl_bull_bear_and_active_dna() {
        let out_dir = std::env::temp_dir().join("helios_supertrend_visual_report");
        let _ = std::fs::create_dir_all(&out_dir);

        let candles = vec![
            Candle {
                symbol: "ETHUSDT".to_string(),
                timestamp: 1728000000000,
                open: 2500.0,
                high: 2510.0,
                low: 2495.0,
                close: 2505.0,
                volume: 100.0,
                extras: Default::default(),
            },
            Candle {
                symbol: "ETHUSDT".to_string(),
                timestamp: 1728000060000,
                open: 2505.0,
                high: 2515.0,
                low: 2500.0,
                close: 2512.0,
                volume: 120.0,
                extras: Default::default(),
            },
            Candle {
                symbol: "ETHUSDT".to_string(),
                timestamp: 1728000120000,
                open: 2512.0,
                high: 2514.0,
                low: 2490.0,
                close: 2492.0,
                volume: 150.0,
                extras: Default::default(),
            },
        ];
        let sl_trajectory = vec![
            SlTrajectoryPoint {
                timestamp: 1728000000000,
                pos_type: PositionType::Long,
                sl_price: Some(2480.0),
            },
            SlTrajectoryPoint {
                timestamp: 1728000060000,
                pos_type: PositionType::None,
                sl_price: None,
            },
            SlTrajectoryPoint {
                timestamp: 1728000120000,
                pos_type: PositionType::Short,
                sl_price: Some(2525.0),
            },
        ];
        let active_dna = vec![ActiveDnaField {
            key: "risk_management.stop_management.arm_atr".to_string(),
            value: "2.00".to_string(),
        }];
        let reopt_history = vec![(
            1728000060000_i64,
            "Re-Opt #0001".to_string(),
            active_dna.clone(),
        )];
        let zones_json = r#"[{"start_bar":0,"end_bar":0,"start_ts":1728000000000,"end_ts":1728000000000,"reason":"REGIME_TRENDING"},{"start_bar":1,"end_bar":1,"start_ts":1728000060000,"end_ts":1728000060000,"reason":"REGIME_RANGE_BOUND"},{"start_bar":2,"end_bar":2,"start_ts":1728000120000,"end_ts":1728000120000,"reason":"REGIME_NEUTRAL"},{"start_bar":0,"end_bar":1,"start_ts":1728000000000,"end_ts":1728000060000,"reason":"DIR_BULL"},{"start_bar":2,"end_bar":2,"start_ts":1728000120000,"end_ts":1728000120000,"reason":"DIR_BEAR"}]"#;

        let telemetry = VisualReportTelemetry {
            sl_trajectory: &sl_trajectory,
            active_dna_fields: &active_dna,
            reopt_dna_history: &reopt_history,
        };
        let path = VisualReportGenerator::generate_with_telemetry(
            "ETHUSDT",
            &candles,
            &[],
            &[(1728000060000, "Re-Opt #0001".to_string())],
            Some(zones_json),
            60.0,
            out_dir.to_str().unwrap(),
            &telemetry,
        )
        .unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("rgba(124, 58, 237, 0.20)"), "Phải tô nền Trending màu tím");
        assert!(content.contains("rgba(14, 165, 233, 0.18)"), "Phải tô nền RangeBound màu xanh lam");
        assert!(content.contains("rgba(100, 116, 139, 0.18)"), "Phải tô nền Neutral màu xám Slate");
        assert!(!content.contains("rgba(34, 197, 94, 0.16)"), "Không được tô nền xanh lá lẫn với nến/SuperTrend");
        assert!(!content.contains("rgba(239, 68, 68, 0.15)"), "Không được tô nền đỏ lẫn với nến/SuperTrend");
        assert!(content.contains("Trending (1 bars"));
        assert!(content.contains("RangeBound (1 bars"));
        assert!(content.contains("Neutral (1 bars"));
        assert!(content.contains("Dir Bull (2 bars"));
        assert!(content.contains("Dir Bear (1 bars"));
        assert!(content.contains("dirBullSeries"));
        assert!(content.contains("dirBearSeries"));
        assert!(content.contains("{\"time\":1728000000,\"value\":2480.00}"));
        assert!(content.contains("{\"time\":1728000060}"));
        assert!(content.contains("{\"time\":1728000120,\"value\":2525.00}"));
        assert!(content.contains("risk_management.stop_management.arm_atr"));
        assert!(content.contains("2.00"));
        assert!(content.contains("tslLongSeries"));
        assert!(content.contains("tslShortSeries"));
        assert!(content.contains("color: '#facc15'"));
        assert!(content.contains("color: '#38bdf8'"));
        assert!(content.contains("LightweightCharts.LineStyle.Dashed"));

        // Kiểm chứng DIR_LINE thật ghi đè fallback ATR band (chỉ ở nến 0..1; nến 2 không có DIR_LINE -> fallback)
        let zones_with_line = r#"[{"start_bar":0,"end_bar":1,"start_ts":1728000000000,"end_ts":1728000060000,"reason":"DIR_BULL"},{"start_bar":0,"end_bar":1,"start_ts":1728000000000,"end_ts":1728000060000,"reason":"DIR_LINE","value":2444.44},{"start_bar":2,"end_bar":2,"start_ts":1728000120000,"end_ts":1728000120000,"reason":"DIR_BEAR"}]"#;
        let path_line = VisualReportGenerator::generate_with_telemetry(
            "ETHUSDT_V3",
            &candles,
            &[],
            &[],
            Some(zones_with_line),
            60.0,
            out_dir.to_str().unwrap(),
            &telemetry,
        )
        .unwrap();
        let content_line = std::fs::read_to_string(&path_line).unwrap();
        assert!(content_line.contains("{\"time\":1728000000,\"value\":2444.44}"));
        assert!(content_line.contains("{\"time\":1728000060,\"value\":2444.44}"));
        assert!(content_line.contains("const dirBearData = [{\"time\":1728000000},{\"time\":1728000060},{\"time\":1728000120,\"value\":"));

        let _ = std::fs::remove_dir_all(&out_dir);
    }
}


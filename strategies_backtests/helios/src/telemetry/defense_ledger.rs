// strategies_backtests/helios/src/telemetry/defense_ledger.rs

//! # 🛡️ Defense Matrix Ledger (Sổ Cái Quản Trị Phòng Thủ Vốn)
//!
//! Mô-đun chuyên biệt quản trị và kiểm toán 3 Tầng Ma Trận Phòng Thủ Vốn:
//! - Tầng 1: Regime Gatekeeper (Chaos Whipsaw, Flash Crash Freeze, Macro Flatline, Data Anomaly).
//! - Tầng 2: Boundary Guard (TrendPB Overbought / Oversold).
//! - Tầng 3: Arbiter & Risk Execution Guard (EV Hurdle, Conflict Deadlock, Liquidation / Structural SL Guard).
//!
//! Tách biệt 100% tầng logic tính toán với việc thu thập số liệu kiểm toán.

use crate::gatekeeper::{GateEvaluation, GateVetoReason, MarketRegime};
use crate::arbiter::{ActiveScanners, ArbiterDecision, AuctionStatus};
use crate::scanners::momentum_ignition::MomentumGateDrop;
use crate::types::ScannerId;
use crate::telemetry::{format_adaptive_price, format_eligible_scanners_masked};

/// Helper chuẩn hóa định dạng timestamp mili-giây UTC sang chuỗi hiển thị YYYY-MM-DD HH:MM:SS
fn format_utc_ts(ts_ms: i64) -> String {
    if ts_ms <= 0 {
        return "N/A".to_string();
    }
    let secs = ts_ms / 1000;
    let nsecs = ((ts_ms % 1000) * 1_000_000) as u32;
    chrono::DateTime::from_timestamp(secs, nsecs)
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "N/A".to_string())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GatekeeperZoneRecord {
    pub start_bar: usize,
    pub end_bar: usize,
    pub start_ts: i64,
    pub end_ts: i64,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ScannerFunnelStats {
    pub eligible: usize,
    pub triggered: usize,
    pub won: usize,
    pub vetoed: usize,
}

/// Bộ đếm phễu rớt chi tiết từng cổng cho `MomentumIgnitionScanner` (V1-C / M2-A).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MomentumFunnelBreakdown {
    pub invalid_or_warmup: usize,
    pub no_direction_or_neutral: usize,
    pub waiting_micro_bar_close: usize,
    pub no_squeeze: usize,
    pub no_rising_edge: usize,
    pub overextended: usize,
    pub low_activation_score: usize,
    pub adverse_orderflow: usize,
    pub passed: usize,
}

impl MomentumFunnelBreakdown {
    #[inline]
    pub fn total(&self) -> usize {
        self.invalid_or_warmup
            + self.no_direction_or_neutral
            + self.waiting_micro_bar_close
            + self.no_squeeze
            + self.no_rising_edge
            + self.overextended
            + self.low_activation_score
            + self.adverse_orderflow
            + self.passed
    }
}

#[inline]
fn scanner_ribbon_label(id: ScannerId) -> &'static str {
    match id {
        ScannerId::MomentumIgnition => "SCANNER_MOMENTUM_IGN",
        ScannerId::TrendPullback => "SCANNER_TREND_PB",
        ScannerId::RangeOscillator => "SCANNER_RANGE_OSC",
        ScannerId::AbsorptionScout => "SCANNER_ABSORPTION",
        ScannerId::ClimaxReversal => "SCANNER_REVERSAL",
    }
}

#[inline]
fn scanner_funnel_index(id: ScannerId) -> usize {
    match id {
        ScannerId::RangeOscillator => 0,
        ScannerId::ClimaxReversal => 1,
        ScannerId::AbsorptionScout => 2,
        ScannerId::TrendPullback => 3,
        ScannerId::MomentumIgnition => 4,
    }
}

#[derive(Debug, Default, Clone)]
pub struct DefenseLedger {
    // -------------------------------------------------------------------------
    // 1. TẦNG 1: REGIME GATEKEEPER
    // -------------------------------------------------------------------------
    /// Số thanh nến được né bão biến động hỗn loạn (Chaos Whipsaw)
    pub chaos_whipsaw_bars: usize,
    /// ⚡ Số thanh nến bị phong tỏa bởi Cầu Dao Khẩn Cấp Flash Crash & Liquidity Vacuum
    pub flash_crash_freeze_bars: usize,
    /// Số thanh nến bị chặn vì sàn biến động chết / tắt thanh khoản (Flatline)
    pub volatility_flatline_bars: usize,
    /// ⚠️ Số thanh nến bị chặn vì dữ liệu bất thường (NaN / OHLC hỏng / thiếu warmup)
    pub data_anomaly_bars: usize,
    /// Tổng số thanh nến đã đi qua `on_gatekeeper_tick` (làm mẫu số chính xác cho bảng phân bố `%`)
    pub observed_bars: usize,
    /// Số thanh nến thị trường đang ở pha xu hướng hợp lệ (`MarketRegime::Trending`)
    pub trending_bars: usize,
    /// Số thanh nến xu hướng tăng (`MarketRegime::Trending` + `TrendDirection::Bullish`)
    pub trending_bull_bars: usize,
    /// Số thanh nến xu hướng giảm (`MarketRegime::Trending` + `TrendDirection::Bearish`)
    pub trending_bear_bars: usize,
    /// Số thanh nến thị trường đang ở pha đi ngang hợp lệ (`MarketRegime::RangeBound`)
    pub range_bound_bars: usize,
    /// Số thanh nến `RangeBound` có hướng độc lập `Bullish` (Gatekeeper V2)
    pub range_bull_bars: usize,
    /// Số thanh nến `RangeBound` có hướng độc lập `Bearish` (Gatekeeper V2)
    pub range_bear_bars: usize,
    /// Số thanh nến thị trường đang ở vùng giao thời trung tính (`MarketRegime::Neutral`)
    pub neutral_bars: usize,
    /// Tổng số lần chuyển đổi trạng thái Veto (Vào bão / Đổi bão / Ra khỏi bão)
    pub gatekeeper_state_transitions: usize,
    /// Tổng số lần đổi pha nền giữa `TRENDING` / `RANGE_BOUND` / `NEUTRAL` (không đếm gián đoạn do `CHAOS`)
    pub regime_transitions: usize,
    /// Pha nền hợp lệ gần nhất để chỉ đếm chuyển đổi thực sự (`TR -> CHAOS -> TR` = 0 lần đổi pha)
    last_active_regime: Option<&'static str>,
    /// Trạng thái Veto trước đó để bắt sự kiện biên (Edge Detection)
    pub prev_gate_veto: Option<GateVetoReason>,
    /// Mốc thanh nến bắt đầu rơi vào bão
    pub veto_start_bar: usize,
    /// Mốc thời gian bắt đầu rơi vào bão (ms)
    pub veto_start_ts: i64,
    /// Mốc thanh nến cuối cùng còn nằm trong bão (inclusive cho VisualReport)
    pub veto_last_bar: usize,
    /// Mốc thời gian cuối cùng còn nằm trong bão (ms, inclusive cho VisualReport)
    pub veto_last_ts: i64,
    /// Số thanh nến tích lũy trong cơn bão hiện tại (miễn nhiễm Sliding Window cố định bar index trên Live/Paper)
    pub active_veto_bars: usize,
    /// Vùng nền Regime thuần đang mở (`REGIME_TRENDING` / `REGIME_RANGE_BOUND` / `REGIME_NEUTRAL`)
    prev_regime_zone: Option<(&'static str, usize, i64, usize, i64)>,
    /// [DT-03]: Slot độc lập theo dõi hướng `Bull/Bear` (`DIR_BULL` / `DIR_BEAR`) xuyên suốt cả Trending lẫn RangeBound
    prev_direction_zone: Option<(&'static str, usize, i64, usize, i64)>,
    /// [V3 / DT-V3-02]: Run-encoded mức giá `SuperTrend` thật (`DIR_LINE`, chỉ tách đoạn khi giá đổi)
    prev_dir_line_zone: Option<(f64, usize, i64, usize, i64)>,
    /// Bộ công tắc cô lập Scanner đang áp dụng (đồng bộ hiển thị Heartbeat)
    pub active_scanners: ActiveScanners,
    /// Dải Scanner Ribbon (`Triggered`) đang mở liên tiếp cho từng Scanner [start_bar, start_ts, last_bar, last_ts]
    prev_scanner_ribbon_active: [Option<(usize, i64, usize, i64)>; 5],
    /// Mốc thanh nến cuối cùng được quan sát
    pub last_seen_bar: usize,
    /// Mốc thời gian cuối cùng được quan sát (ms)
    pub last_seen_ts: i64,
    /// Mốc thanh nến của lần phát Heartbeat gần nhất
    pub last_heartbeat_bar: usize,
    /// Mốc thời gian của lần phát Heartbeat gần nhất (ms UTC)
    pub last_heartbeat_ts: i64,
    /// Đánh dấu mốc Heartbeat đầu tiên đã được khởi tạo (bít bug kẹt khi tick đầu ở bar 0)
    pub heartbeat_initialized: bool,
    /// Thời lượng 1 cây nến cơ sở (giây, VD `60.0` cho `1m`, `900.0` cho `15m`; `0.0` fallback về `60.0`)
    pub base_bar_secs: f64,
    /// Danh sách các vùng bảo vệ đã hoàn thành để phục vụ Visual Report
    pub zones: Vec<GatekeeperZoneRecord>,

    // -------------------------------------------------------------------------
    // 2. TẦNG 2: BOUNDARY GUARD (TrendPB)
    // -------------------------------------------------------------------------
    /// Số lần chặn mua đu đỉnh phân phối (Long khi Z > max_z)
    pub trend_pb_boundary_long_vetos: usize,
    /// Số lần chặn bán tháo hoảng loạn (Short khi Z < -max_z)
    pub trend_pb_boundary_short_vetos: usize,

    // -------------------------------------------------------------------------
    // 3. TẦNG 3: ARBITER & RISK EXECUTION GUARD (Liquidation / Initial SL / EV / R:R / Sizing / Conflict)
    // -------------------------------------------------------------------------
    /// Số proposal có TP cố định bị chặn vì không bù nổi ngưỡng ma sát sàn (EV Hurdle)
    pub ev_hurdle_vetos: usize,
    /// Số proposal có TP cố định bị chặn vì tỷ lệ R:R sau `InitialSlResolver` nhỏ hơn `min_rr_ratio`
    pub risk_reward_vetos: usize,
    /// Số tick bị hủy đứng ngoài do đối đầu Long vs Short ngang sức (Conflict Deadlock)
    pub conflict_deadlock_vetos: usize,
    /// Số proposal bị bắn hạ bởi `InitialSlResolver` (ChasingExceedsCeiling / StormFloorExceedsCeiling / LiquidationRisk / InvalidPriceOrAnchor)
    pub sniper_structural_sl_vetos: usize,
    /// Số lệnh được duyệt bởi Arbiter nhưng bị `sizing.rs` từ chối vì `target_notional < min_order_usd`
    pub below_min_notional_vetos: usize,
    /// Số lệnh được duyệt nhưng SL thô quá hẹp bị `InitialSlResolver` nới lên sàn bảo vệ `SL_Floor`
    pub sl_widened_to_floor: usize,

    // -------------------------------------------------------------------------
    // 4. TẦNG 4: PER-SCANNER ACTIVITY FUNNEL (Observability)
    // -------------------------------------------------------------------------
    /// Bộ đếm phễu hoạt động của 5 Scanners (chỉ cập nhật khi `defense_ledger.is_some()`).
    pub scanner_funnel: [ScannerFunnelStats; 5],
    /// Bộ đếm phễu rớt từng cổng của `MomentumIgnitionScanner` (chỉ cập nhật khi `defense_ledger.is_some()`).
    pub momentum_funnel: MomentumFunnelBreakdown,
}

impl DefenseLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cập nhật thời lượng 1 cây nến cơ sở (giây) từ `HeliosSensors::base_bar_secs_or(tick)` (H1)
    #[inline]
    pub fn set_base_bar_secs(&mut self, secs: f64) {
        if secs.is_finite() && secs >= 1.0 {
            self.base_bar_secs = secs;
        }
    }

    /// Đồng bộ công tắc cô lập Scanner đang hoạt động cho telemetry Heartbeat.
    #[inline]
    pub fn set_active_scanners(&mut self, mask: ActiveScanners) {
        self.active_scanners = mask;
    }

    fn close_open_regime_zone(&mut self) {
        if let Some((reason, start_bar, start_ts, end_bar, end_ts)) = self.prev_regime_zone.take() {
            self.zones.push(GatekeeperZoneRecord {
                start_bar,
                end_bar,
                start_ts,
                end_ts,
                reason: reason.to_string(),
                value: None,
            });
        }
    }

    fn close_open_direction_zone(&mut self) {
        if let Some((reason, start_bar, start_ts, end_bar, end_ts)) = self.prev_direction_zone.take() {
            self.zones.push(GatekeeperZoneRecord {
                start_bar,
                end_bar,
                start_ts,
                end_ts,
                reason: reason.to_string(),
                value: None,
            });
        }
    }

    fn close_open_dir_line_zone(&mut self) {
        if let Some((val, start_bar, start_ts, end_bar, end_ts)) = self.prev_dir_line_zone.take() {
            self.zones.push(GatekeeperZoneRecord {
                start_bar,
                end_bar,
                start_ts,
                end_ts,
                reason: "DIR_LINE".to_string(),
                value: Some(val),
            });
        }
    }

    fn close_all_scanner_ribbons(&mut self) {
        for id in ScannerId::ALL {
            let idx = scanner_funnel_index(id);
            if let Some((start_bar, start_ts, end_bar, end_ts)) =
                self.prev_scanner_ribbon_active[idx].take()
            {
                self.zones.push(GatekeeperZoneRecord {
                    start_bar,
                    end_bar,
                    start_ts,
                    end_ts,
                    reason: scanner_ribbon_label(id).to_string(),
                    value: None,
                });
            }
        }
    }

    /// Trả về thời lượng 1 cây nến cơ sở hiệu dụng (giây), luôn an toàn `>= 1.0` (mặc định `60.0` khi chưa thiết lập)
    #[inline]
    pub fn effective_bar_secs(&self) -> f64 {
        if self.base_bar_secs.is_finite() && self.base_bar_secs >= 1.0 {
            self.base_bar_secs
        } else {
            60.0
        }
    }

    /// Theo dõi trạng thái Gatekeeper trên từng nến, phát hiện chuyển đổi trạng thái (Edge Trigger)
    /// Trả về thông điệp cảnh báo khi Vào Bão mới, Chuyển Loại Bão mới, hoặc Hết Bão.
    pub fn on_gatekeeper_tick(
        &mut self,
        current_bar: usize,
        current_ts: i64,
        gate_eval: &GateEvaluation,
    ) -> Option<String> {
        self.observed_bars += 1;
        self.last_seen_bar = current_bar;
        self.last_seen_ts = current_ts;

        if !gate_eval.passed {
            self.close_open_regime_zone();
            self.close_open_direction_zone();
            self.close_open_dir_line_zone();
            let reason = gate_eval.veto_reason?;

            let is_new_veto = match self.prev_gate_veto {
                Some(old_reason) if old_reason == reason => false,
                Some(old_reason) => {
                    // Đổi trực tiếp từ loại bão cũ sang loại bão mới (VD ChaosWhipsaw -> FlashCrashFreeze)
                    self.zones.push(GatekeeperZoneRecord {
                        start_bar: self.veto_start_bar,
                        end_bar: self.veto_last_bar,
                        start_ts: self.veto_start_ts,
                        end_ts: self.veto_last_ts,
                        reason: old_reason.as_str().to_string(),
                        value: None,
                    });
                    self.veto_start_bar = current_bar;
                    self.veto_start_ts = current_ts;
                    self.active_veto_bars = 0;
                    self.prev_gate_veto = Some(reason);
                    self.gatekeeper_state_transitions += 1;
                    true
                }
                None => {
                    self.veto_start_bar = current_bar;
                    self.veto_start_ts = current_ts;
                    self.active_veto_bars = 0;
                    self.prev_gate_veto = Some(reason);
                    self.gatekeeper_state_transitions += 1;
                    true
                }
            };

            self.veto_last_bar = current_bar;
            self.veto_last_ts = current_ts;
            self.active_veto_bars += 1;
            match reason {
                GateVetoReason::FlashCrashFreeze => self.flash_crash_freeze_bars += 1,
                GateVetoReason::ChaosWhipsaw => self.chaos_whipsaw_bars += 1,
                GateVetoReason::MacroFlatline => self.volatility_flatline_bars += 1,
                GateVetoReason::DataAnomaly => self.data_anomaly_bars += 1,
            }

            if !is_new_veto {
                return None;
            }

            let time_str = format_utc_ts(current_ts);
            let msg = match reason {
                GateVetoReason::FlashCrashFreeze => format!(
                    "⚡ [GATEKEEPER ENGAGED] [{}] Bar: {} | Veto: FlashCrashFreeze | Kinetic Shock detected in lookback! | Entering Shelter!",
                    time_str, current_bar
                ),
                GateVetoReason::ChaosWhipsaw => format!(
                    "🛡️ [GATEKEEPER ENGAGED] [{}] Bar: {} | Veto: ChaosWhipsaw | Chaos: {:.3} >= Threshold: {:.3} (Hysteresis: {}) | NATR: {:.2}% | Entering Shelter!",
                    time_str, current_bar, gate_eval.current_chaos, gate_eval.chaos_threshold, gate_eval.is_hysteresis_active, gate_eval.market_natr_pct
                ),
                GateVetoReason::MacroFlatline => format!(
                    "🛡️ [GATEKEEPER ENGAGED] [{}] Bar: {} | Veto: MacroFlatline | Macro NATR: {:.2}% < Req: {:.2}% (FeeFloor: {:.2}% + DNAAlpha: {:.2}%) | Entering Shelter!",
                    time_str, current_bar, gate_eval.market_natr_pct, gate_eval.required_min_natr_pct, gate_eval.fee_floor_pct, gate_eval.min_alpha_pct
                ),
                GateVetoReason::DataAnomaly => format!(
                    "🛡️ [GATEKEEPER ENGAGED] [{}] Bar: {} | Veto: DataAnomaly | Entering Shelter!",
                    time_str, current_bar
                ),
            };
            Some(msg)
        } else {
            let regime_label = match gate_eval.regime {
                MarketRegime::Trending => {
                    self.trending_bars += 1;
                    match gate_eval.trend_direction {
                        crate::types::TrendDirection::Bullish => self.trending_bull_bars += 1,
                        crate::types::TrendDirection::Bearish => self.trending_bear_bars += 1,
                        crate::types::TrendDirection::Neutral => {}
                    }
                    Some("REGIME_TRENDING")
                }
                MarketRegime::RangeBound => {
                    self.range_bound_bars += 1;
                    match gate_eval.trend_direction {
                        crate::types::TrendDirection::Bullish => self.range_bull_bars += 1,
                        crate::types::TrendDirection::Bearish => self.range_bear_bars += 1,
                        crate::types::TrendDirection::Neutral => {}
                    }
                    Some("REGIME_RANGE_BOUND")
                }
                MarketRegime::Neutral => {
                    self.neutral_bars += 1;
                    // [ERR-VIS-01]: Phát tường minh vùng Neutral để báo cáo không để nền đen trống
                    Some("REGIME_NEUTRAL")
                }
                _ => None,
            };
            if let Some(new_label) = regime_label {
                if let Some(old_active) = self.last_active_regime {
                    if old_active != new_label {
                        self.regime_transitions += 1;
                    }
                }
                self.last_active_regime = Some(new_label);
                match self.prev_regime_zone {
                    Some((old_label, sb, st, _, _)) if old_label == new_label => {
                        self.prev_regime_zone = Some((old_label, sb, st, current_bar, current_ts));
                    }
                    Some(_) => {
                        self.close_open_regime_zone();
                        self.prev_regime_zone =
                            Some((new_label, current_bar, current_ts, current_bar, current_ts));
                    }
                    None => {
                        self.prev_regime_zone =
                            Some((new_label, current_bar, current_ts, current_bar, current_ts));
                    }
                }
            } else {
                self.close_open_regime_zone();
            }

            // [DT-03]: Cập nhật slot độc lập `DIR_BULL` / `DIR_BEAR` (chạy xuyên suốt cả Trending lẫn RangeBound!)
            let dir_label = match gate_eval.trend_direction {
                crate::types::TrendDirection::Bullish => Some("DIR_BULL"),
                crate::types::TrendDirection::Bearish => Some("DIR_BEAR"),
                crate::types::TrendDirection::Neutral => None,
            };
            if let Some(new_dir) = dir_label {
                match self.prev_direction_zone {
                    Some((old_dir, sb, st, _, _)) if old_dir == new_dir => {
                        self.prev_direction_zone = Some((old_dir, sb, st, current_bar, current_ts));
                    }
                    Some(_) => {
                        self.close_open_direction_zone();
                        self.prev_direction_zone =
                            Some((new_dir, current_bar, current_ts, current_bar, current_ts));
                    }
                    None => {
                        self.prev_direction_zone =
                            Some((new_dir, current_bar, current_ts, current_bar, current_ts));
                    }
                }
            } else {
                self.close_open_direction_zone();
            }

            // [V3 / DT-V3-02]: Ghi nhận run-encoded mức giá đường SuperTrend thật (giá > 0.0, bỏ qua 0.0 từ Default::default())
            if gate_eval.dir_line.is_finite() && gate_eval.dir_line > 0.0 {
                let v = gate_eval.dir_line;
                match self.prev_dir_line_zone {
                    Some((old_v, sb, st, _, _)) if (old_v - v).abs() <= 1e-12 => {
                        self.prev_dir_line_zone = Some((old_v, sb, st, current_bar, current_ts));
                    }
                    Some(_) => {
                        self.close_open_dir_line_zone();
                        self.prev_dir_line_zone = Some((v, current_bar, current_ts, current_bar, current_ts));
                    }
                    None => {
                        self.prev_dir_line_zone = Some((v, current_bar, current_ts, current_bar, current_ts));
                    }
                }
            } else {
                self.close_open_dir_line_zone();
            }

            if let Some(prev) = self.prev_gate_veto.take() {
                // Sự kiện cạnh xuống (Falling Edge): Bão vừa tan, thị trường ổn định trở lại.
                // Kết hợp `active_veto_bars` (đúng trên Live Sliding Window) và hiệu bar index (đúng khi skip bar).
                let duration_bars = self.active_veto_bars.max(current_bar.saturating_sub(self.veto_start_bar));
                self.active_veto_bars = 0;

                let (duration_mins, duration_hrs) = if current_ts > 0 && self.veto_start_ts > 0 && current_ts >= self.veto_start_ts {
                    let duration_ms = current_ts - self.veto_start_ts;
                    (duration_ms / 60_000, duration_ms as f64 / 3_600_000.0)
                } else {
                    let duration_secs = duration_bars as f64 * self.effective_bar_secs();
                    ((duration_secs / 60.0).round() as i64, duration_secs / 3600.0)
                };
                let time_str = format_utc_ts(current_ts);

                self.gatekeeper_state_transitions += 1;
                self.zones.push(GatekeeperZoneRecord {
                    start_bar: self.veto_start_bar,
                    end_bar: self.veto_last_bar,
                    start_ts: self.veto_start_ts,
                    end_ts: self.veto_last_ts,
                    reason: prev.as_str().to_string(),
                    value: None,
                });

                Some(format!(
                    "✅ [GATEKEEPER DISENGAGED] [{}] Bar: {} | Market Stabilized from {:?} | Chaos: {:.3} | NATR: {:.2}% | Storm Duration: {} bars ({} mins, {:.1} hrs)",
                    time_str, current_bar, prev, gate_eval.current_chaos, gate_eval.market_natr_pct, duration_bars, duration_mins, duration_hrs
                ))
            } else {
                None
            }
        }
    }

    /// Ghi nhận nhẹ trạng thái Gatekeeper (`PrecomputedGateSeries`) & `Hourly Heartbeat` khi đang cầm vị thế mở:
    /// Không chạy `Arbiter` / `Scanners`; chỉ được gọi khi `defense_ledger.is_some()` (`0` CPU trong GA).
    pub fn on_open_position_gate_tick(
        &mut self,
        current_bar: usize,
        current_ts: i64,
        current_price: f64,
        gate_eval: &GateEvaluation,
        dir_force: f64,
        squeeze: f64,
    ) -> Option<String> {
        self.on_open_position_gate_tick_with_mom(
            current_bar,
            current_ts,
            current_price,
            gate_eval,
            dir_force,
            squeeze,
            None,
        )
    }

    /// Phiên bản mở rộng của `on_open_position_gate_tick` kèm `mom_squeeze` cho `Hourly Heartbeat`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_open_position_gate_tick_with_mom(
        &mut self,
        current_bar: usize,
        current_ts: i64,
        current_price: f64,
        gate_eval: &GateEvaluation,
        dir_force: f64,
        squeeze: f64,
        mom_squeeze: Option<f64>,
    ) -> Option<String> {
        self.close_all_scanner_ribbons();
        if let Some(msg) = self.on_gatekeeper_tick(current_bar, current_ts, gate_eval) {
            Some(msg)
        } else {
            self.check_hourly_heartbeat_with_mom(
                current_bar,
                current_ts,
                current_price,
                gate_eval,
                dir_force,
                squeeze,
                mom_squeeze,
            )
        }
    }

    /// Ghi nhận nhẹ trạng thái bão `MicroChaos` & `Hourly Heartbeat` khi đang cầm vị thế mở (`PA K3`):
    /// Không chạy `Gatekeeper` / `Arbiter` / `Scanners`; chỉ được gọi khi `defense_ledger.is_some()` (`0` CPU trong GA),
    /// giúp báo cáo HTML không bị mất vùng bão `CHAOS_WHIPSAW` hoặc sai lệch `Regime` / `NATR` trên Heartbeat.
    #[allow(clippy::too_many_arguments)]
    pub fn on_open_position_tick(
        &mut self,
        current_bar: usize,
        current_ts: i64,
        current_price: f64,
        current_chaos: f64,
        chaos_threshold: f64,
        is_in_chaos: bool,
        actual_regime: MarketRegime,
        market_natr_pct: f64,
        required_min_natr_pct: f64,
        dir_force: f64,
        squeeze: f64,
    ) -> Option<String> {
        let safe_natr = if market_natr_pct.is_finite() && market_natr_pct >= 0.0 {
            market_natr_pct
        } else {
            0.0
        };
        let safe_req_natr = if required_min_natr_pct.is_finite() && required_min_natr_pct >= 0.0 {
            required_min_natr_pct
        } else {
            0.0
        };
        let light_eval = GateEvaluation {
            regime: if is_in_chaos {
                MarketRegime::TurbulentChaos
            } else {
                actual_regime
            },
            passed: !is_in_chaos,
            veto_reason: if is_in_chaos {
                Some(GateVetoReason::ChaosWhipsaw)
            } else {
                None
            },
            current_chaos: if current_chaos.is_finite() {
                current_chaos
            } else {
                0.0
            },
            market_natr_pct: safe_natr,
            required_min_natr_pct: safe_req_natr,
            is_hysteresis_active: is_in_chaos,
            chaos_threshold,
            ..Default::default()
        };

        self.close_all_scanner_ribbons();
        if let Some(msg) = self.on_gatekeeper_tick(current_bar, current_ts, &light_eval) {
            Some(msg)
        } else {
            self.check_hourly_heartbeat(
                current_bar,
                current_ts,
                current_price,
                &light_eval,
                dir_force,
                squeeze,
            )
        }
    }

    /// Xuất danh sách các vùng bảo vệ dạng JSON cho Visual Report
    pub fn export_zones_json(&self) -> String {
        let mut all_zones = self.zones.clone();
        if let Some((reason, start_bar, start_ts, end_bar, end_ts)) = self.prev_regime_zone {
            all_zones.push(GatekeeperZoneRecord {
                start_bar,
                end_bar,
                start_ts,
                end_ts,
                reason: reason.to_string(),
                value: None,
            });
        }
        if let Some((reason, start_bar, start_ts, end_bar, end_ts)) = self.prev_direction_zone {
            all_zones.push(GatekeeperZoneRecord {
                start_bar,
                end_bar,
                start_ts,
                end_ts,
                reason: reason.to_string(),
                value: None,
            });
        }
        if let Some((val, start_bar, start_ts, end_bar, end_ts)) = self.prev_dir_line_zone {
            all_zones.push(GatekeeperZoneRecord {
                start_bar,
                end_bar,
                start_ts,
                end_ts,
                reason: "DIR_LINE".to_string(),
                value: Some(val),
            });
        }
        for id in ScannerId::ALL {
            let idx = scanner_funnel_index(id);
            if let Some((start_bar, start_ts, end_bar, end_ts)) =
                self.prev_scanner_ribbon_active[idx]
            {
                all_zones.push(GatekeeperZoneRecord {
                    start_bar,
                    end_bar,
                    start_ts,
                    end_ts,
                    reason: scanner_ribbon_label(id).to_string(),
                    value: None,
                });
            }
        }
        if let Some(active_reason) = self.prev_gate_veto {
            all_zones.push(GatekeeperZoneRecord {
                start_bar: self.veto_start_bar,
                end_bar: self.veto_last_bar,
                start_ts: self.veto_start_ts,
                end_ts: self.veto_last_ts,
                reason: active_reason.as_str().to_string(),
                value: None,
            });
        }
        serde_json::to_string(&all_zones).unwrap_or_else(|_| "[]".to_string())
    }

    /// Kiểm tra và phát nhịp đập thị trường (Hourly Heartbeat) mỗi 60 phút (dựa trên mốc thời gian thực tế ms hoặc `effective_bar_secs`)
    pub fn check_hourly_heartbeat(
        &mut self,
        current_bar: usize,
        current_ts: i64,
        current_price: f64,
        gate_eval: &GateEvaluation,
        dir_force: f64,
        squeeze: f64,
    ) -> Option<String> {
        self.check_hourly_heartbeat_with_mom(
            current_bar,
            current_ts,
            current_price,
            gate_eval,
            dir_force,
            squeeze,
            None,
        )
    }

    /// Kiểm tra và phát `Hourly Heartbeat` kèm `| MomSqz: {:.2}` khi `MomentumIgnition` đang bật.
    #[allow(clippy::too_many_arguments)]
    pub fn check_hourly_heartbeat_with_mom(
        &mut self,
        current_bar: usize,
        current_ts: i64,
        current_price: f64,
        gate_eval: &GateEvaluation,
        dir_force: f64,
        squeeze: f64,
        mom_squeeze: Option<f64>,
    ) -> Option<String> {
        if !self.heartbeat_initialized {
            self.heartbeat_initialized = true;
            self.last_heartbeat_bar = current_bar;
            self.last_heartbeat_ts = current_ts;
            return None;
        }

        let bars_per_hour = (3600.0 / self.effective_bar_secs()).round().max(1.0) as usize;
        let is_due = if self.last_heartbeat_ts > 0 && current_ts > 0 {
            current_ts.saturating_sub(self.last_heartbeat_ts) >= 60 * 60 * 1000
        } else {
            current_bar.saturating_sub(self.last_heartbeat_bar) >= bars_per_hour
        };

        if is_due {
            self.last_heartbeat_bar = current_bar;
            self.last_heartbeat_ts = current_ts;

            let time_str = format_utc_ts(current_ts);
            let regime_str = if gate_eval.passed {
                gate_eval.regime.as_str()
            } else {
                gate_eval.veto_reason.map(|r| r.as_str()).unwrap_or(gate_eval.regime.as_str())
            };
            let gate_status = if gate_eval.passed {
                "PASS".to_string()
            } else {
                format!("VETO({:?})", gate_eval.veto_reason)
            };

            let eligible_str =
                format_eligible_scanners_masked(gate_eval.regime, self.active_scanners);

            let mom_sqz_str = if self.active_scanners.allows(ScannerId::MomentumIgnition) {
                match mom_squeeze {
                    Some(v) if v.is_finite() => format!(" | MomSqz: {:.2}", v),
                    Some(_) => " | MomSqz: N/A".to_string(),
                    None => String::new(),
                }
            } else {
                String::new()
            };

            Some(format!(
                "💓 [MARKET HEARTBEAT {}] Bar: {} | Price: {} | Regime: {} | Dir_Force: {:+.2} | Squeeze: {:.2}{} | Chaos: {:.3} (Max: {:.2}) | NATR: {:.2}% (Req: {:.2}%) | Gate: {} | Eligible: {}",
                time_str,
                current_bar,
                format_adaptive_price(current_price),
                regime_str,
                dir_force,
                squeeze,
                mom_sqz_str,
                gate_eval.current_chaos,
                gate_eval.chaos_threshold,
                gate_eval.market_natr_pct,
                gate_eval.required_min_natr_pct,
                gate_status,
                eligible_str
            ))
        } else {
            None
        }
    }

    /// Cập nhật cả phễu hoạt động lẫn 5 làn Scanner Ribbons (`SCANNER_*` khi Scanner `Triggered`).
    pub fn record_scanner_activity(
        &mut self,
        current_bar: usize,
        current_ts: i64,
        decision: &ArbiterDecision,
    ) {
        self.record_scanner_funnel(decision);

        let mut triggered_mask = [false; 5];
        for candidate in &decision.auction_ledger {
            let is_triggered = candidate.status != AuctionStatus::NotTriggered
                && !matches!(candidate.status, AuctionStatus::RegimeIneligible(_));
            if is_triggered {
                triggered_mask[scanner_funnel_index(candidate.scanner_id)] = true;
            }
        }

        for id in ScannerId::ALL {
            let idx = scanner_funnel_index(id);
            if triggered_mask[idx] {
                match self.prev_scanner_ribbon_active[idx] {
                    Some((sb, st, _, _)) => {
                        self.prev_scanner_ribbon_active[idx] =
                            Some((sb, st, current_bar, current_ts));
                    }
                    None => {
                        self.prev_scanner_ribbon_active[idx] =
                            Some((current_bar, current_ts, current_bar, current_ts));
                    }
                }
            } else if let Some((start_bar, start_ts, end_bar, end_ts)) =
                self.prev_scanner_ribbon_active[idx].take()
            {
                self.zones.push(GatekeeperZoneRecord {
                    start_bar,
                    end_bar,
                    start_ts,
                    end_ts,
                    reason: scanner_ribbon_label(id).to_string(),
                    value: None,
                });
            }
        }
    }

    /// Cập nhật bộ đếm phễu hoạt động theo từng Scanner (`Eligible -> Triggered -> Won / Vetoed`)
    pub fn record_scanner_funnel(&mut self, decision: &ArbiterDecision) {
        for candidate in &decision.auction_ledger {
            if matches!(candidate.status, AuctionStatus::RegimeIneligible(_)) {
                continue;
            }
            let idx = scanner_funnel_index(candidate.scanner_id);
            let stats = &mut self.scanner_funnel[idx];
            stats.eligible += 1;
            if candidate.status != AuctionStatus::NotTriggered {
                stats.triggered += 1;
            }
            match candidate.status {
                AuctionStatus::Won => stats.won += 1,
                AuctionStatus::LowConfidence
                | AuctionStatus::ConflictEliminated
                | AuctionStatus::StructuralRiskVeto
                | AuctionStatus::LiquidationRiskVeto
                | AuctionStatus::FrictionalHurdleVeto
                | AuctionStatus::RiskRewardVeto => {
                    stats.vetoed += 1;
                }
                AuctionStatus::RunnerUp
                | AuctionStatus::NotTriggered
                | AuctionStatus::RegimeIneligible(_) => {}
            }
        }
    }

    /// Cập nhật số liệu từ kết quả đấu thầu của Arbiter (Tầng 3: Structural/Liq SL, EV Hurdle, Conflict Deadlock)
    pub fn on_auction_decision(&mut self, decision: &ArbiterDecision) {
        let mut has_conflict = false;
        for candidate in &decision.auction_ledger {
            match candidate.status {
                AuctionStatus::StructuralRiskVeto | AuctionStatus::LiquidationRiskVeto => {
                    self.sniper_structural_sl_vetos += 1;
                }
                AuctionStatus::FrictionalHurdleVeto => {
                    self.ev_hurdle_vetos += 1;
                }
                AuctionStatus::RiskRewardVeto => {
                    self.risk_reward_vetos += 1;
                }
                AuctionStatus::ConflictEliminated => {
                    has_conflict = true;
                }
                _ => {}
            }
        }
        // Đếm Conflict Deadlock theo tick (1 trận hòa gồm 2-3 candidates chỉ tính +1)
        if has_conflict {
            self.conflict_deadlock_vetos += 1;
        }
    }

    /// Theo dõi và ghi nhận chốt chặn Tầng 2 (Boundary Guard cho TrendPB — khớp 1:1 `>=`/`<=` của TrendPBScanner)
    pub fn on_trend_pb_tick(
        &mut self,
        dir_force: f64,
        min_force: f64,
        z_score: f64,
        max_boundary_z: f64,
    ) {
        if dir_force >= min_force && z_score > max_boundary_z {
            self.trend_pb_boundary_long_vetos += 1;
        } else if dir_force <= -min_force && z_score < -max_boundary_z {
            self.trend_pb_boundary_short_vetos += 1;
        }
    }

    /// Ghi nhận lệnh có SL quá hẹp được `InitialSlResolver` nới lên sàn bảo vệ `SL_Floor`
    pub fn on_sl_widened_to_floor(&mut self) {
        self.sl_widened_to_floor += 1;
    }

    /// Ghi nhận lệnh bị từ chối ở bước định cỡ vị thế vì `target_notional < min_order_usd`
    pub fn on_below_min_notional(&mut self) {
        self.below_min_notional_vetos += 1;
    }

    /// Ghi nhận kết quả chẩn đoán 1:1 của `MomentumIgnitionScanner` trên từng tick khi bật `DefenseLedger`.
    pub fn on_momentum_tick(&mut self, drop: MomentumGateDrop) {
        match drop {
            MomentumGateDrop::InvalidOrWarmup => self.momentum_funnel.invalid_or_warmup += 1,
            MomentumGateDrop::NoDirectionOrNeutral => self.momentum_funnel.no_direction_or_neutral += 1,
            MomentumGateDrop::WaitingMicroBarClose => self.momentum_funnel.waiting_micro_bar_close += 1,
            MomentumGateDrop::NoSqueeze => self.momentum_funnel.no_squeeze += 1,
            MomentumGateDrop::NoRisingEdge => self.momentum_funnel.no_rising_edge += 1,
            MomentumGateDrop::Overextended => self.momentum_funnel.overextended += 1,
            MomentumGateDrop::LowActivationScore => self.momentum_funnel.low_activation_score += 1,
            MomentumGateDrop::AdverseOrderflow => self.momentum_funnel.adverse_orderflow += 1,
            MomentumGateDrop::Passed => self.momentum_funnel.passed += 1,
        }
    }

    /// Định dạng bảng phân bố `%` các trạng thái Regime / Veto trên tổng số nến đã quan sát.
    pub fn format_regime_distribution(&self) -> String {
        let total = self.observed_bars.max(1) as f64;
        format!(
            "\n📊 PHÂN BỔ REGIME GATEKEEPER ({} nến đã đánh giá):\n\
             \x20 🟢 TRENDING     : {:>6} bars ({:>5.1}%) [Bull: {} ({:.1}%) | Bear: {} ({:.1}%)]\n\
             \x20 🔵 RANGE_BOUND  : {:>6} bars ({:>5.1}%) [Bull: {} ({:.1}%) | Bear: {} ({:.1}%)]\n\
             \x20 ⚖️ NEUTRAL      : {:>6} bars ({:>5.1}%)\n\
             \x20 🟠 CHAOS_WHIPSAW: {:>6} bars ({:>5.1}%)\n\
             \x20 ⚪ FLATLINE     : {:>6} bars ({:>5.1}%)\n\
             \x20 🟡 FLASH_CRASH  : {:>6} bars ({:>5.1}%)\n\
             \x20 🟣 DATA_ANOMALY : {:>6} bars ({:>5.1}%)",
            self.observed_bars,
            self.trending_bars,
            self.trending_bars as f64 * 100.0 / total,
            self.trending_bull_bars,
            self.trending_bull_bars as f64 * 100.0 / total,
            self.trending_bear_bars,
            self.trending_bear_bars as f64 * 100.0 / total,
            self.range_bound_bars,
            self.range_bound_bars as f64 * 100.0 / total,
            self.range_bull_bars,
            self.range_bull_bars as f64 * 100.0 / total,
            self.range_bear_bars,
            self.range_bear_bars as f64 * 100.0 / total,
            self.neutral_bars,
            self.neutral_bars as f64 * 100.0 / total,
            self.chaos_whipsaw_bars,
            self.chaos_whipsaw_bars as f64 * 100.0 / total,
            self.volatility_flatline_bars,
            self.volatility_flatline_bars as f64 * 100.0 / total,
            self.flash_crash_freeze_bars,
            self.flash_crash_freeze_bars as f64 * 100.0 / total,
            self.data_anomaly_bars,
            self.data_anomaly_bars as f64 * 100.0 / total,
        )
    }

    /// Định dạng Bảng Sổ Cái Tổng Kết Ma Trận Phòng Thủ Vốn (FINAL DEFENSE LEDGER)
    pub fn format_summary_table(&self) -> String {
        let bar_hours = self.effective_bar_secs() / 3600.0;
        let neutral_hours = self.neutral_bars as f64 * bar_hours;
        let chaos_hours = self.chaos_whipsaw_bars as f64 * bar_hours;
        let freeze_hours = self.flash_crash_freeze_bars as f64 * bar_hours;
        let flatline_hours = self.volatility_flatline_bars as f64 * bar_hours;
        let anomaly_hours = self.data_anomaly_bars as f64 * bar_hours;

        let mut lines = Vec::new();
        lines.push("╔═══════════════════════════════════════════════════════════════════════════════════════════════════════╗".to_string());
        lines.push("║ 🛡️ CAPITAL DEFENSE MATRIX: OBSERVABILITY & AUDIT LEDGER                                              ║".to_string());
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 1. TẦNG 1: REGIME GATEKEEPER                                                                         ║".to_string());
        lines.push(format!(
            "║    - Neutral Transition Regime     : {:>8} bars ({:>5.1} hrs đứng ngoài vùng trung tính)               ║",
            self.neutral_bars, neutral_hours
        ));
        lines.push(format!(
            "║    - Chaos Whipsaw Storm Sheltered : {:>8} bars ({:>5.1} hrs né bão hỗn loạn)                        ║",
            self.chaos_whipsaw_bars, chaos_hours
        ));
        lines.push(format!(
            "║    - Flash Crash Shock Frozen      : {:>8} bars ({:>5.1} hrs né sốc sập nến)                         ║",
            self.flash_crash_freeze_bars, freeze_hours
        ));
        lines.push(format!(
            "║    - Volatility Flatline Blocked   : {:>8} bars ({:>5.1} hrs né sàn chết thanh khoản)                ║",
            self.volatility_flatline_bars, flatline_hours
        ));
        lines.push(format!(
            "║    - Data Anomaly Blocked          : {:>8} bars ({:>5.1} hrs né dữ liệu lỗi / NaN)                   ║",
            self.data_anomaly_bars, anomaly_hours
        ));
        lines.push(format!(
            "║    - Veto Transitions (Chaos/Flat) : {:>8} times                                                     ║",
            self.gatekeeper_state_transitions
        ));
        lines.push(format!(
            "║    - Regime Transitions (TR<->RG)  : {:>8} times                                                     ║",
            self.regime_transitions
        ));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 2. TẦNG 2: BOUNDARY GUARD (TrendPB)                                                                  ║".to_string());
        lines.push(format!(
            "║    - Overbought Long Blocked (Z>max): {:>7} signals (Chặn mua đu đỉnh phân phối)                    ║",
            self.trend_pb_boundary_long_vetos
        ));
        lines.push(format!(
            "║    - Oversold Short Blocked (Z<-max): {:>7} signals (Chặn bán tháo hoảng loạn)                     ║",
            self.trend_pb_boundary_short_vetos
        ));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 3. TẦNG 3: ARBITER & RISK EXECUTION GUARD (INITIAL SL / EV / R:R / SIZING / CONFLICT)                ║".to_string());
        lines.push(format!(
            "║    - EV Friction Hurdle Vetoed     : {:>7} proposals (Chặn TP mỏng không bù ma sát sàn)             ║",
            self.ev_hurdle_vetos
        ));
        lines.push(format!(
            "║    - Risk:Reward Ratio Vetoed      : {:>7} proposals (Chặn TP không đạt min_rr_ratio sau SL)       ║",
            self.risk_reward_vetos
        ));
        lines.push(format!(
            "║    - Conflict Deadlock (Flat)      : {:>7} ticks     (Long vs Short ngang sức -> đứng ngoài)        ║",
            self.conflict_deadlock_vetos
        ));
        lines.push(format!(
            "║    - Initial SL Structural Vetoed  : {:>7} proposals (ChasingCeiling / StormFloor / Liq / Anchor)   ║",
            self.sniper_structural_sl_vetos
        ));
        lines.push(format!(
            "║    - Below Min Notional Vetoed     : {:>7} orders    (Size Equity Risk-Parity < min_order_usd)       ║",
            self.below_min_notional_vetos
        ));
        lines.push(format!(
            "║    - Initial SL Widened (SL_Floor) : {:>7} orders    (Nới SL quá hẹp lên sàn bảo vệ SL_Floor)        ║",
            self.sl_widened_to_floor
        ));
        lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
        lines.push("║ 4. TẦNG 4: PER-SCANNER ACTIVITY FUNNEL (Eligible -> Triggered -> Won / Vetoed)                       ║".to_string());
        for id in ScannerId::ALL {
            let s = self.scanner_funnel[scanner_funnel_index(id)];
            lines.push(format!(
                "║    - {:<14} | Eligible: {:>7} | Triggered: {:>6} | Won: {:>5} | Vetoed: {:>6}                ║",
                id.as_str(),
                s.eligible,
                s.triggered,
                s.won,
                s.vetoed
            ));
        }
        if self.momentum_funnel.total() > 0 || self.active_scanners.allows(ScannerId::MomentumIgnition) {
            let mf = &self.momentum_funnel;
            let total_f = mf.total().max(1) as f64;
            lines.push("╠═══════════════════════════════════════════════════════════════════════════════════════════════════════╣".to_string());
            lines.push(format!(
                "║    MOMENTUM_IGN INTERNAL GATE FUNNEL ({:>8} ticks evaluated)                                         ║",
                mf.total()
            ));
            let rows: [(&str, usize); 9] = [
                ("InvalidOrWarmup", mf.invalid_or_warmup),
                ("NoDirectionOrNeutral", mf.no_direction_or_neutral),
                ("WaitingMicroBarClose", mf.waiting_micro_bar_close),
                ("NoSqueeze", mf.no_squeeze),
                ("NoRisingEdge", mf.no_rising_edge),
                ("Overextended", mf.overextended),
                ("LowActivationScore", mf.low_activation_score),
                ("AdverseOrderflow", mf.adverse_orderflow),
                ("Passed", mf.passed),
            ];
            for (label, count) in rows {
                let pct = (count as f64) * 100.0 / total_f;
                lines.push(format!(
                    "║      - {:<22}: {:>8} ticks ({:>5.1}%)                                                        ║",
                    label, count, pct
                ));
            }
        }
        lines.push("╚═══════════════════════════════════════════════════════════════════════════════════════════════════════╝".to_string());

        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gatekeeper::{GateVetoReason, MarketRegime};
    use crate::arbiter::{AuctionCandidate, ScannerId, SignalType};
    use crate::telemetry::format_eligible_scanners;

    #[test]
    fn test_gatekeeper_state_transition_edge_detection() {
        let mut ledger = DefenseLedger::new();

        // 1. Bình thường (PASS)
        let eval_pass = GateEvaluation {
            passed: true,
            veto_reason: None,
            current_chaos: 0.15,
            market_natr_pct: 0.20,
            is_hysteresis_active: false,
            ..Default::default()
        };
        assert!(ledger.on_gatekeeper_tick(100, 100_000, &eval_pass).is_none());

        // 2. Cạnh lên (Rising Edge): Bắt đầu vào bão Chaos
        let eval_chaos = GateEvaluation {
            passed: false,
            veto_reason: Some(GateVetoReason::ChaosWhipsaw),
            current_chaos: 0.35,
            market_natr_pct: 0.20,
            is_hysteresis_active: false,
            chaos_threshold: 0.65,
            ..Default::default()
        };
        let msg_engaged = ledger.on_gatekeeper_tick(101, 101_000, &eval_chaos);
        assert!(msg_engaged.is_some());
        assert!(msg_engaged.unwrap().contains("[GATEKEEPER ENGAGED]"));
        assert_eq!(ledger.chaos_whipsaw_bars, 1);
        assert_eq!(ledger.gatekeeper_state_transitions, 1);

        // 3. Trong bão (No spam): Bar 102 tiếp tục bão
        let msg_stay = ledger.on_gatekeeper_tick(102, 102_000, &eval_chaos);
        assert!(msg_stay.is_none(), "Trong bão không được spam log!");
        assert_eq!(ledger.chaos_whipsaw_bars, 2);
        assert_eq!(ledger.gatekeeper_state_transitions, 1);

        // 4. Cạnh xuống (Falling Edge): Hết bão ở Bar 150
        let msg_disengaged = ledger.on_gatekeeper_tick(150, 150_000, &eval_pass);
        assert!(msg_disengaged.is_some());
        let disengage_str = msg_disengaged.unwrap();
        assert!(disengage_str.contains("[GATEKEEPER DISENGAGED]"));
        assert!(disengage_str.contains("Storm Duration: 49 bars"));
        assert_eq!(ledger.gatekeeper_state_transitions, 2);

        // 5. Kiểm tra export zones (inclusive tại cây nến cuối cùng trong bão: bar 102, không lấn sang bar 150)
        assert_eq!(ledger.zones.len(), 1);
        assert_eq!(ledger.zones[0].start_bar, 101);
        assert_eq!(ledger.zones[0].end_bar, 102);
        assert_eq!(ledger.zones[0].start_ts, 101_000);
        assert_eq!(ledger.zones[0].end_ts, 102_000);
        assert!(ledger.export_zones_json().contains("CHAOS_WHIPSAW"));
    }

    #[test]
    fn test_gatekeeper_hourly_heartbeat() {
        let mut ledger = DefenseLedger::new();
        let eval_flatline = GateEvaluation {
            passed: false,
            veto_reason: Some(GateVetoReason::MacroFlatline),
            current_chaos: 0.10,
            market_natr_pct: 0.15,
            required_min_natr_pct: 0.25,
            ..Default::default()
        };

        // Lần đầu tiên gọi heartbeat (bar 100): chỉ lưu mốc ban đầu, chưa phát
        let hb_init = ledger.check_hourly_heartbeat(100, 0, 2500.0, &eval_flatline, 0.05, 1.20);
        assert!(hb_init.is_none());

        // Sau 30 bars (chưa đủ 60 bars): chưa phát
        let hb_early = ledger.check_hourly_heartbeat(130, 0, 2502.0, &eval_flatline, 0.05, 1.20);
        assert!(hb_early.is_none());

        // Sau 60 bars (bar 160): phát ra heartbeat!
        let hb_60 = ledger.check_hourly_heartbeat(160, 0, 2505.0, &eval_flatline, 0.05, 1.20);
        assert!(hb_60.is_some());
        let msg = hb_60.unwrap();
        assert!(msg.contains("[MARKET HEARTBEAT"));
        assert!(msg.contains("MACRO_FLATLINE"));
        assert!(msg.contains("NATR: 0.15% (Req: 0.25%)"));
    }

    #[test]
    fn test_hourly_heartbeat_timestamp_based_in_actor_sliding_window() {
        let mut ledger = DefenseLedger::new();
        let eval_trending = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            veto_reason: None,
            current_chaos: 0.12,
            market_natr_pct: 1.85,
            required_min_natr_pct: 1.20,
            chaos_threshold: 0.35,
            ..Default::default()
        };

        // Giả lập môi trường Live/Paper Actor: current_bar luôn cố định là 57599
        let fixed_bar = 57599;
        let start_ts = 1_700_000_000_000i64; // Epoch ms

        // 1. Tick đầu tiên: khởi tạo mốc thời gian
        let hb_init = ledger.check_hourly_heartbeat(fixed_bar, start_ts, 2650.0, &eval_trending, 0.15, 0.40);
        assert!(hb_init.is_none());

        // 2. Sau 59 phút (59 * 60_000 ms): Chưa đủ 60 phút -> chưa phát
        let ts_59m = start_ts + 59 * 60 * 1000;
        let hb_59m = ledger.check_hourly_heartbeat(fixed_bar, ts_59m, 2655.0, &eval_trending, 0.16, 0.38);
        assert!(hb_59m.is_none(), "Chưa đủ 60 phút không được phát heartbeat!");

        // 3. Đúng 60 phút (60 * 60_000 ms): Đủ 60 phút -> PHẢI PHÁT HEARTBEAT dù current_bar vẫn là 57599!
        let ts_60m = start_ts + 60 * 60 * 1000;
        let hb_60m = ledger.check_hourly_heartbeat(fixed_bar, ts_60m, 2660.0, &eval_trending, 0.18, 0.35);
        assert!(hb_60m.is_some(), "Sau 60 phút timestamp thực tế, heartbeat bắt buộc phải nổ!");
        
        let msg = hb_60m.unwrap();
        assert!(msg.contains("[MARKET HEARTBEAT"));
        assert!(msg.contains("Regime: TRENDING"));
        assert!(msg.contains("Dir_Force: +0.18"));
        assert!(msg.contains("Gate: PASS"));
        assert!(msg.contains("Eligible: [ClimaxRev, TrendPB, MomIGN]"));
    }

    #[test]
    fn test_tier2_trend_pb_counters() {
        let mut ledger = DefenseLedger::new();

        // Boundary Guard Long triggered (khớp 1:1 `>=` của TrendPBScanner)
        ledger.on_trend_pb_tick(0.05, 0.05, 0.70, 0.50);
        assert_eq!(ledger.trend_pb_boundary_long_vetos, 1);

        // Boundary Guard Short triggered (khớp 1:1 `<=` của TrendPBScanner)
        ledger.on_trend_pb_tick(-0.05, 0.05, -0.70, 0.50);
        assert_eq!(ledger.trend_pb_boundary_short_vetos, 1);

        // Không đếm khi lực định hướng yếu hơn min_force
        ledger.on_trend_pb_tick(0.04, 0.05, 1.20, 0.50);
        assert_eq!(ledger.trend_pb_boundary_long_vetos, 1);
    }

    #[test]
    fn test_tier3_sniper_veto_and_clamping_counters() {
        let mut ledger = DefenseLedger::new();

        use crate::gatekeeper::GateEvaluation;

        let decision = ArbiterDecision {
            is_approved: false,
            final_signal: None,
            winning_scanner: None,
            final_confidence: 0.0,
            final_sl: None,
            final_atr_ref: None,
            final_tp: None,
            chaos_val: 0.15,
            gate_veto: None,
            gate_eval: GateEvaluation::default(),
            active_scanners: ActiveScanners::all(),
            auction_ledger: vec![
                AuctionCandidate {
                    scanner_id: ScannerId::AbsorptionScout,
                    signal_type: Some(SignalType::Long),
                    raw_score: 0.75,
                    confidence: 0.75,
                    status: AuctionStatus::StructuralRiskVeto,
                    reason: "Inverted SL".to_string(),
                },
                AuctionCandidate {
                    scanner_id: ScannerId::RangeOscillator,
                    signal_type: Some(SignalType::Short),
                    raw_score: 0.70,
                    confidence: 0.70,
                    status: AuctionStatus::FrictionalHurdleVeto,
                    reason: "Explicit TP too thin".to_string(),
                },
                AuctionCandidate {
                    scanner_id: ScannerId::ClimaxReversal,
                    signal_type: Some(SignalType::Long),
                    raw_score: 0.72,
                    confidence: 0.72,
                    status: AuctionStatus::RiskRewardVeto,
                    reason: "R:R 0.80 < min_rr_ratio 1.20".to_string(),
                },
                AuctionCandidate {
                    scanner_id: ScannerId::TrendPullback,
                    signal_type: Some(SignalType::Long),
                    raw_score: 0.80,
                    confidence: 0.80,
                    status: AuctionStatus::ConflictEliminated,
                    reason: "Deadlock".to_string(),
                },
                AuctionCandidate {
                    scanner_id: ScannerId::MomentumIgnition,
                    signal_type: Some(SignalType::Short),
                    raw_score: 0.78,
                    confidence: 0.78,
                    status: AuctionStatus::ConflictEliminated,
                    reason: "Deadlock".to_string(),
                },
            ],
        };

        ledger.on_auction_decision(&decision);
        ledger.record_scanner_funnel(&decision);
        assert_eq!(ledger.sniper_structural_sl_vetos, 1);
        assert_eq!(ledger.ev_hurdle_vetos, 1);
        assert_eq!(ledger.risk_reward_vetos, 1);
        assert_eq!(
            ledger.conflict_deadlock_vetos, 1,
            "1 trận ConflictEliminated gồm 2 candidates chỉ được đếm +1 tick!"
        );
        assert_eq!(ledger.scanner_funnel[scanner_funnel_index(ScannerId::RangeOscillator)].eligible, 1);
        assert_eq!(ledger.scanner_funnel[scanner_funnel_index(ScannerId::RangeOscillator)].vetoed, 1);
        assert_eq!(ledger.scanner_funnel[scanner_funnel_index(ScannerId::ClimaxReversal)].vetoed, 1);
        assert_eq!(ledger.scanner_funnel[scanner_funnel_index(ScannerId::MomentumIgnition)].triggered, 1);

        ledger.on_sl_widened_to_floor();
        ledger.on_below_min_notional();
        assert_eq!(ledger.sl_widened_to_floor, 1);
        assert_eq!(ledger.below_min_notional_vetos, 1);

        let summary = ledger.format_summary_table();
        assert!(summary.contains("CAPITAL DEFENSE MATRIX: OBSERVABILITY & AUDIT LEDGER"));
        assert!(summary.contains("Initial SL Structural Vetoed"));
        assert!(summary.contains("Risk:Reward Ratio Vetoed"));
        assert!(summary.contains("Below Min Notional Vetoed"));
        assert!(summary.contains("Initial SL Widened (SL_Floor)"));
        assert!(summary.contains("Flash Crash Shock Frozen"));
        assert!(summary.contains("Data Anomaly Blocked"));
        assert!(summary.contains("EV Friction Hurdle Vetoed"));
        assert!(summary.contains("Conflict Deadlock (Flat)"));
        assert!(summary.contains("PER-SCANNER ACTIVITY FUNNEL"));
        assert!(!summary.contains("15% ROE"), "Không được còn nhãn cũ '15% ROE' trong bảng tổng kết!");
        assert!(!summary.contains("Playbook"), "Không được còn dòng chết 'Playbook Cap' trong bảng tổng kết!");
    }

    #[test]
    fn test_gatekeeper_flash_crash_freeze_edge_detection() {
        let mut ledger = DefenseLedger::new();

        let eval_shock = GateEvaluation {
            passed: false,
            veto_reason: Some(GateVetoReason::FlashCrashFreeze),
            current_chaos: 0.30,
            market_natr_pct: 0.80,
            is_shock_freeze_active: true,
            ..Default::default()
        };

        let msg_start = ledger.on_gatekeeper_tick(100, 100_000, &eval_shock);
        assert!(msg_start.is_some());
        let alert = msg_start.unwrap();
        assert!(alert.contains("FlashCrashFreeze"));
        assert!(alert.contains("Kinetic Shock detected in lookback"));
        assert_eq!(ledger.flash_crash_freeze_bars, 1);
        assert_eq!(ledger.gatekeeper_state_transitions, 1);

        // Nến kế tiếp vẫn bị freeze: không phát lại alert nhưng tăng số bar
        let msg_cont = ledger.on_gatekeeper_tick(101, 101_000, &eval_shock);
        assert!(msg_cont.is_none());
        assert_eq!(ledger.flash_crash_freeze_bars, 2);

        // Hết freeze: quay lại PASS
        let eval_pass = GateEvaluation {
            passed: true,
            veto_reason: None,
            current_chaos: 0.20,
            market_natr_pct: 0.50,
            is_shock_freeze_active: false,
            ..Default::default()
        };
        let msg_end = ledger.on_gatekeeper_tick(120, 120_000, &eval_pass);
        assert!(msg_end.is_some());
        assert_eq!(ledger.gatekeeper_state_transitions, 2);
        assert_eq!(ledger.zones.len(), 1);
        assert_eq!(ledger.zones[0].reason, "FLASH_CRASH_FREEZE");
    }

    #[test]
    fn test_ledger_4c3_storm_transition_alert_sliding_window_duration_and_non_1m_hours() {
        let mut ledger = DefenseLedger::new();
        // Kiểm chứng fallback default & lọc giá trị bẩn cho base_bar_secs
        assert!((ledger.effective_bar_secs() - 60.0).abs() < 1e-12);
        ledger.set_base_bar_secs(f64::NAN);
        assert!((ledger.effective_bar_secs() - 60.0).abs() < 1e-12);
        ledger.set_base_bar_secs(900.0); // Khung 15m (900s)
        assert!((ledger.effective_bar_secs() - 900.0).abs() < 1e-12);

        let eval_chaos = GateEvaluation {
            passed: false,
            veto_reason: Some(GateVetoReason::ChaosWhipsaw),
            current_chaos: 0.80,
            chaos_threshold: 0.65,
            market_natr_pct: 1.20,
            ..Default::default()
        };
        let eval_shock = GateEvaluation {
            passed: false,
            veto_reason: Some(GateVetoReason::FlashCrashFreeze),
            current_chaos: 0.85,
            market_natr_pct: 2.50,
            is_shock_freeze_active: true,
            ..Default::default()
        };
        let eval_anomaly = GateEvaluation {
            passed: false,
            veto_reason: Some(GateVetoReason::DataAnomaly),
            ..Default::default()
        };
        let eval_pass = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            veto_reason: None,
            current_chaos: 0.20,
            market_natr_pct: 0.80,
            ..Default::default()
        };

        // 1. Live Sliding Window: bar index cố định ở 57599 nhưng bão chuyển Chaos -> FlashCrashFreeze
        let fixed_bar = 57599;
        let t0: i64 = 1_700_000_000_000;
        let m1 = ledger.on_gatekeeper_tick(fixed_bar, t0, &eval_chaos);
        assert!(m1.is_some() && m1.unwrap().contains("ChaosWhipsaw"));
        assert_eq!(ledger.gatekeeper_state_transitions, 1);

        // Chuyển thẳng sang FlashCrashFreeze: KHÔNG ĐƯỢC NUỐT CẢNH BÁO và chỉ tăng transitions lên 2!
        let m2 = ledger.on_gatekeeper_tick(fixed_bar, t0 + 900_000, &eval_shock);
        assert!(
            m2.as_deref().map(|s| s.contains("FlashCrashFreeze")).unwrap_or(false),
            "Chuyển từ ChaosWhipsaw sang FlashCrashFreeze bắt buộc phải phát cảnh báo ENGAGED!"
        );
        assert_eq!(ledger.gatekeeper_state_transitions, 2);
        // Thêm 3 ticks FlashCrashFreeze trên Sliding Window -> tổng 4 bars 15m (= 1.0 hrs)
        for k in 2..=4 {
            assert!(ledger.on_gatekeeper_tick(fixed_bar, t0 + k * 900_000, &eval_shock).is_none());
        }
        assert_eq!(ledger.flash_crash_freeze_bars, 4);

        // Tan bão trên Sliding Window -> Storm Duration phải là 4 bars (không còn 0 bars!)
        let m_end = ledger.on_gatekeeper_tick(fixed_bar, t0 + 5 * 900_000, &eval_pass)
            .expect("Tan bão phải phát DISENGAGED!");
        assert!(
            m_end.contains("Storm Duration: 4 bars"),
            "Sliding Window phải đếm đúng 4 bars thay vì 0 bars! Actual: {}",
            m_end
        );
        assert_eq!(ledger.gatekeeper_state_transitions, 3);

        // 2. DataAnomaly tăng data_anomaly_bars & bảng tổng kết tính giờ theo 15m (4 bars * 900s = 1.0 hrs)
        let _ = ledger.on_gatekeeper_tick(fixed_bar, t0 + 6 * 900_000, &eval_anomaly);
        assert_eq!(ledger.data_anomaly_bars, 1);
        let summary = ledger.format_summary_table();
        assert!(
            summary.contains("4 bars (  1.0 hrs né sốc sập nến)"),
            "4 bars khung 15m phải bằng 1.0 hrs (không chia cứng /60.0)!\n{}",
            summary
        );

        // 3. Heartbeat không timestamp bắt đầu từ bar == 0 trên khung 15m phải nổ sau đúng 4 bars (1 giờ)
        let mut hb_ledger = DefenseLedger::new();
        hb_ledger.set_base_bar_secs(900.0);
        assert!(hb_ledger.check_hourly_heartbeat(0, 0, 1.08425, &eval_pass, 0.2, 0.3).is_none());
        assert!(hb_ledger.check_hourly_heartbeat(3, 0, 1.08425, &eval_pass, 0.2, 0.3).is_none());
        let hb_msg = hb_ledger
            .check_hourly_heartbeat(4, 0, 1.08425, &eval_pass, 0.2, 0.3)
            .expect("Heartbeat khung 15m bắt đầu từ bar 0 phải nổ đúng ở bar 4!");
        assert!(hb_msg.contains("Price: 1.08425"), "Heartbeat phải hiển thị đủ 5 chữ số Forex! Actual: {}", hb_msg);
    }

    #[test]
    fn test_telemetry_4c3_adaptive_price_and_veto_tier_priority() {
        use ferro_trade::backtest::manager::IndicatorManager;
        use ferro_trade::broker::position::Position;
        use ferro_trade::data::{DataView, RawDataCache};
        use ferro_trade::strategy::TickContext;
        use smallvec::SmallVec;
        use crate::matrix::MarketMatrixV3;
        use crate::sensors::HeliosSensors;
        use crate::telemetry::DecisionCardFormatter;

        // 1. Kiểm chứng thang giá đa tài sản Universal
        assert_eq!(format_adaptive_price(68500.5), "68500.50");
        assert_eq!(format_adaptive_price(15.423), "15.4230");
        assert_eq!(format_adaptive_price(1.08425), "1.08425");
        assert_eq!(format_adaptive_price(0.15234), "0.15234");
        assert_eq!(format_adaptive_price(0.00001045), "0.00001045");
        assert_eq!(format_adaptive_price(1.23e-10), "1.230e-10");
        assert_eq!(format_adaptive_price(-0.0), "0.00");
        assert_eq!(format_adaptive_price(f64::NAN), "N/A");

        // 2. Kiểm chứng DRY Eligible Scanners khớp 100% với eligibility.rs
        assert_eq!(format_eligible_scanners(MarketRegime::Trending), "[ClimaxRev, TrendPB, MomIGN]");
        assert_eq!(format_eligible_scanners(MarketRegime::RangeBound), "[RangeOsc, ClimaxRev, AbsScout, MomIGN]");
        assert_eq!(format_eligible_scanners(MarketRegime::TurbulentChaos), "[] (All Blocked)");

        // 3. Kiểm chứng ưu tiên Veto Tier: RegimeIneligible KHÔNG được nuốt Liquidation / EV / Conflict!
        let len = 5;
        let raw_cache = RawDataCache::from_vectors(
            vec![0i64; len], // ts == 0 -> phải in "Bar #4", KHÔNG in "1970-01-01"!
            vec![0.000010; len],
            vec![0.000011; len],
            vec![0.000009; len],
            vec![0.000010; len],
            vec![1000.0; len],
        );
        let dv = DataView::new(raw_cache);
        let im = IndicatorManager::new();
        let trades = Vec::new();
        let mut actions = SmallVec::new();
        let tick = TickContext {
            i: 4,
            equity: 100.0,
            data_view: &dv,
            indicator_manager: &im,
            trades: &trades,
            last_closed_trade: None,
            actions: &mut actions,
            position: Position::default(),
        };
        let sensors = HeliosSensors::default();
        let matrix = MarketMatrixV3::default();

        let mut dec_liq = ArbiterDecision::default();
        dec_liq.gate_eval.regime = MarketRegime::Trending;
        dec_liq.auction_ledger = vec![
            AuctionCandidate {
                scanner_id: ScannerId::RangeOscillator,
                signal_type: None,
                raw_score: 0.0,
                confidence: 0.0,
                status: AuctionStatus::RegimeIneligible(MarketRegime::Trending),
                reason: "Disabled in Trending".to_string(),
            },
            AuctionCandidate {
                scanner_id: ScannerId::TrendPullback,
                signal_type: Some(SignalType::Long),
                raw_score: 0.85,
                confidence: 0.85,
                status: AuctionStatus::LiquidationRiskVeto,
                reason: "Kamikaze SL".to_string(),
            },
        ];
        let card_liq = DecisionCardFormatter::format_veto_card(&tick, &sensors, &matrix, &dec_liq, 0.00001045, 20.0);
        assert!(card_liq.contains("TIER 3 (LIQUIDATION GUARD)"), "LiquidationRiskVeto phải thắng RegimeIneligible!\n{}", card_liq);
        assert!(card_liq.contains("Time: Bar #4"), "ts == 0 phải fallback về 'Bar #4' thay vì 1970-01-01!\n{}", card_liq);
        assert!(card_liq.contains("Price: 0.00001045"), "Veto Card phải hiển thị chuẩn giá sub-cent!\n{}", card_liq);

        let mut dec_conflict = dec_liq.clone();
        dec_conflict.auction_ledger[1].status = AuctionStatus::ConflictEliminated;
        let card_conflict = DecisionCardFormatter::format_veto_card(&tick, &sensors, &matrix, &dec_conflict, 1.08425, 20.0);
        assert!(
            card_conflict.contains("TIER 2 (ARBITER CONFLICT DEADLOCK)"),
            "ConflictEliminated phải hiển thị TIER 2 thay vì bị RegimeIneligible nuốt!\n{}",
            card_conflict
        );
    }

    #[test]
    fn test_sprint0_regime_zones_counters_ribbons_and_masked_eligibility() {
        let mut ledger = DefenseLedger::new();
        assert_eq!(ledger.active_scanners, ActiveScanners::all());
        ledger.set_active_scanners(ActiveScanners::only(ScannerId::MomentumIgnition));

        let eval_trending = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            veto_reason: None,
            current_chaos: 0.15,
            market_natr_pct: 1.2,
            required_min_natr_pct: 0.25,
            chaos_threshold: 0.65,
            ..Default::default()
        };
        let eval_range = GateEvaluation {
            passed: true,
            regime: MarketRegime::RangeBound,
            veto_reason: None,
            current_chaos: 0.12,
            market_natr_pct: 1.0,
            required_min_natr_pct: 0.25,
            chaos_threshold: 0.65,
            ..Default::default()
        };

        // 1. Triggered MomentumIgnition ở Trending bar 10, không trigger ở bar 11, đổi RangeBound ở bar 12
        let dec_triggered = ArbiterDecision {
            active_scanners: ActiveScanners::only(ScannerId::MomentumIgnition),
            gate_eval: eval_trending.clone(),
            auction_ledger: vec![
                AuctionCandidate {
                    scanner_id: ScannerId::TrendPullback,
                    signal_type: None,
                    raw_score: 0.0,
                    confidence: 0.0,
                    status: AuctionStatus::RegimeIneligible(MarketRegime::Trending),
                    reason: "Disabled by ActiveScanners".to_string(),
                },
                AuctionCandidate {
                    scanner_id: ScannerId::MomentumIgnition,
                    signal_type: Some(SignalType::Long),
                    raw_score: 0.72,
                    confidence: 0.72,
                    status: AuctionStatus::Won,
                    reason: "Won".to_string(),
                },
            ],
            ..Default::default()
        };
        ledger.record_scanner_activity(10, 10_000, &dec_triggered);
        let _ = ledger.on_gatekeeper_tick(10, 10_000, &eval_trending);

        let dec_idle = ArbiterDecision {
            active_scanners: ActiveScanners::only(ScannerId::MomentumIgnition),
            gate_eval: eval_trending.clone(),
            auction_ledger: vec![AuctionCandidate {
                scanner_id: ScannerId::MomentumIgnition,
                signal_type: None,
                raw_score: 0.0,
                confidence: 0.0,
                status: AuctionStatus::NotTriggered,
                reason: "Not triggered".to_string(),
            }],
            ..Default::default()
        };
        ledger.record_scanner_activity(11, 11_000, &dec_idle);
        let _ = ledger.on_gatekeeper_tick(11, 11_000, &eval_trending);
        let _ = ledger.on_gatekeeper_tick(12, 12_000, &eval_range);

        assert_eq!(ledger.observed_bars, 3);
        assert_eq!(ledger.trending_bars, 2);
        assert_eq!(ledger.range_bound_bars, 1);

        let zones: Vec<GatekeeperZoneRecord> =
            serde_json::from_str(&ledger.export_zones_json()).unwrap();
        assert!(zones.iter().any(|z| {
            z.reason == "REGIME_TRENDING" && z.start_bar == 10 && z.end_bar == 11
        }));
        assert!(zones.iter().any(|z| {
            z.reason == "REGIME_RANGE_BOUND" && z.start_bar == 12 && z.end_bar == 12
        }));
        assert!(zones.iter().any(|z| {
            z.reason == "SCANNER_MOMENTUM_IGN" && z.start_bar == 10 && z.end_bar == 10
        }));

        // Kiểm chứng Heartbeat hiển thị Eligible đã lọc theo ActiveScanners
        let _ = ledger.check_hourly_heartbeat(10, 10_000, 100.0, &eval_trending, 0.1, 0.5);
        let hb = ledger
            .check_hourly_heartbeat(11, 10_000 + 3_600_000, 101.0, &eval_trending, 0.1, 0.5)
            .expect("Heartbeat phải phát sau 60 phút!");
        assert!(hb.contains("Eligible: [MomIGN]"), "Heartbeat phải chỉ liệt kê MomIGN! Actual: {}", hb);
    }

    #[test]
    fn test_v1b_neutral_bars_counter_and_open_position_gate_tick() {
        let mut ledger = DefenseLedger::new();
        let eval_neutral = GateEvaluation {
            passed: true,
            regime: MarketRegime::Neutral,
            veto_reason: None,
            current_chaos: 0.12,
            market_natr_pct: 0.55,
            required_min_natr_pct: 0.25,
            chaos_threshold: 0.65,
            ..Default::default()
        };
        let eval_trending = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            veto_reason: None,
            current_chaos: 0.15,
            market_natr_pct: 1.20,
            required_min_natr_pct: 0.25,
            chaos_threshold: 0.65,
            ..Default::default()
        };

        assert!(ledger.on_open_position_gate_tick(10, 10_000, 100.0, &eval_trending, 0.2, 0.3).is_none());
        assert!(ledger.on_open_position_gate_tick(11, 11_000, 100.5, &eval_neutral, 0.05, 0.4).is_none());
        assert!(ledger.on_open_position_gate_tick(12, 12_000, 100.6, &eval_neutral, 0.04, 0.4).is_none());

        assert_eq!(ledger.observed_bars, 3);
        assert_eq!(ledger.trending_bars, 1);
        assert_eq!(ledger.neutral_bars, 2);

        let dist = ledger.format_regime_distribution();
        assert!(dist.contains("NEUTRAL      :      2 bars ( 66.7%)"), "Actual:\n{}", dist);
        let summary = ledger.format_summary_table();
        assert!(summary.contains("Neutral Transition Regime     :        2 bars"), "Actual:\n{}", summary);
    }

    #[test]
    fn test_v1c_momentum_funnel_breakdown_and_summary_table() {
        let mut ledger = DefenseLedger::new();
        ledger.on_momentum_tick(MomentumGateDrop::InvalidOrWarmup);
        ledger.on_momentum_tick(MomentumGateDrop::NoDirectionOrNeutral);
        ledger.on_momentum_tick(MomentumGateDrop::NoDirectionOrNeutral);
        ledger.on_momentum_tick(MomentumGateDrop::WaitingMicroBarClose);
        ledger.on_momentum_tick(MomentumGateDrop::NoSqueeze);
        ledger.on_momentum_tick(MomentumGateDrop::NoRisingEdge);
        ledger.on_momentum_tick(MomentumGateDrop::Overextended);
        ledger.on_momentum_tick(MomentumGateDrop::LowActivationScore);
        ledger.on_momentum_tick(MomentumGateDrop::AdverseOrderflow);
        ledger.on_momentum_tick(MomentumGateDrop::Passed);
        ledger.on_momentum_tick(MomentumGateDrop::Passed);

        assert_eq!(ledger.momentum_funnel.total(), 11);
        assert_eq!(ledger.momentum_funnel.invalid_or_warmup, 1);
        assert_eq!(ledger.momentum_funnel.no_direction_or_neutral, 2);
        assert_eq!(ledger.momentum_funnel.waiting_micro_bar_close, 1);
        assert_eq!(ledger.momentum_funnel.no_squeeze, 1);
        assert_eq!(ledger.momentum_funnel.no_rising_edge, 1);
        assert_eq!(ledger.momentum_funnel.overextended, 1);
        assert_eq!(ledger.momentum_funnel.low_activation_score, 1);
        assert_eq!(ledger.momentum_funnel.adverse_orderflow, 1);
        assert_eq!(ledger.momentum_funnel.passed, 2);

        let summary = ledger.format_summary_table();
        assert!(summary.contains("MOMENTUM_IGN INTERNAL GATE FUNNEL (      11 ticks evaluated)"), "Actual:\n{}", summary);
        assert!(summary.contains("NoDirectionOrNeutral  :        2 ticks ( 18.2%)"), "Actual:\n{}", summary);
        assert!(summary.contains("WaitingMicroBarClose  :        1 ticks (  9.1%)"), "Actual:\n{}", summary);
        assert!(summary.contains("LowActivationScore    :        1 ticks (  9.1%)"), "Actual:\n{}", summary);
        assert!(summary.contains("Passed                :        2 ticks ( 18.2%)"), "Actual:\n{}", summary);
    }

    #[test]
    fn test_regime_transitions_separated_from_veto_and_ignores_chaos_blip() {
        let mut ledger = DefenseLedger::new();
        let ev_tr = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            ..Default::default()
        };
        let ev_rg = GateEvaluation {
            passed: true,
            regime: MarketRegime::RangeBound,
            ..Default::default()
        };
        let ev_ch = GateEvaluation {
            passed: false,
            regime: MarketRegime::TurbulentChaos,
            veto_reason: Some(GateVetoReason::ChaosWhipsaw),
            ..Default::default()
        };

        let _ = ledger.on_gatekeeper_tick(0, 60_000, &ev_tr);
        let _ = ledger.on_gatekeeper_tick(1, 120_000, &ev_ch);
        let _ = ledger.on_gatekeeper_tick(2, 180_000, &ev_tr); // TR -> CHAOS -> TR: 0 regime flips!
        assert_eq!(ledger.gatekeeper_state_transitions, 2);
        assert_eq!(ledger.regime_transitions, 0);

        let _ = ledger.on_gatekeeper_tick(3, 240_000, &ev_rg); // TR -> RG: 1 flip
        let _ = ledger.on_gatekeeper_tick(4, 300_000, &ev_tr); // RG -> TR: 2 flips
        assert_eq!(ledger.gatekeeper_state_transitions, 2);
        assert_eq!(ledger.regime_transitions, 2);
        let summary = ledger.format_summary_table();
        assert!(summary.contains("Veto Transitions (Chaos/Flat) :        2 times"), "Actual:\n{}", summary);
        assert!(summary.contains("Regime Transitions (TR<->RG)  :        2 times"), "Actual:\n{}", summary);
    }

    #[test]
    fn test_v1c_hourly_heartbeat_with_mom_squeeze() {
        let eval_trending = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            veto_reason: None,
            current_chaos: 0.12,
            market_natr_pct: 1.50,
            required_min_natr_pct: 0.25,
            chaos_threshold: 0.65,
            ..Default::default()
        };

        // 1. Khi MomentumIgnition bật + mom_squeeze = Some(0.62) -> in "| MomSqz: 0.62"
        let mut ledger_mom = DefenseLedger::new();
        ledger_mom.set_active_scanners(ActiveScanners::only(ScannerId::MomentumIgnition));
        let start_ts = 1_700_000_000_000i64;
        assert!(ledger_mom
            .check_hourly_heartbeat_with_mom(0, start_ts, 2500.0, &eval_trending, 0.20, 0.40, Some(0.62))
            .is_none());
        let hb_with_mom = ledger_mom
            .check_hourly_heartbeat_with_mom(60, start_ts + 3_600_000, 2510.0, &eval_trending, 0.22, 0.41, Some(0.62))
            .expect("Heartbeat phải phát sau 60 phút!");
        assert!(hb_with_mom.contains("| MomSqz: 0.62"), "Actual: {}", hb_with_mom);

        // 2. Khi MomentumIgnition tắt -> KHÔNG in MomSqz dù truyền Some(0.62)
        let mut ledger_other = DefenseLedger::new();
        ledger_other.set_active_scanners(ActiveScanners::only(ScannerId::TrendPullback));
        assert!(ledger_other
            .check_hourly_heartbeat_with_mom(0, start_ts, 2500.0, &eval_trending, 0.20, 0.40, Some(0.62))
            .is_none());
        let hb_no_mom = ledger_other
            .check_hourly_heartbeat_with_mom(60, start_ts + 3_600_000, 2510.0, &eval_trending, 0.22, 0.41, Some(0.62))
            .expect("Heartbeat phải phát sau 60 phút!");
        assert!(!hb_no_mom.contains("MomSqz:"), "Actual: {}", hb_no_mom);

        // 3. Khi mom_squeeze = None -> KHÔNG in MomSqz
        let mut ledger_none = DefenseLedger::new();
        ledger_none.set_active_scanners(ActiveScanners::all());
        assert!(ledger_none
            .check_hourly_heartbeat_with_mom(0, start_ts, 2500.0, &eval_trending, 0.20, 0.40, None)
            .is_none());
        let hb_none = ledger_none
            .check_hourly_heartbeat_with_mom(60, start_ts + 3_600_000, 2510.0, &eval_trending, 0.22, 0.41, None)
            .expect("Heartbeat phải phát sau 60 phút!");
        assert!(!hb_none.contains("MomSqz:"), "Actual: {}", hb_none);
    }

    #[test]
    fn test_defense_ledger_splits_trending_bull_and_bear_zones() {
        let mut ledger = DefenseLedger::new();
        let eval_bull = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            trend_direction: crate::types::TrendDirection::Bullish,
            ..Default::default()
        };
        let eval_bear = GateEvaluation {
            passed: true,
            regime: MarketRegime::Trending,
            trend_direction: crate::types::TrendDirection::Bearish,
            ..Default::default()
        };

        let _ = ledger.on_gatekeeper_tick(1, 60_000, &eval_bull);
        let _ = ledger.on_gatekeeper_tick(2, 120_000, &eval_bull);
        let _ = ledger.on_gatekeeper_tick(3, 180_000, &eval_bear);
        let _ = ledger.on_gatekeeper_tick(4, 240_000, &GateEvaluation::default());

        assert_eq!(ledger.trending_bars, 3);
        assert_eq!(ledger.trending_bull_bars, 2);
        assert_eq!(ledger.trending_bear_bars, 1);

        let zones: Vec<GatekeeperZoneRecord> =
            serde_json::from_str(&ledger.export_zones_json()).unwrap();
        assert!(zones.iter().any(|z| z.reason == "REGIME_TRENDING" && z.start_bar == 1 && z.end_bar == 3));
        assert!(zones.iter().any(|z| z.reason == "DIR_BULL" && z.start_bar == 1 && z.end_bar == 2));
        assert!(zones.iter().any(|z| z.reason == "DIR_BEAR" && z.start_bar == 3 && z.end_bar == 3));

        let dist = ledger.format_regime_distribution();
        assert!(dist.contains("Bull: 2"), "Actual: {}", dist);
        assert!(dist.contains("Bear: 1"), "Actual: {}", dist);
    }
}

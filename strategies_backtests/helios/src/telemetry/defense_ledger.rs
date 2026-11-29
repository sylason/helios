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
use crate::arbiter::{ArbiterDecision, AuctionStatus};
use crate::types::ScannerId;
use crate::telemetry::{format_adaptive_price, format_eligible_scanners};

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
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ScannerFunnelStats {
    pub eligible: usize,
    pub triggered: usize,
    pub won: usize,
    pub vetoed: usize,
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
    /// Tổng số lần chuyển đổi trạng thái (Vào bão / Đổi bão / Ra khỏi bão)
    pub gatekeeper_state_transitions: usize,
    /// Trạng thái Veto trước đó để bắt sự kiện biên (Edge Detection)
    pub prev_gate_veto: Option<GateVetoReason>,
    /// Mốc thanh nến bắt đầu rơi vào bão
    pub veto_start_bar: usize,
    /// Mốc thời gian bắt đầu rơi vào bão (ms)
    pub veto_start_ts: i64,
    /// Số thanh nến tích lũy trong cơn bão hiện tại (miễn nhiễm Sliding Window cố định bar index trên Live/Paper)
    pub active_veto_bars: usize,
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
    // 3. TẦNG 3: ARBITER & RISK EXECUTION GUARD (Liquidation / EV / Conflict)
    // -------------------------------------------------------------------------
    /// Số proposal có TP cố định bị chặn vì không bù nổi ngưỡng ma sát sàn (EV Hurdle)
    pub ev_hurdle_vetos: usize,
    /// Số tick bị hủy đứng ngoài do đối đầu Long vs Short ngang sức (Conflict Deadlock)
    pub conflict_deadlock_vetos: usize,
    /// Số proposal bị bắn hạ vì SL đảo chiều hoặc vượt tầm an toàn thanh lý (Structural / Liquidation Guard)
    pub sniper_structural_sl_vetos: usize,
    /// Số lệnh được duyệt nhưng SL thô bị kẹp về ngưỡng an toàn thanh lý sàn (Liquidation Guard)
    pub sl_clamped_to_hard_cap: usize,

    // -------------------------------------------------------------------------
    // 4. TẦNG 4: PER-SCANNER ACTIVITY FUNNEL (Observability)
    // -------------------------------------------------------------------------
    /// Bộ đếm phễu hoạt động của 5 Scanners (chỉ cập nhật khi `defense_ledger.is_some()`).
    pub scanner_funnel: [ScannerFunnelStats; 5],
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
        self.last_seen_bar = current_bar;
        self.last_seen_ts = current_ts;

        if !gate_eval.passed {
            let reason = gate_eval.veto_reason?;

            let is_new_veto = match self.prev_gate_veto {
                Some(old_reason) if old_reason == reason => false,
                Some(old_reason) => {
                    // Đổi trực tiếp từ loại bão cũ sang loại bão mới (VD ChaosWhipsaw -> FlashCrashFreeze)
                    self.zones.push(GatekeeperZoneRecord {
                        start_bar: self.veto_start_bar,
                        end_bar: current_bar,
                        start_ts: self.veto_start_ts,
                        end_ts: current_ts,
                        reason: old_reason.as_str().to_string(),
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
                    end_bar: current_bar,
                    start_ts: self.veto_start_ts,
                    end_ts: current_ts,
                    reason: prev.as_str().to_string(),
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
        if let Some(active_reason) = self.prev_gate_veto {
            all_zones.push(GatekeeperZoneRecord {
                start_bar: self.veto_start_bar,
                end_bar: self.last_seen_bar,
                start_ts: self.veto_start_ts,
                end_ts: self.last_seen_ts,
                reason: active_reason.as_str().to_string(),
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

            let eligible_str = format_eligible_scanners(gate_eval.regime);

            Some(format!(
                "💓 [MARKET HEARTBEAT {}] Bar: {} | Price: {} | Regime: {} | Dir_Force: {:+.2} | Squeeze: {:.2} | Chaos: {:.3} (Max: {:.2}) | NATR: {:.2}% (Req: {:.2}%) | Gate: {} | Eligible: {}",
                time_str,
                current_bar,
                format_adaptive_price(current_price),
                regime_str,
                dir_force,
                squeeze,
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
                | AuctionStatus::FrictionalHurdleVeto => {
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

    /// Ghi nhận lệnh có SL thô bị kẹp về ngưỡng an toàn thanh lý sàn (Liquidation Guard)
    pub fn on_sl_clamped(&mut self) {
        self.sl_clamped_to_hard_cap += 1;
    }

    /// Định dạng Bảng Sổ Cái Tổng Kết Ma Trận Phòng Thủ Vốn (FINAL DEFENSE LEDGER)
    pub fn format_summary_table(&self) -> String {
        let bar_hours = self.effective_bar_secs() / 3600.0;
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
            "║    - Total Gatekeeper State Shifts : {:>8} times                                                     ║",
            self.gatekeeper_state_transitions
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
        lines.push("║ 3. TẦNG 3: ARBITER & RISK EXECUTION GUARD (EV / CONFLICT / LIQUIDATION)                              ║".to_string());
        lines.push(format!(
            "║    - EV Friction Hurdle Vetoed     : {:>7} proposals (Chặn TP mỏng không bù ma sát sàn)             ║",
            self.ev_hurdle_vetos
        ));
        lines.push(format!(
            "║    - Conflict Deadlock (Flat)      : {:>7} ticks     (Long vs Short ngang sức -> đứng ngoài)        ║",
            self.conflict_deadlock_vetos
        ));
        lines.push(format!(
            "║    - Sniper Structural SL Vetoed   : {:>7} proposals (Chặn SL đảo chiều / quá tầm thanh lý)         ║",
            self.sniper_structural_sl_vetos
        ));
        lines.push(format!(
            "║    - Initial SL Clamped (Liq Guard): {:>7} orders    (Kẹp SL về ngưỡng an toàn thanh lý sàn)        ║",
            self.sl_clamped_to_hard_cap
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
        lines.push("╚═══════════════════════════════════════════════════════════════════════════════════════════════════════╝".to_string());

        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gatekeeper::{GateVetoReason, MarketRegime};
    use crate::arbiter::{AuctionCandidate, ScannerId, SignalType};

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

        // 5. Kiểm tra export zones
        assert_eq!(ledger.zones.len(), 1);
        assert_eq!(ledger.zones[0].start_bar, 101);
        assert_eq!(ledger.zones[0].end_bar, 150);
        assert_eq!(ledger.zones[0].start_ts, 101_000);
        assert_eq!(ledger.zones[0].end_ts, 150_000);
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
            final_tp: None,
            chaos_val: 0.15,
            chaos_penalty: 0.0,
            gate_veto: None,
            gate_eval: GateEvaluation::default(),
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
        assert_eq!(
            ledger.conflict_deadlock_vetos, 1,
            "1 trận ConflictEliminated gồm 2 candidates chỉ được đếm +1 tick!"
        );
        assert_eq!(ledger.scanner_funnel[scanner_funnel_index(ScannerId::RangeOscillator)].eligible, 1);
        assert_eq!(ledger.scanner_funnel[scanner_funnel_index(ScannerId::RangeOscillator)].vetoed, 1);
        assert_eq!(ledger.scanner_funnel[scanner_funnel_index(ScannerId::MomentumIgnition)].triggered, 1);

        ledger.on_sl_clamped();
        assert_eq!(ledger.sl_clamped_to_hard_cap, 1);

        let summary = ledger.format_summary_table();
        assert!(summary.contains("CAPITAL DEFENSE MATRIX: OBSERVABILITY & AUDIT LEDGER"));
        assert!(summary.contains("Sniper Structural SL Vetoed"));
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
}

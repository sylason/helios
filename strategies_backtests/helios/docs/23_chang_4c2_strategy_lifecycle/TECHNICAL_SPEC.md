# TECHNICAL SPECIFICATION — TIỂU CHẶNG 4C-2: `Strategy Lifecycle` & Zero-Alloc GA Wiring (Phương Án B++)

- **Phạm vi:** `strategies_backtests/helios` (`src/config/tactical.rs`, `src/scanners/trend_pb.rs`, `src/strategy.rs`, `tests/integration/test_live_protection_guards.rs`).
- **Trạng thái kiểm định:** Đạt `16/16 /helios-audit PASS` + 3 vòng tự chất vấn + `/grill-me` (chốt `M1 + V1+ + C2 + 6A DRY + Risk-Drop Telemetry`).
- **Thay đổi DNA:** Giữ nguyên `HeliosConfigV3::DNA_WIDTH == 68` (0 thay đổi logic vào/thoát lệnh, 0 breaking changes).
- **Hạng mục đa-crate đã tách riêng:** Lưu tại `docs/00_notes/stage6_bridge_timeframe_and_live_context.md` (dời sang Chặng 6).

---

## 1. Single Source of Truth Ngưỡng `TrendPB` (`6A DRY`)
- Bổ sung 2 phương thức `#[inline]` ngay trên `TacticalPullbackParams` (`src/config/tactical.rs`):
  - `effective_min_directional_force(&self) -> f64`: fallback `0.05` nếu `!is_finite()`, rồi `.clamp(0.025, 0.30)`.
  - `effective_max_boundary_z(&self) -> f64`: fallback `1.60` nếu `!is_finite()`, rồi `.clamp(0.60, 2.60)`.
- Cả `scanners/trend_pb.rs` lẫn `strategy.rs` cùng gọi 2 hàm này -> triệt tiêu lặp 4 số magic và bít lỗi `f64::NAN.clamp(...) == f64::NAN`.

---

## 2. Nâng Cấp Nhạc Trưởng Vòng Đời (`src/strategy.rs`)
1. **Kích hoạt 0-malloc GA Fast Path:** Nối `self.arbiter.process_tick_with_ledger(tick, &self.sensors, &self.matrix, &self.config, self.debug_mode, record_ledger)` với `record_ledger = self.telemetry_enabled || self.debug_mode || self.defense_ledger.is_some()`.
2. **Bảo vệ DNA chống `NaN/±Inf`:** Trong `update_from_dna`, kiểm tra `!dna.iter().all(|v| v.is_finite())` -> `warn!` và bỏ qua nạp. Giữ hợp đồng `M1` (`if !self.sensors.closes.is_empty()`).
3. **Zero Memory Leak & Không ghi đè tin cùng nến:**
   - Reset `self.last_decision_telemetry = None` ở đầu `next()` (nếu `is_some()`).
   - Dùng helper tĩnh `Self::append_telemetry(&mut self.last_decision_telemetry, msg)` (disjoint struct field borrow, an toàn Borrow Checker) để nối dòng khi cùng 1 tick có cả `Gatekeeper Shift` lẫn `Approved/Veto Card`.
4. **Thẻ Đỏ VETO Chuẩn (`V1+ + C2`):**
   - Dùng 1 predicate duy nhất `is_actionable_veto(status)` (`StructuralRiskVeto`, `LiquidationRiskVeto`, `FrictionalHurdleVeto`, `ConflictEliminated`) kết hợp 1 vòng `.find(...)`.
   - Xóa nhánh chết `(decision.gate_veto.is_some() && has_candidates)` và nhánh `GATE:` chết; chấm dứt spam giả từ `RegimeIneligible` và không bao giờ đè `Hourly Heartbeat`.
5. **Suppression 30 Phút An Toàn Thứ Nguyên:**
   - Tính `candle_ts` 1 lần duy nhất và chỉ khi `defense_ledger.is_some() || telemetry_enabled`.
   - Chỉ so sánh `bar_idx` (`>= 30`) khi cả 2 cùng ở chế độ không có timestamp (`candle_ts == 0 && *last_ts >= 0 && (*last_ts as usize) <= tick.i`); chặn tuyệt đối ép số âm sang `usize` và kẹt nén khi lệch đơn vị `ms` vs `bar_idx`.
6. **Đồng Bộ Ngữ Nghĩa `on_trend_pb_tick`:** Chỉ ghi nhận khi `decision.gate_eval.passed && decision.gate_eval.regime == MarketRegime::Trending && dir_force.is_finite() && z_score.is_finite()`.
7. **Risk-Drop Observability:** Khi Arbiter duyệt (`is_approved`) nhưng `RiskManager::prepare_entry_order` trả `None`: ghi `warn!` (khi `debug_mode || telemetry_enabled`) và đẩy 1 dòng cảnh báo vào `quant_telemetry` (khi `telemetry_enabled`).
8. **Idempotent `set_telemetry_enabled`:** Bật dùng `get_or_insert_with(DefenseLedger::new)`; tắt dọn sạch `defense_ledger`, `last_decision_telemetry`, `last_veto_signature`.

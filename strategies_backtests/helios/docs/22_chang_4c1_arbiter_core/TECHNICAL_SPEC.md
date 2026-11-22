# TECHNICAL SPECIFICATION — TIỂU CHẶNG 4C-1: `Arbiter Core` & Dọn `ArbiterConfig` (Phương Án A2+ + P2)

- **Phạm vi:** `strategies_backtests/helios` (`src/config/arbiter.rs`, `src/arbiter/ev_hurdle.rs`, `src/arbiter/confidence.rs`, `src/arbiter/auction.rs`, `src/arbiter/mod.rs`, `tests/arbiter/{test_auction.rs, test_ev_hurdle.rs, test_conflict_resolution.rs}`, `tests/integration/test_strategy_lifecycle.rs`).
- **Trạng thái kiểm định:** Đạt `16/16 /helios-audit PASS` + `/grill-me` chốt chuẩn YAGNI (xóa hẳn `min_confidence_threshold`).
- **Thay đổi DNA:** `HeliosConfigV3::DNA_WIDTH` giảm từ `69 -> 68` (`-1` gen trùng lặp với 5 gen `min_activation_score` của 5 Scanner).

---

## 1. Dọn Cấu Hình `ArbiterConfig` (`13 -> 5` Trường Sống Trực Giao)

- Xóa bỏ 8 trường chết/trùng lặp: `min_confidence_threshold`, `max_chaos_penalty`, `min_multiplier_veto`, `scanner_weight`, `min_confidence_trending`, `min_confidence_ranging`, `min_confidence_compression`, `min_confidence_chaos`.
- Giữ đúng 5 trường sống:
  1. `chaos_veto_threshold` (`DNA 0.40..0.95, step 0.05`, Default `0.65`)
  2. `min_natr_friction_mult` (`DNA 1.00..10.00, step 0.25`, Default `2.25`)
  3. `chaos_hysteresis_delta` (Bất biến `0.10`)
  4. `conflict_confidence_margin` (Bất biến `0.15`)
  5. `min_ev_hurdle_ratio` (Bất biến kinh tế `2.50`)
- Không dùng `#[serde(deny_unknown_fields)]` -> 100% file JSON champion cũ vẫn deserialize sạch không lỗi.

---

## 2. Sửa Lỗi Số Học & Tính Giao Hoán (`ev_hurdle.rs`, `confidence.rs`, `auction.rs`)

- **`ev_hurdle.rs`:** Đổi `<= 1e-9` -> `<= 0.0` (mở khóa coin `$1e-10`), sanitize `min_ev_hurdle_ratio` (`+Inf / NaN / <= 0.0 -> 2.50`, `.max(1.0)`), kiểm tra `expected_move_pct.is_finite()`.
- **`confidence.rs`:** Đổi `.is_nan()` -> `!is_finite()` ở cả `compute_confidence` và `compute_calibrated_confidence` (chặn lỗ hổng `+Inf` biến thành điểm tự tin `1.0`).
- **`auction.rs`:**
  - Chữ ký tổng quát `impl IntoIterator<Item = (Proposal, f64)>` (hỗ trợ cả `Vec` cũ và `SmallVec` trên stack).
  - Bỏ qua proposal có `!conf.is_finite() || conf <= 0.0 || !proposal.raw_score.is_finite()`.
  - Sanitize `conflict_margin` về `[0.0, 1.0]` (fallback `0.15`, chặn số âm gây thiên vị Long khi hòa).
  - Tie-breaker 3 tầng tất định: `conf (> +1e-6)` -> `raw_score (> +1e-12)` -> `scanner_id.as_str() < current.scanner_id.as_str()` (bảo toàn 100% tính giao hoán `Commutative`).

---

## 3. Khóa `confidence > 0.0` & Zero-Alloc GA (`arbiter/mod.rs`)

- Tách `process_tick_with_ledger(..., debug_mode: bool, record_ledger: bool)`; `process_tick(..., debug_mode)` giữ nguyên chữ ký gọi `record_ledger = true`.
- Dùng `SmallVec<[(Proposal, f64); 5]>` cho `approved_proposals`: khi `record_ledger == false && !debug_mode` (GA Optimizer), bỏ qua hoàn toàn việc dựng `scanned_info` & `auction_ledger` -> **0 cấp phát Heap** trong Arbiter!
- Khóa điều kiện duyệt `if confidence > 0.0` (1 nguồn sự thật duy nhất tại 5 gen `min_activation_score` của 5 Scanner) và đọc `gate_eval.current_chaos` DRY.

// strategies_backtests/helios/src/telemetry/dna_snapshot.rs

//! Auto-DNA Snapshot & Formatter (Zero-Maintenance)
//!
//! Tự động giải mã và định dạng toàn bộ các gene đang mở (không có `#[dna(skip)]`)
//! trực tiếp từ `DnaMappable::parameter_defs()`, giúp log và báo cáo HTML luôn
//! đồng bộ 100% khi thêm/bớt/skip tham số DNA mà không cần sửa tay từng field.

use ferro_trade::optimizer::params::{snap_gene_to_grid, DnaMappable, ParamDefinition, ParamValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Một tham số DNA đang hoạt động đã được giải mã từ cặp `(parameter_defs, dna_slice)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveDnaField {
    pub key: String,
    pub value: String,
}

fn format_float_compact(val: f64) -> String {
    if !val.is_finite() {
        return "N/A".to_string();
    }
    let clean = if val.abs() < 1e-12 { 0.0 } else { val };
    let s = format!("{:.4}", clean);
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.contains('.') {
        // Giữ tối thiểu 2 chữ số thập phân cho dễ đọc các tham số float (VD `0.5` -> `0.50`, `1.25` -> `1.25`)
        let decimals = trimmed.split('.').nth(1).map(|d| d.len()).unwrap_or(0);
        if decimals < 2 {
            format!("{:.2}", clean)
        } else {
            trimmed.to_string()
        }
    } else {
        format!("{:.2}", clean)
    }
}

fn format_param_value(val: &ParamValue) -> String {
    match val {
        ParamValue::Int(v) => v.to_string(),
        ParamValue::Float(v) => format_float_compact(*v),
        ParamValue::Bool(v) => v.to_string(),
        ParamValue::String(s) => s.clone(),
    }
}

fn format_gene_value(raw_val: f64, def: &ParamDefinition) -> String {
    let snapped = snap_gene_to_grid(raw_val, def);
    match def {
        ParamDefinition::Range { step, .. } => {
            let is_integer_step = step.is_some_and(|st| {
                st.is_finite() && st >= 1.0 && (st - st.round()).abs() < 1e-9
            });
            if is_integer_step && (snapped - snapped.round()).abs() < 1e-9 {
                format!("{}", snapped.round() as i64)
            } else {
                format_float_compact(snapped)
            }
        }
        ParamDefinition::Options { values } => {
            if values.is_empty() {
                return "N/A".to_string();
            }
            let idx = (snapped.round() as usize).min(values.len() - 1);
            format_param_value(&values[idx])
        }
    }
}

/// Giải mã tự động toàn bộ các gene đang mở của một struct `DnaMappable` theo đúng thứ tự `parameter_defs()`.
///
/// Trả về `Err(...)` nếu độ dài vector `dna` không khớp `T::parameter_defs().len()` (chống lệch index âm thầm).
pub fn resolve_active_dna_fields<T: DnaMappable>(
    dna: &[f64],
) -> Result<Vec<ActiveDnaField>, String> {
    let defs = T::parameter_defs();
    if dna.len() != defs.len() {
        return Err(format!(
            "DNA length mismatch: received {} genes, expected {} active parameter_defs",
            dna.len(),
            defs.len()
        ));
    }

    Ok(defs
        .into_iter()
        .zip(dna.iter())
        .map(|((key, def), &raw_val)| ActiveDnaField {
            key,
            value: format_gene_value(raw_val, &def),
        })
        .collect())
}

/// Gom toàn bộ các trường DNA đang mở theo nhóm cấp 1 (`macro_regime`, `indicators`, `tactical_sniper`, `risk_management`)
/// thành các dòng log gọn gàng phục vụ `system.log` và `AssetActor`.
pub fn format_active_dna_log_lines<T: DnaMappable>(dna: &[f64]) -> Result<Vec<String>, String> {
    let fields = resolve_active_dna_fields::<T>(dna)?;
    let mut group_order: Vec<String> = Vec::new();
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for field in fields {
        let (group, short_key) = match field.key.split_once('.') {
            Some((g, rest)) => (g.to_string(), rest.to_string()),
            None => ("root".to_string(), field.key.clone()),
        };
        if !grouped.contains_key(&group) {
            group_order.push(group.clone());
        }
        grouped
            .entry(group)
            .or_default()
            .push(format!("{}={}", short_key, field.value));
    }

    Ok(group_order
        .into_iter()
        .filter_map(|group| {
            grouped
                .remove(&group)
                .map(|items| format!("{}: {}", group, items.join(" | ")))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HeliosConfigV3;

    #[test]
    fn test_resolve_active_dna_fields_matches_parameter_defs_and_formats_options() {
        let defs = HeliosConfigV3::parameter_defs();
        let dna: Vec<f64> = defs
            .iter()
            .map(|(_, def)| match def {
                ParamDefinition::Range { min, max, .. } => (*min + *max) * 0.5,
                ParamDefinition::Options { .. } => 1.0,
            })
            .collect();

        let fields = resolve_active_dna_fields::<HeliosConfigV3>(&dna)
            .expect("Độ dài DNA khớp parameter_defs phải giải mã thành công");
        assert_eq!(fields.len(), HeliosConfigV3::DNA_WIDTH);

        let macro_tf = fields
            .iter()
            .find(|f| f.key == "indicators.macro_timeframe")
            .expect("Phải chứa indicators.macro_timeframe");
        assert_eq!(macro_tf.value, "30m");

        let lines = format_active_dna_log_lines::<HeliosConfigV3>(&dna)
            .expect("Format theo nhóm phải thành công");
        assert!(lines.iter().any(|l| l.starts_with("macro_regime:")));
        assert!(lines.iter().any(|l| l.starts_with("indicators:")));
        assert!(lines.iter().any(|l| l.starts_with("risk_management:")));
    }

    #[test]
    fn test_resolve_active_dna_fields_rejects_mismatched_length() {
        let short_dna = vec![0.5; HeliosConfigV3::DNA_WIDTH.saturating_sub(1)];
        let err = resolve_active_dna_fields::<HeliosConfigV3>(&short_dna)
            .expect_err("Vector DNA sai chiều phải trả lỗi tường minh");
        assert!(err.contains("DNA length mismatch"));
    }
}

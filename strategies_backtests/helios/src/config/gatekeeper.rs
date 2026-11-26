use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 2.5: BỘ PHÂN LOẠI CHẾ ĐỘ THỊ TRƯỜNG VĨ MÔ (MACRO REGIME CONFIG)
/// ============================================================================
/// Cấu hình 2 ngưỡng chuyển pha chế độ thị trường nền (Trending vs RangeBound)
/// theo điều kiện đồng thuận kép (ER && max(ADX, |DI+ - DI-|)) — Tiểu chặng 4B-1 (Cách 4B+).
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct MacroRegimeConfig {
    /// Ngưỡng Kaufman Efficiency Ratio tối thiểu để xác nhận xu hướng (0.15 -> 0.50, step 0.05 -> 8 nấc)
    #[dna(min = 0.15, max = 0.50, step = 0.05)]
    #[serde(default = "default_min_trending_er")]
    pub min_trending_er: f64,

    /// Ngưỡng cường độ xu hướng / xung lực định hướng tối thiểu (15.0 -> 45.0, step 2.5 -> 13 nấc)
    #[dna(min = 15.0, max = 45.0, step = 2.5)]
    #[serde(default = "default_min_trending_adx")]
    pub min_trending_adx: f64,
}

impl Default for MacroRegimeConfig {
    fn default() -> Self {
        Self {
            min_trending_er: default_min_trending_er(),
            min_trending_adx: default_min_trending_adx(),
        }
    }
}

fn default_min_trending_er() -> f64 { 0.35 }
fn default_min_trending_adx() -> f64 { 25.0 }

/// ============================================================================
/// PHẦN 2.6: CẦU DAO KHẨN CẤP FLASH CRASH & LIQUIDITY VACUUM (CIRCUIT BREAKER CONFIG)
/// ============================================================================
/// Cấu hình 2 gen trực giao thuần vật lý giá (Tiểu chặng 4B-2 — Cách 4C++):
/// ngưỡng sốc động học `TR / ATR` và thời lượng đóng băng, Universal cho mọi sàn (kể cả Forex 0-vol).
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct FlashCrashBreakerConfig {
    /// ⚡ Ngưỡng sốc động học giá theo bội số ATR sạch trước sự kiện (3.50 -> 10.00, step 0.25 -> 27 nấc)
    #[dna(min = 3.50, max = 10.00, step = 0.25)]
    #[serde(default = "default_shock_atr_threshold", alias = "vacuum_atr_threshold")]
    pub shock_atr_threshold: f64,

    /// ⚡ Số nến cơ sở đóng băng khẩn cấp phong tỏa mở vị thế mới (10 -> 40 nến, step 2 -> 16 nấc)
    #[dna(min = 10.0, max = 40.0, step = 2.0)]
    #[serde(default = "default_shock_freeze_bars", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub freeze_bars: usize,
}

impl Default for FlashCrashBreakerConfig {
    fn default() -> Self {
        Self {
            shock_atr_threshold: default_shock_atr_threshold(),
            freeze_bars: default_shock_freeze_bars(),
        }
    }
}

fn default_shock_atr_threshold() -> f64 { 4.0 }
fn default_shock_freeze_bars() -> usize { 20 }

use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 2.5: BỘ PHÂN LOẠI CHẾ ĐỘ THỊ TRƯỜNG VĨ MÔ (MACRO REGIME CONFIG)
/// ============================================================================
/// Cấu hình 2 ngưỡng chuyển pha chế độ thị trường nền (Trending vs RangeBound)
/// theo điều kiện đồng thuận kép (ER && max(ADX, |DI+ - DI-|)) — Tiểu chặng 4B-1 (Cách 4B+).
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct MacroRegimeConfig {
    /// Ngưỡng Kaufman Efficiency Ratio tối thiểu để xác nhận xu hướng (0.15 -> 0.65, step 0.05 -> 11 nấc)
    #[dna(min = 0.15, max = 0.65, step = 0.05)]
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
/// PHẦN 2.6: CẦU DAO KHẨN CẤP FLASH CRASH & LIQUIDITY SHOCK (CIRCUIT BREAKER CONFIG)
/// ============================================================================
/// Cấu hình các ngưỡng ngắt mạch khẩn cấp phát hiện nến sập/bơm dị thường và cạn kiệt sổ lệnh vi mô.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct FlashCrashBreakerConfig {
    /// ⚡ Ngưỡng biên độ nến (span / atr) kết hợp volume để xác nhận bão thanh lý (2.5 -> 6.0, step 0.25)
    #[dna(min = 2.5, max = 6.0, step = 0.25)]
    #[serde(default = "default_atr_shock_threshold")]
    pub atr_shock_threshold: f64,

    /// ⚡ Ngưỡng đột biến khối lượng Z-Score để xác nhận xả lũ (2.5 -> 5.0, step 0.25)
    #[dna(min = 2.5, max = 5.0, step = 0.25)]
    #[serde(default = "default_vol_z_shock_threshold")]
    pub vol_z_shock_threshold: f64,

    /// ⚡ Ngưỡng biên độ nến rỗng thanh khoản độc lập không cần volume (3.5 -> 7.0, step 0.5)
    #[dna(min = 3.5, max = 7.0, step = 0.5)]
    #[serde(default = "default_vacuum_atr_threshold")]
    pub vacuum_atr_threshold: f64,

    /// ⚡ Số nến đóng băng khẩn cấp phong tỏa mở vị thế mới (10 -> 40 nến 1m, step 5)
    #[dna(min = 10.0, max = 40.0, step = 5.0)]
    #[serde(default = "default_shock_freeze_bars", deserialize_with = "ferro_trade::optimizer::config_parser::deserialize_usize_from_f64")]
    pub freeze_bars: usize,
}

impl Default for FlashCrashBreakerConfig {
    fn default() -> Self {
        Self {
            atr_shock_threshold: default_atr_shock_threshold(),
            vol_z_shock_threshold: default_vol_z_shock_threshold(),
            vacuum_atr_threshold: default_vacuum_atr_threshold(),
            freeze_bars: default_shock_freeze_bars(),
        }
    }
}

fn default_atr_shock_threshold() -> f64 { 3.5 }
fn default_vol_z_shock_threshold() -> f64 { 4.0 }
fn default_vacuum_atr_threshold() -> f64 { 4.5 }
fn default_shock_freeze_bars() -> usize { 20 }

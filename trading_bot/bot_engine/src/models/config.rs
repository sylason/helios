use std::env;
use dotenv::dotenv;

#[cfg(target_os = "windows")]
fn read_os_memory_stats() -> Option<(f64, f64)> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };

    // SAFETY: `status` is properly initialized with `dw_length` set to the exact struct size.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 || status.ull_total_phys == 0 {
        return None;
    }

    let used_bytes = status.ull_total_phys.saturating_sub(status.ull_avail_phys);
    let used_pct = (used_bytes as f64 / status.ull_total_phys as f64) * 100.0;
    let total_ram_gb = status.ull_total_phys as f64 / (1024.0 * 1024.0 * 1024.0);
    Some((used_pct, total_ram_gb))
}

#[cfg(target_os = "linux")]
fn parse_proc_meminfo(contents: &str) -> Option<(f64, f64)> {
    let mut mem_total_kb: Option<u64> = None;
    let mut mem_avail_kb: Option<u64> = None;
    let mut mem_free_kb: Option<u64> = None;
    let mut buffers_kb: u64 = 0;
    let mut cached_kb: u64 = 0;

    for line in contents.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val_str) = parts.next() else { continue };
        let Ok(val) = val_str.parse::<u64>() else { continue };
        match key {
            "MemTotal:" => mem_total_kb = Some(val),
            "MemAvailable:" => mem_avail_kb = Some(val),
            "MemFree:" => mem_free_kb = Some(val),
            "Buffers:" => buffers_kb = val,
            "Cached:" => cached_kb = val,
            _ => {}
        }
    }

    let total_kb = mem_total_kb?;
    if total_kb == 0 {
        return None;
    }
    let avail_kb = mem_avail_kb.or_else(|| mem_free_kb.map(|f| f + buffers_kb + cached_kb))?;
    let used_kb = total_kb.saturating_sub(avail_kb);
    let used_pct = (used_kb as f64 / total_kb as f64) * 100.0;
    let total_ram_gb = total_kb as f64 / (1024.0 * 1024.0);
    Some((used_pct, total_ram_gb))
}

#[cfg(target_os = "linux")]
fn read_os_memory_stats() -> Option<(f64, f64)> {
    let contents = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_proc_meminfo(&contents)
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn read_os_memory_stats() -> Option<(f64, f64)> {
    None
}

/// Reads current host physical memory usage percentage in `[0.0, 100.0]`.
pub fn read_system_memory_pct() -> Option<f64> {
    read_os_memory_stats().map(|(used_pct, _)| used_pct.clamp(0.0, 100.0))
}

/// Detects host logical CPU count and physical RAM capacity in GiB.
///
/// Falls back to `(4, 16.0)` if OS queries are unavailable.
pub fn detect_host_hardware() -> (usize, f64) {
    let total_cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .max(1);
    let total_ram_gb = read_os_memory_stats()
        .map(|(_, total_gb)| total_gb)
        .filter(|gb| gb.is_finite() && *gb > 0.0)
        .unwrap_or(16.0);
    (total_cpus, total_ram_gb)
}

#[derive(Debug, Clone, PartialEq, Eq, Copy)]
pub enum ExecutionMode {
    Paper,       // Giả lập 100% qua PaperTrader ở máy local (Zero-delay hoặc real-time)
    Testnet,     // Kết nối Binance Futures Testnet (Gửi lệnh thật lên Testnet API)
    RealTrade,   // Kết nối Binance Futures Mainnet (Gửi lệnh thật tiền thật)
    DryRun,      // Nhận nến real-time, tính tín hiệu nhưng CHỈ LOG chứ KHÔNG gửi HTTP API
    Diagnostic,  // Chỉ chạy Backtest chẩn đoán 1:1 đo đạc PnL/DD
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub api_key: String,
    pub api_secret: String,
    pub use_testnet: bool,
    #[deprecated(note = "Use ResourceProfileConfig::ga_worker_threads and OptimizerScheduler instead")]
    pub opt_num_threads: usize,
}

impl AppConfig {
    #[allow(deprecated)]
    pub fn from_env() -> Self {
        dotenv().ok();
        let use_testnet = env::var("BINANCE_USE_TESTNET").unwrap_or_else(|_| "false".to_string()) == "true";
        
        let api_key = if use_testnet {
            env::var("BINANCE_TESTNET_API_KEY").unwrap_or_default()
        } else {
            env::var("BINANCE_API_KEY").unwrap_or_default()
        };

        let api_secret = if use_testnet {
            env::var("BINANCE_TESTNET_SECRET_KEY").unwrap_or_default()
        } else {
            env::var("BINANCE_API_SECRET").unwrap_or_default()
        };

        Self {
            api_key,
            api_secret,
            use_testnet,
            opt_num_threads: env::var("OPT_NUM_THREADS")
                .unwrap_or_else(|_| "4".to_string())
                .parse()
                .unwrap_or(4),
        }
    }
}

/// Cấu hình phân bổ tài nguyên động (RAM, CPU, Retention) cho Local và Cloud/VPS.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ResourceProfileConfig {
    /// Số job tối ưu hóa GA được phép chạy đồng thời
    pub max_concurrent_ga_jobs: usize,
    /// Số luồng Rayon riêng cấp cho mỗi GA Optimizer pool (chừa luồng cho WS & OS)
    pub ga_worker_threads: usize,
    /// Ngưỡng % RAM hệ thống chuyển sang trạng thái Warning (hoãn job GA mới)
    pub memory_warn_threshold_pct: f64,
    /// Ngưỡng % RAM hệ thống chuyển sang trạng thái Critical (dừng hàng đợi GA, xả cache)
    pub memory_critical_threshold_pct: f64,
    /// Chu kỳ kiểm tra RAM hệ thống (giây)
    pub memory_check_interval_secs: u64,
    /// Số nến 1m tối thiểu giữ trong RAM cho mỗi AssetActor
    pub live_window_min_candles: usize,
    /// Số ngày lưu giữ dữ liệu nến trong SQLite trước khi dọn dẹp
    pub db_candle_retention_days: u64,
    /// Thời gian giữ file cache subtick 1s tạm (giờ)
    pub subtick_cache_ttl_hours: u64,
}

impl Default for ResourceProfileConfig {
    fn default() -> Self {
        Self {
            max_concurrent_ga_jobs: 1,
            ga_worker_threads: 4,
            memory_warn_threshold_pct: 80.0,
            memory_critical_threshold_pct: 90.0,
            memory_check_interval_secs: 15,
            live_window_min_candles: 14_400,
            db_candle_retention_days: 35,
            subtick_cache_ttl_hours: 24,
        }
    }
}

impl ResourceProfileConfig {
    /// Tự động tính toán cấu hình tài nguyên phù hợp theo số nhân CPU và dung lượng RAM (GiB).
    ///
    /// - Máy `<= 8 CPUs` / `<= 16GB`: `max_concurrent_ga_jobs = 1`, `ga_worker_threads = (total_cpus - 2).max(1)`
    ///   (ví dụ `8 CPUs -> 6`, chừa 2 luồng cho Tokio WS & OS).
    /// - Máy cấu hình lớn hơn (`16 CPUs / 64GB`...): mở rộng tuyến tính nhưng không vượt quá `total_cpus / 4`.
    pub fn auto_detect(total_cpus: usize, total_ram_gb: f64) -> Self {
        let ga_worker_threads = total_cpus.saturating_sub(2).max(1);

        let ram_jobs = if !total_ram_gb.is_finite() || total_ram_gb <= 20.0 {
            1
        } else if total_ram_gb <= 40.0 {
            2
        } else {
            (total_ram_gb / 16.0).floor().max(2.0) as usize
        };

        let max_concurrent_ga_jobs = if total_cpus <= 8 {
            1
        } else {
            ram_jobs.min((total_cpus / 4).max(1)).max(1)
        };

        Self {
            max_concurrent_ga_jobs,
            ga_worker_threads,
            ..Self::default()
        }
    }

    /// Tự động nhận diện phần cứng host hiện tại rồi áp dụng ghi đè từ biến môi trường nếu có.
    pub fn from_env_or_auto_detect() -> Self {
        let (total_cpus, total_ram_gb) = detect_host_hardware();
        Self::from_env_with(total_cpus, total_ram_gb, |key| env::var(key).ok())
    }

    /// Helper thuần khiết phục vụ cả runtime và unit test (không phụ thuộc state global `env`).
    pub fn from_env_with<F>(total_cpus: usize, total_ram_gb: f64, lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut cfg = Self::auto_detect(total_cpus, total_ram_gb);

        fn parse_env<T: std::str::FromStr>(lookup: &impl Fn(&str) -> Option<String>, key: &str, dst: &mut T) {
            if let Some(raw) = lookup(key) {
                if let Ok(parsed) = raw.trim().parse::<T>() {
                    *dst = parsed;
                }
            }
        }

        parse_env(&lookup, "BOT_MAX_CONCURRENT_GA", &mut cfg.max_concurrent_ga_jobs);
        parse_env(&lookup, "BOT_GA_THREADS", &mut cfg.ga_worker_threads);
        parse_env(&lookup, "BOT_MEMORY_WARN_PCT", &mut cfg.memory_warn_threshold_pct);
        parse_env(&lookup, "BOT_MEMORY_CRITICAL_PCT", &mut cfg.memory_critical_threshold_pct);
        parse_env(&lookup, "BOT_MEMORY_CHECK_INTERVAL_SECS", &mut cfg.memory_check_interval_secs);
        parse_env(&lookup, "BOT_LIVE_WINDOW_MIN_CANDLES", &mut cfg.live_window_min_candles);
        parse_env(&lookup, "BOT_DB_CANDLE_RETENTION_DAYS", &mut cfg.db_candle_retention_days);
        parse_env(&lookup, "BOT_SUBTICK_CACHE_TTL_HOURS", &mut cfg.subtick_cache_ttl_hours);

        cfg
    }

    /// Kiểm định tính hợp lệ của toàn bộ tham số tài nguyên.
    pub fn validate(&self) -> Result<(), String> {
        if self.max_concurrent_ga_jobs == 0 {
            return Err("max_concurrent_ga_jobs must be at least 1".to_string());
        }
        if self.ga_worker_threads == 0 {
            return Err("ga_worker_threads must be at least 1".to_string());
        }
        if !self.memory_warn_threshold_pct.is_finite()
            || self.memory_warn_threshold_pct <= 0.0
            || self.memory_warn_threshold_pct >= 100.0
        {
            return Err("memory_warn_threshold_pct must be finite and in (0, 100)".to_string());
        }
        if !self.memory_critical_threshold_pct.is_finite()
            || self.memory_critical_threshold_pct <= 0.0
            || self.memory_critical_threshold_pct > 100.0
        {
            return Err("memory_critical_threshold_pct must be finite and in (0, 100]".to_string());
        }
        if self.memory_warn_threshold_pct >= self.memory_critical_threshold_pct {
            return Err("memory_warn_threshold_pct must be strictly less than memory_critical_threshold_pct".to_string());
        }
        if self.memory_check_interval_secs == 0 {
            return Err("memory_check_interval_secs must be at least 1".to_string());
        }
        if self.live_window_min_candles < 1000 {
            return Err("live_window_min_candles must be at least 1000 for MTF warmup".to_string());
        }
        if self.db_candle_retention_days == 0 {
            return Err("db_candle_retention_days must be at least 1".to_string());
        }
        if self.subtick_cache_ttl_hours == 0 {
            return Err("subtick_cache_ttl_hours must be at least 1".to_string());
        }
        Ok(())
    }
}

fn default_risk_per_trade_pct() -> f64 {
    0.015
}

/// Cấu hình tập trung cho toàn bộ Động cơ Bot (EngineConfig)
/// Gom toàn bộ các hằng số hardcoded về một nguồn duy nhất (Single Source of Truth).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    /// Vốn ban đầu (USD / USDT)
    pub initial_cash: f64,
    /// Tỷ lệ phí giao dịch (Ví dụ: 0.0004 = 0.04% Taker fee)
    pub commission_rate: f64,
    /// [Phase 4.1] Chi phí trượt giá + giãn giá gộp (áp vào `BacktestBuilder::spread`, mặc định 0.0)
    #[serde(default)]
    pub spread: f64,
    /// Đòn bẩy giao dịch mục tiêu (Single Source of Truth thay thế `margin_rate`, mặc định 20x)
    pub trading_leverage: f64,
    /// Tỷ lệ rủi ro vốn tối đa cho mỗi lệnh (Equity Risk-Parity, mặc định 0.015 = 1.5%)
    #[serde(default = "default_risk_per_trade_pct")]
    pub risk_per_trade_pct: f64,
    /// Đơn vị làm tròn số lượng nhỏ nhất (Fractional Unit)
    pub fractional_unit: Option<f64>,
    /// Số lượng nến 1m tối đa lưu trữ trong Rolling Buffer RAM
    pub max_live_mem_candles: usize,
    /// Số ngày nến lịch sử cần đồng bộ khi khởi động (Ví dụ: 33 ngày)
    pub historical_sync_days: u64,
    /// Số nến đệm thêm để bảo toàn nến vào vị thế (Padding bars)
    pub buffer_padding_bars: usize,
    /// Số luồng tính toán tối ưu hóa đa luồng
    #[deprecated(note = "Use ResourceProfileConfig::ga_worker_threads and OptimizerScheduler instead")]
    pub opt_num_threads: usize,
}

impl Default for EngineConfig {
    #[allow(deprecated)]
    fn default() -> Self {
        Self {
            initial_cash: 60.0,
            commission_rate: 0.0004,
            spread: 0.0,
            trading_leverage: 20.0,
            risk_per_trade_pct: default_risk_per_trade_pct(),
            fractional_unit: Some(0.0001),
            max_live_mem_candles: 43_200, // [TODO-AUDIT-NEW-15] Chuẩn hóa 30 ngày mặc định (30 * 1440 nến 1m)
            historical_sync_days: 30,
            buffer_padding_bars: 200,
            opt_num_threads: 4,
        }
    }
}

impl EngineConfig {
    /// 🛡️ [TODO-AUDIT-NEW-15] Khởi tạo cấu hình tự động dẫn xuất số nến RAM theo số ngày huấn luyện / đồng bộ:
    /// - historical_sync_days = days
    /// - max_live_mem_candles = days * 24 * 60 (1,440 nến 1m/ngày)
    pub fn for_days(days: u64) -> Self {
        let candle_count = (days as usize) * 24 * 60;
        Self {
            historical_sync_days: days,
            max_live_mem_candles: candle_count.max(1000),
            ..Self::default()
        }
    }

    /// Phân giải `ResourceProfileConfig` theo phần cứng thực tế & biến môi trường
    /// mà không phá vỡ tương thích struct-literal của `EngineConfig`.
    pub fn resolve_resource_profile(&self) -> ResourceProfileConfig {
        ResourceProfileConfig::from_env_or_auto_detect()
    }

    /// Quy đổi đòn bẩy sang tỷ lệ ký quỹ chỉ dùng khi truyền vào `ferro_trade::BacktestBuilder::margin(...)`.
    #[inline]
    pub fn margin_rate(&self) -> f64 {
        1.0 / self.trading_leverage.max(1.0)
    }

    /// Đòn bẩy nguyên chuẩn Binance Futures API / WS (`clamp(1, 2000)`).
    #[inline]
    pub fn binance_leverage_int(&self) -> i64 {
        self.trading_leverage.round().clamp(1.0, 2000.0) as i64
    }

    /// Kiểm định tính hợp lệ của cấu hình
    pub fn validate(&self) -> Result<(), String> {
        if self.initial_cash <= 0.0 {
            return Err("initial_cash must be positive".to_string());
        }
        if self.commission_rate < 0.0 {
            return Err("commission_rate cannot be negative".to_string());
        }
        if !self.trading_leverage.is_finite() || self.trading_leverage < 1.0 {
            return Err("trading_leverage must be finite and >= 1.0".to_string());
        }
        if !self.risk_per_trade_pct.is_finite()
            || self.risk_per_trade_pct <= 0.0
            || self.risk_per_trade_pct >= 1.0
        {
            return Err("risk_per_trade_pct must be finite and within (0.0, 1.0)".to_string());
        }
        if self.max_live_mem_candles < 1000 {
            return Err("max_live_mem_candles must be at least 1000 for MTF warmup".to_string());
        }
        Ok(())
    }
}

/// Trình phân giải đường dẫn an toàn (PathResolver)
/// Giúp tìm đúng file config/database ở bất kỳ thư mục làm việc (CWD) nào.
pub struct PathResolver;

impl PathResolver {
    /// Tìm file theo đường dẫn tương đối, tự động kiểm tra CWD và Workspace Root
    pub fn resolve(relative_path: &str) -> std::path::PathBuf {
        let p = std::path::Path::new(relative_path);
        if p.exists() {
            return p.to_path_buf();
        }

        // Kiểm tra từ biến môi trường CARGO_MANIFEST_DIR
        if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
            let candidate = std::path::Path::new(&manifest_dir).join(relative_path);
            if candidate.exists() {
                return candidate;
            }

            // Kiểm tra lùi về root workspace
            if let Some(parent) = std::path::Path::new(&manifest_dir).parent() {
                let root_candidate = parent.join(relative_path);
                if root_candidate.exists() {
                    return root_candidate;
                }
                if let Some(grandparent) = parent.parent() {
                    let gp_candidate = grandparent.join(relative_path);
                    if gp_candidate.exists() {
                        return gp_candidate;
                    }
                }
            }
        }

        p.to_path_buf()
    }

    /// Tự động tìm kiếm đường dẫn cấu hình chiến lược (Strategy Config Resolver)
    pub fn resolve_strategy_config(strategy_id: &str) -> String {
        let candidates = [
            format!("examples/{}_optimizer_config.json", strategy_id),
            format!("config/{}_optimizer_config.json", strategy_id),
            format!("{}_optimizer_config.json", strategy_id),
            format!("../../strategies_backtests/{}/examples/{}_optimizer_config.json", strategy_id, strategy_id),
            format!("strategies_backtests/{}/examples/{}_optimizer_config.json", strategy_id, strategy_id),
            format!("../strategies_backtests/{}/examples/{}_optimizer_config.json", strategy_id, strategy_id),
        ];

        for cand in &candidates {
            let p = Self::resolve(cand);
            if p.exists() {
                return p.to_string_lossy().into_owned();
            }
        }

        candidates[0].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_engine_config_for_days() {
        // Kịch bản 1: Cấu hình 40 ngày -> 40 * 1440 = 57,600 nến
        let cfg_40d = EngineConfig::for_days(40);
        assert_eq!(cfg_40d.historical_sync_days, 40);
        assert_eq!(cfg_40d.max_live_mem_candles, 57_600);
        assert!(cfg_40d.validate().is_ok());

        // Kịch bản 2: Cấu hình 14 ngày -> 14 * 1440 = 20,160 nến
        let cfg_14d = EngineConfig::for_days(14);
        assert_eq!(cfg_14d.historical_sync_days, 14);
        assert_eq!(cfg_14d.max_live_mem_candles, 20_160);
        assert!(cfg_14d.validate().is_ok());

        // Kịch bản 3: Cấu hình 0 ngày -> sàn an toàn min 1000 nến
        let cfg_0d = EngineConfig::for_days(0);
        assert_eq!(cfg_0d.historical_sync_days, 0);
        assert_eq!(cfg_0d.max_live_mem_candles, 1000);
        assert!(cfg_0d.validate().is_ok());
    }

    #[test]
    fn test_resource_profile_auto_detect_profiles() {
        // 2 CPUs / 4 GB RAM
        let low = ResourceProfileConfig::auto_detect(2, 4.0);
        assert_eq!(low.max_concurrent_ga_jobs, 1);
        assert_eq!(low.ga_worker_threads, 1);
        assert!(low.validate().is_ok());

        // 8 CPUs / 16 GB RAM (i7-3770)
        let mid = ResourceProfileConfig::auto_detect(8, 16.0);
        assert_eq!(mid.max_concurrent_ga_jobs, 1);
        assert_eq!(mid.ga_worker_threads, 6);
        assert!(mid.validate().is_ok());

        // 16 CPUs / 64 GB RAM
        let high = ResourceProfileConfig::auto_detect(16, 64.0);
        assert_eq!(high.max_concurrent_ga_jobs, 4);
        assert_eq!(high.ga_worker_threads, 14);
        assert!(high.validate().is_ok());
    }

    #[test]
    fn test_resource_profile_env_override_and_validate() {
        let cfg = ResourceProfileConfig::from_env_with(8, 16.0, |key| match key {
            "BOT_MAX_CONCURRENT_GA" => Some("2".to_string()),
            "BOT_GA_THREADS" => Some("5".to_string()),
            "BOT_MEMORY_WARN_PCT" => Some("75.5".to_string()),
            "BOT_MEMORY_CRITICAL_PCT" => Some("88.0".to_string()),
            "BOT_MEMORY_CHECK_INTERVAL_SECS" => Some("10".to_string()),
            "BOT_LIVE_WINDOW_MIN_CANDLES" => Some("20000".to_string()),
            "BOT_DB_CANDLE_RETENTION_DAYS" => Some("45".to_string()),
            "BOT_SUBTICK_CACHE_TTL_HOURS" => Some("12".to_string()),
            _ => None,
        });
        assert_eq!(cfg.max_concurrent_ga_jobs, 2);
        assert_eq!(cfg.ga_worker_threads, 5);
        assert_eq!(cfg.memory_warn_threshold_pct, 75.5);
        assert_eq!(cfg.memory_critical_threshold_pct, 88.0);
        assert_eq!(cfg.memory_check_interval_secs, 10);
        assert_eq!(cfg.live_window_min_candles, 20_000);
        assert_eq!(cfg.db_candle_retention_days, 45);
        assert_eq!(cfg.subtick_cache_ttl_hours, 12);
        assert!(cfg.validate().is_ok());

        // Invalid threshold ordering
        let mut bad = cfg.clone();
        bad.memory_warn_threshold_pct = 90.0;
        bad.memory_critical_threshold_pct = 90.0;
        assert!(bad.validate().is_err());

        // Invalid zero GA jobs
        let mut bad_jobs = cfg.clone();
        bad_jobs.max_concurrent_ga_jobs = 0;
        assert!(bad_jobs.validate().is_err());

        // Invalid NaN threshold
        let mut bad_nan = cfg;
        bad_nan.memory_warn_threshold_pct = f64::NAN;
        assert!(bad_nan.validate().is_err());
    }

    #[test]
    fn test_resource_profile_serde_defaults_and_engine_resolve() {
        let partial_json = r#"{"max_concurrent_ga_jobs": 2, "ga_worker_threads": 6}"#;
        let parsed: ResourceProfileConfig =
            serde_json::from_str(partial_json).expect("partial ResourceProfileConfig JSON must deserialize");
        assert_eq!(parsed.max_concurrent_ga_jobs, 2);
        assert_eq!(parsed.ga_worker_threads, 6);
        assert_eq!(parsed.memory_warn_threshold_pct, 80.0);
        assert!(parsed.validate().is_ok());

        let engine_cfg = EngineConfig::default();
        let resolved = engine_cfg.resolve_resource_profile();
        assert!(resolved.validate().is_ok());
    }

    #[test]
    fn test_engine_config_risk_per_trade_pct_default_validate_and_serde() {
        let default_cfg = EngineConfig::default();
        assert!((default_cfg.risk_per_trade_pct - 0.015).abs() < 1e-12);
        assert!(default_cfg.validate().is_ok());

        for invalid in [0.0, -0.01, 1.0, 1.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut bad = EngineConfig::default();
            bad.risk_per_trade_pct = invalid;
            assert!(bad.validate().is_err(), "risk_per_trade_pct={} must fail validation", invalid);
        }

        for valid in [0.001, 0.015, 0.25, 0.99] {
            let mut ok = EngineConfig::default();
            ok.risk_per_trade_pct = valid;
            assert!(ok.validate().is_ok(), "risk_per_trade_pct={} must pass validation", valid);
        }

        let partial_json = r#"{"initial_cash": 120.0, "trading_leverage": 10.0}"#;
        let parsed: EngineConfig =
            serde_json::from_str(partial_json).expect("partial EngineConfig JSON must deserialize");
        assert!((parsed.initial_cash - 120.0).abs() < 1e-12);
        assert!((parsed.trading_leverage - 10.0).abs() < 1e-12);
        assert!((parsed.risk_per_trade_pct - 0.015).abs() < 1e-12);
        assert!(parsed.validate().is_ok());

        let empty_json = "{}";
        let parsed_empty: EngineConfig =
            serde_json::from_str(empty_json).expect("empty EngineConfig JSON must fallback to defaults");
        assert!((parsed_empty.risk_per_trade_pct - 0.015).abs() < 1e-12);
        assert!(parsed_empty.validate().is_ok());
    }
}

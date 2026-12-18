// trading_bot/bot_engine/examples/common/suite_config.rs
//
// Schema cấu hình Multi-Asset Walk-Forward Suite (defaults + cases)
// và bộ dựng Scorecard tổng hợp từ summary.json của các sub-process.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

use bot_engine::execution::paper_trader::{ExitReason, PaperTradeRecord, PositionType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketKind {
    #[serde(rename = "crypto_futures", alias = "futures", alias = "binance_futures")]
    CryptoFutures,
    #[serde(alias = "forex")]
    ForexCtrader,
    #[serde(alias = "stocks")]
    Stock,
}

impl MarketKind {
    pub fn folder_slug(self) -> &'static str {
        match self {
            Self::CryptoFutures => "crypto_futures",
            Self::ForexCtrader => "forex_ctrader",
            Self::Stock => "stock",
        }
    }

    pub fn is_supported(self) -> bool {
        matches!(self, Self::CryptoFutures | Self::ForexCtrader)
    }

    pub fn parse_cli_token(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "crypto_futures" | "futures" | "binance_futures" | "crypto" => Ok(Self::CryptoFutures),
            "forex_ctrader" | "forex" | "fx" | "ctrader" => Ok(Self::ForexCtrader),
            "stock" | "stocks" => Ok(Self::Stock),
            other => Err(format!(
                "--market khong hop le: '{}' (ho tro: crypto_futures, forex_ctrader)",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuiteMode {
    #[serde(alias = "fast")]
    FastChunked,
    #[serde(alias = "parity")]
    ParityActor,
}

impl SuiteMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FastChunked => "fast_chunked",
            Self::ParityActor => "parity_actor",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SuiteDefaults {
    pub strategy_id: String,
    pub total_fetch_days: i64,
    pub train_window_days: i64,
    pub validation_span_days: i64,
    pub reopt_interval_mins: i64,
    pub backtest_interval_mins: i64,
    pub mode: SuiteMode,
    pub enable_diag_eval: bool,
    pub enable_paper_trade: bool,
    pub initial_cash: f64,
    pub leverage: f64,
    pub risk_per_trade_pct: f64,
    pub max_capital_fraction: f64,
    pub commission_rate: f64,
    pub fractional_unit: f64,
    pub buffer_padding_bars: usize,
    pub weight_limit: u32,
    pub channel_capacity: usize,
    pub scanners: String,
    pub regimes: String,
}

impl Default for SuiteDefaults {
    fn default() -> Self {
        Self {
            strategy_id: "walk_forward_smart_seed".to_string(),
            total_fetch_days: 75,
            train_window_days: 40,
            validation_span_days: 0,
            reopt_interval_mins: 720,
            backtest_interval_mins: 240,
            mode: SuiteMode::FastChunked,
            enable_diag_eval: false,
            enable_paper_trade: true,
            initial_cash: 60.0,
            leverage: 20.0,
            risk_per_trade_pct: 0.015,
            max_capital_fraction: 0.10,
            commission_rate: 0.0004,
            fractional_unit: 0.0001,
            buffer_padding_bars: 200,
            weight_limit: 2400,
            channel_capacity: 64,
            scanners: "momentum".to_string(),
            regimes: "trending,range_bound".to_string(),
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuiteCaseConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub id: Option<String>,
    pub folder_name: Option<String>,
    pub market: MarketKind,
    pub symbol: String,
    pub notes: Option<String>,
    pub strategy_id: Option<String>,
    pub total_fetch_days: Option<i64>,
    pub train_window_days: Option<i64>,
    pub validation_span_days: Option<i64>,
    pub reopt_interval_mins: Option<i64>,
    pub backtest_interval_mins: Option<i64>,
    pub mode: Option<SuiteMode>,
    pub enable_diag_eval: Option<bool>,
    pub enable_paper_trade: Option<bool>,
    pub initial_cash: Option<f64>,
    pub leverage: Option<f64>,
    pub risk_per_trade_pct: Option<f64>,
    pub max_capital_fraction: Option<f64>,
    pub commission_rate: Option<f64>,
    pub fractional_unit: Option<f64>,
    pub buffer_padding_bars: Option<usize>,
    pub weight_limit: Option<u32>,
    pub channel_capacity: Option<usize>,
    pub scanners: Option<String>,
    pub regimes: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketSuiteDefaults {
    pub strategy_id: Option<String>,
    pub total_fetch_days: Option<i64>,
    pub train_window_days: Option<i64>,
    pub validation_span_days: Option<i64>,
    pub reopt_interval_mins: Option<i64>,
    pub backtest_interval_mins: Option<i64>,
    pub mode: Option<SuiteMode>,
    pub enable_diag_eval: Option<bool>,
    pub enable_paper_trade: Option<bool>,
    pub initial_cash: Option<f64>,
    pub leverage: Option<f64>,
    pub risk_per_trade_pct: Option<f64>,
    pub max_capital_fraction: Option<f64>,
    pub commission_rate: Option<f64>,
    pub fractional_unit: Option<f64>,
    pub buffer_padding_bars: Option<usize>,
    pub weight_limit: Option<u32>,
    pub channel_capacity: Option<usize>,
    pub scanners: Option<String>,
    pub regimes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuiteConfigFile {
    pub suite_name: String,
    #[serde(default)]
    pub market_enabled: HashMap<MarketKind, bool>,
    #[serde(default)]
    pub market_defaults: HashMap<MarketKind, MarketSuiteDefaults>,
    #[serde(default)]
    pub defaults: SuiteDefaults,
    pub cases: Vec<SuiteCaseConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedCaseConfig {
    pub case_index: usize,
    pub id: Option<String>,
    pub folder_name: String,
    pub storage_stem: String,
    pub market: MarketKind,
    pub symbol: String,
    pub notes: Option<String>,
    pub strategy_id: String,
    pub total_fetch_days: i64,
    pub train_window_days: i64,
    pub validation_span_days: i64,
    pub reopt_interval_mins: i64,
    pub backtest_interval_mins: i64,
    pub mode: SuiteMode,
    pub enable_diag_eval: bool,
    pub enable_paper_trade: bool,
    pub initial_cash: f64,
    pub leverage: f64,
    pub risk_per_trade_pct: f64,
    pub max_capital_fraction: f64,
    pub commission_rate: f64,
    pub fractional_unit: f64,
    pub buffer_padding_bars: usize,
    pub weight_limit: u32,
    pub channel_capacity: usize,
    pub scanners: String,
    pub regimes: String,
}

impl ResolvedCaseConfig {
    pub fn standalone_default() -> Self {
        let d = SuiteDefaults::default();
        Self {
            case_index: 1,
            id: None,
            folder_name: "ETHUSDT".to_string(),
            storage_stem: d.strategy_id.clone(),
            market: MarketKind::CryptoFutures,
            symbol: "ETHUSDT".to_string(),
            notes: Some("Standalone single case".to_string()),
            strategy_id: d.strategy_id,
            total_fetch_days: d.total_fetch_days,
            train_window_days: d.train_window_days,
            validation_span_days: d.validation_span_days,
            reopt_interval_mins: d.reopt_interval_mins,
            backtest_interval_mins: d.backtest_interval_mins,
            mode: d.mode,
            enable_diag_eval: d.enable_diag_eval,
            enable_paper_trade: d.enable_paper_trade,
            initial_cash: d.initial_cash,
            leverage: d.leverage,
            risk_per_trade_pct: d.risk_per_trade_pct,
            max_capital_fraction: d.max_capital_fraction,
            commission_rate: d.commission_rate,
            fractional_unit: d.fractional_unit,
            buffer_padding_bars: d.buffer_padding_bars,
            weight_limit: d.weight_limit,
            channel_capacity: d.channel_capacity,
            scanners: d.scanners,
            regimes: d.regimes,
        }
    }

    pub fn train_window_bars(&self) -> usize {
        (self.train_window_days * 24 * 60) as usize
    }

    pub fn validation_span_bars(&self) -> usize {
        (self.validation_span_days * 24 * 60) as usize
    }

    pub fn validate_invariants(&self) -> Result<(), String> {
        if self.symbol.trim().is_empty() {
            return Err(format!("Case #{}: symbol không được rỗng", self.case_index));
        }
        if !self.market.is_supported() {
            return Err(format!(
                "Case #{} ({} / {}): Market '{}' chưa được hỗ trợ data/execution adapter trong bot_engine (hãy đặt enabled=false hoặc chờ hạ tầng).",
                self.case_index,
                self.market.folder_slug(),
                self.symbol,
                self.market.folder_slug()
            ));
        }
        if self.train_window_days < 5 {
            return Err(format!(
                "Case #{} ({}): train_window_days ({}) phải >= 5",
                self.case_index, self.symbol, self.train_window_days
            ));
        }
        if self.total_fetch_days <= self.train_window_days {
            return Err(format!(
                "Case #{} ({}): total_fetch_days ({}) phải lớn hơn train_window_days ({}) để có cửa sổ OOS",
                self.case_index, self.symbol, self.total_fetch_days, self.train_window_days
            ));
        }
        if self.validation_span_days < 0 {
            return Err(format!(
                "Case #{} ({}): validation_span_days ({}) phải >= 0",
                self.case_index, self.symbol, self.validation_span_days
            ));
        }
        if self.reopt_interval_mins <= 0 || self.backtest_interval_mins <= 0 {
            return Err(format!(
                "Case #{} ({}): reopt_interval_mins và backtest_interval_mins phải > 0",
                self.case_index, self.symbol
            ));
        }
        if !self.initial_cash.is_finite() || self.initial_cash <= 0.0 {
            return Err(format!(
                "Case #{} ({}): initial_cash ({}) không hợp lệ",
                self.case_index, self.symbol, self.initial_cash
            ));
        }
        if !self.leverage.is_finite() || self.leverage < 1.0 {
            return Err(format!(
                "Case #{} ({}): leverage ({}) phải >= 1.0",
                self.case_index, self.symbol, self.leverage
            ));
        }
        if !self.risk_per_trade_pct.is_finite()
            || self.risk_per_trade_pct <= 0.0
            || self.risk_per_trade_pct > 1.0
        {
            return Err(format!(
                "Case #{} ({}): risk_per_trade_pct ({}) phải trong (0, 1]",
                self.case_index, self.symbol, self.risk_per_trade_pct
            ));
        }
        if !self.max_capital_fraction.is_finite()
            || self.max_capital_fraction <= 0.0
            || self.max_capital_fraction > 1.0
        {
            return Err(format!(
                "Case #{} ({}): max_capital_fraction ({}) phải trong (0, 1]",
                self.case_index, self.symbol, self.max_capital_fraction
            ));
        }
        if !self.commission_rate.is_finite() || self.commission_rate < 0.0 {
            return Err(format!(
                "Case #{} ({}): commission_rate ({}) phải >= 0",
                self.case_index, self.symbol, self.commission_rate
            ));
        }
        if !self.fractional_unit.is_finite() || self.fractional_unit <= 0.0 {
            return Err(format!(
                "Case #{} ({}): fractional_unit ({}) phải > 0",
                self.case_index, self.symbol, self.fractional_unit
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct SuiteCliOverrides {
    pub mode: Option<SuiteMode>,
    pub reopt_interval_mins: Option<i64>,
    pub enable_diag_eval: Option<bool>,
    pub scanners: Option<String>,
    pub regimes: Option<String>,
    pub only_markets: Option<Vec<MarketKind>>,
    pub only_symbols: Option<Vec<String>>,
}

pub fn sanitize_path_component(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "case".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Tách & kiểm định toàn bộ case được bật từ JSON cấu hình suite.
pub fn resolve_enabled_cases(
    suite: &SuiteConfigFile,
    suite_run_id: &str,
    overrides: &SuiteCliOverrides,
) -> Result<Vec<ResolvedCaseConfig>, String> {
    let d = &suite.defaults;
    let only_upper: Option<Vec<String>> = overrides.only_symbols.as_ref().map(|syms| {
        syms.iter()
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect()
    });

    let mut filtered: Vec<(usize, &SuiteCaseConfig)> = Vec::new();
    for (idx, c) in suite.cases.iter().enumerate() {
        if !c.enabled {
            continue;
        }
        if let Some(ref allow_markets) = overrides.only_markets {
            if !allow_markets.contains(&c.market) {
                continue;
            }
        } else if !suite.market_enabled.get(&c.market).copied().unwrap_or(true) {
            continue;
        }
        let sym_upper = c.symbol.trim().to_ascii_uppercase();
        if let Some(ref allow) = only_upper {
            if !allow.iter().any(|s| s == &sym_upper) {
                continue;
            }
        }
        filtered.push((idx + 1, c));
    }

    if filtered.is_empty() {
        return Err("Không có test case nào đang bật (enabled=true) khớp bộ lọc để chạy!".to_string());
    }

    // Đếm trùng lặp (market, symbol) để chỉ gắn hậu tố khi thật sự cần thiết
    let mut dup_counts: HashMap<(MarketKind, String), usize> = HashMap::new();
    for (_, c) in &filtered {
        let key = (c.market, c.symbol.trim().to_ascii_uppercase());
        *dup_counts.entry(key).or_insert(0) += 1;
    }

    let safe_suite_id = sanitize_path_component(suite_run_id);
    let mut resolved = Vec::with_capacity(filtered.len());

    for (case_index, c) in filtered {
        let symbol = c.symbol.trim().to_ascii_uppercase();
        let key = (c.market, symbol.clone());
        let is_dup = dup_counts.get(&key).copied().unwrap_or(0) > 1;

        let folder_name = if let Some(ref custom_dir) = c.folder_name {
            sanitize_path_component(custom_dir)
        } else if is_dup {
            let suffix = c
                .id
                .as_deref()
                .map(sanitize_path_component)
                .unwrap_or_else(|| format!("case{}", case_index));
            format!("{}__{}", sanitize_path_component(&symbol), suffix)
        } else {
            sanitize_path_component(&symbol)
        };

        let storage_stem = format!(
            "{}__{:02}__{}__{}",
            safe_suite_id,
            case_index,
            c.market.folder_slug(),
            folder_name
        );

        let md = suite.market_defaults.get(&c.market);
        let item = ResolvedCaseConfig {
            case_index,
            id: c.id.clone(),
            folder_name,
            storage_stem,
            market: c.market,
            symbol,
            notes: c.notes.clone(),
            strategy_id: c
                .strategy_id
                .clone()
                .or_else(|| md.and_then(|m| m.strategy_id.clone()))
                .unwrap_or_else(|| d.strategy_id.clone()),
            total_fetch_days: c
                .total_fetch_days
                .or_else(|| md.and_then(|m| m.total_fetch_days))
                .unwrap_or(d.total_fetch_days),
            train_window_days: c
                .train_window_days
                .or_else(|| md.and_then(|m| m.train_window_days))
                .unwrap_or(d.train_window_days),
            validation_span_days: c
                .validation_span_days
                .or_else(|| md.and_then(|m| m.validation_span_days))
                .unwrap_or(d.validation_span_days),
            reopt_interval_mins: overrides
                .reopt_interval_mins
                .or(c.reopt_interval_mins)
                .or_else(|| md.and_then(|m| m.reopt_interval_mins))
                .unwrap_or(d.reopt_interval_mins),
            backtest_interval_mins: c
                .backtest_interval_mins
                .or_else(|| md.and_then(|m| m.backtest_interval_mins))
                .unwrap_or(d.backtest_interval_mins),
            mode: overrides
                .mode
                .or(c.mode)
                .or_else(|| md.and_then(|m| m.mode))
                .unwrap_or(d.mode),
            enable_diag_eval: overrides
                .enable_diag_eval
                .or(c.enable_diag_eval)
                .or_else(|| md.and_then(|m| m.enable_diag_eval))
                .unwrap_or(d.enable_diag_eval),
            enable_paper_trade: c
                .enable_paper_trade
                .or_else(|| md.and_then(|m| m.enable_paper_trade))
                .unwrap_or(d.enable_paper_trade),
            initial_cash: c
                .initial_cash
                .or_else(|| md.and_then(|m| m.initial_cash))
                .unwrap_or(d.initial_cash),
            leverage: c
                .leverage
                .or_else(|| md.and_then(|m| m.leverage))
                .unwrap_or(d.leverage),
            risk_per_trade_pct: c
                .risk_per_trade_pct
                .or_else(|| md.and_then(|m| m.risk_per_trade_pct))
                .unwrap_or(d.risk_per_trade_pct),
            max_capital_fraction: c
                .max_capital_fraction
                .or_else(|| md.and_then(|m| m.max_capital_fraction))
                .unwrap_or(d.max_capital_fraction),
            commission_rate: c
                .commission_rate
                .or_else(|| md.and_then(|m| m.commission_rate))
                .unwrap_or(d.commission_rate),
            fractional_unit: c
                .fractional_unit
                .or_else(|| md.and_then(|m| m.fractional_unit))
                .unwrap_or(d.fractional_unit),
            buffer_padding_bars: c
                .buffer_padding_bars
                .or_else(|| md.and_then(|m| m.buffer_padding_bars))
                .unwrap_or(d.buffer_padding_bars),
            weight_limit: c
                .weight_limit
                .or_else(|| md.and_then(|m| m.weight_limit))
                .unwrap_or(d.weight_limit),
            channel_capacity: c
                .channel_capacity
                .or_else(|| md.and_then(|m| m.channel_capacity))
                .unwrap_or(d.channel_capacity),
            scanners: overrides
                .scanners
                .clone()
                .or_else(|| c.scanners.clone())
                .or_else(|| md.and_then(|m| m.scanners.clone()))
                .unwrap_or_else(|| d.scanners.clone()),
            regimes: overrides
                .regimes
                .clone()
                .or_else(|| c.regimes.clone())
                .or_else(|| md.and_then(|m| m.regimes.clone()))
                .unwrap_or_else(|| d.regimes.clone()),
        };

        item.validate_invariants()?;
        resolved.push(item);
    }

    Ok(resolved)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseSummaryReport {
    pub case_index: usize,
    pub folder_name: String,
    pub market: String,
    pub symbol: String,
    pub status: String,
    pub mode: String,
    pub total_fetch_days: i64,
    pub train_window_days: i64,
    pub bars_evaluated: usize,
    pub reopt_count: usize,
    pub initial_cash: f64,
    pub final_equity: f64,
    pub net_pnl_usd: f64,
    pub return_pct: f64,
    pub max_drawdown_pct: f64,
    pub total_trades: usize,
    pub win_rate_pct: f64,
    pub profit_factor: f64,
    pub long_trades: usize,
    pub long_pnl_usd: f64,
    pub short_trades: usize,
    pub short_pnl_usd: f64,
    pub hard_sl_count: usize,
    pub tsl_win_count: usize,
    pub tsl_loss_count: usize,
    pub duration_secs: f64,
    pub error_message: Option<String>,
}

pub fn build_case_summary_report(
    cfg: &ResolvedCaseConfig,
    trades: &[PaperTradeRecord],
    bars_evaluated: usize,
    reopt_count: usize,
    duration_secs: f64,
) -> CaseSummaryReport {
    let mut final_equity = cfg.initial_cash;
    let mut peak_equity = cfg.initial_cash;
    let mut max_dd_pct = 0.0_f64;

    let mut wins = 0usize;
    let mut gross_profit = 0.0_f64;
    let mut gross_loss = 0.0_f64;

    let mut long_trades = 0usize;
    let mut long_pnl_usd = 0.0_f64;
    let mut short_trades = 0usize;
    let mut short_pnl_usd = 0.0_f64;

    let mut hard_sl_count = 0usize;
    let mut tsl_win_count = 0usize;
    let mut tsl_loss_count = 0usize;

    for t in trades {
        final_equity = t.equity_after;
        if final_equity > peak_equity {
            peak_equity = final_equity;
        }
        if peak_equity > 0.0 {
            let dd = ((peak_equity - final_equity) / peak_equity) * 100.0;
            if dd > max_dd_pct {
                max_dd_pct = dd;
            }
        }

        if t.net_pnl > 0.0 {
            wins += 1;
            gross_profit += t.net_pnl;
        } else {
            gross_loss += t.net_pnl.abs();
        }

        match t.pos_type {
            PositionType::Long => {
                long_trades += 1;
                long_pnl_usd += t.net_pnl;
            }
            PositionType::Short => {
                short_trades += 1;
                short_pnl_usd += t.net_pnl;
            }
            PositionType::None => {}
        }

        match t.exit_reason {
            ExitReason::HardStopLoss => hard_sl_count += 1,
            ExitReason::TrailingStopLoss => {
                if t.net_pnl > 0.0 {
                    tsl_win_count += 1;
                } else {
                    tsl_loss_count += 1;
                }
            }
            _ => {}
        }
    }

    let total_trades = trades.len();
    let net_pnl_usd = final_equity - cfg.initial_cash;
    let return_pct = if cfg.initial_cash > 0.0 {
        (net_pnl_usd / cfg.initial_cash) * 100.0
    } else {
        0.0
    };
    let win_rate_pct = if total_trades > 0 {
        (wins as f64 / total_trades as f64) * 100.0
    } else {
        0.0
    };
    let profit_factor = if gross_loss > 1e-12 {
        gross_profit / gross_loss
    } else if gross_profit > 0.0 {
        99.99
    } else {
        0.0
    };

    CaseSummaryReport {
        case_index: cfg.case_index,
        folder_name: cfg.folder_name.clone(),
        market: cfg.market.folder_slug().to_string(),
        symbol: cfg.symbol.clone(),
        status: "OK".to_string(),
        mode: cfg.mode.as_str().to_string(),
        total_fetch_days: cfg.total_fetch_days,
        train_window_days: cfg.train_window_days,
        bars_evaluated,
        reopt_count,
        initial_cash: cfg.initial_cash,
        final_equity,
        net_pnl_usd,
        return_pct,
        max_drawdown_pct: max_dd_pct,
        total_trades,
        win_rate_pct,
        profit_factor,
        long_trades,
        long_pnl_usd,
        short_trades,
        short_pnl_usd,
        hard_sl_count,
        tsl_win_count,
        tsl_loss_count,
        duration_secs,
        error_message: None,
    }
}

pub fn build_failed_case_report(
    cfg: &ResolvedCaseConfig,
    duration_secs: f64,
    error_message: String,
) -> CaseSummaryReport {
    CaseSummaryReport {
        case_index: cfg.case_index,
        folder_name: cfg.folder_name.clone(),
        market: cfg.market.folder_slug().to_string(),
        symbol: cfg.symbol.clone(),
        status: "FAILED".to_string(),
        mode: cfg.mode.as_str().to_string(),
        total_fetch_days: cfg.total_fetch_days,
        train_window_days: cfg.train_window_days,
        bars_evaluated: 0,
        reopt_count: 0,
        initial_cash: cfg.initial_cash,
        final_equity: cfg.initial_cash,
        net_pnl_usd: 0.0,
        return_pct: 0.0,
        max_drawdown_pct: 0.0,
        total_trades: 0,
        win_rate_pct: 0.0,
        profit_factor: 0.0,
        long_trades: 0,
        long_pnl_usd: 0.0,
        short_trades: 0,
        short_pnl_usd: 0.0,
        hard_sl_count: 0,
        tsl_win_count: 0,
        tsl_loss_count: 0,
        duration_secs,
        error_message: Some(error_message),
    }
}

pub fn format_suite_scorecard_lines(reports: &[CaseSummaryReport]) -> Vec<String> {
    let mut lines = vec![
        "╔══════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════════╗".to_string(),
        "║ 🏆 SUITE SCORECARD (MULTI-ASSET WALK-FORWARD BENCHMARK)                                                                                     ║".to_string(),
        "╠═════╦════════════════╦═════════╦════════╦══════════╦══════════╦═════════╦════════╦════════╦════════╦═══════════════╦══════════════════╦════════╣".to_string(),
        "║ IDX ║ FOLDER         ║ MARKET  ║ STATUS ║ RETURN % ║ NET PNL  ║ MAX DD% ║ TRADES ║  WR %  ║   PF   ║  LONG / SHORT ║ HARD / TSL_W / L ║  TIME  ║".to_string(),
        "╠═════╬════════════════╬═════════╬════════╬══════════╬══════════╬═════════╬════════╬════════╬════════╬═══════════════╬══════════════════╬════════╣".to_string(),
    ];

    let mut passed_cases = 0usize;
    let mut profitable_cases = 0usize;
    let mut total_pnl = 0.0_f64;
    let mut total_trades = 0usize;

    for r in reports {
        if r.status == "OK" {
            passed_cases += 1;
            total_pnl += r.net_pnl_usd;
            total_trades += r.total_trades;
            if r.net_pnl_usd > 0.0 {
                profitable_cases += 1;
            }
        }
        let ls = format!("{}/{}", r.long_trades, r.short_trades);
        let exits = format!("{}/{}/{}", r.hard_sl_count, r.tsl_win_count, r.tsl_loss_count);
        lines.push(format!(
            "║ {:>3} ║ {:<14} ║ {:<7} ║ {:<6} ║ {:>+7.2}% ║ {:>+7.2}$ ║ {:>6.2}% ║ {:>6} ║ {:>5.1}% ║ {:>6.2} ║ {:^13} ║ {:^16} ║ {:>5.1}s ║",
            r.case_index,
            truncate_cell(&r.folder_name, 14),
            truncate_cell(&r.market, 7),
            truncate_cell(&r.status, 6),
            r.return_pct,
            r.net_pnl_usd,
            r.max_drawdown_pct,
            r.total_trades,
            r.win_rate_pct,
            r.profit_factor,
            ls,
            exits,
            r.duration_secs
        ));
    }

    lines.push("╚═════╩════════════════╩═════════╩════════╩══════════╩══════════╩═════════╩════════╩════════╩════════╩═══════════════╩══════════════════╩════════╝".to_string());
    lines.push(format!(
        "📊 [SUITE SUMMARY] Completed OK: {}/{} | Profitable: {}/{} | Total Net PnL: {:+.2} USD | Total Closed Trades: {}",
        passed_cases,
        reports.len(),
        profitable_cases,
        reports.len(),
        total_pnl,
        total_trades
    ));
    for r in reports {
        if let Some(ref err) = r.error_message {
            lines.push(format!("❌ [CASE #{} FAILED] {}: {}", r.case_index, r.folder_name, err));
        }
    }
    lines
}

fn truncate_cell(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        s.chars().take(max_len).collect()
    }
}

/// Xác định thư mục `examples/` chuẩn xác dù chạy từ workspace root hay `trading_bot/bot_engine`.
pub fn resolve_examples_root() -> PathBuf {
    let direct = Path::new("examples");
    if direct.is_dir() {
        return direct.to_path_buf();
    }
    let from_root = Path::new("trading_bot/bot_engine/examples");
    if from_root.is_dir() {
        return from_root.to_path_buf();
    }
    direct.to_path_buf()
}

/// Tìm file cấu hình tương đối dù chạy `cargo run` ở workspace root hay `trading_bot/bot_engine`.
pub fn resolve_example_path(rel_path: &str) -> PathBuf {
    let direct = Path::new(rel_path);
    if direct.exists() {
        return direct.to_path_buf();
    }
    let from_root = Path::new("trading_bot/bot_engine").join(rel_path);
    if from_root.exists() {
        return from_root;
    }
    let from_examples = resolve_examples_root().join(rel_path);
    if from_examples.exists() {
        return from_examples;
    }
    direct.to_path_buf()
}

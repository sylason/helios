// strategies_backtests/helios/tests/integration.rs

mod common;

#[path = "integration/test_strategy_lifecycle.rs"]
mod test_strategy_lifecycle;

#[path = "integration/test_live_protection_guards.rs"]
mod test_live_protection_guards;

// strategies_backtests/helios/tests/risk.rs

mod common;

#[path = "risk/test_position_sizing.rs"]
mod test_position_sizing;

#[path = "risk/test_stagnant_release.rs"]
mod test_stagnant_release;

#[path = "risk/test_trailing_stop.rs"]
mod test_trailing_stop;

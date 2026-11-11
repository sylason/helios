use crate::types::{ScannerId, MarketRegime};

/// 🧭 [PHÂN LUỒNG THẨM QUYỀN CHỌN LỌC PLAYBOOK THEO CHẾ ĐỘ THỊ TRƯỜNG]
/// (TODO-AUDIT-NEW-115 / H-GATE-02)
/// Trả về `(is_eligible, ineligibility_reason)`.
#[inline]
pub fn is_scanner_eligible_for_regime(id: ScannerId, regime: MarketRegime) -> (bool, &'static str) {
    match regime {
        MarketRegime::Trending => match id {
            ScannerId::TrendPullback | ScannerId::MomentumIgnition | ScannerId::AbsorptionScout => {
                (true, "")
            }
            ScannerId::RangeOscillator => (
                false,
                "Ineligible in Trending regime: RangeOscillator is disabled during macro trends",
            ),
            ScannerId::ClimaxReversal => (
                false,
                "Ineligible in Trending regime: ClimaxReversal prohibited from counter-trend knife-catching",
            ),
            ScannerId::AnomalyFade => (
                false,
                "Ineligible in Trending regime: AnomalyFade prohibited from stepping in front of macro trends",
            ),
        },
        MarketRegime::RangeBound => match id {
            ScannerId::RangeOscillator
            | ScannerId::AbsorptionScout
            | ScannerId::ClimaxReversal
            | ScannerId::AnomalyFade => (true, ""),
            ScannerId::TrendPullback => (
                false,
                "Ineligible in RangeBound regime: TrendPullback requires directional macro momentum",
            ),
            ScannerId::MomentumIgnition => (
                false,
                "Ineligible in RangeBound regime: MomentumIgnition false-breakouts suppressed in chop",
            ),
        },
        MarketRegime::Breakout => match id {
            ScannerId::MomentumIgnition | ScannerId::AbsorptionScout => (true, ""),
            ScannerId::TrendPullback => (
                false,
                "Ineligible in Breakout regime: TrendPullback awaits formed pullback, not initial thrust",
            ),
            ScannerId::RangeOscillator => (
                false,
                "Ineligible in Breakout regime: RangeOscillator prohibited from fading volatility expansions",
            ),
            ScannerId::ClimaxReversal => (
                false,
                "Ineligible in Breakout regime: ClimaxReversal prohibited from counter-breakout fading",
            ),
            ScannerId::AnomalyFade => (
                false,
                "Ineligible in Breakout regime: AnomalyFade prohibited during explosive expansions",
            ),
        },
        MarketRegime::VolatilityFlatline | MarketRegime::TurbulentChaos | MarketRegime::DataAnomaly => {
            (false, "Ineligible in un-tradable safety regime")
        }
    }
}

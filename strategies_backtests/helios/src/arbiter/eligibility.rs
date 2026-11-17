use crate::types::{ScannerId, MarketRegime};

/// 🧭 [PHÂN LUỒNG THẨM QUYỀN CHỌN LỌC PLAYBOOK THEO 2 PHA NỀN THỊ TRƯỜNG - CHẶNG 1]
/// (TODO-AUDIT-NEW-115 / TASK-FORENSIC-06 / TASK-FORENSIC-12)
/// Trả về `(is_eligible, ineligibility_reason)`.
#[inline]
pub fn is_scanner_eligible_for_regime(id: ScannerId, regime: MarketRegime) -> (bool, &'static str) {
    match regime {
        MarketRegime::Trending => match id {
            ScannerId::TrendPullback | ScannerId::MomentumIgnition => (true, ""),
            ScannerId::RangeOscillator => (
                false,
                "Ineligible in Trending regime: RangeOscillator is disabled during macro trends",
            ),
            ScannerId::ClimaxReversal => (
                false,
                "Ineligible in Trending regime: ClimaxReversal prohibited from counter-trend knife-catching",
            ),
            ScannerId::AbsorptionScout => (
                false,
                "Ineligible in Trending regime: AbsorptionScout restricted to RangeBound compression",
            ),
        },
        MarketRegime::RangeBound => match id {
            ScannerId::RangeOscillator
            | ScannerId::AbsorptionScout
            | ScannerId::ClimaxReversal
            | ScannerId::MomentumIgnition => (true, ""),
            ScannerId::TrendPullback => (
                false,
                "Ineligible in RangeBound regime: TrendPullback requires directional macro momentum",
            ),
        },
        MarketRegime::VolatilityFlatline | MarketRegime::TurbulentChaos | MarketRegime::DataAnomaly => {
            (false, "Ineligible in un-tradable safety regime")
        }
    }
}

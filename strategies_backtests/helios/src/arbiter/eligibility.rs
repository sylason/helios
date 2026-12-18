use crate::types::{ScannerId, MarketRegime};

/// 🧭 [PHÂN LUỒNG THẨM QUYỀN CHỌN LỌC PLAYBOOK THEO 2 PHA NỀN THỊ TRƯỜNG — H-V3-09]
/// Trả về `(is_eligible, ineligibility_reason)`.
#[inline]
pub fn is_scanner_eligible_for_regime(id: ScannerId, regime: MarketRegime) -> (bool, &'static str) {
    match regime {
        MarketRegime::Trending => match id {
            // [H-V3-09]: Mở khóa `ClimaxReversal` trong `Trending` (cao trào đảo chiều thực tế xảy ra ở cuối sóng xu hướng,
            // vùng giá phóng cực xa KAMA — đối lập hoàn toàn với `TrendPullback` đánh hồi gần KAMA, 0 chồng chéo).
            ScannerId::TrendPullback
            | ScannerId::MomentumIgnition
            | ScannerId::ClimaxReversal => (true, ""),
            ScannerId::RangeOscillator => (
                false,
                "Ineligible in Trending regime: RangeOscillator is disabled during macro trends",
            ),
            ScannerId::AbsorptionScout => (
                false,
                "Ineligible in Trending regime: AbsorptionScout restricted to RangeBound compression",
            ),
        },
        MarketRegime::RangeBound => match id {
            // [PA 1]: Cho phép `MomentumIgnition` hoạt động trong `RangeBound` (bứt phá thoát nén khỏi hộp Donchian kèm chốt chống bắt dao rơi).
            ScannerId::RangeOscillator
            | ScannerId::AbsorptionScout
            | ScannerId::ClimaxReversal
            | ScannerId::MomentumIgnition => (true, ""),
            ScannerId::TrendPullback => (
                false,
                "Ineligible in RangeBound regime: TrendPullback requires directional macro momentum",
            ),
        },
        MarketRegime::Neutral => (false, "Ineligible in Neutral transition regime"),
        MarketRegime::VolatilityFlatline | MarketRegime::TurbulentChaos | MarketRegime::DataAnomaly => {
            (false, "Ineligible in un-tradable safety regime")
        }
    }
}

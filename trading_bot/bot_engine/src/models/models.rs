use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Dữ liệu vi cấu trúc & mở rộng tùy chọn theo năng lực của từng sàn / thị trường.
/// `None` biểu thị sàn hoặc nguồn dữ liệu không cung cấp trường này (phân biệt hoàn toàn với `Some(0.0)`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CandleExtras {
    #[serde(default)]
    pub quote_volume: Option<f64>,
    #[serde(default)]
    pub taker_buy_volume: Option<f64>,
    #[serde(default)]
    pub trade_count: Option<u64>,
}

/// Mở rộng vi cấu trúc nến bổ sung (tách khỏi `CandleExtras` để bảo toàn tương thích ngược 100%
/// cho các struct-literal caller; hợp nhất trực tiếp vào `CandleExtras` ở Stage 3 hậu-WIP).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CandleMicrostructureExt {
    #[serde(default)]
    pub taker_buy_quote_vol: Option<f64>,
    #[serde(default)]
    pub spread_avg: Option<f64>,
}

/// Chuẩn hóa và kẹp dữ liệu Taker Buy Volume theo định luật bảo toàn khối lượng: `0.0 <= tbv <= volume`.
/// Trả về `None` nếu giá trị đầu vào thiếu, `NaN`, hoặc âm.
#[inline]
pub fn sanitize_taker_buy_volume(volume: f64, raw_tbv: Option<f64>) -> Option<f64> {
    let tbv = raw_tbv?;
    if !volume.is_finite() || !tbv.is_finite() || tbv < 0.0 {
        return None;
    }
    Some(tbv.min(volume.max(0.0)))
}

/// Cấu trúc nến 1 phút cơ bản (Core OHLCV phổ quát + trường mở rộng đa sàn)
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Candle {
    pub symbol: String,
    pub timestamp: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    #[serde(default)]
    pub extras: CandleExtras,
}

impl Candle {
    /// Tính toán giá trị thanh khoản danh nghĩa hiệu dụng (Quote Asset Volume - USDT).
    /// Nếu sàn đã cấp `extras.quote_volume` (`Some(v)` với `v > 0.0`) thì dùng trực tiếp 1:1.
    /// Nếu nến lịch sử từ CSV cũ / Forex / mock có `None` (hoặc `<= 0.0`), tự động fallback về `close * volume`.
    #[inline]
    pub fn effective_quote_volume(&self) -> f64 {
        self.extras
            .quote_volume
            .filter(|&v| v.is_finite() && v > 0.0)
            .unwrap_or_else(|| self.close * self.volume)
    }

    /// Khối lượng bán chủ động (Taker Sell Base Volume = `volume - taker_buy_volume`).
    #[inline]
    pub fn taker_sell_volume(&self) -> Option<f64> {
        self.extras
            .taker_buy_volume
            .map(|tbv| (self.volume - tbv).max(0.0))
    }

    /// Chênh lệch dòng tiền chủ động (`taker_buy_volume - taker_sell_volume = 2 * taker_buy_volume - volume`).
    #[inline]
    pub fn volume_delta(&self) -> Option<f64> {
        self.extras
            .taker_buy_volume
            .map(|tbv| 2.0 * tbv - self.volume)
    }
}

/// Các loại hành động giao dịch
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TradeAction {
    OpenLong,
    CloseLong,
    OpenShort,
    CloseShort,
}

/// Tín hiệu giao dịch được tạo ra từ Strategy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeSignal {
    pub symbol: String,
    pub action: TradeAction,
    pub price: f64,
    pub params: Option<serde_json::Value>,
}

/// Các trạng thái của một tài sản (Finite State Machine)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AssetState {
    InitialSync,    // Đang tải dữ liệu 30 ngày
    Optimizing,     // Đang chạy GA để tìm Params
    Trading,        // Đang trade real-time
    Observing,      // Chế độ an toàn (chỉ xem, không trade)
    Stopped,        // Dừng hoạt động
}

/// Các lệnh khẩn cấp từ hệ thống hoặc người dùng
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EmergencyCmd {
    PanicCloseAll,
    StopAsset(String),
    SystemShutdown,
}

/// Tin nhắn báo cáo trạng thái dành cho UI
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusUpdate {
    pub symbol: String,
    pub state: AssetState,
    pub message: String,
}

/// Dữ liệu DNA đã được tối ưu hóa cho một cặp tiền và chiến lược cụ thể
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizedDna {
    pub symbol: String,
    pub strategy_id: String,
    pub dna: Vec<f64>,
    pub mapping: HashMap<String, usize>,
    pub fitness: f64,
    pub stats: HashMap<String, f64>,
    pub updated_at: i64,
}

/// Siêu dữ liệu kiểm định toàn vẹn DNA (FNV-1a signature, độ rộng gen, map tham số đọc được và TTL).
/// Tách khỏi `OptimizedDna` để bảo toàn tương thích ngược cho các caller WIP hiện hữu; hợp nhất trực tiếp ở Stage 3 hậu-WIP.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DnaIntegrityMeta {
    #[serde(default)]
    pub dna_signature: Option<u64>,
    #[serde(default)]
    pub dna_width: Option<usize>,
    #[serde(default)]
    pub named_params: HashMap<String, f64>,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
}

/// Bản ghi DNA đầy đủ kết hợp `OptimizedDna` gốc và `DnaIntegrityMeta` cho tầng lưu trữ SQLite.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OptimizedDnaRecord {
    pub dna: OptimizedDna,
    #[serde(default)]
    pub meta: DnaIntegrityMeta,
}

/// 🛡️ [E-V2-05 / Guard 9]: Trạng thái kênh truyền DNA 3 trạng thái giữa ProspectorRunner và AssetActor.
/// Phân biệt rõ ràng giữa trạng thái khởi tạo (`Pending`), DNA hợp lệ (`Active`),
/// và chế độ phòng thủ đứng ngoài thật sự (`FlatDefense`) khi toàn bộ Top-K trượt WFE Gate.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub enum DnaChannelState {
    /// Chưa có tín hiệu mới từ Optimizer (trạng thái khởi tạo kênh)
    #[default]
    Pending,
    /// Đã có bộ DNA hợp lệ vượt chuẩn WFE Gate (hoặc Cold Start Fallback)
    Active(OptimizedDna),
    /// Toàn bộ ứng viên Top-K bị WFE Gate từ chối -> khóa mở lệnh mới, vẫn quản lý SL/Trailing vị thế đang mở
    FlatDefense,
}

/// [THE BRAIN] Quản lý dữ liệu OHLCV và các chỉ báo của một tài sản
pub struct Asset {
    pub symbol: String,
    /// Bộ nhớ đệm nến 1m (Co giãn linh động theo cấu hình)
    pub ohlcv: VecDeque<Candle>,
    /// Kho chứa các chỉ báo kỹ thuật đã tính toán (Key: Tên chỉ báo)
    pub indicators: HashMap<String, Arc<Vec<f64>>>,
    /// [TODO-AUDIT-NEW-15] Dung lượng bộ đệm RAM tối đa linh động (mặc định: 43,200 nến = 30 ngày)
    pub max_capacity: usize,
}

impl Asset {
    pub fn new(symbol: String) -> Self {
        Self::new_with_capacity(symbol, 43200)
    }

    /// [TODO-AUDIT-NEW-15] Khởi tạo Asset với dung lượng bộ đệm RAM tùy biến theo cấu hình
    pub fn new_with_capacity(symbol: String, capacity: usize) -> Self {
        let cap = capacity.max(1000);
        Self {
            symbol,
            ohlcv: VecDeque::with_capacity(cap),
            indicators: HashMap::new(),
            max_capacity: cap,
        }
    }

    /// Thêm nến mới và tự động xóa nến cũ nếu vượt quá dung lượng max_capacity. Chống trùng lặp.
    pub fn push_candle(&mut self, candle: Candle) {
        // Kiểm tra chống trùng lặp / nến cũ
        if let Some(last) = self.ohlcv.back() {
            if candle.timestamp <= last.timestamp {
                return; // Bỏ qua nếu là nến cũ hoặc trùng lặp
            }
        }
        
        if self.ohlcv.len() >= self.max_capacity {
            self.ohlcv.pop_front();
        }
        self.ohlcv.push_back(candle);
    }

    /// Lấy toàn bộ dữ liệu dưới dạng Vec (phục vụ HeliosBridge)
    pub fn get_candles_vec(&self) -> Vec<Candle> {
        self.ohlcv.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gap_filler_deduplication() {
        let mut asset = Asset::new("BTCUSDT".to_string());
        
        // Tạo hàm helper để tạo nến nhanh
        let make_candle = |ts: i64| Candle {
            symbol: "BTCUSDT".to_string(),
            timestamp: ts,
            open: 100.0,
            high: 100.0,
            low: 100.0,
            close: 100.0,
            volume: 10.0,
            extras: CandleExtras {
                quote_volume: Some(1000.0),
                ..Default::default()
            },
        };

        // 1. Khởi tạo mảng nến có khoảng trống (Gap) ở giữa (Mất mạng phút 2, 3)
        asset.push_candle(make_candle(1000)); // Phút 1
        asset.push_candle(make_candle(4000)); // Phút 4 (Có mạng lại)
        asset.push_candle(make_candle(5000)); // Phút 5
        
        // Assert kiểm tra sự tồn tại của khoảng trống (Before)
        let vec_before = asset.get_candles_vec();
        assert_eq!(vec_before.len(), 3);
        assert_eq!(vec_before[0].timestamp, 1000);
        assert_eq!(vec_before[1].timestamp, 4000); // Rõ ràng mất 2000 và 3000
        
        // 2. Chạy hàm Gap Filler mô phỏng
        // Gap Filler lấy được dữ liệu từ phút 1 đến phút 5 (có thể bao gồm cả nến trùng lặp)
        let gap_candles = vec![
            make_candle(1000), // Trùng
            make_candle(2000), // Bù
            make_candle(3000), // Bù
            make_candle(4000), // Trùng
            make_candle(5000), // Trùng
        ];
        
        // Để trám nến đúng cách khi có gap ở giữa, push_candle truyền thống sẽ không tự sort.
        // Tuy nhiên, AssetActor nhận nến từ data_tx theo thứ tự. 
        // Khi Gap Filler chạy lúc reconnect, nó sẽ được bơm TRƯỚC KHI nến hiện tại (Phút 4, 5) đến!
        // Vậy nên ta cần test đúng kịch bản thực tế: 
        // Lúc mất mạng (sau 1000), khi có mạng lại, WS Manager CHƯA cho WS push vội, 
        // mà nó gọi Gap Filler để đẩy 2000, 3000 trước.
        
        let mut real_asset = Asset::new("BTCUSDT".to_string());
        real_asset.push_candle(make_candle(1000)); // Phút 1
        // Đứt mạng
        // Có mạng lại -> Chạy Gap Filler bơm nến cũ
        for c in gap_candles {
            real_asset.push_candle(c);
        }
        // WS nhận nến mới của hiện tại
        real_asset.push_candle(make_candle(4000));
        real_asset.push_candle(make_candle(5000));

        // 3. Assert kiểm tra dữ liệu nến đã được lấp đầy và liên tục (After)
        let vec_after = real_asset.get_candles_vec();
        assert_eq!(vec_after.len(), 5);
        assert_eq!(vec_after[0].timestamp, 1000);
        assert_eq!(vec_after[1].timestamp, 2000);
        assert_eq!(vec_after[2].timestamp, 3000);
        assert_eq!(vec_after[3].timestamp, 4000);
        assert_eq!(vec_after[4].timestamp, 5000);
    }

    #[test]
    fn test_asset_dynamic_capacity() {
        // Khởi tạo Asset với dung lượng tùy biến 1000 nến
        let mut asset = Asset::new_with_capacity("ETHUSDT".to_string(), 1000);
        assert_eq!(asset.max_capacity, 1000);

        // Bơm 1005 nến -> Buffer phải tự động pop 5 nến đầu và duy trì đúng 1000 nến
        for i in 1..=1005 {
            asset.push_candle(Candle {
                symbol: "ETHUSDT".to_string(),
                timestamp: i * 60_000,
                open: 100.0,
                high: 105.0,
                low: 95.0,
                close: 102.0,
                volume: 50.0,
                extras: CandleExtras {
                    quote_volume: Some(5100.0),
                    ..Default::default()
                },
            });
        }

        assert_eq!(asset.ohlcv.len(), 1000);
        assert_eq!(asset.ohlcv.front().unwrap().timestamp, 6 * 60_000); // 5 nến đầu (1..5) đã bị pop
        assert_eq!(asset.ohlcv.back().unwrap().timestamp, 1005 * 60_000);
    }

    #[test]
    fn test_candle_extras_sanitize_and_helpers() {
        // 1. Clamp taker_buy_volume không vượt quá volume, loại bỏ NaN/âm
        assert_eq!(sanitize_taker_buy_volume(100.0, Some(65.0)), Some(65.0));
        assert_eq!(sanitize_taker_buy_volume(100.0, Some(100.0001)), Some(100.0));
        assert_eq!(sanitize_taker_buy_volume(0.0, Some(0.0)), Some(0.0));
        assert_eq!(sanitize_taker_buy_volume(100.0, Some(-1.0)), None);
        assert_eq!(sanitize_taker_buy_volume(100.0, Some(f64::NAN)), None);
        assert_eq!(sanitize_taker_buy_volume(f64::NAN, Some(10.0)), None);
        assert_eq!(sanitize_taker_buy_volume(100.0, None), None);

        // 2. Helpers taker_sell_volume, volume_delta, effective_quote_volume
        let c = Candle {
            symbol: "BTCUSDT".to_string(),
            timestamp: 1000,
            open: 100.0,
            high: 110.0,
            low: 95.0,
            close: 105.0,
            volume: 10.0,
            extras: CandleExtras {
                quote_volume: None,
                taker_buy_volume: Some(7.5),
                trade_count: Some(42),
            },
        };
        assert_eq!(c.effective_quote_volume(), 1050.0);
        assert_eq!(c.taker_sell_volume(), Some(2.5));
        assert_eq!(c.volume_delta(), Some(5.0));

        // 3. Deserialization JSON cũ thiếu `extras` vẫn hoạt động nhờ #[serde(default)]
        let legacy_json = r#"{"symbol":"BTCUSDT","timestamp":1000,"open":100.0,"high":105.0,"low":95.0,"close":102.0,"volume":10.0}"#;
        let parsed: Candle = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.extras, CandleExtras::default());
        assert_eq!(parsed.taker_sell_volume(), None);
        assert_eq!(parsed.volume_delta(), None);
    }

    #[test]
    fn test_companion_extension_structs_serde_defaults() {
        // 1. CandleMicrostructureExt từ JSON rỗng -> mặc định None
        let empty_ext: CandleMicrostructureExt = serde_json::from_str("{}").unwrap();
        assert_eq!(empty_ext, CandleMicrostructureExt::default());
        assert_eq!(empty_ext.taker_buy_quote_vol, None);
        assert_eq!(empty_ext.spread_avg, None);

        let full_ext = CandleMicrostructureExt {
            taker_buy_quote_vol: Some(50_000.25),
            spread_avg: Some(0.02),
        };
        let ext_json = serde_json::to_string(&full_ext).unwrap();
        let parsed_ext: CandleMicrostructureExt = serde_json::from_str(&ext_json).unwrap();
        assert_eq!(parsed_ext, full_ext);

        // 2. DnaIntegrityMeta từ JSON rỗng -> mặc định hợp lệ
        let empty_meta: DnaIntegrityMeta = serde_json::from_str("{}").unwrap();
        assert_eq!(empty_meta, DnaIntegrityMeta::default());
        assert_eq!(empty_meta.dna_signature, None);
        assert_eq!(empty_meta.dna_width, None);
        assert!(empty_meta.named_params.is_empty());
        assert_eq!(empty_meta.expires_at_ms, None);

        // 3. OptimizedDnaRecord thiếu `meta` trong JSON -> #[serde(default)] tự điền DnaIntegrityMeta::default()
        let legacy_record_json = r#"{"dna":{"symbol":"BTCUSDT","strategy_id":"HELIOS_V3","dna":[1.0,2.0],"mapping":{},"fitness":10.5,"stats":{},"updated_at":1700000000000}}"#;
        let legacy_record: OptimizedDnaRecord = serde_json::from_str(legacy_record_json).unwrap();
        assert_eq!(legacy_record.dna.symbol, "BTCUSDT");
        assert_eq!(legacy_record.dna.dna, vec![1.0, 2.0]);
        assert_eq!(legacy_record.meta, DnaIntegrityMeta::default());

        let mut named = HashMap::new();
        named.insert("atr_period".to_string(), 14.0);
        let full_record = OptimizedDnaRecord {
            dna: legacy_record.dna.clone(),
            meta: DnaIntegrityMeta {
                dna_signature: Some(0xDEAD_BEEF_CAFE_BABEu64),
                dna_width: Some(2),
                named_params: named,
                expires_at_ms: Some(1_700_000_900_000),
            },
        };
        let record_json = serde_json::to_string(&full_record).unwrap();
        let parsed_record: OptimizedDnaRecord = serde_json::from_str(&record_json).unwrap();
        assert_eq!(parsed_record, full_record);
    }
}


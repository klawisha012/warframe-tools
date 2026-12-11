use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketOrderDto {
    pub platinum: u32,
    pub quantity: u32,
    pub per_trade: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    pub ingame_name: String,
    pub status: String,
    pub reputation: i32,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketItemPriceDto {
    pub id: String,
    pub slug: String,
    pub name_ru: String,
    pub name_en: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sell_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buy_max: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spread: Option<i32>,
    #[serde(default)]
    pub sell_count: u32,
    #[serde(default)]
    pub buy_count: u32,
    #[serde(default)]
    pub updated_at_unix: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_sell: Vec<MarketOrderDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_buy: Vec<MarketOrderDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketScanStateDto {
    pub running: bool,
    pub catalog_loaded: bool,
    pub platform: String,
    pub crossplay: bool,
    pub total_items: usize,
    pub priced_items: usize,
    pub scanned_this_run: usize,
    pub requests_ok: u64,
    pub requests_err: u64,
    pub rate_limited: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_slug: Option<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub catalog_updated_at_unix: u64,
}

impl Default for MarketScanStateDto {
    fn default() -> Self {
        Self {
            running: false,
            catalog_loaded: false,
            platform: "pc".to_owned(),
            crossplay: true,
            total_items: 0,
            priced_items: 0,
            scanned_this_run: 0,
            requests_ok: 0,
            requests_err: 0,
            rate_limited: 0,
            current_slug: None,
            status: "Ожидание".to_owned(),
            last_error: None,
            catalog_updated_at_unix: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketItemsResponse {
    pub state: MarketScanStateDto,
    pub total_matched: usize,
    pub items: Vec<MarketItemPriceDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketItemDetailResponse {
    pub item: MarketItemPriceDto,
    pub fetched_live: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketScanRequest {
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub crossplay: Option<bool>,
    #[serde(default)]
    pub force_rescan: Option<bool>,
}

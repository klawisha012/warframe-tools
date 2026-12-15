use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketOrderDto {
    #[serde(default)]
    pub id: String,
    pub platinum: u32,
    pub quantity: u32,
    pub per_trade: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cyan_stars: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amber_stars: Option<u32>,
    pub ingame_name: String,
    pub status: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub locale: String,
    pub reputation: i32,
    pub updated_at: String,
    #[serde(default)]
    pub is_own: bool,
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
pub struct MarketWsStateDto {
    pub connected: bool,
    pub authenticated: bool,
    pub subscribed_orders: bool,
    pub user_status: String,
    pub online_connections: u64,
    pub authorized_users: u64,
    pub events_received: u64,
    pub last_event_at_unix: u64,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

impl Default for MarketWsStateDto {
    fn default() -> Self {
        Self {
            connected: false,
            authenticated: false,
            subscribed_orders: false,
            user_status: "invisible".to_owned(),
            online_connections: 0,
            authorized_users: 0,
            events_received: 0,
            last_event_at_unix: 0,
            status: "Отключено".to_owned(),
            last_error: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketLiveEventDto {
    pub id: String,
    pub item_id: String,
    pub slug: String,
    pub name_ru: String,
    pub name_en: String,
    pub order_type: String,
    pub platinum: u32,
    pub quantity: u32,
    pub per_trade: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    pub ingame_name: String,
    pub user_status: String,
    pub platform: String,
    pub locale: String,
    pub received_at_unix: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketLiveFeedResponse {
    pub ws: MarketWsStateDto,
    pub events: Vec<MarketLiveEventDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketWsStatusRequest {
    pub status: String,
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
    #[serde(default)]
    pub ws: MarketWsStateDto,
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
            ws: MarketWsStateDto::default(),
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

// ── AlecaFrame-based WFM Account, My Orders & Bulk Repricing ────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketAccountDto {
    pub logged_in: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ingame_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    pub platform: String,
}

impl Default for MarketAccountDto {
    fn default() -> Self {
        Self {
            logged_in: false,
            ingame_name: None,
            slug: None,
            platform: "pc".to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketLoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketMyOrderDto {
    pub id: String,
    pub item_id: String,
    pub slug: String,
    pub name_ru: String,
    pub name_en: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub order_type: String,
    pub platinum: u32,
    pub quantity: u32,
    pub per_trade: u32,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cyan_stars: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amber_stars: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lowest_sell: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest_buy: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_owned: Option<u32>,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketBulkRepriceStateDto {
    pub running: bool,
    pub total: usize,
    pub processed: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub skipped: usize,
    pub failed: usize,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

impl Default for MarketBulkRepriceStateDto {
    fn default() -> Self {
        Self {
            running: false,
            total: 0,
            processed: 0,
            updated: 0,
            unchanged: 0,
            skipped: 0,
            failed: 0,
            status: "Ожидание".to_owned(),
            last_error: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketMyOrdersResponse {
    pub account: MarketAccountDto,
    pub total_sell_plat: u64,
    pub total_buy_plat: u64,
    pub visible_count: usize,
    pub orders: Vec<MarketMyOrderDto>,
    pub bulk_reprice: MarketBulkRepriceStateDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketCreateOrderRequest {
    pub slug: String,
    pub order_type: String,
    pub platinum: u32,
    pub quantity: u32,
    #[serde(default)]
    pub per_trade: Option<u32>,
    #[serde(default = "default_order_visible")]
    pub visible: bool,
    #[serde(default)]
    pub rank: Option<u32>,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub cyan_stars: Option<u32>,
    #[serde(default)]
    pub amber_stars: Option<u32>,
}

fn default_order_visible() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketUpdateOrderRequest {
    pub id: String,
    pub platinum: u32,
    pub quantity: u32,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketCloseOrderRequest {
    pub id: String,
    #[serde(default = "default_close_qty")]
    pub quantity: u32,
}

fn default_close_qty() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketDeleteOrderRequest {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketBulkVisibilityRequest {
    pub visible: bool,
}

// ── AlecaFrame-based EE.log Auto Trade History & Pro Analytics ──────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeRecordItemDto {
    pub name: String,
    pub quantity: u32,
    pub category: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeRecordDto {
    pub id: u64,
    pub timestamp_unix: u64,
    pub partner: String,
    pub classification: String,
    pub plat_received: u32,
    pub plat_spent: u32,
    #[serde(default)]
    pub offered: Vec<TradeRecordItemDto>,
    #[serde(default)]
    pub received: Vec<TradeRecordItemDto>,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeCategoryStatDto {
    pub category: String,
    pub received: u64,
    pub spent: u64,
    pub net: i64,
    pub trades: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeRankedItemDto {
    pub name: String,
    pub quantity: u64,
    pub total_plat: u64,
    pub trades: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradePartnerStatDto {
    pub partner: String,
    pub sale_plat: u64,
    pub sale_count: u32,
    pub purchase_plat: u64,
    pub purchase_count: u32,
    pub total_plat: u64,
    pub total_count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketAnalyticsResponse {
    pub total_trades: usize,
    pub plat_received: u64,
    pub plat_spent: u64,
    pub net_plat: i64,
    pub categories: Vec<TradeCategoryStatDto>,
    pub top_sales: Vec<TradeRankedItemDto>,
    pub top_purchases: Vec<TradeRankedItemDto>,
    pub top_partners: Vec<TradePartnerStatDto>,
    pub recent_trades: Vec<TradeRecordDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualTradeRequest {
    pub partner: String,
    pub classification: String,
    pub item_name: String,
    #[serde(default = "default_close_qty")]
    pub quantity: u32,
    pub platinum: u32,
    #[serde(default)]
    pub category: String,
}

// ── AlecaFrame-based Inventory (lastData.dat + cachedData/json) ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryItemDto {
    pub unique_name: String,
    pub slug: String,
    pub name_en: String,
    pub name_ru: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image_url: String,
    /// One of: "parts", "relics", "mods", "arcanes", "misc", "sets".
    pub category: String,
    pub quantity: u32,
    pub ducats: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sell_price: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buy_price: Option<u32>,
    pub vaulted: bool,
    pub is_prime: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rank: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    pub listed_for_sale: u32,
    #[serde(default)]
    pub set_owned_parts: u32,
    #[serde(default)]
    pub set_total_parts: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventorySummaryDto {
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    pub updated_at_unix: u64,
    pub player_level: u32,
    pub credits: u64,
    pub platinum: u32,
    pub endo: u64,
    pub trades_remaining: u32,
    pub total_items: usize,
    pub total_sell_plat: u64,
    pub total_ducats: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventoryResponse {
    pub summary: InventorySummaryDto,
    pub total_matched: usize,
    pub filtered_sell_plat: u64,
    pub filtered_ducats: u64,
    pub items: Vec<InventoryItemDto>,
}

// ── AlecaFrame Relic Planner ────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelicRewardDto {
    pub name_en: String,
    pub name_ru: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image_url: String,
    pub slug: String,
    pub rarity: String,
    pub chance: f32,
    pub ducats: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sell_price: Option<u32>,
    pub owned_qty: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelicPlannerItemDto {
    pub unique_name: String,
    pub slug: String,
    pub name: String,
    /// "lith" | "meso" | "neo" | "axi" | "requiem"
    pub tier: String,
    pub refinement: String,
    pub quantity: u32,
    pub vaulted: bool,
    pub ev_plat_solo: f32,
    pub ev_plat_squad4: f32,
    pub ev_ducats_solo: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relic_price: Option<u32>,
    pub rewards: Vec<RelicRewardDto>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RelicPlannerResponse {
    pub available: bool,
    pub total_matched: usize,
    pub total_owned_relics: u32,
    pub items: Vec<RelicPlannerItemDto>,
}

// ── AlecaFrame Foundry ──────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundryComponentDto {
    pub unique_name: String,
    pub name_en: String,
    pub name_ru: String,
    pub slug: String,
    pub needed: u32,
    pub owned: u32,
    pub tradable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sell_price: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundryItemDto {
    pub unique_name: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image_url: String,
    pub slug: String,
    /// "warframes" | "primary" | "secondary" | "melee" | "archwing" | "companions"
    pub category: String,
    pub is_prime: bool,
    pub vaulted: bool,
    pub mastery_req: u32,
    pub owned: bool,
    pub mastered: bool,
    pub crafting: bool,
    pub ready_to_build: bool,
    pub owned_parts: u32,
    pub total_parts: u32,
    pub components: Vec<FoundryComponentDto>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundryResponse {
    pub available: bool,
    pub total_matched: usize,
    pub ready_count: usize,
    pub crafting_count: usize,
    pub owned_count: usize,
    pub mastered_count: usize,
    pub items: Vec<FoundryItemDto>,
}

// ── AlecaFrame Riven Explorer ───────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RivenStatDto {
    pub tag: String,
    pub label: String,
    pub value: f32,
    pub is_curse: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RivenItemDto {
    pub id: String,
    pub riven_type: String,
    pub weapon_name: String,
    pub veiled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub challenge: Option<String>,
    pub polarity: String,
    pub rank: u32,
    pub rerolls: u32,
    pub mastery_req: u32,
    pub stats: Vec<RivenStatDto>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RivenExplorerResponse {
    pub available: bool,
    pub total_rivens: usize,
    pub veiled_count: usize,
    pub unveiled_count: usize,
    pub items: Vec<RivenItemDto>,
}

// ── AlecaFrame Mastery Helper ───────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MasteryCategoryStatDto {
    pub category: String,
    pub mastered: usize,
    pub total: usize,
    pub earned_xp: u64,
    pub max_xp: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MasteryItemDto {
    pub unique_name: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image_url: String,
    pub slug: String,
    pub category: String,
    pub is_prime: bool,
    pub vaulted: bool,
    pub mastery_req: u32,
    pub owned: bool,
    pub ready_to_build: bool,
    pub current_xp: u64,
    pub potential_mastery_xp: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MasteryHelperResponse {
    pub available: bool,
    pub player_level: u32,
    pub total_mastery_xp: u64,
    pub current_rank_xp: u64,
    pub next_rank_xp: u64,
    pub mastered_items: usize,
    pub total_masterable: usize,
    pub categories: Vec<MasteryCategoryStatDto>,
    pub unmastered: Vec<MasteryItemDto>,
}

// ── AlecaFrame World Timers & Account Stats ─────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldCycleDto {
    pub id: String,
    pub name: String,
    pub state: String,
    pub time_left: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoidFissureDto {
    pub id: String,
    pub node: String,
    pub mission_type: String,
    pub enemy: String,
    pub tier: String,
    pub eta: String,
    pub is_hard: bool,
    pub is_storm: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaroStateDto {
    pub active: bool,
    pub location: String,
    pub time_left: String,
    pub inventory_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortieMissionDto {
    pub mission_type: String,
    pub modifier: String,
    pub node: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortieDto {
    pub boss: String,
    pub faction: String,
    pub eta: String,
    pub missions: Vec<SortieMissionDto>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldTimersResponse {
    pub fetched_at_unix: u64,
    pub cycles: Vec<WorldCycleDto>,
    pub baro: BaroStateDto,
    pub sortie: SortieDto,
    pub archon_hunt: SortieDto,
    pub fissures: Vec<VoidFissureDto>,
    pub summary: InventorySummaryDto,
    pub owned_warframes: usize,
    pub owned_weapons: usize,
    pub owned_companions: usize,
    pub owned_rivens: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

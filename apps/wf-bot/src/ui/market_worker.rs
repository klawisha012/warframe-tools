//! AlecaFrame-inspired Warframe Market REST API v2 trading engine:
//! - Full bilingual (RU + EN) catalog (`GET /v2/items`) + instant recent seed (`GET /v2/orders/recent`)
//! - Rate-limited (`~3 req/s`) full-catalog background price scanner (`GET /v2/orders/item/{slug}/top`)
//! - Live Buy/Sell Quotes (`GET /v2/orders/item/{slug}`) with presence sorting, unit price (`platinum / perTrade`),
//!   rank/subtype/stars filtering, whisper copy, and inline order composer
//! - Warframe Market account auth (`POST /v1/auth/signin` + `GET /v2/me`), My Orders CRUD (`GET /v2/orders/my`,
//!   `POST /v2/order`, `PATCH /v2/order/{id}`, `POST /v2/order/{id}/close`, `DELETE /v2/order/{id}`),
//!   and cancelable Bulk Price Repricing (`WFMarketBulkPrices` model)
//! - Automatic `EE.log` trade detection (`StatsHandler` model) + Trading Analytics (`ProAnalytics` model)

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::ErrorKind;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;
use wf_proto::{
    ManualTradeRequest, MarketAccountDto, MarketAnalyticsResponse, MarketBulkRepriceStateDto,
    MarketCreateOrderRequest, MarketItemDetailResponse, MarketItemPriceDto, MarketItemsResponse,
    MarketLiveEventDto, MarketLiveFeedResponse, MarketLoginRequest, MarketMyOrderDto,
    MarketMyOrdersResponse, MarketOrderDto, MarketScanRequest, MarketScanStateDto,
    MarketUpdateOrderRequest, MarketWsStateDto, TradeCategoryStatDto, TradePartnerStatDto,
    TradeRankedItemDto, TradeRecordDto, TradeRecordItemDto,
};

const WFM_API_V2: &str = "https://api.warframe.market/v2";
const WFM_API_V1: &str = "https://api.warframe.market/v1";
const WFM_WS_URL: &str = "wss://ws.warframe.market/socket";
const MAX_LIVE_FEED_EVENTS: usize = 35;
const WS_CACHE_FLUSH_EVERY_N: u64 = 50;
/// Warframe Market recommends <= 3 req/s; 340 ms spacing (~2.94 req/s) avoids Cloudflare throttling.
const MIN_REQUEST_INTERVAL: Duration = Duration::from_millis(340);
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const CACHE_FLUSH_EVERY_N: usize = 25;
const MAX_RETRY_429: u32 = 3;
const CATALOG_TTL_SECS: u64 = 6 * 3600;
const MAX_QUOTE_ORDERS_PER_SIDE: usize = 40;

const VALID_PLATFORMS: &[&str] = &["pc", "ps4", "xbox", "switch", "mobile"];

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn normalize_platform(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if VALID_PLATFORMS.contains(&lower.as_str()) {
        lower
    } else {
        "pc".to_owned()
    }
}

fn data_dir() -> PathBuf {
    crate::replay::local_data_root().join("warframe-tools")
}

fn cache_file_path() -> PathBuf {
    if let Some(p) = std::env::var_os("WF_MARKET_CACHE_PATH") {
        return PathBuf::from(p);
    }
    data_dir().join("market_cache.json")
}

fn session_file_path() -> PathBuf {
    data_dir().join("wfm_session.json")
}

fn trades_file_path() -> PathBuf {
    data_dir().join("trade_history.json")
}

// ── Raw Warframe Market wire types ──────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct WfmEnvelope<T> {
    data: T,
}

#[derive(Deserialize)]
struct WfmI18nEntry {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfmItemRaw {
    id: String,
    slug: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    max_rank: Option<u32>,
    #[serde(default)]
    i18n: HashMap<String, WfmI18nEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfmUserRaw {
    #[serde(default)]
    ingame_name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    locale: String,
    #[serde(default)]
    reputation: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfmOrderRaw {
    #[serde(default)]
    id: String,
    #[serde(rename = "type")]
    order_type: String,
    #[serde(default)]
    platinum: u32,
    #[serde(default)]
    quantity: u32,
    #[serde(default = "default_per_trade")]
    per_trade: u32,
    #[serde(default)]
    rank: Option<u32>,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    cyan_stars: Option<u32>,
    #[serde(default)]
    amber_stars: Option<u32>,
    #[serde(default = "default_true")]
    visible: bool,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    item_id: String,
    #[serde(default)]
    user: Option<WfmUserRaw>,
}

fn default_per_trade() -> u32 {
    1
}
fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct WfmTopOrdersRaw {
    #[serde(default)]
    sell: Vec<WfmOrderRaw>,
    #[serde(default)]
    buy: Vec<WfmOrderRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfmMeRaw {
    #[serde(default)]
    ingame_name: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    platform: String,
}

// ── On-disk persistence formats ─────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
struct MarketDiskCache {
    platform: String,
    crossplay: bool,
    catalog_updated_at_unix: u64,
    items: Vec<MarketItemPriceDto>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WfmSessionDisk {
    token: String,
    ingame_name: String,
    slug: String,
    platform: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct TradeHistoryDisk {
    next_id: u64,
    trades: Vec<TradeRecordDto>,
}

// ── Pure parsing, sorting & AlecaFrame trading helpers ──────────────────────────────────────

fn presence_rank(status: &str) -> u8 {
    match status {
        "ingame" => 0,
        "online" => 1,
        _ => 2,
    }
}

fn unit_price_x100(o: &MarketOrderDto) -> u64 {
    let pt = o.per_trade.max(1) as u64;
    (o.platinum as u64 * 100) / pt
}

fn parse_catalog_json(raw: &str) -> Result<Vec<MarketItemPriceDto>, String> {
    let env: WfmEnvelope<Vec<WfmItemRaw>> =
        serde_json::from_str(raw).map_err(|e| format!("parse /v2/items: {e}"))?;
    let mut out = Vec::with_capacity(env.data.len());
    for item in env.data {
        let name_en = item
            .i18n
            .get("en")
            .map(|e| e.name.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| item.slug.replace('_', " "));
        let name_ru = item
            .i18n
            .get("ru")
            .map(|e| e.name.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| name_en.clone());
        out.push(MarketItemPriceDto {
            id: item.id,
            slug: item.slug,
            name_ru,
            name_en,
            tags: item.tags,
            max_rank: item.max_rank,
            sell_min: None,
            buy_max: None,
            spread: None,
            sell_count: 0,
            buy_count: 0,
            updated_at_unix: 0,
            top_sell: Vec::new(),
            top_buy: Vec::new(),
        });
    }
    Ok(out)
}

fn to_order_dto(raw: WfmOrderRaw, own_ingame_name: Option<&str>) -> MarketOrderDto {
    let (ingame_name, status, platform, locale, reputation) = match raw.user {
        Some(u) => (u.ingame_name, u.status, u.platform, u.locale, u.reputation),
        None => (String::new(), "offline".to_owned(), String::new(), String::new(), 0),
    };
    let is_own = own_ingame_name
        .is_some_and(|me| !me.is_empty() && ingame_name.eq_ignore_ascii_case(me));
    MarketOrderDto {
        id: raw.id,
        platinum: raw.platinum,
        quantity: raw.quantity,
        per_trade: raw.per_trade.max(1),
        rank: raw.rank,
        subtype: raw.subtype,
        cyan_stars: raw.cyan_stars,
        amber_stars: raw.amber_stars,
        ingame_name,
        status,
        platform,
        locale,
        reputation,
        updated_at: raw.updated_at,
        is_own,
    }
}

fn sort_sell_orders(orders: &mut [MarketOrderDto]) {
    orders.sort_by(|a, b| {
        presence_rank(&a.status)
            .cmp(&presence_rank(&b.status))
            .then_with(|| unit_price_x100(a).cmp(&unit_price_x100(b)))
            .then_with(|| a.platinum.cmp(&b.platinum))
    });
}

fn sort_buy_orders(orders: &mut [MarketOrderDto]) {
    orders.sort_by(|a, b| {
        presence_rank(&a.status)
            .cmp(&presence_rank(&b.status))
            .then_with(|| unit_price_x100(b).cmp(&unit_price_x100(a)))
            .then_with(|| b.platinum.cmp(&a.platinum))
    });
}

fn finalize_item_orders(
    item: &mut MarketItemPriceDto,
    mut sell: Vec<MarketOrderDto>,
    mut buy: Vec<MarketOrderDto>,
    ts_unix: u64,
    cap: usize,
) {
    sort_sell_orders(&mut sell);
    sort_buy_orders(&mut buy);
    let sell_count = sell.len() as u32;
    let buy_count = buy.len() as u32;

    // Best price prefers ingame orders, falling back to any online order.
    let sell_min = sell
        .iter()
        .filter(|o| o.status == "ingame")
        .map(|o| o.platinum)
        .min()
        .or_else(|| sell.first().map(|o| o.platinum));
    let buy_max = buy
        .iter()
        .filter(|o| o.status == "ingame")
        .map(|o| o.platinum)
        .max()
        .or_else(|| buy.first().map(|o| o.platinum));

    sell.truncate(cap);
    buy.truncate(cap);

    item.sell_min = sell_min;
    item.buy_max = buy_max;
    item.spread = match (sell_min, buy_max) {
        (Some(s), Some(b)) => Some(s as i32 - b as i32),
        _ => None,
    };
    item.sell_count = sell_count;
    item.buy_count = buy_count;
    item.top_sell = sell;
    item.top_buy = buy;
    item.updated_at_unix = ts_unix;
}

fn apply_top_orders_json(
    item: &mut MarketItemPriceDto,
    raw: &str,
    ts_unix: u64,
    own_name: Option<&str>,
) -> Result<(), String> {
    let env: WfmEnvelope<WfmTopOrdersRaw> =
        serde_json::from_str(raw).map_err(|e| format!("parse top orders: {e}"))?;
    let sell = env
        .data
        .sell
        .into_iter()
        .filter(|o| o.visible && o.platinum > 0)
        .map(|o| to_order_dto(o, own_name))
        .collect();
    let buy = env
        .data
        .buy
        .into_iter()
        .filter(|o| o.visible && o.platinum > 0)
        .map(|o| to_order_dto(o, own_name))
        .collect();
    finalize_item_orders(item, sell, buy, ts_unix, 5);
    Ok(())
}

/// Parses full `GET /v2/orders/item/{slug}` order book (AlecaFrame `marketQuotes` style):
/// keeps online + ingame orders across all ranks/subtypes so the UI can filter by variant & In-Game-Only.
fn apply_full_item_orders_json(
    item: &mut MarketItemPriceDto,
    raw: &str,
    ts_unix: u64,
    own_name: Option<&str>,
) -> Result<(), String> {
    let env: WfmEnvelope<Vec<WfmOrderRaw>> =
        serde_json::from_str(raw).map_err(|e| format!("parse item orders: {e}"))?;
    let mut sell = Vec::new();
    let mut buy = Vec::new();
    for o in env.data {
        if !o.visible || o.platinum == 0 {
            continue;
        }
        let is_sell = o.order_type == "sell";
        let is_buy = o.order_type == "buy";
        if !is_sell && !is_buy {
            continue;
        }
        let dto = to_order_dto(o, own_name);
        if dto.status != "ingame" && dto.status != "online" && !dto.is_own {
            continue;
        }
        if is_sell {
            sell.push(dto);
        } else {
            buy.push(dto);
        }
    }
    finalize_item_orders(item, sell, buy, ts_unix, MAX_QUOTE_ORDERS_PER_SIDE);
    Ok(())
}

/// Finds the best competing `ingame` price matching an existing user order (AlecaFrame `WFMarketBulkPrices.GetMatchingPrice`).
fn compute_matching_reprice(
    my_order: &MarketMyOrderDto,
    market_orders: &[MarketOrderDto],
) -> Option<u32> {
    let candidates = market_orders.iter().filter(|o| {
        !o.is_own
            && o.id != my_order.id
            && o.status == "ingame"
            && o.platinum > 0
            && o.rank == my_order.rank
            && o.subtype == my_order.subtype
            && o.per_trade == my_order.per_trade.max(1)
            && o.cyan_stars == my_order.cyan_stars
            && o.amber_stars == my_order.amber_stars
    });
    if my_order.order_type == "sell" {
        candidates.map(|o| o.platinum).min()
    } else {
        candidates.map(|o| o.platinum).max()
    }
}

/// Seeds live prices from `GET /v2/orders/recent` across all matching catalog items in one shot.
fn apply_recent_orders_json(
    items: &mut [MarketItemPriceDto],
    raw: &str,
    ts_unix: u64,
    own_name: Option<&str>,
) -> Result<usize, String> {
    let env: WfmEnvelope<Vec<WfmOrderRaw>> =
        serde_json::from_str(raw).map_err(|e| format!("parse /v2/orders/recent: {e}"))?;

    let mut by_item: HashMap<String, (Vec<MarketOrderDto>, Vec<MarketOrderDto>)> = HashMap::new();
    for o in env.data {
        if !o.visible || o.platinum == 0 || o.item_id.is_empty() {
            continue;
        }
        let is_sell = o.order_type == "sell";
        let is_buy = o.order_type == "buy";
        if !is_sell && !is_buy {
            continue;
        }
        let item_id = o.item_id.clone();
        let dto = to_order_dto(o, own_name);
        if dto.status != "ingame" && dto.status != "online" {
            continue;
        }
        let entry = by_item.entry(item_id).or_default();
        if is_sell {
            entry.0.push(dto);
        } else {
            entry.1.push(dto);
        }
    }

    let mut updated = 0usize;
    for item in items.iter_mut() {
        let Some((mut sells, mut buys)) = by_item.remove(&item.id) else {
            continue;
        };
        sort_sell_orders(&mut sells);
        sort_buy_orders(&mut buys);

        let fresh_full = item.updated_at_unix > 0
            && ts_unix.saturating_sub(item.updated_at_unix) < 600
            && (!item.top_sell.is_empty() && !item.top_buy.is_empty());
        if fresh_full {
            continue;
        }

        if let Some(best_sell) = sells.first().map(|o| o.platinum) {
            item.sell_min = Some(match item.sell_min {
                Some(prev) if ts_unix.saturating_sub(item.updated_at_unix) < 600 => {
                    prev.min(best_sell)
                }
                _ => best_sell,
            });
            item.sell_count = item.sell_count.max(sells.len() as u32);
            if item.top_sell.is_empty() {
                sells.truncate(5);
                item.top_sell = sells;
            }
        }
        if let Some(best_buy) = buys.first().map(|o| o.platinum) {
            item.buy_max = Some(match item.buy_max {
                Some(prev) if ts_unix.saturating_sub(item.updated_at_unix) < 600 => {
                    prev.max(best_buy)
                }
                _ => best_buy,
            });
            item.buy_count = item.buy_count.max(buys.len() as u32);
            if item.top_buy.is_empty() {
                buys.truncate(5);
                item.top_buy = buys;
            }
        }
        item.spread = match (item.sell_min, item.buy_max) {
            (Some(s), Some(b)) => Some(s as i32 - b as i32),
            _ => None,
        };
        item.updated_at_unix = ts_unix;
        updated += 1;
    }
    Ok(updated)
}

// ── AlecaFrame EE.log Trade Detection & ProAnalytics ────────────────────────────────────────

fn infer_trade_category(name: &str) -> String {
    let low = name.to_lowercase();
    if low.contains("riven") || low.contains("разлома") {
        "riven".to_owned()
    } else if low.contains(" set") || low.contains("комплект") || low.contains("набор") {
        "set".to_owned()
    } else if low.contains("relic") || low.contains("реликви")
        || low.starts_with("lith ")
        || low.starts_with("meso ")
        || low.starts_with("neo ")
        || low.starts_with("axi ")
        || low.starts_with("лит ")
        || low.starts_with("мезо ")
        || low.starts_with("нео ")
        || low.starts_with("акси ")
    {
        "relic".to_owned()
    } else if low.contains("arcane ") || low.contains("мистификатор") || low.contains("мистический") {
        "arcane".to_owned()
    } else if low.contains("prime") || low.contains("прайм") {
        "prime".to_owned()
    } else if low.contains("mod") || low.contains("мод") {
        "mod".to_owned()
    } else {
        "other".to_owned()
    }
}

fn is_platinum_label(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    low == "platinum" || low == "платина" || low.contains("platinum") || low.contains("платин")
}

/// Parses item lines inside Warframe's `Dialog::CreateOkCancel` trade confirmation text.
fn parse_trade_side_items(block: &str) -> (u32, Vec<TradeRecordItemDto>) {
    let mut plat = 0u32;
    let mut items = Vec::new();
    for raw in block.split(['\n', '\r', ',']) {
        let cleaned = raw
            .trim()
            .trim_matches(|c: char| c == '.' || c == ';' || c == '"' || c == '\u{feff}');
        if cleaned.is_empty() {
            continue;
        }
        // Format in Warframe EE.log is commonly `Item Name x 2` or `Platinum x 45` or `45 Platinum`.
        let (name_part, qty) = if let Some((left, right)) = cleaned.rsplit_once(" x ") {
            let q = right
                .trim()
                .replace([',', ' '], "")
                .parse::<u32>()
                .unwrap_or(1);
            (left.trim(), q)
        } else if let Some((left, right)) = cleaned.rsplit_once(" x") {
            if let Ok(q) = right.trim().replace(',', "").parse::<u32>() {
                (left.trim(), q)
            } else {
                (cleaned, 1)
            }
        } else {
            (cleaned, 1)
        };
        if is_platinum_label(name_part) {
            plat = plat.saturating_add(qty);
        } else if !name_part.is_empty() {
            items.push(TradeRecordItemDto {
                name: name_part.to_owned(),
                quantity: qty.max(1),
                category: infer_trade_category(name_part),
            });
        }
    }
    (plat, items)
}

#[derive(Clone, Debug)]
struct PendingEeTrade {
    partner: String,
    plat_offered: u32,
    plat_received: u32,
    offered: Vec<TradeRecordItemDto>,
    received: Vec<TradeRecordItemDto>,
    seen_at: Instant,
}

/// Parses Warframe's `Dialog::CreateOkCancel(description=...)` trade prompt (EN + RU).
fn parse_eelog_trade_prompt(line: &str) -> Option<PendingEeTrade> {
    let desc_idx = line.find("description=")?;
    let rest = &line[desc_idx + "description=".len()..];
    let body = rest
        .split(", title=")
        .next()
        .unwrap_or(rest)
        .replace("\\n", "\n");

    // English pattern (exact AlecaFrame TradeLogMessages):
    // "Are you sure you want to accept this trade? You are offering ... and will receive from <partner> the following: ..."
    let parsed = if let Some(off_idx) = body.find("You are offering") {
        let after_off = &body[off_idx + "You are offering".len()..];
        let recv_marker = "and will receive from ";
        let recv_idx = after_off.find(recv_marker)?;
        let offered_block = after_off[..recv_idx].trim();
        let after_recv = &after_off[recv_idx + recv_marker.len()..];
        let (partner, received_block) = after_recv.split_once(" the following:")?;
        Some((partner.trim(), offered_block, received_block.trim()))
    } else if let Some(off_idx) = body.find("Вы предлагаете") {
        // Russian Warframe client pattern:
        // "Вы уверены, что хотите принять этот обмен? Вы предлагаете ... и получите от <partner> следующее: ..."
        let after_off = &body[off_idx + "Вы предлагаете".len()..];
        let recv_marker = "и получите от ";
        let recv_idx = after_off.find(recv_marker)?;
        let offered_block = after_off[..recv_idx].trim();
        let after_recv = &after_off[recv_idx + recv_marker.len()..];
        let (partner, received_block) = after_recv
            .split_once(" следующее:")
            .or_else(|| after_recv.split_once(':'))?;
        Some((partner.trim(), offered_block, received_block.trim()))
    } else {
        None
    };

    let (partner_raw, offered_block, received_block) = parsed?;
    // Strip Warframe platform glyph suffixes (AlecaFrame strips PUA glyphs \u{e070}..).
    let partner: String = partner_raw
        .chars()
        .filter(|&c| !(('\u{e000}'..='\u{f8ff}').contains(&c)))
        .collect::<String>()
        .trim()
        .to_owned();
    let (plat_offered, offered) = parse_trade_side_items(offered_block);
    let (plat_received, received) = parse_trade_side_items(received_block);
    if plat_offered == 0 && plat_received == 0 && offered.is_empty() && received.is_empty() {
        return None;
    }
    Some(PendingEeTrade {
        partner: if partner.is_empty() {
            "Unknown".to_owned()
        } else {
            partner
        },
        plat_offered,
        plat_received,
        offered,
        received,
        seen_at: Instant::now(),
    })
}

fn is_trade_success_line(line: &str) -> bool {
    line.contains("The trade was successful!")
        || line.contains("Обмен прошёл успешно!")
        || line.contains("Обмен прошел успешно!")
}

fn classify_trade(plat_received: u32, plat_spent: u32) -> &'static str {
    if plat_received > 0 && plat_spent == 0 {
        "sale"
    } else if plat_spent > 0 && plat_received == 0 {
        "purchase"
    } else {
        "swap"
    }
}

fn compute_analytics(trades: &[TradeRecordDto]) -> MarketAnalyticsResponse {
    let mut plat_received = 0u64;
    let mut plat_spent = 0u64;
    let mut cats: BTreeMap<String, (u64, u64, u32)> = BTreeMap::new();
    let mut sales: HashMap<String, (u64, u64, u32)> = HashMap::new();
    let mut purchases: HashMap<String, (u64, u64, u32)> = HashMap::new();
    let mut partners: HashMap<String, TradePartnerStatDto> = HashMap::new();

    for t in trades {
        let rx = t.plat_received as u64;
        let tx = t.plat_spent as u64;
        plat_received += rx;
        plat_spent += tx;

        // Category attribution (primary item traded on the relevant side).
        let primary_cat = if rx >= tx {
            t.offered
                .first()
                .map(|i| i.category.as_str())
                .unwrap_or("other")
        } else {
            t.received
                .first()
                .map(|i| i.category.as_str())
                .unwrap_or("other")
        };
        let c = cats.entry(primary_cat.to_owned()).or_default();
        c.0 += rx;
        c.1 += tx;
        c.2 += 1;

        if rx > 0 {
            let count_items = t.offered.len().max(1) as u64;
            let share = rx / count_items;
            for item in &t.offered {
                let e = sales.entry(item.name.clone()).or_default();
                e.0 += item.quantity as u64;
                e.1 += share;
                e.2 += 1;
            }
        }
        if tx > 0 {
            let count_items = t.received.len().max(1) as u64;
            let share = tx / count_items;
            for item in &t.received {
                let e = purchases.entry(item.name.clone()).or_default();
                e.0 += item.quantity as u64;
                e.1 += share;
                e.2 += 1;
            }
        }

        let p = partners
            .entry(t.partner.clone())
            .or_insert_with(|| TradePartnerStatDto {
                partner: t.partner.clone(),
                sale_plat: 0,
                sale_count: 0,
                purchase_plat: 0,
                purchase_count: 0,
                total_plat: 0,
                total_count: 0,
            });
        if rx > 0 {
            p.sale_plat += rx;
            p.sale_count += 1;
        }
        if tx > 0 {
            p.purchase_plat += tx;
            p.purchase_count += 1;
        }
        p.total_plat += rx + tx;
        p.total_count += 1;
    }

    let mut categories: Vec<TradeCategoryStatDto> = cats
        .into_iter()
        .map(|(category, (received, spent, trade_cnt))| TradeCategoryStatDto {
            category,
            received,
            spent,
            net: received as i64 - spent as i64,
            trades: trade_cnt,
        })
        .collect();
    categories.sort_by(|a, b| b.net.cmp(&a.net).then_with(|| b.received.cmp(&a.received)));

    let mut top_sales: Vec<TradeRankedItemDto> = sales
        .into_iter()
        .map(|(name, (quantity, total_plat, trades))| TradeRankedItemDto {
            name,
            quantity,
            total_plat,
            trades,
        })
        .collect();
    top_sales.sort_by(|a, b| b.total_plat.cmp(&a.total_plat));
    top_sales.truncate(35);

    let mut top_purchases: Vec<TradeRankedItemDto> = purchases
        .into_iter()
        .map(|(name, (quantity, total_plat, trades))| TradeRankedItemDto {
            name,
            quantity,
            total_plat,
            trades,
        })
        .collect();
    top_purchases.sort_by(|a, b| b.total_plat.cmp(&a.total_plat));
    top_purchases.truncate(35);

    let mut top_partners: Vec<TradePartnerStatDto> = partners.into_values().collect();
    top_partners.sort_by(|a, b| b.total_plat.cmp(&a.total_plat));
    top_partners.truncate(50);

    let mut recent_trades = trades.to_vec();
    recent_trades.sort_by(|a, b| b.timestamp_unix.cmp(&a.timestamp_unix).then_with(|| b.id.cmp(&a.id)));
    recent_trades.truncate(50);

    MarketAnalyticsResponse {
        total_trades: trades.len(),
        plat_received,
        plat_spent,
        net_plat: plat_received as i64 - plat_spent as i64,
        categories,
        top_sales,
        top_purchases,
        top_partners,
        recent_trades,
    }
}

#[derive(Clone, Debug, Default)]
pub struct MarketQuery {
    pub q: String,
    pub tag: String,
    pub sort: String,
    pub priced_only: bool,
    pub limit: usize,
    pub offset: usize,
}

fn filter_and_sort_items(
    items: &[MarketItemPriceDto],
    query: &MarketQuery,
) -> (usize, Vec<MarketItemPriceDto>) {
    let q_lower = query.q.trim().to_lowercase();
    let tag_lower = query.tag.trim().to_ascii_lowercase();
    let filter_tag = !tag_lower.is_empty() && tag_lower != "all";

    let mut matched: Vec<&MarketItemPriceDto> = items
        .iter()
        .filter(|it| {
            if query.priced_only && it.sell_min.is_none() && it.buy_max.is_none() {
                return false;
            }
            if filter_tag && !it.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag_lower)) {
                return false;
            }
            if !q_lower.is_empty() {
                let hit = it.name_ru.to_lowercase().contains(&q_lower)
                    || it.name_en.to_lowercase().contains(&q_lower)
                    || it.slug.to_ascii_lowercase().contains(&q_lower)
                    || it.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q_lower));
                if !hit {
                    return false;
                }
            }
            true
        })
        .collect();

    match query.sort.as_str() {
        "sell_asc" => matched.sort_by(|a, b| {
            a.sell_min
                .unwrap_or(u32::MAX)
                .cmp(&b.sell_min.unwrap_or(u32::MAX))
                .then_with(|| a.name_ru.cmp(&b.name_ru))
        }),
        "buy_desc" => matched.sort_by(|a, b| {
            b.buy_max
                .unwrap_or(0)
                .cmp(&a.buy_max.unwrap_or(0))
                .then_with(|| a.name_ru.cmp(&b.name_ru))
        }),
        "spread_desc" => matched.sort_by(|a, b| {
            b.spread
                .unwrap_or(i32::MIN)
                .cmp(&a.spread.unwrap_or(i32::MIN))
                .then_with(|| a.name_ru.cmp(&b.name_ru))
        }),
        "updated_desc" => matched.sort_by(|a, b| {
            b.updated_at_unix
                .cmp(&a.updated_at_unix)
                .then_with(|| b.sell_min.unwrap_or(0).cmp(&a.sell_min.unwrap_or(0)))
        }),
        "name_asc" => matched.sort_by(|a, b| a.name_ru.cmp(&b.name_ru)),
        _ => matched.sort_by(|a, b| {
            b.sell_min
                .unwrap_or(0)
                .cmp(&a.sell_min.unwrap_or(0))
                .then_with(|| b.buy_max.unwrap_or(0).cmp(&a.buy_max.unwrap_or(0)))
                .then_with(|| a.name_ru.cmp(&b.name_ru))
        }),
    }

    let total_matched = matched.len();
    let limit = query.limit.clamp(1, 200);
    let page = matched
        .into_iter()
        .skip(query.offset)
        .take(limit)
        .map(|it| {
            let mut slim = it.clone();
            slim.top_sell.clear();
            slim.top_buy.clear();
            slim
        })
        .collect();
    (total_matched, page)
}

// ── Runtime singleton ───────────────────────────────────────────────────────────────────────

struct MarketStore {
    state: MarketScanStateDto,
    items: Vec<MarketItemPriceDto>,
    slug_index: HashMap<String, usize>,
    id_index: HashMap<String, usize>,
    session: Option<WfmSessionDisk>,
    bulk_reprice: MarketBulkRepriceStateDto,
    trades: TradeHistoryDisk,
    pending_ee_trade: Option<PendingEeTrade>,
    live_events: VecDeque<MarketLiveEventDto>,
    desired_ws_status: String,
    listed_sell_qty: HashMap<String, u32>,
}

impl MarketStore {
    fn new() -> Self {
        Self {
            state: MarketScanStateDto::default(),
            items: Vec::new(),
            slug_index: HashMap::new(),
            id_index: HashMap::new(),
            session: None,
            bulk_reprice: MarketBulkRepriceStateDto::default(),
            trades: TradeHistoryDisk {
                next_id: 1,
                trades: Vec::new(),
            },
            pending_ee_trade: None,
            live_events: VecDeque::with_capacity(MAX_LIVE_FEED_EVENTS),
            desired_ws_status: "ingame".to_owned(),
            listed_sell_qty: HashMap::new(),
        }
    }

    fn account_dto(&self) -> MarketAccountDto {
        match &self.session {
            Some(s) if !s.token.is_empty() => MarketAccountDto {
                logged_in: true,
                ingame_name: Some(s.ingame_name.clone()),
                slug: Some(s.slug.clone()),
                platform: if s.platform.is_empty() {
                    self.state.platform.clone()
                } else {
                    s.platform.clone()
                },
            },
            _ => MarketAccountDto {
                logged_in: false,
                ingame_name: None,
                slug: None,
                platform: self.state.platform.clone(),
            },
        }
    }

    fn rebuild_index(&mut self) {
        self.slug_index.clear();
        self.id_index.clear();
        self.slug_index.reserve(self.items.len());
        self.id_index.reserve(self.items.len());
        let mut priced = 0usize;
        for (idx, it) in self.items.iter().enumerate() {
            self.slug_index.insert(it.slug.clone(), idx);
            self.id_index.insert(it.id.clone(), idx);
            if it.sell_min.is_some() || it.buy_max.is_some() {
                priced += 1;
            }
        }
        self.state.total_items = self.items.len();
        self.state.priced_items = priced;
        self.state.catalog_loaded = !self.items.is_empty();
    }

    fn recount_priced(&mut self) {
        self.state.priced_items = self
            .items
            .iter()
            .filter(|it| it.sell_min.is_some() || it.buy_max.is_some())
            .count();
    }

    fn merge_catalog(&mut self, fresh: Vec<MarketItemPriceDto>, ts_unix: u64) {
        let mut prev_by_slug: HashMap<String, MarketItemPriceDto> = self
            .items
            .drain(..)
            .map(|it| (it.slug.clone(), it))
            .collect();
        self.items = fresh
            .into_iter()
            .map(|mut item| {
                if let Some(old) = prev_by_slug.remove(&item.slug) {
                    item.sell_min = old.sell_min;
                    item.buy_max = old.buy_max;
                    item.spread = old.spread;
                    item.sell_count = old.sell_count;
                    item.buy_count = old.buy_count;
                    item.updated_at_unix = old.updated_at_unix;
                    item.top_sell = old.top_sell;
                    item.top_buy = old.top_buy;
                }
                item
            })
            .collect();
        self.state.catalog_updated_at_unix = ts_unix;
        self.rebuild_index();
    }

    fn clear_prices_for_platform_change(&mut self) {
        for it in &mut self.items {
            it.sell_min = None;
            it.buy_max = None;
            it.spread = None;
            it.sell_count = 0;
            it.buy_count = 0;
            it.updated_at_unix = 0;
            it.top_sell.clear();
            it.top_buy.clear();
        }
        self.state.priced_items = 0;
        self.state.scanned_this_run = 0;
    }
}

enum WsCmd {
    SetStatus(String),
    AuthChanged,
    Resubscribe,
    Reconnect,
}

pub struct MarketRuntime {
    store: RwLock<MarketStore>,
    rate_gate: Mutex<Option<Instant>>,
    stop_flag: Arc<AtomicBool>,
    reprice_stop_flag: Arc<AtomicBool>,
    ws_started: AtomicBool,
    ws_tx: Mutex<Option<Sender<WsCmd>>>,
    client: OnceLock<Client>,
}

impl MarketRuntime {
    pub fn global() -> &'static Self {
        static INSTANCE: OnceLock<MarketRuntime> = OnceLock::new();
        INSTANCE.get_or_init(|| MarketRuntime {
            store: RwLock::new(MarketStore::new()),
            rate_gate: Mutex::new(None),
            stop_flag: Arc::new(AtomicBool::new(false)),
            reprice_stop_flag: Arc::new(AtomicBool::new(false)),
            ws_started: AtomicBool::new(false),
            ws_tx: Mutex::new(None),
            client: OnceLock::new(),
        })
    }

    fn send_ws_cmd(&self, cmd: WsCmd) {
        if let Some(tx) = self.ws_tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(cmd);
        }
    }

    fn http_client(&self) -> &Client {
        self.client.get_or_init(|| {
            Client::builder()
                .timeout(HTTP_TIMEOUT)
                .build()
                .expect("reqwest blocking client build")
        })
    }

    pub fn load_cache_from_disk(&self) {
        if let Ok(raw) = std::fs::read_to_string(cache_file_path()) {
            if let Ok(cache) = serde_json::from_str::<MarketDiskCache>(&raw) {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.state.platform = normalize_platform(&cache.platform);
                st.state.crossplay = cache.crossplay;
                st.state.catalog_updated_at_unix = cache.catalog_updated_at_unix;
                st.items = cache.items;
                st.rebuild_index();
                if st.state.catalog_loaded {
                    st.state.status = format!(
                        "Кэш загружен ({}/{} с ценой)",
                        st.state.priced_items, st.state.total_items
                    );
                }
            }
        }
        if let Ok(raw) = std::fs::read_to_string(session_file_path()) {
            if let Ok(sess) = serde_json::from_str::<WfmSessionDisk>(&raw) {
                if !sess.token.is_empty() {
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    st.session = Some(sess);
                }
            }
        }
        if let Ok(raw) = std::fs::read_to_string(trades_file_path()) {
            if let Ok(hist) = serde_json::from_str::<TradeHistoryDisk>(&raw) {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.trades = hist;
            }
        }
    }

    fn save_cache_to_disk(&self) {
        let snapshot = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            if st.items.is_empty() {
                return;
            }
            MarketDiskCache {
                platform: st.state.platform.clone(),
                crossplay: st.state.crossplay,
                catalog_updated_at_unix: st.state.catalog_updated_at_unix,
                items: st.items.clone(),
            }
        };
        let _ = write_json_atomic(&cache_file_path(), &snapshot);
    }

    fn save_trades_to_disk(&self) {
        let snapshot = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            st.trades.clone()
        };
        let _ = write_json_atomic(&trades_file_path(), &snapshot);
    }

    pub fn current_state(&self) -> MarketScanStateDto {
        self.store
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .clone()
    }

    pub fn current_account(&self) -> MarketAccountDto {
        self.store
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .account_dto()
    }

    pub fn price_lookup_map(&self) -> HashMap<String, (String, Option<u32>, Option<u32>)> {
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        st.items
            .iter()
            .map(|it| (it.slug.clone(), (it.name_ru.clone(), it.sell_min, it.buy_max)))
            .collect()
    }

    pub fn listed_sell_qty_map(&self) -> HashMap<String, u32> {
        self.store
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .listed_sell_qty
            .clone()
    }

    pub fn query_items(&self, query: &MarketQuery) -> MarketItemsResponse {
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        let (total_matched, items) = filter_and_sort_items(&st.items, query);
        MarketItemsResponse {
            state: st.state.clone(),
            total_matched,
            items,
        }
    }

    // ── Shared 3 req/s pacer & HTTP helper ──────────────────────────────────────────────────

    fn acquire_rate_slot(&self, stop_flag: Option<&AtomicBool>) -> bool {
        loop {
            if stop_flag.is_some_and(|f| f.load(Ordering::Acquire)) {
                return false;
            }
            let wait = {
                let mut gate = self.rate_gate.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                match *gate {
                    Some(prev) if now.duration_since(prev) < MIN_REQUEST_INTERVAL => {
                        MIN_REQUEST_INTERVAL - now.duration_since(prev)
                    }
                    _ => {
                        *gate = Some(now);
                        return true;
                    }
                }
            };
            std::thread::sleep(wait.min(Duration::from_millis(50)));
        }
    }

    fn build_headers(platform: &str, crossplay: bool, auth_token: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(ACCEPT, HeaderValue::from_static("application/json"));
        h.insert(USER_AGENT, HeaderValue::from_static("wf-bot/0.2"));
        h.insert("Language", HeaderValue::from_static("ru"));
        if let Ok(v) = HeaderValue::from_str(platform) {
            h.insert("Platform", v);
        }
        h.insert(
            "Crossplay",
            HeaderValue::from_static(if crossplay { "true" } else { "false" }),
        );
        h.insert("auth_type", HeaderValue::from_static("header"));
        if let Some(tok) = auth_token {
            let header_val = if tok == "JWT" || tok.starts_with("Bearer ") || tok.starts_with("JWT ")
            {
                tok.to_owned()
            } else {
                format!("Bearer {tok}")
            };
            if let Ok(v) = HeaderValue::from_str(&header_val) {
                h.insert(AUTHORIZATION, v);
            }
        }
        h
    }

    fn wfm_request(
        &self,
        method: Method,
        url: &str,
        platform: &str,
        crossplay: bool,
        auth_token: Option<&str>,
        json_body: Option<&serde_json::Value>,
        stop_flag: Option<&AtomicBool>,
    ) -> Result<(String, HeaderMap), String> {
        let mut headers = Self::build_headers(platform, crossplay, auth_token);
        if json_body.is_some() {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        }
        let mut backoff_secs = 2u64;

        for attempt in 0..=MAX_RETRY_429 {
            if !self.acquire_rate_slot(stop_flag) {
                return Err("cancelled".to_owned());
            }
            let mut req = self.http_client().request(method.clone(), url).headers(headers.clone());
            if let Some(body) = json_body {
                req = req.json(body);
            }
            let resp = req
                .send()
                .map_err(|e| format!("HTTP {method} {url}: {e}"))?;
            let status = resp.status();
            let resp_headers = resp.headers().clone();

            if status == StatusCode::TOO_MANY_REQUESTS {
                {
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    st.state.rate_limited += 1;
                }
                if attempt == MAX_RETRY_429 {
                    return Err(format!("HTTP 429 rate-limited on {url}"));
                }
                let retry_after = resp_headers
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(backoff_secs)
                    .clamp(1, 20);
                backoff_secs = (backoff_secs * 2).min(16);
                for _ in 0..(retry_after * 10) {
                    if stop_flag.is_some_and(|f| f.load(Ordering::Acquire)) {
                        return Err("cancelled".to_owned());
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                continue;
            }
            let text = resp
                .text()
                .map_err(|e| format!("read body {url}: {e}"))?;
            if !status.is_success() {
                return Err(format!(
                    "HTTP {}: {}",
                    status.as_u16(),
                    text.chars().take(180).collect::<String>()
                ));
            }
            {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.state.requests_ok += 1;
            }
            return Ok((text, resp_headers));
        }
        Err(format!("exhausted retries on {url}"))
    }

    fn get_wfm_v2(
        &self,
        endpoint: &str,
        platform: &str,
        crossplay: bool,
        auth_token: Option<&str>,
        stop_flag: Option<&AtomicBool>,
    ) -> Result<String, String> {
        let url = format!("{WFM_API_V2}{endpoint}");
        self.wfm_request(Method::GET, &url, platform, crossplay, auth_token, None, stop_flag)
            .map(|(body, _)| body)
    }

    // ── Catalog, Recent Seed & Live Quotes ──────────────────────────────────────────────────

    fn ensure_catalog(&self, force: bool, stop_flag: Option<&AtomicBool>) -> Result<(), String> {
        let (need, platform, crossplay) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            let stale = now_unix().saturating_sub(st.state.catalog_updated_at_unix) > CATALOG_TTL_SECS;
            (
                force || !st.state.catalog_loaded || stale,
                st.state.platform.clone(),
                st.state.crossplay,
            )
        };
        if !need {
            return Ok(());
        }
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.state.status = "Загрузка каталога Warframe Market v2...".to_owned();
            st.state.last_error = None;
        }
        let body = self.get_wfm_v2("/items", &platform, crossplay, None, stop_flag)?;
        let fresh = parse_catalog_json(&body)?;
        let ts = now_unix();
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.merge_catalog(fresh, ts);
            st.state.status = format!("Каталог загружен ({} предметов)", st.state.total_items);
        }
        Ok(())
    }

    pub fn sync_catalog_and_recent(&self, req: MarketScanRequest) -> Result<MarketScanStateDto, String> {
        self.apply_platform_settings(&req);
        self.ensure_catalog(req.force_rescan.unwrap_or(false), None)?;

        let (platform, crossplay, own_name) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            (
                st.state.platform.clone(),
                st.state.crossplay,
                st.session.as_ref().map(|s| s.ingame_name.clone()),
            )
        };
        let recent_body = self.get_wfm_v2("/orders/recent", &platform, crossplay, None, None)?;
        let ts = now_unix();
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            let n = apply_recent_orders_json(&mut st.items, &recent_body, ts, own_name.as_deref())?;
            st.recount_priced();
            st.state.last_error = None;
            if !st.state.running {
                st.state.status = format!(
                    "Обновлено {n} свежих ордеров ({}/{} с ценой)",
                    st.state.priced_items, st.state.total_items
                );
            }
        }
        self.save_cache_to_disk();
        Ok(self.current_state())
    }

    /// Priority Buy/Sell Quotes lookup (AlecaFrame `GetBuySellWindowData`): fetches full `/v2/orders/item/{slug}`
    /// across all ranks & subtypes so the user can filter by variant & In-Game-Only.
    pub fn lookup_item(&self, slug: &str, live: bool) -> Result<MarketItemDetailResponse, String> {
        let slug = slug.trim();
        if slug.is_empty()
            || !slug
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("invalid item slug".to_owned());
        }

        let (cached, platform, crossplay, own_name) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            let found = st
                .slug_index
                .get(slug)
                .and_then(|&idx| st.items.get(idx))
                .cloned();
            (
                found,
                st.state.platform.clone(),
                st.state.crossplay,
                st.session.as_ref().map(|s| s.ingame_name.clone()),
            )
        };

        let Some(mut item) = cached else {
            return Err(format!("item '{slug}' not found in catalog"));
        };

        if !live && !item.top_sell.is_empty() {
            return Ok(MarketItemDetailResponse {
                item,
                fetched_live: false,
            });
        }

        let endpoint = format!("/orders/item/{slug}");
        let body = self.get_wfm_v2(&endpoint, &platform, crossplay, None, None)?;
        let ts = now_unix();
        apply_full_item_orders_json(&mut item, &body, ts, own_name.as_deref())?;

        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            if let Some(&idx) = st.slug_index.get(slug) {
                if let Some(slot) = st.items.get_mut(idx) {
                    *slot = item.clone();
                    st.recount_priced();
                }
            }
        }
        Ok(MarketItemDetailResponse {
            item,
            fetched_live: true,
        })
    }

    fn apply_platform_settings(&self, req: &MarketScanRequest) {
        let changed = {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            let next_platform = req
                .platform
                .as_deref()
                .map(normalize_platform)
                .unwrap_or_else(|| st.state.platform.clone());
            let next_crossplay = req.crossplay.unwrap_or(st.state.crossplay);
            if next_platform != st.state.platform || next_crossplay != st.state.crossplay {
                st.state.platform = next_platform;
                st.state.crossplay = next_crossplay;
                st.clear_prices_for_platform_change();
                true
            } else {
                false
            }
        };
        if changed {
            self.send_ws_cmd(WsCmd::Resubscribe);
        }
    }

    pub fn start_full_scan(&self, req: MarketScanRequest) -> MarketScanStateDto {
        self.apply_platform_settings(&req);
        let force_rescan = req.force_rescan.unwrap_or(false);
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            if st.state.running {
                return st.state.clone();
            }
            st.state.running = true;
            st.state.scanned_this_run = 0;
            st.state.last_error = None;
            st.state.status = "Запуск полного сканирования...".to_owned();
        }
        self.stop_flag.store(false, Ordering::Release);

        std::thread::Builder::new()
            .name("wf-market-scanner".to_owned())
            .spawn(move || {
                MarketRuntime::global().run_scan_loop(force_rescan);
            })
            .ok();

        self.current_state()
    }

    pub fn stop_scan(&self) -> MarketScanStateDto {
        self.stop_flag.store(true, Ordering::Release);
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            if st.state.running {
                st.state.status = "Остановка сканирования...".to_owned();
            }
        }
        self.current_state()
    }

    fn run_scan_loop(&self, force_rescan: bool) {
        let stop = Some(self.stop_flag.as_ref());
        if let Err(e) = self.ensure_catalog(false, stop) {
            self.finish_scan_error(e);
            return;
        }

        let (platform, crossplay, own_name) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            (
                st.state.platform.clone(),
                st.state.crossplay,
                st.session.as_ref().map(|s| s.ingame_name.clone()),
            )
        };
        if let Ok(recent_body) = self.get_wfm_v2("/orders/recent", &platform, crossplay, None, stop) {
            let ts = now_unix();
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            if apply_recent_orders_json(&mut st.items, &recent_body, ts, own_name.as_deref()).is_ok() {
                st.recount_priced();
            }
        }

        let queue: Vec<String> = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            let mut entries: Vec<(u64, String)> = st
                .items
                .iter()
                .filter(|it| force_rescan || it.updated_at_unix == 0 || it.top_sell.is_empty())
                .map(|it| (it.updated_at_unix, it.slug.clone()))
                .collect();
            if entries.is_empty() {
                entries = st
                    .items
                    .iter()
                    .map(|it| (it.updated_at_unix, it.slug.clone()))
                    .collect();
            }
            entries.sort_by_key(|(ts, _)| *ts);
            entries.into_iter().map(|(_, slug)| slug).collect()
        };

        let total_queue = queue.len();
        let mut since_flush = 0usize;

        for (i, slug) in queue.into_iter().enumerate() {
            if self.stop_flag.load(Ordering::Acquire) {
                break;
            }
            let (platform, crossplay, own_name) = {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.state.current_slug = Some(slug.clone());
                st.state.status = format!("Парсинг {}/{} ({})", i + 1, total_queue, slug);
                (
                    st.state.platform.clone(),
                    st.state.crossplay,
                    st.session.as_ref().map(|s| s.ingame_name.clone()),
                )
            };

            let endpoint = format!("/orders/item/{slug}/top");
            match self.get_wfm_v2(&endpoint, &platform, crossplay, None, stop) {
                Ok(body) => {
                    let ts = now_unix();
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    if let Some(&idx) = st.slug_index.get(&slug) {
                        if let Some(item) = st.items.get_mut(idx) {
                            if let Err(e) =
                                apply_top_orders_json(item, &body, ts, own_name.as_deref())
                            {
                                st.state.requests_err += 1;
                                st.state.last_error = Some(e);
                            } else {
                                st.state.scanned_this_run += 1;
                            }
                        }
                    }
                    st.recount_priced();
                }
                Err(e) if e == "cancelled" => break,
                Err(e) => {
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    st.state.requests_err += 1;
                    st.state.last_error = Some(e);
                }
            }

            since_flush += 1;
            if since_flush >= CACHE_FLUSH_EVERY_N {
                since_flush = 0;
                self.save_cache_to_disk();
            }
        }

        self.save_cache_to_disk();
        let stopped = self.stop_flag.load(Ordering::Acquire);
        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
        st.state.running = false;
        st.state.current_slug = None;
        st.state.status = if stopped {
            format!(
                "Остановлено ({}/{} с ценой)",
                st.state.priced_items, st.state.total_items
            )
        } else {
            format!(
                "Готово ({}/{} с ценой)",
                st.state.priced_items, st.state.total_items
            )
        };
    }

    fn finish_scan_error(&self, err: String) {
        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
        st.state.running = false;
        st.state.current_slug = None;
        if err == "cancelled" {
            st.state.status = "Остановлено".to_owned();
        } else {
            st.state.requests_err += 1;
            st.state.last_error = Some(err.clone());
            st.state.status = format!("Ошибка: {err}");
        }
    }

    // ── AlecaFrame WFM Account Auth & My Orders CRUD ────────────────────────────────────────

    /// Signs into Warframe Market using the exact AlecaFrame flow:
    /// `POST /v1/auth/signin` (`auth_type: "header"`) -> extract `Authorization` JWT -> verify via `GET /v2/me`.
    pub fn login(&self, req: MarketLoginRequest) -> Result<MarketAccountDto, String> {
        let email = req.email.trim();
        if email.is_empty() || req.password.is_empty() {
            return Err("Введите email и пароль Warframe Market".to_owned());
        }
        let (platform, crossplay) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            (st.state.platform.clone(), st.state.crossplay)
        };
        let payload = serde_json::json!({
            "email": email,
            "password": req.password,
            "auth_type": "header"
        });
        let (_body, resp_headers) = self.wfm_request(
            Method::POST,
            &format!("{WFM_API_V1}/auth/signin"),
            &platform,
            crossplay,
            Some("JWT"),
            Some(&payload),
            None,
        )?;
        let raw_auth = resp_headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Warframe Market не вернул токен авторизации".to_owned())?;
        let token = raw_auth
            .strip_prefix("JWT ")
            .or_else(|| raw_auth.strip_prefix("Bearer "))
            .unwrap_or(raw_auth)
            .to_owned();

        let me_body = self.get_wfm_v2("/me", &platform, crossplay, Some(&token), None)?;
        let me_env: WfmEnvelope<WfmMeRaw> =
            serde_json::from_str(&me_body).map_err(|e| format!("parse /v2/me: {e}"))?;
        if me_env.data.ingame_name.is_empty() {
            return Err("Warframe Market вернул неполный профиль".to_owned());
        }
        let sess = WfmSessionDisk {
            token,
            ingame_name: me_env.data.ingame_name,
            slug: me_env.data.slug,
            platform: normalize_platform(&me_env.data.platform),
        };
        let _ = write_json_atomic(&session_file_path(), &sess);
        let acc = {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.session = Some(sess);
            st.account_dto()
        };
        self.send_ws_cmd(WsCmd::AuthChanged);
        Ok(acc)
    }

    pub fn logout(&self) -> MarketAccountDto {
        self.reprice_stop_flag.store(true, Ordering::Release);
        let _ = std::fs::remove_file(session_file_path());
        let acc = {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.session = None;
            st.state.ws.authenticated = false;
            st.state.ws.user_status = "offline".to_owned();
            st.account_dto()
        };
        self.send_ws_cmd(WsCmd::Reconnect);
        acc
    }

    fn require_auth(&self) -> Result<(String, String, bool, String), String> {
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        let Some(sess) = &st.session else {
            return Err("Войдите в аккаунт Warframe Market".to_owned());
        };
        if sess.token.is_empty() {
            return Err("Войдите в аккаунт Warframe Market".to_owned());
        }
        Ok((
            sess.token.clone(),
            st.state.platform.clone(),
            st.state.crossplay,
            sess.ingame_name.clone(),
        ))
    }

    pub fn fetch_my_orders(&self) -> Result<MarketMyOrdersResponse, String> {
        let (account, bulk_reprice) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            (st.account_dto(), st.bulk_reprice.clone())
        };
        if !account.logged_in {
            return Ok(MarketMyOrdersResponse {
                account,
                bulk_reprice,
                ..Default::default()
            });
        }
        let _ = self.ensure_catalog(false, None);
        let (token, platform, crossplay, _own_name) = self.require_auth()?;
        let body = self.get_wfm_v2("/orders/my", &platform, crossplay, Some(&token), None)?;
        let env: WfmEnvelope<Vec<WfmOrderRaw>> =
            serde_json::from_str(&body).map_err(|e| format!("parse /v2/orders/my: {e}"))?;

        let mut orders = Vec::with_capacity(env.data.len());
        let mut total_sell_plat = 0u64;
        let mut total_buy_plat = 0u64;
        let mut visible_count = 0usize;
        let mut listed_sell_qty: HashMap<String, u32> = HashMap::new();
        let inv = crate::ui::inventory_worker::InventoryRuntime::global();

        {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            for o in env.data {
                let meta = st.id_index.get(&o.item_id).and_then(|&idx| st.items.get(idx));
                let (slug, name_ru, name_en, tags, lowest_sell, highest_buy) = match meta {
                    Some(m) => (
                        m.slug.clone(),
                        m.name_ru.clone(),
                        m.name_en.clone(),
                        m.tags.clone(),
                        m.sell_min,
                        m.buy_max,
                    ),
                    None => (
                        o.item_id.clone(),
                        o.item_id.clone(),
                        o.item_id.clone(),
                        Vec::new(),
                        None,
                        None,
                    ),
                };
                let line_val = o.platinum as u64 * o.quantity as u64;
                if o.order_type == "sell" {
                    total_sell_plat += line_val;
                    *listed_sell_qty.entry(slug.clone()).or_insert(0) += o.quantity;
                } else {
                    total_buy_plat += line_val;
                }
                if o.visible {
                    visible_count += 1;
                }
                let amount_owned = inv.owned_count_by_slug(&slug, o.rank, o.subtype.as_deref());
                orders.push(MarketMyOrderDto {
                    id: o.id,
                    item_id: o.item_id,
                    slug,
                    name_ru,
                    name_en,
                    tags,
                    order_type: o.order_type,
                    platinum: o.platinum,
                    quantity: o.quantity,
                    per_trade: o.per_trade.max(1),
                    visible: o.visible,
                    rank: o.rank,
                    subtype: o.subtype,
                    cyan_stars: o.cyan_stars,
                    amber_stars: o.amber_stars,
                    lowest_sell,
                    highest_buy,
                    amount_owned,
                    updated_at: o.updated_at,
                });
            }
        }
        orders.sort_by(|a, b| a.name_ru.cmp(&b.name_ru));

        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
        st.listed_sell_qty = listed_sell_qty;

        Ok(MarketMyOrdersResponse {
            account: st.account_dto(),
            total_sell_plat,
            total_buy_plat,
            visible_count,
            orders,
            bulk_reprice: st.bulk_reprice.clone(),
        })
    }

    pub fn create_order(&self, req: MarketCreateOrderRequest) -> Result<(), String> {
        if req.platinum == 0 || req.platinum > 800_000 {
            return Err("Цена должна быть от 1 до 800 000 платины".to_owned());
        }
        if req.quantity == 0 || req.quantity > 9_998 {
            return Err("Количество должно быть от 1 до 9 998".to_owned());
        }
        if req.order_type != "sell" && req.order_type != "buy" {
            return Err("order_type должен быть 'sell' или 'buy'".to_owned());
        }
        let _ = self.ensure_catalog(false, None);
        let (token, platform, crossplay, _) = self.require_auth()?;
        let item_id = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            st.slug_index
                .get(req.slug.trim())
                .and_then(|&idx| st.items.get(idx))
                .map(|it| it.id.clone())
                .ok_or_else(|| format!("Предмет '{}' не найден в каталоге", req.slug))?
        };

        // Exact AlecaFrame WFMarketPostListingRequest payload schema
        let mut obj = serde_json::Map::new();
        obj.insert("type".to_owned(), serde_json::json!(req.order_type));
        obj.insert("itemId".to_owned(), serde_json::json!(item_id));
        obj.insert("platinum".to_owned(), serde_json::json!(req.platinum));
        obj.insert("quantity".to_owned(), serde_json::json!(req.quantity));
        obj.insert("visible".to_owned(), serde_json::json!(req.visible));
        if let Some(pt) = req.per_trade.filter(|&v| v > 1) {
            obj.insert("perTrade".to_owned(), serde_json::json!(pt));
        }
        if let Some(r) = req.rank {
            obj.insert("rank".to_owned(), serde_json::json!(r));
        }
        if let Some(sub) = req.subtype.filter(|s| !s.trim().is_empty()) {
            obj.insert("subtype".to_owned(), serde_json::json!(sub));
        }
        if let Some(c) = req.cyan_stars {
            obj.insert("cyanStars".to_owned(), serde_json::json!(c));
        }
        if let Some(a) = req.amber_stars {
            obj.insert("amberStars".to_owned(), serde_json::json!(a));
        }
        let body = serde_json::Value::Object(obj);
        self.wfm_request(
            Method::POST,
            &format!("{WFM_API_V2}/order"),
            &platform,
            crossplay,
            Some(&token),
            Some(&body),
            None,
        )?;
        Ok(())
    }

    pub fn update_order(&self, req: MarketUpdateOrderRequest) -> Result<(), String> {
        if req.id.trim().is_empty() {
            return Err("Пустой ID ордера".to_owned());
        }
        if req.platinum == 0 || req.platinum > 800_000 || req.quantity == 0 || req.quantity > 9_998 {
            return Err("Некорректная цена или количество".to_owned());
        }
        let (token, platform, crossplay, _) = self.require_auth()?;
        let body = serde_json::json!({
            "platinum": req.platinum,
            "quantity": req.quantity,
            "visible": req.visible,
        });
        self.wfm_request(
            Method::PATCH,
            &format!("{WFM_API_V2}/order/{}", req.id.trim()),
            &platform,
            crossplay,
            Some(&token),
            Some(&body),
            None,
        )?;
        Ok(())
    }

    pub fn close_order(&self, id: &str, quantity: u32) -> Result<(), String> {
        let id = id.trim();
        if id.is_empty() {
            return Err("Пустой ID ордера".to_owned());
        }
        let (token, platform, crossplay, _) = self.require_auth()?;
        let body = serde_json::json!({ "quantity": quantity.max(1) });
        self.wfm_request(
            Method::POST,
            &format!("{WFM_API_V2}/order/{id}/close"),
            &platform,
            crossplay,
            Some(&token),
            Some(&body),
            None,
        )?;
        Ok(())
    }

    pub fn delete_order(&self, id: &str) -> Result<(), String> {
        let id = id.trim();
        if id.is_empty() {
            return Err("Пустой ID ордера".to_owned());
        }
        let (token, platform, crossplay, _) = self.require_auth()?;
        self.wfm_request(
            Method::DELETE,
            &format!("{WFM_API_V2}/order/{id}"),
            &platform,
            crossplay,
            Some(&token),
            None,
            None,
        )?;
        Ok(())
    }

    pub fn set_all_orders_visibility(&self, visible: bool) -> Result<usize, String> {
        let resp = self.fetch_my_orders()?;
        let mut changed = 0usize;
        for o in resp.orders {
            if o.visible != visible {
                self.update_order(MarketUpdateOrderRequest {
                    id: o.id,
                    platinum: o.platinum,
                    quantity: o.quantity,
                    visible,
                })?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    pub fn delete_all_orders(&self) -> Result<usize, String> {
        let resp = self.fetch_my_orders()?;
        let mut deleted = 0usize;
        for o in resp.orders {
            self.delete_order(&o.id)?;
            deleted += 1;
        }
        Ok(deleted)
    }

    /// AlecaFrame `WFMarketBulkPrices`: matches every user order to lowest competing ingame sell / highest buy.
    pub fn start_bulk_reprice(&self) -> Result<MarketBulkRepriceStateDto, String> {
        let _ = self.require_auth()?;
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            if st.bulk_reprice.running {
                return Ok(st.bulk_reprice.clone());
            }
            st.bulk_reprice = MarketBulkRepriceStateDto {
                running: true,
                status: "Загрузка ваших ордеров...".to_owned(),
                ..Default::default()
            };
        }
        self.reprice_stop_flag.store(false, Ordering::Release);
        std::thread::Builder::new()
            .name("wf-market-reprice".to_owned())
            .spawn(|| {
                MarketRuntime::global().run_bulk_reprice_loop();
            })
            .ok();
        Ok(self
            .store
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .bulk_reprice
            .clone())
    }

    pub fn stop_bulk_reprice(&self) -> MarketBulkRepriceStateDto {
        self.reprice_stop_flag.store(true, Ordering::Release);
        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
        if st.bulk_reprice.running {
            st.bulk_reprice.status = "Отмена обновления цен...".to_owned();
        }
        st.bulk_reprice.clone()
    }

    fn run_bulk_reprice_loop(&self) {
        let stop = Some(self.reprice_stop_flag.as_ref());
        let orders_res = self.fetch_my_orders();
        let orders = match orders_res {
            Ok(r) => r.orders,
            Err(e) => {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.bulk_reprice.running = false;
                st.bulk_reprice.last_error = Some(e.clone());
                st.bulk_reprice.status = format!("Ошибка: {e}");
                return;
            }
        };
        let Ok((token, platform, crossplay, own_name)) = self.require_auth() else {
            return;
        };
        let total = orders.len();
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.bulk_reprice.total = total;
            st.bulk_reprice.status = format!("Обновление цен: 0/{total}");
        }

        let mut cache_by_slug: HashMap<String, (Vec<MarketOrderDto>, Vec<MarketOrderDto>)> =
            HashMap::new();

        for (i, order) in orders.into_iter().enumerate() {
            if self.reprice_stop_flag.load(Ordering::Acquire) {
                break;
            }
            {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.bulk_reprice.status = format!("Проверка {}/{}: {}", i + 1, total, order.name_ru);
            }

            let (sells, buys) = if let Some(cached) = cache_by_slug.get(&order.slug) {
                cached.clone()
            } else {
                match self.get_wfm_v2(
                    &format!("/orders/item/{}", order.slug),
                    &platform,
                    crossplay,
                    None,
                    stop,
                ) {
                    Ok(body) => {
                        let mut s_list = Vec::new();
                        let mut b_list = Vec::new();
                        if let Ok(env) = serde_json::from_str::<WfmEnvelope<Vec<WfmOrderRaw>>>(&body)
                        {
                            for o in env.data {
                                if !o.visible || o.platinum == 0 {
                                    continue;
                                }
                                let is_sell = o.order_type == "sell";
                                let is_buy = o.order_type == "buy";
                                if !is_sell && !is_buy {
                                    continue;
                                }
                                let dto = to_order_dto(o, Some(&own_name));
                                if is_sell {
                                    s_list.push(dto);
                                } else {
                                    b_list.push(dto);
                                }
                            }
                        }
                        cache_by_slug.insert(order.slug.clone(), (s_list.clone(), b_list.clone()));
                        (s_list, b_list)
                    }
                    Err(e) if e == "cancelled" => break,
                    Err(e) => {
                        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                        st.bulk_reprice.failed += 1;
                        st.bulk_reprice.processed += 1;
                        st.bulk_reprice.last_error = Some(e);
                        continue;
                    }
                }
            };

            let side_orders = if order.order_type == "sell" {
                &sells
            } else {
                &buys
            };
            let target = compute_matching_reprice(&order, side_orders);
            match target {
                None => {
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    st.bulk_reprice.skipped += 1;
                    st.bulk_reprice.processed += 1;
                }
                Some(best_price) if best_price == order.platinum => {
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    st.bulk_reprice.unchanged += 1;
                    st.bulk_reprice.processed += 1;
                }
                Some(best_price) => {
                    let patch_body = serde_json::json!({
                        "platinum": best_price,
                        "quantity": order.quantity,
                        "visible": order.visible,
                    });
                    match self.wfm_request(
                        Method::PATCH,
                        &format!("{WFM_API_V2}/order/{}", order.id),
                        &platform,
                        crossplay,
                        Some(&token),
                        Some(&patch_body),
                        stop,
                    ) {
                        Ok(_) => {
                            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                            st.bulk_reprice.updated += 1;
                            st.bulk_reprice.processed += 1;
                        }
                        Err(e) if e == "cancelled" => break,
                        Err(e) => {
                            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                            st.bulk_reprice.failed += 1;
                            st.bulk_reprice.processed += 1;
                            st.bulk_reprice.last_error = Some(e);
                        }
                    }
                }
            }
        }

        let cancelled = self.reprice_stop_flag.load(Ordering::Acquire);
        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
        st.bulk_reprice.running = false;
        st.bulk_reprice.status = if cancelled {
            format!(
                "Отменено: обновлено {}, без изменений {}, пропущено {}",
                st.bulk_reprice.updated, st.bulk_reprice.unchanged, st.bulk_reprice.skipped
            )
        } else {
            format!(
                "Готово: обновлено {}, без изменений {}, пропущено {}, ошибок {}",
                st.bulk_reprice.updated,
                st.bulk_reprice.unchanged,
                st.bulk_reprice.skipped,
                st.bulk_reprice.failed
            )
        };
    }

    // ── EE.log Trade Auto-Detection & ProAnalytics ──────────────────────────────────────────

    /// Called by `runtime/eelog.rs` for each new line in Warframe's `EE.log`.
    pub fn observe_eelog_line(&self, line: &str) {
        if line.contains("Dialog::CreateOkCancel(description=") {
            if let Some(pending) = parse_eelog_trade_prompt(line) {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.pending_ee_trade = Some(pending);
            }
            return;
        }
        if is_trade_success_line(line) {
            let committed = {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                let pending = st.pending_ee_trade.take();
                if let Some(p) = pending.filter(|p| p.seen_at.elapsed() < Duration::from_secs(120)) {
                    let id = st.trades.next_id;
                    st.trades.next_id = id + 1;
                    let rec = TradeRecordDto {
                        id,
                        timestamp_unix: now_unix(),
                        partner: p.partner,
                        classification: classify_trade(p.plat_received, p.plat_offered).to_owned(),
                        plat_received: p.plat_received,
                        plat_spent: p.plat_offered,
                        offered: p.offered,
                        received: p.received,
                        source: "eelog".to_owned(),
                    };
                    st.trades.trades.push(rec);
                    true
                } else {
                    false
                }
            };
            if committed {
                self.save_trades_to_disk();
            }
        }
    }

    pub fn get_analytics(&self) -> MarketAnalyticsResponse {
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        compute_analytics(&st.trades.trades)
    }

    pub fn add_manual_trade(&self, req: ManualTradeRequest) -> Result<MarketAnalyticsResponse, String> {
        let item_name = req.item_name.trim();
        if item_name.is_empty() {
            return Err("Укажите название предмета".to_owned());
        }
        let partner = if req.partner.trim().is_empty() {
            "Вручную".to_owned()
        } else {
            req.partner.trim().to_owned()
        };
        let cat = if req.category.trim().is_empty() {
            infer_trade_category(item_name)
        } else {
            req.category.trim().to_ascii_lowercase()
        };
        let is_purchase = req.classification.eq_ignore_ascii_case("purchase");
        let item = TradeRecordItemDto {
            name: item_name.to_owned(),
            quantity: req.quantity.max(1),
            category: cat,
        };
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            let id = st.trades.next_id;
            st.trades.next_id = id + 1;
            st.trades.trades.push(TradeRecordDto {
                id,
                timestamp_unix: now_unix(),
                partner,
                classification: if is_purchase {
                    "purchase".to_owned()
                } else {
                    "sale".to_owned()
                },
                plat_received: if is_purchase { 0 } else { req.platinum },
                plat_spent: if is_purchase { req.platinum } else { 0 },
                offered: if is_purchase { Vec::new() } else { vec![item.clone()] },
                received: if is_purchase { vec![item] } else { Vec::new() },
                source: "manual".to_owned(),
            });
        }
        self.save_trades_to_disk();
        Ok(self.get_analytics())
    }

    pub fn delete_trade(&self, id: u64) -> MarketAnalyticsResponse {
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.trades.trades.retain(|t| t.id != id);
        }
        self.save_trades_to_disk();
        self.get_analytics()
    }

    // ── Warframe Market v2 Real-Time WebSocket (wss://ws.warframe.market/socket) ────────────

    pub fn start_ws(&self) {
        if self.ws_started.swap(true, Ordering::AcqRel) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        *self.ws_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        std::thread::Builder::new()
            .name("wf-market-ws".to_owned())
            .spawn(move || {
                MarketRuntime::global().run_ws_loop(rx);
            })
            .ok();
    }

    pub fn live_feed(&self) -> MarketLiveFeedResponse {
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        MarketLiveFeedResponse {
            ws: st.state.ws.clone(),
            events: st.live_events.iter().cloned().collect(),
        }
    }

    pub fn set_ws_status(&self, status: &str) -> Result<MarketWsStateDto, String> {
        let norm = match status.trim().to_ascii_lowercase().as_str() {
            "ingame" | "in_game" => "ingame",
            "online" => "online",
            "invisible" | "offline" => "invisible",
            _ => return Err("Статус должен быть ingame, online или invisible".to_owned()),
        };
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.desired_ws_status = norm.to_owned();
        }
        self.send_ws_cmd(WsCmd::SetStatus(norm.to_owned()));
        Ok(self
            .store
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .ws
            .clone())
    }

    pub fn reconnect_ws(&self) -> MarketWsStateDto {
        self.start_ws();
        self.send_ws_cmd(WsCmd::Reconnect);
        self.store
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .ws
            .clone()
    }

    fn run_ws_loop(&self, rx: Receiver<WsCmd>) {
        // Ensure catalog is loaded once so incoming WS `itemId`s resolve to RU/EN names immediately.
        let _ = self.ensure_catalog(false, None);

        let mut backoff_secs = 1u64;
        let mut live_updates_since_flush = 0u64;

        loop {
            {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.state.ws.connected = false;
                st.state.ws.authenticated = false;
                st.state.ws.subscribed_orders = false;
                st.state.ws.status = "Подключение к WebSocket...".to_owned();
            }

            let req = match build_ws_request() {
                Ok(r) => r,
                Err(e) => {
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    st.state.ws.last_error = Some(e);
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            };

            let mut ws = match tungstenite::connect(req) {
                Ok((sock, _resp)) => {
                    backoff_secs = 1;
                    sock
                }
                Err(e) => {
                    {
                        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                        st.state.ws.last_error = Some(format!("WS connect: {e}"));
                        st.state.ws.status = format!("Повтор через {backoff_secs}с...");
                    }
                    // Sleep with early wake-up on manual Reconnect command.
                    let deadline = Instant::now() + Duration::from_secs(backoff_secs);
                    while Instant::now() < deadline {
                        if let Ok(WsCmd::Reconnect) = rx.recv_timeout(Duration::from_millis(200)) {
                            break;
                        }
                    }
                    backoff_secs = (backoff_secs * 2).min(30);
                    continue;
                }
            };

            set_ws_read_timeout(ws.get_ref(), Some(Duration::from_millis(250)));

            {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.state.ws.connected = true;
                st.state.ws.last_error = None;
                st.state.ws.status = "WS подключён".to_owned();
            }

            // Subscribe to live newOrders stream + authenticate if JWT session exists.
            let (platform, crossplay, token) = {
                let st = self.store.read().unwrap_or_else(|e| e.into_inner());
                (
                    st.state.platform.clone(),
                    st.state.crossplay,
                    st.session.as_ref().map(|s| s.token.clone()),
                )
            };
            let sub_cmd = serde_json::json!({
                "route": "@wfm|cmd/subscribe/newOrders",
                "payload": { "platform": platform, "crossplay": crossplay },
                "id": "sub_orders"
            })
            .to_string();
            let _ = ws.send(Message::Text(sub_cmd.into()));

            if let Some(tok) = token.filter(|t| !t.is_empty()) {
                let auth_cmd = serde_json::json!({
                    "route": "@wfm|cmd/auth/signIn",
                    "payload": { "token": tok },
                    "id": "auth"
                })
                .to_string();
                let _ = ws.send(Message::Text(auth_cmd.into()));
            }

            let mut last_ping = Instant::now();

            loop {
                // Drain pending commands from HTTP API / UI.
                let mut force_reconnect = false;
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        WsCmd::SetStatus(status) => {
                            let msg = serde_json::json!({
                                "route": "@wfm|cmd/status/set",
                                "payload": { "status": status },
                                "id": "status_set"
                            })
                            .to_string();
                            let _ = ws.send(Message::Text(msg.into()));
                        }
                        WsCmd::AuthChanged => {
                            let tok = self
                                .store
                                .read()
                                .unwrap_or_else(|e| e.into_inner())
                                .session
                                .as_ref()
                                .map(|s| s.token.clone());
                            if let Some(t) = tok.filter(|v| !v.is_empty()) {
                                let msg = serde_json::json!({
                                    "route": "@wfm|cmd/auth/signIn",
                                    "payload": { "token": t },
                                    "id": "auth"
                                })
                                .to_string();
                                let _ = ws.send(Message::Text(msg.into()));
                            }
                        }
                        WsCmd::Resubscribe | WsCmd::Reconnect => {
                            force_reconnect = true;
                        }
                    }
                }
                if force_reconnect {
                    let _ = ws.close(None);
                    break;
                }

                if last_ping.elapsed() >= Duration::from_secs(25) {
                    last_ping = Instant::now();
                    if ws.send(Message::Ping(Vec::new().into())).is_err() {
                        break;
                    }
                }

                match ws.read() {
                    Ok(Message::Text(txt)) => {
                        let ts = now_unix();
                        let mut send_status_after_auth: Option<String> = None;
                        let bumped_price;
                        {
                            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                            let outcome = apply_ws_frame(&mut st, txt.as_str(), ts);
                            if outcome.just_authenticated {
                                send_status_after_auth = Some(st.desired_ws_status.clone());
                            }
                            bumped_price = outcome.price_updated;
                        }
                        if let Some(status) = send_status_after_auth {
                            let msg = serde_json::json!({
                                "route": "@wfm|cmd/status/set",
                                "payload": { "status": status },
                                "id": "status_auto"
                            })
                            .to_string();
                            let _ = ws.send(Message::Text(msg.into()));
                        }
                        if bumped_price {
                            live_updates_since_flush += 1;
                            if live_updates_since_flush >= WS_CACHE_FLUSH_EVERY_N {
                                live_updates_since_flush = 0;
                                self.save_cache_to_disk();
                            }
                        }
                    }
                    Ok(Message::Ping(payload)) => {
                        let _ = ws.send(Message::Pong(payload));
                    }
                    Ok(Message::Pong(_)) | Ok(Message::Binary(_)) | Ok(Message::Frame(_)) => {}
                    Ok(Message::Close(_)) => break,
                    Err(tungstenite::Error::Io(ref e))
                        if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                    {
                        continue;
                    }
                    Err(e) => {
                        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                        st.state.ws.last_error = Some(format!("WS read: {e}"));
                        break;
                    }
                }
            }

            if live_updates_since_flush > 0 {
                live_updates_since_flush = 0;
                self.save_cache_to_disk();
            }
            std::thread::sleep(Duration::from_secs(backoff_secs));
            backoff_secs = (backoff_secs * 2).min(30);
        }
    }
}

fn build_ws_request() -> Result<tungstenite::http::Request<()>, String> {
    let mut req = WFM_WS_URL
        .into_client_request()
        .map_err(|e| format!("build ws request: {e}"))?;
    let h = req.headers_mut();
    h.insert(
        "Sec-WebSocket-Protocol",
        tungstenite::http::HeaderValue::from_static("wfm"),
    );
    h.insert(
        "Origin",
        tungstenite::http::HeaderValue::from_static("https://warframe.market"),
    );
    h.insert(
        "User-Agent",
        tungstenite::http::HeaderValue::from_static("wf-bot/0.2"),
    );
    Ok(req)
}

fn set_ws_read_timeout(stream: &MaybeTlsStream<TcpStream>, timeout: Option<Duration>) {
    match stream {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(timeout);
        }
        MaybeTlsStream::Rustls(tls) => {
            let _ = tls.get_ref().set_read_timeout(timeout);
        }
        _ => {}
    }
}

#[derive(Default)]
struct WsFrameOutcome {
    just_authenticated: bool,
    price_updated: bool,
}

#[derive(Deserialize)]
struct WfmWsEnvelope {
    route: String,
    #[serde(default)]
    payload: serde_json::Value,
}

fn apply_ws_frame(st: &mut MarketStore, raw: &str, ts_unix: u64) -> WsFrameOutcome {
    let mut out = WsFrameOutcome::default();
    let Ok(env) = serde_json::from_str::<WfmWsEnvelope>(raw) else {
        return out;
    };

    match env.route.as_str() {
        "@wfm|event/reports/online" => {
            if let Some(c) = env.payload.get("connections").and_then(|v| v.as_u64()) {
                st.state.ws.online_connections = c;
            }
            if let Some(a) = env.payload.get("authorizedUsers").and_then(|v| v.as_u64()) {
                st.state.ws.authorized_users = a;
            }
        }
        "@wfm|cmd/subscribe/newOrders:ok" => {
            st.state.ws.subscribed_orders = true;
            st.state.ws.last_error = None;
            st.state.ws.status = "WS LIVE · поток ордеров".to_owned();
        }
        "@wfm|cmd/auth/signIn:ok" => {
            st.state.ws.authenticated = true;
            st.state.ws.last_error = None;
            out.just_authenticated = true;
        }
        "@wfm|cmd/auth/signIn:error" => {
            st.state.ws.authenticated = false;
            st.state.ws.last_error = Some("WS auth отклонён (проверьте вход)".to_owned());
        }
        "@wfm|cmd/status/set:ok" | "@wfm|event/status/set" => {
            if let Some(s) = env
                .payload
                .get("status")
                .and_then(|v| v.as_str())
                .or_else(|| env.payload.as_str())
            {
                st.state.ws.user_status = s.to_owned();
            }
        }
        "@wfm|event/subscriptions/newOrder" => {
            let Ok(order_raw) = serde_json::from_value::<WfmOrderRaw>(env.payload) else {
                return out;
            };
            if !order_raw.visible || order_raw.platinum == 0 || order_raw.item_id.is_empty() {
                return out;
            }
            let is_sell = order_raw.order_type == "sell";
            let is_buy = order_raw.order_type == "buy";
            if !is_sell && !is_buy {
                return out;
            }
            let item_id = order_raw.item_id.clone();
            let order_type = order_raw.order_type.clone();
            let own_name = st.session.as_ref().map(|s| s.ingame_name.as_str());
            let dto = to_order_dto(order_raw, own_name);

            st.state.ws.events_received += 1;
            st.state.ws.last_event_at_unix = ts_unix;

            let (slug, name_ru, name_en) = if let Some(&idx) = st.id_index.get(&item_id) {
                let item = &mut st.items[idx];
                if dto.status == "ingame" || dto.status == "online" {
                    if is_sell {
                        item.top_sell.retain(|o| o.id != dto.id);
                        item.top_sell.push(dto.clone());
                        sort_sell_orders(&mut item.top_sell);
                        item.top_sell.truncate(MAX_QUOTE_ORDERS_PER_SIDE);
                        item.sell_count = item.sell_count.max(item.top_sell.len() as u32);
                        item.sell_min = item
                            .top_sell
                            .iter()
                            .filter(|o| o.status == "ingame")
                            .map(|o| o.platinum)
                            .min()
                            .or_else(|| item.top_sell.first().map(|o| o.platinum));
                    } else {
                        item.top_buy.retain(|o| o.id != dto.id);
                        item.top_buy.push(dto.clone());
                        sort_buy_orders(&mut item.top_buy);
                        item.top_buy.truncate(MAX_QUOTE_ORDERS_PER_SIDE);
                        item.buy_count = item.buy_count.max(item.top_buy.len() as u32);
                        item.buy_max = item
                            .top_buy
                            .iter()
                            .filter(|o| o.status == "ingame")
                            .map(|o| o.platinum)
                            .max()
                            .or_else(|| item.top_buy.first().map(|o| o.platinum));
                    }
                    item.spread = match (item.sell_min, item.buy_max) {
                        (Some(s), Some(b)) => Some(s as i32 - b as i32),
                        _ => None,
                    };
                    item.updated_at_unix = ts_unix;
                    out.price_updated = true;
                }
                (item.slug.clone(), item.name_ru.clone(), item.name_en.clone())
            } else {
                (item_id.clone(), item_id.clone(), item_id.clone())
            };

            if out.price_updated {
                st.recount_priced();
            }

            st.live_events.push_front(MarketLiveEventDto {
                id: dto.id,
                item_id,
                slug,
                name_ru,
                name_en,
                order_type,
                platinum: dto.platinum,
                quantity: dto.quantity,
                per_trade: dto.per_trade,
                rank: dto.rank,
                subtype: dto.subtype,
                ingame_name: dto.ingame_name,
                user_status: dto.status,
                platform: dto.platform,
                locale: dto.locale,
                received_at_unix: ts_unix,
            });
            while st.live_events.len() > MAX_LIVE_FEED_EVENTS {
                st.live_events.pop_back();
            }
        }
        _ => {}
    }
    out
}

fn write_json_atomic<T: Serialize>(path: &Path, val: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string(val).map_err(|e| format!("serialize: {e}"))?;
    std::fs::write(&tmp, json).map_err(|e| format!("write tmp: {e}"))?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("rename: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_ITEMS_JSON: &str = r#"{
      "apiVersion": "0.25.0",
      "data": [
        {
          "id": "54ca39abe7798915c1c11e10",
          "slug": "creeping_bullseye",
          "tags": ["mod", "rare", "pistol"],
          "maxRank": 5,
          "i18n": {
            "en": { "name": "Creeping Bullseye" },
            "ru": { "name": "Мерзкое Прицеливание" }
          }
        },
        {
          "id": "54aae292e7798909064f1575",
          "slug": "secura_dual_cestra",
          "tags": ["syndicate", "weapon"],
          "i18n": {
            "en": { "name": "Secura Dual Cestra" },
            "ru": { "name": "Парные Цестры Секура" }
          }
        }
      ]
    }"#;

    const SAMPLE_FULL_ORDERS_JSON: &str = r#"{
      "apiVersion": "0.25.0",
      "data": [
        {
          "id": "ord_online_cheap",
          "type": "sell",
          "platinum": 6,
          "quantity": 1,
          "perTrade": 1,
          "rank": 0,
          "visible": true,
          "updatedAt": "2026-12-11T15:35:19Z",
          "itemId": "54ca39abe7798915c1c11e10",
          "user": { "ingameName": "OnlineCheap", "status": "online", "platform": "pc", "locale": "en", "reputation": 2 }
        },
        {
          "id": "ord_ingame_r0",
          "type": "sell",
          "platinum": 8,
          "quantity": 3,
          "perTrade": 1,
          "rank": 0,
          "visible": true,
          "updatedAt": "2026-12-11T15:30:00Z",
          "itemId": "54ca39abe7798915c1c11e10",
          "user": { "ingameName": "InGameR0", "status": "ingame", "platform": "pc", "locale": "ru", "reputation": 10 }
        },
        {
          "id": "ord_ingame_r5",
          "type": "sell",
          "platinum": 20,
          "quantity": 1,
          "perTrade": 1,
          "rank": 5,
          "visible": true,
          "updatedAt": "2026-12-11T15:31:00Z",
          "itemId": "54ca39abe7798915c1c11e10",
          "user": { "ingameName": "InGameR5", "status": "ingame", "platform": "pc", "locale": "en", "reputation": 5 }
        },
        {
          "id": "ord_buy",
          "type": "buy",
          "platinum": 5,
          "quantity": 2,
          "perTrade": 1,
          "rank": 0,
          "visible": true,
          "updatedAt": "2026-12-11T15:20:00Z",
          "itemId": "54ca39abe7798915c1c11e10",
          "user": { "ingameName": "BuyerA", "status": "ingame", "platform": "pc", "locale": "en", "reputation": 5 }
        }
      ]
    }"#;

    #[test]
    fn parses_full_quotes_ranks_presence_and_reprice_matching() {
        let mut items = parse_catalog_json(SAMPLE_ITEMS_JSON).expect("parse catalog");
        apply_full_item_orders_json(&mut items[0], SAMPLE_FULL_ORDERS_JSON, 1_700_000_000, None)
            .expect("apply full");
        // In-game orders sort before online orders; sell_min prefers ingame (8p over online 6p).
        assert_eq!(items[0].top_sell[0].ingame_name, "InGameR0");
        assert_eq!(items[0].sell_min, Some(8));
        assert_eq!(items[0].buy_max, Some(5));
        assert_eq!(items[0].spread, Some(3));

        // Bulk reprice matches exact rank (rank 5 -> 20p, ignoring rank 0 8p).
        let my_r5 = MarketMyOrderDto {
            id: "my_ord".to_owned(),
            item_id: items[0].id.clone(),
            slug: items[0].slug.clone(),
            name_ru: items[0].name_ru.clone(),
            name_en: items[0].name_en.clone(),
            tags: items[0].tags.clone(),
            order_type: "sell".to_owned(),
            platinum: 25,
            quantity: 1,
            per_trade: 1,
            visible: true,
            rank: Some(5),
            subtype: None,
            cyan_stars: None,
            amber_stars: None,
            lowest_sell: None,
            highest_buy: None,
            amount_owned: None,
            updated_at: String::new(),
        };
        assert_eq!(compute_matching_reprice(&my_r5, &items[0].top_sell), Some(20));
    }

    #[test]
    fn parses_en_and_ru_eelog_trades_and_computes_pro_analytics() {
        let en_line = "123.45 Script [Info]: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering\\nFrost Prime Set x 1\\nand will receive from TennoTrader\u{e070} the following:\\nPlatinum x 75, title= leftItem=/)";
        let pending_en = parse_eelog_trade_prompt(en_line).expect("parse EN trade");
        assert_eq!(pending_en.partner, "TennoTrader");
        assert_eq!(pending_en.plat_received, 75);
        assert_eq!(pending_en.plat_offered, 0);
        assert_eq!(pending_en.offered[0].name, "Frost Prime Set");
        assert_eq!(pending_en.offered[0].category, "set");

        let ru_line = "200.10 Script [Info]: Dialog::CreateOkCancel(description=Вы уверены, что хотите принять этот обмен? Вы предлагаете\\nПлатина x 30\\nи получите от RuBuyer следующее:\\nМерзкое Прицеливание x 2, title=)";
        let pending_ru = parse_eelog_trade_prompt(ru_line).expect("parse RU trade");
        assert_eq!(pending_ru.partner, "RuBuyer");
        assert_eq!(pending_ru.plat_offered, 30);
        assert_eq!(pending_ru.received[0].quantity, 2);

        let trades = vec![
            TradeRecordDto {
                id: 1,
                timestamp_unix: 1000,
                partner: pending_en.partner,
                classification: "sale".to_owned(),
                plat_received: pending_en.plat_received,
                plat_spent: 0,
                offered: pending_en.offered,
                received: Vec::new(),
                source: "eelog".to_owned(),
            },
            TradeRecordDto {
                id: 2,
                timestamp_unix: 2000,
                partner: pending_ru.partner,
                classification: "purchase".to_owned(),
                plat_received: 0,
                plat_spent: pending_ru.plat_offered,
                offered: Vec::new(),
                received: pending_ru.received,
                source: "eelog".to_owned(),
            },
        ];
        let stats = compute_analytics(&trades);
        assert_eq!(stats.total_trades, 2);
        assert_eq!(stats.plat_received, 75);
        assert_eq!(stats.plat_spent, 30);
        assert_eq!(stats.net_plat, 45);
        assert_eq!(stats.top_sales[0].name, "Frost Prime Set");
        assert_eq!(stats.top_partners[0].partner, "TennoTrader");
    }

    #[test]
    fn handles_wfm_v2_websocket_frames_live_orders_and_presence() {
        let mut st = MarketStore::new();
        let items = parse_catalog_json(SAMPLE_ITEMS_JSON).unwrap();
        st.merge_catalog(items, 1_700_000_000);

        apply_ws_frame(
            &mut st,
            r#"{"route":"@wfm|event/reports/online","payload":{"connections":53115,"authorizedUsers":29001}}"#,
            1_700_000_001,
        );
        assert_eq!(st.state.ws.online_connections, 53115);
        assert_eq!(st.state.ws.authorized_users, 29001);

        apply_ws_frame(&mut st, r#"{"route":"@wfm|cmd/subscribe/newOrders:ok","id":"sub"}"#, 1_700_000_002);
        assert!(st.state.ws.subscribed_orders);

        let auth_out = apply_ws_frame(&mut st, r#"{"route":"@wfm|cmd/auth/signIn:ok","id":"auth"}"#, 1_700_000_003);
        assert!(auth_out.just_authenticated);
        assert!(st.state.ws.authenticated);

        apply_ws_frame(
            &mut st,
            r#"{"route":"@wfm|event/status/set","payload":{"status":"ingame"}}"#,
            1_700_000_004,
        );
        assert_eq!(st.state.ws.user_status, "ingame");

        let order_out = apply_ws_frame(
            &mut st,
            r#"{"route":"@wfm|event/subscriptions/newOrder","payload":{"id":"ws1","type":"sell","platinum":11,"quantity":2,"perTrade":1,"rank":0,"visible":true,"updatedAt":"2026-12-11T19:49:11Z","itemId":"54ca39abe7798915c1c11e10","user":{"ingameName":"LiveSeller","status":"ingame","platform":"pc","locale":"ru","reputation":5}}}"#,
            1_700_000_005,
        );
        assert!(order_out.price_updated);
        assert_eq!(st.items[0].sell_min, Some(11));
        assert_eq!(st.state.priced_items, 1);
        assert_eq!(st.state.ws.events_received, 1);
        assert_eq!(st.live_events.len(), 1);
        assert_eq!(st.live_events[0].slug, "creeping_bullseye");
        assert_eq!(st.live_events[0].name_ru, "Мерзкое Прицеливание");
    }

    #[test]
    fn disk_cache_roundtrip_is_atomic() {
        let dir = std::env::temp_dir().join(format!("wf_market_test_{}", std::process::id()));
        let path = dir.join("market_cache.json");
        let items = parse_catalog_json(SAMPLE_ITEMS_JSON).unwrap();
        let cache = MarketDiskCache {
            platform: "pc".to_owned(),
            crossplay: true,
            catalog_updated_at_unix: 123456,
            items,
        };
        write_json_atomic(&path, &cache).expect("write cache");
        let loaded: MarketDiskCache =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.items.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

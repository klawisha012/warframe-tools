//! Universal Warframe Market REST API v2 price parser, rate-limited full-catalog scanner,
//! priority on-demand lookup, and atomic local disk cache.
//!
//! Uses official `https://api.warframe.market/v2` endpoints:
//! - `GET /v2/items` — full bilingual (RU + EN) catalog (~3990 items) in 1 request
//! - `GET /v2/orders/recent` — instant live price seed for currently active items in 1 request
//! - `GET /v2/orders/item/{slug}/top` — top 5 online/ingame sell & buy orders per item (~3 req/s)

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, USER_AGENT};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use wf_proto::{
    MarketItemDetailResponse, MarketItemPriceDto, MarketItemsResponse, MarketOrderDto,
    MarketScanRequest, MarketScanStateDto,
};

const WFM_API_BASE: &str = "https://api.warframe.market/v2";
/// Warframe Market recommends <= 3 req/s; 340 ms spacing (~2.94 req/s) avoids Cloudflare throttling.
const MIN_REQUEST_INTERVAL: Duration = Duration::from_millis(340);
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const CACHE_FLUSH_EVERY_N: usize = 25;
const MAX_RETRY_429: u32 = 3;
const CATALOG_TTL_SECS: u64 = 6 * 3600;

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

fn cache_file_path() -> PathBuf {
    if let Some(p) = std::env::var_os("WF_MARKET_CACHE_PATH") {
        return PathBuf::from(p);
    }
    crate::replay::local_data_root()
        .join("warframe-tools")
        .join("market_cache.json")
}

// ── Raw Warframe Market v2 wire types ───────────────────────────────────────────────────────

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
    reputation: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WfmOrderRaw {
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
    #[serde(default = "default_true")]
    visible: bool,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    item_id: String,
    user: WfmUserRaw,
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

// ── On-disk cache format ────────────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
struct MarketDiskCache {
    platform: String,
    crossplay: bool,
    catalog_updated_at_unix: u64,
    items: Vec<MarketItemPriceDto>,
}

// ── Pure parsing / aggregation helpers ──────────────────────────────────────────────────────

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

fn to_order_dto(raw: WfmOrderRaw) -> MarketOrderDto {
    MarketOrderDto {
        platinum: raw.platinum,
        quantity: raw.quantity,
        per_trade: raw.per_trade.max(1),
        rank: raw.rank,
        ingame_name: raw.user.ingame_name,
        status: raw.user.status,
        reputation: raw.user.reputation,
        updated_at: raw.updated_at,
    }
}

fn apply_top_orders_json(
    item: &mut MarketItemPriceDto,
    raw: &str,
    ts_unix: u64,
) -> Result<(), String> {
    let env: WfmEnvelope<WfmTopOrdersRaw> =
        serde_json::from_str(raw).map_err(|e| format!("parse top orders: {e}"))?;

    let mut sell: Vec<MarketOrderDto> = env
        .data
        .sell
        .into_iter()
        .filter(|o| o.visible && o.platinum > 0)
        .map(to_order_dto)
        .collect();
    sell.sort_by_key(|o| o.platinum);
    let sell_count = sell.len() as u32;
    sell.truncate(5);

    let mut buy: Vec<MarketOrderDto> = env
        .data
        .buy
        .into_iter()
        .filter(|o| o.visible && o.platinum > 0)
        .map(to_order_dto)
        .collect();
    buy.sort_by(|a, b| b.platinum.cmp(&a.platinum));
    let buy_count = buy.len() as u32;
    buy.truncate(5);

    item.sell_min = sell.first().map(|o| o.platinum);
    item.buy_max = buy.first().map(|o| o.platinum);
    item.spread = match (item.sell_min, item.buy_max) {
        (Some(s), Some(b)) => Some(s as i32 - b as i32),
        _ => None,
    };
    item.sell_count = sell_count;
    item.buy_count = buy_count;
    item.top_sell = sell;
    item.top_buy = buy;
    item.updated_at_unix = ts_unix;
    Ok(())
}

/// Seeds live prices from `GET /v2/orders/recent` across all matching catalog items in one shot.
fn apply_recent_orders_json(
    items: &mut [MarketItemPriceDto],
    raw: &str,
    ts_unix: u64,
) -> Result<usize, String> {
    let env: WfmEnvelope<Vec<WfmOrderRaw>> =
        serde_json::from_str(raw).map_err(|e| format!("parse /v2/orders/recent: {e}"))?;

    let mut by_item: HashMap<String, (Vec<MarketOrderDto>, Vec<MarketOrderDto>)> = HashMap::new();
    for o in env.data {
        if !o.visible || o.platinum == 0 || o.item_id.is_empty() {
            continue;
        }
        if o.user.status != "ingame" && o.user.status != "online" {
            continue;
        }
        let item_id = o.item_id.clone();
        let is_sell = o.order_type == "sell";
        let is_buy = o.order_type == "buy";
        if !is_sell && !is_buy {
            continue;
        }
        let dto = to_order_dto(o);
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
        sells.sort_by_key(|o| o.platinum);
        buys.sort_by(|a, b| b.platinum.cmp(&a.platinum));

        // Do not overwrite a richer fresh /top snapshot (< 10 min old) with a single recent order.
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
}

impl MarketStore {
    fn new() -> Self {
        Self {
            state: MarketScanStateDto::default(),
            items: Vec::new(),
            slug_index: HashMap::new(),
        }
    }

    fn rebuild_index(&mut self) {
        self.slug_index.clear();
        self.slug_index.reserve(self.items.len());
        let mut priced = 0usize;
        for (idx, it) in self.items.iter().enumerate() {
            self.slug_index.insert(it.slug.clone(), idx);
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

pub struct MarketRuntime {
    store: RwLock<MarketStore>,
    rate_gate: Mutex<Option<Instant>>,
    stop_flag: Arc<AtomicBool>,
    client: OnceLock<Client>,
}

impl MarketRuntime {
    pub fn global() -> &'static Self {
        static INSTANCE: OnceLock<MarketRuntime> = OnceLock::new();
        INSTANCE.get_or_init(|| MarketRuntime {
            store: RwLock::new(MarketStore::new()),
            rate_gate: Mutex::new(None),
            stop_flag: Arc::new(AtomicBool::new(false)),
            client: OnceLock::new(),
        })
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
        let path = cache_file_path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(cache) = serde_json::from_str::<MarketDiskCache>(&raw) else {
            return;
        };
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
        let _ = write_cache_atomic(&cache_file_path(), &snapshot);
    }

    pub fn current_state(&self) -> MarketScanStateDto {
        self.store
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .state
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

    /// Global 3 req/s rate limiter shared by background scanner and interactive lookups.
    fn acquire_rate_slot(&self, respect_stop: bool) -> bool {
        loop {
            if respect_stop && self.stop_flag.load(Ordering::Acquire) {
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

    fn build_headers(platform: &str, crossplay: bool) -> HeaderMap {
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
        h
    }

    fn get_wfm_json(
        &self,
        endpoint: &str,
        platform: &str,
        crossplay: bool,
        respect_stop: bool,
    ) -> Result<String, String> {
        let url = format!("{WFM_API_BASE}{endpoint}");
        let headers = Self::build_headers(platform, crossplay);
        let mut backoff_secs = 2u64;

        for attempt in 0..=MAX_RETRY_429 {
            if !self.acquire_rate_slot(respect_stop) {
                return Err("cancelled".to_owned());
            }
            let resp = self
                .http_client()
                .get(&url)
                .headers(headers.clone())
                .send()
                .map_err(|e| format!("HTTP {endpoint}: {e}"))?;

            let status = resp.status();
            if status == StatusCode::TOO_MANY_REQUESTS {
                {
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    st.state.rate_limited += 1;
                }
                if attempt == MAX_RETRY_429 {
                    return Err(format!("HTTP 429 rate-limited on {endpoint}"));
                }
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(backoff_secs)
                    .clamp(1, 20);
                backoff_secs = (backoff_secs * 2).min(16);
                for _ in 0..(retry_after * 10) {
                    if respect_stop && self.stop_flag.load(Ordering::Acquire) {
                        return Err("cancelled".to_owned());
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                continue;
            }
            if !status.is_success() {
                return Err(format!("HTTP {} on {endpoint}", status.as_u16()));
            }
            let text = resp
                .text()
                .map_err(|e| format!("read body {endpoint}: {e}"))?;
            {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.state.requests_ok += 1;
            }
            return Ok(text);
        }
        Err(format!("exhausted retries on {endpoint}"))
    }

    fn ensure_catalog(&self, force: bool, respect_stop: bool) -> Result<(), String> {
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
        let body = self.get_wfm_json("/items", &platform, crossplay, respect_stop)?;
        let fresh = parse_catalog_json(&body)?;
        let ts = now_unix();
        {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.merge_catalog(fresh, ts);
            st.state.status = format!(
                "Каталог загружен ({} предметов)",
                st.state.total_items
            );
        }
        Ok(())
    }

    /// Loads catalog (if needed) + fetches `GET /v2/orders/recent` to seed active prices in ~1–2 s.
    pub fn sync_catalog_and_recent(&self, req: MarketScanRequest) -> Result<MarketScanStateDto, String> {
        self.apply_platform_settings(&req);
        self.ensure_catalog(req.force_rescan.unwrap_or(false), false)?;

        let (platform, crossplay) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            (st.state.platform.clone(), st.state.crossplay)
        };
        let recent_body = self.get_wfm_json("/orders/recent", &platform, crossplay, false)?;
        let ts = now_unix();
        let seeded = {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            let n = apply_recent_orders_json(&mut st.items, &recent_body, ts)?;
            st.recount_priced();
            st.state.last_error = None;
            if !st.state.running {
                st.state.status = format!(
                    "Обновлено {n} свежих ордеров ({}/{} с ценой)",
                    st.state.priced_items, st.state.total_items
                );
            }
            n
        };
        let _ = seeded;
        self.save_cache_to_disk();
        Ok(self.current_state())
    }

    /// Priority lookup for a single item; fetches live `/v2/orders/item/{slug}/top` when requested.
    pub fn lookup_item(&self, slug: &str, live: bool) -> Result<MarketItemDetailResponse, String> {
        let slug = slug.trim();
        if slug.is_empty()
            || !slug
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("invalid item slug".to_owned());
        }

        let (cached, platform, crossplay) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            let found = st
                .slug_index
                .get(slug)
                .and_then(|&idx| st.items.get(idx))
                .cloned();
            (found, st.state.platform.clone(), st.state.crossplay)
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

        let endpoint = format!("/orders/item/{slug}/top");
        let body = self.get_wfm_json(&endpoint, &platform, crossplay, false)?;
        let ts = now_unix();
        apply_top_orders_json(&mut item, &body, ts)?;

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
        if let Err(e) = self.ensure_catalog(false, true) {
            self.finish_scan_error(e);
            return;
        }

        // Quick recent-order seed first so user sees fresh prices right away.
        let (platform, crossplay) = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            (st.state.platform.clone(), st.state.crossplay)
        };
        if let Ok(recent_body) = self.get_wfm_json("/orders/recent", &platform, crossplay, true) {
            let ts = now_unix();
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            if apply_recent_orders_json(&mut st.items, &recent_body, ts).is_ok() {
                st.recount_priced();
            }
        }

        // Order slugs: unpriced first, then oldest updated_at_unix (resume-friendly).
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
            let (platform, crossplay) = {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.state.current_slug = Some(slug.clone());
                st.state.status = format!(
                    "Парсинг {}/{} ({})",
                    i + 1,
                    total_queue,
                    slug
                );
                (st.state.platform.clone(), st.state.crossplay)
            };

            let endpoint = format!("/orders/item/{slug}/top");
            match self.get_wfm_json(&endpoint, &platform, crossplay, true) {
                Ok(body) => {
                    let ts = now_unix();
                    let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                    if let Some(&idx) = st.slug_index.get(&slug) {
                        if let Some(item) = st.items.get_mut(idx) {
                            if let Err(e) = apply_top_orders_json(item, &body, ts) {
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
}

fn write_cache_atomic(path: &Path, cache: &MarketDiskCache) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string(cache).map_err(|e| format!("serialize cache: {e}"))?;
    std::fs::write(&tmp, json).map_err(|e| format!("write tmp: {e}"))?;
    // Replace existing file reliably on Windows and POSIX.
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("rename cache: {e}"))?;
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

    const SAMPLE_TOP_JSON: &str = r#"{
      "apiVersion": "0.25.0",
      "data": {
        "sell": [
          {
            "type": "sell",
            "platinum": 12,
            "quantity": 3,
            "perTrade": 1,
            "rank": 0,
            "visible": true,
            "updatedAt": "2026-12-11T15:35:19Z",
            "itemId": "54ca39abe7798915c1c11e10",
            "user": { "ingameName": "SellerB", "status": "ingame", "reputation": 10 }
          },
          {
            "type": "sell",
            "platinum": 8,
            "quantity": 1,
            "perTrade": 1,
            "rank": 0,
            "visible": true,
            "updatedAt": "2026-12-11T15:30:00Z",
            "itemId": "54ca39abe7798915c1c11e10",
            "user": { "ingameName": "SellerA", "status": "online", "reputation": 2 }
          },
          {
            "type": "sell",
            "platinum": 1,
            "quantity": 1,
            "perTrade": 1,
            "visible": false,
            "updatedAt": "2026-12-11T15:00:00Z",
            "itemId": "54ca39abe7798915c1c11e10",
            "user": { "ingameName": "Hidden", "status": "ingame", "reputation": 0 }
          }
        ],
        "buy": [
          {
            "type": "buy",
            "platinum": 5,
            "quantity": 2,
            "perTrade": 1,
            "rank": 0,
            "visible": true,
            "updatedAt": "2026-12-11T15:20:00Z",
            "itemId": "54ca39abe7798915c1c11e10",
            "user": { "ingameName": "BuyerA", "status": "ingame", "reputation": 5 }
          }
        ]
      }
    }"#;

    const SAMPLE_RECENT_JSON: &str = r#"{
      "apiVersion": "0.25.0",
      "data": [
        {
          "type": "sell",
          "platinum": 30,
          "quantity": 1,
          "perTrade": 1,
          "visible": true,
          "updatedAt": "2026-12-11T18:00:00Z",
          "itemId": "54aae292e7798909064f1575",
          "user": { "ingameName": "PowerJony", "status": "ingame", "reputation": 8 }
        },
        {
          "type": "buy",
          "platinum": 18,
          "quantity": 1,
          "perTrade": 1,
          "visible": true,
          "updatedAt": "2026-12-11T18:01:00Z",
          "itemId": "54aae292e7798909064f1575",
          "user": { "ingameName": "OfflineGuy", "status": "offline", "reputation": 1 }
        }
      ]
    }"#;

    #[test]
    fn parses_v2_catalog_top_orders_recent_and_filters_bilingually() {
        let mut items = parse_catalog_json(SAMPLE_ITEMS_JSON).expect("parse catalog");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name_ru, "Мерзкое Прицеливание");
        assert_eq!(items[0].name_en, "Creeping Bullseye");
        assert_eq!(items[0].max_rank, Some(5));

        apply_top_orders_json(&mut items[0], SAMPLE_TOP_JSON, 1_700_000_000).expect("apply top");
        // Hidden (visible=false) order is ignored; lowest visible sell is 8, highest buy is 5.
        assert_eq!(items[0].sell_min, Some(8));
        assert_eq!(items[0].buy_max, Some(5));
        assert_eq!(items[0].spread, Some(3));
        assert_eq!(items[0].sell_count, 2);
        assert_eq!(items[0].top_sell[0].ingame_name, "SellerA");

        let seeded = apply_recent_orders_json(&mut items, SAMPLE_RECENT_JSON, 1_700_000_010)
            .expect("apply recent");
        assert_eq!(seeded, 1);
        assert_eq!(items[1].sell_min, Some(30));
        // Offline buyer in /orders/recent is excluded.
        assert_eq!(items[1].buy_max, None);

        // Russian substring search + tag filter + sell_desc sort.
        let (matched_ru, rows_ru) = filter_and_sort_items(
            &items,
            &MarketQuery {
                q: "прицел".to_owned(),
                tag: "mod".to_owned(),
                sort: "sell_desc".to_owned(),
                priced_only: true,
                limit: 50,
                offset: 0,
            },
        );
        assert_eq!(matched_ru, 1);
        assert_eq!(rows_ru[0].slug, "creeping_bullseye");
        assert!(rows_ru[0].top_sell.is_empty(), "list endpoint strips heavy order arrays");

        let (matched_all, rows_sorted) = filter_and_sort_items(
            &items,
            &MarketQuery {
                q: String::new(),
                tag: "all".to_owned(),
                sort: "sell_desc".to_owned(),
                priced_only: true,
                limit: 50,
                offset: 0,
            },
        );
        assert_eq!(matched_all, 2);
        assert_eq!(rows_sorted[0].slug, "secura_dual_cestra");
        assert_eq!(rows_sorted[1].slug, "creeping_bullseye");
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
        write_cache_atomic(&path, &cache).expect("write cache");
        let loaded: MarketDiskCache =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.items.len(), 2);
        assert_eq!(loaded.platform, "pc");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

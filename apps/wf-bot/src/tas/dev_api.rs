//! Full `wf-dev bench` & `reload` HTTP API for `warframe-tas.exe`.
//! Listens on `127.0.0.1:<port>` (`WF_TAS_PORT`, default `17845`).
//! Endpoints: `GET /ping`, `GET /state`, `GET /route`, `GET /world`, `GET /objects`,
//! `POST /raycast`, `GET|POST /screenshot`, `GET /ui/ocr`, `POST /mission/launch_vision`,
//! `GET|POST /tune`, `POST /tune/reset`, `POST /input`, `POST /ctrl`, `POST /run`,
//! `POST /cancel` (and `/run/cancel`), `GET /trace/*`, `POST /mission/arm`,
//! `GET /mission/ready`, `POST /reload`.

use crate::runtime::eelog as cinematics;

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wf_spatial::d3;

use crate::dev_proto::*;
use crate::runtime::input_lease::{global_input_lease, key_to_scancode, InputLeaseOwner};
use crate::tas::engine;
use crate::ui::capture::capture_screen_region;
use crate::ui::launcher_worker::{LauncherInput, StarChartLauncherWorker};
use crate::{aim, label, project, router, Shared, LIVE, LIVE_PLAYER};

pub const DEFAULT_TAS_PORT: u16 = 17845;
/// Windows: каталог владельца. Жёсткий путь на Linux превращается в относительный каталог в текущей
/// папке, поэтому там кадры лежат в общем каталоге данных (ADR 0029, D8).
#[cfg(windows)]
const OCR_LOG_DIR: &str = r"C:\Users\zwarder\Pictures\warframe-issues\ocr";
#[cfg(windows)]
fn ocr_log_dir() -> std::path::PathBuf {
    OCR_LOG_DIR.into()
}
#[cfg(not(windows))]
fn ocr_log_dir() -> std::path::PathBuf {
    ocr_log_dir_under(crate::replay::local_data_root())
}
/// `<root>/warframe-tools/ocr` — рядом с `runs.jsonl`, который ведёт `wf-dev`.
#[cfg(not(windows))]
fn ocr_log_dir_under(root: std::path::PathBuf) -> std::path::PathBuf {
    root.join("warframe-tools").join("ocr")
}
const OCR_MAX_RETAINED_CALLS: usize = 100;
const ESP_MAX_ITEMS: usize = 150;
static CANCEL_RUN: AtomicBool = AtomicBool::new(false);
static OCR_LOG_SEQ: AtomicU64 = AtomicU64::new(0);
static PRESET_TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static ESP_CONFIG: OnceLock<RwLock<EspConfigDto>> = OnceLock::new();
static ACTIVE_PRESET: OnceLock<RwLock<Option<String>>> = OnceLock::new();

fn esp_config() -> &'static RwLock<EspConfigDto> {
    ESP_CONFIG.get_or_init(|| RwLock::new(EspConfigDto::default()))
}

pub(crate) fn current_esp_config() -> EspConfigDto {
    esp_config().read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn try_current_esp_config() -> Option<EspConfigDto> {
    esp_config().try_read().ok().map(|g| g.clone())
}

pub(crate) fn set_esp_config(cfg: EspConfigDto) {
    *esp_config().write().unwrap_or_else(|e| e.into_inner()) = cfg;
}

pub(crate) fn toggle_esp_enabled() -> bool {
    let next = {
        let mut g = esp_config().write().unwrap_or_else(|e| e.into_inner());
        g.enabled = !g.enabled;
        g.enabled
    };
    crate::tas::persist_all_settings();
    next
}

pub(crate) fn cancel_all() {
    CANCEL_RUN.store(true, Ordering::Release);
    engine::set_enabled(false);
    crate::ui::portau_worker::PortauRuntime::global().cancel_if_running();
    crate::ui::mining_worker::MiningRuntime::global().cancel_if_running();
    crate::ui::chat_worker::ChatRuntime::global().cancel_if_running();
}

fn active_preset() -> &'static RwLock<Option<String>> {
    ACTIVE_PRESET.get_or_init(|| RwLock::new(None))
}

fn presets_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("WF_TAS_PRESETS_DIR") {
        return PathBuf::from(p);
    }
    PathBuf::from("config/presets")
}

pub fn configured_port() -> u16 {
    if let Some(p) = std::env::args()
        .skip_while(|a| a != "--port")
        .nth(1)
        .and_then(|v| v.parse().ok())
    {
        return p;
    }
    std::env::var("WF_TAS_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_TAS_PORT)
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    cinematics::start(shared.clone());
    crate::ui::portau_worker::PortauRuntime::global().start(shared.clone());
    crate::ui::mining_worker::MiningRuntime::global().start(shared.clone());
    crate::ui::chat_worker::ChatRuntime::global().start(shared.clone());
    std::thread::spawn(|| {
        let m = crate::ui::market_worker::MarketRuntime::global();
        m.load_cache_from_disk();
        m.start_ws();
    });
    std::thread::spawn(|| crate::ui::ocr_worker::PaddleOcrWorker::global().warmup());
    let port = configured_port();
    std::thread::spawn(move || {
        let listener = loop {
            match TcpListener::bind(("127.0.0.1", port)) {
                Ok(l) => break l,
                Err(e) => {
                    eprintln!("[wf-bot] dev_api bind 127.0.0.1:{port} failed: {e}; retrying...");
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        };
        for stream in listener.incoming().flatten() {
            let shared = shared.clone();
            std::thread::spawn(move || handle_client(stream, &shared, port));
        }
    });
}

fn handle_client(mut stream: TcpStream, shared: &RwLock<Shared>, port: u16) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if buf.len() > 64 * 1024 {
                    return;
                }
            }
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let raw_path = parts.next().unwrap_or("/");
    let (path, query_str) = raw_path.split_once('?').unwrap_or((raw_path, ""));
    let content_len: usize = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0)
        .min(2 * 1024 * 1024);

    while buf.len() < header_end + content_len {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    let body = String::from_utf8_lossy(&buf[header_end..buf.len().min(header_end + content_len)]).into_owned();

    let (status, resp_body) = route_request(method, path, query_str, &body, shared, port);
    let resp = format_http_response(status, &resp_body);
    let _ = stream.write_all(resp.as_bytes());
}

fn format_http_response(status: u16, resp_body: &str) -> String {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "ERR",
    };
    format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: application/json\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS, DELETE\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{resp_body}",
        resp_body.len()
    )
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn parse_query(q: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if !k.is_empty() {
                map.insert(percent_decode(k), percent_decode(v));
            }
        } else if !pair.is_empty() {
            map.insert(percent_decode(pair), "1".to_owned());
        }
    }
    map
}

fn route_request(method: &str, path: &str, query_str: &str, body: &str, shared: &RwLock<Shared>, port: u16) -> (u16, String) {
    let q = parse_query(query_str);
    match (method, path) {
        ("OPTIONS", _) => (204, String::new()),
        ("GET", "/ping") => {
            let s = shared.read().unwrap();
            let resp = PingResponse {
                ok: true,
                version: "wf-bot-0.2".to_owned(),
                port,
                pid: std::process::id(),
                attached: s.snapshot.is_some(),
                error: s.error.clone(),
            };
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/state") => {
            let resp = build_state(shared);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/route") => {
            let audit = q.get("audit").is_some_and(|v| v == "1" || v == "true");
            let resp = build_route(shared, audit);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/world") => {
            let resp = build_world(shared);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/objects") => {
            let resp = build_objects(shared, &q);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/esp") => {
            let resp = build_esp_frame(shared);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/esp/config") => {
            let cfg = esp_config().read().unwrap().clone();
            (200, serde_json::to_string(&cfg).unwrap())
        }
        ("POST", "/esp/config") => match apply_esp_config_patch(body) {
            Ok(cfg) => {
                crate::tas::persist_all_settings();
                (200, serde_json::to_string(&cfg).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"{e}"}}"#)),
        },
        ("GET", "/presets") => {
            let resp = list_presets_in(&presets_dir());
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/presets/save") => match serde_json::from_str::<PresetNameRequest>(body) {
            Ok(req) => match save_preset_in(&presets_dir(), &req.name) {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (400, format!(r#"{{"error":"{e}"}}"#)),
            },
            Err(e) => (400, format!(r#"{{"error":"invalid preset json: {e}"}}"#)),
        },
        ("POST", "/presets/load") => match serde_json::from_str::<PresetNameRequest>(body) {
            Ok(req) => match load_preset_in(&presets_dir(), &req.name) {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (400, format!(r#"{{"error":"{e}"}}"#)),
            },
            Err(e) => (400, format!(r#"{{"error":"invalid preset json: {e}"}}"#)),
        },
        ("POST", "/presets/delete") => match serde_json::from_str::<PresetNameRequest>(body) {
            Ok(req) => match delete_preset_in(&presets_dir(), &req.name) {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (400, format!(r#"{{"error":"{e}"}}"#)),
            },
            Err(e) => (400, format!(r#"{{"error":"invalid preset json: {e}"}}"#)),
        },
        ("GET", "/abilities") => {
            let resp = AbilitiesResponse {
                config: crate::tas::abilities_store::current_config(),
                state: crate::tas::abilities_store::latest_state(),
            };
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/abilities") => handle_post_abilities(body),
        ("DELETE", "/abilities/profile") => handle_delete_ability_profile(&q),
        ("GET", "/portau") => {
            let st = crate::ui::portau_worker::PortauRuntime::global().current_state();
            (200, serde_json::to_string(&st).unwrap())
        }
        ("POST", "/portau/mode") => match serde_json::from_str::<PortauModeRequest>(body) {
            Ok(req) => {
                let st = crate::ui::portau_worker::PortauRuntime::global().set_mode(req.mode);
                (200, serde_json::to_string(&st).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"invalid portau mode json: {e}"}}"#)),
        },
        ("POST", "/portau/rescan") => {
            let st = crate::ui::portau_worker::PortauRuntime::global().request_rescan();
            (200, serde_json::to_string(&st).unwrap())
        }
        ("POST", "/portau/override") => {
            match serde_json::from_str::<PortauOverrideRequest>(body) {
                Ok(req) => {
                    let st = crate::ui::portau_worker::PortauRuntime::global().apply_override(req);
                    (200, serde_json::to_string(&st).unwrap())
                }
                Err(e) => (400, format!(r#"{{"error":"invalid portau override json: {e}"}}"#)),
            }
        }
        ("POST", "/portau/debug_frame") => {
            match crate::ui::portau_worker::PortauRuntime::global()
                .save_debug_frame(shared, &ocr_log_dir())
            {
                Ok(st) => (200, serde_json::to_string(&st).unwrap()),
                Err(e) => (500, format!(r#"{{"error":"{e}"}}"#)),
            }
        }
        ("GET", "/mining") => {
            let st = crate::ui::mining_worker::MiningRuntime::global().current_state();
            (200, serde_json::to_string(&st).unwrap())
        }
        ("GET", "/mining/debug") => {
            let lines = crate::ui::mining_worker::MiningRuntime::global().debug_log();
            (200, serde_json::to_string(&lines).unwrap())
        }
        ("POST", "/mining/enabled") => match serde_json::from_str::<MiningToggleRequest>(body) {
            Ok(req) => {
                let st = crate::ui::mining_worker::MiningRuntime::global().set_enabled(req.enabled);
                (200, serde_json::to_string(&st).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"invalid mining toggle json: {e}"}}"#)),
        },
        ("GET", "/chat") => {
            let st = crate::ui::chat_worker::ChatRuntime::global().current_state();
            (200, serde_json::to_string(&st).unwrap())
        }
        ("GET", "/chat/feed") => {
            let feed = crate::ui::chat_worker::ChatRuntime::global().read_feed(shared);
            (200, serde_json::to_string(&feed).unwrap())
        }
        ("POST", "/chat/config") => match serde_json::from_str::<ChatConfigRequest>(body) {
            Ok(req) => match crate::ui::chat_worker::ChatRuntime::global().update_config(req) {
                Ok(st) => (200, serde_json::to_string(&st).unwrap()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            },
            Err(e) => (
                400,
                serde_json::json!({ "error": format!("invalid chat config json: {e}") })
                    .to_string(),
            ),
        },
        ("POST", "/chat/send") => {
            let req = if body.trim().is_empty() {
                ChatSendRequest::default()
            } else {
                match serde_json::from_str::<ChatSendRequest>(body) {
                    Ok(r) => r,
                    Err(e) => {
                        return (
                            400,
                            serde_json::json!({ "error": format!("invalid chat send json: {e}") })
                                .to_string(),
                        );
                    }
                }
            };
            match crate::ui::chat_worker::ChatRuntime::global().send_now(shared, req) {
                Ok(st) => (200, serde_json::to_string(&st).unwrap()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            }
        }
        ("GET", "/market/status") => {
            let st = crate::ui::market_worker::MarketRuntime::global().current_state();
            (200, serde_json::to_string(&st).unwrap())
        }
        ("GET", "/market/items") => {
            let query = crate::ui::market_worker::MarketQuery {
                q: q.get("q").cloned().unwrap_or_default(),
                tag: q.get("tag").cloned().unwrap_or_else(|| "all".to_owned()),
                sort: q
                    .get("sort")
                    .cloned()
                    .unwrap_or_else(|| "sell_desc".to_owned()),
                priced_only: q
                    .get("priced_only")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")),
                limit: q
                    .get("limit")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(50),
                offset: q
                    .get("offset")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0),
            };
            let resp = crate::ui::market_worker::MarketRuntime::global().query_items(&query);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/market/item") => {
            let slug = q.get("slug").map(String::as_str).unwrap_or("");
            let live = q
                .get("live")
                .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false"));
            match crate::ui::market_worker::MarketRuntime::global().lookup_item(slug, live) {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            }
        }
        ("POST", "/market/sync") => {
            let req = if body.trim().is_empty() {
                MarketScanRequest::default()
            } else {
                match serde_json::from_str::<MarketScanRequest>(body) {
                    Ok(r) => r,
                    Err(e) => {
                        return (
                            400,
                            serde_json::json!({ "error": format!("invalid market sync json: {e}") })
                                .to_string(),
                        );
                    }
                }
            };
            match crate::ui::market_worker::MarketRuntime::global().sync_catalog_and_recent(req) {
                Ok(st) => (200, serde_json::to_string(&st).unwrap()),
                Err(e) => (502, serde_json::json!({ "error": e }).to_string()),
            }
        }
        ("POST", "/market/scan/start") => {
            let req = if body.trim().is_empty() {
                MarketScanRequest::default()
            } else {
                match serde_json::from_str::<MarketScanRequest>(body) {
                    Ok(r) => r,
                    Err(e) => {
                        return (
                            400,
                            serde_json::json!({ "error": format!("invalid market scan json: {e}") })
                                .to_string(),
                        );
                    }
                }
            };
            let st = crate::ui::market_worker::MarketRuntime::global().start_full_scan(req);
            (200, serde_json::to_string(&st).unwrap())
        }
        ("POST", "/market/scan/stop") => {
            let st = crate::ui::market_worker::MarketRuntime::global().stop_scan();
            (200, serde_json::to_string(&st).unwrap())
        }
        ("GET", "/market/account") => {
            let acc = crate::ui::market_worker::MarketRuntime::global().current_account();
            (200, serde_json::to_string(&acc).unwrap())
        }
        ("POST", "/market/auth/login") => match serde_json::from_str::<MarketLoginRequest>(body) {
            Ok(req) => match crate::ui::market_worker::MarketRuntime::global().login(req) {
                Ok(acc) => (200, serde_json::to_string(&acc).unwrap()),
                Err(e) => (401, serde_json::json!({ "error": e }).to_string()),
            },
            Err(e) => (400, serde_json::json!({ "error": format!("invalid login json: {e}") }).to_string()),
        },
        ("POST", "/market/auth/logout") => {
            let acc = crate::ui::market_worker::MarketRuntime::global().logout();
            (200, serde_json::to_string(&acc).unwrap())
        }
        ("GET", "/market/orders") => {
            match crate::ui::market_worker::MarketRuntime::global().fetch_my_orders() {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (502, serde_json::json!({ "error": e }).to_string()),
            }
        }
        ("POST", "/market/orders") => match serde_json::from_str::<MarketCreateOrderRequest>(body) {
            Ok(req) => match crate::ui::market_worker::MarketRuntime::global().create_order(req) {
                Ok(()) => (200, r#"{"ok":true}"#.to_owned()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            },
            Err(e) => (400, serde_json::json!({ "error": format!("invalid order json: {e}") }).to_string()),
        },
        ("POST", "/market/orders/update") => {
            match serde_json::from_str::<MarketUpdateOrderRequest>(body) {
                Ok(req) => match crate::ui::market_worker::MarketRuntime::global().update_order(req)
                {
                    Ok(()) => (200, r#"{"ok":true}"#.to_owned()),
                    Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
                },
                Err(e) => (400, serde_json::json!({ "error": format!("invalid update json: {e}") }).to_string()),
            }
        }
        ("POST", "/market/orders/close") => {
            match serde_json::from_str::<MarketCloseOrderRequest>(body) {
                Ok(req) => match crate::ui::market_worker::MarketRuntime::global()
                    .close_order(&req.id, req.quantity)
                {
                    Ok(()) => (200, r#"{"ok":true}"#.to_owned()),
                    Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
                },
                Err(e) => (400, serde_json::json!({ "error": format!("invalid close json: {e}") }).to_string()),
            }
        }
        ("POST", "/market/orders/delete") => {
            match serde_json::from_str::<MarketDeleteOrderRequest>(body) {
                Ok(req) => match crate::ui::market_worker::MarketRuntime::global()
                    .delete_order(&req.id)
                {
                    Ok(()) => (200, r#"{"ok":true}"#.to_owned()),
                    Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
                },
                Err(e) => (400, serde_json::json!({ "error": format!("invalid delete json: {e}") }).to_string()),
            }
        }
        ("POST", "/market/orders/visibility_all") => {
            match serde_json::from_str::<MarketBulkVisibilityRequest>(body) {
                Ok(req) => match crate::ui::market_worker::MarketRuntime::global()
                    .set_all_orders_visibility(req.visible)
                {
                    Ok(changed) => (200, serde_json::json!({ "ok": true, "changed": changed }).to_string()),
                    Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
                },
                Err(e) => (400, serde_json::json!({ "error": format!("invalid visibility json: {e}") }).to_string()),
            }
        }
        ("POST", "/market/orders/delete_all") => {
            match crate::ui::market_worker::MarketRuntime::global().delete_all_orders() {
                Ok(deleted) => (200, serde_json::json!({ "ok": true, "deleted": deleted }).to_string()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            }
        }
        ("POST", "/market/orders/reprice/start") => {
            match crate::ui::market_worker::MarketRuntime::global().start_bulk_reprice() {
                Ok(st) => (200, serde_json::to_string(&st).unwrap()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            }
        }
        ("POST", "/market/orders/reprice/stop") => {
            let st = crate::ui::market_worker::MarketRuntime::global().stop_bulk_reprice();
            (200, serde_json::to_string(&st).unwrap())
        }
        ("GET", "/market/analytics") => {
            let resp = crate::ui::market_worker::MarketRuntime::global().get_analytics();
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/market/trades") => match serde_json::from_str::<ManualTradeRequest>(body) {
            Ok(req) => match crate::ui::market_worker::MarketRuntime::global().add_manual_trade(req)
            {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            },
            Err(e) => (400, serde_json::json!({ "error": format!("invalid trade json: {e}") }).to_string()),
        },
        ("DELETE", "/market/trades") => {
            let id = q.get("id").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let resp = crate::ui::market_worker::MarketRuntime::global().delete_trade(id);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/market/ws/feed") => {
            let resp = crate::ui::market_worker::MarketRuntime::global().live_feed();
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/market/ws/status") => match serde_json::from_str::<MarketWsStatusRequest>(body) {
            Ok(req) => match crate::ui::market_worker::MarketRuntime::global()
                .set_ws_status(&req.status)
            {
                Ok(ws) => (200, serde_json::to_string(&ws).unwrap()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            },
            Err(e) => (400, serde_json::json!({ "error": format!("invalid ws status json: {e}") }).to_string()),
        },
        ("POST", "/market/ws/reconnect") => {
            let ws = crate::ui::market_worker::MarketRuntime::global().reconnect_ws();
            (200, serde_json::to_string(&ws).unwrap())
        }
        ("GET", "/market/inventory") => {
            let inv_q = crate::ui::inventory_worker::InventoryQuery {
                category: q.get("category").cloned().unwrap_or_else(|| "parts".to_owned()),
                q: q.get("q").cloned().unwrap_or_default(),
                sort: q.get("sort").cloned().unwrap_or_else(|| "plat".to_owned()),
                desc: q.get("desc").map(String::as_str) != Some("0"),
                vaulted: q.get("vaulted").cloned().unwrap_or_else(|| "all".to_owned()),
                listed: q.get("listed").cloned().unwrap_or_else(|| "all".to_owned()),
                min_plat: q
                    .get("min_plat")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0),
                complete_only: q
                    .get("complete_only")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")),
                limit: q
                    .get("limit")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(100),
                offset: q
                    .get("offset")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0),
            };
            let resp = crate::ui::inventory_worker::InventoryRuntime::global().query_inventory(&inv_q);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/market/inventory/reload") => {
            let rt = crate::ui::inventory_worker::InventoryRuntime::global();
            rt.reload_if_needed(true);
            let resp = rt.query_inventory(&crate::ui::inventory_worker::InventoryQuery {
                category: "parts".to_owned(),
                sort: "plat".to_owned(),
                desc: true,
                limit: 100,
                ..Default::default()
            });
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/market/relics") => {
            let tier = q.get("tier").map(String::as_str).unwrap_or("all");
            let search = q.get("q").map(String::as_str).unwrap_or("");
            let sort = q.get("sort").map(String::as_str).unwrap_or("plat");
            let desc = q.get("desc").map(String::as_str) != Some("0");
            let owned_only = q.get("owned").map(String::as_str) != Some("0");
            let vaulted = q.get("vaulted").map(String::as_str).unwrap_or("all");
            let limit = q
                .get("limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(80);
            let resp = crate::ui::inventory_worker::InventoryRuntime::global().query_relics(
                tier, search, sort, desc, owned_only, vaulted, limit,
            );
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/market/foundry") => {
            let category = q.get("category").map(String::as_str).unwrap_or("all");
            let status = q.get("status").map(String::as_str).unwrap_or("all");
            let search = q.get("q").map(String::as_str).unwrap_or("");
            let limit = q
                .get("limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(100);
            let resp = crate::ui::inventory_worker::InventoryRuntime::global()
                .query_foundry(category, status, search, limit);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/market/rivens") => {
            let filter = q.get("filter").map(String::as_str).unwrap_or("all");
            let search = q.get("q").map(String::as_str).unwrap_or("");
            let resp = crate::ui::inventory_worker::InventoryRuntime::global()
                .query_rivens(filter, search);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/market/mastery") => {
            let category = q.get("category").map(String::as_str).unwrap_or("all");
            let search = q.get("q").map(String::as_str).unwrap_or("");
            let limit = q
                .get("limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(100);
            let resp = crate::ui::inventory_worker::InventoryRuntime::global()
                .query_mastery(category, search, limit);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/market/world") => {
            let force = q
                .get("force")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let resp = crate::ui::inventory_worker::InventoryRuntime::global()
                .query_world_timers(force);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/raycast") => match serde_json::from_str::<RaycastRequest>(body) {
            Ok(req) => (200, serde_json::to_string(&execute_raycast(&req)).unwrap()),
            Err(e) => (400, format!(r#"{{"error":"invalid raycast json: {e}"}}"#)),
        },
        ("GET" | "POST", "/screenshot") => match execute_screenshot(shared, &q) {
            Ok(r) => (200, serde_json::to_string(&r).unwrap()),
            Err(e) => (500, format!(r#"{{"error":"{e}"}}"#)),
        },
        ("GET", "/ui/ocr") => match execute_ui_ocr(shared, "ui_ocr") {
            Ok(boxes) => (200, serde_json::to_string(&boxes).unwrap()),
            Err(e) => (500, format!(r#"{{"error":"{e}"}}"#)),
        },
        ("POST", "/mission/launch_vision") => match execute_launch_vision(shared, body) {
            Ok(detail) => (200, serde_json::to_string(&InputResponse { ok: true, detail }).unwrap()),
            Err(e) => (400, serde_json::to_string(&InputResponse { ok: false, detail: e }).unwrap()),
        },
        ("GET", "/tune") => {
            let resp = build_tune_map();
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/tune") => match apply_tune_patch(body) {
            Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
            Err(e) => (400, format!(r#"{{"error":"{e}"}}"#)),
        },
        ("POST", "/tune/reset") => {
            let policy = {
                let mut cfg = engine::CONFIG.lock().unwrap();
                cfg.abilities = wf_autopilot::abilities::AbilityBuildParams::default_const();
                cfg.locomotion = wf_proto::LocomotionPolicy::default_const();
                cfg.locomotion
            };
            if let Err(e) = engine::save_default_tas_toml(&policy) {
                return (500, format!(r#"{{"error":"save config/tas.toml failed: {e}"}}"#));
            }
            (200, serde_json::to_string(&build_tune_map()).unwrap())
        }
        ("POST", "/ctrl") => match serde_json::from_str::<CtrlRequest>(body) {
            Ok(req) => {
                apply_ctrl(&req);
                crate::tas::persist_all_settings();
                let resp = build_state(shared);
                (200, serde_json::to_string(&resp).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"invalid ctrl json: {e}"}}"#)),
        },
        ("POST", "/input") => match serde_json::from_str::<InputRequest>(body) {
            Ok(req) => match execute_input(shared, &req) {
                Ok(r) => (200, serde_json::to_string(&r).unwrap()),
                Err(e) => (400, serde_json::to_string(&InputResponse { ok: false, detail: e }).unwrap()),
            },
            Err(e) => (400, format!(r#"{{"error":"invalid input json: {e}"}}"#)),
        },
        ("GET", "/keybinds") => {
            let kb = engine::current_keybinds();
            (200, serde_json::to_string(&kb).unwrap())
        }
        ("POST", "/keybinds") => match serde_json::from_str::<serde_json::Value>(body) {
            Ok(serde_json::Value::Object(map)) => match engine::apply_keybinds_patch(&map) {
                Ok(kb) => (200, serde_json::to_string(&kb).unwrap()),
                Err(e) => (400, serde_json::json!({ "error": e }).to_string()),
            },
            Ok(_) => (400, r#"{"error":"keybinds patch must be a JSON object"}"#.to_owned()),
            Err(e) => (400, serde_json::json!({ "error": format!("invalid keybinds json: {e}") }).to_string()),
        },
        ("POST", "/keybinds/reset") => match engine::reset_keybinds() {
            Ok(kb) => (200, serde_json::to_string(&kb).unwrap()),
            Err(e) => (500, serde_json::json!({ "error": e }).to_string()),
        },
        ("POST", "/keybinds/capture") => match serde_json::from_str::<serde_json::Value>(body) {
            Ok(v) => {
                let active = v.get("active").and_then(|b| b.as_bool()).unwrap_or(false);
                engine::set_hotkey_capture_active(active);
                (200, serde_json::json!({ "ok": true, "active": active }).to_string())
            }
            Err(e) => (400, serde_json::json!({ "error": format!("invalid capture json: {e}") }).to_string()),
        },
        ("POST", "/cancel") | ("POST", "/run/cancel") => {
            cancel_all();
            (200, r#"{"ok":true,"detail":"cancelled"}"#.to_owned())
        }
        ("POST", "/trace/start") => {
            let keep = q.get("keep").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                || q.get("clear").is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"));
            if !keep {
                engine::clear_trace();
            }
            engine::TRACE_RECORDING.store(true, Ordering::Release);
            (200, r#"{"ok":true,"recording":true}"#.to_owned())
        }
        ("POST", "/trace/stop") => {
            engine::TRACE_RECORDING.store(false, Ordering::Release);
            (200, r#"{"ok":true,"recording":false}"#.to_owned())
        }
        ("GET", "/trace/report") => {
            let counters = engine::TELEMETRY.read().unwrap().counters;
            let resp = build_trace_report(counters);
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/trace/summary") => {
            let resp = build_trace_summary();
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("GET", "/trace/events") => {
            let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(50);
            let kind_filter = q.get("kind").map(String::as_str);
            let mut events = build_trace_events();
            if let Some(kf) = kind_filter {
                events.retain(|e| e.kind == kf);
            }
            events.truncate(limit);
            (200, serde_json::to_string(&events).unwrap())
        }
        ("GET", "/trace/samples") => {
            let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(200);
            let event_req = q.get("event").and_then(|v| v.parse::<u64>().ok());
            let ts_req = q.get("ts").and_then(|v| v.parse::<u64>().ok());
            let requested_center = if let Some(ts) = ts_req {
                Some(ts)
            } else if let Some(ev_id) = event_req {
                build_trace_events().into_iter().find(|e| e.id == ev_id).map(|e| e.ts_ms)
            } else {
                None
            };

            let samples = engine::TRACE_SAMPLES.lock().unwrap();
            let total_samples = samples.len();
            let (center_ts_ms, items) = if let Some(center_ts) = requested_center {
                let window_s = q
                    .get("window")
                    .and_then(|v| v.trim_end_matches('s').parse::<f32>().ok())
                    .unwrap_or(4.0)
                    .clamp(0.1, 300.0);
                let half_ms = ((window_s * 500.0).round() as u64).max(1);
                let lo = center_ts.saturating_sub(half_ms);
                let hi = center_ts.saturating_add(half_ms);
                let mut filtered: Vec<TraceSample> = samples
                    .iter()
                    .filter(|s| s.ts_ms >= lo && s.ts_ms <= hi)
                    .cloned()
                    .collect();
                if filtered.len() > limit {
                    if limit == 0 {
                        filtered.clear();
                    } else {
                        let center_idx = filtered
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, s)| s.ts_ms.abs_diff(center_ts))
                            .map_or(0, |(i, _)| i);
                        let start = center_idx.saturating_sub(limit / 2).min(filtered.len() - limit);
                        filtered = filtered[start..start + limit].to_vec();
                    }
                }
                (Some(center_ts), filtered)
            } else if event_req.is_some() {
                (None, Vec::new())
            } else {
                let start = total_samples.saturating_sub(limit);
                (samples.last().map(|s| s.ts_ms), samples[start..].to_vec())
            };
            let resp = TraceSamplesResponse {
                total_samples,
                center_ts_ms,
                items,
            };
            (200, serde_json::to_string(&resp).unwrap())
        }
        ("POST", "/run") => match serde_json::from_str::<RunRequest>(body) {
            Ok(req) => {
                let resp = execute_run(shared, &req);
                (200, serde_json::to_string(&resp).unwrap())
            }
            Err(e) => (400, format!(r#"{{"error":"invalid run json: {e}"}}"#)),
        },
        ("POST", "/mission/arm") => {
            let pid = shared.read().unwrap().snapshot.as_ref().map_or(0, |s| s.pid);
            cinematics::arm(pid);
            (200, r#"{"ok":true}"#.to_owned())
        }
        ("GET", "/mission/ready") => (
            200,
            if cinematics::ready() { "true" } else { "false" }.to_owned(),
        ),
        ("POST", "/reload") => {
            let req = serde_json::from_str::<ReloadRequest>(body)
                .unwrap_or(ReloadRequest { build: false });
            match execute_reload(&req, port) {
                Ok(resp) => (200, serde_json::to_string(&resp).unwrap()),
                Err(e) => (500, format!(r#"{{"error":"{e}"}}"#)),
            }
        }
        _ => (404, format!(r#"{{"error":"unknown endpoint {method} {path}"}}"#)),
    }
}

fn apply_ctrl(req: &CtrlRequest) {
    {
        let mut cfg = engine::CONFIG.lock().unwrap();
        if let Some(w) = req.walk {
            cfg.on = w;
        }
        if let Some(a) = req.aim {
            cfg.combat_on = a;
            if !a {
                cfg.auto_aim = false;
                cfg.autofire = false;
            } else if !cfg.auto_aim && !cfg.autofire {
                cfg.auto_aim = true;
            }
        }
        if let Some(aa) = req.auto_aim {
            cfg.auto_aim = aa;
        }
        if let Some(wo) = req.weakpoint_only {
            cfg.weakpoint_only = wo;
        }
        if let Some(vo) = req.visible_only {
            cfg.visible_only = vo;
        }
        if let Some(sm) = req.aim_smoothness {
            if sm.is_finite() {
                cfg.aim_smoothness = sm.clamp(0.0, 1.0);
            }
        }
        if let Some(fov) = req.aim_fov_deg {
            if fov.is_finite() {
                cfg.aim_fov_deg = fov.clamp(0.0, 360.0);
            }
        }
        if let Some(range) = req.combat_range_m {
            if range.is_finite() {
                let r = range.clamp(0.0, 500.0);
                cfg.combat_range_m = r;
                cfg.loadout.primary.range_m = r;
                cfg.loadout.secondary.range_m = r;
            }
        }
        if let Some(ai) = req.auto_incarnon {
            cfg.auto_incarnon = ai;
        }
        if let Some(ads) = req.auto_ads {
            cfg.auto_ads = ads;
        }
        if let Some(af) = req.autofire {
            cfg.autofire = af;
        }
        if let Some(p) = req.allow_primary {
            cfg.loadout.allow_primary = p;
        }
        if let Some(s) = req.allow_secondary {
            cfg.loadout.allow_secondary = s;
        }
        if let Some(m) = req.allow_melee {
            cfg.loadout.allow_melee = m;
        }
        if let Some(v) = req.abcurves_aim {
            cfg.abcurves.enabled = v;
        }
        if let Some(v) = req.abcurves_renderer {
            cfg.abcurves.renderer = v;
        }
        if let Some(v) = req.abcurves_human_start {
            cfg.abcurves.human_start = v;
        }
        if let Some(v) = req.abcurves_time_scale {
            if v.is_finite() {
                cfg.abcurves.time_scale = v.clamp(0.25, 3.0);
            }
        }
        if let Some(v) = req.abcurves_rad_per_count {
            if v.is_finite() {
                cfg.abcurves.rad_per_count = if v > 0.0 { v.clamp(0.00005, 0.02) } else { 0.0 };
            }
        }
        if let Some(v) = req.abcurves_seed {
            cfg.abcurves.seed = v;
        }
        if let Some(v) = req.abcurves_renderer_seed {
            cfg.abcurves.renderer_seed = v;
        }
        if let Some(v) = req.abcurves_reanchor_ms {
            cfg.abcurves.reanchor_ms = v.clamp(50, 2000);
        }
        if let Some(ref prof) = req.profile {
            if let Some(parsed) = engine::parse_profile(prof) {
                cfg.profile = parsed;
            }
        }
    }
    if req.walk == Some(false) {
        engine::release_all();
    }
    if let Some(ref sc) = req.scenario {
        let mut cfg = engine::CONFIG.lock().unwrap();
        cfg.director_enabled = !sc.trim().eq_ignore_ascii_case("off");
    }
    if let Some(ab) = req.abilities {
        if let Err(e) = crate::tas::abilities_store::set_enabled(ab) {
            eprintln!("[wf-bot] /ctrl set abilities={ab} failed: {e}");
        }
    }
}

fn build_state(shared: &RwLock<Shared>) -> StateResponse {
    let s = shared.read().unwrap();
    let snap = s.snapshot.as_ref();
    let cfg = engine::CONFIG.lock().unwrap().clone();
    let tel = engine::TELEMETRY.read().unwrap().clone();

    let player = LIVE_PLAYER
        .read()
        .unwrap()
        .or_else(|| snap.map(|x| x.player))
        .unwrap_or([0.0; 3]);
    let matrix = LIVE
        .read()
        .unwrap()
        .or_else(|| snap.map(|x| x.matrix));
    let (cam_forward, cam_right) = matrix
        .and_then(|m| wf_autopilot::tas_arbiter::camera_basis_from_matrix(&m))
        .map_or((None, None), |b| (Some(b.fwd_xz), Some(b.right_xz)));

    let (pid, focused, hidden, rect, objects, enemies, objectives, exits) = match snap {
        Some(sn) => (
            sn.pid,
            aim::game_focused(sn.pid),
            sn.hidden,
            sn.rect,
            sn.objects.len(),
            sn.objects.iter().filter(|o| o.categories.iter().any(|c| c == "enemies")).count(),
            sn.objects.iter().filter(|o| o.categories.iter().any(|c| c == "objectives")).count(),
            sn.objects.iter().filter(|o| o.categories.iter().any(|c| c == "exit_pad") || o.kind == "ExitMarkerInfo").count(),
        ),
        None => (0, false, true, [0; 4], 0, 0, 0, 0),
    };

    let coll_shapes = router::COLLISION.read().unwrap().as_ref().map_or(0, |g| g.shapes());
    let view_shapes = router::GEOM.read().unwrap().as_ref().map_or(0, |g| g.shapes());

    StateResponse {
        attached: snap.is_some(),
        error: s.error.clone(),
        pid,
        focused,
        hidden,
        rect,
        player,
        speed: tel.cur_speed,
        vy: tel.vy,
        grounded: tel.grounded,
        cam_forward,
        cam_right,
        radar_on: true,
        aim_on: cfg.auto_aim || cfg.autofire,
        auto_aim_on: cfg.auto_aim,
        weakpoint_only: cfg.weakpoint_only,
        visible_only: cfg.visible_only,
        aim_smoothness: cfg.aim_smoothness,
        aim_fov_deg: cfg.aim_fov_deg,
        combat_range_m: cfg.combat_range_m,
        auto_incarnon: cfg.auto_incarnon,
        auto_ads: cfg.auto_ads,
        autofire_on: cfg.autofire,
        loadout: LoadoutPolicyDto {
            primary: cfg.loadout.allow_primary,
            secondary: cfg.loadout.allow_secondary,
            melee: cfg.loadout.allow_melee,
        },
        abcurves: AbCurvesConfigDto {
            enabled: cfg.abcurves.enabled,
            renderer: cfg.abcurves.renderer,
            human_start: cfg.abcurves.human_start,
            time_scale: cfg.abcurves.time_scale,
            rad_per_count: cfg.abcurves.rad_per_count,
            seed: cfg.abcurves.seed,
            renderer_seed: cfg.abcurves.renderer_seed,
            reanchor_ms: cfg.abcurves.reanchor_ms,
        },
        scenario: ScenarioInfo {
            mode: if cfg.director_enabled {
                "MissionDirector".to_owned()
            } else {
                "Выкл".to_owned()
            },
            active: (!tel.phase.is_empty()).then(|| tel.phase.clone()),
            switched_from: None,
            phase: tel.phase.clone(),
        },
        walk: WalkInfo {
            on: cfg.on,
            sprint: true,
            parkour: true,
            action: tel.action_name.clone(),
            status: tel.status.clone(),
            backtracking: tel.backtracking,
            deadend_attempts: 0,
            stuck_ms: 0,
            bj_clear: tel.min_clearance,
            roll_clear: tel.min_clearance,
            ceil_ok: tel.ceil_ok,
            ceil_above: !tel.ceil_ok,
            wall_ahead_air: false,
            close_block: tel.min_clearance < 0.45,
            aligned: tel.goal_angle_deg.abs() <= 15.0,
            aiming: tel.camera_owner == wf_autopilot::CameraOwner::CombatFreeFrame,
            stop_dist: tel.stop_dist,
            stop_dy: tel.goal.map_or(0.0, |g| g[1] - player[1]),
            keys: tel.keys_wasd_shift,
            bj_reject: tel.last_bj_reject.clone(),
            aim_reject: String::new(),
            sector_id: tel.tile_id.clone(),
            goal_angle_deg: tel.goal_angle_deg,
            leg_idx: tel.leg_idx,
            arc_ok: tel.min_clearance > 0.05,
            cam_vel: tel.cam_vel,
            cam_accel: tel.cam_accel,
        },
        route: RouteSummary {
            stops: usize::from(tel.goal.is_some()),
            unreachable: 0,
            total_m: tel.stop_dist,
            first_m: tel.stop_dist,
            jumps: tel.macro_jumps.iter().filter(|&&j| j).count(),
            objective: tel.goal.is_some(),
            mark_visited: false,
            label: Some(engine::profile_label(cfg.profile).to_owned()),
            mode: if tel.skill_state.is_empty() {
                format!("{:?}", tel.mode)
            } else {
                tel.skill_state.clone()
            },
            generation: tel.route_gen,
            rebuild_reason: tel.route_rebuild_reason.clone(),
            wall_clips: 0,
        },
        counters: tel.counters,
        counts: WorldCounts {
            objects,
            enemies,
            objectives,
            exits,
            coll_shapes,
            view_shapes,
        },
        trace_recording: engine::TRACE_RECORDING.load(Ordering::Relaxed),
        trace_events: engine::TRACE_SAMPLES.lock().unwrap().len(),
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
        mpc_ms: tel.mpc_ms,
        eval_branches: tel.eval_branches,
        topology: format!("{:?}", tel.topology),
        min_clearance: tel.min_clearance,
        flick_state: format!("{:?}", tel.flick_state),
        active_replay_id: tel.active_replay_id.clone(),
        locomotion: LocomotionStateDto {
            policy: cfg.locomotion,
            detected_frame: tel.detected_frame,
            effective_frame: cfg.locomotion.effective_frame(tel.detected_frame),
            active_vehicle: tel.active_vehicle,
            active_family: if tel.active_family.is_empty() {
                "UniversalParkour".to_owned()
            } else {
                tel.active_family.clone()
            },
        },
        active_worker: tel.active_worker,
        input_lease: global_input_lease().lock().unwrap().current_owner(),
        guard_verdict: tel.guard_verdict.clone(),
        transition_state: tel.transition_state,
        abilities: crate::tas::abilities_store::latest_state(),
        completed_waves: crate::runtime::eelog::latest_state().completed_waves,
        endless_prompt_open: engine::LIVE_ENDLESS_PROMPT_OPEN.load(Ordering::Relaxed)
            || crate::runtime::eelog::latest_state().endless_prompt_open,
    }
}

#[cfg(windows)]
fn execute_reload(req: &ReloadRequest, port: u16) -> Result<ReloadResponse, String> {
    use std::os::windows::process::CommandExt;
    crate::tas::persist_all_settings();
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe_str = exe.to_string_lossy().replace('\'', "''");
    let pid = std::process::id();
    let workdir = exe
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let build_step = if req.build && !workdir.is_empty() {
        format!("Set-Location '{workdir}'; cargo build --release --bin wf-bot | Out-Null; ")
    } else {
        String::new()
    };
    let exe_dir = exe
        .parent()
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let headless = std::env::args().any(|a| a == "--headless");
    let mut launch_args: Vec<String> = Vec::new();
    if port != DEFAULT_TAS_PORT {
        launch_args.push(format!("'--port','{port}'"));
    }
    if headless {
        launch_args.push("'--headless'".to_owned());
    }
    let args_clause = if launch_args.is_empty() {
        String::new()
    } else {
        format!("-ArgumentList @({}) ", launch_args.join(","))
    };
    let window_clause = if headless { " -WindowStyle Hidden" } else { "" };
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 150; {build_step}Start-Process -FilePath '{exe_str}' {args_clause}-WorkingDirectory '{exe_dir}'{window_clause}"
    );
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("spawn reload helper: {e}"))?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(120));
        engine::request_shutdown();
    });
    Ok(ReloadResponse {
        ok: true,
        detail: if req.build {
            "rebuilding wf-bot and relaunching".into()
        } else {
            "relaunching wf-bot".into()
        },
    })
}

/// POSIX `sh` body of the Linux reload helper: wait for PID `pid` to exit, optionally rebuild,
/// then replace the helper with the new daemon (cwd `exe_dir`, output appended to
/// `<exe_dir>/wf-bot.log`). Every interpolated path is single-quoted (`'` -> `'\''`).
#[cfg(target_os = "linux")]
fn reload_script(
    pid: u32,
    exe: &str,
    exe_dir: &str,
    workdir: &str,
    build: bool,
    port: u16,
    headless: bool,
) -> String {
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let log = format!("{exe_dir}/wf-bot.log");
    // Own statement: a failed build (or `cd`) must not stop the relaunch, as on Windows.
    let build_step = if build && !workdir.is_empty() {
        format!(
            "cd {} && cargo build --release --bin wf-bot >> {} 2>&1;\n",
            q(workdir),
            q(&log)
        )
    } else {
        String::new()
    };
    let port_arg = if port != DEFAULT_TAS_PORT {
        format!(" --port {}", q(&port.to_string()))
    } else {
        String::new()
    };
    let headless_arg = if headless { " --headless" } else { "" };
    // shortcut: `kill -0` still sees a zombie PID (parent that never reaps), read
    // /proc/<pid>/stat for state Z if the daemon is ever launched by such a parent.
    format!(
        // Зомби (родитель не вызвал wait) считается завершённым: `kill -0` видит его как живого, и хелпер
        // ждал бы вечно, если демона породил процесс без reaper.
        "state() {{ sed -E 's/^.*\\) ([A-Z]) .*/\\1/' /proc/{pid}/stat 2>/dev/null; }}; while [ \"$(state)\" != Z ] && [ -d /proc/{pid} ]; do sleep 0.05; done; sleep 0.15;\n\
         {build_step}\
         cd {} && exec {}{port_arg}{headless_arg} >> {} 2>&1 < /dev/null\n",
        q(exe_dir),
        q(exe),
        q(&log)
    )
}

#[cfg(target_os = "linux")]
fn execute_reload(req: &ReloadRequest, port: u16) -> Result<ReloadResponse, String> {
    use std::os::unix::process::CommandExt;
    crate::tas::persist_all_settings();
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe_str = exe.to_string_lossy();
    let exe_dir = exe
        .parent()
        .map(|p| p.to_string_lossy())
        .unwrap_or_default();
    let workdir = exe
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy())
        .unwrap_or_default();
    let headless = std::env::args().any(|a| a == "--headless");
    let script = reload_script(
        std::process::id(),
        &exe_str,
        &exe_dir,
        &workdir,
        req.build,
        port,
        headless,
    );
    // Own process group + null stdio: the helper outlives this daemon and keeps inheriting the
    // user's graphical session from its environment.
    std::process::Command::new("sh")
        .args(["-c", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("spawn reload helper: {e}"))?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(120));
        engine::request_shutdown();
    });
    Ok(ReloadResponse {
        ok: true,
        detail: if req.build {
            "rebuilding wf-bot and relaunching".into()
        } else {
            "relaunching wf-bot".into()
        },
    })
}

fn execute_run(shared: &RwLock<Shared>, req: &RunRequest) -> RunResponse {
    CANCEL_RUN.store(false, Ordering::Release);
    engine::clear_trace();
    engine::set_run_mission(req.mission.clone());
    engine::TRACE_RECORDING.store(true, Ordering::Release);

    apply_ctrl(&CtrlRequest {
        walk: Some(true),
        aim: req.aim,
        auto_aim: req.auto_aim,
        weakpoint_only: req.weakpoint_only,
        visible_only: req.visible_only,
        aim_smoothness: req.aim_smoothness,
        aim_fov_deg: req.aim_fov_deg,
        combat_range_m: req.combat_range_m,
        auto_incarnon: req.auto_incarnon,
        auto_ads: req.auto_ads,
        autofire: req.autofire,
        allow_primary: req.allow_primary,
        allow_secondary: req.allow_secondary,
        allow_melee: req.allow_melee,
        abcurves_aim: req.abcurves_aim,
        abcurves_renderer: req.abcurves_renderer,
        abcurves_human_start: req.abcurves_human_start,
        abcurves_time_scale: req.abcurves_time_scale,
        abcurves_rad_per_count: req.abcurves_rad_per_count,
        abcurves_seed: req.abcurves_seed,
        abcurves_renderer_seed: req.abcurves_renderer_seed,
        abcurves_reanchor_ms: req.abcurves_reanchor_ms,
        scenario: req.scenario.clone(),
        profile: req.profile.clone(),
        ..CtrlRequest::default()
    });

    let start = Instant::now();
    let max_dur = Duration::from_secs_f32(req.duration_s.clamp(1.0, 600.0));
    let start_counters = engine::TELEMETRY.read().unwrap().counters;
    let mut anchor_pos = LIVE_PLAYER.read().unwrap().unwrap_or([0.0; 3]);
    let mut anchor_at = Instant::now();
    let mut room_anchor_pos = anchor_pos;
    let mut room_anchor_at = Instant::now();
    let mut lost_snap_since: Option<Instant> = None;

    let mut stop_reason = loop {
        std::thread::sleep(Duration::from_millis(50));
        if CANCEL_RUN.load(Ordering::Acquire) {
            break "cancelled".to_owned();
        }
        if start.elapsed() >= max_dur {
            break "timeout".to_owned();
        }
        if start.elapsed() > Duration::from_secs(5) {
            if let Some(outcome) = cinematics::finish_since(start) {
                break match outcome {
                    cinematics::MissionOutcome::Succeeded(_) => "mission_complete".to_owned(),
                    cinematics::MissionOutcome::Failed => "mission_failed".to_owned(),
                };
            }
        }
        let snap = shared.read().unwrap().snapshot.clone();
        if snap.is_none() {
            if lost_snap_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1200)
                && start.elapsed() > Duration::from_secs(5)
            {
                break "mission_complete".to_owned();
            }
            continue;
        }
        lost_snap_since = None;
        let focused = snap.as_ref().is_some_and(|s| !s.hidden && aim::game_focused(s.pid));
        if !focused && start.elapsed() > Duration::from_millis(1200) {
            break "focus_lost".to_owned();
        }
        if engine::planner_panicked() {
            break "planner_panic".to_owned();
        }
        if !engine::is_active() {
            break "stopped_manually".to_owned();
        }
        let cur_pos = LIVE_PLAYER.read().unwrap().unwrap_or(anchor_pos);
        if d3(cur_pos, anchor_pos) >= 3.0 {
            anchor_pos = cur_pos;
            anchor_at = Instant::now();
        } else if anchor_at.elapsed() >= Duration::from_secs(60) {
            break "stuck_timeout".to_owned();
        }
        let room_dxz = (cur_pos[0] - room_anchor_pos[0]).hypot(cur_pos[2] - room_anchor_pos[2]);
        if room_dxz >= 12.0 {
            room_anchor_pos = cur_pos;
            room_anchor_at = Instant::now();
        } else if room_anchor_at.elapsed() >= Duration::from_secs(60) {
            let is_hold_phase = engine::TELEMETRY.read().unwrap().hold_zone_exempt_stuck;
            if !is_hold_phase {
                break "stuck_timeout".to_owned();
            }
            room_anchor_at = Instant::now();
        }
    };

    engine::set_enabled(false);
    engine::TRACE_RECORDING.store(false, Ordering::Release);
    // Wait up to 300 ms for planner thread to flush & finalize ReplayWriter before updating meta.json.
    for _ in 0..15 {
        if engine::TELEMETRY.read().unwrap().active_replay_id.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let elapsed_s = start.elapsed().as_secs_f64();
    let end_counters = engine::TELEMETRY.read().unwrap().counters;
    let delta_counters = end_counters.delta(start_counters);
    let report = build_trace_report(delta_counters);

    let finish = cinematics::finish_since(start);
    let gameplay_s = match finish {
        Some(cinematics::MissionOutcome::Succeeded(seconds)) => seconds.or(Some(elapsed_s)),
        Some(cinematics::MissionOutcome::Failed) => {
            stop_reason = "mission_failed".to_owned();
            None
        }
        None => {
            if req.require_mission_success && stop_reason == "mission_complete" {
                stop_reason = "snapshot_lost".to_owned();
                None
            } else {
                (stop_reason == "mission_complete").then_some(elapsed_s)
            }
        }
    };

    let replay_id = engine::current_or_last_replay_id();
    if let Some(ref rid) = replay_id {
        // Wait up to 500 ms for AsyncReplayWriter::FinishRun to finalize meta.json before patching it.
        let store = crate::replay::ReplayStore::default_store();
        let meta_path = store.root().join(rid).join("meta.json");
        for _ in 0..25 {
            if let Ok(raw) = std::fs::read_to_string(&meta_path) {
                if raw.contains("\"finalized\": true") {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let phase_refs: Vec<&str> = report.phases.iter().map(|p| p.phase.as_str()).collect();
        let anom = crate::replay::is_anomaly_run(&stop_reason, &phase_refs);
        if let Err(e) = store.update_meta(rid, |m| {
            m.stop_reason = stop_reason.clone();
            if let Some(ref mission) = req.mission {
                m.mission = mission.clone();
            }
            m.gameplay_s = gameplay_s;
            m.git_rev = crate::replay::current_git_rev();
            m.anomaly = anom;
            m.avg_speed = report.avg_speed;
            m.stuck_s = report.stuck_s;
            m.wall_hits = report.counters.wall_hits as u32;
        }) {
            eprintln!("[wf-bot] update_meta('{rid}') failed: {e}");
        }
    }
    engine::set_run_mission(None);

    RunResponse {
        stop_reason,
        report,
        gameplay_s,
        elapsed_s,
        replay_id,
    }
}

fn pct_f32(vals: &mut [f32], p: f32) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let idx = ((vals.len() - 1) as f32 * p).round() as usize;
    vals[idx.min(vals.len() - 1)]
}

fn build_trace_report(counters: WalkCounters) -> TraceReport {
    let samples = engine::TRACE_SAMPLES.lock().unwrap().clone();
    if samples.is_empty() {
        return TraceReport { counters, ..TraceReport::default() };
    }
    let duration_s = samples.last().map_or(0.0, |s| s.t_s);
    let mut dist = 0.0f32;
    let mut max_speed = 0.0f32;
    let mut grounded_n = 0usize;
    let mut no_route_n = 0usize;
    let mut stuck_s = 0.0f32;
    let mut backtrack_s = 0.0f32;
    let mut aiming_s = 0.0f32;
    let mut close_block_s = 0.0f32;
    let mut no_route_s = 0.0f32;
    let mut slow_s = 0.0f32;
    let mut kneel_s = 0.0f32;
    let mut phase_acc: Vec<PhaseSummary> = Vec::new();
    let mut tile_acc: Vec<(String, f32, f32, usize, usize)> = Vec::new();
    let mut route_rebuilds = 0u64;

    for w in samples.windows(2) {
        let dt = (w[1].t_s - w[0].t_s).clamp(0.0, 0.5);
        let step_d = d3(w[0].player, w[1].player);
        let step_d_clean = if step_d < 20.0 { step_d } else { 0.0 };
        dist += step_d_clean;
        max_speed = max_speed.max(w[1].speed);
        if w[1].grounded {
            grounded_n += 1;
        }
        if !w[1].has_route {
            no_route_n += 1;
            no_route_s += dt;
        }
        if w[1].stuck {
            stuck_s += dt;
        }
        if w[1].backtracking {
            backtrack_s += dt;
        }
        if w[1].aiming {
            aiming_s += dt;
        }
        if w[1].close_block {
            close_block_s += dt;
        }
        if w[1].speed < 4.0 {
            slow_s += dt;
        }
        if w[1].phase == "Захват: захватить [X]" {
            kneel_s += dt;
        }
        if w[1].route_gen != w[0].route_gen {
            route_rebuilds += 1;
        }
        if !w[1].phase.is_empty() {
            if let Some(last) = phase_acc.last_mut().filter(|p| p.phase == w[1].phase) {
                last.duration_s += dt;
                last.distance_m += step_d_clean;
            } else {
                phase_acc.push(PhaseSummary {
                    phase: w[1].phase.clone(),
                    duration_s: dt,
                    distance_m: step_d_clean,
                    ..PhaseSummary::default()
                });
            }
        }
        if !w[1].sector_id.is_empty() {
            if let Some(last) = tile_acc.last_mut().filter(|t| t.0 == w[1].sector_id) {
                last.1 += dt;
                last.2 += step_d_clean;
                last.3 += usize::from(w[1].grounded);
                last.4 += 1;
            } else {
                tile_acc.push((w[1].sector_id.clone(), dt, step_d_clean, usize::from(w[1].grounded), 1));
            }
        }
    }
    for p in &mut phase_acc {
        p.avg_speed = if p.duration_s > 0.05 { p.distance_m / p.duration_s } else { 0.0 };
    }
    let sectors: Vec<SectorSpeed> = tile_acc
        .into_iter()
        .map(|(sector_id, d, m, g, n)| SectorSpeed {
            sector_id,
            duration_s: d,
            distance_m: m,
            avg_speed: if d > 0.05 { m / d } else { 0.0 },
            grounded_pct: 100.0 * g as f32 / n.max(1) as f32,
        })
        .collect();

    // Reuse canonical Stall Hotspot analyzer from `replay.rs` (zero duplicate logic, ADR-0015).
    let synthetic_frames: Vec<crate::replay::DecisionFrame> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| crate::replay::DecisionFrame {
            idx: i as u32,
            t_ms: (s.t_s * 1000.0).round() as u32,
            ts_ms: s.ts_ms,
            player: s.player,
            speed: s.speed,
            grounded: s.grounded,
            action: s.action.clone(),
            phase: s.phase.clone(),
            sector_id: s.sector_id.clone(),
            stuck: s.stuck,
            close_block: s.close_block,
            aiming: s.aiming,
            bj_reject: s.bj_reject.clone(),
            aim_reject: s.aim_reject.clone(),
            cam_vel: s.cam_vel,
            cam_accel: s.cam_accel,
            ..Default::default()
        })
        .collect();
    let analyzed = crate::replay::analyze_frames(&synthetic_frames, &[]);
    let hotspots: Vec<Hotspot> = analyzed
        .hotspots
        .iter()
        .map(|h| Hotspot {
            pos: h.pos,
            lost_s: h.lost_s,
            dominant_reason: h.dominant_reason.clone(),
            ts_start_ms: h.ts_start_ms,
            ts_end_ms: h.ts_end_ms,
            t_start_s: h.t_start_s,
            t_end_s: h.t_end_s,
            sector_id: h.sector_id.clone(),
            phase: h.phase.clone(),
            top_action: h.top_action.clone(),
            top_reject: h.top_reject.clone(),
        })
        .collect();
    let mut counters = counters;
    counters.wall_hits = counters.wall_hits.max(analyzed.wall_hits as u64);
    counters.stuck_events = counters.stuck_events.max(hotspots.len() as u64);
    let stuck_s = analyzed.stuck_s.max(stuck_s);

    let n = samples.len().max(1) as f32;
    let avg_speed = if duration_s > 0.05 { dist / duration_s } else { 0.0 };
    let net_dur = (duration_s - kneel_s).max(0.05);
    let net_speed = dist / net_dur;
    TraceReport {
        recording: engine::TRACE_RECORDING.load(Ordering::Relaxed),
        duration_s,
        samples: samples.len(),
        distance_m: dist,
        avg_speed,
        max_speed,
        grounded_pct: 100.0 * grounded_n as f32 / n,
        no_route_pct: 100.0 * no_route_n as f32 / n,
        stuck_s,
        backtrack_s,
        counters,
        phases: phase_acc,
        time_loss: TimeLossBreakdown {
            aiming_s,
            close_block_s,
            backtrack_s,
            no_route_s,
            slow_s,
            route_refreshes: route_rebuilds,
        },
        hotspots,
        events_by_kind: BTreeMap::new(),
        recent_events: Vec::new(),
        net_speed,
        kneel_s,
        cutscene_s: 0.0,
        sectors,
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
    }
}

fn build_trace_summary() -> TraceSummaryResponse {
    let samples = engine::TRACE_SAMPLES.lock().unwrap().clone();
    if samples.is_empty() {
        return TraceSummaryResponse::default();
    }
    let duration_s = samples.last().map_or(0.0, |s| s.t_s);
    let mut buckets = [0.0f32; 5];
    let mut actions_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut bj_rejects_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut aim_rejects_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut rebuild_reasons_map: BTreeMap<String, usize> = BTreeMap::new();
    let mut slow_map: BTreeMap<String, f32> = BTreeMap::new();
    let mut speed_sum = 0.0f32;
    let mut slow_s = 0.0f32;
    let mut aiming_s = 0.0f32;
    let mut close_block_s = 0.0f32;
    let mut route_rebuilds = 0usize;
    let mut wall_clips_seen = 0usize;
    let mut prev_wall_clip = false;
    let mut cam_vels: Vec<f32> = Vec::with_capacity(samples.len());
    let mut cam_accels: Vec<f32> = Vec::with_capacity(samples.len());

    for s in &samples {
        if !s.bj_reject.is_empty() {
            *bj_rejects_map.entry(s.bj_reject.clone()).or_default() += 1;
        }
        if !s.aim_reject.is_empty() {
            *aim_rejects_map.entry(s.aim_reject.clone()).or_default() += 1;
        }
        // Only count real live close-block/arc-clip frames; rejected alternative candidates
        // (`bj_reject == "wall_clip"`) mean MPC avoided the wall rather than clipping it.
        let is_wall_clip = s.close_block && (!s.arc_ok || s.speed < 2.0);
        if is_wall_clip && !prev_wall_clip {
            wall_clips_seen += 1;
        }
        prev_wall_clip = is_wall_clip;
    }

    for w in samples.windows(2) {
        let dt = (w[1].t_s - w[0].t_s).clamp(0.0, 0.5);
        let sp = w[1].speed;
        speed_sum += sp;
        let b = if sp < 4.0 {
            0
        } else if sp < 9.0 {
            1
        } else if sp < 15.0 {
            2
        } else if sp < 22.0 {
            3
        } else {
            4
        };
        buckets[b] += dt;
        if sp < 4.0 {
            slow_s += dt;
            let reason = if !w[1].has_route {
                "no_route".to_owned()
            } else if w[1].aiming {
                "aiming".to_owned()
            } else if w[1].close_block {
                "close_block".to_owned()
            } else if w[1].backtracking {
                "backtrack".to_owned()
            } else if w[1].stuck {
                "stuck".to_owned()
            } else if !w[1].bj_reject.is_empty() {
                format!("bj:{}", w[1].bj_reject)
            } else if !w[1].action.is_empty() {
                w[1].action.clone()
            } else {
                "other".to_owned()
            };
            *slow_map.entry(reason).or_default() += dt;
        }
        if w[1].aiming {
            aiming_s += dt;
        }
        if w[1].close_block {
            close_block_s += dt;
        }
        if w[1].route_gen != w[0].route_gen {
            route_rebuilds += 1;
            let reason = if w[1].phase != w[0].phase {
                "phase_switch".to_owned()
            } else if !w[0].has_route && w[1].has_route {
                "route_recovered".to_owned()
            } else if w[1].route_mode != w[0].route_mode && !w[1].route_mode.is_empty() {
                format!("mode:{}", w[1].route_mode)
            } else if !w[1].route_mode.is_empty() {
                w[1].route_mode.clone()
            } else {
                "route_gen_change".to_owned()
            };
            *rebuild_reasons_map.entry(reason).or_default() += 1;
        }
        cam_vels.push(w[1].cam_vel.abs());
        cam_accels.push(w[1].cam_accel.abs());
        *actions_map.entry(w[1].action.clone()).or_default() += 1;
    }
    let mut actions: Vec<(String, usize)> = actions_map.into_iter().collect();
    actions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut bj_rejects: Vec<(String, usize)> = bj_rejects_map.into_iter().collect();
    bj_rejects.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut aim_rejects: Vec<(String, usize)> = aim_rejects_map.into_iter().collect();
    aim_rejects.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut rebuild_reasons: Vec<(String, usize)> = rebuild_reasons_map.into_iter().collect();
    rebuild_reasons.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut slow_breakdown: Vec<(String, f32)> = slow_map.into_iter().collect();
    slow_breakdown.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let cam_vel_p50 = pct_f32(&mut cam_vels, 0.50);
    let cam_vel_p95 = pct_f32(&mut cam_vels, 0.95);
    let cam_accel_p50 = pct_f32(&mut cam_accels, 0.50);
    let cam_accel_p95 = pct_f32(&mut cam_accels, 0.95);
    let cam_accel_max = cam_accels.iter().copied().fold(0.0f32, f32::max);
    TraceSummaryResponse {
        samples: samples.len(),
        duration_s,
        avg_speed: speed_sum / samples.len().max(1) as f32,
        slow_pct: if duration_s > 0.05 { 100.0 * slow_s / duration_s } else { 0.0 },
        bj_rejects,
        aim_rejects,
        actions,
        rebuild_reasons,
        slow_breakdown,
        speed_buckets_s: buckets,
        cam_vel_p50,
        cam_vel_p95,
        cam_accel_p50,
        cam_accel_p95,
        cam_accel_max,
        route_rebuilds,
        wall_clips_seen,
        aiming_s,
        close_block_s,
        hud_waypoint: wf_mem::latest_hud_waypoint_telemetry(),
    }
}

// ── Leased /input execution (ADR-0022: InputLeaseOwner::DevApiOrLauncher) ────────────────────────

struct LeaseGuard(InputLeaseOwner);
impl Drop for LeaseGuard {
    fn drop(&mut self) {
        if let Ok(mut lease) = global_input_lease().lock() {
            lease.release(self.0);
        }
    }
}

fn execute_input(shared: &RwLock<Shared>, req: &InputRequest) -> Result<InputResponse, String> {
    let acquired = global_input_lease()
        .lock()
        .unwrap()
        .acquire(InputLeaseOwner::DevApiOrLauncher, Duration::from_secs(5));
    if !acquired {
        return Err("input lease занят более приоритетным владельцем".into());
    }
    let _guard = LeaseGuard(InputLeaseOwner::DevApiOrLauncher);
    execute_input_leased(shared, req)
}

fn execute_input_leased(shared: &RwLock<Shared>, req: &InputRequest) -> Result<InputResponse, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    if snap.hidden || !aim::game_focused(snap.pid) {
        return Err("окно Warframe не в фокусе — ввод заблокирован".into());
    }
    let [ox, oy, w, h] = snap.rect;
    let owner = InputLeaseOwner::DevApiOrLauncher;
    match req {
        InputRequest::Key { key, hold_ms } => {
            let scan = key_to_scancode(key).ok_or_else(|| format!("неизвестная клавиша: '{key}'"))?;
            let hold = (*hold_ms).clamp(35, 3000);
            if !global_input_lease().lock().unwrap().send_key(owner, scan, true) {
                return Err("input lease потерян при нажатии клавиши".into());
            }
            std::thread::sleep(Duration::from_millis(hold));
            let _ = global_input_lease().lock().unwrap().send_key(owner, scan, false);
            Ok(InputResponse { ok: true, detail: format!("key {key} ({hold}ms)") })
        }
        InputRequest::Move { nx, ny } => {
            let x = ox + (nx.clamp(0.0, 1.0) * w as f32).round() as i32;
            let y = oy + (ny.clamp(0.0, 1.0) * h as f32).round() as i32;
            if !global_input_lease().lock().unwrap().set_cursor_pos(owner, x, y) {
                return Err("input lease потерян при перемещении курсора".into());
            }
            Ok(InputResponse { ok: true, detail: format!("move ({x},{y})") })
        }
        InputRequest::MoveRel { dx, dy, count, interval_ms } => {
            let count = (*count).clamp(1, 10_000);
            let interval_ms = (*interval_ms).min(1_000);
            for _ in 0..count {
                if !global_input_lease().lock().unwrap().send_mouse_move_rel(owner, *dx, *dy) {
                    return Err("input lease потерян при относительном перемещении мыши".into());
                }
                if interval_ms > 0 {
                    std::thread::sleep(Duration::from_millis(interval_ms));
                }
            }
            Ok(InputResponse { ok: true, detail: format!("moverel ({dx},{dy}) x{count}") })
        }
        InputRequest::Click { nx, ny, right, double } => {
            let x = ox + (nx.clamp(0.0, 1.0) * w as f32).round() as i32;
            let y = oy + (ny.clamp(0.0, 1.0) * h as f32).round() as i32;
            if !global_input_lease().lock().unwrap().set_cursor_pos(owner, x, y) {
                return Err("input lease потерян перед кликом".into());
            }
            std::thread::sleep(Duration::from_millis(80));
            let left = !*right;
            let clicks = if *double { 2 } else { 1 };
            for c in 0..clicks {
                if !global_input_lease().lock().unwrap().send_mouse_btn(owner, left, true) {
                    return Err("input lease потерян при клике".into());
                }
                std::thread::sleep(Duration::from_millis(45));
                let _ = global_input_lease().lock().unwrap().send_mouse_btn(owner, left, false);
                if c + 1 < clicks {
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
            Ok(InputResponse { ok: true, detail: format!("click ({x},{y})") })
        }
        InputRequest::Type { text } => {
            for ch in text.encode_utf16() {
                if !global_input_lease().lock().unwrap().send_unicode_char(owner, ch) {
                    return Err("input lease потерян при вводе текста".into());
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Ok(InputResponse { ok: true, detail: format!("typed {} chars", text.chars().count()) })
        }
    }
}

// ── Diagnostic parity handlers (ADR-0015) ────────────────────────────────────────────────────────

fn pt_aabb_dist(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let mut d2 = 0.0f32;
    for k in 0..3 {
        let v = if p[k] < lo[k] {
            lo[k] - p[k]
        } else if p[k] > hi[k] {
            p[k] - hi[k]
        } else {
            0.0
        };
        d2 += v * v;
    }
    d2.sqrt()
}

/// Direct 3D route clipping & clearance audit over `Static World Collision` (`Geometry`) and
/// solid `DynamicObstacle`s (zero `Navigation Mesh` dependency).
fn audit_route_3d(
    pts: &[[f32; 3]],
    coll: Option<&wf_spatial::physx::Geometry>,
    dynamics: &[wf_spatial::physx::DynamicObstacle],
    fallback_clearance: f32,
) -> RouteAuditDto {
    let mut wall_clips = Vec::new();
    let mut checked = 0usize;
    let solid_dyn: Vec<&wf_spatial::physx::DynamicObstacle> = dynamics
        .iter()
        .filter(|d| d.kind != wf_spatial::physx::DynamicObstacleKind::DoorLeaf)
        .collect();

    if coll.is_some() || !solid_dyn.is_empty() {
        for (seg_idx, w) in pts.windows(2).enumerate() {
            checked += 1;
            let a = [w[0][0], w[0][1] + 0.9, w[0][2]];
            let b = [w[1][0], w[1][1] + 0.9, w[1][2]];
            let mut best_t: Option<f32> = coll
                .and_then(|g| g.raycast(a, b))
                .filter(|&t| t > 0.02 && t < 0.98);
            for d in &solid_dyn {
                if let Some(t) = wf_autopilot::physics::seg_aabb_hit(a, b, d.lo, d.hi)
                    .filter(|&t| t > 0.02 && t < 0.98)
                {
                    best_t = Some(best_t.map_or(t, |cur| cur.min(t)));
                }
            }
            if let Some(t) = best_t {
                let hit_pos = [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ];
                wall_clips.push(RouteWallClip {
                    seg_idx,
                    from: w[0],
                    to: w[1],
                    hit_t: t,
                    hit_pos,
                });
            }
        }
    }

    let (min_clearance_m, avg_clearance_m) = if !pts.is_empty() && (coll.is_some() || !solid_dyn.is_empty()) {
        let mut min_c = f32::MAX;
        let mut sum_c = 0.0f32;
        for &p in pts {
            let sample = [p[0], p[1] + 0.9, p[2]];
            let mut c = coll.map_or(5.0f32, |g| g.point_distance(sample, 5.0));
            for d in &solid_dyn {
                c = c.min(pt_aabb_dist(sample, d.lo, d.hi));
            }
            min_c = min_c.min(c);
            sum_c += c;
        }
        (Some(min_c), Some(sum_c / pts.len() as f32))
    } else {
        (Some(fallback_clearance), Some(fallback_clearance))
    };

    RouteAuditDto {
        checked_segments: checked,
        wall_clips,
        min_clearance_m,
        avg_clearance_m,
    }
}

fn build_route(shared: &RwLock<Shared>, audit: bool) -> RouteResponse {
    let st = build_state(shared);
    let tel = engine::TELEMETRY.read().unwrap().clone();
    let pts = if tel.macro_route.len() >= 2 {
        tel.macro_route.clone()
    } else {
        tel.trajectory.clone()
    };
    let mut jumps = if tel.macro_route.len() >= 2 && !tel.macro_jumps.is_empty() {
        tel.macro_jumps.clone()
    } else {
        Vec::new()
    };
    jumps.resize(pts.len(), false);
    let stops = tel.goal.into_iter().collect();

    let audit_dto = if audit {
        let coll = router::COLLISION.read().unwrap().clone();
        let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
        Some(audit_route_3d(&pts, coll.as_deref(), &dynamics, tel.min_clearance))
    } else {
        None
    };

    let mut summary = st.route;
    if let Some(ref a) = audit_dto {
        summary.wall_clips = a.wall_clips.len();
    }
    RouteResponse {
        summary,
        stops,
        first_leg_pts: pts,
        first_leg_jumps: jumps,
        audit: audit_dto,
    }
}

fn build_world(shared: &RwLock<Shared>) -> WorldSnapshotResponse {
    let s = shared.read().unwrap();
    let player = LIVE_PLAYER
        .read()
        .unwrap()
        .or_else(|| s.snapshot.as_ref().map(|sn| sn.player))
        .unwrap_or([0.0; 3]);
    let tel = engine::TELEMETRY.read().unwrap().clone();
    let dynamics = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
    let dyn_dtos: Vec<DynamicObstacleDto> = dynamics
        .iter()
        .map(|d| {
            let mid = [
                (d.lo[0] + d.hi[0]) * 0.5,
                (d.lo[1] + d.hi[1]) * 0.5,
                (d.lo[2] + d.hi[2]) * 0.5,
            ];
            DynamicObstacleDto {
                kind: format!("{:?}", d.kind),
                lo: d.lo,
                hi: d.hi,
                dist_m: d3(player, mid),
            }
        })
        .collect();

    let mut interactive_barriers: Vec<InteractiveBarrierDto> = Vec::new();
    if let Some(b) = tel.active_barrier {
        interactive_barriers.push(InteractiveBarrierDto {
            kind: format!("{:?}", b.kind),
            pos: b.pos,
            dist_m: d3(player, b.pos),
        });
    }
    if let Some(ref snap) = s.snapshot {
        for o in snap.objects.iter() {
            let kind = if o.kind.contains("Grate") || o.kind.contains("Hatch") {
                "DestructibleGrate".to_owned()
            } else if o.kind.contains("LaserBarrier")
                || o.kind.contains("SecurityDoor")
                || o.kind.contains("ForceField")
            {
                o.kind.clone()
            } else {
                continue;
            };
            if interactive_barriers.iter().any(|b| d3(b.pos, o.pos) < 0.5) {
                continue;
            }
            interactive_barriers.push(InteractiveBarrierDto {
                kind,
                pos: o.pos,
                dist_m: d3(player, o.pos),
            });
        }
    }
    for h in &tel.active_hazards {
        let kind = match h.kind {
            wf_autopilot::session_hazards::SessionHazardKind::UpdraftCylinder { .. } => {
                "UpdraftCylinder"
            }
            wf_autopilot::session_hazards::SessionHazardKind::LockedDoor { .. } => "LockedDoor",
            wf_autopilot::session_hazards::SessionHazardKind::RespawnPit { .. } => continue,
        };
        if interactive_barriers.iter().any(|b| d3(b.pos, h.center) < 0.5) {
            continue;
        }
        interactive_barriers.push(InteractiveBarrierDto {
            kind: kind.to_owned(),
            pos: h.center,
            dist_m: d3(player, h.center),
        });
    }
    interactive_barriers.sort_by(|a, b| a.dist_m.total_cmp(&b.dist_m));

    WorldSnapshotResponse {
        player,
        route_mode: if tel.skill_state.is_empty() {
            format!("{:?}", tel.mode)
        } else {
            tel.skill_state.clone()
        },
        route_gen: tel.route_gen,
        dynamic_obstacles: dyn_dtos,
        interactive_barriers,
        ballistic: BallisticProfileDto {
            bj_vh: 15.0 * tel.speed_scale,
            bj_vv: 10.5,
            gravity: 21.0,
        },
        camera: CameraArbiterDto {
            vel_yaw: if tel.cam_vel_yaw != 0.0 { tel.cam_vel_yaw } else { tel.cam_vel },
            vel_pitch: tel.cam_vel_pitch,
            critical_active: tel.camera_owner == wf_autopilot::CameraOwner::MovementImpulse,
            handoff_active: tel.camera_owner == wf_autopilot::CameraOwner::CombatFreeFrame,
        },
        respawn_pits: tel.respawn_pits,
    }
}

fn build_objects(shared: &RwLock<Shared>, q: &BTreeMap<String, String>) -> ObjectsResponse {
    let s = shared.read().unwrap();
    let Some(ref snap) = s.snapshot else {
        return ObjectsResponse { total_matched: 0, items: Vec::new() };
    };
    let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let filter = q.get("filter").map(|v| v.to_lowercase());
    let category = q.get("category").map(|v| v.to_ascii_lowercase());
    let limit = q.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(40).clamp(1, 300);

    let mut items: Vec<ObjectEntry> = snap
        .objects
        .iter()
        .filter_map(|o| {
            if let Some(ref c) = category {
                if !o.categories.iter().any(|cat| cat.eq_ignore_ascii_case(c)) {
                    return None;
                }
            }
            let obj_label = label(&o.kind, &snap.names);
            if let Some(ref f) = filter {
                if !o.kind.to_lowercase().contains(f) && !obj_label.to_lowercase().contains(f) {
                    return None;
                }
            }
            Some(ObjectEntry {
                kind: o.kind.clone(),
                label: obj_label,
                distance: d3(player, o.pos),
                pos: o.pos,
                dy: o.pos[1] - player[1],
                categories: o.categories.clone(),
            })
        })
        .collect();
    items.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let total_matched = items.len();
    items.truncate(limit);
    ObjectsResponse { total_matched, items }
}

#[derive(Clone, Debug, serde::Deserialize)]
struct EspConfigPatch {
    enabled: Option<bool>,
    categories: Option<Vec<String>>,
    exact: Option<Vec<String>>,
    max_dist_m: Option<f32>,
}

fn apply_esp_config_patch(body: &str) -> Result<EspConfigDto, String> {
    let patch: EspConfigPatch =
        serde_json::from_str(body).map_err(|e| format!("invalid esp config json: {e}"))?;
    let mut cfg = esp_config().write().unwrap();
    if let Some(enabled) = patch.enabled {
        cfg.enabled = enabled;
    }
    if let Some(cats) = patch.categories {
        let mut seen = HashSet::new();
        cfg.categories = cats
            .into_iter()
            .map(|c| c.trim().to_ascii_lowercase())
            .filter(|c| !c.is_empty() && seen.insert(c.clone()))
            .collect();
    }
    if let Some(exact) = patch.exact {
        let mut seen = HashSet::new();
        cfg.exact = exact
            .into_iter()
            .map(|k| k.trim().to_owned())
            .filter(|k| !k.is_empty() && seen.insert(k.clone()))
            .collect();
    }
    if let Some(max_dist) = patch.max_dist_m {
        if max_dist.is_finite() {
            cfg.max_dist_m = max_dist.clamp(0.0, 5000.0);
        }
    }
    Ok(cfg.clone())
}

const SPY_ESP_MAX_DIST_M: f32 = 120.0;

fn build_esp_frame(shared: &RwLock<Shared>) -> EspFrameResponse {
    let cfg = esp_config().read().unwrap().clone();
    let portau_hint = crate::ui::portau_worker::PortauRuntime::global().current_esp_hint();
    let raw_spy = wf_mem::spy_reader::latest_spy_consoles();
    let objects_esp_active = cfg.enabled && !(cfg.categories.is_empty() && cfg.exact.is_empty());
    let has_any_source = objects_esp_active || portau_hint.is_some() || !raw_spy.is_empty();
    if !has_any_source {
        return EspFrameResponse {
            enabled: cfg.enabled,
            hidden: true,
            rect: [0; 4],
            items: Vec::new(),
            portau_hint: None,
            spy_consoles: Vec::new(),
        };
    }
    let s = shared.read().unwrap();
    let Some(ref snap) = s.snapshot else {
        return EspFrameResponse {
            enabled: has_any_source,
            hidden: true,
            rect: [0; 4],
            items: Vec::new(),
            portau_hint,
            spy_consoles: Vec::new(),
        };
    };
    if snap.hidden || snap.rect[2] <= 0 || snap.rect[3] <= 0 {
        return EspFrameResponse {
            enabled: has_any_source,
            hidden: true,
            rect: snap.rect,
            items: Vec::new(),
            portau_hint,
            spy_consoles: Vec::new(),
        };
    }
    let matrix = LIVE.read().unwrap().unwrap_or(snap.matrix);
    let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let items: Vec<EspItemDto> = if objects_esp_active {
        let exact_set: HashSet<&str> = cfg.exact.iter().map(String::as_str).collect();
        let cat_set: HashSet<&str> = cfg.categories.iter().map(String::as_str).collect();

        let mut list: Vec<EspItemDto> = snap
            .objects
            .iter()
            .filter(|o| {
                exact_set.contains(o.kind.as_str())
                    || o.categories
                        .iter()
                        .any(|c| cat_set.contains(c.to_ascii_lowercase().as_str()))
            })
            .filter_map(|o| {
                let dist = d3(player, o.pos);
                if cfg.max_dist_m > 0.0 && dist > cfg.max_dist_m {
                    return None;
                }
                let [x, y] = project(&matrix, &o.pos)?;
                Some(EspItemDto {
                    kind: o.kind.clone(),
                    label: label(&o.kind, &snap.names),
                    x,
                    y,
                    dist,
                    rarity: o.rarity.code().to_owned(),
                    categories: o.categories.clone(),
                })
            })
            .collect();
        list.sort_by(|a, b| a.dist.total_cmp(&b.dist));
        list.truncate(ESP_MAX_ITEMS);
        list
    } else {
        Vec::new()
    };
    let spy_consoles: Vec<SpyConsoleEspDto> = raw_spy
        .into_iter()
        .filter_map(|m| {
            let dist = d3(player, m.pos);
            if dist > SPY_ESP_MAX_DIST_M {
                return None;
            }
            let [x, y] = project(&matrix, &m.pos)?;
            let label = m
                .steps
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            Some(SpyConsoleEspDto {
                vault: m.vault,
                label,
                step: *m.steps.first()?,
                is_next: m.is_next,
                x,
                y,
                dist,
            })
        })
        .collect();
    if !objects_esp_active && portau_hint.is_none() && spy_consoles.is_empty() {
        return EspFrameResponse {
            enabled: false,
            hidden: true,
            rect: snap.rect,
            items: Vec::new(),
            portau_hint: None,
            spy_consoles: Vec::new(),
        };
    }
    EspFrameResponse {
        enabled: true,
        hidden: false,
        rect: snap.rect,
        items,
        portau_hint,
        spy_consoles,
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct SavedCtrlConfig {
    auto_aim: bool,
    weakpoint_only: bool,
    visible_only: bool,
    aim_smoothness: f32,
    aim_fov_deg: f32,
    combat_range_m: f32,
    auto_incarnon: bool,
    auto_ads: bool,
    autofire: bool,
    allow_primary: bool,
    allow_secondary: bool,
    allow_melee: bool,
    abcurves: AbCurvesConfigDto,
    director_enabled: bool,
}

impl Default for SavedCtrlConfig {
    fn default() -> Self {
        let d = engine::TasConfig::default_const();
        Self {
            auto_aim: d.auto_aim,
            weakpoint_only: d.weakpoint_only,
            visible_only: d.visible_only,
            aim_smoothness: d.aim_smoothness,
            aim_fov_deg: d.aim_fov_deg,
            combat_range_m: d.combat_range_m,
            auto_incarnon: d.auto_incarnon,
            auto_ads: d.auto_ads,
            autofire: d.autofire,
            allow_primary: d.loadout.allow_primary,
            allow_secondary: d.loadout.allow_secondary,
            allow_melee: d.loadout.allow_melee,
            abcurves: AbCurvesConfigDto::default(),
            director_enabled: d.director_enabled,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
struct AbilitiesResponse {
    config: AbilitySystemConfig,
    state: AbilitySystemStateDto,
}

#[derive(Clone, Debug, serde::Serialize)]
struct AbilitiesMutationResponse {
    ok: bool,
    config: AbilitySystemConfig,
    state: AbilitySystemStateDto,
}

#[derive(Clone, Debug, serde::Serialize)]
struct AbilitiesDeleteResponse {
    ok: bool,
    config: AbilitySystemConfig,
}

#[derive(Clone, Debug, serde::Deserialize)]
struct AbilitiesPatchRequest {
    enabled: Option<bool>,
    profile_key: Option<String>,
    profile: Option<AbilityProfile>,
}

fn handle_post_abilities(body: &str) -> (u16, String) {
    let val: serde_json::Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(e) => {
            return (
                400,
                serde_json::json!({ "error": format!("invalid abilities json: {e}") }).to_string(),
            );
        }
    };
    let Some(obj) = val.as_object() else {
        return (
            400,
            serde_json::json!({ "error": "invalid abilities json: expected object" }).to_string(),
        );
    };

    let res = if obj.contains_key("profiles") {
        let cfg: AbilitySystemConfig = match serde_json::from_value(val) {
            Ok(c) => c,
            Err(e) => {
                return (
                    400,
                    serde_json::json!({ "error": format!("invalid abilities config: {e}") })
                        .to_string(),
                );
            }
        };
        crate::tas::abilities_store::update_config(cfg)
    } else {
        let patch: AbilitiesPatchRequest = match serde_json::from_value(val) {
            Ok(p) => p,
            Err(e) => {
                return (
                    400,
                    serde_json::json!({ "error": format!("invalid abilities patch: {e}") })
                        .to_string(),
                );
            }
        };
        match (patch.enabled, patch.profile_key, patch.profile) {
            (_, Some(_), None) | (_, None, Some(_)) => {
                return (
                    400,
                    serde_json::json!({ "error": "profile_key and profile must be provided together" })
                        .to_string(),
                );
            }
            (None, None, None) => {
                return (
                    400,
                    serde_json::json!({ "error": "expected enabled, profile_key+profile, or full config with profiles" })
                        .to_string(),
                );
            }
            (Some(enabled), None, None) => crate::tas::abilities_store::set_enabled(enabled),
            (None, Some(key), Some(profile)) => {
                if key.trim().is_empty() {
                    return (
                        400,
                        serde_json::json!({ "error": "profile_key must not be empty" }).to_string(),
                    );
                }
                crate::tas::abilities_store::upsert_profile(key, profile)
            }
            (Some(enabled), Some(key), Some(profile)) => {
                let clean_key = key.trim().to_owned();
                if clean_key.is_empty() {
                    return (
                        400,
                        serde_json::json!({ "error": "profile_key must not be empty" }).to_string(),
                    );
                }
                let mut cfg = crate::tas::abilities_store::current_config();
                cfg.enabled = enabled;
                cfg.profiles.insert(clean_key, profile);
                crate::tas::abilities_store::update_config(cfg)
            }
        }
    };

    match res {
        Ok(config) => {
            let resp = AbilitiesMutationResponse {
                ok: true,
                config,
                state: crate::tas::abilities_store::latest_state(),
            };
            (200, serde_json::to_string(&resp).unwrap())
        }
        Err(e) => (500, serde_json::json!({ "error": e }).to_string()),
    }
}

fn handle_delete_ability_profile(q: &BTreeMap<String, String>) -> (u16, String) {
    let Some(key) = q.get("key").map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return (
            400,
            serde_json::json!({ "error": "missing query parameter 'key'" }).to_string(),
        );
    };
    match crate::tas::abilities_store::delete_profile(key) {
        Ok(config) => {
            let resp = AbilitiesDeleteResponse { ok: true, config };
            (200, serde_json::to_string(&resp).unwrap())
        }
        Err(e) => (500, serde_json::json!({ "error": e }).to_string()),
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct PresetFile {
    #[serde(default = "default_preset_version")]
    version: u32,
    #[serde(default)]
    ctrl: SavedCtrlConfig,
    #[serde(default)]
    tune: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    esp: EspConfigDto,
    #[serde(default)]
    abilities: Option<AbilitySystemConfig>,
}

fn default_preset_version() -> u32 {
    1
}

fn sanitize_preset_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("имя конфигурации не может быть пустым".into());
    }
    if trimmed.chars().count() > 64 {
        return Err("имя конфигурации слишком длинное (макс. 64 символа)".into());
    }
    if trimmed.contains("..")
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0') || c.is_control())
    {
        return Err("имя конфигурации содержит недопустимые символы".into());
    }
    Ok(trimmed.to_owned())
}

fn preset_file_path(dir: &Path, clean_name: &str) -> PathBuf {
    dir.join(format!("{clean_name}.json"))
}

fn list_presets_in(dir: &Path) -> PresetsListResponse {
    let mut presets = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    presets.push(stem.to_owned());
                }
            }
        }
    }
    presets.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    let active = active_preset()
        .read()
        .unwrap()
        .clone()
        .filter(|a| presets.iter().any(|p| p == a));
    PresetsListResponse { active, presets }
}

fn save_preset_in(dir: &Path, raw_name: &str) -> Result<PresetsListResponse, String> {
    let name = sanitize_preset_name(raw_name)?;
    let (ctrl, tune) = {
        let cfg = engine::CONFIG.lock().unwrap();
        let ctrl = SavedCtrlConfig {
            auto_aim: cfg.auto_aim,
            weakpoint_only: cfg.weakpoint_only,
            visible_only: cfg.visible_only,
            aim_smoothness: cfg.aim_smoothness,
            aim_fov_deg: cfg.aim_fov_deg,
            combat_range_m: cfg.combat_range_m,
            auto_incarnon: cfg.auto_incarnon,
            auto_ads: cfg.auto_ads,
            autofire: cfg.autofire,
            allow_primary: cfg.loadout.allow_primary,
            allow_secondary: cfg.loadout.allow_secondary,
            allow_melee: cfg.loadout.allow_melee,
            abcurves: AbCurvesConfigDto {
                enabled: cfg.abcurves.enabled,
                renderer: cfg.abcurves.renderer,
                human_start: cfg.abcurves.human_start,
                time_scale: cfg.abcurves.time_scale,
                rad_per_count: cfg.abcurves.rad_per_count,
                seed: cfg.abcurves.seed,
                renderer_seed: cfg.abcurves.renderer_seed,
                reanchor_ms: cfg.abcurves.reanchor_ms,
            },
            director_enabled: cfg.director_enabled,
        };
        let tune = match cfg.to_tune_json() {
            serde_json::Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        (ctrl, tune)
    };
    let esp = esp_config().read().unwrap().clone();
    let abilities = Some(crate::tas::abilities_store::current_config());
    let file = PresetFile {
        version: 1,
        ctrl,
        tune,
        esp,
        abilities,
    };
    let payload = serde_json::to_string_pretty(&file)
        .map_err(|e| format!("serialize preset failed: {e}"))?;

    std::fs::create_dir_all(dir).map_err(|e| format!("create presets dir failed: {e}"))?;
    let target = preset_file_path(dir, &name);
    let seq = PRESET_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{name}.json.tmp.{}.{seq}", std::process::id()));
    std::fs::write(&tmp, payload).map_err(|e| format!("write preset tmp failed: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("rename preset failed: {e}"));
    }
    *active_preset().write().unwrap() = Some(name);
    Ok(list_presets_in(dir))
}

fn load_preset_in(dir: &Path, raw_name: &str) -> Result<PresetsListResponse, String> {
    let name = sanitize_preset_name(raw_name)?;
    let path = preset_file_path(dir, &name);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("не удалось прочитать конфигурацию «{name}»: {e}"))?;
    let file: PresetFile = serde_json::from_str(&raw)
        .map_err(|e| format!("повреждён файл конфигурации «{name}»: {e}"))?;

    {
        let mut cfg = engine::CONFIG.lock().unwrap();
        cfg.auto_aim = file.ctrl.auto_aim;
        cfg.weakpoint_only = file.ctrl.weakpoint_only;
        cfg.visible_only = file.ctrl.visible_only;
        if file.ctrl.aim_smoothness.is_finite() {
            cfg.aim_smoothness = file.ctrl.aim_smoothness.clamp(0.0, 1.0);
        }
        if file.ctrl.aim_fov_deg.is_finite() {
            cfg.aim_fov_deg = file.ctrl.aim_fov_deg.clamp(0.0, 360.0);
        }
        if file.ctrl.combat_range_m.is_finite() {
            let r = file.ctrl.combat_range_m.clamp(0.0, 500.0);
            cfg.combat_range_m = r;
            cfg.loadout.primary.range_m = r;
            cfg.loadout.secondary.range_m = r;
        }
        cfg.auto_incarnon = file.ctrl.auto_incarnon;
        cfg.auto_ads = file.ctrl.auto_ads;
        cfg.autofire = file.ctrl.autofire;
        cfg.loadout.allow_primary = file.ctrl.allow_primary;
        cfg.loadout.allow_secondary = file.ctrl.allow_secondary;
        cfg.loadout.allow_melee = file.ctrl.allow_melee;
        cfg.abcurves = wf_autopilot::AbCurvesConfig {
            enabled: file.ctrl.abcurves.enabled,
            renderer: file.ctrl.abcurves.renderer,
            human_start: file.ctrl.abcurves.human_start,
            time_scale: file.ctrl.abcurves.time_scale,
            rad_per_count: file.ctrl.abcurves.rad_per_count,
            seed: file.ctrl.abcurves.seed,
            renderer_seed: file.ctrl.abcurves.renderer_seed,
            reanchor_ms: file.ctrl.abcurves.reanchor_ms,
        }
        .sanitized();
        cfg.director_enabled = file.ctrl.director_enabled;
        cfg.apply_tune_json(&file.tune);
    }
    *esp_config().write().unwrap() = file.esp.clone();
    let _ = engine::save_all_default_tas_toml(Some(&file.esp));
    if let Some(ab) = file.abilities {
        crate::tas::abilities_store::update_config(ab)?;
    }
    *active_preset().write().unwrap() = Some(name);
    Ok(list_presets_in(dir))
}

fn delete_preset_in(dir: &Path, raw_name: &str) -> Result<PresetsListResponse, String> {
    let name = sanitize_preset_name(raw_name)?;
    let path = preset_file_path(dir, &name);
    if path.exists() {
        std::fs::remove_file(&path)
            .map_err(|e| format!("не удалось удалить конфигурацию «{name}»: {e}"))?;
    }
    let mut act = active_preset().write().unwrap();
    if act.as_deref() == Some(name.as_str()) {
        *act = None;
    }
    drop(act);
    Ok(list_presets_in(dir))
}

fn execute_raycast(req: &RaycastRequest) -> RaycastResponse {
    let geom = if req.layer.eq_ignore_ascii_case("view") {
        router::GEOM.read().unwrap().clone()
    } else {
        router::COLLISION.read().unwrap().clone()
    };
    let dist_m = d3(req.from, req.to);
    if let Some(g) = geom {
        if let Some(t) = g.raycast(req.from, req.to) {
            let hit_pos = [
                req.from[0] + (req.to[0] - req.from[0]) * t,
                req.from[1] + (req.to[1] - req.from[1]) * t,
                req.from[2] + (req.to[2] - req.from[2]) * t,
            ];
            return RaycastResponse {
                layer: req.layer.clone(),
                hit: true,
                t: Some(t),
                dist_m: dist_m * t,
                hit_pos: Some(hit_pos),
            };
        }
    }
    RaycastResponse {
        layer: req.layer.clone(),
        hit: false,
        t: None,
        dist_m,
        hit_pos: None,
    }
}

fn execute_screenshot(shared: &RwLock<Shared>, q: &BTreeMap<String, String>) -> Result<ScreenshotResponse, String> {
    let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
    if snap.hidden {
        return Err("окно Warframe скрыто или свёрнуто".into());
    }
    let [ox, oy, rw, rh] = snap.rect;
    if rw <= 0 || rh <= 0 {
        return Err("некорректный размер окна Warframe".into());
    }
    let crop = q.get("crop").cloned().unwrap_or_else(|| "full".to_owned());
    let (cx, cy, cw, ch) = match crop.as_str() {
        "minimap" => (ox, oy, (rw / 3).max(64), (rh / 3).max(64)),
        "center" => (ox + rw / 4, oy + rh / 4, (rw / 2).max(64), (rh / 2).max(64)),
        _ => (ox, oy, rw, rh),
    };
    let max_w = q.get("max_w").and_then(|v| v.parse::<u32>().ok()).unwrap_or(960).clamp(160, 3840);
    let img = capture_screen_region(cx, cy, cw as u32, ch as u32)?;
    let img = if img.width() > max_w {
        let nh = ((img.height() as f32) * (max_w as f32 / img.width() as f32)).round().max(1.0) as u32;
        image::imageops::resize(&img, max_w, nh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let out_path = std::env::temp_dir().join("warframe-tas-shot.jpg");
    img.save(&out_path).map_err(|e| format!("save screenshot: {e}"))?;
    let bytes = std::fs::metadata(&out_path).map(|m| m.len() as usize).unwrap_or(0);
    let tel = engine::TELEMETRY.read().unwrap().clone();
    let player = LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    Ok(ScreenshotResponse {
        path: out_path.display().to_string(),
        crop,
        width: img.width(),
        height: img.height(),
        bytes,
        player,
        action: tel.action_name,
        phase: tel.phase,
    })
}

#[derive(serde::Serialize)]
struct OcrLogEntry<'a> {
    ts_ms: u128,
    seq: u64,
    source: &'a str,
    engine: &'a str,
    provider: Option<&'a str>,
    window_rect: Option<[i32; 4]>,
    raw_image: Option<&'a str>,
    prep_image: Option<&'a str>,
    boxes_image: Option<&'a str>,
    elapsed_ms: u64,
    boxes: Option<&'a [crate::ui_vision::OcrTextBox]>,
    error: Option<&'a str>,
}

fn ocr_triplet_names(ts_ms: u128, seq: u64) -> (String, String, String) {
    (
        format!("ocr_{ts_ms}_{seq:04}_raw.png"),
        format!("ocr_{ts_ms}_{seq:04}_prep.png"),
        format!("ocr_{ts_ms}_{seq:04}_boxes.png"),
    )
}

fn save_ocr_image(
    log_dir: &std::path::Path,
    img_name: &str,
    img: &image::RgbImage,
) -> Result<(std::path::PathBuf, Option<String>), String> {
    if std::fs::create_dir_all(log_dir).is_ok() {
        let p = log_dir.join(img_name);
        if img.save(&p).is_ok() {
            return Ok((p, Some(img_name.to_owned())));
        }
    }
    let fallback = std::env::temp_dir().join("warframe-tas-ocr.png");
    img.save(&fallback).map_err(|e| format!("save ocr png: {e}"))?;
    Ok((fallback, None))
}

fn append_ocr_log(log_dir: &std::path::Path, entry: &OcrLogEntry<'_>) {
    if let Err(e) = std::fs::create_dir_all(log_dir) {
        eprintln!("[wf-bot] ocr log mkdir {}: {e}", log_dir.display());
        return;
    }
    let log_path = log_dir.join("ocr.jsonl");
    match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(mut f) => {
            if let Ok(line) = serde_json::to_string(entry) {
                if let Err(e) = writeln!(f, "{line}") {
                    eprintln!("[wf-bot] ocr log write {}: {e}", log_path.display());
                }
            }
        }
        Err(e) => eprintln!("[wf-bot] ocr log open {}: {e}", log_path.display()),
    }
}

fn prune_old_ocr_triplets(log_dir: &std::path::Path, max_keep: usize) {
    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return;
    };
    let mut groups: BTreeMap<(u128, u64), Vec<std::path::PathBuf>> = BTreeMap::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(stem) = name.strip_prefix("ocr_").and_then(|s| s.strip_suffix(".png")) else {
            continue;
        };
        let mut parts = stem.split('_');
        let (Some(ts_s), Some(seq_s)) = (parts.next(), parts.next()) else {
            continue;
        };
        let valid_tail = matches!(
            (parts.next(), parts.next()),
            (None, None) | (Some("raw" | "prep" | "boxes"), None)
        );
        if !valid_tail
            || ts_s.is_empty()
            || seq_s.is_empty()
            || !ts_s.bytes().all(|b| b.is_ascii_digit())
            || !seq_s.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let (Ok(ts_ms), Ok(seq)) = (ts_s.parse::<u128>(), seq_s.parse::<u64>()) else {
            continue;
        };
        groups.entry((ts_ms, seq)).or_default().push(entry.path());
    }
    let excess = groups.len().saturating_sub(max_keep);
    for paths in groups.into_values().take(excess) {
        for path in paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn execute_ui_ocr(
    shared: &RwLock<Shared>,
    source: &str,
) -> Result<Vec<crate::ui_vision::OcrTextBox>, String> {
    use crate::ui::ocr_worker::{OcrWorkerRequest, PaddleOcrWorker, OCR_ENGINE_NAME};

    let started = Instant::now();
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let seq = OCR_LOG_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let log_dir = ocr_log_dir();

    let mut window_rect = None;
    let mut engine_name = OCR_ENGINE_NAME.to_owned();
    let mut provider: Option<String> = None;
    let mut raw_image: Option<String> = None;
    let mut prep_candidate: Option<(std::path::PathBuf, String)> = None;
    let mut boxes_candidate: Option<(std::path::PathBuf, String)> = None;

    let res = (|| -> Result<Vec<crate::ui_vision::OcrTextBox>, String> {
        let snap = shared.read().unwrap().snapshot.clone().ok_or("нет активного снимка игры")?;
        if snap.hidden {
            return Err("окно Warframe скрыто или свёрнуто".into());
        }
        let [ox, oy, rw, rh] = snap.rect;
        window_rect = Some(snap.rect);
        if rw <= 0 || rh <= 0 {
            return Err("нулевой размер окна Warframe".into());
        }
        let img = capture_screen_region(ox, oy, rw as u32, rh as u32)?;
        let (raw_name, prep_name, boxes_name) = ocr_triplet_names(ts_ms, seq);
        let (out_path, logged_raw) = save_ocr_image(&log_dir, &raw_name, &img)?;
        raw_image = logged_raw;

        if raw_image.is_some() {
            prep_candidate = Some((log_dir.join(&prep_name), prep_name));
            boxes_candidate = Some((log_dir.join(&boxes_name), boxes_name));
        }

        let worker_resp = PaddleOcrWorker::global().scan(&OcrWorkerRequest {
            raw_path: &out_path,
            prep_path: prep_candidate.as_ref().map(|(p, _)| p.as_path()),
            boxes_path: boxes_candidate.as_ref().map(|(p, _)| p.as_path()),
        })?;
        engine_name = worker_resp.engine;
        provider = Some(worker_resp.provider);
        Ok(worker_resp
            .boxes
            .into_iter()
            .map(|b| crate::ui_vision::OcrTextBox {
                text: b.text,
                min_x: b.min_x,
                min_y: b.min_y,
                max_x: b.max_x,
                max_y: b.max_y,
                center: b.center,
                score: b.score,
            })
            .collect())
    })();

    let prep_image = prep_candidate
        .filter(|(p, _)| p.is_file())
        .map(|(_, name)| name);
    let boxes_image = boxes_candidate
        .filter(|(p, _)| p.is_file())
        .map(|(_, name)| name);

    append_ocr_log(
        &log_dir,
        &OcrLogEntry {
            ts_ms,
            seq,
            source,
            engine: &engine_name,
            provider: provider.as_deref(),
            window_rect,
            raw_image: raw_image.as_deref(),
            prep_image: prep_image.as_deref(),
            boxes_image: boxes_image.as_deref(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            boxes: res.as_ref().ok().map(Vec::as_slice),
            error: res.as_ref().err().map(String::as_str),
        },
    );
    prune_old_ocr_triplets(&log_dir, OCR_MAX_RETAINED_CALLS);
    res
}

fn execute_launch_vision(shared: &RwLock<Shared>, body: &str) -> Result<String, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid launch_vision json: {e}"))?;
    let mission = val
        .get("mission")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("ожидалось поле 'mission'")?;

    let pid = shared
        .read()
        .unwrap()
        .snapshot
        .as_ref()
        .map(|s| s.pid)
        .ok_or("нет активного снимка игры")?;
    cinematics::arm(pid);

    let acquired = global_input_lease()
        .lock()
        .unwrap()
        .acquire(InputLeaseOwner::DevApiOrLauncher, Duration::from_secs(30));
    if !acquired {
        return Err("input lease занят более приоритетным владельцем".into());
    }
    let _guard = LeaseGuard(InputLeaseOwner::DevApiOrLauncher);

    let ocr_source = format!("launch_vision:{mission}");
    StarChartLauncherWorker::launch_with(
        mission,
        || execute_ui_ocr(shared, &ocr_source),
        |cmd| {
            // Renew lease TTL on each launcher step so multi-step Star Chart runs never expire.
            let _ = global_input_lease()
                .lock()
                .unwrap()
                .acquire(InputLeaseOwner::DevApiOrLauncher, Duration::from_secs(15));
            match cmd {
                LauncherInput::Move { nx, ny } => {
                    execute_input_leased(shared, &InputRequest::Move { nx, ny }).map(|_| ())
                }
                LauncherInput::Click { nx, ny, double } => execute_input_leased(
                    shared,
                    &InputRequest::Click {
                        nx,
                        ny,
                        right: false,
                        double,
                    },
                )
                .map(|_| ()),
                LauncherInput::Key { key, hold_ms } => execute_input_leased(
                    shared,
                    &InputRequest::Key {
                        key: key.to_owned(),
                        hold_ms: hold_ms as u64,
                    },
                )
                .map(|_| ()),
            }
        },
        std::thread::sleep,
    )
}

fn build_tune_map() -> serde_json::Value {
    engine::CONFIG.lock().unwrap().to_tune_json()
}

fn apply_tune_patch(body: &str) -> Result<serde_json::Value, String> {
    let patch: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(body).map_err(|e| format!("invalid tune json: {e}"))?;
    let applied_keys = {
        let mut cfg = engine::CONFIG.lock().unwrap();
        let mut draft = cfg.clone();
        let applied = draft.apply_tune_json(&patch);
        if applied.len() != patch.len() {
            let bad_key = patch
                .keys()
                .find(|k| !applied.contains(k))
                .map(String::as_str)
                .unwrap_or("?");
            return Err(format!("неизвестный или некорректный параметр TAS tune: '{bad_key}'"));
        }
        *cfg = draft;
        applied
    };
    engine::save_selected_default_tas_toml(&applied_keys)?;
    Ok(build_tune_map())
}

fn build_trace_events() -> Vec<TraceEvent> {
    let counters = engine::TELEMETRY.read().unwrap().counters;
    let rep = build_trace_report(counters);
    rep.hotspots
        .into_iter()
        .enumerate()
        .map(|(i, h)| TraceEvent {
            id: (i + 1) as u64,
            ts_ms: h.ts_start_ms,
            kind: h.dominant_reason.clone(),
            player: h.pos,
            speed: 0.0,
            action: h.top_action,
            phase: h.phase,
            detail: format!("lost={:.1}s sector={} reject={}", h.lost_s, h.sector_id, h.top_reject),
            has_frames: false,
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // Also taken by `engine` tests that mutate the shared `TELEMETRY` / planner globals.
    pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn sample(ts_ms: u64, t_s: f32, speed: f32) -> TraceSample {
        TraceSample {
            ts_ms,
            t_s,
            player: [t_s * speed, 0.0, 0.0],
            speed,
            grounded: true,
            has_route: true,
            stuck: false,
            backtracking: false,
            close_block: false,
            aiming: false,
            bj_clear: 1.5,
            roll_clear: 1.5,
            stop_dist: 10.0,
            keys: [true, false, false, false, false],
            action: "Sprint".to_owned(),
            phase: "Run".to_owned(),
            bj_reject: String::new(),
            aim_reject: String::new(),
            sector_id: "sec_0_0".to_owned(),
            goal_angle_deg: 0.0,
            leg_idx: 0,
            ceil_ok: true,
            arc_ok: true,
            route_mode: "ParkourGround".to_owned(),
            route_gen: 1,
            cam_vel: 0.5,
            cam_accel: 2.0,
            dyn_obs_near: 0,
        }
    }

    #[test]
    fn http_route_ping_and_tune_default_cipher_work_headless() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved_cfg = engine::CONFIG.lock().unwrap().clone();
        *engine::CONFIG.lock().unwrap() = engine::TasConfig::default();
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let (st, body) = route_request("GET", "/ping", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let ping: PingResponse = serde_json::from_str(&body).expect("valid ping json");
        assert!(ping.ok);
        assert_eq!(ping.port, DEFAULT_TAS_PORT);

        // Default hack_mode is CipherOnly ("cipher"), and POST /tune updates it cleanly.
        let (st, body) = route_request("GET", "/tune", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let tune: serde_json::Value = serde_json::from_str(&body).expect("valid tune json");
        assert_eq!(tune["hack_mode"], "cipher");

        let (st, body) = route_request(
            "POST",
            "/tune",
            "",
            r#"{"hack_mode":"auto","target_rotations":3}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let updated: serde_json::Value = serde_json::from_str(&body).expect("valid updated tune");
        assert_eq!(updated["hack_mode"], "auto");
        assert_eq!(updated["target_rotations"], 3);

        // Restore defaults for other tests sharing global CONFIG.
        *engine::CONFIG.lock().unwrap() = saved_cfg;
    }

    #[test]
    fn http_route_ctrl_updates_profile_and_disables_walk_headless() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved_cfg = engine::CONFIG.lock().unwrap().clone();
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let (st, body) = route_request(
            "POST",
            "/ctrl",
            "",
            r#"{"walk":false,"profile":"UniversalParkour"}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let state: StateResponse = serde_json::from_str(&body).expect("valid state json");
        assert!(!state.walk.on);
        *engine::CONFIG.lock().unwrap() = saved_cfg;
    }

    #[test]
    fn http_removed_map_and_tiles_return_404_and_pure_3d_endpoints_succeed() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });

        // Removed 2D / tile-cache endpoints must return 404.
        for (method, path) in [
            ("GET", "/map"),
            ("POST", "/map"),
            ("GET", "/tiles"),
            ("GET", "/tiles/stats"),
        ] {
            let (st, _) = route_request(method, path, "", "", &shared, DEFAULT_TAS_PORT);
            assert_eq!(st, 404, "{method} {path} must return 404");
        }

        // Stage synthetic pure 3D PhysX Static World Collision + Dynamic Obstacle without any NavMesh.
        let mut builder = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        builder
            .add_static_box([-10.0, -1.0, -10.0], [30.0, 0.0, 10.0]) // floor
            .add_static_box([4.5, 0.0, -3.0], [5.5, 4.0, 3.0]); // static blocking wall at x=5
        let geom = Arc::new(builder.build());
        let dyn_pillar = wf_spatial::physx::DynamicObstacle {
            lo: [14.5, 0.0, -1.5],
            hi: [15.5, 3.5, 1.5],
            kind: wf_spatial::physx::DynamicObstacleKind::TallPillar,
            pose: None,
            shape: None,
        };

        let prev_coll = router::COLLISION.read().unwrap().clone();
        let prev_dyn = router::DYNAMIC_OBSTACLES.read().unwrap().clone();
        let prev_tel = engine::TELEMETRY.read().unwrap().clone();

        *router::COLLISION.write().unwrap() = Some(geom);
        *router::DYNAMIC_OBSTACLES.write().unwrap() = vec![dyn_pillar];
        {
            let mut t = engine::TELEMETRY.write().unwrap();
            t.tile_id = engine::sector_id_for_pos([1.0, 0.0, 0.0]);
            t.respawn_pits = 2;
            t.goal = Some([20.0, 0.0, 0.0]);
            // Segment 0 clips static wall at x=5; segment 1 clips dynamic pillar at x=15.
            t.macro_route = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [20.0, 0.0, 0.0]];
        }

        // GET /state (status)
        let (st, body) = route_request("GET", "/state", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let state_val: serde_json::Value = serde_json::from_str(&body).expect("valid state json value");
        assert!(state_val["walk"].get("avoid_zones").is_none());
        assert!(state_val["route"].get("navmesh").is_none());
        assert!(state_val["route"].get("player_off_mesh").is_none());
        assert!(state_val["counts"].get("nav_tris").is_none());
        let state: StateResponse = serde_json::from_value(state_val).expect("valid state json");
        assert!(state.counts.coll_shapes >= 2);
        assert_eq!(state.walk.sector_id, "sec_0_0");

        // GET /world
        let (st, body) = route_request("GET", "/world", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let world_val: serde_json::Value = serde_json::from_str(&body).expect("valid world json value");
        for removed in [
            "clearance_tiles",
            "surface_tiles_cached",
            "surface_tiles_building",
            "surface_tiles_total",
            "air_bridges",
            "physx_surfaces",
        ] {
            assert!(world_val.get(removed).is_none(), "GET /world must omit '{removed}'");
        }
        let world: WorldSnapshotResponse = serde_json::from_value(world_val).expect("valid world json");
        assert_eq!(world.respawn_pits, 2);
        assert_eq!(world.dynamic_obstacles.len(), 1);

        // GET /route?audit=1 (pure 3D PhysX + DynamicObstacle clipping audit)
        let (st, body) = route_request("GET", "/route", "audit=1", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let route_val: serde_json::Value = serde_json::from_str(&body).expect("valid route json value");
        assert!(route_val["audit"].get("pruned_edges").is_none());
        assert!(route_val["audit"].get("exit_portal_y").is_none());
        let route: RouteResponse = serde_json::from_value(route_val).expect("valid route json");
        let audit = route.audit.expect("audit payload present");
        assert_eq!(audit.checked_segments, 2);
        assert_eq!(
            audit.wall_clips.len(),
            2,
            "expected static wall clip + dynamic pillar clip, got {:?}",
            audit.wall_clips
        );
        assert_eq!(audit.wall_clips[0].seg_idx, 0);
        assert_eq!(audit.wall_clips[1].seg_idx, 1);
        assert_eq!(route.summary.wall_clips, 2);
        assert!(audit.min_clearance_m.is_some());

        // Restore shared globals cleanly.
        *router::COLLISION.write().unwrap() = prev_coll;
        *router::DYNAMIC_OBSTACLES.write().unwrap() = prev_dyn;
        *engine::TELEMETRY.write().unwrap() = prev_tel;
    }

    #[test]
    fn http_trace_summary_samples_and_start_keep_work() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let prev_samples = engine::TRACE_SAMPLES.lock().unwrap().clone();
        let prev_rec = engine::TRACE_RECORDING.load(Ordering::Relaxed);

        // Build synthetic trace covering bj_rejects, rebuild_reasons, slow_breakdown, wall_clips_seen,
        // and a stuck hotspot event for event-centered /trace/samples.
        let mut s0 = sample(10_000, 0.0, 12.0);
        s0.bj_reject = "low_ceil".to_owned();

        let mut s1 = sample(10_500, 0.5, 1.5);
        s1.close_block = true;
        s1.arc_ok = false;
        s1.bj_reject = "low_ceil".to_owned();

        let mut s2 = sample(11_000, 1.0, 1.0);
        s2.dyn_obs_near = 1;
        s2.bj_reject = "narrow_gap".to_owned();
        s2.route_gen = 2;
        s2.phase = "Extract".to_owned();

        let mut s3 = sample(11_500, 1.5, 0.2);
        s3.stuck = true;
        s3.player = [5.0, 0.0, 0.0];
        s3.route_gen = 3;
        s3.route_mode = "Flight3D".to_owned();
        s3.phase = "Extract".to_owned();

        let mut s4 = sample(12_000, 2.0, 0.2);
        s4.stuck = true;
        s4.player = [5.0, 0.0, 0.0];
        s4.close_block = true;
        s4.arc_ok = false;
        s4.route_gen = 3;
        s4.route_mode = "Flight3D".to_owned();
        s4.phase = "Extract".to_owned();

        let mut s5 = sample(12_500, 2.5, 0.2);
        s5.stuck = true;
        s5.player = [5.0, 0.0, 0.0];
        s5.route_gen = 3;
        s5.route_mode = "Flight3D".to_owned();
        s5.phase = "Extract".to_owned();

        let mut s5b = sample(13_000, 3.0, 0.2);
        s5b.stuck = true;
        s5b.player = [5.0, 0.0, 0.0];
        s5b.route_gen = 3;
        s5b.route_mode = "Flight3D".to_owned();
        s5b.phase = "Extract".to_owned();

        let mut s5c = sample(13_500, 3.5, 0.2);
        s5c.stuck = true;
        s5c.player = [5.0, 0.0, 0.0];
        s5c.route_gen = 3;
        s5c.route_mode = "Flight3D".to_owned();
        s5c.phase = "Extract".to_owned();

        let mut s6 = sample(18_000, 8.0, 14.0);
        s6.player = [30.0, 0.0, 0.0];
        s6.route_gen = 3;
        s6.route_mode = "Flight3D".to_owned();
        s6.phase = "Extract".to_owned();

        *engine::TRACE_SAMPLES.lock().unwrap() = vec![s0, s1, s2, s3, s4, s5, s5b, s5c, s6];

        // 1. GET /trace/summary
        let (st, body) = route_request("GET", "/trace/summary", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let sum: TraceSummaryResponse = serde_json::from_str(&body).expect("valid summary json");
        assert_eq!(sum.bj_rejects, vec![("low_ceil".to_owned(), 2), ("narrow_gap".to_owned(), 1)]);
        assert_eq!(sum.route_rebuilds, 2);
        assert!(sum.rebuild_reasons.contains(&("phase_switch".to_owned(), 1)));
        assert!(sum.rebuild_reasons.contains(&("mode:Flight3D".to_owned(), 1)));
        assert_eq!(sum.wall_clips_seen, 2);
        assert!(sum.slow_breakdown.iter().any(|(k, sec)| k == "bj:narrow_gap" && (*sec - 0.5).abs() < 1e-3));
        assert!(sum.slow_breakdown.iter().any(|(k, sec)| k == "close_block" && *sec >= 0.99));
        assert!(sum.slow_breakdown.iter().any(|(k, sec)| k == "stuck" && *sec >= 0.99));

        // 2. GET /trace/samples with ts + window + limit
        let (st, body) = route_request(
            "GET",
            "/trace/samples",
            "ts=11500&window=2.0&limit=3",
            "",
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let resp: TraceSamplesResponse = serde_json::from_str(&body).expect("valid samples json");
        assert_eq!(resp.total_samples, 9);
        assert_eq!(resp.center_ts_ms, Some(11_500));
        assert_eq!(resp.items.len(), 3);
        assert!(resp.items.iter().all(|s| s.ts_ms >= 10_500 && s.ts_ms <= 12_500));
        assert!(resp.items.iter().any(|s| s.ts_ms == 11_500));

        // 3. GET /trace/samples with event=1 + window
        let events = build_trace_events();
        assert!(!events.is_empty(), "expected at least one hotspot event");
        let ev1_ts = events[0].ts_ms;
        let (st, body) = route_request(
            "GET",
            "/trace/samples",
            "event=1&window=2.0&limit=50",
            "",
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let ev_resp: TraceSamplesResponse = serde_json::from_str(&body).expect("valid event samples json");
        assert_eq!(ev_resp.center_ts_ms, Some(ev1_ts));
        assert!(!ev_resp.items.is_empty());
        assert!(ev_resp.items.iter().all(|s| s.ts_ms.abs_diff(ev1_ts) <= 1_000));

        // 4. POST /trace/start keep=1 / clear=0 retains; default & keep=0 clear
        let (st, _) = route_request("POST", "/trace/start", "keep=1", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        assert_eq!(engine::TRACE_SAMPLES.lock().unwrap().len(), 9);

        let (st, _) = route_request("POST", "/trace/start", "clear=0", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        assert_eq!(engine::TRACE_SAMPLES.lock().unwrap().len(), 9);

        let (st, _) = route_request("POST", "/trace/start", "keep=0", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        assert!(engine::TRACE_SAMPLES.lock().unwrap().is_empty());

        *engine::TRACE_SAMPLES.lock().unwrap() = prev_samples;
        engine::TRACE_RECORDING.store(prev_rec, Ordering::Relaxed);
    }

    #[test]
    fn http_state_and_world_report_3d_telemetry_barriers_and_pitch_velocity() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let prev_tel = engine::TELEMETRY.read().unwrap().clone();

        {
            let mut t = engine::TELEMETRY.write().unwrap();
            t.mpc_ms = 1.42;
            t.eval_branches = 96;
            t.topology = wf_proto::WorldTopology::Landscape;
            t.min_clearance = 0.85;
            t.flick_state = wf_autopilot::FlickState::Restoring {
                move_dir: [1.0, 0.0, 0.0],
                matrix_seq: 1,
                frames_waited: 2,
            };
            t.active_replay_id = Some("run_2026_001".to_owned());
            t.cam_vel = 4.2;
            t.cam_accel = 29.0;
            t.cam_vel_yaw = 1.8;
            t.cam_vel_pitch = -0.35;
            t.active_barrier = Some(wf_spatial::telemetry::InteractiveBarrier {
                pos: [3.0, 1.0, 4.0],
                kind: wf_spatial::telemetry::InteractiveBarrierKind::DestructibleGrate,
            });
        }

        let (st, body) = route_request("GET", "/state", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let state: StateResponse = serde_json::from_str(&body).expect("valid state json");
        assert!((state.mpc_ms - 1.42).abs() < 1e-3);
        assert_eq!(state.eval_branches, 96);
        assert_eq!(state.topology, "Landscape");
        assert!((state.min_clearance - 0.85).abs() < 1e-3);
        assert!(state.flick_state.starts_with("Restoring"), "got {}", state.flick_state);
        assert_eq!(state.active_replay_id.as_deref(), Some("run_2026_001"));

        let (st, body) = route_request("GET", "/world", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let world: WorldSnapshotResponse = serde_json::from_str(&body).expect("valid world json");
        assert!((world.camera.vel_yaw - 1.8).abs() < 1e-3);
        assert!(
            (world.camera.vel_pitch - (-0.35)).abs() < 1e-3,
            "vel_pitch must report actual pitch velocity, not cam_accel (got {})",
            world.camera.vel_pitch
        );
        assert_eq!(world.interactive_barriers.len(), 1);
        assert_eq!(world.interactive_barriers[0].kind, "DestructibleGrate");
        assert_eq!(world.interactive_barriers[0].pos, [3.0, 1.0, 4.0]);

        *engine::TELEMETRY.write().unwrap() = prev_tel;
    }

    #[test]
    fn http_cors_options_and_state_headers_are_present() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shared = Arc::new(RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        }));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let shared_srv = shared.clone();
        let srv = std::thread::spawn(move || {
            for _ in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                handle_client(stream, &shared_srv, addr.port());
            }
        });

        let send_raw = |req: &str| -> String {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(req.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };

        let opt_resp = send_raw("OPTIONS /tune HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(opt_resp.starts_with("HTTP/1.1 204 "), "got: {opt_resp}");
        assert!(opt_resp.contains("Access-Control-Allow-Origin: *"));
        assert!(opt_resp.contains("Access-Control-Allow-Methods: GET, POST, OPTIONS"));
        assert!(opt_resp.contains("Access-Control-Allow-Headers: Content-Type"));

        let state_resp = send_raw("GET /state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert!(state_resp.starts_with("HTTP/1.1 200 "), "got: {state_resp}");
        assert!(state_resp.contains("Access-Control-Allow-Origin: *"));
        assert!(state_resp.contains("Access-Control-Allow-Methods: GET, POST, OPTIONS"));
        assert!(state_resp.contains("Access-Control-Allow-Headers: Content-Type"));

        srv.join().unwrap();
    }

    #[test]
    fn http_state_tune_and_reset_update_locomotion_policy_and_persist_toml() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let prev_cfg = engine::CONFIG.lock().unwrap().clone();
        let prev_tel = engine::TELEMETRY.read().unwrap().clone();

        let dir = std::env::temp_dir().join(format!("warframe_tas_dev_api_toml_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let toml_path = dir.join("tas.toml");
        std::fs::write(&toml_path, "hack_mode = \"manual\"\ncombat_on = false\n").unwrap();
        engine::set_tas_toml_path_override(Some(toml_path.clone()));

        {
            let mut c = engine::CONFIG.lock().unwrap();
            *c = engine::TasConfig::default();
        }
        {
            let mut t = engine::TELEMETRY.write().unwrap();
            t.detected_frame = wf_proto::FrameKind::Volt;
            t.active_vehicle = wf_proto::VehicleKind::None;
            t.active_family = "VoltSpeed".to_owned();
        }

        // Default GET /state reports allow_operator == false and detected/effective Volt.
        let (st, body) = route_request("GET", "/state", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let state: StateResponse = serde_json::from_str(&body).expect("valid state json");
        assert!(!state.locomotion.policy.allow_operator);
        assert_eq!(state.locomotion.detected_frame, wf_proto::FrameKind::Volt);
        assert_eq!(state.locomotion.effective_frame, wf_proto::FrameKind::Volt);
        assert_eq!(state.locomotion.active_family, "VoltSpeed");

        // POST /tune updates LocomotionPolicy and atomically saves tas.toml preserving other keys.
        let (st, body) = route_request(
            "POST",
            "/tune",
            "",
            r#"{"allow_operator":true,"allow_archwing":false,"allow_kdrive":false,"frame_source":"titania","allow_zephyr":false}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body={body}");
        let tune: serde_json::Value = serde_json::from_str(&body).expect("valid tune json");
        assert_eq!(tune["allow_operator"], true);
        assert_eq!(tune["allow_archwing"], false);
        assert_eq!(tune["allow_kdrive"], false);
        assert_eq!(tune["frame_source"], "titania");
        assert_eq!(tune["allow_zephyr"], false);

        // GET /state immediately reflects Manual(Titania) override over detected Volt.
        let (st, body) = route_request("GET", "/state", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let state: StateResponse = serde_json::from_str(&body).expect("valid state json");
        assert!(state.locomotion.policy.allow_operator);
        assert_eq!(state.locomotion.detected_frame, wf_proto::FrameKind::Volt);
        assert_eq!(state.locomotion.effective_frame, wf_proto::FrameKind::Titania);

        let saved = std::fs::read_to_string(&toml_path).unwrap();
        assert!(saved.contains("hack_mode = \"manual\""));
        assert!(saved.contains("combat_on = false"));
        assert!(saved.contains("allow_operator = true"));
        assert!(saved.contains("frame_source = \"titania\""));
        assert!(saved.contains("allow_zephyr = false"));

        // POST /tune/reset restores allow_operator = false and updates tas.toml.
        let (st, body) = route_request("POST", "/tune/reset", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200, "body={body}");
        let reset_tune: serde_json::Value = serde_json::from_str(&body).expect("valid reset tune json");
        assert_eq!(reset_tune["allow_operator"], false);
        assert_eq!(reset_tune["allow_archwing"], true);
        assert_eq!(reset_tune["frame_source"], "auto");
        assert_eq!(reset_tune["allow_zephyr"], true);

        let saved_after_reset = std::fs::read_to_string(&toml_path).unwrap();
        assert!(saved_after_reset.contains("allow_operator = false"));
        assert!(saved_after_reset.contains("frame_source = \"auto\""));

        engine::set_tas_toml_path_override(None);
        let _ = std::fs::remove_dir_all(&dir);
        *engine::CONFIG.lock().unwrap() = prev_cfg;
        *engine::TELEMETRY.write().unwrap() = prev_tel;
    }

    #[test]
    fn classify_post_node_click_retries_rollover_and_picks_mission_variant() {
        use crate::ui::launcher_worker::{classify_post_node_click, PostNodeClick};
        let bx = |text: &str, cx: f32, cy: f32| crate::ui_vision::OcrTextBox {
            text: text.to_owned(),
            min_x: cx - 0.03,
            min_y: cy - 0.01,
            max_x: cx + 0.03,
            max_y: cy + 0.01,
            center: [cx, cy],
            score: 1.0,
        };

        // 1. Hover-only (`NodeRollOver`): node + ZOOM OUT still visible -> RetryNode (never false Ok).
        let rollover_only = vec![bx("d UKKO", 0.36, 0.71), bx("УМЕНЬШИТЬ МАСШТАБ", 0.90, 0.95)];
        assert_eq!(classify_post_node_click(&rollover_only, "ukko"), PostNodeClick::RetryNode);

        // 2. Active Void Fissure opens variant picker ("РАЗРЫВ: АКСИ: ЗАХВАТ" above "ЗАХВАТ") ->
        //    must pick the plain standard Capture row, NOT the Fissure row that also contains "ЗАХВАТ".
        let fissure_popup = vec![
            bx("UKKO", 0.39, 0.47),
            bx("РАЗРЫВ: АКСИ: ЗАХВАТ", 0.45, 0.53),
            bx("ЗАХВАТ", 0.40, 0.61),
            bx("d UKKO", 0.36, 0.71),
            bx("УМЕНЬШИТЬ МАСШТАБ", 0.90, 0.95),
        ];
        assert!(matches!(
            classify_post_node_click(&fissure_popup, "ukko"),
            PostNodeClick::PickVariant(c, _) if (c[1] - 0.61).abs() < 1e-3
        ));

        // 3. Confirmation prompt -> Confirm.
        let confirm_popup = vec![bx("НАЧАТЬ ТАЙМЕР", 0.25, 0.12), bx("d UKKO", 0.36, 0.71)];
        assert!(matches!(
            classify_post_node_click(&confirm_popup, "ukko"),
            PostNodeClick::Confirm(c, _) if (c[0] - 0.25).abs() < 1e-3
        ));

        // 4. Countdown started / loading -> Launched.
        let countdown = vec![bx("ОТМЕНА", 0.20, 0.12), bx("d UKKO", 0.36, 0.71)];
        assert_eq!(classify_post_node_click(&countdown, "ukko"), PostNodeClick::Launched);
    }

    #[test]
    fn trace_summary_ignores_rejected_wall_clip_candidate_when_frame_is_clear() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let prev_samples = engine::TRACE_SAMPLES.lock().unwrap().clone();

        let mut clean = sample(20_000, 0.0, 14.0);
        clean.close_block = false;
        clean.arc_ok = true;
        clean.bj_reject = "wall_clip".to_owned();

        let mid = sample(20_250, 0.25, 14.0);

        let mut real_clip = sample(20_500, 0.5, 1.2);
        real_clip.close_block = true;
        real_clip.arc_ok = false;

        *engine::TRACE_SAMPLES.lock().unwrap() = vec![clean, mid, real_clip];
        let (st, body) = route_request("GET", "/trace/summary", "", "", &shared, DEFAULT_TAS_PORT);
        *engine::TRACE_SAMPLES.lock().unwrap() = prev_samples;

        assert_eq!(st, 200);
        let sum: TraceSummaryResponse = serde_json::from_str(&body).expect("valid summary json");
        assert_eq!(
            sum.wall_clips_seen, 1,
            "rejected wall_clip candidate on a clear frame must not increment wall_clips_seen"
        );
    }

    #[test]
    fn ocr_logging_writes_png_and_appends_ok_and_error_jsonl_records() {
        let dir = std::env::temp_dir().join(format!(
            "wf-tas-ocr-log-test-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        let (raw_name, prep_name, boxes_name) = ocr_triplet_names(100, 1);
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([12, 34, 56]));
        let (img_path, saved_raw) = save_ocr_image(&dir, &raw_name, &img).expect("save png");
        assert_eq!(saved_raw.as_deref(), Some("ocr_100_0001_raw.png"));
        assert!(img_path.is_file());

        let boxes = vec![crate::ui_vision::OcrTextBox {
            text: "UKKO".to_owned(),
            min_x: 0.3,
            min_y: 0.6,
            max_x: 0.4,
            max_y: 0.65,
            center: [0.35, 0.625],
            score: 0.99,
        }];
        append_ocr_log(
            &dir,
            &OcrLogEntry {
                ts_ms: 100,
                seq: 1,
                source: "launch_vision:ukko",
                engine: "paddleocr-ppocrv5",
                provider: Some("CUDAExecutionProvider"),
                window_rect: Some([0, 0, 1920, 1080]),
                raw_image: saved_raw.as_deref(),
                prep_image: Some(&prep_name),
                boxes_image: Some(&boxes_name),
                elapsed_ms: 42,
                boxes: Some(&boxes),
                error: None,
            },
        );
        append_ocr_log(
            &dir,
            &OcrLogEntry {
                ts_ms: 200,
                seq: 2,
                source: "ui_ocr",
                engine: "paddleocr-ppocrv5",
                provider: None,
                window_rect: None,
                raw_image: None,
                prep_image: None,
                boxes_image: None,
                elapsed_ms: 1,
                boxes: None,
                error: Some("окно Warframe скрыто"),
            },
        );

        let text = std::fs::read_to_string(dir.join("ocr.jsonl")).expect("read ocr.jsonl");
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).expect("valid jsonl line"))
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["source"], "launch_vision:ukko");
        assert_eq!(lines[0]["engine"], "paddleocr-ppocrv5");
        assert_eq!(lines[0]["provider"], "CUDAExecutionProvider");
        assert_eq!(lines[0]["raw_image"], "ocr_100_0001_raw.png");
        assert_eq!(lines[0]["prep_image"], "ocr_100_0001_prep.png");
        assert_eq!(lines[0]["boxes_image"], "ocr_100_0001_boxes.png");
        assert!(lines[0].get("image").is_none());
        assert!(lines[0].get("langs").is_none());
        assert_eq!(lines[0]["boxes"][0]["text"], "UKKO");
        assert!(lines[0]["error"].is_null());

        assert_eq!(lines[1]["source"], "ui_ocr");
        assert_eq!(lines[1]["engine"], "paddleocr-ppocrv5");
        assert!(lines[1]["provider"].is_null());
        assert!(lines[1]["raw_image"].is_null());
        assert!(lines[1]["prep_image"].is_null());
        assert!(lines[1]["boxes_image"].is_null());
        assert_eq!(lines[1]["error"], "окно Warframe скрыто");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ocr_triplet_names_formats_raw_prep_and_boxes_filenames() {
        #[cfg(not(windows))]
        {
            // Кадры OCR на Linux — под общим корнем данных, а не в текущей папке процесса.
            let root = std::path::PathBuf::from("/tmp/opencode/xdg-smoke");
            assert_eq!(ocr_log_dir_under(root.clone()), root.join("warframe-tools").join("ocr"));
        }
        #[cfg(windows)]
        assert_eq!(OCR_LOG_DIR, r"C:\Users\zwarder\Pictures\warframe-issues\ocr");
        assert_eq!(OCR_MAX_RETAINED_CALLS, 100);
        assert_eq!(
            ocr_triplet_names(1_796_578_348_422, 3),
            (
                "ocr_1796578348422_0003_raw.png".to_owned(),
                "ocr_1796578348422_0003_prep.png".to_owned(),
                "ocr_1796578348422_0003_boxes.png".to_owned(),
            )
        );
        assert_eq!(
            ocr_triplet_names(42, 12_345),
            (
                "ocr_42_12345_raw.png".to_owned(),
                "ocr_42_12345_prep.png".to_owned(),
                "ocr_42_12345_boxes.png".to_owned(),
            )
        );
    }

    #[test]
    fn prune_old_ocr_triplets_removes_oldest_calls_and_preserves_jsonl_and_other_files() {
        let dir = std::env::temp_dir().join(format!(
            "wf-tas-ocr-prune-test-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        // Non-existent dir must be a silent no-op.
        prune_old_ocr_triplets(&dir, 2);

        std::fs::create_dir_all(&dir).expect("mkdir");
        let touch = |name: &str, body: &str| {
            std::fs::write(dir.join(name), body).expect("write test file");
        };

        // Call 1 (oldest numerically: ts=99 < ts=100, even though "99" > "100" lexicographically) — legacy single PNG
        touch("ocr_99_0001.png", "legacy");
        // Call 2: ts=100, seq=2 — full triplet
        let (r2, p2, b2) = ocr_triplet_names(100, 2);
        touch(&r2, "r2");
        touch(&p2, "p2");
        touch(&b2, "b2");
        // Call 3: ts=100, seq=10 — partial triplet (e.g. errored call)
        let (r3, _, _) = ocr_triplet_names(100, 10);
        touch(&r3, "r3");
        // Call 4 (newest): ts=1000, seq=1 — full triplet
        let (r4, p4, b4) = ocr_triplet_names(1000, 1);
        touch(&r4, "r4");
        touch(&p4, "p4");
        touch(&b4, "b4");

        // Preserved non-OCR / metadata files and directory
        touch("ocr.jsonl", "{\"seq\":1}\n{\"seq\":2}\n");
        touch("notes.txt", "keep");
        touch("screenshot.png", "keep");
        touch("ocr_1_0001_extra.png", "keep");
        touch("ocr_bad_0001_raw.png", "keep");
        std::fs::create_dir_all(dir.join("ocr_1_0001_raw.png")).expect("mkdir decoy");

        // Under limit: nothing removed.
        prune_old_ocr_triplets(&dir, 4);
        assert!(dir.join("ocr_99_0001.png").is_file());
        assert!(dir.join(&r2).is_file());

        // Cap to 2 newest calls: (99, 1) and (100, 2) deleted; (100, 10) and (1000, 1) kept.
        prune_old_ocr_triplets(&dir, 2);

        assert!(!dir.join("ocr_99_0001.png").exists());
        assert!(!dir.join(&r2).exists());
        assert!(!dir.join(&p2).exists());
        assert!(!dir.join(&b2).exists());

        assert!(dir.join(&r3).is_file());
        assert!(dir.join(&r4).is_file());
        assert!(dir.join(&p4).is_file());
        assert!(dir.join(&b4).is_file());

        assert_eq!(
            std::fs::read_to_string(dir.join("ocr.jsonl")).expect("read jsonl"),
            "{\"seq\":1}\n{\"seq\":2}\n"
        );
        assert!(dir.join("notes.txt").is_file());
        assert!(dir.join("screenshot.png").is_file());
        assert!(dir.join("ocr_1_0001_extra.png").is_file());
        assert!(dir.join("ocr_bad_0001_raw.png").is_file());
        assert!(dir.join("ocr_1_0001_raw.png").is_dir());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_all_settings_and_reload_toml_round_trip() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved_cfg = engine::CONFIG.lock().unwrap().clone();
        let saved_esp = current_esp_config();
        let dir = std::env::temp_dir().join(format!(
            "wf-tas-persist-exit-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        let toml_path = dir.join("tas.toml");
        let abilities_path = dir.join("abilities.json");
        engine::set_tas_toml_path_override(Some(toml_path.clone()));
        crate::tas::abilities_store::set_config_path_override(Some(abilities_path));
        crate::tas::abilities_store::reset_for_tests();

        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let (st, _) = route_request(
            "POST",
            "/ctrl",
            "",
            r#"{"auto_aim":false,"weakpoint_only":true,"visible_only":false,"aim_fov_deg":360,"combat_range_m":185,"autofire":false,"allow_melee":true}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let (st, _) = route_request(
            "POST",
            "/esp/config",
            "",
            r#"{"enabled":true,"categories":["destructibles"],"exact":["ArgonCrystal"],"max_dist_m":4500}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        assert!((current_esp_config().max_dist_m - 4500.0).abs() < 1e-3);
        let (st, clamped_body) = route_request(
            "POST",
            "/esp/config",
            "",
            r#"{"max_dist_m":6200}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        assert!(clamped_body.contains("5000"));
        let (st, _) = route_request(
            "POST",
            "/esp/config",
            "",
            r#"{"max_dist_m":140}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);

        crate::tas::persist_all_settings();

        *engine::CONFIG.lock().unwrap() = engine::TasConfig::default();
        set_esp_config(EspConfigDto::default());
        engine::load_config_toml(None);

        let reloaded = engine::CONFIG.lock().unwrap().clone();
        let reloaded_esp = current_esp_config();
        assert!(!reloaded.auto_aim);
        assert!(reloaded.weakpoint_only);
        assert!(!reloaded.visible_only);
        assert!((reloaded.aim_fov_deg - 360.0).abs() < 1e-3);
        assert!((reloaded.combat_range_m - 185.0).abs() < 1e-3);
        assert!(!reloaded.autofire);
        assert!(reloaded.loadout.allow_melee);
        assert!(reloaded_esp.enabled);
        assert_eq!(reloaded_esp.categories, vec!["destructibles".to_owned()]);
        assert_eq!(reloaded_esp.exact, vec!["ArgonCrystal".to_owned()]);
        assert!((reloaded_esp.max_dist_m - 140.0).abs() < 1e-3);

        engine::set_tas_toml_path_override(None);
        crate::tas::abilities_store::set_config_path_override(None);
        crate::tas::abilities_store::reset_for_tests();
        *engine::CONFIG.lock().unwrap() = saved_cfg;
        set_esp_config(saved_esp);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_name_validation_blocks_traversal_and_empty() {
        assert!(sanitize_preset_name("").is_err());
        assert!(sanitize_preset_name("   ").is_err());
        assert!(sanitize_preset_name("../evil").is_err());
        assert!(sanitize_preset_name("a/b").is_err());
        assert!(sanitize_preset_name("a\\b").is_err());
        assert!(sanitize_preset_name(".hidden").is_err());
        assert_eq!(sanitize_preset_name("  Duviri Фарм 1  ").unwrap(), "Duviri Фарм 1");
    }

    #[test]
    fn preset_save_load_delete_round_trip_restores_ctrl_tune_and_esp() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved_cfg = engine::CONFIG.lock().unwrap().clone();
        let saved_esp = esp_config().read().unwrap().clone();
        let dir = std::env::temp_dir().join(format!(
            "wf-tas-presets-test-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        let presets_dir = dir.join("presets");
        engine::set_tas_toml_path_override(Some(dir.join("tas.toml")));
        crate::tas::abilities_store::set_config_path_override(Some(dir.join("abilities.json")));
        crate::tas::abilities_store::reset_for_tests();
        {
            let mut cfg = engine::CONFIG.lock().unwrap();
            cfg.aim_fov_deg = 145.0;
            cfg.combat_range_m = 88.0;
            cfg.weakpoint_only = true;
            cfg.locomotion.allow_archwing = false;
        }
        *esp_config().write().unwrap() = EspConfigDto {
            enabled: true,
            categories: vec!["containers".into()],
            exact: vec!["DuviriRockItemContainer".into()],
            max_dist_m: 180.0,
        };

        let listed = save_preset_in(&presets_dir, "Duviri").expect("save preset");
        assert_eq!(listed.presets, vec!["Duviri".to_owned()]);
        assert_eq!(listed.active.as_deref(), Some("Duviri"));

        // Mutate state away from saved values.
        {
            let mut cfg = engine::CONFIG.lock().unwrap();
            cfg.aim_fov_deg = 30.0;
            cfg.combat_range_m = 10.0;
            cfg.weakpoint_only = false;
            cfg.locomotion.allow_archwing = true;
        }
        *esp_config().write().unwrap() = EspConfigDto::default();

        load_preset_in(&presets_dir, "Duviri").expect("load preset");
        {
            let cfg = engine::CONFIG.lock().unwrap();
            assert!((cfg.aim_fov_deg - 145.0).abs() < 1e-3);
            assert!((cfg.combat_range_m - 88.0).abs() < 1e-3);
            assert!(cfg.weakpoint_only);
            assert!(!cfg.locomotion.allow_archwing);
        }
        let esp = esp_config().read().unwrap().clone();
        assert!(esp.enabled);
        assert_eq!(esp.categories, vec!["containers".to_owned()]);
        assert_eq!(esp.exact, vec!["DuviriRockItemContainer".to_owned()]);
        assert!((esp.max_dist_m - 180.0).abs() < 1e-3);

        let after_del = delete_preset_in(&presets_dir, "Duviri").expect("delete preset");
        assert!(after_del.presets.is_empty());
        assert_eq!(after_del.active, None);

        *engine::CONFIG.lock().unwrap() = saved_cfg;
        *esp_config().write().unwrap() = saved_esp;
        engine::set_tas_toml_path_override(None);
        crate::tas::abilities_store::reset_for_tests();
        crate::tas::abilities_store::set_config_path_override(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_abilities_get_post_delete_ctrl_and_state_round_trip() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });
        let dir = std::env::temp_dir().join(format!(
            "wf-tas-abilities-http-test-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        let abilities_path = dir.join("abilities.json");
        crate::tas::abilities_store::set_config_path_override(Some(abilities_path.clone()));
        crate::tas::abilities_store::reset_for_tests();

        // 1. GET /abilities returns default config and state.
        let (st, body) = route_request("GET", "/abilities", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let val: serde_json::Value = serde_json::from_str(&body).expect("valid abilities json");
        assert_eq!(val["config"]["enabled"], false);
        assert_eq!(val["state"]["enabled"], false);
        assert_eq!(val["state"]["slots"][0]["slot"], 1);

        // 2. POST /abilities patch toggles enabled and saves atomically.
        let (st, body) = route_request(
            "POST",
            "/abilities",
            "",
            r#"{"enabled":true}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body={body}");
        let val: serde_json::Value = serde_json::from_str(&body).expect("valid post abilities");
        assert_eq!(val["ok"], true);
        assert_eq!(val["config"]["enabled"], true);
        assert_eq!(val["state"]["enabled"], true);
        assert!(crate::tas::abilities_store::load_or_default(&abilities_path).enabled);

        // 3. POST /abilities patch upserts a profile and clamps invalid bounds.
        let (st, body) = route_request(
            "POST",
            "/abilities",
            "",
            r#"{
                "profile_key": "warframe:volt",
                "profile": {
                    "slots": [
                        { "mode": { "kind": "upkeep", "threshold_s": -1.0 }, "gesture": { "kind": "hold", "hold_ms": 50 }, "min_energy": -5.0, "auto_start": true },
                        { "mode": { "kind": "periodic", "interval_s": 0.1 }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false }
                    ]
                }
            }"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body={body}");
        let val: serde_json::Value = serde_json::from_str(&body).expect("valid upsert abilities");
        assert_eq!(val["ok"], true);
        assert_eq!(
            val["config"]["profiles"]["warframe:volt"]["slots"][0]["mode"]["threshold_s"],
            0.0
        );
        assert_eq!(
            val["config"]["profiles"]["warframe:volt"]["slots"][0]["gesture"]["hold_ms"],
            150
        );
        assert_eq!(
            val["config"]["profiles"]["warframe:volt"]["slots"][1]["mode"]["interval_s"],
            0.25
        );

        // 3b. POST /abilities patch accepts both enabled and profile_key+profile together.
        let (st, body) = route_request(
            "POST",
            "/abilities",
            "",
            r#"{
                "enabled": false,
                "profile_key": "warframe:default",
                "profile": {
                    "slots": [
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false }
                    ]
                }
            }"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body={body}");
        let val: serde_json::Value = serde_json::from_str(&body).expect("valid combined patch");
        assert_eq!(val["ok"], true);
        assert_eq!(val["config"]["enabled"], false);
        assert_eq!(val["state"]["enabled"], false);
        assert!(val["config"]["profiles"].get("warframe:default").is_some());
        assert!(val["config"]["profiles"].get("warframe:volt").is_some());

        // 4. POST /abilities accepts full AbilitySystemConfig (with profiles map).
        let (st, body) = route_request(
            "POST",
            "/abilities",
            "",
            r#"{
                "version": 1,
                "enabled": false,
                "profiles": {
                    "operator:default": {
                        "slots": [
                            { "mode": { "kind": "keep_active" }, "gesture": { "kind": "tap" }, "min_energy": 10.0, "auto_start": false },
                            { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                            { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                            { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false }
                        ]
                    }
                }
            }"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body={body}");
        let val: serde_json::Value = serde_json::from_str(&body).expect("valid full config");
        assert_eq!(val["ok"], true);
        assert_eq!(val["config"]["enabled"], false);
        assert!(val["config"]["profiles"].get("warframe:volt").is_none());
        assert!(val["config"]["profiles"].get("operator:default").is_some());

        // 5. Invalid POST /abilities payloads return 400.
        for bad in [
            "not json",
            "{}",
            r#"{"profile_key":"warframe:volt"}"#,
            r#"{"profile":{}}"#,
            r#"{"profile_key":"   ","profile":{}}"#,
        ] {
            let (st, _) = route_request("POST", "/abilities", "", bad, &shared, DEFAULT_TAS_PORT);
            assert_eq!(st, 400, "expected 400 for payload: {bad}");
        }

        // 6. DELETE /abilities/profile?key=... removes profile and persists.
        let (st, _) = route_request("DELETE", "/abilities/profile", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 400);

        let (st, body) = route_request(
            "DELETE",
            "/abilities/profile",
            "key=operator%3Adefault",
            "",
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body={body}");
        let val: serde_json::Value = serde_json::from_str(&body).expect("valid delete resp");
        assert_eq!(val["ok"], true);
        assert!(val["config"]["profiles"].get("operator:default").is_none());
        assert!(
            !crate::tas::abilities_store::load_or_default(&abilities_path)
                .profiles
                .contains_key("operator:default")
        );

        // 7. POST /ctrl toggles abilities and GET /state reflects abilities DTO.
        let (st, body) = route_request(
            "POST",
            "/ctrl",
            "",
            r#"{"abilities":true}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body={body}");
        let state: StateResponse = serde_json::from_str(&body).expect("valid ctrl state");
        assert!(state.abilities.enabled);

        let (st, body) = route_request("GET", "/state", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let state: StateResponse = serde_json::from_str(&body).expect("valid get state");
        assert!(state.abilities.enabled);

        let (st, body) = route_request(
            "POST",
            "/ctrl",
            "",
            r#"{"abilities":false}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        let state: StateResponse = serde_json::from_str(&body).expect("valid ctrl disable state");
        assert!(!state.abilities.enabled);

        crate::tas::abilities_store::reset_for_tests();
        crate::tas::abilities_store::set_config_path_override(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preset_round_trip_saves_abilities_and_loads_legacy_preset_without_abilities() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved_cfg = engine::CONFIG.lock().unwrap().clone();
        let saved_esp = esp_config().read().unwrap().clone();
        let dir = std::env::temp_dir().join(format!(
            "wf-tas-presets-abilities-test-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
        ));
        let abilities_path = dir.join("abilities.json");
        engine::set_tas_toml_path_override(Some(dir.join("tas.toml")));
        crate::tas::abilities_store::set_config_path_override(Some(abilities_path.clone()));
        crate::tas::abilities_store::reset_for_tests();

        let mut profile = AbilityProfile::default();
        profile.slots[1] = AbilitySlotRule {
            mode: AbilityRuleMode::Upkeep { threshold_s: 2.0 },
            gesture: CastGesture::Tap,
            min_energy: 30.0,
            auto_start: true,
        };
        crate::tas::abilities_store::set_enabled(true).expect("enable abilities");
        crate::tas::abilities_store::upsert_profile("warframe:volt".to_owned(), profile.clone())
            .expect("upsert volt");

        save_preset_in(&dir, "VoltSpeed").expect("save preset with abilities");

        // Mutate abilities store away, then reload preset and verify restoration.
        crate::tas::abilities_store::update_config(AbilitySystemConfig::default())
            .expect("clear abilities");
        assert!(!crate::tas::abilities_store::current_config().enabled);

        load_preset_in(&dir, "VoltSpeed").expect("load preset with abilities");
        let restored = crate::tas::abilities_store::current_config();
        assert!(restored.enabled);
        assert_eq!(restored.profiles.get("warframe:volt"), Some(&profile));

        // Backward compatibility: load a legacy preset JSON that omits the "abilities" key.
        let legacy_json = r#"{
            "version": 1,
            "ctrl": { "aim_fov_deg": 120.0 },
            "tune": {},
            "esp": { "enabled": false, "categories": [], "exact": [], "max_dist_m": 250.0 }
        }"#;
        std::fs::write(dir.join("LegacyNoAbilities.json"), legacy_json).unwrap();
        load_preset_in(&dir, "LegacyNoAbilities").expect("load legacy preset");
        assert!((engine::CONFIG.lock().unwrap().aim_fov_deg - 120.0).abs() < 1e-3);
        // Existing abilities config remains intact when legacy preset has no abilities field.
        let still_present = crate::tas::abilities_store::current_config();
        assert!(still_present.enabled);
        assert_eq!(still_present.profiles.get("warframe:volt"), Some(&profile));

        *engine::CONFIG.lock().unwrap() = saved_cfg;
        *esp_config().write().unwrap() = saved_esp;
        engine::set_tas_toml_path_override(None);
        crate::tas::abilities_store::reset_for_tests();
        crate::tas::abilities_store::set_config_path_override(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    const RELOAD_WAIT_PID: &str =
        "state() { sed -E 's/^.*\\) ([A-Z]) .*/\\1/' /proc/4242/stat 2>/dev/null; }; while [ \"$(state)\" != Z ] && [ -d /proc/4242 ]; do sleep 0.05; done; sleep 0.15;\n";

    #[test]
    #[cfg(target_os = "linux")]
    fn reload_script_without_build_and_default_port_is_exact() {
        let (exe, exe_dir, workdir) = ("/w/out/wf-bot", "/w/out", "/w");
        let script = "state() { sed -E 's/^.*\\) ([A-Z]) .*/\\1/' /proc/4242/stat 2>/dev/null; }; while [ \"$(state)\" != Z ] && [ -d /proc/4242 ]; do sleep 0.05; done; sleep 0.15;\n\
                      cd '/w/out' && exec '/w/out/wf-bot' >> '/w/out/wf-bot.log' 2>&1 < /dev/null\n";
        assert_eq!(
            reload_script(4242, exe, exe_dir, workdir, false, DEFAULT_TAS_PORT, false),
            script
        );
        // No repo root (empty workdir): a requested build is skipped, exactly as on Windows.
        assert_eq!(
            reload_script(4242, exe, exe_dir, "", true, DEFAULT_TAS_PORT, false),
            script
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn reload_script_with_build_and_custom_port_is_exact() {
        assert_eq!(
            reload_script(4242, "/w/out/wf-bot", "/w/out", "/w", true, 17999, true),
            "state() { sed -E 's/^.*\\) ([A-Z]) .*/\\1/' /proc/4242/stat 2>/dev/null; }; while [ \"$(state)\" != Z ] && [ -d /proc/4242 ]; do sleep 0.05; done; sleep 0.15;\n\
             cd '/w' && cargo build --release --bin wf-bot >> '/w/out/wf-bot.log' 2>&1;\n\
             cd '/w/out' && exec '/w/out/wf-bot' --port '17999' --headless >> \
             '/w/out/wf-bot.log' 2>&1 < /dev/null\n"
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn reload_script_single_quotes_paths_so_nothing_can_be_injected() {
        let (exe, exe_dir, workdir) = (
            "/home/x/it's dir/wf bot",
            "/home/x/it's dir",
            "/home/x/it's repo'; touch /tmp/pwned; '",
        );
        let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let script = reload_script(4242, exe, exe_dir, workdir, true, 17999, false);
        let log = format!("{exe_dir}/wf-bot.log");
        assert!(script.contains(&q(workdir)), "{script}");
        assert!(script.contains(&q(exe)), "{script}");
        assert!(script.contains(&q(&log)), "{script}");
        // The payload stays ONE quoted word: with the `'\''` idiom removed the script is exactly
        // the one for the de-quoted paths, so no `'` of a path can ever close the quoting.
        let bare = |s: &str| s.replace('\'', "");
        let unquoted = reload_script(
            4242,
            &bare(exe),
            &bare(exe_dir),
            &bare(workdir),
            true,
            17999,
            false,
        );
        assert_eq!(script.replace(r"'\''", ""), unquoted);
        // `sh` itself accepts the text: parse only, `-n` runs nothing.
        let parse = std::process::Command::new("sh")
            .args(["-n", "-c", &script])
            .output()
            .expect("sh");
        assert!(
            parse.status.success(),
            "{}",
            String::from_utf8_lossy(&parse.stderr)
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn reload_script_always_waits_for_the_old_pid_before_the_exec_line() {
        let (exe, exe_dir, workdir) = ("/w/out/wf-bot", "/w/out", "/w");
        let exec_line = "cd '/w/out' && exec '/w/out/wf-bot'";
        for build in [false, true] {
            for port in [DEFAULT_TAS_PORT, 17999] {
                let script = reload_script(4242, exe, exe_dir, workdir, build, port, false);
                assert!(script.starts_with(RELOAD_WAIT_PID), "{script}");
                assert!(
                    script[RELOAD_WAIT_PID.len()..].contains(exec_line),
                    "{script}"
                );
                assert!(script.ends_with("2>&1 < /dev/null\n"), "{script}");
                assert_eq!(
                    script.contains(" --port '17999' "),
                    port != DEFAULT_TAS_PORT,
                    "{script}"
                );
            }
        }
    }

    /// Живой прогон ожидания в `sh`: зомби (родитель не вызвал `wait`) — уже завершённый процесс, несуществующий
    /// PID не ждёт вовсе. Найдено живьём: `kill -0` видел зомби, и хелпер ждал вечно.
    #[test]
    #[cfg(target_os = "linux")]
    fn reload_wait_ends_on_a_zombie_and_on_a_missing_pid() {
        fn state(pid: u32) -> String {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|s| {
                    s.rsplit_once(')').map(|(_, tail)| tail.trim_start().chars().next().unwrap_or(' ').to_string())
                })
                .unwrap_or_default()
        }
        fn finishes_fast(script: &str) -> bool {
            let mut child = std::process::Command::new("sh")
                .args(["-c", script])
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while std::time::Instant::now() < deadline {
                if child.try_wait().unwrap().is_some() {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
            false
        }
        // После ожидания скрипт падает на `cd` в несуществующий каталог — это и есть «дождался».
        let script = |pid: u32| reload_script(pid, "/nonexistent/wf-bot", "/nonexistent", "", false, DEFAULT_TAS_PORT, false);
        // Этот тест — родитель и не вызывает `wait`, пока не проверит: ребёнок остаётся зомби.
        let mut zombie = std::process::Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
        let zpid = zombie.id();
        while state(zpid) != "Z" {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(finishes_fast(&script(zpid)), "helper must not wait for a zombie");
        zombie.wait().unwrap();
        assert!(finishes_fast(&script(u32::MAX)), "helper must not wait for a missing pid");
    }

    #[test]
    fn keybinds_http_get_post_capture_and_reset_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "wf_dev_api_keybinds_{}",
            std::process::id()
        ));
        let kb_path = dir.join("keybinds.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&kb_path, "# custom header\ntoggle_autopilot = \"F8\"\n").unwrap();

        engine::set_keybinds_toml_path_override(Some(kb_path.clone()));
        let shared = RwLock::new(Shared {
            snapshot: None,
            error: String::new(),
        });

        // 1. Capture toggle pauses and resumes global hotkey polling
        let (st, _) = route_request(
            "POST",
            "/keybinds/capture",
            "",
            r#"{"active":true}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200);
        assert!(engine::is_hotkey_capture_active());

        // 2. Valid POST /keybinds updates memory, clears capture mode, and persists preserving comments
        let (st, body) = route_request(
            "POST",
            "/keybinds",
            "",
            r#"{"toggle_autopilot":"f6","toggle_abilities":"g","toggle_esp":"Insert","cipher_hotkey":"z","toggle_combat":null}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 200, "body: {body}");
        assert!(!engine::is_hotkey_capture_active());
        let updated: wf_proto::KeybindsConfig = serde_json::from_str(&body).unwrap();
        assert_eq!(updated.toggle_autopilot, "F6");
        assert_eq!(updated.toggle_abilities.as_deref(), Some("G"));
        assert_eq!(updated.toggle_esp.as_deref(), Some("Insert"));
        assert_eq!(updated.cipher_hotkey, "Z");
        assert_eq!(updated.toggle_combat, None);

        let saved_toml = std::fs::read_to_string(&kb_path).unwrap();
        assert!(saved_toml.contains("# custom header"));
        assert!(saved_toml.contains("toggle_autopilot = \"F6\""));
        assert!(saved_toml.contains("toggle_abilities = \"G\""));

        // 3. Invalid key rejected with 400
        let (st, _) = route_request(
            "POST",
            "/keybinds",
            "",
            r#"{"cipher_hotkey":"Insert"}"#,
            &shared,
            DEFAULT_TAS_PORT,
        );
        assert_eq!(st, 400);

        // 4. GET /keybinds matches persisted state
        let (st, body) = route_request("GET", "/keybinds", "", "", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let fetched: wf_proto::KeybindsConfig = serde_json::from_str(&body).unwrap();
        assert_eq!(fetched, updated);

        // 5. POST /keybinds/reset restores defaults
        let (st, body) = route_request("POST", "/keybinds/reset", "", "{}", &shared, DEFAULT_TAS_PORT);
        assert_eq!(st, 200);
        let reset: wf_proto::KeybindsConfig = serde_json::from_str(&body).unwrap();
        assert_eq!(reset, wf_proto::KeybindsConfig::default());

        engine::set_keybinds_toml_path_override(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Маршрут обхода выбранных объектов по навмешу, отдельный поток (10 Гц), результат читает радар.
//!
//! Дейкстра от каждой точки кешируется, пока не изменились навмеш и набор точек; на каждом тике
//! пересчитывается только поиск от игрока. Точка вне навмеша или в недостижимой комнате получает
//! прямой отрезок со штрафом в матрице расстояний, чтобы планировщик предпочитал настоящие пути.

use crate::nav::{segment_distance_sq, Nav, Path, Search};
use crate::{is_selected, route, Object, Rarity, Shared};
use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Событийное пробуждение потока `router.rs` при изменении `avoid_gen`, фазы, `VISITED` или `ctrl`.
static ROUTER_WAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Типизированный запрос немедленной перестройки маршрута от `walk` / `walk_core` (Single Route Owner).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteInvalidation {
    ForwardBlocked,
    BannedLink,
    WallSeparated,
    OffCorridor,
}

static PENDING_INVALIDATION: Mutex<Option<RouteInvalidation>> = Mutex::new(None);

pub fn notify_dirty() {
    if let Ok(mut dirty) = ROUTER_WAKE.0.lock() {
        *dirty = true;
        ROUTER_WAKE.1.notify_all();
    }
}

#[allow(dead_code)]
pub fn request_invalidation(ev: RouteInvalidation) {
    if let Ok(mut slot) = PENDING_INVALIDATION.lock() {
        *slot = Some(ev);
    }
    notify_dirty();
}

fn take_invalidation() -> Option<RouteInvalidation> {
    PENDING_INVALIDATION.lock().ok().and_then(|mut slot| slot.take())
}

/// Режим жизненного цикла маршрута (ADR-0005):
/// - `Static`: строится один раз в мировых координатах, 0 Гц перестроек в покое (только событийная инвалидация).
/// - `Dynamic`: `Committed Prefix` + ленивая пересшивка `Dynamic Tail` не чаще 1–2 Гц при дрейфе цели.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RouteMode {
    #[default]
    Static,
    Dynamic,
}

impl RouteMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Dynamic => "dynamic",
        }
    }
}

pub static NAV: RwLock<Option<Arc<Nav>>> = RwLock::new(None);
/// Геометрия уровня из PhysX (только формы, закрывающие обзор, см. `aim::blocks_view`); пишет `reader::watch`.
pub static GEOM: RwLock<Option<Arc<crate::geometry::Geometry>>> = RwLock::new(None);
/// Полная статическая коллизия движения из PhysX (стены, перила, проёмы, перекрытия); для `walk` и `nav`.
pub static COLLISION: RwLock<Option<Arc<crate::geometry::Geometry>>> = RwLock::new(None);
/// Дополнительная статическая геометрия уровня (`Visual Static Geometry`, ADR-0011):
/// читается только при включённом live 3D HUD или при захвате сцены / `Run Replay`.
pub static VISUAL_STATIC: RwLock<Option<Arc<crate::geometry::GeometrySnap>>> = RwLock::new(None);
/// Включает live 3D HUD отрисовку геометрии уровня и подгрузку `VISUAL_STATIC`.
pub static LIVE_HUD_GEOM_ENABLED: AtomicBool = AtomicBool::new(false);
/// Потайловое 3D-поле зазоров (`Clearance Field`), кэшированное на диск и строящееся без блокировки старта.
pub static CLEARANCE: RwLock<Option<Arc<crate::geometry::WorldClearance>>> = RwLock::new(None);
/// Локальный `Flow Field` для активного/целевого `Tile` (ADR-0008), питает `Movement Core` и `MPC`.
pub static FLOW_FIELD: RwLock<Option<Arc<wf_nav::flow_field::LocalFlowField>>> = RwLock::new(None);
/// Живой локальный слой `Dynamic Obstacle` (25–30 м вокруг игрока: выдвигаемые барьеры, колонны, двери, лифты).
pub static DYNAMIC_OBSTACLES: RwLock<Vec<crate::geometry::DynamicObstacle>> = RwLock::new(Vec::new());
pub static ROUTE: RwLock<Option<Arc<Route>>> = RwLock::new(None);
pub static SELECTION: Mutex<Option<Selection>> = Mutex::new(None);
pub static RADAR_ON: AtomicBool = AtomicBool::new(false);
/// true — цепочка через все выбранные объекты, false — путь только до ближайшего (по длине пути от игрока).
pub static FULL_CHAIN: AtomicBool = AtomicBool::new(true);

const MAX_POINTS: usize = 400;

#[derive(Clone)]
pub struct Selection { pub exact: HashSet<String>, pub hierarchy: HashSet<String>, pub categories: HashSet<String>, pub rarity: [bool; 4] }

#[derive(Clone)]
pub struct Stop { pub pos: [f32; 3], #[allow(dead_code)] pub rarity: Rarity }
#[derive(Clone)]
pub struct Leg { pub pts: Vec<[f32; 3]>, pub jumps: Vec<bool> }
/// `unreachable` — выбранные объекты, до которых от игрока нет пути по навмешу (в маршрут не входят).
#[derive(Clone, Default)]
pub struct Route {
    pub stops: Vec<Stop>, pub legs: Vec<Leg>,
    /// Длина вдоль натянутого пути со всеми поворотами: до каждой точки нарастающим итогом и весь маршрут.
    pub cum: Vec<f32>, pub total: f32,
    pub jumps: usize, pub navmesh: bool, pub unreachable: usize, pub player_off_mesh: bool,
    /// Не вошли в цепочку из-за лимита точек; пары участков, которые не удалось распутать.
    #[allow(dead_code)]
    pub skipped: usize,
    #[allow(dead_code)]
    pub crossings: usize,
    /// Выбранных объектов нет, маршрут ведёт к целям миссии или активному сценарию.
    pub objective: bool,
    /// Подпись активного сценария и фазы (например, «Захват: цель», «Зачистка: ближайший враг»).
    pub label: Option<&'static str>,
    /// Помечать ли остановку посещённой в `walk::VISITED` при подходе (`false` для живых врагов, цели захвата и выхода).
    pub mark_visited: bool,
    /// Режим жизненного цикла маршрута (`Static Route` vs `Dynamic Route`, ADR-0005).
    pub mode: RouteMode,
    /// Монотонный номер поколения публикации маршрута (растёт только при реальной перестройке).
    pub generation: u64,
    /// Причина последней перестройки (`"init"`, `"avoid_zone"`, `"off_corridor"`, `"target_drift"` и т. п.).
    pub rebuild_reason: &'static str,
    /// Число ходовых сегментов с пробоем стены после `Corridor Integrity Guard` (норма: 0).
    pub wall_clips: usize,
    /// Высота активного выходного `Tile Portal` текущей комнаты (или цели внутри неё, ADR-0006).
    pub exit_portal_y: Option<f32>,
    /// Число точек ведущего `Committed Prefix` в `legs[0]` (для `Static Route` — весь `legs[0]`).
    pub committed_prefix_len: usize,
}

pub struct Cache { nav_id: usize, clearance_tiles: usize, avoid_key: Vec<[u32; 3]>, key: Vec<[u32; 3]>, searches: Vec<Search> }
/// Память между тиками: поиски от объектов, последний треугольник игрока, кэш `Static`/`Dynamic` маршрута и сценарии.
#[derive(Default)]
pub struct State {
    cache: Option<Cache>,
    last_player: Option<(usize, u32, Instant)>,
    last_nav: usize,
    last_nav_tris: usize,
    level_id: usize,
    extraction_latched: bool,
    order: Vec<[f32; 3]>,
    scenarios: crate::scenarios::Manager,
    generation: u64,
    cached_route: Option<Route>,
    cached_nav_id: usize,
    cached_mode: RouteMode,
    cached_label: Option<&'static str>,
    cached_goal: Option<[f32; 3]>,
    cached_blocked_gen: u64,
    cached_visited_len: usize,
    cached_sel_sig: u64,
    cached_at: Option<Instant>,
    cached_target_tile: Option<String>,
    last_exit_portal: Option<(String, f32)>,
    hpa: Option<(usize, usize, wf_nav::hpa::HpaGraph)>,
}

/// Гистерезис: прошлый порядок обхода и цель держатся, пока новый вариант не короче на 5 % + 3 м.
const SLACK: f32 = 1.05;
const SLACK_M: f32 = 3.0;
/// Объект считается тем же, если между тиками сдвинулся меньше (враги ходят).
const SAME_POINT: f32 = 2.0;

fn d3(a: [f32; 3], b: [f32; 3]) -> f32 { (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt() }

/// Точка из `pts`, ближайшая к `q` и не дальше SAME_POINT.
fn matched(q: [f32; 3], pts: &[[f32; 3]], used: &[bool]) -> Option<usize> {
    (0..pts.len()).filter(|&i| !used[i] && d3(pts[i], q) < SAME_POINT).min_by(|&a, &b| d3(pts[a], q).total_cmp(&d3(pts[b], q)))
}

/// Прошлый порядок обхода, если он длиннее нового плана не больше чем на гистерезис. Собранные остановки из него просто
/// выпадают, новые вставляются туда, где удлиняют путь меньше всего: раньше любое изменение набора строило порядок
/// заново, и после каждого подобранного объекта следующей могла стать точка позади.
fn keep_order(prev: &[[f32; 3]], pts: &[[f32; 3]], d: &[Vec<f32>], fresh: Vec<usize>) -> Vec<usize> {
    let mut used = vec![false; pts.len()];
    let mut old: Vec<usize> = prev.iter().filter_map(|&q| { let i = matched(q, pts, &used)?; used[i] = true; Some(i) }).collect();
    if old.is_empty() { return fresh; }
    for i in (0..pts.len()).filter(|&i| !used[i]) {
        let k = {
            let at = |k: usize| if k == 0 { 0 } else { old[k - 1] + 1 }; // узел матрицы перед позицией k (0 — игрок)
            let cost = |k: usize| d[at(k)][i + 1] + old.get(k).map_or(0.0, |&b| d[i + 1][b + 1] - d[at(k)][b + 1]);
            (0..=old.len()).min_by(|&a, &b| cost(a).total_cmp(&cost(b))).unwrap()
        };
        old.insert(k, i);
    }
    if route::length(d, &old) <= route::length(d, &fresh) * SLACK + SLACK_M { old } else { fresh }
}

/// Ближайшая проекция игрока `p` на ломаную участка `pts`: `(seg_idx, t, proj_pt, dist_xz)`.
/// Предпочитает сегменты на том же этаже и учитывает перепад высоты при сравнении кандидатов.
pub fn project_on_leg(pts: &[[f32; 3]], p: [f32; 3]) -> Option<(usize, f32, [f32; 3], f32)> {
    if pts.len() < 2 { return None; }
    let mut best_same: Option<(usize, f32, [f32; 3], f32)> = None;
    let mut best_any: Option<(usize, f32, [f32; 3], f32)> = None;
    let score = |q: [f32; 3], d: f32| d * d + (q[1] - p[1]).powi(2);
    for i in 0..pts.len() - 1 {
        let (a, b) = (pts[i], pts[i + 1]);
        let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
        let l2 = dx * dx + dz * dz;
        let t = if l2 > 1e-9 { (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let proj = [a[0] + dx * t, a[1] + (b[1] - a[1]) * t, a[2] + dz * t];
        let d_xz = (p[0] - proj[0]).hypot(p[2] - proj[2]);
        if best_any.is_none_or(|b| score(proj, d_xz) < score(b.2, b.3)) {
            best_any = Some((i, t, proj, d_xz));
        }
        if (proj[1] - p[1]).abs() < 4.5 && best_same.is_none_or(|b| score(proj, d_xz) < score(b.2, b.3)) {
            best_same = Some((i, t, proj, d_xz));
        }
    }
    best_same.or(best_any)
}

/// MM_FAKE=1: подкладывает до 12 точек на навмеше рядом с игроком, чтобы проверить маршрут там, где реальных объектов нет.
fn fake_objects(nav: Option<&Arc<Nav>>, player: [f32; 3]) -> Vec<Object> {
    if std::env::var_os("MM_FAKE").is_none() { return Vec::new(); }
    let Some(nav) = nav else { return Vec::new() };
    let c = nav.centroids_near(player, 90.0, 37);
    c.iter().take(12).map(|&pos| Object { pos, kind: "Fake".into(), hierarchy: vec![], categories: vec!["pickups".into()],
        projected: None, distance: d3(pos, player), rarity: Rarity::Rare, head: None, service: false }).collect()
}

/// Классифицирует режим жизненного цикла маршрута: `Dynamic` для движущихся целей (`Захват: цель`,
/// живые враги на зачистке) и `Static` для эвакуации, сбитой цели `[X]`, контейнеров и стационарных маркеров.
fn classify_route_mode(label: Option<&'static str>, objective: bool) -> RouteMode {
    if !objective {
        return RouteMode::Static;
    }
    match label {
        Some("Захват: цель") => RouteMode::Dynamic,
        Some(s) if s.starts_with("Зачистка:") && !s.contains("эвакуация") => RouteMode::Dynamic,
        _ => RouteMode::Static,
    }
}

fn selection_sig(sel: &Selection) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |b: u8| { h ^= b as u64; h = h.wrapping_mul(0x100000001b3); };
    for r in sel.rarity { mix(r as u8); }
    mix(sel.exact.len() as u8);
    mix(sel.hierarchy.len() as u8);
    mix(sel.categories.len() as u8);
    for s in &sel.categories { for &b in s.as_bytes() { mix(b); } }
    h
}

/// Строит маршрут с учётом двухрежимной модели (`Static Route` / `Dynamic Route` + `Committed Prefix` / `Dynamic Tail`)
/// и обязательного `Corridor Integrity Guard` (ADR-0005).
fn build_with_lifecycle(
    player: [f32; 3],
    selected: &[&Object],
    nav: Option<&Arc<Nav>>,
    state: &mut State,
    snap: f32,
    full: bool,
    allow_any_fallback: bool,
    objective: bool,
    label: Option<&'static str>,
    mark_visited: bool,
    sel_sig: u64,
    visited_len: usize,
) -> Route {
    let mode = classify_route_mode(label, objective);
    if !player.iter().all(|v| v.is_finite()) {
        return state.cached_route.clone().unwrap_or_else(|| {
            Route { unreachable: selected.len(), objective, label, mark_visited, mode, ..Route::default() }
        });
    }
    let Some(nv) = nav else {
        state.cached_route = None;
        return Route { unreachable: selected.len(), objective, label, mark_visited, mode, ..Route::default() };
    };
    let nav_id = Arc::as_ptr(nv) as usize;
    let tp = crate::walk::tune();
    let blocked_gen = crate::walk::blocked_gen();
    let now = Instant::now();

    // Дешёвая оценка позиции текущей цели для dirty-check (0 Dijkstra в покое).
    let primary_goal = state.cached_goal.and_then(|prev_g| {
        selected.iter().min_by(|a, b| d3(a.pos, prev_g).total_cmp(&d3(b.pos, prev_g))).map(|o| o.pos)
    }).or_else(|| selected.iter().min_by(|a, b| a.distance.total_cmp(&b.distance)).map(|o| o.pos));
    let target_tile = primary_goal.and_then(|g| crate::cache::locate_tile(g).map(|(t, _)| t.tile_id));

    let mut rebuild_reason: &'static str = "init";
    let mut prefix_anchor: Option<(Path, [f32; 3])> = None;
    let invalidation = take_invalidation();

    if let Some(inv) = invalidation {
        rebuild_reason = match inv {
            RouteInvalidation::ForwardBlocked => "invalidation_forward_blocked",
            RouteInvalidation::BannedLink => "invalidation_banned_link",
            RouteInvalidation::WallSeparated => "invalidation_wall_separated",
            RouteInvalidation::OffCorridor => "invalidation_off_corridor",
        };
    } else if let Some(ref cached) = state.cached_route {
        let same_ctx = state.cached_nav_id == nav_id
            && state.cached_label == label
            && state.cached_mode == mode
            && state.cached_visited_len == visited_len
            && (objective || state.cached_sel_sig == sel_sig)
            && !cached.legs.is_empty();
        if !same_ctx {
            rebuild_reason = if state.cached_nav_id != nav_id {
                // Если обновился `Nav` того же уровня (фоновая достройка `PhysX Surface Graph`, ADR-0006),
                // сохраняем текущий `Committed Prefix` (~15–20 м впереди), чтобы коридор под ногами не дёрнулся.
                let same_level_upgrade = state.cached_label == label
                    && !cached.legs.is_empty()
                    && nv.triangles().abs_diff(state.last_nav_tris) <= 10;
                if same_level_upgrade {
                    let leg0 = &cached.legs[0];
                    if let Some((seg_i, _t, proj_pt, d_xz)) = project_on_leg(&leg0.pts, player) {
                        if d_xz <= tp.static_off_corridor_m.clamp(3.0, 20.0) && seg_i + 1 < leg0.pts.len() {
                            let mut p_pts = vec![proj_pt];
                            let mut p_jumps = Vec::new();
                            let mut p_free = Vec::new();
                            let mut acc = 0.0f32;
                            let mut k = seg_i;
                            while k < leg0.jumps.len() && p_pts.len() < 4 && acc < 18.0 {
                                let nxt = leg0.pts[k + 1];
                                acc += d3(*p_pts.last().unwrap(), nxt);
                                p_pts.push(nxt);
                                p_jumps.push(leg0.jumps[k]);
                                p_free.push(false);
                                k += 1;
                                if leg0.jumps[k - 1] { break; }
                            }
                            if p_pts.len() >= 2 {
                                let anchor = *p_pts.last().unwrap();
                                prefix_anchor = Some((Path { pts: p_pts, jumps: p_jumps, free: p_free }, anchor));
                            }
                        }
                    }
                    "physx_surface_upgrade"
                } else {
                    "nav_changed"
                }
            } else if state.cached_label != label {
                "phase_changed"
            } else if state.cached_visited_len != visited_len {
                "stop_visited"
            } else {
                "selection_changed"
            };
        } else {
            let leg0 = &cached.legs[0];
            let proj = project_on_leg(&leg0.pts, player);
            let player_grounded = crate::walk::telemetry().grounded;
            let off_corridor = proj.is_none_or(|(_, _, pr, d_xz)| {
                d_xz > tp.static_off_corridor_m.clamp(3.0, 20.0)
                    || (player_grounded && (pr[1] - player[1]).abs() > 4.5)
                    || (player_grounded && d_xz > 7.5 && (pr[1] - player[1]).abs() < 0.8
                        && state.cached_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(1600))
                        && COLLISION.read().unwrap().as_deref().is_some_and(|g| {
                            g.blocked(
                                [player[0], player[1] + 1.05, player[2]],
                                [pr[0], pr[1] + 1.05, pr[2]],
                            )
                        }))
            });
            let blocked_changed = blocked_gen != state.cached_blocked_gen;
            let blocked_hits_corridor = blocked_changed && {
                let bz = crate::walk::active_blocked_zones();
                let start_i = proj.map_or(0, |p| p.0);
                leg0.pts[start_i..].windows(2)
                    .any(|edge| bz.iter().any(|&(p, r)| segment_distance_sq(p, edge[0], edge[1]) < (r + 1.0).powi(2)))
            };
            let goal_drift = match (state.cached_goal, primary_goal) {
                (Some(cg), Some(pg)) => d3(cg, pg),
                (None, None) => 0.0,
                _ => f32::MAX,
            };

            if off_corridor {
                rebuild_reason = "off_corridor";
            } else if blocked_hits_corridor {
                rebuild_reason = "blocked_zone";
            } else if mode == RouteMode::Static {
                if goal_drift <= 1.8 {
                    // `Static Route`: 0 Гц перестроек в покое!
                    state.cached_blocked_gen = blocked_gen;
                    return cached.clone();
                }
                rebuild_reason = "goal_changed";
            } else {
                // `Dynamic Route`: держим замороженный маршрут, пока цель не сдвинулась заметно и не прошёл кулдаун.
                let cooldown = state.cached_at.is_some_and(|t| t.elapsed() < Duration::from_millis(tp.dyn_replan_ms.clamp(150, 3000)));
                let tile_changed = target_tile.is_some() && state.cached_target_tile != target_tile;
                let drift_thresh = tp.dyn_target_drift_m.clamp(2.0, 20.0);
                if cooldown || (goal_drift < drift_thresh && !tile_changed) {
                    state.cached_blocked_gen = blocked_gen;
                    return cached.clone();
                }
                rebuild_reason = if tile_changed { "target_tile" } else { "target_drift" };

                // Проверяем Q8: держим `Committed Prefix` (~20 м впереди), если цель остаётся спереди и не в ближней погоне (< 18 м).
                if let (Some((seg_i, _t, proj_pt, _)), Some(pg)) = (proj, primary_goal) {
                    let dist_to_target = (pg[0] - player[0]).hypot(pg[2] - player[2]);
                    let next_pt = leg0.pts[(seg_i + 1).min(leg0.pts.len() - 1)];
                    let fwd = [next_pt[0] - proj_pt[0], next_pt[2] - proj_pt[2]];
                    let flen = fwd[0].hypot(fwd[1]);
                    let to_t = [pg[0] - player[0], pg[2] - player[2]];
                    let tlen = to_t[0].hypot(to_t[1]);
                    let dot = if flen > 1e-3 && tlen > 1e-3 {
                        (fwd[0] * to_t[0] + fwd[1] * to_t[1]) / (flen * tlen)
                    } else {
                        1.0
                    };
                    if dot < -0.2 {
                        rebuild_reason = "target_reverse";
                    } else if dist_to_target >= 18.0 && seg_i + 1 < leg0.pts.len() {
                        // Собираем `Committed Prefix` до ~20 м (или 2 вершин) вперёд по неизменному коридору.
                        let mut p_pts = vec![proj_pt];
                        let mut p_jumps = Vec::new();
                        let mut p_free = Vec::new();
                        let mut acc = 0.0f32;
                        let mut k = seg_i;
                        while k < leg0.jumps.len() && p_pts.len() < 4 && acc < 20.0 {
                            let nxt = leg0.pts[k + 1];
                            acc += d3(*p_pts.last().unwrap(), nxt);
                            p_pts.push(nxt);
                            p_jumps.push(leg0.jumps[k]);
                            p_free.push(false);
                            k += 1;
                            if leg0.jumps[k - 1] { break; }
                        }
                        if p_pts.len() >= 2 {
                            let anchor = *p_pts.last().unwrap();
                            prefix_anchor = Some((Path { pts: p_pts, jumps: p_jumps, free: p_free }, anchor));
                        }
                    }
                }
            }
        }
    }

    let anchor_len = prefix_anchor.as_ref().map(|(p, _)| p.pts.len());
    let mut r = build(player, selected, Some(nv), state, snap, full, allow_any_fallback, prefix_anchor);
    if !r.stops.is_empty() && !r.legs.is_empty() {
        state.generation = state.generation.wrapping_add(1).max(1);
    }
    r.objective = objective;
    r.label = label;
    r.mark_visited = mark_visited;
    r.mode = mode;
    r.generation = state.generation;
    r.rebuild_reason = rebuild_reason;
    r.committed_prefix_len = r.legs.first().map_or(0, |leg0| {
        if mode == RouteMode::Static {
            leg0.pts.len()
        } else if let Some(alen) = anchor_len {
            alen.min(leg0.pts.len())
        } else {
            // Первичная постройка Dynamic Route: ведущий коридор до 4 точек / 20 м до первого прыжка.
            let mut acc = 0.0f32;
            let mut count = 1usize;
            while count < leg0.pts.len() && count < 4 && acc < 20.0 {
                acc += d3(leg0.pts[count - 1], leg0.pts[count]);
                let is_jump = leg0.jumps.get(count - 1).copied().unwrap_or(false);
                count += 1;
                if is_jump { break; }
            }
            count.min(leg0.pts.len())
        }
    });

    if !r.stops.is_empty() && !r.legs.is_empty() {
        state.cached_route = Some(r.clone());
        state.cached_nav_id = nav_id;
        state.cached_mode = mode;
        state.cached_label = label;
        state.cached_goal = primary_goal.or_else(|| r.stops.first().map(|s| s.pos));
        state.cached_blocked_gen = blocked_gen;
        state.cached_visited_len = visited_len;
        state.cached_sel_sig = sel_sig;
        state.cached_at = Some(now);
        state.cached_target_tile = r.stops.first().and_then(|s| crate::cache::locate_tile(s.pos).map(|(t, _)| t.tile_id));
    } else {
        state.cached_route = None;
    }
    r
}

/// Строит маршрут по директиве сценария: при недостижимости всех основных целей использует запасные (`fallback`).
fn build_directive(
    player: [f32; 3],
    dir: &crate::scenarios::Directive<'_>,
    nav: Option<&Arc<Nav>>,
    state: &mut State,
    sel_sig: u64,
    visited_len: usize,
) -> Route {
    let full = dir.style == crate::scenarios::RoutingStyle::Chain;
    let mut r = build_with_lifecycle(
        player, &dir.targets, nav, state, dir.snap, full, dir.extraction,
        true, Some(dir.phase), dir.mark_visited, sel_sig, visited_len,
    );
    if r.stops.is_empty() && !dir.fallback.is_empty() {
        r = build_with_lifecycle(
            player, &dir.fallback, nav, state, dir.fallback_snap, full, dir.extraction,
            true, Some(dir.phase), dir.mark_visited, sel_sig, visited_len,
        );
    }
    r
}

/// Маршрут только по проходимым участкам: в него входят объекты, лежащие в той же связной части навмеша, что
/// и игрок. Прямых «запасных» отрезков нет: недостижимые объекты просто не попадают в маршрут.
fn compute(snap: &crate::Snapshot, sel: &Selection, nav: Option<&Arc<Nav>>, state: &mut State) -> Route {
    // Берём самую свежую позицию игрока (500+ Гц), а не 20 Гц снимок: на паркуре (15 м/с) снимок отставал на 2–3 м.
    let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
    let mode = *crate::scenarios::MODE.lock().unwrap();
    let nav_tris = nav.map_or(0, |n| n.triangles());
    let level_changed = nav_tris < 800
        || state.last_nav_tris == 0
        || nav_tris.abs_diff(state.last_nav_tris) > 300;
    if level_changed {
        state.extraction_latched = false;
        if state.last_nav_tris != nav_tris {
            state.cached_route = None;
            state.last_exit_portal = None;
        }
        state.last_nav_tris = nav_tris;
        state.level_id = state.level_id.wrapping_add(1).max(1);
    }
    let level_key = state.level_id;
    if crate::scenarios::is_extraction_unlocked(&snap.objects) {
        state.extraction_latched = true;
    }
    let now = Instant::now();
    let sel_sig = selection_sig(sel);
    let visited = crate::walk::VISITED.lock().unwrap().clone();
    let visited_len = visited.len();

    // При ручном выборе сценария он всегда управляет маршрутом (а «Отрисовка» просто рисует метки).
    if matches!(mode, crate::scenarios::Mode::Manual(_)) {
        return match state.scenarios.tick(mode, level_key, &snap.objects, now) {
            Some(dir) => build_directive(player, &dir, nav, state, sel_sig, visited_len),
            None => Route { navmesh: nav.is_some(), objective: true, ..Route::default() },
        };
    }

    let dir = if mode == crate::scenarios::Mode::Auto {
        state.scenarios.tick(mode, level_key, &snap.objects, now)
    } else {
        let _ = state.scenarios.tick(crate::scenarios::Mode::Off, level_key, &snap.objects, now);
        None
    };

    // После успешного прохождения миссии (активна фаза эвакуации) маршрут всегда ведёт на выход,
    // даже если во вкладке «Отрисовка» выбраны контейнеры, враги или другие объекты.
    if let Some(ref d) = dir {
        if d.extraction {
            return build_directive(player, d, nav, state, sel_sig, visited_len);
        }
    }
    if mode == crate::scenarios::Mode::Auto {
        let exits: Vec<&Object> = snap.objects.iter().filter(|o| crate::scenarios::is_exit_marker(o)).collect();
        let any_objective = snap.objects.iter().any(|o| o.categories.iter().any(|c| c == "objectives") && !crate::scenarios::is_exit_marker(o));
        let active_combat_objective = snap.objects.iter().any(|o| {
            crate::scenarios::is_capture_marker(o) || crate::scenarios::is_enemy_zone_marker(o)
        });
        if !exits.is_empty() && !active_combat_objective && (state.extraction_latched || !any_objective) {
            if let Ok(mut st) = crate::scenarios::STATUS.lock() {
                st.phase = "Эвакуация";
            }
            return build_with_lifecycle(
                player, &exits, nav, state, EXTRACTION_SNAP, false, true,
                true, Some("Эвакуация"), false, sel_sig, visited_len,
            );
        }
    }

    let fake = fake_objects(nav, player);
    // Остановки, до которых автоход уже дошёл, в маршрут не входят.
    let fresh = |o: &&Object| !visited.iter().any(|v| d3(*v, o.pos) < crate::walk::VISITED_R);
    let selected: Vec<&Object> = snap.objects.iter().chain(fake.iter())
        .filter(|o| is_selected(o, &sel.exact, &sel.hierarchy, &sel.categories, &sel.rarity)).filter(fresh).collect();

    let full_cfg = FULL_CHAIN.load(Ordering::Relaxed);
    if !selected.is_empty() {
        return build_with_lifecycle(
            player, &selected, nav, state, 0.0, full_cfg, false,
            false, None, true, sel_sig, visited_len,
        );
    }

    // Выбранных объектов нет: в «Авто» маршрут ведёт активный сценарий миссии; иначе — общие маркеры цели.
    if let Some(d) = dir {
        return build_directive(player, &d, nav, state, sel_sig, visited_len);
    }

    let objectives: Vec<&Object> = snap.objects.iter()
        .filter(|o| o.categories.iter().any(|c| c == "objectives")).collect();
    let has_exit = objectives.iter().any(|o| crate::scenarios::is_exit_marker(o));
    build_with_lifecycle(
        player, &objectives, nav, state, if has_exit { EXTRACTION_SNAP } else { OBJECTIVE_SNAP }, full_cfg, has_exit,
        true, None, false, sel_sig, visited_len,
    )
}

/// Цель миссии вне навмеша (цель захвата забралась на уступ без сетки: проверено, 6 м над полом) ведёт к ближайшей
/// точке навмеша в части игрока не дальше этого. Выбранные объекты так не притягиваются: недостижимые просто не входят.
const OBJECTIVE_SNAP: f32 = 15.0;
/// Для эвакуации допуск шире: зелёный маркер часто висит глубоко в шлюзе посадочного корабля за краем навмеша.
const EXTRACTION_SNAP: f32 = 30.0;

/// `snap` — на сколько метров объект вне навмеша притягивается к ближайшему треугольнику части игрока (0 — нет).
/// `full` — true: полная цепочка обхода; false: путь только до ближайшего объекта по длине пути.
/// `allow_any_fallback` — для эвакуации разрешает привязку к ближайшему достижимому полу даже при перекрытом луче.
fn capture_approach(geom: &crate::geometry::Geometry, from: [f32; 3], target: [f32; 3]) -> Option<Vec<[f32; 3]>> {
    let dx = target[0] - from[0];
    let dz = target[2] - from[2];
    let distance = dx.hypot(dz);
    if !(1.85..=12.0).contains(&distance) || (target[1] - from[1]).abs() > 2.5 {
        return None;
    }
    let travel = distance - 0.8;
    let samples = travel.ceil() as usize;
    let mut points = Vec::with_capacity(samples);
    let mut prev = from;
    for i in 1..=samples {
        let t = travel * i as f32 / (distance * samples as f32);
        let (x, z) = (from[0] + dx * t, from[2] + dz * t);
        let upper = prev[1] + 0.65;
        let floor = geom.raycast([x, upper, z], [x, prev[1] - 0.65, z])?;
        let next = [x, upper - 1.3 * floor, z];
        if geom.corridor_sweep(prev, next, crate::geometry::Capsule::STANDING.radius).is_some() {
            return None;
        }
        points.push(next);
        prev = next;
    }
    ((prev[1] - target[1]).abs() < 1.4).then_some(points)
}

fn build(
    player: [f32; 3],
    selected: &[&Object],
    nav: Option<&Arc<Nav>>,
    state: &mut State,
    snap: f32,
    full: bool,
    allow_any_fallback: bool,
    prefix_anchor: Option<(Path, [f32; 3])>,
) -> Route {
    let Some(nv) = nav else { return Route { unreachable: selected.len(), ..Route::default() } };
    let nav_id = Arc::as_ptr(nv) as usize;
    if state.last_nav != nav_id {
        state.last_nav = nav_id;
        state.last_exit_portal = None;
        crate::walk::clear_blocked_zones();
    }
    if selected.is_empty() { return Route { navmesh: true, ..Route::default() }; }
    let blocked = crate::walk::active_blocked_zones();
    let blocked_r = blocked.iter().map(|&(_, r)| r).fold(0.0f32, f32::max);
    let avoid: Vec<[f32; 3]> = blocked.into_iter().map(|(p, _)| p).collect();
    // В прыжке или на нестандартной поверхности игрок бывает вне навмеша: до 3 с держимся за последний треугольник.
    // Выше 3 м над полом (рывок, прыжок через провал) берём треугольник, с которого прыгнули: пол под игроком в полёте
    // бывает этажом ниже, и путь от него вёл назад к лестнице.
    let mut ptri = nv.locate(player);
    match ptri {
        Some(t) => state.last_player = Some((nav_id, t, std::time::Instant::now())),
        None => ptri = nv.locate_air(player)
            .or_else(|| state.last_player.filter(|&(id, _, at)| id == nav_id && at.elapsed() < Duration::from_secs(3)).map(|x| x.1))
            .or_else(|| nv.locate_player(player)),
    }
    let Some(mut ptri) = ptri else {
        return Route { navmesh: true, player_off_mesh: true, unreachable: selected.len(), ..Route::default() };
    };
    let mut pcomp = nv.component(ptri);
    let (avoid_r, avoid_pen) = (crate::walk::avoid_radius().max(blocked_r), crate::walk::active_blocked_penalty());
    let coll = COLLISION.read().unwrap().clone();
    let geom_ref = coll.as_deref();
    let clearance = CLEARANCE.read().unwrap().clone();
    let active_tile = crate::cache::locate_tile(player).map(|(t, _)| t);
    let tile_box = active_tile.as_ref().map(|tp| (tp.world_lo, tp.world_hi));
    // Для одиночной цели (!full) предсказываем (goal_hint, exit_portal_y) по кэшу тайла,
    // чтобы обойтись одним проходом A* вместо двух полных Дейкстр.
    let mut single_goal = if !full && selected.len() == 1 {
        let pos = selected[0].pos;
        nv.locate(pos)
            .filter(|&t| nv.component(t) == pcomp)
            .map(|t| (t, pos))
            .or_else(|| nv.nearest_in_clear(pos, pcomp, None, snap, geom_ref, allow_any_fallback))
    } else {
        None
    };
    // Если игрок оказался на изолированном островке/тайле навмеша (`pcomp` не содержит ни одной цели),
    // 1) притягиваем старт к компоненте цели в радиусе `EXTRACTION_SNAP` (30 м),
    // 2) иначе ведём к ближайшему к цели краю `pcomp` (обычно закрытая дверь на стыке тайлов), чтобы пройти в `ecomp`.
    let mut frontier_goal: Option<(u32, [f32; 3])> = None;
    if !full && !selected.is_empty() && single_goal.is_none() {
        let any_in_pcomp = selected.iter().any(|o| {
            nv.locate(o.pos).is_some_and(|t| nv.component(t) == pcomp)
                || nv.nearest_in_clear(o.pos, pcomp, None, snap, geom_ref, allow_any_fallback).is_some()
        });
        if !any_in_pcomp {
            let mut bridged = false;
            for o in selected {
                if let Some(et) = nv.locate(o.pos).or_else(|| nv.locate_player(o.pos)) {
                    let ecomp = nv.component(et);
                    if ecomp != pcomp {
                        if let Some((pt_alt, _)) = nv.nearest_in_clear(player, ecomp, None, 55.0, geom_ref, true) {
                            ptri = pt_alt;
                            pcomp = ecomp;
                            if selected.len() == 1 {
                                single_goal = Some((et, o.pos));
                            }
                            bridged = true;
                            break;
                        }
                    }
                }
            }
            if !bridged {
                if let Some(o) = selected.first() {
                    if let Some((ft, fpt)) = nv.nearest_in_clear(o.pos, pcomp, None, 500.0, geom_ref, true) {
                        if d3(fpt, player) > 1.2 {
                            frontier_goal = Some((ft, fpt));
                            if selected.len() == 1 {
                                single_goal = Some((ft, fpt));
                            }
                        }
                    }
                }
            }
        }
    }
    let predicted_exit_y = if !full {
        match (&active_tile, single_goal) {
            (Some(tp), Some((_, gpt))) if tp.contains_world(gpt, 1.5) => Some(gpt[1]),
            (Some(tp), _) => state.last_exit_portal.as_ref().filter(|(id, _)| id == &tp.tile_id).map(|&(_, y)| y),
            (None, Some((_, gpt))) => Some(gpt[1]),
            (None, None) => None,
        }
    } else {
        None
    };
    let mut psearch = nv.search_avoiding_portal_ex(
        ptri, player, &avoid, avoid_r, avoid_pen,
        predicted_exit_y, tile_box, clearance.as_deref(), single_goal,
    );
    let collect_cand = |comp: u32, search: &Search| -> Vec<(&Object, u32, [f32; 3])> {
        selected.iter().filter_map(|&o|
            nv.locate(o.pos)
                .filter(|&t| nv.cost(search, t, o.pos).is_some())
                .map(|t| (o, t, o.pos))
                .or_else(|| nv.nearest_in_clear(o.pos, comp, Some(search), snap, geom_ref, allow_any_fallback).map(|(t, c)| (o, t, c)))
        ).collect()
    };
    let mut cand = collect_cand(pcomp, &psearch);
    // Если игрок оказался на изолированном островке навмеша (карниз/клумба/поребрик без связи с основным полом),
    // привязываем старт к ближайшему треугольнику связной компоненты цели в радиусе 15 м, чтобы маршрут не пропадал.
    if cand.is_empty() {
        let target_comp = selected.iter().find_map(|o| nv.locate(o.pos).map(|t| nv.component(t)));
        if let Some(tc) = target_comp.filter(|&tc| tc != pcomp) {
            if let Some((alt_tri, alt_pt)) = nv.nearest_in_clear(player, tc, None, 15.0, None, true) {
                psearch = nv.search_avoiding_portal_ex(
                    alt_tri, alt_pt, &avoid, avoid_r, avoid_pen,
                    None, None, clearance.as_deref(), None,
                );
                cand = collect_cand(tc, &psearch);
            }
        }
        if cand.is_empty() {
            if let (Some((ft, fpt)), Some(&o0)) = (frontier_goal, selected.first()) {
                if nv.cost(&psearch, ft, fpt).is_some() {
                    cand.push((o0, ft, fpt));
                }
            }
        }
    }
    let used_frontier = frontier_goal.is_some();
    let unreachable = if used_frontier { selected.len() } else { selected.len() - cand.len() };
    cand.sort_by(|a, b| a.0.distance.total_cmp(&b.0.distance));
    let skipped = if full { cand.len().saturating_sub(MAX_POINTS) } else { 0 };
    if full { cand.truncate(MAX_POINTS); }
    let n = cand.len();
    if n == 0 { return Route { navmesh: true, unreachable, ..Route::default() }; }
    let pts: Vec<[f32; 3]> = cand.iter().map(|c| c.2).collect();
    let tris: Vec<u32> = cand.iter().map(|c| c.1).collect();
    let stop = |i: usize| Stop { pos: pts[i], rarity: cand[i].0.rarity };

    if !full {
        // Ближайшая по длине пути от игрока (не по прямой): нужен только поиск от игрока, без матрицы.
        let costs: Vec<Option<(f32, u32)>> = (0..n).map(|i| nv.cost(&psearch, tris[i], pts[i])).collect();
        let best = (0..n).filter_map(|i| costs[i].map(|c| (i, c.0))).min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((mut i, best)) = best else { return Route { navmesh: true, unreachable: selected.len(), ..Route::default() } };
        // Прошлая цель остаётся, пока она не заметно дальше новой ближайшей, а при автоходе — пока не достигнута.
        let walking = crate::walk::active();
        if let Some(k) = state.order.first().and_then(|&q| matched(q, &pts, &vec![false; n]))
            .filter(|&k| costs[k].is_some_and(|c| walking || c.0 <= best * SLACK + SLACK_M)) { i = k; }
        let mut raw_path = nv.path_raw(&psearch, costs[i].unwrap().1, pts[i]);
        // Портально-зависимая корректировка этажей (ADR-0006): проверяем фактический выходной `Tile Portal`
        // и запускаем повторный A*, только если высота выхода отличается от предсказанной более чем на 1.5 м.
        let exit_portal_y = if let Some(ref tp) = active_tile {
            if tp.contains_world(pts[i], 1.5) {
                Some(pts[i][1])
            } else {
                raw_path.pts.iter()
                    .find(|&&p| !tp.contains_world(p, 0.5))
                    .map(|p| p[1])
                    .or(Some(pts[i][1]))
            }
        } else {
            Some(pts[i][1])
        };
        if let (Some(ref tp), Some(py)) = (&active_tile, exit_portal_y) {
            if !tp.contains_world(pts[i], 1.5) {
                state.last_exit_portal = Some((tp.tile_id.clone(), py));
            }
        }
        let need_portal_rerun = match (predicted_exit_y, exit_portal_y) {
            (Some(pred), Some(actual)) => (pred - actual).abs() > 1.5,
            (None, Some(_)) => true,
            _ => false,
        };
        if need_portal_rerun {
            if let Some(py) = exit_portal_y {
                let psearch_portal = nv.search_avoiding_portal_ex(
                    ptri, player, &avoid, avoid_r, avoid_pen,
                    Some(py), tile_box, clearance.as_deref(), Some((tris[i], pts[i])),
                );
                if let Some((_, pend)) = nv.cost(&psearch_portal, tris[i], pts[i]) {
                    raw_path = nv.path_raw(&psearch_portal, pend, pts[i]);
                }
            }
        }
        let geom = coll.or_else(|| GEOM.read().unwrap().clone());
        // Поддерживаем кэш HPA* для текущего `Nav` (ADR-0008).
        let nav_tris = nv.tri_count();
        if state.hpa.as_ref().is_none_or(|(id, nt, _)| *id != nav_id || *nt != nav_tris) {
            let tiles = crate::cache::active_tiles();
            state.hpa = Some((nav_id, nav_tris, wf_nav::hpa::HpaGraph::build(&nv, &tiles)));
        }
        let hpa_ref = state.hpa.as_ref().map(|(_, _, g)| g);
        // Обновляем локальный Flow Field для активной цели (ADR-0008).
        let ff = Arc::new(wf_nav::flow_field::LocalFlowField::build(
            &nv,
            tris[i],
            pts[i],
            tile_box,
            35.0,
            clearance.as_deref(),
            &avoid,
            avoid_r,
        ));
        *FLOW_FIELD.write().unwrap() = Some(ff);

        // Если для `Dynamic Route` есть замороженный `Committed Prefix`, пересшиваем только `Dynamic Tail` от якоря
        // через трёхуровневый планировщик (HPA* -> Lazy Theta*).
        if let Some((prefix, anchor)) = prefix_anchor {
            if let Some(atri) = nv.locate(anchor) {
                if let Some(mut tail) = wf_nav::plan_three_tier(
                    &nv, hpa_ref, geom.as_deref(), clearance.as_deref(),
                    atri, anchor, tris[i], pts[i],
                    &avoid, avoid_r, avoid_pen, exit_portal_y, tile_box,
                ) {
                    let tail_clips = geom.as_deref().map(|g| Nav::audit_corridor_clips_ex(g, &tail.pts, &tail.jumps, nv.exempt_boxes())).unwrap_or_default();
                    if let Some(&(_, _, clip_pt)) = tail_clips.first() {
                        let mut retry_avoid = avoid.clone();
                        retry_avoid.push(clip_pt);
                        if let Some(opt_retry) = wf_nav::plan_three_tier(
                            &nv, hpa_ref, geom.as_deref(), clearance.as_deref(),
                            atri, anchor, tris[i], pts[i],
                            &retry_avoid, avoid_r.max(2.0), avoid_pen.max(200.0), exit_portal_y, tile_box,
                        ) {
                            let new_c = geom.as_deref().map_or(0, |g| Nav::audit_corridor_clips_ex(g, &opt_retry.pts, &opt_retry.jumps, nv.exempt_boxes()).len());
                            if new_c < tail_clips.len() { tail = opt_retry; }
                        }
                    }
                    if tail.pts.len() >= 2 {
                        let mut spliced_pts = prefix.pts;
                        let mut spliced_jumps = prefix.jumps;
                        let mut spliced_free = prefix.free;
                        spliced_pts.extend_from_slice(&tail.pts[1..]);
                        spliced_jumps.extend_from_slice(&tail.jumps);
                        spliced_free.extend_from_slice(&tail.free);
                        let spliced = Path { pts: spliced_pts, jumps: spliced_jumps, free: spliced_free };
                        let clips = geom.as_deref().map_or(0, |g| Nav::audit_corridor_clips_ex(g, &spliced.pts, &spliced.jumps, nv.exempt_boxes()).len());
                        state.order = vec![pts[i]];
                        let mut r = finish(vec![stop(i)], vec![Some(spliced)], unreachable, 0, 0);
                        r.wall_clips = clips;
                        r.exit_portal_y = exit_portal_y;
                        return r;
                    }
                }
            }
        }
        // WANS Global Planner: A* (`raw_path`, уже с учётом `exit_portal_y`) -> Corridor-First Funnel/DP
        // и 1 повторный A* только при обнаружении клипа `Corridor Integrity Guard` (без дублирования поиска).
        let (mut path, unres_clip) = nv.optimize_path_avoiding(&raw_path, geom.as_deref(), clearance.as_deref(), &avoid, avoid_r);
        let init_clips = geom.as_deref().map(|g| Nav::audit_corridor_clips_ex(g, &path.pts, &path.jumps, nv.exempt_boxes())).unwrap_or_default();
        if let Some(clip_pt) = init_clips.first().map(|&(_, _, pt)| pt).or(unres_clip) {
            if !init_clips.is_empty() {
                let mut retry_avoid = avoid.clone();
                retry_avoid.push(clip_pt);
                if let Some(opt_retry) = wf_nav::plan_three_tier(
                    &nv, hpa_ref, geom.as_deref(), clearance.as_deref(),
                    ptri, player, tris[i], pts[i],
                    &retry_avoid, avoid_r.max(2.0), avoid_pen.max(200.0), exit_portal_y, tile_box,
                ) {
                    let new_clips = geom.as_deref().map_or(0, |g| Nav::audit_corridor_clips_ex(g, &opt_retry.pts, &opt_retry.jumps, nv.exempt_boxes()).len());
                    if new_clips < init_clips.len() {
                        path = opt_retry;
                    }
                }
            }
        }
        let clips = geom.as_deref().map_or(0, |g| Nav::audit_corridor_clips_ex(g, &path.pts, &path.jumps, nv.exempt_boxes()).len());
        let mut destination = stop(i);
        if crate::scenarios::is_capture_downed_marker(cand[i].0) {
            if let Some(approach) = geom.as_deref().zip(path.pts.last()).and_then(|(g, &p)| capture_approach(g, p, cand[i].0.pos)) {
                path.jumps.extend(std::iter::repeat_n(false, approach.len()));
                path.free.extend(std::iter::repeat_n(false, approach.len()));
                path.pts.extend(approach);
                destination.pos = *path.pts.last().unwrap();
            }
        }
        state.order = vec![pts[i]];
        let mut r = finish(vec![destination], vec![Some(path)], unreachable, 0, 0);
        r.wall_clips = clips;
        r.exit_portal_y = exit_portal_y;
        return r;
    }

    let key: Vec<[u32; 3]> = pts.iter().map(|p| p.map(f32::to_bits)).collect();
    let avoid_key: Vec<[u32; 3]> = avoid.iter().map(|p| p.map(f32::to_bits)).collect();
    let clearance_tiles = clearance.as_ref().map_or(0, |c| c.tiles.len());
    if state.cache.as_ref().is_none_or(|c| c.nav_id != nav_id || c.clearance_tiles != clearance_tiles || c.key != key || c.avoid_key != avoid_key) {
        let searches = pts.par_iter().zip(tris.par_iter())
            .map(|(&p, &t)| nv.search_avoiding_portal_ex(t, p, &avoid, avoid_r, avoid_pen, None, None, clearance.as_deref(), None))
            .collect();
        state.cache = Some(Cache { nav_id, clearance_tiles, avoid_key, key, searches });
    }
    let c = state.cache.as_ref().unwrap();

    // Узел 0 — игрок, узел i+1 — точка i.
    let search_of = |i: usize| if i == 0 { &psearch } else { &c.searches[i - 1] };
    let tri_of = |i: usize| if i == 0 { ptri } else { tris[i - 1] };
    let pos_of = |i: usize| if i == 0 { player } else { pts[i - 1] };
    let mesh_cost = |i: usize, j: usize| nv.cost(search_of(i), tri_of(j), pos_of(j));

    // Все узлы в одной компоненте, поэтому путь между любой парой есть; запасной штраф не нужен.
    let mut d = vec![vec![0.0f32; n + 1]; n + 1];
    for i in 0..=n {
        for j in i + 1..=n {
            let v = match (mesh_cost(i, j), mesh_cost(j, i)) {
                (Some(a), Some(b)) => a.0.min(b.0),
                (Some(a), None) | (None, Some(a)) => a.0,
                _ => f32::MAX / 8.0,
            };
            d[i][j] = v;
            d[j][i] = v;
        }
    }
    // Ломаная участка i→j по навмешу; если путь есть только обратно (спуск без подъёма), берём его развёрнутым.
    let leg = |i: usize, j: usize| -> Option<Path> {
        if let Some((_, end)) = mesh_cost(i, j) { return Some(nv.path_raw(search_of(i), end, pos_of(j))); }
        let (_, end) = mesh_cost(j, i)?;
        let mut p = nv.path_raw(search_of(j), end, pos_of(i));
        p.reverse();
        Some(p)
    };
    let mut order = keep_order(&state.order, &pts, &d, route::plan(&d));
    // При автоходе первая остановка не меняется, пока не достигнута: иначе персонаж разворачивался на полпути.
    let committed = state.order.first().and_then(|&q| matched(q, &pts, &vec![false; n])).filter(|_| crate::walk::active());
    if let Some(k) = committed { order.retain(|&o| o != k); order.insert(0, k); }
    let mut nodes: Vec<usize> = std::iter::once(0).chain(order.into_iter().map(|o| o + 1)).collect();
    let mut legs: Vec<Option<Path>> = nodes.windows(2).map(|w| leg(w[0], w[1])).collect();
    let crossings = uncross(&mut nodes, &mut legs, leg);
    let geom = COLLISION.read().unwrap().clone().or_else(|| GEOM.read().unwrap().clone());
    let clearance = CLEARANCE.read().unwrap().clone();
    let total_clips: usize = legs.par_iter_mut().map(|p| {
        if let Some(p) = p {
            let (opt, _) = nv.optimize_path_avoiding(p, geom.as_deref(), clearance.as_deref(), &avoid, avoid_r);
            *p = opt;
            geom.as_deref().map_or(0, |g| Nav::audit_corridor_clips_ex(g, &p.pts, &p.jumps, nv.exempt_boxes()).len())
        } else {
            0
        }
    }).sum();
    state.order = nodes[1..].iter().map(|&j| pts[j - 1]).collect();
    let mut r = finish(nodes[1..].iter().map(|&j| stop(j - 1)).collect(), legs, unreachable, skipped, crossings);
    r.wall_clips = total_clips;
    r
}

/// Планировщик минимизирует стоимость графа (подъём дороже спуска), а показывается настоящая длина ломаной.
fn finish(stops: Vec<Stop>, paths: Vec<Option<Path>>, unreachable: usize, skipped: usize, crossings: usize) -> Route {
    let (mut legs, mut cum, mut total, mut jumps) = (Vec::new(), Vec::new(), 0.0f32, 0usize);
    for p in paths {
        if let Some(p) = p {
            total += p.length();
            jumps += p.jumps.iter().filter(|&&x| x).count();
            legs.push(Leg { pts: p.pts, jumps: p.jumps });
        }
        cum.push(total);
    }
    Route { stops, legs, cum, total, jumps, navmesh: true, unreachable, skipped, crossings, player_off_mesh: false,
            objective: false, label: None, mark_visited: true, mode: RouteMode::Static, generation: 0, rebuild_reason: "", wall_clips: 0, exit_portal_y: None, committed_prefix_len: 0 }
}

/// Разница высот, при которой участки в разных этажах не считаются пересекающимися.
const LEVEL_DY: f32 = 2.0;
const UNCROSS_MOVES: usize = 3000;

/// Отрезки ab и cd пересекаются в плане (XZ) во внутренних точках и на одной высоте. Касание в концах (общая
/// остановка) и наложение в общем коридоре пересечением не считаются.
fn seg_cross(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> bool {
    let (rx, rz, sx, sz) = (b[0] - a[0], b[2] - a[2], d[0] - c[0], d[2] - c[2]);
    let den = rx * sz - rz * sx;
    if den.abs() < 1e-6 { return false; }
    let (qx, qz) = (c[0] - a[0], c[2] - a[2]);
    let (t, u) = ((qx * sz - qz * sx) / den, (qx * rz - qz * rx) / den);
    const E: f32 = 1e-3;
    t > E && t < 1.0 - E && u > E && u < 1.0 - E
        && ((a[1] + t * (b[1] - a[1])) - (c[1] + u * (d[1] - c[1]))).abs() < LEVEL_DY
}

type Bbox = [f32; 4];

/// Прямоугольник ломаной в плане (min x, min z, max x, max z).
fn bbox(p: Option<&Path>) -> Bbox {
    p.map_or([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |p| p.pts.iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, x| [b[0].min(x[0]), b[1].min(x[2]), b[2].max(x[0]), b[3].max(x[2])]))
}

fn crosses_bb(p: Option<&Path>, a: &Bbox, q: Option<&Path>, b: &Bbox) -> bool {
    let (Some(p), Some(q)) = (p, q) else { return false };
    if a[0] > b[2] || b[0] > a[2] || a[1] > b[3] || b[1] > a[3] { return false; }
    p.pts.windows(2).any(|s| q.pts.windows(2).any(|t| seg_cross(s[0], s[1], t[0], t[1])))
}

#[cfg(test)]
fn crosses(p: Option<&Path>, q: Option<&Path>) -> bool { crosses_bb(p, &bbox(p), q, &bbox(q)) }

/// Убирает пересечения цепочки ходами 2-opt по настоящим ломаным. Ход (i, j) разворачивает nodes[i+1..=j]:
/// меняются только участки i и j, ход принимается, если пересечений становится меньше (поэтому цикл конечен).
/// Для пересекающейся пары (a, b) пробуются ходы на ней и на соседних участках: так распутываются и соседние
/// участки (путь к остановке и путь от неё). Пары пересечений считаются один раз и после хода обновляются только
/// для двух изменённых участков. Возвращает число оставшихся пар (бывает > 0 в тупиках и узких проходах).
fn uncross(nodes: &mut [usize], legs: &mut [Option<Path>], leg: impl Fn(usize, usize) -> Option<Path>) -> usize {
    let l = legs.len();
    let mut bb: Vec<Bbox> = legs.iter().map(|p| bbox(p.as_ref())).collect();
    let key = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut set: std::collections::BTreeSet<(usize, usize)> = (0..l).flat_map(|a| (a + 1..l).map(move |b| (a, b)))
        .filter(|&(a, b)| crosses_bb(legs[a].as_ref(), &bb[a], legs[b].as_ref(), &bb[b])).collect();
    let (mut moves, mut tried) = (0, HashSet::new());
    while moves < UNCROSS_MOVES {
        let Some((a, b)) = set.iter().copied().find(|x| !tried.contains(x)) else { break };
        tried.insert((a, b));
        let candidates = [(a, b), (a, b + 1), (a.wrapping_sub(1), b), (a.wrapping_sub(1), b + 1)];
        let applied = candidates.into_iter().filter(|&(i, j)| i != usize::MAX && j < l && j >= i + 2).find_map(|(i, j)| {
            let (ni, nj) = (leg(nodes[i], nodes[j]), leg(nodes[i + 1], nodes[j + 1]));
            let (bi, bj) = (bbox(ni.as_ref()), bbox(nj.as_ref()));
            let old = set.iter().filter(|(x, y)| [i, j].contains(x) || [i, j].contains(y)).count();
            let new = (0..l).filter(|m| *m != i && *m != j).map(|m|
                crosses_bb(ni.as_ref(), &bi, legs[m].as_ref(), &bb[m]) as usize + crosses_bb(nj.as_ref(), &bj, legs[m].as_ref(), &bb[m]) as usize)
                .sum::<usize>() + crosses_bb(ni.as_ref(), &bi, nj.as_ref(), &bj) as usize;
            (new < old).then_some((i, j, ni, nj, bi, bj))
        });
        let Some((i, j, ni, nj, bi, bj)) = applied else { continue };
        nodes[i + 1..=j].reverse();
        legs[i + 1..j].reverse();
        bb[i + 1..j].reverse();
        for p in legs[i + 1..j].iter_mut().flatten() { p.reverse(); }
        (legs[i], legs[j], bb[i], bb[j]) = (ni, nj, bi, bj);
        // Развёрнутые участки меняют номера, но не форму; пары изменённых участков считаем заново.
        let remap = |k: usize| if k > i && k < j { i + j - k } else { k };
        set = set.into_iter().filter(|(x, y)| ![i, j].contains(x) && ![i, j].contains(y)).map(|(x, y)| key(remap(x), remap(y))).collect();
        for k in [i, j] {
            for m in (0..l).filter(|&m| m != k) {
                if crosses_bb(legs[k].as_ref(), &bb[k], legs[m].as_ref(), &bb[m]) { set.insert(key(k, m)); }
            }
        }
        tried.clear();
        moves += 1;
    }
    set.len()
}

#[cfg(test)]
pub fn compute_for_test(snap: &crate::Snapshot, sel: &Selection, nav: Option<&Arc<Nav>>, state: &mut State) -> Route { compute(snap, sel, nav, state) }

pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let mut state = State::default();
        loop {
            // Событийное пробуждение (avoid_gen / phase / VISITED / ctrl) + лёгкий dirty-check 2 Гц (500 мс).
            {
                let mut dirty = ROUTER_WAKE.0.lock().unwrap();
                if !*dirty {
                    let (guard, _) = ROUTER_WAKE.1.wait_timeout(dirty, Duration::from_millis(500)).unwrap();
                    dirty = guard;
                }
                *dirty = false;
            }
            if !RADAR_ON.load(Ordering::Relaxed) && !crate::walk::active() { continue; }
            let snap = shared.read().unwrap().snapshot.clone();
            let sel = SELECTION.lock().unwrap().clone();
            let (Some(snap), Some(sel)) = (snap, sel) else {
                state.cached_route = None;
                *ROUTE.write().unwrap() = None;
                continue;
            };
            let nav = NAV.read().unwrap().clone();
            let prev_gen = state.generation;
            let prev_label = ROUTE.read().unwrap().as_ref().and_then(|r| r.label);
            let route = compute(&snap, &sel, nav.as_ref(), &mut state);
            if route.generation != prev_gen || route.label != prev_label || ROUTE.read().unwrap().is_none() {
                *ROUTE.write().unwrap() = Some(Arc::new(route));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_approach_needs_continuous_floor_and_body_clearance() {
        let a = [0.0, 0.0, 0.0];
        let target = [8.5, 0.2, 0.0];
        let floor = |end| vec![
            [[-1.0, 0.0, -2.0], [end, 0.0, 2.0], [end, 0.0, -2.0]],
            [[-1.0, 0.0, -2.0], [-1.0, 0.0, 2.0], [end, 0.0, 2.0]],
        ];
        let open = crate::geometry::Geometry::from_tris(floor(9.0));
        let approach = capture_approach(&open, a, target).unwrap();
        assert!(d3(*approach.last().unwrap(), target) < 1.0);
        let gap = crate::geometry::Geometry::from_tris(floor(3.0));
        assert!(capture_approach(&gap, a, target).is_none());
        let mut blocked = floor(9.0);
        blocked.extend([
            [[4.0, 0.0, -2.0], [4.0, 2.5, -2.0], [4.0, 2.5, 2.0]],
            [[4.0, 0.0, -2.0], [4.0, 2.5, 2.0], [4.0, 0.0, 2.0]],
        ]);
        assert!(capture_approach(&crate::geometry::Geometry::from_tris(blocked), a, target).is_none());
    }

    fn line(a: [f32; 3], b: [f32; 3]) -> Option<Path> { Some(Path { pts: vec![a, b], jumps: vec![false], free: vec![false] }) }

    #[test]
    fn crossings_ignore_shared_stops_corridors_and_other_floors() {
        let (o, x, z, xz) = ([0.0; 3], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0], [2.0, 0.0, 2.0]);
        assert!(seg_cross(o, xz, x, z));
        assert!(!seg_cross(o, x, x, xz)); // общая остановка
        assert!(!seg_cross(o, x, [1.0, 0.0, 0.0], [3.0, 0.0, 0.0])); // общий коридор
        assert!(!seg_cross(o, xz, [2.0, 5.0, 0.0], [0.0, 5.0, 2.0])); // этаж выше
    }

    #[test]
    fn previous_order_is_kept_until_the_new_plan_is_clearly_shorter() {
        let pts = [[10.0, 0.0, 0.0], [-10.0, 0.0, 0.0]];
        let d = route::straight_matrix([0.5, 0.0, 0.0], &pts);
        let fresh = route::plan(&d);
        assert_eq!(fresh, vec![0, 1]); // 29,5 м против 30,5 м
        let prev = [[-10.0, 0.0, 0.5], [10.0, 0.0, 0.0]]; // прошлый порядок; враг сдвинулся на 0,5 м
        assert_eq!(keep_order(&prev, &pts, &d, fresh.clone()), vec![1, 0]);
        let far = route::straight_matrix([8.0, 0.0, 0.0], &pts); // 22 м против 38 м
        assert_eq!(keep_order(&prev, &pts, &far, route::plan(&far)), vec![0, 1]);
        assert_eq!(keep_order(&[], &pts, &d, fresh.clone()), fresh); // прошлого порядка нет
    }

    #[test]
    fn collected_stops_drop_out_and_new_ones_are_inserted_without_reordering() {
        // Игрок в 0; прошлый порядок A(-1) → B(5) → C(-4); A собрана. Новый план пошёл бы сначала назад к C (4 + 9),
        // прошлый порядок B → C (5 + 9) укладывается в гистерезис.
        let (b, c) = ([5.0, 0.0, 0.0], [-4.0, 0.0, 0.0]);
        let pts = [b, c];
        let d = route::straight_matrix([0.0; 3], &pts);
        assert_eq!(route::plan(&d), vec![1, 0]);
        assert_eq!(keep_order(&[[-1.0, 0.0, 0.0], b, c], &pts, &d, route::plan(&d)), vec![0, 1]);
        // Новая точка D(10) между B(5) и C(15) встаёт между ними.
        let pts = [[5.0, 0.0, 0.0], [15.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
        let d = route::straight_matrix([0.0; 3], &pts);
        assert_eq!(keep_order(&pts[..2], &pts, &d, route::plan(&d)), vec![0, 2, 1]);
    }

    #[test]
    fn static_route_stays_frozen_until_invalidation_and_corridor_guard_catches_wall_clip() {
        let nav = Arc::new(Nav::build(&[crate::nav::RawMesh {
            verts: vec![[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
            edges: vec![[0, 1, 0, 0xFFFF], [1, 2, 0, 0xFFFF], [2, 0, 0, 1], [2, 3, 1, 0xFFFF], [3, 0, 1, 0xFFFF]],
        }]));
        let _guard = ROUTER_TEST_LOCK.lock().unwrap();
        let _ = take_invalidation();
        let exit_obj = Object {
            pos: [28.0, 0.0, 5.0], kind: "ExitMarkerInfo".into(), hierarchy: vec!["ExitMarkerInfo".into()],
            categories: vec!["objectives".into()], projected: None, distance: 26.0, rarity: Rarity::Unknown, head: None, service: true,
        };
        let snap1 = crate::Snapshot {
            pid: 1, rect: [0; 4], objects: Arc::new(vec![exit_obj]), catalog: Arc::new(vec![]),
            names: Arc::new(Default::default()), partial: false, hidden: false, updated: Instant::now(),
            frame_captured: Instant::now(), in_operator: false,
            camera: 0, avatar: 0, matrix: [0.0; 16], player: [2.0, 0.0, 5.0],
        };
        let sel = Selection { exact: Default::default(), hierarchy: Default::default(), categories: Default::default(), rarity: [true; 4] };
        *crate::scenarios::MODE.lock().unwrap() = crate::scenarios::Mode::Auto;
        *crate::LIVE_PLAYER.write().unwrap() = None;
        let mut st = State::default();
        let r1 = compute(&snap1, &sel, Some(&nav), &mut st);
        assert_eq!(r1.mode, RouteMode::Static);
        assert_eq!(r1.generation, 1);

        // Игрок сдвинулся на 6 м вдоль коридора: `Static Route` не перестраивается (generation остаётся 1).
        let snap2 = crate::Snapshot { player: [8.0, 0.0, 5.0], ..snap1.clone() };
        let r2 = compute(&snap2, &sel, Some(&nav), &mut st);
        assert_eq!(r2.generation, 1, "Static Route must stay frozen while player is on corridor");

        // Игрок ушёл далеко от коридора (> static_off_corridor_m): событийная перестройка с причиной off_corridor.
        let snap3 = crate::Snapshot { player: [8.0, 0.0, 22.0], ..snap1 };
        let r3 = compute(&snap3, &sel, Some(&nav), &mut st);
        assert!(r3.generation >= 2, "Static Route must rebuild when player leaves corridor");
        assert_eq!(r3.rebuild_reason, "off_corridor");

        // `Corridor Integrity Guard` ловит пробой стены сглаженной хордой и возвращает ненулевой отчёт в аудите.
        let wall = crate::geometry::Geometry::from_tris(vec![
            [[10.0, 0.0, 0.0], [10.0, 3.0, 0.0], [10.0, 3.0, 10.0]],
            [[10.0, 0.0, 0.0], [10.0, 3.0, 10.0], [10.0, 0.0, 10.0]],
        ]);
        let clips = Nav::audit_corridor_clips(&wall, &[[2.0, 0.0, 5.0], [18.0, 0.0, 5.0]], &[false]);
        assert_eq!(clips.len(), 1, "audit must detect walking segment cutting through wall");
    }

    static ROUTER_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn background_physx_surface_upgrade_preserves_committed_prefix_underfoot() {
        let _guard = ROUTER_TEST_LOCK.lock().unwrap();
        let _ = take_invalidation();
        let mk_nav = || Arc::new(Nav::build(&[crate::nav::RawMesh {
            verts: vec![[0.0, 0.0, 0.0], [45.0, 0.0, 0.0], [45.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
            edges: vec![[0, 1, 0, 0xFFFF], [1, 2, 0, 0xFFFF], [2, 0, 0, 1], [2, 3, 1, 0xFFFF], [3, 0, 1, 0xFFFF]],
        }]));
        let nav1 = mk_nav();
        let nav2 = mk_nav(); // новый Arc<Nav> того же уровня (имитация фонового апгрейда PhysX Surface Graph)
        let exit_obj = Object {
            pos: [42.0, 0.0, 5.0], kind: "ExitMarkerInfo".into(), hierarchy: vec!["ExitMarkerInfo".into()],
            categories: vec!["objectives".into()], projected: None, distance: 40.0, rarity: Rarity::Unknown, head: None, service: true,
        };
        let snap = crate::Snapshot {
            pid: 1, rect: [0; 4], objects: Arc::new(vec![exit_obj]), catalog: Arc::new(vec![]),
            names: Arc::new(Default::default()), partial: false, hidden: false, updated: Instant::now(),
            frame_captured: Instant::now(), in_operator: false,
            camera: 0, avatar: 0, matrix: [0.0; 16], player: [3.0, 0.0, 5.0],
        };
        let sel = Selection { exact: Default::default(), hierarchy: Default::default(), categories: Default::default(), rarity: [true; 4] };
        *crate::scenarios::MODE.lock().unwrap() = crate::scenarios::Mode::Auto;
        *crate::LIVE_PLAYER.write().unwrap() = None;
        let mut st = State::default();
        let r1 = compute(&snap, &sel, Some(&nav1), &mut st);
        assert_eq!(r1.generation, 1);
        // Подменяем Arc<Nav> тем же числом треугольников при движении игрока вперёд.
        st.last_nav_tris = nav1.triangles();
        let snap_mid = crate::Snapshot { player: [6.0, 0.0, 5.0], ..snap };
        let r2 = compute(&snap_mid, &sel, Some(&nav2), &mut st);
        assert_eq!(r2.rebuild_reason, "physx_surface_upgrade");
        assert!(r2.generation >= 2);
        assert!(!r2.legs.is_empty());
        assert!((r2.legs[0].pts[0][0] - 6.0).abs() < 1.0, "Committed Prefix start must stay smoothly anchored at player projection");
    }

    #[test]
    fn uncross_removes_a_crossing_chain() {
        // Игрок (0,0) → (2,2) → (2,0) → (0,2): первый и последний участки — диагонали квадрата, они пересекаются.
        let pos = [[0.0, 0.0, 0.0], [2.0, 0.0, 2.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]];
        let leg = |i: usize, j: usize| line(pos[i], pos[j]);
        let mut nodes = vec![0, 1, 2, 3];
        let mut legs: Vec<_> = nodes.windows(2).map(|w| leg(w[0], w[1])).collect();
        assert!(crosses(legs[0].as_ref(), legs[2].as_ref()));
        assert_eq!(uncross(&mut nodes, &mut legs, leg), 0);
        assert_eq!(nodes[0], 0);
        for (k, w) in nodes.windows(2).enumerate() { assert_eq!(legs[k].as_ref().unwrap().pts, vec![pos[w[0]], pos[w[1]]]); }
    }

    #[test]
    fn extraction_overrides_selected_draw_objects_after_mission_complete() {
        let nav = Arc::new(Nav::build(&[crate::nav::RawMesh {
            verts: vec![[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
            edges: vec![[0, 1, 0, 0xFFFF], [1, 2, 0, 0xFFFF], [2, 0, 0, 1], [2, 3, 1, 0xFFFF], [3, 0, 1, 0xFFFF]],
        }]));
        let crate_obj = Object {
            pos: [3.0, 0.0, 2.0], kind: "CorpusLootCrateCommon".into(), hierarchy: vec!["CorpusLootCrateCommon".into()],
            categories: vec!["containers".into()], projected: None, distance: 2.0, rarity: Rarity::Common, head: None, service: false,
        };
        let _guard = ROUTER_TEST_LOCK.lock().unwrap();
        let _ = take_invalidation();
        let exit_obj = Object {
            pos: [25.0, 0.0, 8.0], kind: "ExitMarkerInfo".into(), hierarchy: vec!["ExitMarkerInfo".into(), "MarkerInfo".into()],
            categories: vec!["objectives".into()], projected: None, distance: 25.0, rarity: Rarity::Unknown, head: None, service: true,
        };
        let snap = crate::Snapshot {
            pid: 1, rect: [0; 4], objects: Arc::new(vec![crate_obj, exit_obj]), catalog: Arc::new(vec![]),
            names: Arc::new(Default::default()), partial: false, hidden: false, updated: std::time::Instant::now(),
            frame_captured: std::time::Instant::now(), in_operator: false,
            camera: 0, avatar: 0, matrix: [0.0; 16], player: [1.0, 0.0, 2.0],
        };
        let sel = Selection { exact: Default::default(), hierarchy: Default::default(),
            categories: ["containers".to_owned()].into(), rarity: [true; 4] };
        *crate::scenarios::MODE.lock().unwrap() = crate::scenarios::Mode::Auto;
        *crate::LIVE_PLAYER.write().unwrap() = None;
        let mut st = State::default();
        let r = compute(&snap, &sel, Some(&nav), &mut st);
        assert_eq!(r.stops.len(), 1);
        assert_eq!(r.stops[0].pos, [25.0, 0.0, 8.0], "после завершения миссии маршрут должен вести на эвакуацию, а не к контейнеру");
        assert!(!r.mark_visited);

        // Эвакуация за краем навмеша (в 18 м от него) + посторонний ObjectiveMarkerInfo рядом: маршрут всё равно строится.
        let stray_obj = Object {
            pos: [5.0, 0.0, 5.0], kind: "ObjectiveMarkerInfo".into(), hierarchy: vec!["ObjectiveMarkerInfo".into()],
            categories: vec!["objectives".into()], projected: None, distance: 4.0, rarity: Rarity::Unknown, head: None, service: true,
        };
        let far_exit = Object {
            pos: [45.0, 1.5, 5.0], kind: "ExitMarkerInfo".into(), hierarchy: vec!["ExitMarkerInfo".into(), "MarkerInfo".into()],
            categories: vec!["objectives".into()], projected: None, distance: 44.0, rarity: Rarity::Unknown, head: None, service: true,
        };
        let snap2 = crate::Snapshot { objects: Arc::new(vec![stray_obj, far_exit]), ..snap };
        let r2 = compute(&snap2, &sel, Some(&nav), &mut State::default());
        assert_eq!(r2.stops.len(), 1, "эвакуация за краем навмеша должна притягиваться к ближайшему достижимому полу");
        assert_eq!(r2.label, Some("Эвакуация"));
    }

    #[test]
    fn route_invalidation_forces_static_route_rebuild() {
        let _guard = ROUTER_TEST_LOCK.lock().unwrap();
        let _ = take_invalidation();
        let nav = Arc::new(Nav::build(&[crate::nav::RawMesh {
            verts: vec![[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 0.0, 10.0], [0.0, 0.0, 10.0]],
            edges: vec![[0, 1, 0, 0xFFFF], [1, 2, 0, 0xFFFF], [2, 0, 0, 1], [2, 3, 1, 0xFFFF], [3, 0, 1, 0xFFFF]],
        }]));
        let exit_obj = Object {
            pos: [28.0, 0.0, 5.0], kind: "ExitMarkerInfo".into(), hierarchy: vec!["ExitMarkerInfo".into()],
            categories: vec!["objectives".into()], projected: None, distance: 26.0, rarity: Rarity::Unknown, head: None, service: true,
        };
        let snap = crate::Snapshot {
            pid: 1, rect: [0; 4], objects: Arc::new(vec![exit_obj]), catalog: Arc::new(vec![]),
            names: Arc::new(Default::default()), partial: false, hidden: false, updated: Instant::now(),
            frame_captured: Instant::now(), in_operator: false,
            camera: 0, avatar: 0, matrix: [0.0; 16], player: [2.0, 0.0, 5.0],
        };
        let sel = Selection { exact: Default::default(), hierarchy: Default::default(), categories: Default::default(), rarity: [true; 4] };
        *crate::scenarios::MODE.lock().unwrap() = crate::scenarios::Mode::Auto;
        *crate::LIVE_PLAYER.write().unwrap() = None;
        let mut st = State::default();
        let r1 = compute(&snap, &sel, Some(&nav), &mut st);
        assert_eq!(r1.generation, 1);

        let snap_same = crate::Snapshot { player: [5.0, 0.0, 5.0], ..snap };
        let r2 = compute(&snap_same, &sel, Some(&nav), &mut st);
        assert_eq!(r2.generation, 1, "Static Route stays cached without invalidation");

        request_invalidation(RouteInvalidation::WallSeparated);
        let r3 = compute(&snap_same, &sel, Some(&nav), &mut st);
        assert_eq!(r3.generation, 2, "RouteInvalidation must force immediate rebuild");
        assert_eq!(r3.rebuild_reason, "invalidation_wall_separated");
    }
}

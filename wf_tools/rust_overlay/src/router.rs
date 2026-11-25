//! Маршрут обхода выбранных объектов по навмешу, отдельный поток (10 Гц), результат читает радар.
//!
//! Дейкстра от каждой точки кешируется, пока не изменились навмеш и набор точек; на каждом тике
//! пересчитывается только поиск от игрока. Точка вне навмеша или в недостижимой комнате получает
//! прямой отрезок со штрафом в матрице расстояний, чтобы планировщик предпочитал настоящие пути.

use crate::nav::{Nav, Path, Search};
use crate::{is_selected, route, Object, Rarity, Shared};
use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

pub static NAV: RwLock<Option<Arc<Nav>>> = RwLock::new(None);
/// Геометрия уровня из PhysX (только формы, закрывающие обзор, см. `aim::blocks_view`); пишет `reader::watch`.
pub static GEOM: RwLock<Option<Arc<crate::geometry::Geometry>>> = RwLock::new(None);
pub static ROUTE: RwLock<Option<Arc<Route>>> = RwLock::new(None);
pub static SELECTION: Mutex<Option<Selection>> = Mutex::new(None);
pub static RADAR_ON: AtomicBool = AtomicBool::new(false);
/// true — цепочка через все выбранные объекты, false — путь только до ближайшего (по длине пути от игрока).
pub static FULL_CHAIN: AtomicBool = AtomicBool::new(true);

const MAX_POINTS: usize = 400;

#[derive(Clone)]
pub struct Selection { pub exact: HashSet<String>, pub hierarchy: HashSet<String>, pub categories: HashSet<String>, pub rarity: [bool; 4] }

pub struct Stop { pub pos: [f32; 3], pub rarity: Rarity }
pub struct Leg { pub pts: Vec<[f32; 3]>, pub jumps: Vec<bool> }
/// `unreachable` — выбранные объекты, до которых от игрока нет пути по навмешу (в маршрут не входят).
#[derive(Default)]
pub struct Route {
    pub stops: Vec<Stop>, pub legs: Vec<Leg>,
    /// Длина вдоль натянутого пути со всеми поворотами: до каждой точки нарастающим итогом и весь маршрут.
    pub cum: Vec<f32>, pub total: f32,
    pub jumps: usize, pub navmesh: bool, pub unreachable: usize, pub player_off_mesh: bool,
    /// Не вошли в цепочку из-за лимита точек; пары участков, которые не удалось распутать.
    pub skipped: usize, pub crossings: usize,
    /// Выбранных объектов нет, маршрут ведёт к целям миссии.
    pub objective: bool,
}

pub struct Cache { nav_id: usize, key: Vec<[u32; 3]>, searches: Vec<Search> }
/// Память между тиками: поиски от объектов, последний треугольник игрока, прошлый порядок остановок и первый участок.
#[derive(Default)]
pub struct State { cache: Option<Cache>, last_player: Option<(usize, u32, std::time::Instant)>, order: Vec<[f32; 3]>, first: Option<Path> }

/// Гистерезис: прошлый порядок обхода, цель и первый участок держатся, пока новый вариант не короче на 5 % + 3 м.
/// Без него почти равные варианты чередовались от каждого шага игрока или врага, и маршрут перестраивался целиком.
const SLACK: f32 = 1.05;
const SLACK_M: f32 = 3.0;
/// Объект считается тем же, если между тиками сдвинулся меньше (враги ходят).
const SAME_POINT: f32 = 2.0;
/// Прошлый первый участок держится, пока игрок не дальше STICK_M от его первых STICK_SCAN метров
/// (с запасом на рывок паркура: 14,5 м/с, за тик маршрута 1,5 м и в сторону прицела).
const STICK_M: f32 = 4.0;
const STICK_SCAN: f32 = 25.0;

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

/// Расстояние в плане (XZ) от точки до отрезка ab.
fn seg_dist(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
    let l2 = dx * dx + dz * dz;
    let t = if l2 > 1e-9 { (((p[0] - a[0]) * dx + (p[2] - a[2]) * dz) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - a[0] - t * dx).hypot(p[2] - a[2] - t * dz)
}

/// Первый участок (от игрока к первой остановке): прошлый, подрезанный до игрока, если цель та же, игрок идёт вдоль
/// него и он не заметно длиннее нового. Иначе путь в обход колонны или стола чередовался бы с соседним от каждого шага.
fn settle_first(nv: &Nav, prev: Option<&Path>, player: [f32; 3], fresh: &mut Path) {
    let Some(old) = prev else { return };
    let goal = *fresh.pts.last().unwrap();
    if d3(*old.pts.last().unwrap(), goal) >= SAME_POINT { return; }
    let (mut walked, mut best) = (0.0, None::<(f32, usize)>);
    for s in 0..old.jumps.len() {
        if walked > STICK_SCAN || old.jumps[s] { break; }
        let dist = seg_dist(player, old.pts[s], old.pts[s + 1]);
        if best.is_none_or(|(b, _)| dist < b) { best = Some((dist, s)); }
        walked += d3(old.pts[s], old.pts[s + 1]);
    }
    let Some((_, s)) = best.filter(|b| b.0 < STICK_M) else { return };
    let eye = |p: [f32; 3]| [p[0], p[1] + crate::aim::HEAD, p[2]];
    if !nv.visible(eye(player), eye(old.pts[s + 1])) { return; }
    let mut c = Path { pts: std::iter::once(player).chain(old.pts[s + 1..].iter().copied()).collect(),
        jumps: std::iter::once(false).chain(old.jumps[s + 1..].iter().copied()).collect(),
        free: std::iter::once(false).chain(old.free[s + 1..].iter().copied()).collect() };
    *c.pts.last_mut().unwrap() = goal;
    if c.length() <= fresh.length() * SLACK + SLACK_M { *fresh = c; }
}

/// MM_FAKE=1: подкладывает до 12 точек на навмеше рядом с игроком, чтобы проверить маршрут там, где реальных объектов нет.
fn fake_objects(nav: Option<&Arc<Nav>>, player: [f32; 3]) -> Vec<Object> {
    if std::env::var_os("MM_FAKE").is_none() { return Vec::new(); }
    let Some(nav) = nav else { return Vec::new() };
    let c = nav.centroids_near(player, 90.0, 37);
    c.iter().take(12).map(|&pos| Object { pos, kind: "Fake".into(), hierarchy: vec![], categories: vec!["pickups".into()],
        projected: None, distance: d3(pos, player), rarity: Rarity::Rare, head: None }).collect()
}

/// Маршрут только по проходимым участкам: в него входят объекты, лежащие в той же связной части навмеша, что
/// и игрок. Прямых «запасных» отрезков нет: недостижимые объекты просто не попадают в маршрут.
fn compute(snap: &crate::Snapshot, sel: &Selection, nav: Option<&Arc<Nav>>, state: &mut State) -> Route {
    let fake = fake_objects(nav, snap.player);
    // Остановки, до которых автоход уже дошёл, в маршрут не входят.
    let visited = crate::walk::VISITED.lock().unwrap().clone();
    let fresh = |o: &&Object| !visited.iter().any(|v| d3(*v, o.pos) < crate::walk::VISITED_R);
    let mut selected: Vec<&Object> = snap.objects.iter().chain(fake.iter())
        .filter(|o| is_selected(o, &sel.exact, &sel.hierarchy, &sel.categories, &sel.rarity)).filter(fresh).collect();
    // Выбранных объектов нет — маршрут к целям миссии: активные маркеры цели и эвакуации (категория objectives).
    let objective = selected.is_empty();
    if objective { selected = snap.objects.iter().filter(|o| o.categories.iter().any(|c| c == "objectives")).filter(fresh).collect(); }
    Route { objective, ..build(snap.player, &selected, nav, state, if objective { OBJECTIVE_SNAP } else { 0.0 }) }
}

/// Цель миссии вне навмеша (цель захвата забралась на уступ без сетки: проверено, 6 м над полом) ведёт к ближайшей
/// точке навмеша в части игрока не дальше этого. Выбранные объекты так не притягиваются: недостижимые просто не входят.
const OBJECTIVE_SNAP: f32 = 15.0;

/// `snap` — на сколько метров объект вне навмеша притягивается к ближайшему треугольнику части игрока (0 — нет).
fn build(player: [f32; 3], selected: &[&Object], nav: Option<&Arc<Nav>>, state: &mut State, snap: f32) -> Route {
    let Some(nv) = nav else { return Route { unreachable: selected.len(), ..Route::default() } };
    let nav_id = Arc::as_ptr(nv) as usize;
    // В прыжке или на нестандартной поверхности игрок бывает вне навмеша: до 3 с держимся за последний треугольник.
    // Выше 3 м над полом (рывок, прыжок через провал) берём треугольник, с которого прыгнули: пол под игроком в полёте
    // бывает этажом ниже, и путь от него вёл назад к лестнице.
    let mut ptri = nv.locate(player);
    match ptri {
        Some(t) => state.last_player = Some((nav_id, t, std::time::Instant::now())),
        None => ptri = state.last_player.filter(|&(id, _, at)| id == nav_id && at.elapsed() < Duration::from_secs(3)).map(|x| x.1)
            .or_else(|| nv.locate_player(player)),
    }
    let Some(ptri) = ptri else {
        return Route { navmesh: true, player_off_mesh: true, unreachable: selected.len(), ..Route::default() };
    };
    let pcomp = nv.component(ptri);
    let mut cand: Vec<(&Object, u32, [f32; 3])> = selected.iter().filter_map(|&o|
        nv.locate(o.pos).filter(|&t| nv.component(t) == pcomp).map(|t| (o, t, o.pos))
            .or_else(|| nv.nearest_in(o.pos, pcomp, snap).map(|(t, c)| (o, t, c)))).collect();
    let unreachable = selected.len() - cand.len();
    let full = FULL_CHAIN.load(Ordering::Relaxed);
    cand.sort_by(|a, b| a.0.distance.total_cmp(&b.0.distance));
    let skipped = if full { cand.len().saturating_sub(MAX_POINTS) } else { 0 };
    if full { cand.truncate(MAX_POINTS); }
    let n = cand.len();
    if n == 0 { return Route { navmesh: true, unreachable, ..Route::default() }; }
    let pts: Vec<[f32; 3]> = cand.iter().map(|c| c.2).collect();
    let tris: Vec<u32> = cand.iter().map(|c| c.1).collect();
    let psearch = nv.search(ptri, player);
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
        let mut path = nv.path(&psearch, costs[i].unwrap().1, pts[i]);
        nv.smooth(&mut path);
        settle_first(nv, state.first.as_ref(), player, &mut path);
        (state.order, state.first) = (vec![pts[i]], Some(path.clone()));
        return finish(vec![stop(i)], vec![Some(path)], unreachable, 0, 0);
    }

    let key: Vec<[u32; 3]> = pts.iter().map(|p| p.map(f32::to_bits)).collect();
    if state.cache.as_ref().is_none_or(|c| c.nav_id != nav_id || c.key != key) {
        let searches = pts.par_iter().zip(tris.par_iter()).map(|(&p, &t)| nv.search(t, p)).collect();
        state.cache = Some(Cache { nav_id, key, searches });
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
        if let Some((_, end)) = mesh_cost(i, j) { return Some(nv.path(search_of(i), end, pos_of(j))); }
        let (_, end) = mesh_cost(j, i)?;
        let mut p = nv.path(search_of(j), end, pos_of(i));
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
    legs.par_iter_mut().for_each(|p| if let Some(p) = p { nv.smooth(p) });
    if let Some(Some(first)) = legs.first_mut() { settle_first(nv, state.first.as_ref(), player, first); }
    state.order = nodes[1..].iter().map(|&j| pts[j - 1]).collect();
    state.first = legs.first().cloned().flatten();
    finish(nodes[1..].iter().map(|&j| stop(j - 1)).collect(), legs, unreachable, skipped, crossings)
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
    Route { stops, legs, cum, total, jumps, navmesh: true, unreachable, skipped, crossings, player_off_mesh: false, objective: false }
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
            std::thread::sleep(Duration::from_millis(100));
            if !RADAR_ON.load(Ordering::Relaxed) && !crate::walk::active() { continue; }
            let snap = shared.read().unwrap().snapshot.clone();
            let sel = SELECTION.lock().unwrap().clone();
            let (Some(snap), Some(sel)) = (snap, sel) else { *ROUTE.write().unwrap() = None; continue };
            let nav = NAV.read().unwrap().clone();
            let route = compute(&snap, &sel, nav.as_ref(), &mut state);
            *ROUTE.write().unwrap() = Some(Arc::new(route));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn first_leg_sticks_while_the_player_follows_it() {
        let nav = Nav::build(&[crate::nav::RawMesh { verts: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 0.0, 20.0], [0.0, 0.0, 20.0]],
            edges: vec![[0, 1, 0, 0xFFFF], [1, 2, 0, 0xFFFF], [2, 0, 0, 1], [2, 3, 1, 0xFFFF], [3, 0, 1, 0xFFFF]] }]);
        let path = |pts: Vec<[f32; 3]>| Path { jumps: vec![false; pts.len() - 1], free: vec![false; pts.len() - 1], pts };
        let old = path(vec![[2.0, 0.0, 2.0], [10.0, 0.0, 4.0], [18.0, 0.0, 18.0]]);
        let alt = path(vec![[3.0, 0.0, 2.0], [8.0, 0.0, 10.0], [18.0, 0.0, 18.0]]); // почти той же длины
        let mut p = alt.clone();
        settle_first(&nav, Some(&old), [3.0, 0.0, 2.0], &mut p);
        assert_eq!(p.pts, vec![[3.0, 0.0, 2.0], [10.0, 0.0, 4.0], [18.0, 0.0, 18.0]]);
        let mut p = path(vec![[3.0, 0.0, 15.0], [18.0, 0.0, 18.0]]);
        settle_first(&nav, Some(&old), [3.0, 0.0, 15.0], &mut p); // игрок ушёл от старого пути
        assert_eq!(p.pts.len(), 2);
        let mut p = path(vec![[3.0, 0.0, 2.0], [5.0, 0.0, 18.0]]);
        settle_first(&nav, Some(&old), [3.0, 0.0, 2.0], &mut p); // другая цель
        assert_eq!(p.pts, vec![[3.0, 0.0, 2.0], [5.0, 0.0, 18.0]]);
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
}

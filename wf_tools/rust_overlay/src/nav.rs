//! Навмеш Warframe как граф для поиска путей.
//!
//! Формат (расшифрован по живым данным, проверен на всех загруженных комнатах): у каждого `LevelInfo` свой
//! `NavMeshRuntime`. Вершины: f32×3 (локальные, умножаются на матрицу уровня). Рёбра: 5×u16
//! `(вершина_a, вершина_b, полигон_A, полигон_B, 0xFFFF)`; B = 0xFFFF у граничного ребра. Все полигоны
//! треугольные. Раньше эти записи принимали за полигоны, отсюда была «каша» вместо сетки.
//!
//! Узел графа — середина ребра; внутри треугольника узлы его рёбер соединены. В самом навмеше связей между
//! комнатами нет (они не касаются и не пересекаются), поэтому добавляются:
//! 1. проёмы: граничные рёбра разных лоскутов, смотрящие друг на друга через зазор до `LINK_GAP` (эвристика);
//! 2. связи из игры: триггеры уровня `DynamicNavmeshBridge`, двери, разрушаемые люки, `JumpAcross`,
//!    `JumpDown`, `JumpAction`, `WallJumpAction`. У каждого есть ограничивающий параллелепипед (+0x100/+0x110 от
//!    объекта); части навмеша, которые он касается, соединяются. Подъём дороже спуска (игрок умеет и то и другое).
//!
//! 3. свободные спуски: с края верхней части навмеша можно спрыгнуть на нижнюю, если она не дальше 2,5 м по
//!    горизонтали и на 1,5–40 м ниже (в Warframe нет урона от падения); подъём обратно дороже.
//!
//! Граф ищет путь по серединам рёбер, а итоговая ломаная «натягивается» по порталам (воронка), поэтому её длина
//! — это настоящая длина пути со всеми поворотами.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

pub struct RawMesh { pub verts: Vec<[f32; 3]>, pub edges: Vec<[u16; 4]> }

/// Вид связи уровня между частями навмеша.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind { Bridge, Door, Hatch, JumpAcross, JumpDown, JumpUp, Teleport }
impl LinkKind { fn is_jump(self) -> bool { matches!(self, Self::JumpAcross | Self::JumpDown | Self::JumpUp) } }

/// Триггер-связь с ограничивающим параллелепипедом в мировых координатах.
#[derive(Clone, Copy, Debug)]
pub struct LinkBox { pub kind: LinkKind, pub lo: [f32; 3], pub hi: [f32; 3] }

/// Ломаная пути; `jumps[i]` — отрезок i→i+1 это прыжок, подъём или телепорт по связи уровня, а не ходьба;
/// `free[i]` — телепорт: переход мгновенный, длины у него нет.
#[derive(Clone)]
pub struct Path { pub pts: Vec<[f32; 3]>, pub jumps: Vec<bool>, pub free: Vec<bool> }
impl Path {
    /// Настоящая длина вдоль ломаной, со всеми поворотами.
    pub fn length(&self) -> f32 { self.pts.windows(2).zip(&self.free).filter(|(_, &f)| !f).map(|(w, _)| d3(w[0], w[1])).sum() }
    pub fn reverse(&mut self) { self.pts.reverse(); self.jumps.reverse(); self.free.reverse(); }
}

const NONE: u32 = u32::MAX;
const LINK_GAP: f32 = 1.5;
const CELL: f32 = 4.0;
const MAX_DY: f32 = 3.0;
const LOS_STEP: f32 = 0.5;
/// Глубже этого под лучом пол не считается опорой (иначе стены над глубокими залами станут «прозрачными»).
const LOS_DEPTH: f32 = 15.0;
const LOS_EPS: f32 = 0.1;
/// Выпрямление пути: шаг проб пола, перепад пола между пробами (больше — уступ или другой этаж) и допустимый
/// разрыв пола. Разрыв маленький: швы бывают до 1,25 м, но стены и колонны дают разрывы от ~1 м, а сквозь них
/// срезать нельзя. Шире — точка у шва просто остаётся в пути.
const WALK_STEP: f32 = 0.25;
const WALK_DY: f32 = 0.4;
const WALK_GAP: f32 = 0.5;
/// Часть навмеша мельче этого числа узлов (подставка, ящик) связью уровня не считается.
const MIN_COMP: usize = 30;

fn d3(a: [f32; 3], b: [f32; 3]) -> f32 { (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt() }

struct Tri { v: [[f32; 3]; 3], nodes: [u32; 3] }

#[cfg_attr(not(test), allow(dead_code))]
pub struct Nav {
    mid: Vec<[f32; 3]>, ends: Vec<([f32; 3], [f32; 3])>, adj: Vec<Vec<(u32, f32)>>, tris: Vec<Tri>, grid: HashMap<(i32, i32), Vec<u32>>,
    pub links: usize, pub entity_links: usize, pub drop_links: usize, boundary: Vec<([f32; 3], [f32; 3])>, comp: Vec<u32>,
    jump_edges: HashSet<(u32, u32)>, tele_edges: HashSet<(u32, u32)>,
}

pub struct Search { dist: Vec<f32>, parent: Vec<u32>, tri: u32, pt: [f32; 3] }

/// Номер связной компоненты для каждого узла графа.
fn label_components(adj: &[Vec<(u32, f32)>]) -> Vec<u32> {
    let mut comp = vec![u32::MAX; adj.len()];
    let mut next = 0u32;
    for s in 0..adj.len() {
        if comp[s] != u32::MAX { continue; }
        comp[s] = next;
        let mut stack = vec![s as u32];
        while let Some(u) = stack.pop() {
            for &(v, _) in &adj[u as usize] {
                if comp[v as usize] == u32::MAX { comp[v as usize] = next; stack.push(v); }
            }
        }
        next += 1;
    }
    comp
}

fn cell(x: f32, z: f32, size: f32) -> (i32, i32) { ((x / size).floor() as i32, (z / size).floor() as i32) }

fn inside(p: [f32; 3], t: &[[f32; 3]; 3]) -> bool { surface_y(p, t).is_some() }

/// Высота плоскости треугольника над точкой (по XZ), если точка внутри треугольника.
fn surface_y(p: [f32; 3], t: &[[f32; 3]; 3]) -> Option<f32> {
    let [a, b, c] = *t;
    let d = (b[2] - c[2]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[2] - c[2]);
    if d.abs() < 1e-9 { return None; }
    let l1 = ((b[2] - c[2]) * (p[0] - c[0]) + (c[0] - b[0]) * (p[2] - c[2])) / d;
    let l2 = ((c[2] - a[2]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[2] - c[2])) / d;
    let l3 = 1.0 - l1 - l2;
    (l1 >= -1e-5 && l2 >= -1e-5 && l3 >= -1e-5).then(|| l1 * a[1] + l2 * b[1] + l3 * c[1])
}

impl Nav {
    #[cfg(test)]
    pub fn build(meshes: &[RawMesh]) -> Nav { Self::build_linked(meshes, &[]) }

    pub fn build_linked(meshes: &[RawMesh], links: &[LinkBox]) -> Nav { Self::build_with(meshes, links, LINK_GAP, 0.7) }

    pub fn build_with(meshes: &[RawMesh], entity: &[LinkBox], link_gap: f32, min_parallel: f32) -> Nav {
        let (mut mid, mut ends, mut dir, mut adj) = (Vec::new(), Vec::new(), Vec::<[f32; 2]>::new(), Vec::<Vec<(u32, f32)>>::new());
        let (mut boundary, mut tris, mut segments) = (Vec::new(), Vec::new(), Vec::new());
        for m in meshes {
            let mut polys: HashMap<u16, (Vec<u32>, Vec<u16>)> = HashMap::new();
            for &[a, b, pa, pb] in &m.edges {
                let (Some(&va), Some(&vb)) = (m.verts.get(a as usize), m.verts.get(b as usize)) else { continue };
                let id = mid.len() as u32;
                mid.push([(va[0] + vb[0]) / 2.0, (va[1] + vb[1]) / 2.0, (va[2] + vb[2]) / 2.0]);
                let (dx, dz) = (vb[0] - va[0], vb[2] - va[2]);
                let len = dx.hypot(dz);
                dir.push(if len > 1e-4 { [dx / len, dz / len] } else { [0.0, 0.0] });
                adj.push(Vec::new());
                ends.push((va, vb));
                if pb == 0xFFFF { boundary.push(id); segments.push((va, vb)); }
                for q in [pa, pb] {
                    if q == 0xFFFF { continue; }
                    let e = polys.entry(q).or_default();
                    e.0.push(id);
                    for v in [a, b] { if !e.1.contains(&v) { e.1.push(v); } }
                }
            }
            for (nodes, vs) in polys.into_values() {
                for i in 0..nodes.len() {
                    for j in i + 1..nodes.len() {
                        let w = d3(mid[nodes[i] as usize], mid[nodes[j] as usize]);
                        adj[nodes[i] as usize].push((nodes[j], w));
                        adj[nodes[j] as usize].push((nodes[i], w));
                    }
                }
                if vs.len() == 3 && nodes.len() == 3 {
                    tris.push(Tri { v: std::array::from_fn(|i| m.verts[vs[i] as usize]), nodes: [nodes[0], nodes[1], nodes[2]] });
                }
            }
        }
        // Лоскуты: связные куски сетки, между которыми нет общих рёбер (даже внутри одной комнаты).
        let comp = label_components(&adj);
        // Проёмы: граничные рёбра разных лоскутов, лежащие почти параллельно и напротив друг друга.
        let mut bgrid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for &n in &boundary { let m = mid[n as usize]; bgrid.entry(cell(m[0], m[2], 2.0)).or_default().push(n); }
        let mut links = 0;
        for &n in &boundary {
            let m = mid[n as usize];
            let (cx, cz) = cell(m[0], m[2], 2.0);
            for dx in -1..=1 { for dz in -1..=1 {
                for &o in bgrid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                    if o <= n || comp[o as usize] == comp[n as usize] { continue; }
                    let w = d3(m, mid[o as usize]);
                    let (a, b) = (dir[n as usize], dir[o as usize]);
                    if w > link_gap || (a[0] * b[0] + a[1] * b[1]).abs() < min_parallel { continue; }
                    adj[n as usize].push((o, w));
                    adj[o as usize].push((n, w));
                    links += 1;
                }
            }}
        }
        // Связи уровня: части навмеша, которых касается коробка триггера, соединяются между собой.
        let comp = label_components(&adj);
        let mut comp_size: HashMap<u32, usize> = HashMap::new();
        for &c in &comp { *comp_size.entry(c).or_default() += 1; }
        let mut ngrid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, m) in mid.iter().enumerate() { ngrid.entry(cell(m[0], m[2], 3.0)).or_default().push(i as u32); }
        // Ближайший к `center` узел каждой достаточно крупной части внутри коробки [lo, hi].
        let reps_in = |lo: [f32; 3], hi: [f32; 3], center: [f32; 3]| -> Vec<u32> {
            let mut best: HashMap<u32, (f32, u32)> = HashMap::new();
            let (c0, c1) = (cell(lo[0], lo[2], 3.0), cell(hi[0], hi[2], 3.0));
            for gx in c0.0..=c1.0 { for gz in c0.1..=c1.1 {
                for &n in ngrid.get(&(gx, gz)).into_iter().flatten() {
                    let m = mid[n as usize];
                    if (0..3).any(|k| m[k] < lo[k] || m[k] > hi[k]) || comp_size[&comp[n as usize]] < MIN_COMP { continue; }
                    let d = d3(m, center);
                    let e = best.entry(comp[n as usize]).or_insert((d, n));
                    if d < e.0 { *e = (d, n); }
                }
            }}
            best.into_values().map(|b| b.1).collect()
        };
        let (mut jump_edges, mut tele_edges) = (HashSet::new(), HashSet::new());
        let entity_links = std::cell::Cell::new(0usize);
        let mut connect = |adj: &mut Vec<Vec<(u32, f32)>>, a: u32, b: u32, kind: LinkKind| {
            let (pa, pb) = (mid[a as usize], mid[b as usize]);
            let d = d3(pa, pb);
            let (up, down) = match kind {
                LinkKind::Bridge | LinkKind::Door | LinkKind::Hatch => (d + 1.0, d + 1.0),
                LinkKind::JumpAcross => (d * 1.5 + 2.0, d * 1.5 + 2.0),
                LinkKind::JumpDown | LinkKind::JumpUp => (d * 3.0 + 2.0, d * 1.2 + 1.0),
                LinkKind::Teleport => (2.0, 2.0), // мгновенно: стоимость не зависит от расстояния
            };
            let (ab, ba) = if pb[1] >= pa[1] { (up, down) } else { (down, up) };
            adj[a as usize].push((b, ab));
            adj[b as usize].push((a, ba));
            if kind.is_jump() { jump_edges.insert((a, b)); jump_edges.insert((b, a)); }
            if kind == LinkKind::Teleport { tele_edges.insert((a, b)); tele_edges.insert((b, a)); }
            entity_links.set(entity_links.get() + 1);
        };
        // Телепорты: адреса назначения в сущности нет, поэтому пары `TeleportAction` связываются по близости (до 60 м).
        let tele: Vec<&LinkBox> = entity.iter().filter(|l| l.kind == LinkKind::Teleport).collect();
        for i in 0..tele.len() {
            for j in i + 1..tele.len() {
                let c = |l: &LinkBox| [0, 1, 2].map(|k| (l.lo[k] + l.hi[k]) / 2.0);
                if d3(c(tele[i]), c(tele[j])) > 60.0 { continue; }
                let reps = |l: &LinkBox| reps_in(l.lo.map(|v| v - 2.0), l.hi.map(|v| v + 2.0), c(l));
                let (ra, rb) = (reps(tele[i]), reps(tele[j]));
                for &a in &ra { for &b in &rb { if comp[a as usize] != comp[b as usize] { connect(&mut adj, a, b, LinkKind::Teleport); } } }
            }
        }
        for lb in entity.iter().filter(|l| l.kind != LinkKind::Teleport) {
            let center = [0, 1, 2].map(|k| (lb.lo[k] + lb.hi[k]) / 2.0);
            let grow = |m: [f32; 3]| (lb.lo.map(|v| v - m[0]) , lb.hi.map(|v| v + m[0]));
            match lb.kind {
                LinkKind::JumpUp => {
                    // Метка стоит у основания: источник — части в её коробке, цель — другие части выше в радиусе 6 м.
                    let (lo, hi) = grow([2.0, 0.0, 0.0]);
                    let src = reps_in(lo, hi, center);
                    let tgt = reps_in([center[0] - 6.0, center[1] - 1.0, center[2] - 6.0], [center[0] + 6.0, center[1] + 12.0, center[2] + 6.0], center);
                    for &a in &src { for &b in &tgt { if comp[a as usize] != comp[b as usize] { connect(&mut adj, a, b, lb.kind); } } }
                }
                LinkKind::Teleport => {}
                _ => {
                    let (lo, hi) = grow([2.0, 0.0, 0.0]);
                    let reps = reps_in(lo, hi, center);
                    for i in 0..reps.len() { for j in i + 1..reps.len() { connect(&mut adj, reps[i], reps[j], lb.kind); } }
                }
            }
        }
        // Свободные спуски: с граничного узла верхней части вниз на другую часть, до 2 лучших пар на пару частей.
        let entity_only = entity_links.get();
        let comp = label_components(&adj);
        let mut comp_size: HashMap<u32, usize> = HashMap::new();
        for &c in &comp { *comp_size.entry(c).or_default() += 1; }
        let mut drops: HashMap<(u32, u32), Vec<(f32, u32, u32)>> = HashMap::new();
        for &a in &boundary {
            let ca = comp[a as usize];
            if comp_size[&ca] < MIN_COMP { continue; }
            let pa = mid[a as usize];
            let (cx, cz) = cell(pa[0], pa[2], 3.0);
            for dx in -1..=1 { for dz in -1..=1 {
                for &b in ngrid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                    let cb = comp[b as usize];
                    if cb == ca || comp_size[&cb] < MIN_COMP { continue; }
                    let pb = mid[b as usize];
                    let (fall, h) = (pa[1] - pb[1], (pa[0] - pb[0]).hypot(pa[2] - pb[2]));
                    if (1.5..=40.0).contains(&fall) && h <= 2.5 { drops.entry((ca, cb)).or_default().push((h, a, b)); }
                }
            }}
        }
        for mut v in drops.into_values() {
            v.sort_by(|x, y| x.0.total_cmp(&y.0));
            for &(_, a, b) in v.iter().take(2) { connect(&mut adj, a, b, LinkKind::JumpDown); }
        }
        let drop_links = entity_links.get() - entity_only;
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            let xs = t.v.map(|v| v[0]); let zs = t.v.map(|v| v[2]);
            let (lo, hi) = (cell(xs.iter().cloned().fold(f32::MAX, f32::min), zs.iter().cloned().fold(f32::MAX, f32::min), CELL),
                            cell(xs.iter().cloned().fold(f32::MIN, f32::max), zs.iter().cloned().fold(f32::MIN, f32::max), CELL));
            for gx in lo.0..=hi.0 { for gz in lo.1..=hi.1 { grid.entry((gx, gz)).or_default().push(i as u32); } }
        }
        let comp = label_components(&adj);
        Nav { mid, ends, adj, tris, grid, links, entity_links: entity_only, drop_links, boundary: segments, comp, jump_edges, tele_edges }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Размеры связных компонент графа (по убыванию), для диагностики связности.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn component_sizes(&self) -> Vec<usize> {
        let mut seen = vec![false; self.mid.len()];
        let mut sizes = Vec::new();
        for s in 0..self.mid.len() {
            if seen[s] { continue; }
            let (mut stack, mut n) = (vec![s as u32], 0usize);
            seen[s] = true;
            while let Some(u) = stack.pop() { n += 1; for &(v, _) in &self.adj[u as usize] { if !seen[v as usize] { seen[v as usize] = true; stack.push(v); } } }
            sizes.push(n);
        }
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        sizes
    }

    /// Граничные рёбра сетки (контуры комнат), для калибровки наложения на миникарту.
    pub fn boundary(&self) -> &[([f32; 3], [f32; 3])] { &self.boundary }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Центры каждого `step`-го треугольника в радиусе `radius` от `p` (для отладочных точек маршрута).
    pub fn centroids_near(&self, p: [f32; 3], radius: f32, step: usize) -> Vec<[f32; 3]> {
        self.tris.iter().step_by(step.max(1)).map(|t| [0, 1, 2].map(|k| (t.v[0][k] + t.v[1][k] + t.v[2][k]) / 3.0))
            .filter(|c| (c[0] - p[0]).hypot(c[2] - p[2]) < radius && (c[1] - p[1]).abs() < MAX_DY).collect()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn triangles(&self) -> usize { self.tris.len() }

    /// Прямая видимость по лучу от глаз `a` до головы `b` (работает и между этажами). Луч перекрыт, если
    /// - проходит сквозь плиту пола/потолка: между соседними точками луча он пересекает плоскость треугольника навмеша,
    ///   лежащего под этой точкой (так отсекается враг этажом выше/ниже и враг в глубине балкона, если смотреть снизу);
    /// - на отрезке длиннее шва (LINK_GAP) под лучом нет никакого пола в пределах LOS_DEPTH: там стена или колонна.
    /// Враг на балконе у края, внизу за обрывом или в прыжке виден: под лучом остаётся нижний пол.
    /// shortcut: стена верхнего этажа над комнатой нижнего не видна (под ней есть пол), низкое укрытие закрывает обзор;
    /// точный рейкаст — если появится геометрия уровня.
    pub fn visible(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        let len = (b[0] - a[0]).hypot(b[2] - a[2]);
        let steps = (len / LOS_STEP).ceil().max(1.0) as usize;
        let (mut gap, mut prev) = (0.0, a[1]);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
            let mut under = false;
            for &n in self.grid.get(&cell(p[0], p[2], CELL)).into_iter().flatten() {
                let Some(y) = surface_y(p, &self.tris[n as usize].v) else { continue };
                if (prev - y) * (p[1] - y) < 0.0 { return false; } // концы луча — глаза и голова, на плите они не лежат
                if p[1] - y > -LOS_EPS && p[1] - y < LOS_DEPTH { under = true; }
            }
            if under { gap = 0.0; } else { gap += len / steps as f32; if gap > LINK_GAP { return false; } }
            prev = p[1];
        }
        true
    }

    /// Ближайший к `p` треугольник связной части `comp` не дальше `radius` (по центру, в 3D) и его центр.
    pub fn nearest_in(&self, p: [f32; 3], comp: u32, radius: f32) -> Option<(u32, [f32; 3])> {
        let (cx, cz) = cell(p[0], p[2], CELL);
        let r = (radius / CELL).ceil() as i32;
        let mut best: Option<(f32, u32, [f32; 3])> = None;
        for dx in -r..=r { for dz in -r..=r {
            for &i in self.grid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                if self.component(i) != comp { continue; }
                let t = &self.tris[i as usize];
                let c = [0, 1, 2].map(|k| (t.v[0][k] + t.v[1][k] + t.v[2][k]) / 3.0);
                let d = d3(c, p);
                if d < radius && best.is_none_or(|b| d < b.0) { best = Some((d, i, c)); }
            }
        }}
        best.map(|b| (b.1, b.2))
    }

    /// Высота пола под (x, z), ближайшего по высоте к `y`.
    pub fn ground(&self, x: f32, z: f32, y: f32) -> Option<f32> {
        self.grid.get(&cell(x, z, CELL)).into_iter().flatten()
            .filter_map(|&n| surface_y([x, 0.0, z], &self.tris[n as usize].v))
            .min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()))
    }

    /// По прямой a→b можно пройти по навмешу: пол под отрезком непрерывен (перепад между пробами ≤ WALK_DY,
    /// разрывы ≤ WALK_GAP) и в конце это тот же пол, на котором стоит `b`. Работает и на лестницах, и под балконами.
    pub fn walkable(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        let Some(mut y) = self.ground(a[0], a[2], a[1]).filter(|g| (g - a[1]).abs() < MAX_DY) else { return false };
        let len = (b[0] - a[0]).hypot(b[2] - a[2]);
        let n = (len / WALK_STEP).ceil().max(1.0) as usize;
        let mut gap = 0.0;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            match self.ground(a[0] + (b[0] - a[0]) * t, a[2] + (b[2] - a[2]) * t, y).filter(|g| (g - y).abs() <= WALK_DY) {
                Some(g) => { y = g; gap = 0.0; }
                None => { gap += len / n as f32; if gap > WALK_GAP { return false; } }
            }
        }
        gap == 0.0 && self.ground(b[0], b[2], b[1]).is_some_and(|g| (g - y).abs() <= WALK_DY)
    }

    /// Выпрямляет участки ходьбы: из каждой опорной точки путь идёт прямо к самой дальней следующей точке, до
    /// которой отрезок проходим (`walkable`). Воронка натягивает путь только внутри коридора графа, а граф по серединам
    /// рёбер выбирает коридор ступеньками, и путь гнулся на внутренних вершинах сетки. Прыжки и телепорты не трогаются.
    /// shortcut: жадно до первой неудачной точки, а не самая дальняя видимая; хватает, пока изломы идут по углам.
    pub fn smooth(&self, p: &mut Path) {
        let (mut pts, mut jumps, mut free) = (vec![p.pts[0]], Vec::new(), Vec::new());
        let mut i = 0;
        while i + 1 < p.pts.len() {
            let mut j = i + 1;
            if !p.jumps[i] {
                while j + 1 < p.pts.len() && !p.jumps[j] && self.walkable(p.pts[i], p.pts[j + 1]) { j += 1; }
            }
            pts.push(p.pts[j]); jumps.push(p.jumps[i]); free.push(p.free[i]);
            i = j;
        }
        *p = Path { pts, jumps, free };
    }

    /// Треугольник под точкой (по высоте ближайший); если точка вне сетки — ближайший в радиусе ~4 м.
    pub fn locate(&self, p: [f32; 3]) -> Option<u32> { self.locate_within(p, MAX_DY, 4.0) }

    /// Пол под игроком: обычный допуск по высоте, а в прыжке, падении или на конструкции над навмешем до 40 м.
    /// Последним — ближайший треугольник до 8 м вбок: на старте миссии игрок стоит в воде без навмеша
    /// (проверено: 5 м до центра ближайшего треугольника), и первый отрезок пути ведёт на навмеш.
    pub fn locate_player(&self, p: [f32; 3]) -> Option<u32> {
        self.locate(p).or_else(|| self.locate_within(p, 40.0, 4.0)).or_else(|| self.locate_within(p, MAX_DY, 8.0))
    }

    fn locate_within(&self, p: [f32; 3], max_dy: f32, radius: f32) -> Option<u32> {
        let (cx, cz) = cell(p[0], p[2], CELL);
        let height = |t: &Tri| ((t.v[0][1] + t.v[1][1] + t.v[2][1]) / 3.0 - p[1]).abs();
        let mut best: Option<(f32, u32)> = None;
        for &i in self.grid.get(&(cx, cz)).into_iter().flatten() {
            let t = &self.tris[i as usize];
            let dy = height(t);
            if dy < max_dy && inside(p, &t.v) && best.is_none_or(|(b, _)| dy < b) { best = Some((dy, i)); }
        }
        if best.is_some() { return best.map(|b| b.1); }
        let r = (radius / CELL).ceil() as i32;
        for dx in -r..=r { for dz in -r..=r {
            for &i in self.grid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                let t = &self.tris[i as usize];
                let c = [0, 1, 2].map(|k| (t.v[0][k] + t.v[1][k] + t.v[2][k]) / 3.0);
                let d = (c[0] - p[0]).hypot(c[2] - p[2]);
                if height(t) < max_dy && d < radius && best.is_none_or(|(b, _)| d < b) { best = Some((d, i)); }
            }
        }}
        best.map(|b| b.1)
    }

    /// Диагностика: ближайший треугольник по горизонтали (расстояние до центра, разница высот, внутри ли).
    #[cfg(test)]
    pub fn nearest_debug(&self, p: [f32; 3]) -> Option<(f32, f32, bool)> {
        self.tris.iter().map(|t| {
            let c = [0, 1, 2].map(|k| (t.v[0][k] + t.v[1][k] + t.v[2][k]) / 3.0);
            ((c[0] - p[0]).hypot(c[2] - p[2]), c[1] - p[1], inside(p, &t.v))
        }).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Диагностика: для части `tri` ближайшие другие крупные части (горизонталь, перепад высоты `свой − чужой`, 3D).
    #[cfg(test)]
    pub fn nearest_other(&self, tri: u32, top: usize) -> Vec<(f32, f32, f32, usize, [f32; 3])> {
        let c = self.component(tri);
        let mut sizes: HashMap<u32, usize> = HashMap::new();
        for &x in &self.comp { *sizes.entry(x).or_default() += 1; }
        let mine: Vec<usize> = (0..self.mid.len()).filter(|&i| self.comp[i] == c).collect();
        let mut best: HashMap<u32, (f32, f32, f32, [f32; 3])> = HashMap::new();
        for (j, m) in self.mid.iter().enumerate() {
            let cj = self.comp[j];
            if cj == c || sizes[&cj] < MIN_COMP { continue; }
            for &i in mine.iter().step_by(3) {
                let a = self.mid[i];
                let (h, dy) = ((a[0] - m[0]).hypot(a[2] - m[2]), a[1] - m[1]);
                let d = (h * h + dy * dy).sqrt();
                let e = best.entry(cj).or_insert((f32::MAX, 0.0, f32::MAX, [0.0; 3]));
                if d < e.2 { *e = (h, dy, d, [0, 1, 2].map(|k| (a[k] + m[k]) / 2.0)); }
            }
        }
        let mut v: Vec<_> = best.into_iter().map(|(k, (h, dy, d, mid))| (h, dy, d, sizes[&k], mid)).collect();
        v.sort_by(|a, b| a.2.total_cmp(&b.2));
        v.truncate(top);
        v
    }

    #[cfg(test)]
    pub fn component_size(&self, tri: u32) -> usize { let c = self.component(tri); self.comp.iter().filter(|&&x| x == c).count() }

    /// Номер компоненты связности треугольника: путь между двумя точками есть, только если номера равны.
    pub fn component(&self, tri: u32) -> u32 { self.comp[self.tris[tri as usize].nodes[0] as usize] }

    /// Дейкстра от точки `pt`, лежащей в треугольнике `tri`; расстояния до всех узлов.
    pub fn search(&self, tri: u32, pt: [f32; 3]) -> Search {
        let n = self.mid.len();
        let (mut dist, mut parent) = (vec![f32::INFINITY; n], vec![NONE; n]);
        let mut heap = BinaryHeap::new();
        for &node in &self.tris[tri as usize].nodes {
            let d = d3(pt, self.mid[node as usize]);
            dist[node as usize] = d;
            heap.push(Reverse((d.to_bits(), node)));
        }
        while let Some(Reverse((bits, u))) = heap.pop() {
            let d = f32::from_bits(bits);
            if d > dist[u as usize] { continue; }
            for &(v, w) in &self.adj[u as usize] {
                let nd = d + w;
                if nd < dist[v as usize] { dist[v as usize] = nd; parent[v as usize] = u; heap.push(Reverse((nd.to_bits(), v))); }
            }
        }
        Search { dist, parent, tri, pt }
    }

    /// Длина пути от источника поиска до точки в треугольнике `tri` и конечный узел (NONE = тот же треугольник).
    pub fn cost(&self, s: &Search, tri: u32, pt: [f32; 3]) -> Option<(f32, u32)> {
        if tri == s.tri { return Some((d3(s.pt, pt), NONE)); }
        self.tris[tri as usize].nodes.iter()
            .map(|&n| (s.dist[n as usize] + d3(self.mid[n as usize], pt), n))
            .filter(|(d, _)| d.is_finite()).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Путь от источника до `pt` через узлы, найденные в `cost`. Участки ходьбы между связями уровня
    /// натягиваются по порталам (воронка), прыжки остаются отдельными отрезками.
    pub fn path(&self, s: &Search, end: u32, pt: [f32; 3]) -> Path {
        let mut chain = Vec::new();
        let mut cur = end;
        while cur != NONE { chain.push(cur); cur = s.parent[cur as usize]; }
        chain.reverse();
        if chain.is_empty() { return Path { pts: vec![s.pt, pt], jumps: vec![false], free: vec![false] }; }
        let mut runs: Vec<Vec<u32>> = vec![Vec::new()];
        let mut hops: Vec<(bool, bool)> = Vec::new(); // (прыжок, телепорт) перед каждым участком, кроме первого
        for (i, &n) in chain.iter().enumerate() {
            let e = i.checked_sub(1).map(|k| (chain[k], n));
            let (jump, tele) = (e.is_some_and(|e| self.jump_edges.contains(&e)), e.is_some_and(|e| self.tele_edges.contains(&e)));
            if jump || tele { runs.push(Vec::new()); hops.push((jump, tele)); }
            runs.last_mut().unwrap().push(n);
        }
        let (mut pts, mut jumps, mut free) = (Vec::new(), Vec::new(), Vec::new());
        for (ri, run) in runs.iter().enumerate() {
            let (first, last) = (ri == 0, ri + 1 == runs.len());
            let start = if first { s.pt } else { self.mid[run[0] as usize] };
            let goal = if last { pt } else { self.mid[*run.last().unwrap() as usize] };
            // Узел, совпадающий со стартом или целью участка, порталом не служит.
            let lo = if first { 0 } else { 1 };
            let hi = if last { run.len() } else { run.len() - 1 };
            let portals: Vec<_> = if lo < hi { run[lo..hi].iter().map(|&n| self.ends[n as usize]).collect() } else { Vec::new() };
            if ri > 0 { let (j, t) = hops[ri - 1]; jumps.push(j || t); free.push(t); }
            for (k, c) in funnel(start, goal, &portals).into_iter().enumerate() {
                if k > 0 { jumps.push(false); free.push(false); }
                pts.push(c);
            }
        }
        Path { pts, jumps, free }
    }
}

/// >0, если c левее направления a→b (в плоскости XZ).
fn cross(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 { (b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0]) }

/// Кратчайшая «натянутая» ломаная от `start` до `goal` через последовательность порталов (рёбер-проходов).
/// Алгоритм воронки (simple stupid funnel); левая и правая точки каждого портала определяются по ходу пути.
fn funnel(start: [f32; 3], goal: [f32; 3], ends: &[([f32; 3], [f32; 3])]) -> Vec<[f32; 3]> {
    let mids: Vec<[f32; 3]> = ends.iter().map(|(a, b)| [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0)).collect();
    let mut all = vec![(start, start)];
    for (i, &(a, b)) in ends.iter().enumerate() {
        let prev = if i == 0 { start } else { mids[i - 1] };
        let next = if i + 1 == ends.len() { goal } else { mids[i + 1] };
        all.push(if cross(prev, next, a) >= cross(prev, next, b) { (a, b) } else { (b, a) });
    }
    all.push((goal, goal));
    let same = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).abs() < 1e-5 && (a[2] - b[2]).abs() < 1e-5;
    let (mut apex, mut left, mut right) = (start, start, start);
    let (mut li, mut ri) = (0usize, 0usize);
    let mut pts = vec![start];
    let (mut i, mut guard) = (1usize, 0usize);
    while i < all.len() && guard < 20 * all.len() + 100 {
        guard += 1;
        let (l, r) = all[i];
        if cross(apex, right, r) >= 0.0 {
            if same(apex, right) || cross(apex, left, r) < 0.0 { right = r; ri = i; }
            else { pts.push(left); apex = left; (left, right, ri) = (apex, apex, li); i = li + 1; continue; }
        }
        if cross(apex, left, l) <= 0.0 {
            if same(apex, left) || cross(apex, right, l) > 0.0 { left = l; li = i; }
            else { pts.push(right); apex = right; (left, right, li) = (apex, apex, ri); i = ri + 1; continue; }
        }
        i += 1;
    }
    if !same(*pts.last().unwrap(), goal) { pts.push(goal); }
    pts.dedup_by(|b, a| same(*a, *b)); // несколько порталов в одной вершине дают повторы
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Прямоугольная комната из треугольников: x∈[x0,x0+w], z∈[z0,z0+h], шаг 1 м.
    fn room(x0: f32, z0: f32, w: usize, h: usize) -> RawMesh {
        let verts: Vec<[f32; 3]> = (0..=h).flat_map(|j| (0..=w).map(move |i| [x0 + i as f32, 0.0, z0 + j as f32])).collect();
        let vi = |i: usize, j: usize| (j * (w + 1) + i) as u16;
        let mut tris = Vec::new();
        for j in 0..h { for i in 0..w {
            tris.push([vi(i, j), vi(i + 1, j), vi(i + 1, j + 1)]);
            tris.push([vi(i, j), vi(i + 1, j + 1), vi(i, j + 1)]);
        }}
        let mut owners: HashMap<(u16, u16), Vec<u16>> = HashMap::new();
        for (p, t) in tris.iter().enumerate() {
            for k in 0..3 { let (a, b) = (t[k], t[(k + 1) % 3]); owners.entry((a.min(b), a.max(b))).or_default().push(p as u16); }
        }
        let edges = owners.into_iter().map(|((a, b), o)| [a, b, o[0], *o.get(1).unwrap_or(&0xFFFF)]).collect();
        RawMesh { verts, edges }
    }

    fn route(nav: &Nav, a: [f32; 3], b: [f32; 3]) -> Option<f32> {
        let (ta, tb) = (nav.locate(a)?, nav.locate(b)?);
        Some(nav.cost(&nav.search(ta, a), tb, b)?.0)
    }

    #[test]
    fn single_room_cost_is_close_to_straight() {
        let nav = Nav::build(&[room(0.0, 0.0, 10, 4)]);
        let c = route(&nav, [0.5, 0.0, 0.5], [9.5, 0.0, 3.5]).unwrap();
        let straight = d3([0.5, 0.0, 0.5], [9.5, 0.0, 3.5]);
        assert!(c >= straight - 1e-3 && c < straight * 1.4, "cost {c} straight {straight}");
    }

    #[test]
    fn rooms_across_a_small_gap_are_linked_but_not_across_a_big_one() {
        let near = Nav::build(&[room(0.0, 0.0, 10, 2), room(0.0, 2.6, 10, 2)]);
        assert!(near.links > 0);
        assert!(route(&near, [5.5, 0.0, 0.5], [5.5, 0.0, 4.0]).is_some());
        let far = Nav::build(&[room(0.0, 0.0, 10, 2), room(0.0, 7.0, 10, 2)]);
        assert_eq!(far.links, 0);
        assert!(route(&far, [5.5, 0.0, 0.5], [5.5, 0.0, 8.0]).is_none());
    }

    fn lift(mut m: RawMesh, dy: f32) -> RawMesh { for v in &mut m.verts { v[1] += dy; } m }

    #[test]
    fn visibility_works_across_levels_and_is_blocked_by_walls_and_slabs() {
        let eye = |p: [f32; 3]| [p[0], p[1] + 1.6, p[2]];
        let a = eye([0.5, 0.0, 0.5]);
        let seam = Nav::build(&[room(0.0, 0.0, 10, 2), room(0.0, 2.6, 10, 2)]); // шов 0,6 м: проём между комнатами
        assert!(seam.visible(a, eye([9.5, 0.0, 4.0])));
        assert!(seam.visible([0.5, 4.1, 0.5], eye([9.5, 0.0, 4.0])), "в прыжке видно");
        let wall = Nav::build(&[room(0.0, 0.0, 10, 2), room(0.0, 5.0, 10, 2)]); // 3 м без пола: стена
        assert!(!wall.visible(a, eye([9.5, 0.0, 6.0])));
        let floors = Nav::build(&[room(0.0, 0.0, 10, 4), lift(room(0.0, 0.0, 10, 4), 5.0)]); // этаж над этажом
        assert!(floors.visible(a, eye([9.5, 0.0, 3.5])));
        assert!(!floors.visible(a, eye([9.5, 5.0, 3.5])), "сквозь потолок не видно");
        assert!(!floors.visible(a, eye([30.0, 0.0, 0.5])), "за пределами навмеша — стена");
        // Зал 20×10 и балкон на 5 м над его правой частью (x 15..20).
        let hall = Nav::build(&[room(0.0, 0.0, 20, 10), lift(room(15.0, 0.0, 5, 10), 5.0)]);
        assert!(hall.visible(eye([1.0, 0.0, 5.0]), eye([15.5, 5.0, 5.0])), "враг у края балкона виден снизу");
        assert!(!hall.visible(eye([14.0, 0.0, 5.0]), eye([19.5, 5.0, 5.0])), "из-под балкона его глубину не видно");
        assert!(hall.visible(eye([16.0, 5.0, 5.0]), eye([2.0, 0.0, 5.0])), "с балкона виден пол зала");
    }

    fn walk(nav: &Nav, a: [f32; 3], b: [f32; 3]) -> Option<Path> {
        let (ta, tb) = (nav.locate_player(a)?, nav.locate(b)?);
        let s = nav.search(ta, a);
        let (_, end) = nav.cost(&s, tb, b)?;
        Some(nav.path(&s, end, b))
    }

    #[test]
    fn path_in_an_open_room_is_straight() {
        // Воронка убирает зигзаг по серединам рёбер; граф выбирает коридор ступеньками, поэтому до прямой
        // линии не дотягивает, но остаётся в пределах нескольких процентов и не длиннее пути графа.
        let nav = Nav::build(&[room(0.0, 0.0, 12, 6)]);
        let (a, b) = ([0.5, 0.0, 0.5], [11.5, 0.0, 5.5]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let s = nav.search(ta, a);
        let (graph_cost, end) = nav.cost(&s, tb, b).unwrap();
        let p = nav.path(&s, end, b);
        let straight = d3(a, b);
        assert!(p.length() >= straight - 1e-3 && p.length() < straight * 1.08, "длина {} прямая {}", p.length(), straight);
        assert!(p.length() < graph_cost - 0.2, "воронка должна заметно сократить путь по серединам: {} против {}", p.length(), graph_cost);
        assert!(p.pts.len() <= 4, "лишние изгибы: {:?}", p.pts);
    }

    #[test]
    fn taut_path_bends_only_at_the_corner_and_is_shorter_than_the_midpoint_route() {
        // Г-образный коридор: ширина 2 м, поворот на 90°. Натянутый путь огибает внутренний угол.
        let nav = Nav::build(&[room(0.0, 0.0, 10, 2), room(8.0, 2.0, 2, 8)]);
        let (a, b) = ([0.5, 0.0, 0.5], [9.5, 0.0, 9.5]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let s = nav.search(ta, a);
        let (graph_cost, end) = nav.cost(&s, tb, b).unwrap();
        let p = nav.path(&s, end, b);
        assert!(p.length() <= graph_cost + 1e-3, "натянутый {} против графа {}", p.length(), graph_cost);
        assert!(p.length() >= d3(a, b) - 1e-3);
        assert!(p.pts.len() <= 6, "лишние изгибы: {:?}", p.pts);
        assert!(p.pts.iter().any(|c| (c[0] - 8.0).abs() < 1e-3 && (c[2] - 2.0).abs() < 1e-3), "нет поворота у внутреннего угла (8,2): {:?}", p.pts);
    }

    #[test]
    fn level_links_connect_floors_and_doors() {
        // Дверь соединяет комнаты, между которыми 6 м пустоты; JumpDown — верхний этаж с нижним.
        let door = LinkBox { kind: LinkKind::Door, lo: [1.0, -1.0, 4.0], hi: [3.0, 1.0, 10.0] };
        let a_b = [room(0.0, 0.0, 4, 4), room(0.0, 10.0, 4, 4)];
        assert!(walk(&Nav::build(&a_b), [2.0, 0.0, 2.0], [2.0, 0.0, 12.0]).is_none());
        let nav = Nav::build_linked(&a_b, &[door]);
        assert!(nav.entity_links > 0);
        let p = walk(&nav, [2.0, 0.0, 2.0], [2.0, 0.0, 12.0]).unwrap();
        assert!(p.jumps.iter().all(|j| !j), "дверь — ходьба, а не прыжок");

        let down = LinkBox { kind: LinkKind::JumpDown, lo: [0.0, 1.0, 3.0], hi: [4.0, 6.0, 6.0] };
        let floors = [lift(room(0.0, 0.0, 4, 4), 5.0), room(0.0, 7.0, 4, 4)];
        let nav = Nav::build_linked(&floors, &[down]);
        let (upper, lower) = ([2.0, 5.0, 2.0], [2.0, 0.0, 9.0]);
        let go_down = walk(&nav, upper, lower).unwrap();
        assert!(go_down.jumps.iter().any(|&j| j), "спуск должен идти по связи JumpDown");
        let (ta, tb) = (nav.locate(upper).unwrap(), nav.locate(lower).unwrap());
        let (down_cost, up_cost) = (nav.cost(&nav.search(ta, upper), tb, lower).unwrap().0, nav.cost(&nav.search(tb, lower), ta, upper).unwrap().0);
        assert!(up_cost > down_cost, "подъём ({up_cost}) должен быть дороже спуска ({down_cost})");
    }

    #[test]
    fn free_drop_links_a_ledge_to_the_floor_below() {
        let floors = [lift(room(0.0, 0.0, 4, 4), 10.0), room(0.0, 4.5, 4, 4)];
        let nav = Nav::build(&floors);
        assert!(nav.drop_links > 0);
        let (upper, lower) = ([2.0, 10.0, 2.0], [2.0, 0.0, 6.5]);
        let down = walk(&nav, upper, lower).unwrap();
        assert!(down.jumps.iter().any(|&j| j), "спуск должен быть помечен как прыжок");
        let (tu, tl) = (nav.locate(upper).unwrap(), nav.locate(lower).unwrap());
        let (c_down, c_up) = (nav.cost(&nav.search(tu, upper), tl, lower).unwrap().0, nav.cost(&nav.search(tl, lower), tu, upper).unwrap().0);
        assert!(c_up > c_down, "подъём ({c_up}) должен быть дороже спуска ({c_down})");
    }

    #[test]
    fn teleport_pair_links_distant_rooms_and_costs_no_distance() {
        // Две комнаты в 40 м друг от друга и пара телепортов у их краёв.
        let rooms = [room(0.0, 0.0, 4, 4), room(0.0, 44.0, 4, 4)];
        let tp = |z: f32| LinkBox { kind: LinkKind::Teleport, lo: [1.5, -0.5, z - 0.5], hi: [2.5, 0.5, z + 0.5] };
        assert!(walk(&Nav::build(&rooms), [2.0, 0.0, 2.0], [2.0, 0.0, 46.0]).is_none());
        let nav = Nav::build_linked(&rooms, &[tp(3.5), tp(44.5)]);
        let p = walk(&nav, [2.0, 0.0, 2.0], [2.0, 0.0, 46.0]).unwrap();
        assert!(p.free.iter().any(|&f| f), "переход должен быть помечен как телепорт");
        assert!(p.length() < 12.0, "телепорт не должен прибавлять расстояние между комнатами: {}", p.length());
    }

    #[test]
    fn components_stay_apart_without_a_link() {
        let nav = Nav::build(&[lift(room(0.0, 0.0, 4, 4), 5.0), room(0.0, 7.0, 4, 4)]);
        assert!(walk(&nav, [2.0, 5.0, 2.0], [2.0, 0.0, 9.0]).is_none());
    }

    #[test]
    fn unlinked_rooms_are_different_components() {
        let nav = Nav::build(&[room(0.0, 0.0, 4, 4), room(0.0, 4.5, 4, 4), room(0.0, 20.0, 4, 4)]);
        let c = |z: f32| nav.component(nav.locate([2.0, 0.0, z]).unwrap());
        assert_eq!(c(1.0), c(6.0)); // зазор 0,5 м: проём
        assert_ne!(c(1.0), c(21.0)); // 11 м пустоты: пути нет
    }

    #[test]
    fn path_goes_around_a_wall_instead_of_through_it() {
        // U-образная планировка: точки в верхушках стоек на расстоянии 8 м по прямой, но между ними стена.
        let nav = Nav::build(&[room(0.0, 0.0, 10, 2), room(0.0, 2.6, 2, 8), room(8.0, 2.6, 2, 8)]);
        let (a, b) = ([1.0, 0.0, 9.5], [9.0, 0.0, 9.5]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let s = nav.search(ta, a);
        let (c, end) = nav.cost(&s, tb, b).unwrap();
        assert!(c > 15.0, "обход должен быть длинным, а не {c}");
        let path = nav.path(&s, end, b).pts;
        assert_eq!(path.first(), Some(&a));
        assert_eq!(path.last(), Some(&b));
        assert!(path.iter().any(|p| p[2] < 2.7), "путь должен дойти до перемычки внизу, а не идти по прямой между стойками");
        let mut p = nav.path(&s, end, b);
        nav.smooth(&mut p);
        assert!(p.pts.iter().any(|p| p[2] < 2.7) && p.pts.first() == Some(&a) && p.pts.last() == Some(&b), "выпрямление срезало стену: {:?}", p.pts);
    }

    #[test]
    fn smoothing_straightens_open_floor_but_keeps_corners_and_jumps() {
        let open = Nav::build(&[room(0.0, 0.0, 12, 6)]);
        let (a, b) = ([0.5, 0.0, 0.5], [11.5, 0.0, 5.5]);
        let mut p = walk(&open, a, b).unwrap();
        open.smooth(&mut p);
        assert_eq!(p.pts, vec![a, b], "в открытом зале остаётся прямая");
        assert!((p.length() - d3(a, b)).abs() < 1e-3);
        // Г-образный коридор: поворот у внутреннего угла остаётся, ступеньки до него исчезают.
        let l = Nav::build(&[room(0.0, 0.0, 10, 2), room(8.0, 2.0, 2, 8)]);
        let mut p = walk(&l, [0.5, 0.0, 0.5], [9.5, 0.0, 9.5]).unwrap();
        l.smooth(&mut p);
        assert_eq!(p.pts.len(), 3, "{:?}", p.pts);
        assert!((p.pts[1][0] - 8.0).abs() < 1e-3 && (p.pts[1][2] - 2.0).abs() < 1e-3, "{:?}", p.pts);
        // Прыжок остаётся отдельным отрезком, ходьба вокруг него выпрямляется.
        let q = |x: f32, z: f32| [x, 0.0, z];
        let mut p = Path { pts: vec![q(1.0, 1.0), q(3.0, 4.0), q(5.0, 1.0), q(6.0, 1.0), q(8.0, 4.0), q(11.0, 1.0)],
            jumps: vec![false, false, true, false, false], free: vec![false; 5] };
        open.smooth(&mut p);
        assert_eq!(p.pts, vec![q(1.0, 1.0), q(5.0, 1.0), q(6.0, 1.0), q(11.0, 1.0)]);
        assert_eq!(p.jumps, vec![false, true, false]);
    }

    #[test]
    fn walkable_crosses_small_seams_but_not_gaps_ledges_or_floors() {
        let (a, b) = ([1.0, 0.0, 1.0], [9.0, 0.0, 1.0]);
        assert!(Nav::build(&[room(0.0, 0.0, 5, 2), room(5.3, 0.0, 5, 2)]).walkable(a, b), "шов 0,3 м");
        assert!(!Nav::build(&[room(0.0, 0.0, 5, 2), room(6.0, 0.0, 5, 2)]).walkable(a, b), "разрыв 1 м — стена");
        assert!(!Nav::build(&[room(0.0, 0.0, 5, 2), lift(room(5.0, 0.0, 5, 2), 1.0)]).walkable(a, [9.0, 1.0, 1.0]), "уступ 1 м");
        let two = Nav::build(&[room(0.0, 0.0, 10, 2), lift(room(0.0, 0.0, 10, 2), 3.0)]);
        assert!(two.walkable(a, b) && two.walkable([1.0, 3.0, 1.0], [9.0, 3.0, 1.0]), "по своему этажу");
        assert!(!two.walkable(a, [9.0, 3.0, 1.0]), "на другой этаж прямой нет");
    }

    #[test]
    fn patches_inside_one_mesh_are_linked_too() {
        // Два лоскута в одном меше, шов 0,6 м: раньше связи строились только между разными комнатами.
        let (a, b) = (room(0.0, 0.0, 10, 2), room(0.0, 2.6, 10, 2));
        let (vo, po) = (a.verts.len() as u16, a.edges.iter().flat_map(|e| [e[2], e[3]]).filter(|&p| p != 0xFFFF).max().unwrap() + 1);
        let mut merged = a;
        let shift = |p: u16| if p == 0xFFFF { p } else { p + po };
        merged.edges.extend(b.edges.iter().map(|e| [e[0] + vo, e[1] + vo, shift(e[2]), shift(e[3])]));
        merged.verts.extend(b.verts);
        let nav = Nav::build(&[merged]);
        assert!(nav.links > 0);
        assert!(route(&nav, [5.5, 0.0, 0.5], [5.5, 0.0, 4.0]).is_some());
    }

    #[test]
    fn player_in_the_air_finds_the_floor_below() {
        let nav = Nav::build(&[room(0.0, 0.0, 4, 4)]);
        let p = [2.0, 8.0, 2.0]; // 8 м над полом: объект так не найти, игрока в падении можно
        assert!(nav.locate(p).is_none());
        assert!(nav.locate_player(p).is_some());
        assert!(nav.locate_player([2.0, 60.0, 2.0]).is_none());
    }

    #[test]
    fn point_outside_the_mesh_snaps_only_when_close() {
        let nav = Nav::build(&[room(0.0, 0.0, 4, 4)]);
        assert!(nav.locate([2.0, 0.0, 6.0]).is_some()); // 2 м от края
        assert!(nav.locate([2.0, 0.0, 20.0]).is_none());
        assert!(nav.locate([2.0, 9.0, 2.0]).is_none()); // другой этаж
        assert!(nav.locate([2.0, 0.0, 9.0]).is_none() && nav.locate_player([2.0, 0.0, 9.0]).is_some(), "игрок в 5 м от края выходит на навмеш");
        assert!(nav.locate_player([2.0, 0.0, 20.0]).is_none());
        let up = [2.2, 6.0, 2.2]; // цель на уступе без сетки, 6 м над полом
        let comp = nav.component(nav.locate([2.0, 0.0, 2.0]).unwrap());
        let (_, c) = nav.nearest_in(up, comp, 15.0).expect("ближайшая точка навмеша под целью");
        assert!(c[1].abs() < 1e-4 && (c[0] - 2.2).hypot(c[2] - 2.2) < 1.0, "{c:?}");
        assert!(nav.nearest_in(up, comp, 3.0).is_none() && nav.nearest_in(up, comp + 1, 15.0).is_none());
    }
}

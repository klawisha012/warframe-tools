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
use serde::{Deserialize, Serialize};

#[derive(Clone)]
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
/// Максимальная высота подъёма по свободному спуску (`drop_links`): выше 10,5 м спуск строго односторонний вниз.
const MAX_BALCONY_CLIMB: f32 = 10.5;
/// Максимальная высота подъёма по игровому триггеру (`JumpUp`).
const MAX_TRIGGER_CLIMB: f32 = 10.5;
/// Отступ угловых опорных точек маршрута от стен PhysX (м).
const WALL_CLEARANCE: f32 = 0.85;

fn d3(a: [f32; 3], b: [f32; 3]) -> f32 { (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt() }

#[derive(Clone, Serialize, Deserialize)]
struct Tri { v: [[f32; 3]; 3], nodes: [u32; 3] }

/// Сериализуемый снимок `Nav` для офлайн-дампов и 3D-симулятора.
#[derive(Clone, Serialize, Deserialize)]
pub struct NavSnap {
    mid: Vec<[f32; 3]>,
    ends: Vec<([f32; 3], [f32; 3])>,
    adj: Vec<Vec<(u32, f32)>>,
    tris: Vec<Tri>,
    links: usize,
    entity_links: usize,
    drop_links: usize,
    boundary: Vec<([f32; 3], [f32; 3])>,
    comp: Vec<u32>,
    jump_edges: Vec<(u32, u32)>,
    tele_edges: Vec<(u32, u32)>,
    #[serde(default)]
    portals: Vec<(u32, u32, [f32; 3])>,
}

impl NavSnap {
    /// Компактная бинарная сериализация (`WFN1`).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.mid.len() * 48 + self.tris.len() * 48);
        out.extend_from_slice(b"WFN1");
        let pu32 = |o: &mut Vec<u8>, v: usize| o.extend_from_slice(&(v as u32).to_le_bytes());
        let pv3 = |o: &mut Vec<u8>, p: [f32; 3]| { for c in p { o.extend_from_slice(&c.to_le_bytes()); } };
        pu32(&mut out, self.links);
        pu32(&mut out, self.entity_links);
        pu32(&mut out, self.drop_links);
        pu32(&mut out, self.mid.len());
        for &p in &self.mid { pv3(&mut out, p); }
        pu32(&mut out, self.ends.len());
        for &(a, b) in &self.ends { pv3(&mut out, a); pv3(&mut out, b); }
        pu32(&mut out, self.adj.len());
        for list in &self.adj {
            pu32(&mut out, list.len());
            for &(v, w) in list {
                out.extend_from_slice(&v.to_le_bytes());
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
        pu32(&mut out, self.tris.len());
        for t in &self.tris {
            for &v in &t.v { pv3(&mut out, v); }
            for &n in &t.nodes { out.extend_from_slice(&n.to_le_bytes()); }
        }
        pu32(&mut out, self.boundary.len());
        for &(a, b) in &self.boundary { pv3(&mut out, a); pv3(&mut out, b); }
        pu32(&mut out, self.comp.len());
        for &c in &self.comp { out.extend_from_slice(&c.to_le_bytes()); }
        pu32(&mut out, self.jump_edges.len());
        for &(a, b) in &self.jump_edges {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
        }
        pu32(&mut out, self.tele_edges.len());
        for &(a, b) in &self.tele_edges {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
        }
        pu32(&mut out, self.portals.len());
        for &(a, b, p) in &self.portals {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
            pv3(&mut out, p);
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 16 || &data[0..4] != b"WFN1" { return None; }
        let mut off = 4usize;
        let ru32 = |o: &mut usize| -> Option<u32> {
            let sl = data.get(*o..*o + 4)?; *o += 4; Some(u32::from_le_bytes(sl.try_into().ok()?))
        };
        let rf32 = |o: &mut usize| -> Option<f32> {
            let sl = data.get(*o..*o + 4)?; *o += 4; Some(f32::from_le_bytes(sl.try_into().ok()?))
        };
        let rv3 = |o: &mut usize| -> Option<[f32; 3]> { Some([rf32(o)?, rf32(o)?, rf32(o)?]) };
        let links = ru32(&mut off)? as usize;
        let entity_links = ru32(&mut off)? as usize;
        let drop_links = ru32(&mut off)? as usize;
        let n_mid = ru32(&mut off)? as usize;
        let mut mid = Vec::with_capacity(n_mid);
        for _ in 0..n_mid { mid.push(rv3(&mut off)?); }
        let n_ends = ru32(&mut off)? as usize;
        let mut ends = Vec::with_capacity(n_ends);
        for _ in 0..n_ends { ends.push((rv3(&mut off)?, rv3(&mut off)?)); }
        let n_adj = ru32(&mut off)? as usize;
        let mut adj = Vec::with_capacity(n_adj);
        for _ in 0..n_adj {
            let m = ru32(&mut off)? as usize;
            let mut list = Vec::with_capacity(m);
            for _ in 0..m { list.push((ru32(&mut off)?, rf32(&mut off)?)); }
            adj.push(list);
        }
        let n_tris = ru32(&mut off)? as usize;
        let mut tris = Vec::with_capacity(n_tris);
        for _ in 0..n_tris {
            let v = [rv3(&mut off)?, rv3(&mut off)?, rv3(&mut off)?];
            let nodes = [ru32(&mut off)?, ru32(&mut off)?, ru32(&mut off)?];
            tris.push(Tri { v, nodes });
        }
        let n_bnd = ru32(&mut off)? as usize;
        let mut boundary = Vec::with_capacity(n_bnd);
        for _ in 0..n_bnd { boundary.push((rv3(&mut off)?, rv3(&mut off)?)); }
        let n_comp = ru32(&mut off)? as usize;
        let mut comp = Vec::with_capacity(n_comp);
        for _ in 0..n_comp { comp.push(ru32(&mut off)?); }
        let n_je = ru32(&mut off)? as usize;
        let mut jump_edges = Vec::with_capacity(n_je);
        for _ in 0..n_je { jump_edges.push((ru32(&mut off)?, ru32(&mut off)?)); }
        let n_te = ru32(&mut off)? as usize;
        let mut tele_edges = Vec::with_capacity(n_te);
        for _ in 0..n_te { tele_edges.push((ru32(&mut off)?, ru32(&mut off)?)); }
        let mut portals = Vec::new();
        if off + 4 <= data.len() {
            let n_p = ru32(&mut off)? as usize;
            portals.reserve(n_p);
            for _ in 0..n_p {
                portals.push((ru32(&mut off)?, ru32(&mut off)?, rv3(&mut off)?));
            }
        }
        Some(NavSnap { mid, ends, adj, tris, links, entity_links, drop_links, boundary, comp, jump_edges, tele_edges, portals })
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub struct Nav {
    mid: Vec<[f32; 3]>, ends: Vec<([f32; 3], [f32; 3])>, adj: Vec<Vec<(u32, f32)>>, tris: Vec<Tri>, grid: HashMap<(i32, i32), Vec<u32>>,
    pub links: usize, pub entity_links: usize, pub drop_links: usize, pub pruned_edges: usize,
    pub air_bridges: usize, pub physx_surfaces: usize,
    boundary: Vec<([f32; 3], [f32; 3])>, comp: Vec<u32>,
    jump_edges: HashSet<(u32, u32)>, tele_edges: HashSet<(u32, u32)>,
    portals: HashMap<(u32, u32), [f32; 3]>,
}

pub struct Search { dist: Vec<f32>, parent: Vec<u32>, tri: u32, pt: [f32; 3] }

/// Номер слабосвязной компоненты графа (не зависит от порядка обхода при односторонних спусках).
fn label_components(adj: &[Vec<(u32, f32)>]) -> Vec<u32> {
    let n = adj.len();
    let mut rev: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (u, edges) in adj.iter().enumerate() {
        for &(v, _) in edges { rev[v as usize].push(u as u32); }
    }
    let mut comp = vec![u32::MAX; n];
    let mut next = 0u32;
    for s in 0..n {
        if comp[s] != u32::MAX { continue; }
        comp[s] = next;
        let mut stack = vec![s as u32];
        while let Some(u) = stack.pop() {
            for &(v, _) in &adj[u as usize] {
                if comp[v as usize] == u32::MAX { comp[v as usize] = next; stack.push(v); }
            }
            for &v in &rev[u as usize] {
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

/// Проверяет, проходит ли отрезок `a -> b` через проём с дверью или разрушаемой решёткой (исключение из статической очистки).
fn in_exempt_passage(a: [f32; 3], b: [f32; 3], exempt: &[([f32; 3], [f32; 3])]) -> bool {
    let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
    let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
    exempt.iter().any(|&(elo, ehi)| {
        hi[0] >= elo[0] - 1.5 && lo[0] <= ehi[0] + 1.5
            && hi[1] >= elo[1] - 1.5 && lo[1] <= ehi[1] + 1.5
            && hi[2] >= elo[2] - 1.5 && lo[2] <= ehi[2] + 1.5
    })
}

/// PhysX-валидация стыковочных рёбер (`LINK_GAP`, `LinkBox`): проверяет 3 смещения вдоль проёма
/// на высоте груди (+1.05 м) и головы (+1.55 м) — сплошная тонкая стена/стекло вырезаются,
/// а реальный дверной проём со смещённой к косяку серединой ребра сохраняется.
fn static_link_clear(
    geom: Option<&crate::geometry::Geometry>,
    a: [f32; 3],
    b: [f32; 3],
    edge_dir: [f32; 2],
    exempt: &[([f32; 3], [f32; 3])],
) -> bool {
    let Some(g) = geom else { return true };
    if in_exempt_passage(a, b, exempt) { return true; }
    let dlen = edge_dir[0].hypot(edge_dir[1]);
    let offsets: &[f32] = if dlen > 0.1 { &[0.0, -0.35, 0.35, -0.85, 0.85] } else { &[0.0] };
    offsets.iter().any(|&s| {
        let ox = if dlen > 0.1 { edge_dir[0] / dlen * s } else { 0.0 };
        let oz = if dlen > 0.1 { edge_dir[1] / dlen * s } else { 0.0 };
        !(g.blocked([a[0] + ox, a[1] + 1.05, a[2] + oz], [b[0] + ox, b[1] + 1.05, b[2] + oz])
            && g.blocked([a[0] + ox, a[1] + 1.55, a[2] + oz], [b[0] + ox, b[1] + 1.55, b[2] + oz]))
    })
}

/// Проверяет по 3D-капсуле (`Static World Collision`), что вертикальный переход a↔b не перекрыт стеной,
/// высоким барьером или сплошным перекрытием. Используем компактный радиус `0.26 м`, чтобы стены шахты
/// или лестницы рядом с узлом не обрывали вертикальную связность, но сплошные стены и потолки отсекались.
fn clear_vertical(geom: Option<&crate::geometry::Geometry>, a: [f32; 3], b: [f32; 3]) -> bool {
    let Some(g) = geom else { return true };
    let cap = crate::geometry::Capsule { radius: 0.26, height: 1.05 };
    let (hi, lo) = if a[1] >= b[1] { (a, b) } else { (b, a) };
    let hi_p = [hi[0], hi[1] + 0.30, hi[2]];
    let lo_p = [lo[0], lo[1] + 0.30, lo[2]];
    // 1. Открытый край без перил: горизонтальный выход с края на высоте `hi.y` и падение вниз к `lo`.
    let corner_flat = [lo[0], hi[1] + 0.30, lo[2]];
    if !g.capsule_blocked(hi_p, corner_flat, cap) && !g.capsule_blocked(corner_flat, lo_p, cap) {
        return true;
    }
    // 2. Низкие перила (<= 1.0 м): подъём на +1.15 м, шаг за край и падение вниз (стены/стекло >= 1.5 м отсекаются).
    let hi_lip = [hi[0], hi[1] + 1.15, hi[2]];
    let corner_lip = [lo[0], hi[1] + 1.15, lo[2]];
    !g.capsule_blocked(hi_p, hi_lip, cap)
        && !g.capsule_blocked(hi_lip, corner_lip, cap)
        && !g.capsule_blocked(corner_lip, lo_p, cap)
}

/// Проверяет 3D-коридор подъёма на балкон/уступ `low -> high` с перелётом через перила.
/// Возвращает 3D-точку прицеливания (`Traversal Portal`) над краем балкона, если подъём чист.
fn clear_balcony_climb(geom: Option<&crate::geometry::Geometry>, low: [f32; 3], high: [f32; 3]) -> Option<[f32; 3]> {
    let portal = [high[0], high[1] + 1.20, high[2]];
    let Some(g) = geom else { return Some(portal) };
    let cap = crate::geometry::Capsule::AIRBORNE;
    let lo_start = [low[0], low[1] + 0.15, low[2]];
    let hi_land = [high[0], high[1] + 0.15, high[2]];
    // 1. Вертикальный взлёт над точкой старта до уровня выше перил балкона (отсекает сплошной козырёк/потолок).
    let apex_over_start = [low[0], high[1] + 1.20, low[2]];
    if !g.capsule_blocked(lo_start, apex_over_start, cap)
        && !g.capsule_blocked(apex_over_start, portal, cap)
        && !g.capsule_blocked(portal, hi_land, cap)
    {
        return Some(portal);
    }
    // 2. Диагональная дуга напрямую через `portal` (когда над стартом открыто в сторону балкона).
    if !g.capsule_blocked(lo_start, portal, cap) && !g.capsule_blocked(portal, hi_land, cap) {
        return Some(portal);
    }
    None
}

impl Nav {
    #[cfg(test)]
    pub fn build(meshes: &[RawMesh]) -> Nav { Self::build_linked_geom(meshes, &[], None) }

    #[cfg(test)]
    pub fn build_linked(meshes: &[RawMesh], links: &[LinkBox]) -> Nav { Self::build_linked_geom(meshes, links, None) }

    pub fn build_linked_geom(meshes: &[RawMesh], links: &[LinkBox], geom: Option<&crate::geometry::Geometry>) -> Nav {
        Self::build_with_surfaces(meshes, links, geom, &[], LINK_GAP, 0.7)
    }

    pub fn build_linked_geom_surfaces(
        meshes: &[RawMesh],
        links: &[LinkBox],
        geom: Option<&crate::geometry::Geometry>,
        surfaces: &[(crate::cache::TilePlacement, std::sync::Arc<crate::geometry::TileSurfaceGraph>)],
    ) -> Nav {
        Self::build_with_surfaces(meshes, links, geom, surfaces, LINK_GAP, 0.7)
    }

    pub fn build_with_surfaces(
        meshes: &[RawMesh],
        entity: &[LinkBox],
        geom: Option<&crate::geometry::Geometry>,
        surfaces: &[(crate::cache::TilePlacement, std::sync::Arc<crate::geometry::TileSurfaceGraph>)],
        link_gap: f32,
        min_parallel: f32,
    ) -> Nav {
        let (mut mid, mut ends, mut dir, mut adj) = (Vec::new(), Vec::new(), Vec::<[f32; 2]>::new(), Vec::<Vec<(u32, f32)>>::new());
        let (mut boundary, mut tris, mut segments) = (Vec::new(), Vec::new(), Vec::new());
        // Исключаем из статической очистки проёмы с проходными дверями (`Door`) и разрушаемыми решётками (`Hatch`).
        let exempt_boxes: Vec<([f32; 3], [f32; 3])> = entity.iter()
            .filter(|l| matches!(l.kind, LinkKind::Door | LinkKind::Hatch))
            .map(|l| (l.lo, l.hi))
            .collect();
        let pruned_edges = std::cell::Cell::new(0usize);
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
        // Проёмы: граничные рёбра разных лоскутов, лежащие почти параллельно и напротив друг друга,
        // обязательно валидируются 3D-капсулой против `Static World Collision` (без сшивки сквозь тонкие стены/стекло).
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
                    if !static_link_clear(geom, m, mid[o as usize], a, &exempt_boxes) {
                        pruned_edges.set(pruned_edges.get() + 1);
                        continue;
                    }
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
        let mut portals: HashMap<(u32, u32), [f32; 3]> = HashMap::new();
        let entity_links = std::cell::Cell::new(0usize);
        let mut connect = |adj: &mut Vec<Vec<(u32, f32)>>, a: u32, b: u32, kind: LinkKind| -> bool {
            let (pa, pb) = (mid[a as usize], mid[b as usize]);
            let d = d3(pa, pb);
            let rise = (pb[1] - pa[1]).abs();
            // Для `JumpDown` и `JumpAcross` проверяем отсутствие глухого потолка/стены по 3D-капсуле;
            // движковые триггеры `JumpUp` (шахты/подъёмы) проверяем только на глухую плиту по центру,
            // а горизонтальные `Bridge` — через `static_link_clear` (`Door`/`Hatch` всегда сохраняются).
            if matches!(kind, LinkKind::JumpDown | LinkKind::JumpAcross) && !clear_vertical(geom, pa, pb) {
                pruned_edges.set(pruned_edges.get() + 1);
                return false;
            }
            if kind == LinkKind::JumpUp {
                let (lo_p, hi_p) = if pa[1] <= pb[1] { (pa, pb) } else { (pb, pa) };
                if hi_p[1] - lo_p[1] > 2.0 && clear_balcony_climb(geom, lo_p, hi_p).is_none() {
                    pruned_edges.set(pruned_edges.get() + 1);
                    return false;
                }
            }
            if kind == LinkKind::Bridge && rise <= 1.2 && !static_link_clear(geom, pa, pb, [0.0, 0.0], &exempt_boxes) {
                pruned_edges.set(pruned_edges.get() + 1);
                return false;
            }
            let (up, down, allow_up) = match kind {
                LinkKind::Bridge | LinkKind::Door | LinkKind::Hatch => (d + 1.0, d + 1.0, true),
                LinkKind::JumpAcross => (d * 1.15 + 1.5, d * 1.15 + 1.5, true),
                // Базовая физика без «скидки за падение» (ADR-0006): спуск >= ровного пола,
                // а при нижнем выходном `Tile Portal` штраф динамически снижается до +0.5 в `search_avoiding_portal`.
                LinkKind::JumpDown => (d * 1.3 + rise * 1.4 + 4.5, d * 1.0 + 2.5, rise <= MAX_BALCONY_CLIMB),
                LinkKind::JumpUp => (d * 1.5 + rise * 1.4 + 4.5, d * 1.0 + 2.5, rise <= MAX_TRIGGER_CLIMB),
                LinkKind::Teleport => (2.0, 2.0, true),
            };
            let (high, low) = if pa[1] >= pb[1] { (a, b) } else { (b, a) };
            adj[high as usize].push((low, down));
            let up_ok = allow_up && (kind != LinkKind::JumpDown || clear_balcony_climb(geom, mid[low as usize], mid[high as usize]).is_some());
            if up_ok {
                adj[low as usize].push((high, up));
                if kind.is_jump() {
                    if let Some(p) = clear_balcony_climb(geom, mid[low as usize], mid[high as usize]) {
                        portals.insert((low, high), p);
                    }
                }
            }
            if kind.is_jump() {
                jump_edges.insert((high, low));
                if up_ok { jump_edges.insert((low, high)); }
            }
            if kind == LinkKind::Teleport { tele_edges.insert((a, b)); tele_edges.insert((b, a)); }
            entity_links.set(entity_links.get() + 1);
            true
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
        // Свободные спрыги вниз и подъёмы на балконы (`Parkour Link`, ADR-0003):
        // строятся с любых краёв верхних площадок вниз на валидный `Navigation Mesh` (включая пары внутри
        // ОДНОЙ связной компоненты `ca == cb`, чтобы бот спрыгивал с этажей вместо обхода по лестнице).
        let entity_only = entity_links.get();
        let comp = label_components(&adj);
        let mut comp_size: HashMap<u32, usize> = HashMap::new();
        for &c in &comp { *comp_size.entry(c).or_default() += 1; }
        let mut drops: HashMap<(u32, u32, i32, i32), Vec<(f32, u32, u32)>> = HashMap::new();
        for &a in &boundary {
            let ca = comp[a as usize];
            let pa = mid[a as usize];
            let (cx, cz) = cell(pa[0], pa[2], 3.0);
            let bucket = ((pa[0] / 5.0).floor() as i32, (pa[2] / 5.0).floor() as i32);
            for dx in -1..=1 { for dz in -1..=1 {
                for &b in ngrid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                    let cb = comp[b as usize];
                    if comp_size[&cb] < MIN_COMP { continue; }
                    let pb = mid[b as usize];
                    let (fall, h) = (pa[1] - pb[1], (pa[0] - pb[0]).hypot(pa[2] - pb[2]));
                    if (1.5..=40.0).contains(&fall) && h <= 2.6 {
                        drops.entry((ca, cb, bucket.0, bucket.1)).or_default().push((h, a, b));
                    }
                }
            }}
        }
        let mut small_drops: Vec<(u32, u32, f32)> = Vec::new();
        for ((ca, _, _, _), mut v) in drops {
            v.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
            let small_src = comp_size[&ca] < MIN_COMP;
            let mut added = 0;
            for &(_, a, b) in &v {
                if small_src {
                    let (pa, pb) = (mid[a as usize], mid[b as usize]);
                    if !clear_vertical(geom, pa, pb) { continue; }
                    small_drops.push((a, b, d3(pa, pb) * 1.0 + 2.5));
                    added += 1;
                    if added >= 1 { break; }
                } else if connect(&mut adj, a, b, LinkKind::JumpDown) {
                    added += 1;
                    if added >= 1 { break; }
                }
            }
        }
        drop(connect);
        for (a, b, w) in small_drops {
            adj[a as usize].push((b, w));
            jump_edges.insert((a, b));
            entity_links.set(entity_links.get() + 1);
        }
        let drop_links = entity_links.get() - entity_only;
        // Индексируем треугольники `Navigation Mesh`, а проверку покрытия пола делаем по `ngrid`
        // (покрывает 100% и треугольников, и 4-угольников навмеша Warframe!), чтобы не дублировать
        // узлы `PhysX Surface Graph` и не создавать ложные 3D-перелёты по ровным коридорам.
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            let xs = t.v.map(|v| v[0]); let zs = t.v.map(|v| v[2]);
            let (lo, hi) = (cell(xs.iter().cloned().fold(f32::MAX, f32::min), zs.iter().cloned().fold(f32::MAX, f32::min), CELL),
                            cell(xs.iter().cloned().fold(f32::MIN, f32::max), zs.iter().cloned().fold(f32::MIN, f32::max), CELL));
            for gx in lo.0..=hi.0 { for gz in lo.1..=hi.1 { grid.entry((gx, gz)).or_default().push(i as u32); } }
        }
        let has_nav_floor = |mid: &[[f32; 3]], p: [f32; 3], max_h: f32, tol_y: f32| -> bool {
            let (cx, cz) = cell(p[0], p[2], 3.0);
            for dx in -1..=1 { for dz in -1..=1 {
                for &ni in ngrid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                    let m = mid[ni as usize];
                    if (m[0] - p[0]).hypot(m[2] - p[2]) <= max_h && (m[1] - p[1]).abs() <= tol_y {
                        return true;
                    }
                }
            }}
            false
        };
        let mut air_bridges = 0usize;
        let mut physx_surfaces = 0usize;
        // Оконные проёмы и горизонтальные 3D-перелёты (`Parkour Link`, ADR-0006):
        // строятся строго по `Static World Collision` (никогда по `Sight Geometry`).
        if let Some(g) = geom {
            let cap = crate::geometry::Capsule::AIRBORNE;
            let mut wbgrid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
            for &n in &boundary {
                if comp_size[&comp[n as usize]] < MIN_COMP { continue; }
                let m = mid[n as usize];
                wbgrid.entry(cell(m[0], m[2], 5.0)).or_default().push(n);
            }
            let mut win_cands: HashMap<(u32, u32, i32, i32), Vec<(f32, u32, u32)>> = HashMap::new();
            let mut bridge_cands: HashMap<(u32, u32, i32, i32), Vec<(f32, u32, u32)>> = HashMap::new();
            for &a in &boundary {
                let ca = comp[a as usize];
                if comp_size[&ca] < MIN_COMP { continue; }
                let pa = mid[a as usize];
                let (cx, cz) = cell(pa[0], pa[2], 5.0);
                for dx in -3..=3 { for dz in -3..=3 {
                    for &b in wbgrid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                        if b <= a { continue; }
                        let cb = comp[b as usize];
                        let pb = mid[b as usize];
                        let h = (pa[0] - pb[0]).hypot(pa[2] - pb[2]);
                        let dy = (pa[1] - pb[1]).abs();
                        if adj[a as usize].iter().any(|&(v, _)| v == b) { continue; }
                        let mx = ((pa[0] + pb[0]) * 0.5 / 4.0).floor() as i32;
                        let mz = ((pa[2] + pb[2]) * 0.5 / 4.0).floor() as i32;
                        let key = (ca.min(cb), ca.max(cb), mx, mz);
                        let base_y = pa[1].max(pb[1]);
                        if (1.5..=5.5).contains(&h) && dy <= 4.5
                            && g.blocked([pa[0], base_y + 0.5, pa[2]], [pb[0], base_y + 0.5, pb[2]])
                        {
                            win_cands.entry(key).or_default().push((h, a, b));
                        } else if (1.4..=16.0).contains(&h) && dy <= 2.5 {
                            // Горизонтальный 3D-перелёт нужен ТОЛЬКО над реальным разрывом `Navigation Mesh`
                            // (в середине отрезка нет пола навмеша в радиусе 2.0 м), иначе это обычный ровный коридор!
                            let mid_p = [0.5 * (pa[0] + pb[0]), 0.5 * (pa[1] + pb[1]), 0.5 * (pa[2] + pb[2])];
                            if !has_nav_floor(&mid, mid_p, 2.0, 1.5) {
                                bridge_cands.entry(key).or_default().push((h, a, b));
                            }
                        }
                    }
                }}
            }
            for (_, mut list) in win_cands {
                list.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
                for (_, a, b) in list {
                    let (pa, pb) = (mid[a as usize], mid[b as usize]);
                    let base_y = pa[1].max(pb[1]);
                    let mut open_ys = Vec::new();
                    for dy in [1.00f32, 1.20, 1.40, 1.60, 1.80, 2.00, 2.20] {
                        let y = base_y + dy;
                        let wa = [pa[0], y, pa[2]];
                        let wb = [pb[0], y, pb[2]];
                        if !g.capsule_blocked(wa, wb, cap)
                            && !g.capsule_blocked([pa[0], pa[1] + 0.15, pa[2]], wa, cap)
                            && !g.capsule_blocked([pb[0], pb[1] + 0.15, pb[2]], wb, cap)
                        {
                            open_ys.push(y);
                        }
                    }
                    if open_ys.len() >= 2 {
                        let y_center = 0.5 * (open_ys[0] + *open_ys.last().unwrap()) + cap.height * 0.5;
                        let portal = [0.5 * (pa[0] + pb[0]), y_center, 0.5 * (pa[2] + pb[2])];
                        let w = d3(pa, pb) * 1.6 + 6.5;
                        adj[a as usize].push((b, w));
                        adj[b as usize].push((a, w));
                        jump_edges.insert((a, b));
                        jump_edges.insert((b, a));
                        portals.insert((a, b), portal);
                        portals.insert((b, a), portal);
                        break; // Нашли реальное открытое окно в этом 4-м секторе.
                    }
                }
            }
            // Горизонтальные 3D-перелёты (ADR-0006): соединяют разорванные участки одного этажа (канавы, вода,
            // провалы навмеша, низкие перила) напрямую по чистой капсуле `Capsule::AIRBORNE` с весом `1.05*d + 1.2`.
            for (_, mut list) in bridge_cands {
                list.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
                for (_, a, b) in list.into_iter().take(4) {
                    let (pa, pb) = (mid[a as usize], mid[b as usize]);
                    let top_y = pa[1].max(pb[1]);
                    let flat_a = [pa[0], top_y + 0.35, pa[2]];
                    let flat_b = [pb[0], top_y + 0.35, pb[2]];
                    let portal = if !g.capsule_blocked(flat_a, flat_b, cap) {
                        Some([0.5 * (pa[0] + pb[0]), top_y + 0.85, 0.5 * (pa[2] + pb[2])])
                    } else {
                        let lip_a = [pa[0], top_y + 1.15, pa[2]];
                        let lip_b = [pb[0], top_y + 1.15, pb[2]];
                        if !g.capsule_blocked([pa[0], pa[1] + 0.30, pa[2]], lip_a, cap)
                            && !g.capsule_blocked(lip_a, lip_b, cap)
                            && !g.capsule_blocked(lip_b, [pb[0], pb[1] + 0.30, pb[2]], cap)
                        {
                            Some([0.5 * (pa[0] + pb[0]), top_y + 1.35, 0.5 * (pa[2] + pb[2])])
                        } else {
                            None
                        }
                    };
                    if let Some(p) = portal {
                        let w = d3(pa, pb) * 1.05 + 1.2;
                        adj[a as usize].push((b, w));
                        adj[b as usize].push((a, w));
                        jump_edges.insert((a, b));
                        jump_edges.insert((b, a));
                        portals.insert((a, b), p);
                        portals.insert((b, a), p);
                        air_bridges += 1;
                        break;
                    }
                }
            }
        }
        // Подключаем закэшированные потайловые `PhysX Surface Graph` ТОЛЬКО на участках вне `Navigation Mesh`
        // (балки, мостики, канавы, платформы без ИИ-навмеша), чтобы граф оставался компактным и быстрым (< 1 мс Дейкстра).
        for (tp, sg) in surfaces {
            if sg.nodes.is_empty() { continue; }
            let mut local_to_nav: Vec<Option<u32>> = vec![None; sg.nodes.len()];
            let mut world_pts: Vec<[f32; 3]> = Vec::with_capacity(sg.nodes.len());
            for (idx, &lp) in sg.nodes.iter().enumerate() {
                let wp = tp.local_to_world(lp);
                world_pts.push(wp);
                if has_nav_floor(&mid, wp, 1.8, 1.2) { continue; }
                let id = mid.len() as u32;
                mid.push(wp);
                ends.push((wp, wp));
                adj.push(Vec::new());
                local_to_nav[idx] = Some(id);
                physx_surfaces += 1;
            }
            for &(a, b) in &sg.walk_edges {
                let (Some(ua), Some(ub)) = (local_to_nav[a as usize], local_to_nav[b as usize]) else { continue };
                let w = d3(world_pts[a as usize], world_pts[b as usize]);
                adj[ua as usize].push((ub, w));
                adj[ub as usize].push((ua, w));
            }
            for &(a, b, lportal) in &sg.air_bridges {
                let (Some(ua), Some(ub)) = (local_to_nav[a as usize], local_to_nav[b as usize]) else { continue };
                let w = d3(world_pts[a as usize], world_pts[b as usize]) * 1.05 + 1.2;
                let wp = tp.local_to_world(lportal);
                adj[ua as usize].push((ub, w));
                adj[ub as usize].push((ua, w));
                jump_edges.insert((ua, ub));
                jump_edges.insert((ub, ua));
                portals.insert((ua, ub), wp);
                portals.insert((ub, ua), wp);
                air_bridges += 1;
            }
            // Сшиваем новые узлы `PhysX Surface Graph` с ближайшими узлами `Navigation Mesh` (<= 2.4 м, чистая капсула).
            for (idx, &wp) in world_pts.iter().enumerate() {
                let Some(u) = local_to_nav[idx] else { continue };
                let (cx, cz) = cell(wp[0], wp[2], 3.0);
                let mut best: Option<(f32, u32)> = None;
                for dx in -1..=1 { for dz in -1..=1 {
                    for &n in ngrid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                        let m = mid[n as usize];
                        let h = (m[0] - wp[0]).hypot(m[2] - wp[2]);
                        let dy = (m[1] - wp[1]).abs();
                        if h <= 2.4 && dy <= 0.8 && best.is_none_or(|(bd, _)| h < bd) {
                            best = Some((h, n));
                        }
                    }
                }}
                if let Some((_, n)) = best {
                    let m = mid[n as usize];
                    if geom.is_none_or(|g| g.corridor_sweep(wp, m, 0.34).is_none()) {
                        let w = d3(wp, m);
                        adj[u as usize].push((n, w));
                        adj[n as usize].push((u, w));
                    }
                }
            }
        }
        let comp = label_components(&adj);
        Nav { mid, ends, adj, tris, grid, links, entity_links: entity_only, drop_links, pruned_edges: pruned_edges.get(), air_bridges, physx_surfaces, boundary: segments, comp, jump_edges, tele_edges, portals }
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

    /// Экспорт навмеша в сериализуемый снимок (`wf-dev dump`).
    pub fn export_snap(&self) -> NavSnap {
        NavSnap {
            mid: self.mid.clone(),
            ends: self.ends.clone(),
            adj: self.adj.clone(),
            tris: self.tris.clone(),
            links: self.links,
            entity_links: self.entity_links,
            drop_links: self.drop_links,
            boundary: self.boundary.clone(),
            comp: self.comp.clone(),
            jump_edges: self.jump_edges.iter().copied().collect(),
            tele_edges: self.tele_edges.iter().copied().collect(),
            portals: self.portals.iter().map(|(&(a, b), &p)| (a, b, p)).collect(),
        }
    }

    /// Экспорт подмножества навмеша внутри мирового AABB `[lo, hi]` с перенумерацией узлов (для однотайловых дампов).
    pub fn export_snap_box(&self, lo: [f32; 3], hi: [f32; 3]) -> NavSnap {
        let in_box = |p: [f32; 3]| {
            p[0] >= lo[0] && p[0] <= hi[0]
                && p[1] >= lo[1] && p[1] <= hi[1]
                && p[2] >= lo[2] && p[2] <= hi[2]
        };
        let mut remap: HashMap<u32, u32> = HashMap::new();
        let mut keep_tris = Vec::new();
        for t in &self.tris {
            if t.v.iter().any(|&v| in_box(v)) {
                keep_tris.push(t);
                for &n in &t.nodes {
                    let next_id = remap.len() as u32;
                    remap.entry(n).or_insert(next_id);
                }
            }
        }
        let n_new = remap.len();
        let mut mid = vec![[0.0; 3]; n_new];
        let mut ends = vec![([0.0; 3], [0.0; 3]); n_new];
        let mut comp = vec![0u32; n_new];
        let mut adj = vec![Vec::new(); n_new];
        for (&old, &new) in &remap {
            mid[new as usize] = self.mid[old as usize];
            ends[new as usize] = self.ends[old as usize];
            comp[new as usize] = self.comp[old as usize];
            for &(v, w) in &self.adj[old as usize] {
                if let Some(&nv) = remap.get(&v) {
                    adj[new as usize].push((nv, w));
                }
            }
        }
        let tris: Vec<Tri> = keep_tris.into_iter().map(|t| Tri {
            v: t.v,
            nodes: [remap[&t.nodes[0]], remap[&t.nodes[1]], remap[&t.nodes[2]]],
        }).collect();
        let boundary: Vec<([f32; 3], [f32; 3])> = self.boundary.iter().copied()
            .filter(|&(a, b)| in_box(a) || in_box(b))
            .collect();
        let jump_edges: Vec<(u32, u32)> = self.jump_edges.iter()
            .filter_map(|&(a, b)| Some((*remap.get(&a)?, *remap.get(&b)?)))
            .collect();
        let tele_edges: Vec<(u32, u32)> = self.tele_edges.iter()
            .filter_map(|&(a, b)| Some((*remap.get(&a)?, *remap.get(&b)?)))
            .collect();
        let portals: Vec<(u32, u32, [f32; 3])> = self.portals.iter()
            .filter_map(|(&(a, b), &p)| Some((*remap.get(&a)?, *remap.get(&b)?, p)))
            .collect();
        NavSnap {
            mid, ends, adj, tris,
            links: self.links,
            entity_links: self.entity_links,
            drop_links: self.drop_links,
            boundary, comp, jump_edges, tele_edges, portals,
        }
    }

    /// Возвращает 3D-точку `Traversal Portal` для прыжкового сегмента `a -> b`, если такая записана в графе.
    #[allow(dead_code)]
    pub fn portal_for_segment(&self, a: [f32; 3], b: [f32; 3]) -> Option<[f32; 3]> {
        let mut best: Option<(f32, [f32; 3])> = None;
        for (&(u, v), &portal) in &self.portals {
            let score = d3(self.mid[u as usize], a) + d3(self.mid[v as usize], b);
            if score < 3.5 && best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, portal));
            }
        }
        best.map(|(_, p)| p)
    }

    /// Мгновенный 3D-поиск выхода из ямы (`Pit Escape`): срабатывает ТОЛЬКО если рядом с игроком на его
    /// уровне нет валидного `Navigation Mesh` (в радиусе 2.0 м и по высоте ±1.25 м), но выше (`1.25..=10.5 м`)
    /// есть достижимый край валидной площадки с чистой 3D-дугой капсулы. Не срабатывает на швах сетки и лестницах.
    #[allow(dead_code)]
    pub fn find_pit_escape(&self, player: [f32; 3], geom: Option<&crate::geometry::Geometry>) -> Option<([f32; 3], [f32; 3])> {
        if self.locate_within(player, 1.25, 2.0).is_some() {
            return None;
        }
        let mut comp_size: HashMap<u32, usize> = HashMap::new();
        for &c in &self.comp { *comp_size.entry(c).or_default() += 1; }
        let min_comp = (self.mid.len() / 4).clamp(1, MIN_COMP);
        let mut cands: Vec<(f32, [f32; 3])> = Vec::new();
        for (i, &m) in self.mid.iter().enumerate() {
            if comp_size[&self.comp[i]] < min_comp { continue; }
            let rise = m[1] - player[1];
            let h = (m[0] - player[0]).hypot(m[2] - player[2]);
            if (1.25..=MAX_BALCONY_CLIMB).contains(&rise) && h <= 8.5 {
                cands.push((d3(player, m), m));
            }
        }
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, edge) in cands.into_iter().take(24) {
            if let Some(portal) = clear_balcony_climb(geom, player, edge) {
                return Some((edge, portal));
            }
        }
        None
    }

    /// Восстановление `Nav` из снимка с перестроением пространственной сетки треугольников.
    #[allow(dead_code)]
    pub fn from_snap(s: NavSnap) -> Self {
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, t) in s.tris.iter().enumerate() {
            let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for v in &t.v {
                x0 = x0.min(v[0]); z0 = z0.min(v[2]);
                x1 = x1.max(v[0]); z1 = z1.max(v[2]);
            }
            let (c0, c1) = (cell(x0, z0, CELL), cell(x1, z1, CELL));
            for gx in c0.0..=c1.0 {
                for gz in c0.1..=c1.1 {
                    grid.entry((gx, gz)).or_default().push(i as u32);
                }
            }
        }
        Self {
            mid: s.mid,
            ends: s.ends,
            adj: s.adj,
            tris: s.tris,
            grid,
            links: s.links,
            entity_links: s.entity_links,
            drop_links: s.drop_links,
            pruned_edges: 0,
            air_bridges: 0,
            physx_surfaces: 0,
            boundary: s.boundary,
            comp: s.comp,
            jump_edges: s.jump_edges.into_iter().collect(),
            tele_edges: s.tele_edges.into_iter().collect(),
            portals: s.portals.into_iter().map(|(a, b, p)| ((a, b), p)).collect(),
        }
    }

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
    #[cfg(test)]
    pub fn nearest_in(&self, p: [f32; 3], comp: u32, radius: f32) -> Option<(u32, [f32; 3])> {
        self.nearest_in_clear(p, comp, None, radius, None, false)
    }

    /// Привязка цели вне навмеша с учётом этажа, реальной достижимости (`search`) и PhysX:
    /// 1. Тот же этаж (`|dy| <= 4,5 м`) с чистым лучом до маркера (`p.y + 0,35` — маркеры уже висят над полом).
    /// 2. Тот же этаж (`|dy| <= 4,5 м`), даже если луч задел перила/консоль/посадочную капсулу вокруг маркера.
    /// 3. Другой этаж с открытой прямой видимостью (цель на уступе/в воздухе).
    /// 4. При `allow_any_fallback` (эвакуация): ближайший достижимый треугольник в радиусе `radius`, чтобы выход не терялся.
    pub fn nearest_in_clear(
        &self,
        p: [f32; 3],
        comp: u32,
        search: Option<&Search>,
        radius: f32,
        geom: Option<&crate::geometry::Geometry>,
        allow_any_fallback: bool,
    ) -> Option<(u32, [f32; 3])> {
        if radius <= 0.0 { return None; }
        let (cx, cz) = cell(p[0], p[2], CELL);
        let r = (radius / CELL).ceil() as i32;
        let mut same_clear: Option<(f32, u32, [f32; 3])> = None;
        let mut same_any: Option<(f32, u32, [f32; 3])> = None;
        let mut other_clear: Option<(f32, u32, [f32; 3])> = None;
        let mut other_any: Option<(f32, u32, [f32; 3])> = None;
        let ray_ok = |c: [f32; 3]| -> bool {
            let Some(g) = geom else { return true };
            !g.blocked([c[0], c[1] + 0.9, c[2]], [p[0], p[1] + 0.35, p[2]])
        };
        let reachable = |i: u32| -> bool {
            match search {
                Some(s) => i == s.tri || self.tris[i as usize].nodes.iter().any(|&n| s.dist[n as usize].is_finite()),
                None => self.component(i) == comp,
            }
        };
        for dx in -r..=r { for dz in -r..=r {
            for &i in self.grid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                if !reachable(i) { continue; }
                let t = &self.tris[i as usize];
                let c = [0, 1, 2].map(|k| (t.v[0][k] + t.v[1][k] + t.v[2][k]) / 3.0);
                let d = d3(c, p);
                if d >= radius { continue; }
                let same = (c[1] - p[1]).abs() <= 4.5;
                if same {
                    if same_any.is_none_or(|b| d < b.0) { same_any = Some((d, i, c)); }
                    if same_clear.is_none_or(|b| d < b.0) && ray_ok(c) { same_clear = Some((d, i, c)); }
                } else {
                    if allow_any_fallback && other_any.is_none_or(|b| d < b.0) { other_any = Some((d, i, c)); }
                    if other_clear.is_none_or(|b| d < b.0) && ray_ok(c) { other_clear = Some((d, i, c)); }
                }
            }
        }}
        same_clear.or(same_any).or(other_clear).or(other_any).map(|b| (b.1, b.2))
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

/// Проверяет по `Static World Collision`, что проход между `a` и `b` чист для приподнятой ходовой капсулы
/// (`corridor_sweep`: `y = +0.35..+1.68 м`, без ложных касаний пола/ступеней).
fn clear_corridor_geom(geom: Option<&crate::geometry::Geometry>, a: [f32; 3], b: [f32; 3], half_w: f32) -> bool {
    let Some(g) = geom else { return true };
    let len = (b[0] - a[0]).hypot(b[2] - a[2]);
    if len < 0.2 { return true; }
    g.corridor_sweep(a, b, half_w.clamp(0.36, 0.50)).is_none()
}

    /// Выпрямляет участки ходьбы (без проверки PhysX; для тестов).
    #[cfg(test)]
    pub fn smooth(&self, p: &mut Path) { self.smooth_geom(p, None); }

    /// Выпрямляет участки ходьбы: из каждой опорной точки ищет **самую дальнюю** следующую точку того же
    /// не-прыжкового прогона, до которой проходим пол (`walkable`) И свободен коридор шириной `±0,55 м` по PhysX,
    /// чтобы спрямление не срезало углы, колонны и дверные косяки.
    pub fn smooth_geom(&self, p: &mut Path, geom: Option<&crate::geometry::Geometry>) {
        let (mut pts, mut jumps, mut free) = (vec![p.pts[0]], Vec::new(), Vec::new());
        let mut i = 0;
        while i + 1 < p.pts.len() {
            let mut j = i + 1;
            if !p.jumps[i] {
                let mut end = i + 1;
                while end < p.jumps.len() && !p.jumps[end] { end += 1; }
                // Идём с конца прогона назад, чтобы найти самую дальнюю напрямую проходимую точку.
                // Не схлопываем ломаную лестницу с площадками в одну прямую хорду, если промежуточные высоты
                // отклоняются от хорды более чем на 0.55 м (иначе прямая хорда режет ступени/перекрытие).
                for cand in (i + 2..=end).rev() {
                    let a = p.pts[i];
                    let b = p.pts[cand];
                    let ab_xz = (b[0] - a[0]).hypot(b[2] - a[2]).max(1e-4);
                    let flat_chord = (i + 1..cand).all(|m| {
                        let t = ((p.pts[m][0] - a[0]).hypot(p.pts[m][2] - a[2]) / ab_xz).clamp(0.0, 1.0);
                        let expected_y = a[1] + (b[1] - a[1]) * t;
                        (p.pts[m][1] - expected_y).abs() <= 0.55
                    });
                    if flat_chord && self.walkable(a, b) && Self::clear_corridor_geom(geom, a, b, 0.50) {
                        j = cand;
                        break;
                    }
                }
            }
            pts.push(p.pts[j]); jumps.push(p.jumps[i]); free.push(p.free[i]);
            i = j;
        }
        *p = Path { pts, jumps, free };
    }

    /// Адаптивное прореживание и центрирование опорных точек маршрута.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn simplify(&self, p: &mut Path, geom: Option<&crate::geometry::Geometry>, min_spacing: f32) {
        self.simplify_with_clearance(p, geom, None, min_spacing);
    }

    /// Адаптивное прореживание + центрирование по `Clearance Field` (или прямому градиенту `Static World Collision`).
    pub fn simplify_with_clearance(
        &self,
        p: &mut Path,
        geom: Option<&crate::geometry::Geometry>,
        clearance: Option<&crate::geometry::WorldClearance>,
        min_spacing: f32,
    ) {
        if p.pts.len() <= 2 { return; }
        let dxz = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[2] - b[2]);
        let (mut pts, mut jumps, mut free) = (vec![p.pts[0]], Vec::new(), Vec::new());
        let mut i = 0;
        while i + 1 < p.pts.len() {
            if p.jumps[i] {
                pts.push(p.pts[i + 1]); jumps.push(true); free.push(p.free[i]);
                i += 1;
                continue;
            }
            let a = *pts.last().unwrap();
            let mut j = i + 1;
            while j + 1 < p.pts.len() && !p.jumps[j] {
                let b = p.pts[j];
                let c = p.pts[j + 1];
                let d_ab = dxz(a, b);
                let d_bc = dxz(b, c);
                let micro = d_ab < 0.6;
                let (v1x, v1z) = (b[0] - a[0], b[2] - a[2]);
                let (v2x, v2z) = (c[0] - b[0], c[2] - b[2]);
                let cos = if d_ab < 1e-3 || d_bc < 1e-3 {
                    1.0
                } else {
                    (v1x * v2x + v1z * v2z) / (d_ab * d_bc)
                };
                // H4.7: почти коллинеарные сегменты (< 12°, cos >= 0.978) сливаем даже сверх min_spacing ради длинного straight_run.
                let collinear = cos >= 0.978;
                let gentle = cos >= 0.94;
                if !micro && !collinear && d_ab >= min_spacing { break; }
                let t = if d_ab + d_bc > 1e-3 { d_ab / (d_ab + d_bc) } else { 0.5 };
                let flat_y = (b[1] - (a[1] + (c[1] - a[1]) * t)).abs() < 0.75;
                if (micro || ((gentle || collinear) && flat_y)) && self.walkable(a, c) && Self::clear_corridor_geom(geom, a, c, 0.50) {
                    j += 1;
                } else {
                    break;
                }
            }
            pts.push(p.pts[j]); jumps.push(false); free.push(false);
            i = j;
        }
        *p = Path { pts, jumps, free };
        if let Some(g) = geom {
            self.center_waypoints(p, g, clearance);
        }
    }

    /// Сдвигает промежуточные ходовые точки маршрута от стен/углов к центру коридора и проёмов по градиенту `Clearance Field`.
    pub fn center_waypoints(
        &self,
        p: &mut Path,
        geom: &crate::geometry::Geometry,
        clearance: Option<&crate::geometry::WorldClearance>,
    ) {
        if p.pts.len() <= 2 { return; }
        let target_clear = WALL_CLEARANCE.max(0.95);
        for k in 1..p.pts.len().saturating_sub(1) {
            if p.jumps[k - 1] || p.jumps[k] { continue; }
            let mut cur = p.pts[k];
            for _ in 0..4 {
                let sample = [cur[0], cur[1] + 1.0, cur[2]];
                let c = clearance
                    .and_then(|wc| wc.clearance(sample))
                    .unwrap_or_else(|| geom.point_distance(sample, 3.0));
                if c >= target_clear { break; }
                let grad = clearance
                    .and_then(|wc| wc.gradient_xz(sample))
                    .unwrap_or_else(|| geom.clearance_gradient_xz(sample, 3.0));
                let glen = grad[0].hypot(grad[1]);
                if glen < 0.05 { break; }
                let step = (target_clear - c).clamp(0.12, 0.45);
                let cand = [cur[0] + grad[0] / glen * step, cur[1], cur[2] + grad[1] / glen * step];
                if let Some(gy) = self.ground(cand[0], cand[2], cur[1]).filter(|&g| (g - cur[1]).abs() < 0.8) {
                    let cand_on_floor = [cand[0], gy, cand[2]];
                    let new_c = clearance
                        .and_then(|wc| wc.clearance([cand_on_floor[0], cand_on_floor[1] + 1.0, cand_on_floor[2]]))
                        .unwrap_or_else(|| geom.point_distance([cand_on_floor[0], cand_on_floor[1] + 1.0, cand_on_floor[2]], 3.0));
                    if new_c > c + 0.02
                        && Self::clear_corridor_geom(Some(geom), p.pts[k - 1], cand_on_floor, 0.38)
                        && Self::clear_corridor_geom(Some(geom), cand_on_floor, p.pts[k + 1], 0.38)
                    {
                        cur = cand_on_floor;
                        continue;
                    }
                }
                break;
            }
            p.pts[k] = cur;
        }
    }

    /// Проверяет все ходовые сегменты маршрута приподнятой капсулой (`corridor_sweep`, r=0.36, y=+0.35..+1.68 м)
    /// против `Static World Collision`. Возвращает список пробоев `(seg_idx, hit_t, hit_pos)` —
    /// для `Corridor Integrity Guard` и `wf-dev route --audit`.
    pub fn audit_corridor_clips(
        geom: &crate::geometry::Geometry,
        pts: &[[f32; 3]],
        jumps: &[bool],
    ) -> Vec<(usize, f32, [f32; 3])> {
        let mut clips = Vec::new();
        for i in 0..jumps.len().min(pts.len().saturating_sub(1)) {
            if jumps[i] { continue; }
            let (a, b) = (pts[i], pts[i + 1]);
            if (b[0] - a[0]).hypot(b[2] - a[2]) < 0.15 { continue; }
            if let Some(t) = geom.corridor_sweep(a, b, 0.36) {
                let hit = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
                clips.push((i, t, hit));
            }
        }
        clips
    }

    /// `Corridor Integrity Guard` (ADR-0005): перед публикацией маршрута гарантирует, что ни один
    /// сглаженный ходовой сегмент не режет стену/колонну; при пробое откатывает этот участок на исходный хребет навмеша.
    pub fn guard_corridor_integrity(
        &self,
        raw: &Path,
        smoothed: &mut Path,
        geom: Option<&crate::geometry::Geometry>,
    ) -> usize {
        let Some(g) = geom else { return 0; };
        let clips = Self::audit_corridor_clips(g, &smoothed.pts, &smoothed.jumps);
        if clips.is_empty() {
            return 0;
        }
        let clip_set: HashSet<usize> = clips.iter().map(|c| c.0).collect();
        let nearest_raw = |p: [f32; 3], from: usize| -> usize {
            (from..raw.pts.len())
                .min_by(|&i, &j| d3(raw.pts[i], p).total_cmp(&d3(raw.pts[j], p)))
                .unwrap_or(from)
        };
        let mut pts = vec![smoothed.pts[0]];
        let mut jumps = Vec::new();
        let mut free = Vec::new();
        let mut raw_cursor = 0usize;
        for i in 0..smoothed.jumps.len().min(smoothed.pts.len().saturating_sub(1)) {
            let a = smoothed.pts[i];
            let b = smoothed.pts[i + 1];
            if smoothed.jumps[i] || !clip_set.contains(&i) {
                pts.push(b);
                jumps.push(smoothed.jumps[i]);
                free.push(smoothed.free.get(i).copied().unwrap_or(false));
                raw_cursor = nearest_raw(b, raw_cursor);
            } else {
                let ra = nearest_raw(a, raw_cursor);
                let rb = nearest_raw(b, ra);
                if rb > ra + 1 {
                    for k in ra..rb {
                        let next_pt = raw.pts[k + 1];
                        if d3(*pts.last().unwrap(), next_pt) > 0.05 {
                            pts.push(next_pt);
                            jumps.push(raw.jumps.get(k).copied().unwrap_or(false));
                            free.push(raw.free.get(k).copied().unwrap_or(false));
                        }
                    }
                    if d3(*pts.last().unwrap(), b) > 0.15 {
                        pts.push(b);
                        jumps.push(false);
                        free.push(false);
                    }
                } else {
                    // Элементарный отрезок цепляет угол/стену — сдвигаем конечную точку от стены по градиенту PhysX.
                    let grad = g.clearance_gradient_xz([b[0], b[1] + 1.0, b[2]], 2.5);
                    let glen = grad[0].hypot(grad[1]);
                    let nudged = if glen > 0.05 {
                        let cand = [b[0] + grad[0] / glen * 0.40, b[1], b[2] + grad[1] / glen * 0.40];
                        if g.corridor_sweep(*pts.last().unwrap(), cand, 0.36).is_none() { cand } else { b }
                    } else {
                        b
                    };
                    pts.push(nudged);
                    jumps.push(false);
                    free.push(false);
                }
                raw_cursor = rb;
            }
        }
        *smoothed = Path { pts, jumps, free };
        self.center_waypoints(smoothed, g, None);
        Self::audit_corridor_clips(g, &smoothed.pts, &smoothed.jumps).len()
    }

    /// Проверяет, есть ли рядом с точкой `p` легитимный телепорт (`LinkKind::Teleport`),
    /// чтобы авто-детектор `Respawn Pit` не путал телепорты миссии с падением в яму респауна.
    pub fn has_teleport_near(&self, p: [f32; 3], radius: f32) -> bool {
        let r2 = radius * radius;
        self.tele_edges.iter().any(|&(u, _)| {
            let m = self.mid[u as usize];
            (m[0] - p[0]).powi(2) + (m[1] - p[1]).powi(2) + (m[2] - p[2]).powi(2) <= r2
        })
    }

    /// Треугольник под точкой (по высоте ближайший); если точка вне сетки — ближайший в радиусе ~4 м.
    pub fn locate(&self, p: [f32; 3]) -> Option<u32> { self.locate_within(p, MAX_DY, 4.0) }

    /// Треугольник пола под игроком в прыжке (до 6 м над полом), чтобы в полёте маршрут не откатывался к точке отталкивания.
    pub fn locate_air(&self, p: [f32; 3]) -> Option<u32> { self.locate_within(p, 6.0, 4.0) }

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
    #[cfg(test)]
    pub fn search(&self, tri: u32, pt: [f32; 3]) -> Search {
        self.search_avoiding(tri, pt, &[], 0.0, 0.0)
    }

    /// Дейкстра с временными штрафными зонами тупиков `avoid`: вход в любой узел внутри `radius` от точки тупика
    /// (кроме рёбер стартового треугольника `tri`, чтобы игрок мог выйти из самого тупика) штрафуется на `penalty` м.
    /// Если есть обходной коридор/дверь/лестница — путь пойдёт в обход; если обхода нет — связность не ломается.
    pub fn search_avoiding(&self, tri: u32, pt: [f32; 3], avoid: &[[f32; 3]], radius: f32, penalty: f32) -> Search {
        self.search_avoiding_portal(tri, pt, avoid, radius, penalty, None, None)
    }

    /// Портально-зависимая Дейкстра (ADR-0006): учитывает высоту активного выходного `Tile Portal`
    /// (`exit_portal_y`) внутри текущего `Tile` (`tile_box`), чтобы спрыги к нижнему выходу шли почти без штрафа
    /// (`+0.5`), а спуски вниз *от* этажа выхода получали сильный штраф (`+12 м`), исключая петли `2 → 1 → 2`.
    #[allow(clippy::too_many_arguments)]
    pub fn search_avoiding_portal(
        &self,
        tri: u32,
        pt: [f32; 3],
        avoid: &[[f32; 3]],
        radius: f32,
        penalty: f32,
        exit_portal_y: Option<f32>,
        tile_box: Option<([f32; 3], [f32; 3])>,
    ) -> Search {
        let n = self.mid.len();
        let (mut dist, mut parent) = (vec![f32::INFINITY; n], vec![NONE; n]);
        let mut heap = BinaryHeap::new();
        let start_nodes = self.tris[tri as usize].nodes;
        for &node in &start_nodes {
            let d = d3(pt, self.mid[node as usize]);
            dist[node as usize] = d;
            heap.push(Reverse((d.to_bits(), node)));
        }
        let r2 = radius * radius;
        let penalized = |node: u32| -> bool {
            if avoid.is_empty() || start_nodes.contains(&node) { return false; }
            let m = self.mid[node as usize];
            avoid.iter().any(|a| (m[0] - a[0]).powi(2) + (m[1] - a[1]).powi(2) + (m[2] - a[2]).powi(2) <= r2)
        };
        let in_scope = |m: [f32; 3]| -> bool {
            match tile_box {
                Some((lo, hi)) => {
                    m[0] >= lo[0] - 1.5 && m[0] <= hi[0] + 1.5
                        && m[1] >= lo[1] - 1.5 && m[1] <= hi[1] + 1.5
                        && m[2] >= lo[2] - 1.5 && m[2] <= hi[2] + 1.5
                }
                None => d3(m, pt) <= 45.0,
            }
        };
        while let Some(Reverse((bits, u))) = heap.pop() {
            let d = f32::from_bits(bits);
            if d > dist[u as usize] { continue; }
            let mu = self.mid[u as usize];
            let u_scoped = exit_portal_y.is_some() && in_scope(mu);
            for &(v, w) in &self.adj[u as usize] {
                let extra = if penalized(v) { penalty } else { 0.0 };
                let floor_adj = if let (true, Some(py)) = (u_scoped, exit_portal_y) {
                    let mv = self.mid[v as usize];
                    if self.jump_edges.contains(&(u, v)) && mu[1] - mv[1] >= 1.4 {
                        if py < mu[1] - 1.5 { -2.0 } else { 12.0 }
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                let nd = d + (w + floor_adj).max(0.2) + extra;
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
        let floors = [lift(room(0.0, 0.0, 4, 4), 6.0), room(0.0, 4.5, 4, 4)];
        let nav = Nav::build(&floors);
        assert!(nav.drop_links > 0);
        let (upper, lower) = ([2.0, 6.0, 2.0], [2.0, 0.0, 6.5]);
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

    #[test]
    fn simplify_spaces_gentle_waypoints_and_keeps_sharp_corners_and_jumps() {
        let nav = Nav::build(&[room(0.0, 0.0, 20, 12)]);
        // Плавная дуга через каждые 2 м до (10,0,1), затем резкий поворот на 90° к (10,0,10).
        let mut p = Path {
            pts: vec![[0.5, 0.0, 0.5], [2.5, 0.0, 0.6], [4.5, 0.0, 0.8], [6.5, 0.0, 1.0], [10.0, 0.0, 1.0], [10.0, 0.0, 10.0]],
            jumps: vec![false; 5],
            free: vec![false; 5],
        };
        nav.simplify(&mut p, None, 5.5);
        assert!(p.pts.len() <= 4, "мелкие плавные точки должны прореживаться: {:?}", p.pts);
        assert!(p.pts.iter().any(|q| (q[0] - 10.0).abs() < 1e-3 && (q[2] - 1.0).abs() < 1e-3), "резкий угол (10,0,1) сохранён");
        assert_eq!(*p.pts.last().unwrap(), [10.0, 0.0, 10.0]);
    }

    #[test]
    fn high_drop_is_one_way_down_and_nearest_prefers_same_floor() {
        // Верхний этаж на y = 15 м, нижний на y = 0 м рядом с краем: спрыгнуть вниз можно, запрыгнуть на 15 м — нельзя.
        let top = lift(room(0.0, 0.0, 8, 8), 15.0);
        let bot = room(0.0, 8.5, 8, 8);
        let nav = Nav::build(&[top, bot]);
        assert!(route(&nav, [4.0, 15.0, 4.0], [4.0, 0.0, 12.0]).is_some(), "спуск с 15 м разрешён");
        assert!(route(&nav, [4.0, 0.0, 12.0], [4.0, 15.0, 4.0]).is_none(), "прыжок вверх на 15 м запрещён");

        // Две площадки на y = 0 и y = 7 в одной связной компоненте (подъём 7 м <= 8 м).
        // Цель на y = 7 в 4 м от края верхней площадки и в 7.2 м от нижней: nearest_in_clear должен выбрать тот же этаж (y = 7).
        let hi = lift(room(0.0, 0.0, 8, 8), 7.0);
        let lo = room(0.0, 8.5, 8, 8);
        let nav2 = Nav::build(&[hi, lo]);
        let comp = nav2.component(nav2.locate([4.0, 7.0, 4.0]).unwrap());
        let (_, snapped) = nav2.nearest_in_clear([4.0, 7.0, 11.5], comp, None, 15.0, None, false).unwrap();
        assert!((snapped[1] - 7.0).abs() < 0.5, "должен выбрать тот же этаж y=7, а не пол под целью y=0: {snapped:?}");

        // Маркер эвакуации висит за перилами/перегородкой PhysX на том же этаже:
        // nearest_in_clear всё равно обязан привязать его к ближайшему полу этого этажа, а не вернуть None.
        let wall = crate::geometry::Geometry::from_tris(vec![
            [[0.0, 6.0, 9.0], [8.0, 6.0, 9.0], [8.0, 10.0, 9.0]],
            [[0.0, 6.0, 9.0], [8.0, 10.0, 9.0], [0.0, 10.0, 9.0]],
        ]);
        let (_, exit_snap) = nav2.nearest_in_clear([4.0, 8.5, 11.5], comp, None, 30.0, Some(&wall), true).unwrap();
        assert!((exit_snap[1] - 7.0).abs() < 0.5, "маркер эвакуации за перегородкой должен привязаться к своему этажу: {exit_snap:?}");

        // Г-образный спуск с балкона: плита верхнего пола режет прямую диагональ, но шаг с края + падение открыты.
        let balcony_slab = crate::geometry::Geometry::from_tris(vec![
            [[0.0, 6.0, 0.0], [8.0, 6.0, 0.0], [8.0, 6.0, 8.2]],
            [[0.0, 6.0, 0.0], [8.0, 6.0, 8.2], [0.0, 6.0, 8.2]],
        ]);
        assert!(clear_vertical(Some(&balcony_slab), [4.0, 6.0, 7.8], [4.0, 0.0, 8.8]), "открытый край балкона должен соединяться");
        // Сплошной потолок, полностью закрывающий оба этажа: связь должна быть отклонена.
        let sealed_ceiling = crate::geometry::Geometry::from_tris(vec![
            [[0.0, 3.0, 0.0], [12.0, 3.0, 0.0], [12.0, 3.0, 16.0]],
            [[0.0, 3.0, 0.0], [12.0, 3.0, 16.0], [0.0, 3.0, 16.0]],
        ]);
        assert!(!clear_vertical(Some(&sealed_ceiling), [4.0, 6.0, 7.8], [4.0, 0.0, 8.8]), "сплошное перекрытие должно отсекаться");
    }

    #[test]
    fn search_avoiding_routes_around_penalty_zone_without_breaking_connectivity() {
        // Кольцо из двух коридоров от x=0 до x=16:
        // короткий нижний (z=0..2, длина ~16 м) и длинный верхний (z=10..12, перемычки на x=0..2 и x=14..16).
        let nav = Nav::build(&[
            room(0.0, 0.0, 16, 2),
            room(0.0, 2.0, 2, 10),
            room(14.0, 2.0, 2, 10),
            room(0.0, 10.0, 16, 2),
        ]);
        let (a, b) = ([1.0, 0.0, 1.0], [15.0, 0.0, 1.0]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        // Без штрафа путь идёт по короткому нижнему коридору (все точки z < 3).
        let s_plain = nav.search(ta, a);
        let (_, end_plain) = nav.cost(&s_plain, tb, b).unwrap();
        let p_plain = nav.path(&s_plain, end_plain, b);
        assert!(p_plain.pts.iter().all(|p| p[2] < 3.0), "без штрафа должен идти по короткому: {:?}", p_plain.pts);

        // Штрафная зона в середине нижнего коридора (x=8, z=1): Дейкстра должен пойти в обход через верхний (z > 8).
        let s_avoid = nav.search_avoiding(ta, a, &[[8.0, 0.0, 1.0]], 3.5, 200.0);
        let (_, end_avoid) = nav.cost(&s_avoid, tb, b).unwrap();
        let p_avoid = nav.path(&s_avoid, end_avoid, b);
        assert!(p_avoid.pts.iter().any(|p| p[2] > 8.0), "со штрафом должен обойти через верхний коридор: {:?}", p_avoid.pts);

        // В одиночном коридоре без обхода штраф не должен разрывать связность — путь всё равно строится.
        let single = Nav::build(&[room(0.0, 0.0, 16, 2)]);
        let (ts, te) = (single.locate(a).unwrap(), single.locate(b).unwrap());
        let s_single = single.search_avoiding(ts, a, &[[8.0, 0.0, 1.0]], 3.5, 200.0);
        assert!(single.cost(&s_single, te, b).is_some(), "штраф не должен отключать единственный коридор");
    }

    #[test]
    fn center_waypoints_shifts_wall_hugging_vertex_toward_corridor_center() {
        let nav = Nav::build(&[room(-1.5, 0.0, 3, 10)]);
        let wall = |x: f32| vec![
            [[x, 0.0, 0.0], [x, 0.0, 10.0], [x, 3.0, 10.0]],
            [[x, 0.0, 0.0], [x, 3.0, 10.0], [x, 3.0, 0.0]],
        ];
        let mut tris = Vec::new();
        tris.extend(wall(-1.5));
        tris.extend(wall(1.5));
        let geom = crate::geometry::Geometry::from_tris(tris);
        let mut path = Path {
            pts: vec![[0.0, 0.0, 0.5], [1.15, 0.0, 5.0], [0.0, 0.0, 9.5]],
            jumps: vec![false, false],
            free: vec![false, false],
        };
        nav.center_waypoints(&mut path, &geom, None);
        assert!(path.pts[1][0].abs() < 0.65, "wall-hugging waypoint must be pushed toward corridor center, got {:?}", path.pts[1]);
    }

    #[test]
    fn same_component_stair_room_prefers_vertical_drop_over_stair_detour() {
        // Верхний этаж y=6 и нижний y=0 соединены длинным обходным пролётом на x=28..30,
        // поэтому оба этажа лежат в ОДНОЙ связной компоненте (ca == cb).
        let top = lift(room(0.0, 0.0, 30, 6), 6.0);
        let bot = room(0.0, 6.8, 30, 6);
        let stair_link = LinkBox { kind: LinkKind::Bridge, lo: [27.0, -0.5, 4.0], hi: [30.0, 7.0, 9.0] };
        let nav = Nav::build_linked(&[top, bot], &[stair_link]);
        let p = walk(&nav, [3.0, 6.0, 4.5], [3.0, 0.0, 8.5]).expect("route across floors");
        assert!(p.jumps.iter().any(|&j| j), "must use vertical drop Parkour Link inside same component, pts={:?}", p.pts);
        assert!(p.length() < 15.0, "must drop directly instead of 50m stair detour, len={}", p.length());
    }

    #[test]
    fn balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang() {
        let bot = room(0.0, 0.0, 8, 8);
        let balcony = lift(room(0.0, 8.6, 8, 8), 4.5);
        // Перила высотой 0.95 м на краю балкона (y=4.5..5.45) — варфрейм перелетает их Bullet Jump.
        let railing = crate::geometry::Geometry::from_tris(vec![
            [[0.0, 4.5, 8.5], [8.0, 4.5, 8.5], [8.0, 5.45, 8.5]],
            [[0.0, 4.5, 8.5], [8.0, 5.45, 8.5], [0.0, 5.45, 8.5]],
        ]);
        let nav_ok = Nav::build_linked_geom(&[bot, balcony], &[], Some(&railing));
        let up = route(&nav_ok, [4.0, 0.0, 5.0], [4.0, 4.5, 11.0]);
        assert!(up.is_some(), "balcony climb over 0.95m railing must succeed");

        // Сплошной потолок на y=3.0 перекрывает подъём на балкон — связь не должна строиться.
        let bot2 = room(0.0, 0.0, 8, 8);
        let balcony2 = lift(room(0.0, 8.6, 8, 8), 4.5);
        let overhang = crate::geometry::Geometry::from_tris(vec![
            [[-1.0, 3.0, 0.0], [9.0, 3.0, 0.0], [9.0, 3.0, 17.0]],
            [[-1.0, 3.0, 0.0], [9.0, 3.0, 17.0], [-1.0, 3.0, 17.0]],
        ]);
        let nav_blocked = Nav::build_linked_geom(&[bot2, balcony2], &[], Some(&overhang));
        assert!(route(&nav_blocked, [4.0, 0.0, 5.0], [4.0, 4.5, 11.0]).is_none(), "solid ceiling overhang must block balcony climb");
    }

    #[test]
    fn window_parkour_link_connects_open_window_with_traversal_portal_and_rejects_glass() {
        // Две комнаты на одном этаже (z=0..6 и z=8..14), разделённые стеной на z=7.
        // В стене вырезано окно: подоконник y=0..1.2, притолока y=2.8..4.5, проём y=1.2..2.8 (высота 1.6 м, ширина 2.0 м по x=3..5).
        let quad_z = |x0: f32, x1: f32, y0: f32, y1: f32, z: f32| vec![
            [[x0, y0, z], [x1, y0, z], [x1, y1, z]],
            [[x0, y0, z], [x1, y1, z], [x0, y1, z]],
        ];
        let mut open_wall = Vec::new();
        open_wall.extend(quad_z(0.0, 8.0, 0.0, 1.2, 7.0)); // подоконник
        open_wall.extend(quad_z(0.0, 8.0, 2.8, 4.5, 7.0)); // притолока
        open_wall.extend(quad_z(0.0, 3.0, 1.2, 2.8, 7.0)); // левый простенок
        open_wall.extend(quad_z(5.0, 8.0, 1.2, 2.8, 7.0)); // правый простенок
        let g_open = crate::geometry::Geometry::from_tris(open_wall.clone());

        let r1 = room(0.0, 0.0, 8, 6);
        let r2 = room(0.0, 8.0, 8, 6);
        let nav_open = Nav::build_linked_geom(&[r1, r2], &[], Some(&g_open));
        let path = walk(&nav_open, [4.0, 0.0, 3.0], [4.0, 0.0, 11.0]).expect("open window must connect rooms");
        let j_idx = path.jumps.iter().position(|&j| j).expect("window traversal must be a jump Parkour Link");
        let portal = nav_open.portal_for_segment(path.pts[j_idx], path.pts[j_idx + 1]).expect("window must carry a 3D Traversal Portal");
        assert!(portal[1] > 1.3 && portal[1] < 2.7, "Traversal Portal must aim through window opening center, got {portal:?}");

        // Та же стена, но окно закрыто небьющимся стеклом в Static World Collision: связь строиться не должна.
        let mut glass_wall = open_wall;
        glass_wall.extend(quad_z(3.0, 5.0, 1.2, 2.8, 7.0));
        let g_glass = crate::geometry::Geometry::from_tris(glass_wall);
        let nav_glass = Nav::build_linked_geom(&[room(0.0, 0.0, 8, 6), room(0.0, 8.0, 8, 6)], &[], Some(&g_glass));
        assert!(walk(&nav_glass, [4.0, 0.0, 3.0], [4.0, 0.0, 11.0]).is_none(), "solid glass in Static World Collision must reject window link");
    }

    #[test]
    fn physx_static_edge_pruning_blocks_thin_walls_and_preserves_doors_and_grates() {
        let quad_z = |x0: f32, x1: f32, y0: f32, y1: f32, z: f32| vec![
            [[x0, y0, z], [x1, y0, z], [x1, y1, z]],
            [[x0, y0, z], [x1, y1, z], [x0, y1, z]],
        ];
        // 1. Две комнаты через щель 0.8 м (< LINK_GAP), перегороженные тонкой стеной в Static World Collision.
        let wall = crate::geometry::Geometry::from_tris(quad_z(-1.0, 9.0, 0.0, 3.0, 6.4));
        let nav_wall = Nav::build_linked_geom(&[room(0.0, 0.0, 8, 6), room(0.0, 6.8, 8, 6)], &[], Some(&wall));
        assert!(walk(&nav_wall, [4.0, 0.0, 3.0], [4.0, 0.0, 9.5]).is_none(), "LINK_GAP stitch through thin static wall must be pruned");
        assert!(nav_wall.pruned_edges > 0, "pruned_edges counter must record removed static edges");

        // 2. Проход с LinkKind::Door сохраняется даже при наличии коллизии в проёме.
        let door_box = LinkBox { kind: LinkKind::Door, lo: [3.0, -0.5, 5.5], hi: [5.0, 3.0, 7.5] };
        let nav_door = Nav::build_linked_geom(&[room(0.0, 0.0, 8, 6), room(0.0, 6.8, 8, 6)], &[door_box], Some(&wall));
        assert!(walk(&nav_door, [4.0, 0.0, 3.0], [4.0, 0.0, 9.5]).is_some(), "Door LinkBox must be exempted from static edge pruning");

        // 3. Проход с LinkKind::Hatch (разрушаемая решётка) также сохраняется.
        let hatch_box = LinkBox { kind: LinkKind::Hatch, lo: [3.0, -0.5, 5.5], hi: [5.0, 3.0, 7.5] };
        let nav_hatch = Nav::build_linked_geom(&[room(0.0, 0.0, 8, 6), room(0.0, 6.8, 8, 6)], &[hatch_box], Some(&wall));
        assert!(walk(&nav_hatch, [4.0, 0.0, 3.0], [4.0, 0.0, 9.5]).is_some(), "Hatch LinkBox must be exempted from static edge pruning");

        // 4. Спрыг с верхнего этажа через глухой высокий барьер 2.2 м / козырёк должен быть отсечён объёмной капсулой.
        let top = lift(room(0.0, 0.0, 8, 6), 5.0);
        let bot = room(0.0, 6.8, 8, 6);
        let barrier = crate::geometry::Geometry::from_tris(quad_z(-1.0, 9.0, 5.0, 7.5, 6.3));
        let nav_drop_blocked = Nav::build_linked_geom(&[top, bot], &[], Some(&barrier));
        assert!(walk(&nav_drop_blocked, [4.0, 5.0, 3.0], [4.0, 0.0, 9.5]).is_none(), "JumpDown behind 2.5m solid wall must be rejected");
    }

    #[test]
    fn portal_aware_floor_routing_avoids_oscillation_on_same_floor_exit_and_drops_for_lower_exit() {
        // Двухэтажная комната (как на схеме пользователя):
        // - 2 floor: y=5.0, x=0..22, z=0..5
        // - 1 floor: y=0.0, x=0..22, z=5.8..11 (соединена с 2 floor лестницей/мостом на x=19..22 и краями спрыга).
        let floor2 = lift(room(0.0, 0.0, 22, 5), 5.0);
        let floor1 = room(0.0, 5.8, 22, 5);
        let stair_right = LinkBox { kind: LinkKind::Bridge, lo: [19.0, -0.5, 3.5], hi: [22.0, 6.0, 7.5] };
        let nav = Nav::build_linked(&[floor2, floor1], &[stair_right]);

        // Случай A: игрок на 2 floor справа, выходной Tile Portal тоже на 2 floor слева (y=5.0) —
        // маршрут обязан остаться на 2 floor без спрыгов вниз и без петли 2 -> 1 -> 2.
        let start = [18.0, 5.0, 2.5];
        let exit_f2 = [2.0, 5.0, 2.5];
        let (ts, te2) = (nav.locate(start).unwrap(), nav.locate(exit_f2).unwrap());
        let s_same = nav.search_avoiding_portal(ts, start, &[], 0.0, 0.0, Some(exit_f2[1]), None);
        let (_, end2) = nav.cost(&s_same, te2, exit_f2).expect("path on 2 floor");
        let p_same = nav.path(&s_same, end2, exit_f2);
        assert!(p_same.pts.iter().all(|p| p[1] > 4.0), "same-floor Tile Portal must stay on 2 floor without dropping: {:?}", p_same.pts);
        assert!(p_same.jumps.iter().all(|&j| !j), "same-floor route should not use drop/climb jumps: {:?}", p_same.jumps);

        // Случай B: игрок на 2 floor слева (x=3), выходной Tile Portal на 1 floor слева (x=3, y=0.0) —
        // лестница далеко справа (x=20), поэтому при нижнем Tile Portal бот сразу спрыгивает вниз.
        let start_l = [3.0, 5.0, 3.5];
        let exit_f1 = [3.0, 0.0, 8.5];
        let (tsl, te1) = (nav.locate(start_l).unwrap(), nav.locate(exit_f1).unwrap());
        let s_lower = nav.search_avoiding_portal(tsl, start_l, &[], 0.0, 0.0, Some(exit_f1[1]), None);
        let (_, end1) = nav.cost(&s_lower, te1, exit_f1).expect("path dropping to 1 floor");
        let p_lower = nav.path(&s_lower, end1, exit_f1);
        assert!(p_lower.jumps.iter().any(|&j| j), "lower Tile Portal must take direct vertical drop: {:?}", p_lower.pts);
        assert!(p_lower.length() < 14.0, "lower Tile Portal drop must avoid far stair detour, len={}", p_lower.length());
    }

    #[test]
    fn physx_horizontal_air_bridge_crosses_broken_first_floor_without_looping_to_second_floor() {
        // Воспроизведение схемы пользователя:
        // 1 floor (y=0.0) разорван на два куска (x=0..8 и x=14..22 — 6 м разрыв навмеша),
        // 2 floor (y=5.0) сплошной (x=0..22), соединён справа лестницей (x=19..22) и слева спрыгом.
        // В Static World Collision на 1 floor открытый коридор (пол и стены не мешают перелёту).
        let f1_left = room(0.0, 5.8, 8, 5);
        let f1_right = room(14.0, 5.8, 8, 5);
        let f2 = lift(room(0.0, 0.0, 22, 5), 5.0);
        let stair_right = LinkBox { kind: LinkKind::Bridge, lo: [19.0, -0.5, 3.5], hi: [22.0, 6.0, 7.5] };
        let floor_slab = crate::geometry::Geometry::from_tris(vec![
            [[0.0, 0.0, 5.0], [22.0, 0.0, 5.0], [22.0, 0.0, 11.5]],
            [[0.0, 0.0, 5.0], [22.0, 0.0, 11.5], [0.0, 0.0, 11.5]],
        ]);
        let nav = Nav::build_linked_geom(&[f1_left, f1_right, f2], &[stair_right], Some(&floor_slab));
        let start = [17.0, 0.0, 8.3];
        let goal = [3.0, 0.0, 8.3];
        let p = walk(&nav, start, goal).expect("broken 1st floor must route directly via horizontal PhysX air-bridge");
        assert!(nav.air_bridges > 0, "must synthesize horizontal 3D air-bridge Parkour Link");
        assert!(p.pts.iter().all(|q| q[1] < 2.5), "must stay on 1 floor (red arrow) instead of looping up to 2 floor (green arrow): {:?}", p.pts);
        assert!(p.length() < 18.0, "direct 1st-floor air-bridge must be short, len={}", p.length());
    }
}

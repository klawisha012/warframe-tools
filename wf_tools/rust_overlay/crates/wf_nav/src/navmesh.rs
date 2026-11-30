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
use crate::off_mesh::{validate_parkour_link, validate_parkour_link_ex, BallisticPlan, OffMeshKind, OffMeshLink, ParkourManeuver};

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
    /// Возвращает валидированный баллистический план (`BallisticPlan`) для прыжкового сегмента `seg -> seg+1`.
    pub fn ballistic_plan(&self, nav: &Nav, seg: usize) -> Option<BallisticPlan> {
        if !self.jumps.get(seg).copied().unwrap_or(false) || seg + 1 >= self.pts.len() {
            return None;
        }
        nav.ballistic_plan_for_segment(self.pts[seg], self.pts[seg + 1])
    }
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
const WALL_CLEARANCE: f32 = 1.25;
/// Штраф DP-спрямления за каждую лишнюю внутреннюю вершину (м) и за угол поворота.
const DP_CORNER_COST: f32 = 2.5;
const DP_TURN_WEIGHT: f32 = 3.2;
/// Стандартный и минимально допустимый радиус ходовой капсулы (м).
const CORRIDOR_R_WIDE: f32 = 0.68;
const CORRIDOR_R_OPT: f32 = 0.58;
const CORRIDOR_R: f32 = 0.45;
const CORRIDOR_R_TIGHT: f32 = 0.36;

fn d3(a: [f32; 3], b: [f32; 3]) -> f32 { (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt() }

pub fn segment_distance_sq(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = std::array::from_fn::<_, 3, _>(|i| b[i] - a[i]);
    let length_sq = d.iter().map(|v| v * v).sum::<f32>();
    let t = if length_sq > 1e-9 {
        ((0..3).map(|i| (p[i] - a[i]) * d[i]).sum::<f32>() / length_sq).clamp(0.0, 1.0)
    } else { 0.0 };
    (0..3).map(|i| (p[i] - a[i] - t * d[i]).powi(2)).sum()
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Tri { pub(crate) v: [[f32; 3]; 3], pub(crate) nodes: [u32; 3] }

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
    #[serde(default)]
    exempt_boxes: Vec<([f32; 3], [f32; 3])>,
    #[serde(default)]
    ballistic_links: Vec<(u32, u32, BallisticPlan)>,
}

impl NavSnap {
    /// Вершины всех треугольников Navigation Mesh (`[[f32; 3]; 3]` + индекс связной компоненты).
    pub fn tri_vertices(&self) -> Vec<([[f32; 3]; 3], u32)> {
        self.tris
            .iter()
            .map(|t| {
                let c = t.nodes.first().and_then(|&n| self.comp.get(n as usize)).copied().unwrap_or(0);
                (t.v, c)
            })
            .collect()
    }

    /// Пары `(from, to, is_teleport)` для всех Off-Mesh Links (Parkour Links и телепорты).
    pub fn off_mesh_links(&self) -> Vec<([f32; 3], [f32; 3], bool)> {
        let mut out = Vec::with_capacity(self.jump_edges.len() + self.tele_edges.len());
        for &(a, b) in &self.jump_edges {
            if let (Some(&pa), Some(&pb)) = (self.mid.get(a as usize), self.mid.get(b as usize)) {
                out.push((pa, pb, false));
            }
        }
        for &(a, b) in &self.tele_edges {
            if let (Some(&pa), Some(&pb)) = (self.mid.get(a as usize), self.mid.get(b as usize)) {
                out.push((pa, pb, true));
            }
        }
        out
    }

    /// 3D-позиции Traversal Portals (дедуплицированы для двунаправленных связей).
    pub fn portal_points(&self) -> Vec<[f32; 3]> {
        let mut seen = HashSet::with_capacity(self.portals.len());
        let mut out = Vec::with_capacity(self.portals.len());
        for &(a, b, p) in &self.portals {
            let key = (a.min(b), a.max(b));
            if seen.insert(key) {
                out.push(p);
            }
        }
        out
    }

    /// Дедуплицированные тройки `(from, portal, to)` для всех Traversal Portals.
    pub fn portal_links(&self) -> Vec<([f32; 3], [f32; 3], [f32; 3])> {
        let mut seen = HashSet::with_capacity(self.portals.len());
        let mut out = Vec::with_capacity(self.portals.len());
        for &(a, b, p) in &self.portals {
            let key = (a.min(b), a.max(b));
            if !seen.insert(key) {
                continue;
            }
            if let (Some(&pa), Some(&pb)) = (self.mid.get(a as usize), self.mid.get(b as usize)) {
                out.push((pa, p, pb));
            }
        }
        out
    }

    /// Валидированные баллистические Parkour Links `(takeoff_pos, landing_pos, plan)`.
    pub fn ballistic_links(&self) -> Vec<([f32; 3], [f32; 3], BallisticPlan)> {
        self.ballistic_links
            .iter()
            .filter_map(|&(a, b, plan)| {
                let pa = *self.mid.get(a as usize)?;
                let pb = *self.mid.get(b as usize)?;
                Some((pa, pb, plan))
            })
            .collect()
    }

    /// Внешние и внутренние (отверстия) граничные рёбра Navigation Mesh (без внутренних диагоналей).
    pub fn boundary_edges(&self) -> &[([f32; 3], [f32; 3])] {
        &self.boundary
    }

    /// Компактная бинарная сериализация (`WFN2`: `exempt_boxes` + `ballistic_links` без legacy `portals`).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.mid.len() * 48 + self.tris.len() * 48);
        out.extend_from_slice(b"WFN2");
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
        pu32(&mut out, self.exempt_boxes.len());
        for &(lo, hi) in &self.exempt_boxes {
            pv3(&mut out, lo);
            pv3(&mut out, hi);
        }
        pu32(&mut out, self.ballistic_links.len());
        for &(a, b, plan) in &self.ballistic_links {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
            out.push(plan.maneuver.to_u8());
            out.extend_from_slice(&plan.launch_yaw.to_le_bytes());
            out.extend_from_slice(&plan.launch_pitch.to_le_bytes());
            out.extend_from_slice(&plan.redirect_t.map_or(-1.0f32, |t| t.max(0.0)).to_le_bytes());
            out.extend_from_slice(&plan.flight_time_s.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 16 { return None; }
        let version = match &data[0..4] {
            b"WFN1" => 1u8,
            b"WFN2" => 2u8,
            _ => return None,
        };
        let mut off = 4usize;
        let ru8 = |o: &mut usize| -> Option<u8> {
            let b = *data.get(*o)?; *o += 1; Some(b)
        };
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
        if version == 1 && off + 4 <= data.len() {
            let n_p = ru32(&mut off)? as usize;
            portals.reserve(n_p);
            for _ in 0..n_p {
                portals.push((ru32(&mut off)?, ru32(&mut off)?, rv3(&mut off)?));
            }
        }
        let mut exempt_boxes = Vec::new();
        if off + 4 <= data.len() {
            let n_e = ru32(&mut off)? as usize;
            exempt_boxes.reserve(n_e);
            for _ in 0..n_e {
                exempt_boxes.push((rv3(&mut off)?, rv3(&mut off)?));
            }
        }
        let mut ballistic_links = Vec::new();
        if version >= 2 && off + 4 <= data.len() {
            let n_bl = ru32(&mut off)? as usize;
            ballistic_links.reserve(n_bl);
            for _ in 0..n_bl {
                let a = ru32(&mut off)?;
                let b = ru32(&mut off)?;
                let maneuver = ParkourManeuver::from_u8(ru8(&mut off)?)?;
                let launch_yaw = rf32(&mut off)?;
                let launch_pitch = rf32(&mut off)?;
                let rt = rf32(&mut off)?;
                let flight_time_s = rf32(&mut off)?;
                ballistic_links.push((a, b, BallisticPlan {
                    maneuver,
                    launch_yaw,
                    launch_pitch,
                    redirect_t: (rt >= 0.0).then_some(rt),
                    flight_time_s,
                }));
            }
        }
        Some(NavSnap { mid, ends, adj, tris, links, entity_links, drop_links, boundary, comp, jump_edges, tele_edges, portals, exempt_boxes, ballistic_links })
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub struct Nav {
    pub(crate) mid: Vec<[f32; 3]>, pub(crate) ends: Vec<([f32; 3], [f32; 3])>, pub(crate) adj: Vec<Vec<(u32, f32)>>, pub(crate) tris: Vec<Tri>, pub(crate) grid: HashMap<(i32, i32), Vec<u32>>,
    pub links: usize, pub entity_links: usize, pub drop_links: usize, pub pruned_edges: usize,
    pub air_bridges: usize, pub physx_surfaces: usize,
    pub(crate) boundary: Vec<([f32; 3], [f32; 3])>, pub(crate) comp: Vec<u32>,
    pub(crate) jump_edges: HashSet<(u32, u32)>, pub(crate) tele_edges: HashSet<(u32, u32)>,
    pub(crate) portals: HashMap<(u32, u32), [f32; 3]>,
    pub(crate) exempt_boxes: Vec<([f32; 3], [f32; 3])>,
    pub(crate) ballistic_links: HashMap<(u32, u32), BallisticPlan>,
}

pub struct Search {
    pub(crate) dist: Vec<f32>,
    pub(crate) parent: Vec<u32>,
    pub(crate) tri: u32,
    pub(crate) pt: [f32; 3],
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) avoid: Vec<[f32; 3]>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) avoid_r: f32,
}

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

/// PhysX-валидация стыковочных рёбер (`LINK_GAP`, `Bridge`): проверяет проход 3D-капсулой (`r=0.38 м`)
/// в 5 смещениях вдоль проёма — сплошные стены/колонны/узкие щели вырезаются, а реальные проёмы сохраняются.
fn static_link_clear(
    geom: Option<&crate::physx::Geometry>,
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
        g.corridor_sweep(
            [a[0] + ox, a[1], a[2] + oz],
            [b[0] + ox, b[1], b[2] + oz],
            0.38,
        ).is_none()
    })
}

/// Проверяет 3D-коридор подъёма на балкон/уступ `low -> high` с перелётом через перила.
/// Используется как fallback для вертикальных шахт (`> 6.2 м`) и `find_pit_escape`.
fn clear_balcony_climb(geom: Option<&crate::physx::Geometry>, low: [f32; 3], high: [f32; 3]) -> Option<[f32; 3]> {
    let portal = [high[0], high[1] + 1.20, high[2]];
    let Some(g) = geom else { return Some(portal) };
    let cap = crate::physx::Capsule::AIRBORNE;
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
    pub fn build(meshes: &[RawMesh]) -> Nav { Self::build_linked_geom(meshes, &[], None) }

    pub fn build_linked(meshes: &[RawMesh], links: &[LinkBox]) -> Nav { Self::build_linked_geom(meshes, links, None) }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn build_linked_geom(meshes: &[RawMesh], links: &[LinkBox], geom: Option<&crate::physx::Geometry>) -> Nav {
        Self::build_with_surfaces(meshes, links, geom, &[], LINK_GAP, 0.7)
    }

    pub fn build_linked_geom_surfaces(
        meshes: &[RawMesh],
        links: &[LinkBox],
        geom: Option<&crate::physx::Geometry>,
        surfaces: &[(crate::TilePlacement, std::sync::Arc<crate::physx::TileSurfaceGraph>)],
    ) -> Nav {
        Self::build_with_surfaces(meshes, links, geom, surfaces, LINK_GAP, 0.7)
    }

    pub fn build_with_surfaces(
        meshes: &[RawMesh],
        entity: &[LinkBox],
        geom: Option<&crate::physx::Geometry>,
        surfaces: &[(crate::TilePlacement, std::sync::Arc<crate::physx::TileSurfaceGraph>)],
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
            // Порядок узлов/рёбер детерминирован (ключи HashMap сортируются): одинаковые маршруты при равных ценах.
            let mut polys: Vec<_> = polys.into_iter().collect();
            polys.sort_unstable_by_key(|(k, _)| *k);
            for (_, (nodes, vs)) in polys {
                for i in 0..nodes.len() {
                    for j in i + 1..nodes.len() {
                        let w = d3(mid[nodes[i] as usize], mid[nodes[j] as usize]);
                        adj[nodes[i] as usize].push((nodes[j], w));
                        adj[nodes[j] as usize].push((nodes[i], w));
                    }
                }
                if vs.len() >= 3 && nodes.len() >= 3 {
                    // Warframe NavMesh содержит не только треугольники, но и 4+/N-угольники (квады коридоров).
                    // Ранее `vs.len() == 3` выбрасывал все квады из `tris`/`grid`, из-за чего `ground()` возвращал `None`
                    // посреди ровных коридоров и рвал маршруты на 100+ мелких сегментов. Веерно триангулируем все N-угольники!
                    if vs.len() == 3 {
                        tris.push(Tri {
                            v: std::array::from_fn(|i| m.verts[vs[i] as usize]),
                            nodes: [nodes[0], nodes[1], nodes[2]],
                        });
                    } else {
                        let cx = vs.iter().map(|&vi| m.verts[vi as usize][0]).sum::<f32>() / vs.len() as f32;
                        let cz = vs.iter().map(|&vi| m.verts[vi as usize][2]).sum::<f32>() / vs.len() as f32;
                        let mut ordered = vs;
                        ordered.sort_by(|&a, &b| {
                            let va = m.verts[a as usize];
                            let vb = m.verts[b as usize];
                            (va[2] - cz).atan2(va[0] - cx).total_cmp(&(vb[2] - cz).atan2(vb[0] - cx))
                        });
                        for k in 1..ordered.len() - 1 {
                            let n0 = nodes[0];
                            let n1 = nodes[k.min(nodes.len() - 1)];
                            let n2 = nodes[(k + 1).min(nodes.len() - 1)];
                            tris.push(Tri {
                                v: [m.verts[ordered[0] as usize], m.verts[ordered[k] as usize], m.verts[ordered[k + 1] as usize]],
                                nodes: [n0, n1, n2],
                            });
                        }
                    }
                }
            }
        }
        // Лоскуты: связные куски сетки, между которыми нет общих рёбер (даже внутри одной комнаты).
        let comp = label_components(&adj);
        // Проёмы: граничные рёбра разных лоскутов, лежащие почти параллельно и напротив друг друга,
        // обязательно валидируются 3D-капсулой против `Static World Collision` (без сшивки сквозь тонкие стены/стекло).
        let mut bgrid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for &n in &boundary { let m = mid[n as usize]; bgrid.entry(cell(m[0], m[2], 2.0)).or_default().push(n); }
        let mut stitched = vec![false; mid.len()];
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
                    stitched[n as usize] = true;
                    stitched[o as usize] = true;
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
        let physics = crate::physics::PhysicsModel::default();
        let (mut jump_edges, mut tele_edges) = (HashSet::new(), HashSet::new());
        let mut portals: HashMap<(u32, u32), [f32; 3]> = HashMap::new();
        let mut ballistic_links: HashMap<(u32, u32), BallisticPlan> = HashMap::new();
        let entity_links = std::cell::Cell::new(0usize);
        let validate_shaft_climb = |low: [f32; 3], high: [f32; 3]| -> Option<(BallisticPlan, [f32; 3])> {
            let portal = clear_balcony_climb(geom, low, high)?;
            let dx = high[0] - low[0];
            let dz = high[2] - low[2];
            let dy = (high[1] - low[1]).max(1.0);
            let yaw = if dx.hypot(dz) > 1e-3 { dx.atan2(dz) } else { 0.0 };
            Some((
                BallisticPlan {
                    maneuver: ParkourManeuver::BulletJumpDoubleJump,
                    launch_yaw: yaw,
                    launch_pitch: 1.42,
                    redirect_t: None,
                    flight_time_s: (dy / 5.5).max(1.1),
                },
                portal,
            ))
        };
        let mut connect = |adj: &mut Vec<Vec<(u32, f32)>>, a: u32, b: u32, kind: LinkKind| -> bool {
            let (pa, pb) = (mid[a as usize], mid[b as usize]);
            let d = d3(pa, pb);
            let rise = (pb[1] - pa[1]).abs();
            if kind == LinkKind::Bridge && rise <= 1.2 && !static_link_clear(geom, pa, pb, [0.0, 0.0], &exempt_boxes) {
                pruned_edges.set(pruned_edges.get() + 1);
                return false;
            }
            if !kind.is_jump() {
                let w = if kind == LinkKind::Teleport { 2.0 } else { d + 1.0 };
                adj[a as usize].push((b, w));
                adj[b as usize].push((a, w));
                if kind == LinkKind::Teleport {
                    tele_edges.insert((a, b));
                    tele_edges.insert((b, a));
                }
                entity_links.set(entity_links.get() + 1);
                return true;
            }
            let (high, low) = if pa[1] >= pb[1] { (a, b) } else { (b, a) };
            let (hi_p, lo_p) = (mid[high as usize], mid[low as usize]);
            let down_res = validate_parkour_link(geom, hi_p, lo_p, &physics);
            let max_climb = if kind == LinkKind::JumpUp { MAX_TRIGGER_CLIMB } else { MAX_BALCONY_CLIMB };
            let up_res = if rise <= max_climb {
                validate_parkour_link(geom, lo_p, hi_p, &physics)
                    .or_else(|| (kind == LinkKind::JumpUp && rise > 6.2).then(|| validate_shaft_climb(lo_p, hi_p)).flatten())
            } else {
                None
            };
            if kind == LinkKind::JumpUp && rise > 2.0 && up_res.is_none() {
                pruned_edges.set(pruned_edges.get() + 1);
                return false;
            }
            if down_res.is_none() && up_res.is_none() {
                pruned_edges.set(pruned_edges.get() + 1);
                return false;
            }
            if let Some((plan, mid_pt)) = down_res {
                let w = plan.edge_cost(d, 0.0, physics.sprint_speed);
                adj[high as usize].push((low, w));
                jump_edges.insert((high, low));
                ballistic_links.insert((high, low), plan);
                portals.insert((high, low), mid_pt);
            }
            if let Some((plan, mid_pt)) = up_res {
                let w = plan.edge_cost(d, rise, physics.sprint_speed);
                adj[low as usize].push((high, w));
                jump_edges.insert((low, high));
                ballistic_links.insert((low, high), plan);
                portals.insert((low, high), mid_pt);
            }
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
        drop(connect);
        // Свободные спрыги вниз (`Parkour Link`, ADR-0013): строго односторонние вниз (`high -> low`),
        // валидируются `validate_parkour_link` (fastest-first: `Drop`, при перилах `BulletJump`).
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
        let mut drops: Vec<_> = drops.into_iter().collect();
        drops.sort_unstable_by_key(|(k, _)| *k);
        let mut drop_links = 0usize;
        for (_, mut v) in drops {
            v.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
            for &(_, a, b) in v.iter().take(4) {
                let (pa, pb) = (mid[a as usize], mid[b as usize]);
                // Спрыги с края: допускаем низкие перила (<= 1.0 м), но отсекаем сплошные стены >= 2.0 м.
                if let Some((plan, mid_pt)) = validate_parkour_link_ex(geom, pa, pb, &physics, false, Some(1.6)) {
                    let w = plan.edge_cost(d3(pa, pb), 0.0, physics.sprint_speed);
                    adj[a as usize].push((b, w));
                    jump_edges.insert((a, b));
                    ballistic_links.insert((a, b), plan);
                    portals.insert((a, b), mid_pt);
                    drop_links += 1;
                    break;
                }
            }
        }
        // Индексируем треугольники `Navigation Mesh` заранее, чтобы `node_headroom` мог отсекать
        // козырьки верхних этажей навмеша даже при `geom = None`.
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            let xs = t.v.map(|v| v[0]); let zs = t.v.map(|v| v[2]);
            let (lo, hi) = (cell(xs.iter().cloned().fold(f32::MAX, f32::min) - 0.05, zs.iter().cloned().fold(f32::MAX, f32::min) - 0.05, CELL),
                            cell(xs.iter().cloned().fold(f32::MIN, f32::max) + 0.05, zs.iter().cloned().fold(f32::MIN, f32::max) + 0.05, CELL));
            for gx in lo.0..=hi.0 { for gz in lo.1..=hi.1 { grid.entry((gx, gz)).or_default().push(i as u32); } }
        }
        // Открытые баллистические подъёмы на балконы (`Takeoff Point -> ledge`, ADR-0013):
        // ищем нижние узлы с чистым небом над головой на дистанции `2.0..=6.5 м` от края балкона,
        // префильтруем кэшированным лучом вверх и валидируем полную 3D-траекторию `PhysicsModel + Capsule::AIRBORNE`.
        let mut headroom_cache = vec![-1.0f32; mid.len()];
        let mut node_headroom = |n: u32| -> f32 {
            let idx = n as usize;
            if headroom_cache[idx] >= 0.0 {
                return headroom_cache[idx];
            }
            let p = mid[idx];
            let mut h = match geom {
                Some(g) => match g.raycast([p[0], p[1] + 0.25, p[2]], [p[0], p[1] + 8.25, p[2]]) {
                    Some(t) => t * 8.0,
                    None => 8.0,
                },
                None => 8.0,
            };
            // Учитываем перекрытие верхним этажом самого Navigation Mesh (козырёк балкона).
            for &ti in grid.get(&cell(p[0], p[2], CELL)).into_iter().flatten() {
                if let Some(ty) = surface_y(p, &tris[ti as usize].v) {
                    let dy = ty - p[1];
                    if dy > 0.5 && dy < h {
                        h = dy;
                    }
                }
            }
            headroom_cache[idx] = h;
            h
        };
        // `comp` вычислен до `drops`, поэтому площадки без лестниц/мостов остаются `disconnected`
        // (даже если сверху вниз есть односторонний спрыг) — вертикальные шахты до `10.5 м` достижимы.
        // В каждом 5-метровом секторе храним по 1 лучшему кандидату в 5 кольцах дистанции:
        // [0]=3..4м (идеал), [1]=4..5м, [2]=5..6.5м, [3]=2..3м, [4]=0.4..2м (только для disconnected шахт).
        let mut climb_buckets: HashMap<(u32, u32, i32, i32), [Option<(f32, u32, u32)>; 5]> = HashMap::new();
        for &high in &boundary {
            if stitched[high as usize] { continue; }
            let ch = comp[high as usize];
            if comp_size[&ch] < MIN_COMP { continue; }
            let hi_p = mid[high as usize];
            let (cx, cz) = cell(hi_p[0], hi_p[2], 3.0);
            let bucket = ((hi_p[0] / 5.0).floor() as i32, (hi_p[2] / 5.0).floor() as i32);
            for dx in -2..=2 { for dz in -2..=2 {
                for &low in ngrid.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                    let cl = comp[low as usize];
                    if comp_size[&cl] < MIN_COMP { continue; }
                    let lo_p = mid[low as usize];
                    let rise = hi_p[1] - lo_p[1];
                    if !(1.5..=MAX_BALCONY_CLIMB).contains(&rise) { continue; }
                    let h = (hi_p[0] - lo_p[0]).hypot(hi_p[2] - lo_p[2]);
                    let disconnected = cl != ch;
                    let ring = if (3.0..4.0).contains(&h) { 0 }
                        else if (4.0..5.0).contains(&h) { 1 }
                        else if (5.0..=6.5).contains(&h) { 2 }
                        else if (2.0..3.0).contains(&h) { 3 }
                        else if disconnected && (0.4..2.0).contains(&h) { 4 }
                        else { continue };
                    let score = (h - 3.5).abs();
                    let entry = climb_buckets.entry((cl, ch, bucket.0, bucket.1)).or_insert([None; 5]);
                    if entry[ring].is_some_and(|(bs, _, _)| score >= bs) { continue; }
                    let req_headroom = (rise + 0.5).min(7.8);
                    if node_headroom(low) < req_headroom { continue; }
                    entry[ring] = Some((score, low, high));
                }
            }}
        }
        let mut climb_buckets: Vec<_> = climb_buckets.into_iter().collect();
        climb_buckets.sort_unstable_by_key(|(k, _)| *k);
        for ((cl, ch, _, _), rings) in climb_buckets {
            let disconnected = cl != ch;
            for cand in rings.into_iter().flatten() {
                let (_, low, high) = cand;
                let (lo_p, hi_p) = (mid[low as usize], mid[high as usize]);
                let rise = hi_p[1] - lo_p[1];
                let res = validate_parkour_link(geom, lo_p, hi_p, &physics)
                    .or_else(|| (disconnected && rise > 6.2).then(|| validate_shaft_climb(lo_p, hi_p)).flatten());
                if let Some((plan, mid_pt)) = res {
                    let w = plan.edge_cost(d3(lo_p, hi_p), rise, physics.sprint_speed);
                    adj[low as usize].push((high, w));
                    jump_edges.insert((low, high));
                    ballistic_links.insert((low, high), plan);
                    portals.insert((low, high), mid_pt);
                    break;
                }
            }
        }
        // Проверка покрытия пола делается по `ngrid` (покрывает 100% и треугольников, и 4-угольников навмеша),
        // чтобы не дублировать узлы `PhysX Surface Graph` и не создавать ложные 3D-перелёты по ровным коридорам.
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
        // Оконные проёмы и горизонтальные 3D-перелёты (`Parkour Link`, ADR-0013):
        // строятся строго по `Static World Collision` (никогда по `Sight Geometry`).
        if let Some(g) = geom {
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
                            && !g.blocked([pa[0], base_y + 1.8, pa[2]], [pb[0], base_y + 1.8, pb[2]])
                        {
                            win_cands.entry(key).or_default().push((h, a, b));
                        } else if (1.4..=16.0).contains(&h) && dy <= 2.5 {
                            // Горизонтальный 3D-перелёт нужен ТОЛЬКО над реальным разрывом `Navigation Mesh`
                            // (в середине отрезка нет пола навмеша в радиусе 2.0 м), иначе это обычный ровный коридор!
                            let mid_p = [0.5 * (pa[0] + pb[0]), 0.5 * (pa[1] + pb[1]), 0.5 * (pa[2] + pb[2])];
                            if !has_nav_floor(&mid, mid_p, 2.0, 1.5)
                                && !g.blocked([pa[0], base_y + 1.3, pa[2]], [pb[0], base_y + 1.3, pb[2]])
                            {
                                bridge_cands.entry(key).or_default().push((h, a, b));
                            }
                        }
                    }
                }}
            }
            let step_back_node = |origin: u32, away_from: [f32; 3], dist_m: f32| -> u32 {
                let po = mid[origin as usize];
                let dx = po[0] - away_from[0];
                let dz = po[2] - away_from[2];
                let l = dx.hypot(dz);
                if l < 1e-3 { return origin; }
                let target = [po[0] + dx / l * dist_m, po[1], po[2] + dz / l * dist_m];
                let (cx, cz) = cell(target[0], target[2], 3.0);
                let co = comp[origin as usize];
                let mut best = (d3(po, target), origin);
                for gx in cx - 1..=cx + 1 { for gz in cz - 1..=cz + 1 {
                    for &n in ngrid.get(&(gx, gz)).into_iter().flatten() {
                        if comp[n as usize] != co { continue; }
                        let mn = mid[n as usize];
                        if (mn[1] - po[1]).abs() > 0.6 { continue; }
                        let d = d3(mn, target);
                        if d < best.0 { best = (d, n); }
                    }
                }}
                best.1
            };
            let mut win_cands: Vec<_> = win_cands.into_iter().collect();
            win_cands.sort_unstable_by_key(|(k, _)| *k);
            for (_, mut list) in win_cands {
                list.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
                for (_, a, b) in list.into_iter().take(3) {
                    let (pa, pb) = (mid[a as usize], mid[b as usize]);
                    // Если узлы стоят вплотную к подоконнику (`h < 3.5 м`), пробуем также отступить на 1.5 м для чистой параболы BJ.
                    let pairs: [(u32, u32); 2] = [
                        (step_back_node(a, pb, 1.5), step_back_node(b, pa, 1.5)),
                        (a, b),
                    ];
                    let mut linked = false;
                    for (ua, ub) in pairs {
                        let (pua, pub_) = (mid[ua as usize], mid[ub as usize]);
                        let ab = validate_parkour_link_ex(Some(g), pua, pub_, &physics, false, Some(2.35));
                        let ba = validate_parkour_link_ex(Some(g), pub_, pua, &physics, false, Some(2.35));
                        if ab.is_some() || ba.is_some() {
                            let d = d3(pua, pub_);
                            if let Some((plan, mid_pt)) = ab {
                                let w = plan.edge_cost(d, (pub_[1] - pua[1]).max(0.0), physics.sprint_speed);
                                adj[ua as usize].push((ub, w));
                                jump_edges.insert((ua, ub));
                                ballistic_links.insert((ua, ub), plan);
                                portals.insert((ua, ub), mid_pt);
                            }
                            if let Some((plan, mid_pt)) = ba {
                                let w = plan.edge_cost(d, (pua[1] - pub_[1]).max(0.0), physics.sprint_speed);
                                adj[ub as usize].push((ua, w));
                                jump_edges.insert((ub, ua));
                                ballistic_links.insert((ub, ua), plan);
                                portals.insert((ub, ua), mid_pt);
                            }
                            linked = true;
                            break;
                        }
                    }
                    if linked { break; }
                }
            }
            // Горизонтальные 3D-перелёты (ADR-0013): баллистическая валидация разрывов одного этажа
            // (канавы, вода, провалы навмеша, низкие перила) по `PhysicsModel` + `Capsule::AIRBORNE`.
            let mut bridge_cands: Vec<_> = bridge_cands.into_iter().collect();
            bridge_cands.sort_unstable_by_key(|(k, _)| *k);
            for (_, mut list) in bridge_cands {
                list.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
                for (_, a, b) in list.into_iter().take(2) {
                    let (pa, pb) = (mid[a as usize], mid[b as usize]);
                    let ab = validate_parkour_link_ex(Some(g), pa, pb, &physics, false, Some(2.35));
                    let ba = validate_parkour_link_ex(Some(g), pb, pa, &physics, false, Some(2.35));
                    if ab.is_some() || ba.is_some() {
                        let d = d3(pa, pb);
                        if let Some((plan, mid_pt)) = ab {
                            let w = plan.edge_cost(d, (pb[1] - pa[1]).max(0.0), physics.sprint_speed);
                            adj[a as usize].push((b, w));
                            jump_edges.insert((a, b));
                            ballistic_links.insert((a, b), plan);
                            portals.insert((a, b), mid_pt);
                        }
                        if let Some((plan, mid_pt)) = ba {
                            let w = plan.edge_cost(d, (pa[1] - pb[1]).max(0.0), physics.sprint_speed);
                            adj[b as usize].push((a, w));
                            jump_edges.insert((b, a));
                            ballistic_links.insert((b, a), plan);
                            portals.insert((b, a), mid_pt);
                        }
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
                let (pa, pb) = (world_pts[a as usize], world_pts[b as usize]);
                let d = d3(pa, pb);
                let wp = tp.local_to_world(lportal);
                if let Some((plan, _)) = validate_parkour_link(geom, pa, pb, &physics) {
                    adj[ua as usize].push((ub, plan.edge_cost(d, (pb[1] - pa[1]).max(0.0), physics.sprint_speed)));
                    jump_edges.insert((ua, ub));
                    ballistic_links.insert((ua, ub), plan);
                    portals.insert((ua, ub), wp);
                }
                if let Some((plan, _)) = validate_parkour_link(geom, pb, pa, &physics) {
                    adj[ub as usize].push((ua, plan.edge_cost(d, (pa[1] - pb[1]).max(0.0), physics.sprint_speed)));
                    jump_edges.insert((ub, ua));
                    ballistic_links.insert((ub, ua), plan);
                    portals.insert((ub, ua), wp);
                }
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
        Nav { mid, ends, adj, tris, grid, links, entity_links: entity_only, drop_links, pruned_edges: pruned_edges.get(), air_bridges, physx_surfaces, boundary: segments, comp, jump_edges, tele_edges, portals, exempt_boxes, ballistic_links }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Размеры связных компонент графа (по убыванию), для диагностики связности.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn tri_count(&self) -> usize { self.tris.len() }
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
            exempt_boxes: self.exempt_boxes.clone(),
            ballistic_links: self.ballistic_links.iter().map(|(&(a, b), &plan)| (a, b, plan)).collect(),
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
        let exempt_boxes: Vec<([f32; 3], [f32; 3])> = self.exempt_boxes.iter().copied()
            .filter(|&(elo, ehi)| in_box(elo) || in_box(ehi))
            .collect();
        let ballistic_links: Vec<(u32, u32, BallisticPlan)> = self.ballistic_links.iter()
            .filter_map(|(&(a, b), &plan)| Some((*remap.get(&a)?, *remap.get(&b)?, plan)))
            .collect();
        NavSnap {
            mid, ends, adj, tris,
            links: self.links,
            entity_links: self.entity_links,
            drop_links: self.drop_links,
            boundary, comp, jump_edges, tele_edges, portals, exempt_boxes, ballistic_links,
        }
    }

    /// Все баллистически валидированные Parkour Links `(takeoff_pos, landing_pos, plan)`.
    pub fn ballistic_links(&self) -> Vec<([f32; 3], [f32; 3], BallisticPlan)> {
        self.ballistic_links
            .iter()
            .filter_map(|(&(a, b), &plan)| {
                let pa = *self.mid.get(a as usize)?;
                let pb = *self.mid.get(b as usize)?;
                Some((pa, pb, plan))
            })
            .collect()
    }

    /// Баллистический план для направленного ребра `(from_node, to_node)`.
    pub fn ballistic_plan_for_edge(&self, from: u32, to: u32) -> Option<BallisticPlan> {
        self.ballistic_links.get(&(from, to)).copied()
    }

    /// Баллистический план для прыжкового сегмента `a -> b` по мировым координатам.
    pub fn ballistic_plan_for_segment(&self, a: [f32; 3], b: [f32; 3]) -> Option<BallisticPlan> {
        let mut best: Option<(f32, BallisticPlan)> = None;
        for (&(u, v), &plan) in &self.ballistic_links {
            let score = d3(self.mid[u as usize], a) + d3(self.mid[v as usize], b);
            if score < 3.5 && best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, plan));
            }
        }
        best.map(|(_, p)| p)
    }

    /// Список всех Off-Mesh Links (Parkour Links с `BallisticPlan` и телепорты).
    pub fn off_mesh_links(&self) -> Vec<OffMeshLink> {
        let mut out = Vec::with_capacity(self.jump_edges.len() + self.tele_edges.len());
        for &(u, v) in &self.jump_edges {
            let cost = self.adj[u as usize]
                .iter()
                .find(|&&(n, _)| n == v)
                .map_or(0.0, |&(_, w)| w);
            out.push(OffMeshLink {
                from_node: u,
                to_node: v,
                kind: OffMeshKind::Parkour,
                cost,
                portal: self.portals.get(&(u, v)).copied(),
                plan: self.ballistic_links.get(&(u, v)).copied(),
            });
        }
        for &(u, v) in &self.tele_edges {
            let cost = self.adj[u as usize]
                .iter()
                .find(|&&(n, _)| n == v)
                .map_or(2.0, |&(_, w)| w);
            out.push(OffMeshLink {
                from_node: u,
                to_node: v,
                kind: OffMeshKind::Teleport,
                cost,
                portal: None,
                plan: None,
            });
        }
        out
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
    pub fn find_pit_escape(&self, player: [f32; 3], geom: Option<&crate::physx::Geometry>) -> Option<([f32; 3], [f32; 3])> {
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
            let (c0, c1) = (cell(x0 - 0.05, z0 - 0.05, CELL), cell(x1 + 0.05, z1 + 0.05, CELL));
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
            exempt_boxes: s.exempt_boxes,
            ballistic_links: s.ballistic_links.into_iter().map(|(a, b, plan)| ((a, b), plan)).collect(),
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
        geom: Option<&crate::physx::Geometry>,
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
    #[cfg_attr(not(test), allow(dead_code))]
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

    /// Проверка непрерывности пола по навмешу + плоским швам (`<= 1.35 м`, `|dy| <= 0.18 м`) по PhysX:
    /// соединяет плоские швы между тайлами/лоскутами, но никогда не срезает через бордюры, клумбы и карнизы вне навмеша.
    pub(crate) fn walkable_geom(&self, geom: Option<&crate::physx::Geometry>, a: [f32; 3], b: [f32; 3]) -> bool {
        let Some(mut y) = self.ground(a[0], a[2], a[1]).filter(|g| (g - a[1]).abs() < MAX_DY) else { return false };
        let len = (b[0] - a[0]).hypot(b[2] - a[2]);
        let n = (len / WALK_STEP).ceil().max(1.0) as usize;
        let step_len = len / n as f32;
        let mut gap = 0.0f32;
        let mut seam_gap = 0.0f32;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let (x, z) = (a[0] + (b[0] - a[0]) * t, a[2] + (b[2] - a[2]) * t);
            if let Some(g) = self.ground(x, z, y).filter(|g| (g - y).abs() <= WALK_DY) {
                y = g;
                gap = 0.0;
                seam_gap = 0.0;
            } else {
                // Допускаем мост через шов между тайлами/лоскутами навмеша до 2.2 м, если под ним непрерывный PhysX-пол/пандус (|dy| <= 0.28 м).
                let flat_physx = geom.and_then(|gm| {
                    let top = y + 0.45;
                    let bot = y - 0.45;
                    let u = gm.raycast([x, top, z], [x, bot, z])?;
                    let py = top + (bot - top) * u;
                    ((py - y).abs() <= 0.28).then_some(py)
                });
                if let Some(py) = flat_physx {
                    seam_gap += step_len;
                    if seam_gap > 2.2 { return false; }
                    y = py;
                    gap = 0.0;
                } else {
                    gap += step_len;
                    if gap > WALK_GAP { return false; }
                }
            }
        }
        gap == 0.0 && self.ground(b[0], b[2], b[1]).is_some_and(|g| (g - y).abs() <= WALK_DY)
    }

    /// Единый предикат чистого ходового сегмента `a -> b`:
    /// непрерывный пол (`walkable_geom`), без пересечения активных `avoid`-зон (`Respawn Pit`/`BlockedZone`)
    /// и с чистой 3D-капсулой (`corridor_sweep`, с исключением `Door`/`Hatch`).
    fn segment_clear(
        &self,
        geom: Option<&crate::physx::Geometry>,
        avoid: &[[f32; 3]],
        avoid_r: f32,
        a: [f32; 3],
        b: [f32; 3],
        radius: f32,
    ) -> bool {
        if !self.walkable_geom(geom, a, b) { return false; }
        if !avoid.is_empty() && avoid_r > 0.0 {
            let r2 = avoid_r * avoid_r;
            if avoid.iter().any(|&p| segment_distance_sq(p, a, b) <= r2) {
                return false;
            }
        }
        let Some(g) = geom else { return true };
        let len = (b[0] - a[0]).hypot(b[2] - a[2]);
        if len < 0.2 || in_exempt_passage(a, b, &self.exempt_boxes) {
            return true;
        }
        g.corridor_sweep(a, b, radius.clamp(CORRIDOR_R_TIGHT, 0.75)).is_none()
    }

    /// Проверяет, что хорда `pts[i] -> pts[j]` остаётся внутри узкой трубки (`<= max_lat` по XZ, `<= 0.45 м` по Y)
    /// вдоль уже проверенного ходового пути `pts[i..=j]` (не срезает углы и не перепрыгивает ямы).
    fn chord_stays_in_tube(pts: &[[f32; 3]], i: usize, j: usize, max_lat: f32) -> bool {
        let (a, b) = (pts[i], pts[j]);
        let dx = b[0] - a[0];
        let dz = b[2] - a[2];
        let ab_xz = dx.hypot(dz);
        if ab_xz < 1e-4 { return true; }
        let (ux, uz) = (dx / ab_xz, dz / ab_xz);
        (i + 1..j).all(|m| {
            let rx = pts[m][0] - a[0];
            let rz = pts[m][2] - a[2];
            let along = rx * ux + rz * uz;
            let lat = (rx * uz - rz * ux).abs();
            let t = (along / ab_xz).clamp(0.0, 1.0);
            let expected_y = a[1] + (b[1] - a[1]) * t;
            along >= -0.35 && along <= ab_xz + 0.35 && lat <= max_lat && (pts[m][1] - expected_y).abs() <= 0.45
        })
    }

    /// Проверяет чистую хорду `pts[i] -> pts[j]`: либо полноценный `segment_clear`, либо хорда лежит
    /// строго в узкой трубке `<= 0.65 м` вдоль уже валидного ходового пути A* и чиста по 3D-капсуле PhysX
    /// (спасает от разрывов на стыках/квадах навмеша без риска срезки через ямы).
    fn chord_clear(
        &self,
        pts: &[[f32; 3]],
        i: usize,
        j: usize,
        geom: Option<&crate::physx::Geometry>,
        avoid: &[[f32; 3]],
        avoid_r: f32,
        radius: f32,
    ) -> bool {
        if !Self::flat_chord_profile(pts, i, j) { return false; }
        let (a, b) = (pts[i], pts[j]);
        if self.segment_clear(geom, avoid, avoid_r, a, b, radius) {
            return true;
        }
        // Если геометрия PhysX есть и хорда не уходит от исходного маршрута A* более чем на 0.65 м,
        // а 3D-капсула `corridor_sweep` чиста и нет `avoid`-зон — сшиваем мелкий зубец напрямую.
        let Some(g) = geom else { return false };
        if !Self::chord_stays_in_tube(pts, i, j, 0.65) { return false; }
        if !avoid.is_empty() && avoid_r > 0.0 {
            let r2 = avoid_r * avoid_r;
            if avoid.iter().any(|&p| segment_distance_sq(p, a, b) <= r2) {
                return false;
            }
        }
        let len = (b[0] - a[0]).hypot(b[2] - a[2]);
        len < 0.2
            || in_exempt_passage(a, b, &self.exempt_boxes)
            || g.corridor_sweep(a, b, radius.clamp(CORRIDOR_R_TIGHT, 0.75)).is_none()
    }

    /// Проверяет, что хорда `pts[i] -> pts[j]` не отклоняется от профиля промежуточных высот > `0.50 м` (лестницы/уступы).
    fn flat_chord_profile(pts: &[[f32; 3]], i: usize, j: usize) -> bool {
        let (a, b) = (pts[i], pts[j]);
        let ab_xz = (b[0] - a[0]).hypot(b[2] - a[2]).max(1e-4);
        (i + 1..j).all(|m| {
            let t = ((pts[m][0] - a[0]).hypot(pts[m][2] - a[2]) / ab_xz).clamp(0.0, 1.0);
            let expected_y = a[1] + (b[1] - a[1]) * t;
            (pts[m][1] - expected_y).abs() <= 0.50
        })
    }

    /// Оценивает минимальный зазор до стен на точке/отрезке по `WorldClearance` (на высотах +1.05 и +1.55 м).
    fn sample_clearance(
        p: [f32; 3],
        geom: Option<&crate::physx::Geometry>,
        clearance: Option<&crate::physx::WorldClearance>,
    ) -> f32 {
        if let Some(wc) = clearance {
            let c1 = wc.clearance([p[0], p[1] + 1.05, p[2]]);
            let c2 = wc.clearance([p[0], p[1] + 1.55, p[2]]);
            match (c1, c2) {
                (Some(a), Some(b)) => return a.min(b),
                (Some(a), None) | (None, Some(a)) => return a,
                (None, None) => {}
            }
        }
        geom.map_or(2.0, |g| g.point_distance([p[0], p[1] + 1.05, p[2]], 3.0))
    }

    /// Сдвигает точку `p` от близкой стены по градиенту `WorldClearance` / `Geometry`, оставаясь на полу `ground()`.
    fn push_away_from_wall(
        &self,
        p: [f32; 3],
        geom: Option<&crate::physx::Geometry>,
        clearance: Option<&crate::physx::WorldClearance>,
        target_clear: f32,
        max_steps: usize,
    ) -> [f32; 3] {
        let Some(g) = geom else { return p };
        let mut cur = p;
        for _ in 0..max_steps {
            let sample = [cur[0], cur[1] + 1.05, cur[2]];
            let c = Self::sample_clearance(cur, Some(g), clearance);
            if c >= target_clear { break; }
            let grad = clearance
                .and_then(|wc| wc.gradient_xz(sample))
                .unwrap_or_else(|| g.clearance_gradient_xz(sample, 3.0));
            let glen = grad[0].hypot(grad[1]);
            let cand_floor = if glen >= 0.05 {
                let step = (target_clear - c).clamp(0.15, 0.45);
                let cand = [cur[0] + grad[0] / glen * step, cur[1], cur[2] + grad[1] / glen * step];
                self.ground(cand[0], cand[2], cur[1])
                    .filter(|&y| (y - cur[1]).abs() < 0.7)
                    .map(|gy| [cand[0], gy, cand[2]])
            } else {
                // Точка лежит точно на плоскости тонкой стены (центральная разность = 0): ищем открытую сторону по полу.
                [(0.55f32, 0.0), (-0.55, 0.0), (0.0, 0.55), (0.0, -0.55), (0.45, 0.45), (-0.45, 0.45), (0.45, -0.45), (-0.45, -0.45)]
                    .into_iter()
                    .filter_map(|(dx, dz)| {
                        let gy = self.ground(cur[0] + dx, cur[2] + dz, cur[1]).filter(|&y| (y - cur[1]).abs() < 0.7)?;
                        let p = [cur[0] + dx, gy, cur[2] + dz];
                        Some((Self::sample_clearance(p, Some(g), clearance), p))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, p)| p)
            };
            let Some(cand_floor) = cand_floor else { break };
            let new_c = Self::sample_clearance(cand_floor, Some(g), clearance);
            if new_c > c + 0.02 {
                cur = cand_floor;
            } else {
                break;
            }
        }
        cur
    }

    /// Единый 3-стадийный оптимизатор маршрута (`Corridor-First`):
    /// 1. Прямое натяжение хорд (Theta*-style) с проверкой `segment_clear(0.45)`.
    /// 2. DP-спрямление по минимуму поворотов и максимальной длине прямых пролётов.
    /// 3. Инвариантное центрирование реальных углов по `WorldClearance` + удаление выродившихся коллинеарных точек.
    /// Возвращает `(оптимизированный путь, первая неразрешимая точка пробоя для 1 retry A*)`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn optimize_path(
        &self,
        raw: &Path,
        geom: Option<&crate::physx::Geometry>,
        clearance: Option<&crate::physx::WorldClearance>,
    ) -> (Path, Option<[f32; 3]>) {
        self.optimize_path_avoiding(raw, geom, clearance, &[], 0.0)
    }

    pub fn optimize_path_avoiding(
        &self,
        raw: &Path,
        geom: Option<&crate::physx::Geometry>,
        clearance: Option<&crate::physx::WorldClearance>,
        avoid: &[[f32; 3]],
        avoid_r: f32,
    ) -> (Path, Option<[f32; 3]>) {
        if raw.pts.len() <= 2 {
            return (raw.clone(), None);
        }
        let mut out_pts: Vec<[f32; 3]> = Vec::with_capacity(raw.pts.len());
        let mut out_jumps: Vec<bool> = Vec::with_capacity(raw.jumps.len());
        let mut out_free: Vec<bool> = Vec::with_capacity(raw.free.len());
        let mut unresolvable_clip: Option<[f32; 3]> = None;

        let mut i = 0usize;
        while i + 1 < raw.pts.len() {
            if raw.jumps[i] {
                if out_pts.is_empty() { out_pts.push(raw.pts[i]); }
                out_pts.push(raw.pts[i + 1]);
                out_jumps.push(true);
                out_free.push(raw.free.get(i).copied().unwrap_or(false));
                i += 1;
                continue;
            }
            let mut end = i + 1;
            while end < raw.jumps.len() && !raw.jumps[end] {
                end += 1;
            }
            let run = &raw.pts[i..=end];
            let (opt_run, run_clip) = self.optimize_walking_run(run, geom, clearance, avoid, avoid_r);
            if unresolvable_clip.is_none() {
                unresolvable_clip = run_clip;
            }
            for (k, &pt) in opt_run.iter().enumerate() {
                if k == 0 {
                    if out_pts.is_empty() { out_pts.push(pt); }
                } else {
                    out_pts.push(pt);
                    out_jumps.push(false);
                    out_free.push(false);
                }
            }
            i = end;
        }
        (Path { pts: out_pts, jumps: out_jumps, free: out_free }, unresolvable_clip)
    }

    fn optimize_walking_run(
        &self,
        run: &[[f32; 3]],
        geom: Option<&crate::physx::Geometry>,
        clearance: Option<&crate::physx::WorldClearance>,
        avoid: &[[f32; 3]],
        avoid_r: f32,
    ) -> (Vec<[f32; 3]>, Option<[f32; 3]>) {
        if run.len() < 2 {
            return (run.to_vec(), None);
        }
        let first_physx_clip = |pts: &[[f32; 3]]| -> Option<[f32; 3]> {
            let g = geom?;
            pts.windows(2).find_map(|w| {
                let h = (w[1][0] - w[0][0]).hypot(w[1][2] - w[0][2]);
                (h >= 0.15
                    && !in_exempt_passage(w[0], w[1], &self.exempt_boxes)
                    && g.corridor_sweep(w[0], w[1], CORRIDOR_R_TIGHT).is_some())
                    .then(|| [(w[0][0] + w[1][0]) * 0.5, (w[0][1] + w[1][1]) * 0.5, (w[0][2] + w[1][2]) * 0.5])
            })
        };
        if run.len() == 2 {
            return (run.to_vec(), first_physx_clip(run));
        }
        // Stage 1: предцентрирование внутренних узлов и прямое натяжение хорд по `segment_clear(CORRIDOR_R_OPT)`.
        let mut anchors: Vec<[f32; 3]> = run.to_vec();
        if geom.is_some() {
            for k in 1..anchors.len() - 1 {
                anchors[k] = self.push_away_from_wall(anchors[k], geom, clearance, 0.75, 2);
            }
        }
        let mut stage1: Vec<[f32; 3]> = vec![anchors[0]];
        let mut cur = 0usize;
        while cur + 1 < anchors.len() {
            let mut next = cur + 1;
            for cand in (cur + 2..anchors.len()).rev() {
                if self.chord_clear(&anchors, cur, cand, geom, avoid, avoid_r, CORRIDOR_R_OPT) {
                    next = cand;
                    break;
                }
            }
            // В узких коридорах/проёмах (локальный зазор < 0.65 м) стягиваем прямую хорду по `CORRIDOR_R_TIGHT` (0.36 м),
            // чтобы узкий проём проходился прямо, не срезая при этом широкие углы обратно к стене.
            if next == cur + 1 {
                let local_tight = (geom.is_some() || clearance.is_some())
                    && (Self::sample_clearance(anchors[cur], geom, clearance) < 0.65
                        || Self::sample_clearance(anchors[cur + 1], geom, clearance) < 0.65);
                if local_tight {
                    let lim = (cur + 16).min(anchors.len() - 1);
                    for cand in (cur + 2..=lim).rev() {
                        if self.chord_clear(&anchors, cur, cand, geom, avoid, avoid_r, CORRIDOR_R_TIGHT) {
                            next = cand;
                            break;
                        }
                    }
                }
            }
            // Если элементарный шаг цепляет стену на 0.45 м — сдвигаем конец от стены с учётом avoid.
            if next == cur + 1 && !self.segment_clear(geom, avoid, avoid_r, anchors[cur], anchors[next], CORRIDOR_R) {
                if next + 1 < anchors.len() {
                    let nudged = self.push_away_from_wall(anchors[next], geom, clearance, WALL_CLEARANCE, 3);
                    if self.segment_clear(geom, avoid, avoid_r, anchors[cur], nudged, CORRIDOR_R)
                        || self.segment_clear(geom, avoid, avoid_r, anchors[cur], nudged, CORRIDOR_R_TIGHT)
                    {
                        anchors[next] = nudged;
                    }
                }
            }
            stage1.push(anchors[next]);
            cur = next;
        }
        if stage1.len() <= 2 {
            let unres = first_physx_clip(&stage1);
            return (stage1, unres);
        }

        // Stage 2: O(m²) DP-спрямление по минимуму поворотов и максимальной длине прямых коридоров.
        let m = stage1.len();
        let mut dp = vec![f32::INFINITY; m];
        let mut parent = vec![0usize; m];
        dp[0] = 0.0;
        for j in 1..m {
            let lo = j.saturating_sub(24);
            for i in lo..j {
                if !dp[i].is_finite() { continue; }
                let clear = if j == i + 1 {
                    true
                } else {
                    self.chord_clear(&stage1, i, j, geom, avoid, avoid_r, CORRIDOR_R_OPT)
                };
                if !clear { continue; }
                let seg_len = d3(stage1[i], stage1[j]);
                let turn_cost = if i > 0 {
                    let p0 = stage1[parent[i]];
                    let p1 = stage1[i];
                    let p2 = stage1[j];
                    let (v1x, v1z) = (p1[0] - p0[0], p1[2] - p0[2]);
                    let (v2x, v2z) = (p2[0] - p1[0], p2[2] - p1[2]);
                    let l1 = v1x.hypot(v1z);
                    let l2 = v2x.hypot(v2z);
                    let cos = if l1 > 1e-3 && l2 > 1e-3 {
                        ((v1x * v2x + v1z * v2z) / (l1 * l2)).clamp(-1.0, 1.0)
                    } else {
                        1.0
                    };
                    DP_CORNER_COST + (1.0 - cos) * DP_TURN_WEIGHT
                } else {
                    0.0
                };
                let narrow_pen = if geom.is_some() || clearance.is_some() {
                    let c_min = [0.25f32, 0.50, 0.75]
                        .into_iter()
                        .map(|t| {
                            let p = [
                                stage1[i][0] + (stage1[j][0] - stage1[i][0]) * t,
                                stage1[i][1] + (stage1[j][1] - stage1[i][1]) * t,
                                stage1[i][2] + (stage1[j][2] - stage1[i][2]) * t,
                            ];
                            Self::sample_clearance(p, geom, clearance)
                        })
                        .fold(f32::INFINITY, f32::min);
                    if c_min < 1.0 { (1.0 - c_min) * 4.0 } else { 0.0 }
                } else {
                    0.0
                };
                let cand_cost = dp[i] + seg_len + turn_cost + narrow_pen;
                if cand_cost < dp[j] {
                    dp[j] = cand_cost;
                    parent[j] = i;
                }
            }
        }
        let mut pts = Vec::new();
        let mut k = m - 1;
        while k > 0 {
            pts.push(stage1[k]);
            k = parent[k];
        }
        pts.push(stage1[0]);
        pts.reverse();

        // Stage 3: инвариантное центрирование реальных углов по WorldClearance + финальная чистка коллинеарных (< 10°).
        if let Some(g) = geom {
            for idx in 1..pts.len().saturating_sub(1) {
                let prev = pts[idx - 1];
                let next = pts[idx + 1];
                let orig_clear_std = self.segment_clear(Some(g), avoid, avoid_r, prev, pts[idx], CORRIDOR_R)
                    && self.segment_clear(Some(g), avoid, avoid_r, pts[idx], next, CORRIDOR_R);
                let orig_clear_tight = orig_clear_std
                    || (self.segment_clear(Some(g), avoid, avoid_r, prev, pts[idx], CORRIDOR_R_TIGHT)
                        && self.segment_clear(Some(g), avoid, avoid_r, pts[idx], next, CORRIDOR_R_TIGHT));
                let req_r = if orig_clear_std { CORRIDOR_R } else { CORRIDOR_R_TIGHT };
                let mut cur_pt = pts[idx];
                let mut best_clear_pt = None;
                for _ in 0..4 {
                    let sample = [cur_pt[0], cur_pt[1] + 1.05, cur_pt[2]];
                    let c = Self::sample_clearance(cur_pt, Some(g), clearance);
                    if c >= WALL_CLEARANCE && (orig_clear_tight || best_clear_pt.is_some()) { break; }
                    let grad = clearance
                        .and_then(|wc| wc.gradient_xz(sample))
                        .unwrap_or_else(|| g.clearance_gradient_xz(sample, 3.0));
                    let glen = grad[0].hypot(grad[1]);
                    if glen < 0.05 { break; }
                    let step = (WALL_CLEARANCE - c).clamp(0.18, 0.45);
                    let cand = [cur_pt[0] + grad[0] / glen * step, cur_pt[1], cur_pt[2] + grad[1] / glen * step];
                    let Some(gy) = self.ground(cand[0], cand[2], cur_pt[1]).filter(|&y| (y - cur_pt[1]).abs() < 0.8) else { break };
                    let cand_floor = [cand[0], gy, cand[2]];
                    let new_c = Self::sample_clearance(cand_floor, Some(g), clearance);
                    if new_c <= c + 0.02 { break; }
                    cur_pt = cand_floor;
                    if self.segment_clear(Some(g), avoid, avoid_r, prev, cand_floor, req_r)
                        && self.segment_clear(Some(g), avoid, avoid_r, cand_floor, next, req_r)
                    {
                        best_clear_pt = Some(cand_floor);
                    }
                }
                if let Some(good) = best_clear_pt {
                    pts[idx] = good;
                }
            }
        }

        // Финальный проход после центрирования углов: протягиваем длинные чистые хорды (до 12 узлов вперёд)
        // без нарушения профиля высот, убирая лишние промежуточные зубцы на прямых коридорах.
        if pts.len() > 2 {
            let mut clean = vec![pts[0]];
            let mut cur = 0usize;
            while cur + 1 < pts.len() {
                let mut next = cur + 1;
                let lim = (cur + 12).min(pts.len() - 1);
                for cand in (cur + 2..=lim).rev() {
                    let a = pts[cur];
                    let c = pts[cand];
                    let short_jog = cand == cur + 2
                        && ((pts[cur + 1][0] - a[0]).hypot(pts[cur + 1][2] - a[2]) < 1.8
                            || (c[0] - pts[cur + 1][0]).hypot(c[2] - pts[cur + 1][2]) < 1.8);
                    // После центрирования углов Stage 3 сшиваем только при полном зазоре `CORRIDOR_R_WIDE` (0.68 м),
                    // чтобы не стянуть отцентрированный угол обратно в косяк стены!
                    let req_r = if short_jog { 0.55 } else { CORRIDOR_R_WIDE };
                    if self.chord_clear(&pts, cur, cand, geom, avoid, avoid_r, req_r) {
                        next = cand;
                        break;
                    }
                }
                clean.push(pts[next]);
                cur = next;
            }
            pts = clean;
        }
        let unresolvable = first_physx_clip(&pts);
        (pts, unresolvable)
    }

    /// Проверяет все ходовые сегменты маршрута приподнятой капсулой (`corridor_sweep`, r=0.36, y=+0.35..+1.68 м)
    /// против `Static World Collision` с учётом `Door`/`Hatch` исключений. Диагностика для `wf-dev route --audit`.
    pub fn audit_corridor_clips_ex(
        geom: &crate::physx::Geometry,
        pts: &[[f32; 3]],
        jumps: &[bool],
        exempt_boxes: &[([f32; 3], [f32; 3])],
    ) -> Vec<(usize, f32, [f32; 3])> {
        let mut clips = Vec::new();
        for i in 0..jumps.len().min(pts.len().saturating_sub(1)) {
            if jumps[i] { continue; }
            let (a, b) = (pts[i], pts[i + 1]);
            let h = (b[0] - a[0]).hypot(b[2] - a[2]);
            if h < 0.15 || ((b[1] - a[1]).abs() > 2.2 && h < 2.5) { continue; }
            if in_exempt_passage(a, b, exempt_boxes) { continue; }
            if let Some(t) = geom.corridor_sweep(a, b, CORRIDOR_R_TIGHT) {
                let hit = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
                clips.push((i, t, hit));
            }
        }
        clips
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn audit_corridor_clips(
        geom: &crate::physx::Geometry,
        pts: &[[f32; 3]],
        jumps: &[bool],
    ) -> Vec<(usize, f32, [f32; 3])> {
        Self::audit_corridor_clips_ex(geom, pts, jumps, &[])
    }

    pub fn exempt_boxes(&self) -> &[([f32; 3], [f32; 3])] {
        &self.exempt_boxes
    }

    /// Проверяет, есть ли рядом с точкой `p` легитимный телепорт (`LinkKind::Teleport`),
    /// чтобы авто-детектор `Respawn Pit` не путал телепорты миссии с падением в яму респауна.
    #[allow(dead_code)]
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
    pub fn nearest_debug(&self, p: [f32; 3]) -> Option<(f32, f32, bool)> {
        self.tris.iter().map(|t| {
            let c = [0, 1, 2].map(|k| (t.v[0][k] + t.v[1][k] + t.v[2][k]) / 3.0);
            ((c[0] - p[0]).hypot(c[2] - p[2]), c[1] - p[1], inside(p, &t.v))
        }).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Диагностика: для части `tri` ближайшие другие крупные части (горизонталь, перепад высоты `свой − чужой`, 3D).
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

    pub fn component_size(&self, tri: u32) -> usize { let c = self.component(tri); self.comp.iter().filter(|&&x| x == c).count() }

    /// Номер компоненты связности треугольника: путь между двумя точками есть, только если номера равны.
    pub fn component(&self, tri: u32) -> u32 { self.comp[self.tris[tri as usize].nodes[0] as usize] }

    /// Дейкстра от точки `pt`, лежащей в треугольнике `tri`; расстояния до всех узлов.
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
        self.search_avoiding_portal_ex(tri, pt, avoid, radius, penalty, exit_portal_y, tile_box, None, None)
    }

    /// Расширенный поиск по графу: добавляет штраф за близость к стенам из `WorldClearance` (на высотах `+1.05` и `+1.55 м`)
    /// и включает допустимый A* по 3D-эвристике до `goal_hint`, когда на уровне нет телепортов (`tele_edges.is_empty()`).
    #[allow(clippy::too_many_arguments)]
    pub fn search_avoiding_portal_ex(
        &self,
        tri: u32,
        pt: [f32; 3],
        avoid: &[[f32; 3]],
        radius: f32,
        penalty: f32,
        exit_portal_y: Option<f32>,
        tile_box: Option<([f32; 3], [f32; 3])>,
        clearance: Option<&crate::physx::WorldClearance>,
        goal_hint: Option<(u32, [f32; 3])>,
    ) -> Search {
        let n = self.mid.len();
        let (mut dist, mut parent) = (vec![f32::INFINITY; n], vec![NONE; n]);
        let mut heap = BinaryHeap::new();
        let valid_goal = goal_hint.filter(|&(gt, _)| (gt as usize) < self.tris.len());
        let use_astar = valid_goal.is_some() && self.tele_edges.is_empty();
        let goal_pt = valid_goal.map_or([0.0; 3], |(_, p)| p);
        let goal_nodes = valid_goal.map(|(gt, _)| self.tris[gt as usize].nodes);
        let heur = |node: u32| -> f32 {
            if use_astar { d3(self.mid[node as usize], goal_pt) } else { 0.0 }
        };
        let mut best_goal = f32::INFINITY;
        let start_nodes = self.tris[tri as usize].nodes;
        for &node in &start_nodes {
            let d = d3(pt, self.mid[node as usize]);
            dist[node as usize] = d;
            let h = heur(node);
            if use_astar && goal_nodes.is_some_and(|gn| gn.contains(&node)) {
                best_goal = best_goal.min(d + h);
            }
            heap.push(Reverse(((d + h).to_bits(), node)));
        }
        let r2 = radius * radius;
        let penalized = |a: [f32; 3], node: u32| -> bool {
            if avoid.is_empty() { return false; }
            let b = self.mid[node as usize];
            let is_start = start_nodes.contains(&node);
            avoid.iter().any(|&p| {
                segment_distance_sq(p, a, b) <= r2
                    && (!is_start || d3(b, p) <= d3(a, p) + 0.15)
            })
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
        let clearance_pen = |a: [f32; 3], b: [f32; 3]| -> f32 {
            let Some(wc) = clearance else { return 0.0 };
            let m = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5];
            let c = [a, m, b]
                .into_iter()
                .map(|p| Self::sample_clearance(p, None, Some(wc)))
                .fold(f32::MAX, f32::min);
            if !c.is_finite() || c >= 1.5 {
                0.0
            } else if c >= 0.45 {
                ((1.5 - c) / 1.05).powi(2) * 4.5
            } else {
                14.0
            }
        };
        while let Some(Reverse((bits, u))) = heap.pop() {
            let f = f32::from_bits(bits);
            let hu = heur(u);
            let d = dist[u as usize];
            if f > d + hu + 1e-4 { continue; }
            if use_astar && f > best_goal + 1e-4 { break; }
            let mu = self.mid[u as usize];
            let u_scoped = exit_portal_y.is_some() && in_scope(mu);
            for &(v, w) in &self.adj[u as usize] {
                let mv = self.mid[v as usize];
                let is_jump = self.jump_edges.contains(&(u, v));
                let is_tele = self.tele_edges.contains(&(u, v));
                let extra = if penalized(mu, v) { penalty } else { 0.0 }
                    + if !is_jump && !is_tele { clearance_pen(mu, mv) } else { 0.0 };
                let floor_adj = if let (true, Some(py)) = (u_scoped, exit_portal_y) {
                    if is_jump && mu[1] - mv[1] >= 1.4 {
                        if py < mu[1] - 1.5 { -2.0 } else { 12.0 }
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                // В режиме A* удерживаем базовый вес >= d3(mu, mv), чтобы эвристика оставалась допустимой.
                let base_w = if use_astar {
                    (w + floor_adj).max(d3(mu, mv))
                } else {
                    (w + floor_adj).max(0.2)
                };
                let nd = d + base_w + extra;
                if nd < dist[v as usize] {
                    dist[v as usize] = nd;
                    parent[v as usize] = u;
                    let hv = heur(v);
                    if use_astar && goal_nodes.is_some_and(|gn| gn.contains(&v)) {
                        best_goal = best_goal.min(nd + hv);
                    }
                    heap.push(Reverse(((nd + hv).to_bits(), v)));
                }
            }
        }
        Search { dist, parent, tri, pt, avoid: avoid.to_vec(), avoid_r: radius }
    }

    /// Длина пути от источника поиска до точки в треугольнике `tri` и конечный узел (NONE = тот же треугольник).
    pub fn cost(&self, s: &Search, tri: u32, pt: [f32; 3]) -> Option<(f32, u32)> {
        if tri == s.tri { return Some((d3(s.pt, pt), NONE)); }
        self.tris[tri as usize].nodes.iter()
            .map(|&n| (s.dist[n as usize] + d3(self.mid[n as usize], pt), n))
            .filter(|(d, _)| d.is_finite()).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Сырая цепочка узлов A* от источника до `pt` с разделением ходовых и прыжковых участков.
    pub fn path_raw(&self, s: &Search, end: u32, pt: [f32; 3]) -> Path {
        let mut chain = Vec::new();
        let mut cur = end;
        while cur != NONE { chain.push(cur); cur = s.parent[cur as usize]; }
        chain.reverse();
        if chain.is_empty() { return Path { pts: vec![s.pt, pt], jumps: vec![false], free: vec![false] }; }
        let mut pts = vec![s.pt];
        let mut jumps = Vec::new();
        let mut free = Vec::new();
        for (i, &n) in chain.iter().enumerate() {
            let e = i.checked_sub(1).map(|k| (chain[k], n));
            let (jump, tele) = (
                e.is_some_and(|e| self.jump_edges.contains(&e)),
                e.is_some_and(|e| self.tele_edges.contains(&e)),
            );
            let m = self.mid[n as usize];
            if d3(*pts.last().unwrap(), m) > 0.05 || jump || tele {
                pts.push(m);
                jumps.push(jump || tele);
                free.push(tele);
            }
        }
        if d3(*pts.last().unwrap(), pt) > 0.05 {
            pts.push(pt);
            jumps.push(false);
            free.push(false);
        }
        if pts.len() < 2 {
            return Path { pts: vec![s.pt, pt], jumps: vec![false], free: vec![false] };
        }
        Path { pts, jumps, free }
    }

    /// Оптимизированный путь по навмешу (без PhysX-геометрии; для полных проверок вызывайте `optimize_path_avoiding`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn path(&self, s: &Search, end: u32, pt: [f32; 3]) -> Path {
        let raw = self.path_raw(s, end, pt);
        self.optimize_path_avoiding(&raw, None, None, &s.avoid, s.avoid_r).0
    }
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
        // Г-образный коридор: ширина 2 м, поворот на 90°. Натянутый путь огибает внутренний угол с капсульным отступом.
        let nav = Nav::build(&[room(0.0, 0.0, 10, 2), room(8.0, 2.0, 2, 8)]);
        let (a, b) = ([0.5, 0.0, 0.5], [9.5, 0.0, 9.5]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let s = nav.search(ta, a);
        let (graph_cost, end) = nav.cost(&s, tb, b).unwrap();
        let p = nav.path(&s, end, b);
        assert!(p.length() <= graph_cost + 1e-3, "натянутый {} против графа {}", p.length(), graph_cost);
        assert!(p.length() >= d3(a, b) - 1e-3);
        assert!(p.pts.len() <= 6, "лишние изгибы: {:?}", p.pts);
        assert!(p.pts.iter().any(|c| {
            let d = (c[0] - 8.0).hypot(c[2] - 2.0);
            d > 0.2 && d < 0.75
        }), "нет поворота с капсульным отступом у внутреннего угла (8,2): {:?}", p.pts);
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
        let raw = nav.path_raw(&s, end, b);
        let (p, _) = nav.optimize_path(&raw, None, None);
        assert!(p.pts.iter().any(|p| p[2] < 2.7) && p.pts.first() == Some(&a) && p.pts.last() == Some(&b), "выпрямление срезало стену: {:?}", p.pts);
    }

    #[test]
    fn optimize_path_straightens_open_floor_and_keeps_corners_and_jumps() {
        let open = Nav::build(&[room(0.0, 0.0, 12, 6)]);
        let (a, b) = ([0.5, 0.0, 0.5], [11.5, 0.0, 5.5]);
        let p = walk(&open, a, b).unwrap();
        assert_eq!(p.pts, vec![a, b], "в открытом зале остаётся прямая");
        assert!((p.length() - d3(a, b)).abs() < 1e-3);
        // Г-образный коридор: минимум поворотов (1 реальный угол), без ступенек.
        let l = Nav::build(&[room(0.0, 0.0, 10, 2), room(8.0, 2.0, 2, 8)]);
        let p = walk(&l, [0.5, 0.0, 0.5], [9.5, 0.0, 9.5]).unwrap();
        assert_eq!(p.pts.len(), 3, "{:?}", p.pts);
        // Прыжок остаётся отдельным отрезком, ходьба вокруг него выпрямляется.
        let q = |x: f32, z: f32| [x, 0.0, z];
        let raw = Path { pts: vec![q(1.0, 1.0), q(3.0, 4.0), q(5.0, 1.0), q(6.0, 1.0), q(8.0, 4.0), q(11.0, 1.0)],
            jumps: vec![false, false, true, false, false], free: vec![false; 5] };
        let (p, clip) = open.optimize_path(&raw, None, None);
        assert!(clip.is_none());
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
    fn optimize_path_collapses_gentle_arc_into_straight_line() {
        let nav = Nav::build(&[room(0.0, 0.0, 20, 12)]);
        // Плавная дуга через каждые 2 м до (10,0,1), затем поворот к (10,0,10): на открытом полу DP сжимает всё в прямую.
        let raw = Path {
            pts: vec![[0.5, 0.0, 0.5], [2.5, 0.0, 0.6], [4.5, 0.0, 0.8], [6.5, 0.0, 1.0], [10.0, 0.0, 1.0], [10.0, 0.0, 10.0]],
            jumps: vec![false; 5],
            free: vec![false; 5],
        };
        let (p, clip) = nav.optimize_path(&raw, None, None);
        assert!(clip.is_none());
        assert_eq!(p.pts.len(), 2, "на открытом полу без стен должна остаться прямая: {:?}", p.pts);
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
        let wall = crate::physx::Geometry::from_tris(vec![
            [[0.0, 6.0, 9.0], [8.0, 6.0, 9.0], [8.0, 10.0, 9.0]],
            [[0.0, 6.0, 9.0], [8.0, 10.0, 9.0], [0.0, 10.0, 9.0]],
        ]);
        let (_, exit_snap) = nav2.nearest_in_clear([4.0, 8.5, 11.5], comp, None, 30.0, Some(&wall), true).unwrap();
        assert!((exit_snap[1] - 7.0).abs() < 0.5, "маркер эвакуации за перегородкой должен привязаться к своему этажу: {exit_snap:?}");

        // Г-образный спуск с балкона: плита верхнего пола режет прямую диагональ, но шаг с края + падение открыты.
        let balcony_slab = crate::physx::Geometry::from_tris(vec![
            [[0.0, 6.0, 0.0], [8.0, 6.0, 0.0], [8.0, 6.0, 8.2]],
            [[0.0, 6.0, 0.0], [8.0, 6.0, 8.2], [0.0, 6.0, 8.2]],
        ]);
        let phys = crate::physics::PhysicsModel::default();
        assert!(validate_parkour_link(Some(&balcony_slab), [4.0, 6.0, 7.8], [4.0, 0.0, 8.8], &phys).is_some(), "открытый край балкона должен соединяться");
        // Сплошной потолок, полностью закрывающий оба этажа: связь должна быть отклонена.
        let sealed_ceiling = crate::physx::Geometry::from_tris(vec![
            [[0.0, 3.0, 0.0], [12.0, 3.0, 0.0], [12.0, 3.0, 16.0]],
            [[0.0, 3.0, 0.0], [12.0, 3.0, 16.0], [0.0, 3.0, 16.0]],
        ]);
        assert!(validate_parkour_link(Some(&sealed_ceiling), [4.0, 6.0, 7.8], [4.0, 0.0, 8.8], &phys).is_none(), "сплошное перекрытие должно отсекаться");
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
    fn optimize_path_routes_cleanly_around_pillar_with_zero_wall_clips() {
        let nav = Nav::build(&[room(-3.0, 0.0, 6, 10)]);
        let geom = crate::physx::Geometry::from_tris(vec![
            [[-0.3, 0.0, 5.0], [0.3, 0.0, 5.0], [0.3, 2.5, 5.0]],
            [[-0.3, 0.0, 5.0], [0.3, 2.5, 5.0], [-0.3, 2.5, 5.0]],
        ]);
        // Сырая ломаная обходит колонну по навмешу, optimize_path сохраняет обход с 0 пробоев.
        let raw = Path {
            pts: vec![[0.0, 0.0, 1.0], [1.2, 0.0, 3.0], [1.2, 0.0, 5.0], [1.2, 0.0, 7.0], [0.0, 0.0, 9.0]],
            jumps: vec![false; 4],
            free: vec![false; 4],
        };
        let (opt, clip) = nav.optimize_path(&raw, Some(&geom), None);
        assert!(clip.is_none());
        assert_eq!(Nav::audit_corridor_clips(&geom, &opt.pts, &opt.jumps).len(), 0);
        assert!(opt.pts.len() <= 3, "лишние промежуточные точки вокруг колонны должны схлопнуться: {:?}", opt.pts);
        assert_eq!(opt.pts.last(), raw.pts.last());
    }

    #[test]
    fn optimize_path_centers_wall_hugging_corner_invariantly() {
        let nav = Nav::build(&[room(-1.5, 0.0, 3, 10)]);
        let wall = |x: f32| vec![
            [[x, 0.0, 0.0], [x, 0.0, 10.0], [x, 3.0, 10.0]],
            [[x, 0.0, 0.0], [x, 3.0, 10.0], [x, 3.0, 0.0]],
        ];
        let mut tris = Vec::new();
        tris.extend(wall(-1.5));
        tris.extend(wall(1.5));
        let geom = crate::physx::Geometry::from_tris(tris);
        let raw = Path {
            pts: vec![[0.0, 0.0, 0.5], [1.15, 0.0, 5.0], [0.0, 0.0, 9.5]],
            jumps: vec![false, false],
            free: vec![false, false],
        };
        let (opt, clip) = nav.optimize_path(&raw, Some(&geom), None);
        assert!(clip.is_none());
        // В прямом коридоре 3 м без препятствий DP выпрямляет путь в 2 точки точно по центру (x=0)!
        assert_eq!(opt.pts.len(), 2, "прямой коридор должен выпрямиться в 2 точки по центру: {:?}", opt.pts);
        assert_eq!(Nav::audit_corridor_clips(&geom, &opt.pts, &opt.jumps).len(), 0);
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
        let railing = crate::physx::Geometry::from_tris(vec![
            [[0.0, 4.5, 8.5], [8.0, 4.5, 8.5], [8.0, 5.45, 8.5]],
            [[0.0, 4.5, 8.5], [8.0, 5.45, 8.5], [0.0, 5.45, 8.5]],
        ]);
        let nav_ok = Nav::build_linked_geom(&[bot, balcony], &[], Some(&railing));
        let up = route(&nav_ok, [4.0, 0.0, 5.0], [4.0, 4.5, 11.0]);
        assert!(up.is_some(), "balcony climb over 0.95m railing must succeed");

        // Сплошной потолок на y=3.0 перекрывает подъём на балкон — связь не должна строиться.
        let bot2 = room(0.0, 0.0, 8, 8);
        let balcony2 = lift(room(0.0, 8.6, 8, 8), 4.5);
        let overhang = crate::physx::Geometry::from_tris(vec![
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
        let g_open = crate::physx::Geometry::from_tris(open_wall.clone());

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
        let g_glass = crate::physx::Geometry::from_tris(glass_wall);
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
        let wall = crate::physx::Geometry::from_tris(quad_z(-1.0, 9.0, 0.0, 3.0, 6.4));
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
        let barrier = crate::physx::Geometry::from_tris(quad_z(-1.0, 9.0, 5.0, 7.5, 6.3));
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
        let floor_slab = crate::physx::Geometry::from_tris(vec![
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

    #[test]
    fn clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path() {
        // Два параллельных коридора равной длины от x=0 до x=12:
        // нижний (z=0..2) сжат стенами (зазор < 0.45 м), верхний (z=6..8) открытый (зазор >= 1.2 м).
        let nav = Nav::build(&[
            room(0.0, 0.0, 12, 2),
            room(0.0, 2.0, 2, 4),
            room(10.0, 2.0, 2, 4),
            room(0.0, 6.0, 12, 2),
        ]);
        let quad_z = |x0: f32, x1: f32, z: f32| vec![
            [[x0, 0.0, z], [x1, 0.0, z], [x1, 3.0, z]],
            [[x0, 0.0, z], [x1, 3.0, z], [x0, 3.0, z]],
        ];
        let mut wall_tris = Vec::new();
        wall_tris.extend(quad_z(2.0, 10.0, 0.65));
        wall_tris.extend(quad_z(2.0, 10.0, 1.35));
        let geom = crate::physx::Geometry::from_tris(wall_tris);
        let id = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        let tp = crate::TilePlacement {
            tile_id: "test_corridor".into(),
            matrix: id,
            inv_matrix: id,
            world_lo: [-1.0, -1.0, -1.0],
            world_hi: [13.0, 4.0, 9.0],
            verts_n: 0,
            edges_n: 0,
        };
        let mut floor_pts = Vec::new();
        for x in 1..=11 {
            floor_pts.push([x as f32, 0.0, 1.0]);
            floor_pts.push([x as f32, 0.0, 7.0]);
        }
        let cf = std::sync::Arc::new(crate::physx::ClearanceField::build_for_tile(&tp, &floor_pts, &geom));
        let wc = crate::physx::WorldClearance { tiles: vec![(tp, cf)] };

        let (a, b) = ([1.0, 0.0, 3.5], [11.0, 0.0, 3.5]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let s = nav.search_avoiding_portal_ex(ta, a, &[], 0.0, 0.0, None, None, Some(&wc), Some((tb, b)));
        let (_, end) = nav.cost(&s, tb, b).expect("clearance-weighted route");
        let p = nav.path(&s, end, b);
        assert!(p.pts.iter().any(|q| q[2] > 5.5), "clearance search must prefer wide upper corridor over tight wall-hugging lower corridor: {:?}", p.pts);
    }

    #[test]
    fn astar_matches_dijkstra_cost_and_falls_back_on_teleports() {
        // Без телепортов A* должен давать ту же оптимальную стоимость, что и полная Дейкстра.
        let nav = Nav::build(&[room(0.0, 0.0, 10, 2), room(8.0, 2.0, 2, 8)]);
        let (a, b) = ([0.5, 0.0, 0.5], [9.5, 0.0, 9.5]);
        let (ta, tb) = (nav.locate(a).unwrap(), nav.locate(b).unwrap());
        let s_dijk = nav.search_avoiding_portal_ex(ta, a, &[], 0.0, 0.0, None, None, None, None);
        let s_astar = nav.search_avoiding_portal_ex(ta, a, &[], 0.0, 0.0, None, None, None, Some((tb, b)));
        let c_dijk = nav.cost(&s_dijk, tb, b).unwrap().0;
        let c_astar = nav.cost(&s_astar, tb, b).unwrap().0;
        assert!((c_dijk - c_astar).abs() < 1e-3, "A* ({c_astar}) must match Dijkstra ({c_dijk})");

        // С телепортами A* обязан откатиться на h=0 (Дейкстра) и найти короткий путь через телепорт.
        let rooms = [room(0.0, 0.0, 4, 4), room(0.0, 44.0, 4, 4)];
        let tp = |z: f32| LinkBox { kind: LinkKind::Teleport, lo: [1.5, -0.5, z - 0.5], hi: [2.5, 0.5, z + 0.5] };
        let nav_tp = Nav::build_linked(&rooms, &[tp(3.5), tp(44.5)]);
        let (sa, sb) = ([2.0, 0.0, 2.0], [2.0, 0.0, 46.0]);
        let (tta, ttb) = (nav_tp.locate(sa).unwrap(), nav_tp.locate(sb).unwrap());
        let s_tp = nav_tp.search_avoiding_portal_ex(tta, sa, &[], 0.0, 0.0, None, None, None, Some((ttb, sb)));
        let (_, end) = nav_tp.cost(&s_tp, ttb, sb).expect("teleport path with goal_hint");
        let p_tp = nav_tp.path(&s_tp, end, sb);
        assert!(p_tp.free.iter().any(|&f| f), "must still use teleport when tele_edges is non-empty");
        assert!(p_tp.length() < 12.0, "teleport fallback must keep short path, len={}", p_tp.length());
    }

    #[test]
    fn capsule_inset_funnel_keeps_margin_off_sharp_corners() {
        // Единый Г-образный коридор шириной 4 м без искусственного LINK_GAP через угол (6, 4):
        // горизонтальная ветка x∈[0,10], z∈[0,4] и вертикальная x∈[6,10], z∈[4,14].
        let verts = vec![
            [0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [10.0, 0.0, 0.0],
            [0.0, 0.0, 4.0], [6.0, 0.0, 4.0], [10.0, 0.0, 4.0],
            [6.0, 0.0, 14.0], [10.0, 0.0, 14.0],
        ];
        let tris = [
            [0u16, 1, 4], [0, 4, 3],
            [1, 2, 5], [1, 5, 4],
            [4, 5, 7], [4, 7, 6],
        ];
        let mut owners: HashMap<(u16, u16), Vec<u16>> = HashMap::new();
        for (p, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                owners.entry((a.min(b), a.max(b))).or_default().push(p as u16);
            }
        }
        let edges = owners.into_iter().map(|((a, b), o)| [a, b, o[0], *o.get(1).unwrap_or(&0xFFFF)]).collect();
        let nav = Nav::build(&[RawMesh { verts, edges }]);
        let (a, b) = ([1.0, 0.0, 2.0], [8.0, 0.0, 12.0]);
        let p = walk(&nav, a, b).expect("L-corridor route");
        let corner = [6.0f32, 0.0, 4.0];
        let min_corner_dist = p.pts.windows(2)
            .map(|e| segment_distance_sq(corner, e[0], e[1]).sqrt())
            .fold(f32::INFINITY, f32::min);
        assert!(min_corner_dist >= 0.30, "capsule-inset funnel must keep margin off sharp wall corner (6,4), min_dist={min_corner_dist:.3}, pts={:?}", p.pts);
    }

    #[test]
    fn corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips() {
        let wall_x = |x: f32, z0: f32, z1: f32| vec![
            [[x, 0.0, z0], [x, 0.0, z1], [x, 3.0, z1]],
            [[x, 0.0, z0], [x, 3.0, z1], [x, 3.0, z0]],
        ];
        let wall_z = |z: f32, x0: f32, x1: f32| vec![
            [[x0, 0.0, z], [x1, 0.0, z], [x1, 3.0, z]],
            [[x0, 0.0, z], [x1, 3.0, z], [x0, 3.0, z]],
        ];

        // 1. L-corridor (width 4m) with real PhysX walls: <= 3 vertices, 0 wall clips, corner clearance >= 0.85m.
        let nav_l = Nav::build(&[room(0.0, 0.0, 10, 4), room(6.0, 4.0, 4, 8)]);
        let mut l_tris = Vec::new();
        l_tris.extend(wall_z(0.0, 0.0, 10.0));
        l_tris.extend(wall_z(4.0, 0.0, 6.0));
        l_tris.extend(wall_x(6.0, 4.0, 12.0));
        l_tris.extend(wall_x(10.0, 0.0, 12.0));
        let g_l = crate::physx::Geometry::from_tris(l_tris);
        let (a, b) = ([1.0, 0.0, 2.0], [8.0, 0.0, 11.0]);
        let s = nav_l.search(nav_l.locate(a).unwrap(), a);
        let (_, end) = nav_l.cost(&s, nav_l.locate(b).unwrap(), b).unwrap();
        let raw = nav_l.path_raw(&s, end, b);
        let (opt_l, clip_l) = nav_l.optimize_path(&raw, Some(&g_l), None);
        assert!(clip_l.is_none(), "clip_l={clip_l:?} opt_l={:?}", opt_l.pts);
        assert_eq!(Nav::audit_corridor_clips(&g_l, &opt_l.pts, &opt_l.jumps).len(), 0);
        assert!(opt_l.pts.len() <= 4, "L-corridor must produce <= 4 vertices, got {:?}", opt_l.pts);
        for pt in &opt_l.pts[1..opt_l.pts.len() - 1] {
            let corner_c = g_l.point_distance([pt[0], 1.05, pt[2]], 3.0);
            assert!(corner_c >= 0.85, "L-corner clearance must be >= 0.85m, got {corner_c:.2} at {pt:?}");
        }

        // 2. Narrow doorframe (1.3m opening centered at x=2.0, z=5.0) between two rooms.
        let nav_d = Nav::build(&[room(0.0, 0.0, 4, 10)]);
        let mut d_tris = Vec::new();
        d_tris.extend(wall_z(5.0, 0.0, 1.35));
        d_tris.extend(wall_z(5.0, 2.65, 4.0));
        let g_d = crate::physx::Geometry::from_tris(d_tris);
        let raw_d = Path {
            pts: vec![[2.0, 0.0, 1.0], [2.0, 0.0, 5.0], [2.0, 0.0, 9.0]],
            jumps: vec![false, false],
            free: vec![false, false],
        };
        let (opt_d, _) = nav_d.optimize_path(&raw_d, Some(&g_d), None);
        assert_eq!(Nav::audit_corridor_clips(&g_d, &opt_d.pts, &opt_d.jumps).len(), 0);
        assert_eq!(opt_d.pts.len(), 2, "straight doorway must collapse to 2 points, got {:?}", opt_d.pts);

        // 3. U-turn around thin partition wall at x=5, z=3..10: 0 wall clips and stays around the end of the wall.
        let nav_u = Nav::build(&[room(0.0, 0.0, 10, 10)]);
        let g_u = crate::physx::Geometry::from_tris(wall_x(5.0, 3.0, 10.0));
        let raw_u = Path {
            pts: vec![[2.0, 0.0, 8.0], [2.5, 0.0, 4.0], [3.0, 0.0, 1.5], [7.0, 0.0, 1.5], [7.5, 0.0, 4.0], [8.0, 0.0, 8.0]],
            jumps: vec![false; 5],
            free: vec![false; 5],
        };
        let (opt_u, clip_u) = nav_u.optimize_path(&raw_u, Some(&g_u), None);
        assert!(clip_u.is_none());
        assert_eq!(Nav::audit_corridor_clips(&g_u, &opt_u.pts, &opt_u.jumps).len(), 0);
        assert!(opt_u.pts.len() <= 4, "U-turn should keep minimal corners, got {:?}", opt_u.pts);

        // 4. S-corridor: two opposing bends collapse to <= 4 vertices with 0 clips.
        let nav_s = Nav::build(&[room(0.0, 0.0, 4, 8), room(4.0, 4.0, 4, 4), room(8.0, 4.0, 4, 8)]);
        let raw_s = Path {
            pts: vec![[2.0, 0.0, 1.0], [2.0, 0.0, 4.0], [2.0, 0.0, 6.0], [6.0, 0.0, 6.0], [10.0, 0.0, 6.0], [10.0, 0.0, 11.0]],
            jumps: vec![false; 5],
            free: vec![false; 5],
        };
        let (opt_s, clip_s) = nav_s.optimize_path(&raw_s, None, None);
        assert!(clip_s.is_none());
        assert!(opt_s.pts.len() <= 4, "S-corridor must collapse collinear steps, got {:?}", opt_s.pts);
    }

    #[test]
    fn quad_navmesh_polygons_are_triangulated_for_ground_and_straight_corridors() {
        let quad = RawMesh {
            verts: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 4.0], [0.0, 0.0, 4.0]],
            edges: vec![
                [0, 1, 0, 0xFFFF],
                [1, 2, 0, 0xFFFF],
                [2, 3, 0, 0xFFFF],
                [3, 0, 0, 0xFFFF],
            ],
        };
        let nav = Nav::build(&[quad]);
        assert_eq!(nav.tri_count(), 2, "4-vertex quad must fan-triangulate into 2 triangles");
        assert_eq!(nav.ground(5.0, 2.0, 0.0), Some(0.0), "center of quad must have valid ground");
        assert!(nav.walkable([1.0, 0.0, 2.0], [9.0, 0.0, 2.0]), "straight chord across quad must be walkable");
    }

    #[test]
    fn optimize_walking_run_preserves_058m_clearance_around_l_corner() {
        let wall_x = |x: f32, z0: f32, z1: f32| vec![
            [[x, 0.0, z0], [x, 0.0, z1], [x, 3.0, z1]],
            [[x, 0.0, z0], [x, 3.0, z1], [x, 3.0, z0]],
        ];
        let wall_z = |z: f32, x0: f32, x1: f32| vec![
            [[x0, 0.0, z], [x1, 0.0, z], [x1, 3.0, z]],
            [[x0, 0.0, z], [x1, 3.0, z], [x0, 3.0, z]],
        ];
        // Открытый зал с внутренним L-углом стены в (5.0, 5.0).
        // Прямая хорда a -> b проходит в ~0.495 м от угла (> 0.45 м, но < 0.58 м):
        // оптимизатор обязан сохранить опорную точку угла и зазор >= 0.58 м на всём сегменте.
        let nav = Nav::build(&[room(0.0, 0.0, 10, 10)]);
        let mut tris = Vec::new();
        tris.extend(wall_z(5.0, 0.0, 5.0));
        tris.extend(wall_x(5.0, 5.0, 10.0));
        let geom = crate::physx::Geometry::from_tris(tris);

        let a = [3.0, 0.0, 2.3];
        let mid = [6.2, 0.0, 3.8];
        let b = [7.7, 0.0, 7.0];
        let direct_corner_dist = segment_distance_sq([5.0, 0.0, 5.0], a, b).sqrt();
        assert!(direct_corner_dist > CORRIDOR_R && direct_corner_dist < CORRIDOR_R_OPT);

        let raw = Path {
            pts: vec![a, mid, b],
            jumps: vec![false, false],
            free: vec![false, false],
        };
        let (opt, clip) = nav.optimize_path(&raw, Some(&geom), None);
        assert!(clip.is_none(), "unexpected clip: {clip:?}");
        assert_eq!(opt.pts.len(), 3, "must not snap L-corner chord to 0.495m of wall: {:?}", opt.pts);
        for w in opt.pts.windows(2) {
            for k in 0..=8 {
                let t = k as f32 / 8.0;
                let p = [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    1.05,
                    w[0][2] + (w[1][2] - w[0][2]) * t,
                ];
                let c = geom.point_distance(p, 3.0);
                assert!(c >= CORRIDOR_R_OPT, "clearance dropped to {c:.3}m < 0.58m at {p:?}, pts={:?}", opt.pts);
            }
        }
    }

    #[test]
    fn wfn2_roundtrip_preserves_ballistic_links_and_reads_legacy_wfn1() {
        let mut nav = Nav::build(&[room(0.0, 0.0, 4, 4)]);
        let plan_a = BallisticPlan {
            maneuver: ParkourManeuver::BulletJumpDoubleJump,
            launch_yaw: 0.45,
            launch_pitch: 1.10,
            redirect_t: Some(0.32),
            flight_time_s: 1.08,
        };
        let plan_b = BallisticPlan {
            maneuver: ParkourManeuver::Drop,
            launch_yaw: -1.2,
            launch_pitch: 0.0,
            redirect_t: None,
            flight_time_s: 0.72,
        };
        nav.ballistic_links.insert((0, 1), plan_a);
        nav.ballistic_links.insert((1, 0), plan_b);
        nav.exempt_boxes.push(([0.0, 0.0, 0.0], [1.0, 2.0, 1.0]));

        let snap = nav.export_snap();
        let bytes = snap.to_bytes();
        assert_eq!(&bytes[0..4], b"WFN2");
        let decoded = NavSnap::from_bytes(&bytes).expect("WFN2 decode");
        assert_eq!(decoded.exempt_boxes, snap.exempt_boxes);
        assert_eq!(decoded.ballistic_links().len(), 2);
        let nav2 = Nav::from_snap(decoded);
        assert_eq!(nav2.ballistic_plan_for_edge(0, 1), Some(plan_a));
        assert_eq!(nav2.ballistic_plan_for_edge(1, 0), Some(plan_b));

        // Legacy WFN1 payload (contains portals block before exempt_boxes, no ballistic_links).
        let mut wfn1 = Vec::new();
        wfn1.extend_from_slice(b"WFN1");
        let pu32 = |o: &mut Vec<u8>, v: usize| o.extend_from_slice(&(v as u32).to_le_bytes());
        let pv3 = |o: &mut Vec<u8>, p: [f32; 3]| { for c in p { o.extend_from_slice(&c.to_le_bytes()); } };
        pu32(&mut wfn1, 0); pu32(&mut wfn1, 0); pu32(&mut wfn1, 0); // links, entity, drop
        pu32(&mut wfn1, 2); pv3(&mut wfn1, [0.0, 0.0, 0.0]); pv3(&mut wfn1, [2.0, 0.0, 0.0]); // mid
        pu32(&mut wfn1, 0); // ends
        pu32(&mut wfn1, 2); pu32(&mut wfn1, 0); pu32(&mut wfn1, 0); // adj
        pu32(&mut wfn1, 0); // tris
        pu32(&mut wfn1, 0); // boundary
        pu32(&mut wfn1, 2); pu32(&mut wfn1, 0); pu32(&mut wfn1, 0); // comp
        pu32(&mut wfn1, 0); // jump_edges
        pu32(&mut wfn1, 0); // tele_edges
        pu32(&mut wfn1, 1); pu32(&mut wfn1, 0); pu32(&mut wfn1, 1); pv3(&mut wfn1, [1.0, 1.5, 0.0]); // legacy portals
        pu32(&mut wfn1, 1); pv3(&mut wfn1, [0.0, 0.0, 0.0]); pv3(&mut wfn1, [2.0, 2.0, 2.0]); // exempt_boxes

        let legacy = NavSnap::from_bytes(&wfn1).expect("WFN1 backward-compatible decode");
        assert_eq!(legacy.exempt_boxes.len(), 1);
        assert!(legacy.ballistic_links().is_empty());
    }

    #[test]
    fn overhang_balcony_launches_from_open_sky_takeoff_or_routes_via_stairs() {
        let slab_y = |x0: f32, x1: f32, z0: f32, z1: f32, y: f32| vec![
            [[x0, y, z0], [x1, y, z0], [x1, y, z1]],
            [[x0, y, z0], [x1, y, z1], [x0, y, z1]],
        ];
        // Case A: Partial overhang slab at y=3.2 extends 2.5m past balcony lip (z=7.9..16.4).
        // Lower floor z=0..10 has open sky at z < 7.9 (2.5..6.5m from balcony lip z=10.4).
        let bot = room(0.0, 0.0, 10, 10);
        let balcony = lift(room(0.0, 10.4, 10, 6), 4.2);
        let partial_overhang = crate::physx::Geometry::from_tris(slab_y(-1.0, 11.0, 7.9, 17.0, 3.2));
        let nav_open = Nav::build_linked_geom(&[bot.clone(), balcony.clone()], &[], Some(&partial_overhang));

        let path = walk(&nav_open, [5.0, 0.0, 2.0], [5.0, 4.2, 13.0])
            .expect("open-sky takeoff stepped back 2.0-6.5m must climb past 2.5m overhang");
        let j_idx = path.jumps.iter().position(|&j| j).expect("climb must use ballistic Parkour Link");
        let takeoff = path.pts[j_idx];
        let landing = path.pts[j_idx + 1];
        let h_dist = (landing[0] - takeoff[0]).hypot(landing[2] - takeoff[2]);
        assert!(takeoff[2] < 7.9, "takeoff point {takeoff:?} must be outside overhang (z < 7.9)");
        assert!((2.0..=6.5).contains(&h_dist), "takeoff horizontal distance {h_dist:.2}m must be in 2.0..=6.5m");
        let plan = path.ballistic_plan(&nav_open, j_idx).expect("jump segment must carry BallisticPlan");
        assert!(plan.flight_time_s > 0.1, "flight_time_s must be positive: {plan:?}");

        // Case B: Full ceiling overhang at y=3.2 over entire lower floor + stairs at x=8..10.
        let stair = LinkBox { kind: LinkKind::Bridge, lo: [8.0, -0.5, 9.0], hi: [10.0, 5.0, 12.0] };
        let full_overhang = crate::physx::Geometry::from_tris(slab_y(-1.0, 11.0, -1.0, 17.0, 3.2));
        let nav_stairs = Nav::build_linked_geom(&[bot, balcony], &[stair], Some(&full_overhang));
        let climb_links: Vec<_> = nav_stairs
            .ballistic_links()
            .into_iter()
            .filter(|(a, b, _)| b[1] > a[1] + 1.5)
            .collect();
        assert!(climb_links.is_empty(), "fully covered overhang must prune all upward climb links: {climb_links:?}");
        let stair_path = walk(&nav_stairs, [2.0, 0.0, 2.0], [2.0, 4.2, 13.0])
            .expect("must route cleanly via stairs when overhang blocks all climbs");
        assert!(stair_path.jumps.iter().all(|&j| !j), "stair route must have zero jump segments: {:?}", stair_path.jumps);
        assert!(stair_path.pts.iter().any(|p| p[0] > 7.5), "route must pass through stairs at x=8..10: {:?}", stair_path.pts);
    }

    #[test]
    fn all_five_maneuver_chains_selected_fastest_first_and_exposed_on_nav_path_snap_and_offmesh() {
        let phys = crate::physics::PhysicsModel::default();

        // 1. Drop (downward ledge)
        let (p_drop, _) = validate_parkour_link(None, [0.0, 5.0, 0.0], [0.0, 0.0, 1.5], &phys)
            .expect("Drop must validate");
        assert_eq!(p_drop.maneuver, ParkourManeuver::Drop);

        // 2. Pure BulletJump (moderate climb/gap)
        let (p_bj, _) = validate_parkour_link(None, [0.0, 0.0, 0.0], [0.0, 2.5, 5.0], &phys)
            .expect("BulletJump must validate");
        assert_eq!(p_bj.maneuver, ParkourManeuver::BulletJump);

        // 3. BulletJump + AirRoll (wide horizontal gap beyond pure BJ reach)
        let (p_ar, _) = validate_parkour_link(None, [0.0, 0.0, 0.0], [0.0, 0.0, 19.0], &phys)
            .expect("BulletJumpAirRoll must validate wide 19m gap");
        assert_eq!(p_ar.maneuver, ParkourManeuver::BulletJumpAirRoll);

        // 4. BulletJump + DoubleJump (tall balcony > pure BJ 5.1m + mantle reach)
        let (p_dj, _) = validate_parkour_link(None, [0.0, 0.0, 0.0], [0.0, 6.0, 4.0], &phys)
            .expect("BulletJumpDoubleJump must validate 6.0m climb");
        assert_eq!(p_dj.maneuver, ParkourManeuver::BulletJumpDoubleJump);

        // 5. BulletJump + DoubleJump + AirRoll (elevated + far ledge beyond BJ+DJ horizontal reach)
        let (p_djar, _) = validate_parkour_link(None, [0.0, 0.0, 0.0], [0.0, 3.0, 20.5], &phys)
            .expect("BulletJumpDoubleJumpAirRoll must validate 3.0m high, 20.5m far ledge");
        assert_eq!(p_djar.maneuver, ParkourManeuver::BulletJumpDoubleJumpAirRoll);

        // End-to-end exposure on Nav, OffMeshLink, Path, and NavSnap.
        let bot = room(0.0, 0.0, 8, 8);
        let top = lift(room(0.0, 8.6, 8, 6), 6.0);
        let nav = Nav::build(&[bot, top]);
        assert!(!nav.ballistic_links().is_empty(), "Nav::ballistic_links must be populated");
        assert!(
            nav.off_mesh_links().iter().any(|l| l.kind == OffMeshKind::Parkour && l.plan.is_some()),
            "OffMeshLink must expose BallisticPlan"
        );
        let snap = nav.export_snap();
        assert!(!snap.ballistic_links().is_empty(), "NavSnap::ballistic_links must be populated");
        let p = walk(&nav, [4.0, 0.0, 2.0], [4.0, 6.0, 11.5]).expect("route to 6.0m balcony");
        let j_idx = p.jumps.iter().position(|&j| j).expect("must include climb jump");
        let plan = p.ballistic_plan(&nav, j_idx).expect("Path::ballistic_plan must return plan");
        assert_eq!(plan.maneuver, ParkourManeuver::BulletJumpDoubleJump);
    }

    #[test]
    fn lateral_yaw_redirect_curves_around_pillar_blocking_straight_arc() {
        let phys = crate::physics::PhysicsModel::default();
        // 1.2m-wide vertical pillar directly on the straight line between (5,0,1) and (5,0,9) at z=4.5..5.0.
        let pillar = crate::physx::Geometry::from_tris(vec![
            [[4.4, 0.0, 4.5], [5.6, 0.0, 4.5], [5.6, 8.0, 4.5]],
            [[4.4, 0.0, 4.5], [5.6, 8.0, 4.5], [4.4, 8.0, 4.5]],
            [[4.4, 0.0, 5.0], [5.6, 0.0, 5.0], [5.6, 8.0, 5.0]],
            [[4.4, 0.0, 5.0], [5.6, 8.0, 5.0], [4.4, 8.0, 5.0]],
        ]);
        let from = [5.0, 0.0, 1.0];
        let to = [5.0, 0.0, 9.0];
        let (plan, _) = validate_parkour_link(Some(&pillar), from, to, &phys)
            .expect("lateral ±yaw redirect must route around central pillar");
        let base_yaw = (to[0] - from[0]).atan2(to[2] - from[2]);
        let yaw_off = (plan.launch_yaw - base_yaw).abs();
        assert!(
            (0.20..=0.45).contains(&yaw_off),
            "expected lateral yaw offset in ±12°..±25° (0.20..0.45 rad), got {yaw_off:.3} rad"
        );
        assert!(plan.redirect_t.is_some(), "lateral offset plan must record redirect_t: {plan:?}");

        // Sampled trajectory must be physically clear of the pillar.
        let arc = crate::off_mesh::sample_ballistic_arc(from, to, plan, &phys);
        assert!(arc.len() >= 3);
        let max_x_dev = arc.iter().map(|p| (p[0] - 5.0).abs()).fold(0.0f32, f32::max);
        assert!(max_x_dev > 0.7, "arc must curve laterally around pillar, max_x_dev={max_x_dev:.2}");
    }

    #[test]
    fn disconnected_vertical_shaft_remains_reachable_and_nav_build_is_fast() {
        // Disconnected 8.0m vertical shaft: lower room y=0 (x=0..6, z=0..6), upper landing y=8.0 (x=0..6, z=6.6..12.6),
        // no stairs or LinkBoxes; shaft walls enclose the sides while center sky is open.
        let shaft_bot = room(0.0, 0.0, 6, 6);
        let shaft_top = lift(room(0.0, 6.6, 6, 6), 8.0);
        let quad_x = |x: f32, y0: f32, y1: f32, z0: f32, z1: f32| vec![
            [[x, y0, z0], [x, y0, z1], [x, y1, z1]],
            [[x, y0, z0], [x, y1, z1], [x, y1, z0]],
        ];
        let mut shaft_walls = Vec::new();
        shaft_walls.extend(quad_x(-0.5, 0.0, 10.0, 0.0, 13.0));
        shaft_walls.extend(quad_x(6.5, 0.0, 10.0, 0.0, 13.0));
        let g_shaft = crate::physx::Geometry::from_tris(shaft_walls);
        let nav_shaft = Nav::build_linked_geom(&[shaft_bot, shaft_top], &[], Some(&g_shaft));
        let up = walk(&nav_shaft, [3.0, 0.0, 3.0], [3.0, 8.0, 9.5])
            .expect("disconnected 8m vertical shaft must remain reachable");
        let j_idx = up.jumps.iter().position(|&j| j).expect("shaft climb must be a Parkour Link");
        assert!(up.ballistic_plan(&nav_shaft, j_idx).is_some(), "shaft climb must attach BallisticPlan");

        // Typical multi-level room timing benchmark (~480 tris): 12x10 lower + 12x5 balcony + 12x5 annex
        // with partial overhang, railing, and open window wall.
        let lower = room(0.0, 0.0, 12, 10);
        let upper = lift(room(0.0, 10.5, 12, 5), 4.5);
        let annex = room(0.0, -7.0, 12, 5);
        let mut tris = Vec::new();
        tris.push([[0.0, 3.2, 8.0], [6.0, 3.2, 8.0], [6.0, 3.2, 15.5]]);
        tris.push([[0.0, 3.2, 8.0], [6.0, 3.2, 15.5], [0.0, 3.2, 15.5]]);
        tris.push([[0.0, 4.5, 10.4], [12.0, 4.5, 10.4], [12.0, 5.4, 10.4]]);
        tris.push([[0.0, 4.5, 10.4], [12.0, 5.4, 10.4], [0.0, 5.4, 10.4]]);
        tris.push([[0.0, 0.0, -1.0], [12.0, 0.0, -1.0], [12.0, 1.2, -1.0]]);
        tris.push([[0.0, 0.0, -1.0], [12.0, 1.2, -1.0], [0.0, 1.2, -1.0]]);
        tris.push([[0.0, 2.8, -1.0], [12.0, 2.8, -1.0], [12.0, 4.5, -1.0]]);
        tris.push([[0.0, 2.8, -1.0], [12.0, 4.5, -1.0], [0.0, 4.5, -1.0]]);
        let g_room = crate::physx::Geometry::from_tris(tris);
        let meshes = [lower, upper, annex];

        let _warm = Nav::build_linked_geom(&meshes, &[], Some(&g_room));
        let t0 = std::time::Instant::now();
        let nav = Nav::build_linked_geom(&meshes, &[], Some(&g_room));
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        eprintln!("[bench] Nav::build_linked_geom ({} tris, {} ballistic_links): {:.2} ms", nav.tri_count(), nav.ballistic_links().len(), elapsed_ms);
        assert!(!nav.ballistic_links().is_empty());
        // Debug builds run ~10x slower than release; enforce strict < 5 ms in release and < 60 ms in debug.
        let budget_ms = if cfg!(debug_assertions) { 60.0 } else { 5.0 };
        assert!(elapsed_ms < budget_ms, "Nav::build took {elapsed_ms:.2} ms (budget < {budget_ms:.1} ms)");
    }
}

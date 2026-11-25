//! Геометрия уровня из сцены PhysX 4.1.1 процесса игры: формы коллизий (боксы, сферы, капсулы, выпуклые и
//! треугольные меши, карты высот) в мировых координатах и пересечение отрезка с ними (прямая видимость).
//!
//! Модуль самодостаточен: от процесса нужен только трейт [`Memory`] (чтение памяти) и адрес загрузки `PhysX.dll`.
//! Раскладка структур проверена на живой игре и совпадает с исходниками PhysX 4.1:
//! `PxGetPhysics` → `NpPhysics` (+0x08 массив сцен) → `NpScene` (массив актёров, ищется по содержимому) →
//! актёр (+0x28/+0x30 формы, +0x90 поза) → `NpShape` (+0x50 фильтр запросов, +0x70 локальная поза, +0x90 флаги,
//! +0x98 геометрия). Тип объекта берётся из `PxBase::mConcreteType` (+0x08), а не из vtable, поэтому от сборки
//! dll зависят только смещения полей.

#![allow(dead_code)] // переиспользуемый модуль: часть API (raycast, infos, Kind…) оверлею не нужна

use std::collections::HashMap;
use std::sync::Arc;

/// Чтение памяти процесса. `false`, если прочитать `out.len()` байт по адресу не удалось.
pub trait Memory {
    fn read(&self, addr: u64, out: &mut [u8]) -> bool;
}

/// Тип геометрии формы (`PxGeometryType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Sphere, Plane, Capsule, Box, Convex, Mesh, HeightField }

/// Что известно о форме до чтения её геометрии: по этому вызывающий решает, нужна ли форма.
#[derive(Clone, Copy, Debug)]
pub struct ShapeInfo {
    pub kind: Kind,
    /// Форма динамического актёра (двери, ящики, тела): поза снята в момент чтения и потом устаревает.
    pub dynamic: bool,
    /// `PxShapeFlags`: 1 — симуляция, 2 — запросы сцены, 4 — триггер.
    pub flags: u8,
    /// `PxFilterData` для запросов (word0..word3); word0 — маска групп, которую задаёт игра.
    pub query: [u32; 4],
}
pub const FLAG_SIMULATION: u8 = 1;
pub const FLAG_SCENE_QUERY: u8 = 2;
pub const FLAG_TRIGGER: u8 = 4;

type V = [f32; 3];

/// Треугольный меш с BVH; общий для всех форм, которые на него ссылаются.
pub struct Mesh { tris: Vec<[V; 3]>, nodes: Vec<Node> }
struct Node { lo: V, hi: V, first: u32, count: u32 } // count == 0 — внутренний узел, дети first и first + 1

/// Кэш мешей между перечитываниями: ключ — (адрес, число вершин, число треугольников) в процессе.
pub type MeshCache = HashMap<(u64, u32, u32), Arc<Mesh>>;

enum Geom {
    Sphere(f32),
    Capsule { radius: f32, half: f32 }, // ось — локальная X
    Box(V),
    Convex(Vec<[f32; 4]>), // плоскости n·x + d = 0, внутри n·x + d <= 0
    Mesh(Arc<Mesh>),
    Height { rows: usize, cols: usize, dx: f32, dz: f32, h: Vec<f32> },
}

#[derive(Clone, Copy)]
struct Iso { q: [f32; 4], p: V }

struct Shape { geom: Geom, pose: Iso, scale: Option<(V, [f32; 4])>, lo: V, hi: V, info: ShapeInfo }

/// Снимок геометрии сцены с пространственной сеткой для запросов.
pub struct Geometry { shapes: Vec<Shape>, grid: HashMap<(i32, i32), Vec<u32>>, big: Vec<u32>, pub skipped: usize }

const CELL: f32 = 8.0;
const MAX_CELLS: i64 = 4096;

// ---------- математика ----------

fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn sub(a: V, b: V) -> V { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn mul(a: V, k: f32) -> V { [a[0] * k, a[1] * k, a[2] * k] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn rot(q: [f32; 4], v: V) -> V {
    let u = [q[0], q[1], q[2]];
    let t = mul(cross(u, v), 2.0);
    add(add(v, mul(t, q[3])), cross(u, t))
}
fn conj(q: [f32; 4]) -> [f32; 4] { [-q[0], -q[1], -q[2], q[3]] }
fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
     a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
     a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
     a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2]]
}
impl Iso {
    fn apply(&self, v: V) -> V { add(rot(self.q, v), self.p) }
    fn inverse_apply(&self, v: V) -> V { rot(conj(self.q), sub(v, self.p)) }
    fn then(&self, local: &Iso) -> Iso { Iso { q: qmul(self.q, local.q), p: self.apply(local.p) } }
}
/// `PxMeshScale`: масштаб вдоль осей, повёрнутых на `r`: v' = Rᵀ·S·R·v.
fn scale_apply((s, r): (V, [f32; 4]), v: V) -> V { let w = rot(r, v); rot(conj(r), [w[0] * s[0], w[1] * s[1], w[2] * s[2]]) }
fn scale_inverse((s, r): (V, [f32; 4]), v: V) -> V { let w = rot(r, v); rot(conj(r), [w[0] / s[0], w[1] / s[1], w[2] / s[2]]) }

/// Пересечение отрезка a + t·d (t ∈ [0, 1]) с AABB: интервал t или None.
fn seg_box(a: V, d: V, lo: V, hi: V) -> Option<(f32, f32)> {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if a[k] < lo[k] || a[k] > hi[k] { return None; }
        } else {
            let (mut u, mut v) = ((lo[k] - a[k]) / d[k], (hi[k] - a[k]) / d[k]);
            if u > v { std::mem::swap(&mut u, &mut v); }
            t0 = t0.max(u); t1 = t1.min(v);
            if t0 > t1 { return None; }
        }
    }
    Some((t0, t1))
}

/// Möller–Trumbore, двусторонний; t ∈ [0, 1].
fn seg_tri(a: V, d: V, t: &[V; 3]) -> Option<f32> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 { return None; }
    let inv = 1.0 / det;
    let s = sub(a, t[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) { return None; }
    let qv = cross(s, e1);
    let v = dot(d, qv) * inv;
    if v < 0.0 || u + v > 1.0 { return None; }
    let tt = dot(e2, qv) * inv;
    (0.0..=1.0).contains(&tt).then_some(tt)
}

/// Отрезок a + t·d против отрезка оси капсулы [-half, half] по X: параметр t ближайшей точки и квадрат расстояния.
fn seg_axis(a: V, d: V, half: f32) -> (f32, f32) {
    // Минимизируем по t ∈ [0,1] и x ∈ [-half, half]: |a + t·d − (x,0,0)|². Перебор по t с подстановкой оптимального x
    // сходится за счёт выпуклости; тернарный поиск достаточно точен для проверки видимости.
    let f = |t: f32| { let p = add(a, mul(d, t)); let x = p[0].clamp(-half, half); (p[0] - x).powi(2) + p[1] * p[1] + p[2] * p[2] };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..40 { let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0); if f(m1) < f(m2) { hi = m2 } else { lo = m1 } }
    let t = (lo + hi) / 2.0;
    (t, f(t))
}

// ---------- BVH меша ----------

impl Mesh {
    pub fn new(mut tris: Vec<[V; 3]>) -> Mesh {
        let mut nodes = vec![Node { lo: [0.0; 3], hi: [0.0; 3], first: 0, count: 0 }];
        let n = tris.len();
        Self::build(&mut tris, &mut nodes, 0, 0, n);
        Mesh { tris, nodes }
    }
    fn bounds(tris: &[[V; 3]]) -> (V, V) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for t in tris { for v in t { for k in 0..3 { lo[k] = lo[k].min(v[k]); hi[k] = hi[k].max(v[k]); } } }
        (lo, hi)
    }
    fn build(tris: &mut [[V; 3]], nodes: &mut Vec<Node>, at: usize, first: usize, n: usize) {
        let (lo, hi) = Self::bounds(&tris[first..first + n]);
        nodes[at].lo = lo; nodes[at].hi = hi;
        if n <= 4 { nodes[at].first = first as u32; nodes[at].count = n as u32; return; }
        let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
        let c = |t: &[V; 3]| t[0][axis] + t[1][axis] + t[2][axis];
        tris[first..first + n].select_nth_unstable_by(n / 2, |a, b| c(a).total_cmp(&c(b)));
        let child = nodes.len();
        nodes.push(Node { lo, hi, first: 0, count: 0 });
        nodes.push(Node { lo, hi, first: 0, count: 0 });
        nodes[at].first = child as u32;
        Self::build(tris, nodes, child, first, n / 2);
        Self::build(tris, nodes, child + 1, first + n / 2, n - n / 2);
    }
    fn hit(&self, a: V, d: V, any: bool) -> Option<f32> {
        if self.tris.is_empty() { return None; }
        let (mut best, mut stack) = (None::<f32>, vec![0usize]);
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            let Some((t0, _)) = seg_box(a, d, n.lo, n.hi) else { continue };
            if best.is_some_and(|b| t0 > b) { continue; }
            if n.count == 0 { stack.push(n.first as usize); stack.push(n.first as usize + 1); continue; }
            for t in &self.tris[n.first as usize..(n.first + n.count) as usize] {
                if let Some(tt) = seg_tri(a, d, t) {
                    if any { return Some(tt); }
                    best = Some(best.map_or(tt, |b| b.min(tt)));
                }
            }
        }
        best
    }
    pub fn triangles(&self) -> usize { self.tris.len() }
}

// ---------- запросы ----------

impl Shape {
    /// Параметр t ∈ [0, 1] входа отрезка a→b в форму.
    fn hit(&self, a: V, b: V, any: bool) -> Option<f32> {
        let (mut la, mut lb) = (self.pose.inverse_apply(a), self.pose.inverse_apply(b));
        if let Some(s) = self.scale { la = scale_inverse(s, la); lb = scale_inverse(s, lb); }
        let d = sub(lb, la);
        match &self.geom {
            Geom::Box(h) => seg_box(la, d, mul(*h, -1.0), *h).map(|t| t.0),
            Geom::Sphere(r) => {
                let (dd, ad) = (dot(d, d), dot(la, d));
                let c = dot(la, la) - r * r;
                if c <= 0.0 { return Some(0.0); }
                if dd < 1e-12 { return None; }
                let disc = ad * ad - dd * c;
                if disc < 0.0 { return None; }
                let t = (-ad - disc.sqrt()) / dd;
                (0.0..=1.0).contains(&t).then_some(t)
            }
            Geom::Capsule { radius, half } => { let (t, d2) = seg_axis(la, d, *half); (d2 <= radius * radius).then_some(t) }
            Geom::Convex(planes) => {
                let (mut t0, mut t1) = (0.0f32, 1.0f32);
                for pl in planes {
                    let n = [pl[0], pl[1], pl[2]];
                    let (dist, dn) = (dot(n, la) + pl[3], dot(n, d));
                    if dn.abs() < 1e-12 { if dist > 0.0 { return None; } continue; }
                    let t = -dist / dn;
                    if dn < 0.0 { t0 = t0.max(t) } else { t1 = t1.min(t) }
                    if t0 > t1 { return None; }
                }
                Some(t0)
            }
            Geom::Mesh(m) => m.hit(la, d, any),
            Geom::Height { rows, cols, dx, dz, h } => {
                // Шаг вдоль отрезка — половина ячейки; точка ниже поверхности (билинейно) — пересечение.
                let len = d[0].hypot(d[2]);
                let steps = ((len / (dx.min(*dz) * 0.5)).ceil() as usize).clamp(1, 4096);
                let at = |r: usize, c: usize| h[r * cols + c];
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    let p = add(la, mul(d, t));
                    let (fr, fc) = (p[0] / dx, p[2] / dz);
                    if fr < 0.0 || fc < 0.0 || fr >= (*rows - 1) as f32 || fc >= (*cols - 1) as f32 { continue; }
                    let (r, c) = (fr as usize, fc as usize);
                    let (u, v) = (fr - r as f32, fc - c as f32);
                    let y = at(r, c) * (1.0 - u) * (1.0 - v) + at(r + 1, c) * u * (1.0 - v) + at(r, c + 1) * (1.0 - u) * v + at(r + 1, c + 1) * u * v;
                    if p[1] < y { return Some(t); }
                }
                None
            }
        }
    }

    fn local_bounds(&self) -> (V, V) {
        match &self.geom {
            Geom::Box(h) => (mul(*h, -1.0), *h),
            Geom::Sphere(r) => ([-r; 3], [*r; 3]),
            Geom::Capsule { radius: r, half } => ([-half - r, -r, -r], [half + r, *r, *r]),
            Geom::Convex(_) | Geom::Mesh(_) | Geom::Height { .. } => (self.lo, self.hi), // заполнены при чтении
        }
    }
}

impl Geometry {
    fn from_shapes(mut shapes: Vec<Shape>, skipped: usize) -> Geometry {
        let (mut grid, mut big) = (HashMap::<(i32, i32), Vec<u32>>::new(), Vec::new());
        for (i, s) in shapes.iter_mut().enumerate() {
            let (llo, lhi) = s.local_bounds();
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for c in 0..8 {
                let mut v = [if c & 1 == 0 { llo[0] } else { lhi[0] }, if c & 2 == 0 { llo[1] } else { lhi[1] }, if c & 4 == 0 { llo[2] } else { lhi[2] }];
                if let Some(sc) = s.scale { v = scale_apply(sc, v); }
                let w = s.pose.apply(v);
                for k in 0..3 { lo[k] = lo[k].min(w[k]); hi[k] = hi[k].max(w[k]); }
            }
            s.lo = lo; s.hi = hi;
            let (c0, c1) = (cell(lo), cell(hi));
            if (c1.0 - c0.0 + 1) as i64 * (c1.1 - c0.1 + 1) as i64 > MAX_CELLS { big.push(i as u32); continue; }
            for x in c0.0..=c1.0 { for z in c0.1..=c1.1 { grid.entry((x, z)).or_default().push(i as u32); } }
        }
        Geometry { shapes, grid, big, skipped }
    }

    fn query(&self, a: V, b: V, any: bool) -> Option<f32> {
        let (c0, c1) = (cell([a[0].min(b[0]), 0.0, a[2].min(b[2])]), cell([a[0].max(b[0]), 0.0, a[2].max(b[2])]));
        let mut cand: Vec<u32> = self.big.clone();
        let d = sub(b, a);
        for x in c0.0..=c1.0 { for z in c0.1..=c1.1 {
            // Ячейки вне полосы отрезка пропускаем: отрезок должен пересекать прямоугольник ячейки по XZ.
            let lo = [x as f32 * CELL, f32::MIN / 2.0, z as f32 * CELL];
            let hi = [lo[0] + CELL, f32::MAX / 2.0, lo[2] + CELL];
            if seg_box(a, d, lo, hi).is_none() { continue; }
            if let Some(v) = self.grid.get(&(x, z)) { cand.extend_from_slice(v); }
        }}
        cand.sort_unstable(); cand.dedup();
        let mut best: Option<f32> = None;
        for i in cand {
            let s = &self.shapes[i as usize];
            let Some((t0, _)) = seg_box(a, d, s.lo, s.hi) else { continue };
            if best.is_some_and(|bb| t0 > bb) { continue; }
            if let Some(t) = s.hit(a, b, any) {
                if any { return Some(t); }
                best = Some(best.map_or(t, |bb| bb.min(t)));
            }
        }
        best
    }

    /// Ближайшее пересечение отрезка a→b с геометрией: доля пути t ∈ [0, 1].
    pub fn raycast(&self, a: V, b: V) -> Option<f32> { self.query(a, b, false) }
    /// Перекрыт ли отрезок a→b хоть одной формой (быстрее `raycast`: выход на первом пересечении).
    pub fn blocked(&self, a: V, b: V) -> bool { self.query(a, b, true).is_some() }
    pub fn shapes(&self) -> usize { self.shapes.len() }
    pub fn infos(&self) -> impl Iterator<Item = &ShapeInfo> { self.shapes.iter().map(|s| &s.info) }
}

fn cell(p: V) -> (i32, i32) { ((p[0] / CELL).floor() as i32, (p[2] / CELL).floor() as i32) }

// ---------- чтение из процесса ----------

const T_HEIGHTFIELD: u16 = 1;
const T_CONVEX: u16 = 2;
const T_MESH_BVH33: u16 = 3;
const T_MESH_BVH34: u16 = 4;
const T_DYNAMIC: u16 = 5;
const T_STATIC: u16 = 6;
const T_SHAPE: u16 = 7;
const MAX_SHAPES_PER_ACTOR: usize = 256;
const MAX_ACTORS: u32 = 1 << 20;
const MAX_MESH: u32 = 1 << 21;

struct Rd<'a, M: Memory>(&'a M);
impl<M: Memory> Rd<'_, M> {
    fn bytes(&self, a: u64, n: usize) -> Option<Vec<u8>> { let mut b = vec![0u8; n]; (a != 0 && self.0.read(a, &mut b)).then_some(b) }
    fn q(&self, a: u64) -> Option<u64> { self.bytes(a, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())) }
    fn u32(&self, a: u64) -> Option<u32> { self.bytes(a, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())) }
    fn u16(&self, a: u64) -> Option<u16> { self.bytes(a, 2).map(|b| u16::from_le_bytes(b.try_into().unwrap())) }
    fn f32s<const N: usize>(&self, a: u64) -> Option<[f32; N]> {
        let b = self.bytes(a, N * 4)?;
        let v: [f32; N] = std::array::from_fn(|i| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()));
        v.iter().all(|x| x.is_finite()).then_some(v)
    }
    fn iso(&self, a: u64) -> Option<Iso> { let v = self.f32s::<7>(a)?; Some(Iso { q: [v[0], v[1], v[2], v[3]], p: [v[4], v[5], v[6]] }) }
}

/// Адрес `NpPhysics`: тело экспорта `PxGetPhysics` — `mov rax, [rip+disp]; ret`.
fn np_physics<M: Memory>(r: &Rd<M>, base: u64) -> Result<u64, String> {
    let u32_at = |a: u64| r.u32(a).ok_or_else(|| format!("PhysX.dll: не прочитать {a:#x}"));
    let pe = base + u32_at(base + 0x3C)? as u64;
    let ed = base + u32_at(pe + 0x88)? as u64;
    let (n, funcs, names, ords) = (u32_at(ed + 0x18)?, base + u32_at(ed + 0x1C)? as u64, base + u32_at(ed + 0x20)? as u64, base + u32_at(ed + 0x24)? as u64);
    for i in 0..n as u64 {
        let name = r.bytes(base + u32_at(names + 4 * i)? as u64, 13).unwrap_or_default();
        if name != b"PxGetPhysics\0" { continue; }
        let ord = r.u16(ords + 2 * i).ok_or("PhysX.dll: ordinal")? as u64;
        let f = base + u32_at(funcs + 4 * ord)? as u64;
        let code = r.bytes(f, 8).ok_or("PxGetPhysics: код")?;
        if code[..3] != [0x48, 0x8B, 0x05] || code[7] != 0xC3 { return Err(format!("PxGetPhysics: неожиданный код {code:02x?}")); }
        let disp = i32::from_le_bytes(code[3..7].try_into().unwrap()) as i64;
        return r.q((f as i64 + 7 + disp) as u64).filter(|&v| v != 0).ok_or_else(|| "PhysX ещё не создан".into());
    }
    Err("PhysX.dll: нет экспорта PxGetPhysics".into())
}

/// Массив актёров сцены: `Ps::Array` {ptr, size, cap}, первые элементы которого — актёры (тип 5 или 6).
fn actor_array<M: Memory>(r: &Rd<M>, scene: u64) -> Option<(u64, u32)> {
    let b = r.bytes(scene, 0x3000)?;
    let mut best = None;
    for off in (0..b.len() - 16).step_by(8) {
        let ptr = u64::from_le_bytes(b[off..off + 8].try_into().unwrap());
        let (n, cap) = (u32::from_le_bytes(b[off + 8..off + 12].try_into().unwrap()), u32::from_le_bytes(b[off + 12..off + 16].try_into().unwrap()));
        if ptr == 0 || ptr % 8 != 0 || n == 0 || n > cap || cap > MAX_ACTORS { continue; }
        let ok = (0..n.min(8) as u64).all(|i| r.q(ptr + 8 * i).and_then(|a| r.u16(a + 8)).is_some_and(|t| t == T_STATIC || t == T_DYNAMIC));
        if ok && best.is_none_or(|(_, m)| n > m) { best = Some((ptr, n)); }
    }
    best
}

/// Адреса актёров всех сцен: по одному чтению на сцену.
fn actors<M: Memory>(r: &Rd<M>, physx_base: u64) -> Result<Vec<u64>, String> {
    let phys = np_physics(r, physx_base)?;
    let (sp, sn) = (r.q(phys + 8).ok_or("NpPhysics: сцены")?, r.u32(phys + 0x10).ok_or("NpPhysics: сцены")?);
    let mut out = Vec::new();
    for s in (0..sn.min(16) as u64).filter_map(|i| r.q(sp + 8 * i)) {
        let Some((ap, an)) = actor_array(r, s) else { continue };
        let list = r.bytes(ap, an as usize * 8).ok_or("NpScene: актёры")?;
        out.extend(list.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())));
    }
    Ok(out)
}

/// Следит за набором статических актёров (смена уровня, подгрузка комнат). Динамические (тела, обломки) в бою
/// появляются каждую секунду и на геометрию уровня не влияют, поэтому не учитываются. Проверка дешёвая:
/// список актёров читается одним блоком, тип читается только у адресов, которых раньше не было.
#[derive(Default)]
pub struct StaticWatch { types: HashMap<u64, bool>, last: Vec<u64> }
impl StaticWatch {
    /// `true`, если набор статических актёров изменился с прошлого вызова (в первый раз — всегда).
    pub fn changed(&mut self, mem: &impl Memory, physx_base: u64) -> Result<bool, String> {
        let r = Rd(mem);
        let all = actors(&r, physx_base)?;
        let alive: std::collections::HashSet<u64> = all.iter().copied().collect();
        self.types.retain(|a, _| alive.contains(a)); // освобождённый адрес может достаться актёру другого типа
        let mut statics: Vec<u64> = all.into_iter().filter(|a| *self.types.entry(*a).or_insert_with(|| r.u16(a + 8) == Some(T_STATIC))).collect();
        statics.sort_unstable();
        let changed = statics != self.last || self.last.is_empty();
        self.last = statics;
        Ok(changed)
    }
}

impl Geometry {
    /// Читает все сцены PhysX. `keep` отбирает формы до чтения их геометрии; меши берутся из `cache` или читаются и
    /// кладутся туда. Битые формы и актёры (сцена меняется во время чтения) пропускаются и считаются в `skipped`.
    pub fn read(mem: &impl Memory, physx_base: u64, keep: impl Fn(&ShapeInfo) -> bool, cache: &mut MeshCache) -> Result<Geometry, String> {
        let r = Rd(mem);
        let phys = np_physics(&r, physx_base)?;
        let (sp, sn) = (r.q(phys + 8).ok_or("NpPhysics: сцены")?, r.u32(phys + 0x10).ok_or("NpPhysics: сцены")?);
        let (mut shapes, mut skipped) = (Vec::new(), 0usize);
        for si in 0..sn.min(16) as u64 {
            let Some((ap, an)) = r.q(sp + 8 * si).and_then(|s| actor_array(&r, s)) else { continue };
            let Some(list) = r.bytes(ap, an as usize * 8) else { skipped += 1; continue };
            for c in list.chunks_exact(8) {
                let actor = u64::from_le_bytes(c.try_into().unwrap());
                match read_actor(&r, actor, &keep, cache, &mut shapes) { Some(n) => skipped += n, None => skipped += 1 }
            }
        }
        Ok(Geometry::from_shapes(shapes, skipped))
    }
}

/// Формы одного актёра; возвращает число пропущенных форм (None — битый актёр).
fn read_actor<M: Memory>(r: &Rd<M>, actor: u64, keep: &impl Fn(&ShapeInfo) -> bool, cache: &mut MeshCache, out: &mut Vec<Shape>) -> Option<usize> {
    let t = r.u16(actor + 8)?;
    if t != T_STATIC && t != T_DYNAMIC { return None; }
    let pose = r.iso(actor + 0x90)?;
    let (ptr, n) = (r.q(actor + 0x28)?, r.u16(actor + 0x30)? as usize);
    if n > MAX_SHAPES_PER_ACTOR { return None; }
    let list: Vec<u64> = if n == 1 { vec![ptr] } else {
        r.bytes(ptr, n * 8)?.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect()
    };
    let mut skipped = 0;
    for s in list { if read_shape(r, s, pose, t == T_DYNAMIC, keep, cache, out).is_none() { skipped += 1; } }
    Some(skipped)
}

fn read_shape<M: Memory>(r: &Rd<M>, s: u64, actor: Iso, dynamic: bool, keep: &impl Fn(&ShapeInfo) -> bool, cache: &mut MeshCache, out: &mut Vec<Shape>) -> Option<()> {
    let b = r.bytes(s, 0xC8)?;
    let u16_at = |o: usize| u16::from_le_bytes(b[o..o + 2].try_into().unwrap());
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let f32_at = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    if u16_at(8) != T_SHAPE { return None; }
    let kind = match u32_at(0x98) { 0 => Kind::Sphere, 1 => Kind::Plane, 2 => Kind::Capsule, 3 => Kind::Box, 4 => Kind::Convex, 5 => Kind::Mesh, 6 => Kind::HeightField, _ => return None };
    let info = ShapeInfo { kind, dynamic, flags: b[0x90], query: [u32_at(0x50), u32_at(0x54), u32_at(0x58), u32_at(0x5C)] };
    if !keep(&info) { return Some(()); }
    let local = r.iso(s + 0x70)?;
    let pose = actor.then(&local);
    let mesh_scale = || -> Option<Option<(V, [f32; 4])>> {
        let v: [f32; 7] = std::array::from_fn(|i| f32_at(0x9C + i * 4));
        if !v.iter().all(|x| x.is_finite()) || v[..3].iter().any(|s| s.abs() < 1e-6) { return None; }
        Some((v[..3] != [1.0; 3]).then_some(([v[0], v[1], v[2]], [v[3], v[4], v[5], v[6]])))
    };
    let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
    let (geom, scale) = match kind {
        Kind::Plane => return None, // бесконечная плоскость; в уровнях не встречалась
        Kind::Sphere => (Geom::Sphere(f32_at(0x9C)), None),
        Kind::Capsule => (Geom::Capsule { radius: f32_at(0x9C), half: f32_at(0xA0) }, None),
        Kind::Box => (Geom::Box([f32_at(0x9C), f32_at(0xA0), f32_at(0xA4)]), None),
        Kind::Convex => {
            let m = u64_at(0xB8);
            if r.u16(m + 8)? != T_CONVEX { return None; }
            let hb = r.bytes(m + 0x44, 12)?;
            let (nv, np) = (hb[2] as usize, hb[3] as usize);
            let polys = u64::from_le_bytes(hb[4..12].try_into().unwrap());
            let data = r.bytes(polys, np * 20 + nv * 12)?;
            let fl = |o: usize| f32::from_le_bytes(data[o..o + 4].try_into().unwrap());
            let planes: Vec<[f32; 4]> = (0..np).map(|i| std::array::from_fn(|k| fl(i * 20 + k * 4))).collect();
            (lo, hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for i in 0..nv { for k in 0..3 { let x = fl(np * 20 + i * 12 + k * 4); lo[k] = lo[k].min(x); hi[k] = hi[k].max(x); } }
            if nv == 0 || planes.is_empty() { return None; }
            (Geom::Convex(planes), mesh_scale()?)
        }
        Kind::Mesh => {
            let m = u64_at(0xC0);
            let mt = r.u16(m + 8)?;
            if mt != T_MESH_BVH33 && mt != T_MESH_BVH34 { return None; }
            let hb = r.bytes(m + 0x20, 0x40)?;
            let (nv, nt) = (u32::from_le_bytes(hb[0..4].try_into().unwrap()), u32::from_le_bytes(hb[4..8].try_into().unwrap()));
            if nv == 0 || nt == 0 || nv > MAX_MESH || nt > MAX_MESH { return None; }
            let mesh = match cache.get(&(m, nv, nt)) {
                Some(x) => x.clone(),
                None => {
                    let (vp, tp, wide) = (u64::from_le_bytes(hb[8..16].try_into().unwrap()), u64::from_le_bytes(hb[16..24].try_into().unwrap()), hb[0x3C] & 2 == 0);
                    let vb = r.bytes(vp, nv as usize * 12)?;
                    let verts: Vec<V> = vb.chunks_exact(12).map(|c| std::array::from_fn(|k| f32::from_le_bytes(c[k * 4..k * 4 + 4].try_into().unwrap()))).collect();
                    let isz = if wide { 4 } else { 2 };
                    let ib = r.bytes(tp, nt as usize * 3 * isz)?;
                    let idx = |i: usize| if wide { u32::from_le_bytes(ib[i * 4..i * 4 + 4].try_into().unwrap()) as usize } else { u16::from_le_bytes(ib[i * 2..i * 2 + 2].try_into().unwrap()) as usize };
                    let mut tris = Vec::with_capacity(nt as usize);
                    for t in 0..nt as usize {
                        let (a, b2, c) = (idx(t * 3), idx(t * 3 + 1), idx(t * 3 + 2));
                        if a.max(b2).max(c) >= verts.len() { return None; }
                        tris.push([verts[a], verts[b2], verts[c]]);
                    }
                    let x = Arc::new(Mesh::new(tris));
                    cache.insert((m, nv, nt), x.clone());
                    x
                }
            };
            (lo, hi) = (mesh.nodes[0].lo, mesh.nodes[0].hi);
            (Geom::Mesh(mesh), mesh_scale()?)
        }
        Kind::HeightField => {
            let (hf, hs, dx, dz) = (u64_at(0xA0), f32_at(0xA8), f32_at(0xAC), f32_at(0xB0));
            if r.u16(hf + 8)? != T_HEIGHTFIELD || !(dx > 0.0 && dz > 0.0 && hs.is_finite()) { return None; }
            let (rows, cols) = (r.u32(hf + 0x38)? as usize, r.u32(hf + 0x3C)? as usize);
            if rows < 2 || cols < 2 || rows * cols > MAX_MESH as usize { return None; }
            let sb = r.bytes(r.q(hf + 0x50)?, rows * cols * 4)?;
            let h: Vec<f32> = sb.chunks_exact(4).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 * hs).collect();
            let (mn, mx) = h.iter().fold((f32::MAX, f32::MIN), |(a, b2), &x| (a.min(x), b2.max(x)));
            (lo, hi) = ([0.0, mn, 0.0], [(rows - 1) as f32 * dx, mx, (cols - 1) as f32 * dz]);
            (Geom::Height { rows, cols, dx, dz, h }, None)
        }
    };
    out.push(Shape { geom, pose, scale, lo, hi, info });
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: Iso = Iso { q: [0.0, 0.0, 0.0, 1.0], p: [0.0; 3] };
    fn info(kind: Kind) -> ShapeInfo { ShapeInfo { kind, dynamic: false, flags: FLAG_SCENE_QUERY, query: [0; 4] } }
    fn shape(geom: Geom, pose: Iso, scale: Option<(V, [f32; 4])>, lo: V, hi: V, kind: Kind) -> Shape { Shape { geom, pose, scale, lo, hi, info: info(kind) } }

    #[test]
    fn segment_queries_hit_each_shape_kind_and_respect_pose_and_scale() {
        let yaw90 = [0.0, (0.5f32).sqrt(), 0.0, (0.5f32).sqrt()]; // поворот на 90° вокруг Y
        // Стена-бокс 0,2 × 3 × 4 по x = 10, повёрнутая так, что тонкая сторона идёт вдоль x.
        let wall = shape(Geom::Box([2.0, 1.5, 0.1]), Iso { q: yaw90, p: [10.0, 1.5, 0.0] }, None, [0.0; 3], [0.0; 3], Kind::Box);
        // Треугольный меш: квадрат 2×2 в плоскости x = 0 (локально), растянутый масштабом ×3 по z и сдвинутый в x = 20.
        let quad = Mesh::new(vec![[[0.0, 0.0, -1.0], [0.0, 2.0, -1.0], [0.0, 2.0, 1.0]], [[0.0, 0.0, -1.0], [0.0, 2.0, 1.0], [0.0, 0.0, 1.0]]]);
        let (qlo, qhi) = (quad.nodes[0].lo, quad.nodes[0].hi);
        let mesh = shape(Geom::Mesh(Arc::new(quad)), Iso { q: ID.q, p: [20.0, 0.0, 0.0] }, Some(([1.0, 1.0, 3.0], ID.q)), qlo, qhi, Kind::Mesh);
        // Куб-выпуклый меш со стороной 2 в x = 30.
        let cube: Vec<[f32; 4]> = vec![[1.0, 0.0, 0.0, -1.0], [-1.0, 0.0, 0.0, -1.0], [0.0, 1.0, 0.0, -1.0], [0.0, -1.0, 0.0, -1.0], [0.0, 0.0, 1.0, -1.0], [0.0, 0.0, -1.0, -1.0]];
        let convex = shape(Geom::Convex(cube), Iso { q: ID.q, p: [30.0, 1.0, 0.0] }, None, [-1.0; 3], [1.0; 3], Kind::Convex);
        let capsule = shape(Geom::Capsule { radius: 0.5, half: 1.0 }, Iso { q: ID.q, p: [40.0, 1.0, 0.0] }, None, [0.0; 3], [0.0; 3], Kind::Capsule);
        let sphere = shape(Geom::Sphere(0.5), Iso { q: ID.q, p: [50.0, 1.0, 0.0] }, None, [0.0; 3], [0.0; 3], Kind::Sphere);
        // Карта высот 3×3 с шагом 1 м и холмом 2 м в центре, начало в (60, 0, -1).
        let hill = shape(Geom::Height { rows: 3, cols: 3, dx: 1.0, dz: 1.0, h: vec![0., 0., 0., 0., 2., 0., 0., 0., 0.] },
                         Iso { q: ID.q, p: [60.0, 0.0, -1.0] }, None, [0.0, 0.0, 0.0], [2.0, 2.0, 2.0], Kind::HeightField);
        let g = Geometry::from_shapes(vec![wall, mesh, convex, capsule, sphere, hill], 0);
        let hits = |x0: f32, x1: f32, y: f32, z: f32| g.blocked([x0, y, z], [x1, y, z]);
        assert!(hits(8.0, 12.0, 1.0, 0.0) && !hits(8.0, 12.0, 4.0, 0.0) && !hits(8.0, 12.0, 1.0, 3.0), "стена");
        assert!(hits(18.0, 22.0, 1.0, 2.5) && !hits(18.0, 22.0, 1.0, 3.5), "масштаб меша по z ×3");
        assert!(hits(28.0, 32.0, 1.0, 0.5) && !hits(28.0, 32.0, 2.5, 0.0), "выпуклый куб");
        assert!(hits(38.0, 42.0, 1.4, 0.0) && !hits(38.0, 42.0, 1.6, 0.0), "капсула");
        assert!(hits(48.0, 52.0, 1.0, 0.3) && !hits(48.0, 52.0, 1.0, 0.6), "сфера");
        assert!(hits(59.5, 62.5, 1.0, 0.0) && !hits(59.5, 62.5, 2.5, 0.0), "холм карты высот");
        assert!(!hits(12.5, 17.5, 1.0, 0.0), "между формами пусто");
        let t = g.raycast([0.0, 1.0, 0.0], [100.0, 1.0, 0.0]).unwrap();
        assert!((t - 0.099).abs() < 1e-3, "ближайшее пересечение — грань стены x = 9,9: t = {t}");
    }

    #[test]
    fn mesh_bvh_finds_the_same_hits_as_brute_force() {
        // Сетка 40×40 квадратов на полу; лучи сверху вниз и наклонные.
        let mut tris = Vec::new();
        for i in 0..40 { for j in 0..40 {
            let (x, z, y) = (i as f32, j as f32, ((i * 7 + j * 3) % 5) as f32 * 0.1);
            tris.push([[x, y, z], [x + 1.0, y, z], [x + 1.0, y, z + 1.0]]);
            tris.push([[x, y, z], [x + 1.0, y, z + 1.0], [x, y, z + 1.0]]);
        }}
        let m = Mesh::new(tris.clone());
        for k in 0..200 {
            let a = [(k * 13 % 41) as f32 + 0.37, 3.0, (k * 29 % 43) as f32 + 0.21];
            let b = [(k * 17 % 39) as f32 + 0.11, -1.0 + (k % 3) as f32, (k * 7 % 37) as f32 + 0.53];
            let d = sub(b, a);
            let brute = tris.iter().filter_map(|t| seg_tri(a, d, t)).fold(None::<f32>, |acc, t| Some(acc.map_or(t, |x| x.min(t))));
            let fast = m.hit(a, d, false);
            assert_eq!(brute.is_some(), fast.is_some(), "луч {k}");
            if let (Some(x), Some(y)) = (brute, fast) { assert!((x - y).abs() < 1e-5); }
        }
    }
}

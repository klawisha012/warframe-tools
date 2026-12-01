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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use serde::{Deserialize, Serialize};

/// Чтение памяти процесса. `false`, если прочитать `out.len()` байт по адресу не удалось.
pub trait Memory {
    fn read(&self, addr: u64, out: &mut [u8]) -> bool;
}

/// Тип геометрии формы (`PxGeometryType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind { Sphere, Plane, Capsule, Box, Convex, Mesh, HeightField }

/// Что известно о форме до чтения её геометрии: по этому вызывающий решает, нужна ли форма.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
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
/// Биты маски `queryFilterData.word0`, подтверждённые на живом Void (PID 39864) для твёрдых динамических преград
/// (двери, выдвигаемые барьеры, колонны, лифты, разрушаемые решётки), в отличие от view-only `0x22` и NPC-капсул.
pub const DYN_MOVEMENT_BITS: u32 = 0x003C_0000;
/// Минимальный габарит динамического коллайдера (м): мелкие обломки < 0.35 м игнорируются.
pub const DYN_MIN_EXTENT: f32 = 0.35;

/// Классификация живого `Dynamic Obstacle` по актуальным 3D-габаритам и привязке к порталам дверей.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DynamicObstacleKind {
    PopUpBarrier,
    TallPillar,
    DoorLeaf,
    MovingPlatform,
}

/// Точная форма динамического коллайдера в локальной системе актёра (`DynamicObstacle::pose`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DynamicShape {
    Box([f32; 3]),
    Sphere(f32),
    Capsule { radius: f32, half: f32 },
    Convex { verts: Vec<[f32; 3]>, faces: Vec<Vec<u8>> },
    Aabb,
}

/// Живой динамический коллайдер в локальном слое вокруг игрока (25–30 м).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DynamicObstacle {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub kind: DynamicObstacleKind,
    #[serde(default)]
    pub pose: Option<Iso>,
    #[serde(default)]
    pub shape: Option<DynamicShape>,
}

/// Отбирает только реальные твёрдые динамические преграды окружения, отсекая view-меши, триггеры и NPC/ragdoll капсулы.
pub fn is_dynamic_obstacle(s: &ShapeInfo) -> bool {
    s.dynamic
        && s.flags & FLAG_TRIGGER == 0
        && s.flags & (FLAG_SIMULATION | FLAG_SCENE_QUERY) == (FLAG_SIMULATION | FLAG_SCENE_QUERY)
        && s.flags & 0x08 == 0
        && s.kind != Kind::Capsule
        && s.query[0] & DYN_MOVEMENT_BITS == DYN_MOVEMENT_BITS
}

/// Классифицирует динамический AABB по высоте верхней кромки относительно пола и привязке к дверному порталу.
pub fn classify_dynamic_box(lo: [f32; 3], hi: [f32; 3], floor_y: f32, near_door: bool) -> DynamicObstacleKind {
    if near_door {
        return DynamicObstacleKind::DoorLeaf;
    }
    let dx = (hi[0] - lo[0]).abs();
    let dy = (hi[1] - lo[1]).abs();
    let dz = (hi[2] - lo[2]).abs();
    if dx.max(dz) >= 2.2 && dy <= 0.65 {
        return DynamicObstacleKind::MovingPlatform;
    }
    let top_above_floor = hi[1] - floor_y.min(lo[1]);
    if top_above_floor <= 2.2 {
        DynamicObstacleKind::PopUpBarrier
    } else {
        DynamicObstacleKind::TallPillar
    }
}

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
    Convex {
        planes: Vec<[f32; 4]>, // плоскости n·x + d = 0, внутри n·x + d <= 0
        verts: Vec<[f32; 3]>,
        faces: Vec<Vec<u8>>,
    },
    Mesh(Arc<Mesh>),
    Height { rows: usize, cols: usize, dx: f32, dz: f32, h: Vec<f32>, holes: Vec<u8> },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Iso { pub q: [f32; 4], pub p: V }

#[derive(Clone, Serialize, Deserialize)]
pub(crate) enum GeomSnap {
    Sphere(f32),
    Capsule { radius: f32, half: f32 },
    Box(V),
    Convex {
        planes: Vec<[f32; 4]>,
        verts: Vec<[f32; 3]>,
        faces: Vec<Vec<u8>>,
    },
    Mesh(usize),
    Height { rows: usize, cols: usize, dx: f32, dz: f32, h: Vec<f32>, holes: Vec<u8> },
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ShapeSnap {
    pub(crate) geom: GeomSnap,
    pub(crate) pose: Iso,
    pub(crate) scale: Option<(V, [f32; 4])>,
    pub(crate) lo: V,
    pub(crate) hi: V,
    pub(crate) info: ShapeInfo,
}

/// Сериализуемый снимок PhysX-геометрии (с дедупликацией общих мешей по индексу).
#[derive(Clone, Serialize, Deserialize)]
pub struct GeometrySnap {
    pub(crate) meshes: Vec<Vec<[V; 3]>>,
    pub(crate) shapes: Vec<ShapeSnap>,
    pub(crate) skipped: usize,
}

impl GeometrySnap {
    /// Экспортирует мировые треугольники Static World Collision для 3D-визуализации (меши + AABB боксы примитивов).
    pub fn export_world_tris(&self, max_tris: usize) -> Vec<[[f32; 3]; 3]> {
        let mut out = Vec::new();
        for s in &self.shapes {
            if out.len() >= max_tris {
                break;
            }
            match &s.geom {
                GeomSnap::Mesh(idx) => {
                    if let Some(tris) = self.meshes.get(*idx) {
                        for t in tris {
                            if out.len() >= max_tris {
                                break;
                            }
                            let xform = |p: V| -> V {
                                let scaled = match s.scale {
                                    Some((sc, sq)) => {
                                        let r = rot(sq, p);
                                        let sr = [r[0] * sc[0], r[1] * sc[1], r[2] * sc[2]];
                                        rot([-sq[0], -sq[1], -sq[2], sq[3]], sr)
                                    }
                                    None => p,
                                };
                                let rp = rot(s.pose.q, scaled);
                                [rp[0] + s.pose.p[0], rp[1] + s.pose.p[1], rp[2] + s.pose.p[2]]
                            };
                            out.push([xform(t[0]), xform(t[1]), xform(t[2])]);
                        }
                    }
                }
                _ => {
                    // Для примитивов (Box/Capsule/Sphere/Convex) рисуем компактный AABB-бокс (12 треугольников).
                    let (lo, hi) = (s.lo, s.hi);
                    let c = [
                        [lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]],
                        [hi[0], hi[1], lo[2]], [lo[0], hi[1], lo[2]],
                        [lo[0], lo[1], hi[2]], [hi[0], lo[1], hi[2]],
                        [hi[0], hi[1], hi[2]], [lo[0], hi[1], hi[2]],
                    ];
                    let faces = [
                        [0, 1, 2], [0, 2, 3], [4, 6, 5], [4, 7, 6],
                        [0, 4, 5], [0, 5, 1], [2, 6, 7], [2, 7, 3],
                        [0, 3, 7], [0, 7, 4], [1, 5, 6], [1, 6, 2],
                    ];
                    for f in faces {
                        if out.len() >= max_tris { break; }
                        out.push([c[f[0]], c[f[1]], c[f[2]]]);
                    }
                }
            }
        }
        out
    }
}

impl Geometry {
    pub fn shape_count(&self) -> usize { self.shapes.len() }

    pub fn export_snap(&self) -> GeometrySnap {
        self.export_snap_filtered(|_| true)
    }

    /// Экспортирует только формы, пересекающие мировой AABB `[lo, hi]` (для компактных однотайловых дампов).
    pub fn export_snap_box(&self, lo: V, hi: V) -> GeometrySnap {
        self.export_snap_filtered(|s| {
            s.hi[0] >= lo[0] && s.lo[0] <= hi[0]
                && s.hi[1] >= lo[1] && s.lo[1] <= hi[1]
                && s.hi[2] >= lo[2] && s.lo[2] <= hi[2]
        })
    }

    fn export_snap_filtered(&self, pred: impl Fn(&Shape) -> bool) -> GeometrySnap {
        let mut mesh_ids: HashMap<usize, usize> = HashMap::new();
        let mut meshes: Vec<Vec<[V; 3]>> = Vec::new();
        let mut shapes = Vec::new();
        for s in &self.shapes {
            if !pred(s) { continue; }
            let geom = match &s.geom {
                Geom::Sphere(r) => GeomSnap::Sphere(*r),
                Geom::Capsule { radius, half } => GeomSnap::Capsule { radius: *radius, half: *half },
                Geom::Box(h) => GeomSnap::Box(*h),
                Geom::Convex { planes, verts, faces } => GeomSnap::Convex {
                    planes: planes.clone(),
                    verts: verts.clone(),
                    faces: faces.clone(),
                },
                Geom::Mesh(m) => {
                    let ptr = Arc::as_ptr(m) as usize;
                    let idx = *mesh_ids.entry(ptr).or_insert_with(|| {
                        let id = meshes.len();
                        meshes.push(m.tris.clone());
                        id
                    });
                    GeomSnap::Mesh(idx)
                }
                Geom::Height { rows, cols, dx, dz, h, holes } => GeomSnap::Height {
                    rows: *rows, cols: *cols, dx: *dx, dz: *dz, h: h.clone(), holes: holes.clone(),
                },
            };
            shapes.push(ShapeSnap { geom, pose: s.pose, scale: s.scale, lo: s.lo, hi: s.hi, info: s.info });
        }
        GeometrySnap { meshes, shapes, skipped: self.skipped }
    }

    /// Builds a movement-collision `Geometry` from a snapshot, dropping non-solid `flags=0x02` query-only volumes
    /// (`FLAG_SIMULATION == 0`) while keeping synthetic test shapes (`flags == 0`).
    pub fn from_snap_simulation(mut snap: GeometrySnap) -> Self {
        snap.shapes.retain(|s| s.info.flags == 0 || (s.info.flags & FLAG_SIMULATION) != 0);
        Self::from_snap(snap)
    }

    pub fn from_snap(snap: GeometrySnap) -> Self {
        let meshes: Vec<Arc<Mesh>> = snap.meshes.into_iter().map(|tris| Arc::new(Mesh::new(tris))).collect();
        let shapes: Vec<Shape> = snap.shapes.into_iter().map(|s| {
            let geom = match s.geom {
                GeomSnap::Sphere(r) => Geom::Sphere(r),
                GeomSnap::Capsule { radius, half } => Geom::Capsule { radius, half },
                GeomSnap::Box(h) => Geom::Box(h),
                GeomSnap::Convex { planes, verts, faces } => Geom::Convex { planes, verts, faces },
                GeomSnap::Mesh(idx) => Geom::Mesh(meshes[idx].clone()),
                GeomSnap::Height { rows, cols, dx, dz, h, holes } => Geom::Height { rows, cols, dx, dz, h, holes },
            };
            Shape { geom, pose: s.pose, scale: s.scale, lo: s.lo, hi: s.hi, info: s.info }
        }).collect();
        Self::from_shapes(shapes, snap.skipped)
    }
}

impl GeometrySnap {
    /// Компактная бинарная сериализация (`WFG2`, raw LE floats/ints — в ~10× меньше и ~30× быстрее JSON).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.shapes.len() * 80);
        out.extend_from_slice(b"WFG2");
        out.extend_from_slice(&(self.skipped as u32).to_le_bytes());
        out.extend_from_slice(&(self.meshes.len() as u32).to_le_bytes());
        for m in &self.meshes {
            out.extend_from_slice(&(m.len() as u32).to_le_bytes());
            for tri in m {
                for v in tri {
                    for c in v { out.extend_from_slice(&c.to_le_bytes()); }
                }
            }
        }
        out.extend_from_slice(&(self.shapes.len() as u32).to_le_bytes());
        for s in &self.shapes {
            match &s.geom {
                GeomSnap::Sphere(r) => { out.push(0); out.extend_from_slice(&r.to_le_bytes()); }
                GeomSnap::Capsule { radius, half } => {
                    out.push(1);
                    out.extend_from_slice(&radius.to_le_bytes());
                    out.extend_from_slice(&half.to_le_bytes());
                }
                GeomSnap::Box(h) => {
                    out.push(2);
                    for c in h { out.extend_from_slice(&c.to_le_bytes()); }
                }
                GeomSnap::Convex { planes, verts, faces } => {
                    out.push(3);
                    out.extend_from_slice(&(planes.len() as u32).to_le_bytes());
                    for pl in planes { for c in pl { out.extend_from_slice(&c.to_le_bytes()); } }
                    out.extend_from_slice(&(verts.len() as u32).to_le_bytes());
                    for v in verts { for c in v { out.extend_from_slice(&c.to_le_bytes()); } }
                    out.extend_from_slice(&(faces.len() as u32).to_le_bytes());
                    for f in faces {
                        out.extend_from_slice(&(f.len() as u32).to_le_bytes());
                        out.extend_from_slice(f);
                    }
                }
                GeomSnap::Mesh(idx) => {
                    out.push(4);
                    out.extend_from_slice(&(*idx as u32).to_le_bytes());
                }
                GeomSnap::Height { rows, cols, dx, dz, h, holes } => {
                    out.push(5);
                    out.extend_from_slice(&(*rows as u32).to_le_bytes());
                    out.extend_from_slice(&(*cols as u32).to_le_bytes());
                    out.extend_from_slice(&dx.to_le_bytes());
                    out.extend_from_slice(&dz.to_le_bytes());
                    out.extend_from_slice(&(h.len() as u32).to_le_bytes());
                    for v in h { out.extend_from_slice(&v.to_le_bytes()); }
                    out.extend_from_slice(&(holes.len() as u32).to_le_bytes());
                    out.extend_from_slice(holes);
                }
            }
            for c in s.pose.q { out.extend_from_slice(&c.to_le_bytes()); }
            for c in s.pose.p { out.extend_from_slice(&c.to_le_bytes()); }
            match s.scale {
                Some((sc, r)) => {
                    out.push(1);
                    for c in sc { out.extend_from_slice(&c.to_le_bytes()); }
                    for c in r { out.extend_from_slice(&c.to_le_bytes()); }
                }
                None => out.push(0),
            }
            for c in s.lo { out.extend_from_slice(&c.to_le_bytes()); }
            for c in s.hi { out.extend_from_slice(&c.to_le_bytes()); }
            let kind_b = match s.info.kind {
                Kind::Sphere => 0u8, Kind::Plane => 1, Kind::Capsule => 2, Kind::Box => 3,
                Kind::Convex => 4, Kind::Mesh => 5, Kind::HeightField => 6,
            };
            out.push(kind_b);
            out.push(s.info.dynamic as u8);
            out.push(s.info.flags);
            for w in s.info.query { out.extend_from_slice(&w.to_le_bytes()); }
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 12 || &data[0..4] != b"WFG2" { return None; }
        let mut off = 4usize;
        let ru8 = |o: &mut usize| -> Option<u8> { let b = *data.get(*o)?; *o += 1; Some(b) };
        let ru32 = |o: &mut usize| -> Option<u32> {
            let sl = data.get(*o..*o + 4)?; *o += 4; Some(u32::from_le_bytes(sl.try_into().ok()?))
        };
        let rf32 = |o: &mut usize| -> Option<f32> {
            let sl = data.get(*o..*o + 4)?; *o += 4; Some(f32::from_le_bytes(sl.try_into().ok()?))
        };
        let skipped = ru32(&mut off)? as usize;
        let nm = ru32(&mut off)? as usize;
        let mut meshes = Vec::with_capacity(nm);
        for _ in 0..nm {
            let nt = ru32(&mut off)? as usize;
            let mut tris = Vec::with_capacity(nt);
            for _ in 0..nt {
                let v0 = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
                let v1 = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
                let v2 = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
                tris.push([v0, v1, v2]);
            }
            meshes.push(tris);
        }
        let ns = ru32(&mut off)? as usize;
        let mut shapes = Vec::with_capacity(ns);
        for _ in 0..ns {
            let geom = match ru8(&mut off)? {
                0 => GeomSnap::Sphere(rf32(&mut off)?),
                1 => GeomSnap::Capsule { radius: rf32(&mut off)?, half: rf32(&mut off)? },
                2 => GeomSnap::Box([rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?]),
                3 => {
                    let np = ru32(&mut off)? as usize;
                    let mut planes = Vec::with_capacity(np);
                    for _ in 0..np {
                        planes.push([rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?]);
                    }
                    let nv = ru32(&mut off)? as usize;
                    let mut verts = Vec::with_capacity(nv);
                    for _ in 0..nv {
                        verts.push([rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?]);
                    }
                    let nf = ru32(&mut off)? as usize;
                    let mut faces = Vec::with_capacity(nf);
                    for _ in 0..nf {
                        let flen = ru32(&mut off)? as usize;
                        let sl = data.get(off..off + flen)?;
                        off += flen;
                        faces.push(sl.to_vec());
                    }
                    GeomSnap::Convex { planes, verts, faces }
                }
                4 => GeomSnap::Mesh(ru32(&mut off)? as usize),
                5 => {
                    let rows = ru32(&mut off)? as usize;
                    let cols = ru32(&mut off)? as usize;
                    let dx = rf32(&mut off)?;
                    let dz = rf32(&mut off)?;
                    let nh = ru32(&mut off)? as usize;
                    let mut h = Vec::with_capacity(nh);
                    for _ in 0..nh { h.push(rf32(&mut off)?); }
                    let nholes = ru32(&mut off)? as usize;
                    let sl = data.get(off..off + nholes)?;
                    off += nholes;
                    GeomSnap::Height { rows, cols, dx, dz, h, holes: sl.to_vec() }
                }
                _ => return None,
            };
            let q = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
            let p = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
            let scale = if ru8(&mut off)? != 0 {
                let sc = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
                let r = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
                Some((sc, r))
            } else { None };
            let lo = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
            let hi = [rf32(&mut off)?, rf32(&mut off)?, rf32(&mut off)?];
            let kind = match ru8(&mut off)? {
                0 => Kind::Sphere, 1 => Kind::Plane, 2 => Kind::Capsule, 3 => Kind::Box,
                4 => Kind::Convex, 5 => Kind::Mesh, 6 => Kind::HeightField, _ => return None,
            };
            let dynamic = ru8(&mut off)? != 0;
            let flags = ru8(&mut off)?;
            let query = [ru32(&mut off)?, ru32(&mut off)?, ru32(&mut off)?, ru32(&mut off)?];
            shapes.push(ShapeSnap { geom, pose: Iso { q, p }, scale, lo, hi, info: ShapeInfo { kind, dynamic, flags, query } });
        }
        Some(GeometrySnap { meshes, shapes, skipped })
    }
}

struct Shape { geom: Geom, pose: Iso, scale: Option<(V, [f32; 4])>, lo: V, hi: V, info: ShapeInfo }

/// Снимок геометрии сцены с пространственной сеткой для запросов.
/// Вертикальная капсула тела варфрейма (ноги в `p`, сфера снизу `p.y + radius`, сверху `p.y + height - radius`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    pub radius: f32,
    pub height: f32,
}

impl Capsule {
    /// Стоячий / бегущий варфрейм.
    pub const STANDING: Self = Self { radius: 0.45, height: 1.80 };
    /// Сгруппированный варфрейм в Bullet Jump / Air Roll / пролёте через окно.
    pub const AIRBORNE: Self = Self { radius: 0.42, height: 1.15 };
}

/// Разреженное потайловое 3D-поле зазоров (`Clearance Field`) в локальных координатах `Tile`.
/// Хранит квантованное расстояние `0..max_dist` до ближайшей поверхности `Static World Collision`.
#[derive(Clone, Debug)]
pub struct ClearanceField {
    pub step: f32,
    pub max_dist: f32,
    voxels: HashMap<(i16, i16, i16), u8>,
}

const CLEARANCE_MAGIC: &[u8; 4] = b"WFC1";

impl ClearanceField {
    pub const DEFAULT_STEP: f32 = 0.45;
    pub const DEFAULT_MAX_DIST: f32 = 4.0;

    fn key(&self, p: V) -> (i16, i16, i16) {
        (
            (p[0] / self.step).floor().clamp(i16::MIN as f32 + 1.0, i16::MAX as f32 - 1.0) as i16,
            (p[1] / self.step).floor().clamp(i16::MIN as f32 + 1.0, i16::MAX as f32 - 1.0) as i16,
            (p[2] / self.step).floor().clamp(i16::MIN as f32 + 1.0, i16::MAX as f32 - 1.0) as i16,
        )
    }

    fn center(&self, k: (i16, i16, i16)) -> V {
        [
            (k.0 as f32 + 0.5) * self.step,
            (k.1 as f32 + 0.5) * self.step,
            (k.2 as f32 + 0.5) * self.step,
        ]
    }

    /// Строит `Clearance Field` вокруг проходимых точек пола `Tile` по мировой `Static World Collision`.
    pub fn build_for_tile(tile: &crate::TilePlacement, floor_local_pts: &[V], geom: &Geometry) -> Self {
        let step = Self::DEFAULT_STEP;
        let max_dist = Self::DEFAULT_MAX_DIST;
        let mut cf = Self { step, max_dist, voxels: HashMap::new() };
        let mut keys = std::collections::HashSet::<(i16, i16, i16)>::new();
        for &fp in floor_local_pts {
            for dy in [0.55f32, 1.05, 1.55] {
                let base = cf.key([fp[0], fp[1] + dy, fp[2]]);
                for dx in -3i16..=3 {
                    for dz in -3i16..=3 {
                        keys.insert((base.0.saturating_add(dx), base.1, base.2.saturating_add(dz)));
                    }
                }
            }
        }
        use rayon::prelude::*;
        let key_vec: Vec<(i16, i16, i16)> = keys.into_iter().collect();
        let pairs: Vec<((i16, i16, i16), u8)> = key_vec
            .into_par_iter()
            .map(|k| {
                let wp = tile.local_to_world(cf.center(k));
                let d = geom.point_distance(wp, max_dist);
                let q = ((d / max_dist).clamp(0.0, 1.0) * 255.0).round() as u8;
                (k, q)
            })
            .collect();
        cf.voxels = pairs.into_iter().collect();
        cf
    }

    pub fn len(&self) -> usize { self.voxels.len() }

    pub fn query_local(&self, local_p: V) -> Option<f32> {
        let k = self.key(local_p);
        self.voxels.get(&k).map(|&q| (q as f32 / 255.0) * self.max_dist)
    }

    /// Горизонтальный градиент зазора в локальных координатах `Tile` (направлен ОТ стен к центру прохода).
    pub fn gradient_xz_local(&self, local_p: V) -> [f32; 2] {
        let k = self.key(local_p);
        let at = |dx: i16, dz: i16| -> Option<f32> {
            self.voxels.get(&(k.0 + dx, k.1, k.2 + dz)).map(|&q| (q as f32 / 255.0) * self.max_dist)
        };
        let c0 = at(0, 0).unwrap_or(self.max_dist);
        let gx = (at(1, 0).unwrap_or(c0) - at(-1, 0).unwrap_or(c0)) / (2.0 * self.step);
        let gz = (at(0, 1).unwrap_or(c0) - at(0, -1).unwrap_or(c0)) / (2.0 * self.step);
        [gx, gz]
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + self.voxels.len() * 7);
        out.extend_from_slice(CLEARANCE_MAGIC);
        out.extend_from_slice(&self.step.to_le_bytes());
        out.extend_from_slice(&self.max_dist.to_le_bytes());
        out.extend_from_slice(&(self.voxels.len() as u32).to_le_bytes());
        for (&(x, y, z), &q) in &self.voxels {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
            out.extend_from_slice(&z.to_le_bytes());
            out.push(q);
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 16 || &data[0..4] != CLEARANCE_MAGIC { return None; }
        let step = f32::from_le_bytes(data[4..8].try_into().ok()?);
        let max_dist = f32::from_le_bytes(data[8..12].try_into().ok()?);
        let count = u32::from_le_bytes(data[12..16].try_into().ok()?) as usize;
        if !step.is_finite() || step <= 0.05 || !max_dist.is_finite() || max_dist <= 0.1 { return None; }
        if data.len() != 16usize.checked_add(count.checked_mul(7)?)? { return None; }
        let mut voxels = HashMap::with_capacity(count);
        let mut off = 16;
        for _ in 0..count {
            let x = i16::from_le_bytes(data[off..off + 2].try_into().unwrap());
            let y = i16::from_le_bytes(data[off + 2..off + 4].try_into().unwrap());
            let z = i16::from_le_bytes(data[off + 4..off + 6].try_into().unwrap());
            let q = data[off + 6];
            voxels.insert((x, y, z), q);
            off += 7;
        }
        Some(Self { step, max_dist, voxels })
    }
}

/// Мировой индекс активных потайловых `Clearance Field`.
#[derive(Clone, Default)]
pub struct WorldClearance {
    pub tiles: Vec<(crate::TilePlacement, Arc<ClearanceField>)>,
}

const SURFACE_MAGIC: &[u8; 4] = b"WFS2";
const SURFACE_QUANT_SCALE: f32 = 50.0; // шаг квантования 0.02 м -> 6 байт на узел

/// Компактный потайловый `PhysX Surface Graph` (ADR-0006): проходимые горизонтальные площадки
/// (`ny > 0.75`, зазор вверх `>= 1.8 м`) и горизонтальные 3D-перелёты (`1.2..16 м` по `Capsule::AIRBORNE`)
/// в локальных координатах `Tile`, ограниченные высотами `Navigation Mesh` (без крыш и дна `Respawn Pit`).
#[derive(Clone, Debug, Default)]
pub struct TileSurfaceGraph {
    pub step: f32,
    pub origin: V,
    pub nodes: Vec<V>,
    pub walk_edges: Vec<(u16, u16)>,
    pub air_bridges: Vec<(u16, u16, V)>,
}

impl TileSurfaceGraph {
    pub const DEFAULT_STEP: f32 = 1.25;

    pub fn build_for_tile(
        tp: &crate::TilePlacement,
        local_nav_verts: &[V],
        geom: &Geometry,
    ) -> Self {
        let step = Self::DEFAULT_STEP;
        if local_nav_verts.is_empty() {
            return Self { step, ..Self::default() };
        }
        let (mut min_x, mut min_y, mut min_z) = (f32::MAX, f32::MAX, f32::MAX);
        let (mut max_x, mut max_y, mut max_z) = (f32::MIN, f32::MIN, f32::MIN);
        for &v in local_nav_verts {
            min_x = min_x.min(v[0]); min_y = min_y.min(v[1]); min_z = min_z.min(v[2]);
            max_x = max_x.max(v[0]); max_y = max_y.max(v[1]); max_z = max_z.max(v[2]);
        }
        let lo_y = min_y - 1.5;
        let hi_y = max_y + 4.0;
        let gx0 = ((min_x - 2.0) / step).floor() as i32;
        let gx1 = ((max_x + 2.0) / step).ceil() as i32;
        let gz0 = ((min_z - 2.0) / step).floor() as i32;
        let gz1 = ((max_z + 2.0) / step).ceil() as i32;
        // Ограничиваем сверхкрупные комнаты шагом прореживания, чтобы размер тайла всегда был <= 40 КБ.
        let span_x = (gx1 - gx0 + 1).max(1);
        let span_z = (gz1 - gz0 + 1).max(1);
        let stride = (((span_x as i64 * span_z as i64) as f32 / 1400.0).sqrt().ceil() as i32).max(1);

        let mut raw_nodes_local: Vec<V> = Vec::new();
        let mut raw_nodes_world: Vec<V> = Vec::new();
        let mut cell_layers: HashMap<(i32, i32), Vec<usize>> = HashMap::new();

        let mut gx = gx0;
        while gx <= gx1 {
            let mut gz = gz0;
            while gz <= gz1 {
                let lx = gx as f32 * step;
                let lz = gz as f32 * step;
                let mut top_y = hi_y - 0.1;
                for _ in 0..4 {
                    if top_y <= lo_y + 0.2 { break; }
                    let w_top = tp.local_to_world([lx, top_y, lz]);
                    let w_bot = tp.local_to_world([lx, lo_y, lz]);
                    let Some((t, normal)) = geom.raycast_normal(w_top, w_bot) else { break };
                    let w_hit = [
                        w_top[0] + (w_bot[0] - w_top[0]) * t,
                        w_top[1] + (w_bot[1] - w_top[1]) * t,
                        w_top[2] + (w_bot[2] - w_top[2]) * t,
                    ];
                    let l_hit = tp.world_to_local(w_hit);
                    top_y = l_hit[1] - 0.85;
                    if l_hit[1] < lo_y || l_hit[1] > hi_y { continue; }
                    if normal[1] <= 0.75 { continue; }
                    // Проверяем свободный зазор вверх >= 1.8 м, чтобы отсечь узкие щели/подпотолки.
                    let head_a = [w_hit[0], w_hit[1] + 0.25, w_hit[2]];
                    let head_b = [w_hit[0], w_hit[1] + 1.80, w_hit[2]];
                    if geom.blocked(head_a, head_b) { continue; }
                    if raw_nodes_local.len() >= 1800 { break; }
                    let idx = raw_nodes_local.len();
                    raw_nodes_local.push(l_hit);
                    raw_nodes_world.push(w_hit);
                    cell_layers.entry((gx, gz)).or_default().push(idx);
                }
                gz += stride;
            }
            gx += stride;
        }
        if raw_nodes_local.is_empty() {
            return Self { step, origin: [min_x, min_y, min_z], ..Self::default() };
        }

        // Строим рёбра ходьбы между соседними ячейками сетки.
        let mut raw_adj: Vec<Vec<usize>> = vec![Vec::new(); raw_nodes_local.len()];
        let mut raw_walk_edges: Vec<(usize, usize)> = Vec::new();
        for (&(cx, cz), list_a) in &cell_layers {
            for (dx, dz) in [(stride, 0), (0, stride), (stride, stride), (stride, -stride)] {
                let Some(list_b) = cell_layers.get(&(cx + dx, cz + dz)) else { continue };
                for &ia in list_a {
                    for &ib in list_b {
                        let (wa, wb) = (raw_nodes_world[ia], raw_nodes_world[ib]);
                        if (wa[1] - wb[1]).abs() > 0.75 { continue; }
                        if geom.corridor_sweep(wa, wb, 0.34).is_none() {
                            raw_adj[ia].push(ib);
                            raw_adj[ib].push(ia);
                            raw_walk_edges.push((ia, ib));
                        }
                    }
                }
            }
        }

        // Оставляем только связные компоненты, привязанные к внутреннему пространству `Navigation Mesh`
        // (в пределах 2.8 м), либо связанные с ними горизонтальным 3D-перелётом — отсекает наружные декоративные карнизы.
        let mut comp = vec![usize::MAX; raw_nodes_local.len()];
        let mut comp_anchored = Vec::new();
        let mut cid = 0usize;
        for s in 0..raw_nodes_local.len() {
            if comp[s] != usize::MAX { continue; }
            let mut anchored = false;
            let mut stack = vec![s];
            comp[s] = cid;
            while let Some(u) = stack.pop() {
                let lu = raw_nodes_local[u];
                if !anchored && local_nav_verts.iter().any(|&nv| {
                    (nv[0] - lu[0]).hypot(nv[2] - lu[2]) <= 2.8 && (nv[1] - lu[1]).abs() <= 1.5
                }) {
                    anchored = true;
                }
                for &v in &raw_adj[u] {
                    if comp[v] == usize::MAX {
                        comp[v] = cid;
                        stack.push(v);
                    }
                }
            }
            comp_anchored.push(anchored);
            cid += 1;
        }

        // H6.20: 8-метровый 2D пространственный хэш граничных узлов вместо O(B²) полного перебора.
        let boundary: Vec<usize> = (0..raw_nodes_local.len())
            .filter(|&i| raw_adj[i].len() < 4 && comp_anchored[comp[i]])
            .collect();
        let mut bgrid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for &idx in &boundary {
            let w = raw_nodes_world[idx];
            bgrid.entry(((w[0] / 8.0).floor() as i32, (w[2] / 8.0).floor() as i32)).or_default().push(idx);
        }
        let mut raw_bridges: Vec<(usize, usize, V)> = Vec::new();
        let mut used_sectors: HashSet<(usize, usize, i32, i32)> = HashSet::new();
        let cap = Capsule::AIRBORNE;
        for &ia in &boundary {
            let (wa, la) = (raw_nodes_world[ia], raw_nodes_local[ia]);
            let (cx, cz) = ((wa[0] / 8.0).floor() as i32, (wa[2] / 8.0).floor() as i32);
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let Some(cell_list) = bgrid.get(&(cx + dx, cz + dz)) else { continue };
                    for &ib in cell_list {
                        if ib <= ia { continue; }
                        let (wb, lb) = (raw_nodes_world[ib], raw_nodes_local[ib]);
                        let h = (wa[0] - wb[0]).hypot(wa[2] - wb[2]);
                        let dy = (wa[1] - wb[1]).abs();
                        if !(1.5..=16.0).contains(&h) || dy > 2.5 { continue; }
                        let ca = comp[ia];
                        let cb = comp[ib];
                        if ca == cb { continue; }
                        let mx = ((la[0] + lb[0]) * 0.5 / 4.0).floor() as i32;
                        let mz = ((la[2] + lb[2]) * 0.5 / 4.0).floor() as i32;
                        let skey = (ca.min(cb), ca.max(cb), mx, mz);
                        if used_sectors.contains(&skey) { continue; }
                        let top_y = wa[1].max(wb[1]);
                        let flat_a = [wa[0], top_y + 0.35, wa[2]];
                        let flat_b = [wb[0], top_y + 0.35, wb[2]];
                        let portal_w = if !geom.capsule_blocked(flat_a, flat_b, cap) {
                            Some([0.5 * (wa[0] + wb[0]), top_y + 0.85, 0.5 * (wa[2] + wb[2])])
                        } else {
                            let lip_a = [wa[0], top_y + 1.15, wa[2]];
                            let lip_b = [wb[0], top_y + 1.15, wb[2]];
                            if !geom.capsule_blocked([wa[0], wa[1] + 0.30, wa[2]], lip_a, cap)
                                && !geom.capsule_blocked(lip_a, lip_b, cap)
                                && !geom.capsule_blocked(lip_b, [wb[0], wb[1] + 0.30, wb[2]], cap)
                            {
                                Some([0.5 * (wa[0] + wb[0]), top_y + 1.35, 0.5 * (wa[2] + wb[2])])
                            } else {
                                None
                            }
                        };
                        if let Some(pw) = portal_w {
                            used_sectors.insert(skey);
                            raw_bridges.push((ia, ib, tp.world_to_local(pw)));
                        }
                    }
                }
            }
        }

        // Сжимаем индексы только по сохранённым узлам.
        let mut remap = vec![u16::MAX; raw_nodes_local.len()];
        let mut nodes = Vec::new();
        for i in 0..raw_nodes_local.len() {
            if !comp_anchored[comp[i]] { continue; }
            if nodes.len() >= u16::MAX as usize { break; }
            remap[i] = nodes.len() as u16;
            nodes.push(raw_nodes_local[i]);
        }
        let walk_edges: Vec<(u16, u16)> = raw_walk_edges.into_iter()
            .filter_map(|(a, b)| {
                let (ra, rb) = (remap[a], remap[b]);
                (ra != u16::MAX && rb != u16::MAX).then_some((ra, rb))
            })
            .collect();
        let air_bridges: Vec<(u16, u16, V)> = raw_bridges.into_iter()
            .filter_map(|(a, b, p)| {
                let (ra, rb) = (remap[a], remap[b]);
                (ra != u16::MAX && rb != u16::MAX).then_some((ra, rb, p))
            })
            .collect();
        let origin = nodes.iter().fold([f32::MAX; 3], |acc, p| [acc[0].min(p[0]), acc[1].min(p[1]), acc[2].min(p[2])]);
        let origin = if nodes.is_empty() { [0.0; 3] } else { origin };
        Self { step, origin, nodes, walk_edges, air_bridges }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let cap = 4 + 16 + 12 + self.nodes.len() * 6 + self.walk_edges.len() * 4 + self.air_bridges.len() * 10;
        let mut out = Vec::with_capacity(cap);
        out.extend_from_slice(SURFACE_MAGIC);
        out.extend_from_slice(&self.step.to_le_bytes());
        for c in self.origin { out.extend_from_slice(&c.to_le_bytes()); }
        out.extend_from_slice(&(self.nodes.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.walk_edges.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.air_bridges.len() as u32).to_le_bytes());
        let q = |v: f32, o: f32| ((v - o) * SURFACE_QUANT_SCALE).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        for &p in &self.nodes {
            for k in 0..3 { out.extend_from_slice(&q(p[k], self.origin[k]).to_le_bytes()); }
        }
        for &(a, b) in &self.walk_edges {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
        }
        for &(a, b, pt) in &self.air_bridges {
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
            for k in 0..3 { out.extend_from_slice(&q(pt[k], self.origin[k]).to_le_bytes()); }
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 32 || &b[0..4] != SURFACE_MAGIC { return None; }
        let step = f32::from_le_bytes(b[4..8].try_into().ok()?);
        let origin = [
            f32::from_le_bytes(b[8..12].try_into().ok()?),
            f32::from_le_bytes(b[12..16].try_into().ok()?),
            f32::from_le_bytes(b[16..20].try_into().ok()?),
        ];
        let n_nodes = u32::from_le_bytes(b[20..24].try_into().ok()?) as usize;
        let n_walk = u32::from_le_bytes(b[24..28].try_into().ok()?) as usize;
        let n_air = u32::from_le_bytes(b[28..32].try_into().ok()?) as usize;
        let need = 32 + n_nodes * 6 + n_walk * 4 + n_air * 10;
        if b.len() < need { return None; }
        let mut off = 32;
        let dq = |slice: &[u8], o: f32| o + (i16::from_le_bytes([slice[0], slice[1]]) as f32) / SURFACE_QUANT_SCALE;
        let mut nodes = Vec::with_capacity(n_nodes);
        for _ in 0..n_nodes {
            let x = dq(&b[off..off + 2], origin[0]);
            let y = dq(&b[off + 2..off + 4], origin[1]);
            let z = dq(&b[off + 4..off + 6], origin[2]);
            nodes.push([x, y, z]);
            off += 6;
        }
        let mut walk_edges = Vec::with_capacity(n_walk);
        for _ in 0..n_walk {
            let a = u16::from_le_bytes([b[off], b[off + 1]]);
            let c = u16::from_le_bytes([b[off + 2], b[off + 3]]);
            walk_edges.push((a, c));
            off += 4;
        }
        let mut air_bridges = Vec::with_capacity(n_air);
        for _ in 0..n_air {
            let a = u16::from_le_bytes([b[off], b[off + 1]]);
            let c = u16::from_le_bytes([b[off + 2], b[off + 3]]);
            let px = dq(&b[off + 4..off + 6], origin[0]);
            let py = dq(&b[off + 6..off + 8], origin[1]);
            let pz = dq(&b[off + 8..off + 10], origin[2]);
            air_bridges.push((a, c, [px, py, pz]));
            off += 10;
        }
        Some(Self { step, origin, nodes, walk_edges, air_bridges })
    }
}

impl WorldClearance {
    pub fn tile_statuses(&self) -> Vec<(String, usize)> {
        self.tiles.iter().map(|(tp, cf)| (tp.tile_id.clone(), cf.voxels.len())).collect()
    }

    pub fn clearance(&self, world_p: V) -> Option<f32> {
        for (tp, cf) in &self.tiles {
            if !tp.contains_world(world_p, 1.5) { continue; }
            if let Some(c) = cf.query_local(tp.world_to_local(world_p)) {
                return Some(c);
            }
        }
        None
    }

    pub fn gradient_xz(&self, world_p: V) -> Option<[f32; 2]> {
        for (tp, cf) in &self.tiles {
            if !tp.contains_world(world_p, 1.5) { continue; }
            let lp = tp.world_to_local(world_p);
            if cf.query_local(lp).is_none() { continue; }
            let lg = cf.gradient_xz_local(lp);
            // Переводим локальный горизонтальный вектор через линейную часть матрицы `local -> world`.
            let wx = lg[0] * tp.matrix[0] + lg[1] * tp.matrix[8];
            let wz = lg[0] * tp.matrix[2] + lg[1] * tp.matrix[10];
            return Some([wx, wz]);
        }
        None
    }
}

pub struct Geometry { shapes: Vec<Shape>, grid: HashMap<(i32, i32), Vec<u32>>, big: Vec<u32>, pub skipped: usize }

const CELL: f32 = 8.0;
const MAX_CELLS: i64 = 4096;

// ---------- математика ----------

fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn sub(a: V, b: V) -> V { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn mul(a: V, k: f32) -> V { [a[0] * k, a[1] * k, a[2] * k] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
pub(crate) fn rot(q: [f32; 4], v: V) -> V {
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
    pub fn apply(&self, v: V) -> V { add(rot(self.q, v), self.p) }
    pub fn inverse_apply(&self, v: V) -> V { rot(conj(self.q), sub(v, self.p)) }
    fn then(&self, local: &Iso) -> Iso { Iso { q: qmul(self.q, local.q), p: self.apply(local.p) } }
}
/// `PxMeshScale`: масштаб вдоль осей, повёрнутых на `r`: v' = Rᵀ·S·R·v.
pub(crate) fn scale_apply((s, r): (V, [f32; 4]), v: V) -> V { let w = rot(r, v); rot(conj(r), [w[0] * s[0], w[1] * s[1], w[2] * s[2]]) }
fn scale_inverse((s, r): (V, [f32; 4]), v: V) -> V { let w = rot(r, v); rot(conj(r), [w[0] / s[0], w[1] / s[1], w[2] / s[2]]) }

/// Предвычисленные обратные компоненты направления луча для быстрого `seg_box_inv` (H6.4).
#[inline]
fn inv_dir(d: V) -> V {
    [
        if d[0].abs() < 1e-12 { f32::INFINITY } else { 1.0 / d[0] },
        if d[1].abs() < 1e-12 { f32::INFINITY } else { 1.0 / d[1] },
        if d[2].abs() < 1e-12 { f32::INFINITY } else { 1.0 / d[2] },
    ]
}

#[inline]
fn seg_box_inv(a: V, inv: V, lo: V, hi: V) -> Option<(f32, f32)> {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for k in 0..3 {
        if !inv[k].is_finite() {
            if a[k] < lo[k] || a[k] > hi[k] { return None; }
        } else {
            let (mut u, mut v) = ((lo[k] - a[k]) * inv[k], (hi[k] - a[k]) * inv[k]);
            if u > v { std::mem::swap(&mut u, &mut v); }
            t0 = t0.max(u); t1 = t1.min(v);
            if t0 > t1 { return None; }
        }
    }
    Some((t0, t1))
}

/// Пересечение отрезка a + t·d (t ∈ [0, 1]) с AABB: интервал t или None.
fn seg_box(a: V, d: V, lo: V, hi: V) -> Option<(f32, f32)> {
    seg_box_inv(a, inv_dir(d), lo, hi)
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

/// Квадрат расстояния от точки `p` до AABB `[lo, hi]`.
fn pt_box_dist_sq(p: V, lo: V, hi: V) -> f32 {
    let mut d2 = 0.0f32;
    for k in 0..3 {
        let v = if p[k] < lo[k] { lo[k] - p[k] } else if p[k] > hi[k] { p[k] - hi[k] } else { 0.0 };
        d2 += v * v;
    }
    d2
}

/// Квадрат расстояния от точки `p` до треугольника `[a, b, c]` (Ericson, Real-Time Collision Detection).
fn pt_tri_dist_sq(p: V, t: &[V; 3]) -> f32 {
    let [a, b, c] = *t;
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 { return dot(ap, ap); }

    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 { return dot(bp, bp); }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = add(a, mul(ab, v));
        let d = sub(p, q);
        return dot(d, d);
    }

    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 { return dot(cp, cp); }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = add(a, mul(ac, w));
        let d = sub(p, q);
        return dot(d, d);
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let q = add(b, mul(sub(c, b), w));
        let d = sub(p, q);
        return dot(d, d);
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let q = add(a, add(mul(ab, v), mul(ac, w)));
    let d = sub(p, q);
    dot(d, d)
}

/// Отрезок a + t·d против отрезка оси капсулы [-half, half] по X: точное аналитическое решение (H6.15).
fn seg_axis(a: V, d: V, half: f32) -> (f32, f32) {
    let eval = |t: f32| -> (f32, f32) {
        let px = a[0] + d[0] * t;
        let py = a[1] + d[1] * t;
        let pz = a[2] + d[2] * t;
        let dx = px - px.clamp(-half, half);
        (t, dx * dx + py * py + pz * pz)
    };
    let mut best = eval(0.0);
    let mut consider = |t: f32| {
        let tc = t.clamp(0.0, 1.0);
        let c = eval(tc);
        if c.1 < best.1 || (c.1 == best.1 && c.0 < best.0) { best = c; }
    };
    consider(1.0);
    // Внутри x ∈ [-half, half]: минимизируем py² + pz².
    let dyz2 = d[1] * d[1] + d[2] * d[2];
    if dyz2 > 1e-12 {
        consider(-(a[1] * d[1] + a[2] * d[2]) / dyz2);
    }
    // Вне [-half, half]: ближайшая точка на конце ±half, минимизируем |a + t·d - (±half,0,0)|².
    let d2 = dot(d, d);
    if d2 > 1e-12 {
        consider(-((a[0] - half) * d[0] + a[1] * d[1] + a[2] * d[2]) / d2);
        consider(-((a[0] + half) * d[0] + a[1] * d[1] + a[2] * d[2]) / d2);
    }
    // Границы пересечения x = ±half.
    if d[0].abs() > 1e-12 {
        consider((half - a[0]) / d[0]);
        consider((-half - a[0]) / d[0]);
    }
    best
}

// ---------- BVH меша ----------

const MAX_BVH_DEPTH: usize = 48;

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
    fn build(tris: &mut [[V; 3]], nodes: &mut Vec<Node>, root: usize, root_first: usize, root_n: usize) {
        let mut stack = Vec::with_capacity(64);
        stack.push((root, root_first, root_n, 0usize));
        while let Some((at, first, n, depth)) = stack.pop() {
            let (lo, hi) = Self::bounds(&tris[first..first + n]);
            nodes[at].lo = lo; nodes[at].hi = hi;
            if n <= 4 || depth >= MAX_BVH_DEPTH {
                nodes[at].first = first as u32;
                nodes[at].count = n as u32;
                continue;
            }
            let mut mid = n / 2;
            if n >= 64 {
                // H6.6: 8-bin Surface Area Heuristic (SAH) для неравномерных мешей Warframe.
                const BINS: usize = 8;
                let area = |a: V, b: V| {
                    let (dx, dy, dz) = ((b[0] - a[0]).max(0.0), (b[1] - a[1]).max(0.0), (b[2] - a[2]).max(0.0));
                    dx * dy + dy * dz + dz * dx
                };
                let mut best_cost = f32::MAX;
                let mut best_split: Option<(usize, f32)> = None;
                for axis in 0..3 {
                    let span = hi[axis] - lo[axis];
                    if span < 1e-5 { continue; }
                    let mut bin_lo = [[f32::MAX; 3]; BINS];
                    let mut bin_hi = [[f32::MIN; 3]; BINS];
                    let mut bin_cnt = [0usize; BINS];
                    let scale = BINS as f32 / span;
                    for t in &tris[first..first + n] {
                        let c = (t[0][axis] + t[1][axis] + t[2][axis]) * (1.0 / 3.0);
                        let b = (((c - lo[axis]) * scale) as usize).min(BINS - 1);
                        bin_cnt[b] += 1;
                        for v in t { for k in 0..3 { bin_lo[b][k] = bin_lo[b][k].min(v[k]); bin_hi[b][k] = bin_hi[b][k].max(v[k]); } }
                    }
                    for split in 1..BINS {
                        let (mut l_lo, mut l_hi, mut l_n) = ([f32::MAX; 3], [f32::MIN; 3], 0usize);
                        let (mut r_lo, mut r_hi, mut r_n) = ([f32::MAX; 3], [f32::MIN; 3], 0usize);
                        for b in 0..split {
                            if bin_cnt[b] == 0 { continue; }
                            l_n += bin_cnt[b];
                            for k in 0..3 { l_lo[k] = l_lo[k].min(bin_lo[b][k]); l_hi[k] = l_hi[k].max(bin_hi[b][k]); }
                        }
                        for b in split..BINS {
                            if bin_cnt[b] == 0 { continue; }
                            r_n += bin_cnt[b];
                            for k in 0..3 { r_lo[k] = r_lo[k].min(bin_lo[b][k]); r_hi[k] = r_hi[k].max(bin_hi[b][k]); }
                        }
                        if l_n == 0 || r_n == 0 { continue; }
                        let cost = area(l_lo, l_hi) * l_n as f32 + area(r_lo, r_hi) * r_n as f32;
                        if cost < best_cost {
                            best_cost = cost;
                            best_split = Some((axis, lo[axis] + span * (split as f32 / BINS as f32)));
                        }
                    }
                }
                if let Some((axis, pivot)) = best_split {
                    let slice = &mut tris[first..first + n];
                    let mut i = 0;
                    let mut j = n;
                    while i < j {
                        let c = (slice[i][0][axis] + slice[i][1][axis] + slice[i][2][axis]) * (1.0 / 3.0);
                        if c < pivot { i += 1; } else { j -= 1; slice.swap(i, j); }
                    }
                    if i > 0 && i < n { mid = i; } else {
                        let c = |t: &[V; 3]| t[0][axis] + t[1][axis] + t[2][axis];
                        tris[first..first + n].select_nth_unstable_by(mid, |a, b| c(a).total_cmp(&c(b)));
                    }
                } else {
                    let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
                    let c = |t: &[V; 3]| t[0][axis] + t[1][axis] + t[2][axis];
                    tris[first..first + n].select_nth_unstable_by(mid, |a, b| c(a).total_cmp(&c(b)));
                }
            } else {
                let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
                let c = |t: &[V; 3]| t[0][axis] + t[1][axis] + t[2][axis];
                tris[first..first + n].select_nth_unstable_by(mid, |a, b| c(a).total_cmp(&c(b)));
            }
            let child = nodes.len();
            nodes.push(Node { lo, hi, first: 0, count: 0 });
            nodes.push(Node { lo, hi, first: 0, count: 0 });
            nodes[at].first = child as u32;
            stack.push((child + 1, first + mid, n - mid, depth + 1));
            stack.push((child, first, mid, depth + 1));
        }
    }
    fn hit(&self, a: V, d: V, any: bool) -> Option<f32> {
        if self.tris.is_empty() { return None; }
        let inv = inv_dir(d);
        let mut best: Option<f32> = None;
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let n = &self.nodes[stack[sp]];
            let Some((t0, _)) = seg_box_inv(a, inv, n.lo, n.hi) else { continue };
            if best.is_some_and(|b| t0 > b) { continue; }
            if n.count == 0 {
                let c0 = n.first as usize;
                let c1 = c0 + 1;
                let h0 = seg_box_inv(a, inv, self.nodes[c0].lo, self.nodes[c0].hi);
                let h1 = seg_box_inv(a, inv, self.nodes[c1].lo, self.nodes[c1].hi);
                // H6.5: ближнего потомка кладём на вершину стека, чтобы раньше отсекать дальнее поддерево.
                match (h0, h1) {
                    (Some((t_a, _)), Some((t_b, _))) => {
                        let (first, second) = if t_a <= t_b { (c1, c0) } else { (c0, c1) };
                        if sp + 2 <= stack.len() {
                            stack[sp] = first; sp += 1;
                            stack[sp] = second; sp += 1;
                        }
                    }
                    (Some(_), None) => if sp < stack.len() { stack[sp] = c0; sp += 1; },
                    (None, Some(_)) => if sp < stack.len() { stack[sp] = c1; sp += 1; },
                    (None, None) => {}
                }
                continue;
            }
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

    /// Сериализация треугольников и готового BVH в компактный бинарный формат (Слой 1 кэша).
    pub fn to_bvh_bytes(&self, magic: &[u8; 4]) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.tris.len() * 36 + self.nodes.len() * 32);
        out.extend_from_slice(magic);
        out.extend_from_slice(&(self.tris.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.nodes.len() as u32).to_le_bytes());
        for t in &self.tris {
            for v in t {
                for c in v {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }
        }
        for n in &self.nodes {
            for c in n.lo { out.extend_from_slice(&c.to_le_bytes()); }
            for c in n.hi { out.extend_from_slice(&c.to_le_bytes()); }
            out.extend_from_slice(&n.first.to_le_bytes());
            out.extend_from_slice(&n.count.to_le_bytes());
        }
        out
    }

    /// Десериализация готового `Mesh` + BVH без перестроения дерева.
    pub fn from_bvh_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 12 || &data[0..4] != b"WFM1" { return None; }
        let nt = u32::from_le_bytes(data[4..8].try_into().ok()?) as usize;
        let nn = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
        if nn == 0 { return None; }
        let expected = 12usize.checked_add(nt.checked_mul(36)?)?.checked_add(nn.checked_mul(32)?)?;
        if data.len() != expected { return None; }
        let f32_at = |o: usize| f32::from_le_bytes(data[o..o + 4].try_into().unwrap());
        let u32_at = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
        let mut off = 12;
        let mut tris = Vec::with_capacity(nt);
        for _ in 0..nt {
            let v0 = [f32_at(off), f32_at(off + 4), f32_at(off + 8)];
            let v1 = [f32_at(off + 12), f32_at(off + 16), f32_at(off + 20)];
            let v2 = [f32_at(off + 24), f32_at(off + 28), f32_at(off + 32)];
            tris.push([v0, v1, v2]);
            off += 36;
        }
        let mut nodes = Vec::with_capacity(nn);
        for _ in 0..nn {
            let lo = [f32_at(off), f32_at(off + 4), f32_at(off + 8)];
            let hi = [f32_at(off + 12), f32_at(off + 16), f32_at(off + 20)];
            let first = u32_at(off + 24);
            let count = u32_at(off + 28);
            nodes.push(Node { lo, hi, first, count });
            off += 32;
        }
        Some(Self { tris, nodes })
    }

    fn hit_normal(&self, a: V, d: V) -> Option<(f32, V)> {
        if self.tris.is_empty() { return None; }
        let inv = inv_dir(d);
        let mut best: Option<(f32, V)> = None;
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let n = &self.nodes[stack[sp]];
            let Some((t0, _)) = seg_box_inv(a, inv, n.lo, n.hi) else { continue };
            if best.is_some_and(|(b, _)| t0 > b) { continue; }
            if n.count == 0 {
                let c0 = n.first as usize;
                let c1 = c0 + 1;
                let h0 = seg_box_inv(a, inv, self.nodes[c0].lo, self.nodes[c0].hi);
                let h1 = seg_box_inv(a, inv, self.nodes[c1].lo, self.nodes[c1].hi);
                match (h0, h1) {
                    (Some((t_a, _)), Some((t_b, _))) => {
                        let (first, second) = if t_a <= t_b { (c1, c0) } else { (c0, c1) };
                        if sp + 2 <= stack.len() {
                            stack[sp] = first; sp += 1;
                            stack[sp] = second; sp += 1;
                        }
                    }
                    (Some(_), None) => if sp < stack.len() { stack[sp] = c0; sp += 1; },
                    (None, Some(_)) => if sp < stack.len() { stack[sp] = c1; sp += 1; },
                    (None, None) => {}
                }
                continue;
            }
            for t in &self.tris[n.first as usize..(n.first + n.count) as usize] {
                if let Some(tt) = seg_tri(a, d, t) {
                    if best.is_none_or(|(b, _)| tt < b) {
                        let e1 = sub(t[1], t[0]);
                        let e2 = sub(t[2], t[0]);
                        let mut nm = cross(e1, e2);
                        let len = dot(nm, nm).sqrt();
                        if len > 1e-8 { nm = mul(nm, 1.0 / len); }
                        if dot(nm, d) > 0.0 { nm = mul(nm, -1.0); }
                        best = Some((tt, nm));
                    }
                }
            }
        }
        best
    }

    fn point_dist_sq(&self, p: V, mut best_d2: f32) -> f32 {
        if self.tris.is_empty() { return best_d2; }
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let n = &self.nodes[stack[sp]];
            if pt_box_dist_sq(p, n.lo, n.hi) >= best_d2 { continue; }
            if n.count == 0 {
                let c0 = n.first as usize;
                let c1 = c0 + 1;
                let d0 = pt_box_dist_sq(p, self.nodes[c0].lo, self.nodes[c0].hi);
                let d1 = pt_box_dist_sq(p, self.nodes[c1].lo, self.nodes[c1].hi);
                if d0 < d1 {
                    if d1 < best_d2 && sp < stack.len() { stack[sp] = c1; sp += 1; }
                    if d0 < best_d2 && sp < stack.len() { stack[sp] = c0; sp += 1; }
                } else {
                    if d0 < best_d2 && sp < stack.len() { stack[sp] = c0; sp += 1; }
                    if d1 < best_d2 && sp < stack.len() { stack[sp] = c1; sp += 1; }
                }
                continue;
            }
            for t in &self.tris[n.first as usize..(n.first + n.count) as usize] {
                let d2 = pt_tri_dist_sq(p, t);
                if d2 < best_d2 { best_d2 = d2; }
            }
        }
        best_d2
    }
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
            Geom::Convex { planes, .. } => {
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
            Geom::Height { rows, cols, dx, dz, h, holes } => {
                // Шаг вдоль отрезка — половина ячейки; точка ниже поверхности (билинейно) — пересечение.
                let len = d[0].hypot(d[2]);
                let steps = ((len / (dx.min(*dz) * 0.5)).ceil() as usize).clamp(1, 4096);
                let at = |r: usize, c: usize| h[r * cols + c];
                let is_hole = |r: usize, c: usize| holes.get(r * cols + c).copied().unwrap_or(0) != 0;
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    let p = add(la, mul(d, t));
                    let (fr, fc) = (p[0] / dx, p[2] / dz);
                    if fr < 0.0 || fc < 0.0 || fr >= (*rows - 1) as f32 || fc >= (*cols - 1) as f32 { continue; }
                    let (r, c) = (fr as usize, fc as usize);
                    if is_hole(r, c) || is_hole(r + 1, c) || is_hole(r, c + 1) || is_hole(r + 1, c + 1) { continue; }
                    let (u, v) = (fr - r as f32, fc - c as f32);
                    let y = at(r, c) * (1.0 - u) * (1.0 - v) + at(r + 1, c) * u * (1.0 - v) + at(r, c + 1) * (1.0 - u) * v + at(r + 1, c + 1) * u * v;
                    if p[1] < y { return Some(t); }
                }
                None
            }
        }
    }

    fn hit_with_normal(&self, a: V, b: V) -> Option<(f32, V)> {
        let (mut la, mut lb) = (self.pose.inverse_apply(a), self.pose.inverse_apply(b));
        if let Some(s) = self.scale { la = scale_inverse(s, la); lb = scale_inverse(s, lb); }
        let d = sub(lb, la);
        let (t, ln) = match &self.geom {
            Geom::Box(h) => {
                let (t0, _) = seg_box(la, d, mul(*h, -1.0), *h)?;
                let p = add(la, mul(d, t0));
                let mut axis = 0usize;
                let mut best_d = f32::MAX;
                for k in 0..3 {
                    let gap = (h[k] - p[k].abs()).abs();
                    if gap < best_d { best_d = gap; axis = k; }
                }
                let mut n = [0.0f32; 3];
                n[axis] = if p[axis] >= 0.0 { 1.0 } else { -1.0 };
                if dot(n, d) > 0.0 { n[axis] = -n[axis]; }
                (t0, n)
            }
            Geom::Sphere(_r) => {
                let t0 = self.hit(a, b, false)?;
                let p = add(la, mul(d, t0));
                let len = dot(p, p).sqrt().max(1e-6);
                (t0, mul(p, 1.0 / len))
            }
            Geom::Capsule { half, .. } => {
                let t0 = self.hit(a, b, false)?;
                let p = add(la, mul(d, t0));
                let ax = [p[0].clamp(-*half, *half), 0.0, 0.0];
                let mut n = sub(p, ax);
                let len = dot(n, n).sqrt().max(1e-6);
                n = mul(n, 1.0 / len);
                (t0, n)
            }
            Geom::Convex { planes, .. } => {
                let (mut t0, mut t1) = (0.0f32, 1.0f32);
                let mut enter_n = [0.0f32, 1.0, 0.0];
                for pl in planes {
                    let n = [pl[0], pl[1], pl[2]];
                    let (dist, dn) = (dot(n, la) + pl[3], dot(n, d));
                    if dn.abs() < 1e-12 { if dist > 0.0 { return None; } continue; }
                    let t = -dist / dn;
                    if dn < 0.0 {
                        if t > t0 { t0 = t; enter_n = n; }
                    } else {
                        t1 = t1.min(t);
                    }
                    if t0 > t1 { return None; }
                }
                (t0, enter_n)
            }
            Geom::Mesh(m) => m.hit_normal(la, d)?,
            Geom::Height { .. } => {
                let t0 = self.hit(a, b, false)?;
                (t0, [0.0, 1.0, 0.0])
            }
        };
        let ln = if let Some(s) = self.scale { scale_inverse(s, ln) } else { ln };
        let mut wn = rot(self.pose.q, ln);
        let len = dot(wn, wn).sqrt().max(1e-6);
        wn = mul(wn, 1.0 / len);
        if dot(wn, sub(b, a)) > 0.0 {
            wn = mul(wn, -1.0);
        }
        Some((t, wn))
    }

    fn local_bounds(&self) -> (V, V) {
        match &self.geom {
            Geom::Box(h) => (mul(*h, -1.0), *h),
            Geom::Sphere(r) => ([-r; 3], [*r; 3]),
            Geom::Capsule { radius: r, half } => ([-half - r, -r, -r], [half + r, *r, *r]),
            Geom::Convex { .. } | Geom::Mesh(_) | Geom::Height { .. } => (self.lo, self.hi), // заполнены при чтении
        }
    }

    /// Консервативный квадрат расстояния от мировой точки `p` до формы (не больше `max_d2`).
    fn point_dist_sq(&self, p: V, max_d2: f32) -> f32 {
        if pt_box_dist_sq(p, self.lo, self.hi) >= max_d2 { return max_d2; }
        let mut lp = self.pose.inverse_apply(p);
        let scale_k = if let Some(s) = self.scale {
            lp = scale_inverse(s, lp);
            s.0[0].abs().min(s.0[1].abs()).min(s.0[2].abs()).max(1e-4)
        } else {
            1.0
        };
        let local_max_d2 = max_d2 / (scale_k * scale_k);
        let ld2 = match &self.geom {
            Geom::Box(h) => pt_box_dist_sq(lp, mul(*h, -1.0), *h),
            Geom::Sphere(r) => (dot(lp, lp).sqrt() - r).max(0.0).powi(2),
            Geom::Capsule { radius, half } => {
                let ax = lp[0].clamp(-*half, *half);
                let d = ((lp[0] - ax).powi(2) + lp[1] * lp[1] + lp[2] * lp[2]).sqrt();
                (d - radius).max(0.0).powi(2)
            }
            Geom::Convex { planes, .. } => {
                let mut max_sd = 0.0f32;
                for pl in planes {
                    let sd = pl[0] * lp[0] + pl[1] * lp[1] + pl[2] * lp[2] + pl[3];
                    if sd > max_sd { max_sd = sd; }
                }
                max_sd * max_sd
            }
            Geom::Mesh(m) => m.point_dist_sq(lp, local_max_d2),
            Geom::Height { rows, cols, dx, dz, h, holes } => {
                let (fr, fc) = (lp[0] / dx, lp[2] / dz);
                if fr < 0.0 || fc < 0.0 || fr >= (*rows - 1) as f32 || fc >= (*cols - 1) as f32 {
                    return max_d2;
                }
                let (r, c) = (fr as usize, fc as usize);
                let is_hole = |rr: usize, cc: usize| holes.get(rr * cols + cc).copied().unwrap_or(0) != 0;
                if is_hole(r, c) || is_hole(r + 1, c) || is_hole(r, c + 1) || is_hole(r + 1, c + 1) {
                    return max_d2;
                }
                let (u, v) = (fr - r as f32, fc - c as f32);
                let at = |rr: usize, cc: usize| h[rr * cols + cc];
                let y = at(r, c) * (1.0 - u) * (1.0 - v) + at(r + 1, c) * u * (1.0 - v) + at(r, c + 1) * (1.0 - u) * v + at(r + 1, c + 1) * u * v;
                (lp[1] - y).max(0.0).powi(2)
            }
        };
        (ld2 * scale_k * scale_k).min(max_d2)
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
            if !lo.iter().chain(&hi).all(|v| v.is_finite()) {
                big.push(i as u32);
                continue;
            }
            let (c0, c1) = (cell(lo), cell(hi));
            let dx = (c1.0 as i64) - (c0.0 as i64) + 1;
            let dz = (c1.1 as i64) - (c0.1 as i64) + 1;
            if dx <= 0 || dz <= 0 || dx.saturating_mul(dz) > MAX_CELLS { big.push(i as u32); continue; }
            for x in c0.0..=c1.0 { for z in c0.1..=c1.1 { grid.entry((x, z)).or_default().push(i as u32); } }
        }
        Geometry { shapes, grid, big, skipped }
    }

    /// Потокобезопасный thread-local scratch-буфер с generation-stamp (H6.7): 0 аллокаций на raycast/capsule_sweep.
    fn with_dedup_cands<R>(&self, fill: impl FnOnce(&mut Vec<u32>, &mut Vec<u32>, u32), f: impl FnOnce(&[u32]) -> R) -> R {
        use std::cell::RefCell;
        struct Scratch { stamps: Vec<u32>, gen: u32, cands: Vec<u32> }
        thread_local! {
            static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch { stamps: Vec::new(), gen: 0, cands: Vec::new() });
        }
        SCRATCH.with(|cell| {
            let mut sc = cell.borrow_mut();
            if sc.stamps.len() < self.shapes.len() {
                sc.stamps.resize(self.shapes.len(), 0);
            }
            sc.gen = sc.gen.wrapping_add(1);
            if sc.gen == 0 {
                sc.stamps.fill(0);
                sc.gen = 1;
            }
            let gen = sc.gen;
            sc.cands.clear();
            let Scratch { stamps, cands, .. } = &mut *sc;
            for &i in &self.big {
                let idx = i as usize;
                if stamps[idx] != gen {
                    stamps[idx] = gen;
                    cands.push(i);
                }
            }
            fill(cands, stamps, gen);
            f(cands)
        })
    }

    fn query(&self, a: V, b: V, any: bool) -> Option<f32> {
        let (c0, c1) = (cell([a[0].min(b[0]), 0.0, a[2].min(b[2])]), cell([a[0].max(b[0]), 0.0, a[2].max(b[2])]));
        let d = sub(b, a);
        let inv = inv_dir(d);
        self.with_dedup_cands(|cands, stamps, gen| {
            for x in c0.0..=c1.0 { for z in c0.1..=c1.1 {
                let lo = [x as f32 * CELL, f32::MIN / 2.0, z as f32 * CELL];
                let hi = [lo[0] + CELL, f32::MAX / 2.0, lo[2] + CELL];
                if seg_box_inv(a, inv, lo, hi).is_none() { continue; }
                if let Some(v) = self.grid.get(&(x, z)) {
                    for &i in v {
                        let idx = i as usize;
                        if stamps[idx] != gen {
                            stamps[idx] = gen;
                            cands.push(i);
                        }
                    }
                }
            }}
        }, |cand| {
            let mut best: Option<f32> = None;
            for &i in cand {
                let s = &self.shapes[i as usize];
                let Some((t0, _)) = seg_box_inv(a, inv, s.lo, s.hi) else { continue };
                if best.is_some_and(|bb| t0 > bb) { continue; }
                if let Some(t) = s.hit(a, b, any) {
                    if any { return Some(t); }
                    best = Some(best.map_or(t, |bb| bb.min(t)));
                }
            }
            best
        })
    }

    /// Ближайшее пересечение отрезка a→b с геометрией: доля пути t ∈ [0, 1].
    pub fn raycast(&self, a: V, b: V) -> Option<f32> { self.query(a, b, false) }
    /// Ближайшее пересечение отрезка a→b с мировой нормалью поверхности (для физического скольжения в `wf-sim`).
    pub fn raycast_normal(&self, a: V, b: V) -> Option<(f32, V)> {
        let (c0, c1) = (cell([a[0].min(b[0]), 0.0, a[2].min(b[2])]), cell([a[0].max(b[0]), 0.0, a[2].max(b[2])]));
        let d = sub(b, a);
        let inv = inv_dir(d);
        self.with_dedup_cands(|cands, stamps, gen| {
            for x in c0.0..=c1.0 { for z in c0.1..=c1.1 {
                let lo = [x as f32 * CELL, f32::MIN / 2.0, z as f32 * CELL];
                let hi = [lo[0] + CELL, f32::MAX / 2.0, lo[2] + CELL];
                if seg_box_inv(a, inv, lo, hi).is_none() { continue; }
                if let Some(v) = self.grid.get(&(x, z)) {
                    for &i in v {
                        let idx = i as usize;
                        if stamps[idx] != gen {
                            stamps[idx] = gen;
                            cands.push(i);
                        }
                    }
                }
            }}
        }, |cand| {
            let mut best: Option<(f32, V)> = None;
            for &i in cand {
                let s = &self.shapes[i as usize];
                let Some((t0, _)) = seg_box_inv(a, inv, s.lo, s.hi) else { continue };
                if best.is_some_and(|(bb, _)| t0 > bb) { continue; }
                if let Some((t, n)) = s.hit_with_normal(a, b) {
                    if best.is_none_or(|(bb, _)| t < bb) { best = Some((t, n)); }
                }
            }
            best
        })
    }
    /// Перекрыт ли отрезок a→b хоть одной формой (быстрее `raycast`: выход на первом пересечении).
    pub fn blocked(&self, a: V, b: V) -> bool { self.query(a, b, true).is_some() }

    fn candidates_box(&self, lo: V, hi: V) -> Vec<u32> {
        let (c0, c1) = (cell(lo), cell(hi));
        let mut cand: Vec<u32> = self.big.clone();
        for x in c0.0..=c1.0 {
            for z in c0.1..=c1.1 {
                if let Some(v) = self.grid.get(&(x, z)) {
                    cand.extend_from_slice(v);
                }
            }
        }
        cand.sort_unstable();
        cand.dedup();
        cand.retain(|&i| {
            let s = &self.shapes[i as usize];
            s.hi[0] >= lo[0] && s.lo[0] <= hi[0]
                && s.hi[1] >= lo[1] && s.lo[1] <= hi[1]
                && s.hi[2] >= lo[2] && s.lo[2] <= hi[2]
        });
        cand
    }

    /// Точное расстояние от точки `p` до ближайшей поверхности коллизии (ограничено сверху `max_dist`).
    pub fn point_distance(&self, p: V, max_dist: f32) -> f32 {
        let lo = [p[0] - max_dist, p[1] - max_dist, p[2] - max_dist];
        let hi = [p[0] + max_dist, p[1] + max_dist, p[2] + max_dist];
        let cand = self.candidates_box(lo, hi);
        let mut best_d2 = max_dist * max_dist;
        for i in cand {
            let d2 = self.shapes[i as usize].point_dist_sq(p, best_d2);
            if d2 < best_d2 { best_d2 = d2; }
            if best_d2 <= 1e-6 { return 0.0; }
        }
        best_d2.sqrt()
    }

    /// Горизонтальный градиент расстояния до стен в точке `p` (направлен к центру прохода).
    pub fn clearance_gradient_xz(&self, p: V, max_dist: f32) -> [f32; 2] {
        let eps = 0.35f32;
        let dx = self.point_distance([p[0] + eps, p[1], p[2]], max_dist)
            - self.point_distance([p[0] - eps, p[1], p[2]], max_dist);
        let dz = self.point_distance([p[0], p[1], p[2] + eps], max_dist)
            - self.point_distance([p[0], p[1], p[2] - eps], max_dist);
        [dx / (2.0 * eps), dz / (2.0 * eps)]
    }

    /// 3D sweep вертикальной капсулы `cap` вдоль пути ног `a -> b`. Возвращает `Some(t)` (`t ∈ [0, 1]`)
    /// первого столкновения или `None`, если весь объём пролёта чист.
    pub fn capsule_sweep(&self, a: V, b: V, cap: Capsule) -> Option<f32> {
        let r = cap.radius;
        let y_bot = r;
        let y_top = (cap.height - r).max(r);
        let y_mid = 0.5 * (y_bot + y_top);
        let pad = r + 0.05;
        let lo = [
            a[0].min(b[0]) - pad,
            a[1].min(b[1]) - 0.05,
            a[2].min(b[2]) - pad,
        ];
        let hi = [
            a[0].max(b[0]) + pad,
            a[1].max(b[1]) + cap.height + 0.05,
            a[2].max(b[2]) + pad,
        ];
        let mut cand = self.candidates_box(lo, hi);
        if cand.is_empty() { return None; }
        // H6.17: сортируем кандидатов по близости AABB к старту `a` для раннего выхода.
        cand.sort_unstable_by(|&i, &j| {
            let da = pt_box_dist_sq(a, self.shapes[i as usize].lo, self.shapes[i as usize].hi);
            let db = pt_box_dist_sq(a, self.shapes[j as usize].lo, self.shapes[j as usize].hi);
            da.total_cmp(&db)
        });

        let d = sub(b, a);
        let inv = inv_dir(d);
        let seg_len = dot(d, d).sqrt();
        let mut best_t: Option<f32> = None;

        // 1. Быстрые осевые лучи на 3 высотах капсулы (ловят тонкие перегородки/стекло).
        if seg_len > 1e-4 {
            for oy in [y_bot, y_mid, y_top] {
                let pa = [a[0], a[1] + oy, a[2]];
                let pb = [b[0], b[1] + oy, b[2]];
                for &i in &cand {
                    let s = &self.shapes[i as usize];
                    let Some((t0, _)) = seg_box_inv(pa, inv, s.lo, s.hi) else { continue };
                    if best_t.is_some_and(|bt| t0 > bt) { continue; }
                    if let Some(t) = s.hit(pa, pb, false) {
                        best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
                    }
                }
            }
        }

        // 2. Объёмное сферо-трассирование вдоль `a -> b` (ловит узкие косяки, углы и притолоки).
        let r_hit = (r - 0.015).max(0.05);
        let r_hit2 = r_hit * r_hit;
        let max_s = seg_len * best_t.unwrap_or(1.0);
        let min_step = (r * 0.45).max(0.15);
        let max_step = (r * 0.90).max(0.25);
        let mut s_cur = 0.0f32;
        loop {
            let t = if seg_len > 1e-4 { (s_cur / seg_len).min(1.0) } else { 0.0 };
            let foot = add(a, mul(d, t));
            let mut min_d2 = (r + max_step).powi(2);
            for oy in [y_bot, y_mid, y_top] {
                let center = [foot[0], foot[1] + oy, foot[2]];
                for &i in &cand {
                    let s = &self.shapes[i as usize];
                    if pt_box_dist_sq(center, s.lo, s.hi) >= min_d2 { continue; }
                    let d2 = s.point_dist_sq(center, min_d2);
                    if d2 < min_d2 { min_d2 = d2; }
                    if min_d2 < r_hit2 {
                        return Some(best_t.map_or(t, |bt| bt.min(t)));
                    }
                }
            }
            if s_cur >= max_s || seg_len <= 1e-4 { break; }
            let clear = (min_d2.sqrt() - r).max(0.0);
            let advance = clear.clamp(min_step, max_step);
            s_cur = (s_cur + advance).min(max_s);
        }
        best_t
    }

    pub fn capsule_blocked(&self, a: V, b: V, cap: Capsule) -> bool {
        self.capsule_sweep(a, b, cap).is_some()
    }

    /// 3D sweep для ходового коридора (приподнятая капсула `y = +0.35 .. +1.68 м`):
    /// не цепляет сам пол, ступени лестниц и низкие пороги в `t = 0.00`, но ловит все стены,
    /// колонны, дверные косяки и притолоки.
    pub fn corridor_sweep(&self, a: V, b: V, radius: f32) -> Option<f32> {
        let lift = if (b[1] - a[1]).abs() > 0.8 { 0.55f32 } else { 0.35f32 };
        let cap = Capsule { radius, height: (1.68 - lift).max(radius * 2.0) };
        self.capsule_sweep([a[0], a[1] + lift, a[2]], [b[0], b[1] + lift, b[2]], cap)
    }

    pub fn shapes(&self) -> usize { self.shapes.len() }
    pub fn infos(&self) -> impl Iterator<Item = &ShapeInfo> { self.shapes.iter().map(|s| &s.info) }
    pub fn shape_bounds(&self) -> impl Iterator<Item = (&ShapeInfo, V, V)> {
        self.shapes.iter().map(|s| (&s.info, s.lo, s.hi))
    }

    /// Diagnostic helper: returns shapes within `radius` of world point `p` with their `(ShapeInfo, lo, hi, dist)`.
    pub fn shapes_near(&self, p: V, radius: f32) -> Vec<(ShapeInfo, V, V, f32)> {
        let lo = [p[0] - radius, p[1] - radius, p[2] - radius];
        let hi = [p[0] + radius, p[1] + radius, p[2] + radius];
        let cand = self.candidates_box(lo, hi);
        let r2 = radius * radius;
        let mut out = Vec::new();
        for i in cand {
            let s = &self.shapes[i as usize];
            let d2 = s.point_dist_sq(p, r2);
            if d2 < r2 {
                out.push((s.info, s.lo, s.hi, d2.sqrt()));
            }
        }
        out.sort_by(|a, b| a.3.total_cmp(&b.3));
        out
    }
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
        let ok = (0..n.min(8) as u64).all(|i| ptr.checked_add(8 * i).and_then(|addr| r.q(addr)).and_then(|a| a.checked_add(8).and_then(|aa| r.u16(aa))).is_some_and(|t| t == T_STATIC || t == T_DYNAMIC));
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
        if self.last.is_empty() {
            self.last = statics;
            return Ok(true);
        }
        // В бою разрушаемые ящики/обломки постоянно удаляют по 1–10 статических актёров PhysX;
        // игнорируем мелкий шум и перечитываем статический мир только при смене уровня или крупной догрузке комнат.
        let count_diff = statics.len().abs_diff(self.last.len());
        let significant = if self.last.len() > 200 {
            let added = statics.iter().filter(|a| self.last.binary_search(a).is_err()).count();
            count_diff >= 48 || added >= 32
        } else {
            statics != self.last
        };
        if significant {
            self.last = statics;
        }
        Ok(significant)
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

    /// Быстрое чтение живого локального слоя `Dynamic Obstacle` в радиусе `radius` м вокруг `center`
    /// без инвалидации статического кэша тайлов. Исключает мелкие обломки (`< DYN_MIN_EXTENT`) и позиции NPC/игрока.
    pub fn read_dynamic_near(
        mem: &impl Memory,
        physx_base: u64,
        center: V,
        radius: f32,
        exclude_positions: &[V],
        door_boxes: &[(V, V)],
        cache: &mut MeshCache,
    ) -> Result<Vec<DynamicObstacle>, String> {
        let r = Rd(mem);
        let phys = np_physics(&r, physx_base)?;
        let (sp, sn) = (r.q(phys + 8).ok_or("NpPhysics: сцены")?, r.u32(phys + 0x10).ok_or("NpPhysics: сцены")?);
        let r2 = radius * radius;
        let mut shapes = Vec::new();
        for si in 0..sn.min(16) as u64 {
            let Some((ap, an)) = r.q(sp + 8 * si).and_then(|s| actor_array(&r, s)) else { continue };
            let Some(list) = r.bytes(ap, an as usize * 8) else { continue };
            for c in list.chunks_exact(8) {
                let actor = u64::from_le_bytes(c.try_into().unwrap());
                if r.u16(actor + 8) != Some(T_DYNAMIC) { continue; }
                let Some(pose) = r.iso(actor + 0x90) else { continue };
                let d2 = (pose.p[0] - center[0]).powi(2) + (pose.p[1] - center[1]).powi(2) + (pose.p[2] - center[2]).powi(2);
                if d2 > r2 { continue; }
                let _ = read_actor(&r, actor, &is_dynamic_obstacle, cache, &mut shapes);
            }
        }
        let mut out = Vec::new();
        for s in shapes {
            let (llo, lhi) = s.local_bounds();
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for c in 0..8 {
                let mut v = [
                    if c & 1 == 0 { llo[0] } else { lhi[0] },
                    if c & 2 == 0 { llo[1] } else { lhi[1] },
                    if c & 4 == 0 { llo[2] } else { lhi[2] },
                ];
                if let Some(sc) = s.scale { v = scale_apply(sc, v); }
                let w = s.pose.apply(v);
                for k in 0..3 { lo[k] = lo[k].min(w[k]); hi[k] = hi[k].max(w[k]); }
            }
            let ext = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
            if ext < DYN_MIN_EXTENT || ext > 25.0 { continue; }
            let mid = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];
            if exclude_positions.iter().any(|&ep| (ep[0] - mid[0]).hypot(ep[2] - mid[2]) < 0.85 && (ep[1] + 0.9 - mid[1]).abs() < 1.3) {
                continue;
            }
            let near_door = door_boxes.iter().any(|&(dlo, dhi)| {
                hi[0] >= dlo[0] - 0.8 && lo[0] <= dhi[0] + 0.8
                    && hi[1] >= dlo[1] - 0.8 && lo[1] <= dhi[1] + 0.8
                    && hi[2] >= dlo[2] - 0.8 && lo[2] <= dhi[2] + 0.8
            });
            let kind = classify_dynamic_box(lo, hi, center[1], near_door);
            let shape = match &s.geom {
                Geom::Box(h) => DynamicShape::Box(*h),
                Geom::Sphere(r) => DynamicShape::Sphere(*r),
                Geom::Capsule { radius, half } => DynamicShape::Capsule { radius: *radius, half: *half },
                Geom::Convex { verts, faces, .. } if !verts.is_empty() => {
                    let scaled_verts = match s.scale {
                        Some(sc) => verts.iter().map(|&v| scale_apply(sc, v)).collect(),
                        None => verts.clone(),
                    };
                    DynamicShape::Convex { verts: scaled_verts, faces: faces.clone() }
                }
                _ => DynamicShape::Aabb,
            };
            out.push(DynamicObstacle { lo, hi, kind, pose: Some(s.pose), shape: Some(shape) });
        }
        Ok(out)
    }

    pub fn from_tris(tris: Vec<[V; 3]>) -> Self {
        let mesh = Mesh::new(tris);
        let (lo, hi) = (mesh.nodes[0].lo, mesh.nodes[0].hi);
        let shape = Shape {
            geom: Geom::Mesh(Arc::new(mesh)),
            pose: Iso { q: [0.0, 0.0, 0.0, 1.0], p: [0.0; 3] },
            scale: None,
            lo,
            hi,
            info: ShapeInfo { kind: Kind::Mesh, dynamic: false, flags: FLAG_SCENE_QUERY, query: [0; 4] },
        };
        Geometry::from_shapes(vec![shape], 0)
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
            let nb_edges = u16::from_le_bytes([hb[0], hb[1]]) as usize;
            let (nv, np) = (hb[2] as usize, hb[3] as usize);
            let polys = u64::from_le_bytes(hb[4..12].try_into().unwrap());
            let base_len = np * 20 + nv * 12;
            let data = r.bytes(polys, base_len)?;
            let fl = |o: usize| f32::from_le_bytes(data[o..o + 4].try_into().unwrap());
            let planes: Vec<[f32; 4]> = (0..np).map(|i| std::array::from_fn(|k| fl(i * 20 + k * 4))).collect();
            (lo, hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            let mut verts = Vec::with_capacity(nv);
            for i in 0..nv {
                let v = [fl(np * 20 + i * 12), fl(np * 20 + i * 12 + 4), fl(np * 20 + i * 12 + 8)];
                for k in 0..3 { lo[k] = lo[k].min(v[k]); hi[k] = hi[k].max(v[k]); }
                verts.push(v);
            }
            if nv == 0 || planes.is_empty() { return None; }
            let mut max_vref_end = 0usize;
            let mut poly_refs = Vec::with_capacity(np);
            let mut refs_ok = true;
            for i in 0..np {
                let po = i * 20;
                let vref = u16::from_le_bytes([data[po + 16], data[po + 17]]) as usize;
                let nverts = data[po + 18] as usize;
                if nverts < 3 || nverts > nv {
                    refs_ok = false;
                    break;
                }
                max_vref_end = max_vref_end.max(vref.saturating_add(nverts));
                poly_refs.push((vref, nverts));
            }
            let faces = if refs_ok && max_vref_end > 0 && max_vref_end <= 4096 {
                let vdata_off = base_len + nb_edges * 2 + nv * 3;
                if let Some(vdata) = r.bytes(polys + vdata_off as u64, max_vref_end) {
                    let mut parsed = Vec::with_capacity(np);
                    let mut all_valid = true;
                    for &(vref, nverts) in &poly_refs {
                        let sl = &vdata[vref..vref + nverts];
                        if sl.iter().any(|&idx| (idx as usize) >= nv) {
                            all_valid = false;
                            break;
                        }
                        parsed.push(sl.to_vec());
                    }
                    if all_valid { parsed } else { Vec::new() }
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            (Geom::Convex { planes, verts, faces }, mesh_scale()?)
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
                    let isz = if wide { 4 } else { 2 };
                    let ib = r.bytes(tp, nt as usize * 3 * isz)?;
                    // shortcut: disk mesh cache disabled, re-enable once 3D orientation stabilizes
                    let verts: Vec<V> = vb.chunks_exact(12).map(|c| std::array::from_fn(|k| f32::from_le_bytes(c[k * 4..k * 4 + 4].try_into().unwrap()))).collect();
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
            let mut h = Vec::with_capacity(rows * cols);
            let mut holes = Vec::with_capacity(rows * cols);
            let (mut mn, mut mx) = (f32::MAX, f32::MIN);
            for c in sb.chunks_exact(4) {
                let raw_h = i16::from_le_bytes([c[0], c[1]]);
                let mat0 = c[2] & 0x7F;
                let hole = u8::from(mat0 == 127 || raw_h <= -30000);
                let y = raw_h as f32 * hs;
                if hole == 0 {
                    mn = mn.min(y);
                    mx = mx.max(y);
                }
                h.push(y);
                holes.push(hole);
            }
            if mn > mx { (mn, mx) = (0.0, 0.0); }
            (lo, hi) = ([0.0, mn, 0.0], [(rows - 1) as f32 * dx, mx, (cols - 1) as f32 * dz]);
            (Geom::Height { rows, cols, dx, dz, h, holes }, None)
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
        let convex = shape(Geom::Convex { planes: cube, verts: vec![], faces: vec![] }, Iso { q: ID.q, p: [30.0, 1.0, 0.0] }, None, [-1.0; 3], [1.0; 3], Kind::Convex);
        let capsule = shape(Geom::Capsule { radius: 0.5, half: 1.0 }, Iso { q: ID.q, p: [40.0, 1.0, 0.0] }, None, [0.0; 3], [0.0; 3], Kind::Capsule);
        let sphere = shape(Geom::Sphere(0.5), Iso { q: ID.q, p: [50.0, 1.0, 0.0] }, None, [0.0; 3], [0.0; 3], Kind::Sphere);
        // Карта высот 3×3 с шагом 1 м и холмом 2 м в центре, начало в (60, 0, -1).
        let hill = shape(Geom::Height { rows: 3, cols: 3, dx: 1.0, dz: 1.0, h: vec![0., 0., 0., 0., 2., 0., 0., 0., 0.], holes: vec![0; 9] },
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

    #[test]
    fn mesh_bvh_binary_and_geometry_snap_binary_roundtrip_and_raycast_normal() {
        let wall = shape(Geom::Box([0.1, 1.5, 2.0]), Iso { q: ID.q, p: [5.0, 1.5, 0.0] }, None, [0.0; 3], [0.0; 3], Kind::Box);
        let quad = Mesh::new(vec![
            [[0.0, 0.0, -1.0], [0.0, 2.0, -1.0], [0.0, 2.0, 1.0]],
            [[0.0, 0.0, -1.0], [0.0, 2.0, 1.0], [0.0, 0.0, 1.0]],
        ]);
        let bvh_bytes = quad.to_bvh_bytes(b"WFM1");
        let restored = Mesh::from_bvh_bytes(&bvh_bytes).expect("BVH binary decode");
        assert_eq!(restored.triangles(), quad.triangles());
        assert_eq!(restored.hit([-2.0, 1.0, 0.0], [4.0, 0.0, 0.0], false), quad.hit([-2.0, 1.0, 0.0], [4.0, 0.0, 0.0], false));

        let g = Geometry::from_shapes(vec![wall], 0);
        let (t, n) = g.raycast_normal([0.0, 1.0, 0.0], [10.0, 1.0, 0.0]).expect("box hit normal");
        assert!((t - 0.49).abs() < 1e-3, "t={t}");
        assert!(n[0] < -0.9 && n[1].abs() < 0.1 && n[2].abs() < 0.1, "normal={n:?}");

        let snap = g.export_snap_box([3.0, -1.0, -3.0], [7.0, 4.0, 3.0]);
        let bin = snap.to_bytes();
        assert_eq!(&bin[0..4], b"WFG2");
        let snap2 = GeometrySnap::from_bytes(&bin).expect("WFG2 decode");
        let g2 = Geometry::from_snap(snap2);
        assert_eq!(g2.shape_count(), 1);
        assert!(g2.blocked([0.0, 1.0, 0.0], [10.0, 1.0, 0.0]));
    }

    #[test]
    fn wfg2_roundtrip_preserves_heightfield_holes_and_convex_verts_faces() {
        let convex = shape(
            Geom::Convex {
                planes: vec![[0.0, 1.0, 0.0, -1.0]],
                verts: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
                faces: vec![vec![0, 1, 2], vec![0, 1, 3]],
            },
            ID,
            None,
            [0.0; 3],
            [1.0; 3],
            Kind::Convex,
        );
        let hf = shape(
            Geom::Height {
                rows: 2,
                cols: 2,
                dx: 2.0,
                dz: 2.0,
                h: vec![0.0, 1.0, -32768.0, 2.0],
                holes: vec![0, 0, 1, 0],
            },
            ID,
            None,
            [0.0, 0.0, 0.0],
            [2.0, 2.0, 2.0],
            Kind::HeightField,
        );
        let g = Geometry::from_shapes(vec![convex, hf], 0);
        let bin = g.export_snap().to_bytes();
        assert_eq!(&bin[0..4], b"WFG2");
        // Legacy WFG1 header must be rejected.
        let mut legacy = bin.clone();
        legacy[3] = b'1';
        assert!(GeometrySnap::from_bytes(&legacy).is_none());

        let decoded = GeometrySnap::from_bytes(&bin).expect("WFG2 decode");
        assert_eq!(decoded.shapes.len(), 2);
        match &decoded.shapes[0].geom {
            GeomSnap::Convex { planes, verts, faces } => {
                assert_eq!(planes.len(), 1);
                assert_eq!(verts.len(), 4);
                assert_eq!(faces, &vec![vec![0, 1, 2], vec![0, 1, 3]]);
            }
            _ => panic!("expected Convex"),
        }
        match &decoded.shapes[1].geom {
            GeomSnap::Height { rows, cols, holes, .. } => {
                assert_eq!((*rows, *cols), (2, 2));
                assert_eq!(holes, &vec![0, 0, 1, 0]);
            }
            _ => panic!("expected Height"),
        }
    }

    #[test]
    fn capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray() {
        let box_tris = |lo: V, hi: V| -> Vec<[V; 3]> {
            let [x0, y0, z0] = lo;
            let [x1, y1, z1] = hi;
            vec![
                [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0]], [[x0, y0, z0], [x1, y1, z0], [x0, y1, z0]],
                [[x0, y0, z1], [x1, y1, z1], [x1, y0, z1]], [[x0, y0, z1], [x0, y1, z1], [x1, y1, z1]],
                [[x0, y0, z0], [x0, y1, z1], [x0, y0, z1]], [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1]],
                [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1]], [[x1, y0, z0], [x1, y1, z1], [x1, y1, z0]],
                [[x0, y0, z0], [x1, y0, z1], [x1, y0, z0]], [[x0, y0, z0], [x0, y0, z1], [x1, y0, z1]],
                [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1]], [[x0, y1, z0], [x1, y1, z1], [x0, y1, z1]],
            ]
        };
        let post = Geometry::from_tris(box_tris([0.22, 0.0, 2.9], [0.40, 2.5, 3.1]));
        assert!(post.raycast([0.0, 1.0, 0.0], [0.0, 1.0, 6.0]).is_none());
        assert!(post.capsule_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 6.0], Capsule::STANDING).is_some(), "standing capsule must catch narrow doorframe post");

        let lintel = Geometry::from_tris(box_tris([-2.0, 1.45, 2.9], [2.0, 2.0, 3.1]));
        assert!(lintel.raycast([0.0, 1.0, 0.0], [0.0, 1.0, 6.0]).is_none());
        assert!(lintel.capsule_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 6.0], Capsule::STANDING).is_some(), "standing capsule must catch 1.45m lintel");
        assert!(lintel.capsule_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 6.0], Capsule::AIRBORNE).is_none(), "airborne/roll capsule must pass under 1.45m lintel");

        // Пол и невысокая ступень/уклон на уровне ног не должны давать ложный клип в `corridor_sweep`,
        // тогда как косяк и притолока 1.45 м обязаны ловиться.
        let floor_and_step = Geometry::from_tris(vec![
            [[-4.0, 0.0, -1.0], [4.0, 0.0, -1.0], [4.0, 0.0, 8.0]],
            [[-4.0, 0.0, -1.0], [4.0, 0.0, 8.0], [-4.0, 0.0, 8.0]],
            [[-4.0, 0.18, 2.0], [4.0, 0.18, 2.0], [4.0, 0.18, 4.0]],
            [[-4.0, 0.18, 2.0], [4.0, 0.18, 4.0], [-4.0, 0.18, 4.0]],
        ]);
        assert!(floor_and_step.corridor_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 6.0], 0.36).is_none(), "corridor_sweep must ignore floor and small step");
        assert!(post.corridor_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 6.0], 0.36).is_some(), "corridor_sweep must catch doorframe post");
        assert!(lintel.corridor_sweep([0.0, 0.0, 0.0], [0.0, 0.0, 6.0], 0.36).is_some(), "corridor_sweep must catch 1.45m lintel");
    }

    #[test]
    fn clearance_field_roundtrips_binary_and_points_gradient_toward_corridor_center() {
        let wall = |x: f32| vec![
            [[x, 0.0, -1.0], [x, 0.0, 12.0], [x, 3.0, 12.0]],
            [[x, 0.0, -1.0], [x, 3.0, 12.0], [x, 3.0, -1.0]],
        ];
        let mut tris = Vec::new();
        tris.extend(wall(-1.5));
        tris.extend(wall(1.5));
        let g = Geometry::from_tris(tris);
        let floor_pts = [[0.0, 0.0, 0.0], [0.0, 0.0, 5.0], [0.0, 0.0, 10.0]];
        let identity = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        let tile = crate::TilePlacement {
            tile_id: "test_corridor".into(),
            matrix: identity,
            inv_matrix: identity,
            world_lo: [-2.0, -0.5, -1.0],
            world_hi: [2.0, 3.5, 12.0],
            verts_n: 3,
            edges_n: 0,
        };
        let cf = ClearanceField::build_for_tile(&tile, &floor_pts, &g);
        let bytes = cf.to_bytes();
        let cf2 = ClearanceField::from_bytes(&bytes).expect("WFC1 binary roundtrip");
        let c_mid = cf2.query_local([0.0, 1.0, 5.0]).expect("center voxel");
        let c_wall = cf2.query_local([1.0, 1.0, 5.0]).expect("near-wall voxel");
        assert!(c_mid > c_wall + 0.35, "center clearance {c_mid} must exceed near-wall {c_wall}");
        let grad = cf2.gradient_xz_local([1.0, 1.0, 5.0]);
        assert!(grad[0] < -0.1, "gradient near +X wall must push toward -X center, got {grad:?}");
    }

    #[test]
    fn dynamic_obstacle_filter_keeps_void_barriers_and_doors_while_excluding_npcs_and_view_meshes() {
        let mk = |kind, dynamic, flags, q0| ShapeInfo { kind, dynamic, flags, query: [q0, 0, 0, 0] };
        // Реальные маски из живого Void (PID 39864): барьеры/двери/колонны.
        assert!(is_dynamic_obstacle(&mk(Kind::Box, true, 0x03, 0x433c_0ecd)));
        assert!(is_dynamic_obstacle(&mk(Kind::Mesh, true, 0x03, 0x033c_0eef)));
        assert!(is_dynamic_obstacle(&mk(Kind::Convex, true, 0x03, 0x03bc_0ecd)));
        // Отсекаем статику, триггеры, view-only (0x02) и капсулы NPC/ragdoll (0x0b / Capsule).
        assert!(!is_dynamic_obstacle(&mk(Kind::Box, false, 0x03, 0x433c_0ecd)));
        assert!(!is_dynamic_obstacle(&mk(Kind::Mesh, true, 0x02, 0x0000_0022)));
        assert!(!is_dynamic_obstacle(&mk(Kind::Capsule, true, 0x0b, 0x0200_1acd)));
        assert!(!is_dynamic_obstacle(&mk(Kind::Capsule, true, 0x02, 0x0001_00ee)));
        assert!(!is_dynamic_obstacle(&mk(Kind::Box, true, 0x07, 0x433c_0ecd)));

        // Классификация по 3D-габаритам.
        assert_eq!(classify_dynamic_box([-1.0, 0.0, 4.0], [1.0, 1.4, 4.5], 0.0, false), DynamicObstacleKind::PopUpBarrier);
        assert_eq!(classify_dynamic_box([-0.6, 0.0, 4.0], [0.6, 3.2, 4.8], 0.0, false), DynamicObstacleKind::TallPillar);
        assert_eq!(classify_dynamic_box([-1.5, 0.0, 4.0], [1.5, 3.0, 4.3], 0.0, true), DynamicObstacleKind::DoorLeaf);
    }

    #[test]
    fn tile_surface_graph_extracts_multifloor_physx_excludes_roof_and_pit_and_roundtrips_compactly() {
        let quad_y = |x0: f32, x1: f32, z0: f32, z1: f32, y: f32| vec![
            [[x0, y, z0], [x1, y, z0], [x1, y, z1]],
            [[x0, y, z0], [x1, y, z1], [x0, y, z1]],
        ];
        let mut tris = Vec::new();
        tris.extend(quad_y(0.0, 12.0, 0.0, 8.0, 0.0));     // валидный 1 floor
        tris.extend(quad_y(0.0, 12.0, 0.0, 8.0, 4.5));     // валидный 2 floor
        tris.extend(quad_y(0.0, 12.0, 0.0, 8.0, 14.0));    // наружная крыша (> nav_max_y + 4.0) — отбрасывается
        tris.extend(quad_y(0.0, 12.0, 0.0, 8.0, -6.0));    // дно Respawn Pit (< nav_min_y - 1.5) — отбрасывается
        let geom = Geometry::from_tris(tris);
        let tp = crate::TilePlacement {
            tile_id: "test_multifloor".into(),
            matrix: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            inv_matrix: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            world_lo: [0.0, -6.0, 0.0],
            world_hi: [12.0, 14.0, 8.0],
            verts_n: 8,
            edges_n: 8,
        };
        let nav_verts = vec![
            [1.0, 0.0, 1.0], [11.0, 0.0, 7.0],
            [1.0, 4.5, 1.0], [11.0, 4.5, 7.0],
        ];
        let sg = TileSurfaceGraph::build_for_tile(&tp, &nav_verts, &geom);
        assert!(sg.nodes.iter().any(|p| p[1].abs() < 0.3), "must extract 1 floor walkable surface");
        assert!(sg.nodes.iter().any(|p| (p[1] - 4.5).abs() < 0.3), "must extract 2 floor walkable surface");
        assert!(sg.nodes.iter().all(|p| p[1] <= 8.6 && p[1] >= -1.6), "must exclude exterior roof (14m) and pit (-6m): {:?}", sg.nodes);
        let bytes = sg.to_bytes();
        assert!(bytes.len() <= 40 * 1024, "compact per-Tile PhysX Surface Graph must stay <= 40 KB, got {} B", bytes.len());
        let rt = TileSurfaceGraph::from_bytes(&bytes).expect("roundtrip WFSG");
        assert_eq!(rt.nodes.len(), sg.nodes.len());
        assert_eq!(rt.walk_edges.len(), sg.walk_edges.len());
    }

    #[test]
    fn mesh_bvh_handles_degenerate_and_deep_meshes_without_stack_overflow() {
        // Coincident triangles + exponentially skewed triangles that would blow recursive SAH stacks.
        let mut tris = vec![[[1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [1.0, 2.0, 3.0]]; 1024];
        for i in 0..1024 {
            let x = (i as f32) * 1e-4;
            tris.push([[x, 0.0, 0.0], [x + 0.5, 0.0, 0.0], [x, 0.0, 0.5]]);
        }
        let mesh = Mesh::new(tris);
        assert_eq!(mesh.triangles(), 2048);
        assert!(mesh.hit([0.1, 1.0, 0.1], [0.0, -2.0, 0.0], true).is_some());
    }

    #[test]
    fn geometry_from_shapes_handles_extreme_and_non_finite_bounds() {
        let info = ShapeInfo { kind: Kind::Box, dynamic: false, flags: 3, query: [0; 4] };
        let huge = Shape {
            geom: Geom::Box([1.0e20, 1.0, 1.0e20]),
            pose: Iso { q: [0.0, 0.0, 0.0, 1.0], p: [0.0, 0.0, 0.0] },
            scale: None,
            lo: [0.0; 3],
            hi: [0.0; 3],
            info,
        };
        let nan_shape = Shape {
            geom: Geom::Box([1.0, 1.0, 1.0]),
            pose: Iso { q: [0.0, 0.0, 0.0, 1.0], p: [f32::NAN, 0.0, f32::INFINITY] },
            scale: None,
            lo: [0.0; 3],
            hi: [0.0; 3],
            info,
        };
        let g = Geometry::from_shapes(vec![huge, nan_shape], 0);
        assert_eq!(g.shape_count(), 2);
        assert_eq!(g.big.len(), 2);
    }
}

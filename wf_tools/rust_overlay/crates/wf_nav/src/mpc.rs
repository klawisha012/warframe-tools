//! Параллельный многошаговый кинематический планировщик (Receding-Horizon / MPC) поверх
//! `PhysX` (`Geometry`) + `WorldClearance` + `DynamicObstacle`.
//!
//! Работает в выделенном фоновом потоке (`MpcWorker`), не блокируя 50 Гц цикл `walk.rs`
//! и 250 Гц арбитр ввода `input_arbiter.rs`.
//! На каждом цикле просчитывает дерево из 2–3 связных манёвров (`1.5–2.5 с` вперёд):
//! `BulletJump`, `AimGlide`, `WallHop`, `AirRoll`, `DoubleJump`, `GroundRoll`, `Slide`, `Sprint`,
//! мгновенно отсекает контактные ветки (`wall_hit`) и оценивает бесконтактные траектории по:
//! - эффективной скорости прогресса вдоль маршрута (`Δrem / Δt`),
//! - минимальному зазору до стен (`WorldClearance`),
//! - выравниванию вектора скорости на следующий поворот (без влёта в стену на выходе),
//! - окну стрельбы в `AimGlide` (когда активен боевой запрос `combat_hint.want_aim_glide`),
//! - набору высоты на вертикальных участках (`climb`),
//! - отсутствию перелёта цели (`overshoot`) и плавному гистерезису.
#![allow(dead_code)]

use crate::physx::{Capsule, DynamicObstacle, DynamicObstacleKind, Geometry, WorldClearance};
use crate::navmesh::Nav;
use crate::physics::PhysicsModel;
use crate::{
    d3, dxz, right_xz, segment_geom, tail_lengths, CombatMovementHint,
};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::Instant;

/// Атомарный манёвр кинематического дерева MPC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MpcAction {
    Sprint,
    Slide,
    GroundRoll,
    BulletJump { pitch_rad: f32 },
    AirRoll,
    /// Отмена анимации BJ через ПКМ + перекат Ctrl+Shift (плотнее по вертикали, дальше по горизонтали).
    GlideRoll,
    /// Тормоз в воздухе обратным двойным прыжком перед дверью или резким поворотом.
    BrakeDoubleJump,
    /// Слэм ближним боем вниз на резких спусках.
    MeleeSlam,
    AimGlide,
    DoubleJump,
    WallHop,
    AirCoast,
}

impl MpcAction {
    pub fn kind_eq(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Sprint, Self::Sprint)
                | (Self::Slide, Self::Slide)
                | (Self::GroundRoll, Self::GroundRoll)
                | (Self::BulletJump { .. }, Self::BulletJump { .. })
                | (Self::AirRoll, Self::AirRoll)
                | (Self::GlideRoll, Self::GlideRoll)
                | (Self::BrakeDoubleJump, Self::BrakeDoubleJump)
                | (Self::MeleeSlam, Self::MeleeSlam)
                | (Self::AimGlide, Self::AimGlide)
                | (Self::DoubleJump, Self::DoubleJump)
                | (Self::WallHop, Self::WallHop)
                | (Self::AirCoast, Self::AirCoast)
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sprint => "MPC Sprint",
            Self::Slide => "MPC Slide",
            Self::GroundRoll => "MPC Roll",
            Self::BulletJump { .. } => "MPC BJ",
            Self::AirRoll => "MPC AirRoll",
            Self::GlideRoll => "MPC GlideRoll",
            Self::BrakeDoubleJump => "MPC BrakeDJ",
            Self::MeleeSlam => "MPC Slam",
            Self::AimGlide => "MPC AimGlide",
            Self::DoubleJump => "MPC DoubleJump",
            Self::WallHop => "MPC WallHop",
            Self::AirCoast => "MPC Coast",
        }
    }
}

/// Лучший найденный бесконтактный многошаговый план MPC.
#[derive(Clone, Copy, Debug)]
pub struct MpcPlan {
    pub steps: [Option<MpcAction>; 3],
    pub len: u8,
    pub score: f32,
    pub effective_speed: f32,
    pub min_clearance: f32,
    pub horizon_s: f32,
    pub combat_glide_s: f32,
    pub best_pitch_rad: Option<f32>,
    pub origin: [f32; 3],
    pub created_ms: u64,
    pub route_gen: u64,
    pub compute_us: u32,
    pub eval_branches: u16,
}

impl MpcPlan {
    pub fn first(&self) -> Option<MpcAction> {
        self.steps[0]
    }

    pub fn second(&self) -> Option<MpcAction> {
        self.steps[1]
    }

    pub fn has_step(&self, pred: impl Fn(MpcAction) -> bool) -> bool {
        self.steps.iter().flatten().any(|&a| pred(a))
    }

    /// Проверяет, что план ещё свеж для текущей позиции, времени и поколения маршрута.
    pub fn is_fresh(&self, now_ms: u64, player: [f32; 3], route_gen: u64) -> bool {
        self.len > 0
            && (route_gen == 0 || self.route_gen == route_gen)
            && now_ms.saturating_sub(self.created_ms) <= 180
            && dxz(self.origin, player) <= 2.4
            && (self.origin[1] - player[1]).abs() <= 2.0
    }
}

/// Снимок состояния для параллельного расчёта в `MpcWorker`.
#[derive(Clone)]
pub struct MpcRequest {
    pub now_ms: u64,
    pub route_gen: u64,
    pub player: [f32; 3],
    pub vel: [f32; 3],
    pub cam_forward: [f32; 2],
    pub grounded: bool,
    pub can_double_jump: bool,
    pub can_air_roll: bool,
    pub bj_cd_ok: bool,
    pub roll_cd_ok: bool,
    pub aligned: bool,
    pub extracting: bool,
    pub stop: [f32; 3],
    pub route_pts: Vec<[f32; 3]>,
    pub route_jumps: Vec<bool>,
    pub physics: PhysicsModel,
    pub combat_hint: CombatMovementHint,
    pub prev_first: Option<MpcAction>,
    pub geom: Option<Arc<Geometry>>,
    pub clearance: Option<Arc<WorldClearance>>,
    pub nav: Option<Arc<Nav>>,
    pub flow_field: Option<Arc<crate::flow_field::LocalFlowField>>,
    pub dynamic_obstacles: Vec<DynamicObstacle>,
}

#[derive(Clone, Copy)]
struct SimState {
    pos: [f32; 3],
    vel: [f32; 3],
    grounded: bool,
    can_double_jump: bool,
    can_air_roll: bool,
    time_s: f32,
    min_clearance: f32,
    combat_glide_s: f32,
    rem: f32,
    seg: usize,
    wall_hit: bool,
    bj_used: bool,
    roll_used: bool,
}

const SIM_DT: f32 = 0.08;
const MIN_SAFE_CLEARANCE: f32 = 0.32;

fn capsule_hits_dyn(a: [f32; 3], b: [f32; 3], cap: Capsule, obs: &[DynamicObstacle]) -> bool {
    if obs.is_empty() {
        return false;
    }
    let r = cap.radius;
    let lo_x = a[0].min(b[0]) - r;
    let hi_x = a[0].max(b[0]) + r;
    let lo_y = a[1].min(b[1]);
    let hi_y = a[1].max(b[1]) + cap.height;
    let lo_z = a[2].min(b[2]) - r;
    let hi_z = a[2].max(b[2]) + r;
    obs.iter().any(|o| {
        o.kind != DynamicObstacleKind::MovingPlatform
            && o.kind != DynamicObstacleKind::DoorLeaf
            && o.hi[0] >= lo_x
            && o.lo[0] <= hi_x
            && o.hi[1] >= lo_y
            && o.lo[1] <= hi_y
            && o.hi[2] >= lo_z
            && o.lo[2] <= hi_z
    })
}

/// Вычисляет локальное направление вдоль маршрута от позиции `pos`, с опциональным `LocalFlowField`.
#[allow(clippy::too_many_arguments)]
fn route_dir_and_rem(
    pts: &[[f32; 3]],
    jumps: &[bool],
    tail: &[f32],
    pos: [f32; 3],
    min_tail_hint: f32,
    geom: Option<&Geometry>,
    nav: Option<&Nav>,
    flow: Option<&crate::flow_field::LocalFlowField>,
) -> (usize, f32, [f32; 2], f32) {
    let (s, t, rem) = segment_geom(pts, jumps, pos, Some(min_tail_hint + 3.0), geom);
    let end = pts[(s + 1).min(pts.len() - 1)];
    // Если до угла < 1.8 м и есть следующий не-прыжковый сегмент, плавно берём курс на следующий отрезок.
    let target = if s + 2 < pts.len()
        && !jumps.get(s).copied().unwrap_or(false)
        && !jumps.get(s + 1).copied().unwrap_or(false)
        && dxz(pos, end) < 1.8
    {
        pts[s + 2]
    } else {
        end
    };
    let dx = target[0] - pos[0];
    let dz = target[2] - pos[2];
    let len = dx.hypot(dz);
    let mut dir = if len > 1e-3 {
        [dx / len, dz / len]
    } else if s + 1 < pts.len() {
        let sdx = pts[s + 1][0] - pts[s][0];
        let sdz = pts[s + 1][2] - pts[s][2];
        let sl = sdx.hypot(sdz).max(1e-3);
        [sdx / sl, sdz / sl]
    } else {
        [0.0, 1.0]
    };
    // ADR-0008 / ADR-0013: на ходовых сегментах смешиваем направление с локальным Flow Field,
    // а перед Off-Mesh Link строго ведём к Takeoff Point без дрейфа.
    if !jumps.get(s).copied().unwrap_or(false) {
        if let (Some(nv), Some(ff)) = (nav, flow) {
            if let Some(sample) = ff.sample(nv, pos) {
                if let Some(takeoff) = sample.off_mesh_takeoff {
                    let pdx = takeoff[0] - pos[0];
                    let pdz = takeoff[2] - pos[2];
                    let pl = pdx.hypot(pdz);
                    if pl > 1e-3 {
                        dir = [pdx / pl, pdz / pl];
                    }
                } else {
                    let bx = dir[0] * 0.55 + sample.dir_xz[0] * 0.45;
                    let bz = dir[1] * 0.55 + sample.dir_xz[1] * 0.45;
                    let bl = bx.hypot(bz);
                    if bl > 1e-3 {
                        dir = [bx / bl, bz / bl];
                    }
                }
            }
        }
    }
    let dy = end[1] - pos[1];
    let _ = (t, tail);
    (s, rem, dir, dy)
}

/// Проверяет наличие боковой стены в пределах `0.95 м` для `WallHop`.
fn has_side_wall(geom: Option<&Geometry>, pos: [f32; 3], fwd: [f32; 2]) -> Option<[f32; 2]> {
    let g = geom?;
    let r = right_xz(fwd);
    let o = [pos[0], pos[1] + 1.05, pos[2]];
    for side in [r, [-r[0], -r[1]]] {
        if g.raycast(o, [o[0] + side[0] * 0.95, o[1], o[2] + side[1] * 0.95]).is_some() {
            // Возвращаем нормаль от стены (для лёгкого отталкивания от поверхности).
            return Some([-side[0], -side[1]]);
        }
    }
    None
}

/// Ищет пол под ногами в точке `pos` (`PhysX` raycast вниз или `Nav::ground`).
fn probe_floor_y(geom: Option<&Geometry>, nav: Option<&Nav>, pos: [f32; 3], max_drop: f32) -> Option<f32> {
    let phys_y = geom.and_then(|g| {
        let top = pos[1] + 0.35;
        let bot = pos[1] - max_drop;
        g.raycast([pos[0], top, pos[2]], [pos[0], bot, pos[2]])
            .map(|u| top - u * (top - bot))
    });
    let nav_y = nav.and_then(|n| n.ground(pos[0], pos[2], pos[1]));
    match (phys_y, nav_y) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// Интегрирует один манёвр `action` длительностью `dur_s` в 3D-физике Warframe.
#[allow(clippy::too_many_arguments)]
fn simulate_action(
    mut st: SimState,
    action: MpcAction,
    pts: &[[f32; 3]],
    jumps: &[bool],
    tail: &[f32],
    phys: PhysicsModel,
    combat_want_glide: bool,
    geom: Option<&Geometry>,
    clearance: Option<&WorldClearance>,
    nav: Option<&Nav>,
    flow: Option<&crate::flow_field::LocalFlowField>,
    dyn_obs: &[DynamicObstacle],
) -> SimState {
    let (_, _, dir, _) = route_dir_and_rem(pts, jumps, tail, st.pos, st.rem, geom, nav, flow);
    let (dur_s, cap, gravity_eff, grounded_move) = match action {
        MpcAction::Sprint => {
            st.vel[0] = dir[0] * phys.sprint_speed;
            st.vel[2] = dir[1] * phys.sprint_speed;
            st.vel[1] = 0.0;
            (0.40f32, Capsule { radius: 0.42, height: 1.60 }, phys.gravity, true)
        }
        MpcAction::Slide => {
            // Сохраняет высокую инерцию после приземления или ускоряет до `slide_speed` с низкой капсулой.
            let cur_h = st.vel[0].hypot(st.vel[2]);
            let spd = cur_h.max(phys.slide_speed).min(phys.bj_vh * 1.15);
            st.vel[0] = dir[0] * spd;
            st.vel[2] = dir[1] * spd;
            st.vel[1] = 0.0;
            (0.36, Capsule { radius: 0.36, height: 0.92 }, phys.gravity, true)
        }
        MpcAction::GroundRoll => {
            let spd = st.vel[0].hypot(st.vel[2]).max(phys.ground_roll_speed);
            st.vel[0] = dir[0] * spd;
            st.vel[2] = dir[1] * spd;
            st.vel[1] = 0.0;
            st.roll_used = true;
            (0.48, Capsule { radius: 0.38, height: 1.05 }, phys.gravity, true)
        }
        MpcAction::BulletJump { pitch_rad } => {
            st.vel = phys.bj_launch(dir, pitch_rad);
            st.grounded = false;
            st.can_air_roll = true;
            st.can_double_jump = true;
            st.bj_used = true;
            st.roll_used = false;
            (0.32, Capsule { radius: 0.35, height: 1.00 }, phys.gravity, false)
        }
        MpcAction::AirRoll => {
            let cur_h = st.vel[0].hypot(st.vel[2]);
            let target_h = (cur_h + phys.air_roll_boost).min(phys.bj_vh * 1.48).max(17.5);
            st.vel[0] = dir[0] * target_h;
            st.vel[2] = dir[1] * target_h;
            st.vel[1] = st.vel[1].min(phys.air_roll_vy);
            st.can_air_roll = false;
            (0.36, Capsule::AIRBORNE, phys.gravity * 0.85, false)
        }
        MpcAction::GlideRoll => {
            // ПКМ мгновенно гасит вертикальный подъём и анимацию BJ, затем перекат Ctrl+Shift даёт больший импульс.
            let cur_h = st.vel[0].hypot(st.vel[2]);
            let target_h = (cur_h + phys.ctrl_roll_boost).min(phys.bj_vh * 1.65).max(19.0);
            st.vel[0] = dir[0] * target_h;
            st.vel[2] = dir[1] * target_h;
            st.vel[1] = st.vel[1].min(phys.ctrl_roll_vy);
            st.can_air_roll = false;
            (0.38, Capsule::AIRBORNE, phys.gravity * 0.78, false)
        }
        MpcAction::BrakeDoubleJump => {
            // Обратный двойной прыжок гасит горизонтальную инерцию и позволяет точно попасть в дверь/поворот.
            let cur_h = st.vel[0].hypot(st.vel[2]);
            let target_h = (cur_h * 0.25).min(phys.sprint_speed * 0.65);
            st.vel[0] = dir[0] * target_h;
            st.vel[2] = dir[1] * target_h;
            st.vel[1] = phys.double_jump_vv * 0.65;
            st.can_double_jump = false;
            (0.28, Capsule::AIRBORNE, phys.gravity, false)
        }
        MpcAction::MeleeSlam => {
            st.vel[0] *= 0.25;
            st.vel[2] *= 0.25;
            st.vel[1] = phys.slam_vy;
            (0.30, Capsule::AIRBORNE, phys.gravity, false)
        }
        MpcAction::AimGlide => {
            // AimGlide снижает гравитацию и позволяет вести огонь в полёте без потери импульса.
            let cur_h = st.vel[0].hypot(st.vel[2]).max(phys.sprint_speed);
            let cur_dir = if cur_h > 0.5 {
                [st.vel[0] / cur_h, st.vel[2] / cur_h]
            } else {
                dir
            };
            // Мягкое подруливание в воздухе (35% к маршруту).
            let bx = cur_dir[0] * 0.65 + dir[0] * 0.35;
            let bz = cur_dir[1] * 0.65 + dir[1] * 0.35;
            let bl = bx.hypot(bz).max(1e-3);
            st.vel[0] = bx / bl * cur_h;
            st.vel[2] = bz / bl * cur_h;
            st.vel[1] = st.vel[1].max(phys.glide_vy_min);
            (0.44, Capsule::AIRBORNE, phys.gravity * phys.glide_gravity_scale, false)
        }
        MpcAction::DoubleJump => {
            let cur_h = st.vel[0].hypot(st.vel[2]).max(phys.sprint_speed * 0.9);
            st.vel[0] = dir[0] * cur_h;
            st.vel[2] = dir[1] * cur_h;
            st.vel[1] = phys.double_jump_vv;
            st.can_double_jump = false;
            (0.32, Capsule::AIRBORNE, phys.gravity, false)
        }
        MpcAction::WallHop => {
            let Some(wall_away) = has_side_wall(geom, st.pos, dir) else {
                st.wall_hit = true;
                return st;
            };
            let bx = dir[0] * 0.82 + wall_away[0] * 0.32;
            let bz = dir[1] * 0.82 + wall_away[1] * 0.32;
            let bl = bx.hypot(bz).max(1e-3);
            let spd = st.vel[0].hypot(st.vel[2]).max(phys.wall_hop_vh);
            st.vel[0] = bx / bl * spd;
            st.vel[2] = bz / bl * spd;
            st.vel[1] = phys.wall_hop_vv;
            st.can_double_jump = true;
            (0.28, Capsule::AIRBORNE, phys.gravity, false)
        }
        MpcAction::AirCoast => (0.36, Capsule::AIRBORNE, phys.gravity, false),
    };

    let steps = ((dur_s / SIM_DT).ceil() as usize).clamp(3, 6);
    let dt = dur_s / steps as f32;
    let y_off = if grounded_move { 0.35 } else { 0.45 };

    for step_idx in 0..steps {
        let prev = st.pos;
        if grounded_move {
            // Затухание избыточной инерции при подкате и в конце переката.
            if matches!(action, MpcAction::Slide | MpcAction::GroundRoll) {
                let h = st.vel[0].hypot(st.vel[2]);
                let drag_k = if matches!(action, MpcAction::GroundRoll) { 0.85 } else { 0.35 };
                let nh = (h - phys.ground_friction * drag_k * dt).max(phys.sprint_speed * 0.9);
                if h > 1e-3 {
                    st.vel[0] = st.vel[0] / h * nh;
                    st.vel[2] = st.vel[2] / h * nh;
                }
            }
            let mut next = [prev[0] + st.vel[0] * dt, prev[1], prev[2] + st.vel[2] * dt];
            if let Some(fy) = probe_floor_y(geom, nav, next, 1.4) {
                // Поддерживаем плавные пандусы и ступени (до +0.65 м за шаг), но не телепортируемся вверх.
                if fy <= prev[1] + 0.65 && fy >= prev[1] - 1.25 {
                    next[1] = fy;
                } else if fy < prev[1] - 1.25 {
                    st.grounded = false;
                }
            }
            let p0 = [prev[0], prev[1] + y_off, prev[2]];
            let p1 = [next[0], next[1] + y_off, next[2]];
            let hit_static = geom.is_some_and(|g| g.capsule_blocked(p0, p1, cap));
            let hit_dyn = capsule_hits_dyn(p0, p1, cap, dyn_obs);
            if hit_static || hit_dyn {
                st.wall_hit = true;
                return st;
            }
            st.pos = next;
        } else {
            // Воздушное интегрирование: сопротивление воздуха + гравитация.
            let drag = (1.0 - phys.air_drag * dt).max(0.85);
            st.vel[0] *= drag;
            st.vel[2] *= drag;
            st.vel[1] -= gravity_eff * dt;
            let mut next = [
                prev[0] + st.vel[0] * dt,
                prev[1] + st.vel[1] * dt,
                prev[2] + st.vel[2] * dt,
            ];
            let p0 = [prev[0], prev[1] + y_off, prev[2]];
            let p1 = [next[0], next[1] + y_off, next[2]];

            // При снижении проверяем приземление на пол.
            let mut landed = false;
            if st.vel[1] < 0.0 {
                if let Some(fy) = probe_floor_y(geom, nav, next, 0.85) {
                    if next[1] <= fy + 0.12 && prev[1] >= fy - 0.35 {
                        next[1] = fy;
                        st.vel[1] = 0.0;
                        st.grounded = true;
                        st.can_air_roll = true;
                        st.can_double_jump = true;
                        landed = true;
                    }
                }
            }

            if !landed {
                let hit_static = geom.is_some_and(|g| g.capsule_blocked(p0, p1, cap));
                let hit_dyn = capsule_hits_dyn(p0, p1, cap, dyn_obs);
                if hit_static || hit_dyn {
                    st.wall_hit = true;
                    return st;
                }
            } else {
                // Проверяем сам заход к точке касания.
                let hit_static = geom.is_some_and(|g| g.capsule_blocked(p0, [next[0], next[1] + y_off, next[2]], cap));
                if hit_static {
                    st.wall_hit = true;
                    return st;
                }
            }
            st.pos = next;
            if matches!(action, MpcAction::AimGlide) && combat_want_glide {
                st.combat_glide_s += dt;
            }
        }

        if let Some(wc) = clearance {
            if let Some(c) = wc.clearance([st.pos[0], st.pos[1] + 1.05, st.pos[2]]) {
                st.min_clearance = st.min_clearance.min(c);
                if c < MIN_SAFE_CLEARANCE && step_idx > 0 {
                    st.wall_hit = true;
                    return st;
                }
            }
        }
        st.time_s += dt;
        if !grounded_move && st.grounded {
            // Приземлились раньше окончания шага — передаём управление следующему уровню дерева сразу на земле!
            break;
        }
    }

    let (seg, rem, _, _) = route_dir_and_rem(pts, jumps, tail, st.pos, st.rem, geom, nav, flow);
    st.seg = seg;
    st.rem = rem;
    st
}

/// Генерирует допустимые кандидаты действий из состояния `st` на уровне `depth` (0..3).
fn candidate_actions(
    st: SimState,
    depth: usize,
    req: &MpcRequest,
    climb_need: bool,
    geom: Option<&Geometry>,
    dir: [f32; 2],
) -> Vec<MpcAction> {
    let mut out = Vec::with_capacity(6);
    if st.grounded {
        let bj_ok = (depth > 0 || (req.bj_cd_ok && req.aligned)) && !st.bj_used;
        let roll_ok = (depth > 0 || (req.roll_cd_ok && req.aligned)) && !st.roll_used;
        if bj_ok {
            if climb_need {
                out.push(MpcAction::BulletJump { pitch_rad: 0.62 });
                out.push(MpcAction::BulletJump { pitch_rad: 0.36 });
            } else {
                out.push(MpcAction::BulletJump { pitch_rad: 0.04 });
                if depth == 0 {
                    out.push(MpcAction::BulletJump { pitch_rad: 0.18 });
                }
            }
        }
        if roll_ok {
            out.push(MpcAction::GroundRoll);
        }
        out.push(MpcAction::Slide);
        out.push(MpcAction::Sprint);
    } else {
        if st.can_air_roll {
            if !climb_need {
                out.push(MpcAction::GlideRoll);
            }
            out.push(MpcAction::AirRoll);
        }
        if req.combat_hint.want_aim_glide || req.combat_hint.engaged_firing || st.vel[1] < 0.5 {
            out.push(MpcAction::AimGlide);
        }
        if st.can_double_jump {
            let vh = st.vel[0].hypot(st.vel[2]);
            let align = if vh > 2.0 { (st.vel[0] * dir[0] + st.vel[2] * dir[1]) / vh } else { 1.0 };
            // Тормоз обратным двойным прыжком — только при реальном перелёте крутого поворота (> 65°) на высокой скорости.
            if vh > 13.0 && align < 0.42 && !climb_need {
                out.push(MpcAction::BrakeDoubleJump);
            }
            if climb_need || st.vel[1] < 1.5 {
                out.push(MpcAction::DoubleJump);
            }
        }
        if !climb_need && st.vel[1] < -2.0 {
            let end_p = req.route_pts[(st.seg + 1).min(req.route_pts.len() - 1)];
            if end_p[1] < st.pos[1] - 4.0 && dxz(st.pos, end_p) < 4.5 {
                out.push(MpcAction::MeleeSlam);
            }
        }
        if has_side_wall(geom, st.pos, dir).is_some() {
            out.push(MpcAction::WallHop);
        }
        out.push(MpcAction::AirCoast);
    }
    out
}

/// Многокритериальная умная оценка полностью бесконтактной траектории.
fn score_trajectory(
    start_pos: [f32; 3],
    start_rem: f32,
    end: SimState,
    steps: [Option<MpcAction>; 3],
    req: &MpcRequest,
    tail: &[f32],
    geom: Option<&Geometry>,
) -> (f32, f32) {
    let dt = end.time_s.max(0.20);
    let progress_m = (start_rem - end.rem).max(-2.0);
    let eff_speed = progress_m / dt;

    // 1. Базовая награда за эффективную скорость вдоль маршрута.
    let mut score = eff_speed;

    // 2. Чистота коридора (`WorldClearance`): награждаем траектории с запасом от стен.
    let c = end.min_clearance;
    if c.is_finite() {
        if c >= 0.85 {
            score += 1.4;
        } else if c >= 0.55 {
            score += (c - 0.55) * 4.0;
        } else {
            score -= (0.55 - c) * 14.0;
        }
    }

    // 3. Выравнивание конечной скорости на следующий сегмент маршрута (защита от вылета в стену за поворотом).
    let (_, _, next_dir, next_dy) = route_dir_and_rem(&req.route_pts, &req.route_jumps, tail, end.pos, end.rem, geom, req.nav.as_deref(), req.flow_field.as_deref());
    let end_vh = end.vel[0].hypot(end.vel[2]);
    if end_vh > 2.0 {
        let align_cos = (end.vel[0] * next_dir[0] + end.vel[2] * next_dir[1]) / end_vh;
        if align_cos < 0.65 {
            // Быстрый влёт боком в поворот — штрафуем пропорционально скорости.
            score -= (0.65 - align_cos) * end_vh * 0.45;
        } else {
            score += (align_cos - 0.65) * 2.2;
        }
    }

    // 4. Встраивание стрельбы в окна `AimGlide`.
    if (req.combat_hint.want_aim_glide || req.combat_hint.engaged_firing) && end.combat_glide_s > 0.05 {
        score += end.combat_glide_s * 6.5;
    }

    // 5. Вертикальный прогресс на балконах / подъёмах.
    if next_dy > 0.85 {
        let gained_y = (end.pos[1] - start_pos[1]).clamp(-1.0, next_dy + 1.0);
        score += gained_y * 2.4;
    }

    // 6. Защита от перелёта цели (захват `[X]` / не-эвакуация).
    if !req.extracting {
        let stop_d_start = dxz(start_pos, req.stop);
        let stop_d_end = dxz(end.pos, req.stop);
        if stop_d_start < 10.0 && stop_d_end > stop_d_start + 1.5 {
            score -= (stop_d_end - stop_d_start) * 3.0;
        }
    }

    // 7. Лёгкий гистерезис для стабильности первого шага между соседними тиками.
    if let (Some(prev), Some(first)) = (req.prev_first, steps[0]) {
        if prev.kind_eq(first) {
            score += 0.45;
        }
    }

    // 8. Бонус за завершение на земле с сохранённой высокой скоростью (готовы к следующему BJ-циклу).
    if end.grounded && end_vh >= req.physics.sprint_speed * 1.1 {
        score += 0.8;
    }

    (score, eff_speed)
}

/// Синхронный просчёт дерева Receding-Horizon / MPC (глубина 2–3 манёвра, горизонт 1.5–2.5 с).
/// Используется как в фоновом потоке `MpcWorker`, так и напрямую в тестах / `wf-sim`.
pub fn plan_mpc(req: &MpcRequest) -> Option<MpcPlan> {
    if req.route_pts.len() < 2 {
        return None;
    }
    let t0 = Instant::now();
    let geom = req.geom.as_deref();
    let clearance = req.clearance.as_deref();
    let nav = req.nav.as_deref();
    let flow = req.flow_field.as_deref();
    let tail = tail_lengths(&req.route_pts);
    let (seg0, rem0, dir0, dy0) = route_dir_and_rem(&req.route_pts, &req.route_jumps, &tail, req.player, tail[0], geom, nav, flow);
    let climb_need = dy0 > 0.85 || req.route_jumps.get(seg0).copied().unwrap_or(false) && dy0 > 0.5;

    let init_clear = clearance
        .and_then(|wc| wc.clearance([req.player[0], req.player[1] + 1.05, req.player[2]]))
        .unwrap_or(1.5);

    let root = SimState {
        pos: req.player,
        vel: req.vel,
        grounded: req.grounded,
        can_double_jump: req.can_double_jump,
        can_air_roll: req.can_air_roll,
        time_s: 0.0,
        min_clearance: init_clear,
        combat_glide_s: 0.0,
        rem: rem0,
        seg: seg0,
        wall_hit: false,
        bj_used: false,
        roll_used: false,
    };

    let combat_glide = req.combat_hint.want_aim_glide || req.combat_hint.engaged_firing;
    let mut best: Option<MpcPlan> = None;
    let mut eval_branches: u16 = 0;

    let actions0 = candidate_actions(root, 0, req, climb_need, geom, dir0);
    for a0 in actions0 {
        let s1 = simulate_action(
            root, a0, &req.route_pts, &req.route_jumps, &tail, req.physics, combat_glide,
            geom, clearance, nav, flow, &req.dynamic_obstacles,
        );
        if s1.wall_hit {
            continue;
        }
        let (_, _, dir1, dy1) = route_dir_and_rem(&req.route_pts, &req.route_jumps, &tail, s1.pos, s1.rem, geom, nav, flow);
        let climb1 = dy1 > 0.85;
        let actions1 = candidate_actions(s1, 1, req, climb1, geom, dir1);

        let mut any_child1 = false;
        for a1 in actions1 {
            let s2 = simulate_action(
                s1, a1, &req.route_pts, &req.route_jumps, &tail, req.physics, combat_glide,
                geom, clearance, nav, flow, &req.dynamic_obstacles,
            );
            if s2.wall_hit {
                continue;
            }
            any_child1 = true;

            // 3-й шаг раскрываем, если горизонт < 1.35 с (чтобы выйти на ~1.5–2.2 с) или мы ещё в воздухе.
            let need_depth3 = s2.time_s < 1.35 || !s2.grounded;
            let mut any_child2 = false;
            if need_depth3 {
                let (_, _, dir2, dy2) = route_dir_and_rem(&req.route_pts, &req.route_jumps, &tail, s2.pos, s2.rem, geom, nav, flow);
                let actions2 = candidate_actions(s2, 2, req, dy2 > 0.85, geom, dir2);
                for a2 in actions2 {
                    let s3 = simulate_action(
                        s2, a2, &req.route_pts, &req.route_jumps, &tail, req.physics, combat_glide,
                        geom, clearance, nav, flow, &req.dynamic_obstacles,
                    );
                    if s3.wall_hit {
                        continue;
                    }
                    any_child2 = true;
                    eval_branches = eval_branches.saturating_add(1);
                    let steps = [Some(a0), Some(a1), Some(a2)];
                    let (score, eff_speed) = score_trajectory(req.player, rem0, s3, steps, req, &tail, geom);
                    if best.is_none_or(|b| score > b.score) {
                        best = Some(MpcPlan {
                            steps,
                            len: 3,
                            score,
                            effective_speed: eff_speed,
                            min_clearance: s3.min_clearance,
                            horizon_s: s3.time_s,
                            combat_glide_s: s3.combat_glide_s,
                            best_pitch_rad: match a0 {
                                MpcAction::BulletJump { pitch_rad } => Some(pitch_rad),
                                _ => None,
                            },
                            origin: req.player,
                            created_ms: req.now_ms,
                            route_gen: req.route_gen,
                            compute_us: 0,
                            eval_branches,
                        });
                    }
                }
            }

            if !any_child2 {
                eval_branches = eval_branches.saturating_add(1);
                let steps = [Some(a0), Some(a1), None];
                let (score, eff_speed) = score_trajectory(req.player, rem0, s2, steps, req, &tail, geom);
                if best.is_none_or(|b| score > b.score) {
                    best = Some(MpcPlan {
                        steps,
                        len: 2,
                        score,
                        effective_speed: eff_speed,
                        min_clearance: s2.min_clearance,
                        horizon_s: s2.time_s,
                        combat_glide_s: s2.combat_glide_s,
                        best_pitch_rad: match a0 {
                            MpcAction::BulletJump { pitch_rad } => Some(pitch_rad),
                            _ => None,
                        },
                        origin: req.player,
                        created_ms: req.now_ms,
                        route_gen: req.route_gen,
                        compute_us: 0,
                        eval_branches,
                    });
                }
            }
        }

        if !any_child1 {
            eval_branches = eval_branches.saturating_add(1);
            let steps = [Some(a0), None, None];
            let (score, eff_speed) = score_trajectory(req.player, rem0, s1, steps, req, &tail, geom);
            if best.is_none_or(|b| score > b.score) {
                best = Some(MpcPlan {
                    steps,
                    len: 1,
                    score,
                    effective_speed: eff_speed,
                    min_clearance: s1.min_clearance,
                    horizon_s: s1.time_s,
                    combat_glide_s: s1.combat_glide_s,
                    best_pitch_rad: match a0 {
                        MpcAction::BulletJump { pitch_rad } => Some(pitch_rad),
                        _ => None,
                    },
                    origin: req.player,
                    created_ms: req.now_ms,
                    route_gen: req.route_gen,
                    compute_us: 0,
                    eval_branches,
                });
            }
        }
    }

    if let Some(ref mut plan) = best {
        plan.compute_us = t0.elapsed().as_micros().min(u32::MAX as u128) as u32;
        plan.eval_branches = eval_branches;
    }
    best
}

/// Выделенный фоновый поток MPC-планировщика: всегда обрабатывает самый свежий запрос без очередей.
pub struct MpcWorker {
    pending: Arc<(Mutex<Option<MpcRequest>>, Condvar)>,
    latest: Arc<RwLock<Option<MpcPlan>>>,
}

impl MpcWorker {
    pub fn spawn() -> Self {
        let pending: Arc<(Mutex<Option<MpcRequest>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let latest: Arc<RwLock<Option<MpcPlan>>> = Arc::new(RwLock::new(None));
        let p_bg = Arc::clone(&pending);
        let l_bg = Arc::clone(&latest);
        let _ = std::thread::Builder::new()
            .name("wf-mpc-planner".into())
            .spawn(move || {
                loop {
                    let req = {
                        let (lock, cvar) = &*p_bg;
                        let mut guard = lock.lock().unwrap();
                        while guard.is_none() {
                            guard = cvar.wait(guard).unwrap();
                        }
                        guard.take().unwrap()
                    };
                    let plan = plan_mpc(&req);
                    if let Ok(mut out) = l_bg.write() {
                        *out = plan;
                    }
                }
            });
        Self { pending, latest }
    }

    /// Неблокирующая отправка нового снимка (перезаписывает устаревший необработанный запрос).
    pub fn submit(&self, req: MpcRequest) {
        let (lock, cvar) = &*self.pending;
        if let Ok(mut guard) = lock.lock() {
            *guard = Some(req);
            cvar.notify_one();
        }
    }

    /// Неблокирующее чтение последнего готового плана.
    pub fn latest(&self) -> Option<MpcPlan> {
        self.latest.read().ok().and_then(|g| *g)
    }

    /// Очищает последний план при выключении автохода или смене цели.
    pub fn clear(&self) {
        if let Ok(mut g) = self.latest.write() {
            *g = None;
        }
    }
}

/// Срезает локальное окно маршрута вперёд от игрока (экономит копирование и ускоряет `segment_geom`).
pub fn slice_local_route(
    pts: &[[f32; 3]],
    jumps: &[bool],
    player: [f32; 3],
    max_points: usize,
) -> (Vec<[f32; 3]>, Vec<bool>) {
    if pts.len() <= max_points {
        return (pts.to_vec(), jumps.to_vec());
    }
    let nearest = pts
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| d3(**a, player).total_cmp(&d3(**b, player)))
        .map_or(0, |(i, _)| i);
    let start = nearest.saturating_sub(1);
    let end = (start + max_points).min(pts.len());
    let sub_pts = pts[start..end].to_vec();
    let j_end = end.saturating_sub(1).min(jumps.len());
    let sub_jumps = if start < j_end {
        jumps[start..j_end].to_vec()
    } else {
        vec![false; sub_pts.len().saturating_sub(1)]
    };
    (sub_pts, sub_jumps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physx::Geometry;
    use std::time::Duration;

    fn open_corridor_req() -> MpcRequest {
        MpcRequest {
            now_ms: 1000,
            route_gen: 1,
            player: [0.0, 0.0, 0.0],
            vel: [0.0, 0.0, 8.0],
            cam_forward: [0.0, 1.0],
            grounded: true,
            can_double_jump: true,
            can_air_roll: true,
            bj_cd_ok: true,
            roll_cd_ok: true,
            aligned: true,
            extracting: true,
            stop: [0.0, 0.0, 40.0],
            route_pts: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 40.0]],
            route_jumps: vec![false],
            physics: PhysicsModel::default(),
            combat_hint: CombatMovementHint::default(),
            prev_first: None,
            geom: None,
            clearance: None,
            nav: None,
            flow_field: None,
            dynamic_obstacles: Vec::new(),
        }
    }

    fn push_box_tris(out: &mut Vec<[[f32; 3]; 3]>, lo: [f32; 3], hi: [f32; 3]) {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let faces = [
            // bottom & top
            ([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]),
            ([x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]),
            // front & back
            ([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]),
            ([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]),
            // left & right
            ([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]),
            ([x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]),
        ];
        for (a, b, c, d) in faces {
            out.push([a, b, c]);
            out.push([a, c, d]);
        }
    }

    fn geom_with_boxes(boxes: &[([f32; 3], [f32; 3])]) -> Arc<Geometry> {
        let mut tris = Vec::with_capacity(boxes.len() * 12);
        for &(lo, hi) in boxes {
            push_box_tris(&mut tris, lo, hi);
        }
        Arc::new(Geometry::from_tris(tris))
    }

    #[test]
    fn open_corridor_plans_bullet_jump_then_air_roll() {
        let req = open_corridor_req();
        let plan = plan_mpc(&req).expect("open corridor should produce MPC plan");
        assert!(
            matches!(plan.first(), Some(MpcAction::BulletJump { .. })),
            "expected BJ first in open corridor, got {:?}",
            plan.steps
        );
        assert!(
            plan.has_step(|a| matches!(a, MpcAction::GlideRoll | MpcAction::AirRoll)),
            "expected GlideRoll/AirRoll chained after BJ, got {:?}",
            plan.steps
        );
        assert!(plan.effective_speed > 14.0, "eff_speed={}", plan.effective_speed);
    }

    #[test]
    fn low_ceiling_prunes_bullet_jump_and_picks_ground_roll_or_slide() {
        let mut req = open_corridor_req();
        // Пол + низкий потолок на высоте y = 1.90 м вдоль всего коридора.
        req.geom = Some(geom_with_boxes(&[
            ([-4.0, -0.5, -2.0], [4.0, 0.0, 42.0]),
            ([-4.0, 1.90, -2.0], [4.0, 2.6, 42.0]),
        ]));
        let plan = plan_mpc(&req).expect("low ceiling should still have contactless ground plan");
        assert!(
            matches!(plan.first(), Some(MpcAction::GroundRoll | MpcAction::Slide | MpcAction::Sprint)),
            "expected low-profile ground move under low ceiling, got {:?}",
            plan.steps
        );
    }

    #[test]
    fn combat_aim_glide_request_chains_aim_glide_in_flight() {
        let mut req = open_corridor_req();
        req.grounded = false;
        req.vel = [0.0, 3.5, 16.0];
        req.combat_hint.want_aim_glide = true;
        let plan = plan_mpc(&req).expect("airborne combat plan");
        assert!(
            plan.has_step(|a| matches!(a, MpcAction::AimGlide)),
            "expected AimGlide window for combat firing, got {:?}",
            plan.steps
        );
        assert!(plan.combat_glide_s > 0.2, "combat_glide_s={}", plan.combat_glide_s);
    }

    #[test]
    fn background_mpc_worker_returns_fresh_plan_asynchronously() {
        let worker = MpcWorker::spawn();
        let req = open_corridor_req();
        worker.submit(req);
        let mut got = None;
        for _ in 0..40 {
            if let Some(p) = worker.latest() {
                got = Some(p);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let plan = got.expect("worker should compute plan asynchronously");
        assert!(plan.is_fresh(1050, [0.0, 0.0, 0.5], 1));
        assert!(plan.eval_branches >= 4);
    }
}

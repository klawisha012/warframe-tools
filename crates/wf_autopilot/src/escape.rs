//! Capsule-swept 3D PhysX `EscapeSolver` with self-contained 3D landing validation
//! (PhysX floor-below check + in-session `RespawnPit` AABB guard + elevator/extraction exemptions).

use serde::{Deserialize, Serialize};
use wf_spatial::d3;
use wf_spatial::physx::{Capsule, DynamicObstacleKind, Geometry};
use wf_spatial::telemetry::{ArcProbe, ManeuverCandidate};

use crate::air_field::{seg_aabb_hit, RespawnPit};
use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

pub const STALL_WINDOW_S: f32 = 1.5;
pub const STALL_MIN_NET_DISPLACEMENT_M: f32 = 1.2;
pub const MIN_ESCAPE_CAPSULE_RADIUS_M: f32 = 0.35;
pub const ESCAPE_AZIMUTH_COUNT: usize = 16;
pub const DEFAULT_MAX_DROP_M: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandingTargetKind {
    #[default]
    Standard,
    ElevatorShaft,
    ExtractionPad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandingReject {
    RespawnPit,
    Floorless,
}

/// Pre-landing 3D PhysX floorless & in-session `RespawnPit` guard:
/// rejects any trajectory or landing point entering an active `RespawnPit` AABB, or lacking a
/// walkable 3D `Static World Collision` floor within `max_drop_m` (default `6.0 m`), unless
/// explicitly targeting an [`LandingTargetKind::ElevatorShaft`] or [`LandingTargetKind::ExtractionPad`].
pub fn validate_landing_zone(
    trajectory: &[[f32; 3]],
    landing_pt: [f32; 3],
    geom: Option<&Geometry>,
    pits: &[RespawnPit],
    max_drop_m: f32,
    target_kind: LandingTargetKind,
) -> Result<f32, LandingReject> {
    for pit in pits {
        if pit.contains(landing_pt) {
            return Err(LandingReject::RespawnPit);
        }
        for w in trajectory.windows(2) {
            if seg_aabb_hit(w[0], w[1], pit.lo, pit.hi).is_some() {
                return Err(LandingReject::RespawnPit);
            }
        }
        if let Some(&last) = trajectory.last() {
            if seg_aabb_hit(last, landing_pt, pit.lo, pit.hi).is_some() {
                return Err(LandingReject::RespawnPit);
            }
        }
    }

    let drop = if max_drop_m > 0.0 && max_drop_m.is_finite() {
        max_drop_m
    } else {
        DEFAULT_MAX_DROP_M
    };

    if let Some(g) = geom {
        let top = [landing_pt[0], landing_pt[1] + 0.45, landing_pt[2]];
        let bot = [landing_pt[0], landing_pt[1] - drop, landing_pt[2]];
        if let Some((t, n)) = g.raycast_normal(top, bot) {
            if n[1] >= 0.55 {
                let floor_y = top[1] + (bot[1] - top[1]) * t;
                return Ok(floor_y);
            }
        }
    }

    if matches!(
        target_kind,
        LandingTargetKind::ElevatorShaft | LandingTargetKind::ExtractionPad
    ) {
        return Ok(landing_pt[1]);
    }

    Err(LandingReject::Floorless)
}

const LOW_BJ_PITCH_DEG: f32 = 15.0;
const HIGH_BJ_PITCH_DEG: f32 = 42.0;
const BACKSTEP_SLIDE_M: f32 = 1.8;
const LATERAL_SPRINT_M: f32 = 1.6;
const ROLL_DODGE_M: f32 = 3.0;
const TIGHT_AIR_ROLL_CLEARANCE_M: f32 = 0.65;
const TARGET_WALL_CLEARANCE_M: f32 = 0.60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EscapeManeuverKind {
    BackstepSlide,
    RollDodge,
    LowBulletJump,
    HighBulletJump,
}

impl EscapeManeuverKind {
    pub const ALL: [Self; 4] = [
        Self::BackstepSlide,
        Self::RollDodge,
        Self::LowBulletJump,
        Self::HighBulletJump,
    ];

    pub fn label(self, use_sling: bool) -> &'static str {
        match self {
            Self::BackstepSlide => "BackstepSlide",
            Self::RollDodge => "RollDodge",
            Self::LowBulletJump => "LowBulletJump15",
            Self::HighBulletJump if use_sling => "VoidSling42",
            Self::HighBulletJump => "HighBulletJump42",
        }
    }
}

#[derive(Clone, Debug)]
pub struct EscapeSolution {
    pub action: TasAction,
    pub maneuver: EscapeManeuverKind,
    pub azimuth_idx: u8,
    pub yaw: f32,
    pub trajectory: Vec<[f32; 3]>,
    pub landing_pos: [f32; 3],
    pub min_clearance: f32,
    pub score: f32,
    pub evaluated_count: usize,
    pub candidates: Vec<ManeuverCandidate>,
    pub arc_probes: Vec<ArcProbe>,
}

#[inline]
fn norm3_or_fwd(v: [f32; 3], fallback_goal: [f32; 3], pos: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-4 && l.is_finite() {
        return [v[0] / l, v[1] / l, v[2] / l];
    }
    let g = [fallback_goal[0] - pos[0], 0.0, fallback_goal[2] - pos[2]];
    let gl = g[0].hypot(g[2]);
    if gl > 1e-4 {
        [g[0] / gl, 0.0, g[2] / gl]
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[derive(Clone, Debug)]
pub struct EscapeSolver {
    pub window_s: f32,
    pub min_net_disp_m: f32,
    pub min_clearance_m: f32,
    pub allow_operator: bool,
    /// Suppresses long-carry BulletJump escapes when within ~14 m on the same floor as an `[X]`
    /// interact target so escaping a snag never rockets 20 m past a downed CaptureTarget.
    pub suppress_bullet_jump: bool,
    pub target_kind: LandingTargetKind,
    samples: Vec<(f32, [f32; 3], bool)>,
    accumulated_moving_s: f32,
    last_now_s: Option<f64>,
    /// Recent failed `(azimuth_idx, maneuver)` picks from the current `stuck_anchor` so consecutive
    /// escape attempts rotate directions/maneuvers instead of repeating a blocked jump forever.
    failed_picks: Vec<(u8, EscapeManeuverKind)>,
}

impl Default for EscapeSolver {
    fn default() -> Self {
        Self::new()
    }
}

impl EscapeSolver {
    pub fn new() -> Self {
        Self {
            window_s: STALL_WINDOW_S,
            min_net_disp_m: STALL_MIN_NET_DISPLACEMENT_M,
            min_clearance_m: MIN_ESCAPE_CAPSULE_RADIUS_M,
            allow_operator: false,
            suppress_bullet_jump: false,
            target_kind: LandingTargetKind::Standard,
            samples: Vec::new(),
            accumulated_moving_s: 0.0,
            last_now_s: None,
            failed_picks: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.samples.clear();
        self.accumulated_moving_s = 0.0;
        self.last_now_s = None;
        self.failed_picks.clear();
    }

    pub fn record_failed_escape(&mut self, azimuth_idx: u8, maneuver: EscapeManeuverKind) {
        if self.failed_picks.len() >= 8 {
            self.failed_picks.remove(0);
        }
        self.failed_picks.push((azimuth_idx, maneuver));
    }

    pub fn reset_retry_memory(&mut self) {
        self.failed_picks.clear();
    }

    pub fn failed_attempts(&self) -> usize {
        self.failed_picks.len()
    }

    /// Observes live displacement while actively moving; returns `true` when net displacement
    /// over `window_s` (`1.5 s` default) falls below `min_net_disp_m` (`1.2 m` default).
    pub fn observe_progress(
        &mut self,
        pos: [f32; 3],
        grounded: bool,
        moving: bool,
        dt_s: f32,
        now_s: f64,
    ) -> bool {
        if self.last_now_s.is_some_and(|prev| now_s + 1e-6 < prev) {
            self.reset();
        }
        self.last_now_s = Some(now_s);
        if !moving || dt_s <= 0.0 {
            return false;
        }

        let dt = dt_s.clamp(0.001, 0.5);
        if self.samples.is_empty() {
            self.samples.push((0.0, pos, grounded));
        }
        self.accumulated_moving_s += dt;
        self.samples.push((self.accumulated_moving_s, pos, grounded));

        let keep_after = (self.accumulated_moving_s - self.window_s - 0.30).max(0.0);
        if let Some(cut) = self.samples.iter().position(|&(t, _, _)| t >= keep_after) {
            if cut > 1 {
                self.samples.drain(0..cut - 1);
            }
        }

        if self.accumulated_moving_s + 1e-5 < self.window_s {
            return false;
        }

        let target_t = self.accumulated_moving_s - self.window_s;
        let anchor = self
            .samples
            .iter()
            .rev()
            .find(|&&(t, _, _)| t <= target_t + 1e-4)
            .or_else(|| self.samples.first())
            .copied();

        let Some((_, start_pos, _)) = anchor else {
            return false;
        };

        let d_xz = (pos[0] - start_pos[0]).hypot(pos[2] - start_pos[2]);
        let d_y = if grounded {
            (pos[1] - start_pos[1]).abs()
        } else {
            0.0
        };
        if d_xz.hypot(d_y) < self.min_net_disp_m {
            self.reset();
            return true;
        }
        false
    }

    /// Evaluates 16 azimuths × 4 maneuvers using `Geometry::capsule_sweep` (`radius >= 0.35 m`)
    /// and pure 3D `validate_landing_zone` (`RespawnPit` + PhysX floor-below check).
    #[allow(clippy::too_many_arguments)]
    pub fn solve(
        &mut self,
        state: &AgentState,
        attempted_dir: [f32; 3],
        goal: [f32; 3],
        profile: MovementProfile,
        physics: &TasPhysics,
        world: &TasWorldRef<'_>,
    ) -> Option<EscapeSolution> {
        self.solve_with_field(state, attempted_dir, goal, None, profile, physics, world)
    }

    /// Corridor-aware variant of [`Self::solve`]: when `air_field` is provided, scores escape
    /// candidates by actual 3D polyline `AirField::cost_to_go` reduction instead of straight-line
    /// Euclidean distance through walls (prevents dead-end alcove oscillation).
    #[allow(clippy::too_many_arguments)]
    pub fn solve_with_field(
        &mut self,
        state: &AgentState,
        attempted_dir: [f32; 3],
        goal: [f32; 3],
        air_field: Option<&crate::air_field::AirField>,
        profile: MovementProfile,
        physics: &TasPhysics,
        world: &TasWorldRef<'_>,
    ) -> Option<EscapeSolution> {
        let fwd_dir = norm3_or_fwd(attempted_dir, goal, state.pos);

        let min_req = self.min_clearance_m.max(MIN_ESCAPE_CAPSULE_RADIUS_M);
        // Add 3 cm over `min_req` to account for `capsule_sweep`'s 1.5 cm skin tolerance (`r_hit = r - 0.015`).
        let sweep_r = (min_req + 0.03).max(0.38);
        let use_sling = profile == MovementProfile::OperatorParkour
            && self.allow_operator
            && state.sling_energy >= 25.0;

        let base_yaw = fwd_dir[0].atan2(fwd_dir[2]);
        let base_goal_dist = d3(state.pos, goal);
        let base_field_cost = air_field.map(|af| af.cost_to_go(state.pos));
        let v_nom = profile.air_speed_m_s().max(10.0);
        let (start_wall_clr, nearest_wall_away) =
            measure_horizontal_wall_clearance(state.pos, 2.0, 16, world);

        let mut candidates = Vec::with_capacity(ESCAPE_AZIMUTH_COUNT * 4);
        let mut arc_probes = Vec::new();
        let mut best: Option<(usize, EscapeSolution)> = None;

        for az_idx in 0..ESCAPE_AZIMUTH_COUNT {
            let yaw =
                base_yaw + (az_idx as f32) * (std::f32::consts::TAU / ESCAPE_AZIMUTH_COUNT as f32);
            let dir = [yaw.sin(), yaw.cos()];

            for kind in EscapeManeuverKind::ALL {
                // When in Warframe (`state.mode != OperatorSling`) with `OperatorParkour`, still
                // probe `VoidSling42` for telemetry/tests, AND evaluate real executable
                // `HighBulletJump42` so 1.1 m PopUpBarriers under 4 m ceilings always vault cleanly.
                let sling_variants: &[bool] = if kind == EscapeManeuverKind::HighBulletJump
                    && use_sling
                    && state.mode != crate::state::MoveMode::OperatorSling
                {
                    &[true, false]
                } else {
                    &[use_sling]
                };
                for &cand_use_sling in sling_variants {
                let name = format!("{}@{az_idx}", kind.label(cand_use_sling));
                if self.suppress_bullet_jump
                    && matches!(
                        kind,
                        EscapeManeuverKind::LowBulletJump
                            | EscapeManeuverKind::HighBulletJump
                            | EscapeManeuverKind::RollDodge
                    )
                {
                    candidates.push(ManeuverCandidate {
                        name,
                        feasible: false,
                        reject_reason: "near_interact".to_owned(),
                        progress_rate: 0.0,
                        chosen: false,
                    });
                    continue;
                }
                let eval = self.evaluate_candidate(
                    state,
                    yaw,
                    dir,
                    kind,
                    cand_use_sling,
                    goal,
                    air_field,
                    sweep_r,
                    min_req,
                    start_wall_clr,
                    physics,
                    world,
                );

                match eval {
                    Ok((action, traj, landing_pos, min_clr)) => {
                        let progress_m = match (air_field, base_field_cost) {
                            (Some(af), Some(base_c)) => (base_c - af.cost_to_go(landing_pos)) * v_nom,
                            _ => base_goal_dist - d3(landing_pos, goal),
                        };
                        let mv = norm3_or_fwd(
                            [
                                landing_pos[0] - state.pos[0],
                                landing_pos[1] - state.pos[1],
                                landing_pos[2] - state.pos[2],
                            ],
                            goal,
                            state.pos,
                        );
                        // Prefer detours stepping away from a blocked straight-ahead heading only
                        // when we lack positive corridor progress along the verified 3D AirField.
                        let away_align = if air_field.is_some() && progress_m > 0.25 {
                            0.0
                        } else {
                            -(mv[0] * fwd_dir[0] + mv[1] * fwd_dir[1] + mv[2] * fwd_dir[2])
                        };
                        let local_climb = air_field.map_or(
                            goal[1] > state.pos[1] + 1.0,
                            |af| {
                                af.descent_dir(state.pos)[1] > 0.22
                                    || (goal[1] > state.pos[1] + 1.2 && base_goal_dist <= 8.0)
                            },
                        );
                        let need_ledge_climb = local_climb
                            && (goal[0] - state.pos[0]).hypot(goal[2] - state.pos[2]) <= 12.0;
                        let low_railing_ahead = state.grounded
                            && world.geom.is_some_and(|g| {
                                let knee = [state.pos[0], state.pos[1] + 0.45, state.pos[2]];
                                let chest = [state.pos[0], state.pos[1] + 1.35, state.pos[2]];
                                let k_end = [knee[0] + dir[0] * 1.8, knee[1], knee[2] + dir[1] * 1.8];
                                let c_end = [chest[0] + dir[0] * 2.2, chest[1], chest[2] + dir[1] * 2.2];
                                g.raycast(knee, k_end).is_some() && g.raycast(chest, c_end).is_none()
                            });
                        let ground_escape_failed = self.failed_picks.iter().any(|&(_, k)| {
                            matches!(k, EscapeManeuverKind::BackstepSlide | EscapeManeuverKind::RollDodge)
                        });
                        let airborne_parkour = !state.grounded && state.mode != MoveMode::Flight3D;
                        let kind_bias = match kind {
                            EscapeManeuverKind::BackstepSlide => {
                                if airborne_parkour {
                                    -1.5
                                } else if need_ledge_climb || low_railing_ahead {
                                    0.0
                                } else {
                                    1.4
                                }
                            }
                            EscapeManeuverKind::RollDodge => {
                                if airborne_parkour {
                                    1.8
                                } else if need_ledge_climb || low_railing_ahead {
                                    0.0
                                } else {
                                    1.2
                                }
                            }
                            EscapeManeuverKind::LowBulletJump => {
                                if airborne_parkour {
                                    if need_ledge_climb || local_climb { 2.4 } else { 1.5 }
                                } else if need_ledge_climb {
                                    3.0
                                } else if low_railing_ahead
                                    && az_idx.min(ESCAPE_AZIMUTH_COUNT - az_idx) <= 3
                                    && d3(landing_pos, goal) <= base_goal_dist + 3.0
                                {
                                    2.5
                                } else if local_climb || ground_escape_failed {
                                    1.8
                                } else {
                                    -1.5
                                }
                            }
                            EscapeManeuverKind::HighBulletJump => {
                                let descending_goal = goal[1] < state.pos[1] - 2.0
                                    && air_field.is_none_or(|af| af.descent_dir(state.pos)[1] < 0.15);
                                if need_ledge_climb || local_climb {
                                    3.2
                                } else if descending_goal {
                                    -6.0
                                } else if ground_escape_failed {
                                    0.0
                                } else {
                                    -3.0
                                }
                            }
                        };
                        let mut retry_pen = 0.0f32;
                        for &(f_az, f_kind) in &self.failed_picks {
                            let az_diff = {
                                let d = (az_idx as i32 - f_az as i32).abs();
                                d.min(ESCAPE_AZIMUTH_COUNT as i32 - d)
                            };
                            if az_diff == 0 && f_kind == kind {
                                retry_pen += 28.0;
                            } else if az_diff <= 1 {
                                retry_pen += 14.0;
                            } else if az_diff <= 2 {
                                retry_pen += 9.0;
                            }
                        }
                        // After a failed escape attempt, reward backing/sidestepping off the jammed
                        // doorframe/corner instead of grinding adjacent forward angles.
                        let retry_backout_bonus = if !self.failed_picks.is_empty() {
                            away_align.max(0.0) * 4.0
                        } else {
                            0.0
                        };
                        let ground_retry_bonus = if !self.failed_picks.is_empty()
                            && matches!(kind, EscapeManeuverKind::BackstepSlide | EscapeManeuverKind::RollDodge)
                            && self.failed_picks.iter().any(|&(_, k)| {
                                matches!(k, EscapeManeuverKind::HighBulletJump | EscapeManeuverKind::LowBulletJump)
                            })
                        {
                            3.5
                        } else {
                            0.0
                        };
                        // Prevent wild 15-20 m sideways/backwards BulletJumps from drowning out
                        // clean 2-3.5 m BackstepSlide/RollDodge unsticks via polyline projection spikes.
                        let az_off = az_idx.min(ESCAPE_AZIMUTH_COUNT - az_idx);
                        let sideways_bj_pen = if az_off >= 3
                            && !need_ledge_climb
                            && matches!(kind, EscapeManeuverKind::LowBulletJump | EscapeManeuverKind::HighBulletJump)
                        {
                            4.0
                        } else {
                            0.0
                        };
                        let wall_away_bonus = if start_wall_clr < TIGHT_AIR_ROLL_CLEARANCE_M {
                            let traj_wall_clr = measure_trajectory_wall_clearance(&traj, 2.0, world);
                            let dx = landing_pos[0] - state.pos[0];
                            let dz = landing_pos[2] - state.pos[2];
                            let dl = dx.hypot(dz);
                            let away_wall_dot = if dl > 1e-4 {
                                nearest_wall_away
                                    .map_or(0.0, |wn| (dx * wn[0] + dz * wn[1]) / dl)
                            } else {
                                0.0
                            };
                            let clr_term = if traj_wall_clr >= TARGET_WALL_CLEARANCE_M {
                                3.0 + (traj_wall_clr.min(1.6) - TARGET_WALL_CLEARANCE_M) * 2.5
                            } else {
                                -(TARGET_WALL_CLEARANCE_M - traj_wall_clr) * 14.0
                            };
                            away_wall_dot * 4.0 + clr_term
                        } else {
                            0.0
                        };
                        let score = progress_m.clamp(-8.0, 8.0) * 1.15
                            + min_clr.min(1.8) * 2.4
                            + away_align * 0.65
                            + kind_bias
                            + retry_backout_bonus
                            + ground_retry_bonus
                            + wall_away_bonus
                            - sideways_bj_pen
                            - retry_pen;

                        let cand_idx = candidates.len();
                        candidates.push(ManeuverCandidate {
                            name,
                            feasible: true,
                            reject_reason: String::new(),
                            progress_rate: progress_m / 0.45,
                            chosen: false,
                        });

                        let executable_action = !(matches!(action, TasAction::VoidSling { .. })
                            && state.mode != crate::state::MoveMode::OperatorSling);
                        if executable_action && best.as_ref().is_none_or(|(_, b)| score > b.score) {
                            best = Some((
                                cand_idx,
                                EscapeSolution {
                                    action,
                                    maneuver: kind,
                                    azimuth_idx: az_idx as u8,
                                    yaw,
                                    trajectory: traj,
                                    landing_pos,
                                    min_clearance: min_clr,
                                    score,
                                    evaluated_count: ESCAPE_AZIMUTH_COUNT * 4,
                                    candidates: Vec::new(),
                                    arc_probes: Vec::new(),
                                },
                            ));
                        }
                    }
                    Err((reason, pts, hit_pos)) => {
                        if az_idx % 4 == 0 && matches!(kind, EscapeManeuverKind::LowBulletJump | EscapeManeuverKind::HighBulletJump) {
                            arc_probes.push(ArcProbe {
                                kind: "bj".to_owned(),
                                points: pts,
                                clear: false,
                                hit_pos,
                            });
                        }
                        candidates.push(ManeuverCandidate {
                            name,
                            feasible: false,
                            reject_reason: reason.to_owned(),
                            progress_rate: 0.0,
                            chosen: false,
                        });
                    }
                }
                }
            }
        }

        let (chosen_idx, mut sol) = match best {
            Some(pair) => pair,
            None => {
                let p0 = state.pos;
                // Airborne over a vertical shaft / wind tunnel near the upper deck (`goal` is at
                // or below our height and forward chest raycast toward `goal` is clear): exit
                // horizontally toward `goal` instead of jumping 68° straight up into the ceiling!
                let to_g = [goal[0] - p0[0], goal[2] - p0[2]];
                let g_xz = to_g[0].hypot(to_g[1]);
                if !state.grounded && g_xz > 1.0 && goal[1] <= p0[1] + 2.5 {
                    let g_dir = [to_g[0] / g_xz, to_g[1] / g_xz];
                    let g_yaw = g_dir[0].atan2(g_dir[1]);
                    let probe_d = g_xz.min(4.5);
                    let chest_clear = world.geom.map_or(true, |g| {
                        g.raycast(
                            [p0[0], p0[1] + 0.75, p0[2]],
                            [p0[0] + g_dir[0] * probe_d, p0[1] + 0.75, p0[2] + g_dir[1] * probe_d],
                        )
                        .is_none()
                    });
                    if chest_clear {
                        let act = if state.air_roll_ok
                            && start_wall_clr >= TIGHT_AIR_ROLL_CLEARANCE_M
                        {
                            TasAction::AirRoll { yaw: g_yaw }
                        } else if state.air_jumps > 0 {
                            TasAction::DoubleJump { dir: g_dir }
                        } else {
                            TasAction::BulletJump { yaw: g_yaw, pitch: 20.0f32.to_radians() }
                        };
                        let landing_pos = [
                            p0[0] + g_dir[0] * probe_d,
                            p0[1],
                            p0[2] + g_dir[1] * probe_d,
                        ];
                        let traj = vec![p0, landing_pos];
                        candidates.push(ManeuverCandidate {
                            name: "ShaftLipExit".to_owned(),
                            feasible: true,
                            reject_reason: "shaft_lip_exit".to_owned(),
                            progress_rate: 4.0,
                            chosen: true,
                        });
                        return Some(EscapeSolution {
                            action: act,
                            maneuver: EscapeManeuverKind::RollDodge,
                            azimuth_idx: 0,
                            yaw: g_yaw,
                            trajectory: traj,
                            landing_pos,
                            min_clearance: 0.45,
                            score: 1.0,
                            evaluated_count: candidates.len(),
                            candidates,
                            arc_probes,
                        });
                    }
                }

                // Low-overhang / tight-corner crouched Slide escape (universal across all tilesets):
                // When standing sweeps (`h = 0.96+0.22 = 1.18 m`, `r = 0.38 m`) fail under a low
                // overhang (`ceil ~ 1.0–1.4 m`) or tight wall corner (`static ~ 0.20 m`), probe
                // all 16 azimuths with zero-radius waist/knee rays first (never self-intersects a
                // side wall at 0.20 m!), then verify crouched capsule clearance after separation.
                if state.grounded {
                    let crouch_cap = Capsule { radius: 0.24, height: 0.76 };
                    let mut best_crouch: Option<(u8, f32, [f32; 2], [f32; 3], f32)> = None;
                    for az_idx in 0..ESCAPE_AZIMUTH_COUNT {
                        let yaw = base_yaw
                            + (az_idx as f32) * (std::f32::consts::TAU / ESCAPE_AZIMUTH_COUNT as f32);
                        let dir = [yaw.sin(), yaw.cos()];
                        let waist_a = [p0[0], p0[1] + 0.55, p0[2]];
                        let waist_b = [p0[0] + dir[0] * 2.6, p0[1] + 0.55, p0[2] + dir[1] * 2.6];
                        let knee_a = [p0[0], p0[1] + 0.28, p0[2]];
                        let knee_b = [p0[0] + dir[0] * 2.6, p0[1] + 0.28, p0[2] + dir[1] * 2.6];
                        let ray_clear = world.geom.map_or(2.6, |g| {
                            let w_m = g.raycast(waist_a, waist_b).map_or(2.6, |t| t * 2.6);
                            let k_m = g.raycast(knee_a, knee_b).map_or(2.6, |t| t * 2.6);
                            w_m.min(k_m)
                        });
                        if ray_clear < 1.0 {
                            continue;
                        }
                        let sep_d = 0.30f32.min(ray_clear * 0.4);
                        let start_c = [p0[0] + dir[0] * sep_d, p0[1] + 0.14, p0[2] + dir[1] * sep_d];
                        let end_c = [p0[0] + dir[0] * ray_clear, p0[1] + 0.14, p0[2] + dir[1] * ray_clear];
                        let cap_span = (ray_clear - sep_d).max(0.1);
                        let clear_m = world
                            .geom
                            .and_then(|g| g.capsule_sweep(start_c, end_c, crouch_cap))
                            .map_or(ray_clear, |t| sep_d + (t * cap_span - 0.10).max(0.0));
                        if clear_m < 0.75 {
                            continue;
                        }
                        let landing = [p0[0] + dir[0] * clear_m, p0[1], p0[2] + dir[1] * clear_m];
                        let Ok(fy) = validate_landing_zone(
                            &[p0, landing],
                            landing,
                            world.geom,
                            world.pits,
                            DEFAULT_MAX_DROP_M,
                            self.target_kind,
                        ) else {
                            continue;
                        };
                        let landed = [landing[0], fy, landing[2]];
                        let prog = match (air_field, base_field_cost) {
                            (Some(af), Some(bc)) => (bc - af.cost_to_go(landed)) * v_nom,
                            _ => base_goal_dist - d3(landed, goal),
                        };
                        let score = clear_m * 1.8 + prog.clamp(-4.0, 4.0);
                        if best_crouch.as_ref().is_none_or(|b| score > b.4) {
                            best_crouch = Some((az_idx as u8, yaw, dir, landed, score));
                        }
                    }
                    if let Some((az_idx, yaw, dir, landed, score)) = best_crouch {
                        let traj = vec![p0, landed];
                        candidates.push(ManeuverCandidate {
                            name: format!("CrouchSlide@{az_idx}"),
                            feasible: true,
                            reject_reason: "crouch_overhang_escape".to_owned(),
                            progress_rate: 3.5,
                            chosen: true,
                        });
                        return Some(EscapeSolution {
                            action: TasAction::Slide { dir },
                            maneuver: EscapeManeuverKind::BackstepSlide,
                            azimuth_idx: az_idx,
                            yaw,
                            trajectory: traj,
                            landing_pos: landed,
                            min_clearance: 0.26,
                            score,
                            evaluated_count: candidates.len(),
                            candidates,
                            arc_probes,
                        });
                    }
                }

                // Narrow open-top pit/trench escape (e.g. Orokin recessed trench `f88667d3f99d`):
                // when all 64 wide-capsule horizontal/angled sweeps are boxed in by pit walls,
                // verify straight-up headroom (`0.25 m -> +2.55 m`, radius `0.25 m`) so low ceilings
                // still reject, then launch a steep 68° BulletJump out of the trench.
                let top_clear = world.geom.is_some_and(|g| {
                    g.capsule_sweep(
                        [p0[0], p0[1] + 0.25, p0[2]],
                        [p0[0], p0[1] + 2.55, p0[2]],
                        Capsule {
                            radius: 0.25,
                            height: 1.10,
                        },
                    )
                    .is_none()
                });
                if !top_clear {
                    return None;
                }
                let pitch = 68.0f32.to_radians();
                let act = TasAction::BulletJump { yaw: base_yaw, pitch };
                let landing_pos = [
                    p0[0] + base_yaw.sin() * 2.2,
                    p0[1] + 3.2,
                    p0[2] + base_yaw.cos() * 2.2,
                ];
                let traj = vec![p0, [p0[0], p0[1] + 2.6, p0[2]], landing_pos];
                let idx = candidates.len();
                candidates.push(ManeuverCandidate {
                    name: "VerticalPitBJ".to_owned(),
                    feasible: true,
                    reject_reason: "vertical_pit_escape".to_owned(),
                    progress_rate: 3.0,
                    chosen: true,
                });
                (
                    idx,
                    EscapeSolution {
                        action: act,
                        maneuver: EscapeManeuverKind::HighBulletJump,
                        azimuth_idx: 0,
                        yaw: base_yaw,
                        trajectory: traj,
                        landing_pos,
                        min_clearance: 0.25,
                        score: 0.0,
                        evaluated_count: candidates.len(),
                        candidates: Vec::new(),
                        arc_probes: Vec::new(),
                    },
                )
            }
        };
        if let Some(c) = candidates.get_mut(chosen_idx) {
            c.chosen = true;
        }
        arc_probes.push(ArcProbe {
            kind: match sol.maneuver {
                EscapeManeuverKind::BackstepSlide | EscapeManeuverKind::RollDodge => "roll".to_owned(),
                EscapeManeuverKind::LowBulletJump | EscapeManeuverKind::HighBulletJump => "bj".to_owned(),
            },
            points: sol.trajectory.clone(),
            clear: true,
            hit_pos: None,
        });
        sol.evaluated_count = candidates.len();
        sol.candidates = candidates;
        sol.arc_probes = arc_probes;
        Some(sol)
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn evaluate_candidate(
        &self,
        state: &AgentState,
        yaw: f32,
        dir: [f32; 2],
        kind: EscapeManeuverKind,
        use_sling: bool,
        goal: [f32; 3],
        air_field: Option<&crate::air_field::AirField>,
        sweep_r: f32,
        min_req: f32,
        start_wall_clr: f32,
        physics: &TasPhysics,
        world: &TasWorldRef<'_>,
    ) -> Result<(TasAction, Vec<[f32; 3]>, [f32; 3], f32), (&'static str, Vec<[f32; 3]>, Option<[f32; 3]>)> {
        let eff_max_drop = if goal[1] < state.pos[1] - 4.0 {
            (state.pos[1] - goal[1] + 4.0).clamp(DEFAULT_MAX_DROP_M, 18.0)
        } else {
            DEFAULT_MAX_DROP_M
        };
        match kind {
            EscapeManeuverKind::BackstepSlide => {
                let p0 = state.pos;
                let nx = p0[0] + dir[0] * BACKSTEP_SLIDE_M;
                let nz = p0[2] + dir[1] * BACKSTEP_SLIDE_M;
                let ny = TasPhysics::find_floor_below([nx, p0[1], nz], world.geom, 1.05, 1.25)
                    .unwrap_or(p0[1]);
                let mut p1 = [nx, ny, nz];
                if let Some(hit) = sweep_escape_segment(p0, p1, sweep_r, 1.05, 0.30, true, world) {
                    return Err(("capsule_hit", vec![p0, p1], Some(hit)));
                }
                let y1 = match validate_landing_zone(
                    &[p0, p1],
                    p1,
                    world.geom,
                    world.pits,
                    eff_max_drop,
                    self.target_kind,
                ) {
                    Ok(fy) => fy,
                    Err(LandingReject::RespawnPit) => {
                        return Err(("respawn_pit", vec![p0, p1], Some(p1)))
                    }
                    Err(LandingReject::Floorless) => {
                        return Err(("floorless", vec![p0, p1], Some(p1)))
                    }
                };
                if (y1 - p0[1]).abs() <= 1.2 {
                    p1[1] = y1;
                }

                // Choose lateral sprint leg (+90° vs -90° ordered by goal proximity, with straight fallback).
                let lat_a = [dir[1], -dir[0]];
                let lat_b = [-dir[1], dir[0]];
                let cand_a = [
                    p1[0] + lat_a[0] * LATERAL_SPRINT_M,
                    p1[1],
                    p1[2] + lat_a[1] * LATERAL_SPRINT_M,
                ];
                let cand_b = [
                    p1[0] + lat_b[0] * LATERAL_SPRINT_M,
                    p1[1],
                    p1[2] + lat_b[1] * LATERAL_SPRINT_M,
                ];
                let cand_fwd = [p1[0] + dir[0] * 1.1, p1[1], p1[2] + dir[1] * 1.1];
                let prefer_a = match air_field {
                    Some(af) => af.cost_to_go(cand_a) <= af.cost_to_go(cand_b),
                    None => d3(cand_a, goal) <= d3(cand_b, goal),
                };
                let mut lat_opts = if prefer_a {
                    [cand_a, cand_b, cand_fwd]
                } else {
                    [cand_b, cand_a, cand_fwd]
                };
                let mut chosen_leg2: Option<([f32; 3], f32)> = None;
                for p2 in &mut lat_opts {
                    if sweep_escape_segment(p1, *p2, sweep_r, 1.18, 0.22, false, world).is_some() {
                        continue;
                    }
                    if let Ok(fy2) = validate_landing_zone(
                        &[p0, p1, *p2],
                        *p2,
                        world.geom,
                        world.pits,
                        eff_max_drop,
                        self.target_kind,
                    ) {
                        let landed = [p2[0], fy2, p2[2]];
                        chosen_leg2 = Some((landed, fy2));
                        break;
                    }
                }
                let Some((landed, _)) = chosen_leg2 else {
                    return Err(("lateral_blocked", vec![p0, p1], Some(p1)));
                };
                let traj = vec![p0, p1, landed];
                let min_clr = measure_trajectory_clearance(&traj, sweep_r, world);
                if min_clr < min_req {
                    return Err(("clearance_margin", traj, Some(landed)));
                }
                let act = if state.mode == MoveMode::Flight3D {
                    TasAction::FlightThrust3D {
                        dir: [dir[0], 0.0, dir[1]],
                        boost: false,
                    }
                } else if state.vel[0].hypot(state.vel[2]) >= 5.0 {
                    TasAction::Slide { dir }
                } else {
                    TasAction::Sprint { dir }
                };
                Ok((act, traj, landed, min_clr))
            }

            EscapeManeuverKind::RollDodge => {
                if !state.grounded && !state.air_roll_ok {
                    return Err(("air_roll_spent", vec![state.pos], None));
                }
                if !state.grounded && start_wall_clr < TIGHT_AIR_ROLL_CLEARANCE_M {
                    return Err(("tight_air_roll", vec![state.pos], None));
                }
                let p0 = state.pos;
                let mut pts = Vec::with_capacity(4);
                pts.push(p0);
                let mut cur = p0;
                for step in 1..=3 {
                    let nx = p0[0] + dir[0] * (ROLL_DODGE_M * step as f32 / 3.0);
                    let nz = p0[2] + dir[1] * (ROLL_DODGE_M * step as f32 / 3.0);
                    let ny = if state.grounded {
                        TasPhysics::find_floor_below([nx, cur[1], nz], world.geom, 0.85, 0.95)
                            .unwrap_or(cur[1])
                    } else {
                        cur[1]
                    };
                    let next = [nx, ny, nz];
                    if let Some(hit) =
                        sweep_escape_segment(cur, next, sweep_r, 1.05, 0.30, step == 1, world)
                    {
                        pts.push(next);
                        return Err(("capsule_hit", pts, Some(hit)));
                    }
                    cur = next;
                    pts.push(cur);
                }
                let fy = match validate_landing_zone(
                    &pts,
                    cur,
                    world.geom,
                    world.pits,
                    eff_max_drop,
                    self.target_kind,
                ) {
                    Ok(y) => y,
                    Err(LandingReject::RespawnPit) => return Err(("respawn_pit", pts, Some(cur))),
                    Err(LandingReject::Floorless) => return Err(("floorless", pts, Some(cur))),
                };
                let landed = [cur[0], fy, cur[2]];
                if let Some(last) = pts.last_mut() {
                    *last = landed;
                }
                let min_clr = measure_trajectory_clearance(&pts, sweep_r, world);
                if min_clr < min_req {
                    return Err(("clearance_margin", pts, Some(landed)));
                }
                if !state.grounded
                    && measure_trajectory_wall_clearance(&pts, 2.0, world)
                        < TIGHT_AIR_ROLL_CLEARANCE_M
                {
                    return Err(("tight_air_roll", pts, Some(landed)));
                }
                let act = if state.grounded {
                    TasAction::GroundRoll { dir }
                } else {
                    TasAction::AirRoll { yaw }
                };
                Ok((act, pts, landed, min_clr))
            }

            EscapeManeuverKind::LowBulletJump | EscapeManeuverKind::HighBulletJump => {
                // Warframe ignores ground BulletJump mid-air: allow airborne DoubleJump on the
                // LowBulletJump slot (when air_jumps > 0) or VoidSling when Operator is enabled.
                let is_air_dj =
                    !state.grounded && !use_sling && kind == EscapeManeuverKind::LowBulletJump;
                if !state.grounded && !use_sling && !(is_air_dj && state.air_jumps > 0) {
                    return Err(("airborne_no_bj", vec![state.pos], None));
                }
                let pitch_deg = if kind == EscapeManeuverKind::LowBulletJump {
                    LOW_BJ_PITCH_DEG
                } else {
                    HIGH_BJ_PITCH_DEG
                };
                let pitch = pitch_deg.to_radians();
                let p0 = state.pos;

                // Hard overhead overhang gate: sweep vertical launch headroom at `state.pos`
                // (`0.25 m -> 1.10 m` foot with `1.15 m` capsule = `2.25 m` top) so low ceilings
                // (`<= 2.2 m`, e.g. 1.8 m slab in Tile f0866f6527ca) reject ALL upward launches!
                if let Some(g) = world.geom {
                    let head_a = [p0[0], p0[1] + 0.25, p0[2]];
                    let head_b = [p0[0] + dir[0] * 0.30, p0[1] + 1.10, p0[2] + dir[1] * 0.30];
                    if let Some(t) = g.capsule_sweep(
                        head_a,
                        head_b,
                        Capsule {
                            radius: sweep_r,
                            height: 1.15,
                        },
                    ) {
                        let hit = [
                            head_a[0] + (head_b[0] - head_a[0]) * t,
                            head_a[1] + (head_b[1] - head_a[1]) * t + 1.15,
                            head_a[2] + (head_b[2] - head_a[2]) * t,
                        ];
                        return Err(("ceiling_overhang", vec![head_a, head_b], Some(hit)));
                    }
                }

                let is_sling = kind == EscapeManeuverKind::HighBulletJump && use_sling;
                let mut pts = Vec::with_capacity(10);
                let start_air = [p0[0], p0[1] + 0.25, p0[2]];
                pts.push(start_air);

                if is_sling {
                    let cp = pitch.cos();
                    let dir3 = [yaw.sin() * cp, pitch.sin(), yaw.cos() * cp];
                    let sling_len = 8.4f32;
                    let steps = 6usize;
                    let mut cur = start_air;
                    for s in 1..=steps {
                        let d = sling_len * (s as f32 / steps as f32);
                        let next = [
                            start_air[0] + dir3[0] * d,
                            start_air[1] + dir3[1] * d,
                            start_air[2] + dir3[2] * d,
                        ];
                        if let Some(hit) =
                            sweep_escape_segment(cur, next, sweep_r, 1.15, 0.0, s == 1, world)
                        {
                            pts.push(next);
                            return Err(("capsule_hit", pts, Some(hit)));
                        }
                        cur = next;
                        pts.push(cur);
                    }
                } else {
                    let s_scale = physics.speed_scale;
                    let mut vel = if is_air_dj {
                        let horiz_spd = (physics.model.sprint_speed * s_scale).max(8.0);
                        [
                            dir[0] * horiz_spd,
                            physics.model.double_jump_vv * s_scale.min(1.5),
                            dir[1] * horiz_spd,
                        ]
                    } else {
                        let mut v = physics.model.bj_launch(dir, pitch);
                        v[0] *= s_scale;
                        v[2] *= s_scale;
                        v[1] *= s_scale.min(1.5);
                        v
                    };
                    let sub_dt = 0.07f32;
                    let steps = if kind == EscapeManeuverKind::LowBulletJump {
                        8usize
                    } else {
                        10usize
                    };
                    let mut cur = start_air;
                    for step in 0..steps {
                        let drag = (1.0 - physics.model.air_drag * sub_dt).max(0.0);
                        vel[0] *= drag;
                        vel[2] *= drag;
                        let vy0 = vel[1];
                        let vy1 = vy0 - physics.model.gravity * sub_dt;
                        vel[1] = vy1;
                        let mut next = [
                            cur[0] + vel[0] * sub_dt,
                            cur[1] + 0.5 * (vy0 + vy1) * sub_dt,
                            cur[2] + vel[2] * sub_dt,
                        ];

                        // Touchdown check on descending branch so landing floor doesn't self-collide.
                        let mut landed_early = false;
                        if step >= 3 && vy1 < 0.0 {
                            if let Some(g) = world.geom {
                                let top = [next[0], cur[1].max(next[1]) + 0.35, next[2]];
                                let bot = [next[0], next[1] - 0.30, next[2]];
                                if let Some((t, n)) = g.raycast_normal(top, bot) {
                                    if n[1] >= 0.60 {
                                        let fy = top[1] + (bot[1] - top[1]) * t;
                                        if next[1] <= fy + 0.28 {
                                            next[1] = fy + 0.28;
                                            landed_early = true;
                                        }
                                    }
                                }
                            }
                        }

                        // Stop cleanly if the arc reaches the goal pad (e.g. extraction bay)
                        // before overshooting into a solid back wall behind the goal.
                        let seg_dx = next[0] - cur[0];
                        let seg_dz = next[2] - cur[2];
                        let seg_l2 = seg_dx * seg_dx + seg_dz * seg_dz;
                        if seg_l2 > 1e-4 {
                            let proj = (((goal[0] - cur[0]) * seg_dx + (goal[2] - cur[2]) * seg_dz)
                                / seg_l2)
                                .clamp(0.0, 1.0);
                            let qx = cur[0] + seg_dx * proj;
                            let qy = cur[1] + (next[1] - cur[1]) * proj;
                            let qz = cur[2] + seg_dz * proj;
                            if (qx - goal[0]).hypot(qz - goal[2]) <= 2.2
                                && (qy - goal[1]).abs() <= 2.8
                            {
                                next = [qx, qy, qz];
                                landed_early = true;
                            }
                        }

                        if let Some(hit) =
                            sweep_escape_segment(cur, next, sweep_r, 1.15, 0.0, step == 0, world)
                        {
                            pts.push(next);
                            return Err(("capsule_hit", pts, Some(hit)));
                        }
                        cur = next;
                        pts.push(cur);
                        if landed_early {
                            break;
                        }
                    }
                }

                let end_air = *pts.last().unwrap_or(&start_air);
                let fy = match validate_landing_zone(
                    &pts,
                    end_air,
                    world.geom,
                    world.pits,
                    eff_max_drop,
                    self.target_kind,
                ) {
                    Ok(y) => y,
                    Err(LandingReject::RespawnPit) => {
                        return Err(("respawn_pit", pts, Some(end_air)))
                    }
                    Err(LandingReject::Floorless) => return Err(("floorless", pts, Some(end_air))),
                };
                let landed = [end_air[0], fy, end_air[2]];
                let min_clr = measure_trajectory_clearance(&pts, sweep_r, world);
                if min_clr < min_req {
                    return Err(("clearance_margin", pts, Some(landed)));
                }
                let act = if is_sling {
                    TasAction::VoidSling {
                        yaw,
                        pitch,
                        charge_s: 0.08,
                    }
                } else if is_air_dj {
                    TasAction::DoubleJump { dir }
                } else {
                    TasAction::BulletJump { yaw, pitch }
                };
                Ok((act, pts, landed, min_clr))
            }
        }
    }
}

fn sweep_escape_segment(
    a: [f32; 3],
    b: [f32; 3],
    r_sweep: f32,
    cap_h: f32,
    lift: f32,
    allow_wall_sep: bool,
    world: &TasWorldRef<'_>,
) -> Option<[f32; 3]> {
    for obs in world.dynamics {
        if !obs.has_valid_bounds()
            || !matches!(
                obs.kind,
                DynamicObstacleKind::PopUpBarrier
                    | DynamicObstacleKind::TallPillar
                    | DynamicObstacleKind::DoorLeaf
            )
        {
            continue;
        }
        let lo = [obs.lo[0] - r_sweep, obs.lo[1] - cap_h, obs.lo[2] - r_sweep];
        let hi = [obs.hi[0] + r_sweep, obs.hi[1], obs.hi[2] + r_sweep];
        if seg_aabb_hit(a, b, lo, hi).is_some() {
            let cx = 0.5 * (obs.lo[0] + obs.hi[0]);
            let cz = 0.5 * (obs.lo[2] + obs.hi[2]);
            let moving_out = allow_wall_sep
                && (b[0] - cx).hypot(b[2] - cz) > (a[0] - cx).hypot(a[2] - cz) + 0.25;
            if !moving_out {
                return Some([
                    0.5 * (a[0] + b[0]),
                    0.5 * (a[1] + b[1]) + 0.6,
                    0.5 * (a[2] + b[2]),
                ]);
            }
        }
    }

    let g = world.geom?;
    let sa = [a[0], a[1] + lift, a[2]];
    let sb = [b[0], b[1] + lift, b[2]];
    let cap = Capsule {
        radius: r_sweep,
        height: cap_h,
    };
    let t = g.capsule_sweep(sa, sb, cap)?;

    if allow_wall_sep && t <= 1e-4 {
        let dseg = [sb[0] - sa[0], sb[1] - sa[1], sb[2] - sa[2]];
        let dlen = (dseg[0] * dseg[0] + dseg[1] * dseg[1] + dseg[2] * dseg[2]).sqrt();
        if dlen > 0.15 {
            let u = [dseg[0] / dlen, dseg[1] / dlen, dseg[2] / dlen];
            let d0 = g.point_distance([sa[0], sa[1] + 0.50, sa[2]], 1.2);
            let sep = (r_sweep - d0 + 0.08).clamp(0.16, 0.45).min(dlen * 0.45);
            let nudged = [sa[0] + u[0] * sep, sa[1] + u[1] * sep, sa[2] + u[2] * sep];
            let d1 = g.point_distance([nudged[0], nudged[1] + 0.50, nudged[2]], 1.2);
            if d1 > d0 + 0.04
                && g.raycast(
                    [sa[0], sa[1] + 0.50, sa[2]],
                    [nudged[0], nudged[1] + 0.50, nudged[2]],
                )
                .is_none()
                && g.capsule_sweep(nudged, sb, cap).is_none()
            {
                return None;
            }
        }
    }

    Some([
        sa[0] + (sb[0] - sa[0]) * t,
        sa[1] + (sb[1] - sa[1]) * t + 0.5 * cap_h,
        sa[2] + (sb[2] - sa[2]) * t,
    ])
}

fn measure_trajectory_clearance(
    pts: &[[f32; 3]],
    sweep_r: f32,
    world: &TasWorldRef<'_>,
) -> f32 {
    let Some(g) = world.geom else {
        return 1.5;
    };
    let guaranteed_floor = (sweep_r - 0.015).max(MIN_ESCAPE_CAPSULE_RADIUS_M);
    let mut min_d = 2.0f32;
    for p in pts.iter().skip(1) {
        let d = g.point_distance([p[0], p[1] + 0.65, p[2]], 2.0);
        min_d = min_d.min(d);
    }
    min_d.max(guaranteed_floor)
}

/// Measures horizontal distance to the nearest vertical wall/obstacle at chest height (`+0.80 m`)
/// and returns `(min_wall_dist, Some(outward_wall_normal_xz))` pointing away from the wall.
fn measure_horizontal_wall_clearance(
    pos: [f32; 3],
    max_r: f32,
    rays: usize,
    world: &TasWorldRef<'_>,
) -> (f32, Option<[f32; 2]>) {
    let mut min_d = max_r;
    let mut wall_away: Option<[f32; 2]> = None;
    let origin = [pos[0], pos[1] + 0.80, pos[2]];

    if let Some(g) = world.geom {
        for i in 0..rays {
            let a = (i as f32) * (std::f32::consts::TAU / rays as f32);
            let u = [a.sin(), a.cos()];
            let end = [origin[0] + u[0] * max_r, origin[1], origin[2] + u[1] * max_r];
            if let Some((t, n)) = g.raycast_normal(origin, end) {
                if n[1].abs() < 0.55 {
                    let d = t * max_r;
                    if d < min_d {
                        min_d = d;
                        let nlen = n[0].hypot(n[2]);
                        let away = if nlen > 1e-4 {
                            let mut nh = [n[0] / nlen, n[2] / nlen];
                            if nh[0] * (-u[0]) + nh[1] * (-u[1]) < 0.0 {
                                nh = [-nh[0], -nh[1]];
                            }
                            nh
                        } else {
                            [-u[0], -u[1]]
                        };
                        wall_away = Some(away);
                    }
                }
            }
        }
    }

    for obs in world.dynamics {
        if !obs.has_valid_bounds()
            || !matches!(
                obs.kind,
                DynamicObstacleKind::PopUpBarrier
                    | DynamicObstacleKind::TallPillar
                    | DynamicObstacleKind::DoorLeaf
            )
        {
            continue;
        }
        if origin[1] < obs.lo[1] || origin[1] > obs.hi[1] {
            continue;
        }
        let cx = origin[0].clamp(obs.lo[0], obs.hi[0]);
        let cz = origin[2].clamp(obs.lo[2], obs.hi[2]);
        let dx = origin[0] - cx;
        let dz = origin[2] - cz;
        let d = dx.hypot(dz);
        if d < min_d {
            min_d = d;
            if d > 1e-4 {
                wall_away = Some([dx / d, dz / d]);
            }
        }
    }

    (min_d, wall_away)
}

fn measure_trajectory_wall_clearance(
    pts: &[[f32; 3]],
    max_r: f32,
    world: &TasWorldRef<'_>,
) -> f32 {
    let mut min_d = max_r;
    for p in pts.iter().skip(1) {
        let (d, _) = measure_horizontal_wall_clearance(*p, max_r, 8, world);
        min_d = min_d.min(d);
    }
    min_d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::air_field::RespawnPit;
    use wf_spatial::physx::Geometry;

    fn quad_xz(x0: f32, x1: f32, y: f32, z0: f32, z1: f32) -> [[[f32; 3]; 3]; 2] {
        [
            [[x0, y, z0], [x1, y, z0], [x1, y, z1]],
            [[x0, y, z0], [x1, y, z1], [x0, y, z1]],
        ]
    }

    fn wall_xy(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> [[[f32; 3]; 3]; 2] {
        [
            [[x0, y0, z], [x1, y0, z], [x1, y1, z]],
            [[x0, y0, z], [x1, y1, z], [x0, y1, z]],
        ]
    }

    #[test]
    fn triggers_when_net_displacement_under_1_2m_over_1_5s_while_moving() {
        let mut solver = EscapeSolver::new();
        let mut t = 0.0f64;

        // Idle / non-moving frames (e.g. console interaction) never trigger stall.
        for _ in 0..40 {
            t += 0.05;
            assert!(!solver.observe_progress([0.0, 0.0, 0.0], true, false, 0.05, t));
        }

        // Moving cleanly (> 1.2 m over 1.5 s) never triggers stall.
        let mut z = 0.0f32;
        for _ in 0..35 {
            t += 0.05;
            z += 0.25;
            assert!(!solver.observe_progress([0.0, 0.0, z], true, true, 0.05, t));
        }

        // Pinned / oscillating < 1.2 m over 1.5 s (including an airborne in-place hop!) triggers stall.
        solver.reset();
        let mut triggered = false;
        for step in 0..32 {
            t += 0.05;
            let osc_z = z + ((step as f32 * 0.5).sin() * 0.35);
            let airborne_hop = step == 15;
            let y = if airborne_hop { 2.4 } else { 0.0 };
            if solver.observe_progress([0.0, y, osc_z], !airborne_hop, true, 0.05, t) {
                triggered = true;
                break;
            }
        }
        assert!(
            triggered,
            "must trigger when net displacement < 1.2 m over 1.5 s while moving"
        );
    }

    #[test]
    fn tile_f0866f6527ca_low_overhang_rejects_all_upward_bullet_jumps_and_steps_clear() {
        // Tile f0866f6527ca regression:
        // - Walkable floor at y = 0.0 across x in [-8, 8], z in [-8, 8]
        // - Solid front wall at z = +0.95 blocking +Z progress
        // - Solid low overhang slab at y = 1.80 m above player (x in [-4, 4], z in [-1.5, 4.0])
        // - Open corridor behind (-Z) and sideways (±X)
        let mut tris = Vec::new();
        tris.extend_from_slice(&quad_xz(-8.0, 8.0, 0.0, -8.0, 8.0));
        tris.extend_from_slice(&quad_xz(-4.0, 4.0, 1.80, -1.5, 4.0));
        tris.extend_from_slice(&wall_xy(-4.0, 4.0, 0.0, 4.0, 0.95));
        let geom = Geometry::from_tris(tris);
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };

        let mut solver = EscapeSolver::new();
        let state = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let phys = TasPhysics::default();

        let sol = solver
            .solve(
                &state,
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 20.0],
                MovementProfile::UniversalParkour,
                &phys,
                &world,
            )
            .expect("must find a valid crouched/lateral escape under 1.8 m overhang");

        // Evaluated full 16 azimuths x 4 maneuvers = 64 candidates.
        assert_eq!(sol.evaluated_count, 64);
        assert_eq!(sol.candidates.len(), 64);

        // Hard guarantee: NEVER emits BulletJump or VoidSling under the 1.8 m overhang!
        assert!(
            !matches!(
                sol.action,
                TasAction::BulletJump { .. } | TasAction::VoidSling { .. }
            ),
            "must NEVER emit upward BulletJump/VoidSling into 1.8 m overhang, got {:?}",
            sol.action
        );
        // Every single LowBulletJump and HighBulletJump candidate under the 1.8 m slab must be rejected!
        for c in &sol.candidates {
            if c.name.contains("BulletJump") || c.name.contains("VoidSling") {
                assert!(
                    !c.feasible,
                    "upward jump candidate {} must be rejected under 1.8 m slab, got {:?}",
                    c.name,
                    c
                );
            }
        }

        // Selected escape clears >= 0.35 m capsule margin and steps out from the wall.
        assert!(
            sol.min_clearance >= MIN_ESCAPE_CAPSULE_RADIUS_M,
            "selected escape must have >= 0.35 m clearance, got {}",
            sol.min_clearance
        );
        assert!(
            sol.landing_pos[2] < -0.5 || sol.landing_pos[0].abs() > 1.0,
            "selected escape must step back or sideways into open corridor, got {:?}",
            sol.landing_pos
        );
        assert!(!sol.arc_probes.is_empty(), "escape probes must be exported");
    }

    #[test]
    fn doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour() {
        // Player pinned at [0.0, 0.0, 0.0] against left doorway jamb (wall x in [-5.0, 0.6], z = 0.32),
        // open doorway to the right (x > 0.6), AND a RespawnPit directly behind (z in [-4.0, -0.8]).
        let mut tris = Vec::new();
        tris.extend_from_slice(&quad_xz(-6.0, 6.0, 0.0, -6.0, 6.0));
        tris.extend_from_slice(&wall_xy(-5.0, 0.6, 0.0, 4.0, 0.32));
        let geom = Geometry::from_tris(tris);
        let pits = [RespawnPit {
            lo: [-4.0, -2.0, -4.0],
            hi: [4.0, 2.0, -0.8],
        }];
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &pits,
        };

        let mut solver = EscapeSolver::new();
        let state = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let phys = TasPhysics::default();

        let sol = solver
            .solve(
                &state,
                [0.0, 0.0, 1.0],
                [2.5, 0.0, 10.0],
                MovementProfile::UniversalParkour,
                &phys,
                &world,
            )
            .expect("must sidestep right around jamb while avoiding rear RespawnPit");

        assert!(
            !pits[0].contains(sol.landing_pos),
            "escape must never land in RespawnPit: {:?}",
            sol.landing_pos
        );
        assert!(
            sol.landing_pos[0] > 0.8,
            "escape must detour right (+X) toward open doorway, got {:?}",
            sol.landing_pos
        );
        assert!(sol.min_clearance >= MIN_ESCAPE_CAPSULE_RADIUS_M);
    }

    #[test]
    fn operator_profile_evaluates_void_sling_42_and_rejects_it_under_overhang() {
        let mut tris = Vec::new();
        tris.extend_from_slice(&quad_xz(-8.0, 8.0, 0.0, -8.0, 8.0));
        tris.extend_from_slice(&quad_xz(-4.0, 4.0, 1.80, -2.0, 4.0));
        tris.extend_from_slice(&wall_xy(-4.0, 4.0, 0.0, 4.0, 1.0));
        let geom = Geometry::from_tris(tris);
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let mut solver = EscapeSolver::new();
        assert!(!solver.allow_operator, "EscapeSolver must disable Operator by default");
        solver.allow_operator = true;
        let mut state = AgentState::new_grounded([0.0, 0.0, 0.0]);
        state.sling_energy = 100.0;
        let sol = solver
            .solve(
                &state,
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 20.0],
                MovementProfile::OperatorParkour,
                &TasPhysics::default(),
                &world,
            )
            .expect("operator escape under overhang");
        assert!(
            sol.candidates.iter().any(|c| c.name.starts_with("VoidSling42")),
            "OperatorParkour must evaluate 42 deg VoidSling candidates"
        );
        assert!(
            !matches!(sol.action, TasAction::VoidSling { .. } | TasAction::BulletJump { .. }),
            "VoidSling42 must be rejected under 1.80 m overhang"
        );
    }

    #[test]
    fn narrow_open_top_pit_escapes_via_steep_bullet_jump() {
        // 1.1 m x 1.1 m recessed pit (walls at ±0.55 m, height 2.2 m, open top) with goal +2.0 m up.
        let mut tris = Vec::new();
        // Floor
        tris.push([[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0]]);
        tris.push([[-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]]);
        // 4 enclosing pit walls (height 2.2 m, open top)
        for &(a, b) in &[
            ([-0.55, -0.55], [0.55, -0.55]),
            ([0.55, -0.55], [0.55, 0.55]),
            ([0.55, 0.55], [-0.55, 0.55]),
            ([-0.55, 0.55], [-0.55, -0.55]),
        ] {
            tris.push([[a[0], 0.0, a[1]], [b[0], 0.0, b[1]], [b[0], 2.2, b[1]]]);
            tris.push([[a[0], 0.0, a[1]], [b[0], 2.2, b[1]], [a[0], 2.2, a[1]]]);
        }
        let geom = Geometry::from_tris(tris);
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let mut solver = EscapeSolver::new();
        let state = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let sol = solver
            .solve(
                &state,
                [0.0, 0.0, 1.0],
                [0.0, 2.0, 10.0],
                MovementProfile::OperatorParkour,
                &TasPhysics::default(),
                &world,
            )
            .expect("narrow open-top pit must emit steep vertical BulletJump");
        assert!(
            matches!(sol.action, TasAction::BulletJump { pitch, .. } if pitch > 0.9),
            "expected steep vertical BulletJump out of narrow pit, got {:?}",
            sol.action
        );
    }

    #[test]
    fn landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions() {
        let geom = Geometry::from_tris(quad_xz(-5.0, 5.0, 0.0, -5.0, 5.0).to_vec());
        let pits = [RespawnPit {
            lo: [1.0, -2.0, 1.0],
            hi: [4.0, 2.0, 4.0],
        }];

        // Solid floor within max_drop_m succeeds.
        let ok = validate_landing_zone(
            &[[0.0, 1.0, 0.0], [0.0, 1.0, -2.0]],
            [0.0, 1.0, -2.0],
            Some(&geom),
            &pits,
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        assert!(ok.is_ok_and(|y| y.abs() < 0.05));

        // Landing inside an in-session RespawnPit rejects even over solid geometry.
        let hit_pit = validate_landing_zone(
            &[[0.0, 0.5, 0.0], [2.5, 0.5, 2.5]],
            [2.5, 0.5, 2.5],
            Some(&geom),
            &pits,
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        assert_eq!(hit_pit, Err(LandingReject::RespawnPit));

        // Arc passing through a RespawnPit rejects even if endpoint is outside.
        let arc_pit = validate_landing_zone(
            &[[0.0, 0.5, 0.0], [4.5, 0.5, 4.5]],
            [4.5, 0.5, 4.5],
            Some(&geom),
            &pits,
            DEFAULT_MAX_DROP_M,
            LandingTargetKind::Standard,
        );
        assert_eq!(arc_pit, Err(LandingReject::RespawnPit));

        // Floorless void rejects for Standard, and too-high drop (> 6 m) rejects too.
        assert_eq!(
            validate_landing_zone(
                &[[0.0, 1.0, 0.0], [-20.0, 1.0, -20.0]],
                [-20.0, 1.0, -20.0],
                Some(&geom),
                &pits,
                DEFAULT_MAX_DROP_M,
                LandingTargetKind::Standard,
            ),
            Err(LandingReject::Floorless)
        );
        assert_eq!(
            validate_landing_zone(
                &[[0.0, 8.0, 0.0]],
                [0.0, 8.0, 0.0],
                Some(&geom),
                &pits,
                DEFAULT_MAX_DROP_M,
                LandingTargetKind::Standard,
            ),
            Err(LandingReject::Floorless)
        );

        // ElevatorShaft and ExtractionPad are exempt from floorless check, but STILL reject RespawnPit.
        assert_eq!(
            validate_landing_zone(
                &[[20.0, 1.0, 20.0]],
                [20.0, 1.0, 20.0],
                Some(&geom),
                &pits,
                DEFAULT_MAX_DROP_M,
                LandingTargetKind::ElevatorShaft,
            ),
            Ok(1.0)
        );
        assert_eq!(
            validate_landing_zone(
                &[[20.0, 1.0, 20.0]],
                [20.0, 1.0, 20.0],
                Some(&geom),
                &pits,
                DEFAULT_MAX_DROP_M,
                LandingTargetKind::ExtractionPad,
            ),
            Ok(1.0)
        );
        assert_eq!(
            validate_landing_zone(
                &[[2.5, 0.5, 2.5]],
                [2.5, 0.5, 2.5],
                Some(&geom),
                &pits,
                DEFAULT_MAX_DROP_M,
                LandingTargetKind::ElevatorShaft,
            ),
            Err(LandingReject::RespawnPit)
        );
    }

    #[test]
    fn solve_with_field_escapes_dead_end_alcove_along_corridor_not_through_wall() {
        // U-shaped dead-end locker alcove: open floor x in [-16, 2], z in [-14, 4]; solid EAST wall
        // at x = 2 and solid SOUTH wall at z = -2 separating player at (0, 0, 0) from Euclidean
        // goal at (12, 0, -10). Only WEST (-X) exits the alcove along AirField.
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-16.0, -0.5, -14.0], [16.0, 0.0, 4.0]);
        b.add_static_box([1.8, 0.0, -4.0], [2.4, 4.0, 4.0]);
        b.add_static_box([-8.0, 0.0, -2.4], [2.4, 4.0, -1.8]);
        let geom = b.build();
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let goal = [12.0, 0.0, -10.0];
        let af = crate::air_field::AirField::from_pts(
            vec![[0.0, 0.0, 0.0], [-10.0, 0.0, 0.0], [-10.0, 0.0, -10.0], goal],
            goal,
            MovementProfile::UniversalParkour,
            0,
        );
        let mut solver = EscapeSolver::new();
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let sol = solver
            .solve_with_field(
                &st,
                [-1.0, 0.0, 0.0],
                goal,
                Some(&af),
                MovementProfile::UniversalParkour,
                &TasPhysics::default(),
                &world,
            )
            .expect("must find corridor escape out of alcove");
        assert!(
            sol.landing_pos[0] < -0.5,
            "must escape WEST along AirField corridor, not EAST into wall; landed at {:?}",
            sol.landing_pos
        );
    }

    #[test]
    fn escape_solver_rotates_away_from_repeated_failed_maneuver() {
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-16.0, -0.5, -16.0], [16.0, 0.0, 16.0]);
        let geom = b.build();
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let goal = [12.0, 0.0, 0.0];
        let mut solver = EscapeSolver::new();
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let first = solver
            .solve(&st, [1.0, 0.0, 0.0], goal, MovementProfile::UniversalParkour, &TasPhysics::default(), &world)
            .expect("first escape");
        solver.record_failed_escape(first.azimuth_idx, first.maneuver);
        let second = solver
            .solve(&st, [1.0, 0.0, 0.0], goal, MovementProfile::UniversalParkour, &TasPhysics::default(), &world)
            .expect("second escape");
        assert!(
            (second.azimuth_idx, second.maneuver) != (first.azimuth_idx, first.maneuver),
            "retry must rotate away from failed ({}, {:?}), got same",
            first.azimuth_idx,
            first.maneuver
        );
    }

    #[test]
    fn airborne_escape_uses_double_jump_or_air_roll_instead_of_sprint() {
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-16.0, -0.5, -16.0], [16.0, 0.0, 16.0]);
        let geom = b.build();
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let mut st = AgentState::new_grounded([0.0, 1.5, 0.0]);
        st.grounded = false;
        st.air_jumps = 1;
        st.air_roll_ok = true;
        let mut solver = EscapeSolver::new();
        let sol = solver
            .solve(
                &st,
                [1.0, 0.0, 0.0],
                [12.0, 3.0, 0.0],
                MovementProfile::UniversalParkour,
                &TasPhysics::default(),
                &world,
            )
            .expect("airborne escape solution");
        assert!(
            matches!(sol.action, TasAction::AirRoll { .. } | TasAction::DoubleJump { .. }),
            "airborne escape must pick AirRoll or DoubleJump instead of airborne Sprint, got {:?}",
            sol.action
        );
    }

    #[test]
    fn tight_wall_contact_avoids_air_roll() {
        // Player airborne (air_jumps spent) 0.50 m from a vertical wall at x = +0.50 (< 0.65 m).
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 14.0]);
        b.add_static_box([0.50, 0.0, -10.0], [1.2, 5.0, 14.0]);
        let geom = b.build();
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let mut st = AgentState::new_grounded([0.0, 0.8, 0.0]);
        st.grounded = false;
        st.air_jumps = 0;
        st.air_roll_ok = true;
        let mut solver = EscapeSolver::new();
        let sol = solver
            .solve(
                &st,
                [0.0, 0.0, 1.0],
                [0.0, 0.8, 12.0],
                MovementProfile::UniversalParkour,
                &TasPhysics::default(),
                &world,
            )
            .expect("must find non-AirRoll escape in tight wall contact");
        assert!(
            !matches!(sol.action, TasAction::AirRoll { .. }),
            "must NOT emit AirRoll when wall clearance < 0.65 m, got {:?}",
            sol.action
        );
    }

    #[test]
    fn tight_wall_contact_biases_escape_away_from_wall_toward_higher_clearance() {
        // Grounded player pressed 0.48 m from a vertical wall at x = +0.48, goal angled behind
        // the wall at (2.0, 0, 10). Escape must step away (-X) to achieve >= 0.60 m wall clearance
        // instead of hugging the wall at ~0.48 m and triggering consecutive wall_hits.
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 14.0]);
        b.add_static_box([0.48, 0.0, -10.0], [1.2, 4.0, 14.0]);
        let geom = b.build();
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut solver = EscapeSolver::new();
        let sol = solver
            .solve(
                &st,
                [0.0, 0.0, 1.0],
                [2.0, 0.0, 10.0],
                MovementProfile::UniversalParkour,
                &TasPhysics::default(),
                &world,
            )
            .expect("must find wall-away escape");
        let wall_dist = 0.48 - sol.landing_pos[0];
        assert!(
            wall_dist >= 0.60,
            "escape from 0.48 m wall contact must move away to >= 0.60 m clearance, landed at {:?} (wall_dist={wall_dist:.2}m)",
            sol.landing_pos
        );
    }

    #[test]
    fn malformed_dynamic_obstacle_bounds_do_not_panic_escape_solver() {
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-10.0, -0.5, -10.0], [10.0, 0.0, 10.0]);
        let geom = b.build();
        let bad_dyn = [
            wf_spatial::physx::DynamicObstacle {
                lo: [2.0, 0.0, 0.0],
                hi: [1.0, 3.0, 1.0],
                kind: DynamicObstacleKind::TallPillar,
                pose: None,
                shape: None,
            },
            wf_spatial::physx::DynamicObstacle {
                lo: [0.0, 0.0, f32::NAN],
                hi: [1.0, 3.0, 1.0],
                kind: DynamicObstacleKind::DoorLeaf,
                pose: None,
                shape: None,
            },
        ];
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &bad_dyn,
            pits: &[],
        };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut solver = EscapeSolver::new();
        let _ = solver.solve(
            &st,
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 8.0],
            MovementProfile::UniversalParkour,
            &TasPhysics::default(),
            &world,
        );
    }

    #[test]
    fn suppress_bullet_jump_near_interact_also_suppresses_roll_dodge() {
        let mut b = wf_spatial::landscape::LandscapeGeometryBuilder::new();
        b.add_static_box([-12.0, -0.5, -12.0], [12.0, 0.0, 16.0]);
        let geom = b.build();
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let st = AgentState::new_grounded([0.0, 0.0, 0.0]);
        let mut solver = EscapeSolver::new();
        solver.suppress_bullet_jump = true;
        let sol = solver
            .solve(
                &st,
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 9.0],
                MovementProfile::UniversalParkour,
                &TasPhysics::default(),
                &world,
            )
            .expect("controlled BackstepSlide escape must still exist");
        assert!(
            !matches!(
                sol.action,
                TasAction::GroundRoll { .. }
                    | TasAction::BulletJump { .. }
                    | TasAction::VoidSling { .. }
            ),
            "near_interact escape must suppress RollDodge and jumps to avoid overshooting downed [X] target, got {:?}",
            sol.action
        );
        assert!(
            sol.candidates
                .iter()
                .filter(|c| c.name.starts_with("RollDodge@"))
                .all(|c| !c.feasible && c.reject_reason == "near_interact"),
            "all RollDodge candidates must be rejected with near_interact"
        );
    }
}

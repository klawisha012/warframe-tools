//! Zephyr TailWind `[1]` ballistic dash parkour modifier worker (`ZephyrWorker`).

use wf_proto::FrameKind;

use crate::physics::{norm3, TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, TasAction};

use super::{LocomotionCtx, ParkourModifierWorker, WorkerAction, WorkerId};

/// Nominal TailWind launch speed (m/s) along wish direction.
const TAILWIND_LAUNCH_SPEED: f32 = 32.0;
/// Zephyr passive reduced airborne gravity (m/s^2) — still ballistic, never permanent `Flight3D`.
const ZEPHYR_GRAVITY: f32 = 12.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct ZephyrWorker;

impl ParkourModifierWorker for ZephyrWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Zephyr
    }

    fn augment_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        if !ctx.frame_ability_ok(FrameKind::Zephyr) {
            return;
        }
        if ctx.snapshot.frame_energy >= ctx.params.zephyr_tailwind_energy_cost
            && ctx.nav.ceiling_clearance_m() >= ctx.params.zephyr_min_ceiling_m
            && ctx.los_clear_m >= 12.0
        {
            let mut dash = WorkerAction::new(WorkerId::Zephyr, TasAction::AbilityCast(1), 62);
            dash.tailwind_dash = true;
            out.push(dash);
        }
    }

    fn hold_key(&self, _state: &AgentState, _active: &WorkerAction) -> Option<u16> {
        None
    }
}

/// Ballistic TailWind dash kinematics: launches into `MoveMode::ParkourAir` (never `Flight3D`)
/// and integrates forward motion under Zephyr's reduced gravity with 3D collision sweep.
pub fn step_tailwind_dash(
    state: &AgentState,
    wish_dir: [f32; 3],
    dt_s: f32,
    world: &TasWorldRef<'_>,
) -> AgentState {
    let dt = dt_s.max(0.0);
    let mut next = *state;
    let d = norm3(wish_dir);

    let mut vel = if state.grounded || state.speed_3d() < 20.0 {
        [
            d[0] * TAILWIND_LAUNCH_SPEED,
            d[1].max(0.12) * TAILWIND_LAUNCH_SPEED,
            d[2] * TAILWIND_LAUNCH_SPEED,
        ]
    } else {
        state.vel
    };

    let raw_next = [
        state.pos[0] + vel[0] * dt,
        state.pos[1] + vel[1] * dt - 0.5 * ZEPHYR_GRAVITY * dt * dt,
        state.pos[2] + vel[2] * dt,
    ];
    vel[1] -= ZEPHYR_GRAVITY * dt;

    if let Some(t) = TasPhysics::sweep_segment(state.pos, raw_next, 0.35, 1.15, false, world) {
        let safe = (t - 0.05).max(0.0);
        next.pos = [
            state.pos[0] + (raw_next[0] - state.pos[0]) * safe,
            state.pos[1] + (raw_next[1] - state.pos[1]) * safe,
            state.pos[2] + (raw_next[2] - state.pos[2]) * safe,
        ];
        next.vel = [vel[0] * 0.25, vel[1].min(0.0), vel[2] * 0.25];
    } else {
        next.pos = raw_next;
        next.vel = vel;
    }
    next.mode = MoveMode::ParkourAir;
    next.grounded = false;
    next
}

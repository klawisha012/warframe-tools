//! Universal Warframe parkour form worker (`ParkourWorker`).

use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MovementProfile, TasAction};

use super::{AbilityHotkey, LocomotionCtx, LocomotionWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct ParkourWorker;

impl LocomotionWorker for ParkourWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Parkour
    }

    fn can_enter(&self, ctx: &LocomotionCtx) -> bool {
        !ctx.state.in_water
    }

    fn should_exit(&self, ctx: &LocomotionCtx) -> bool {
        ctx.state.in_water
    }

    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        let dir_xz = ctx.nav.wish_dir_xz();
        let yaw = ctx.yaw();
        let pitch = ctx.pitch().clamp(-0.6, 0.75);

        if ctx.state.grounded {
            if ctx.nav.straight_clearance_m() >= 6.0 && ctx.nav.ceiling_clearance_m() >= 2.2 {
                out.push(WorkerAction::new(
                    WorkerId::Parkour,
                    TasAction::BulletJump { yaw, pitch: pitch.max(0.18) },
                    30,
                ));
            }
            out.push(WorkerAction::new(
                WorkerId::Parkour,
                TasAction::GroundRoll { dir: dir_xz },
                20,
            ));
            out.push(WorkerAction::new(
                WorkerId::Parkour,
                TasAction::Slide { dir: dir_xz },
                15,
            ));
            out.push(WorkerAction::new(
                WorkerId::Parkour,
                TasAction::Sprint { dir: dir_xz },
                10,
            ));
        } else {
            if ctx.state.air_roll_ok {
                out.push(WorkerAction::new(
                    WorkerId::Parkour,
                    TasAction::GlideRoll { yaw },
                    25,
                ));
            }
            if ctx.state.air_jumps > 0 {
                out.push(WorkerAction::new(
                    WorkerId::Parkour,
                    TasAction::DoubleJump { dir: dir_xz },
                    20,
                ));
            }
            out.push(WorkerAction::new(
                WorkerId::Parkour,
                TasAction::AimGlide { dir: dir_xz },
                10,
            ));
        }
    }

    fn step_physics(
        &self,
        state: &AgentState,
        action: &WorkerAction,
        dt: f32,
        world: &TasWorldRef,
    ) -> AgentState {
        TasPhysics::default()
            .step_action(
                state,
                action.tas_action,
                dt,
                0.35,
                MovementProfile::UniversalParkour,
                world,
                false,
            )
            .state
    }

    fn transition_hotkey(&self) -> Option<AbilityHotkey> {
        None
    }
}

//! Wukong Cloud Walker `[2]` ghost-flight locomotion form worker (`WukongWorker`).

use wf_proto::FrameKind;

use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MovementProfile, TasAction};

use super::{AbilityHotkey, LocomotionCtx, LocomotionWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct WukongWorker;

impl LocomotionWorker for WukongWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Wukong
    }

    fn can_enter(&self, ctx: &LocomotionCtx) -> bool {
        !ctx.state.in_water
            && ctx.frame_ability_ok(FrameKind::Wukong)
            && ctx.snapshot.frame_energy >= ctx.params.cloud_energy_cost
            && ctx.dist_to_goal_m >= 10.0
    }

    fn should_exit(&self, ctx: &LocomotionCtx) -> bool {
        ctx.state.in_water
            || !ctx.frame_ability_ok(FrameKind::Wukong)
            || (ctx.state.buff_remaining_s <= 0.0
                && ctx.snapshot.frame_energy < ctx.params.cloud_energy_cost)
            || ctx.dist_to_goal_m < 4.0
    }

    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        let dir = ctx.nav.wish_dir();
        let mut act = WorkerAction::new(
            WorkerId::Wukong,
            TasAction::FlightThrust3D { dir, boost: true },
            50,
        );
        act.bypass_laser_barriers = true;
        out.push(act);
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
                MovementProfile::WukongCloud,
                world,
                false,
            )
            .state
    }

    fn transition_hotkey(&self) -> Option<AbilityHotkey> {
        Some(AbilityHotkey::AbilitySlot(2))
    }
}

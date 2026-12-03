//! Titania Razorwing `[4]` flight locomotion form worker (`TitaniaWorker`).

use wf_proto::FrameKind;

use crate::abilities::AbilityBuildParams;
use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MovementProfile, TasAction};

use super::{AbilityHotkey, LocomotionCtx, LocomotionWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct TitaniaWorker;

impl LocomotionWorker for TitaniaWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Titania
    }

    fn can_enter(&self, ctx: &LocomotionCtx) -> bool {
        !ctx.state.in_water
            && ctx.frame_ability_ok(FrameKind::Titania)
            && !ctx.snapshot.carrying_item
            && !ctx.approaching_cave_or_interact
            && ctx.cave_or_interact_dist_m.is_none_or(|d| d > 8.0)
            && ctx.snapshot.frame_energy >= ctx.params.titania_energy_min
    }

    fn should_exit(&self, ctx: &LocomotionCtx) -> bool {
        let exit_energy = (ctx.params.titania_energy_min * 0.35).max(8.0);
        ctx.state.in_water
            || !ctx.frame_ability_ok(FrameKind::Titania)
            || ctx.snapshot.carrying_item
            || ctx.approaching_cave_or_interact
            || ctx.cave_or_interact_dist_m.is_some_and(|d| d <= 8.0)
            || ctx.snapshot.frame_energy < exit_energy
    }

    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        let dir = ctx.nav.wish_dir();
        let boost = ctx.los_clear_m >= 10.0 && ctx.upcoming_turn_deg < 45.0;
        let mut act = WorkerAction::new(
            WorkerId::Titania,
            TasAction::FlightThrust3D { dir, boost },
            50,
        );
        act.block_interact_until_grounded = true;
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
                AbilityBuildParams::default().titania_capsule_radius,
                MovementProfile::TitaniaFlight,
                world,
                false,
            )
            .state
    }

    fn transition_hotkey(&self) -> Option<AbilityHotkey> {
        Some(AbilityHotkey::AbilitySlot(4))
    }
}

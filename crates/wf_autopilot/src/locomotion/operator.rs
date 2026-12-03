//! Operator Transference / Void Sling locomotion form worker (`OperatorWorker`).

use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MovementProfile, TasAction};

use super::{AbilityHotkey, LocomotionCtx, LocomotionWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct OperatorWorker;

impl LocomotionWorker for OperatorWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Operator
    }

    fn can_enter(&self, ctx: &LocomotionCtx) -> bool {
        !ctx.state.in_water
            && ctx.policy.allow_operator
            && ctx.snapshot.operator_available
            && !ctx.snapshot.carrying_item
            && ctx.snapshot.operator_energy >= 35.0
            && ctx.dist_to_goal_m >= 20.0
            && ctx.los_clear_m >= 12.0
    }

    fn should_exit(&self, ctx: &LocomotionCtx) -> bool {
        ctx.state.in_water
            || !ctx.policy.allow_operator
            || !ctx.snapshot.operator_available
            || ctx.snapshot.carrying_item
            || ctx.snapshot.operator_energy < 20.0
            || ctx.dist_to_goal_m < 8.0
    }

    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        let yaw = ctx.yaw();
        let pitch = ctx.pitch().clamp(-0.9, 1.05);
        let charge_s = (ctx.dist_to_goal_m.min(ctx.los_clear_m) / 35.0).clamp(0.12, 0.45);

        if ctx.snapshot.operator_energy >= 20.0 {
            out.push(WorkerAction::new(
                WorkerId::Operator,
                TasAction::VoidSling { yaw, pitch, charge_s },
                40,
            ));
        }
        out.push(WorkerAction::new(
            WorkerId::Operator,
            TasAction::Sprint { dir: ctx.nav.wish_dir_xz() },
            10,
        ));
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
                0.32,
                MovementProfile::OperatorParkour,
                world,
                false,
            )
            .state
    }

    fn transition_hotkey(&self) -> Option<AbilityHotkey> {
        Some(AbilityHotkey::Transference)
    }
}

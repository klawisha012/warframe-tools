//! 6-DoF flight locomotion form workers: Open-World `ArchwingWorker` and underwater `SharkwingWorker`.

use wf_proto::WorldTopology;

use crate::abilities::{step_archwing_6dof, AbilityBuildParams};
use crate::physics::{TasPhysics, TasWorldRef};
use crate::state::{AgentState, MoveMode, MovementProfile, TasAction};

use super::{AbilityHotkey, LocomotionCtx, LocomotionWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct ArchwingWorker;

impl LocomotionWorker for ArchwingWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Archwing
    }

    fn can_enter(&self, ctx: &LocomotionCtx) -> bool {
        ctx.nav.topology() == WorldTopology::Landscape
            && ctx.policy.allow_archwing
            && ctx.snapshot.archwing_gear_ready
            && !ctx.state.in_water
            && !ctx.in_vehicle_dismount_zone()
            && ctx.dist_to_goal_m >= ctx.params.vehicle_dismount_dist_m
    }

    fn should_exit(&self, ctx: &LocomotionCtx) -> bool {
        ctx.nav.topology() != WorldTopology::Landscape
            || !ctx.policy.allow_archwing
            || ctx.state.in_water
            || ctx.in_vehicle_dismount_zone()
    }

    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        let dir = ctx.nav.wish_dir();
        let can_blink = ctx.los_clear_m >= ctx.params.archwing_blink_min_los_m
            && ctx.dist_to_goal_m >= ctx.params.archwing_blink_min_los_m;

        let mut boost_act = WorkerAction::new(
            WorkerId::Archwing,
            TasAction::FlightThrust3D { dir, boost: true },
            50,
        );
        boost_act.archwing_blink = can_blink;
        out.push(boost_act);

        out.push(WorkerAction::new(
            WorkerId::Archwing,
            TasAction::FlightThrust3D { dir, boost: false },
            20,
        ));
    }

    fn step_physics(
        &self,
        state: &AgentState,
        action: &WorkerAction,
        dt: f32,
        world: &TasWorldRef,
    ) -> AgentState {
        let (dir, boost) = match action.tas_action {
            TasAction::FlightThrust3D { dir, boost } => (dir, boost),
            _ => ([0.0, 0.0, 1.0], false),
        };
        let (pos, vel, _blinked) = step_archwing_6dof(
            state.pos,
            state.vel,
            dir,
            boost,
            action.archwing_blink,
            dt,
            world,
            &AbilityBuildParams::default(),
        );
        AgentState {
            pos,
            vel,
            mode: MoveMode::Flight3D,
            grounded: false,
            ..*state
        }
    }

    fn transition_hotkey(&self) -> Option<AbilityHotkey> {
        Some(AbilityHotkey::ArchwingLauncher)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SharkwingWorker;

impl LocomotionWorker for SharkwingWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Sharkwing
    }

    fn can_enter(&self, ctx: &LocomotionCtx) -> bool {
        ctx.state.in_water
    }

    fn should_exit(&self, ctx: &LocomotionCtx) -> bool {
        !ctx.state.in_water
    }

    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        let dir = ctx.nav.wish_dir();
        let boost = ctx.los_clear_m >= 12.0;
        out.push(WorkerAction::new(
            WorkerId::Sharkwing,
            TasAction::FlightThrust3D { dir, boost },
            50,
        ));
    }

    fn step_physics(
        &self,
        state: &AgentState,
        action: &WorkerAction,
        dt: f32,
        world: &TasWorldRef,
    ) -> AgentState {
        let mut next = TasPhysics::default()
            .step_action(
                state,
                action.tas_action,
                dt,
                0.45,
                MovementProfile::Flight3D,
                world,
                false,
            )
            .state;
        next.in_water = state.in_water;
        next
    }

    fn transition_hotkey(&self) -> Option<AbilityHotkey> {
        None
    }
}

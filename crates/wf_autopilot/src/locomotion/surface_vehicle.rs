//! Open-World surface vehicle locomotion worker (`KDriveWorker`).

use wf_proto::WorldTopology;

use crate::abilities::{step_kdrive_turn, AbilityBuildParams};
use crate::physics::TasWorldRef;
use crate::state::{AgentState, MoveMode, TasAction};

use super::{AbilityHotkey, LocomotionCtx, LocomotionWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct KDriveWorker;

impl LocomotionWorker for KDriveWorker {
    fn id(&self) -> WorkerId {
        WorkerId::KDrive
    }

    fn can_enter(&self, ctx: &LocomotionCtx) -> bool {
        ctx.nav.topology() == WorldTopology::Landscape
            && ctx.policy.allow_kdrive
            && ctx.snapshot.kdrive_gear_ready
            && !ctx.state.in_water
            && !ctx.in_vehicle_dismount_zone()
            && ctx.dist_to_goal_m >= ctx.params.vehicle_dismount_dist_m
    }

    fn should_exit(&self, ctx: &LocomotionCtx) -> bool {
        ctx.nav.topology() != WorldTopology::Landscape
            || !ctx.policy.allow_kdrive
            || ctx.state.in_water
            || ctx.in_vehicle_dismount_zone()
    }

    fn generate_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        let dir_xz = ctx.nav.wish_dir_xz();
        if ctx.small_obstacle_ahead {
            let mut jump = WorkerAction::new(
                WorkerId::KDrive,
                TasAction::DoubleJump { dir: dir_xz },
                45,
            );
            jump.kdrive_jump = true;
            out.push(jump);
        }
        out.push(WorkerAction::new(
            WorkerId::KDrive,
            TasAction::Sprint { dir: dir_xz },
            30,
        ));
    }

    fn step_physics(
        &self,
        state: &AgentState,
        action: &WorkerAction,
        dt: f32,
        _world: &TasWorldRef,
    ) -> AgentState {
        let dir_xz = match action.tas_action {
            TasAction::DoubleJump { dir }
            | TasAction::Sprint { dir }
            | TasAction::Slide { dir } => dir,
            _ => [0.0, 1.0],
        };
        let (pos, vel, _delta) = step_kdrive_turn(
            state.pos,
            [state.vel[0], state.vel[2]],
            dir_xz,
            action.kdrive_jump,
            dt,
            &AbilityBuildParams::default(),
        );
        AgentState {
            pos,
            vel,
            grounded: !action.kdrive_jump,
            mode: if action.kdrive_jump {
                MoveMode::ParkourAir
            } else {
                MoveMode::SpeedSprint
            },
            ..*state
        }
    }

    fn transition_hotkey(&self) -> Option<AbilityHotkey> {
        Some(AbilityHotkey::KDriveLauncher)
    }
}

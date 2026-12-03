//! Gauss Mach Rush `[1]` (held) parkour modifier worker (`GaussWorker`).

use wf_proto::FrameKind;

use crate::abilities::should_cancel_gauss_rush;
use crate::state::{AgentState, MoveMode, TasAction};
use crate::tas_arbiter::SCAN_1;

use super::{LocomotionCtx, ParkourModifierWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct GaussWorker;

impl ParkourModifierWorker for GaussWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Gauss
    }

    fn augment_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        if !ctx.frame_ability_ok(FrameKind::Gauss) {
            return;
        }
        let dir_xz = ctx.nav.wish_dir_xz();
        let must_cancel = should_cancel_gauss_rush(
            ctx.nav.straight_clearance_m(),
            ctx.upcoming_turn_deg,
            ctx.state.speed_xz(),
            &ctx.params,
        );

        if must_cancel {
            if ctx.state.mode == MoveMode::SpeedSprint {
                let mut cancel =
                    WorkerAction::new(WorkerId::Gauss, TasAction::Slide { dir: dir_xz }, 70);
                cancel.pre_turn_cancelled = true;
                cancel.hold_scan_code = None;
                out.push(cancel);
            }
            return;
        }

        if ctx.state.grounded
            && ctx.snapshot.frame_energy >= ctx.params.gauss_energy_cost
            && ctx.dist_to_goal_m >= 8.0
        {
            let mut rush =
                WorkerAction::new(WorkerId::Gauss, TasAction::Sprint { dir: dir_xz }, 65);
            if ctx.params.gauss_hold_rush {
                rush.hold_scan_code = Some(SCAN_1);
            }
            rush.speed_multiplier = (ctx.params.gauss_rush_speed / 7.6).max(1.0);
            out.push(rush);
        }
    }

    fn hold_key(&self, state: &AgentState, active: &WorkerAction) -> Option<u16> {
        if active.worker == WorkerId::Gauss
            && !active.pre_turn_cancelled
            && active.hold_scan_code == Some(SCAN_1)
            && state.frame_energy > 1.0
        {
            Some(SCAN_1)
        } else {
            None
        }
    }
}

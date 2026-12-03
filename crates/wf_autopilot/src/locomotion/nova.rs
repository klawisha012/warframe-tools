//! Nova Wormhole `[3]` parkour modifier worker (`NovaWorker`).

use wf_proto::FrameKind;

use crate::state::{AgentState, TasAction};

use super::{LocomotionCtx, ParkourModifierWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct NovaWorker;

impl ParkourModifierWorker for NovaWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Nova
    }

    fn augment_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        if !ctx.frame_ability_ok(FrameKind::Nova)
            || ctx.snapshot.frame_energy < ctx.params.wormhole_energy_cost
            || !ctx.valid_landing_floor
        {
            return;
        }
        let reach = ctx
            .dist_to_goal_m
            .min(ctx.los_clear_m)
            .min(ctx.params.wormhole_range_m);
        if reach >= 14.0 {
            let d = ctx.nav.wish_dir();
            let target = [
                ctx.state.pos[0] + d[0] * reach,
                ctx.state.pos[1] + d[1] * reach,
                ctx.state.pos[2] + d[2] * reach,
            ];
            out.push(WorkerAction::new(
                WorkerId::Nova,
                TasAction::WormholeCast { target },
                65,
            ));
        }
    }

    fn hold_key(&self, _state: &AgentState, _active: &WorkerAction) -> Option<u16> {
        None
    }
}

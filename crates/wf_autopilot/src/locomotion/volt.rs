//! Volt Speed `[2]` parkour modifier worker (`VoltWorker`).

use wf_proto::FrameKind;

use crate::state::{AgentState, TasAction};

use super::{LocomotionCtx, ParkourModifierWorker, WorkerAction, WorkerId};

#[derive(Clone, Copy, Debug, Default)]
pub struct VoltWorker;

impl ParkourModifierWorker for VoltWorker {
    fn id(&self) -> WorkerId {
        WorkerId::Volt
    }

    fn augment_candidates(&self, ctx: &LocomotionCtx, out: &mut Vec<WorkerAction>) {
        if !ctx.frame_ability_ok(FrameKind::Volt) {
            return;
        }
        if ctx.snapshot.speed_buff_remaining_s <= 1.0
            && ctx.snapshot.frame_energy >= ctx.params.speed_energy_cost
        {
            let mut cast = WorkerAction::new(WorkerId::Volt, TasAction::AbilityCast(2), 60);
            cast.speed_multiplier = ctx.params.speed_multiplier;
            out.push(cast);
        } else if ctx.snapshot.speed_buff_remaining_s > 0.0 {
            for act in out.iter_mut() {
                act.speed_multiplier = act.speed_multiplier.max(ctx.params.speed_multiplier);
            }
        }
    }

    fn hold_key(&self, _state: &AgentState, _active: &WorkerAction) -> Option<u16> {
        None
    }
}

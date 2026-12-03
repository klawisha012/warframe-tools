//! `LocomotionCoordinator`: unified Indoor/Landscape pipeline with `TransitionGate` retry/backoff
//! and immediate `Parkour`/`Sharkwing` fallback (ADR-0022, Spec #114).

use wf_proto::{FrameKind, VehicleKind};

use crate::arbiter_scurve::{TransitionGate, TransitionKind, TransitionStatus};
use crate::state::{MoveMode, TasAction};

use super::flight_6dof::{ArchwingWorker, SharkwingWorker};
use super::gauss::GaussWorker;
use super::nova::NovaWorker;
use super::operator::OperatorWorker;
use super::parkour::ParkourWorker;
use super::surface_vehicle::KDriveWorker;
use super::titania::TitaniaWorker;
use super::volt::VoltWorker;
use super::wukong::WukongWorker;
use super::zephyr::ZephyrWorker;
use super::{
    AbilityHotkey, LocomotionCtx, LocomotionWorker, ParkourModifierWorker, TransitionPhase,
    WorkerAction, WorkerId,
};

/// Result of one deterministic `LocomotionCoordinator::tick` evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoordinatorTickOutput {
    pub active_worker: WorkerId,
    pub chosen_action: WorkerAction,
    pub transition_phase: TransitionPhase,
    pub transition_key_down: Option<u16>,
    pub hold_scan_code: Option<u16>,
}

/// Coordinates the 7 standalone Group A form workers + 4 parkour modifier workers
/// through a single `TransitionGate` with per-worker backoff and safe fallback.
pub struct LocomotionCoordinator {
    active_worker: WorkerId,
    pending_target: Option<WorkerId>,
    gate: TransitionGate,
    backoff_ms: u64,
    backoff_until: Vec<(WorkerId, u64)>,
    forms: Vec<Box<dyn LocomotionWorker>>,
    modifiers: Vec<Box<dyn ParkourModifierWorker>>,
}

impl Default for LocomotionCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl LocomotionCoordinator {
    pub fn new() -> Self {
        Self::with_transition_timing(60, 750, 3, 5_000)
    }

    pub fn with_transition_timing(
        tap_hold_ms: u64,
        retry_timeout_ms: u64,
        max_attempts: u8,
        backoff_ms: u64,
    ) -> Self {
        Self {
            active_worker: WorkerId::Parkour,
            pending_target: None,
            gate: TransitionGate::new(tap_hold_ms, retry_timeout_ms, max_attempts),
            backoff_ms,
            backoff_until: Vec::new(),
            forms: vec![
                Box::new(SharkwingWorker),
                Box::new(ArchwingWorker),
                Box::new(KDriveWorker),
                Box::new(TitaniaWorker),
                Box::new(WukongWorker),
                Box::new(OperatorWorker),
                Box::new(ParkourWorker),
            ],
            modifiers: vec![
                Box::new(VoltWorker),
                Box::new(GaussWorker),
                Box::new(NovaWorker),
                Box::new(ZephyrWorker),
            ],
        }
    }

    pub fn active_worker(&self) -> WorkerId {
        self.active_worker
    }

    pub fn is_in_backoff(&self, worker: WorkerId, now_ms: u64) -> bool {
        self.backoff_until
            .iter()
            .any(|&(id, until)| id == worker && now_ms < until)
    }

    fn set_backoff(&mut self, worker: WorkerId, until_ms: u64) {
        if let Some(entry) = self.backoff_until.iter_mut().find(|(id, _)| *id == worker) {
            entry.1 = until_ms;
        } else {
            self.backoff_until.push((worker, until_ms));
        }
    }

    fn fallback_worker(ctx: &LocomotionCtx) -> WorkerId {
        if ctx.state.in_water {
            WorkerId::Sharkwing
        } else {
            WorkerId::Parkour
        }
    }

    fn find_form(&self, id: WorkerId) -> &dyn LocomotionWorker {
        self.forms
            .iter()
            .find(|w| w.id() == id)
            .map(Box::as_ref)
            .expect("all standalone Group A workers are registered")
    }

    fn is_worker_confirmed(worker: WorkerId, ctx: &LocomotionCtx) -> bool {
        match worker {
            WorkerId::Sharkwing => ctx.state.in_water,
            WorkerId::Parkour => {
                !ctx.state.in_water
                    && !ctx.pose.in_operator
                    && !ctx.pose.in_archwing
                    && !ctx.pose.in_vehicle
                    && ctx.snapshot.vehicle == VehicleKind::None
            }
            WorkerId::Operator => {
                ctx.pose.in_operator || ctx.snapshot.vehicle == VehicleKind::Operator
            }
            WorkerId::Archwing => {
                ctx.pose.in_archwing || ctx.snapshot.vehicle == VehicleKind::Archwing
            }
            WorkerId::KDrive => {
                (ctx.pose.in_vehicle && !ctx.pose.in_archwing)
                    || ctx.snapshot.vehicle == VehicleKind::KDrive
            }
            WorkerId::Titania => {
                ctx.state.mode == MoveMode::Flight3D && ctx.effective_frame() == FrameKind::Titania
            }
            WorkerId::Wukong => {
                ctx.state.mode == MoveMode::Flight3D && ctx.effective_frame() == FrameKind::Wukong
            }
            _ => false,
        }
    }

    fn transition_kind_for(target: WorkerId) -> Option<TransitionKind> {
        match target {
            WorkerId::Operator => Some(TransitionKind::Transference { target_in_operator: true }),
            WorkerId::Archwing => Some(TransitionKind::Archwing { target_in_archwing: true }),
            WorkerId::KDrive => Some(TransitionKind::Vehicle { target_in_vehicle: true }),
            WorkerId::Titania => Some(TransitionKind::Interact {
                scan_code: AbilityHotkey::AbilitySlot(4).scan_code(),
            }),
            WorkerId::Wukong => Some(TransitionKind::Interact {
                scan_code: AbilityHotkey::AbilitySlot(2).scan_code(),
            }),
            _ => None,
        }
    }

    fn select_desired_form(&self, ctx: &LocomotionCtx) -> WorkerId {
        for form in &self.forms {
            let id = form.id();
            if form.can_enter(ctx) && !self.is_in_backoff(id, ctx.now_ms) {
                return id;
            }
        }
        Self::fallback_worker(ctx)
    }

    /// Evaluates one deterministic coordinator tick for either `IndoorCorridor` or `LandscapeSky`.
    pub fn tick(&mut self, ctx: &LocomotionCtx) -> CoordinatorTickOutput {
        // 1. Immediate water / Sharkwing override.
        if ctx.state.in_water {
            self.active_worker = WorkerId::Sharkwing;
            self.pending_target = None;
            self.gate.reset();
            return self.emit_output(ctx, TransitionPhase::Idle, None);
        } else if self.active_worker == WorkerId::Sharkwing {
            self.active_worker = WorkerId::Parkour;
            self.pending_target = None;
            self.gate.reset();
        }

        // 2. Exit current standalone form when its exit condition triggers or pose left the form.
        if self.active_worker != WorkerId::Parkour {
            let active_should_exit = self.find_form(self.active_worker).should_exit(ctx);
            if active_should_exit || !Self::is_worker_confirmed(self.active_worker, ctx) {
                self.active_worker = WorkerId::Parkour;
                self.pending_target = None;
                self.gate.reset();
            }
        }

        // 3. Choose desired form and step TransitionGate if a form switch is required.
        let desired = self.select_desired_form(ctx);
        let (phase, key_down) = if desired == self.active_worker {
            self.pending_target = None;
            self.gate.reset();
            (TransitionPhase::Idle, None)
        } else if matches!(desired, WorkerId::Parkour | WorkerId::Sharkwing) {
            self.active_worker = desired;
            self.pending_target = None;
            self.gate.reset();
            (TransitionPhase::Idle, None)
        } else {
            if self.pending_target != Some(desired) {
                self.pending_target = Some(desired);
                self.gate.reset();
            }
            let confirmed = Self::is_worker_confirmed(desired, ctx);
            let step = self.gate.step(
                Self::transition_kind_for(desired),
                &ctx.pose,
                confirmed,
                ctx.now_ms,
            );
            match step.status {
                TransitionStatus::PressingKey => (TransitionPhase::Requested, step.key_down),
                TransitionStatus::AwaitingConfirmation => (TransitionPhase::WaitingConfirm, None),
                TransitionStatus::Confirmed => {
                    self.active_worker = desired;
                    self.pending_target = None;
                    self.gate.reset();
                    (TransitionPhase::Confirmed, None)
                }
                TransitionStatus::TimedOut => {
                    self.set_backoff(desired, ctx.now_ms.saturating_add(self.backoff_ms));
                    self.pending_target = None;
                    self.gate.reset();
                    self.active_worker = Self::fallback_worker(ctx);
                    (TransitionPhase::Backoff, None)
                }
                TransitionStatus::Idle => (TransitionPhase::Idle, None),
            }
        };

        self.emit_output(ctx, phase, key_down)
    }

    fn emit_output(
        &self,
        ctx: &LocomotionCtx,
        transition_phase: TransitionPhase,
        transition_key_down: Option<u16>,
    ) -> CoordinatorTickOutput {
        let mut candidates = Vec::with_capacity(8);
        self.find_form(self.active_worker)
            .generate_candidates(ctx, &mut candidates);

        if self.active_worker == WorkerId::Parkour {
            for modifier in &self.modifiers {
                modifier.augment_candidates(ctx, &mut candidates);
            }
        }

        let chosen_action = candidates
            .into_iter()
            .max_by_key(|a| a.priority)
            .unwrap_or_else(|| {
                WorkerAction::new(
                    self.active_worker,
                    TasAction::Sprint { dir: ctx.nav.wish_dir_xz() },
                    0,
                )
            });

        let hold_scan_code = if self.active_worker == WorkerId::Parkour {
            self.modifiers
                .iter()
                .find(|m| m.id() == chosen_action.worker)
                .map_or(chosen_action.hold_scan_code, |m| {
                    m.hold_key(&ctx.state, &chosen_action)
                })
        } else {
            chosen_action.hold_scan_code
        };

        CoordinatorTickOutput {
            active_worker: self.active_worker,
            chosen_action,
            transition_phase,
            transition_key_down,
            hold_scan_code,
        }
    }
}

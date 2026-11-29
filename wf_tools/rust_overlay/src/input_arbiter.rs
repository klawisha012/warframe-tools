//! Единый 250 Гц (`4 мс`) арбитр ввода и камеры (Stage 2A + 3C).
//!
//! Единственный владелец Win32 `SendInput` и `CameraArbiter` в процессе:
//! - принимает декларативные `NavIntent` и `CombatIntent`,
//! - планирует неблокирующие таймлайны клавиш и огня (ноль `thread::sleep` внутри расписаний),
//! - арбитрирует камеру по 3 приоритетам (`CriticalParkour` > `CombatAim` > `Navigation`)
//!   с непрерывной угловой скоростью и ограничением ускорения `<= 75 rad/s²`,
//! - в режиме `HumanAssist` не трогает `WASD`, `Shift`, `Ctrl`, `RMB`, `R`, `F`, `E`.

use crate::dev_proto::TuneParams;
use crate::walk_core::{angular_error_from_matrix, CameraArbiter};
use crate::Shared;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

// Аппаратные скан-коды (AT Set 1): Warframe читает скан-коды.
pub const SCAN_W: u16 = 0x11;
pub const SCAN_A: u16 = 0x1E;
pub const SCAN_S: u16 = 0x1F;
pub const SCAN_D: u16 = 0x20;
pub const SCAN_SHIFT: u16 = 0x2A;
pub const SCAN_CTRL: u16 = 0x1D;
pub const SCAN_SPACE: u16 = 0x39;
pub const SCAN_E: u16 = 0x12;
pub const SCAN_R: u16 = 0x13;
pub const SCAN_F: u16 = 0x21;
pub const SCAN_X: u16 = 0x2D;
pub const SCAN_2: u16 = 0x03;
pub const SCAN_5: u16 = 0x06;

pub const MOVE_SCANS: [u16; 5] = [SCAN_W, SCAN_A, SCAN_S, SCAN_D, SCAN_SHIFT];

// Псевдо-скан-коды таймлайна импульсов (не уходят в игру): удержание ПКМ и «тормоз» (только S).
const PSEUDO_RMB: u16 = 0xF001;
const PSEUDO_BRAKE: u16 = 0xF002;
// Живая запись 100 Гц: Ctrl за 16 мс до Space не давал BJ в 25% нажатий, отпускание Shift на 12 мс глоталось в 43% перекатов —
// оба интервала короче кадра игры. Держим каждую фазу ≥ 40 мс (2+ кадра на 60 FPS).
const KEY_PHASE_MS: u64 = 40;

const SWAP_SETTLE_MS: u64 = 450;
const REVIVE_HOLD_MS: u64 = 2200;
const BURST_TAP_MS: u64 = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraPriority {
    #[default]
    Navigation,
    CombatAim,
    CriticalParkour,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FireCommand {
    #[default]
    Off,
    Hold,
    Semi { min_interval_ms: u64 },
    Burst { shots: u8, gap_ms: u64 },
    Charge { charge_ms: u64, release_ms: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionPulse {
    Jump,
    BulletJump,
    GroundRoll,
    AirRoll,
    LandingSlide,
    WallHop,
    MeleeE,
    InteractX,
    ReviveHoldX,
    ReloadR,
    WeaponSwapF,
    #[allow(dead_code)]
    SpeedBuff2,
    #[allow(dead_code)]
    SlingDash,
    #[allow(dead_code)]
    SlingChain,
    Transference5,
    /// Перекат с зажатым Ctrl (в воздухе — дальше обычного).
    RollCtrlShift,
    /// ПКМ (полёт) на `glide_ms`, затем перекат (с Ctrl при `ctrl`): отмена анимации BJ без потери скорости.
    GlideRoll { glide_ms: u16, ctrl: bool },
    /// Тормоз в воздухе: двойной прыжок назад (только S + Space).
    BrakeDoubleJump,
}

#[derive(Clone, Debug, Default)]
pub struct NavIntent {
    pub active: bool,
    pub keys: [bool; 5],
    pub crouch_slide: bool,
    pub aim_glide: bool,
    pub look_pt: Option<[f32; 3]>,
    pub critical_camera: bool,
    pub pulses: Vec<ActionPulse>,
    pub roll_scan_override: Option<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct CombatIntent {
    pub active: bool,
    pub human_assist_only: bool,
    pub aim_pt: Option<[f32; 3]>,
    pub fire: FireCommand,
    pub aim_glide: bool,
    pub pulses: Vec<ActionPulse>,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ArbiterTelemetry {
    pub cam_vel: f32,
    pub cam_accel: f32,
    pub cam_state: (f32, f32, bool, bool),
    pub firing: bool,
    pub swap_settling: bool,
    pub active_priority: CameraPriority,
}

#[derive(Clone, Debug, Default)]
pub struct InputFrame {
    pub keys: Vec<(u16, bool)>,
    pub mouse_move: (i32, i32),
    pub lmb: Option<bool>,
    pub rmb: Option<bool>,
    pub telemetry: ArbiterTelemetry,
}

impl InputFrame {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
            && self.mouse_move == (0, 0)
            && self.lmb.is_none()
            && self.rmb.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeyEvent {
    at_ms: u64,
    scan: u16,
    down: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FireState {
    #[default]
    Idle,
    Semi {
        release_at: u64,
        next_at: u64,
    },
    Burst {
        remaining: u8,
        down: bool,
        phase_end: u64,
        cooldown_until: u64,
    },
    Charge {
        charging: bool,
        phase_end: u64,
    },
}

/// Чистое тестируемое ядро арбитра ввода и камеры (без Win32-вызовов).
pub struct InputArbiterCore {
    camera: CameraArbiter,
    events: Vec<KeyEvent>,
    held_move: [bool; 5],
    ctrl_held: bool,
    ctrl_pulse_held: bool,
    pressed_pulse_keys: Vec<u16>,
    rmb_held: bool,
    rmb_pulse_held: bool,
    brake_held: bool,
    firing: bool,
    fire_state: FireState,
    shift_busy_until_ms: u64,
    swap_settle_until_ms: u64,
    revive_until_ms: u64,
    void_sling_until_ms: u64,
    last_telemetry: ArbiterTelemetry,
}

impl Default for InputArbiterCore {
    fn default() -> Self {
        Self::new()
    }
}

impl InputArbiterCore {
    pub fn new() -> Self {
        Self {
            camera: CameraArbiter::new(),
            events: Vec::new(),
            held_move: [false; 5],
            ctrl_held: false,
            ctrl_pulse_held: false,
            pressed_pulse_keys: Vec::new(),
            rmb_held: false,
            rmb_pulse_held: false,
            brake_held: false,
            firing: false,
            fire_state: FireState::Idle,
            shift_busy_until_ms: 0,
            swap_settle_until_ms: 0,
            revive_until_ms: 0,
            void_sling_until_ms: 0,
            last_telemetry: ArbiterTelemetry::default(),
        }
    }

    #[allow(dead_code)]
    pub fn telemetry(&self) -> ArbiterTelemetry {
        self.last_telemetry
    }

    fn enqueue_pulse(&mut self, now_ms: u64, pulse: ActionPulse, roll_scan_override: Option<u16>) {
        if now_ms < self.void_sling_until_ms
            && matches!(
                pulse,
                ActionPulse::Jump
                    | ActionPulse::WallHop
                    | ActionPulse::BulletJump
                    | ActionPulse::GroundRoll
                    | ActionPulse::AirRoll
                    | ActionPulse::LandingSlide
                    | ActionPulse::SpeedBuff2
                    | ActionPulse::SlingDash
                    | ActionPulse::SlingChain
                    | ActionPulse::Transference5
            )
        {
            return;
        }
        match pulse {
            ActionPulse::Jump | ActionPulse::WallHop => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_SPACE, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + KEY_PHASE_MS, scan: SCAN_SPACE, down: false });
            }
            ActionPulse::BulletJump => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_CTRL, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + KEY_PHASE_MS, scan: SCAN_SPACE, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 2 * KEY_PHASE_MS, scan: SCAN_SPACE, down: false });
                self.events.push(KeyEvent { at_ms: now_ms + 2 * KEY_PHASE_MS + 8, scan: SCAN_CTRL, down: false });
            }
            ActionPulse::GroundRoll | ActionPulse::AirRoll => {
                if let Some(sc) = roll_scan_override {
                    self.events.push(KeyEvent { at_ms: now_ms, scan: sc, down: true });
                    self.events.push(KeyEvent { at_ms: now_ms + KEY_PHASE_MS, scan: sc, down: false });
                } else {
                    self.push_roll(now_ms);
                }
            }
            ActionPulse::RollCtrlShift => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_CTRL, down: true });
                let end = self.push_roll(now_ms + 8);
                self.events.push(KeyEvent { at_ms: end, scan: SCAN_CTRL, down: false });
            }
            ActionPulse::GlideRoll { glide_ms, ctrl } => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: PSEUDO_RMB, down: true });
                let t_roll = now_ms + glide_ms as u64;
                if ctrl {
                    self.events.push(KeyEvent { at_ms: t_roll, scan: SCAN_CTRL, down: true });
                }
                let end = self.push_roll(t_roll + if ctrl { 8 } else { 0 });
                if ctrl {
                    self.events.push(KeyEvent { at_ms: end, scan: SCAN_CTRL, down: false });
                }
                self.events.push(KeyEvent { at_ms: end, scan: PSEUDO_RMB, down: false });
            }
            ActionPulse::BrakeDoubleJump => {
                // Направление двойного прыжка задают WASD относительно камеры: сначала только S, затем Space.
                self.events.push(KeyEvent { at_ms: now_ms, scan: PSEUDO_BRAKE, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + KEY_PHASE_MS, scan: SCAN_SPACE, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 2 * KEY_PHASE_MS, scan: SCAN_SPACE, down: false });
                self.events.push(KeyEvent { at_ms: now_ms + 4 * KEY_PHASE_MS, scan: PSEUDO_BRAKE, down: false });
            }
            ActionPulse::LandingSlide => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_CTRL, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 180, scan: SCAN_CTRL, down: false });
            }
            ActionPulse::MeleeE => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_E, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 36, scan: SCAN_E, down: false });
            }
            ActionPulse::InteractX => {
                if now_ms >= self.revive_until_ms {
                    self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_X, down: true });
                    self.events.push(KeyEvent { at_ms: now_ms + 120, scan: SCAN_X, down: false });
                }
            }
            ActionPulse::ReviveHoldX => {
                if now_ms >= self.revive_until_ms {
                    self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_X, down: true });
                    self.events.push(KeyEvent { at_ms: now_ms + REVIVE_HOLD_MS, scan: SCAN_X, down: false });
                    self.revive_until_ms = now_ms + REVIVE_HOLD_MS;
                }
            }
            ActionPulse::ReloadR => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_R, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 40, scan: SCAN_R, down: false });
            }
            ActionPulse::WeaponSwapF => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_F, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 40, scan: SCAN_F, down: false });
                self.swap_settle_until_ms = self.swap_settle_until_ms.max(now_ms + SWAP_SETTLE_MS);
            }
            ActionPulse::SpeedBuff2 => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_2, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 24, scan: SCAN_2, down: false });
            }
            ActionPulse::SlingDash => {
                // Атомарный первый рывок Оператора Void Sling (231 мс):
                // [Space 20 мс] (подскок) -> пауза 36 мс -> [Space 175 мс] (заряд и выброс Void Sling ~24–27 м).
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_SPACE, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 20, scan: SCAN_SPACE, down: false });
                self.events.push(KeyEvent { at_ms: now_ms + 56, scan: SCAN_SPACE, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 231, scan: SCAN_SPACE, down: false });
                self.void_sling_until_ms = now_ms + 260;
            }
            ActionPulse::SlingChain => {
                // Повторный Void Sling в воздухе без лишнего прыжка с земли (175 мс): ~24 м за ~0.35 с.
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_SPACE, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 175, scan: SCAN_SPACE, down: false });
                self.void_sling_until_ms = now_ms + 210;
            }
            ActionPulse::Transference5 => {
                self.events.push(KeyEvent { at_ms: now_ms, scan: SCAN_5, down: true });
                self.events.push(KeyEvent { at_ms: now_ms + 30, scan: SCAN_5, down: false });
                self.void_sling_until_ms = now_ms + 100;
            }
        }
    }

    /// Перекат Shift с фазами ≥ `KEY_PHASE_MS` от момента `t`. Возвращает момент окончания.
    fn push_roll(&mut self, t: u64) -> u64 {
        if t < self.shift_busy_until_ms {
            return t;
        }
        let p = KEY_PHASE_MS;
        let end = if self.held_move[4] {
            self.events.push(KeyEvent { at_ms: t, scan: SCAN_SHIFT, down: false });
            self.events.push(KeyEvent { at_ms: t + p, scan: SCAN_SHIFT, down: true });
            self.events.push(KeyEvent { at_ms: t + 2 * p, scan: SCAN_SHIFT, down: false });
            t + 2 * p
        } else {
            self.events.push(KeyEvent { at_ms: t, scan: SCAN_SHIFT, down: true });
            self.events.push(KeyEvent { at_ms: t + p, scan: SCAN_SHIFT, down: false });
            t + p
        };
        self.shift_busy_until_ms = end + 8;
        end
    }

    fn emit_pulse_key(&mut self, scan: u16, down: bool, out: &mut Vec<(u16, bool)>) {
        if scan == PSEUDO_RMB {
            self.rmb_pulse_held = down;
            return;
        }
        if scan == PSEUDO_BRAKE {
            self.brake_held = down;
            return;
        }
        if scan == SCAN_CTRL {
            self.ctrl_pulse_held = down;
            return;
        }
        if scan == SCAN_SHIFT {
            if self.held_move[4] != down {
                self.held_move[4] = down;
                out.push((SCAN_SHIFT, down));
            }
            return;
        }
        if down {
            if !self.pressed_pulse_keys.contains(&scan) {
                self.pressed_pulse_keys.push(scan);
                out.push((scan, true));
            }
        } else if let Some(pos) = self.pressed_pulse_keys.iter().position(|&s| s == scan) {
            self.pressed_pulse_keys.swap_remove(pos);
            out.push((scan, false));
        }
    }

    fn poll_events(&mut self, now_ms: u64, out: &mut Vec<(u16, bool)>) {
        if self.events.is_empty() {
            return;
        }
        self.events.sort_by_key(|e| e.at_ms);
        let mut rest = Vec::new();
        let drained: Vec<KeyEvent> = self.events.drain(..).collect();
        for ev in drained {
            if ev.at_ms <= now_ms {
                self.emit_pulse_key(ev.scan, ev.down, out);
            } else {
                rest.push(ev);
            }
        }
        self.events = rest;
    }

    fn eval_fire(&mut self, now_ms: u64, cmd: FireCommand) -> bool {
        match cmd {
            FireCommand::Off => {
                self.fire_state = FireState::Idle;
                false
            }
            FireCommand::Hold => {
                self.fire_state = FireState::Idle;
                true
            }
            FireCommand::Semi { min_interval_ms } => {
                let tap_ms = 24u64.min((min_interval_ms / 2).max(8));
                let period = min_interval_ms.max(tap_ms + 12);
                match self.fire_state {
                    FireState::Semi { release_at, next_at } if now_ms < next_at => now_ms < release_at,
                    _ => {
                        self.fire_state = FireState::Semi {
                            release_at: now_ms + tap_ms,
                            next_at: now_ms + period,
                        };
                        true
                    }
                }
            }
            FireCommand::Burst { shots, gap_ms } => {
                if shots == 0 {
                    self.fire_state = FireState::Idle;
                    return false;
                }
                let gap = gap_ms.max(12);
                let tap = BURST_TAP_MS.min((gap / 2).max(8));
                match self.fire_state {
                    FireState::Burst { remaining, down, phase_end, cooldown_until } => {
                        if cooldown_until > 0 {
                            if now_ms < cooldown_until {
                                return false;
                            }
                            self.fire_state = FireState::Burst {
                                remaining: shots - 1,
                                down: true,
                                phase_end: now_ms + tap,
                                cooldown_until: 0,
                            };
                            true
                        } else if now_ms < phase_end {
                            down
                        } else if down {
                            if remaining == 0 {
                                self.fire_state = FireState::Burst {
                                    remaining: 0,
                                    down: false,
                                    phase_end: now_ms,
                                    cooldown_until: now_ms + gap * 2,
                                };
                            } else {
                                self.fire_state = FireState::Burst {
                                    remaining,
                                    down: false,
                                    phase_end: now_ms + gap,
                                    cooldown_until: 0,
                                };
                            }
                            false
                        } else {
                            self.fire_state = FireState::Burst {
                                remaining: remaining.saturating_sub(1),
                                down: true,
                                phase_end: now_ms + tap,
                                cooldown_until: 0,
                            };
                            true
                        }
                    }
                    _ => {
                        self.fire_state = FireState::Burst {
                            remaining: shots - 1,
                            down: true,
                            phase_end: now_ms + tap,
                            cooldown_until: 0,
                        };
                        true
                    }
                }
            }
            FireCommand::Charge { charge_ms, release_ms } => {
                let c_ms = charge_ms.max(16);
                let r_ms = release_ms.max(20);
                match self.fire_state {
                    FireState::Charge { charging, phase_end } => {
                        if now_ms < phase_end {
                            charging
                        } else if charging {
                            self.fire_state = FireState::Charge {
                                charging: false,
                                phase_end: now_ms + r_ms,
                            };
                            false
                        } else {
                            self.fire_state = FireState::Charge {
                                charging: true,
                                phase_end: now_ms + c_ms,
                            };
                            true
                        }
                    }
                    _ => {
                        self.fire_state = FireState::Charge {
                            charging: true,
                            phase_end: now_ms + c_ms,
                        };
                        true
                    }
                }
            }
        }
    }

    pub fn step(
        &mut self,
        now_ms: u64,
        dt_s: f32,
        nav: &NavIntent,
        combat: &CombatIntent,
        matrix: Option<&[f32; 16]>,
        eye: [f32; 3],
        win_h: f32,
        tp: TuneParams,
    ) -> InputFrame {
        let mut frame = InputFrame::default();
        let human_assist = !nav.active && combat.human_assist_only;

        // 1. Постановка импульсов в неблокирующую очередь.
        if nav.active {
            for &p in &nav.pulses {
                self.enqueue_pulse(now_ms, p, nav.roll_scan_override);
            }
        }
        if combat.active && !combat.human_assist_only {
            for &p in &combat.pulses {
                self.enqueue_pulse(now_ms, p, None);
            }
        }

        // 2. Исполнение созревших событий таймлайна.
        self.poll_events(now_ms, &mut frame.keys);

        // 3. Непрерывные клавиши движения (W, A, S, D, Shift) и приседание (Ctrl).
        if nav.active {
            // Тормоз: только S (без Shift), чтобы двойной прыжок ушёл назад относительно камеры.
            let keys = if self.brake_held { [false, false, true, false, false] } else { nav.keys };
            for i in 0..4 {
                if keys[i] != self.held_move[i] {
                    self.held_move[i] = keys[i];
                    frame.keys.push((MOVE_SCANS[i], keys[i]));
                }
            }
            if now_ms >= self.shift_busy_until_ms && keys[4] != self.held_move[4] {
                self.held_move[4] = keys[4];
                frame.keys.push((SCAN_SHIFT, keys[4]));
            }
        } else {
            // В HumanAssist или при выключенном автоходе отпускаем только ранее зажатые нами клавиши.
            for i in 0..5 {
                if self.held_move[i] {
                    self.held_move[i] = false;
                    frame.keys.push((MOVE_SCANS[i], false));
                }
            }
        }

        let void_slinging = now_ms < self.void_sling_until_ms;
        let want_ctrl = (nav.active && nav.crouch_slide && !void_slinging) || self.ctrl_pulse_held;
        if want_ctrl != self.ctrl_held {
            self.ctrl_held = want_ctrl;
            frame.keys.push((SCAN_CTRL, want_ctrl));
        }

        // 4. Aim Glide (RMB): запрещён в HumanAssist и во время Void Sling.
        let want_rmb = !human_assist
            && !void_slinging
            && ((nav.active && (nav.aim_glide || self.rmb_pulse_held))
                || (combat.active && !combat.human_assist_only && combat.aim_glide));
        if want_rmb != self.rmb_held {
            self.rmb_held = want_rmb;
            frame.rmb = Some(want_rmb);
        }

        // 5. Трек стрельбы (LMB): подавляется на время смены оружия, оживления и Void Sling.
        let swap_settling = now_ms < self.swap_settle_until_ms;
        let reviving = now_ms < self.revive_until_ms;
        let eff_fire = if !combat.active || swap_settling || reviving || void_slinging {
            FireCommand::Off
        } else {
            combat.fire
        };
        let want_lmb = self.eval_fire(now_ms, eff_fire);
        if want_lmb != self.firing {
            self.firing = want_lmb;
            frame.lmb = Some(want_lmb);
        }

        // 6. Единый 3-уровневый CameraArbiter с сохранением угловой скорости и лимитом <= 75 rad/s².
        let dt_clamped = dt_s.clamp(0.002, 0.02);
        let (priority, target_pt, critical) = if nav.active && nav.critical_camera && nav.look_pt.is_some() {
            self.camera.request_critical_priority(now_ms);
            (CameraPriority::CriticalParkour, nav.look_pt, true)
        } else if combat.active && combat.aim_pt.is_some() {
            (CameraPriority::CombatAim, combat.aim_pt, true)
        } else if nav.active && nav.look_pt.is_some() {
            (CameraPriority::Navigation, nav.look_pt, false)
        } else {
            let fallback_prio = if combat.active && !nav.active {
                CameraPriority::CombatAim
            } else {
                CameraPriority::Navigation
            };
            (fallback_prio, None, false)
        };

        let (prev_vy, prev_vp, _, _) = self.camera.snapshot(now_ms);
        if let (Some(m), Some(pt)) = (matrix, target_pt) {
            if let Some((ey, ep)) = angular_error_from_matrix(m, eye, pt) {
                let step = self.camera.step_tuned(ey, ep, dt_clamped, now_ms, win_h, critical, tp);
                frame.mouse_move = (step.dx_px, step.dy_px);
            } else {
                let _ = self.camera.step_tuned(0.0, 0.0, dt_clamped, now_ms, win_h, false, tp);
            }
        } else {
            // Плавное затухание скорости без генерации движений мыши (не мешает человеку в HumanAssist).
            let _ = self.camera.step_tuned(0.0, 0.0, dt_clamped, now_ms, win_h, false, tp);
        }

        let cam_state = self.camera.snapshot(now_ms);
        let cam_vel = cam_state.0.hypot(cam_state.1);
        let cam_accel = (cam_state.0 - prev_vy).hypot(cam_state.1 - prev_vp) / dt_clamped;

        let telemetry = ArbiterTelemetry {
            cam_vel,
            cam_accel,
            cam_state,
            firing: self.firing,
            swap_settling,
            active_priority: priority,
        };
        self.last_telemetry = telemetry;
        frame.telemetry = telemetry;
        frame
    }

    /// Отпускает строго те клавиши и кнопки мыши, которые были зажаты этим арбитром.
    pub fn release_all(&mut self) -> InputFrame {
        let mut frame = InputFrame::default();
        self.events.clear();
        self.shift_busy_until_ms = 0;
        self.swap_settle_until_ms = 0;
        self.revive_until_ms = 0;
        self.void_sling_until_ms = 0;
        self.ctrl_pulse_held = false;
        self.rmb_pulse_held = false;
        self.brake_held = false;
        self.fire_state = FireState::Idle;

        for i in 0..5 {
            if self.held_move[i] {
                self.held_move[i] = false;
                frame.keys.push((MOVE_SCANS[i], false));
            }
        }
        if self.ctrl_held {
            self.ctrl_held = false;
            frame.keys.push((SCAN_CTRL, false));
        }
        for sc in self.pressed_pulse_keys.drain(..) {
            frame.keys.push((sc, false));
        }
        if self.firing {
            self.firing = false;
            frame.lmb = Some(false);
        }
        if self.rmb_held {
            self.rmb_held = false;
            frame.rmb = Some(false);
        }

        self.camera.reset();
        self.last_telemetry = ArbiterTelemetry::default();
        frame.telemetry = self.last_telemetry;
        frame
    }
}

// --- Win32 SendInput и 250 Гц рантайм-поток ---

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseData {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    _pad2: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyData {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    _pad2: u32,
    extra: usize,
    _tail: u64,
}

#[repr(C)]
union WinInputData {
    mouse: MouseData,
    kb: KeyData,
}

#[repr(C)]
struct WinInput {
    kind: u32,
    _pad: u32,
    data: WinInputData,
}

const _: () = assert!(std::mem::size_of::<WinInput>() == 40);

#[allow(clashing_extern_declarations)]
#[link(name = "user32")]
extern "system" {
    fn SendInput(n: u32, inputs: *const WinInput, size: i32) -> u32;
}

fn kb_input(scan: u16, down: bool) -> WinInput {
    WinInput {
        kind: 1,
        _pad: 0,
        data: WinInputData {
            kb: KeyData {
                vk: 0,
                scan,
                flags: 0x0008 | if down { 0 } else { 0x0002 }, // KEYEVENTF_SCANCODE [| KEYEVENTF_KEYUP]
                time: 0,
                _pad2: 0,
                extra: 0,
                _tail: 0,
            },
        },
    }
}

fn mouse_input(dx: i32, dy: i32, flags: u32) -> WinInput {
    WinInput {
        kind: 0,
        _pad: 0,
        data: WinInputData {
            mouse: MouseData { dx, dy, data: 0, flags, time: 0, _pad2: 0, extra: 0 },
        },
    }
}

fn dispatch_frame(frame: &InputFrame) {
    if frame.is_empty() {
        return;
    }
    let mut batch = Vec::with_capacity(frame.keys.len() + 3);
    for &(scan, down) in &frame.keys {
        batch.push(kb_input(scan, down));
    }
    if frame.mouse_move != (0, 0) {
        batch.push(mouse_input(frame.mouse_move.0, frame.mouse_move.1, 0x0001)); // MOUSEEVENTF_MOVE
    }
    if let Some(down) = frame.lmb {
        batch.push(mouse_input(0, 0, if down { 0x0002 } else { 0x0004 })); // LEFTDOWN / LEFTUP
    }
    if let Some(down) = frame.rmb {
        batch.push(mouse_input(0, 0, if down { 0x0008 } else { 0x0010 })); // RIGHTDOWN / RIGHTUP
    }
    if !batch.is_empty() {
        unsafe {
            SendInput(batch.len() as u32, batch.as_ptr(), std::mem::size_of::<WinInput>() as i32);
        }
    }
}

static NAV_SLOT: Mutex<Option<NavIntent>> = Mutex::new(None);
static COMBAT_SLOT: Mutex<Option<CombatIntent>> = Mutex::new(None);
static CORE: Mutex<Option<InputArbiterCore>> = Mutex::new(None);
static TELEMETRY: RwLock<ArbiterTelemetry> = RwLock::new(ArbiterTelemetry {
    cam_vel: 0.0,
    cam_accel: 0.0,
    cam_state: (0.0, 0.0, false, false),
    firing: false,
    swap_settling: false,
    active_priority: CameraPriority::Navigation,
});

pub fn publish_nav(mut intent: NavIntent) {
    let mut g = NAV_SLOT.lock().unwrap();
    if let Some(prev) = g.as_mut() {
        // Не теряем невычитанные импульсы между тиками 250 Гц.
        let mut pending = std::mem::take(&mut prev.pulses);
        pending.append(&mut intent.pulses);
        intent.pulses = pending;
    }
    *g = Some(intent);
}

pub fn publish_combat(mut intent: CombatIntent) {
    let mut g = COMBAT_SLOT.lock().unwrap();
    if let Some(prev) = g.as_mut() {
        let mut pending = std::mem::take(&mut prev.pulses);
        pending.append(&mut intent.pulses);
        intent.pulses = pending;
    }
    *g = Some(intent);
}

pub fn telemetry() -> ArbiterTelemetry {
    *TELEMETRY.read().unwrap()
}

pub fn release_all_hardware() {
    let frame = {
        let mut g = CORE.lock().unwrap();
        let core = g.get_or_insert_with(InputArbiterCore::new);
        core.release_all()
    };
    *TELEMETRY.write().unwrap() = frame.telemetry;
    dispatch_frame(&frame);
}

fn take_intents() -> (NavIntent, CombatIntent) {
    let nav = {
        let mut g = NAV_SLOT.lock().unwrap();
        if let Some(slot) = g.as_mut() {
            let pulses = std::mem::take(&mut slot.pulses);
            NavIntent { pulses, ..slot.clone() }
        } else {
            NavIntent::default()
        }
    };
    let combat = {
        let mut g = COMBAT_SLOT.lock().unwrap();
        if let Some(slot) = g.as_mut() {
            let pulses = std::mem::take(&mut slot.pulses);
            CombatIntent { pulses, ..slot.clone() }
        } else {
            CombatIntent::default()
        }
    };
    (nav, combat)
}

/// Запускает выделенный 250 Гц (`4 мс`) поток арбитра ввода и камеры.
pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let epoch = Instant::now();
        let mut last_tick = epoch;
        loop {
            std::thread::sleep(Duration::from_millis(4));
            let now = Instant::now();
            let dt_s = now.saturating_duration_since(last_tick).as_secs_f32();
            last_tick = now;
            let now_ms = now.saturating_duration_since(epoch).as_millis() as u64;

            let (nav, combat) = take_intents();
            if !nav.active && !combat.active {
                release_all_hardware();
                continue;
            }

            let Some(snap) = shared.read().unwrap().snapshot.clone() else {
                release_all_hardware();
                continue;
            };
            if snap.hidden
                || snap.updated.elapsed() > Duration::from_secs(1)
                || !crate::aim::game_focused(snap.pid)
            {
                release_all_hardware();
                continue;
            }

            let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
            let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            let eye = [player[0], player[1] + crate::aim::HEAD, player[2]];
            let win_h = snap.rect[3] as f32;
            let tp = crate::walk::tune();

            let frame = {
                let mut g = CORE.lock().unwrap();
                let core = g.get_or_insert_with(InputArbiterCore::new);
                core.step(now_ms, dt_s, &nav, &combat, Some(&matrix), eye, win_h, tp)
            };
            *TELEMETRY.write().unwrap() = frame.telemetry;
            dispatch_frame(&frame);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Матрица камеры, смотрящая вдоль `(cos(yaw), 0, sin(yaw))` при нулевом pitch.
    fn cam_matrix(yaw: f32) -> [f32; 16] {
        let (sy, cy) = yaw.sin_cos();
        let fwd = [cy, 0.0, sy];
        let right = [-sy, 0.0, cy];
        let mut m = [0.0f32; 16];
        m[0] = right[0];
        m[8] = right[2];
        m[3] = fwd[0];
        m[7] = fwd[1];
        m[11] = fwd[2];
        m[15] = 1.0;
        m
    }

    fn nav_active() -> NavIntent {
        NavIntent { active: true, keys: [true, false, false, false, true], ..Default::default() }
    }

    #[test]
    fn bullet_jump_timeline_has_exact_overlap_without_sleep() {
        let mut core = InputArbiterCore::new();
        let combat = CombatIntent::default();
        let tp = TuneParams::default();

        let mut nav = nav_active();
        nav.pulses.push(ActionPulse::BulletJump);
        let f0 = core.step(0, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f0.keys.contains(&(SCAN_CTRL, true)));
        assert!(!f0.keys.contains(&(SCAN_SPACE, true)));

        nav.pulses.clear();
        let f16 = core.step(16, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(!f16.keys.contains(&(SCAN_SPACE, true)), "Space раньше 40 мс приседа игра не видит как BJ");

        let f40 = core.step(40, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f40.keys.contains(&(SCAN_SPACE, true)));
        assert!(!f40.keys.contains(&(SCAN_CTRL, false)));

        let f80 = core.step(80, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f80.keys.contains(&(SCAN_SPACE, false)));
        assert!(!f80.keys.contains(&(SCAN_CTRL, false)));

        let f88 = core.step(88, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f88.keys.contains(&(SCAN_CTRL, false)));
    }

    #[test]
    fn glide_roll_brake_and_ctrl_roll_timelines() {
        let combat = CombatIntent::default();
        let tp = TuneParams::default();
        let step = |core: &mut InputArbiterCore, t: u64, nav: &NavIntent| core.step(t, 0.004, nav, &combat, None, [0.0; 3], 1080.0, tp);

        // ПКМ сразу, перекат с Ctrl через 60 мс, ПКМ отпускается после переката.
        let mut core = InputArbiterCore::new();
        let mut nav = nav_active();
        let _ = step(&mut core, 0, &nav);
        nav.pulses.push(ActionPulse::GlideRoll { glide_ms: 60, ctrl: true });
        assert_eq!(step(&mut core, 4, &nav).rmb, Some(true));
        nav.pulses.clear();
        let f64_ = step(&mut core, 64, &nav);
        assert!(f64_.keys.contains(&(SCAN_CTRL, true)));
        let f72 = step(&mut core, 72, &nav);
        assert!(f72.keys.contains(&(SCAN_SHIFT, false)), "перекат начинается отпусканием спринта");
        let f152 = step(&mut core, 152, &nav);
        assert_eq!(f152.rmb, Some(false));
        assert!(f152.keys.contains(&(SCAN_CTRL, false)));

        // Тормоз: W отпущена, S зажата, затем Space; по окончании W возвращается.
        let mut core = InputArbiterCore::new();
        let mut nav = nav_active();
        let _ = step(&mut core, 0, &nav);
        nav.pulses.push(ActionPulse::BrakeDoubleJump);
        let b0 = step(&mut core, 4, &nav);
        assert!(b0.keys.contains(&(SCAN_W, false)) && b0.keys.contains(&(SCAN_S, true)));
        nav.pulses.clear();
        assert!(step(&mut core, 44, &nav).keys.contains(&(SCAN_SPACE, true)));
        let b_end = step(&mut core, 168, &nav);
        assert!(b_end.keys.contains(&(SCAN_W, true)) && b_end.keys.contains(&(SCAN_S, false)));

        // Ctrl+Shift перекат без спринта: Ctrl, затем Shift 40 мс.
        let mut core = InputArbiterCore::new();
        let mut nav = NavIntent { active: true, keys: [true, false, false, false, false], ..Default::default() };
        nav.pulses.push(ActionPulse::RollCtrlShift);
        assert!(step(&mut core, 0, &nav).keys.contains(&(SCAN_CTRL, true)));
        nav.pulses.clear();
        assert!(step(&mut core, 8, &nav).keys.contains(&(SCAN_SHIFT, true)));
        let c48 = step(&mut core, 48, &nav);
        assert!(c48.keys.contains(&(SCAN_SHIFT, false)) && c48.keys.contains(&(SCAN_CTRL, false)));
    }

    #[test]
    fn roll_shift_tap_and_dedicated_keybind() {
        let mut core = InputArbiterCore::new();
        let combat = CombatIntent::default();
        let tp = TuneParams::default();
        let mut nav = nav_active(); // Shift held (sprint)

        // Устанавливаем спринт.
        let _ = core.step(0, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);

        // Перекат через Shift: 40 мс up -> 40 мс down -> 40 мс up -> возобновление спринта.
        nav.pulses.push(ActionPulse::GroundRoll);
        let f100 = core.step(100, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f100.keys.contains(&(SCAN_SHIFT, false)));

        nav.pulses.clear();
        let f120 = core.step(120, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f120.keys.is_empty(), "отпускание держится ≥ 40 мс");
        let f140 = core.step(140, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f140.keys.contains(&(SCAN_SHIFT, true)));

        let f180 = core.step(180, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f180.keys.contains(&(SCAN_SHIFT, false)));

        let f188 = core.step(188, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f188.keys.contains(&(SCAN_SHIFT, true)), "sprint should resume cleanly");

        // Выделенный бинд переката не трогает Shift.
        const CUSTOM_ROLL: u16 = 0x2F; // V
        nav.roll_scan_override = Some(CUSTOM_ROLL);
        nav.pulses.push(ActionPulse::AirRoll);
        let f200 = core.step(200, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f200.keys.contains(&(CUSTOM_ROLL, true)));
        assert!(!f200.keys.iter().any(|&(s, _)| s == SCAN_SHIFT));

        nav.pulses.clear();
        let f240 = core.step(240, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f240.keys.contains(&(CUSTOM_ROLL, false)));
    }

    #[test]
    fn crouch_slide_and_aim_glide_continuous_holds() {
        let mut core = InputArbiterCore::new();
        let combat = CombatIntent::default();
        let tp = TuneParams::default();

        let mut nav = nav_active();
        nav.crouch_slide = true;
        nav.aim_glide = true;
        let f0 = core.step(0, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f0.keys.contains(&(SCAN_CTRL, true)));
        assert_eq!(f0.rmb, Some(true));

        // Повторный тик не дублирует нажатия.
        let f4 = core.step(4, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(!f4.keys.contains(&(SCAN_CTRL, true)));
        assert_eq!(f4.rmb, None);

        nav.crouch_slide = false;
        nav.aim_glide = false;
        let f8 = core.step(8, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f8.keys.contains(&(SCAN_CTRL, false)));
        assert_eq!(f8.rmb, Some(false));
    }

    #[test]
    fn revive_hold_2200ms_is_non_blocking() {
        let mut core = InputArbiterCore::new();
        let combat = CombatIntent::default();
        let tp = TuneParams::default();
        let mut nav = nav_active();
        nav.pulses.push(ActionPulse::ReviveHoldX);

        let f0 = core.step(100, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f0.keys.contains(&(SCAN_X, true)));

        nav.pulses.clear();
        let f1200 = core.step(1200, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(!f1200.keys.contains(&(SCAN_X, false)));

        let f2300 = core.step(2300, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f2300.keys.contains(&(SCAN_X, false)));
    }

    #[test]
    fn weapon_swap_suppresses_fire_during_settle_window() {
        let mut core = InputArbiterCore::new();
        let nav = nav_active();
        let tp = TuneParams::default();
        let mut combat = CombatIntent {
            active: true,
            human_assist_only: false,
            aim_pt: None,
            fire: FireCommand::Hold,
            aim_glide: false,
            pulses: vec![ActionPulse::WeaponSwapF],
        };

        let f0 = core.step(0, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f0.keys.contains(&(SCAN_F, true)));
        assert!(f0.telemetry.swap_settling);
        assert!(!f0.telemetry.firing);
        assert_eq!(f0.lmb, None);

        combat.pulses.clear();
        let f40 = core.step(40, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(f40.keys.contains(&(SCAN_F, false)));
        assert!(f40.telemetry.swap_settling);
        assert!(!f40.telemetry.firing);

        let f450 = core.step(450, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
        assert!(!f450.telemetry.swap_settling);
        assert!(f450.telemetry.firing);
        assert_eq!(f450.lmb, Some(true));
    }

    #[test]
    fn semi_burst_and_charge_fire_tracks_run_without_sleep() {
        let tp = TuneParams::default();
        let nav = NavIntent::default();

        // Semi
        let mut core = InputArbiterCore::new();
        let semi = CombatIntent {
            active: true,
            fire: FireCommand::Semi { min_interval_ms: 100 },
            ..Default::default()
        };
        assert_eq!(core.step(0, 0.004, &nav, &semi, None, [0.0; 3], 1080.0, tp).lmb, Some(true));
        assert_eq!(core.step(24, 0.004, &nav, &semi, None, [0.0; 3], 1080.0, tp).lmb, Some(false));
        assert_eq!(core.step(96, 0.004, &nav, &semi, None, [0.0; 3], 1080.0, tp).lmb, None);
        assert_eq!(core.step(100, 0.004, &nav, &semi, None, [0.0; 3], 1080.0, tp).lmb, Some(true));

        // Burst (2 shots, 40ms gap)
        let mut core = InputArbiterCore::new();
        let burst = CombatIntent {
            active: true,
            fire: FireCommand::Burst { shots: 2, gap_ms: 40 },
            ..Default::default()
        };
        let mut presses = 0;
        for step_idx in 0..40 {
            let t = step_idx * 4;
            if core.step(t, 0.004, &nav, &burst, None, [0.0; 3], 1080.0, tp).lmb == Some(true) {
                presses += 1;
            }
        }
        assert_eq!(presses, 2, "expected 2 shots within first burst + cooldown");

        // Charge (120ms charge, 40ms release)
        let mut core = InputArbiterCore::new();
        let charge = CombatIntent {
            active: true,
            fire: FireCommand::Charge { charge_ms: 120, release_ms: 40 },
            ..Default::default()
        };
        assert_eq!(core.step(0, 0.004, &nav, &charge, None, [0.0; 3], 1080.0, tp).lmb, Some(true));
        assert_eq!(core.step(116, 0.004, &nav, &charge, None, [0.0; 3], 1080.0, tp).lmb, None);
        assert_eq!(core.step(120, 0.004, &nav, &charge, None, [0.0; 3], 1080.0, tp).lmb, Some(false));
        assert_eq!(core.step(160, 0.004, &nav, &charge, None, [0.0; 3], 1080.0, tp).lmb, Some(true));
    }

    #[test]
    fn human_assist_never_emits_wasd_rmb_r_f_or_e() {
        let mut core = InputArbiterCore::new();
        let tp = TuneParams::default();
        let nav = NavIntent {
            active: false,
            keys: [true, true, true, true, true],
            crouch_slide: true,
            aim_glide: true,
            pulses: vec![ActionPulse::BulletJump],
            ..Default::default()
        };
        let combat = CombatIntent {
            active: true,
            human_assist_only: true,
            aim_pt: None,
            fire: FireCommand::Off,
            aim_glide: true,
            pulses: vec![ActionPulse::ReloadR, ActionPulse::WeaponSwapF, ActionPulse::MeleeE],
        };

        for i in 0..25 {
            let f = core.step(i * 4, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
            assert!(f.keys.is_empty(), "HumanAssist must not emit any keyboard keys: {:?}", f.keys);
            assert_eq!(f.rmb, None, "HumanAssist must not touch RMB");
            assert_eq!(f.mouse_move, (0, 0), "no mouse move when aim_pt is None");
        }
    }

    #[test]
    fn three_tier_camera_priority_respects_75_rad_s2_accel_cap() {
        let mut core = InputArbiterCore::new();
        let tp = TuneParams::default();
        let m = cam_matrix(0.0);
        let eye = [0.0, 1.6, 0.0];
        let mut max_accel = 0.0f32;

        // 1. Navigation -> право (+45°)
        let mut nav = NavIntent {
            active: true,
            look_pt: Some([10.0, 1.6, 10.0]),
            critical_camera: false,
            ..Default::default()
        };
        let mut combat = CombatIntent::default();
        for i in 0..30 {
            let f = core.step(i * 4, 0.004, &nav, &combat, Some(&m), eye, 1080.0, tp);
            assert_eq!(f.telemetry.active_priority, CameraPriority::Navigation);
            max_accel = max_accel.max(f.telemetry.cam_accel);
        }

        // 2. Резкое переключение на CombatAim -> влево (-45°)
        combat.active = true;
        combat.aim_pt = Some([10.0, 2.6, -10.0]);
        for i in 30..60 {
            let f = core.step(i * 4, 0.004, &nav, &combat, Some(&m), eye, 1080.0, tp);
            assert_eq!(f.telemetry.active_priority, CameraPriority::CombatAim);
            max_accel = max_accel.max(f.telemetry.cam_accel);
        }

        // 3. Критический паркур перехватывает приоритет у CombatAim
        nav.critical_camera = true;
        nav.look_pt = Some([8.0, 6.0, 8.0]);
        for i in 60..90 {
            let f = core.step(i * 4, 0.004, &nav, &combat, Some(&m), eye, 1080.0, tp);
            assert_eq!(f.telemetry.active_priority, CameraPriority::CriticalParkour);
            max_accel = max_accel.max(f.telemetry.cam_accel);
        }

        assert!(
            max_accel <= 75.0 + 1e-3,
            "camera acceleration {max_accel:.2} rad/s^2 exceeded 75 rad/s^2 ceiling"
        );
    }

    #[test]
    fn release_all_releases_only_actually_pressed_keys() {
        let mut core = InputArbiterCore::new();
        let tp = TuneParams::default();

        // На пустом состоянии ничего не отпускаем.
        let empty = core.release_all();
        assert!(empty.is_empty());

        // Зажимаем W, Shift, Ctrl, RMB, LMB и X (Revive).
        let nav = NavIntent {
            active: true,
            keys: [true, false, false, false, true],
            crouch_slide: true,
            aim_glide: true,
            pulses: vec![ActionPulse::ReviveHoldX],
            ..Default::default()
        };
        let combat = CombatIntent {
            active: true,
            fire: FireCommand::Hold,
            ..Default::default()
        };
        let _ = core.step(0, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);

        let rel = core.release_all();
        assert!(rel.keys.contains(&(SCAN_W, false)));
        assert!(rel.keys.contains(&(SCAN_SHIFT, false)));
        assert!(rel.keys.contains(&(SCAN_CTRL, false)));
        assert!(rel.keys.contains(&(SCAN_X, false)));
        assert!(!rel.keys.iter().any(|&(s, _)| s == SCAN_A || s == SCAN_S || s == SCAN_D || s == SCAN_SPACE));
        assert_eq!(rel.rmb, Some(false));
        // LMB был подавлен из-за ReviveHoldX, поэтому release_all не должен слать лишний LEFTUP.
        assert_eq!(rel.lmb, None);

        // Повторный release_all пуст.
        assert!(core.release_all().is_empty());
    }

    #[test]
    fn void_sling_emits_full_timeline_and_suppresses_conflicting_pulses() {
        let mut core = InputArbiterCore::new();
        let tp = TuneParams::default();
        let mut emitted: Vec<(u64, u16, bool)> = Vec::new();

        for step_idx in 0..145 {
            let now_ms = step_idx * 4;
            let mut nav = NavIntent {
                active: true,
                keys: [true, false, false, false, true],
                crouch_slide: now_ms == 180,
                ..Default::default()
            };
            if now_ms == 0 {
                nav.pulses.push(ActionPulse::Transference5);
            } else if now_ms == 140 {
                nav.pulses.push(ActionPulse::SlingDash);
            } else if now_ms == 200 {
                // Конфликтующий BulletJump внутри 300 мс окна SlingDash должен быть подавлен.
                nav.pulses.push(ActionPulse::BulletJump);
            } else if now_ms == 520 {
                nav.pulses.push(ActionPulse::Transference5);
            }
            let combat = CombatIntent {
                active: true,
                fire: FireCommand::Hold,
                ..Default::default()
            };
            let f = core.step(now_ms, 0.004, &nav, &combat, None, [0.0; 3], 1080.0, tp);
            if now_ms < 100 || (140..400).contains(&now_ms) {
                assert_ne!(f.lmb, Some(true), "LMB must stay suppressed during Transference/SlingDash at {now_ms}ms");
            }
            for (scan, down) in f.keys {
                if scan == SCAN_5 || scan == SCAN_SPACE || scan == SCAN_CTRL {
                    emitted.push((now_ms, scan, down));
                }
            }
        }

        // Проверяем [5] out, Space jump + 175ms Space sling, [5] back, и ни одного Ctrl внутри SlingDash.
        assert!(!emitted.iter().any(|&(_, s, _)| s == SCAN_CTRL), "Ctrl/BJ must be suppressed: {emitted:?}");
        let fives: Vec<(u64, bool)> = emitted.iter().filter(|&&(_, s, _)| s == SCAN_5).map(|&(t, _, d)| (t, d)).collect();
        let spaces: Vec<(u64, bool)> = emitted.iter().filter(|&&(_, s, _)| s == SCAN_SPACE).map(|&(t, _, d)| (t, d)).collect();
        assert_eq!(fives.len(), 4, "expected 2 presses of [5], got {fives:?}");
        assert_eq!(fives[0], (0, true));
        assert_eq!(fives[1], (32, false));
        assert_eq!(fives[2], (520, true));
        assert_eq!(fives[3], (552, false));
        assert_eq!(spaces.len(), 4, "expected jump + sling Space holds, got {spaces:?}");
        assert!(spaces[3].0 - spaces[2].0 >= 172, "sling hold must be ~175ms: {spaces:?}");
    }
}

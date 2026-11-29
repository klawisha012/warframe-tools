//! Pure predictive combat decision core (Stage 3B).
//!
//! Zero Win32 calls, zero global state: deterministic & unit-/sim-testable.
//! Supports `HumanAssist` (strictly on-screen, passive assist) and `Autonomous`
//! (360° acquisition, velocity lead, Primary/Secondary profiles, reload/swap,
//! Aim Glide, AoE/Charge standoff, and close melee handoff).
#![allow(dead_code)]

use crate::aim::{offset_px, HEAD};
use crate::geometry::Geometry;
use crate::nav::Nav;
use crate::vitals::{WeaponSlot, WeaponState};
use crate::walk_core::angular_error_from_matrix;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const TRACK_MAX_SPEED_MPS: f32 = 35.0;
const TRACK_STALE_MS: u64 = 1500;
const TRACK_ALPHA: f32 = 0.65;
const TRACK_BETA: f32 = 0.35;
const MELEE_CLOSE_M: f32 = 2.6;
const CHARGE_STANDOFF_M: f32 = 6.0;
const FIRE_HYSTERESIS: f32 = 1.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatMode {
    HumanAssist,
    Autonomous,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FireMode {
    Auto,
    Semi { min_interval_ms: u64 },
    Burst { shots: u8, gap_ms: u64 },
    Beam,
    Charge { charge_ms: u64, release_ms: u64 },
    AoE { blast_radius_m: f32, safe_min_dist_m: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AimPoint {
    Head,
    CenterMass,
    FeetSurface,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeaponPreset {
    HitscanAuto,
    HitscanSemi,
    ProjectileAuto,
    AoELauncher,
    Beam,
    BowCharge,
}

impl WeaponPreset {
    pub fn profile(self) -> WeaponProfile {
        match self {
            Self::HitscanAuto => WeaponProfile {
                fire_mode: FireMode::Auto,
                projectile_speed: None,
                aim_point: AimPoint::Head,
                target_radius_m: 0.35,
            },
            Self::HitscanSemi => WeaponProfile {
                fire_mode: FireMode::Semi { min_interval_ms: 160 },
                projectile_speed: None,
                aim_point: AimPoint::Head,
                target_radius_m: 0.30,
            },
            Self::ProjectileAuto => WeaponProfile {
                fire_mode: FireMode::Auto,
                projectile_speed: Some(70.0),
                aim_point: AimPoint::CenterMass,
                target_radius_m: 0.45,
            },
            Self::AoELauncher => WeaponProfile {
                fire_mode: FireMode::AoE { blast_radius_m: 6.5, safe_min_dist_m: 7.5 },
                projectile_speed: Some(45.0),
                aim_point: AimPoint::FeetSurface,
                target_radius_m: 0.85,
            },
            Self::Beam => WeaponProfile {
                fire_mode: FireMode::Beam,
                projectile_speed: None,
                aim_point: AimPoint::Head,
                target_radius_m: 0.35,
            },
            Self::BowCharge => WeaponProfile {
                fire_mode: FireMode::Charge { charge_ms: 550, release_ms: 80 },
                projectile_speed: Some(85.0),
                aim_point: AimPoint::Head,
                target_radius_m: 0.35,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaponProfile {
    pub fire_mode: FireMode,
    pub projectile_speed: Option<f32>,
    pub aim_point: AimPoint,
    pub target_radius_m: f32,
}

impl Default for WeaponProfile {
    fn default() -> Self {
        WeaponPreset::HitscanAuto.profile()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadoutPolicy {
    pub primary: bool,
    pub secondary: bool,
    pub melee: bool,
}

impl Default for LoadoutPolicy {
    fn default() -> Self {
        Self {
            primary: true,
            secondary: true,
            melee: true,
        }
    }
}

impl LoadoutPolicy {
    pub fn is_allowed(self, slot: WeaponSlot) -> bool {
        match slot {
            WeaponSlot::Primary => self.primary,
            WeaponSlot::Secondary => self.secondary,
            WeaponSlot::Melee => self.melee,
            WeaponSlot::Unknown(_) => self.primary && self.secondary,
        }
    }

    pub fn any_allowed(self) -> bool {
        self.primary || self.secondary || self.melee
    }

    pub fn any_firearm_allowed(self) -> bool {
        self.primary || self.secondary
    }

    pub fn both_firearms_allowed(self) -> bool {
        self.primary && self.secondary
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CombatConfig {
    pub on: bool,
    pub autofire: bool,
    pub visible_only: bool,
    pub dist: f32,
    pub primary: WeaponProfile,
    pub secondary: WeaponProfile,
    #[serde(default)]
    pub loadout: LoadoutPolicy,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self {
            on: false,
            autofire: false,
            visible_only: true,
            dist: 25.0,
            primary: WeaponPreset::HitscanAuto.profile(),
            secondary: WeaponPreset::HitscanSemi.profile(),
            loadout: LoadoutPolicy::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemySample {
    pub id: i32,
    pub pos: [f32; 3],
    pub head: Option<[f32; 3]>,
    pub is_capture_target: bool,
    pub distance: f32,
}

pub use crate::walk_core::CombatMovementHint;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CombatFireAction {
    #[default]
    Off,
    Hold,
    Semi { min_interval_ms: u64 },
    Burst { shots: u8, gap_ms: u64 },
    Charge { charge_ms: u64, release_ms: u64 },
}

pub struct CombatTickInput<'a> {
    pub now_ms: u64,
    pub snapshot_age_s: f32,
    pub mode: CombatMode,
    pub cfg: CombatConfig,
    pub player: [f32; 3],
    pub player_vel: [f32; 3],
    pub grounded: bool,
    pub matrix: [f32; 16],
    pub win_size: [f32; 2],
    pub enemies: &'a [EnemySample],
    pub capture_target_active: bool,
    pub suppress_phase: bool,
    pub geom_sight: Option<&'a Geometry>,
    pub geom_coll: Option<&'a Geometry>,
    pub nav: Option<&'a Nav>,
    pub weapon_state: WeaponState,
    pub muzzle_clear_m: f32,
    pub swap_settling: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CombatTickOutput {
    pub aim_pt: Option<[f32; 3]>,
    pub fire: CombatFireAction,
    pub do_reload: bool,
    pub do_weapon_swap: bool,
    pub do_melee: bool,
    pub hint: CombatMovementHint,
    pub reject_reason: &'static str,
    pub active_slot_dry: bool,
}

#[derive(Clone, Copy, Debug)]
struct EnemyTrack {
    pos: [f32; 3],
    vel: [f32; 3],
    last_ms: u64,
}

pub struct CombatCore {
    tracks: HashMap<i32, EnemyTrack>,
    was_firing: bool,
    primary_dry: bool,
    secondary_dry: bool,
    last_gun_slot: WeaponSlot,
}

impl Default for CombatCore {
    fn default() -> Self {
        Self::new()
    }
}

impl CombatCore {
    pub fn new() -> Self {
        Self {
            tracks: HashMap::new(),
            was_firing: false,
            primary_dry: false,
            secondary_dry: false,
            last_gun_slot: WeaponSlot::Primary,
        }
    }

    pub fn reset(&mut self) {
        self.tracks.clear();
        self.was_firing = false;
        self.primary_dry = false;
        self.secondary_dry = false;
        self.last_gun_slot = WeaponSlot::Primary;
    }

    /// Alpha-beta velocity tracker per enemy ID (or nearest-neighbor `< 2.5 m` when `id <= 0`);
    /// discards teleport/ragdoll spikes `> 35 m/s`.
    pub fn update_tracks(&mut self, now_ms: u64, enemies: &[EnemySample]) {
        self.tracks.retain(|_, t| now_ms.saturating_sub(t.last_ms) <= TRACK_STALE_MS);
        let mut next_anon_id = self.tracks.keys().copied().filter(|&k| k < 0).min().unwrap_or(0) - 1;
        for e in enemies {
            let key = if e.id > 0 {
                e.id
            } else {
                self.tracks
                    .iter()
                    .filter(|(&k, t)| k < 0 && t.last_ms != now_ms && dist3(t.pos, e.pos) < 2.5)
                    .min_by(|a, b| dist3(a.1.pos, e.pos).total_cmp(&dist3(b.1.pos, e.pos)))
                    .map(|(&k, _)| k)
                    .unwrap_or_else(|| {
                        let k = next_anon_id;
                        next_anon_id -= 1;
                        k
                    })
            };
            if let Some(t) = self.tracks.get_mut(&key) {
                let dt_ms = now_ms.saturating_sub(t.last_ms);
                if dt_ms == 0 {
                    continue;
                }
                let dt = (dt_ms as f32) * 1e-3;
                let raw_v = [
                    (e.pos[0] - t.pos[0]) / dt,
                    (e.pos[1] - t.pos[1]) / dt,
                    (e.pos[2] - t.pos[2]) / dt,
                ];
                let speed = vec_len(raw_v);
                if !speed.is_finite() || speed > TRACK_MAX_SPEED_MPS {
                    t.pos = e.pos;
                    t.vel = [0.0; 3];
                } else {
                    for k in 0..3 {
                        let pred = t.pos[k] + t.vel[k] * dt;
                        let r = e.pos[k] - pred;
                        t.pos[k] = pred + r * TRACK_ALPHA;
                        t.vel[k] += (r / dt) * TRACK_BETA;
                    }
                    let vlen = vec_len(t.vel);
                    if vlen > TRACK_MAX_SPEED_MPS {
                        let s = TRACK_MAX_SPEED_MPS / vlen;
                        t.vel = [t.vel[0] * s, t.vel[1] * s, t.vel[2] * s];
                    }
                }
                t.last_ms = now_ms;
            } else {
                self.tracks.insert(
                    key,
                    EnemyTrack { pos: e.pos, vel: [0.0; 3], last_ms: now_ms },
                );
            }
        }
    }

    /// Returns tracked velocity for an enemy ID (or nearest anonymous track within `2.5 m` when `id <= 0`).
    pub fn tracked_vel_at(&self, id: i32, pos: [f32; 3]) -> [f32; 3] {
        if id > 0 {
            return self.tracks.get(&id).map_or([0.0; 3], |t| t.vel);
        }
        self.tracks
            .iter()
            .filter(|(&k, t)| k < 0 && dist3(t.pos, pos) < 2.5)
            .min_by(|a, b| dist3(a.1.pos, pos).total_cmp(&dist3(b.1.pos, pos)))
            .map_or([0.0; 3], |(_, t)| t.vel)
    }

    /// Returns tracked velocity for an enemy ID, if available.
    pub fn tracked_vel(&self, id: i32) -> [f32; 3] {
        self.tracks.get(&id).map_or([0.0; 3], |t| t.vel)
    }

    /// Predicts aim point compensating snapshot latency plus 2-iteration projectile flight time.
    pub fn predict_point(
        &self,
        id: i32,
        base_pt: [f32; 3],
        eye: [f32; 3],
        snapshot_age_s: f32,
        projectile_speed: Option<f32>,
    ) -> [f32; 3] {
        let vel = self.tracked_vel_at(id, base_pt);
        let age = snapshot_age_s.clamp(0.0, 0.25);
        let mut p = [
            base_pt[0] + vel[0] * age,
            base_pt[1] + vel[1] * age,
            base_pt[2] + vel[2] * age,
        ];
        if let Some(spd) = projectile_speed.filter(|&s| s > 1.0 && s.is_finite()) {
            for _ in 0..2 {
                let t_flight = (dist3(eye, p) / spd).min(1.5);
                let dt = age + t_flight;
                p = [
                    base_pt[0] + vel[0] * dt,
                    base_pt[1] + vel[1] * dt,
                    base_pt[2] + vel[2] * dt,
                ];
            }
        }
        p
    }

    pub fn tick(&mut self, inp: &CombatTickInput<'_>) -> CombatTickOutput {
        let mut out = CombatTickOutput::default();
        if !inp.cfg.on {
            self.was_firing = false;
            out.reject_reason = "off";
            return out;
        }
        let loadout = inp.cfg.loadout;
        if !loadout.any_allowed() {
            self.was_firing = false;
            out.reject_reason = "slot_blocked";
            return out;
        }

        self.update_tracks(inp.now_ms, inp.enemies);

        // Preserve last active gun slot across quick-melee [E] swings.
        let active_gun = match inp.weapon_state.active_slot {
            WeaponSlot::Primary => {
                self.last_gun_slot = WeaponSlot::Primary;
                WeaponSlot::Primary
            }
            WeaponSlot::Secondary => {
                self.last_gun_slot = WeaponSlot::Secondary;
                WeaponSlot::Secondary
            }
            WeaponSlot::Melee | WeaponSlot::Unknown(_) => self.last_gun_slot,
        };
        let profile = match active_gun {
            WeaponSlot::Secondary => inp.cfg.secondary,
            _ => inp.cfg.primary,
        };

        // Update dry-ammo flags from observed clip + reserve telemetry.
        let observed_dry =
            inp.weapon_state.ammo_in_clip == Some(0) && inp.weapon_state.reserve_ammo == Some(0);
        let observed_has_ammo = inp.weapon_state.ammo_in_clip.is_some_and(|a| a > 0)
            || inp.weapon_state.reserve_ammo.is_some_and(|r| r > 0);
        let cur_dry = match active_gun {
            WeaponSlot::Secondary => &mut self.secondary_dry,
            _ => &mut self.primary_dry,
        };
        if observed_dry {
            *cur_dry = true;
        } else if observed_has_ammo {
            *cur_dry = false;
        }
        let active_slot_dry = *cur_dry;
        let other_gun = match active_gun {
            WeaponSlot::Secondary => WeaponSlot::Primary,
            _ => WeaponSlot::Secondary,
        };
        let other_slot_dry = match active_gun {
            WeaponSlot::Secondary => self.primary_dry,
            _ => self.secondary_dry,
        };
        let both_dry = self.primary_dry && self.secondary_dry;
        out.active_slot_dry = active_slot_dry;

        // Emergency fallback: if all allowed firearms are completely dry, temporarily lift slot restrictions.
        let emergency_fallback = loadout.any_firearm_allowed()
            && (!loadout.primary || self.primary_dry)
            && (!loadout.secondary || self.secondary_dry);
        let active_firearm_allowed = loadout.is_allowed(active_gun) || emergency_fallback;
        let other_firearm_allowed = loadout.is_allowed(other_gun) || emergency_fallback;
        let melee_allowed = loadout.melee || emergency_fallback;
        let melee_only = !loadout.any_firearm_allowed() && loadout.melee;

        // Fail-closed when active slot is Unknown and firearms are partially blocked.
        if matches!(inp.weapon_state.active_slot, WeaponSlot::Unknown(_))
            && !loadout.both_firearms_allowed()
            && !melee_only
            && !emergency_fallback
        {
            self.was_firing = false;
            out.reject_reason = "slot_unknown";
            return out;
        }

        // Autonomous suppression during Evacuation / Capture [X] interaction.
        if inp.mode == CombatMode::Autonomous && inp.suppress_phase {
            self.was_firing = false;
            out.reject_reason = "phase_skip";
            return out;
        }

        // Autonomous reload / dry-swap / blocked-slot swap (never triggered in HumanAssist).
        if inp.mode == CombatMode::Autonomous && !inp.swap_settling && !melee_only {
            if !active_firearm_allowed && other_firearm_allowed {
                out.do_weapon_swap = true;
            } else if active_firearm_allowed
                && inp.weapon_state.ammo_in_clip == Some(0)
                && inp.weapon_state.reserve_ammo.is_some_and(|r| r > 0)
                && inp.weapon_state.clip_size.unwrap_or(2) > 1
            {
                out.do_reload = true;
            } else if active_slot_dry && !other_slot_dry && other_firearm_allowed {
                out.do_weapon_swap = true;
            }
        }

        if !active_firearm_allowed && !melee_only {
            self.was_firing = false;
            out.reject_reason = if out.do_weapon_swap { "slot_swap" } else { "slot_blocked" };
            return out;
        }

        // Capture transit: ignore regular mobs; engage Capture target up to 22m (both grounded & airborne)
        // so fleeing targets don't drag out 80s / 800m chases.
        let cap_only = inp.mode == CombatMode::Autonomous && inp.capture_target_active;
        let max_dist = if cap_only {
            inp.cfg.dist.max(22.0).min(24.0)
        } else {
            inp.cfg.dist
        };
        if cap_only {
            let cap_in_range = inp
                .enemies
                .iter()
                .any(|e| e.is_capture_target && e.distance <= max_dist);
            if !cap_in_range {
                self.was_firing = false;
                out.reject_reason = "far_cap";
                return out;
            }
        }

        let eye = [inp.player[0], inp.player[1] + HEAD, inp.player[2]];
        let mut fail_reason: &'static str = "no_enemy";
        let mut best: Option<(&EnemySample, [f32; 3])> = None;

        for e in inp.enemies {
            if cap_only && !e.is_capture_target {
                continue;
            }
            if e.distance > max_dist {
                continue;
            }

            let base_pt = aim_base_point(e, profile.aim_point);
            let pred_pt = self.predict_point(
                e.id,
                base_pt,
                eye,
                inp.snapshot_age_s,
                profile.projectile_speed,
            );

            // HumanAssist is strictly bounded to on-screen enemies; Autonomous acquires 360°.
            if inp.mode == CombatMode::HumanAssist {
                let Some(off) = offset_px(&inp.matrix, pred_pt, inp.win_size) else {
                    if fail_reason == "no_enemy" {
                        fail_reason = "behind_cam";
                    }
                    continue;
                };
                if off[0].abs() > inp.win_size[0] * 0.5 || off[1].abs() > inp.win_size[1] * 0.5 {
                    if matches!(fail_reason, "no_enemy" | "behind_cam") {
                        fail_reason = "off_screen";
                    }
                    continue;
                }
            }

            if inp.cfg.visible_only && !los_clear(inp.geom_sight, inp.nav, eye, pred_pt) {
                if fail_reason != "muzzle_blocked" {
                    fail_reason = "los_blocked";
                }
                continue;
            }
            if !muzzle_clear(
                inp.geom_coll,
                eye,
                pred_pt,
                inp.muzzle_clear_m,
                matches!(profile.fire_mode, FireMode::AoE { .. }),
            ) {
                fail_reason = "muzzle_blocked";
                continue;
            }

            if best.is_none_or(|(b, _)| e.distance < b.distance) {
                best = Some((e, pred_pt));
            }
        }

        let Some((target, aim_pt)) = best else {
            self.was_firing = false;
            out.reject_reason = fail_reason;
            return out;
        };

        out.aim_pt = Some(aim_pt);
        out.reject_reason = "";

        let dist = dist3(eye, aim_pt).max(0.1);
        let ang_err = angular_error_from_matrix(&inp.matrix, eye, aim_pt)
            .map(|(ey, ep)| ey.hypot(ep))
            .unwrap_or(f32::INFINITY);
        let base_gate = (profile.target_radius_m.max(0.05) / dist).atan().clamp(0.015, 0.14);
        let gate = if self.was_firing { base_gate * FIRE_HYSTERESIS } else { base_gate };
        let aligned = ang_err <= gate;

        let is_aoe = matches!(profile.fire_mode, FireMode::AoE { .. });
        let aoe_safe = match profile.fire_mode {
            FireMode::AoE { safe_min_dist_m, .. } => target.distance >= safe_min_dist_m,
            _ => true,
        };

        if inp.mode == CombatMode::Autonomous {
            if !inp.grounded && !melee_only && target.distance <= 18.0 {
                out.hint.want_aim_glide = true;
            }
            if (both_dry || melee_only) && melee_allowed {
                out.hint.close_melee_target = Some(target.pos);
            }
            if target.distance < MELEE_CLOSE_M && melee_allowed && (!is_aoe || both_dry || melee_only) {
                out.do_melee = true;
            }
            if !both_dry && !melee_only {
                match profile.fire_mode {
                    FireMode::AoE { safe_min_dist_m, .. } if safe_min_dist_m > 0.0 => {
                        out.hint.hold_standoff_from = Some((target.pos, safe_min_dist_m));
                    }
                    FireMode::Charge { .. } => {
                        out.hint.hold_standoff_from = Some((target.pos, CHARGE_STANDOFF_M));
                    }
                    _ => {}
                }
            }
        }

        let can_fire = inp.cfg.autofire
            && active_firearm_allowed
            && !melee_only
            && aligned
            && aoe_safe
            && !out.do_melee
            && !out.do_reload
            && !out.do_weapon_swap
            && !inp.swap_settling
            && !(inp.mode == CombatMode::Autonomous && both_dry);

        if can_fire {
            out.fire = fire_action_for(profile.fire_mode);
            self.was_firing = true;
            out.hint.engaged_firing = true;
        } else {
            out.fire = CombatFireAction::Off;
            self.was_firing = false;
        }

        out
    }
}

fn fire_action_for(mode: FireMode) -> CombatFireAction {
    match mode {
        FireMode::Auto | FireMode::Beam => CombatFireAction::Hold,
        FireMode::AoE { .. } => CombatFireAction::Semi { min_interval_ms: 180 },
        FireMode::Semi { min_interval_ms } => CombatFireAction::Semi { min_interval_ms },
        FireMode::Burst { shots, gap_ms } => CombatFireAction::Burst { shots, gap_ms },
        FireMode::Charge { charge_ms, release_ms } => {
            CombatFireAction::Charge { charge_ms, release_ms }
        }
    }
}

fn aim_base_point(e: &EnemySample, aim_point: AimPoint) -> [f32; 3] {
    match aim_point {
        AimPoint::Head => e.head.unwrap_or([e.pos[0], e.pos[1] + HEAD, e.pos[2]]),
        AimPoint::CenterMass => [e.pos[0], e.pos[1] + 0.95, e.pos[2]],
        AimPoint::FeetSurface => [e.pos[0], e.pos[1] + 0.15, e.pos[2]],
    }
}

fn los_clear(geom_sight: Option<&Geometry>, nav: Option<&Nav>, eye: [f32; 3], target: [f32; 3]) -> bool {
    match (geom_sight, nav) {
        (Some(g), _) => !g.blocked(eye, target),
        (None, Some(nv)) => nv.visible(eye, target),
        _ => true,
    }
}

fn muzzle_clear(
    coll: Option<&Geometry>,
    eye: [f32; 3],
    target: [f32; 3],
    muzzle_clear_m: f32,
    wide_aoe_rays: bool,
) -> bool {
    let Some(c) = coll else {
        return true;
    };
    let (dx, dy, dz) = (target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]);
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist < 0.8 {
        return true;
    }
    let max_clear = if wide_aoe_rays { muzzle_clear_m.clamp(0.5, 25.0) } else { 1.2 };
    let check_d = (dist - 0.5).clamp(0.5, max_clear);
    let k = check_d / dist;
    let end_c = [eye[0] + dx * k, eye[1] + dy * k, eye[2] + dz * k];
    if c.blocked(eye, end_c) {
        return false;
    }
    if wide_aoe_rays {
        let hlen = dx.hypot(dz);
        if hlen > 0.2 {
            let (rx, rz) = (dz / hlen * 0.45, -dx / hlen * 0.45);
            let muzzle_r = [eye[0] + rx, eye[1] - 0.15, eye[2] + rz];
            let muzzle_l = [eye[0] - rx * 0.6, eye[1] - 0.15, eye[2] - rz * 0.6];
            if c.blocked(muzzle_r, end_c) || c.blocked(muzzle_l, end_c) {
                return false;
            }
        }
    }
    true
}

fn vec_len(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    vec_len([a[0] - b[0], a[1] - b[1], a[2] - b[2]])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simple forward-looking (+Z) perspective matrix compatible with `offset_px` and `angular_error_from_matrix`.
    /// Row-vector layout: clip[k] = x*m[k] + y*m[4+k] + z*m[8+k] + m[12+k].
    /// Camera at `eye`, looking along +Z (`right = +X`, `up = +Y`, `fwd = +Z`).
    fn look_plus_z_matrix(eye: [f32; 3]) -> [f32; 16] {
        // clip.x = (x - eye.x) * 1.0
        // clip.y = (y - eye.y) * 1.0
        // clip.z = (z - eye.z) * 1.0
        // clip.w = (z - eye.z) * 1.0
        [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 1.0,
            -eye[0], -eye[1], -eye[2], -eye[2],
        ]
    }

    fn base_cfg() -> CombatConfig {
        CombatConfig {
            on: true,
            autofire: true,
            visible_only: true,
            dist: 30.0,
            primary: WeaponPreset::HitscanAuto.profile(),
            secondary: WeaponPreset::HitscanSemi.profile(),
            loadout: LoadoutPolicy::default(),
        }
    }

    fn make_input<'a>(
        mode: CombatMode,
        cfg: CombatConfig,
        enemies: &'a [EnemySample],
    ) -> CombatTickInput<'a> {
        let player = [0.0, 0.0, 0.0];
        let eye = [0.0, HEAD, 0.0];
        CombatTickInput {
            now_ms: 1000,
            snapshot_age_s: 0.0,
            mode,
            cfg,
            player,
            player_vel: [0.0; 3],
            grounded: true,
            matrix: look_plus_z_matrix(eye),
            win_size: [1920.0, 1080.0],
            enemies,
            capture_target_active: false,
            suppress_phase: false,
            geom_sight: None,
            geom_coll: None,
            nav: None,
            weapon_state: WeaponState {
                active_slot: WeaponSlot::Primary,
                clip_size: Some(30),
                ammo_in_clip: Some(25),
                reserve_ammo: Some(120),
            },
            muzzle_clear_m: 6.0,
            swap_settling: false,
        }
    }

    #[test]
    fn human_assist_rejects_behind_and_never_triggers_autonomous_actions() {
        let mut core = CombatCore::new();
        // Enemy behind camera (-Z).
        let behind = [EnemySample {
            id: 1,
            pos: [0.0, 0.0, -8.0],
            head: Some([0.0, HEAD, -8.0]),
            is_capture_target: false,
            distance: 8.0,
        }];
        let mut inp = make_input(CombatMode::HumanAssist, base_cfg(), &behind);
        inp.grounded = false;
        inp.weapon_state.ammo_in_clip = Some(0);
        inp.weapon_state.reserve_ammo = Some(60);
        let out = core.tick(&inp);
        assert_eq!(out.aim_pt, None);
        assert_eq!(out.reject_reason, "behind_cam");
        assert!(!out.hint.want_aim_glide);
        assert!(!out.do_reload);
        assert!(!out.do_weapon_swap);
        assert!(!out.do_melee);
        assert_eq!(out.hint.hold_standoff_from, None);

        // Close on-screen enemy in HumanAssist: aims & fires, still no melee/reload/aim_glide.
        let close = [EnemySample {
            id: 2,
            pos: [0.0, 0.0, 2.0],
            head: Some([0.0, HEAD, 2.0]),
            is_capture_target: false,
            distance: 2.0,
        }];
        let mut inp2 = make_input(CombatMode::HumanAssist, base_cfg(), &close);
        inp2.grounded = false;
        inp2.weapon_state.ammo_in_clip = Some(0);
        inp2.weapon_state.reserve_ammo = Some(0);
        let out2 = core.tick(&inp2);
        assert!(out2.aim_pt.is_some());
        assert_eq!(out2.fire, CombatFireAction::Hold);
        assert!(!out2.do_melee);
        assert!(!out2.do_reload);
        assert!(!out2.do_weapon_swap);
        assert!(!out2.hint.want_aim_glide);
    }

    #[test]
    fn autonomous_acquires_360_behind_camera_and_requests_aim_glide() {
        let mut core = CombatCore::new();
        let behind = [EnemySample {
            id: 10,
            pos: [0.0, 0.0, -10.0],
            head: Some([0.0, HEAD, -10.0]),
            is_capture_target: false,
            distance: 10.0,
        }];
        let mut inp = make_input(CombatMode::Autonomous, base_cfg(), &behind);
        inp.grounded = false;
        let out = core.tick(&inp);
        assert_eq!(out.aim_pt, Some([0.0, HEAD, -10.0]));
        assert_eq!(out.reject_reason, "");
        assert!(out.hint.want_aim_glide, "airborne lock should request Aim Glide");
        assert_eq!(out.fire, CombatFireAction::Off, "facing away must not fire yet");
    }

    #[test]
    fn velocity_tracker_predicts_projectile_lead_and_discards_teleports() {
        let mut core = CombatCore::new();
        // Moving +10 m/s along +X across 4 snapshots (50 ms apart).
        for step in 0..4 {
            let t = 1000 + step * 50;
            let x = step as f32 * 0.5;
            let e = [EnemySample {
                id: 7,
                pos: [x, 0.0, 20.0],
                head: Some([x, HEAD, 20.0]),
                is_capture_target: false,
                distance: 20.0,
            }];
            core.update_tracks(t, &e);
        }
        let v = core.tracked_vel(7);
        assert!(v[0] > 7.0 && v[0] < 12.0, "expected ~10 m/s X velocity, got {:?}", v);

        let eye = [0.0, HEAD, 0.0];
        let base = [1.5, HEAD, 20.0];
        let pred = core.predict_point(7, base, eye, 0.05, Some(50.0));
        // Flight time ~0.4s + 0.05s age = ~0.45s -> lead > 3.0 m ahead of base.
        assert!(pred[0] > base[0] + 3.0, "expected positive X lead, got {:?}", pred);

        // Teleport spike (> 35 m/s) must reset velocity to 0.
        let tp = [EnemySample {
            id: 7,
            pos: [50.0, 0.0, 20.0],
            head: Some([50.0, HEAD, 20.0]),
            is_capture_target: false,
            distance: 54.0,
        }];
        core.update_tracks(1200, &tp);
        assert_eq!(core.tracked_vel(7), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn autonomous_suppresses_phase_and_capture_transit_far_cap() {
        let mut core = CombatCore::new();
        let enemies = [
            EnemySample {
                id: 1,
                pos: [0.0, 0.0, 5.0],
                head: Some([0.0, HEAD, 5.0]),
                is_capture_target: false,
                distance: 5.0,
            },
            EnemySample {
                id: 2,
                pos: [0.0, 0.0, 15.0],
                head: Some([0.0, HEAD, 15.0]),
                is_capture_target: true,
                distance: 15.0,
            },
        ];

        // Evacuation / Capture [X] suppresses shooting.
        let mut inp_sup = make_input(CombatMode::Autonomous, base_cfg(), &enemies);
        inp_sup.suppress_phase = true;
        let out_sup = core.tick(&inp_sup);
        assert_eq!(out_sup.reject_reason, "phase_skip");
        assert_eq!(out_sup.aim_pt, None);

        // Capture transit: target beyond 22m -> far_cap (ignores hallway mob at 5m).
        let far_enemies = [
            enemies[0],
            EnemySample { id: 2, pos: [0.0, 0.0, 26.0], head: Some([0.0, HEAD, 26.0]), is_capture_target: true, distance: 26.0 },
        ];
        let mut inp_far = make_input(CombatMode::Autonomous, base_cfg(), &far_enemies);
        inp_far.capture_target_active = true;
        inp_far.grounded = true;
        let out_far = core.tick(&inp_far);
        assert_eq!(out_far.reject_reason, "far_cap");
        assert_eq!(out_far.aim_pt, None);

        // Grounded & airborne Capture transit: target at 15m <= 22m -> engages Capture target only.
        let mut inp_g = make_input(CombatMode::Autonomous, base_cfg(), &enemies);
        inp_g.capture_target_active = true;
        inp_g.grounded = true;
        let out_g = core.tick(&inp_g);
        assert_eq!(out_g.reject_reason, "");
        assert_eq!(out_g.aim_pt, Some([0.0, HEAD, 15.0]));

        let mut inp_air = make_input(CombatMode::Autonomous, base_cfg(), &enemies);
        inp_air.capture_target_active = true;
        inp_air.grounded = false;
        let out_air = core.tick(&inp_air);
        assert_eq!(out_air.reject_reason, "");
        assert_eq!(out_air.aim_pt, Some([0.0, HEAD, 15.0]));
    }

    #[test]
    fn reload_weapon_swap_and_both_dry_melee_fallback() {
        let mut core = CombatCore::new();
        let enemy = [EnemySample {
            id: 3,
            pos: [0.0, 0.0, 8.0],
            head: Some([0.0, HEAD, 8.0]),
            is_capture_target: false,
            distance: 8.0,
        }];

        // Empty clip with reserve > 0 and clip_size > 1 -> reload.
        let mut inp = make_input(CombatMode::Autonomous, base_cfg(), &enemy);
        inp.weapon_state = WeaponState {
            active_slot: WeaponSlot::Primary,
            clip_size: Some(30),
            ammo_in_clip: Some(0),
            reserve_ammo: Some(90),
        };
        let out_r = core.tick(&inp);
        assert!(out_r.do_reload);
        assert!(!out_r.do_weapon_swap);
        assert_eq!(out_r.fire, CombatFireAction::Off);

        // 1-shot bow (clip_size == 1) must NOT trigger [R] spam.
        inp.weapon_state.clip_size = Some(1);
        let out_bow = core.tick(&inp);
        assert!(!out_bow.do_reload);

        // Primary completely dry -> swap to Secondary.
        inp.weapon_state = WeaponState {
            active_slot: WeaponSlot::Primary,
            clip_size: Some(30),
            ammo_in_clip: Some(0),
            reserve_ammo: Some(0),
        };
        let out_swap = core.tick(&inp);
        assert!(out_swap.active_slot_dry);
        assert!(out_swap.do_weapon_swap);
        assert!(!out_swap.do_reload);

        // Secondary also dry -> both dry -> melee-only closing, no swap loop.
        inp.weapon_state.active_slot = WeaponSlot::Secondary;
        let out_both = core.tick(&inp);
        assert!(!out_both.do_weapon_swap);
        assert_eq!(out_both.hint.close_melee_target, Some(enemy[0].pos));
        assert_eq!(out_both.fire, CombatFireAction::Off);
    }

    #[test]
    fn aoe_standoff_blocks_self_blast_and_standard_weapon_melees_close() {
        let mut core = CombatCore::new();
        let close = [EnemySample {
            id: 9,
            pos: [0.0, 0.0, 2.0],
            head: Some([0.0, HEAD, 2.0]),
            is_capture_target: false,
            distance: 2.0,
        }];

        // AoE launcher at 2.0m (< safe_min_dist_m 7.5m): holds standoff, suppresses LMB, does not melee.
        let mut cfg_aoe = base_cfg();
        cfg_aoe.primary = WeaponPreset::AoELauncher.profile();
        let inp_aoe = make_input(CombatMode::Autonomous, cfg_aoe, &close);
        let out_aoe = core.tick(&inp_aoe);
        assert_eq!(out_aoe.fire, CombatFireAction::Off);
        assert!(!out_aoe.do_melee);
        assert_eq!(out_aoe.hint.hold_standoff_from, Some((close[0].pos, 7.5)));

        // Standard weapon at 2.0m (< 2.6m): triggers melee and suppresses LMB.
        let inp_std = make_input(CombatMode::Autonomous, base_cfg(), &close);
        let out_std = core.tick(&inp_std);
        assert!(out_std.do_melee);
        assert_eq!(out_std.fire, CombatFireAction::Off);
    }

    #[test]
    fn distance_scaled_angular_gate_uses_hysteresis() {
        let mut core = CombatCore::new();
        // Enemy at 10 m, target_radius_m = 0.35 -> base_gate = atan(0.035) ≈ 0.035 rad (~0.35 m offset).
        let on_center = [EnemySample {
            id: 4,
            pos: [0.0, 0.0, 10.0],
            head: Some([0.0, HEAD, 10.0]),
            is_capture_target: false,
            distance: 10.0,
        }];
        let out1 = core.tick(&make_input(CombatMode::Autonomous, base_cfg(), &on_center));
        assert_eq!(out1.fire, CombatFireAction::Hold);

        // Shift 0.42 m off-axis -> ~0.042 rad: > 0.035 rad (base) but <= 0.0472 rad (1.35x hysteresis).
        let shifted = [EnemySample {
            id: 4,
            pos: [0.42, 0.0, 10.0],
            head: Some([0.42, HEAD, 10.0]),
            is_capture_target: false,
            distance: 10.0,
        }];
        let mut inp_s = make_input(CombatMode::Autonomous, base_cfg(), &shifted);
        inp_s.now_ms = 1000; // same timestamp -> no velocity jump
        let out2 = core.tick(&inp_s);
        assert_eq!(out2.fire, CombatFireAction::Hold, "hysteresis should keep firing");

        // Fresh core (not previously firing) must NOT fire at 0.042 rad.
        let mut fresh = CombatCore::new();
        let out3 = fresh.tick(&inp_s);
        assert_eq!(out3.fire, CombatFireAction::Off);
    }

    #[test]
    fn loadout_policy_blocks_swaps_fail_closes_and_triggers_emergency_fallback() {
        let enemy = [EnemySample {
            id: 7,
            pos: [0.0, 0.0, 2.0],
            head: Some([0.0, HEAD, 2.0]),
            is_capture_target: false,
            distance: 2.0,
        }];

        // 1. All slots blocked -> no fire, no swap, no melee.
        let mut core = CombatCore::new();
        let mut cfg = base_cfg();
        cfg.loadout = LoadoutPolicy { primary: false, secondary: false, melee: false };
        let out = core.tick(&make_input(CombatMode::Autonomous, cfg, &enemy));
        assert_eq!(out.reject_reason, "slot_blocked");
        assert_eq!(out.fire, CombatFireAction::Off);
        assert!(!out.do_weapon_swap && !out.do_melee);

        // 2. Primary blocked, Secondary allowed, holding Primary -> Autonomous swaps via [F], HumanAssist does not.
        let mut cfg = base_cfg();
        cfg.loadout = LoadoutPolicy { primary: false, secondary: true, melee: false };
        let out_auto = core.tick(&make_input(CombatMode::Autonomous, cfg, &enemy));
        assert!(out_auto.do_weapon_swap);
        assert_eq!(out_auto.fire, CombatFireAction::Off);
        assert!(!out_auto.do_melee);
        let out_human = core.tick(&make_input(CombatMode::HumanAssist, cfg, &enemy));
        assert!(!out_human.do_weapon_swap);
        assert_eq!(out_human.reject_reason, "slot_blocked");

        // 3. Unknown active slot with partial firearm block -> fail-closed.
        let mut inp_unk = make_input(CombatMode::Autonomous, cfg, &enemy);
        inp_unk.weapon_state.active_slot = WeaponSlot::Unknown(9);
        let out_unk = core.tick(&inp_unk);
        assert_eq!(out_unk.reject_reason, "slot_unknown");
        assert_eq!(out_unk.fire, CombatFireAction::Off);
        assert!(!out_unk.do_weapon_swap);

        // 4. Secondary-only (Primary & Melee blocked), holding Secondary, runs dry -> emergency fallback swaps.
        let mut core_dry = CombatCore::new();
        let mut inp_dry = make_input(CombatMode::Autonomous, cfg, &enemy);
        inp_dry.weapon_state = WeaponState {
            active_slot: WeaponSlot::Secondary,
            clip_size: Some(10),
            ammo_in_clip: Some(0),
            reserve_ammo: Some(0),
        };
        let out_dry = core_dry.tick(&inp_dry);
        assert!(out_dry.do_weapon_swap, "emergency fallback should allow swap when allowed firearm is dry");
    }
}

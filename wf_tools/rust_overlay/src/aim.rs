//! Тонкий адаптер боевого модуля (100 Гц): связывает снимки мира, чистое ядро `combat_core::CombatCore`
//! и единый 250 Гц арбитр ввода/камеры `input_arbiter`. Не вызывает `SendInput` и `thread::sleep`.

use crate::combat_core::{
    CombatConfig, CombatCore, CombatFireAction, CombatMode, CombatTickInput, EnemySample,
    LoadoutPolicy, WeaponPreset,
};
use crate::input_arbiter::{ActionPulse, CombatIntent, FireCommand};
use crate::walk_core::CombatMovementHint;
use crate::Shared;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Aim {
    pub on: bool,
    pub autofire: bool,
    pub dist: f32,
    pub gain: f32,
    pub key: u32,
    pub visible_only: bool,
    pub primary_preset: WeaponPreset,
    pub secondary_preset: WeaponPreset,
    pub loadout: LoadoutPolicy,
}

pub static AIM: Mutex<Aim> = Mutex::new(Aim {
    on: false,
    autofire: false,
    dist: 20.0,
    gain: 0.3,
    key: 0x76, // F7
    visible_only: true,
    primary_preset: WeaponPreset::HitscanSemi,
    secondary_preset: WeaponPreset::HitscanSemi,
    loadout: LoadoutPolicy { primary: true, secondary: true, melee: true },
});

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct SavedLoadout {
    loadout: LoadoutPolicy,
    primary_preset: WeaponPreset,
    secondary_preset: WeaponPreset,
}

impl Default for SavedLoadout {
    fn default() -> Self {
        Self {
            loadout: LoadoutPolicy::default(),
            primary_preset: WeaponPreset::HitscanSemi,
            secondary_preset: WeaponPreset::HitscanSemi,
        }
    }
}

fn loadout_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("warframe-overlay").join("loadout.json"))
}

pub fn load_loadout() {
    let Some(p) = loadout_path() else { return; };
    let Ok(raw) = std::fs::read_to_string(p) else { return; };
    if let Ok(saved) = serde_json::from_str::<SavedLoadout>(&raw) {
        let mut a = AIM.lock().unwrap();
        a.loadout = saved.loadout;
        a.primary_preset = saved.primary_preset;
        a.secondary_preset = saved.secondary_preset;
    }
}

pub fn save_loadout() {
    let Some(p) = loadout_path() else { return; };
    let saved = {
        let a = AIM.lock().unwrap();
        SavedLoadout {
            loadout: a.loadout,
            primary_preset: a.primary_preset,
            secondary_preset: a.secondary_preset,
        }
    };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(&saved) {
        let _ = std::fs::write(p, json);
    }
}

/// Биты маски запросов PhysX (word0), с которыми форма участвует в проверке видимости.
pub const VIEW_BITS: u32 = 0x22;

/// Закрывает ли форма обзор: статическая, участвует в запросах сцены, не триггер, в маске есть VIEW_BITS.
pub fn blocks_view(s: &crate::geometry::ShapeInfo) -> bool {
    use crate::geometry::{FLAG_SCENE_QUERY, FLAG_TRIGGER};
    !s.dynamic && s.flags & FLAG_SCENE_QUERY != 0 && s.flags & FLAG_TRIGGER == 0 && s.query[0] & VIEW_BITS != 0
}

/// Высота головы над ступнями: глаза игрока и запасная точка врага.
pub const HEAD: f32 = 1.6;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
}

/// Первая нажатая клавиша (без мыши) — для назначения хоткея в GUI.
pub fn pressed_key() -> Option<u32> {
    (0x08..0xFF).find(|&k| unsafe { GetAsyncKeyState(k as i32) } < 0)
}

pub fn key_name(k: u32) -> String {
    match k {
        0 => "нет".into(),
        0x70..=0x87 => format!("F{}", k - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => (k as u8 as char).to_string(),
        _ => format!("0x{k:02X}"),
    }
}

pub fn foreground_pid() -> u32 {
    let mut p = 0;
    unsafe {
        if GetWindowThreadProcessId(GetForegroundWindow(), &mut p) != 0 { p } else { 0 }
    }
}

pub fn game_focused(pid: u32) -> bool {
    foreground_pid() == pid
}

static REJECT_REASON: RwLock<&'static str> = RwLock::new("");
static LATEST_HINT: RwLock<CombatMovementHint> = RwLock::new(CombatMovementHint {
    want_aim_glide: false,
    hold_standoff_from: None,
    close_melee_target: None,
    engaged_firing: false,
});

pub fn reject_reason() -> &'static str {
    *REJECT_REASON.read().unwrap()
}

fn set_reject(reason: &'static str) {
    *REJECT_REASON.write().unwrap() = reason;
}

pub fn latest_movement_hint() -> CombatMovementHint {
    *LATEST_HINT.read().unwrap()
}

/// Отпускает все боевые намерения и аппаратные кнопки через единый `input_arbiter`.
pub fn release_all() {
    *LATEST_HINT.write().unwrap() = CombatMovementHint::default();
    crate::input_arbiter::publish_combat(CombatIntent::default());
    crate::input_arbiter::release_all_hardware();
}

/// Смещение точки от центра окна в пикселях (x вправо, y вниз); None, если точка позади камеры.
pub fn offset_px(m: &[f32; 16], p: [f32; 3], size: [f32; 2]) -> Option<[f32; 2]> {
    let clip = |k: usize| p[0] * m[k] + p[1] * m[4 + k] + p[2] * m[8 + k] + m[12 + k];
    let w = clip(3);
    if !w.is_finite() || w <= 0.01 {
        return None;
    }
    let (x, y) = (clip(0) / w, clip(1) / w);
    (x.is_finite() && y.is_finite()).then(|| [x * size[0] / 2.0, -y * size[1] / 2.0])
}

fn map_fire_action(a: CombatFireAction) -> FireCommand {
    match a {
        CombatFireAction::Off => FireCommand::Off,
        CombatFireAction::Hold => FireCommand::Hold,
        CombatFireAction::Semi { min_interval_ms } => FireCommand::Semi { min_interval_ms },
        CombatFireAction::Burst { shots, gap_ms } => FireCommand::Burst { shots, gap_ms },
        CombatFireAction::Charge { charge_ms, release_ms } => FireCommand::Charge { charge_ms, release_ms },
    }
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    load_loadout();
    std::thread::spawn(move || {
        let boot = Instant::now();
        let mut core = CombatCore::new();
        let (mut last_key, mut was_down) = (0, false);
        loop {
            std::thread::sleep(Duration::from_millis(10));
            let now_ms = boot.elapsed().as_millis() as u64;
            let cfg = {
                let mut g = AIM.lock().unwrap();
                let down = g.key != 0 && unsafe { GetAsyncKeyState(g.key as i32) } < 0;
                if g.key == last_key && down && !was_down {
                    g.on = !g.on;
                }
                (last_key, was_down) = (g.key, down);
                *g
            };
            let clear_combat = |reason: &'static str| {
                set_reject(reason);
                *LATEST_HINT.write().unwrap() = CombatMovementHint::default();
                crate::input_arbiter::publish_combat(CombatIntent::default());
            };
            if !cfg.on {
                clear_combat("off");
                continue;
            }
            let Some(snap) = shared.read().unwrap().snapshot.clone() else {
                clear_combat("no_snap");
                continue;
            };
            if snap.hidden || snap.updated.elapsed() > Duration::from_secs(1) || !game_focused(snap.pid) {
                clear_combat("unfocused");
                continue;
            }

            let matrix = crate::LIVE.read().unwrap().unwrap_or(snap.matrix);
            let player = crate::LIVE_PLAYER.read().unwrap().unwrap_or(snap.player);
            let size = [snap.rect[2] as f32, snap.rect[3] as f32];
            let walking = crate::walk::active();
            let mode = if walking { CombatMode::Autonomous } else { CombatMode::HumanAssist };
            let walk_tel = crate::walk::telemetry();
            let arb_tel = crate::input_arbiter::telemetry();
            let weapon_state = *crate::LIVE_WEAPON.read().unwrap();
            let route_label = crate::router::ROUTE.read().unwrap().as_ref().and_then(|r| r.label);
            let suppress_phase = walking
                && matches!(
                    route_label,
                    Some("Эвакуация" | "Захват: эвакуация" | "Зачистка: эвакуация" | "Захват: захватить [X]")
                );

            let cap_marker = walking
                .then(|| snap.objects.iter().find(|o| o.kind == "CaptureTargetObjectiveMarker"))
                .flatten();

            let mut enemies = Vec::with_capacity(32);
            if let Some(cm) = cap_marker {
                // Связываем маркер захвата с ближайшим NPC-врагом в радиусе 4.5 м (как в H3.1b).
                let matched = snap
                    .objects
                    .iter()
                    .filter(|o| o.categories.iter().any(|c| c == "enemies"))
                    .filter(|o| {
                        ((o.pos[0] - cm.pos[0]).powi(2)
                            + (o.pos[1] - cm.pos[1]).powi(2)
                            + (o.pos[2] - cm.pos[2]).powi(2))
                        .sqrt()
                            < 4.5
                    })
                    .min_by(|a, b| {
                        let da = (a.pos[0] - cm.pos[0]).hypot(a.pos[2] - cm.pos[2]);
                        let db = (b.pos[0] - cm.pos[0]).hypot(b.pos[2] - cm.pos[2]);
                        da.total_cmp(&db)
                    });
                let pos = matched.map_or(cm.pos, |o| o.pos);
                let head = matched.map(|o| [o.pos[0], o.pos[1] + 0.90, o.pos[2]]).or(Some([cm.pos[0], cm.pos[1] + 0.3, cm.pos[2]]));
                let dist = ((pos[0] - player[0]).powi(2) + (pos[1] - player[1]).powi(2) + (pos[2] - player[2]).powi(2)).sqrt();
                enemies.push(EnemySample {
                    id: 1,
                    pos,
                    head,
                    is_capture_target: true,
                    distance: dist,
                });
            }
            for o in snap
                .objects
                .iter()
                .filter(|o| o.categories.iter().any(|c| c == "enemies"))
            {
                // `id: 0` включает трекинг по ближайшему соседу (`< 2.5 м`) в `CombatCore`, устойчивый к сдвигу индексов.
                enemies.push(EnemySample {
                    id: 0,
                    pos: o.pos,
                    head: o.head,
                    is_capture_target: false,
                    distance: o.distance,
                });
            }

            let geom_sight = if cfg.visible_only { crate::router::GEOM.read().unwrap().clone() } else { None };
            let geom_coll = crate::router::COLLISION.read().unwrap().clone();
            let nav = if cfg.visible_only && geom_sight.is_none() {
                crate::router::NAV.read().unwrap().clone()
            } else {
                None
            };

            let combat_cfg = CombatConfig {
                on: cfg.on,
                autofire: cfg.autofire,
                visible_only: cfg.visible_only,
                dist: cfg.dist,
                primary: cfg.primary_preset.profile(),
                secondary: cfg.secondary_preset.profile(),
                loadout: cfg.loadout,
            };

            let out = core.tick(&CombatTickInput {
                now_ms,
                snapshot_age_s: snap.updated.elapsed().as_secs_f32().clamp(0.0, 0.25),
                mode,
                cfg: combat_cfg,
                player,
                player_vel: [
                    walk_tel.speed * matrix[3],
                    walk_tel.vy,
                    walk_tel.speed * matrix[11],
                ],
                grounded: walk_tel.grounded,
                matrix,
                win_size: size,
                enemies: &enemies,
                capture_target_active: cap_marker.is_some(),
                suppress_phase,
                geom_sight: geom_sight.as_deref(),
                geom_coll: geom_coll.as_deref(),
                nav: nav.as_deref(),
                weapon_state,
                muzzle_clear_m: crate::walk::tune().muzzle_clear_m,
                swap_settling: arb_tel.swap_settling,
            });

            set_reject(out.reject_reason);
            *LATEST_HINT.write().unwrap() = out.hint;

            let mut pulses = Vec::new();
            if walking {
                if out.do_reload {
                    pulses.push(ActionPulse::ReloadR);
                }
                if out.do_weapon_swap {
                    pulses.push(ActionPulse::WeaponSwapF);
                }
                if out.do_melee {
                    pulses.push(ActionPulse::MeleeE);
                }
            }

            crate::input_arbiter::publish_combat(CombatIntent {
                active: true,
                human_assist_only: !walking,
                aim_pt: out.aim_pt,
                fire: map_fire_action(out.fire),
                aim_glide: walking && out.hint.want_aim_glide && out.hint.engaged_firing && walk_tel.speed > 6.5,
                pulses,
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_is_zero_at_center_and_none_behind() {
        let m = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
        assert_eq!(offset_px(&m, [0., 0., 0.], [100., 100.]), Some([0., 0.]));
        assert_eq!(offset_px(&m, [0.5, 0.5, 0.], [100., 100.]), Some([25., -25.]));
        let mut behind = m;
        behind[15] = -1.;
        assert_eq!(offset_px(&behind, [0., 0., 0.], [100., 100.]), None);
    }
}

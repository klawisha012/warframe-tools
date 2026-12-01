//! Единая самокалибрующаяся модель физики варфрейма (этап 2 спеки human-level movement).
//! Её параметры используют `wf-sim`, планировщик `mpc` и проверки дуги BJ в `walk_core`;
//! `PhysicsModel::step` — свободный интегратор по сырым нажатиям, как в 100 Гц записи (`recording.rs`).

use serde::{Deserialize, Serialize};

// Биты нажатий (игровые бинды по умолчанию), общие для записи и модели.
pub const K_W: u32 = 1 << 0;
pub const K_A: u32 = 1 << 1;
pub const K_S: u32 = 1 << 2;
pub const K_D: u32 = 1 << 3;
pub const K_SHIFT: u32 = 1 << 4;
pub const K_CTRL: u32 = 1 << 5;
pub const K_SPACE: u32 = 1 << 6;
pub const K_LMB: u32 = 1 << 7;
pub const K_RMB: u32 = 1 << 8;
pub const K_E: u32 = 1 << 9;
pub const K_X: u32 = 1 << 10;
pub const K_F: u32 = 1 << 11;
pub const K_R: u32 = 1 << 12;
pub const K_1: u32 = 1 << 13; // 1..5 -> биты 13..17
pub const K_5: u32 = 1 << 17;

/// Параметры движения. Значения по умолчанию — лучшие догадки до калибровки по записям.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicsModel {
    /// Спринт и шаг на земле, м/с.
    pub sprint_speed: f32,
    pub walk_speed: f32,
    /// Скорость скольжения (Ctrl в движении), м/с.
    pub slide_speed: f32,
    /// Наземный перекат: скорость (м/с) и длительность (с).
    pub ground_roll_speed: f32,
    pub ground_roll_s: f32,
    /// BJ: горизонтальная скорость при тангаже 0, вертикальная при тангаже 0, прибавка vy на sin(тангажа).
    pub bj_vh: f32,
    pub bj_vv: f32,
    pub bj_pitch_vv: f32,
    /// Воздушный перекат Shift: прибавка горизонтальной скорости и потолок vy после него.
    pub air_roll_boost: f32,
    pub air_roll_vy: f32,
    /// Перекат Ctrl+Shift в воздухе — свои параметры.
    pub ctrl_roll_boost: f32,
    pub ctrl_roll_vy: f32,
    /// Полёт с ПКМ: доля гравитации и нижняя граница vy, пока ПКМ зажата.
    pub glide_gravity_scale: f32,
    pub glide_vy_min: f32,
    pub jump_vv: f32,
    pub double_jump_vv: f32,
    pub wall_hop_vh: f32,
    pub wall_hop_vv: f32,
    /// Слэм ближним боем в воздухе: vy (отрицательная).
    pub slam_vy: f32,
    pub gravity: f32,
    /// Сопротивление воздуха (1/с) и подруливание в воздухе (м/с²).
    pub air_drag: f32,
    pub air_control: f32,
    /// Разгон к целевой скорости на земле (1/с) и торможение избытка скорости (1/с).
    pub ground_accel: f32,
    pub ground_friction: f32,
    /// Доля горизонтальной скорости, сохраняемая при касании земли.
    pub landing_keep: f32,
    pub radius: f32,
}

impl Default for PhysicsModel {
    fn default() -> Self {
        Self {
            sprint_speed: 7.5,
            walk_speed: 5.2,
            slide_speed: 12.2,
            ground_roll_speed: 13.8,
            ground_roll_s: 0.40,
            bj_vh: 17.5,
            bj_vv: 5.2,
            bj_pitch_vv: 9.0,
            air_roll_boost: 5.5,
            air_roll_vy: 1.0,
            ctrl_roll_boost: 7.2,
            ctrl_roll_vy: 0.0,
            glide_gravity_scale: 0.21,
            glide_vy_min: -2.2,
            jump_vv: 6.4,
            double_jump_vv: 7.8,
            wall_hop_vh: 11.5,
            wall_hop_vv: 8.6,
            slam_vy: -20.0,
            gravity: 19.6,
            air_drag: 0.20,
            air_control: 3.5,
            ground_accel: 28.0,
            ground_friction: 4.4,
            landing_keep: 0.90,
            radius: 0.42,
        }
    }
}

/// Состояние тела для `PhysicsModel::step`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub grounded: bool,
    /// Осталось двойных прыжков / доступен ли воздушный перекат (сбрасываются касанием земли или стены).
    pub jumps_left: u8,
    pub air_roll_ok: bool,
    /// Остаток наземного переката, с.
    pub roll_s: f32,
}

/// Окружение под телом (коллизии считает вызывающий): высота пола, если контакт возможен, и касание стены.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Floor {
    pub ground: Option<f32>,
    pub wall: bool,
}

impl PhysicsModel {
    /// Начальная скорость BJ вдоль камеры (`dir_xz` — единичный курс, тангаж в радианах, + вверх).
    pub fn bj_launch(&self, dir_xz: [f32; 2], pitch: f32) -> [f32; 3] {
        let h = self.bj_vh * pitch.cos().max(0.28);
        [dir_xz[0] * h, (self.bj_vv + pitch.sin() * self.bj_pitch_vv).max(2.2), dir_xz[1] * h]
    }

    /// Параметр по имени (для подгонки и смешивания профилей).
    pub fn param_mut(&mut self, name: &str) -> Option<&mut f32> {
        Some(match name {
            "sprint_speed" => &mut self.sprint_speed,
            "walk_speed" => &mut self.walk_speed,
            "slide_speed" => &mut self.slide_speed,
            "ground_roll_speed" => &mut self.ground_roll_speed,
            "ground_roll_s" => &mut self.ground_roll_s,
            "bj_vh" => &mut self.bj_vh,
            "bj_vv" => &mut self.bj_vv,
            "bj_pitch_vv" => &mut self.bj_pitch_vv,
            "air_roll_boost" => &mut self.air_roll_boost,
            "air_roll_vy" => &mut self.air_roll_vy,
            "ctrl_roll_boost" => &mut self.ctrl_roll_boost,
            "ctrl_roll_vy" => &mut self.ctrl_roll_vy,
            "glide_gravity_scale" => &mut self.glide_gravity_scale,
            "glide_vy_min" => &mut self.glide_vy_min,
            "jump_vv" => &mut self.jump_vv,
            "double_jump_vv" => &mut self.double_jump_vv,
            "wall_hop_vh" => &mut self.wall_hop_vh,
            "wall_hop_vv" => &mut self.wall_hop_vv,
            "slam_vy" => &mut self.slam_vy,
            "gravity" => &mut self.gravity,
            "air_drag" => &mut self.air_drag,
            "air_control" => &mut self.air_control,
            "ground_accel" => &mut self.ground_accel,
            "ground_friction" => &mut self.ground_friction,
            "landing_keep" => &mut self.landing_keep,
            "radius" => &mut self.radius,
            _ => return None,
        })
    }

    /// Один шаг `dt` по сырым нажатиям (`K_*`), рысканью/тангажу камеры и полу под телом.
    #[allow(clippy::too_many_arguments)]
    pub fn step(&self, st: &mut Body, keys: u32, prev_keys: u32, yaw: f32, pitch: f32, floor: Floor, dt: f32) {
        let held = |k: u32| keys & k != 0;
        let rising = |k: u32| keys & k != 0 && prev_keys & k == 0;
        let fwd = [yaw.sin(), yaw.cos()];
        let rgt = [fwd[1], -fwd[0]];
        let mut wish = [0.0f32; 2];
        for (k, d, s) in [(K_W, fwd, 1.0), (K_S, fwd, -1.0), (K_D, rgt, 1.0), (K_A, rgt, -1.0)] {
            if held(k) {
                wish[0] += d[0] * s;
                wish[1] += d[1] * s;
            }
        }
        let wl = wish[0].hypot(wish[1]);
        let moving = wl > 1e-3;
        if moving {
            wish = [wish[0] / wl, wish[1] / wl];
        }
        let dir = if moving { wish } else { fwd };

        // Контакт с полом: касание при снижении сохраняет `landing_keep` горизонтальной скорости.
        let touching = floor.ground.is_some_and(|gy| st.pos[1] <= gy + 0.1 && st.vel[1] <= 0.0);
        if touching {
            if !st.grounded {
                st.vel[0] *= self.landing_keep;
                st.vel[2] *= self.landing_keep;
            }
            st.pos[1] = floor.ground.unwrap_or(st.pos[1]);
            st.vel[1] = 0.0;
        } else {
            st.roll_s = 0.0;
        }
        st.grounded = touching;
        if touching || floor.wall {
            st.jumps_left = 1;
            st.air_roll_ok = true;
        }

        let h = st.vel[0].hypot(st.vel[2]);
        let set_h = |st: &mut Body, d: [f32; 2], s: f32| {
            st.vel[0] = d[0] * s;
            st.vel[2] = d[1] * s;
        };
        if rising(K_SPACE) {
            if st.grounded && held(K_CTRL) {
                st.vel = self.bj_launch(fwd, pitch);
                st.grounded = false;
            } else if st.grounded {
                st.vel[1] = self.jump_vv;
                st.grounded = false;
            } else if floor.wall {
                st.vel[1] = self.wall_hop_vv;
                set_h(st, dir, h.max(self.wall_hop_vh));
            } else if st.jumps_left > 0 {
                st.jumps_left -= 1;
                st.vel[1] = self.double_jump_vv;
                if moving {
                    set_h(st, wish, h);
                }
            }
        }
        if rising(K_SHIFT) {
            if st.grounded {
                st.roll_s = self.ground_roll_s;
                set_h(st, dir, h.max(self.ground_roll_speed));
            } else if st.air_roll_ok {
                st.air_roll_ok = false;
                let (boost, vy) = if held(K_CTRL) {
                    (self.ctrl_roll_boost, self.ctrl_roll_vy)
                } else {
                    (self.air_roll_boost, self.air_roll_vy)
                };
                set_h(st, dir, h + boost);
                st.vel[1] = st.vel[1].min(vy);
            }
        }
        if rising(K_E) && !st.grounded {
            st.vel[1] = self.slam_vy;
        }

        if st.grounded {
            if st.roll_s > 0.0 {
                st.roll_s -= dt;
            } else {
                let target = if held(K_CTRL) && moving {
                    self.slide_speed
                } else if held(K_SHIFT) {
                    self.sprint_speed
                } else {
                    self.walk_speed
                };
                let t = if moving { [wish[0] * target, wish[1] * target] } else { [0.0, 0.0] };
                // Избыток скорости (после приземления, переката) гасится трением, недостаток — разгоном.
                let rate = if st.vel[0].hypot(st.vel[2]) > target + 0.1 { self.ground_friction } else { self.ground_accel };
                let k = (rate * dt).min(1.0);
                st.vel[0] += (t[0] - st.vel[0]) * k;
                st.vel[2] += (t[1] - st.vel[2]) * k;
            }
            st.pos[0] += st.vel[0] * dt;
            st.pos[2] += st.vel[2] * dt;
        } else {
            let drag = (1.0 - self.air_drag * dt).max(0.0);
            st.vel[0] = st.vel[0] * drag + wish[0] * self.air_control * dt;
            st.vel[2] = st.vel[2] * drag + wish[1] * self.air_control * dt;
            let glide = held(K_RMB);
            let g = if glide { self.gravity * self.glide_gravity_scale } else { self.gravity };
            let vy0 = st.vel[1];
            let mut vy1 = vy0 - g * dt;
            if glide {
                vy1 = vy1.max(self.glide_vy_min);
            }
            st.vel[1] = vy1;
            st.pos[0] += st.vel[0] * dt;
            st.pos[2] += st.vel[2] * dt;
            // Средняя скорость шага: парабола без ошибки дискретизации.
            st.pos[1] += 0.5 * (vy0 + vy1) * dt;
            if let Some(gy) = floor.ground {
                if st.pos[1] < gy && st.vel[1] <= 0.0 {
                    st.pos[1] = gy;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.01;
    const FLAT: Floor = Floor { ground: Some(0.0), wall: false };
    const AIR: Floor = Floor { ground: None, wall: false };

    fn grounded_body() -> Body {
        Body { grounded: true, jumps_left: 1, air_roll_ok: true, ..Default::default() }
    }

    #[test]
    fn bullet_jump_without_drag_follows_analytic_parabola() {
        let m = PhysicsModel { air_drag: 0.0, ..Default::default() };
        let mut b = grounded_body();
        m.step(&mut b, K_CTRL | K_SPACE, K_CTRL, 0.0, 0.0, FLAT, DT);
        assert!(!b.grounded);
        for _ in 1..40 {
            m.step(&mut b, K_CTRL | K_SPACE, K_CTRL | K_SPACE, 0.0, 0.0, AIR, DT);
        }
        let t = 40.0 * DT;
        assert!((b.pos[2] - m.bj_vh * t).abs() < 1e-3, "z={}", b.pos[2]);
        assert!((b.pos[1] - (m.bj_vv * t - 0.5 * m.gravity * t * t)).abs() < 1e-3, "y={}", b.pos[1]);
        assert!(b.pos[0].abs() < 1e-4);
    }

    #[test]
    fn ctrl_shift_air_roll_uses_its_own_boost() {
        let m = PhysicsModel { air_drag: 0.0, air_control: 0.0, ..Default::default() };
        let start = Body { vel: [0.0, 2.0, 10.0], jumps_left: 1, air_roll_ok: true, ..Default::default() };
        let (mut a, mut c) = (start, start);
        m.step(&mut a, K_SHIFT, 0, 0.0, 0.0, AIR, DT);
        m.step(&mut c, K_SHIFT | K_CTRL, K_CTRL, 0.0, 0.0, AIR, DT);
        assert!((a.vel[2] - (10.0 + m.air_roll_boost)).abs() < 1e-4, "{a:?}");
        assert!((c.vel[2] - (10.0 + m.ctrl_roll_boost)).abs() < 1e-4, "{c:?}");
        assert!(!a.air_roll_ok && !c.air_roll_ok);
    }

    #[test]
    fn jumps_and_air_roll_reset_on_landing() {
        let m = PhysicsModel::default();
        let mut b = grounded_body();
        m.step(&mut b, K_SPACE, 0, 0.0, 0.0, FLAT, DT);
        m.step(&mut b, 0, K_SPACE, 0.0, 0.0, FLAT, DT);
        m.step(&mut b, K_SPACE, 0, 0.0, 0.0, FLAT, DT); // двойной прыжок
        m.step(&mut b, K_SHIFT, K_SPACE, 0.0, 0.0, FLAT, DT); // воздушный перекат
        assert_eq!((b.jumps_left, b.air_roll_ok), (0, false));
        let vy = b.vel[1];
        m.step(&mut b, K_SPACE, 0, 0.0, 0.0, FLAT, DT); // прыжков не осталось
        assert!(b.vel[1] < vy);
        for _ in 0..300 {
            m.step(&mut b, 0, 0, 0.0, 0.0, FLAT, DT);
        }
        assert!(b.grounded && b.pos[1] == 0.0);
        assert_eq!((b.jumps_left, b.air_roll_ok), (1, true));
    }
}

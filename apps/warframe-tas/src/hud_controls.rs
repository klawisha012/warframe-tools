//! Live Overlay controls for `target_rotations`, `HackMode`, and Hub NPC Bounty loops seam (Ticket #67).
#![allow(dead_code)]

use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};
use wf_autopilot::director::DirectorConfig;
use wf_proto::{HackMode, TaskDirective};

pub const MIN_TARGET_ROTATIONS: u32 = 1;
pub const MAX_TARGET_ROTATIONS: u32 = 20;
pub const MIN_BOUNTY_TIER: u8 = 1;
pub const MAX_BOUNTY_TIER: u8 = 5;

pub const ALL_HACK_MODES: [HackMode; 3] = [
    HackMode::AutoCipherWithFallback,
    HackMode::CipherOnly,
    HackMode::ManualSolverOnly,
];

/// Human-readable Russian label for [`HackMode`] in the Overlay panel.
pub fn hack_mode_label(mode: HackMode) -> &'static str {
    match mode {
        HackMode::AutoCipherWithFallback => "Авто: Дешифратор [Y] + ручной фоллбэк",
        HackMode::CipherOnly => "Только Дешифратор [Y]",
        HackMode::ManualSolverOnly => "Только ручной взлом",
    }
}

/// Mutable UI state for universal `MissionDirector` controls in the `warframe-tas` panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudMissionControls {
    pub target_rotations: u32,
    pub completed_rotations: u32,
    pub hack_mode: HackMode,
    pub bounty_tier: u8,
    pub auto_accept_hub_bounty: bool,
    pub repeat_bounties: bool,
}

impl Default for HudMissionControls {
    fn default() -> Self {
        Self {
            target_rotations: 1,
            completed_rotations: 0,
            hack_mode: HackMode::AutoCipherWithFallback,
            bounty_tier: 1,
            auto_accept_hub_bounty: true,
            repeat_bounties: true,
        }
    }
}

impl HudMissionControls {
    pub fn clamp(&mut self) {
        self.target_rotations = self
            .target_rotations
            .clamp(MIN_TARGET_ROTATIONS, MAX_TARGET_ROTATIONS);
        self.bounty_tier = self.bounty_tier.clamp(MIN_BOUNTY_TIER, MAX_BOUNTY_TIER);
    }

    /// Formats the live endless progress badge (e.g. `"Ротация 1 / 3"`).
    pub fn rotation_badge(&self) -> String {
        let target = self
            .target_rotations
            .clamp(MIN_TARGET_ROTATIONS, MAX_TARGET_ROTATIONS);
        format!("Ротация {} / {target}", self.completed_rotations)
    }

    pub fn to_director_config(mut self) -> DirectorConfig {
        self.clamp();
        DirectorConfig {
            target_rotations: self.target_rotations,
            hack_mode: self.hack_mode,
            bounty_tier: self.bounty_tier,
            auto_accept_hub_bounty: self.auto_accept_hub_bounty,
            bounty_repeat: self.repeat_bounties,
        }
    }

    pub fn from_director_config(cfg: DirectorConfig, completed_rotations: u32) -> Self {
        let mut s = Self {
            target_rotations: cfg.target_rotations,
            completed_rotations,
            hack_mode: cfg.hack_mode,
            bounty_tier: cfg.bounty_tier,
            auto_accept_hub_bounty: cfg.auto_accept_hub_bounty,
            repeat_bounties: cfg.bounty_repeat,
        };
        s.clamp();
        s
    }

    pub fn sync_from_directive(&mut self, dir: &TaskDirective) {
        self.completed_rotations = dir.completed_rotations;
        self.target_rotations = dir
            .target_rotations
            .clamp(MIN_TARGET_ROTATIONS, MAX_TARGET_ROTATIONS);
        self.hack_mode = dir.hack_mode;
        self.bounty_tier = dir.bounty_tier.clamp(MIN_BOUNTY_TIER, MAX_BOUNTY_TIER);
    }
}

/// Renders the `MissionDirector` Endless rotations, `HackMode`, and Open-World Bounty controls.
pub fn draw_autopilot_mission_controls(ui: &mut egui::Ui, state: &mut HudMissionControls) {
    state.clamp();

    ui.strong("Директор миссий (MissionDirector)");

    // 1. Endless target_rotations spinner + +/- buttons + live progress badge.
    ui.horizontal_wrapped(|ui| {
        ui.label("Ротации (x5 волн / 1 раунд / 5 мин)");
        if ui
            .add_enabled(
                state.target_rotations > MIN_TARGET_ROTATIONS,
                egui::Button::new("−"),
            )
            .clicked()
        {
            state.target_rotations = state.target_rotations.saturating_sub(1);
        }
        ui.add(
            egui::DragValue::new(&mut state.target_rotations)
                .range(MIN_TARGET_ROTATIONS..=MAX_TARGET_ROTATIONS)
                .speed(0.15),
        );
        if ui
            .add_enabled(
                state.target_rotations < MAX_TARGET_ROTATIONS,
                egui::Button::new("+"),
            )
            .clicked()
        {
            state.target_rotations = (state.target_rotations + 1).min(MAX_TARGET_ROTATIONS);
        }

        let done_color = if state.completed_rotations >= state.target_rotations {
            Color32::from_rgb(95, 235, 140)
        } else {
            Color32::from_rgb(135, 200, 250)
        };
        ui.label(RichText::new(state.rotation_badge()).monospace().color(done_color));
    });

    // 2. Console HackMode selector.
    ui.horizontal_wrapped(|ui| {
        ui.label("Взлом консолей:");
        egui::ComboBox::from_id_salt("hud_mission_hack_mode")
            .selected_text(hack_mode_label(state.hack_mode))
            .show_ui(ui, |ui| {
                for mode in ALL_HACK_MODES {
                    ui.selectable_value(&mut state.hack_mode, mode, hack_mode_label(mode));
                }
            });
    });

    // 3. Open-World Hub & Landscape Bounty controls.
    ui.horizontal_wrapped(|ui| {
        ui.label("Заказы открытого мира (тир):");
        for tier in MIN_BOUNTY_TIER..=MAX_BOUNTY_TIER {
            if ui
                .selectable_label(state.bounty_tier == tier, format!("{tier}"))
                .clicked()
            {
                state.bounty_tier = tier;
            }
        }
        ui.checkbox(&mut state.auto_accept_hub_bounty, "Авто-приём у NPC хаба");
        ui.checkbox(&mut state.repeat_bounties, "Повтор заказов");
    });

    state.clamp();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_mission_controls_clamps_bounds_and_formats_badge() {
        let mut st = HudMissionControls {
            target_rotations: 0,
            completed_rotations: 1,
            hack_mode: HackMode::CipherOnly,
            bounty_tier: 9,
            auto_accept_hub_bounty: false,
            repeat_bounties: true,
        };
        st.clamp();
        assert_eq!(st.target_rotations, 1);
        assert_eq!(st.bounty_tier, 5);

        st.target_rotations = 3;
        assert_eq!(st.rotation_badge(), "Ротация 1 / 3");

        let cfg = st.to_director_config();
        assert_eq!(cfg.target_rotations, 3);
        assert_eq!(cfg.hack_mode, HackMode::CipherOnly);
        assert_eq!(cfg.bounty_tier, 5);
        assert!(!cfg.auto_accept_hub_bounty);
        assert!(cfg.bounty_repeat);
    }

    #[test]
    fn hack_mode_labels_match_russian_ui_contract() {
        assert_eq!(
            hack_mode_label(HackMode::AutoCipherWithFallback),
            "Авто: Дешифратор [Y] + ручной фоллбэк"
        );
        assert_eq!(hack_mode_label(HackMode::CipherOnly), "Только Дешифратор [Y]");
        assert_eq!(
            hack_mode_label(HackMode::ManualSolverOnly),
            "Только ручной взлом"
        );
    }

    #[test]
    fn draw_autopilot_mission_controls_renders_headless_without_panic() {
        let ctx = egui::Context::default();
        let mut st = HudMissionControls {
            target_rotations: 3,
            completed_rotations: 1,
            ..HudMissionControls::default()
        };
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                draw_autopilot_mission_controls(ui, &mut st);
            });
        });
        assert_eq!(st.target_rotations, 3);
        assert_eq!(st.bounty_tier, 1);
    }
}

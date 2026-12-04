use crate::runtime::arc_slot::ArcSlot;
use crate::runtime::input_lease::{
    global_input_lease, key_to_scancode, InputBackend, InputLeaseManager, InputLeaseOwner,
};
use crate::Shared;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

static ARMED: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
static CONTROL: Mutex<Option<Instant>> = Mutex::new(None);
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissionOutcome {
    Succeeded(Option<f64>),
    Failed,
}

static FINISH: Mutex<Option<(Instant, MissionOutcome)>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
pub enum EeLogEvent {
    MissionControlReady {
        log_time_s: f64,
    },
    WaveOrRoundCompleted {
        wave_or_round: u32,
        completed_rotations: u32,
    },
    EndlessRotationPrompt {
        completed_rotations: u32,
        wave_or_round: u32,
    },
    BountyStageChanged {
        stage: u32,
        total_stages: Option<u32>,
        label: String,
        completed: bool,
    },
    MissionOutcome(MissionOutcome),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EeLogState {
    pub seq: u64,
    pub control_ready: bool,
    pub load_log_time_s: Option<f64>,
    pub control_log_time_s: Option<f64>,
    pub extraction_log_time_s: Option<f64>,
    pub completed_waves: u32,
    pub completed_rotations: u32,
    pub endless_prompt_open: bool,
    pub bounty_stage: u32,
    pub bounty_total_stages: Option<u32>,
    pub bounty_stage_label: String,
    pub outcome: Option<MissionOutcome>,
    pub pending_skip_key: Option<&'static str>,
}

impl EeLogState {
    pub fn ui_modal(&self) -> wf_proto::UiModalState {
        if self.endless_prompt_open {
            wf_proto::UiModalState::EndlessVote {
                completed_rotations: self.completed_rotations,
            }
        } else {
            wf_proto::UiModalState::None
        }
    }
}

fn state_slot() -> &'static ArcSlot<EeLogState> {
    static SLOT: OnceLock<ArcSlot<EeLogState>> = OnceLock::new();
    SLOT.get_or_init(ArcSlot::default)
}

pub fn latest_state() -> Arc<EeLogState> {
    state_slot().load()
}

pub fn arm(pid: u32) {
    *ARMED.lock().unwrap() = Some((Instant::now(), pid));
}

pub fn ready() -> bool {
    let st = latest_state();
    if st.control_ready && st.outcome.is_none() {
        return true;
    }
    let armed = *ARMED.lock().unwrap();
    armed
        .zip(*CONTROL.lock().unwrap())
        .is_some_and(|((start, _), control)| control >= start)
}

pub fn finish_since(start: Instant) -> Option<MissionOutcome> {
    FINISH
        .lock()
        .unwrap()
        .filter(|(when, _)| *when >= start)
        .map(|(_, outcome)| outcome)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Approach,
    Landing,
    Extraction,
}

fn parse_u32_after_ci<'a>(haystack: &'a str, needle_lower: &str) -> Option<(u32, &'a str)> {
    let lower = haystack.to_ascii_lowercase();
    let idx = lower.find(needle_lower)?;
    let rest = haystack[idx + needle_lower.len()..].trim_start();
    let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 {
        return None;
    }
    let val = rest[..digits_len].parse::<u32>().ok()?;
    Some((val, &rest[digits_len..]))
}

/// Cover Warframe's full `ShipApproach` window (`24 * ~170 ms ≈ 4.1 s`) so `LotusCinematicInputFilter`
/// loading at `~1.7 s` (often buffered in `EE.log` stdio until cutscene end) never misses its skip key.
const MAX_INTRO_SKIP_ATTEMPTS: u8 = 24;

#[derive(Default)]
pub struct EeLogParser {
    scene: Option<(Scene, String)>,
    awaiting_control: bool,
    skip_confirmed: bool,
    skip_dialog_open: bool,
    pause_menu_open: bool,
    pause_dismiss_sent: bool,
    skip_attempts: u8,
    state: EeLogState,
}

impl EeLogParser {
    pub fn state(&self) -> &EeLogState {
        &self.state
    }

    /// Mission duration matching Warframe's in-game End-of-Match timer: starts when the mission
    /// loads (`ShipApproach` Start, falling back to `TennoInputFilter`) and ends at extraction.
    pub fn gameplay_s(&self) -> Option<f64> {
        let start = self.state.load_log_time_s.or(self.state.control_log_time_s)?;
        let elapsed = self.state.extraction_log_time_s? - start;
        let succeeded = matches!(self.state.outcome, Some(MissionOutcome::Succeeded(_)));
        (succeeded && elapsed >= 0.0).then_some(elapsed)
    }

    fn clear_skip_key(&mut self) {
        self.state.pending_skip_key = None;
    }

    fn arm_pause_dismiss_if_needed(&mut self) -> bool {
        if self.pause_menu_open
            && !self.pause_dismiss_sent
            && self.state.control_ready
            && self.state.outcome.is_none()
            && self.state.pending_skip_key.is_none()
        {
            self.state.pending_skip_key = Some("esc");
            self.state.seq = self.state.seq.wrapping_add(1);
            true
        } else {
            false
        }
    }

    fn mark_skip_sent(&mut self) {
        let sent_key = self.state.pending_skip_key;
        self.skip_attempts = self.skip_attempts.saturating_add(1);
        let is_intro = matches!(self.scene, Some((Scene::Approach | Scene::Landing, _)));
        if is_intro && self.skip_attempts < MAX_INTRO_SKIP_ATTEMPTS {
            // Once the "Skip Cinematic?" dialog is open, retry `space` strictly — never toggle
            // back to `esc`, which cancels the dialog and forces the full 8 s intro to play.
            self.state.pending_skip_key = if self.skip_dialog_open {
                Some("space")
            } else {
                match sent_key {
                    Some("esc") => Some("space"),
                    Some("space") => Some("esc"),
                    _ => None,
                }
            };
        } else {
            if self.pause_menu_open && sent_key == Some("esc") {
                self.pause_dismiss_sent = true;
            }
            self.state.pending_skip_key = None;
        }
    }

    pub fn observe(&mut self, line: &str) -> Vec<EeLogEvent> {
        let mut events = Vec::new();
        let Some((stamp, msg)) = line.trim_end().split_once(' ') else {
            return events;
        };
        let Ok(t) = stamp.parse::<f64>() else {
            return events;
        };

        if let Some(event) = msg.strip_prefix("Sys [Info]: Cinematic ") {
            if let Some((id, details)) = event.split_once(" Start, ") {
                let asset = details.rsplit('/').next().unwrap_or("");
                let scene = if asset.starts_with("ShipApproach") {
                    let next_seq = self.state.seq.wrapping_add(1);
                    *self = Self::default();
                    self.state.seq = next_seq;
                    self.state.load_log_time_s = Some(t);
                    Scene::Approach
                } else if asset.ends_with("Spawn_cin.fbx") {
                    self.state.control_ready = false;
                    self.state.control_log_time_s = None;
                    Scene::Landing
                } else if asset == "LotusDemoOutro_cin.fbx" {
                    self.state.extraction_log_time_s = Some(t);
                    Scene::Extraction
                } else {
                    self.scene = None;
                    self.state.pending_skip_key = None;
                    return events;
                };
                self.scene = Some((scene, id.to_owned()));
                self.skip_attempts = 0;
                self.state.pending_skip_key = match scene {
                    Scene::Approach => Some("esc"),
                    // If `ShipApproach` was already skipped via Dialog::SendResult, Warframe
                    // auto-skips `Spawn_cin.fbx` in ~4 ms; firing another `esc` opens the pause menu.
                    Scene::Landing if self.skip_confirmed => None,
                    Scene::Landing => Some("esc"),
                    Scene::Extraction => None,
                };
                self.state.seq = self.state.seq.wrapping_add(1);
            } else if let Some((id, _)) = event.split_once(" Stop(") {
                if let Some((kind, active)) = &self.scene {
                    if id == active {
                        self.awaiting_control = *kind == Scene::Landing;
                        self.scene = None;
                        self.skip_dialog_open = false;
                        self.state.pending_skip_key = None;
                        self.state.seq = self.state.seq.wrapping_add(1);
                    }
                }
            }
            return events;
        }

        if msg.starts_with("Input [Info]: InitMapping ") {
            if msg.ends_with("/TennoInputFilter") {
                self.scene = None;
                self.skip_dialog_open = false;
                self.pause_menu_open = false;
                self.pause_dismiss_sent = false;
                self.state.pending_skip_key = None;
                if self.state.endless_prompt_open {
                    self.state.endless_prompt_open = false;
                    self.state.seq = self.state.seq.wrapping_add(1);
                }
                if self.awaiting_control {
                    self.awaiting_control = false;
                    self.state.control_ready = true;
                    self.state.control_log_time_s = Some(t);
                    self.state.seq = self.state.seq.wrapping_add(1);
                    events.push(EeLogEvent::MissionControlReady { log_time_s: t });
                }
            } else if msg.ends_with("/LotusCinematicInputFilter")
                && !self.skip_confirmed
                && !self.skip_dialog_open
                && matches!(self.scene, Some((Scene::Approach | Scene::Landing, _)))
            {
                // Warframe ignores keys sent during ProgressInputFilter before LotusCinematicInputFilter
                // loads (up to ~1.7 s into ShipApproach); reset retry budget and fire `esc` immediately.
                self.skip_attempts = 0;
                self.state.pending_skip_key = Some("esc");
                self.state.seq = self.state.seq.wrapping_add(1);
            }
            return events;
        }

        if msg.contains("Dialog::CreateOkCancel(description=") {
            self.state.pending_skip_key = None;
            if self.scene.is_some()
                && (msg.contains("description=ПРОПУСТИТЬ ВИДЕО?,")
                    || msg.to_ascii_lowercase().contains("description=skip cinematic?,"))
            {
                self.skip_dialog_open = true;
                self.skip_attempts = 0;
                self.state.pending_skip_key = Some("space");
            }
            self.state.seq = self.state.seq.wrapping_add(1);
            return events;
        }

        if msg.contains("Dialog::SendResult(") {
            if self.scene.is_some() {
                self.skip_confirmed = true;
            }
            self.skip_dialog_open = false;
            self.state.pending_skip_key = None;
            self.state.seq = self.state.seq.wrapping_add(1);
            return events;
        }

        // Self-heal if a late intro-skip `esc` or Solo focus-loss pause menu opens during an active run.
        // Mark `pause_menu_open` here and only set `pause_dismiss_sent = true` once `esc` is actually
        // dispatched while `armed || walk::active()`, so a brief gap between launch and walk never drops it.
        if (msg.contains("CmdShowPauseMenu")
            || msg.contains("Subscribing for /Lotus/Interface/TopMenu.swf"))
            && self.state.control_ready
            && self.state.outcome.is_none()
        {
            self.pause_menu_open = true;
            if !self.pause_dismiss_sent {
                self.state.pending_skip_key = Some("esc");
                self.state.seq = self.state.seq.wrapping_add(1);
            }
            return events;
        }

        if msg.ends_with("EndOfMatch.lua: Mission Succeeded") {
            let start = self.state.load_log_time_s.or(self.state.control_log_time_s);
            let end = self.state.extraction_log_time_s.unwrap_or(t);
            let gp = start.map(|s| end - s).filter(|&d| d >= 0.0);
            let out = MissionOutcome::Succeeded(gp);
            self.state.outcome = Some(out);
            self.state.seq = self.state.seq.wrapping_add(1);
            events.push(EeLogEvent::MissionOutcome(out));
            return events;
        }

        if msg.ends_with("EndOfMatch.lua: Mission Failed") {
            let out = MissionOutcome::Failed;
            self.state.outcome = Some(out);
            self.state.seq = self.state.seq.wrapping_add(1);
            events.push(EeLogEvent::MissionOutcome(out));
            return events;
        }

        // Endless wave / round completion & Stay/Extract rotation prompts.
        let lower = msg.to_ascii_lowercase();
        if (msg.contains("Defense.lua") || lower.contains("defensewave"))
            && (lower.contains("complete") || lower.contains("endofwave"))
        {
            let w = parse_u32_after_ci(msg, "wave ")
                .map(|(n, _)| n)
                .unwrap_or(self.state.completed_waves + 1);
            self.state.completed_waves = w;
            if w > 0 && w % 5 == 0 {
                self.state.completed_rotations = self.state.completed_rotations.max(w / 5);
            }
            self.state.seq = self.state.seq.wrapping_add(1);
            events.push(EeLogEvent::WaveOrRoundCompleted {
                wave_or_round: w,
                completed_rotations: self.state.completed_rotations,
            });
            return events;
        }

        if (msg.contains("TerritoryMission.lua")
            || msg.contains("ArtifactMission.lua")
            || msg.contains("SurvivalMission.lua")
            || msg.contains("ExcavationMission.lua"))
            && (lower.contains("complete") || lower.contains("rotation "))
        {
            let r = parse_u32_after_ci(msg, "round ")
                .or_else(|| parse_u32_after_ci(msg, "rotation "))
                .map(|(n, _)| n)
                .unwrap_or(self.state.completed_rotations + 1);
            self.state.completed_waves = r;
            self.state.completed_rotations = self.state.completed_rotations.max(r);
            self.state.seq = self.state.seq.wrapping_add(1);
            events.push(EeLogEvent::WaveOrRoundCompleted {
                wave_or_round: r,
                completed_rotations: self.state.completed_rotations,
            });
            return events;
        }

        if msg.contains("TieredRewardChoice.lua")
            || lower.contains("endlessextractvote")
            || lower.contains("continueorextract")
            || lower.contains("promptextract")
        {
            if lower.contains("close") || lower.contains("shutdown") {
                self.state.endless_prompt_open = false;
                self.state.seq = self.state.seq.wrapping_add(1);
            } else {
                if self.state.completed_rotations == 0 {
                    self.state.completed_rotations = 1;
                }
                self.state.endless_prompt_open = true;
                self.state.seq = self.state.seq.wrapping_add(1);
                events.push(EeLogEvent::EndlessRotationPrompt {
                    completed_rotations: self.state.completed_rotations,
                    wave_or_round: self.state.completed_waves.max(self.state.completed_rotations),
                });
            }
            return events;
        }

        // Open-world Bounty stage transitions (`Starting stage X of Y: Label` / `Completed stage X`).
        let completed_stage = lower.contains("completed stage") || lower.contains("stage complete");
        let starting_stage = lower.contains("starting stage")
            || lower.contains("bounty stage")
            || lower.contains("bountystage");
        if completed_stage || starting_stage {
            if let Some((stage, tail)) = parse_u32_after_ci(msg, "stage ") {
                let tail_trimmed = tail.trim_start();
                let (total, after_total) = if let Some(rest) = tail_trimmed
                    .strip_prefix("of ")
                    .or_else(|| tail_trimmed.strip_prefix("Of "))
                    .or_else(|| tail_trimmed.strip_prefix('/'))
                {
                    let rest = rest.trim_start();
                    let dlen = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
                    if dlen > 0 {
                        (rest[..dlen].parse::<u32>().ok(), &rest[dlen..])
                    } else {
                        (None, tail_trimmed)
                    }
                } else {
                    (None, tail_trimmed)
                };
                if let Some(tot) = total {
                    self.state.bounty_total_stages = Some(tot);
                }
                let label = after_total
                    .trim_start()
                    .strip_prefix(':')
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(lbl) = label {
                    self.state.bounty_stage_label = lbl.to_owned();
                } else if starting_stage && self.state.bounty_stage != stage {
                    self.state.bounty_stage_label.clear();
                }
                self.state.bounty_stage = stage;
                self.state.seq = self.state.seq.wrapping_add(1);
                events.push(EeLogEvent::BountyStageChanged {
                    stage,
                    total_stages: self.state.bounty_total_stages,
                    label: self.state.bounty_stage_label.clone(),
                    completed: completed_stage,
                });
            }
        }

        events
    }
}

const CINEMATIC_SKIP_TTL: Duration = Duration::from_millis(500);

fn dispatch_cinematic_skip_key<B: InputBackend, F: FnOnce(Duration)>(
    lease: &Mutex<InputLeaseManager<B>>,
    key: &str,
    sleep_fn: F,
) -> bool {
    let Some(scan) = key_to_scancode(key) else {
        return false;
    };
    {
        let mut mgr = lease.lock().unwrap();
        if !mgr.acquire(InputLeaseOwner::CinematicSkip, CINEMATIC_SKIP_TTL) {
            return false;
        }
        if !mgr.send_key(InputLeaseOwner::CinematicSkip, scan, true) {
            return false;
        }
    }
    sleep_fn(Duration::from_millis(90));
    {
        let mut mgr = lease.lock().unwrap();
        let _ = mgr.send_key(InputLeaseOwner::CinematicSkip, scan, false);
        mgr.release(InputLeaseOwner::CinematicSkip);
    }
    true
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let path = std::path::PathBuf::from(local).join("Warframe/EE.log");
        loop {
            let Ok(mut file) = File::open(&path) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let Ok(mut pos) = file.seek(SeekFrom::End(0)) else {
                return;
            };
            let mut reader = BufReader::new(file);
            let mut parser = EeLogParser::default();
            let mut bytes = Vec::new();
            let mut key_due = Instant::now();
            loop {
                // Dispatch due cinematic-skip keys on every iteration (not only at EOF `Ok(0)`),
                // so heavy mission-load logging bursts never starve `esc` / `space` during ShipApproach.
                let armed = ARMED
                    .lock()
                    .unwrap()
                    .filter(|(t, _)| t.elapsed() < Duration::from_secs(420));
                let can_dispatch = armed.is_some() || crate::walk::active();
                if can_dispatch && parser.arm_pause_dismiss_if_needed() {
                    state_slot().store(parser.state().clone());
                    key_due = Instant::now() + Duration::from_millis(220);
                }
                if let Some(key) = parser
                    .state()
                    .pending_skip_key
                    .filter(|_| Instant::now() >= key_due)
                {
                    let current_pid =
                        shared.read().unwrap().snapshot.as_ref().map(|s| s.pid);
                    let pid = current_pid.or(armed.map(|(_, pid)| pid));
                    if can_dispatch {
                        if pid.is_some_and(crate::aim::game_focused)
                            && dispatch_cinematic_skip_key(
                                global_input_lease(),
                                key,
                                std::thread::sleep,
                            )
                        {
                            parser.mark_skip_sent();
                            state_slot().store(parser.state().clone());
                        }
                        // Wait > Warframe's ~250 ms EE.log flush latency so Dialog::CreateOkCancel /
                        // SendResult lands before we ever alternate back to a second `esc`.
                        let retry_ms = 320;
                        key_due = Instant::now() + Duration::from_millis(retry_ms);
                    } else {
                        parser.clear_skip_key();
                        state_slot().store(parser.state().clone());
                    }
                }
                match reader.read_until(b'\n', &mut bytes) {
                    Ok(0) => {
                        if reader.get_ref().metadata().map_or(true, |m| m.len() < pos) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    Ok(n) => {
                        pos += n as u64;
                        if bytes.last() == Some(&b'\n') {
                            let seq_before = parser.state().seq;
                            let key_before = parser.state().pending_skip_key;
                            let events = parser.observe(&String::from_utf8_lossy(&bytes));
                            for ev in events {
                                match ev {
                                    EeLogEvent::MissionControlReady { .. } => {
                                        *CONTROL.lock().unwrap() = Some(Instant::now());
                                    }
                                    EeLogEvent::MissionOutcome(outcome) => {
                                        *FINISH.lock().unwrap() = Some((Instant::now(), outcome));
                                    }
                                    _ => {}
                                }
                            }
                            if let Some(key) = parser
                                .state()
                                .pending_skip_key
                                .filter(|_| parser.state().pending_skip_key != key_before)
                            {
                                let delay_ms = if parser.pause_menu_open {
                                    220
                                } else if key == "esc" {
                                    80
                                } else if key == "enter" {
                                    160
                                } else {
                                    180
                                };
                                key_due = Instant::now() + Duration::from_millis(delay_ms);
                            }
                            if parser.state().seq != seq_before {
                                state_slot().store(parser.state().clone());
                            }
                            bytes.clear();
                        }
                    }
                    Err(_) => break,
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_from_player_control_to_extraction_survives_two_intro_clips() {
        let mut c = EeLogParser::default();
        for line in [
            "1 Sys [Info]: Cinematic /ship Start, 1 scene(s), first: /ShipApproachA_cin.fbx",
            "2 Input [Info]: InitMapping filter /LotusCinematicInputFilter",
            "2.1 Script [Info]: Dialog::CreateOkCancel(description=ПРОПУСТИТЬ ВИДЕО?, title=)",
        ] {
            c.observe(line);
        }
        assert_eq!(c.state().pending_skip_key, Some("space"));
        for line in [
            "3 Sys [Info]: Cinematic /ship Stop(stopFromSkipped=1)",
            "3 Input [Info]: InitMapping filter /TennoInputFilter",
            "3 Sys [Info]: Cinematic /spawn Start, 1 scene(s), first: /OrokinSpawn_cin.fbx",
            "3.1 Sys [Info]: Cinematic /spawn Stop(stopFromSkipped=1)",
            "3.1 Input [Info]: InitMapping filter /TennoInputFilter",
            "70 Sys [Info]: Cinematic /exit Start, 1 scene(s), first: /LotusDemoOutro_cin.fbx",
        ] {
            c.observe(line);
        }
        assert_eq!(c.gameplay_s(), None);
        c.observe("70.1 Script [Info]: EndOfMatch.lua: Mission Succeeded");
        // In-game timer starts at ShipApproach load (`t = 1.0`) and ends at extraction (`t = 70.0`).
        assert_eq!(c.gameplay_s(), Some(69.0));
    }

    #[test]
    fn parser_emits_control_ready_endless_rotations_and_bounty_stages() {
        let mut p = EeLogParser::default();
        for line in [
            "10.0 Sys [Info]: Cinematic /ship Start, 1 scene(s), first: /ShipApproachA_cin.fbx",
            "10.5 Input [Info]: InitMapping filter /LotusCinematicInputFilter",
            "10.8 Script [Info]: Dialog::CreateOkCancel(description=Skip cinematic?, title=)",
            "11.0 Sys [Info]: Cinematic /ship Stop(stopFromSkipped=1)",
            "11.2 Sys [Info]: Cinematic /spawn Start, 1 scene(s), first: /GrineerSpawn_cin.fbx",
            "11.6 Sys [Info]: Cinematic /spawn Stop(stopFromSkipped=1)",
        ] {
            let _ = p.observe(line);
        }
        assert!(!p.state().control_ready);

        let evs = p.observe("12.0 Input [Info]: InitMapping filter /TennoInputFilter");
        assert_eq!(evs, vec![EeLogEvent::MissionControlReady { log_time_s: 12.0 }]);
        assert!(p.state().control_ready);

        // Defense waves 1..5 -> rotation 1 Stay/Extract prompt, closed when returning to TennoInputFilter.
        let _ = p.observe("45.0 Script [Info]: Defense.lua: Wave 4 Complete");
        assert_eq!(p.state().completed_waves, 4);
        assert_eq!(p.state().completed_rotations, 0);

        let rot_evs = p.observe("60.0 Script [Info]: Defense.lua: Wave 5 Complete");
        assert!(rot_evs.contains(&EeLogEvent::WaveOrRoundCompleted {
            wave_or_round: 5,
            completed_rotations: 1,
        }));
        let modal_evs = p.observe("60.2 Script [Info]: TieredRewardChoice.lua: Initialize");
        assert!(modal_evs.contains(&EeLogEvent::EndlessRotationPrompt {
            completed_rotations: 1,
            wave_or_round: 5,
        }));
        assert!(p.state().endless_prompt_open);
        assert_eq!(
            p.state().ui_modal(),
            wf_proto::UiModalState::EndlessVote {
                completed_rotations: 1
            }
        );

        let _ = p.observe("65.0 Input [Info]: InitMapping filter /TennoInputFilter");
        assert!(!p.state().endless_prompt_open);

        // Interception / Disruption round completion also advances endless rotation.
        let round_evs = p.observe("120.0 Script [Info]: TerritoryMission.lua: Round 2 Complete");
        assert!(round_evs.contains(&EeLogEvent::WaveOrRoundCompleted {
            wave_or_round: 2,
            completed_rotations: 2,
        }));

        // Open-world Bounty stage transitions.
        let b1 = p.observe(
            "150.0 Script [Info]: EidolonMP.lua: EIDOLON MP: Starting stage 1 of 5: Liberate the Camp",
        );
        assert_eq!(
            b1,
            vec![EeLogEvent::BountyStageChanged {
                stage: 1,
                total_stages: Some(5),
                label: "Liberate the Camp".into(),
                completed: false,
            }]
        );
        assert_eq!(p.state().bounty_stage, 1);
        assert_eq!(p.state().bounty_total_stages, Some(5));

        let b1_done = p.observe("185.0 Script [Info]: EidolonMP.lua: Completed stage 1 of 5");
        assert_eq!(
            b1_done,
            vec![EeLogEvent::BountyStageChanged {
                stage: 1,
                total_stages: Some(5),
                label: "Liberate the Camp".into(),
                completed: true,
            }]
        );

        // Extraction + Mission Succeeded gameplay_s (measured from ShipApproach load `t = 10.0`).
        let _ = p.observe(
            "200.0 Sys [Info]: Cinematic /exit Start, 1 scene(s), first: /LotusDemoOutro_cin.fbx",
        );
        let fin = p.observe("200.5 Script [Info]: EndOfMatch.lua: Mission Succeeded");
        assert_eq!(
            fin,
            vec![EeLogEvent::MissionOutcome(MissionOutcome::Succeeded(Some(
                190.0
            )))]
        );
    }

    #[test]
    fn skip_confirmed_prevents_trailing_esc_and_self_heals_pause_menu() {
        let mut p = EeLogParser::default();
        p.observe("47499.918 Sys [Info]: Cinematic /Layer60/Prefab1/Cinematic6 Start, 1 scene(s), first: /Lotus/Animations/ShipApproachCorpusLargeD_cin.fbx");
        p.observe("47501.422 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=ПРОПУСТИТЬ ВИДЕО?, title=)");
        assert_eq!(p.state().pending_skip_key, Some("space"));
        p.observe("47501.805 Script [Info]: Dialog.lua: Dialog::SendResult(4)");
        assert_eq!(p.state().pending_skip_key, None);
        // Trailing LotusCinematicInputFilter and auto-skipped Spawn_cin must NOT re-arm `esc`.
        p.observe("47501.930 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Game/InputFilters/LotusCinematicInputFilter");
        assert_eq!(p.state().pending_skip_key, None);
        p.observe("47501.934 Sys [Info]: Cinematic /Layer60/Prefab1/Cinematic6 Stop(stopFromSkipped=1)");
        p.observe("47501.938 Sys [Info]: Cinematic /Layer0/Prefab1/OrokinLotusCinematic0 Start, 1 scene(s), first: /Lotus/Animations/Cinematics/OrokinSpawn_cin.fbx");
        assert_eq!(p.state().pending_skip_key, None);
        p.observe("47501.945 Sys [Info]: Cinematic /Layer0/Prefab1/OrokinLotusCinematic0 Stop(stopFromSkipped=1)");
        p.observe("47501.945 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Player/TennoInputFilter");
        assert!(p.state().control_ready);
        // If a late ESC ever opens the pause menu right after spawn, arm one ESC dismiss.
        p.observe("47502.297 Sys [Info]: Executing command: /EE/Editor/ToolMenus/Commands/CmdShowPauseMenu");
        assert_eq!(p.state().pending_skip_key, Some("esc"));
        p.mark_skip_sent();
        assert_eq!(p.state().pending_skip_key, None);
    }

    #[test]
    fn intro_cinematic_retries_skip_with_space_until_stop_or_control_ready() {
        let mut p = EeLogParser::default();
        // Exact EE.log sequence from unskipped Ukko run (38434..38477):
        // ShipApproach + LotusCinematicInputFilter with NO Skip dialog opening on the first early tap.
        p.observe("17856.285 Sys [Info]: Cinematic /Layer40/Prefab1/Cinematic4 Start, 1 scene(s), first: /Lotus/Animations/ShipApproachCorpusLargeC_cin.fbx");
        p.observe("17857.938 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Game/InputFilters/LotusCinematicInputFilter");
        assert_eq!(p.state().pending_skip_key, Some("esc"));

        // First `esc` is followed immediately by `space` (and alternates `esc` -> `space` until stopped).
        p.mark_skip_sent();
        assert_eq!(p.state().pending_skip_key, Some("space"));
        p.mark_skip_sent();
        assert_eq!(p.state().pending_skip_key, Some("esc"));

        // Second intro clip (OrokinSpawn_cin.fbx) resets retry budget and starts with `esc` -> `space`.
        p.observe("17861.955 Sys [Info]: Cinematic /Layer0/Prefab5/OrokinLotusCinematic0 Start, 1 scene(s), first: /Lotus/Animations/Cinematics/OrokinSpawn_cin.fbx");
        p.observe("17861.955 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Game/InputFilters/LotusCinematicInputFilter");
        assert_eq!(p.state().pending_skip_key, Some("esc"));
        p.mark_skip_sent();
        assert_eq!(p.state().pending_skip_key, Some("space"));

        // Once cinematic stops, pending skip clears immediately.
        p.observe("17863.000 Sys [Info]: Cinematic /Layer0/Prefab5/OrokinLotusCinematic0 Stop(stopFromSkipped=1)");
        assert_eq!(p.state().pending_skip_key, None);
    }

    #[derive(Default)]
    struct RecordingBackend {
        keys: Vec<(u16, bool)>,
    }

    impl InputBackend for RecordingBackend {
        fn send_key(&mut self, scan: u16, down: bool) {
            self.keys.push((scan, down));
        }
        fn send_mouse_move_rel(&mut self, _: i32, _: i32) {}
        fn send_mouse_btn(&mut self, _: bool, _: bool) {}
        fn set_cursor_pos(&mut self, _: i32, _: i32) {}
        fn send_unicode_char(&mut self, _: u16) {}
    }

    #[test]
    fn cinematic_skip_routes_through_input_lease_and_respects_priority() {
        let lease = Mutex::new(InputLeaseManager::with_backend(RecordingBackend::default()));

        assert!(dispatch_cinematic_skip_key(&lease, "space", |_| {}));
        {
            let mgr = lease.lock().unwrap();
            assert_eq!(mgr.owner(), InputLeaseOwner::None);
            assert_eq!(mgr.backend().keys, vec![(0x39, true), (0x39, false)]);
        }

        // Higher-priority owner blocks cinematic skip without emitting keys.
        {
            let mut mgr = lease.lock().unwrap();
            assert!(mgr.acquire(InputLeaseOwner::UiModalOrConsole, Duration::from_secs(5)));
        }
        assert!(!dispatch_cinematic_skip_key(&lease, "enter", |_| {}));
        {
            let mgr = lease.lock().unwrap();
            assert_eq!(mgr.owner(), InputLeaseOwner::UiModalOrConsole);
            assert_eq!(mgr.backend().keys, vec![(0x39, true), (0x39, false)]);
        }
    }

    #[test]
    fn pause_menu_opened_between_launch_and_walk_still_self_heals_when_walk_starts() {
        let mut p = EeLogParser::default();
        // Control ready after intro skip.
        p.observe("11865.255 Sys [Info]: Cinematic /Layer0/Prefab0/OrokinLotusCinematic0 Start, 1 scene(s), first: /Lotus/Animations/Cinematics/OrokinSpawn_cin.fbx");
        p.observe("11865.265 Sys [Info]: Cinematic /Layer0/Prefab0/OrokinLotusCinematic0 Stop(stopFromSkipped=1)");
        p.observe("11865.266 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Player/TennoInputFilter");
        assert!(p.state().control_ready);

        // Late `esc` opens pause menu during the brief unarmed gap before `walk::active()`.
        p.observe("11865.315 Sys [Info]: Executing command: /EE/Editor/ToolMenus/Commands/CmdShowPauseMenu");
        p.observe("11865.320 Input [Info]: Subscribing for /Lotus/Interface/TopMenu.swf with input filter /EE/Types/Input/MenuInputFilter");
        assert_eq!(p.state().pending_skip_key, Some("esc"));

        // Unarmed tick clears pending_skip_key without marking pause_dismiss_sent.
        p.clear_skip_key();
        assert_eq!(p.state().pending_skip_key, None);

        // Once walk starts, `arm_pause_dismiss_if_needed` re-arms `esc` and sends it exactly once.
        assert!(p.arm_pause_dismiss_if_needed());
        assert_eq!(p.state().pending_skip_key, Some("esc"));
        p.mark_skip_sent();
        assert_eq!(p.state().pending_skip_key, None);
        assert!(!p.arm_pause_dismiss_if_needed(), "must not double-toggle pause menu");

        // Returning to TennoInputFilter clears pause_menu_open cleanly.
        p.observe("11866.000 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Player/TennoInputFilter");
        assert!(!p.arm_pause_dismiss_if_needed());
    }
}

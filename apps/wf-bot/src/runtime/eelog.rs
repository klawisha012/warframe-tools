use crate::runtime::arc_slot::ArcSlot;
use crate::runtime::input_lease::{
    global_input_lease, key_to_scancode, InputBackend, InputLeaseManager, InputLeaseOwner,
};
use crate::Shared;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissionOutcome {
    Succeeded(Option<f64>),
    Failed,
}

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
    pub endless_prompt_seq: u32,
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

fn session() -> &'static Mutex<EeLogSession> {
    static SESSION: OnceLock<Mutex<EeLogSession>> = OnceLock::new();
    SESSION.get_or_init(|| Mutex::new(EeLogSession::new()))
}

pub fn latest_state() -> Arc<EeLogState> {
    state_slot().load()
}

pub fn arm(pid: u32) {
    session().lock().unwrap().arm(Instant::now(), pid);
}

pub fn ready() -> bool {
    let st = latest_state();
    if st.control_ready && st.outcome.is_none() {
        return true;
    }
    session().lock().unwrap().is_ready()
}

pub fn finish_since(start: Instant) -> Option<MissionOutcome> {
    session().lock().unwrap().finish_since(start)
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
        if msg.contains("WaveDefend.lua:") {
            if let Some((w, _)) = parse_u32_after_ci(msg, "defense wave:")
                .or_else(|| parse_u32_after_ci(msg, "starting wave "))
            {
                if w != self.state.completed_waves {
                    self.state.completed_waves = w;
                    if w > 0 && w % 3 == 0 {
                        self.state.completed_rotations = self.state.completed_rotations.max(w / 3);
                    }
                    self.state.seq = self.state.seq.wrapping_add(1);
                    events.push(EeLogEvent::WaveOrRoundCompleted {
                        wave_or_round: w,
                        completed_rotations: self.state.completed_rotations,
                    });
                }
                return events;
            }
        }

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

        let is_continue_close = msg.contains("Received request to close continue mission screen")
            || msg.contains("DefenseReward::TransitionOut");
        let is_continue_open = msg.contains("Received request to open continue mission screen")
            || msg.contains("Created /Lotus/Interface/DefenseReward.swf")
            || msg.contains("Subscribing for /Lotus/Interface/DefenseReward.swf");
        let is_legacy_endless_prompt = msg.contains("TieredRewardChoice.lua")
            || lower.contains("endlessextractvote")
            || lower.contains("continueorextract")
            || lower.contains("promptextract");

        if is_continue_close || is_continue_open || is_legacy_endless_prompt {
            let closing = is_continue_close
                || (is_legacy_endless_prompt
                    && (lower.contains("close") || lower.contains("shutdown")));
            if closing {
                if self.state.endless_prompt_open {
                    self.state.endless_prompt_open = false;
                    self.state.seq = self.state.seq.wrapping_add(1);
                }
            } else {
                if self.state.completed_rotations == 0 {
                    self.state.completed_rotations = 1;
                }
                if !self.state.endless_prompt_open {
                    self.state.endless_prompt_open = true;
                    self.state.endless_prompt_seq = self.state.endless_prompt_seq.wrapping_add(1);
                    self.state.seq = self.state.seq.wrapping_add(1);
                    events.push(EeLogEvent::EndlessRotationPrompt {
                        completed_rotations: self.state.completed_rotations,
                        wave_or_round: self.state.completed_waves.max(self.state.completed_rotations),
                    });
                }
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
const ARMED_WINDOW: Duration = Duration::from_secs(420);
const PAUSE_DISMISS_DELAY: Duration = Duration::from_millis(220);
/// Wait > Warframe's ~250 ms EE.log flush latency so Dialog::CreateOkCancel /
/// SendResult lands before we ever alternate back to a second `esc`.
const SKIP_RETRY_DELAY: Duration = Duration::from_millis(320);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkipAction {
    pub key: &'static str,
}

#[derive(Default)]
pub struct EeLogSession {
    parser: EeLogParser,
    armed: Option<(Instant, Instant, u32)>,
    control_ready_at: Option<Instant>,
    finish: Option<(Instant, MissionOutcome)>,
    key_due: Option<Instant>,
}

impl EeLogSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn arm(&mut self, now: Instant, pid: u32) {
        self.armed = Some((now, now + ARMED_WINDOW, pid));
    }

    pub fn state(&self) -> &EeLogState {
        self.parser.state()
    }

    pub fn is_ready(&self) -> bool {
        let st = self.parser.state();
        if st.control_ready && st.outcome.is_none() {
            return true;
        }
        self.armed
            .zip(self.control_ready_at)
            .is_some_and(|((start, _, _), control)| control >= start)
    }

    pub fn finish_since(&self, start: Instant) -> Option<MissionOutcome> {
        self.finish
            .filter(|(when, _)| *when >= start)
            .map(|(_, outcome)| outcome)
    }

    fn armed_pid(&self, now: Instant) -> Option<u32> {
        self.armed
            .filter(|&(start, until, _)| now >= start && now < until)
            .map(|(_, _, pid)| pid)
    }

    fn defer_retry(&mut self, now: Instant) {
        self.key_due = Some(now + SKIP_RETRY_DELAY);
    }

    fn reset_parser(&mut self) {
        self.parser = EeLogParser::default();
        self.key_due = None;
    }

    pub fn step(
        &mut self,
        now: Instant,
        focused: bool,
        walk_active: bool,
        line: Option<&str>,
    ) -> Option<SkipAction> {
        if let Some(line) = line {
            let key_before = self.parser.state().pending_skip_key;
            for ev in self.parser.observe(line) {
                match ev {
                    EeLogEvent::MissionControlReady { .. } => {
                        self.control_ready_at = Some(now);
                    }
                    EeLogEvent::MissionOutcome(outcome) => {
                        self.finish = Some((now, outcome));
                    }
                    _ => {}
                }
            }
            if let Some(key) = self
                .parser
                .state()
                .pending_skip_key
                .filter(|_| self.parser.state().pending_skip_key != key_before)
            {
                let delay = if self.parser.pause_menu_open {
                    PAUSE_DISMISS_DELAY
                } else if key == "esc" {
                    Duration::from_millis(80)
                } else if key == "enter" {
                    Duration::from_millis(160)
                } else {
                    Duration::from_millis(180)
                };
                self.key_due = Some(now + delay);
            } else if self.parser.state().pending_skip_key.is_none() {
                self.key_due = None;
            }
        }

        let can_dispatch = self.armed_pid(now).is_some() || walk_active;
        if can_dispatch && self.parser.arm_pause_dismiss_if_needed() {
            self.key_due = Some(now + PAUSE_DISMISS_DELAY);
        }

        let key = self
            .parser
            .state()
            .pending_skip_key
            .filter(|_| self.key_due.is_none_or(|due| now >= due))?;

        if !can_dispatch {
            self.parser.clear_skip_key();
            self.key_due = None;
            return None;
        }

        focused.then_some(SkipAction { key })
    }

    pub fn mark_dispatched(&mut self, now: Instant, action: SkipAction) {
        if self.parser.state().pending_skip_key == Some(action.key) {
            self.parser.mark_skip_sent();
        }
        self.key_due = Some(now + SKIP_RETRY_DELAY);
    }
}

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

fn should_reopen_eelog(path: &std::path::Path, handle: &File, pos: u64) -> bool {
    // Read disk path length BEFORE handle length: for the same monotonically growing file
    // `handle_len >= disk_len >= pos` holds, whereas truncation (`< pos`) or replace/recreate
    // (`disk_len > handle_len`) cleanly triggers a reopen.
    let Ok(disk_len) = std::fs::metadata(path).map(|m| m.len()) else {
        return true;
    };
    let Ok(handle_len) = handle.metadata().map(|m| m.len()) else {
        return true;
    };
    disk_len < pos || handle_len < pos || disk_len > handle_len
}

#[cfg(windows)]
fn eelog_path() -> Option<std::path::PathBuf> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return None;
    };
    Some(std::path::PathBuf::from(local).join("Warframe/EE.log"))
}

#[cfg(target_os = "linux")]
fn eelog_path() -> Option<std::path::PathBuf> {
    resolve_eelog_path(std::env::var_os("WF_TAS_EELOG"), wf_mem::game_ee_log_path)
}

/// `WF_TAS_EELOG` is taken verbatim and beats the file-system lookup (ADR 0029, D8).
#[cfg(target_os = "linux")]
fn resolve_eelog_path(
    over: Option<std::ffi::OsString>,
    fallback: impl FnOnce() -> Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    over.map(std::path::PathBuf::from).or_else(fallback)
}

pub fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        #[cfg(windows)]
        let Some(path) = eelog_path() else {
            return;
        };
        #[cfg(target_os = "linux")]
        let path = loop {
            // The daemon attaches seconds after the game starts, so the path can appear late.
            match eelog_path() {
                Some(path) => break path,
                None => std::thread::sleep(Duration::from_secs(1)),
            }
        };
        let mut first_open = true;
        loop {
            let Ok(mut file) = File::open(&path) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let seek_res = if first_open {
                file.seek(SeekFrom::End(0))
            } else {
                file.seek(SeekFrom::Start(0))
            };
            let Ok(mut pos) = seek_res else {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            first_open = false;
            let mut reader = BufReader::new(file);
            let mut bytes = Vec::new();
            session().lock().unwrap().reset_parser();
            loop {
                let mut eof = false;
                let line = match reader.read_until(b'\n', &mut bytes) {
                    Ok(0) => {
                        if should_reopen_eelog(&path, reader.get_ref(), pos) {
                            break;
                        }
                        eof = true;
                        None
                    }
                    Ok(n) => {
                        pos += n as u64;
                        if bytes.last() == Some(&b'\n') {
                            let s = String::from_utf8_lossy(&bytes).into_owned();
                            bytes.clear();
                            Some(s)
                        } else {
                            None
                        }
                    }
                    Err(_) => break,
                };

                // Step on every iteration (not only at EOF), so heavy mission-load logging bursts
                // never starve `esc` / `space` during ShipApproach.
                if let Some(ref l) = line {
                    crate::ui::market_worker::MarketRuntime::global().observe_eelog_line(l);
                }
                let now = Instant::now();
                let walk_active = crate::walk::active();
                let current_pid = shared.read().unwrap().snapshot.as_ref().map(|s| s.pid);
                let pid = current_pid.or_else(|| session().lock().unwrap().armed_pid(now));
                let focused = pid.is_some_and(crate::aim::game_focused);

                let action = {
                    let mut s = session().lock().unwrap();
                    let before = (s.state().seq, s.state().pending_skip_key);
                    let act = s.step(now, focused, walk_active, line.as_deref());
                    if (s.state().seq, s.state().pending_skip_key) != before {
                        state_slot().store(s.state().clone());
                    }
                    act
                };

                if let Some(action) = action {
                    if dispatch_cinematic_skip_key(
                        global_input_lease(),
                        action.key,
                        std::thread::sleep,
                    ) {
                        let mut s = session().lock().unwrap();
                        s.mark_dispatched(Instant::now(), action);
                        state_slot().store(s.state().clone());
                    } else {
                        session().lock().unwrap().defer_retry(Instant::now());
                    }
                }

                if eof {
                    std::thread::sleep(Duration::from_millis(40));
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

    #[test]
    fn session_full_mission_flow_handles_flush_lag_pause_self_heal_and_extraction() {
        let mut session = EeLogSession::new();
        let lease = Mutex::new(InputLeaseManager::with_backend(RecordingBackend::default()));
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);

        session.arm(t0, 4242);

        // 1. ShipApproach starts -> `esc` delayed 80 ms.
        assert_eq!(
            session.step(
                at(0),
                true,
                false,
                Some("100.000 Sys [Info]: Cinematic /Layer60/Prefab1/Cinematic6 Start, 1 scene(s), first: /Lotus/Animations/ShipApproachCorpusLargeD_cin.fbx"),
            ),
            None
        );
        assert_eq!(session.step(at(79), true, false, None), None);
        let esc = session
            .step(at(80), true, false, None)
            .expect("esc due at 80 ms");
        assert_eq!(esc, SkipAction { key: "esc" });
        assert!(dispatch_cinematic_skip_key(&lease, esc.key, |_| {}));
        session.mark_dispatched(at(80), esc);

        // 2. 250 ms EE.log flush-lag window: no premature second key before +320 ms (at 400 ms).
        assert_eq!(session.step(at(200), true, false, None), None);
        assert_eq!(session.step(at(329), true, false, None), None);

        // 3. Dialog::CreateOkCancel lands at +250 ms (330 ms) -> `space` fires at 400 ms, never `esc`.
        assert_eq!(
            session.step(
                at(330),
                true,
                false,
                Some("100.330 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=ПРОПУСТИТЬ ВИДЕО?, title=)"),
            ),
            None
        );
        let space = session
            .step(at(400), true, false, None)
            .expect("space due after flush-lag retry window");
        assert_eq!(space, SkipAction { key: "space" });
        assert!(dispatch_cinematic_skip_key(&lease, space.key, |_| {}));
        session.mark_dispatched(at(400), space);

        // 4. Dialog::SendResult + trailing LotusCinematicInputFilter + auto-skipped Spawn_cin -> zero trailing `esc`.
        for (ms, line) in [
            (460, "100.460 Script [Info]: Dialog.lua: Dialog::SendResult(4)"),
            (490, "100.490 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Game/InputFilters/LotusCinematicInputFilter"),
            (494, "100.494 Sys [Info]: Cinematic /Layer60/Prefab1/Cinematic6 Stop(stopFromSkipped=1)"),
            (498, "100.498 Sys [Info]: Cinematic /Layer0/Prefab1/OrokinLotusCinematic0 Start, 1 scene(s), first: /Lotus/Animations/Cinematics/OrokinSpawn_cin.fbx"),
            (505, "100.505 Sys [Info]: Cinematic /Layer0/Prefab1/OrokinLotusCinematic0 Stop(stopFromSkipped=1)"),
            (510, "100.510 Input [Info]: InitMapping for all devices with bindings /Configs/EE.cfg/LotusWindows_KeyBindings and filter /Lotus/Types/Player/TennoInputFilter"),
        ] {
            assert_eq!(session.step(at(ms), true, false, Some(line)), None);
        }
        assert!(session.state().control_ready);
        assert!(session.is_ready());
        assert_eq!(session.step(at(1000), true, false, None), None);

        // 5. Unarmed launch-to-walk gap (>420 s arm window, walk_active = false):
        //    CmdShowPauseMenu + TopMenu.swf arrive, pending key clears without dropping self-heal.
        let t_gap = t0 + Duration::from_secs(425);
        assert_eq!(
            session.step(
                t_gap,
                true,
                false,
                Some("525.000 Sys [Info]: Executing command: /EE/Editor/ToolMenus/Commands/CmdShowPauseMenu"),
            ),
            None
        );
        assert_eq!(
            session.step(
                t_gap + Duration::from_millis(5),
                true,
                false,
                Some("525.005 Input [Info]: Subscribing for /Lotus/Interface/TopMenu.swf with input filter /EE/Types/Input/MenuInputFilter"),
            ),
            None
        );
        assert_eq!(
            session.step(t_gap + Duration::from_millis(220), true, false, None),
            None
        );
        assert_eq!(session.state().pending_skip_key, None);

        // 6. Once walk_active becomes true, pause-menu self-heal re-arms and fires `esc` once after 220 ms.
        let t_walk = t_gap + Duration::from_millis(300);
        assert_eq!(session.step(t_walk, true, true, None), None);
        assert_eq!(session.state().pending_skip_key, Some("esc"));
        assert_eq!(
            session.step(t_walk + Duration::from_millis(219), true, true, None),
            None
        );
        let heal = session
            .step(t_walk + Duration::from_millis(220), true, true, None)
            .expect("pause self-heal esc due");
        assert_eq!(heal, SkipAction { key: "esc" });
        assert!(dispatch_cinematic_skip_key(&lease, heal.key, |_| {}));
        session.mark_dispatched(t_walk + Duration::from_millis(220), heal);
        assert_eq!(
            session.step(t_walk + Duration::from_millis(700), true, true, None),
            None,
            "must not double-toggle pause menu"
        );

        // 7. Extraction + Mission Succeeded.
        let t_ext = t_walk + Duration::from_secs(2);
        assert_eq!(
            session.step(
                t_ext,
                true,
                true,
                Some("560.000 Sys [Info]: Cinematic /exit Start, 1 scene(s), first: /LotusDemoOutro_cin.fbx"),
            ),
            None
        );
        assert_eq!(
            session.step(
                t_ext + Duration::from_millis(50),
                true,
                true,
                Some("560.050 Script [Info]: EndOfMatch.lua: Mission Succeeded"),
            ),
            None
        );
        assert_eq!(
            session.finish_since(t0),
            Some(MissionOutcome::Succeeded(Some(460.0)))
        );
        assert_eq!(
            session.state().outcome,
            Some(MissionOutcome::Succeeded(Some(460.0)))
        );

        let mgr = lease.lock().unwrap();
        assert_eq!(
            mgr.backend().keys.as_slice(),
            &[
                (0x01, true),
                (0x01, false),
                (0x39, true),
                (0x39, false),
                (0x01, true),
                (0x01, false),
            ]
        );
    }

    #[test]
    fn session_unfocused_defers_dispatch_without_losing_skip_key() {
        let mut session = EeLogSession::new();
        let t0 = Instant::now();
        session.arm(t0, 77);

        assert_eq!(
            session.step(
                t0,
                false,
                false,
                Some("10.0 Sys [Info]: Cinematic /ship Start, 1 scene(s), first: /ShipApproachA_cin.fbx"),
            ),
            None
        );
        assert_eq!(
            session.step(t0 + Duration::from_millis(100), false, false, None),
            None
        );
        assert_eq!(session.state().pending_skip_key, Some("esc"));
        assert_eq!(
            session.step(t0 + Duration::from_millis(100), true, false, None),
            Some(SkipAction { key: "esc" })
        );
    }

    #[test]
    fn eelog_reopen_detects_file_replacement_even_when_new_file_is_larger() {
        let dir = std::env::temp_dir().join(format!(
            "wf_eelog_rotate_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("EE.log");
        let rotated = dir.join("EE.log.old");
        std::fs::write(&path, "1.0 Sys [Info]: old session\r\n").unwrap();

        let mut old_file = File::open(&path).unwrap();
        let pos = old_file.seek(SeekFrom::End(0)).unwrap();
        assert!(!should_reopen_eelog(&path, &old_file, pos), "unchanged file must not reopen");

        // Simulate Warframe restarting while warframe-tas holds the old handle: rename/replace EE.log
        // with a new file that is larger than the old pos (and contains Mission Succeeded).
        std::fs::rename(&path, &rotated).unwrap();
        std::fs::write(
            &path,
            "88.127 Sys [Info]: Cinematic /c Start, 1 scene(s), first: /Lotus/Animations/ShipApproachCorpusLargeC_cin.fbx\r\n\
             215.724 Script [Info]: EndOfMatch.lua: Mission Succeeded\r\n",
        )
        .unwrap();

        assert!(
            should_reopen_eelog(&path, &old_file, pos),
            "replaced EE.log must trigger reopen even when new file length >= old pos"
        );
        drop(old_file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_live_wave_defend_and_defense_reward_prompt_lifecycle() {
        let mut p = EeLogParser::default();
        let ev1 = p.observe("7323.052 Script [Info]: WaveDefend.lua: Defense wave: 12");
        assert_eq!(
            ev1,
            vec![EeLogEvent::WaveOrRoundCompleted {
                wave_or_round: 12,
                completed_rotations: 4,
            }]
        );
        // Duplicate "Starting wave 12" line must not emit a second event.
        assert!(p
            .observe("7323.053 Script [Info]: WaveDefend.lua: Starting wave 12, spawning a total of 30 tier-5 enemies")
            .is_empty());
        assert_eq!(p.state().completed_waves, 12);
        assert_eq!(p.state().completed_rotations, 4);

        // Multiple lines fire when DefenseReward opens; prompt_seq must increment once.
        let open_ev = p.observe("7339.134 Sys [Info]: Created /Lotus/Interface/DefenseReward.swf");
        assert_eq!(
            open_ev,
            vec![EeLogEvent::EndlessRotationPrompt {
                completed_rotations: 4,
                wave_or_round: 12,
            }]
        );
        assert!(p.state().endless_prompt_open);
        assert_eq!(p.state().endless_prompt_seq, 1);

        assert!(p
            .observe("7339.134 Game [Info]: Received request to open continue mission screen.")
            .is_empty());
        assert!(p
            .observe("7339.138 Input [Info]: Subscribing for /Lotus/Interface/DefenseReward.swf with input filter /Lotus/Interface/PvpTeamSelectInputFilter")
            .is_empty());
        assert_eq!(p.state().endless_prompt_seq, 1);

        // Closing resets endless_prompt_open cleanly.
        p.observe("7341.250 Game [Info]: Received request to close continue mission screen.");
        assert!(!p.state().endless_prompt_open);

        // Next rotation opens prompt_seq = 2.
        p.observe("7400.000 Script [Info]: WaveDefend.lua: Defense wave: 15");
        assert_eq!(p.state().completed_waves, 15);
        p.observe("7415.000 Game [Info]: Received request to open continue mission screen.");
        assert!(p.state().endless_prompt_open);
        assert_eq!(p.state().endless_prompt_seq, 2);
        p.observe("7417.000 Script [Info]: DefenseReward.lua: DefenseReward::TransitionOut");
        assert!(!p.state().endless_prompt_open);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn eelog_override_wins_and_fallback_used_only_without_it() {
        let discovered = || Some(std::path::PathBuf::from("/discovered/EE.log"));
        assert_eq!(
            resolve_eelog_path(Some("/raw/EE.log".into()), discovered),
            Some(std::path::PathBuf::from("/raw/EE.log"))
        );
        assert_eq!(
            resolve_eelog_path(None, discovered),
            Some(std::path::PathBuf::from("/discovered/EE.log"))
        );
        assert_eq!(resolve_eelog_path(None, || None), None);
    }
}

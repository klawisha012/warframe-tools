use super::{key_to_scancode, send_scan, Shared};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

static ARMED: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
static CONTROL: Mutex<Option<Instant>> = Mutex::new(None);
#[derive(Clone, Copy)]
pub(super) enum MissionOutcome {
    Succeeded(Option<f64>),
    Failed,
}

static FINISH: Mutex<Option<(Instant, MissionOutcome)>> = Mutex::new(None);

pub(super) fn arm(pid: u32) {
    *ARMED.lock().unwrap() = Some((Instant::now(), pid));
}

pub(super) fn ready() -> bool {
    let armed = *ARMED.lock().unwrap();
    armed.zip(*CONTROL.lock().unwrap()).is_some_and(|((start, _), control)| control >= start)
}

pub(super) fn finish_since(start: Instant) -> Option<MissionOutcome> {
    FINISH.lock().unwrap().filter(|(when, _)| *when >= start).map(|(_, outcome)| outcome)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene { Approach, Landing, Extraction }

#[derive(Default)]
struct Clock {
    scene: Option<(Scene, String)>,
    awaiting_control: bool,
    control: Option<f64>,
    extraction: Option<f64>,
    success: bool,
    failed: bool,
    key: Option<&'static str>,
    skip_requested: bool,
}

impl Clock {
    fn observe(&mut self, line: &str) {
        let Some((stamp, msg)) = line.trim_end().split_once(' ') else { return };
        let Ok(t) = stamp.parse::<f64>() else { return };
        if let Some(event) = msg.strip_prefix("Sys [Info]: Cinematic ") {
            if let Some((id, details)) = event.split_once(" Start, ") {
                let asset = details.rsplit('/').next().unwrap_or("");
                let scene = if asset.starts_with("ShipApproach") {
                    *self = Self::default();
                    Scene::Approach
                } else if asset.ends_with("Spawn_cin.fbx") {
                    self.control = None;
                    Scene::Landing
                } else if asset == "LotusDemoOutro_cin.fbx" {
                    self.extraction = Some(t);
                    Scene::Extraction
                } else {
                    self.scene = None;
                    self.key = None;
                    return;
                };
                self.scene = Some((scene, id.to_owned()));
                self.skip_requested = false;
                self.key = None;
            } else if let Some((id, _)) = event.split_once(" Stop(") {
                if let Some((kind, active)) = &self.scene {
                    if id == active {
                        self.awaiting_control = *kind == Scene::Landing;
                        self.scene = None;
                        self.key = None;
                    }
                }
            }
        } else if msg.starts_with("Input [Info]: InitMapping ") {
            if msg.ends_with("/TennoInputFilter") && self.awaiting_control {
                self.control = Some(t);
                self.awaiting_control = false;
            } else if msg.ends_with("/LotusCinematicInputFilter") && self.scene.is_some() && !self.skip_requested && self.key.is_none() {
                self.key = Some("esc");
            }
        } else if msg.contains("Dialog::CreateOkCancel(description=") {
            self.key = None;
            if self.scene.is_some() && (msg.contains("description=ПРОПУСТИТЬ ВИДЕО?,")
                || msg.to_ascii_lowercase().contains("description=skip cinematic?,")) {
                self.key = Some("enter");
            }
        } else if msg.contains("Dialog::SendResult(") {
            self.key = None;
        } else if msg.ends_with("EndOfMatch.lua: Mission Succeeded") {
            self.success = true;
        } else if msg.ends_with("EndOfMatch.lua: Mission Failed") {
            self.failed = true;
        }
    }

    fn gameplay_s(&self) -> Option<f64> {
        let elapsed = self.extraction? - self.control?;
        (self.success && elapsed >= 0.0).then_some(elapsed)
    }
}

pub(super) fn start(shared: Arc<RwLock<Shared>>) {
    std::thread::spawn(move || {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
        let path = std::path::PathBuf::from(local).join("Warframe/EE.log");
        loop {
            let Ok(mut file) = File::open(&path) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let Ok(mut pos) = file.seek(SeekFrom::End(0)) else { return };
            let mut reader = BufReader::new(file);
            let mut clock = Clock::default();
            let mut bytes = Vec::new();
            let mut key_due = Instant::now();
            loop {
                match reader.read_until(b'\n', &mut bytes) {
                    Ok(0) => {
                        if reader.get_ref().metadata().map_or(true, |m| m.len() < pos) { break; }
                        if let Some(key) = clock.key.filter(|_| Instant::now() >= key_due) {
                            let armed = ARMED.lock().unwrap().filter(|(t, _)| t.elapsed() < Duration::from_secs(90));
                            let current_pid = shared.read().unwrap().snapshot.as_ref().map(|s| s.pid);
                            let pid = current_pid.or(armed.map(|(_, pid)| pid));
                            if armed.is_some() || crate::walk::active() {
                                if let Some(scan) = key_to_scancode(key).filter(|_| pid.is_some_and(crate::aim::game_focused)) {
                                    send_scan(scan, true);
                                    std::thread::sleep(Duration::from_millis(90));
                                    send_scan(scan, false);
                                    clock.skip_requested = true;
                                    clock.key = None;
                                }
                                key_due = Instant::now() + Duration::from_millis(150);
                            } else {
                                clock.key = None;
                            }
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    Ok(n) => {
                        pos += n as u64;
                        if bytes.last() == Some(&b'\n') {
                            let succeeded_before = clock.success;
                            let failed_before = clock.failed;
                            let control_before = clock.control;
                            let key_before = clock.key;
                            clock.observe(&String::from_utf8_lossy(&bytes));
                            if clock.control.is_some() && clock.control != control_before {
                                *CONTROL.lock().unwrap() = Some(Instant::now());
                            }
                            if let Some(key) = clock.key.filter(|_| clock.key != key_before) {
                                key_due = Instant::now() + Duration::from_millis(if key == "enter" { 160 } else { 80 });
                            }
                            if clock.success && !succeeded_before {
                                *FINISH.lock().unwrap() = Some((Instant::now(), MissionOutcome::Succeeded(clock.gameplay_s())));
                            } else if clock.failed && !failed_before {
                                *FINISH.lock().unwrap() = Some((Instant::now(), MissionOutcome::Failed));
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
        let mut c = Clock::default();
        for line in [
            "1 Sys [Info]: Cinematic /ship Start, 1 scene(s), first: /ShipApproachA_cin.fbx",
            "2 Input [Info]: InitMapping filter /LotusCinematicInputFilter",
            "2.1 Script [Info]: Dialog::CreateOkCancel(description=ПРОПУСТИТЬ ВИДЕО?, title=)",
        ] { c.observe(line); }
        assert_eq!(c.key, Some("enter"));
        for line in [
            "3 Sys [Info]: Cinematic /ship Stop(stopFromSkipped=1)",
            "3 Input [Info]: InitMapping filter /TennoInputFilter",
            "3 Sys [Info]: Cinematic /spawn Start, 1 scene(s), first: /OrokinSpawn_cin.fbx",
            "3.1 Sys [Info]: Cinematic /spawn Stop(stopFromSkipped=1)",
            "3.1 Input [Info]: InitMapping filter /TennoInputFilter",
            "70 Sys [Info]: Cinematic /exit Start, 1 scene(s), first: /LotusDemoOutro_cin.fbx",
        ] { c.observe(line); }
        assert_eq!(c.gameplay_s(), None);
        c.observe("70.1 Script [Info]: EndOfMatch.lua: Mission Succeeded");
        assert_eq!(c.gameplay_s(), Some(66.9));
    }
}

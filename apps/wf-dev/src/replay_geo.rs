//! Headless `WFS3` 3D geometry CLI subcommands (`wf-dev replay audit`, `wf-dev replay raycast`).

use crate::replay;

pub fn handle_replay_audit(
    _store: &replay::ReplayStore,
    _args: &[String],
    _json_mode: bool,
) -> Result<(), String> {
    Err("подкоманда `replay audit` ещё не реализована (см. #88)".into())
}

pub fn handle_replay_raycast(
    _store: &replay::ReplayStore,
    _args: &[String],
    _json_mode: bool,
) -> Result<(), String> {
    Err("подкоманда `replay raycast` ещё не реализована (см. #88)".into())
}

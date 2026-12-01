# Unified `wf-dev` Diagnostics API and Offline Run Replay Analysis

Status: accepted

`warframe-tas` becomes a first-class server for `wf-dev` alongside `warframe-overlay`: when `--port` and `WF_DEV_PORT` are unset, `wf-dev` probes `17845` (`warframe-tas`) first and falls back to `47291` (`warframe-overlay`), with explicit `--target tas|overlay` override. Diagnostic endpoints (`route --audit`, `world`, `objects`, `raycast`, `map`, `screenshot`, `trace/*`, `dump`, read-only `tiles stats`) share common rendering, raycast, and **Stall Hotspot** analysis helpers across both binaries, while `GET/POST /tune` moves to a server-validated dynamic `key=val` map so one CLI tunes both `TasMpcConfig` (`warframe-tas`) and `TuneParams` (`warframe-overlay`).

In `WFR1` **Run Replay** streams, `RouteSnapshot` records only the macro route on real rebuilds (with canonical `rebuild_reason`), `arc_probes` holds the chosen local MPC trajectory, and **Decision Frame** records top-5 planner `candidates` (with scores and rejection reasons), real **Camera Arbiter** `cam_vel`/`cam_accel`, `active_barrier`, and real `weapon_slot`. `replay_id` is the primary key linking `RunResponse`, `runs.jsonl`, and `meta.json` (which also stores `mission`, final `stop_reason`, **Gameplay time**, `git_rev`, and summary metrics). A 10 s **Attach Gap** grace window keeps transient `detached` drops inside the same **Run Replay** with an `attach_gap` event, and replay rotation uses separate pools (`30` normal + `20` auto-protected anomaly runs, `3 GiB` cap) with manual `pin`/`unpin`. Offline `wf-dev replay` subcommands (`list`, `report`, `hotspots`, `slice --t|--hotspot [--map]`, `diff`, `batch` with cross-run **Tile** **Stall Hotspot** ranking, `pin`/`unpin`, `open`) expose the full replay corpus to agents without launching the game or GUI.

## Considered Options

- **Separate `wf-tas-dev` / `wf-replay-cli` binaries**: avoids touching `wf-dev`, but fragments agent workflows, duplicates HTTP/JSON plumbing, and forces agents to guess which tool inspects live vs recorded runs.
- **Keep typed `TuneParams` in `wf-dev`**: simpler client parsing, but forces `warframe-tas` to either fake legacy `walk_core` fields or maintain a parallel tuning command.
- **Keep per-frame `RouteSnapshot` in `warframe-tas`**: zero change to `build_replay_records`, but bloats `frames.bin` 3–5× (176k routes for 176k frames) and hides real macro-route rebuilds.
- **Single flat 30-run rotation pool**: simpler cleanup, but routine successful runs evict rare timeout/exterminate/detach anomalies before diagnosis.

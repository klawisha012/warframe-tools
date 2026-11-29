# Self-Contained Run Replays and Native `wf-replay` Viewer

Status: accepted

Every autonomous bot run (via `wf-dev` or overlay hotkey) automatically records a self-contained **Run Replay** directory under `%LOCALAPPDATA%\warframe-overlay\replays\<run_id>\` with size/count rotation (default 30 runs or 2 GB, with `Pinned` protection). Each replay stores a `WFS1`-compatible world snapshot (`world.wfs`, versioned to `world_vN.wfs` only if level geometry reloads mid-run), an append-only stream of **Decision Frames** flushed periodically at the **Movement Core** tick rate (capturing player state, **Maneuver Planner** candidate evaluations and rejection reasons, route versions with rebuild reasons, **Camera Arbiter** ownership, combat/aim context, **Interactive Barriers**, and **Dynamic Obstacle** deltas), and `meta.json`. The existing 100 Hz `recording.rs` stream remains separate so physics calibration (`fit()`) is unaffected. Playback and inspection live in a dedicated Rust binary (`wf-replay`) in the same Cargo workspace using the already-present `eframe`/`glow` stack: a synchronized 2D **Navigation Mesh** panel (top-left), a **Decision Frame** inspector (bottom-left), a 3D OpenGL viewport (right), and an event-annotated timeline scrubber (bottom), with **Counterfactual Rollout** (ghost overlay from `wf-sim` starting at any frame) and direct `.wfscene` support.

## Considered Options

- **Local web viewer (HTTP server + Three.js / Canvas 2D)**: richer browser ecosystem, but introduces a separate JS/Node toolchain and JSON/WebGL serialization boundary for binary `NavSnap` and `GeometrySnap` structures already native to `wf_nav`.
- **Tab inside `warframe-overlay`**: avoids a new binary, but risks adding GPU/memory overhead to the live game overlay and couples offline inspection to the game process lifecycle.
- **Deduplicate replay geometry via `cache/` references**: reduces disk usage, but breaks replays whenever tile caches are pruned or rebuilt and prevents sharing a run as a single folder.
- **Merge into 100 Hz `recording.rs`**: single file format, but couples decision telemetry to physics-fitter sampling and adds redundant frames between **Movement Core** ticks.

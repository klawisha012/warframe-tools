# Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide

Status: accepted

Parkour action selection inside Movement Core replaces the stateless 50 Hz `if / else if` ladder with a two-stage Maneuver Planner and explicit Maneuver Commitment state machine (`Grounded` → `Launching` → `Airborne` → `Recovery`). Candidate maneuvers (`Sprint`, `Ground Roll`, `Bullet Jump`, `BJ + Air Roll`, `Climb BJ + DJ`, `Jump`) first pass physical feasibility gates sized to actual maneuver travel distance (`Ballistic Arc Check`, upcoming turn/doorway horizon, confirmed 2-tick grounding, and no `Ground Roll` slot-stealing while the camera is aligning for a clear `Bullet Jump`), then compete on effective route-progress rate (`Δs / Δt`). Once committed, a maneuver runs to completion unless interrupted by a mission phase switch, unexpected Dynamic Obstacle / imminent collision (`Air Redirect`), or `aim.rs` combat takeover. Heavy-landing recovery replaces `Hard Landing Roll` with a timed `Landing Slide` (`Ctrl`), and `walk.rs` dispatches `Ctrl`/`Space`/`Shift` pulses through a non-blocking sequencer instead of synchronous `thread::sleep` calls.

## Considered Options

- **Rule-only FSM without scoring**: eliminates 50 Hz flicker, but hardcodes priority between overlapping maneuvers (`Sprint`, `Ground Roll`, `Bullet Jump`) instead of comparing actual route progress `Δs / Δt`.
- **Multi-step receding-horizon search (MPC)**: can optimize 2–3 maneuvers ahead, but adds simulation complexity and tuning burden disproportionate to 50 Hz Warframe corridor traversal.
- **Keep `Hard Landing Roll` and blocking `walk.rs` sleeps**: smaller diff, but locks the player into roll recovery on high drops and stalls `WASD` and `Camera Arbiter` for 38–58 ms on every parkour tap.

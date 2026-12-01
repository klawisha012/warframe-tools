# Unified Movement Core for Live Gameplay and Offline Simulation

Status: superseded by ADR-0016

All navigation steering, obstacle avoidance, parkour sequencing, and camera-smoothing decisions live in a single pure Movement Core shared identically by the live overlay and the offline simulator (`wf-sim`). The live runner (`walk.rs`) is reduced to a thin adapter for snapshot polling and Win32 input dispatch. Previously, live logic in `walk.rs` and simulation logic in `walk_core.rs` diverged, preventing offline reproduction and regression testing of real wall-snag and camera-jitter fixes.

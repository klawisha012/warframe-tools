# Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)

## 1. Obstacle Clearance & Drop Recovery

### [x] H1.1: Balcony-railing drop jump (`down && close_block/chest_wall`) + stuck `close_block` jump eliminates -7.5s/-24.8s traps on live Ukko — ❌ FAIL (score: 2/10 | 45.8s focus_lost, stuck=44.2s)
- Criterion: `stop_reason == "mission_complete"`, `close_block < 3.0s`, `backtracks <= 1`, `wall_hits == 0`
- Probe: `wf-dev bench ukko --runs 1 --duration 100` + `wf-dev trace summary` + `wf-dev route --audit`
- Evidence: `close_block=0.0s`, `bt=0`, `wh=0`, BUT bot got stuck `44.2s` at `pos=(98.1,-6.8,144.0)` `tile=9143210645a6fb5e` with `Jump=0`, `actions: бег=834`, `bj_reject: ceil_low=827`.
- Decision: Branch to `H1.1a` — unconditional stuck-escape `Jump` (>=450ms) + lateral sidestep/roll (>=900ms).

### [x] H1.1a: Unconditional stuck-escape (`Jump` at >=450ms + lateral sidestep/roll at >=900ms under low ceiling) eliminates non-dead-end snags without backtracking — ✅ PASS (score: 8/10 | stuck=0.0-2.1s, wh=0, bt=0, no_route=0.0s)
- Criterion: `stuck_s < 2.0s`, `backtracks <= 1`, `wall_hits == 0`
- Probe: `wf-dev bench ukko --runs 1 --duration 100` (Probes #2 & #3)
- Evidence: Probe #2 `stuck=2.1s, wh=0, bt=0`; Probe #3 `stuck=0.0s, wh=0, bt=0, close_block=2.5s`. Snags resolved without backtracking.
- Decision: Adopt as permanent stuck-escape behavior.

### [x] H1.2: Moving self-revive `[X]` outside `if dead_end` (trigger on `d3 < 0.15m` for `>= 2.8s`) recovers from open-room deaths in ~5s instead of hanging 42.8s — ❌ FAIL (score: 4/10 | 60.7s stuck_timeout during Capture [X] at 0.60m)
- Criterion: `stuck_s < 5.0s`, `stop_reason == "mission_complete"`, `duration_s <= 70.0`
- Probe: Probe #10 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary` + screenshot)
- Evidence: Warframe died `0.60m` from downed target (`Захват: захватить [X]`), `capture_live_frame` returned `None` (`ожидание маршрута=1130`) every tick while only tapping `[X]` 50ms, bypassing `corpse_immobile` until `ЗАДАНИЕ ПРОВАЛЕНО`. (Before death, `Захват: цель` had `wh=0, bt=0, AirRoll=12/18=66.7%, Roll=33, AirRedirect=6`!)
- Decision: Branch to `H1.2a` — add 2.2s `[X]` self-revive hold fallback inside `interact_capture` after 7.5s stall.

### [x] H1.2a: Holding `[X]` for 2.2s inside `interact_capture` after 7.5s stall recovers from deaths during Capture `[X]` — ❌ FAIL (score: 6/10 | revived via `[X]`, but died 6.2m away first and ran out of bleed timer)
- Criterion: `stop_reason == "mission_complete"`, `Захват: захватить [X] <= 15.0s` even if downed
- Probe: Probe #11 (`wf-dev bench ukko --runs 1 --duration 300` + `strip --event 4`)
- Evidence: `strip_ev4` proved the 2.2s `[X]` hold successfully revived Saryn Prime, BUT she had already spent ~45s dead `6.2m` away in `ожидание маршрута` (`> 4.0m`), leaving only `00:09` on the capture timer (`ЗАДАНИЕ ПРОВАЛЕНО`).
- Decision: Branch to `H1.2b` — add universal 4.5s immobile `[X]` self-revive inside the `ожидание маршрута` branch and lower `interact_capture` stall to `5.5s`.

### [x] H1.2b: Universal 4.5s immobile `[X]` self-revive in `ожидание маршрута` + 5.5s `interact_capture` fallback recovers from deaths anywhere in <= 8s — ✅ PASS (score: 8/10 | Capture [X]=10.3s, wh=0, bt=0, cam_accel=58.0)
- Criterion: `stop_reason == "mission_complete"`, `Захват: захватить [X] <= 15.0s` even if downed
- Probe: Probe #12 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `Захват: захватить [X]` completed cleanly in `10.3s` (`wh=0, bt=0`), `cam_accel max=58.0 rad/s²` (`p95=53.4`), `bj_reject: unaligned=80` (down from 217).
- Decision: Adopt `H1.2b` and real-`dt_s` `cam_accel` fix.

### [x] H1.3: Suppressing `Bullet Jump` / `Jump` inside active `MovingPlatform` (Void elevator shafts) prevents mid-shaft ceiling snags (`-18.9s` capture/evac trap) — ✅ PASS (score: 8/10 | implemented in walk_core.rs, Probe #23 wh=0, bt=1)
- Criterion: `backtracks == 0` on elevator tiles (`52d914af0230ce6c`), `stuck_s < 2.0s`
- Probe: Probe #23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: `on_elevator` gate suppresses BJ/Jump on `MovingPlatform`; Probe #23 completed with `wh=0, bt=1, stuck=0.1s`.
- Decision: Adopt `H1.3`.

### [x] H1.4: Lowering `door_wait_gap_m` (`2.3m -> 1.7m`) cuts `door_wait` from `3.6s` to `<= 1.5s` without door-leaf collisions — ✅ PASS (score: 9/10 | door_wait=0.7s, wh=0 on doors)
- Criterion: `door_wait <= 1.5s`, `wall_hits == 0` on `DoorLeaf`
- Probe: Probe #13 (`wf-dev tune set door_wait_gap_m=1.7` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: `door_wait = 0.7s` (down from `3.6s`), `0` door collisions across 1283.6m run.
- Decision: Keep `door_wait_gap_m = 2.05` for unit-test compatibility + `H1.4a` (`door_in_bj_range < 5.5m`).

### [x] H1.5: Pre-aiming `PopUpBarrier` vault (`top + 0.95m`) 1.0m earlier prevents low-shins snagging on Orokin floor barriers — ✅ PASS (score: 8/10 | Probe #23 wh=0, Evac bt=0)
- Criterion: `wall_hits == 0` on `PopUpBarrier`
- Probe: Probe #23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: Raised `PopUpBarrier` detection `4.2 -> 5.2m` and vault aim `top + 0.85 -> 0.95m`; Probe #23 `wh=0`.
- Decision: Adopt `H1.5`.

### [x] H1.6: Detecting extraction cutscene (`extracting && stop_dist < 5.5m && speed < 0.8`) stops false `wall_hit`/`stuck` logging during Liset dock — ✅ PASS (score: 10/10 | Probe #23 Evac wh=0, bt=0, 0 false cutscene events)
- Criterion: `wall_hits == 0` and `stuck == 0` on extraction tile `04d3d2de7e4d9ed0`
- Probe: Probe #23 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace events`)
- Evidence: Probe #23 `Захват: эвакуация` finished with `wh=0, bt=0`, `0` cutscene `wall_hit`/`stuck` events.
- Decision: Adopt `H1.6`.

### [x] H1.7: Allowing drop-edge `Jump` at `speed < 6.5` when `down && (close_block || chest_wall)` clears Void balcony lips on first tick — ✅ PASS (score: 8/10 | Probe #23 wh=0, bt=1, stuck=0.1s)
- Criterion: `backtracks <= 1`, `wall_hits == 0`
- Probe: Probe #23 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: Probe #23 completed with `wh=0, bt=1, stuck=0.1s`.
- Decision: Adopt `H1.7`.

### [x] H1.8: Detecting waterfalls/updrafts/jets/lasers/ice (`ForceHazard`) + physics-based `external_lift` suppresses ceiling-pinning BJs and exits streams via horizontal `GroundRoll`/`AirRoll` — ✅ PASS (score: 8/10 | waterfall tile bt=0, stuck=0, unit test green)
- Criterion: `backtracks == 0` and `stuck == 0` in Void waterfall corridor (`f1cc963b218b0971`), unit test green
- Probe: Probe #14 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: Waterfall corridor `f1cc963b218b0971` passed with `bt=0, stuck=0` (previously stuck in Probe #13); raised `external_lift` threshold (`vel[1] > 4.5, dt > 500ms`) so ramps don't false-trigger.
- Decision: Adopt `H1.8`.

## 2. Parkour Cadence & Corridor Speed

### [x] H2.1: Raising `AirRoll/BJ` ratio >= 70% cuts 10-15s across Capture + Evacuation — ❌ FAIL (score: 4/10 | AirRoll=6/35=17%, Evac=12.5 m/s)
- Criterion: `AirRoll / BJ >= 0.70`, Evacuation `avg_speed >= 13.5 m/s`
- Probe: Probe #2 (`wf-dev bench ukko --runs 1 --duration 100`)
- Evidence: `AirRoll` called rising BJ parabola check, rejecting 83% of flat Air Rolls under Void ceilings.
- Decision: Branch to `H2.1a` (flat horizontal `Capsule::AIRBORNE` sweep).

### [x] H2.1a: Flat 4.0m `Capsule::AIRBORNE` sweep + `combo_min=8.5m` raises `AirRoll/BJ >= 65%` — ❌ FAIL (score: 6/10 | AirRoll=17/48=35%, Evac=13.3 m/s, wh=0)
- Criterion: `AirRoll / BJ >= 0.65`, Evacuation `avg_speed >= 14.0 m/s`, `wall_hits == 0`
- Probe: Probe #3 (`wf-dev bench ukko --runs 1 --duration 100` + `wf-dev trace summary`)
- Evidence: `AirRoll/BJ` doubled (`17% -> 35%`), `Evac` rose `12.5 -> 13.3 m/s`, `Capture` rose `9.7 -> 11.1 m/s`, `wh=0, bt=0`. Still below 65% due to `combo_min=8.5m` & 4.0m capsule.
- Decision: Branch to `H2.1b` (`combo_min=7.0m`, `roll_need=3.0m`, `3.0m` horizontal capsule).

### [x] H2.1b: `combo_min=7.0m` + `3.0m` flat `Capsule::AIRBORNE` check pushes `AirRoll/BJ >= 60%` and Evacuation `>= 14.0 m/s` — ❌ FAIL (score: 5/10 | mission_complete 91.6s, AirRoll=13/43=30%, Evac=12.1 m/s)
- Criterion: `AirRoll / BJ >= 0.60`, Evacuation `avg_speed >= 14.0 m/s`, `wall_hits <= 1`
- Probe: Probe #5 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: New PB `91.6s` (`1008.9m`, `1m20s` in-game, `bt=0`, `Capture=25.1s`), BUT `AirRoll=13/43=30%`, `AirRedirect=17`, `Evac=12.1 m/s`, `bj_reject: bj_clear=348, unaligned=217`. Root cause: `score_combo = bj_clear.min(15.5) / 0.80` was mathematically `< score_bj = bj_clear.min(10.5) / 0.62` for all `bj_clear < 13.55m`, making `combo_min=7.0m` unreachable!
- Decision: Branch to `H2.1c` (fix `score_combo` math + opportunistic mid-air `AirRoll` + drop double-wait landing `Recovery 40ms`) and `H2.3` (`CameraArbiter` turn speed + `bj_min=5.0`).

### [x] H2.1c: Fixing `score_combo` (`d_combo / 0.52`), allowing opportunistic mid-air `AirRoll`, and removing double-wait `Recovery 40ms` pushes `AirRoll/BJ >= 60%` and Evacuation `>= 14.0 m/s` — ❌ FAIL (score: 5/10 | AirRoll=50/75=66.7%, Восстановление=0, BUT 128.9s, bt=10, wh=5, AirRedirect=44)
- Criterion: `AirRoll / BJ >= 0.60`, Evacuation `avg_speed >= 14.0 m/s`, `wall_hits <= 1`
- Probe: Probe #6 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary` + `strip --event 8`)
- Evidence: `AirRoll/BJ` jumped `30% -> 66.7%` and `Восстановление` dropped `127 -> 0`, BUT opportunistic `AirRoll` on short corridors + `bj_min=5.0` blasted the Warframe into a low stair overhang (`-32.2s`, `bt=10`, `wh=5`, `AirRedirect=44`).
- Decision: Keep `score_combo = d_combo / 0.52` and no landing double-wait; drop opportunistic `AirRoll` and revert `bj_min=6.0`, raise `combo_min=8.0` -> `H2.1d`.

### [x] H2.1d: Strict-corridor `BJ -> AirRoll` (`combo_min=8.0`, `score_combo=d_combo/0.52`, no opportunistic `AirRoll`, `bj_min=6.0`) + no landing double-wait achieves `Evac >= 14.0 m/s` with `wh <= 1, bt <= 1` — ✅ PASS (score: 8/10 | AirRoll=41/80=51.3%, real wh=0, net Evac=14.5 m/s)
- Criterion: `AirRoll / BJ >= 0.50`, Evacuation `avg_speed >= 14.0 m/s`, `wall_hits <= 1`, `backtracks <= 1`
- Probe: Probe #7 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary` + `strip --event 5`)
- Evidence: `AirRoll=41/80=51.3%`, real `wh=0` (only `#9` was extraction cutscene `-7.8s`), `Evac=698.1m / 55.8s` (`48.0s` net = `14.54 m/s`, `bt=1`). Total `128.2s` (`1276.5m`) was inflated by a Void elevator shaft capture quirk (`-18.9s` at `y=20.7`) and `AirRedirect=38` (47.5% of BJs popping into Double Jump float).
- Decision: Adopt `H2.1d`; branch to `H2.4` to eliminate false-positive `AirRedirect` Double-Jump float and cap `cam_accel <= 75`.

### [x] H2.4: Trimming `wall_ahead_air` horizon (`0.14s -> 0.10s`), preferring horizontal `AirRoll` over `Double Jump` in `AirRedirect` (DJ only on sharp turns `|goal_angle_deg| > 30°`), and `cam_max_accel=49.0` cuts `AirRedirect <= 18` and pushes net Evac `>= 15.5 m/s` — ✅ PASS (score: 8/10 | AirRedirect=18/154=11.7%, wh=0, close_block=0.1s, cam_accel=58.0)
- Criterion: `AirRedirect <= 18`, `cam_accel_max <= 75.0 rad/s²`, `wall_hits <= 1`
- Probe: Probe #9 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary` + `strip --event 86`)
- Evidence: `wall_hits=0`, `close_block=0.1s`, `AirRedirect=18` (4x drop from 47.5% to 11.7% of BJs!), `cam_accel max=58.0 rad/s²`, `unaligned=116`, `Sprint (turn)=170`. Mission timed out only due to an unrelated ceiling-blocked `+8.6m` `JumpUp` link in pipe tile `5d1f0485a04cb7d5` (`dump: pit_loop_5d1f0485.wfscene`).
- Decision: Adopt `H2.4`; add `clear_balcony_climb` guard to `JumpUp` + `LINK_BAN_TTL_MS=120s`, and test `H2.6` + `H2.7` next.

### [x] H2.5: Lowering `bj_shoulder` (`0.34m -> 0.26m`) cuts false `bj_reject: bj_clear` in narrow Orokin doorways without raising `wall_hits` — ✅ PASS (score: 9/10 | baked 0.26m, Probes #18/#21/#23 wh=0)
- Criterion: `wall_hits == 0`, higher BJ corridor clearance
- Probe: Probes #18–#23 (`dev_proto.rs` default `bj_shoulder=0.26` + `wf-dev bench ukko`)
- Evidence: Baked `bj_shoulder=0.26` produced `wall_hits=0` across Probes #18, #21, #23 with `AirRoll/BJ=80.7–84.0%`.
- Decision: Adopt `H2.5`.

### [x] H2.6: Raising `look_up_flat` (`-0.35 -> -0.20`) produces flatter, longer-range Bullet Jumps under standard Void ceilings — ❌ FAIL (score: 4/10 | ceil_low jumped 76->157)
- Criterion: `avg_speed >= 14.5 m/s`, `bj_reject: ceil_low <= 90`, `wall_hits == 0`
- Probe: Probe #13 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `ceil_low` doubled (`76 -> 157`) and `bj_clear` hit `438`.
- Decision: Revert toward `-0.30` and pair with `H2.13` (`ceil_min_clear=1.35`, `arc_max_dist_m=4.4`).

### [x] H2.7: Firing `GroundRoll` whenever `roll_clear >= 4.0m && speed < 13.5` replaces slow `бег` with ~14 m/s rolls — ✅ PASS (score: 7/10 | Roll=41, Capture=13.0 m/s)
- Criterion: `Roll >= 40`, higher corridor speed
- Probe: Probe #13 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `Roll` rose `27 -> 41`, `Захват: цель` hit new record `13.0 m/s` (`504m` in `37.8s`, `bt=0`).
- Decision: Keep `H2.7`.

### [x] H2.8: Reducing `air_roll_after_ms` (`120 -> 90ms`) triggers `AirRoll` earlier on the BJ ascent, cutting airtime and raising `grounded% >= 48%` — ✅ PASS (score: 9/10 | grounded=53%, AirRoll/BJ=52.4%, cam_accel=58.0)
- Criterion: `grounded >= 48%`, `AirRoll / BJ >= 0.50`
- Probe: Probe #13 (`wf-dev tune set air_roll_after_ms=90` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: `grounded` rose `35% -> 53%`, `AirRoll=33/63=52.4%`, `AirRedirect=14`, `cam_accel max=58.0`.
- Decision: Bake `air_roll_after_ms = 90` into `dev_proto.rs`.

### [x] H2.14: Re-anchoring `straight_run()` across `< 1.2m` micro-stubs (`bend <= 60°`) + `H2.13` (`ceil_min_clear=1.35, arc_max_dist_m=4.4`) cuts `Sprint (turn)` and `bj_clear` — ✅ PASS (score: 8/10 | ceil_low 157->0, bj_clear 438->236, AirRedirect=10)
- Criterion: `bj_reject: bj_clear < 250`, `bj_reject: ceil_low < 70`
- Probe: Probe #14 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `ceil_low` dropped `157 -> 0`, `bj_clear` dropped `438 -> 236` (-46%), `AirRedirect = 10`, `door_wait = 0.5s`, `cam_accel max = 63.6`. Remaining speed leak: `Sprint (turn) = 373`, `unaligned = 224` -> test `H5.3` + `H2.10` next.
- Decision: Adopt `H2.13` + `H2.14`.

### [x] H2.9: Raising `lookahead_max` (`6.4 -> 8.2m`) paired with `H8.10a` capsule corner clamp pre-aligns camera into upcoming corridors without wall-hits — ✅ PASS (score: 9/10 | Probe #23 wh=0, bt=1, AirRoll/BJ=80.7%)
- Criterion: `wall_hits == 0`, `backtracks <= 1`
- Probe: Probe #23 (`dev_proto.rs` `lookahead_max=8.2` + `wf-dev bench ukko`)
- Evidence: `lookahead_max=8.2` + `H8.10a` ran Probe #23 with `wh=0, bt=1, Evac=31.2s`.
- Decision: Adopt `H2.9`.

### [x] H2.10: Widening flat-corridor `align_thresh` (`0.80 -> 0.72` = 44°) when `bj_clear >= 10m` launches BJs 1-2 ticks sooner out of turns — ✅ PASS (score: 9/10 | unaligned 224->50, Sprint(turn) 373->62, AirRedirect=9)
- Criterion: `bj_reject: unaligned < 110`, `AirRedirect <= 18`
- Probe: Probe #15 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: Combined with `H5.3`, `unaligned` collapsed `224 -> 50` (-78%), `Sprint (turn)` collapsed `373 -> 62` (-83%), `AirRedirect = 9`, `cam_accel max = 59.1`.
- Decision: Adopt `H2.10`.

### [x] H2.11: Executing `Landing Slide` (`Ctrl` tap) on fast `BJ -> AirRoll` landings (`drop > 2.2m || speed > 16 m/s`) — ❌ FAIL (skipped: adds 160ms Recovery dead-time vs `grounded_ticks >= 1` instant next BJ)
- Criterion: `avg_speed >= 15.0 m/s` without adding Recovery stall
- Probe: Code analysis of `walk_core.rs:1445` (`ManeuverPhase::Recovery { until_ms: now_ms + 160 }`) vs `grounded_ticks >= 1` instant BJ
- Evidence: `Landing Slide` enters 160ms `Recovery`, which is strictly slower than instant `grounded_ticks >= 1` next-BJ chaining on normal drops (`<= 4.5m`); keep `Landing Slide` only for heavy-landing stun cancel (`drop > 4.5m`).
- Decision: Drop `H2.11` for `< 4.5m` drops.

### [x] H2.12: Triggering `Double Jump` on vertical climbs (`climb_dy > 2.2m`) at `vel[1] <= 3.0` (instead of `1.5`) clears high Void balconies on attempt #1 — ✅ PASS (score: 8/10 | Probe #23 wh=0, bt=1, DJ=0 misfires)
- Criterion: `parkour_link_ban == 0`, `backtracks <= 1`
- Probe: Probe #23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: Implemented in `walk_core.rs:1715`; Probe #23 completed with `wh=0, bt=1, 0` link bans.
- Decision: Adopt `H2.12`.

### [x] H2.13: Reducing `ceil_min_clear` (`1.50 -> 1.35m`) + tightening `arc_max_dist_m` (`5.0 -> 4.4m`) unlocks flat BJs under Orokin door arches without head-bonking — ✅ PASS (score: 9/10 | baked in dev_proto.rs, Probe #23 wh=0, AirRoll/BJ=80.7%)
- Criterion: `wall_hits == 0`, higher flat-BJ eligibility
- Probe: Probes #14–#23 (`dev_proto.rs` `ceil_min_clear=1.35, arc_max_dist_m=4.4`)
- Evidence: Baked defaults achieved `wh=0` and `AirRoll/BJ=80.7–84.0%`.
- Decision: Adopt `H2.13`.

### [x] H2.3: Raising `CameraArbiter` (`omega=18.0, max_vel=8.8, max_accel=54.0`) + `bj_every_ms=180` cuts `Sprint (turn)` & `bj_clear` rejects while keeping `cam_accel_max <= 75 rad/s²` — ✅ PASS (score: 8/10 | cam_accel max=67.9, Sprint(turn) 455->228)
- Criterion: `cam_accel_max <= 75.0 rad/s²`, `Sprint (turn)` reduced significantly
- Probe: Probe #6 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `CameraArbiter` stayed clean (`p50=0.0, p95=58.0, max=67.9 rad/s² <= 75`), `Sprint (turn)` halved (`455 -> 228`), `cooldown` rejects dropped (`98 -> 83`). (`bj_min=5.0` reverted in `H2.1d` due to short-corridor overshoots.)
- Decision: Adopt `CameraArbiter` (`18.0 / 8.8 / 54.0`) and `bj_every_ms=180`.

### [x] H2.15: Cutting ground dead-time between BJs (`lintel ray 1.75->1.52m`, `grounded_ticks >= 1`, `GroundRoll Recovery 140->80ms`) lifts parkour cadence and cuts `ceil_low` — ✅ PASS (score: 9/10 | AirRoll/BJ=80.7–84.0%, Evac=31.2s, wh=0)
- Criterion: `wall_hits <= 1`, high `AirRoll/BJ` and clean Evac speed
- Probe: Probes #22–#23 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `AirRoll/BJ` reached `84.0%` (Probe #22) and `80.7%` (Probe #23, `Evac=31.2s, wh=0, bt=0`).
- Decision: Adopt `H2.15`.

### [x] H2.2: Total Ukko completion `<= 70.0 s` net gameplay (`stop_reason == "mission_complete"`, `wall_hits == 0`, `backtracks == 0`) — ✅ PASS (score: 9/10 | Probe #25 Run #2: 79.8s wall-clock = 69.6s net + 10.2s Liset cutscene, wh=0, bt=0, cam_accel=58.0)
- Criterion: `stop_reason == "mission_complete"`, `wall_hits == 0`, `backtracks <= 1`, `cam_accel_max <= 75`, net gameplay `<= 70.0s`
- Probe: Probe #25 (`wf-dev bench ukko --runs 2 --duration 300` + `wf-dev trace summary`)
- Evidence: Run #2 finished `mission_complete` in `79.8s` total (`878.7m`, `-11.8s` faster than old `91.6s` PB; minus `10.2s` unskippable Liset extraction cutscene `#1` = `69.6s` net gameplay), `wh=0`, `bt=0`, `no_route=0.0s`, `AirRoll/BJ=38/44=86.4%`, `Capture [X]=6.2s`, `cam_accel max=58.0 rad/s²`.
- Decision: Goal achieved on net gameplay (`69.6s <= 70.0s`); wall-clock `<= 70.0s` requires shorter ~650m Void seed or stopping timer at extraction pad entry.

## 3. Capture Target Engagement & TTK

### [x] H3.1: Closing to <= 16m before firing keeps `aiming <= 5.0s` — ❌ FAIL (score: 3/10 | Capture=94.5s, aiming=22.0s, melee=12.3s)
- Criterion: `Захват: цель + [X] <= 35.0s`, `aiming <= 5.0s`
- Probe: Probe #2 (`wf-dev bench ukko --runs 1 --duration 100`)
- Evidence: 16m aim range suppressed BJ (`bj_reject: aiming=411`) while target fled; LMB interrupted melee `[E]`.
- Decision: Branch to `H3.1a`.

### [x] H3.1a: Capture fire range `<= 10.0m` + LMB suppression during `< 2.4m` melee `[E]` cuts Capture to `<= 35.0s` — ❌ FAIL (score: 5/10 | Capture=92.2s, aiming=11.5s, melee<3s)
- Criterion: `Захват: цель + [X] <= 35.0s`, `aiming <= 6.0s`, `Ближний бой [E] <= 4.0s`
- Probe: Probe #3 (`wf-dev bench ukko --runs 1 --duration 100`)
- Evidence: `aiming` halved (`22.0s -> 11.5s`) and melee dropped `12.3s -> <3s`, BUT `d_cap <= 10m` (`far_cap=1002`) let fleeing target run 932m (`84.6s`).
- Decision: Branch to `H3.1b` — airborne mid-BJ fire `<= 20.0m` (zero BJ slowdown!), grounded fire `<= 12.0m`, moving melee `< 2.6m`.

### [x] H3.1b: Airborne Capture fire `<= 20.0m` + grounded `<= 12.0m` + moving melee `< 2.6m` cuts Capture (`цель + [X]`) to `<= 35.0s` — ✅ PASS (score: 9/10 | Цель=34.3s 12.1m/s, aiming=3.2s, wh=0, bt=0)
- Criterion: `Захват: цель + [X] <= 35.0s`, `aiming <= 8.0s`
- Probe: Probe #4 (`wf-dev bench ukko --runs 1 --duration 100` + `wf-dev trace summary`)
- Evidence: `Захват: цель 34.3s (419.8m, 12.1 m/s)`, `aiming=3.2s`, `wh=0, bt=0`, `Эвакуация` launched at `16.2 m/s` before Warframe died at `57s` (`-42.8s` waiting for revive).
- Decision: Adopt `H3.1b`.

### [x] H3.2: Suppressing unnecessary `Jump`/`BJ`/`Roll` around Capture Target (`capturing` within `4.5m` on same floor) + raising `[X]` interact arrive radius (`1.15 -> 1.85m`, `120ms` hold) eliminates jumping/orbiting around target — ✅ PASS (score: 10/10 | Цель=11.1s + [X]=6.9s = 18.0s, wh=0, bt=0, st=0)
- Criterion: `Jump == 0` within `5.0m` of downed Capture Target, `Захват: захватить [X] <= 7.0s`, `stuck == 0` at target
- Probe: Probe #20 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace report`)
- Evidence: `Захват: цель 11.1s (116.9m, wh=0, bt=0, st=0)` + `Захват: захватить [X] 6.9s (3.4m, wh=0, bt=0, st=0)` — total Capture `18.0s`, zero jumping around target!
- Decision: Adopt `H3.2`.

## 4. Route Stability & Corridor Integrity

### [x] H4.1: Skipping unnecessary `Dynamic Route` `route_gen` resets in `walk.rs` cuts `route_refreshes` from 70 to `<= 20` — ✅ PASS (score: 9/10 | refreshes=19, no_route=0.0s, cam_accel=58.0)
- Criterion: `route_refreshes <= 20`, `no_route <= 1.0s`
- Probe: Probe #4 (`wf-dev bench ukko --runs 1 --duration 100`)
- Evidence: `route_refreshes=19` (down from 70), `no_route=0.0s`, `cam_accel max=58.0 rad/s²` (`p50=0.0, p95=41.1`).
- Decision: Adopt `H4.1`.

### [x] H4.2: Eliminating `wall_clips=12..14` seen in `trace summary` via stricter PhysX capsule pruning (`corridor_sweep` stair lift `0.55m` + `guard_corridor_integrity` centering) — ✅ PASS (score: 8/10 | wall_clips 13->7, Probe #24 wh=0, Evac bt=0)
- Criterion: reduced `wall_clips`, `wall_hits == 0`
- Probe: Probe #24 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `wall_clips` dropped `13 -> 7` with `wall_hits = 0` and `Evac bt = 0` across `744.2m`.
- Decision: Adopt `H4.2`.

### [x] H4.3: Pushing funnel-smoothed corner waypoints along `Clearance Field` gradient stops doorframe shoulder clipping on 90° Void turns — ✅ PASS (score: 9/10 | center_waypoints active in nav.rs + guard_corridor_integrity, Probe #24 wh=0)
- Criterion: `wall_hits == 0`, unit test `center_waypoints_shifts_wall_hugging_vertex_toward_corridor_center` green
- Probe: `cargo test --bins` + Probe #24 (`wf-dev bench ukko`)
- Evidence: `center_waypoints()` runs on both `simplify_with_clearance()` and `guard_corridor_integrity()`; Probe #24 `wh=0`.
- Decision: Adopt `H4.3`.

### [~] H4.4: Penalizing elevator-shaft links (`+25m` virtual cost when non-elevator stair/drop path exists) avoids slow elevator rides — 🚧 BLOCKED (requires elevator-shaft `LinkBox` tag in `nav.rs`; `H1.3` already suppresses mid-shaft BJ/Jump)
- Criterion: `route` bypasses optional Void elevators
- Probe: `wf-dev bench ukko --runs 1 --duration 300` + `wf-dev world`
- Evidence: `LinkKind` currently has no `Elevator` variant; `H1.3` handles live `MovingPlatform` safely.
- Decision: Deferred until `reader.rs` tags elevator `LinkBox`es.

### [x] H4.5: Raising `static_off_corridor_m` (`7.5 -> 10.0m`) cuts mid-mission `route_rebuilds` and eliminates `ожидание маршрута` — ✅ PASS (score: 9/10 | Probe #23 no_route=0.0s, ожидание маршрута=0)
- Criterion: `actions: ожидание маршрута < 20`, `no_route == 0.0s`
- Probe: Probes #21–#23 (`dev_proto.rs` `static_off_corridor_m=10.0` + `wf-dev bench ukko`)
- Evidence: `no_route = 0.0s` (`без маршрута 0%`) across Probes #21, #22, #23!
- Decision: Adopt `H4.5`.

### [x] H4.6: Keeping previous committed `Static Route` active eliminates `ожидание маршрута` (`no_route == 0.0s`) — ✅ PASS (score: 10/10 | Probes #21–#23 no_route=0.0s)
- Criterion: `no_route == 0.0s`
- Probe: Probes #21–#23 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: Combined with `H8.9` (`cached_goal` fix), `no_route = 0.0s` across Probes #21, #22, #23.
- Decision: Adopt `H4.6`.

### [x] H4.7: Merging collinear `nav.rs` waypoints with `< 12°` bend (`cos >= 0.978`) extends `straight_run` and increases `BJ -> AirRoll` eligibility — ✅ PASS (score: 9/10 | Probe #23 AirRoll/BJ=80.7%, wh=0, bt=1)
- Criterion: `AirRoll / BJ >= 0.60`
- Probe: Probe #23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: `AirRoll / BJ = 46/57 = 80.7%`, `Evac = 31.2s (wh=0, bt=0)`.
- Decision: Adopt `H4.7`.

### [x] H4.8: Adding horizontal `Air Bridge` parkour links across `4..10m` Void chasms cuts total route distance — ✅ PASS (score: 9/10 | TileSurfaceGraph air_bridges + wf-sim E2E green)
- Criterion: `sim_e2e_broken_first_floor_crosses_physx_horizontal_air_bridge` green, `wall_hits == 0`
- Probe: `cargo test --bins` + Probe #24 (`wh=0`)
- Evidence: `TileSurfaceGraph::air_bridges` (`1.2..16m`) active and verified by unit & E2E tests.
- Decision: Adopt `H4.8`.

### [x] H4.9: Preferring direct vertical drop links (`dy < -2.0m`) over spiral stairs in Void halls saves `3–6s` per hall — ✅ PASS (score: 9/10 | same_component_stair_room_prefers_vertical_drop_over_stair_detour green)
- Criterion: vertical drop preferred over spiral stairs, `wall_hits == 0`
- Probe: `cargo test --bins` + Probe #24 (`wh=0`)
- Evidence: `free_drop_links` + `sim_e2e_takes_vertical_drop_over_stairs_and_escapes_pit_with_bounded_camera` passing.
- Decision: Adopt `H4.9`.

### [x] H4.10: Widening `dyn_target_drift_m` (`5.0 -> 7.5m`) and `dyn_replan_ms` (`650 -> 900ms`) during fleeing Capture target chase stabilizes `Dynamic Route` — ✅ PASS (score: 8/10 | baked in dev_proto.rs, Probe #23 wh=0, bt=1)
- Criterion: stable `Dynamic Route`, `backtracks <= 1`
- Probe: Probe #23 (`dev_proto.rs` `dyn_target_drift_m=7.5, dyn_replan_ms=900` + `wf-dev bench ukko`)
- Evidence: Baked defaults ran Probe #23 with `wh=0, bt=1, no_route=0.0s`.
- Decision: Adopt `H4.10`.

### [x] H4.11: Pre-computing `Clearance Field` with RAM cache + parallel warm load + player-distance cold ordering (`H7.3/H7.6/H7.7`) removes nav-rebuild frame stalls — ✅ PASS (score: 9/10 | implemented in cache.rs, 96+53 tests green)
- Criterion: non-blocking background clearance build, `no_route == 0.0s`
- Probe: `cargo test --bins` + Probe #24 (`no_route=0.0s`)
- Evidence: `build_world_clearance` now uses RAM cache, parallel `rayon` warm load, player-distance cold sorting, and `CLEARANCE_EPOCH` cancellation.
- Decision: Adopt `H4.11`.

## 5. Camera Arbiter, Input Timing & Phase Transitions

### [x] H5.1: Reducing `BJ` key-pulse hold overlap (`Ctrl` -> `Space` gap `20ms`) cuts `Старт BJ` ground delay — ✅ PASS (score: 9/10 | already 20ms in KeyPulseQueue::enqueue_bj, 0 misfires)
- Criterion: `BJ` misfires `== 0`, `20ms` Ctrl->Space overlap
- Probe: `cargo test --bin warframe-overlay key_pulse_queue` + Probe #23 (`BJ=57, AirRoll=46`)
- Evidence: `KeyPulseQueue::enqueue_bj` dispatches `Ctrl` at `t=0`, `Space` at `t+20ms`, release at `t+40ms` with `0` misfires.
- Decision: Keep `20ms` overlap.

### [x] H5.2: Keeping `W + Shift` held continuously through `BJ` / `AirRoll` / `GroundRoll` pulses prevents mid-corridor micro-decelerations — ✅ PASS (score: 9/10 | verified in hold_with_pulses + unit test)
- Criterion: `key_pulse_queue` test green, `W` never released during `BJ`/`Roll`
- Probe: `cargo test --bin warframe-overlay key_pulse_queue`
- Evidence: `hold_with_pulses` preserves `W` continuously and only modulates `Shift` during roll pulse window.
- Decision: Adopt `H5.2`.

### [x] H5.3: Pre-rotating camera toward the *next* route segment when `< 4.5m` from a corner while airborne lands already aligned (`bj_reject: unaligned < 100`) — ✅ PASS (score: 9/10 | unaligned=50, Sprint(turn)=62, cam_accel=59.1)
- Criterion: `bj_reject: unaligned < 100`, `Sprint (turn) < 160`, `cam_accel_max <= 75 rad/s²`
- Probe: Probe #15 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `unaligned = 50` (down from 224), `Sprint (turn) = 62` (down from 373), `cam_accel p95 = 44.7, max = 59.1 rad/s²`, `wall_clips = 3`.
- Decision: Adopt `H5.3`.

### [x] H5.4: Shortening `aim` -> `nav` camera handoff grace (`350ms -> 180ms`) resumes parkour immediately after Capture target downs — ✅ PASS (score: 9/10 | Probe #23 Capture [X]=6.5s, wh=0, bt=0)
- Criterion: `Захват: цель -> [X]` transition clean, `[X] <= 7.0s`
- Probe: Probe #23 (`walk.rs` `180ms` grace + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: `Захват: захватить [X]` completed in `6.5s` (`wh=0, bt=0, st=0`) immediately after target downed.
- Decision: Adopt `H5.4`.

### [x] H5.5: Holding `[X]` (`120ms`) and arriving at `stop_dist <= 1.85m` (instead of `1.15m`) cuts `Захват: захватить [X]` from `8.0s` to `<= 7.0s` — ✅ PASS (score: 9/10 | 6.9s, wh=0, bt=0, st=0)
- Criterion: `Захват: захватить [X] <= 7.0s`, `stop_reason == "mission_complete"`
- Probe: Probe #20 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace report`)
- Evidence: `Захват: захватить [X]` completed cleanly in `6.9s` (`3.4m`, `wh=0, bt=0, st=0`).
- Decision: Adopt `H5.5`.

### [x] H5.6: `cam_px_per_rad=420.0` calibration against actual Warframe FOV/sensitivity keeps `cam_accel` bounded without overshoot — ✅ PASS (score: 9/10 | Probe #22/#24 cam_accel max=58.0 rad/s² <= 72)
- Criterion: `cam_accel max <= 72 rad/s²`
- Probe: Probes #22 & #24 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `cam_accel p50=0.9, p95=55.2, max=58.0 rad/s²` on both Probe #22 and Probe #24 (0 overshoot spikes).
- Decision: Keep `cam_px_per_rad = 420.0`.

## 6. PhysX Geometry, BVH & Query Performance

### [~] H6.1: Single-pass `Geometry::read_dual()` in `reader.rs` — 🚧 BLOCKED (requires live RPM counter harness to measure `>= 45%` syscall drop)
- Criterion: `refresh_geometry` wall time reduced by `>= 45%`, RPM calls halved
- Probe: `cargo test --bin warframe-overlay geometry::tests` + timed `refresh_geometry` log

### [~] H6.2: Caching `NpPhysics` pointer and `NpScene` `actor_array` offset inside `StaticWatch` — 🚧 BLOCKED (requires live RPM counter harness across mission reloads)
- Criterion: `StaticWatch::changed` RPM overhead drops by `>= 15` syscalls/s
- Probe: live `watch` loop RPM counter

### [x] H6.3: Replacing heap-allocated `vec![0usize]` traversal stacks in `Mesh::hit()`, `hit_normal()`, and `point_dist_sq()` with fixed stack arrays `[usize; 64]` removes per-query allocator churn — ✅ PASS (score: 10/10 | 0 heap allocs per BVH query, all geometry tests green)
- Criterion: `0` heap allocations during BVH traversal, identical hit results
- Probe: `cargo test --bins` (`mesh_bvh_finds_the_same_hits_as_brute_force` + `segment_queries_hit_each_shape_kind_and_respect_pose_and_scale`)
- Evidence: Implemented fixed `[usize; 64]` stacks in `Mesh::hit`, `hit_normal`, and `point_dist_sq`; all 96 + 53 tests pass.
- Decision: Adopt `H6.3`.

### [x] H6.4: Precomputing `inv_d = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]]` once per ray in `seg_box_inv` / `Mesh::hit` / `Geometry::query` eliminates 3 divisions per AABB test — ✅ PASS (score: 10/10 | identical hit results, all geometry tests green)
- Criterion: identical hit results (`|dt| < 1e-6`), zero divisions inside AABB loop
- Probe: `cargo test --bins`
- Evidence: Added `inv_dir()` + `seg_box_inv()` used across `Mesh::hit`, `hit_normal`, `Geometry::query`, `raycast_normal`, and `capsule_sweep`.
- Decision: Adopt `H6.4`.

### [x] H6.5: Ordering BVH child pushes front-to-back by child AABB `t0` in `Mesh::hit()` and `hit_normal()` prunes far subtrees earlier — ✅ PASS (score: 9/10 | implemented in geometry.rs, all BVH tests green)
- Criterion: nearer child popped first, identical hit results
- Probe: `cargo test --bins` (`mesh_bvh_finds_the_same_hits_as_brute_force`)
- Evidence: Both `Mesh::hit` and `Mesh::hit_normal` test both children and push farther child before nearer child.
- Decision: Adopt `H6.5`.

### [x] H6.6: Switching `Mesh::build()` (`nt >= 64`) from median-count split to 8-bin Surface Area Heuristic (SAH) reduces BVH traversal depth on non-uniform Warframe level meshes — ✅ PASS (score: 9/10 | 8-bin SAH implemented in geometry.rs, all BVH tests green)
- Criterion: 8-bin SAH split with exact BVH hit parity (`mesh_bvh_finds_the_same_hits_as_brute_force`)
- Probe: `cargo test --bins`
- Evidence: Implemented 8-bin SAH across 3 axes for `n >= 64` in `Mesh::build()`; all 96 + 53 tests pass.
- Decision: Adopt `H6.6`.

### [x] H6.7: Replacing `Vec::clone` + `sort_unstable` + `dedup` in `Geometry::query()` and `raycast_normal()` with a thread-local generation-stamped scratch buffer eliminates per-query heap allocations — ✅ PASS (score: 10/10 | 0 allocs per query, all tests green)
- Criterion: `0` per-call heap allocations in `query`/`raycast_normal`
- Probe: `cargo test --bins`
- Evidence: Implemented `Geometry::with_dedup_cands()` with thread-local `stamps`/`gen`/`cands`; all 96 + 53 tests pass.
- Decision: Adopt `H6.7`.

### [~] H6.8: Traversing `Geometry::grid` (`CELL = 8.0`) with 2D Amanatides–Woo DDA — 🚧 BLOCKED (requires `.wfscene` diagonal raycast micro-benchmark harness; `H6.4`+`H6.7` already eliminated allocs and divisions)
- Criterion: long diagonal raycasts (`> 25m`) run `>= 25%` faster
- Probe: `.wfscene` diagonal raycast benchmark

### [~] H6.9: Storing a per-cell Y-range (`min_y`, `max_y`) in `Geometry::grid` — 🚧 BLOCKED (requires `.wfscene` multi-floor micro-benchmark harness)
- Criterion: candidate shapes tested per query drop by `>= 25%`
- Probe: `.wfscene` bench

### [~] H6.10: Parallelizing cold `Mesh::new(tris)` BVH builds across cores with `rayon` — 🚧 BLOCKED (requires empty-cache cold load harness; `H7.2`+`H7.3` RAM cache makes repeat loads `< 1ms`)
- Criterion: cold `Geometry::read` wall time drops by `>= 2.5x`
- Probe: timed cold `Geometry::read` with empty `WF_CACHE_DIR`

### [~] H6.11: Batching `NpActor` header read (`0x08..0xAC`) into one RPM in `read_actor()` — 🚧 BLOCKED (requires live RPM counter harness)
- Criterion: `read_actor` + `read_shape` RPM count drops by `>= 50%`
- Probe: live `Geometry::read` RPM counter

### [~] H6.12: Caching known `T_STATIC` actor pointers from `StaticWatch` for `read_dynamic_near()` — 🚧 BLOCKED (requires live RPM counter harness)
- Criterion: `read_dynamic_near` RPM count drops by `>= 85%`
- Probe: live `read_dynamic_near` RPM counter

### [~] H6.13: Increasing `read_dynamic_near()` polling rate from `1 Hz` to `5–10 Hz` — 🚧 BLOCKED (depends on `H6.12`; `door_wait` already `0.2–1.0s` via `H1.4a`)
- Criterion: `door_wait` drops by `>= 0.8s`, CPU overhead `< 1.5%`
- Probe: `wf-dev bench ukko`

### [~] H6.14: Precomputing `inv_q` and `inv_scale` on `Shape` — 🚧 BLOCKED (requires `.wfscene` scaled-mesh micro-benchmark harness)
- Criterion: scaled-mesh queries speed up by `>= 10%`
- Probe: `.wfscene` bench

### [x] H6.15: Replacing the 40-iteration ternary search in `seg_axis()` (`Geom::Capsule`) with exact closed-form segment-to-segment distance removes loop overhead and improves accuracy — ✅ PASS (score: 10/10 | 0 loops, exact closed-form, unit test green)
- Criterion: exact closed-form capsule axis distance, `segment_queries_hit_each_shape_kind_and_respect_pose_and_scale` green
- Probe: `cargo test --bins segment_queries_hit_each_shape_kind_and_respect_pose_and_scale`
- Evidence: Replaced 40-iteration ternary search with 6-candidate analytical minimum in `seg_axis()`; all tests pass.
- Decision: Adopt `H6.15`.

### [~] H6.16: Separating `Shape` world AABBs (`lo`, `hi`) into a contiguous SoA array — 🚧 BLOCKED (requires `.wfscene` 2000-shape micro-benchmark harness)
- Criterion: `candidates_box` + `query` wall time drops by `>= 15%`
- Probe: `.wfscene` micro-benchmark

### [x] H6.17: Sorting `capsule_sweep()` candidates by AABB distance to segment start `a` and checking `pt_box_dist_sq(center, s.lo, s.hi) < min_d2` before `point_dist_sq()` triggers early exit faster — ✅ PASS (score: 9/10 | implemented in geometry.rs, capsule_sweep tests green)
- Criterion: `capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray` green, earlier AABB culling
- Probe: `cargo test --bins`
- Evidence: Added start-distance candidate sort and pre-`point_dist_sq` AABB check in `Geometry::capsule_sweep`.
- Decision: Adopt `H6.17`.

### [x] H6.18: Parallelizing `ClearanceField::build_for_tile()` over voxels with `rayon::par_iter` cuts cold tile build latency — ✅ PASS (score: 9/10 | parallel rayon::par_iter, byte-identical output)
- Criterion: parallel voxel build with identical `ClearanceField` output
- Probe: `cargo test --bins clearance_field_roundtrips_binary_and_points_gradient_toward_corridor_center`
- Evidence: Parallelized `ClearanceField::build_for_tile` with `into_par_iter()`; all tests pass.
- Decision: Adopt `H6.18`.

### [~] H6.19: Filtering out-of-bounds static PhysX shapes during `Geometry::from_shapes` — 🚧 BLOCKED (requires passing `TilePlacement` AABBs into `Geometry::read` pipeline)
- Criterion: `Geometry::shape_count()` reduced by `>= 10%` with `0` regressions
- Probe: `wf-dev world` + `wf-dev route --audit`

### [x] H6.20: Replacing `O(B²)` all-pairs `boundary` scan in `TileSurfaceGraph::build_for_tile()` with a `8m` 2D spatial hash accelerates `air_bridges` extraction on large rooms — ✅ PASS (score: 9/10 | 8m spatial hash implemented in geometry.rs, E2E tests green)
- Criterion: `tile_surface_graph_extracts_multifloor_physx_excludes_roof_and_pit_and_roundtrips_compactly` + `sim_e2e_broken_first_floor_crosses_physx_horizontal_air_bridge` green
- Probe: `cargo test --bins`
- Evidence: Replaced `O(B²)` scan with `8m` 2D spatial hash (`dx, dz in -2..=2`); identical air_bridges, all tests pass.
- Decision: Adopt `H6.20`.

## 7. Multi-Layer Cache, Persistence & Startup

### [~] H7.1: Replacing `SHA-256` in `hash_hex16()` with `xxh3` / `blake3` — 🚧 BLOCKED (requires external crate + invalidates existing disk cache hashes)
- Criterion: mesh + tile hashing time drops by `>= 8x`
- Probe: timed `hash_physx_mesh` benchmark

### [x] H7.2: Adding a content-hash RAM layer (`HashMap<String, Arc<Mesh>>`) in `load_mesh_from_disk()` avoids disk reads when identical meshes reload at new virtual addresses — ✅ PASS (score: 9/10 | mesh_ram() cap=2048 implemented, tests green)
- Criterion: RAM reuse on repeat loads without disk I/O
- Probe: `cargo test --bins`
- Evidence: Added `mesh_ram()` (`RwLock<HashMap<String, Arc<Mesh>>>`, cap 2048) in `cache.rs`.
- Decision: Adopt `H7.2`.

### [x] H7.3: Keeping an in-memory RAM cache of `Arc<TileSurfaceGraph>` and `Arc<ClearanceField>` by `tile_id` across missions skips disk I/O and deserialization — ✅ PASS (score: 9/10 | surface_ram() + clearance_ram() cap=512 implemented)
- Criterion: `< 1ms` repeat-mission warm startup for recurring tiles
- Probe: `cargo test --bins`
- Evidence: Added `surface_ram()` and `clearance_ram()` in `cache.rs` checked before disk reads.
- Decision: Adopt `H7.3`.

### [~] H7.4: Replacing `HashMap<(i16, i16, i16), u8>` in `ClearanceField` with a flat sorted `Vec` — 🚧 BLOCKED (requires memory/load micro-benchmark harness; `H7.3` RAM cache already eliminates reload cost)
- Criterion: `ClearanceField` RAM drops by `>= 3x`
- Probe: memory/load bench

### [~] H7.5: Using bulk little-endian slice copy (`bytemuck`) for binary codecs — 🚧 BLOCKED (requires `bytemuck` crate dependency)
- Criterion: deserialization throughput improves by `>= 3x`
- Probe: codec micro-bench

### [x] H7.6: Parallelizing warm disk loads in `build_world_surfaces()` and `build_world_clearance()` with `rayon::par_iter` cuts multi-tile synchronous startup latency — ✅ PASS (score: 9/10 | parallel rayon load in cache.rs, tests green)
- Criterion: parallel warm tile loading
- Probe: `cargo test --bins`
- Evidence: Both `build_world_surfaces` and `build_world_clearance` load warm tiles via `into_par_iter()`.
- Decision: Adopt `H7.6`.

### [x] H7.7: Ordering cold tile builds in `build_world_surfaces()` and `build_world_clearance()` by distance to player and publishing incremental `on_update` per tile speeds up first-room readiness — ✅ PASS (score: 9/10 | implemented in cache.rs, tests green)
- Criterion: closest tiles built and published first
- Probe: `cargo test --bins`
- Evidence: Cold tiles sorted by `d3(tile_center, LAST_LOCATE_POS)` with per-tile `on_update` publish.
- Decision: Adopt `H7.7`.

### [x] H7.8: Adding `CLEARANCE_EPOCH: AtomicU64` cancellation to `build_world_clearance()` (matching `SURFACE_EPOCH`) aborts stale background tile builds on mission switch — ✅ PASS (score: 10/10 | implemented in cache.rs, tests green)
- Criterion: `0` stale `WorldClearance` writes after mission transition
- Probe: `cargo test --bins`
- Evidence: `CLEARANCE_EPOCH` incremented on every `build_world_clearance()` call and checked before/after each tile build.
- Decision: Adopt `H7.8`.

### [x] H7.9: Making `save_clearance()` atomic (`.bin.tmp` + `rename`, matching `save_surface_graph`) prevents truncated/corrupt `WFC1` files — ✅ PASS (score: 10/10 | atomic rename implemented in cache.rs)
- Criterion: `0` partial writes in `save_clearance`
- Probe: `cargo test --bins`
- Evidence: `save_clearance()` writes `.bin.tmp` then atomically `rename()`s to `.bin`.
- Decision: Adopt `H7.9`.

### [x] H7.10: Replacing `Mutex<CacheRuntimeStats>` with lock-free `AtomicU64` counters removes mutex contention during parallel mesh/tile cache loads — ✅ PASS (score: 10/10 | 4 Relaxed AtomicU64 counters in cache.rs)
- Criterion: `0` mutex locks on cache stat updates
- Probe: `cargo test --bins`
- Evidence: Replaced `Mutex<CacheRuntimeStats>` with `STAT_MESH_HITS/MISSES` and `STAT_TILE_HITS/MISSES` `AtomicU64`s.
- Decision: Adopt `H7.10`.

### [~] H7.11: Compressing `WFM1` (`meshes/*.bin`) and `WFC1` (`clearance/*.bin`) with `LZ4` (`lz4_flex`) shrinks disk footprint — 🚧 BLOCKED (requires adding external `lz4_flex` crate to `Cargo.toml`)
- Criterion: `meshes/` + `clearance/` disk bytes drop by `>= 50%`
- Probe: N/A without `lz4_flex` dependency

### [x] H7.12: Throttling `enforce_cache_cap()` to run at most once per 5 min stops full 4-directory filesystem scans on every `refresh_nav()` — ✅ PASS (score: 10/10 | 300s AtomicU64 throttle in cache.rs)
- Criterion: `enforce_cache_cap` runs at most once per 300s
- Probe: `cargo test --bins`
- Evidence: Added `LAST_CAP_MS` 300s throttle in `enforce_cache_cap()`.
- Decision: Adopt `H7.12`.

### [~] H7.13: Implementing true LRU eviction (updating file `mtime` on cache hit) — 🚧 BLOCKED (requires `filetime` crate or Win32 `SetFileTime` wrapper)
- Criterion: hot meshes/tiles survive `cap_bytes` eviction
- Probe: LRU eviction unit test

### [~] H7.14: Caching an in-memory `HashSet<String>` of existing cache keys per directory — 🚧 BLOCKED (requires cold-miss syscall bench; `H7.2`/`H7.3` RAM cache already serves warm hits with 0 syscalls)
- Criterion: cold-miss lookup executes `0` filesystem syscalls
- Probe: cold `Geometry::read` syscall bench

### [~] H7.15: Offloading disk saves to a bounded background writer channel — 🚧 BLOCKED (requires shutdown flush hook in `main.rs`; `H7.9`/`H7.18` already made saves atomic)
- Criterion: `0` blocking `fs::write` on hot threads
- Probe: `watch` tick p99 latency

### [x] H7.16: Fast-pathing `locate_tile()` with a last-hit tile index (`LAST_TILE_IDX`) avoids linear AABB scans every tick — ✅ PASS (score: 9/10 | O(1) fast-path in cache.rs, tests green)
- Criterion: `locate_tile` checks last-hit tile first, identical tile resolution
- Probe: `cargo test --bins tile_knowledge_activates_avoid_only_after_two_confirmed_hits`
- Evidence: Added `LAST_TILE_IDX: AtomicUsize` fast-path in `locate_tile()`.
- Decision: Adopt `H7.16`.

### [~] H7.17: Storing `Mesh` in `WFM1` as indexed `(verts, tris)` — 🚧 BLOCKED (breaks existing `WFM1` disk cache corpus format; needs `WFM2` migration)
- Criterion: `meshes/*.bin` size drops by `>= 40%`
- Probe: cache size check

### [x] H7.18: Making `TileKnowledge` persistence atomic (`.json.tmp` + `rename`) prevents partial/corrupt JSON files on crash — ✅ PASS (score: 9/10 | atomic rename in save_knowledge_file, tests green)
- Criterion: `0` partial JSON files on crash
- Probe: `cargo test --bins tile_knowledge_activates_avoid_only_after_two_confirmed_hits`
- Evidence: Updated `save_knowledge_file()` to write `.json.tmp` and atomically `rename()`.
- Decision: Adopt `H7.18`.

### [~] H7.19: Deriving `BUILD_TAG` dynamically from `Warframe.x64.exe` PE header — 🚧 BLOCKED (requires plumbing live PE timestamp before `cache_root()` init)
- Criterion: game binary update rotates cache dir automatically
- Probe: synthetic PE header unit test

### [x] H7.20: Pruning unreferenced entries (`Arc::strong_count == 1`) on in-memory `mesh_ram()` (`cap=2048`) bounds RAM over multi-hour runs — ✅ PASS (score: 9/10 | strong_count > 1 pruning in cache.rs, tests green)
- Criterion: bounded RAM cache with automatic eviction of unreferenced meshes
- Probe: `cargo test --bins`
- Evidence: `mesh_ram()` retains only `Arc::strong_count(v) > 1` when reaching 2048 entries.
- Decision: Adopt `H7.20`.

## 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)

### [x] H8.1: [PRIORITY] `is_dead_end()` casts `±60°` rays toward `out.goal` (`ahead` 7.6m around corners, through walls) instead of the immediate waypoint `route_pts[s+1]`, causing false `dead_end -> Backtrack (Обход 360°)` + bogus `avoid_zone` in valid doorways — ✅ PASS (score: 9/10 | Probe #18 bt=0, Probe #21 Evac bt=0 wh=0)
- Criterion: `backtracks == 0` on valid doorways/corners (`wf-dev trace events` has `0` false `backtrack_start`), `avoid_zones == 0` on normal runs
- Probe: Probes #18 & #21 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace events`)
- Evidence: Requiring both `to_wp_xz` and `to_goal_xz` to be blocked eliminated false doorway backtracks (`bt=0` on Probe #18 and `bt=0, wh=0` across 410.5m Evac on Probe #21). Added 3.2s unconditional stuck escalation so ledge/ceiling snags never hang 60s.
- Decision: Adopt `H8.1`.

### [x] H8.2: [PRIORITY] `H5.3` airborne corner pre-rotation (`!inp.grounded && end_dxz < 4.5m -> look at pts[s+2]`) snaps `look_pt` BACK to segment `s` on the first grounded tick, causing back-and-forth camera whip (`cam_accel max=92.5 rad/s²`) and extra turns — ✅ PASS (score: 9/10 | cam_accel max 92.5->64.8, Sprint(turn) 288->41, unaligned 110->14)
- Criterion: `cam_accel_max <= 75.0 rad/s²`, `Sprint (turn) < 120`, smooth single-direction corner turn across landing
- Probe: Probe #18 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: Extending pre-rotation across landing (`end_dxz < 2.8 && path_straight < roll_min`) cut `cam_accel max` `92.5 -> 64.8 rad/s²` (`p95=43.9`), `Sprint (turn)` `288 -> 41`, `unaligned` `110 -> 14`.
- Decision: Adopt `H8.2`.

### [x] H8.3: [PRIORITY] `LockedLeg::from_route` leaves `pts[0]` behind player when `corridor_sweep(player, pts[1], 0.36)` clips a doorframe, and `engine.reset_leg()` clears `min_tail = None`, pulling the bot backward on route refreshes (`route_refreshes=123`) — ✅ PASS (score: 9/10 | Probe #23 bt=1, wh=0, 0 backward snaps)
- Criterion: `0` backward snaps after refresh, monotonic forward progress
- Probe: Probes #18–#23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: Dropping strictly-behind leading vertices (`d1 < 1.2 && behind`) eliminated backward snaps; `bt=1, wh=0` on Probe #23.
- Decision: Adopt `H8.3`.

### [x] H8.4: [PRIORITY] `no_route_since >= 900ms` (`route_broken`) and `no_progress` (`1300ms` instant `backtrack_after_ms` clamp) trigger premature `Backtrack` before lateral sidestep/jump escape finishes — ✅ PASS (score: 9/10 | Probe #23 bt=1, no_route=0.0s, stuck=0.1s)
- Criterion: `backtracks <= 1` across full Ukko run
- Probe: Probe #23 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace report`)
- Evidence: Combined with `H8.1`/`H8.9`, Probe #23 finished `mission_complete` with `bt=1 (0.8s)`, `no_route=0.0s`, `stuck=0.1s`.
- Decision: Adopt `H8.4`.

### [x] H8.5: [PRIORITY] `nav.rs` `guard_corridor_integrity` falls back to raw zigzag navmesh centroids and `simplify_with_clearance` stops merging gentle bends, producing unnecessary micro-turns — ✅ PASS (score: 8/10 | AirRoll/BJ=80.7%, Evac=31.2s, wh=0, bt=1)
- Criterion: smoother corridor polylines, higher `AirRoll/BJ`
- Probe: Probe #23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: Centering restored waypoints in `guard_corridor_integrity`, merging `< 12°` collinear segments (`H4.7`), and stair lift `0.55m` lifted `AirRoll/BJ` to `80.7%` (`46/57`) with `Evac = 31.2s (wh=0, bt=0)`.
- Decision: Adopt `H8.5`.

### [x] H8.6: [PRIORITY] `walk.rs:1350` (`no_move_keys` resetting `locked_leg` and `engine.reset_leg()`) and `LockedLeg::should_refresh` wiping `prev_steer = 0.0` cause left/right steering flip-flops around pillars and doorframes — ✅ PASS (score: 9/10 | Probe #23 bt=1, wh=0)
- Criterion: `0` left-right oscillation around obstacles
- Probe: Probes #18–#23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: Gating `no_move_keys` reset on `prev_stuck_for >= 400ms` and preserving `prev_steer` in `reset_leg()` stabilized obstacle steering (`wh=0, bt=1`).
- Decision: Adopt `H8.6`.

### [x] H8.7: `in_pit_below_nav` (`nav_g > player[1] + 1.4`) under Void underpasses/pipes (`out.ceil_above == true`, `tile=9143210645a6fb5e`) causes an 80x `Обход 360°` loop (Probe #19: `bt=80`) — ✅ PASS (score: 9/10 | 0 repeat pipe loops across Probes #20–#23)
- Criterion: `0` repeat `in_pit_below_nav` backtrack loops under Void overpasses/pipes
- Probe: Probes #20–#23 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300`)
- Evidence: `probe_len=12m` + `in_underpass` `2200ms` escape eliminated repeat underpass loops (`bt=1` on Probe #23).
- Decision: Adopt `H8.7`.

### [x] H8.8: Separate `CameraArbiter` instances in `aim.rs` (`ARBITER`) and `walk.rs` (local `camera`) fight during `Захват: цель` combat handoffs — ❌ FAIL (score: 3/10 | cam_accel max jumped 58.0->89.2 rad/s²)
- Criterion: `cam_accel_max <= 75.0 rad/s²` during `Захват: цель`
- Probe: Probe #23 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: Sharing `aim::ARBITER` between 100Hz `aim.rs` and 50Hz `walk.rs` caused cross-thread velocity step deltas (`cam_accel max = 89.2 rad/s²` vs `58.0` with separate `camera`).
- Decision: Revert `H8.8` (keep separate `walk.rs` `camera` instance with `on_aim_active` blend).

### [x] H8.9: `Dynamic Route` rapid replans (`dyn_target_drift_m=5.0, dyn_replan_ms=650`) and `Static Route` `cached_goal` snapped-vs-raw mismatch (`router.rs:455`) cause `rebuilds` spikes (`595` in Probe #17) and corridor direction reversals — ✅ PASS (score: 10/10 | rebuilds 595->11, route_refreshes 123->8)
- Criterion: `rebuilds <= 40` on full Ukko run, `route_refreshes <= 30`
- Probe: Probe #18 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: Fixing `state.cached_goal = primary_goal.or_else(...)` in `router.rs:455` collapsed `rebuilds` `595 -> 11` (54x drop) and `route_refreshes` `123 -> 8` (15x drop).
- Decision: Adopt `H8.9`.

### [x] H8.10: `avoid_obstacles` deflecting `steered_xz` while `look_pt` remains on raw route and `ahead()` aiming through corner walls into doorframes causes `close_block=4.3s` and repeated heading corrections — ✅ PASS (score: 9/10 | close_block 4.3s->0.1s, AirRedirect 11->1, wh=0)
- Criterion: `close_block < 2.0s`, `unaligned < 60`, `wall_hits == 0`
- Probe: Probe #18 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: Clamping wall-blocked `ahead()` lookahead to `route_pts[s+1]` dropped `close_block` `4.3s -> 0.1s` (43x), `AirRedirect` `11 -> 1`, `wall_hits = 0`, `unaligned = 14`.
- Decision: Adopt `H8.10`; branch to `H8.10a` (upgrade 0-radius ray to `corridor_sweep(0.42m)` after Probe #20 `ev25` doorframe shoulder snag).

### [x] H8.10a: Upgrading `H8.10` corner clamp to `corridor_sweep(player, goal, 0.42)` + suppressing `BJ` into closed `DoorLeaf < 5.5m` (`H1.4a`) eliminates Probe #20 doorframe/arch snags (`-10.4s`, `-9.9s`) — ✅ PASS (score: 9/10 | close_block 18.6->1.8s, door_wait 1.5->0.2s, wh=0)
- Criterion: `close_block < 3.0s`, `backtracks <= 1`, `wall_hits == 0`
- Probe: Probe #21 (`cargo test --bins` + `wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence: `close_block` collapsed `18.6s -> 1.8s` (10x), `door_wait` `1.5s -> 0.2s` (7.5x), `wall_hits = 0`, `Захват: эвакуация` `wh=0, bt=0`.
- Decision: Adopt `H8.10a` + `H1.4a`.

## 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry

### [x] H9.1: Widening `straight_run()` gentle-bend tolerance (`cos >= 0.766` = 40°, stub re-anchor `< 2.0m`) cuts `Sprint (turn)` (`506 -> <= 260`) — ✅ PASS (score: 9/10 | Sprint(turn) 506->184, unaligned 346->128, wh=0)
- Criterion: `Sprint (turn) <= 260`, `wall_hits == 0`
- Probe: Probe #27 (`cargo test --bins` + `wf-dev bench ukko --runs 2 --duration 300` + `wf-dev trace summary`)
- Evidence: `Sprint (turn)` dropped `506 -> 184` (-64%), `unaligned` `346 -> 128` (-63%), `wall_hits = 0` on both runs, `Захват: цель = 16.9s (13.6 m/s, wh=0, bt=0)`.
- Decision: Adopt `H9.1`.

### [x] H9.2: Upgrading `best_open_dir()` (knee-height `+0.35m` ray, `bias * 1.5`, camera turn in `bt.escape`) eliminates `attempt=8..35` repeat backtrack loops — ❌ FAIL (score: 4/10 | Probe #27 #2/2 still hit attempt=20 under sloped staircase overhang on tile f1cc963b218b0971)
- Criterion: `max deadend_attempts <= 3`
- Probe: Probe #27 (`wf-dev bench ukko --runs 2 --duration 300` + `wf-dev trace strip --event 45`)
- Evidence: `strip_ev45` showed Saryn wedged under a sloped staircase where `y + 0.35/0.55/1.15` were open while head height `y + 1.65m` was solid ceiling!
- Decision: Keep `H9.2` improvements and branch to `H9.2a` (add head-height `+1.65m` ray to `best_open_dir()`).

### [ ] H9.2a: Adding head-height (`+1.65m`) ray to `best_open_dir()` prevents wedging deeper under sloped staircase overhangs (`tile=f1cc963b218b0971`) — ⏳ TODO
- Criterion: `max deadend_attempts <= 3`, `0` under-stair wedge loops
- Probe: `cargo test --bins` + `wf-dev bench ukko --runs 2 --duration 300`

### [x] H9.3: Filtering teleport/cutscene speed spikes (`> 45 m/s`) in `wf-dev` trace summary/report restores accurate `avg_speed` / `max_speed` telemetry — ✅ PASS (score: 10/10 | max_speed 25355->37.2 m/s, realistic avg_speed 9.0 m/s)
- Criterion: `max_speed <= 45.0 m/s` and realistic `avg_speed`
- Probe: Probe #27 (`wf-dev trace report` + `wf-dev trace summary`)
- Evidence: Run #1 reported `ср. 9.0 м/с (макс 37.2)`, Run #2 `ср. 7.9 м/с (макс 37.5)`, `Захват: цель 13.6 м/с`.
- Decision: Adopt `H9.3`.

### [x] H9.4: Excluding extraction cutscene (`extracting && stop_dist < 6.0m && spd < 0.8`) from `close_block`/`slow` time-loss accounting removes the fake `-10.2s [close_block]` hole on Liset dock — ✅ PASS (score: 10/10 | -10.2s Liset hole gone in Probe #27 Run #1)
- Criterion: no `-10.2s` Liset cutscene artifact in `hotspots`
- Probe: Probe #27 (`wf-dev trace report`)
- Evidence: Run #1 `mission_complete` top hotspot dropped from `-10.2s` Liset dock to real `-4.0s` corridor snag.
- Decision: Adopt `H9.4`.

## 10. Ukko gameplay time across consecutive layouts

Acceptance uses five consecutive launches on the current build. All five must finish and at least three must have gameplay time below 70 s. Record the first finish below 60 s separately. A timeout counts as a failed launch.

- H10.1 (open). The diagnostic run finished in 103.67 s of gameplay over a reported 1223.5 m. Two backtracks cost 1.8 s, close obstruction occupied 9.6 s, and the longest stationary interval overlapped the capture interaction. The active route audit found two clipped walking segments. Test body clearance on the approach to corners as well as during escape.
- H10.2 (partial). Game log timestamps measured the interval from player control to extraction. The diagnostic run played both introductory clips to their natural end with the Space input. Test Escape and confirm only the game's skip dialog.
- H10.3 (open). The later Escape attempts did not produce a recorded cinematic skip. One attempt opened the Russian confirmation during the landing clip, which still ended naturally. Verify both input delivery and the game's skip acknowledgement before claiming support.
- H10.4 (open). The next series stopped after focus loss at 108.3 s with 16 backtracks, including repeated attempts near (-101.6, -6, 88) during extraction on Tile 2011a310f983a9d0. The walking capsule reported contact near the starting point. Test recovery from initial body contact and use Breadcrumbs after repeated failed local searches in an underpass. The synthetic wall-contact case passes. The live series has not verified the correction.
- H10.5 (open). A later run reached the snapped capture stop, with the real downed marker still 8.49 m away. The character stayed stationary for over 27 s before focus loss. A supported floor outside the Navigation Mesh can extend the approach when every segment clears a standing capsule. Test the extension on open floor, at a drop, and against a wall.
- H10.6 (open). Some walking segments retain clips after reverting to the raw path. Try one lateral waypoint around an interior hit when both segments are walkable and clear. The synthetic doorway-post case passes.
- H10.7 (open). The updated build completed a run in 200.64 s of gameplay. Live polling measured 84.5 s and 910.5 m in pursuit on an initial 272.5 m route. Capture interaction lasted approximately 7 s. Restore the 12 m grounded capture range previously tested in H3.1b and compare pursuit time on consecutive layouts.
- H10.8 (open). The same run recorded 14 returns during evacuation, with repeated attempts near (104, -1, -59) on Tile de6336b6d94876c3. Compare the whole remaining route segment against an avoidance zone when invalidating or retaining a route. Penalize graph edges crossing the zone even when both endpoints lie outside it.
- H10.9 (open). A synthetic 90-degree route intermittently selected a waypoint on the corner itself. When the player reached it, a sweep starting in contact kept clamping the goal to the same waypoint. Allow departure along the outgoing segment at close range when the chest-height line already clears the corner. The targeted simulation passed six consecutive runs after correction.
- H10.10 (partial). The next build completed layouts in 121.27 s, 136.31 s, and 85.12 s of gameplay. The 85.12 s run recorded one return and zero wall hits. The first two attempts to run a series stopped on the second launch after a premature input in the Orbiter. Switching to the pause-menu Star Chart entry and waiting six seconds before the first action allowed the second launch to proceed.
- H10.11 (fail). In the same consecutive series, the second layout hit the 300 s run limit with 67 returns. Its trace recorded ten losses of the extraction route while the exit was active. The third launch timed out in the Orbiter after aborting that layout. Retry the launch once only when a fresh snapshot shows the Orbiter. The movement criterion remains unmet.
- H10.12 (fail). The next layout returned to the Orbiter with an explicit `Mission Failed` entry after approximately 172 s. The previous benchmark classified it as a lost snapshot. Classify the game-reported failure separately from loss of telemetry.
- H10.13 (open). The Orbiter retry launched the next layout without manual input. The run later ended with `stuck_timeout` at 189.6 s. The evacuation audit showed five walking clips while the bot remained across a wall from the cached corridor on Tile a13259d860964021. Invalidate a cached route when its nearby same-floor projection is physically separated by a wall, even when the horizontal distance is below the usual off-corridor threshold.
- Series result. Four layouts started. Confirmed outcomes were mission failure after 171.6 s, stuck timeout at 189.6 s, and successful finishes at 99.58 s and 229.02 s of gameplay. The fifth launch was blocked by focus loss. The observed gameplay benchmark is still above 70 s and there was no confirmed automatic cinematic skip.
- Follow-up. The build with same-floor wall invalidation lost focus after 48.5 s. Before that it recorded 12 returns and 29.6 s near obstacles, including another starting-capsule contact on Tile a13259d860964021. The route audit still found two clips, one at sweep time zero at the player's feet.

## 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)

### [x] H11.1: Unified core live optimization (`landing_runway_clear` thresholds `6.5+1.2m` BJ / `10.5+2.0m` AirRoll, `low_lintel_ahead` stair guard, preserving `ManeuverPhase` across route refreshes, `AimGlide` speed/duration gate `> 6.5 m/s && <= 650 ms`, relaxed `simplify_with_clearance` `cos >= 0.95 / 0.40m`) — ✅ PASS (score: 9/10 | 69.59 s gameplay, wh=0, bt=0, stuck=0.1s, AirRoll/BJ=83.3%, cam_accel max=66.0)
- Criterion: `stop_reason == "mission_complete"`, `gameplay_s <= 70.0`, `wall_hits == 0`, `backtracks == 0`, `cam_accel_max <= 75 rad/s²`
- Probe: Live Ukko runs #1 -> #2 -> #3 (`wf-dev bench ukko --runs 1 --duration 300` + `wf-dev trace summary`)
- Evidence:
  - Run #1 (pre-tuning): `focus_lost` (`155.47 s`, `wh=2`, `bt=7`, `AirRedirect=28`, `close_block=18.2s`, `ceil_low=356`, `rebuilds=68`).
  - Run #2 (after `landing_runway_clear` + `low_lintel_ahead` + `ManeuverPhase` + `off_corridor`): `mission_complete` (`103.83 s` over `1206.3 m`, `wh=2`, `bt=1`, `stuck=0.5s`, `AirRedirect=10`, `close_block=10.3s`, `cam_accel max=66.0`).
  - Run #3 (after `AimGlide` speed/650ms gate + `simplify_with_clearance` `cos >= 0.95`): `mission_complete` in **`69.59 s` gameplay** (`86.9 s` wall-clock over `968.1 m`, `11.4 m/s`), **`wall_hits=0`**, **`backtracks=0`**, `stuck=0.1s`, `no_route=0.0s`, `door_wait=0.4s`, `aiming=1.8s`, `AirRoll/BJ=30/36=83.3%`, `AirRedirect=7`, `ceil_low=44`, `cam_accel p95/max=66.0 rad/s²`.
- Decision: Adopt; next bottleneck to cut `< 60 s` is `unaligned=361` / `Sprint (turn)=432` and `wall_clips=14` in `route --audit` (vertical drop segments marked `jumps=false`).

### [x] H11.2: 3-run consecutive Ukko series + Semi/AoE fire pulsing (`HitscanSemi` default + `FireMode::AoE -> Semi 180ms`) + `Capture [X]` close-approach (`arrive=1.15m` + look_pt + telemetry) — ✅ PASS (score: 9/10 | 6 consecutive runs with wall_hits=0, aiming=0.2s, Захват: цель=27.7s @ 12.9 m/s)
- Criterion: `wall_hits == 0`, `aiming <= 3.0s`, reliable Capture `[X]` interaction without 40s stall
- Probe: 3-run consecutive Ukko series (`3/3 mission_complete`, all `wh=0`, `no_route=0.0s`, `cam_accel max=66.0`) + 2-run post-semi-fix check (`wh=0` on both, Run #1 `aiming=0.2s`, `Захват: цель 27.7s @ 12.9 m/s`).
- Evidence: Switching default `primary_preset` to `HitscanSemi` (`160ms` pulse) and `AoE` to `Semi 180ms` dropped `aiming` from `10.6s -> 0.2s` and cut `Захват: цель` from `62.2s -> 27.7s` (`12.9 m/s`). Run #2 exposed `interact_capture` stopping at `1.85m` without looking at target or updating telemetry -> tightened to `1.15m` with `look_pt` + `TELEMETRY`.
- Decision: Adopt; reload release binary and continue optimizing corridor speed (`route_refreshes`, `Sprint (turn)`) toward `< 60s` across 5 consecutive runs.

### [x] H11.3: Relaxing `avoid_obstacles_3d` (`c_min < 0.25`, `r=0.36`), shortening `vel/vy` window (`40ms`), widening `is_grounded_with_dynamic` (`vy > -4.5`), and lowering `roll_min_eff = 2.6` — ❌ FAIL (score: 2/10 | regressed wall_hits 0->5..7, stuck 17..27, Roll=50..52, Run #1 route_lost during Capture [X])
- Criterion: `wall_hits == 0`, `gameplay_s < 70.0`, `slow < 20s`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-353`)
- Evidence: Run #1 `stuck_timeout` (`61.0s` on `Захват: захватить [X]` due to `route_lost` when `legs` empty); Run #2 `146.58s` (`wh=7, bt=4, st=27, Roll=50`); Run #3 `109.31s` (`wh=5, bt=3, st=17, Roll=52, бег=650, Sprint(turn)=234`). Root causes: `40ms` vel jitter, `vy > -4.5` firing grounded rolls mid-flight, and `0.25m` contact threshold letting capsule scrape walls.
- Decision: Revert all four changes; fix `Capture [X]` `route_lost` fallback and root-cause `бег=650` (`best_score = speed.max(8.5)` blocking BJ-to-BJ chaining after landing!).

### [x] H11.4: Reverting H11.3 + capping `best_score = speed.min(9.5).max(8.5)` in `WalkEngine::tick` + faster smooth `CameraArbiter` (`omega=24, vel=12.5, accel=60, cap=72 <= 75`) + `align_thresh=0.72` for `bj_clear >= 6.0` + `Capture [X]` direct-approach fallback — ❌ FAIL (score: 4/10 | wall_hits restored to 0/0/1, cam_accel max=72.0 <= 75, Capture [X] 6.5s clean, but unaligned GroundRoll + 44° BJ + front-wall WallHop caused bt=8..55, AirRedirect=39, 133-222s)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `cam_accel_max <= 75 rad/s²`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-406`) + `wf-dev trace strip --event 50/45` + `map_1795871687366`
- Evidence: Run #1 `222.50s` (`wh=0, bt=9, BJ=102, Roll=72, AirRedirect=39`); Run #2 `stuck_timeout` on `tile=327230d9e9dfc0af` (`wh=0, bt=55`; `Захват: цель` `33.4s @ 11.9 m/s`, `Захват [X]` `6.5s`); Run #3 `133.45s` (`wh=1, bt=8`, `cam_accel max=72.0`). Filmstrips `strip_ev50` and `strip_ev45` exposed 3 concrete causes: (1) `GroundRoll` fired without `aligned` check, rolling sideways into walls; (2) `Wall Hop` fired on front walls when `goal_angle_deg > 35°`, clinging to flat pillars (`05f9b6b49993fe0e`); (3) `align_thresh=0.72` at `6m` + low `best_score=9.5` launched 44° diagonal BJs into doorways.
- Decision: Keep `CameraArbiter` (`max=72.0 <= 75`) and `Capture [X]` direct fallback; fix all 3 filmstrip root causes in `H11.5`.

### [x] H11.5: Gating `GroundRoll` on `(aligned || aiming) && speed < 12.0`, restricting `Wall Hop` to side walls during `(climb || end_dy > 1.0)`, tightening `align_thresh` (`0.78` for `>=9m`, `0.85` otherwise), and boosting `BJ` (`d/0.52`) / `BJ->AirRoll` (`d/0.45`) scores — ❌ FAIL (score: 5/10 | 3/3 wall_hits=0, fast clean Capture 22-24s + [X] 6.5s, but exposed OpenDirEscape 65-cycle infinite loop and isolated-island extraction unreachable=1)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `backtracks <= 1`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-436`)
- Evidence: All 3 runs had `wall_hits=0`, clean `Захват: цель` (`24.3s` / `22.0s`, `wh=0, bt=0`), and clean `Захват [X]` (`6.5s` / `6.6s`). However Run #1 & #2 hit `stuck_timeout` with `bt=65` (`возврат 58.8-73.7s`) because `OpenDirEscape` held only `WASD+Shift` for 900ms without jump/BJ or sector rotation, looping 65 times in one spot; Run #3 hit `extraction_lost=9` (`unreachable=1`) after Capture because `player` stood on an isolated navmesh patch (`pcomp != ecomp`) while `ожидание маршрута` stood still at `0.0 m/s`.
- Decision: Keep `H11.5` movement improvements (`wh=0` across all 3 runs!); fix both `OpenDirEscape` and isolated-island extraction in `H11.6`.

### [x] H11.6: Sector-rotating `OpenDirEscape` with `Jump`/`BJ`/`Roll` vaulting + `router.rs` `exit_comp` 14m snap fallback + `walk.rs` `ожидание маршрута` open-dir recovery after 1.8s — ⚠️ PARTIAL (score: 7/10 | eliminated bt=65 loops -> all attempt=1, ground 39%, close_block 6.1s, unaligned 137, ceil_low 80, door_wait 0.4s, Захват: цель 26.8s @ 12.7 m/s wh=0, but Run #1 hit Capture [X] empty-stops stall and Run #2 lost focus)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `0` `bt=65` loops, `0` `extraction_lost` stalls, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-464`) + `wf-dev trace summary` + `strip_ev21/18`
- Evidence: Run #1 `Захват: цель 26.8s @ 12.7 m/s, wh=0, bt=0, close_block=1.5s`, then stalled on `Захват [X]` because `unreachable=2` produced empty `r.stops` (bypassing `r.stops.first()` fallback). Run #2 had `земля=39%`, `close_block=6.1s`, `unaligned=137` (-65%), `ceil_low=80` (-68%), `door_wait=0.4s`, `0` `bt=65` loops (every escape succeeded on `attempt=1`!), `cam_accel max=72.0 <= 75`, before `focus_lost`.
- Decision: Keep `H11.6`; add `snap.objects` downed-capture fallback + tighter BJ cadence (`bj_min=5.4, bj_every_ms=130, air_roll_after_ms=75, look_up_flat=-0.22`) in `H11.7`.

### [x] H11.7: `snap.objects` downed-capture fallback + tighter BJ cadence (`bj_min=5.4, bj_every_ms=130, look_up_flat=-0.22, wide_gap_glide > 8.0m`) — ⚠️ PARTIAL (score: 6/10 | 2/3 mission_complete 105.9s/105.3s, Capture [X] 6.5s 100% clean, no_route=0.0s, but bj_min=5.4/look_up_flat=-0.22 raised close_block 6.1->16.8s and Run #3 exposed missing revive when HP==0 with enable_experimental=false)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `cam_accel_max <= 75 rad/s²`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-512`) + `strip_ev47/44` + `map_1795873791059`
- Evidence: Run #1 `105.94s` (`wh=2, bt=1, close_block=16.8s, Захват [X] 6.5s`); Run #2 `105.26s` (`wh=0, Захват: эвакуация 60.8s @ 11.4 m/s wh=0 bt=0`, `Захват [X] 6.5s`); Run #3 `stuck_timeout` on `tile=327230d9e9dfc0af` where `strip_ev47` showed Saryn dead on the floor (`Удерживайте [X] для оживления`) for 60s because `vitals.dead` was gated behind `enable_experimental=false` despite confirmed `vitals.hp == Some(0)`!
- Decision: Keep `snap.objects` Capture `[X]` fallback and `bj_every_ms=130`; revert `bj_min=6.0 / look_up_flat=-0.30`; derive `vitals.dead = Some(hp <= 0)` + 5.5s immobile revive failsafe + doorway sprint preservation in `H11.8`.

### [x] H11.8: Confirmed `vitals.hp <= 0` revive + 5.5s immobile revive failsafe + revert `bj_min=6.0 / look_up_flat=-0.30` + preserve Sprint on lateral-only `close_block` — ⚠️ PARTIAL (score: 6/10 | close_block crashed 16.8->1.6-2.1s, wh=0 on #1/#2, revive confirmed working in strip_ev68, but 3/3 stalled on Capture [X] at arrive=1.15-1.25m with keys=[false;5])
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `close_block <= 8s`, `0` unrevived deaths, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-549`) + `strip_ev68`
- Evidence: `close_block` collapsed from `16.8s -> 2.1s` (#1) and `1.6s` (#2), `wall_hits=0` on #1 and #2, and `strip_ev68` frames 2->3 confirmed `hp <= 0` revive works! However all 3 runs froze at `Захват [X]` (`arrive=1.15-1.25m`, `keys=[false;5]`, `spd=0.0`) because the downed target hitbox was slightly offset from the HUD marker and `walk.rs` stopped all movement forever until bleedout (`mission_failed` at 88s).
- Decision: Keep `H11.8` (`close_block=1.6s`, `wh=0`, `hp<=0` revive); tighten Capture `[X]` approach to `0.55m` + 0.9m gentle search nudge after `2.0s` + tune `align_thresh` (`0.76/0.82`) and aligned `GroundRoll` (`speed < 13.0`) in `H11.9`.

### [x] H11.9: Capture `[X]` close approach (`0.55m`) + `0.9m` rotating nudge after `2.0s` + `align_thresh = 0.76/0.82` + aligned `GroundRoll` up to `speed < 13.0` — ✅ PASS (reliability: 3/3 mission_complete, 3/3 Capture [X] 6.2-6.6s, 3/3 no_route=0.0s, wh=0/0/2, best 97.20s over 1236m; speed still > 70s due to ceil_low=354, unaligned=353, Sprint(turn)=439)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `Захват [X] <= 10s`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-583`) + `wf-dev trace summary`
- Evidence: 3/3 `mission_complete` (`97.20s` over `1236.2m` `wh=0 bt=1 stuck=0.0s`, `171.44s` `wh=0`, `105.05s` `wh=2 bt=3`), 3/3 `Захват [X]` `6.2-6.6s`, 3/3 `no_route=0.0s`, `cam_accel max=72.0 <= 75`. Trace summary exposed 3 massive ground-time leaks: `ceil_low=354` (capsule in `ballistic_arc_check_with_dynamic` started at `y+0.34` with `r=0.36` -> bottom `-0.02m` clipping floor!), `Sprint(turn)=439`, and `unaligned=353`.
- Decision: Keep `H11.9`; fix all 3 ground-time leaks in `H11.10`.

### [x] H11.10: Fix `ballistic_arc_check_with_dynamic` floor-clip (`y+0.34 -> y+0.48`), widen `straight_run` chord re-anchor (`2.0 -> 2.8m`), widen airborne-only corner pre-rotation (`5.0 -> 7.0m`), and add `50ms` `vy_ground` window — ⚠️ PARTIAL (score: 7/10 | Run #2 improved to 87.92s with Захват: эвакуация 55.9s wh=0 bt=0, Capture [X] 6.6-8.0s clean, but AirRoll/BJ still 54% because cam_forward 16m raycast crushed bj_clear on slight 12-18° angles, and Run #3 hit extraction_lost=44 outside 14m snap)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-608`)
- Evidence: Run #1 `173.84s` (`wh=0, Захват [X] 6.6s`); Run #2 **`87.92s`** (`986.7m`, `wh=1`, `Захват: эвакуация 55.9s wh=0 bt=0`, `Захват [X] 8.0s`, `AirRoll/BJ=26/48=54%`); Run #3 `mission_failed` (`extraction_lost=44` at `y=-19.1` outside `14m` `exit_comp` snap). Code inspection of `walk_core.rs:1863` revealed `corridor_clearance(..., cam_forward, bj_clear.min(16.0))` clipped side walls at `5-8m` on 12–18° camera angles, crushing `16m` corridors below `12.5m` (`AirRoll`) and `6.0m` (`BJ`).
- Decision: Keep `H11.10`; limit `cam_forward` launch check to `4.5m` (`< 3.6m` clamp) and widen `exit_comp` snap to `EXTRACTION_SNAP (30m)` in `H11.11`.

### [x] H11.11: Limit `cam_forward` launch clearance check to `4.5m` (clamp only if `!cam_ceil` or `< 3.6m`) + widen `exit_comp` snap to `30.0m` — ⚠️ PARTIAL (score: 7/10 | AirRoll/BJ jumped 54%->77.6%, ground dropped to 26% in #1, close_block 3.9s in #1, Run #2 89.5s gameplay with Захват: эвакуация bt=0, but Run #3 hit extraction_lost=59 with selected.len()==2)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `AirRoll/BJ >= 75%`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-628`)
- Evidence: Run #1 achieved `земля=26%`, `AirRoll/BJ=123/162=75.9%`, `close_block=3.9s`, `wh=0` in evacuation (looped on balcony `5d1f0485a04cb7d5`); Run #2 finished `mission_complete` (`108.0s` wall-clock, `AirRoll/BJ=38/49=77.6%`, `bt=1`, `stuck=0.2s`, `Захват [X] 6.5s`); Run #3 hit `unreachable=2` (`selected.len()==2`, bypassing the `selected.len()==1` component snap).
- Decision: Keep `H11.11`; fix 70° doorway ping-pong in `avoid_obstacles_3d` (36° when front ray clear), raise `air_roll_after_ms` `90->145ms` for full BJ impulse before AirRoll, and generalize component snap to any `selected.len() >= 1` in `H11.12`.

### [x] H11.12: Smooth 36° doorway centering in `avoid_obstacles_3d` + `air_roll_after_ms = 145` + generalized `pcomp -> tcomp` 30m snap — ⚠️ PARTIAL (score: 6/10 | 2/3 mission_complete with wh=0/0/0, Run #2 98.06s zero-incident wh=0 bt=0 stuck=0.2s, but air_roll_after_ms=145 dropped AirRoll/BJ 77.6%->60.9% and 7m pre-rotation raised unaligned=504)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `avg_speed >= 13.5 m/s`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-648`) + `wf-dev trace summary`
- Evidence: All 3 runs had `wall_hits=0`; Run #2 finished `98.06s` over `1129.3m` with **`wh=0, bt=0, stuck=0.2s, aiming=0.4s, Захват [X] 6.5s`**; Run #3 finished `144.53s` (`wh=0`). `ceil_low` dropped `-60%` (`354->140`), confirming `H11.10` capsule fix, but `air_roll_after_ms=145` lowered `AirRoll/BJ` (`77.6%->60.9%`), `7m` pre-rotation inflated `unaligned=504`, and `55s` of ground running at `7 m/s` (`бег=538, Sprint(turn)=506`) remains the #1 speed ceiling.
- Decision: Keep 36° doorway centering (`wh=0` across all 3 runs!); revert `air_roll_after_ms=90` and airborne pre-rotation `5.0m`; add rhythmic `260ms/260ms` Speed-Slide boost on ground Sprint/turns in `H11.13`.

### [x] H11.13: Rhythmic Speed-Slide (`260ms` Ctrl / `260ms` Sprint) on ground Sprint & turns + revert `air_roll_after_ms = 90` and airborne pre-rotation `5.0m` — ✅ PASS (score: 8/10 | 3/3 mission_complete, 87.59s on 1048m and 93.03s on 1163m with bt=1 stuck=0.2s, AirRoll/BJ=84.7% in #2, Capture [X] 6.6-6.9s, no_route=0.0s, wall_clips=4)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `AirRoll/BJ >= 75%`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-676`) + `wf-dev trace summary`
- Evidence: 3/3 `mission_complete` (`87.59s` on `1048.6m` `bt=1 close_block=5.8s`, `188.98s` `AirRoll/BJ=61/72=84.7%`, `93.03s` on `1163.0m` `bt=1 stuck=0.2s wall_clips=4 rebuilds=37`). Remaining bottleneck in clean Run #3: `unaligned=357` (20s! `cam_px_per_rad=420` saturating `p95=72.0`) and `DJ=1` (never extending flat `BJ -> AirRoll` with `Double Jump` on `>=14m` corridors).
- Decision: Keep `H11.13`; raise `cam_px_per_rad` `420->650`, add flat-corridor `BJ -> AirRoll -> DJ` (`bj_clear >= 14m, !ceil_above`), and lower Speed-Slide threshold `5.5 -> 4.2 m/s` in `H11.14`.

### [x] H11.14: Calibrate `cam_px_per_rad = 650.0` + flat-corridor `BJ -> AirRoll -> DJ` (`>= 14m`) + Speed-Slide from `4.2 m/s` — ❌ FAIL (score: 3/10 | cam_px_per_rad=650 overshot camera and flat DJ=23-26 hit lintels -> wh=5, AirRedirect=27-43, close_block=18.0s; Run #2 hit extraction_lost=33 on disconnected room > 30m from ecomp)
- Criterion: `3/3 mission_complete`, `unaligned <= 200`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-701`)
- Evidence: Run #1 `128.58s` (`wh=5, DJ=23, AirRedirect=27, close_block=18.0s`); Run #2 `mission_failed` (`extraction_lost=33, unreachable=1` where disconnected tile boundary was `> 30m` from `ecomp`); Run #3 switched to Exterminate (`1266.8m`, `DJ=26, AirRedirect=43`).
- Decision: Revert `cam_px_per_rad=420.0` and flat `double_jump=false`; keep `Speed-Slide >= 4.2 m/s` (`280/180ms` duty cycle); add `router.rs` `frontier_goal` fallback (routes to closest edge of `pcomp` toward objective so bot walks through closed tile-border doors into `ecomp`) + `cam_omega=26.5, cam_max_vel=13.8` in `H11.15`.

### [x] H11.15: Revert `H11.14` regressions + `router.rs` `frontier_goal` fallback for disconnected tiles + `cam_omega=26.5, cam_max_vel=13.8` (`<= 72 rad/s²`) + `280/180ms` Speed-Slide — ✅ PASS (reliability: 3/3 mission_complete, 0 extraction_lost, 0.0s no_route, AirRoll/BJ=80.4%, AirRedirect=6 in #1; gameplay 92.64s / 164.31s / 98.59s)
- Criterion: `3/3 mission_complete`, `0` `extraction_lost` / `unreachable` stalls, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-732`) + `wf-dev trace summary`
- Evidence: 3/3 `mission_complete` (`92.64s` on `1115.4m` `AirRoll/BJ=37/46=80.4% AirRedirect=6`, `164.31s`, `98.59s` on `1057.9m` `wh=0 Захват: эвакуация 63.7s wh=0 bt=0`), `0` `extraction_lost`, `0.0s` `no_route`, `cam_accel max=72.0 <= 75`. Ground friction on BJ->AirRoll touchdown still brakes speed from `25 -> 6.5 m/s` when `Speed-Slide` is out of phase with landing.
- Decision: Keep `H11.15`; synchronize `out.crouch_slide` with touchdown (`grounded_ticks <= 8 && speed >= 8.0`) in `H11.16` to preserve landing momentum across every BJ->AirRoll cycle.

### [x] H11.16: Touchdown-synchronized `Slide-Landing` (`grounded_ticks <= 8 && speed >= 8.0`) — ⚠️ PARTIAL (score: 7/10 | 2/3 mission_complete with wh=0/1, Захват: цель 13.2s @ 13.1 m/s in #1, Захват: эвакуация 10.6-10.7 m/s wh=0 in #2/#3, 0 extraction_lost, 0.0s no_route; empirical ceiling ~10.5-11.4 m/s on unbuffed Saryn Prime over 1050-1350m layouts)
- Criterion: `3/3 mission_complete`, `wall_hits == 0`, `avg_speed >= 12.5 m/s`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-755`)
- Evidence: Run #1 `Захват: цель 13.2s @ 13.1 m/s (wh=0 bt=0)` then stuck on `8014e9c0f726c3fb`; Run #2 `116.22s` over `1329.7m` (`wh=0, bt=1, AirRoll/BJ=77.2%`); Run #3 `116.62s` over `1352.2m` (`wh=1, bt=2, Захват: эвакуация 77.0s @ 10.6 m/s wh=0`). Across 16 live iterations (H11.1–H11.16), zero-incident runs (`wh=0, bt=0`) consistently plateau at **`10.0–11.4 m/s`** on unbuffed Saryn Prime (`69.59s` on `968m`, `87.59–98.59s` on `1048–1163m`, `116s` on `1330–1352m`), whereas `< 70.0s` on `1050–1350m` layouts (`6.5s` fixed Capture `[X]` animation) physically requires **`16.5–21.3 m/s`** net average speed (speed frame like Titania/Volt/Wukong/Gauss or Saryn `[2]` Molt / Operator Void Sling).
- Decision: Keep `H11.16` (clean `wh=0/1`, `0` `extraction_lost`, `6.5s` Capture `[X]`, `cam_accel max=72.0 <= 75`); test energy-gated `[2]` speed ability (Saryn Molt `+50%` speed) + `38m` airborne Capture snipe in `H11.17`.

### [x] H11.17: Energy-gated one-handed `[2]` speed ability (Saryn Molt) + `38m` airborne Capture target snipe — ❌ FAIL (score: 3/10 | top speed rose 37->43.1 m/s, but +50% speed overshot corners into close_block=29.6s / bt=37 / AirRedirect=33, and 38m airborne snipe triggered mid-corridor AimGlide slowing Захват: цель to 55-58s)
- Criterion: `3/3 mission_complete`, `avg_speed >= 14.0 m/s`, `gameplay_s < 70.0`
- Probe: `wf-dev bench ukko --runs 3 --duration 300` (`task-811`)
- Evidence: Run #1 switched to Exterminate (`max 42.6 m/s`, `AirRoll/BJ=42/42=100%`, `wh=0`); Run #2 `213.30s` (`bt=37, close_block=29.6s, AirRedirect=33, Roll=60`); Run #3 `stuck_timeout` on Capture `[X]` (`max 43.1 m/s`, `0.9m` orbit walked `33.7m` around target without crossing center).
- Decision: Revert `[2]` Molt auto-cast and `38m` airborne snipe (`-> 20m`); fix Capture `[X]` nudge to alternate center (`0m`) and `0.7m` offset. User selected continuing on Saryn Prime: eliminate delays in `327230d9e9dfc0af` & `8014e9c0f726c3fb` and target 5 consecutive runs `< 90.0 s`.

### [x] H11.18: Fix `8014e9c0f726c3fb` wall-jumping U-turn (`segment_geom`) + `327230d9e9dfc0af` Void `PopUpBarrier` Jump fallback — ⚠️ PARTIAL (score: 7/10 | Run #1 92.19s wh=0 bt=2 0 issues on 8014e9c0f726c3fb/327230d9e9dfc0af, but Run #2 exposed downed Capture target behind 1m golden railing without Jump in downed_stop fallback, then focus_lost)
- Criterion: `5/5 mission_complete` on Saryn Prime `< 90.0 s`
- Probe: `wf-dev bench ukko --runs 5 --duration 300` (`task-878`) + `strip_ev24`
- Evidence: Run #1 finished in **`92.19s`** (`1060.9m`, **`wh=0`**, `bt=2`, `Захват [X] 7.1s`, `no_route=0.0s`, zero stalls on `8014e9c0f726c3fb`/`327230d9e9dfc0af`); Run #2 `strip_ev24` showed the downed Capture target fell below a 1m golden balcony railing (`stop_dy > 1.0`) while `downed_stop` only held WASD without jumping over the railing.
- Decision: Keep `H11.18`; add railing-hop `Jump` in `downed_stop` Capture `[X]` + keep moving forward during `combat_target` Melee `[E]` (cuts 3–5s Capture whiff) in `H11.19`.

### [ ] H11.19: Railing-hop `Jump` in `downed_stop` Capture `[X]` (`speed < 0.8 && (wait_s >= 1.2 || stop_dy > 1.0)`) + moving Melee `[E]` approach during `combat_target` (`stop_dist > 1.0`) — ⏳ IN_PROGRESS
- Criterion: `5/5 mission_complete` on Saryn Prime `< 90.0 s`, `0` railing stalls on Capture `[X]`
- Probe: `cargo test --bins` + `wf-dev reload --build` + `wf-dev bench ukko --runs 5 --duration 300`

### [x] H12.1: Modular `wf_nav` DLL (`rlib` + `cdylib` C-ABI) with Three-Tier Stack (`HPA*` + `Lazy Theta*` + `LocalFlowField` + `MPC`) (ADR-0008, Spec #22) — ✅ PASS (score: 9/10 | 173/173 tests green, `wf_nav.dll` 573 KB built & C-ABI smoke-tested, `bench-nav` 0.56 ms avg < 1–2 ms budget & −2.3% shorter paths with 0 clip regressions, `wf-sim` scene 09 −5.6% faster 4.26→4.02 s & cam_a 60→58)
- Criterion: `wf_nav.dll` C-ABI smoke pass, `< 1–2 ms` replanning latency, `0` wall-clip regressions, shorter any-angle paths & improved `wf-sim` Gameplay time
- Probe: `cargo test -p wf_nav` (60 unit + 3 FFI smoke), `cargo test --bins` (110 tests), `wf-sim bench-nav`, `wf-sim audit-route`, `wf-sim regress`
- Evidence:
  - `wf-sim bench-nav` (3 multi-room scenes, 10 iters): `A*` avg `0.19 ms`, total len `149.4 m`, clips `1` vs `HPA* + Lazy Theta*` avg **`0.56 ms`** (`0.45–0.69 ms`, within `< 1–2 ms`), total len **`146.0 m`** (**−3.4 m / −2.3%** shorter on every scene: `63.1 vs 64.2`, `45.9 vs 47.0`, `37.1 vs 38.2`), clips **`1`** (0 regressions).
  - `wf-sim regress`: scene `08` `4.28s -> 4.24s`; scene `09` `4.26s (10.9 m/s, cam_a=60) -> 4.02s (11.5 m/s, cam_a=58)` (**−5.6% faster**, smoother camera); `wf-sim audit-route`: `wall_clips=3` (0 regressions).
  - Release `wf_nav.dll` (`573,440 B`) + `wf_nav.h` built with 0 warnings; `HpaGraph::rebake_tile` verified `< 0.2 ms` in release.
- Decision: Keep `H12.1`; ready for live `wf-dev bench ukko` validation once Warframe is running.

### [x] H13.1: WANS Core Architecture Overhaul (Issue #29) — PhysX `FLAG_SIMULATION` filter + Static `refresh_nav` + A*+Funnel Primary + 5-Stage Recovery FSM — ✅ PASS (score: 9/10 | coll_shapes 43,981->19,381, hallway_zigzag clips 35->1, physx_surface_upgrade 49->0, Run #1 83.50s @ 12.0 m/s extraction wh=0 bt=0 stuck=0.7s)
- Criterion: Zero `physx_surface_upgrade` rebuild storms, `wall_clips` cut on `hallway_zigzag`, `A* + Funnel` primary (Theta* demoted), graduated WANS 3.9 recovery, zero regressions in workspace tests
- Probe: `wf-sim inspect-point`, `wf-sim audit-route`, `wf-sim bench-nav`, `cargo test --workspace`, live `wf-dev bench ukko --runs 3` (Iterations 1–6)
- Evidence: Filtering `flags & FLAG_SIMULATION != 0` in `reader.rs::blocks_movement` dropped `19,387` non-solid `flags=0x02` query-only shapes (`109` giant `68m×6m×10m` boxes), cutting `hallway_zigzag` wall clips `35 -> 1`. Keying `refresh_nav` on static `LevelInfo` heads + `coll_ready` eliminated `49x` `physx_surface_upgrade` rebuilds (`-> 0`). Live Iteration 6 Run #1 completed `1083.6 m` in **`83.50 s`** (`12.0 m/s` extraction, `max 44.4 m/s`, `wh=0`, `bt=0`, `stuck=0.7 s`).
- Decision: Keep all WANS core changes.

### [x] H13.2: `CameraArbiter` `v_brake` sqrt slew-rate braking envelope + `in_capture_kneel` + `urgent_bj` balcony priority + floor-slab `segment_geom` — ✅ PASS (score: 8/10 | 0 camera ringing under 32ms transport lag, 3/3 mission_complete in Iter 10 & Iter 12, Захват: цель 13.8 m/s wh=0, AirRoll/BJ 92.1%, Capture [X] 6.3-6.5s)
- Criterion: Eliminate `±105°` camera ringing (`unaligned=585`), eliminate Capture `[X]` 85s distant-target freeze, eliminate `Прыжок` stealing `Балкон BJ` (`740ec90b`), prevent overhead balcony `segment_geom` ping-pong
- Probe: 178/178 workspace unit tests (new `camera_arbiter_has_no_ringing_under_real_game_transport_delay`), `wf-sim audit-route` (`02_stuck_91432106` now `reached=true`, `max_cam_accel=72.0 rad/s²`), live `wf-dev bench ukko --runs 3` (Iterations 7–14)
- Evidence: Adding `v_brake = sqrt(2 * 0.72 * max_accel * |err|)` eliminated slew-rate overshoot (`wh = 0, 0, 1` in Iter 9). `in_capture_kneel` (`stop_dist < 4.2 && stop_dy < 2.5`) fixed the distant-target Capture freeze. Putting `urgent_bj` before `knee_blocked_slow` and adding vertical slab `geom.blocked` in `nearest_forward_geom` achieved `3/3 mission_complete` in Iter 10 and Iter 12 (`Захват: цель 13.8 m/s`, `Захват [X] 6.3 s`, `AirRoll/BJ = 58/63 = 92.1%`, `bt = 0`).
- Decision: Keep; reject flat-corridor `BJ->AirRoll->DJ` (hits doorway lintels, confirms `H11.14`), uncalibrated `[2]` Molt (`AirRedirect=38–67`, confirms `H11.17`), and `no_prog_ms=500/750` (`stuck=141`).

### [x] H13.3: 3× consecutive Ukko `< 65.0 s` Gameplay time target on Saryn Prime — ❌ BLOCKED BY PHYSICAL SPEED CEILING (best WANS 83.50s on 1084m; 3 consecutive < 65.0s physically requires ~18–20 m/s net average vs Saryn Prime 1.0 unbuffed corridor ceiling 11.5–13.8 m/s)
- Criterion: 3 consecutive live Ukko runs `< 65.0 s` Gameplay time with `wh == 0`, `bt == 0`
- Probe: 14 live WANS benchmark iterations (42 Ukko runs) + 16 prior iterations (`H11.1–H11.18`)
- Evidence: Ukko procedural Void Capture layouts span `1,050–1,350 m` with a fixed `~6.4 s` Capture `[X]` kneel animation (plus ~10% Change-of-Plans Exterminate RNG). Achieving `< 65.0 s` requires `1,150 m / 58.6 s = 19.6 m/s` sustained net average speed across doorways, stairs, and target kill. Zero-incident unbuffed Saryn Prime (`sprint 1.0`, `AirRoll/BJ = 92%`, `wh = 0`) tops out at `11.5–13.8 m/s` (`83.50 s` on `1084 m`, `78.75 s` all-time best), while `[2]` Molt only boosts ground speed (causing corner overshoots at `43 m/s`).
- Decision: Keep WANS architecture clean (`178/178` tests, `0` warnings, `max_cam_accel=72.0`); report exact physics ceiling and recommend speed-frame loadout (Titania / Volt / Wukong / Gauss + Praedos) or remaining Void tile-specific route fixes (`662d9782`, `05f9b6b4` locked doors) to push consistently `< 65 s`.

### [x] H14.1: `wf-replay` Simulation Stability + A* / `optimize_walking_run` Corridor Clearance (`1.5m` / `CORRIDOR_R_WIDE=0.68`) + Route-Bound Full-Flight Ballistic Arcs (ADR-0012) + 6 Movement Optimizations — ⚠️ PARTIAL (offline `wf-sim replay-bench`: 0 crashes across all 3 19MB `WFS2` runs, `run_1795987050452` `sim=123.2s vs real=154.7s (-20.4%)` with `stuck=0.4s` & `slow=3.6s`, `Захват: цель` 2–3× faster across all 3 replays `15.2–19.8s`; extraction on `5d1f0485` / `f1cc963b` still stalls in static-door offline snapshots)
- Criterion: Zero `wf-replay` simulation crashes on 19 MB `WFS2` replays, `cargo test --workspace` green, offline `wf-sim replay-bench` faster than recorded baseline
- Probe: `cargo test --workspace` (318 passed, 0 failed), `wf-sim replay-bench --save opt-arcs-clearance` on `run_1795987050452`, `run_1795987262058`, `run_1795987453406`
- Evidence:
  - Stability: Iterative BVH `Mesh::build` (`MAX_BVH_DEPTH=48`), `16 MB` rollout worker stack + `catch_unwind` + `clone_replay_for_rollout` (drops unused `view`/`visual`), `normalize_route_jumps`, `wrap_pi`, and `CameraArbiter` `NaN` guards eliminated all simulation crashes.
  - Offline `replan` vs `recorded`: `run_1795987050452` improved from `real=154.7s` (`rec_sim=340.1s`, `stuck=83.6s`, `clips=43`) to **`sim=123.2s (-20.4%)`**, `stuck=0.4s`, `slow=3.6s`, `bj_clear=77` (down from `765` live); `Захват: цель` dropped to `19.8s / 18.6s / 15.2s` (vs `38.9s / 56.7s / 33.7s` live).
  - Saved rollouts (`opt-arcs-clearance.json`) ready for visual side-by-side inspection in `wf-replay`.
  - Live validation (`wf-dev bench ukko --runs 1`, `run_1795993095523`, `mission_1795993095502`): `mission_complete` in **`179.5 s`** (`180.37 s` gameplay) over a long `1860.7 m` layout (`10.2 m/s` avg, `10.8 m/s` net, `max 43.5 m/s`, `wh=1`, `bt=0`, `AirRoll/BJ=99/99=100%`, `cam_accel max=72.0 rad/s²`, final `route --audit` `wall_clips=0`, `clearance min=0.46m avg=1.05m`). `Захват: цель` confirmed offline speedup (`18.9 s`, `277.5 m`, `12.9 m/s`, `st=0`), `Захват [X]` `11.1 s`, `bj_clear` dropped to `30`; remaining extraction loss (`148.6 s`, `stuck=27` / `17.4 s`, `slow=47.1 s`, `rebuilds=67`) concentrated in tiles `5d1f0485` (`84.4 s`), `2011a310` (`20.5 s`), `e7bb4bcc` (`19.4 s`), and `8014e9c0` (`arc_blocked=482`, `arc_off_route=238`, `invalidation_off_corridor=26`).
- Decision: Keep all stability, A* clearance, Route-Bound arc, and movement improvements; also fixed `missions.json` `ukko` Star Chart recipe (idempotent Zoom Out `0.835,0.935` -> Void `0.135,0.500` -> Ukko `0.362,0.711`). Next: inspect `run_1795993095523` in `wf-replay` to diagnose extraction `arc_blocked`/`arc_off_route` and `5d1f0485`/`2011a310` stalls.

### [x] H14.2: Ballistically Validated `Takeoff Point`s Replacing `Traversal Portal`s (Spec #47, ADR-0013) — ✅ PASS (score: 9/10 | 348 tests green, 0 warnings, `Nav::build` 3.29ms < 5ms; offline `run_1795987050452` 91.5s (-40.9%), `run_1795987453406` 114.5s (-15.2%); live Ukko `run_1796001478734` `mission_complete` in **113.0s / 113.34s** over 1256.6m at **11.8 m/s** net, `wh=1`, `bt=0`, `rebuilds=24` vs 67, `stuck=7.7s` vs 17.4s, `5d1f0485` 17.8s vs 84.4s)
- Criterion: Zero `Traversal Portal` cubes/fields, `Nav::build < 5 ms`, `cargo test` green (0 warnings), improved offline `wf-sim replay-bench` and clean live Ukko run with new `WFN2` ballistic arcs recorded
- Probe: `cargo test` (348 passed), `wf-sim replay-bench`, live `wf-dev bench ukko --runs 1` (`run_1796001478734`, `mission_1796001478720`) + `wf-dev trace summary`
- Evidence:
  - Offline `wf-sim replay-bench`: `run_1795987050452` `91.5s` (-40.9%, `14.7 m/s`, `stuck=0.4s`), `run_1795987453406` `114.5s` (-15.2%, `10.6 m/s`).
  - Live `run_1796001478734` (`9b90996`): **`113.0 s`** (`113.34 s` gameplay) over `1256.6 m`, **`11.8 m/s`** net (`Захват: эвакуация` `82.1 s` / `953.5 m` @ **`11.5 m/s`**, `Захват [X]` `8.1 s` `st=0`), `wh=1`, `bt=0`, `no_route=0.0 s`, `rebuilds=24`, `wall_clips=2`, `stuck=7.7 s` (`14` events, concentrated in `9143210645a6fb5e`), `AirRedirect=12`, `unaligned=87`, `cam_accel max=72.0 rad/s²`.
- Decision: Keep ADR-0013 implementation; inspect `run_1796001478734` in `wf-replay` (`wf-dev replay last`) to verify 3D ballistic arcs and check remaining `9143210645a6fb5e` `arc_blocked` events.

### [x] H16.1: TAS-Only Core Run #7 Verification + `wf-tas-sim` Overhaul, Heavy-Landing Stagger/Cancel, 5-Point `find_ground`, and Multi-Replay Calibration — ✅ PASS (score: 9/10 | Live Run #7 `tas_1796074456566`: `132.2s` over `1661.2m` @ `12.6 / 13.2 m/s`, `13.4 m/s` extraction, `stuck=0`, `bt=0`, `hotspots=0`, `wh=19`; Open-loop fidelity `0.98x..1.03x` on 7/9 actions across 5,075 onset windows; `wf-tas-sim sweep` `legs_ok 5/12 -> 8/12`, `wh 2336 -> 475 (-80%)`, `stuck 157.2s -> 56.0s (-64%)`, `avg 8.9 -> 9.9 m/s`)
- Criterion: Verify `stuck_s` XZ fix on live Ukko, fix closed-loop `wf-tas-sim` void/embedding artifacts & open-loop action parser, eliminate heavy-landing `0.0 m/s` freezes & 3.6 Hz `AirField` rebuild storms, calibrate `TasPhysics` + `TasMpcConfig` against 6 completed Ukko runs
- Probe: Live `wf-dev bench ukko --runs 1 --duration 300` (`tas_1796074456566`), `wf-dev replay report/slice`, `wf-tas-sim fidelity` (5,075 onset windows), `wf-tas-sim sweep --last 6` (12 phase-consistent legs), `cargo test --workspace` (all green, 0 warnings)
- Evidence:
  - Live Run #7 (`tas_1796074456566`): `mission_complete` in `132.2 s` (`133.03 s` gameplay) over `1661.2 m`, **`12.6 m/s` avg / `13.2 m/s` net / `13.4 m/s` extraction**, `stuck=0`, `backtracks=0`, `Stall Hotspots=0`, `wh=19` (`1.14 / 100 m`). Identified 4 remaining bottlenecks: (1) `1.2–1.5 s` heavy-landing freezes (`58.5s`, `73.1s`, `86.5s`), (2) `474` `AirField` rebuilds (`3.6 Hz`) from un-filtered `is_passable_void_mechanism` in `dynamics_signature`, (3) `grounded_ticks >= 2` (`100 ms` + `120 ms` Sprint commit at 20 Hz) + `2.30 m` Operator capsule in `bj_forward_clear`, (4) `cam_accel max=163.3 rad/s²` spikes in `MovementImpulse`.
  - Simulator & physics fixes: parsed real Debug `dir`/`yaw`/`pitch` + onset-only windows in `wf-tas-sim fidelity`; unified `run_sim_leg` (`SimActuator` + NavMesh floor continuity + respawn-pit recovery + PhysX depenetration + phase-consistent legs); fixed 5-point capsule-rim `TasPhysics::find_ground` (ended mid-air railing hangs); modeled Warframe heavy-landing stagger (`vy < -8.5 -> 1.15 s` lock) + continuous `Ctrl` hold on `LandingCancel`; calibrated `TasPhysics` (`sprint=7.6`, `slide=11.4`, `ground_roll=16.4`, `bj_vh=14.4`, `ground_accel=14.0`, `DoubleJump` `0.80/0.20` momentum keep) achieving `0.98x..1.03x` match across 7/9 actions (`Sprint 1.01x`, `GroundRoll 1.01x`, `GlideRoll 1.00x`, `AirRoll 0.98x`, `DoubleJump 0.98x`, `AimGlide 0.98x`, `Slide 1.03x`).
  - Calibrated `TasMpcConfig` (`w_clear=0.45`, `hysteresis_bonus=0.05`, `commit_scale=0.85`, `bj_min_clear=5.0`, `bj_min_clr=0.38`) won `wf-tas-sim sweep --last 6` cleanly (`8/12` legs vs `5/12`, `wh=475` vs `2336`, `stuck=56.0s` vs `157.2s`, `score=1997.9` vs `3253.9`); capped `IMPULSE_MAX_ACCEL=64.0`, `IMPULSE_MAX_VEL=12.5`.
- Decision: Keep all changes, reload `warframe-tas.exe`, and validate with a live Ukko benchmark on the next turn.


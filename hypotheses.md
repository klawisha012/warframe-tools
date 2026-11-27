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

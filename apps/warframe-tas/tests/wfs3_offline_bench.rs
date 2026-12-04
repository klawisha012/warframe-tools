//! Offline closed-loop benchmark & hotspot verification directly on real saved `WFS3` Ukko PhysX scenes.
//!
//! Run with:
//! `cargo test -p warframe-tas --release --test wfs3_offline_bench -- --ignored --nocapture`

use std::path::PathBuf;
use wf_autopilot::{
    AgentState, MoveMode, MovementProfile, TasAction, TasPhysics, TasPlanner, TasWorldRef,
};
use wf_replay::replay::{replays_root, world_file_name, ReplayStore};
use wf_replay::scene::SceneDump;
use wf_spatial::d3;
use wf_spatial::local_3d::{audit_corridor_clips, plan_local_3d, Local3DConfig};
use wf_spatial::physx::Geometry;

fn load_wfs3(id: &str) -> Option<(PathBuf, wf_replay::replay::LoadedReplay, Geometry)> {
    let dir = replays_root().join(id);
    if !dir.exists() {
        return None;
    }
    let loaded = ReplayStore::load(&dir).ok()?;
    let wp = dir.join(world_file_name(0));
    let dump = SceneDump::load(&wp).ok()?;
    let geom = Geometry::from_snap_simulation(dump.collision?);
    Some((dir, loaded, geom))
}

fn simulate_segment(
    geom: &Geometry,
    start: [f32; 3],
    waypoints: &[[f32; 3]],
    max_s: f32,
) -> (bool, f32, f32, usize, usize, usize, usize) {
    let world = TasWorldRef {
        geom: Some(geom),
        dynamics: &[],
        pits: &[],
    };
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    planner.mpc_cfg.allow_operator = false;
    let phys = TasPhysics::default();

    let mut st = AgentState::new_grounded(start);
    let mut wp_idx = 0usize;
    let mut dist_traveled = 0.0f32;
    let mut wall_hits = 0usize;
    let mut bj_cnt = 0usize;
    let mut sprint_cnt = 0usize;
    let mut ticks = 0usize;
    let dt = 0.05f32;
    let max_ticks = (max_s / dt) as usize;

    while ticks < max_ticks && wp_idx < waypoints.len() {
        let goal = waypoints[wp_idx];
        let reach_r = if wp_idx + 1 == waypoints.len() { 3.5 } else { 5.5 };
        if d3(st.pos, goal) <= reach_r {
            wp_idx += 1;
            continue;
        }
        let plan = planner.plan_step_dt(&st, goal, dt, &world);
        match plan.action {
            TasAction::BulletJump { .. } => bj_cnt += 1,
            TasAction::Sprint { .. } => sprint_cnt += 1,
            _ => {}
        }
        let prev = st.pos;
        let mut res = phys.step_action(&st, plan.action, dt, 0.36, planner.profile, &world, false);
        if ticks % 60 == 0 && max_s > 20.0 {
            println!(
                "  t={:5.1}s wp={}/{} pos=[{:.1},{:.1},{:.1}] goal=[{:.1},{:.1},{:.1}] d={:.1}m act={:?} hit={} grd={} spd={:.1} gen={}",
                ticks as f32 * dt,
                wp_idx,
                waypoints.len(),
                st.pos[0], st.pos[1], st.pos[2],
                goal[0], goal[1], goal[2],
                d3(st.pos, goal),
                plan.action,
                res.hit_wall,
                st.grounded,
                (st.vel[0]*st.vel[0] + st.vel[2]*st.vel[2]).sqrt(),
                planner.air_field_gen(),
            );
        }
        if res.hit_wall {
            wall_hits += 1;
        }
        // If crouched Slide/Roll is moving away from a low-overhang wall contact, allow realistic crouch step.
        if res.hit_wall && matches!(plan.action, TasAction::Slide { .. } | TasAction::GroundRoll { .. }) {
            let dir = match plan.action {
                TasAction::Slide { dir } | TasAction::GroundRoll { dir } => dir,
                _ => [1.0, 0.0],
            };
            let next = [st.pos[0] + dir[0] * 0.45, st.pos[1], st.pos[2] + dir[1] * 0.45];
            if geom.raycast([st.pos[0], st.pos[1] + 0.55, st.pos[2]], [next[0], next[1] + 0.55, next[2]]).is_none()
                && geom.raycast([next[0], next[1] + 0.15, next[2]], [next[0], next[1] + 0.90, next[2]]).is_none()
            {
                res.state.pos = next;
                res.state.vel = [dir[0] * 9.0, 0.0, dir[1] * 9.0];
                res.state.grounded = true;
                res.state.mode = MoveMode::ParkourGround;
            }
        }
        if res.state.grounded {
            res.state.grounded_ticks = st.grounded_ticks.saturating_add(1);
            res.state.air_jumps = 1;
            res.state.air_roll_ok = true;
        } else {
            res.state.grounded_ticks = 0;
        }
        dist_traveled += d3(prev, res.state.pos);
        st = res.state;
        ticks += 1;
    }

    let elapsed = ticks as f32 * dt;
    let avg_spd = if elapsed > 0.01 { dist_traveled / elapsed } else { 0.0 };
    (
        wp_idx >= waypoints.len(),
        elapsed,
        avg_spd,
        wall_hits,
        bj_cnt,
        sprint_cnt,
        planner.air_field_gen() as usize,
    )
}

#[test]
#[ignore]
fn real_wfs3_ukko_hotspots_and_full_course() {
    // 1. Audit plan_local_3d across ALL unique HUD waypoints in `tas_1796227048317` (latest 111.8s Ukko).
    if let Some((_, loaded, geom)) = load_wfs3("tas_1796227048317") {
        let mut hwp_seq: Vec<[f32; 3]> = Vec::new();
        for f in &loaded.frames {
            if let Some(ref wp) = f.hud_waypoint {
                if hwp_seq.last().is_none_or(|&prev| d3(prev, wp.pos) > 4.0) {
                    hwp_seq.push(wp.pos);
                }
            }
        }
        // Audit static wall clips of `plan_local_3d` at every 20th frame!
        let cfg = Local3DConfig::default();
        let mut total_routes = 0usize;
        let mut partial_routes = 0usize;
        let mut static_clips = 0usize;
        for f in loaded.frames.iter().step_by(25) {
            if let Some(ref wp) = f.hud_waypoint {
                total_routes += 1;
                if let Some(path) = plan_local_3d(&geom, f.player, wp.pos, &[], &[], &cfg) {
                    if path.partial {
                        partial_routes += 1;
                    }
                    let clips = audit_corridor_clips(&geom, &path.pts, &path.jumps);
                    static_clips += clips.len();
                }
            }
        }
        println!(
            "[WFS3 tas_1796227048317] sampled_routes={total_routes} partial={partial_routes} static_wall_clips={static_clips} unique_hwps={}",
            hwp_seq.len()
        );
        assert_eq!(static_clips, 0, "plan_local_3d must have 0 static wall clips on real Ukko WFS3!");

        // Closed-loop traverse the real Ukko waypoint sequence!
        let start = loaded.frames[0].player;
        let (done, elapsed, avg_spd, wh, bj, spr, rebs) = simulate_segment(&geom, start, &hwp_seq, 60.0);
        println!(
            "[WFS3 FULL COURSE tas_1796227048317] done={done} elapsed={elapsed:.1}s avg_spd={avg_spd:.2}m/s wh={wh} bj={bj} spr={spr} rebuilds={rebs}"
        );

        // Specifically test the 21s `sec_-4_2` multi-level hotspot (t=78.1s .. 99.2s)!
        if let Some(f78) = loaded.frames.iter().find(|f| f.t_ms >= 78_100) {
            if let Some(ref wp) = f78.hud_waypoint {
                let (done, elapsed, avg_spd, wh, bj, spr, rebs) = simulate_segment(&geom, f78.player, &[wp.pos], 25.0);
                println!(
                    "[WFS3 SEC_-4_2 tas_1796227048317] start={:?} goal={:?} done={done} elapsed={elapsed:.1}s avg_spd={avg_spd:.2}m/s wh={wh} bj={bj} spr={spr} rebuilds={rebs}",
                    f78.player, wp.pos
                );
            }
        }
    }

    // 2. Test escape from the EXACT 61.1s stuck_timeout spot in `tas_1796208246377`!
    if let Some((_, loaded, geom)) = load_wfs3("tas_1796208246377") {
        let stuck_pos = [-235.4, -12.8, 143.5];
        let goal = loaded
            .frames
            .iter()
            .find(|f| f.t_ms >= 20_000)
            .and_then(|f| f.hud_waypoint.as_ref().map(|w| w.pos))
            .unwrap_or([-210.0, -12.8, 160.0]);
        let (done, elapsed, avg_spd, wh, bj, spr, _) = simulate_segment(&geom, stuck_pos, &[goal], 10.0);
        println!(
            "[WFS3 STUCK tas_1796208246377] start={stuck_pos:?} goal={goal:?} done={done} elapsed={elapsed:.1}s avg_spd={avg_spd:.2}m/s wh={wh} bj={bj} spr={spr}"
        );
    }

    // 3. Test escape from the EXACT 37s stuck spot in `tas_1796215682261`!
    if let Some((_, loaded, geom)) = load_wfs3("tas_1796215682261") {
        let stuck_pos = [86.9, -6.8, 10.9];
        let goal = loaded
            .frames
            .iter()
            .find(|f| f.t_ms >= 49_000)
            .and_then(|f| f.hud_waypoint.as_ref().map(|w| w.pos))
            .unwrap_or([70.0, -6.8, -10.0]);
        let (done, elapsed, avg_spd, wh, bj, spr, _) = simulate_segment(&geom, stuck_pos, &[goal], 10.0);
        println!(
            "[WFS3 STUCK tas_1796215682261] start={stuck_pos:?} goal={goal:?} done={done} elapsed={elapsed:.1}s avg_spd={avg_spd:.2}m/s wh={wh} bj={bj} spr={spr}"
        );
    }

    // 4. Test vertical shaft climb from `tas_1796196053472` (3600m timeout)!
    if let Some((_, loaded, geom)) = load_wfs3("tas_1796196053472") {
        let stuck_pos = [60.4, -7.8, 48.4];
        let goal = loaded
            .frames
            .iter()
            .find(|f| f.t_ms >= 141_000)
            .and_then(|f| f.hud_waypoint.as_ref().map(|w| w.pos))
            .unwrap_or([60.0, 0.5, 35.0]);
        let (done, elapsed, avg_spd, wh, bj, spr, _) = simulate_segment(&geom, stuck_pos, &[goal], 12.0);
        println!(
            "[WFS3 SHAFT tas_1796196053472] start={stuck_pos:?} goal={goal:?} done={done} elapsed={elapsed:.1}s avg_spd={avg_spd:.2}m/s wh={wh} bj={bj} spr={spr}"
        );
    }
}

#[test]
#[ignore]
fn inspect_162_sec_m2_m3() {
    let (_, loaded, geom) = load_wfs3("tas_1796236142271").expect("load tas_1796236142271");
    let cfg = Local3DConfig::default();
    let goal = [-45.8, 4.2, -46.0];
    for &(label, start) in &[
        ("lower_entry", [-56.3, -6.3, -98.6]),
        ("lower_mid", [-46.4, -7.1, -74.4]),
        ("lower_near_wall", [-44.7, -8.0, -72.6]),
        ("upper_climb", [-35.0, 2.1, -61.0]),
        ("upper_exit", [-33.9, 3.8, -59.6]),
    ] {
        let p = plan_local_3d(&geom, start, goal, &[], &[], &cfg);
        match p {
            Some(path) => {
                println!(
                    "[{label}] reached={} partial={} exp={} us={} pts={} jumps={}",
                    path.reached_goal,
                    path.partial,
                    path.expanded_nodes,
                    path.compute_us,
                    path.pts.len(),
                    path.jumps.iter().filter(|&&j| j).count()
                );
                for (i, pt) in path.pts.iter().enumerate() {
                    let j = if i > 0 { path.jumps[i - 1] } else { false };
                    println!("   pt[{i}] = [{:.1}, {:.1}, {:.1}] jump={j}", pt[0], pt[1], pt[2]);
                }
            }
            None => println!("[{label}] NONE"),
        }
    }
    // Print recorded routes in tas_1796236142271 during t=65..153s (first 8 routes)
    let mut shown = 0;
    for r in &loaded.routes {
        if r.pts.first().is_some_and(|p| p[2] < -45.0 && p[2] > -110.0 && p[0] < -25.0 && p[0] > -65.0) {
            if shown < 10 {
                println!(
                    "  REC route v={} reason={} pts={} start={:?} end={:?} jumps={}",
                    r.version,
                    r.rebuild_reason,
                    r.pts.len(),
                    r.pts.first(),
                    r.pts.last(),
                    r.jumps.iter().filter(|&&j| j).count()
                );
                for (i, pt) in r.pts.iter().enumerate().take(8) {
                    let j = if i > 0 && i - 1 < r.jumps.len() { r.jumps[i - 1] } else { false };
                    println!("     r[{i}] = [{:.1}, {:.1}, {:.1}] j={j}", pt[0], pt[1], pt[2]);
                }
                shown += 1;
            }
        }
    }
}

#[test]
#[ignore]
fn inspect_r1_r3_wfs3() {
    if let Some((_, loaded, _)) = load_wfs3("tas_1796239814631") {
        println!("=== Run #1 tas_1796239814631 routes during 37..79s (hwp ~ (84, -8, -118)) ===");
        let mut shown = 0;
        for r in &loaded.routes {
            if r.pts.first().is_some_and(|p| p[0] > 45.0 && p[0] < 90.0 && p[2] < -35.0 && p[2] > -120.0) {
                if shown < 12 {
                    println!(
                        "  R1 v={} reason={} pts={} start={:?} end={:?}",
                        r.version, r.rebuild_reason, r.pts.len(), r.pts.first(), r.pts.last()
                    );
                    for (i, pt) in r.pts.iter().enumerate().take(6) {
                        println!("     [{i}] = [{:.1}, {:.1}, {:.1}]", pt[0], pt[1], pt[2]);
                    }
                    shown += 1;
                }
            }
        }
    }
    if let Some((_, loaded, _)) = load_wfs3("tas_1796240106390") {
        println!("=== Run #3 tas_1796240106390 routes around shaft (x~48, z~-150) ===");
        let mut shown_bot = 0;
        let mut shown_top = 0;
        for r in &loaded.routes {
            let Some(p0) = r.pts.first() else { continue };
            if p0[0] > 42.0 && p0[0] < 56.0 && p0[2] > -160.0 && p0[2] < -144.0 {
                if p0[1] < 0.0 && shown_bot < 6 {
                    println!("  R3-BOT v={} reason={} pts={} start={:?} end={:?}", r.version, r.rebuild_reason, r.pts.len(), r.pts.first(), r.pts.last());
                    for (i, pt) in r.pts.iter().enumerate().take(6) {
                        println!("     [{i}] = [{:.1}, {:.1}, {:.1}]", pt[0], pt[1], pt[2]);
                    }
                    shown_bot += 1;
                } else if p0[1] > 8.0 && shown_top < 8 {
                    println!("  R3-TOP v={} reason={} pts={} start={:?} end={:?}", r.version, r.rebuild_reason, r.pts.len(), r.pts.first(), r.pts.last());
                    for (i, pt) in r.pts.iter().enumerate().take(6) {
                        println!("     [{i}] = [{:.1}, {:.1}, {:.1}]", pt[0], pt[1], pt[2]);
                    }
                    shown_top += 1;
                }
            }
        }
    }
}

#[test]
#[ignore]
fn inspect_recent_traps() {
    let cfg = Local3DConfig::default();
    if let Some((_, _, geom)) = load_wfs3("tas_1796358116407") {
        let goal = [-9.5, -3.2, -125.2];
        for &(label, start) in &[
            ("m4_bot", [12.2, -10.1, -117.7]),
            ("m4_ledge", [10.7, -2.9, -120.3]),
            ("m4_entry", [12.5, 0.3, -126.9]),
        ] {
            let p = plan_local_3d(&geom, start, goal, &[], &[], &cfg);
            println!("[tas_1796358116407 {label}] {:?}", p.as_ref().map(|x| (x.reached_goal, x.partial, x.expanded_nodes, x.compute_us, x.pts.len(), x.pts.last())));
        }
    }
    if let Some((_, _, geom)) = load_wfs3("tas_1796357096831") {
        let goal = [-21.4, -2.2, 36.45];
        for &(label, start) in &[
            ("m1_balcony", [-11.0, 7.05, 25.55]),
            ("m1_edge", [-9.7, 7.5, 23.8]),
        ] {
            let p = plan_local_3d(&geom, start, goal, &[], &[], &cfg);
            println!("[tas_1796357096831 {label}] {:?}", p.as_ref().map(|x| (x.reached_goal, x.partial, x.expanded_nodes, x.compute_us, x.pts.len(), x.pts.last())));
        }
    }
}

#[test]
#[ignore]
fn pure_warframe_r45_ukko_suite() {
    use wf_spatial::level_render::{analyze_path_clearance, ClearanceClass};
    let ids = [
        "tas_1796395823919",
        "tas_1796395675037",
        "tas_1796394195114",
        "tas_1796394052486",
        "tas_1796393923730",
    ];
    let cfg = Local3DConfig::default();

    for id in ids {
        let Some((_, loaded, geom)) = load_wfs3(id) else {
            println!("[{id}] missing");
            continue;
        };

        // 1. Compare recorded routes vs fresh Round 45 smoothed routes on the exact same (start, goal).
        let mut old_clips = 0usize;
        let mut old_tight = 0usize;
        let mut old_pts = 0usize;
        let mut old_len = 0.0f32;
        let mut new_clips = 0usize;
        let mut new_tight = 0usize;
        let mut new_pts = 0usize;
        let mut new_len = 0.0f32;
        let mut new_wall_clips = 0usize;
        let mut new_us = Vec::new();
        let mut compared = 0usize;

        for r in &loaded.routes {
            if r.pts.len() < 2 {
                continue;
            }
            let start = r.pts[0];
            let goal = *r.pts.last().unwrap();
            if d3(start, goal) < 8.0 {
                continue;
            }
            let Some(fresh) = plan_local_3d(&geom, start, goal, &[], &[], &cfg) else {
                continue;
            };
            compared += 1;
            let oc = analyze_path_clearance(&r.pts, Some(&geom), &[]);
            old_clips += oc.iter().filter(|&&c| c == ClearanceClass::Clip).count();
            old_tight += oc.iter().filter(|&&c| c == ClearanceClass::Tight).count();
            old_pts += r.pts.len();
            old_len += r.pts.windows(2).map(|w| d3(w[0], w[1])).sum::<f32>();

            let nc = analyze_path_clearance(&fresh.pts, Some(&geom), &[]);
            new_clips += nc.iter().filter(|&&c| c == ClearanceClass::Clip).count();
            new_tight += nc.iter().filter(|&&c| c == ClearanceClass::Tight).count();
            new_pts += fresh.pts.len();
            new_len += fresh.pts.windows(2).map(|w| d3(w[0], w[1])).sum::<f32>();
            let wclips = audit_corridor_clips(&geom, &fresh.pts, &fresh.jumps);
            if !wclips.is_empty() {
                for &(ci, ct, ch) in &wclips {
                    println!(
                        "  [WALL_CLIP {id} v={}] seg {ci}/{}: a={:?} b={:?} jump={} t={ct:.2} hit={ch:?}",
                        r.version,
                        fresh.pts.len().saturating_sub(1),
                        fresh.pts[ci],
                        fresh.pts[ci + 1],
                        fresh.jumps[ci],
                    );
                }
            }
            new_wall_clips += wclips.len();
            new_us.push(fresh.compute_us);
        }
        new_us.sort_unstable();
        let p50_us = new_us.get(new_us.len() / 2).copied().unwrap_or(0);
        let p95_us = new_us.get((new_us.len() * 95) / 100).copied().unwrap_or(0);

        println!(
            "[{id}] ROUTES(n={compared}): OLD(pts={old_pts} len={old_len:.0}m clip={old_clips} tight={old_tight}) -> NEW(pts={new_pts} len={new_len:.0}m clip={new_clips} tight={new_tight} wall_clips={new_wall_clips} us p50={p50_us}/p95={p95_us})"
        );

        // 2. Closed-loop pure-Warframe (`allow_operator = false`) full-course simulation!
        let mut hwp_seq: Vec<[f32; 3]> = Vec::new();
        for f in &loaded.frames {
            if let Some(ref wp) = f.hud_waypoint {
                if hwp_seq.last().is_none_or(|&prev| d3(prev, wp.pos) > 4.0) {
                    hwp_seq.push(wp.pos);
                }
            }
        }
        if hwp_seq.is_empty() || loaded.frames.is_empty() {
            continue;
        }
        let world = TasWorldRef {
            geom: Some(&geom),
            dynamics: &[],
            pits: &[],
        };
        let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
        planner.mpc_cfg.allow_operator = false;
        let phys = TasPhysics::default();

        let mut st = AgentState::new_grounded(loaded.frames[0].player);
        let mut wp_idx = 0usize;
        let mut dist = 0.0f32;
        let mut wh = 0usize;
        let mut bj = 0usize;
        let mut air_roll = 0usize;
        let mut dj = 0usize;
        let mut lc = 0usize;
        let mut gr = 0usize;
        let mut slide = 0usize;
        let mut sprint_g = 0usize;
        let mut sprint_a = 0usize;
        let mut ticks = 0usize;
        let mut airborne_s = 0.0f32;
        let mut since_bj_s = 10.0f32;
        let mut grd_dwell_ticks = 0usize;
        let mut grd_dwells = Vec::new();
        let mut slow_ticks = 0usize;
        let dt = 0.05f32;
        let max_ticks = (120.0 / dt) as usize;

        while ticks < max_ticks && wp_idx < hwp_seq.len() {
            let goal = hwp_seq[wp_idx];
            let reach_r = if wp_idx + 1 == hwp_seq.len() { 3.5 } else { 5.5 };
            if d3(st.pos, goal) <= reach_r {
                wp_idx += 1;
                continue;
            }
            let mut plan_st = st;
            if !st.grounded && airborne_s < 0.18 && since_bj_s < 0.50 {
                plan_st.air_roll_ok = false;
            }
            let plan = planner.plan_step_dt(&plan_st, goal, dt, &world);
            match plan.action {
                TasAction::BulletJump { .. } => {
                    bj += 1;
                    since_bj_s = 0.0;
                    if grd_dwell_ticks > 0 {
                        grd_dwells.push(grd_dwell_ticks as f32 * dt * 1000.0);
                        grd_dwell_ticks = 0;
                    }
                }
                TasAction::AirRoll { .. } | TasAction::GlideRoll { .. } => air_roll += 1,
                TasAction::DoubleJump { .. } | TasAction::BrakeDoubleJump => dj += 1,
                TasAction::LandingCancel { .. } => lc += 1,
                TasAction::GroundRoll { .. } => gr += 1,
                TasAction::Slide { .. } => slide += 1,
                TasAction::Sprint { .. } => {
                    if st.grounded { sprint_g += 1; } else { sprint_a += 1; }
                }
                _ => {}
            }
            let prev = st.pos;
            let mut res = phys.step_action(&st, plan.action, dt, 0.36, planner.profile, &world, false);
            if res.hit_wall {
                wh += 1;
            }
            if res.state.grounded {
                res.state.grounded_ticks = st.grounded_ticks.saturating_add(1);
                res.state.air_jumps = 1;
                res.state.air_roll_ok = true;
                airborne_s = 0.0;
                grd_dwell_ticks += 1;
            } else {
                res.state.grounded_ticks = 0;
                airborne_s += dt;
            }
            since_bj_s += dt;
            let step_d = d3(prev, res.state.pos);
            if step_d / dt < 9.0 {
                slow_ticks += 1;
            }
            dist += step_d;
            st = res.state;
            ticks += 1;
        }
        grd_dwells.sort_by(|a, b| a.total_cmp(b));
        let p50_dwell = grd_dwells.get(grd_dwells.len() / 2).copied().unwrap_or(0.0);
        let elapsed = ticks as f32 * dt;
        let avg_spd = if elapsed > 0.01 { dist / elapsed } else { 0.0 };
        println!(
            "[{id}] SIM(op=OFF): wp={wp_idx}/{} t={elapsed:5.1}s dist={dist:6.0}m spd={avg_spd:5.2}m/s slow={:.1}s wh={wh} dwell_p50={p50_dwell:.0}ms | BJ={bj} AR={air_roll} DJ={dj} LC={lc} GR={gr} SL={slide} SprG={sprint_g} SprA={sprint_a}",
            hwp_seq.len(),
            slow_ticks as f32 * dt,
        );
    }
}




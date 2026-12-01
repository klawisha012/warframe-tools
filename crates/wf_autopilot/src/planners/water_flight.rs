//! 6-DOF 3D navigation planner shared by `Water` (Sharkwing) and `Flight3D` (Titania / Wukong / Archwing).

use crate::physics::norm3;
use crate::planners::{LocomotionMedium, PlanContext};
use crate::state::{MovementProfile, TasAction};

pub fn push_flight_cone(
    desc: [f32; 3],
    goal_dir: [f32; 3],
    yaw: f32,
    pitch: f32,
    is_root: bool,
    out: &mut Vec<TasAction>,
) {
    out.push(TasAction::FlightThrust3D { dir: desc, boost: true });
    out.push(TasAction::FlightThrust3D { dir: desc, boost: false });
    if (desc[0] * goal_dir[0] + desc[1] * goal_dir[1] + desc[2] * goal_dir[2]) < 0.985 {
        out.push(TasAction::FlightThrust3D { dir: goal_dir, boost: true });
    }
    for &dy in &[-0.45f32, 0.45] {
        let y2 = yaw + dy;
        let cp = pitch.cos();
        let d = norm3([y2.sin() * cp, pitch.sin(), y2.cos() * cp]);
        out.push(TasAction::FlightThrust3D { dir: d, boost: true });
        if is_root {
            out.push(TasAction::FlightThrust3D { dir: d, boost: false });
        }
    }
    for &dp in &[-0.45f32, 0.45] {
        let p2 = (pitch + dp).clamp(-1.35, 1.35);
        let cp = p2.cos();
        let d = norm3([yaw.sin() * cp, p2.sin(), yaw.cos() * cp]);
        out.push(TasAction::FlightThrust3D { dir: d, boost: true });
    }
    if is_root {
        for &dy in &[-0.90f32, 0.90] {
            let y2 = yaw + dy;
            let cp = pitch.cos();
            out.push(TasAction::FlightThrust3D {
                dir: norm3([y2.sin() * cp, pitch.sin(), y2.cos() * cp]),
                boost: false,
            });
        }
        for &dp in &[-0.85f32, 0.85] {
            let p2 = (pitch + dp).clamp(-1.45, 1.45);
            let cp = p2.cos();
            out.push(TasAction::FlightThrust3D {
                dir: norm3([yaw.sin() * cp, p2.sin(), yaw.cos() * cp]),
                boost: false,
            });
        }
    }
}

pub fn generate(ctx: &PlanContext<'_>, medium: LocomotionMedium, out: &mut Vec<TasAction>) {
    // Sharkwing / underwater: pure 6-DOF 3D swimming without ground/air parkour or ability exits.
    if medium == LocomotionMedium::Water {
        push_flight_cone(ctx.desc, ctx.goal_dir, ctx.yaw, ctx.pitch, ctx.is_root, out);
        return;
    }
    // Titania Razorwing exit before [X] interact, low energy, or when disabled via toggle.
    if ctx.profile == MovementProfile::TitaniaFlight
        && (!ctx.cfg.allow_titania || ctx.near_interact || ctx.st.frame_energy < 5.0)
    {
        out.push(TasAction::AbilityCast(4));
        out.push(TasAction::FlightThrust3D { dir: ctx.desc, boost: false });
        return;
    }
    push_flight_cone(ctx.desc, ctx.goal_dir, ctx.yaw, ctx.pitch, ctx.is_root, out);
}

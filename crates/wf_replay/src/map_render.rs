//! Compact shared 2D top-down X-ray map renderer (PNG) used by `tas/dev_api.rs` (`GET /map`)
//! and `wf-dev replay slice --map` (offline over `world.wfs`).
#![allow(dead_code)]

use std::path::Path;

use image::{Rgb, RgbImage};

use crate::geometry::{DynamicObstacle, Geometry};
use crate::nav::Nav;

pub struct MapRenderInput<'a> {
    pub center: [f32; 3],
    pub radius_m: f32,
    pub size: u32,
    pub nav: Option<&'a Nav>,
    pub geom: Option<&'a Geometry>,
    pub route: &'a [[f32; 3]],
    pub trail: &'a [[f32; 3]],
    pub dynamics: &'a [DynamicObstacle],
    pub player: [f32; 3],
    pub goal: Option<[f32; 3]>,
}

fn put_px(img: &mut RgbImage, x: i32, y: i32, c: Rgb<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, c);
    }
}

fn draw_line(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb<u8>) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    for _ in 0..4096 {
        put_px(img, x, y, c);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

fn draw_box(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb<u8>) {
    draw_line(img, x0, y0, x1, y0, c);
    draw_line(img, x1, y0, x1, y1, c);
    draw_line(img, x1, y1, x0, y1, c);
    draw_line(img, x0, y1, x0, y0, c);
}

fn draw_disc(img: &mut RgbImage, cx: i32, cy: i32, r: i32, c: Rgb<u8>) {
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r {
                put_px(img, cx + dx, cy + dy, c);
            }
        }
    }
}

/// Renders a 2D top-down X-ray PNG to `out_path` and returns `(width, height, bytes)`.
pub fn render_topdown_png(inp: &MapRenderInput<'_>, out_path: &Path) -> Result<(u32, u32, usize), String> {
    let size = inp.size.clamp(128, 1024);
    let radius = inp.radius_m.clamp(5.0, 120.0);
    let half = size as f32 * 0.5;
    let scale = half / radius;
    let cx = inp.center[0];
    let cy = inp.center[1];
    let cz = inp.center[2];
    let to_px = |p: [f32; 3]| -> (i32, i32) {
        let px = (half + (p[0] - cx) * scale).round() as i32;
        let py = (half - (p[2] - cz) * scale).round() as i32;
        (px, py)
    };

    let mut img = RgbImage::from_pixel(size, size, Rgb([14, 17, 24]));

    // 1. Subtle 5 m grid.
    let grid_c = Rgb([24, 29, 40]);
    let step = 5.0f32;
    let k_max = (radius / step).ceil() as i32;
    for k in -k_max..=k_max {
        let offset = (k as f32 * step * scale).round() as i32;
        let gx = half as i32 + offset;
        let gy = half as i32 + offset;
        draw_line(&mut img, gx, 0, gx, size as i32 - 1, grid_c);
        draw_line(&mut img, 0, gy, size as i32 - 1, gy, grid_c);
    }

    // 2. NavMesh edges within radius & +-6m Y.
    if let Some(nav) = inp.nav {
        let nav_c = Rgb([42, 74, 108]);
        for &(a, b) in nav.boundary() {
            if (a[1] - cy).abs() > 6.5 && (b[1] - cy).abs() > 6.5 {
                continue;
            }
            if (a[0] - cx).abs() > radius * 1.2 && (b[0] - cx).abs() > radius * 1.2 {
                continue;
            }
            if (a[2] - cz).abs() > radius * 1.2 && (b[2] - cz).abs() > radius * 1.2 {
                continue;
            }
            let (x0, y0) = to_px(a);
            let (x1, y1) = to_px(b);
            draw_line(&mut img, x0, y0, x1, y1, nav_c);
        }
    }

    // 3. Static World Collision shapes near player Y.
    if let Some(geom) = inp.geom {
        let wall_c = Rgb([155, 130, 95]);
        for (_, lo, hi, _) in geom.shapes_near(inp.center, radius) {
            if hi[1] < cy - 0.5 || lo[1] > cy + 2.8 {
                continue;
            }
            let (x0, y0) = to_px([lo[0], cy, hi[2]]);
            let (x1, y1) = to_px([hi[0], cy, lo[2]]);
            draw_box(&mut img, x0, y0, x1, y1, wall_c);
        }
    }

    // 4. Dynamic Obstacles.
    let dyn_c = Rgb([245, 145, 50]);
    for d in inp.dynamics {
        if d.hi[1] < cy - 1.5 || d.lo[1] > cy + 3.5 {
            continue;
        }
        let (x0, y0) = to_px([d.lo[0], cy, d.hi[2]]);
        let (x1, y1) = to_px([d.hi[0], cy, d.lo[2]]);
        draw_box(&mut img, x0, y0, x1, y1, dyn_c);
    }

    // 5. Macro route (cyan).
    let route_c = Rgb([60, 210, 245]);
    for w in inp.route.windows(2) {
        let (x0, y0) = to_px(w[0]);
        let (x1, y1) = to_px(w[1]);
        draw_line(&mut img, x0, y0, x1, y1, route_c);
    }

    // 6. Player trail (bright yellow-green).
    let trail_c = Rgb([180, 245, 90]);
    for w in inp.trail.windows(2) {
        let (x0, y0) = to_px(w[0]);
        let (x1, y1) = to_px(w[1]);
        draw_line(&mut img, x0, y0, x1, y1, trail_c);
    }

    // 7. Goal & Player markers.
    if let Some(g) = inp.goal {
        let (gx, gy) = to_px(g);
        draw_disc(&mut img, gx, gy, 5, Rgb([245, 70, 210]));
    }
    let (px, py) = to_px(inp.player);
    draw_disc(&mut img, px, py, 4, Rgb([255, 255, 255]));

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    img.save(out_path).map_err(|e| format!("save map {}: {e}", out_path.display()))?;
    let bytes = std::fs::metadata(out_path).map(|m| m.len() as usize).unwrap_or(0);
    Ok((size, size, bytes))
}

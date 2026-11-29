# Unified Feature-Edge Level Geometry Rendering and Visual Static Layer

Status: accepted

All four level-geometry surfaces—`wf-replay` 2D, `wf-replay` 3D, `dev_api` tactical/incident PNG maps (`render_map_image`), and the opt-in live 3D HUD overlay (gated by a checkbox in the "Отрисовка" tab)—share one geometry extraction layer that replaces raw triangle-mesh clutter, AABB approximations, and the 72-ray lidar wall slice with architectural feature edges and true PhysX primitives. **Navigation Mesh** floors render as outer and hole boundary contours (plus optional flat fill without internal triangle diagonals); `TriMesh` geometry renders boundary edges (`count == 1`) plus sharp dihedral crease edges (`> ~30°`), with shaded surfaces + feature edges as the default `wf-replay` 3D mode (plus `Edges Only` / `Off` and an optional Ceiling Cut toggle); `Box`, `HeightField` (with hole skipping for `mat0 == 127 || h <= -30000` and elevation ramp), `Capsule`, `Sphere`, and `Convex` (preserving hull vertices/faces) render their true shapes; and the `60,000`-triangle 3D cap is lifted. To show the full in-game level without degrading hot-path navigation or aiming BVH queries, **Static World Collision** (`COLLISION`) and **Sight Geometry** (`GEOM`) remain untouched, while extra non-trigger static shapes are stored in a separate **Visual Static Geometry** layer sharing `MeshCache` and read only when the live HUD checkbox is enabled or a **Run Replay** / scene dump is captured. 2D views show all floors by default with `ΔY` elevation tinting/opacity relative to the player (plus an optional manual Y-filter in `wf-replay`), while the live HUD draws feature-edge lines only within a configurable radius (`~50 m`) over the live VP matrix. `GeometrySnap` / `SceneDump` move directly to `WFG2` / `WFS2` (including true **Dynamic Obstacle** primitives and **Visual Static Geometry**) without legacy `WFG1` / `WFS1` read compatibility, since new runs will be recorded.

## Considered Options

- **Mix all non-trigger static shapes into `COLLISION` (`Static World Collision`)**: simpler capture, but ~68 m non-solid query volumes (`flags=0x02`) would break parkour clearance checks and bloat `Geometry::big`, slowing down every hot-path raycast and `capsule_sweep` in **Movement Core**.
- **Keep `WFG1` / `WFS1` backward compatibility alongside `WFG2` / `WFS2`**: preserves 26 old `.wfscene` files in local cache, but adds dual-decoder maintenance overhead when fresh runs are cheap to record.
- **Render filled translucent polygons in the live Win32 HUD**: closer to `nav-view`'s offscreen FBO mode, but `egui::Painter` over Win32 `LWA_COLORKEY` transparency flickers and hurts frame rate compared to clipped 3D feature-edge lines.

## Consequences

- Existing `WFG1` / `WFS1` `.wfscene` and **Run Replay** files in `%LOCALAPPDATA%\warframe-overlay\cache` will need to be re-recorded after the format bump.
- `wf-replay` gains clipping/clearance overlays (`< 0.45 m` clip, `0.45–0.75 m` tight clearance), click-to-inspect geometry metadata (shape kind, layer, PhysX flags/query bits, Y-range, **Clearance Field**), and per-layer visibility toggles.

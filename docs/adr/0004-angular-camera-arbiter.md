# Angular Spring-Damper Camera Arbiter

Status: accepted

Mouse steering is owned by a single Camera Arbiter operating in yaw/pitch angles with critically-damped smoothing, angular velocity and acceleration (slew-rate) limits, a deadzone, and a sub-pixel accumulator, replacing the unsmoothed screen-pixel P-controller in `walk.rs`. Aiming (`aim.rs`) and navigation (`Movement Core`) coordinate through this arbiter with blended handoff instead of independently sending raw `move_mouse` spikes: `aim.rs` holds priority during normal corridor running, while `Movement Core` takes brief top priority (~0.35–0.5 s) to align critical jumps (window pass-throughs, balcony climbs, pit escapes) before smoothly returning control.

## Considered Options

- **Lower `turn_gain` and `turn_max` on the pixel P-controller**: reduces peak spikes, but causes sluggish 90° corner turns while still producing discontinuous jumps when look targets switch or when `aim.rs` releases control.

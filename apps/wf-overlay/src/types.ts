export const SUPPORTED_FRAMES = [
  "Titania",
  "Wukong",
  "Nova",
  "Volt",
  "Gauss",
  "Zephyr",
] as const;

export type SupportedFrame = (typeof SUPPORTED_FRAMES)[number];
export type FrameKind = "Generic" | SupportedFrame;
export type VehicleKind = "None" | "Operator" | "Archwing" | "KDrive";
export type HackMode = "auto" | "cipher" | "manual";
export type OverlayTab = "autorun" | "locomotion" | "combat" | "objects" | "tune";

export type FrameTuneKey =
  | "allow_titania"
  | "allow_wukong"
  | "allow_nova"
  | "allow_volt"
  | "allow_gauss"
  | "allow_zephyr";

export type FrameToggleField = Lowercase<SupportedFrame>;

export type FrameSourceTuneValue = "auto" | "abilities_off" | FrameToggleField;

export type FrameSourceMode =
  | "auto"
  | "abilities_off"
  | { manual: FrameKind }
  | FrameToggleField;

export interface FrameAbilityToggles {
  titania: boolean;
  wukong: boolean;
  nova: boolean;
  volt: boolean;
  gauss: boolean;
  zephyr: boolean;
}

export interface LocomotionPolicy {
  allow_operator: boolean;
  allow_archwing: boolean;
  allow_kdrive: boolean;
  frame_source: FrameSourceMode;
  frames: FrameAbilityToggles;
}

export interface LocomotionStateDto {
  policy: LocomotionPolicy;
  detected_frame: FrameKind;
  effective_frame: FrameKind;
  active_vehicle: VehicleKind;
  active_family: string;
}

export interface LoadoutPolicyDto {
  primary: boolean;
  secondary: boolean;
  melee: boolean;
}

export interface ScenarioInfo {
  mode: string;
  active: string | null;
  switched_from: string | null;
  phase: string;
}

export interface WalkInfo {
  on: boolean;
  status: string;
  action: string;
  stop_dist?: number;
  stop_dy?: number;
  sector_id?: string;
  close_block?: boolean;
  aiming?: boolean;
  bj_reject?: string;
  keys?: [boolean, boolean, boolean, boolean, boolean];
}

export interface RouteSummary {
  stops: number;
  unreachable: number;
  total_m: number;
  first_m: number;
  jumps: number;
  objective: boolean;
  mark_visited: boolean;
  label: string | null;
  mode: string;
  generation: number;
  rebuild_reason: string;
  wall_clips: number;
}

export interface WalkCounters {
  bullet_jumps: number;
  double_jumps: number;
  air_rolls: number;
  ground_rolls: number;
  air_redirects: number;
  jumps: number;
  stuck_events: number;
  backtracks: number;
  wall_hits: number;
  route_refreshes: number;
  speed_buffs: number;
  void_slings: number;
}

export interface WorldCounts {
  objects: number;
  enemies: number;
  objectives: number;
  exits: number;
  coll_shapes: number;
  view_shapes: number;
}

export interface StateResponse {
  attached: boolean;
  error: string;
  pid?: number;
  focused?: boolean;
  player?: [number, number, number];
  speed: number;
  vy?: number;
  grounded?: boolean;
  aim_on: boolean;
  auto_aim_on?: boolean;
  weakpoint_only?: boolean;
  visible_only?: boolean;
  aim_smoothness?: number;
  aim_fov_deg?: number;
  combat_range_m?: number;
  auto_incarnon?: boolean;
  auto_ads?: boolean;
  autofire_on: boolean;
  loadout?: LoadoutPolicyDto;
  scenario: ScenarioInfo;
  walk: WalkInfo;
  route?: Partial<RouteSummary>;
  counters?: Partial<WalkCounters>;
  counts?: Partial<WorldCounts>;
  trace_recording?: boolean;
  trace_events?: number;
  mpc_ms?: number;
  eval_branches?: number;
  topology?: string;
  min_clearance?: number;
  active_worker?: string | null;
  input_lease?: string;
  guard_verdict?: string | null;
  transition_state?: string;
  locomotion?: LocomotionStateDto;
}

export interface CtrlPayload {
  walk?: boolean;
  aim?: boolean;
  auto_aim?: boolean;
  weakpoint_only?: boolean;
  visible_only?: boolean;
  aim_smoothness?: number;
  aim_fov_deg?: number;
  combat_range_m?: number;
  auto_incarnon?: boolean;
  auto_ads?: boolean;
  autofire?: boolean;
  allow_primary?: boolean;
  allow_secondary?: boolean;
  allow_melee?: boolean;
  scenario?: string;
}

export interface TuneState {
  depth: number;
  step_dt: number;
  beam_width: number;
  tau_lag_s: number;
  r_comfort: number;
  w_clear: number;
  w_energy: number;
  w_switch: number;
  hysteresis_bonus: number;
  allow_melee_slam: boolean;
  allow_operator: boolean;
  allow_archwing: boolean;
  allow_kdrive: boolean;
  frame_source: FrameSourceTuneValue;
  allow_titania: boolean;
  allow_wukong: boolean;
  allow_volt: boolean;
  allow_gauss: boolean;
  allow_nova: boolean;
  allow_zephyr: boolean;
  titania_energy_min: number;
  titania_capsule_radius: number;
  cloud_duration_s: number;
  cloud_energy_cost: number;
  speed_duration_s: number;
  target_rotations: number;
  hack_mode: HackMode;
  bounty_tier: number;
  auto_accept_hub_bounty: boolean;
  bounty_repeat: boolean;
  auto_capabilities: boolean;
}

export type TunePatch = Partial<TuneState>;

export interface ObjectEntry {
  kind: string;
  label?: string;
  distance: number;
  pos: [number, number, number];
  dy: number;
  categories: string[];
}

export interface ObjectsResponse {
  total_matched: number;
  items: ObjectEntry[];
}

export interface EspConfig {
  enabled: boolean;
  categories: string[];
  exact: string[];
  max_dist_m: number;
}

export type EspConfigPatch = Partial<EspConfig>;

export interface EspItem {
  kind: string;
  label: string;
  x: number;
  y: number;
  dist: number;
  rarity: string;
  categories: string[];
}

export interface EspFrameResponse {
  enabled: boolean;
  hidden: boolean;
  rect: [number, number, number, number];
  items: EspItem[];
}

export interface PresetsListResponse {
  active: string | null;
  presets: string[];
}

export function defaultEspConfig(): EspConfig {
  return {
    enabled: false,
    categories: [],
    exact: [],
    max_dist_m: 250,
  };
}

export interface RouteWallClip {
  seg_idx: number;
  from: [number, number, number];
  to: [number, number, number];
  hit_t: number;
  hit_pos: [number, number, number];
}

export interface RouteAuditDto {
  checked_segments: number;
  wall_clips: RouteWallClip[];
  min_clearance_m: number | null;
  avg_clearance_m: number | null;
}

export interface RouteResponse {
  summary: RouteSummary;
  stops: [number, number, number][];
  audit: RouteAuditDto | null;
}

export interface OverlayModeChangedPayload {
  expanded: boolean;
}

export interface OverlaySnapshot {
  attached: boolean;
  error: string;
  pid: number;
  focused: boolean;
  player: [number, number, number];
  speed: number;
  vy: number;
  grounded: boolean;
  walkOn: boolean;
  aimOn: boolean;
  autoAimOn: boolean;
  weakpointOnly: boolean;
  visibleOnly: boolean;
  aimSmoothness: number;
  aimFovDeg: number;
  combatRangeM: number;
  autoIncarnon: boolean;
  autoAds: boolean;
  autofireOn: boolean;
  directorEnabled: boolean;
  loadout: LoadoutPolicyDto;
  phase: string;
  scenarioMode: string;
  walkStatus: string;
  walkAction: string;
  stopDist: number;
  stopDy: number;
  sectorId: string;
  closeBlock: boolean;
  aiming: boolean;
  bjReject: string;
  route: RouteSummary;
  counters: WalkCounters;
  counts: WorldCounts;
  traceRecording: boolean;
  traceEvents: number;
  mpcMs: number;
  evalBranches: number;
  topology: string;
  minClearance: number;
  activeWorker: string | null;
  inputLease: string;
  guardVerdict: string | null;
  transitionState: string;
  locomotion: LocomotionStateDto;
}

export function defaultFrameAbilityToggles(): FrameAbilityToggles {
  return {
    titania: true,
    wukong: true,
    nova: true,
    volt: true,
    gauss: true,
    zephyr: true,
  };
}

export function defaultLocomotionPolicy(): LocomotionPolicy {
  return {
    allow_operator: false,
    allow_archwing: true,
    allow_kdrive: true,
    frame_source: "auto",
    frames: defaultFrameAbilityToggles(),
  };
}

export function defaultRouteSummary(): RouteSummary {
  return {
    stops: 0,
    unreachable: 0,
    total_m: 0,
    first_m: 0,
    jumps: 0,
    objective: false,
    mark_visited: false,
    label: null,
    mode: "local_3d",
    generation: 0,
    rebuild_reason: "",
    wall_clips: 0,
  };
}

export function defaultWalkCounters(): WalkCounters {
  return {
    bullet_jumps: 0,
    double_jumps: 0,
    air_rolls: 0,
    ground_rolls: 0,
    air_redirects: 0,
    jumps: 0,
    stuck_events: 0,
    backtracks: 0,
    wall_hits: 0,
    route_refreshes: 0,
    speed_buffs: 0,
    void_slings: 0,
  };
}

export function defaultWorldCounts(): WorldCounts {
  return {
    objects: 0,
    enemies: 0,
    objectives: 0,
    exits: 0,
    coll_shapes: 0,
    view_shapes: 0,
  };
}

export function defaultTuneState(): TuneState {
  return {
    depth: 2,
    step_dt: 0.35,
    beam_width: 8,
    tau_lag_s: 0.04,
    r_comfort: 0.65,
    w_clear: 1.5,
    w_energy: 0.1,
    w_switch: 0.25,
    hysteresis_bonus: 0.15,
    allow_melee_slam: true,
    allow_operator: false,
    allow_archwing: true,
    allow_kdrive: true,
    frame_source: "auto",
    allow_titania: true,
    allow_wukong: true,
    allow_volt: true,
    allow_gauss: true,
    allow_nova: true,
    allow_zephyr: true,
    titania_energy_min: 35,
    titania_capsule_radius: 0.28,
    cloud_duration_s: 2.0,
    cloud_energy_cost: 25,
    speed_duration_s: 10.0,
    target_rotations: 1,
    hack_mode: "auto",
    bounty_tier: 1,
    auto_accept_hub_bounty: false,
    bounty_repeat: false,
    auto_capabilities: true,
  };
}

export function defaultOverlaySnapshot(): OverlaySnapshot {
  return {
    attached: false,
    error: "",
    pid: 0,
    focused: false,
    player: [0, 0, 0],
    speed: 0,
    vy: 0,
    grounded: true,
    walkOn: false,
    aimOn: false,
    autoAimOn: true,
    weakpointOnly: false,
    visibleOnly: true,
    aimSmoothness: 0.25,
    aimFovDeg: 100,
    combatRangeM: 45,
    autoIncarnon: true,
    autoAds: false,
    autofireOn: false,
    directorEnabled: true,
    loadout: { primary: true, secondary: true, melee: true },
    phase: "Idle",
    scenarioMode: "MissionDirector",
    walkStatus: "",
    walkAction: "idle",
    stopDist: 0,
    stopDy: 0,
    sectorId: "",
    closeBlock: false,
    aiming: false,
    bjReject: "",
    route: defaultRouteSummary(),
    counters: defaultWalkCounters(),
    counts: defaultWorldCounts(),
    traceRecording: false,
    traceEvents: 0,
    mpcMs: 0,
    evalBranches: 0,
    topology: "Indoor",
    minClearance: 0,
    activeWorker: null,
    inputLease: "None",
    guardVerdict: null,
    transitionState: "Idle",
    locomotion: {
      policy: defaultLocomotionPolicy(),
      detected_frame: "Generic",
      effective_frame: "Generic",
      active_vehicle: "None",
      active_family: "UniversalParkour",
    },
  };
}

export function frameToToggleField(frame: SupportedFrame): FrameToggleField {
  return frame.toLowerCase() as FrameToggleField;
}

export function frameToTuneKey(frame: SupportedFrame): FrameTuneKey {
  return `allow_${frame.toLowerCase()}` as FrameTuneKey;
}

export function isSupportedFrame(frame: string): frame is SupportedFrame {
  return (SUPPORTED_FRAMES as readonly string[]).includes(frame);
}

export function resolveFrameSource(mode: FrameSourceMode): {
  kind: "auto" | "manual" | "abilities_off";
  manualFrame: SupportedFrame;
} {
  if (mode === "auto") {
    return { kind: "auto", manualFrame: "Titania" };
  }
  if (mode === "abilities_off") {
    return { kind: "abilities_off", manualFrame: "Titania" };
  }
  if (typeof mode === "object" && mode !== null && "manual" in mode) {
    const manualFrame = isSupportedFrame(mode.manual) ? mode.manual : "Titania";
    return { kind: "manual", manualFrame };
  }
  const matched = SUPPORTED_FRAMES.find(
    (frame) => frame.toLowerCase() === String(mode).toLowerCase(),
  );
  return { kind: "manual", manualFrame: matched ?? "Titania" };
}

import {
  type CtrlPayload,
  type EspConfig,
  type EspConfigPatch,
  type EspFrameResponse,
  type HackMode,
  type ObjectsResponse,
  type OverlaySnapshot,
  type PresetsListResponse,
  type RouteResponse,
  type StateResponse,
  type TunePatch,
  type TuneState,
  defaultEspConfig,
  defaultFrameAbilityToggles,
  defaultLocomotionPolicy,
  defaultOverlaySnapshot,
  defaultRouteSummary,
  defaultTuneState,
  defaultWalkCounters,
  defaultWorldCounts,
} from "./types";

export const DEFAULT_DAEMON_PORT = 17845;
export const POLL_INTERVAL_MS = 250;

export function buildDaemonBaseUrl(port: number): string {
  return `http://127.0.0.1:${port}`;
}

function finiteNumber(value: unknown, fallback = 0): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function parseHackMode(value: unknown): HackMode {
  if (value === "cipher" || value === "manual" || value === "auto") {
    return value;
  }
  return "auto";
}

export function normalizeStateResponse(raw: Partial<StateResponse>): OverlaySnapshot {
  const defaults = defaultOverlaySnapshot();
  const defaultPolicy = defaultLocomotionPolicy();
  const rawLoc = raw.locomotion;
  const rawPolicy = rawLoc?.policy;
  const rawMode = raw.scenario?.mode ?? defaults.scenarioMode;
  const directorEnabled =
    rawMode.trim().toLowerCase() !== "выкл" && rawMode.trim().toLowerCase() !== "off";

  return {
    attached: Boolean(raw.attached),
    error: typeof raw.error === "string" ? raw.error : "",
    pid: finiteNumber(raw.pid, 0),
    focused: Boolean(raw.focused),
    player:
      Array.isArray(raw.player) && raw.player.length === 3
        ? [
            finiteNumber(raw.player[0]),
            finiteNumber(raw.player[1]),
            finiteNumber(raw.player[2]),
          ]
        : defaults.player,
    speed: finiteNumber(raw.speed, 0),
    vy: finiteNumber(raw.vy, 0),
    grounded: raw.grounded ?? defaults.grounded,
    walkOn: Boolean(raw.walk?.on),
    aimOn: Boolean(raw.aim_on),
    autoAimOn: raw.auto_aim_on ?? true,
    weakpointOnly: Boolean(raw.weakpoint_only),
    visibleOnly: raw.visible_only ?? true,
    aimSmoothness: finiteNumber(raw.aim_smoothness, 0.25),
    aimFovDeg: finiteNumber(raw.aim_fov_deg, 100),
    combatRangeM: finiteNumber(raw.combat_range_m, 45),
    autoIncarnon: raw.auto_incarnon ?? true,
    autoAds: Boolean(raw.auto_ads),
    autofireOn: Boolean(raw.autofire_on),
    directorEnabled,
    loadout: {
      primary: raw.loadout?.primary ?? true,
      secondary: raw.loadout?.secondary ?? true,
      melee: raw.loadout?.melee ?? true,
    },
    phase: raw.scenario?.phase || defaults.phase,
    scenarioMode: rawMode,
    walkStatus: raw.walk?.status ?? "",
    walkAction: raw.walk?.action || defaults.walkAction,
    stopDist: finiteNumber(raw.walk?.stop_dist, 0),
    stopDy: finiteNumber(raw.walk?.stop_dy, 0),
    sectorId: raw.walk?.sector_id ?? "",
    closeBlock: Boolean(raw.walk?.close_block),
    aiming: Boolean(raw.walk?.aiming),
    bjReject: raw.walk?.bj_reject ?? "",
    route: {
      ...defaultRouteSummary(),
      ...(raw.route ?? {}),
    },
    counters: {
      ...defaultWalkCounters(),
      ...(raw.counters ?? {}),
    },
    counts: {
      ...defaultWorldCounts(),
      ...(raw.counts ?? {}),
    },
    traceRecording: Boolean(raw.trace_recording),
    traceEvents: finiteNumber(raw.trace_events, 0),
    mpcMs: finiteNumber(raw.mpc_ms, 0),
    evalBranches: finiteNumber(raw.eval_branches, 0),
    topology: raw.topology || defaults.topology,
    minClearance: finiteNumber(raw.min_clearance, 0),
    activeWorker: raw.active_worker ?? null,
    inputLease: raw.input_lease || defaults.inputLease,
    guardVerdict: raw.guard_verdict ?? null,
    transitionState: raw.transition_state || defaults.transitionState,
    locomotion: {
      policy: {
        allow_operator: rawPolicy?.allow_operator ?? defaultPolicy.allow_operator,
        allow_archwing: rawPolicy?.allow_archwing ?? defaultPolicy.allow_archwing,
        allow_kdrive: rawPolicy?.allow_kdrive ?? defaultPolicy.allow_kdrive,
        frame_source: rawPolicy?.frame_source ?? defaultPolicy.frame_source,
        frames: {
          ...defaultFrameAbilityToggles(),
          ...(rawPolicy?.frames ?? {}),
        },
      },
      detected_frame: rawLoc?.detected_frame ?? defaults.locomotion.detected_frame,
      effective_frame: rawLoc?.effective_frame ?? defaults.locomotion.effective_frame,
      active_vehicle: rawLoc?.active_vehicle ?? defaults.locomotion.active_vehicle,
      active_family: rawLoc?.active_family || defaults.locomotion.active_family,
    },
  };
}

export function normalizeTuneResponse(raw: Partial<TuneState>): TuneState {
  const defaults = defaultTuneState();
  return {
    ...defaults,
    ...raw,
    depth: finiteNumber(raw.depth, defaults.depth),
    step_dt: finiteNumber(raw.step_dt, defaults.step_dt),
    beam_width: finiteNumber(raw.beam_width, defaults.beam_width),
    tau_lag_s: finiteNumber(raw.tau_lag_s, defaults.tau_lag_s),
    r_comfort: finiteNumber(raw.r_comfort, defaults.r_comfort),
    w_clear: finiteNumber(raw.w_clear, defaults.w_clear),
    w_energy: finiteNumber(raw.w_energy, defaults.w_energy),
    w_switch: finiteNumber(raw.w_switch, defaults.w_switch),
    hysteresis_bonus: finiteNumber(raw.hysteresis_bonus, defaults.hysteresis_bonus),
    titania_energy_min: finiteNumber(raw.titania_energy_min, defaults.titania_energy_min),
    titania_capsule_radius: finiteNumber(
      raw.titania_capsule_radius,
      defaults.titania_capsule_radius,
    ),
    cloud_duration_s: finiteNumber(raw.cloud_duration_s, defaults.cloud_duration_s),
    cloud_energy_cost: finiteNumber(raw.cloud_energy_cost, defaults.cloud_energy_cost),
    speed_duration_s: finiteNumber(raw.speed_duration_s, defaults.speed_duration_s),
    target_rotations: finiteNumber(raw.target_rotations, defaults.target_rotations),
    hack_mode: parseHackMode(raw.hack_mode),
    bounty_tier: finiteNumber(raw.bounty_tier, defaults.bounty_tier),
  };
}

export async function fetchState(
  port: number,
  signal?: AbortSignal,
): Promise<OverlaySnapshot> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/state`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /state failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<StateResponse>;
  return normalizeStateResponse(payload);
}

export async function fetchTune(port: number, signal?: AbortSignal): Promise<TuneState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/tune`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /tune failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<TuneState>;
  return normalizeTuneResponse(payload);
}

export async function postCtrl(port: number, payload: CtrlPayload): Promise<void> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/ctrl`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!response.ok) {
    throw new Error(`POST /ctrl failed with HTTP ${response.status}`);
  }
}

export async function postTune(port: number, patch: TunePatch): Promise<void> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/tune`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(patch),
  });
  if (!response.ok) {
    throw new Error(`POST /tune failed with HTTP ${response.status}`);
  }
}

export async function postTuneReset(port: number): Promise<TuneState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/tune/reset`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: "{}",
  });
  if (!response.ok) {
    throw new Error(`POST /tune/reset failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<TuneState>;
  return normalizeTuneResponse(payload);
}

export async function fetchObjects(
  port: number,
  options: { filter?: string; category?: string; limit?: number } = {},
  signal?: AbortSignal,
): Promise<ObjectsResponse> {
  const params = new URLSearchParams();
  if (options.filter?.trim()) {
    params.set("filter", options.filter.trim());
  }
  if (options.category && options.category !== "all") {
    params.set("category", options.category);
  }
  params.set("limit", String(options.limit ?? 50));

  const query = params.toString();
  const response = await fetch(`${buildDaemonBaseUrl(port)}/objects?${query}`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /objects failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<ObjectsResponse>;
  return {
    total_matched: finiteNumber(payload.total_matched, 0),
    items: Array.isArray(payload.items) ? payload.items : [],
  };
}

export async function fetchRouteAudit(
  port: number,
  signal?: AbortSignal,
): Promise<RouteResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/route?audit=1`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /route?audit=1 failed with HTTP ${response.status}`);
  }
  return (await response.json()) as RouteResponse;
}

export async function postTrace(port: number, start: boolean): Promise<void> {
  const path = start ? "/trace/start" : "/trace/stop";
  const response = await fetch(`${buildDaemonBaseUrl(port)}${path}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: "{}",
  });
  if (!response.ok) {
    throw new Error(`POST ${path} failed with HTTP ${response.status}`);
  }
}

export async function postCancel(port: number): Promise<void> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/cancel`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: "{}",
  });
  if (!response.ok) {
    throw new Error(`POST /cancel failed with HTTP ${response.status}`);
  }
}

export function normalizeEspConfig(raw: Partial<EspConfig>): EspConfig {
  const defaults = defaultEspConfig();
  return {
    enabled: Boolean(raw.enabled),
    categories: Array.isArray(raw.categories)
      ? raw.categories.filter((v): v is string => typeof v === "string")
      : defaults.categories,
    exact: Array.isArray(raw.exact)
      ? raw.exact.filter((v): v is string => typeof v === "string")
      : defaults.exact,
    max_dist_m: finiteNumber(raw.max_dist_m, defaults.max_dist_m),
  };
}

export async function fetchEspConfig(port: number, signal?: AbortSignal): Promise<EspConfig> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/esp/config`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /esp/config failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<EspConfig>;
  return normalizeEspConfig(payload);
}

export async function postEspConfig(port: number, patch: EspConfigPatch): Promise<EspConfig> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/esp/config`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(patch),
  });
  if (!response.ok) {
    throw new Error(`POST /esp/config failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<EspConfig>;
  return normalizeEspConfig(payload);
}

export async function fetchEspFrame(
  port: number,
  signal?: AbortSignal,
): Promise<EspFrameResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/esp`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /esp failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<EspFrameResponse>;
  return {
    enabled: Boolean(payload.enabled),
    hidden: payload.hidden ?? true,
    rect:
      Array.isArray(payload.rect) && payload.rect.length === 4
        ? [
            finiteNumber(payload.rect[0]),
            finiteNumber(payload.rect[1]),
            finiteNumber(payload.rect[2]),
            finiteNumber(payload.rect[3]),
          ]
        : [0, 0, 0, 0],
    items: Array.isArray(payload.items) ? payload.items : [],
  };
}

export async function fetchPresets(
  port: number,
  signal?: AbortSignal,
): Promise<PresetsListResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/presets`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /presets failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<PresetsListResponse>;
  return {
    active: typeof payload.active === "string" ? payload.active : null,
    presets: Array.isArray(payload.presets)
      ? payload.presets.filter((v): v is string => typeof v === "string")
      : [],
  };
}

async function postPresetAction(
  port: number,
  action: "save" | "load" | "delete",
  name: string,
): Promise<PresetsListResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/presets/${action}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ name }),
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<PresetsListResponse> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `POST /presets/${action} failed with HTTP ${response.status}`);
  }
  return {
    active: typeof payload.active === "string" ? payload.active : null,
    presets: Array.isArray(payload.presets)
      ? payload.presets.filter((v): v is string => typeof v === "string")
      : [],
  };
}

export function postPresetSave(port: number, name: string): Promise<PresetsListResponse> {
  return postPresetAction(port, "save", name);
}

export function postPresetLoad(port: number, name: string): Promise<PresetsListResponse> {
  return postPresetAction(port, "load", name);
}

export function postPresetDelete(port: number, name: string): Promise<PresetsListResponse> {
  return postPresetAction(port, "delete", name);
}

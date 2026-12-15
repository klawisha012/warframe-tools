import {
  type AbilitiesResponse,
  type AbilitiesUpdateRequest,
  type AbilityProfile,
  type AbilityProfileDeleteResponse,
  type AbilityRuleMode,
  type AbilitySlotRule,
  type AbilitySlotStateDto,
  type AbilitySlotTelemetry,
  type AbilitySystemConfig,
  type AbilitySystemStateDto,
  type AvatarForm,
  type CastGesture,
  type ChatChannel,
  type ChatConfigPayload,
  type ChatFeed,
  type ChatMessage,
  type ChatSendPayload,
  type ChatState,
  type CtrlPayload,
  type EndlessVoteMode,
  type EspConfig,
  type EspConfigPatch,
  type EspFrameResponse,
  type FoundryResponse,
  type HackMode,
  type KeybindsConfig,
  type KeybindsPatch,
  type InventoryCategory,
  type InventoryResponse,
  type InventorySort,
  type ManualTradeRequest,
  type MasteryHelperResponse,
  type RelicPlannerResponse,
  type RivenExplorerResponse,
  type WorldTimersResponse,
  type MarketAccount,
  type MarketAnalyticsResponse,
  type MarketBulkRepriceState,
  type MarketCreateOrderRequest,
  type MarketItemDetailResponse,
  type MarketItemPrice,
  type MarketItemsResponse,
  type MarketLiveEvent,
  type MarketLiveFeedResponse,
  type MarketMyOrder,
  type MarketMyOrdersResponse,
  type MarketOrder,
  type MarketPlatform,
  type MarketScanRequest,
  type MarketScanState,
  type MarketSort,
  type MarketWsState,
  type MiningState,
  type ObjectsResponse,
  type OverlaySnapshot,
  type PortauEspHint,
  type PortauMode,
  type PortauOverridePayload,
  type PortauSlot,
  type PortauState,
  type PresetsListResponse,
  type RouteResponse,
  type SlotRuntimeStatus,
  type StateResponse,
  type TunePatch,
  type TuneState,
  defaultAbilityProfile,
  defaultAbilitySlotRule,
  defaultAbilitySlotState,
  defaultAbilitySystemConfig,
  defaultInventoryResponse,
  defaultAbilitySystemState,
  defaultChatFeed,
  defaultChatState,
  defaultEspConfig,
  defaultKeybindsConfig,
  defaultFrameAbilityToggles,
  defaultLocomotionPolicy,
  defaultMarketAccount,
  defaultMarketAnalyticsResponse,
  defaultMarketBulkRepriceState,
  defaultMarketItemsResponse,
  defaultMarketMyOrdersResponse,
  defaultMarketScanState,
  defaultMarketWsState,
  defaultMiningState,
  defaultOverlaySnapshot,
  defaultPortauState,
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

function resolveBaseUrl(baseUrlOrPort: string | number): string {
  return typeof baseUrlOrPort === "number"
    ? buildDaemonBaseUrl(baseUrlOrPort)
    : baseUrlOrPort.replace(/\/+$/, "");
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

function parseAvatarForm(value: unknown): AvatarForm {
  if (
    value === "warframe" ||
    value === "archwing" ||
    value === "necramech" ||
    value === "operator"
  ) {
    return value;
  }
  return "warframe";
}

const VALID_SLOT_STATUSES: ReadonlySet<SlotRuntimeStatus> = new Set([
  "disabled",
  "mem_unavailable",
  "waiting_for_manual_cast",
  "armed",
  "policy_owned",
  "guard_blocked",
  "low_energy",
  "lockout",
  "casting",
]);

function parseSlotRuntimeStatus(value: unknown): SlotRuntimeStatus {
  if (typeof value === "string" && VALID_SLOT_STATUSES.has(value as SlotRuntimeStatus)) {
    return value as SlotRuntimeStatus;
  }
  return "disabled";
}

export const PERIODIC_MIN_INTERVAL_S = 0.25;
export const HOLD_MIN_MS = 150;
export const HOLD_MAX_MS = 2000;

function normalizeAbilityRuleMode(raw: unknown): AbilityRuleMode {
  if (!raw || typeof raw !== "object") return { kind: "off" };
  const mode = raw as Record<string, unknown>;
  if (mode.kind === "upkeep") {
    return { kind: "upkeep", threshold_s: Math.max(0, finiteNumber(mode.threshold_s, 2.0)) };
  }
  if (mode.kind === "keep_active") {
    return { kind: "keep_active" };
  }
  if (mode.kind === "periodic") {
    return {
      kind: "periodic",
      interval_s: Math.max(PERIODIC_MIN_INTERVAL_S, finiteNumber(mode.interval_s, 10.0)),
    };
  }
  return { kind: "off" };
}

function normalizeCastGesture(raw: unknown): CastGesture {
  if (!raw || typeof raw !== "object") return { kind: "tap" };
  const gesture = raw as Record<string, unknown>;
  if (gesture.kind === "hold") {
    const holdMs = Math.round(finiteNumber(gesture.hold_ms, 500));
    return { kind: "hold", hold_ms: Math.min(HOLD_MAX_MS, Math.max(HOLD_MIN_MS, holdMs)) };
  }
  return { kind: "tap" };
}

export function normalizeAbilitySlotRule(raw: unknown): AbilitySlotRule {
  const defaults = defaultAbilitySlotRule();
  if (!raw || typeof raw !== "object") return defaults;
  const r = raw as Partial<AbilitySlotRule>;
  return {
    mode: normalizeAbilityRuleMode(r.mode),
    gesture: normalizeCastGesture(r.gesture),
    min_energy: Math.max(0, finiteNumber(r.min_energy, defaults.min_energy)),
    auto_start: Boolean(r.auto_start),
  };
}

export function normalizeAbilityProfile(raw: unknown): AbilityProfile {
  const defaults = defaultAbilityProfile();
  if (!raw || typeof raw !== "object") return defaults;
  const slots = (raw as Partial<AbilityProfile>).slots;
  if (!Array.isArray(slots)) return defaults;
  return {
    slots: [
      normalizeAbilitySlotRule(slots[0]),
      normalizeAbilitySlotRule(slots[1]),
      normalizeAbilitySlotRule(slots[2]),
      normalizeAbilitySlotRule(slots[3]),
    ],
  };
}

function normalizeAbilitySlotTelemetry(raw: unknown): AbilitySlotTelemetry {
  if (!raw || typeof raw !== "object") return { status: "unavailable" };
  const t = raw as Record<string, unknown>;
  if (t.status === "ready") {
    return {
      status: "ready",
      active: Boolean(t.active),
      remaining_s: Math.max(0, finiteNumber(t.remaining_s, 0)),
      cooldown_s: Math.max(0, finiteNumber(t.cooldown_s, 0)),
      channeled: Boolean(t.channeled),
      usable: t.usable !== undefined ? Boolean(t.usable) : true,
    };
  }
  return { status: "unavailable" };
}

function normalizeAbilitySlotState(raw: unknown, fallbackSlot: number): AbilitySlotStateDto {
  const defaults = defaultAbilitySlotState(fallbackSlot);
  if (!raw || typeof raw !== "object") return defaults;
  const s = raw as Partial<AbilitySlotStateDto>;
  return {
    slot: finiteNumber(s.slot, fallbackSlot),
    telemetry: normalizeAbilitySlotTelemetry(s.telemetry),
    status: parseSlotRuntimeStatus(s.status),
    armed: Boolean(s.armed),
    rule: normalizeAbilitySlotRule(s.rule),
  };
}

export function normalizeAbilitySystemState(
  raw?: Partial<AbilitySystemStateDto> | null,
): AbilitySystemStateDto {
  const defaults = defaultAbilitySystemState();
  if (!raw || typeof raw !== "object") return defaults;
  const rawSlots = Array.isArray(raw.slots) ? raw.slots : [];
  return {
    enabled: Boolean(raw.enabled),
    form: parseAvatarForm(raw.form),
    suit_class: typeof raw.suit_class === "string" ? raw.suit_class : null,
    active_profile_key:
      typeof raw.active_profile_key === "string" && raw.active_profile_key.length > 0
        ? raw.active_profile_key
        : defaults.active_profile_key,
    in_combat_zone: Boolean(raw.in_combat_zone),
    guard_reason: typeof raw.guard_reason === "string" ? raw.guard_reason : null,
    slots: [
      normalizeAbilitySlotState(rawSlots[0], 1),
      normalizeAbilitySlotState(rawSlots[1], 2),
      normalizeAbilitySlotState(rawSlots[2], 3),
      normalizeAbilitySlotState(rawSlots[3], 4),
    ],
  };
}

export function normalizeAbilitySystemConfig(
  raw?: Partial<AbilitySystemConfig> | null,
): AbilitySystemConfig {
  const defaults = defaultAbilitySystemConfig();
  if (!raw || typeof raw !== "object") return defaults;
  const profiles: Record<string, AbilityProfile> = {};
  if (raw.profiles && typeof raw.profiles === "object") {
    for (const [key, value] of Object.entries(raw.profiles)) {
      profiles[key] = normalizeAbilityProfile(value);
    }
  }
  return {
    version: finiteNumber(raw.version, defaults.version),
    enabled: Boolean(raw.enabled),
    profiles,
  };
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
    abcurves: {
      enabled: Boolean(raw.abcurves?.enabled),
      renderer: raw.abcurves?.renderer ?? true,
      human_start: raw.abcurves?.human_start ?? true,
      time_scale: finiteNumber(raw.abcurves?.time_scale, 1.0),
      rad_per_count: finiteNumber(raw.abcurves?.rad_per_count, 0.0),
      seed: finiteNumber(raw.abcurves?.seed, 2026),
      renderer_seed: finiteNumber(raw.abcurves?.renderer_seed, 101),
      reanchor_ms: finiteNumber(raw.abcurves?.reanchor_ms, 250),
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
    abilities: normalizeAbilitySystemState(raw.abilities),
    completedWaves: Math.max(0, Math.round(finiteNumber(raw.completed_waves, 0))),
    endlessPromptOpen: Boolean(raw.endless_prompt_open),
  };
}

function parseEndlessVoteMode(raw: unknown): EndlessVoteMode {
  if (raw === "continue" || raw === "extract" || raw === "off") return raw;
  return "off";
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
    endless_vote_mode: parseEndlessVoteMode(raw.endless_vote_mode),
    endless_min_waves: Math.max(
      1,
      Math.min(200, Math.round(finiteNumber(raw.endless_min_waves, defaults.endless_min_waves))),
    ),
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

export async function setCtrl(
  baseUrlOrPort: string | number,
  payload: CtrlPayload,
): Promise<void> {
  const response = await fetch(`${resolveBaseUrl(baseUrlOrPort)}/ctrl`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!response.ok) {
    throw new Error(`POST /ctrl failed with HTTP ${response.status}`);
  }
}

export async function postCtrl(port: number, payload: CtrlPayload): Promise<void> {
  return setCtrl(port, payload);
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

function normOptKey(val: unknown, fallback: string | null): string | null {
  if (val === null) return null;
  if (typeof val !== "string") return fallback;
  const trimmed = val.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function normReqKey(val: unknown, fallback: string): string {
  if (typeof val !== "string") return fallback;
  const trimmed = val.trim();
  return trimmed.length > 0 ? trimmed : fallback;
}

export function normalizeKeybindsConfig(raw: Partial<KeybindsConfig>): KeybindsConfig {
  const d = defaultKeybindsConfig();
  return {
    toggle_autopilot:
      typeof raw.toggle_autopilot === "string" ? raw.toggle_autopilot.trim() : d.toggle_autopilot,
    toggle_combat: normOptKey(raw.toggle_combat, d.toggle_combat),
    toggle_auto_aim: normOptKey(raw.toggle_auto_aim, d.toggle_auto_aim),
    toggle_autofire: normOptKey(raw.toggle_autofire, d.toggle_autofire),
    toggle_abilities: normOptKey(raw.toggle_abilities, d.toggle_abilities),
    toggle_esp: normOptKey(raw.toggle_esp, d.toggle_esp),
    cancel_hotkey: normOptKey(raw.cancel_hotkey, d.cancel_hotkey),
    shutdown_hotkey: normOptKey(raw.shutdown_hotkey, d.shutdown_hotkey),
    toggle_overlay: normOptKey(raw.toggle_overlay, d.toggle_overlay),
    archwing_launcher: normReqKey(raw.archwing_launcher, d.archwing_launcher),
    kdrive_launcher: normReqKey(raw.kdrive_launcher, d.kdrive_launcher),
    cipher_hotkey: normReqKey(raw.cipher_hotkey, d.cipher_hotkey),
    transference_key: normReqKey(raw.transference_key, d.transference_key),
    interact_key: normReqKey(raw.interact_key, d.interact_key),
    ability_1: normReqKey(raw.ability_1, d.ability_1),
    ability_2: normReqKey(raw.ability_2, d.ability_2),
    ability_3: normReqKey(raw.ability_3, d.ability_3),
    ability_4: normReqKey(raw.ability_4, d.ability_4),
  };
}

export async function fetchKeybinds(
  port: number,
  signal?: AbortSignal,
): Promise<KeybindsConfig> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/keybinds`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /keybinds failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<KeybindsConfig>;
  return normalizeKeybindsConfig(payload);
}

export async function postKeybinds(
  port: number,
  patch: KeybindsPatch,
): Promise<KeybindsConfig> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/keybinds`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(patch),
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<KeybindsConfig> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `POST /keybinds failed with HTTP ${response.status}`);
  }
  return normalizeKeybindsConfig(payload);
}

export async function postKeybindsReset(port: number): Promise<KeybindsConfig> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/keybinds/reset`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: "{}",
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<KeybindsConfig> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `POST /keybinds/reset failed with HTTP ${response.status}`);
  }
  return normalizeKeybindsConfig(payload);
}

export async function postKeybindsCapture(port: number, active: boolean): Promise<void> {
  await fetch(`${buildDaemonBaseUrl(port)}/keybinds/capture`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ active }),
  }).catch(() => {});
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
    portau_hint:
      payload.portau_hint && typeof payload.portau_hint === "object"
        ? (payload.portau_hint as PortauEspHint)
        : null,
    spy_consoles: Array.isArray(payload.spy_consoles) ? payload.spy_consoles : [],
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

export async function getAbilities(
  baseUrl: string | number,
  signal?: AbortSignal,
): Promise<AbilitiesResponse> {
  const response = await fetch(`${resolveBaseUrl(baseUrl)}/abilities`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /abilities failed with HTTP ${response.status}`);
  }
  const payload = (await response.json()) as Partial<AbilitiesResponse>;
  return {
    ok: payload.ok,
    config: normalizeAbilitySystemConfig(payload.config),
    state: normalizeAbilitySystemState(payload.state),
  };
}

export async function updateAbilities(
  baseUrl: string | number,
  payload: AbilitiesUpdateRequest,
): Promise<AbilitiesResponse> {
  const response = await fetch(`${resolveBaseUrl(baseUrl)}/abilities`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!response.ok) {
    throw new Error(`POST /abilities failed with HTTP ${response.status}`);
  }
  const body = (await response.json()) as Partial<AbilitiesResponse>;
  return {
    ok: body.ok ?? true,
    config: normalizeAbilitySystemConfig(body.config),
    state: normalizeAbilitySystemState(body.state),
  };
}

export async function deleteAbilityProfile(
  baseUrl: string | number,
  key: string,
): Promise<AbilityProfileDeleteResponse> {
  const params = new URLSearchParams({ key });
  const response = await fetch(
    `${resolveBaseUrl(baseUrl)}/abilities/profile?${params.toString()}`,
    {
      method: "DELETE",
      headers: { Accept: "application/json" },
    },
  );
  if (!response.ok) {
    throw new Error(`DELETE /abilities/profile failed with HTTP ${response.status}`);
  }
  const body = (await response.json()) as Partial<AbilityProfileDeleteResponse>;
  return {
    ok: body.ok ?? true,
    config: normalizeAbilitySystemConfig(body.config),
  };
}

export function normalizePortauState(raw?: Partial<PortauState> | null): PortauState {
  const defaults = defaultPortauState();
  if (!raw || typeof raw !== "object") return defaults;
  const mode: PortauMode =
    raw.mode === "advisor" || raw.mode === "autoplay" || raw.mode === "off" ? raw.mode : "off";
  const board: PortauSlot[] =
    Array.isArray(raw.board) && raw.board.length === 13
      ? raw.board.map((s) => (s === "normal" || s === "joker" ? s : "empty"))
      : defaults.board;
  const normHand = (h: unknown, fb: string[]) =>
    Array.isArray(h) && h.length === 4
      ? h.map((v) => (typeof v === "string" && v.length > 0 ? v : "—"))
      : fb;
  return {
    mode,
    detected: Boolean(raw.detected),
    status: typeof raw.status === "string" ? raw.status : defaults.status,
    board,
    my_hand: normHand(raw.my_hand, defaults.my_hand),
    opp_hand: normHand(raw.opp_hand, defaults.opp_hand),
    my_score: finiteNumber(raw.my_score, 0),
    opp_score: finiteNumber(raw.opp_score, 0),
    my_turn: Boolean(raw.my_turn),
    my_swaps_left: finiteNumber(raw.my_swaps_left, 4),
    opp_swaps_left: finiteNumber(raw.opp_swaps_left, 4),
    deck_remaining: finiteNumber(raw.deck_remaining, 56),
    manual_override: Boolean(raw.manual_override),
    depth_reached: finiteNumber(raw.depth_reached, 0),
    nodes_searched: finiteNumber(raw.nodes_searched, 0),
    solve_ms: finiteNumber(raw.solve_ms, 0),
    best_move: raw.best_move ?? null,
    ranked_moves: Array.isArray(raw.ranked_moves) ? raw.ranked_moves : [],
    forecast: Array.isArray(raw.forecast) ? raw.forecast : [],
    esp_hint: raw.esp_hint ?? null,
    last_error: typeof raw.last_error === "string" ? raw.last_error : null,
    last_debug_path: typeof raw.last_debug_path === "string" ? raw.last_debug_path : null,
  };
}

export async function fetchPortauState(port: number, signal?: AbortSignal): Promise<PortauState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/portau`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /portau failed with HTTP ${response.status}`);
  }
  return normalizePortauState((await response.json()) as Partial<PortauState>);
}

export async function postPortauMode(port: number, mode: PortauMode): Promise<PortauState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/portau/mode`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ mode }),
  });
  if (!response.ok) {
    throw new Error(`POST /portau/mode failed with HTTP ${response.status}`);
  }
  return normalizePortauState((await response.json()) as Partial<PortauState>);
}

export async function postPortauRescan(port: number): Promise<PortauState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/portau/rescan`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({}),
  });
  if (!response.ok) {
    throw new Error(`POST /portau/rescan failed with HTTP ${response.status}`);
  }
  return normalizePortauState((await response.json()) as Partial<PortauState>);
}

export async function postPortauOverride(
  port: number,
  payload: PortauOverridePayload,
): Promise<PortauState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/portau/override`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!response.ok) {
    throw new Error(`POST /portau/override failed with HTTP ${response.status}`);
  }
  return normalizePortauState((await response.json()) as Partial<PortauState>);
}

export async function postPortauDebugFrame(port: number): Promise<PortauState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/portau/debug_frame`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({}),
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<PortauState> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `POST /portau/debug_frame failed with HTTP ${response.status}`);
  }
  return normalizePortauState(payload);
}

function normalizeMiningState(raw: Partial<MiningState> | null | undefined): MiningState {
  const base = defaultMiningState();
  if (!raw || typeof raw !== "object") return base;
  return {
    enabled: Boolean(raw.enabled),
    status: typeof raw.status === "string" && raw.status.length > 0 ? raw.status : base.status,
    releases: typeof raw.releases === "number" && Number.isFinite(raw.releases) ? raw.releases : 0,
    last_target_kind: typeof raw.last_target_kind === "string" ? raw.last_target_kind : null,
    last_diff: typeof raw.last_diff === "number" && Number.isFinite(raw.last_diff) ? raw.last_diff : null,
    last_error: typeof raw.last_error === "string" ? raw.last_error : null,
  };
}

export async function fetchMiningState(port: number, signal?: AbortSignal): Promise<MiningState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/mining`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /mining failed with HTTP ${response.status}`);
  }
  return normalizeMiningState((await response.json()) as Partial<MiningState>);
}

export async function postMiningEnabled(port: number, enabled: boolean): Promise<MiningState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/mining/enabled`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ enabled }),
  });
  if (!response.ok) {
    throw new Error(`POST /mining/enabled failed with HTTP ${response.status}`);
  }
  return normalizeMiningState((await response.json()) as Partial<MiningState>);
}

function normalizeChatState(raw: Partial<ChatState> | null | undefined): ChatState {
  const base = defaultChatState();
  if (!raw || typeof raw !== "object") return base;
  return {
    enabled: Boolean(raw.enabled),
    message: typeof raw.message === "string" ? raw.message : base.message,
    interval_s:
      typeof raw.interval_s === "number" && Number.isFinite(raw.interval_s)
        ? raw.interval_s
        : base.interval_s,
    open_key:
      typeof raw.open_key === "string" && raw.open_key.length > 0 ? raw.open_key : base.open_key,
    close_after_send:
      typeof raw.close_after_send === "boolean" ? raw.close_after_send : base.close_after_send,
    status: typeof raw.status === "string" && raw.status.length > 0 ? raw.status : base.status,
    sent_count:
      typeof raw.sent_count === "number" && Number.isFinite(raw.sent_count) ? raw.sent_count : 0,
    next_send_in_s:
      typeof raw.next_send_in_s === "number" && Number.isFinite(raw.next_send_in_s)
        ? raw.next_send_in_s
        : null,
    last_sent_ms:
      typeof raw.last_sent_ms === "number" && Number.isFinite(raw.last_sent_ms)
        ? raw.last_sent_ms
        : null,
    last_error: typeof raw.last_error === "string" ? raw.last_error : null,
  };
}

export async function fetchChatState(port: number, signal?: AbortSignal): Promise<ChatState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/chat`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /chat failed with HTTP ${response.status}`);
  }
  return normalizeChatState((await response.json()) as Partial<ChatState>);
}

export async function postChatConfig(port: number, payload: ChatConfigPayload): Promise<ChatState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/chat/config`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  const body = (await response.json().catch(() => ({}))) as Partial<ChatState> & { error?: string };
  if (!response.ok) {
    throw new Error(body.error || `POST /chat/config failed with HTTP ${response.status}`);
  }
  return normalizeChatState(body);
}

export async function postChatSend(port: number, payload: ChatSendPayload = {}): Promise<ChatState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/chat/send`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  const body = (await response.json().catch(() => ({}))) as Partial<ChatState> & { error?: string };
  if (!response.ok) {
    throw new Error(body.error || `POST /chat/send failed with HTTP ${response.status}`);
  }
  return normalizeChatState(body);
}

function normalizeChatFeed(raw: Partial<ChatFeed> | null | undefined): ChatFeed {
  const base = defaultChatFeed();
  if (!raw || typeof raw !== "object") return base;
  const channels: ChatChannel[] = Array.isArray(raw.channels)
    ? raw.channels.map((ch) => ({
        id: typeof ch?.id === "string" ? ch.id : "",
        name: typeof ch?.name === "string" && ch.name.length > 0 ? ch.name : String(ch?.id ?? ""),
        channel_type:
          typeof ch?.channel_type === "number" && Number.isFinite(ch.channel_type)
            ? ch.channel_type
            : 99,
        active: Boolean(ch?.active),
        messages: Array.isArray(ch?.messages)
          ? ch.messages.map((m): ChatMessage => ({
              sender: typeof m?.sender === "string" && m.sender.length > 0 ? m.sender : null,
              timestamp: typeof m?.timestamp === "string" ? m.timestamp : "",
              text: typeof m?.text === "string" ? m.text : "",
              message_type:
                typeof m?.message_type === "number" && Number.isFinite(m.message_type)
                  ? m.message_type
                  : -1,
            }))
          : [],
      }))
    : [];
  return {
    attached: Boolean(raw.attached),
    connected: Boolean(raw.connected),
    user: typeof raw.user === "string" ? raw.user : "",
    active_channel: typeof raw.active_channel === "string" ? raw.active_channel : "",
    channels,
    error: typeof raw.error === "string" ? raw.error : null,
  };
}

export async function fetchChatFeed(port: number, signal?: AbortSignal): Promise<ChatFeed> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/chat/feed`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /chat/feed failed with HTTP ${response.status}`);
  }
  return normalizeChatFeed((await response.json()) as Partial<ChatFeed>);
}

const VALID_MARKET_PLATFORMS: ReadonlySet<MarketPlatform> = new Set([
  "pc",
  "ps4",
  "xbox",
  "switch",
  "mobile",
]);

function parseMarketPlatform(value: unknown): MarketPlatform {
  if (typeof value === "string" && VALID_MARKET_PLATFORMS.has(value as MarketPlatform)) {
    return value as MarketPlatform;
  }
  return "pc";
}

function normalizeMarketOrder(raw: Partial<MarketOrder> | null | undefined): MarketOrder {
  return {
    id: typeof raw?.id === "string" ? raw.id : "",
    platinum: finiteNumber(raw?.platinum, 0),
    quantity: finiteNumber(raw?.quantity, 1),
    per_trade: Math.max(1, finiteNumber(raw?.per_trade, 1)),
    rank: typeof raw?.rank === "number" && Number.isFinite(raw.rank) ? raw.rank : null,
    subtype: typeof raw?.subtype === "string" ? raw.subtype : null,
    cyan_stars:
      typeof raw?.cyan_stars === "number" && Number.isFinite(raw.cyan_stars)
        ? raw.cyan_stars
        : null,
    amber_stars:
      typeof raw?.amber_stars === "number" && Number.isFinite(raw.amber_stars)
        ? raw.amber_stars
        : null,
    ingame_name: typeof raw?.ingame_name === "string" ? raw.ingame_name : "",
    status: typeof raw?.status === "string" ? raw.status : "offline",
    platform: typeof raw?.platform === "string" ? raw.platform : "",
    locale: typeof raw?.locale === "string" ? raw.locale : "",
    reputation: finiteNumber(raw?.reputation, 0),
    updated_at: typeof raw?.updated_at === "string" ? raw.updated_at : "",
    is_own: Boolean(raw?.is_own),
  };
}

function normalizeMarketItem(raw: Partial<MarketItemPrice> | null | undefined): MarketItemPrice {
  return {
    id: typeof raw?.id === "string" ? raw.id : "",
    slug: typeof raw?.slug === "string" ? raw.slug : "",
    name_ru: typeof raw?.name_ru === "string" ? raw.name_ru : "",
    name_en: typeof raw?.name_en === "string" ? raw.name_en : "",
    tags: Array.isArray(raw?.tags)
      ? raw.tags.filter((t): t is string => typeof t === "string")
      : [],
    max_rank:
      typeof raw?.max_rank === "number" && Number.isFinite(raw.max_rank) ? raw.max_rank : null,
    sell_min:
      typeof raw?.sell_min === "number" && Number.isFinite(raw.sell_min) ? raw.sell_min : null,
    buy_max:
      typeof raw?.buy_max === "number" && Number.isFinite(raw.buy_max) ? raw.buy_max : null,
    spread: typeof raw?.spread === "number" && Number.isFinite(raw.spread) ? raw.spread : null,
    sell_count: finiteNumber(raw?.sell_count, 0),
    buy_count: finiteNumber(raw?.buy_count, 0),
    updated_at_unix: finiteNumber(raw?.updated_at_unix, 0),
    top_sell: Array.isArray(raw?.top_sell) ? raw.top_sell.map(normalizeMarketOrder) : [],
    top_buy: Array.isArray(raw?.top_buy) ? raw.top_buy.map(normalizeMarketOrder) : [],
  };
}

export function normalizeMarketWsState(
  raw: Partial<MarketWsState> | null | undefined,
): MarketWsState {
  const base = defaultMarketWsState();
  if (!raw || typeof raw !== "object") return base;
  const st =
    raw.user_status === "ingame" ||
    raw.user_status === "online" ||
    raw.user_status === "invisible" ||
    raw.user_status === "offline"
      ? raw.user_status
      : base.user_status;
  return {
    connected: Boolean(raw.connected),
    authenticated: Boolean(raw.authenticated),
    subscribed_orders: Boolean(raw.subscribed_orders),
    user_status: st,
    online_connections: finiteNumber(raw.online_connections, 0),
    authorized_users: finiteNumber(raw.authorized_users, 0),
    events_received: finiteNumber(raw.events_received, 0),
    last_event_at_unix: finiteNumber(raw.last_event_at_unix, 0),
    status: typeof raw.status === "string" && raw.status.length > 0 ? raw.status : base.status,
    last_error: typeof raw.last_error === "string" ? raw.last_error : null,
  };
}

export function normalizeMarketScanState(
  raw: Partial<MarketScanState> | null | undefined,
): MarketScanState {
  const base = defaultMarketScanState();
  if (!raw || typeof raw !== "object") return base;
  return {
    running: Boolean(raw.running),
    catalog_loaded: Boolean(raw.catalog_loaded),
    platform: parseMarketPlatform(raw.platform),
    crossplay: raw.crossplay === undefined ? true : Boolean(raw.crossplay),
    total_items: finiteNumber(raw.total_items, 0),
    priced_items: finiteNumber(raw.priced_items, 0),
    scanned_this_run: finiteNumber(raw.scanned_this_run, 0),
    requests_ok: finiteNumber(raw.requests_ok, 0),
    requests_err: finiteNumber(raw.requests_err, 0),
    rate_limited: finiteNumber(raw.rate_limited, 0),
    current_slug: typeof raw.current_slug === "string" ? raw.current_slug : null,
    status: typeof raw.status === "string" && raw.status.length > 0 ? raw.status : base.status,
    last_error: typeof raw.last_error === "string" ? raw.last_error : null,
    catalog_updated_at_unix: finiteNumber(raw.catalog_updated_at_unix, 0),
    ws: normalizeMarketWsState(raw.ws),
  };
}

export interface MarketItemsQueryParams {
  q?: string;
  tag?: string;
  sort?: MarketSort;
  pricedOnly?: boolean;
  limit?: number;
  offset?: number;
}

export async function fetchMarketStatus(
  port: number,
  signal?: AbortSignal,
): Promise<MarketScanState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/status`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /market/status failed with HTTP ${response.status}`);
  }
  return normalizeMarketScanState((await response.json()) as Partial<MarketScanState>);
}

export async function fetchMarketItems(
  port: number,
  params: MarketItemsQueryParams = {},
  signal?: AbortSignal,
): Promise<MarketItemsResponse> {
  const qs = new URLSearchParams();
  if (params.q && params.q.trim().length > 0) qs.set("q", params.q.trim());
  if (params.tag && params.tag !== "all") qs.set("tag", params.tag);
  if (params.sort) qs.set("sort", params.sort);
  if (params.pricedOnly) qs.set("priced_only", "1");
  if (params.limit !== undefined) qs.set("limit", String(params.limit));
  if (params.offset !== undefined && params.offset > 0) qs.set("offset", String(params.offset));
  const suffix = qs.toString();
  const url = `${buildDaemonBaseUrl(port)}/market/items${suffix ? `?${suffix}` : ""}`;
  const response = await fetch(url, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    throw new Error(`GET /market/items failed with HTTP ${response.status}`);
  }
  const raw = (await response.json()) as Partial<MarketItemsResponse> | null;
  if (!raw || typeof raw !== "object") return defaultMarketItemsResponse();
  return {
    state: normalizeMarketScanState(raw.state),
    total_matched: finiteNumber(raw.total_matched, 0),
    items: Array.isArray(raw.items) ? raw.items.map(normalizeMarketItem) : [],
  };
}

export async function fetchMarketItemDetail(
  port: number,
  slug: string,
  live = true,
  signal?: AbortSignal,
): Promise<MarketItemDetailResponse> {
  const qs = new URLSearchParams({ slug, live: live ? "1" : "0" });
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/item?${qs.toString()}`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<MarketItemDetailResponse> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `GET /market/item failed with HTTP ${response.status}`);
  }
  return {
    item: normalizeMarketItem(payload.item),
    fetched_live: Boolean(payload.fetched_live),
  };
}

export async function postMarketSync(
  port: number,
  req: MarketScanRequest = {},
): Promise<MarketScanState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/sync`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(req),
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<MarketScanState> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `POST /market/sync failed with HTTP ${response.status}`);
  }
  return normalizeMarketScanState(payload);
}

export async function postMarketScanStart(
  port: number,
  req: MarketScanRequest = {},
): Promise<MarketScanState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/scan/start`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(req),
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<MarketScanState> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `POST /market/scan/start failed with HTTP ${response.status}`);
  }
  return normalizeMarketScanState(payload);
}

export async function postMarketScanStop(port: number): Promise<MarketScanState> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/scan/stop`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({}),
  });
  if (!response.ok) {
    throw new Error(`POST /market/scan/stop failed with HTTP ${response.status}`);
  }
  return normalizeMarketScanState((await response.json()) as Partial<MarketScanState>);
}

function normalizeMarketAccount(raw: Partial<MarketAccount> | null | undefined): MarketAccount {
  const base = defaultMarketAccount();
  if (!raw || typeof raw !== "object") return base;
  return {
    logged_in: Boolean(raw.logged_in),
    ingame_name: typeof raw.ingame_name === "string" ? raw.ingame_name : null,
    slug: typeof raw.slug === "string" ? raw.slug : null,
    platform: parseMarketPlatform(raw.platform),
  };
}

function normalizeBulkReprice(
  raw: Partial<MarketBulkRepriceState> | null | undefined,
): MarketBulkRepriceState {
  const base = defaultMarketBulkRepriceState();
  if (!raw || typeof raw !== "object") return base;
  return {
    running: Boolean(raw.running),
    total: finiteNumber(raw.total, 0),
    processed: finiteNumber(raw.processed, 0),
    updated: finiteNumber(raw.updated, 0),
    unchanged: finiteNumber(raw.unchanged, 0),
    skipped: finiteNumber(raw.skipped, 0),
    failed: finiteNumber(raw.failed, 0),
    status: typeof raw.status === "string" && raw.status.length > 0 ? raw.status : base.status,
    last_error: typeof raw.last_error === "string" ? raw.last_error : null,
  };
}

function normalizeMyOrder(raw: Partial<MarketMyOrder> | null | undefined): MarketMyOrder {
  return {
    id: typeof raw?.id === "string" ? raw.id : "",
    item_id: typeof raw?.item_id === "string" ? raw.item_id : "",
    slug: typeof raw?.slug === "string" ? raw.slug : "",
    name_ru: typeof raw?.name_ru === "string" ? raw.name_ru : "",
    name_en: typeof raw?.name_en === "string" ? raw.name_en : "",
    tags: Array.isArray(raw?.tags)
      ? raw.tags.filter((t): t is string => typeof t === "string")
      : [],
    order_type: raw?.order_type === "buy" ? "buy" : "sell",
    platinum: finiteNumber(raw?.platinum, 0),
    quantity: finiteNumber(raw?.quantity, 1),
    per_trade: Math.max(1, finiteNumber(raw?.per_trade, 1)),
    visible: raw?.visible !== false,
    rank: typeof raw?.rank === "number" && Number.isFinite(raw.rank) ? raw.rank : null,
    subtype: typeof raw?.subtype === "string" ? raw.subtype : null,
    cyan_stars:
      typeof raw?.cyan_stars === "number" && Number.isFinite(raw.cyan_stars)
        ? raw.cyan_stars
        : null,
    amber_stars:
      typeof raw?.amber_stars === "number" && Number.isFinite(raw.amber_stars)
        ? raw.amber_stars
        : null,
    lowest_sell:
      typeof raw?.lowest_sell === "number" && Number.isFinite(raw.lowest_sell)
        ? raw.lowest_sell
        : null,
    highest_buy:
      typeof raw?.highest_buy === "number" && Number.isFinite(raw.highest_buy)
        ? raw.highest_buy
        : null,
    updated_at: typeof raw?.updated_at === "string" ? raw.updated_at : "",
  };
}

async function postMarketJson<T>(port: number, path: string, body: unknown): Promise<T> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}${path}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const payload = (await response.json().catch(() => ({}))) as T & { error?: string };
  if (!response.ok) {
    throw new Error(payload.error || `POST ${path} failed with HTTP ${response.status}`);
  }
  return payload;
}

export async function fetchMarketAccount(
  port: number,
  signal?: AbortSignal,
): Promise<MarketAccount> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/account`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) return defaultMarketAccount();
  return normalizeMarketAccount((await response.json()) as Partial<MarketAccount>);
}

export async function postMarketLogin(
  port: number,
  email: string,
  password: string,
): Promise<MarketAccount> {
  const raw = await postMarketJson<Partial<MarketAccount>>(port, "/market/auth/login", {
    email,
    password,
  });
  return normalizeMarketAccount(raw);
}

export async function postMarketLogout(port: number): Promise<MarketAccount> {
  const raw = await postMarketJson<Partial<MarketAccount>>(port, "/market/auth/logout", {});
  return normalizeMarketAccount(raw);
}

export async function fetchMarketMyOrders(
  port: number,
  signal?: AbortSignal,
): Promise<MarketMyOrdersResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/orders`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  const payload = (await response.json().catch(() => ({}))) as Partial<MarketMyOrdersResponse> & {
    error?: string;
  };
  if (!response.ok) {
    throw new Error(payload.error || `GET /market/orders failed with HTTP ${response.status}`);
  }
  if (!payload || typeof payload !== "object") return defaultMarketMyOrdersResponse();
  return {
    account: normalizeMarketAccount(payload.account),
    total_sell_plat: finiteNumber(payload.total_sell_plat, 0),
    total_buy_plat: finiteNumber(payload.total_buy_plat, 0),
    visible_count: finiteNumber(payload.visible_count, 0),
    orders: Array.isArray(payload.orders) ? payload.orders.map(normalizeMyOrder) : [],
    bulk_reprice: normalizeBulkReprice(payload.bulk_reprice),
  };
}

export async function postMarketCreateOrder(
  port: number,
  req: MarketCreateOrderRequest,
): Promise<void> {
  await postMarketJson(port, "/market/orders", req);
}

export async function postMarketUpdateOrder(
  port: number,
  id: string,
  platinum: number,
  quantity: number,
  visible: boolean,
): Promise<void> {
  await postMarketJson(port, "/market/orders/update", { id, platinum, quantity, visible });
}

export async function postMarketCloseOrder(
  port: number,
  id: string,
  quantity = 1,
): Promise<void> {
  await postMarketJson(port, "/market/orders/close", { id, quantity });
}

export async function postMarketDeleteOrder(port: number, id: string): Promise<void> {
  await postMarketJson(port, "/market/orders/delete", { id });
}

export async function postMarketVisibilityAll(port: number, visible: boolean): Promise<void> {
  await postMarketJson(port, "/market/orders/visibility_all", { visible });
}

export async function postMarketDeleteAllOrders(port: number): Promise<void> {
  await postMarketJson(port, "/market/orders/delete_all", {});
}

export async function postMarketBulkRepriceStart(port: number): Promise<MarketBulkRepriceState> {
  const raw = await postMarketJson<Partial<MarketBulkRepriceState>>(
    port,
    "/market/orders/reprice/start",
    {},
  );
  return normalizeBulkReprice(raw);
}

export async function postMarketBulkRepriceStop(port: number): Promise<MarketBulkRepriceState> {
  const raw = await postMarketJson<Partial<MarketBulkRepriceState>>(
    port,
    "/market/orders/reprice/stop",
    {},
  );
  return normalizeBulkReprice(raw);
}

export async function fetchMarketAnalytics(
  port: number,
  signal?: AbortSignal,
): Promise<MarketAnalyticsResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/analytics`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) return defaultMarketAnalyticsResponse();
  const raw = (await response.json()) as Partial<MarketAnalyticsResponse> | null;
  if (!raw || typeof raw !== "object") return defaultMarketAnalyticsResponse();
  return {
    total_trades: finiteNumber(raw.total_trades, 0),
    plat_received: finiteNumber(raw.plat_received, 0),
    plat_spent: finiteNumber(raw.plat_spent, 0),
    net_plat: finiteNumber(raw.net_plat, 0),
    categories: Array.isArray(raw.categories) ? raw.categories : [],
    top_sales: Array.isArray(raw.top_sales) ? raw.top_sales : [],
    top_purchases: Array.isArray(raw.top_purchases) ? raw.top_purchases : [],
    top_partners: Array.isArray(raw.top_partners) ? raw.top_partners : [],
    recent_trades: Array.isArray(raw.recent_trades) ? raw.recent_trades : [],
  };
}

export async function postMarketManualTrade(
  port: number,
  req: ManualTradeRequest,
): Promise<MarketAnalyticsResponse> {
  return postMarketJson<MarketAnalyticsResponse>(port, "/market/trades", req);
}

export async function deleteMarketTrade(
  port: number,
  id: number,
): Promise<MarketAnalyticsResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/trades?id=${id}`, {
    method: "DELETE",
    headers: { Accept: "application/json" },
  });
  if (!response.ok) {
    throw new Error(`DELETE /market/trades failed with HTTP ${response.status}`);
  }
  return (await response.json()) as MarketAnalyticsResponse;
}

export async function fetchMarketLiveFeed(
  port: number,
  signal?: AbortSignal,
): Promise<MarketLiveFeedResponse> {
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/ws/feed`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    return { ws: defaultMarketWsState(), events: [] };
  }
  const raw = (await response.json()) as Partial<MarketLiveFeedResponse> | null;
  return {
    ws: normalizeMarketWsState(raw?.ws),
    events: Array.isArray(raw?.events) ? (raw.events as MarketLiveEvent[]) : [],
  };
}

export async function postMarketWsStatus(
  port: number,
  status: "ingame" | "online" | "invisible",
): Promise<MarketWsState> {
  const raw = await postMarketJson<Partial<MarketWsState>>(port, "/market/ws/status", { status });
  return normalizeMarketWsState(raw);
}

export async function postMarketWsReconnect(port: number): Promise<MarketWsState> {
  const raw = await postMarketJson<Partial<MarketWsState>>(port, "/market/ws/reconnect", {});
  return normalizeMarketWsState(raw);
}

export interface InventoryQueryParams {
  category?: InventoryCategory;
  q?: string;
  sort?: InventorySort;
  desc?: boolean;
  vaulted?: "all" | "yes" | "no";
  listed?: "all" | "yes" | "no";
  minPlat?: number;
  completeOnly?: boolean;
  limit?: number;
  offset?: number;
}

export async function fetchMarketInventory(
  port: number,
  params: InventoryQueryParams = {},
  signal?: AbortSignal,
): Promise<InventoryResponse> {
  const sp = new URLSearchParams();
  if (params.category) sp.set("category", params.category);
  if (params.q) sp.set("q", params.q);
  if (params.sort) sp.set("sort", params.sort);
  if (params.desc === false) sp.set("desc", "0");
  if (params.vaulted && params.vaulted !== "all") sp.set("vaulted", params.vaulted);
  if (params.listed && params.listed !== "all") sp.set("listed", params.listed);
  if (params.minPlat && params.minPlat > 0) sp.set("min_plat", String(params.minPlat));
  if (params.completeOnly) sp.set("complete_only", "1");
  if (params.limit) sp.set("limit", String(params.limit));
  if (params.offset) sp.set("offset", String(params.offset));
  const response = await fetch(`${buildDaemonBaseUrl(port)}/market/inventory?${sp.toString()}`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!response.ok) {
    return defaultInventoryResponse();
  }
  const raw = (await response.json()) as Partial<InventoryResponse> | null;
  if (!raw || typeof raw !== "object") return defaultInventoryResponse();
  const base = defaultInventoryResponse();
  return {
    summary: { ...base.summary, ...(raw.summary ?? {}) },
    total_matched: typeof raw.total_matched === "number" ? raw.total_matched : 0,
    filtered_sell_plat: typeof raw.filtered_sell_plat === "number" ? raw.filtered_sell_plat : 0,
    filtered_ducats: typeof raw.filtered_ducats === "number" ? raw.filtered_ducats : 0,
    items: Array.isArray(raw.items) ? raw.items : [],
  };
}

export async function postMarketInventoryReload(port: number): Promise<InventoryResponse> {
  return postMarketJson<InventoryResponse>(port, "/market/inventory/reload", {});
}

export async function fetchMarketRelics(
  port: number,
  params: {
    tier?: string;
    q?: string;
    sort?: string;
    desc?: boolean;
    ownedOnly?: boolean;
    vaulted?: string;
    limit?: number;
  } = {},
  signal?: AbortSignal,
): Promise<RelicPlannerResponse> {
  const sp = new URLSearchParams();
  if (params.tier) sp.set("tier", params.tier);
  if (params.q) sp.set("q", params.q);
  if (params.sort) sp.set("sort", params.sort);
  if (params.desc === false) sp.set("desc", "0");
  if (params.ownedOnly === false) sp.set("owned", "0");
  if (params.vaulted && params.vaulted !== "all") sp.set("vaulted", params.vaulted);
  if (params.limit) sp.set("limit", String(params.limit));
  const res = await fetch(`${buildDaemonBaseUrl(port)}/market/relics?${sp.toString()}`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!res.ok) return { available: false, total_matched: 0, total_owned_relics: 0, items: [] };
  return (await res.json()) as RelicPlannerResponse;
}

export async function fetchMarketFoundry(
  port: number,
  params: { category?: string; status?: string; q?: string; limit?: number } = {},
  signal?: AbortSignal,
): Promise<FoundryResponse> {
  const sp = new URLSearchParams();
  if (params.category) sp.set("category", params.category);
  if (params.status) sp.set("status", params.status);
  if (params.q) sp.set("q", params.q);
  if (params.limit) sp.set("limit", String(params.limit));
  const res = await fetch(`${buildDaemonBaseUrl(port)}/market/foundry?${sp.toString()}`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!res.ok) {
    return {
      available: false,
      total_matched: 0,
      ready_count: 0,
      crafting_count: 0,
      owned_count: 0,
      mastered_count: 0,
      items: [],
    };
  }
  return (await res.json()) as FoundryResponse;
}

export async function fetchMarketRivens(
  port: number,
  params: { filter?: string; q?: string } = {},
  signal?: AbortSignal,
): Promise<RivenExplorerResponse> {
  const sp = new URLSearchParams();
  if (params.filter) sp.set("filter", params.filter);
  if (params.q) sp.set("q", params.q);
  const res = await fetch(`${buildDaemonBaseUrl(port)}/market/rivens?${sp.toString()}`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!res.ok) {
    return { available: false, total_rivens: 0, veiled_count: 0, unveiled_count: 0, items: [] };
  }
  return (await res.json()) as RivenExplorerResponse;
}

export async function fetchMarketMastery(
  port: number,
  params: { category?: string; q?: string; limit?: number } = {},
  signal?: AbortSignal,
): Promise<MasteryHelperResponse> {
  const sp = new URLSearchParams();
  if (params.category) sp.set("category", params.category);
  if (params.q) sp.set("q", params.q);
  if (params.limit) sp.set("limit", String(params.limit));
  const res = await fetch(`${buildDaemonBaseUrl(port)}/market/mastery?${sp.toString()}`, {
    method: "GET",
    headers: { Accept: "application/json" },
    signal,
  });
  if (!res.ok) {
    return {
      available: false,
      player_level: 0,
      total_mastery_xp: 0,
      current_rank_xp: 0,
      next_rank_xp: 1,
      mastered_items: 0,
      total_masterable: 0,
      categories: [],
      unmastered: [],
    };
  }
  return (await res.json()) as MasteryHelperResponse;
}

export async function fetchMarketWorldTimers(
  port: number,
  force = false,
  signal?: AbortSignal,
): Promise<WorldTimersResponse> {
  const res = await fetch(
    `${buildDaemonBaseUrl(port)}/market/world${force ? "?force=1" : ""}`,
    {
      method: "GET",
      headers: { Accept: "application/json" },
      signal,
    },
  );
  if (!res.ok) {
    return {
      fetched_at_unix: 0,
      cycles: [],
      baro: { active: false, location: "", time_left: "—", inventory_count: 0 },
      sortie: { boss: "", faction: "", eta: "—", missions: [] },
      archon_hunt: { boss: "", faction: "", eta: "—", missions: [] },
      fissures: [],
      summary: defaultInventoryResponse().summary,
      owned_warframes: 0,
      owned_weapons: 0,
      owned_companions: 0,
      owned_rivens: 0,
      last_error: `HTTP ${res.status}`,
    };
  }
  return (await res.json()) as WorldTimersResponse;
}

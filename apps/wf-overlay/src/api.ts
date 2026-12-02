import {
  type CtrlPayload,
  type OverlaySnapshot,
  type StateResponse,
  type TunePatch,
  defaultFrameAbilityToggles,
  defaultLocomotionPolicy,
  defaultOverlaySnapshot,
} from "./types";

export const DEFAULT_DAEMON_PORT = 17845;
export const POLL_INTERVAL_MS = 250;

export function buildDaemonBaseUrl(port: number): string {
  return `http://127.0.0.1:${port}`;
}

export function normalizeStateResponse(raw: Partial<StateResponse>): OverlaySnapshot {
  const defaults = defaultOverlaySnapshot();
  const defaultPolicy = defaultLocomotionPolicy();
  const rawLoc = raw.locomotion;
  const rawPolicy = rawLoc?.policy;

  return {
    attached: Boolean(raw.attached),
    error: typeof raw.error === "string" ? raw.error : "",
    speed: typeof raw.speed === "number" && Number.isFinite(raw.speed) ? raw.speed : 0,
    walkOn: Boolean(raw.walk?.on),
    aimOn: Boolean(raw.aim_on),
    autofireOn: Boolean(raw.autofire_on),
    phase: raw.scenario?.phase || defaults.phase,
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

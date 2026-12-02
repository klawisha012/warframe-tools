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
}

export interface StateResponse {
  attached: boolean;
  error: string;
  speed: number;
  aim_on: boolean;
  autofire_on: boolean;
  scenario: ScenarioInfo;
  walk: WalkInfo;
  locomotion?: LocomotionStateDto;
}

export interface CtrlPayload {
  walk?: boolean;
  aim?: boolean;
  autofire?: boolean;
}

export interface TunePatch {
  allow_operator?: boolean;
  allow_archwing?: boolean;
  allow_kdrive?: boolean;
  frame_source?: FrameSourceTuneValue;
  allow_titania?: boolean;
  allow_wukong?: boolean;
  allow_nova?: boolean;
  allow_volt?: boolean;
  allow_gauss?: boolean;
  allow_zephyr?: boolean;
}

export interface OverlayModeChangedPayload {
  expanded: boolean;
}

export interface OverlaySnapshot {
  attached: boolean;
  error: string;
  speed: number;
  walkOn: boolean;
  aimOn: boolean;
  autofireOn: boolean;
  phase: string;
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

export function defaultOverlaySnapshot(): OverlaySnapshot {
  return {
    attached: false,
    error: "",
    speed: 0,
    walkOn: false,
    aimOn: false,
    autofireOn: false,
    phase: "Idle",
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

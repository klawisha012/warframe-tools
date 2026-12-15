import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { normalizeTuneResponse } from "../api";
import {
  AIM_DEFAULTS,
  AIM_NUMERIC_DEFAULTS,
  type StateResponse,
  type TuneState,
  defaultTuneState,
} from "../types";

function makeLiveState(overrides: Partial<StateResponse> = {}): StateResponse {
  return {
    attached: true,
    error: "",
    speed: 18.4,
    aim_on: false,
    autofire_on: false,
    scenario: {
      mode: "capture",
      active: "capture",
      switched_from: null,
      phase: "Objective",
    },
    walk: {
      on: false,
      status: "paused",
      action: "idle",
    },
    locomotion: {
      policy: {
        allow_operator: false,
        allow_archwing: true,
        allow_kdrive: true,
        frame_source: "auto",
        frames: {
          titania: true,
          wukong: true,
          nova: true,
          volt: true,
          gauss: true,
          zephyr: true,
        },
      },
      detected_frame: "Titania",
      effective_frame: "Titania",
      active_vehicle: "None",
      active_family: "Razorwing",
    },
    ...overrides,
  };
}

interface Call {
  url: string;
  method: string;
  body?: unknown;
}

function jsonResponse(value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

/** Sentinel that shows up in `aim-input-aim_seed` once the tune sync from the daemon has landed. */
const SYNCED_SEED = 424242;

/** What the daemon really answers: f32 widened to f64 by serde_json (`0.18` → `0.18000000715255737`). */
const DAEMON_TUNE = {
  aim_seed: SYNCED_SEED,
  aim_overshoot_prob: 0.18000000715255737,
  aim_correction_frac: Math.fround(0.1),
  aim_tremor_amp_px_min: Math.fround(0.15),
  aim_tremor_amp_px_max: Math.fround(0.55),
  aim_pulse_depth_min: Math.fround(0.92),
};

/** Fetch spy in the style of App.test.tsx; `tune` is what `GET /tune` returns. */
function mockDaemon(tune: Record<string, unknown> = DAEMON_TUNE): Call[] {
  const calls: Call[] = [];
  vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ url, method, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.endsWith("/state")) {
      return jsonResponse(makeLiveState());
    }
    if (url.endsWith("/tune") && method === "GET") {
      return jsonResponse(tune);
    }
    return new Response("{}", { status: 200 });
  });
  return calls;
}

const tunePosts = (calls: Call[]) =>
  calls
    .filter((c) => c.url === "http://127.0.0.1:17845/tune" && c.method === "POST")
    .map((c) => c.body);

/** Opens «Бой» and waits until the tune sync from the daemon has been applied. */
async function openCombatTab() {
  const view = render(() => <App initialExpanded={true} pollIntervalMs={60_000} />);
  await waitFor(() => {
    expect((view.getByTestId("ctrl-walk-btn") as HTMLButtonElement).disabled).toBe(false);
  });
  fireEvent.click(view.getByTestId("tab-btn-combat"));
  await waitFor(() => {
    expect((view.getByTestId("aim-input-aim_seed") as HTMLInputElement).value).toBe(
      String(SYNCED_SEED),
    );
  });
  return view;
}

// Hand-copied from docs/handoff-human-like-aim.md §3.10: the 12 keys each profile posts.
const PROFILE_IDS = ["slow", "normal", "fast"] as const;

const SLOW_PATCH = {
  aim_react_mu_ms: 80,
  aim_react_sigma_ms: 20,
  aim_react_tau_ms: 60,
  aim_fitts_b_ms: 85,
  aim_overshoot_prob: 0.08,
  aim_overshoot_mag_min: 1.01,
  aim_overshoot_mag_max: 1.04,
  aim_tremor_amp_px_min: 0,
  aim_tremor_amp_px_max: 0.05,
  aim_drift_sigma_px: 0.25,
  aim_drift_theta_ms: 500,
  aim_correction_frac: 0.06,
};

const NORMAL_PATCH = {
  aim_react_mu_ms: 60,
  aim_react_sigma_ms: 15,
  aim_react_tau_ms: 45,
  aim_fitts_b_ms: 64,
  aim_overshoot_prob: 0.06,
  aim_overshoot_mag_min: 1.01,
  aim_overshoot_mag_max: 1.03,
  aim_tremor_amp_px_min: 0,
  aim_tremor_amp_px_max: 0.05,
  aim_drift_sigma_px: 0.2,
  aim_drift_theta_ms: 400,
  aim_correction_frac: 0.05,
};

const FAST_PATCH = {
  aim_react_mu_ms: 40,
  aim_react_sigma_ms: 10,
  aim_react_tau_ms: 30,
  aim_fitts_b_ms: 43,
  aim_overshoot_prob: 0.04,
  aim_overshoot_mag_min: 1.01,
  aim_overshoot_mag_max: 1.02,
  aim_tremor_amp_px_min: 0,
  aim_tremor_amp_px_max: 0.05,
  aim_drift_sigma_px: 0.15,
  aim_drift_theta_ms: 250,
  aim_correction_frac: 0.03,
};

/** `aria-pressed` of the three profile buttons in slow → normal → fast order. */
function profilePressed(getByTestId: (id: string) => HTMLElement) {
  return PROFILE_IDS.map((id) =>
    getByTestId(`aim-profile-${id}`).getAttribute("aria-pressed"),
  );
}

// Hand-copied from §4: every numeric key with its default and [min, max, step] as the UI shows it.
const SPEC: Record<string, { default: number; min: number; max: number; step: number }> = {
  aim_flick_deg: { default: 5.0, min: 1, max: 60, step: 1 },
  aim_react_mu_ms: { default: 220, min: 20, max: 1000, step: 5 },
  aim_react_sigma_ms: { default: 50, min: 0, max: 300, step: 1 },
  aim_react_tau_ms: { default: 150, min: 0, max: 500, step: 5 },
  aim_fitts_a_ms: { default: 13, min: 0, max: 200, step: 1 },
  aim_fitts_b_ms: { default: 108, min: 10, max: 500, step: 1 },
  aim_peak_warp: { default: 0.75, min: 0.5, max: 1.0, step: 0.01 },
  aim_pulse_depth_min: { default: 0.92, min: 0.5, max: 1.0, step: 0.01 },
  aim_pulse_depth_max: { default: 0.97, min: 0.5, max: 1.0, step: 0.01 },
  aim_overshoot_min_deg: { default: 15, min: 0, max: 180, step: 1 },
  aim_overshoot_prob: { default: 0.18, min: 0, max: 1, step: 0.01 },
  aim_overshoot_mag_min: { default: 1.02, min: 1.0, max: 1.3, step: 0.01 },
  aim_overshoot_mag_max: { default: 1.08, min: 1.0, max: 1.3, step: 0.01 },
  aim_correction_frac: { default: 0.1, min: 0.01, max: 1, step: 0.01 },
  aim_tremor_hz_min: { default: 8, min: 0, max: 30, step: 0.5 },
  aim_tremor_hz_max: { default: 12, min: 0, max: 30, step: 0.5 },
  aim_tremor_amp_px_min: { default: 0.15, min: 0, max: 5, step: 0.05 },
  aim_tremor_amp_px_max: { default: 0.55, min: 0, max: 5, step: 0.05 },
  aim_speed_gate_px_s: { default: 300, min: 0, max: 5000, step: 10 },
  aim_sdn_k: { default: 0.04, min: 0, max: 1, step: 0.01 },
  aim_drift_sigma_px: { default: 0.5, min: 0, max: 10, step: 0.05 },
  aim_drift_theta_ms: { default: 2800, min: 50, max: 5000, step: 50 },
  aim_spring_omega: { default: 14, min: 2, max: 60, step: 1 },
  aim_spring_zeta: { default: 1.0, min: 0.3, max: 1.5, step: 0.05 },
  aim_seed: { default: 0, min: 0, max: 4294967295, step: 1 },
};

const NUMERIC_DEFAULTS = Object.fromEntries(
  Object.entries(SPEC).map(([key, { default: value }]) => [key, value]),
);

/** Distance of every value from the `min + k·step` grid, so browser steppings never flags it invalid. */
function gridOffset(values: Record<string, number>): number {
  let worst = 0;
  for (const [key, value] of Object.entries(values)) {
    const { min, step } = SPEC[key];
    const off = ((((value - min) / step) % 1) + 1) % 1;
    worst = Math.max(worst, Math.min(off, 1 - off));
  }
  return worst;
}

describe("human-like aim panel", () => {
  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("U1: the toggle posts exactly { aim_human: true } and reflects the new state", async () => {
    const calls = mockDaemon();
    const { getByTestId } = await openCombatTab();

    const toggle = getByTestId("aim-human-toggle") as HTMLButtonElement;
    expect(toggle.getAttribute("aria-pressed")).toBe("false");

    fireEvent.click(toggle);

    expect(tunePosts(calls)).toEqual([{ aim_human: true }]);
    expect(toggle.getAttribute("aria-pressed")).toBe("true");
  });

  it("U2: clamps typed values to the §4 bounds on commit", async () => {
    const calls = mockDaemon();
    const { getByTestId } = await openCombatTab();

    const react = getByTestId("aim-input-aim_react_mu_ms") as HTMLInputElement;
    fireEvent.change(react, { target: { value: "5000" } });
    expect(react.value).toBe("1000");
    fireEvent.change(getByTestId("aim-input-aim_spring_zeta"), { target: { value: "-5" } });
    fireEvent.change(getByTestId("aim-input-aim_seed"), { target: { value: "12.7" } });

    expect(tunePosts(calls)).toEqual([
      { aim_react_mu_ms: 1000 },
      { aim_spring_zeta: 0.3 },
      { aim_seed: 13 },
    ]);
  });

  it("U3: profiles post the same 12 keys, each tier no slower than the previous, and mark the matching one as pressed", async () => {
    const calls = mockDaemon();
    const { getByTestId } = await openCombatTab();

    // The engine defaults (220 ms) are slower than every profile: nothing is pressed.
    expect(profilePressed(getByTestId)).toEqual(["false", "false", "false"]);
    expect((getByTestId("aim-input-aim_pulse_depth_min") as HTMLInputElement).value).toBe("0.92");

    for (const id of PROFILE_IDS) {
      fireEvent.click(getByTestId(`aim-profile-${id}`));
    }

    expect(tunePosts(calls)).toEqual([SLOW_PATCH, NORMAL_PATCH, FAST_PATCH]);
    expect(profilePressed(getByTestId)).toEqual(["false", "false", "true"]);

    expect(Object.keys(SLOW_PATCH)).toHaveLength(12);
    expect(Object.keys(NORMAL_PATCH)).toEqual(Object.keys(SLOW_PATCH));
    expect(Object.keys(FAST_PATCH)).toEqual(Object.keys(SLOW_PATCH));
    expect(gridOffset({ ...SLOW_PATCH, ...NORMAL_PATCH, ...FAST_PATCH })).toBeLessThan(1e-6);
    // A faster tier never carries a larger value.
    for (const [key, slow] of Object.entries(SLOW_PATCH)) {
      const normal = NORMAL_PATCH[key as keyof typeof SLOW_PATCH];
      expect(normal).toBeLessThanOrEqual(slow);
      expect(FAST_PATCH[key as keyof typeof SLOW_PATCH]).toBeLessThanOrEqual(normal);
    }
  });

  it("U3b: a tune carrying the owner's setup shows `slow` as pressed, also after the f32 round trip", async () => {
    const asF32 = Object.fromEntries(
      Object.entries(SLOW_PATCH).map(([key, value]) => [key, Math.fround(value)]),
    );
    mockDaemon({ ...DAEMON_TUNE, ...asF32 });
    const { getByTestId } = await openCombatTab();

    expect(profilePressed(getByTestId)).toEqual(["true", "false", "false"]);
  });

  it("U4: the section reset posts the numeric defaults only and covers every field", async () => {
    const calls = mockDaemon();
    const { getByTestId, container } = await openCombatTab();

    fireEvent.click(getByTestId("aim-human-toggle"));
    fireEvent.click(getByTestId("aim-profile-slow"));
    fireEvent.click(getByTestId("aim-reset-btn"));

    expect(tunePosts(calls)).toEqual([{ aim_human: true }, SLOW_PATCH, NUMERIC_DEFAULTS]);
    expect(Object.keys(tunePosts(calls)[2] as object)).toHaveLength(25);
    // The reset restores the engine defaults (no profile) and leaves the switch alone.
    expect(profilePressed(getByTestId)).toEqual(["false", "false", "false"]);
    expect((getByTestId("aim-human-toggle") as HTMLButtonElement).getAttribute("aria-pressed")).toBe(
      "true",
    );

    const fieldKeys = Array.from(
      container.querySelectorAll<HTMLInputElement>('[data-testid^="aim-input-"]'),
    )
      .map((input) => input.dataset.testid?.slice("aim-input-".length))
      .sort();
    expect(fieldKeys).toEqual(Object.keys(NUMERIC_DEFAULTS).sort());
    expect(fieldKeys).toEqual(Object.keys(AIM_NUMERIC_DEFAULTS).sort());
  });

  it("U5: the smoothness slider is disabled while the human mode is on", async () => {
    const calls = mockDaemon({ ...DAEMON_TUNE, aim_human: true });
    const { getByTestId, queryByTestId } = await openCombatTab();

    const slider = getByTestId("slider-aim-smoothness") as HTMLInputElement;
    expect(slider.disabled).toBe(true);
    expect(getByTestId("aim-human-toggle").getAttribute("aria-pressed")).toBe("true");
    expect(getByTestId("aim-smoothness-hint").textContent).toContain("человекоподобный режим");

    fireEvent.click(getByTestId("aim-human-toggle"));

    expect(tunePosts(calls)).toEqual([{ aim_human: false }]);
    expect(slider.disabled).toBe(false);
    expect(queryByTestId("aim-smoothness-hint")).toBeNull();
  });

  it("mirrors the §4 bounds, the six groups and a collapsed details", async () => {
    mockDaemon();
    const { getByTestId, container } = await openCombatTab();

    const details = getByTestId("aim-details") as HTMLDetailsElement;
    expect(details.tagName).toBe("DETAILS");
    expect(details.open).toBe(false);
    expect(details.querySelector("summary")?.textContent?.trim()).toBe("Подробная настройка");
    expect(Array.from(container.querySelectorAll("legend")).map((l) => l.textContent)).toEqual([
      "Реакция",
      "Баллистика",
      "Перелёт и коррекция",
      "Шум",
      "Сопровождение",
      "Прочее",
    ]);

    for (const [key, { min, max, step }] of Object.entries(SPEC)) {
      const input = getByTestId(`aim-input-${key}`) as HTMLInputElement;
      expect(input.type, key).toBe("number");
      expect([input.min, input.max, input.step], key).toEqual([String(min), String(max), String(step)]);
    }
    expect(Object.keys(SPEC)).toHaveLength(25);
    expect(gridOffset(NUMERIC_DEFAULTS)).toBeLessThan(1e-6);
  });

  it("flows the aim defaults through defaultTuneState and normalizeTuneResponse", () => {
    // §4 lists 26 keys: the `aim_human` switch plus 25 numeric parameters.
    expect(Object.keys(AIM_DEFAULTS).sort()).toEqual(["aim_human", ...Object.keys(SPEC)].sort());
    expect(Object.keys(AIM_NUMERIC_DEFAULTS).sort()).toEqual(Object.keys(SPEC).sort());
    expect(defaultTuneState()).toMatchObject(AIM_DEFAULTS);

    const garbage = {
      aim_react_mu_ms: "oops",
      aim_peak_warp: Number.NaN,
      aim_human: 1,
    } as unknown as Partial<TuneState>;
    const tune = normalizeTuneResponse(garbage);
    expect(tune.aim_react_mu_ms).toBe(220);
    expect(tune.aim_peak_warp).toBe(0.75);
    expect(tune.aim_human).toBe(true);
    expect(normalizeTuneResponse({})).toMatchObject(AIM_DEFAULTS);
    expect(normalizeTuneResponse({ aim_human: false }).aim_human).toBe(false);

    // f32 widening from the daemon is undone; the u32 seed arrives exactly and must survive.
    const widened = normalizeTuneResponse({
      aim_overshoot_prob: 0.18000000715255737,
      aim_pulse_depth_min: Math.fround(0.92),
      aim_overshoot_mag_min: Math.fround(1.02),
      aim_sdn_k: Math.fround(0.04),
      aim_seed: 4294967295,
    });
    expect(widened).toMatchObject({
      aim_overshoot_prob: 0.18,
      aim_pulse_depth_min: 0.92,
      aim_overshoot_mag_min: 1.02,
      aim_sdn_k: 0.04,
      aim_seed: 4294967295,
    });
  });
});

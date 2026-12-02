import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DEFAULT_DAEMON_PORT,
  buildDaemonBaseUrl,
  fetchState,
  normalizeStateResponse,
  postCtrl,
  postTune,
} from "../api";
import { resolveFrameSource } from "../types";

afterEach(() => {
  vi.restoreAllMocks();
});

describe("api client", () => {
  it("builds localhost daemon base URL", () => {
    expect(buildDaemonBaseUrl(DEFAULT_DAEMON_PORT)).toBe("http://127.0.0.1:17845");
    expect(buildDaemonBaseUrl(18000)).toBe("http://127.0.0.1:18000");
  });

  it("normalizes GET /state with locomotion defaults when field is absent", () => {
    const snap = normalizeStateResponse({
      attached: true,
      speed: 14.5,
      aim_on: true,
      autofire_on: false,
      scenario: { mode: "capture", active: "capture", switched_from: null, phase: "Extract" },
      walk: { on: true, status: "running", action: "bullet_jump" },
    });

    expect(snap.attached).toBe(true);
    expect(snap.speed).toBe(14.5);
    expect(snap.walkOn).toBe(true);
    expect(snap.aimOn).toBe(true);
    expect(snap.autofireOn).toBe(false);
    expect(snap.phase).toBe("Extract");
    expect(snap.locomotion.policy.allow_operator).toBe(false);
    expect(snap.locomotion.policy.allow_archwing).toBe(true);
    expect(snap.locomotion.policy.allow_kdrive).toBe(true);
    expect(snap.locomotion.policy.frame_source).toBe("auto");
    expect(snap.locomotion.policy.frames.titania).toBe(true);
  });

  it("resolves serde externally-tagged and flat frame_source values", () => {
    expect(resolveFrameSource("auto")).toEqual({ kind: "auto", manualFrame: "Titania" });
    expect(resolveFrameSource("abilities_off")).toEqual({
      kind: "abilities_off",
      manualFrame: "Titania",
    });
    expect(resolveFrameSource({ manual: "Wukong" })).toEqual({
      kind: "manual",
      manualFrame: "Wukong",
    });
    expect(resolveFrameSource("gauss")).toEqual({
      kind: "manual",
      manualFrame: "Gauss",
    });
  });

  it("fetches GET /state and surfaces HTTP errors", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          attached: true,
          error: "",
          speed: 22.3,
          aim_on: false,
          autofire_on: true,
          scenario: { mode: "exterminate", active: null, switched_from: null, phase: "Combat" },
          walk: { on: true, status: "ok", action: "sprint" },
          locomotion: {
            policy: {
              allow_operator: false,
              allow_archwing: true,
              allow_kdrive: false,
              frame_source: { manual: "Volt" },
              frames: {
                titania: true,
                wukong: false,
                nova: true,
                volt: true,
                gauss: true,
                zephyr: true,
              },
            },
            detected_frame: "Titania",
            effective_frame: "Volt",
            active_vehicle: "None",
            active_family: "VoltSpeed",
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      ),
    );

    const state = await fetchState(17845);
    expect(fetchMock).toHaveBeenCalledWith(
      "http://127.0.0.1:17845/state",
      expect.objectContaining({ method: "GET" }),
    );
    expect(state.locomotion.effective_frame).toBe("Volt");
    expect(state.locomotion.policy.allow_kdrive).toBe(false);
    expect(state.locomotion.policy.frames.wukong).toBe(false);

    vi.spyOn(globalThis, "fetch").mockResolvedValueOnce(new Response("err", { status: 503 }));
    await expect(fetchState(17845)).rejects.toThrow("HTTP 503");
  });

  it("sends POST /ctrl and POST /tune with exact Contract D JSON payloads", async () => {
    const fetchMock = vi
      .spyOn(globalThis, "fetch")
      .mockImplementation(async () => new Response("{}", { status: 200 }));

    await postCtrl(17845, { walk: true, aim: true });
    expect(fetchMock).toHaveBeenNthCalledWith(
      1,
      "http://127.0.0.1:17845/ctrl",
      expect.objectContaining({
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ walk: true, aim: true }),
      }),
    );

    await postTune(17845, { allow_operator: true, frame_source: "nova", allow_nova: false });
    expect(fetchMock).toHaveBeenNthCalledWith(
      2,
      "http://127.0.0.1:17845/tune",
      expect.objectContaining({
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ allow_operator: true, frame_source: "nova", allow_nova: false }),
      }),
    );
  });
});

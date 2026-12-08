import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DEFAULT_DAEMON_PORT,
  buildDaemonBaseUrl,
  fetchObjects,
  fetchRouteAudit,
  fetchState,
  fetchTune,
  normalizeStateResponse,
  postCancel,
  postCtrl,
  postTrace,
  postTune,
  postTuneReset,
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
    expect(snap.weakpointOnly).toBe(false);
    expect(snap.visibleOnly).toBe(true);
    expect(snap.aimSmoothness).toBe(0.25);
    expect(snap.aimFovDeg).toBe(100);
    expect(snap.combatRangeM).toBe(45);
    expect(snap.autoIncarnon).toBe(true);
    expect(snap.autoAds).toBe(false);
    expect(snap.autofireOn).toBe(false);
    const custom = normalizeStateResponse({
      attached: true,
      speed: 0,
      aim_on: true,
      weakpoint_only: true,
      visible_only: false,
      aim_smoothness: 0.0,
      aim_fov_deg: 360,
      combat_range_m: 350,
      auto_incarnon: false,
      auto_ads: true,
      autofire_on: false,
      scenario: { mode: "auto", active: null, switched_from: null, phase: "Idle" },
      walk: { on: false, status: "", action: "idle" },
    });
    expect(custom.weakpointOnly).toBe(true);
    expect(custom.visibleOnly).toBe(false);
    expect(custom.aimSmoothness).toBe(0);
    expect(custom.aimFovDeg).toBe(360);
    expect(custom.combatRangeM).toBe(350);
    expect(custom.autoIncarnon).toBe(false);
    expect(custom.autoAds).toBe(true);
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

  it("queries /objects, /route?audit=1, /tune, /tune/reset, /trace/*, and /cancel", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      const url = String(input);
      if (url.includes("/objects?")) {
        return new Response(
          JSON.stringify({
            total_matched: 2,
            items: [
              { kind: "CaptureTarget", distance: 18.2, pos: [1, 2, 3], dy: 0.4, categories: ["objectives"] },
            ],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/route?audit=1")) {
        return new Response(
          JSON.stringify({
            summary: { stops: 3, unreachable: 0, total_m: 84, first_m: 18, jumps: 1, objective: true, mark_visited: false, label: null, mode: "local_3d", generation: 4, rebuild_reason: "", wall_clips: 0 },
            stops: [],
            audit: { checked_segments: 12, wall_clips: [], min_clearance_m: 0.84, avg_clearance_m: 1.42 },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response(
        JSON.stringify({ beam_width: 12, hack_mode: "cipher", target_rotations: 4 }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    });

    const objs = await fetchObjects(17845, { filter: "capture", category: "objectives", limit: 20 });
    expect(objs.total_matched).toBe(2);
    expect(objs.items[0].kind).toBe("CaptureTarget");
    expect(fetchMock).toHaveBeenCalledWith(
      "http://127.0.0.1:17845/objects?filter=capture&category=objectives&limit=20",
      expect.objectContaining({ method: "GET" }),
    );

    const route = await fetchRouteAudit(17845);
    expect(route.audit?.checked_segments).toBe(12);

    const tune = await fetchTune(17845);
    expect(tune.beam_width).toBe(12);
    expect(tune.hack_mode).toBe("cipher");

    const resetTune = await postTuneReset(17845);
    expect(resetTune.target_rotations).toBe(4);

    await postTrace(17845, true);
    await postTrace(17845, false);
    await postCancel(17845);

    const calledUrls = fetchMock.mock.calls.map(([u]) => String(u));
    expect(calledUrls).toContain("http://127.0.0.1:17845/trace/start");
    expect(calledUrls).toContain("http://127.0.0.1:17845/trace/stop");
    expect(calledUrls).toContain("http://127.0.0.1:17845/cancel");
  });
});

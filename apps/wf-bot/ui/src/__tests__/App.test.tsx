import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import {
  SUPPORTED_FRAMES,
  type AbilitySystemStateDto,
  type StateResponse,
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

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("App overlay UI", () => {
  it("renders collapsed HUD badge and shows waiting indicator when daemon is offline", async () => {
    vi.spyOn(globalThis, "fetch").mockRejectedValue(new Error("ECONNREFUSED"));

    const { getByTestId, findByText } = render(() => (
      <App initialExpanded={false} pollIntervalMs={60_000} />
    ));

    expect(getByTestId("hud-badge")).toBeTruthy();
    expect(await findByText(/Ожидание wf-bot/i)).toBeTruthy();
  });

  it("omits shared primary actions bar, Tuning tab, telemetry cards and LiveInspector, and toggles Walk/Combat/Abilities inside their own tabs", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      const url = String(input);
      if (url.endsWith("/state")) {
        return new Response(JSON.stringify(makeLiveState()), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId, queryByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect(queryByTestId("waiting-indicator")).toBeNull();
    });
    // Shared primary actions bar and Tuning tab are removed from GUI
    expect(queryByTestId("ctrl-walk-btn")).toBeNull();
    expect(queryByTestId("ctrl-aim-btn")).toBeNull();
    expect(queryByTestId("ctrl-autofire-btn")).toBeNull();
    expect(queryByTestId("ctrl-abilities-btn")).toBeNull();
    expect(queryByTestId("tab-btn-tune")).toBeNull();
    expect(queryByTestId("tab-panel-tune")).toBeNull();
    expect(queryByTestId("telemetry-phase")).toBeNull();
    expect(queryByTestId("telemetry-speed")).toBeNull();
    expect(queryByTestId("telemetry-frame")).toBeNull();
    expect(queryByTestId("telemetry-vehicle")).toBeNull();
    expect(queryByTestId("live-inspector")).toBeNull();

    // Start/Pause walk now lives in AutorunTab
    fireEvent.click(getByTestId("tab-btn-autorun"));
    fireEvent.click(getByTestId("autorun-walk-btn"));

    // Combat toggles live in CombatTab
    fireEvent.click(getByTestId("tab-btn-combat"));
    fireEvent.click(getByTestId("combat-autoaim-toggle"));
    fireEvent.click(getByTestId("combat-autofire-toggle"));

    const ctrlBodies = fetchMock.mock.calls
      .filter(([url]) => String(url).endsWith("/ctrl"))
      .map(([, init]) => JSON.parse(String(init?.body)));

    expect(ctrlBodies).toEqual([{ walk: true }, { auto_aim: false }, { autofire: true }]);
  });

  it("keeps Warframe parkour locked on and sends exact Contract D keys via POST /tune", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      const url = String(input);
      if (url.endsWith("/state")) {
        return new Response(JSON.stringify(makeLiveState()), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId, queryByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect(queryByTestId("waiting-indicator")).toBeNull();
    });

    const parkour = getByTestId("toggle-warframe-parkour") as HTMLInputElement;
    expect(parkour.checked).toBe(true);
    expect(parkour.disabled).toBe(true);

    const operator = getByTestId("toggle-operator") as HTMLInputElement;
    expect(operator.checked).toBe(false);
    fireEvent.click(operator);

    fireEvent.click(getByTestId("toggle-archwing"));
    fireEvent.click(getByTestId("toggle-kdrive"));

    // Switch frame_source to manual -> select Volt -> switch to abilities_off -> back to auto
    fireEvent.click(getByTestId("frame-source-manual"));
    const frameSelect = getByTestId("manual-frame-select") as HTMLSelectElement;
    fireEvent.change(frameSelect, { target: { value: "Volt" } });
    fireEvent.click(getByTestId("frame-source-off"));
    fireEvent.click(getByTestId("frame-source-auto"));

    // Toggle all 6 supported warframes
    for (const frame of SUPPORTED_FRAMES) {
      fireEvent.click(getByTestId(`toggle-frame-${frame.toLowerCase()}`));
    }

    const tuneBodies = fetchMock.mock.calls
      .filter(([url, init]) => String(url).endsWith("/tune") && init?.method === "POST")
      .map(([, init]) => JSON.parse(String(init?.body)));

    expect(tuneBodies).toEqual([
      { allow_operator: true },
      { allow_archwing: false },
      { allow_kdrive: false },
      { frame_source: "titania" },
      { frame_source: "volt" },
      { frame_source: "abilities_off" },
      { frame_source: "auto" },
      { allow_titania: false },
      { allow_wukong: false },
      { allow_nova: false },
      { allow_volt: false },
      { allow_gauss: false },
      { allow_zephyr: false },
    ]);
  });

  it("switches across Autorun, Combat/Loadout, Objects, and Tune tabs and invokes live daemon APIs", async () => {
    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input) => {
      const url = String(input);
      if (url.endsWith("/state")) {
        return new Response(
          JSON.stringify(
            makeLiveState({
              loadout: { primary: true, secondary: true, melee: true },
              counts: {
                objects: 42,
                enemies: 7,
                objectives: 1,
                exits: 1,
                coll_shapes: 180,
                view_shapes: 240,
              },
            }),
          ),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/objects?")) {
        return new Response(
          JSON.stringify({
            total_matched: 1,
            items: [
              {
                kind: "CaptureTarget",
                distance: 15.5,
                pos: [10, 2, -4],
                dy: 1.2,
                categories: ["objectives"],
              },
            ],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/route?audit=1")) {
        return new Response(
          JSON.stringify({
            summary: {
              stops: 2,
              unreachable: 0,
              total_m: 64,
              first_m: 15.5,
              jumps: 0,
              objective: true,
              mark_visited: false,
              label: null,
              mode: "local_3d",
              generation: 2,
              rebuild_reason: "target_moved",
              wall_clips: 0,
            },
            stops: [],
            audit: {
              checked_segments: 9,
              wall_clips: [],
              min_clearance_m: 0.91,
              avg_clearance_m: 1.5,
            },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/tune") || url.endsWith("/tune/reset")) {
        return new Response(
          JSON.stringify({ hack_mode: "auto", beam_width: 8, target_rotations: 1 }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId, findAllByText } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect((getByTestId("web-trace-btn") as HTMLButtonElement).disabled).toBe(false);
    });

    // Autorun tab: MissionDirector toggle, route audit, emergency cancel
    fireEvent.click(getByTestId("tab-btn-autorun"));
    fireEvent.click(getByTestId("toggle-director-btn"));
    fireEvent.click(getByTestId("route-audit-btn"));
    await waitFor(() => {
      expect(getByTestId("route-audit-result").textContent).toContain("0.91");
    });
    fireEvent.click(getByTestId("ctrl-cancel-btn"));

    // Interface -> Console hacking tab: hack_mode lives under Interface group
    fireEvent.click(getByTestId("tab-btn-hacking"));
    fireEvent.click(getByTestId("hack-mode-cipher"));

    // Combat tab: auto-aim and loadout slot toggles
    fireEvent.click(getByTestId("tab-btn-combat"));
    fireEvent.click(getByTestId("combat-autoaim-toggle"));
    fireEvent.click(getByTestId("loadout-secondary-btn"));

    // Objects tab: loads /objects and filters by category
    fireEvent.click(getByTestId("tab-btn-objects"));
    expect((await findAllByText("CaptureTarget")).length).toBeGreaterThanOrEqual(1);
    fireEvent.click(getByTestId("objects-cat-enemies"));

    // Sidebar trace toggle
    fireEvent.click(getByTestId("web-trace-btn"));

    const calls = fetchMock.mock.calls.map(([u, init]) => ({
      url: String(u),
      method: init?.method ?? "GET",
      body: init?.body ? JSON.parse(String(init.body)) : null,
    }));

    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/tune",
      method: "POST",
      body: { hack_mode: "cipher" },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/ctrl",
      method: "POST",
      body: { scenario: "off" },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/ctrl",
      method: "POST",
      body: { auto_aim: false },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/ctrl",
      method: "POST",
      body: { allow_secondary: false },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/cancel",
      method: "POST",
      body: {},
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/trace/start",
      method: "POST",
      body: {},
    });
  });

  it("toggles collapsible dashboard sidebar and updates top breadcrumb on navigation", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(JSON.stringify(makeLiveState()), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );

    const { getByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    const toggleBtn = getByTestId("sidebar-toggle-btn");
    expect(toggleBtn.getAttribute("aria-expanded")).toBe("true");
    expect(getByTestId("active-breadcrumb").textContent).toContain("Локомоция");

    fireEvent.click(getByTestId("tab-btn-combat"));
    expect(getByTestId("active-breadcrumb").textContent).toContain("Бой");

    fireEvent.click(toggleBtn);
    expect(toggleBtn.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggleBtn);
    expect(toggleBtn.getAttribute("aria-expanded")).toBe("true");
  });

  it("toggles ESP settings in ObjectsTab and binds/clears/resets hotkeys in ControlsTab", async () => {
    const calls: { url: string; method: string; body?: unknown }[] = [];
    let currentKeybinds = {
      toggle_autopilot: "F8",
      toggle_combat: "F7",
      toggle_auto_aim: null as string | null,
      toggle_autofire: null as string | null,
      toggle_abilities: null as string | null,
      toggle_esp: null as string | null,
      cancel_hotkey: null as string | null,
      shutdown_hotkey: "End",
      toggle_overlay: "Insert",
      archwing_launcher: "F9",
      kdrive_launcher: "F10",
      cipher_hotkey: "Y",
      transference_key: "5",
      interact_key: "X",
      ability_1: "1",
      ability_2: "2",
      ability_3: "3",
      ability_4: "4",
    };
    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ url, method, body });

      if (url.endsWith("/state")) {
        return new Response(JSON.stringify(makeLiveState()), { status: 200 });
      }
      if (url.endsWith("/esp/config") && method === "POST") {
        return new Response(
          JSON.stringify({ enabled: true, categories: ["containers"], exact: [], max_dist_m: 250 }),
          { status: 200 },
        );
      }
      if (url.endsWith("/esp/config")) {
        return new Response(
          JSON.stringify({ enabled: false, categories: [], exact: [], max_dist_m: 250 }),
          { status: 200 },
        );
      }
      if (url.endsWith("/keybinds") && method === "GET") {
        return new Response(JSON.stringify(currentKeybinds), { status: 200 });
      }
      if (url.endsWith("/keybinds") && method === "POST") {
        currentKeybinds = { ...currentKeybinds, ...body };
        return new Response(JSON.stringify(currentKeybinds), { status: 200 });
      }
      if (url.endsWith("/keybinds/reset") && method === "POST") {
        currentKeybinds = { ...currentKeybinds, toggle_autopilot: "F8", toggle_abilities: null };
        return new Response(JSON.stringify(currentKeybinds), { status: 200 });
      }
      if (url.includes("/objects")) {
        return new Response(
          JSON.stringify({
            total_matched: 1,
            items: [
              {
                kind: "DuviriRockItemContainer",
                distance: 84.7,
                pos: [1, 2, 3],
                dy: -61.5,
                categories: ["containers"],
              },
            ],
          }),
          { status: 200 },
        );
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect((getByTestId("web-trace-btn") as HTMLButtonElement).disabled).toBe(false);
    });

    fireEvent.click(getByTestId("tab-btn-objects"));
    fireEvent.click(getByTestId("esp-toggle-btn"));
    fireEvent.click(getByTestId("esp-cat-containers"));
    fireEvent.click(getByTestId("esp-cat-reputation"));
    fireEvent.click(getByTestId("objects-cat-reputation"));
    const distInput = getByTestId("esp-max-dist-input") as HTMLInputElement;
    fireEvent.change(distInput, { target: { value: "5000" } });
    fireEvent.change(distInput, { target: { value: "6000" } });
    expect(distInput.value).toBe("5000");

    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/esp/config",
      method: "POST",
      body: { enabled: true },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/esp/config",
      method: "POST",
      body: { max_dist_m: 5000 },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/esp/config",
      method: "POST",
      body: { categories: ["containers"] },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/esp/config",
      method: "POST",
      body: { categories: ["containers", "reputation"] },
    });
    expect(calls.some((c) => c.url.includes("/objects?category=reputation"))).toBe(true);

    // Open Управление tab and rebind toggle_abilities using Cyrillic key with physical KeyG code
    fireEvent.click(getByTestId("tab-btn-controls"));
    expect(getByTestId("tab-panel-controls")).toBeTruthy();
    expect(getByTestId("active-breadcrumb").textContent).toContain("Управление");

    fireEvent.click(getByTestId("keybind-btn-toggle_abilities"));
    expect(getByTestId("keybind-btn-toggle_abilities").textContent).toContain("Нажмите");
    fireEvent.keyDown(window, { key: "п", code: "KeyG" });

    await waitFor(() => {
      expect(getByTestId("keybind-btn-toggle_abilities").textContent).toBe("G");
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/keybinds/capture",
      method: "POST",
      body: { active: true },
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/keybinds",
      method: "POST",
      body: { toggle_abilities: "G" },
    });

    // Clear bound optional hotkey
    await waitFor(() => {
      expect((getByTestId("keybind-clear-toggle_abilities") as HTMLButtonElement).disabled).toBe(
        false,
      );
    });
    fireEvent.click(getByTestId("keybind-clear-toggle_abilities"));
    await waitFor(() => {
      expect(getByTestId("keybind-btn-toggle_abilities").textContent).toBe("Не задано");
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/keybinds",
      method: "POST",
      body: { toggle_abilities: null },
    });

    // Reset all hotkeys to defaults
    await waitFor(() => {
      expect((getByTestId("keybinds-reset-btn") as HTMLButtonElement).disabled).toBe(false);
    });
    fireEvent.click(getByTestId("keybinds-reset-btn"));
    await waitFor(() => {
      expect(calls).toContainEqual({
        url: "http://127.0.0.1:17845/keybinds/reset",
        method: "POST",
        body: {},
      });
    });
  });

  it("opens Способности tab, toggles abilities, edits slot rule, and resets profile", async () => {
    const calls: { url: string; method: string; body?: unknown }[] = [];
    const abilitiesState: AbilitySystemStateDto = {
      enabled: false,
      form: "warframe",
      suit_class: "SarynPrime",
      active_profile_key: "warframe:saryn",
      in_combat_zone: true,
      guard_reason: null,
      slots: [
        {
          slot: 1,
          telemetry: {
            status: "ready",
            active: true,
            remaining_s: 3.2,
            cooldown_s: 0,
            channeled: false,
            usable: true,
          },
          status: "armed",
          armed: true,
          rule: {
            mode: { kind: "off" },
            gesture: { kind: "tap" },
            min_energy: 25,
            auto_start: false,
          },
        },
        {
          slot: 2,
          telemetry: { status: "unavailable" },
          status: "disabled",
          armed: false,
          rule: {
            mode: { kind: "off" },
            gesture: { kind: "tap" },
            min_energy: 25,
            auto_start: false,
          },
        },
        {
          slot: 3,
          telemetry: { status: "unavailable" },
          status: "disabled",
          armed: false,
          rule: {
            mode: { kind: "off" },
            gesture: { kind: "tap" },
            min_energy: 25,
            auto_start: false,
          },
        },
        {
          slot: 4,
          telemetry: { status: "unavailable" },
          status: "disabled",
          armed: false,
          rule: {
            mode: { kind: "off" },
            gesture: { kind: "tap" },
            min_energy: 25,
            auto_start: false,
          },
        },
      ],
    };

    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ url, method, body });

      if (url.endsWith("/state")) {
        return new Response(
          JSON.stringify(makeLiveState({ abilities: abilitiesState })),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/abilities") && method === "GET") {
        return new Response(
          JSON.stringify({
            config: { version: 1, enabled: abilitiesState.enabled, profiles: {} },
            state: abilitiesState,
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/abilities") && method === "POST") {
        return new Response(
          JSON.stringify({
            ok: true,
            config: {
              version: 1,
              enabled: true,
              profiles: { "warframe:saryn": (body as { profile: unknown }).profile },
            },
            state: { ...abilitiesState, enabled: true },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/abilities/profile?") && method === "DELETE") {
        return new Response(
          JSON.stringify({
            ok: true,
            config: { version: 1, enabled: true, profiles: {} },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect((getByTestId("web-trace-btn") as HTMLButtonElement).disabled).toBe(false);
    });

    // Navigate to Abilities tab and toggle master switch
    fireEvent.click(getByTestId("tab-btn-abilities"));
    expect(getByTestId("active-breadcrumb").textContent).toContain("Способности");
    expect(getByTestId("abilities-profile-key").textContent).toBe("warframe:saryn");
    expect(getByTestId("ability-slot-1-timer").textContent).toBe("3.2 с");

    fireEvent.click(getByTestId("abilities-master-toggle"));
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/ctrl",
      method: "POST",
      body: { abilities: true },
    });

    // Change slot 1 mode to upkeep -> POST /abilities
    fireEvent.change(getByTestId("ability-slot-1-mode"), { target: { value: "upkeep" } });
    await waitFor(() => {
      expect(
        calls.some(
          (c) => c.url === "http://127.0.0.1:17845/abilities" && c.method === "POST",
        ),
      ).toBe(true);
    });

    // Reset profile -> DELETE /abilities/profile?key=warframe%3Asaryn
    fireEvent.click(getByTestId("abilities-reset-profile-btn"));
    await waitFor(() => {
      expect(calls).toContainEqual({
        url: "http://127.0.0.1:17845/abilities/profile?key=warframe%3Asaryn",
        method: "DELETE",
        body: undefined,
      });
    });
  });

  it("applies default abilities state after DELETE /abilities/profile without keeping stale rules", async () => {
    let resetDone = false;
    const initialState: AbilitySystemStateDto = {
      enabled: false,
      form: "warframe",
      suit_class: null,
      active_profile_key: "warframe:default",
      in_combat_zone: false,
      guard_reason: null,
      slots: [
        {
          slot: 1,
          telemetry: { status: "unavailable" },
          status: "disabled",
          armed: false,
          rule: {
            mode: { kind: "periodic", interval_s: 2.0 },
            gesture: { kind: "tap" },
            min_energy: 25,
            auto_start: false,
          },
        },
        {
          slot: 2,
          telemetry: { status: "unavailable" },
          status: "disabled",
          armed: false,
          rule: { mode: { kind: "off" }, gesture: { kind: "tap" }, min_energy: 25, auto_start: false },
        },
        {
          slot: 3,
          telemetry: { status: "unavailable" },
          status: "disabled",
          armed: false,
          rule: { mode: { kind: "off" }, gesture: { kind: "tap" }, min_energy: 25, auto_start: false },
        },
        {
          slot: 4,
          telemetry: { status: "unavailable" },
          status: "disabled",
          armed: false,
          rule: { mode: { kind: "off" }, gesture: { kind: "tap" }, min_energy: 25, auto_start: false },
        },
      ],
    };
    const defaultState: AbilitySystemStateDto = {
      ...initialState,
      slots: initialState.slots.map((s) => ({
        ...s,
        rule: { mode: { kind: "off" }, gesture: { kind: "tap" }, min_energy: 25, auto_start: false },
      })) as AbilitySystemStateDto["slots"],
    };

    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      if (url.endsWith("/state")) {
        return new Response(
          JSON.stringify(makeLiveState({ abilities: resetDone ? defaultState : initialState })),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/abilities") && method === "GET") {
        return new Response(
          JSON.stringify({
            config: {
              version: 1,
              enabled: false,
              profiles: resetDone
                ? {}
                : { "warframe:default": { slots: initialState.slots.map((s) => s.rule) } },
            },
            state: resetDone ? defaultState : initialState,
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/abilities/profile?") && method === "DELETE") {
        resetDone = true;
        return new Response(
          JSON.stringify({ ok: true, config: { version: 1, enabled: false, profiles: {} } }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect((getByTestId("web-trace-btn") as HTMLButtonElement).disabled).toBe(false);
    });

    fireEvent.click(getByTestId("tab-btn-abilities"));
    await waitFor(() => {
      expect((getByTestId("ability-slot-1-mode") as HTMLSelectElement).value).toBe("periodic");
    });

    fireEvent.click(getByTestId("abilities-reset-profile-btn"));
    await waitFor(() => {
      expect((getByTestId("ability-slot-1-mode") as HTMLSelectElement).value).toBe("off");
    });
  });

  it("controls Portau minigame advisor/autoplay/rescan/override under Interface -> Minigames", async () => {
    const calls: { url: string; method: string; body?: unknown }[] = [];
    const basePortau = {
      mode: "off",
      detected: true,
      status: "Выключено",
      board: Array(13).fill("empty"),
      my_hand: ["9", "A", "8", "7"],
      opp_hand: ["J", "JOKER", "3", "5"],
      my_score: 0,
      opp_score: 0,
      my_turn: true,
      my_swaps_left: 4,
      opp_swaps_left: 4,
      deck_remaining: 47,
      manual_override: false,
      depth_reached: 4,
      nodes_searched: 1800,
      solve_ms: 42,
      best_move: {
        kind: "place",
        hand_idx: 2,
        slot: 7,
        card_label: "8",
        slot_label: "8",
        immediate_pts: 7,
        expected_value: 34.5,
        win_prob: 0.72,
      },
      ranked_moves: [
        {
          kind: "place",
          hand_idx: 2,
          slot: 7,
          card_label: "8",
          slot_label: "8",
          immediate_pts: 7,
          expected_value: 34.5,
          win_prob: 0.72,
        },
      ],
      forecast: [
        {
          my_turn: true,
          kind: "place",
          card_label: "8",
          slot_label: "8",
          immediate_pts: 7,
          score_after: [21, 10],
        },
        {
          my_turn: false,
          kind: "place",
          card_label: "A",
          slot_label: "A",
          immediate_pts: 2,
          score_after: [21, 12],
        },
      ],
      esp_hint: null,
      last_error: null,
      last_debug_path: null,
    };

    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ url, method, body });
      if (url.endsWith("/state")) {
        return new Response(JSON.stringify(makeLiveState()), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/portau")) {
        return new Response(JSON.stringify(basePortau), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/portau/mode")) {
        return new Response(
          JSON.stringify({ ...basePortau, mode: body.mode, status: "Ваш ход: 8 → 8 (+7)" }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/portau/override")) {
        return new Response(
          JSON.stringify({ ...basePortau, mode: "advisor", manual_override: true }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/portau/rescan")) {
        return new Response(JSON.stringify({ ...basePortau, mode: "advisor" }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/portau/debug_frame")) {
        return new Response(
          JSON.stringify({ ...basePortau, last_debug_path: "C:/tmp/portau_debug.png" }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect((getByTestId("web-trace-btn") as HTMLButtonElement).disabled).toBe(false);
    });

    fireEvent.click(getByTestId("tab-btn-minigames"));
    await waitFor(() => {
      expect(getByTestId("portau-ranked-moves").textContent).toContain("8 → 8");
    });

    fireEvent.click(getByTestId("portau-mode-advisor"));
    await waitFor(() => {
      expect(getByTestId("portau-status").textContent).toContain("8 → 8");
      expect((getByTestId("portau-slot-7") as HTMLButtonElement).disabled).toBe(false);
    });
    fireEvent.click(getByTestId("portau-slot-7"));
    await waitFor(() => {
      expect(calls.some((c) => c.url.endsWith("/portau/override") && c.method === "POST")).toBe(
        true,
      );
      expect((getByTestId("portau-rescan-btn") as HTMLButtonElement).disabled).toBe(false);
    });
    fireEvent.click(getByTestId("portau-rescan-btn"));
    await waitFor(() => {
      expect(calls.some((c) => c.url.endsWith("/portau/rescan") && c.method === "POST")).toBe(true);
      expect((getByTestId("portau-debug-btn") as HTMLButtonElement).disabled).toBe(false);
    });
    fireEvent.click(getByTestId("portau-debug-btn"));

    await waitFor(() => {
      expect(getByTestId("portau-debug-path").textContent).toContain("portau_debug.png");
    });

    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/portau/mode",
      method: "POST",
      body: { mode: "advisor" },
    });
    expect(calls.some((c) => c.url.endsWith("/portau/override") && c.method === "POST")).toBe(true);
    expect(calls.some((c) => c.url.endsWith("/portau/rescan") && c.method === "POST")).toBe(true);
    expect(calls.some((c) => c.url.endsWith("/portau/debug_frame") && c.method === "POST")).toBe(
      true,
    );
  });

  it("switches Minigames tab to Mining Assistant and toggles /mining/enabled", async () => {
    const calls: Array<{ url: string; method: string; body?: unknown }> = [];
    let miningEnabled = false;

    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = typeof input === "string" ? input : input.toString();
      const method = init?.method ?? "GET";
      const body = typeof init?.body === "string" ? JSON.parse(init.body) : undefined;
      calls.push({ url, method, body });

      if (url.endsWith("/mining")) {
        return new Response(
          JSON.stringify({
            enabled: miningEnabled,
            status: miningEnabled ? "Ожидание ЛКМ при добыче..." : "Выключено",
            releases: 2,
            last_target_kind: "crit",
            last_diff: 4,
            last_error: null,
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/mining/enabled")) {
        miningEnabled = Boolean((body as { enabled?: boolean } | undefined)?.enabled);
        return new Response(
          JSON.stringify({
            enabled: miningEnabled,
            status: miningEnabled ? "Ожидание ЛКМ при добыче..." : "Выключено",
            releases: 2,
            last_target_kind: "crit",
            last_diff: 4,
            last_error: null,
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/portau")) {
        return new Response(JSON.stringify({ mode: "off", status: "Выключено" }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      return new Response(JSON.stringify(makeLiveState()), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    });

    const { getByTestId } = render(() => <App initialExpanded={true} />);
    await waitFor(() => expect(getByTestId("tab-btn-minigames")).toBeTruthy());
    fireEvent.click(getByTestId("tab-btn-minigames"));
    await waitFor(() => expect(getByTestId("mining-game-pill")).toBeTruthy());
    fireEvent.click(getByTestId("mining-game-pill"));
    await waitFor(() => {
      expect(getByTestId("mining-panel")).toBeTruthy();
      expect((getByTestId("mining-mode-on") as HTMLButtonElement).disabled).toBe(false);
    });
    fireEvent.click(getByTestId("mining-mode-on"));

    await waitFor(() => {
      expect(getByTestId("mining-status").textContent).toContain("Ожидание ЛКМ");
    });
    expect(calls).toContainEqual({
      url: "http://127.0.0.1:17845/mining/enabled",
      method: "POST",
      body: { enabled: true },
    });
  });

  it("opens Торговля (Warframe Market) tab, renders parsed prices, triggers scan and live item lookup", async () => {
    const calls: { url: string; method: string }[] = [];
    const sampleState = {
      running: false,
      catalog_loaded: true,
      platform: "pc",
      crossplay: true,
      total_items: 3990,
      priced_items: 120,
      scanned_this_run: 0,
      requests_ok: 121,
      requests_err: 0,
      rate_limited: 0,
      current_slug: null,
      status: "Обновлено 120 свежих ордеров (120/3990 с ценой)",
      last_error: null,
      catalog_updated_at_unix: 1_700_000_000,
    };
    const sampleItem = {
      id: "54ca39abe7798915c1c11e10",
      slug: "creeping_bullseye",
      name_ru: "Мерзкое Прицеливание",
      name_en: "Creeping Bullseye",
      tags: ["mod", "rare"],
      max_rank: 5,
      sell_min: 8,
      buy_max: 5,
      spread: 3,
      sell_count: 5,
      buy_count: 3,
      updated_at_unix: 1_700_000_000,
      top_sell: [],
      top_buy: [],
    };

    vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({ url, method });
      if (url.endsWith("/state")) {
        return new Response(JSON.stringify(makeLiveState()), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.includes("/market/items")) {
        return new Response(
          JSON.stringify({ state: sampleState, total_matched: 1, items: [sampleItem] }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/market/item?")) {
        return new Response(
          JSON.stringify({
            fetched_live: true,
            item: {
              ...sampleItem,
              top_sell: [
                {
                  platinum: 8,
                  quantity: 2,
                  per_trade: 1,
                  rank: 0,
                  ingame_name: "SellerA",
                  status: "ingame",
                  reputation: 12,
                  updated_at: "2026-12-11T15:30:00Z",
                },
              ],
              top_buy: [],
            },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/market/scan/start")) {
        return new Response(JSON.stringify({ ...sampleState, running: true }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/market/status")) {
        return new Response(JSON.stringify(sampleState), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/market/account")) {
        return new Response(
          JSON.stringify({ logged_in: false, ingame_name: null, slug: null, platform: "pc" }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/market/orders")) {
        return new Response(
          JSON.stringify({
            account: { logged_in: false, ingame_name: null, slug: null, platform: "pc" },
            total_sell_plat: 0,
            total_buy_plat: 0,
            visible_count: 0,
            orders: [],
            bulk_reprice: {
              running: false,
              total: 0,
              processed: 0,
              updated: 0,
              unchanged: 0,
              skipped: 0,
              failed: 0,
              status: "Ожидание",
              last_error: null,
            },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/market/ws/feed")) {
        return new Response(
          JSON.stringify({
            ws: {
              connected: true,
              authenticated: false,
              subscribed_orders: true,
              user_status: "invisible",
              online_connections: 53115,
              authorized_users: 29001,
              events_received: 7,
              last_event_at_unix: 1_700_000_000,
              status: "WS LIVE · поток ордеров",
              last_error: null,
            },
            events: [
              {
                id: "ws_1",
                item_id: "54ca39abe7798915c1c11e10",
                slug: "creeping_bullseye",
                name_ru: "Мерзкое Прицеливание",
                name_en: "Creeping Bullseye",
                order_type: "sell",
                platinum: 9,
                quantity: 1,
                per_trade: 1,
                rank: 0,
                subtype: null,
                ingame_name: "WsSeller",
                user_status: "ingame",
                platform: "pc",
                locale: "ru",
                received_at_unix: 1_700_000_000,
              },
            ],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/market/analytics")) {
        return new Response(
          JSON.stringify({
            total_trades: 2,
            plat_received: 75,
            plat_spent: 30,
            net_plat: 45,
            categories: [{ category: "set", received: 75, spent: 0, net: 75, trades: 1 }],
            top_sales: [{ name: "Frost Prime Set", quantity: 1, total_plat: 75, trades: 1 }],
            top_purchases: [],
            top_partners: [],
            recent_trades: [],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.includes("/market/inventory")) {
        return new Response(
          JSON.stringify({
            summary: {
              available: true,
              source_path: "C:\\AlecaFrame\\lastData.dat",
              updated_at_unix: 1_700_000_000,
              player_level: 16,
              credits: 250000,
              platinum: 420,
              endo: 12000,
              trades_remaining: 14,
              total_items: 1,
              total_sell_plat: 60,
              total_ducats: 90,
              last_error: null,
            },
            total_matched: 1,
            filtered_sell_plat: 60,
            filtered_ducats: 90,
            items: [
              {
                unique_name: "/Lotus/Types/Recipes/WarframeRecipes/MesaPrimeChassisBlueprint",
                slug: "creeping_bullseye",
                name_en: "Creeping Bullseye",
                name_ru: "Мерзкое Прицеливание",
                category: "parts",
                quantity: 2,
                ducats: 45,
                sell_price: 30,
                buy_price: 20,
                vaulted: true,
                is_prime: true,
                rank: null,
                max_rank: null,
                subtype: null,
                listed_for_sale: 1,
                set_owned_parts: 0,
                set_total_parts: 0,
              },
            ],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response("{}", { status: 200, headers: { "Content-Type": "application/json" } });
    });

    const { getByTestId, queryByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));
    await waitFor(() => expect(getByTestId("section-btn-trade")).toBeTruthy());
    // Trade is a dedicated top-level section, not a bot sidebar item
    expect(queryByTestId("tab-btn-market")).toBeNull();
    expect(getByTestId("dashboard-sidebar")).toBeTruthy();

    fireEvent.click(getByTestId("section-btn-trade"));

    await waitFor(() => {
      expect(queryByTestId("dashboard-sidebar")).toBeNull();
      expect(queryByTestId("ctrl-walk-btn")).toBeNull();
      expect(getByTestId("trade-workspace-section")).toBeTruthy();
      expect(getByTestId("tab-panel-market")).toBeTruthy();
      expect(getByTestId("market-ws-badge").textContent).toContain("WS LIVE");
      expect(getByTestId("market-ws-feed-panel").textContent).toContain("WsSeller");
      expect(getByTestId("market-row-creeping_bullseye").textContent).toContain("Мерзкое Прицеливание");
      expect(getByTestId("market-row-creeping_bullseye").textContent).toContain("8p");
    });

    fireEvent.click(getByTestId("market-row-creeping_bullseye"));
    await waitFor(() => {
      expect(getByTestId("market-detail-panel").textContent).toContain("SellerA");
    });

    fireEvent.click(getByTestId("market-scan-start-btn"));
    await waitFor(() => {
      expect(calls.some((c) => c.url.endsWith("/market/scan/start") && c.method === "POST")).toBe(
        true,
      );
    });

    // Switch to My Orders sub-tab (shows WFM login panel when logged out)
    fireEvent.click(getByTestId("market-subtab-orders"));
    await waitFor(() => {
      expect(getByTestId("market-login-panel")).toBeTruthy();
    });

    // Switch to Analytics sub-tab (shows ProAnalytics KPI summary)
    fireEvent.click(getByTestId("market-subtab-analytics"));
    await waitFor(() => {
      expect(getByTestId("analytics-received").textContent).toBe("+75p");
      expect(getByTestId("analytics-spent").textContent).toBe("-30p");
      expect(getByTestId("analytics-net").textContent).toBe("+45p");
    });

    // Switch to Inventory sub-tab (shows AlecaFrame inventory items & totals)
    fireEvent.click(getByTestId("market-subtab-inventory"));
    await waitFor(() => {
      expect(getByTestId("market-inventory-panel")).toBeTruthy();
      expect(getByTestId("inventory-total-plat").textContent).toContain("60");
      expect(getByTestId("inventory-card-creeping_bullseye").textContent).toContain("Vaulted");
    });

    // Switch through all 5 AlecaFrame companion tabs (Relics, Foundry, Rivens, Mastery, World)
    for (const [tabId, panelId] of [
      ["market-subtab-relics", "market-relics-panel"],
      ["market-subtab-foundry", "market-foundry-panel"],
      ["market-subtab-rivens", "market-rivens-panel"],
      ["market-subtab-mastery", "market-mastery-panel"],
      ["market-subtab-world", "market-world-panel"],
    ] as const) {
      fireEvent.click(getByTestId(tabId));
      await waitFor(() => {
        expect(getByTestId(panelId)).toBeTruthy();
      });
    }

    // Switch to dedicated Live WS Feed sub-tab
    fireEvent.click(getByTestId("market-subtab-live"));
    await waitFor(() => {
      expect(getByTestId("market-live-tab-panel").textContent).toContain("WsSeller");
    });

    // Switch back to Bot workspace section
    fireEvent.click(getByTestId("section-btn-bot"));
    await waitFor(() => {
      expect(getByTestId("dashboard-sidebar")).toBeTruthy();
      expect(getByTestId("tab-panel-locomotion")).toBeTruthy();
    });
  });

  it("hides completely when collapsed in Tauri and shows full web layout when expanded", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(JSON.stringify(makeLiveState()), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );

    const win = window as unknown as {
      __TAURI_INTERNALS__?: {
        invoke: (cmd: string) => Promise<unknown>;
        transformCallback: () => number;
      };
      __TAURI_EVENT_PLUGIN_INTERNALS__?: {
        unregisterListener: () => void;
      };
    };
    win.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string) => (cmd === "get_daemon_port" ? 17845 : null),
      transformCallback: () => 1,
    };
    win.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => {},
    };

    try {
      const collapsed = render(() => <App initialExpanded={false} pollIntervalMs={60_000} />);
      expect(collapsed.queryByTestId("hud-badge")).toBeNull();
      expect(collapsed.queryByTestId("control-panel")).toBeNull();
      collapsed.unmount();

      const expanded = render(() => <App initialExpanded={true} pollIntervalMs={60_000} />);
      expect(expanded.getByTestId("control-panel")).toBeTruthy();
      expect(expanded.getByTestId("sidebar-toggle-btn").getAttribute("aria-expanded")).toBe("true");
      expect(expanded.getByTestId("web-trace-btn")).toBeTruthy();
      expect(expanded.getByTestId("active-breadcrumb").textContent).toContain("WF Overlay");
      expanded.unmount();
      await new Promise((r) => setTimeout(r, 0));
    } finally {
      delete win.__TAURI_INTERNALS__;
      delete win.__TAURI_EVENT_PLUGIN_INTERNALS__;
    }
  });

  it("opens dedicated Chat tab and sends one-shot (/chat/send) and auto-repeat (/chat/config)", async () => {
    let chatState = {
      enabled: false,
      message: "",
      interval_s: 120,
      open_key: "t",
      close_after_send: true,
      status: "Выключено",
      sent_count: 0,
      next_send_in_s: null as number | null,
      last_sent_ms: null as number | null,
      last_error: null as string | null,
    };

    const fetchMock = vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
      const url = String(input);
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      if (url.endsWith("/state")) {
        return new Response(JSON.stringify(makeLiveState()), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/chat")) {
        return new Response(JSON.stringify(chatState), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/chat/feed")) {
        return new Response(
          JSON.stringify({
            attached: true,
            connected: true,
            user: "zwarder",
            active_channel: "T_RU",
            channels: [
              {
                id: "R_RU",
                name: "Рекрутинг",
                channel_type: 7,
                active: false,
                messages: [
                  { sender: "SetSing", timestamp: "[14:19]", text: "+1 элитка", message_type: 10 },
                ],
              },
              {
                id: "T_RU",
                name: "Торговля",
                channel_type: 8,
                active: true,
                messages: [
                  { sender: "Tenno", timestamp: "[14:20]", text: "Куплю прайм хлам", message_type: 3 },
                ],
              },
            ],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (url.endsWith("/chat/send")) {
        chatState = {
          ...chatState,
          ...body,
          sent_count: chatState.sent_count + 1,
          status: "Сообщение отправлено",
        };
        return new Response(JSON.stringify(chatState), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      if (url.endsWith("/chat/config")) {
        chatState = {
          ...chatState,
          ...body,
          status: body?.enabled ? "Автоотправка активна" : "Выключено",
          next_send_in_s: body?.enabled ? 120 : null,
        };
        return new Response(JSON.stringify(chatState), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        });
      }
      return new Response("{}", { status: 200 });
    });

    const { getByTestId } = render(() => <App initialExpanded={true} pollIntervalMs={60_000} />);

    await waitFor(() => expect(getByTestId("tab-btn-chat")).toBeTruthy());
    fireEvent.click(getByTestId("tab-btn-chat"));
    await waitFor(() => expect(getByTestId("tab-panel-chat")).toBeTruthy());

    await waitFor(() => expect(getByTestId("chat-feed-messages").textContent).toContain("Куплю прайм хлам"));
    fireEvent.click(getByTestId("chat-channel-btn-R_RU"));
    await waitFor(() => expect(getByTestId("chat-feed-messages").textContent).toContain("+1 элитка"));

    const input = getByTestId("chat-message-input") as HTMLTextAreaElement;
    await waitFor(() => expect(input.disabled).toBe(false));
    fireEvent.input(input, { target: { value: "Продам [Прайм] 40пл" } });

    fireEvent.click(getByTestId("chat-send-now-btn"));
    await waitFor(() => expect(getByTestId("chat-status").textContent).toContain("Сообщение отправлено"));

    fireEvent.click(getByTestId("chat-auto-toggle-btn"));
    await waitFor(() => expect(getByTestId("chat-status").textContent).toContain("Автоотправка активна"));

    const sendBodies = fetchMock.mock.calls
      .filter(([url]) => String(url).endsWith("/chat/send"))
      .map(([, init]) => JSON.parse(String(init?.body)));
    expect(sendBodies).toEqual([
      { message: "Продам [Прайм] 40пл", open_key: "t", close_after_send: true },
    ]);

    const cfgBodies = fetchMock.mock.calls
      .filter(([url]) => String(url).endsWith("/chat/config"))
      .map(([, init]) => JSON.parse(String(init?.body)));
    expect(cfgBodies).toEqual([
      {
        enabled: true,
        message: "Продам [Прайм] 40пл",
        interval_s: 120,
        open_key: "t",
        close_after_send: true,
      },
    ]);
  });
});

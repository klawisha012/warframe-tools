import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { SUPPORTED_FRAMES, type StateResponse } from "../types";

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
    expect(await findByText(/Ожидание warframe-tas/i)).toBeTruthy();
  });

  it("renders live telemetry and sends POST /ctrl for Start/Pause, Combat, and Autofire", async () => {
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

    const { getByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect(getByTestId("telemetry-phase").textContent).toBe("Objective");
      expect(getByTestId("telemetry-speed").textContent).toBe("18.4 m/s");
      expect(getByTestId("telemetry-frame").textContent).toBe("Titania");
      expect(getByTestId("telemetry-vehicle").textContent).toBe("None");
    });

    fireEvent.click(getByTestId("ctrl-walk-btn"));
    fireEvent.click(getByTestId("ctrl-aim-btn"));
    fireEvent.click(getByTestId("ctrl-autofire-btn"));

    const ctrlBodies = fetchMock.mock.calls
      .filter(([url]) => String(url).endsWith("/ctrl"))
      .map(([, init]) => JSON.parse(String(init?.body)));

    expect(ctrlBodies).toEqual([{ walk: true }, { aim: true }, { autofire: true }]);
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

    const { getByTestId } = render(() => (
      <App initialExpanded={true} pollIntervalMs={60_000} />
    ));

    await waitFor(() => {
      expect(getByTestId("telemetry-phase").textContent).toBe("Objective");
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
      .filter(([url]) => String(url).endsWith("/tune"))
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
});

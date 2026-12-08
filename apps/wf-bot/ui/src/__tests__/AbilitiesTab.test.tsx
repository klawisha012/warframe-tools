import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AbilitiesTab } from "../components/AbilitiesTab";
import {
  type AbilitySystemStateDto,
  defaultAbilitySlotState,
  defaultAbilitySystemState,
} from "../types";

function makeState(overrides: Partial<AbilitySystemStateDto> = {}): AbilitySystemStateDto {
  return {
    ...defaultAbilitySystemState(),
    enabled: true,
    form: "warframe",
    suit_class: "SarynPrime",
    active_profile_key: "warframe:saryn",
    in_combat_zone: true,
    guard_reason: null,
    slots: [
      {
        ...defaultAbilitySlotState(1),
        status: "armed",
        armed: true,
        telemetry: {
          status: "ready",
          active: true,
          remaining_s: 2.4,
          cooldown_s: 0,
          channeled: false,
          usable: true,
        },
        rule: {
          mode: { kind: "upkeep", threshold_s: 2.0 },
          gesture: { kind: "tap" },
          min_energy: 25,
          auto_start: false,
        },
      },
      {
        ...defaultAbilitySlotState(2),
        status: "mem_unavailable",
        telemetry: { status: "unavailable" },
        rule: {
          mode: { kind: "keep_active" },
          gesture: { kind: "hold", hold_ms: 600 },
          min_energy: 40,
          auto_start: true,
        },
      },
      {
        ...defaultAbilitySlotState(3),
        status: "policy_owned",
        telemetry: {
          status: "ready",
          active: false,
          remaining_s: 0,
          cooldown_s: 4.5,
          channeled: false,
          usable: false,
        },
        rule: {
          mode: { kind: "periodic", interval_s: 12.0 },
          gesture: { kind: "tap" },
          min_energy: 15,
          auto_start: false,
        },
      },
      {
        ...defaultAbilitySlotState(4),
        status: "waiting_for_manual_cast",
        telemetry: {
          status: "ready",
          active: true,
          remaining_s: 0,
          cooldown_s: 0,
          channeled: true,
          usable: true,
        },
      },
    ],
    ...overrides,
  };
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("AbilitiesTab", () => {
  it("renders form, suit_class, profile key, combat/guard badges, live timers, and status labels", () => {
    const onToggleEnabled = vi.fn();
    const onUpdateProfile = vi.fn();
    const onResetProfile = vi.fn();

    const { getByTestId } = render(() => (
      <AbilitiesTab
        connected={true}
        state={makeState({ guard_reason: "ModalOpen" })}
        onToggleEnabled={onToggleEnabled}
        onUpdateProfile={onUpdateProfile}
        onResetProfile={onResetProfile}
      />
    ));

    expect(getByTestId("abilities-form-badge").textContent).toBe("Варфрейм");
    expect(getByTestId("abilities-suit-class").textContent).toBe("SarynPrime");
    expect(getByTestId("abilities-profile-key").textContent).toBe("warframe:saryn");
    expect(getByTestId("abilities-combat-zone-badge").textContent).toBe("Боевая зона");
    expect(getByTestId("abilities-guard-badge").textContent).toContain("ModalOpen");

    expect(getByTestId("ability-slot-1-status").textContent).toBe("Вооружён");
    expect(getByTestId("ability-slot-1-timer").textContent).toBe("2.4 с");
    expect(getByTestId("ability-slot-2-status").textContent).toBe("Память недоступна");
    expect(getByTestId("ability-slot-2-timer").textContent).toBe("—");
    expect(getByTestId("ability-slot-3-status").textContent).toBe("Управляет PolicyAdapter");
    expect(getByTestId("ability-slot-3-timer").textContent).toBe("КД 4.5 с");
    expect(getByTestId("ability-slot-4-status").textContent).toBe("Ждёт ручной каст");
    expect(getByTestId("ability-slot-4-timer").textContent).toBe("Поток");

    fireEvent.click(getByTestId("abilities-master-toggle"));
    expect(onToggleEnabled).toHaveBeenCalledWith(false);

    fireEvent.click(getByTestId("abilities-reset-profile-btn"));
    expect(onResetProfile).toHaveBeenCalledWith("warframe:saryn");
  });

  it("marks slots 3-4 as unused and disabled for Operator form", () => {
    const { getByTestId } = render(() => (
      <AbilitiesTab
        connected={true}
        state={makeState({
          form: "operator",
          suit_class: "Operator",
          active_profile_key: "operator:default",
          in_combat_zone: false,
        })}
        onToggleEnabled={vi.fn()}
        onUpdateProfile={vi.fn()}
        onResetProfile={vi.fn()}
      />
    ));

    expect(getByTestId("abilities-form-badge").textContent).toBe("Оператор");
    expect(getByTestId("abilities-combat-zone-badge").textContent).toBe("Вне боя");
    expect(getByTestId("ability-slot-3-unused").textContent).toContain("Не используется");
    expect(getByTestId("ability-slot-4-unused").textContent).toContain("Не используется");

    expect((getByTestId("ability-slot-1-mode") as HTMLSelectElement).disabled).toBe(false);
    expect((getByTestId("ability-slot-2-mode") as HTMLSelectElement).disabled).toBe(false);
    expect((getByTestId("ability-slot-3-mode") as HTMLSelectElement).disabled).toBe(true);
    expect((getByTestId("ability-slot-4-mode") as HTMLSelectElement).disabled).toBe(true);
  });

  it("emits updated AbilityProfile when editing mode, threshold, interval, gesture, hold_ms, min_energy, and auto_start", () => {
    const onUpdateProfile = vi.fn();

    const { getByTestId } = render(() => (
      <AbilitiesTab
        connected={true}
        state={makeState({ form: "necramech", active_profile_key: "necramech:voidrig" })}
        onToggleEnabled={vi.fn()}
        onUpdateProfile={onUpdateProfile}
        onResetProfile={vi.fn()}
      />
    ));

    expect(getByTestId("abilities-form-badge").textContent).toBe("Некрамех");

    // Edit slot 1 threshold (upkeep)
    fireEvent.change(getByTestId("ability-slot-1-threshold"), { target: { value: "0" } });
    expect(onUpdateProfile).toHaveBeenLastCalledWith(
      "necramech:voidrig",
      expect.objectContaining({
        slots: expect.arrayContaining([
          expect.objectContaining({ mode: { kind: "upkeep", threshold_s: 0 } }),
        ]),
      }),
    );

    // Switch slot 1 gesture to hold
    fireEvent.click(getByTestId("ability-slot-1-gesture-hold"));
    expect(onUpdateProfile).toHaveBeenLastCalledWith(
      "necramech:voidrig",
      expect.objectContaining({
        slots: expect.arrayContaining([
          expect.objectContaining({ gesture: { kind: "hold", hold_ms: 500 } }),
        ]),
      }),
    );

    // Clamp slot 2 hold_ms into 150..2000
    fireEvent.change(getByTestId("ability-slot-2-hold-ms"), { target: { value: "50" } });
    expect(onUpdateProfile.mock.lastCall?.[1].slots[1].gesture).toEqual({
      kind: "hold",
      hold_ms: 150,
    });

    // Edit slot 3 interval (clamps below 0.25 up to 0.25, matching Rust)
    fireEvent.change(getByTestId("ability-slot-3-interval"), { target: { value: "0.05" } });
    expect(onUpdateProfile.mock.lastCall?.[1].slots[2].mode).toEqual({
      kind: "periodic",
      interval_s: 0.25,
    });
    fireEvent.change(getByTestId("ability-slot-3-interval"), { target: { value: "15.5" } });
    expect(onUpdateProfile.mock.lastCall?.[1].slots[2].mode).toEqual({
      kind: "periodic",
      interval_s: 15.5,
    });

    // Edit slot 4 mode -> upkeep, min_energy, auto_start
    fireEvent.change(getByTestId("ability-slot-4-mode"), { target: { value: "upkeep" } });
    expect(onUpdateProfile.mock.lastCall?.[1].slots[3].mode).toEqual({
      kind: "upkeep",
      threshold_s: 2.0,
    });

    fireEvent.change(getByTestId("ability-slot-4-min-energy"), { target: { value: "50" } });
    expect(onUpdateProfile.mock.lastCall?.[1].slots[3].min_energy).toBe(50);

    fireEvent.click(getByTestId("ability-slot-4-auto-start"));
    expect(onUpdateProfile.mock.lastCall?.[1].slots[3].auto_start).toBe(true);
  });

  it("renders Archwing form and all remaining slot runtime status badges", () => {
    const state = makeState({
      form: "archwing",
      suit_class: "Amesha",
      active_profile_key: "archwing:amesha",
      slots: [
        { ...defaultAbilitySlotState(1), status: "disabled" },
        { ...defaultAbilitySlotState(2), status: "guard_blocked" },
        { ...defaultAbilitySlotState(3), status: "low_energy" },
        { ...defaultAbilitySlotState(4), status: "casting" },
      ],
    });

    const { getByTestId } = render(() => (
      <AbilitiesTab
        connected={true}
        state={state}
        onToggleEnabled={vi.fn()}
        onUpdateProfile={vi.fn()}
        onResetProfile={vi.fn()}
      />
    ));

    expect(getByTestId("abilities-form-badge").textContent).toBe("Арчвинг");
    expect(getByTestId("ability-slot-1-status").textContent).toBe("Выкл");
    expect(getByTestId("ability-slot-2-status").textContent).toBe("Блок гардом");
    expect(getByTestId("ability-slot-3-status").textContent).toBe("Мало энергии");
    expect(getByTestId("ability-slot-4-status").textContent).toBe("Каст");
  });
});

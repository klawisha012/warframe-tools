import { For, Match, Show, Switch, createMemo, type Component } from "solid-js";
import { HOLD_MAX_MS, HOLD_MIN_MS, PERIODIC_MIN_INTERVAL_S } from "../api";
import type {
  AbilityProfile,
  AbilityRuleMode,
  AbilitySlotRule,
  AbilitySlotTelemetry,
  AbilitySystemConfig,
  AbilitySystemStateDto,
  AvatarForm,
  CastGesture,
  SlotRuntimeStatus,
} from "../types";

export interface AbilitiesTabProps {
  connected: boolean;
  state: AbilitySystemStateDto;
  config?: AbilitySystemConfig;
  busy?: boolean;
  onToggleEnabled: (enabled: boolean) => void;
  onUpdateProfile: (profileKey: string, profile: AbilityProfile) => void;
  onResetProfile: (profileKey: string) => void;
}

const SLOT_INDICES = [0, 1, 2, 3] as const;

const AVATAR_FORM_LABELS: Record<AvatarForm, string> = {
  warframe: "Варфрейм",
  archwing: "Арчвинг",
  necramech: "Некрамех",
  operator: "Оператор",
};

type BadgeTone = "neutral" | "ok" | "accent" | "warn" | "err";

const STATUS_META: Record<SlotRuntimeStatus, { label: string; tone: BadgeTone }> = {
  disabled: { label: "Выкл", tone: "neutral" },
  mem_unavailable: { label: "Память недоступна", tone: "err" },
  waiting_for_manual_cast: { label: "Ждёт ручной каст", tone: "warn" },
  armed: { label: "Вооружён", tone: "ok" },
  policy_owned: { label: "Управляет PolicyAdapter", tone: "accent" },
  guard_blocked: { label: "Блок гардом", tone: "err" },
  low_energy: { label: "Мало энергии", tone: "warn" },
  lockout: { label: "Пауза каста", tone: "neutral" },
  casting: { label: "Каст", tone: "ok" },
};

const RULE_MODES: readonly { kind: AbilityRuleMode["kind"]; label: string }[] = [
  { kind: "off", label: "Выкл" },
  { kind: "upkeep", label: "Продление" },
  { kind: "keep_active", label: "Держать активным" },
  { kind: "periodic", label: "Интервал" },
];

function formatTelemetryTimer(telemetry: AbilitySlotTelemetry): string {
  if (telemetry.status !== "ready") return "—";
  const parts: string[] = [];
  if (telemetry.active && telemetry.remaining_s > 0) {
    parts.push(`${telemetry.remaining_s.toFixed(1)} с`);
  } else if (telemetry.active && telemetry.channeled) {
    parts.push("Поток");
  } else if (telemetry.active) {
    parts.push("Активна");
  }
  if (telemetry.cooldown_s > 0) {
    parts.push(`КД ${telemetry.cooldown_s.toFixed(1)} с`);
  }
  if (parts.length > 0) return parts.join(" · ");
  return telemetry.usable ? "Готово" : "Недоступно";
}

function defaultModeForKind(kind: AbilityRuleMode["kind"]): AbilityRuleMode {
  switch (kind) {
    case "upkeep":
      return { kind: "upkeep", threshold_s: 2.0 };
    case "keep_active":
      return { kind: "keep_active" };
    case "periodic":
      return { kind: "periodic", interval_s: 10.0 };
    default:
      return { kind: "off" };
  }
}

export const AbilitiesTab: Component<AbilitiesTabProps> = (props) => {
  const activeProfile = createMemo<AbilityProfile>(() => {
    const key = props.state.active_profile_key;
    const saved = props.config?.profiles?.[key];
    if (saved) return saved;
    return {
      slots: [
        props.state.slots[0].rule,
        props.state.slots[1].rule,
        props.state.slots[2].rule,
        props.state.slots[3].rule,
      ],
    };
  });

  const commitSlotRule = (idx: 0 | 1 | 2 | 3, nextRule: AbilitySlotRule) => {
    const current = activeProfile().slots;
    const nextSlots: AbilityProfile["slots"] = [
      idx === 0 ? nextRule : current[0],
      idx === 1 ? nextRule : current[1],
      idx === 2 ? nextRule : current[2],
      idx === 3 ? nextRule : current[3],
    ];
    props.onUpdateProfile(props.state.active_profile_key, { slots: nextSlots });
  };

  return (
    <div
      id="panel-abilities"
      role="tabpanel"
      aria-labelledby="tab-abilities"
      class="flex flex-col gap-3"
      data-testid="tab-panel-abilities"
    >
      {/* Top Status & Profile Card */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-1.5">
              <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Способности</h2>
              <span
                data-testid="abilities-form-badge"
                class="wf-well rounded px-1.5 py-0.5 text-[11px] font-medium text-[var(--wf-accent-text)]"
              >
                {AVATAR_FORM_LABELS[props.state.form]}
              </span>
              <span
                data-testid="abilities-combat-zone-badge"
                class="rounded px-1.5 py-0.5 text-[10px] font-medium"
                classList={{
                  "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]": props.state.in_combat_zone,
                  "bg-white/[0.06] text-[var(--wf-muted)]": !props.state.in_combat_zone,
                }}
              >
                {props.state.in_combat_zone ? "Боевая зона" : "Вне боя"}
              </span>
              <Show when={props.state.guard_reason}>
                {(reason) => (
                  <span
                    data-testid="abilities-guard-badge"
                    class="rounded bg-[var(--wf-err-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[#fda4af]"
                  >
                    Гард: {reason()}
                  </span>
                )}
              </Show>
            </div>
            <div class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-[var(--wf-muted)]">
              <span>
                Костюм:{" "}
                <span data-testid="abilities-suit-class" class="wf-mono text-[var(--wf-ink)]">
                  {props.state.suit_class ?? "—"}
                </span>
              </span>
              <span>
                Профиль:{" "}
                <span data-testid="abilities-profile-key" class="wf-mono text-[var(--wf-accent-text)]">
                  {props.state.active_profile_key}
                </span>
              </span>
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              data-testid="abilities-master-toggle"
              disabled={!props.connected || Boolean(props.busy)}
              aria-pressed={props.state.enabled}
              onClick={() => props.onToggleEnabled(!props.state.enabled)}
              class="wf-btn px-2.5 py-1.5 text-xs font-medium"
              classList={{ "wf-btn-ok": props.state.enabled }}
            >
              {props.state.enabled ? "Вкл" : "Выкл"}
            </button>
            <button
              type="button"
              data-testid="abilities-reset-profile-btn"
              disabled={!props.connected || Boolean(props.busy) || !props.state.active_profile_key}
              onClick={() => props.onResetProfile(props.state.active_profile_key)}
              class="wf-btn wf-btn-err px-2.5 py-1.5 text-xs font-medium"
            >
              Сбросить профиль
            </button>
          </div>
        </div>
      </section>

      {/* 4 Ability Slot Cards */}
      <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
        <For each={SLOT_INDICES}>
          {(idx) => {
            const slotNum = idx + 1;
            const slotState = () => props.state.slots[idx];
            const slotRule = () => activeProfile().slots[idx];
            const isUnusedOperatorSlot = () => props.state.form === "operator" && idx >= 2;
            const controlsDisabled = () =>
              !props.connected || Boolean(props.busy) || isUnusedOperatorSlot();
            const statusMeta = () => STATUS_META[slotState().status];
            const timerText = () => formatTelemetryTimer(slotState().telemetry);

            const updateRule = (patch: Partial<AbilitySlotRule>) => {
              commitSlotRule(idx, { ...slotRule(), ...patch });
            };

            const setGestureKind = (kind: CastGesture["kind"]) => {
              const current = slotRule().gesture;
              if (kind === "hold") {
                const holdMs = current.kind === "hold" ? current.hold_ms : 500;
                updateRule({ gesture: { kind: "hold", hold_ms: holdMs } });
              } else {
                updateRule({ gesture: { kind: "tap" } });
              }
            };

            return (
              <section
                data-testid={`ability-slot-card-${slotNum}`}
                class="wf-surface-card rounded-lg p-3 space-y-2.5"
                classList={{ "opacity-55": isUnusedOperatorSlot() }}
              >
                {/* Slot Header: Index + Status Badge + Live Countdown */}
                <div class="flex items-center justify-between gap-2">
                  <div class="flex min-w-0 items-center gap-2">
                    <span class="wf-mono flex h-5 w-5 shrink-0 items-center justify-center rounded bg-white/[0.08] text-[11px] font-semibold text-[var(--wf-ink)]">
                      {slotNum}
                    </span>
                    <Show
                      when={!isUnusedOperatorSlot()}
                      fallback={
                        <span
                          data-testid={`ability-slot-${slotNum}-unused`}
                          class="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] font-medium text-[var(--wf-subtle)]"
                        >
                          Не используется (Оператор)
                        </span>
                      }
                    >
                      <span
                        data-testid={`ability-slot-${slotNum}-status`}
                        class="truncate rounded px-1.5 py-0.5 text-[10px] font-medium"
                        classList={{
                          "bg-white/[0.06] text-[var(--wf-muted)]": statusMeta().tone === "neutral",
                          "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]": statusMeta().tone === "ok",
                          "bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]":
                            statusMeta().tone === "accent",
                          "bg-[var(--wf-warn-soft)] text-[#fcd34d]": statusMeta().tone === "warn",
                          "bg-[var(--wf-err-soft)] text-[#fda4af]": statusMeta().tone === "err",
                        }}
                      >
                        {statusMeta().label}
                      </span>
                    </Show>
                  </div>

                  <span
                    data-testid={`ability-slot-${slotNum}-timer`}
                    class="wf-mono shrink-0 text-[11px]"
                    classList={{
                      "text-[var(--wf-accent-text)]":
                        !isUnusedOperatorSlot() && slotState().telemetry.status === "ready",
                      "text-[var(--wf-subtle)]":
                        isUnusedOperatorSlot() || slotState().telemetry.status !== "ready",
                    }}
                  >
                    {isUnusedOperatorSlot() ? "—" : timerText()}
                  </span>
                </div>

                {/* Mode selector + Mode-specific timing input */}
                <div class="grid grid-cols-1 gap-2">
                  <label class="flex flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
                    <span>Режим</span>
                    <select
                      aria-label={`Слот ${slotNum}: режим`}
                      data-testid={`ability-slot-${slotNum}-mode`}
                      disabled={controlsDisabled()}
                      value={slotRule().mode.kind}
                      onChange={(e) => {
                        const nextKind = e.currentTarget.value as AbilityRuleMode["kind"];
                        updateRule({ mode: defaultModeForKind(nextKind) });
                      }}
                      class="wf-input w-full px-2 py-1.5 text-xs"
                    >
                      <For each={RULE_MODES}>
                        {(m) => <option value={m.kind}>{m.label}</option>}
                      </For>
                    </select>
                  </label>

                  <Switch>
                    <Match when={slotRule().mode.kind === "upkeep"}>
                      <label class="flex flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
                        <span>Порог продления, с</span>
                        <input
                          type="number"
                          min="0"
                          step="0.5"
                          aria-label={`Слот ${slotNum}: порог продления`}
                          data-testid={`ability-slot-${slotNum}-threshold`}
                          disabled={controlsDisabled()}
                          value={
                            slotRule().mode.kind === "upkeep"
                              ? (slotRule().mode as { kind: "upkeep"; threshold_s: number })
                                  .threshold_s
                              : 2.0
                          }
                          onChange={(e) => {
                            const parsed = Number.parseFloat(e.currentTarget.value);
                            const clamped = Number.isFinite(parsed) ? Math.max(0, parsed) : 2.0;
                            e.currentTarget.value = String(clamped);
                            updateRule({ mode: { kind: "upkeep", threshold_s: clamped } });
                          }}
                          class="wf-input wf-mono w-full px-2 py-1.5 text-xs"
                        />
                      </label>
                    </Match>
                    <Match when={slotRule().mode.kind === "periodic"}>
                      <label class="flex flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
                        <span>Интервал, с</span>
                        <input
                          type="number"
                          min={String(PERIODIC_MIN_INTERVAL_S)}
                          step="0.25"
                          aria-label={`Слот ${slotNum}: интервал`}
                          data-testid={`ability-slot-${slotNum}-interval`}
                          disabled={controlsDisabled()}
                          value={
                            slotRule().mode.kind === "periodic"
                              ? (slotRule().mode as { kind: "periodic"; interval_s: number })
                                  .interval_s
                              : 10.0
                          }
                          onChange={(e) => {
                            const parsed = Number.parseFloat(e.currentTarget.value);
                            const clamped = Number.isFinite(parsed)
                              ? Math.max(PERIODIC_MIN_INTERVAL_S, parsed)
                              : 10.0;
                            e.currentTarget.value = String(clamped);
                            updateRule({ mode: { kind: "periodic", interval_s: clamped } });
                          }}
                          class="wf-input wf-mono w-full px-2 py-1.5 text-xs"
                        />
                      </label>
                    </Match>
                  </Switch>
                </div>

                {/* Gesture Tap / Hold (+ hold_ms) */}
                <div class="space-y-1.5">
                  <div class="text-[11px] text-[var(--wf-muted)]">Жест</div>
                  <div class="wf-well grid grid-cols-2 gap-1 rounded-lg p-1">
                    <button
                      type="button"
                      data-testid={`ability-slot-${slotNum}-gesture-tap`}
                      disabled={controlsDisabled()}
                      aria-pressed={slotRule().gesture.kind === "tap"}
                      onClick={() => setGestureKind("tap")}
                      class="wf-btn py-1 text-[11px] font-medium"
                      classList={{
                        "wf-btn-accent": slotRule().gesture.kind === "tap",
                        "border-transparent bg-transparent": slotRule().gesture.kind !== "tap",
                      }}
                    >
                      Нажатие
                    </button>
                    <button
                      type="button"
                      data-testid={`ability-slot-${slotNum}-gesture-hold`}
                      disabled={controlsDisabled()}
                      aria-pressed={slotRule().gesture.kind === "hold"}
                      onClick={() => setGestureKind("hold")}
                      class="wf-btn py-1 text-[11px] font-medium"
                      classList={{
                        "wf-btn-accent": slotRule().gesture.kind === "hold",
                        "border-transparent bg-transparent": slotRule().gesture.kind !== "hold",
                      }}
                    >
                      Удержание
                    </button>
                  </div>

                  <Show when={slotRule().gesture.kind === "hold"}>
                    <label class="flex flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
                      <span>Длительность удержания, мс (150–2000)</span>
                      <input
                        type="number"
                        min={String(HOLD_MIN_MS)}
                        max={String(HOLD_MAX_MS)}
                        step="50"
                        aria-label={`Слот ${slotNum}: удержание в миллисекундах`}
                        data-testid={`ability-slot-${slotNum}-hold-ms`}
                        disabled={controlsDisabled()}
                        value={
                          slotRule().gesture.kind === "hold"
                            ? (slotRule().gesture as { kind: "hold"; hold_ms: number }).hold_ms
                            : 500
                        }
                        onChange={(e) => {
                          const parsed = Number.parseInt(e.currentTarget.value, 10);
                          const clamped = Number.isFinite(parsed)
                            ? Math.min(HOLD_MAX_MS, Math.max(HOLD_MIN_MS, parsed))
                            : 500;
                          e.currentTarget.value = String(clamped);
                          updateRule({ gesture: { kind: "hold", hold_ms: clamped } });
                        }}
                        class="wf-input wf-mono w-full px-2 py-1.5 text-xs"
                      />
                    </label>
                  </Show>
                </div>

                {/* Min Energy + Auto-Start */}
                <div class="flex items-end justify-between gap-2 pt-0.5">
                  <label class="flex flex-1 flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
                    <span>Мин. энергия</span>
                    <input
                      type="number"
                      min="0"
                      step="5"
                      aria-label={`Слот ${slotNum}: минимальная энергия`}
                      data-testid={`ability-slot-${slotNum}-min-energy`}
                      disabled={controlsDisabled()}
                      value={slotRule().min_energy}
                      onChange={(e) => {
                        const parsed = Number.parseFloat(e.currentTarget.value);
                        const clamped = Number.isFinite(parsed) ? Math.max(0, parsed) : 25;
                        e.currentTarget.value = String(clamped);
                        updateRule({ min_energy: clamped });
                      }}
                      class="wf-input wf-mono w-full px-2 py-1.5 text-xs"
                    />
                  </label>

                  <label
                    class="wf-well flex h-[30px] shrink-0 items-center gap-1.5 rounded-md px-2 text-[11px] text-[var(--wf-ink)]"
                    classList={{
                      "cursor-pointer hover:bg-[var(--wf-surface-hi)]": !controlsDisabled(),
                      "cursor-not-allowed opacity-60": controlsDisabled(),
                    }}
                  >
                    <input
                      type="checkbox"
                      data-testid={`ability-slot-${slotNum}-auto-start`}
                      disabled={controlsDisabled()}
                      checked={slotRule().auto_start}
                      onChange={(e) => updateRule({ auto_start: e.currentTarget.checked })}
                      class="wf-checkbox h-3.5 w-3.5"
                    />
                    <span>Автозапуск</span>
                  </label>
                </div>
              </section>
            );
          }}
        </For>
      </div>
    </div>
  );
};

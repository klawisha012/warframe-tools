import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  type Component,
} from "solid-js";
import {
  SUPPORTED_FRAMES,
  type CtrlPayload,
  type EndlessVoteMode,
  type EspConfig,
  type EspConfigPatch,
  type FrameSourceTuneValue,
  type KeybindsConfig,
  type KeybindsPatch,
  type ObjectsResponse,
  type OverlaySnapshot,
  type RouteResponse,
  type SupportedFrame,
  type TunePatch,
  type TuneState,
  frameToToggleField,
  frameToTuneKey,
  resolveFrameSource,
} from "../types";
import {
  CloseIcon,
  CrosshairIcon,
  FlameIcon,
  PauseIcon,
  PlayIcon,
  RefreshIcon,
  SearchIcon,
  StopIcon,
} from "./Icons";

const OBJECT_CATEGORIES = [
  { id: "all", label: "Все" },
  { id: "enemies", label: "Враги" },
  { id: "objectives", label: "Цели" },
  { id: "exit_pad", label: "Выход" },
  { id: "containers", label: "Контейнеры" },
  { id: "caches", label: "Тайники" },
  { id: "reputation", label: "Репутация" },
  { id: "terminals", label: "Терминалы" },
] as const;

export interface LocomotionTabProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
  tune: TuneState;
  onTune: (patch: TunePatch) => void;
}

export const LocomotionTab: Component<LocomotionTabProps> = (props) => {
  const sourceInfo = createMemo(() =>
    resolveFrameSource(props.snapshot.locomotion.policy.frame_source),
  );

  const selectFrameSourceMode = (mode: "auto" | "manual" | "abilities_off") => {
    const value: FrameSourceTuneValue =
      mode === "manual" ? frameToToggleField(sourceInfo().manualFrame) : mode;
    props.onTune({ frame_source: value });
  };

  const selectManualFrame = (frame: SupportedFrame) => {
    props.onTune({ frame_source: frameToToggleField(frame) });
  };

  const toggleFrameAbility = (frame: SupportedFrame, enabled: boolean) => {
    const key = frameToTuneKey(frame);
    props.onTune({ [key]: enabled });
  };

  return (
    <div
      id="panel-locomotion"
      role="tabpanel"
      aria-labelledby="tab-locomotion"
      class="flex flex-col gap-3"
      data-testid="tab-panel-locomotion"
    >
      <section class="wf-surface-card rounded-lg p-3">
        <div class="mb-2 flex items-center justify-between">
          <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Способы передвижения</h2>
          <span class="wf-mono text-[11px] text-[var(--wf-subtle)]">
            {props.snapshot.locomotion.active_family}
          </span>
        </div>

        <div class="flex flex-col gap-1">
          <label class="flex cursor-not-allowed items-center justify-between rounded-md px-2 py-1.5 text-[var(--wf-muted)]">
            <span class="flex items-center gap-2">
              <input
                type="checkbox"
                data-testid="toggle-warframe-parkour"
                checked={true}
                disabled={true}
                class="wf-checkbox h-3.5 w-3.5"
              />
              <span>Варфрейм (паркур)</span>
            </span>
            <span class="wf-well rounded px-1.5 py-0.5 text-[11px] text-[var(--wf-subtle)]">
              базовый фоллбэк
            </span>
          </label>

          <label
            class="flex items-center justify-between rounded-md px-2 py-1.5"
            classList={{
              "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
              "cursor-not-allowed opacity-60": !props.connected,
            }}
          >
            <span class="flex items-center gap-2">
              <input
                type="checkbox"
                data-testid="toggle-operator"
                disabled={!props.connected}
                checked={props.snapshot.locomotion.policy.allow_operator}
                onChange={(e) => props.onTune({ allow_operator: e.currentTarget.checked })}
                class="wf-checkbox h-3.5 w-3.5"
              />
              <span>Оператор (Void Sling)</span>
            </span>
            <span class="text-[11px] text-[var(--wf-subtle)]">выкл. по умолч.</span>
          </label>

          <label
            class="flex items-center justify-between rounded-md px-2 py-1.5"
            classList={{
              "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
              "cursor-not-allowed opacity-60": !props.connected,
            }}
          >
            <span class="flex items-center gap-2">
              <input
                type="checkbox"
                data-testid="toggle-archwing"
                disabled={!props.connected}
                checked={props.snapshot.locomotion.policy.allow_archwing}
                onChange={(e) => props.onTune({ allow_archwing: e.currentTarget.checked })}
                class="wf-checkbox h-3.5 w-3.5"
              />
              <span>Арчвинг</span>
            </span>
          </label>

          <label
            class="flex items-center justify-between rounded-md px-2 py-1.5"
            classList={{
              "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
              "cursor-not-allowed opacity-60": !props.connected,
            }}
          >
            <span class="flex items-center gap-2">
              <input
                type="checkbox"
                data-testid="toggle-kdrive"
                disabled={!props.connected}
                checked={props.snapshot.locomotion.policy.allow_kdrive}
                onChange={(e) => props.onTune({ allow_kdrive: e.currentTarget.checked })}
                class="wf-checkbox h-3.5 w-3.5"
              />
              <span>K-Drive</span>
            </span>
          </label>

          <label
            class="flex items-center justify-between rounded-md px-2 py-1.5"
            classList={{
              "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
              "cursor-not-allowed opacity-60": !props.connected,
            }}
          >
            <span class="flex items-center gap-2">
              <input
                type="checkbox"
                data-testid="toggle-auto-capabilities"
                disabled={!props.connected}
                checked={props.tune.auto_capabilities}
                onChange={(e) => props.onTune({ auto_capabilities: e.currentTarget.checked })}
                class="wf-checkbox h-3.5 w-3.5"
              />
              <span>Авто-определение возможностей</span>
            </span>
          </label>
        </div>
      </section>

      <section class="wf-surface-card rounded-lg p-3">
        <div class="mb-2 flex items-center justify-between">
          <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Варфреймы и способности</h2>
          <span class="wf-mono text-[11px] text-[var(--wf-accent-text)]">
            {props.snapshot.locomotion.effective_frame}
          </span>
        </div>

        <div class="wf-well mb-2.5 grid grid-cols-3 gap-1 rounded-lg p-1">
          <button
            type="button"
            data-testid="frame-source-auto"
            disabled={!props.connected}
            aria-pressed={sourceInfo().kind === "auto"}
            onClick={() => selectFrameSourceMode("auto")}
            class="wf-btn py-1.5 text-xs font-medium"
            classList={{
              "wf-btn-accent": sourceInfo().kind === "auto",
              "border-transparent bg-transparent": sourceInfo().kind !== "auto",
            }}
          >
            Авто
          </button>
          <button
            type="button"
            data-testid="frame-source-manual"
            disabled={!props.connected}
            aria-pressed={sourceInfo().kind === "manual"}
            onClick={() => selectFrameSourceMode("manual")}
            class="wf-btn py-1.5 text-xs font-medium"
            classList={{
              "wf-btn-accent": sourceInfo().kind === "manual",
              "border-transparent bg-transparent": sourceInfo().kind !== "manual",
            }}
          >
            Ручной
          </button>
          <button
            type="button"
            data-testid="frame-source-off"
            disabled={!props.connected}
            aria-pressed={sourceInfo().kind === "abilities_off"}
            onClick={() => selectFrameSourceMode("abilities_off")}
            class="wf-btn py-1.5 text-xs font-medium"
            classList={{
              "wf-btn-err": sourceInfo().kind === "abilities_off",
              "border-transparent bg-transparent": sourceInfo().kind !== "abilities_off",
            }}
          >
            Без спос.
          </button>
        </div>

        <Show when={sourceInfo().kind === "manual"}>
          <div class="mb-2.5">
            <select
              aria-label="Выбор варфрейма"
              data-testid="manual-frame-select"
              disabled={!props.connected}
              value={sourceInfo().manualFrame}
              onChange={(e) => selectManualFrame(e.currentTarget.value as SupportedFrame)}
              class="wf-input w-full px-2.5 py-1.5 text-xs"
            >
              <For each={SUPPORTED_FRAMES}>
                {(frame) => <option value={frame}>{frame}</option>}
              </For>
            </select>
          </div>
        </Show>

        <div class="grid grid-cols-2 gap-1.5">
          <For each={SUPPORTED_FRAMES}>
            {(frame) => {
              const field = frameToToggleField(frame);
              return (
                <label
                  class="wf-well flex items-center gap-2 rounded-md px-2.5 py-1.5"
                  classList={{
                    "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
                    "cursor-not-allowed opacity-60": !props.connected,
                  }}
                >
                  <input
                    type="checkbox"
                    data-testid={`toggle-frame-${field}`}
                    disabled={!props.connected}
                    checked={props.snapshot.locomotion.policy.frames[field]}
                    onChange={(e) => toggleFrameAbility(frame, e.currentTarget.checked)}
                    class="wf-checkbox h-3.5 w-3.5"
                  />
                  <span class="text-xs text-[var(--wf-ink)]">{frame}</span>
                </label>
              );
            }}
          </For>
        </div>
      </section>
    </div>
  );
};

const ENDLESS_VOTE_MODES: readonly { id: EndlessVoteMode; label: string }[] = [
  { id: "off", label: "Выкл" },
  { id: "continue", label: "Битва" },
  { id: "extract", label: "Эвакуация" },
];

export interface AutorunTabProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
  tune: TuneState;
  autopilotHotkey?: string;
  routeAudit: RouteResponse | null;
  auditingRoute: boolean;
  onCtrl: (payload: CtrlPayload) => void;
  onTune: (patch: TunePatch) => void;
  onAuditRoute: () => void;
  onCancel: () => void;
}

export const AutorunTab: Component<AutorunTabProps> = (props) => {
  const walkLabel = () => {
    const base = props.snapshot.walkOn ? "Пауза" : "Старт";
    const key = props.autopilotHotkey?.trim();
    return key ? `${base} (${key})` : base;
  };

  return (
    <div
      id="panel-autorun"
      role="tabpanel"
      aria-labelledby="tab-autorun"
      class="flex flex-col gap-3"
      data-testid="tab-panel-autorun"
    >
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <button
          type="button"
          data-testid="autorun-walk-btn"
          disabled={!props.connected}
          aria-pressed={props.snapshot.walkOn}
          onClick={() => props.onCtrl({ walk: !props.snapshot.walkOn })}
          class="wf-btn w-full px-3 py-2 text-xs font-semibold"
          classList={{
            "wf-btn-ok": props.snapshot.walkOn,
            "text-[var(--wf-ink)]": !props.snapshot.walkOn,
          }}
        >
          <Show when={props.snapshot.walkOn} fallback={<PlayIcon />}>
            <PauseIcon />
          </Show>
          {walkLabel()}
        </button>

        <div class="flex items-center justify-between gap-2">
          <div>
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">MissionDirector</h2>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              <Show
                when={props.snapshot.directorEnabled}
                fallback="Выключен: автоход идёт только по HUD-маркеру без целей миссии и модалок"
              >
                Автомат фаз, целей миссии, взлома, модалок и эвакуации
              </Show>
            </p>
          </div>
          <button
            type="button"
            data-testid="toggle-director-btn"
            disabled={!props.connected}
            aria-pressed={props.snapshot.directorEnabled}
            onClick={() =>
              props.onCtrl({ scenario: props.snapshot.directorEnabled ? "off" : "on" })
            }
            class="wf-btn px-2.5 py-1.5 text-xs font-medium"
            classList={{ "wf-btn-accent": props.snapshot.directorEnabled }}
          >
            {props.snapshot.directorEnabled ? "MissionDirector" : "Выкл"}
          </button>
        </div>

        <div class="grid grid-cols-2 gap-2">
          <label class="flex flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
            <span>Целевые ротации (1–20)</span>
            <input
              type="number"
              min="1"
              max="20"
              disabled={!props.connected}
              data-testid="input-target-rotations"
              value={props.tune.target_rotations}
              onChange={(e) => {
                const n = Number.parseInt(e.currentTarget.value, 10);
                const next = Number.isFinite(n)
                  ? Math.max(1, Math.min(20, n))
                  : props.tune.target_rotations;
                e.currentTarget.value = String(next);
                if (Number.isFinite(n)) {
                  props.onTune({ target_rotations: next });
                }
              }}
              class="wf-input wf-mono px-2.5 py-1.5 text-xs"
            />
          </label>
          <label class="flex flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
            <span>Уровень заказа (1–5)</span>
            <input
              type="number"
              min="1"
              max="5"
              disabled={!props.connected}
              data-testid="input-bounty-tier"
              value={props.tune.bounty_tier}
              onChange={(e) => {
                const n = Number.parseInt(e.currentTarget.value, 10);
                const next = Number.isFinite(n)
                  ? Math.max(1, Math.min(5, n))
                  : props.tune.bounty_tier;
                e.currentTarget.value = String(next);
                if (Number.isFinite(n)) {
                  props.onTune({ bounty_tier: next });
                }
              }}
              class="wf-input wf-mono px-2.5 py-1.5 text-xs"
            />
          </label>
        </div>

        <div class="flex flex-col gap-1 pt-0.5">
          <label
            class="flex items-center justify-between rounded-md px-2 py-1"
            classList={{
              "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
              "cursor-not-allowed opacity-60": !props.connected,
            }}
          >
            <span>Автоприём заказов в хабе</span>
            <input
              type="checkbox"
              disabled={!props.connected}
              data-testid="toggle-auto-hub-bounty"
              checked={props.tune.auto_accept_hub_bounty}
              onChange={(e) =>
                props.onTune({ auto_accept_hub_bounty: e.currentTarget.checked })
              }
              class="wf-checkbox h-3.5 w-3.5"
            />
          </label>
          <label
            class="flex items-center justify-between rounded-md px-2 py-1"
            classList={{
              "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
              "cursor-not-allowed opacity-60": !props.connected,
            }}
          >
            <span>Повторять заказы автоматически</span>
            <input
              type="checkbox"
              disabled={!props.connected}
              data-testid="toggle-bounty-repeat"
              checked={props.tune.bounty_repeat}
              onChange={(e) => props.onTune({ bounty_repeat: e.currentTarget.checked })}
              class="wf-checkbox h-3.5 w-3.5"
            />
          </label>
        </div>
      </section>

      <section
        class="wf-surface-card rounded-lg p-3 space-y-2.5"
        data-testid="endless-vote-section"
      >
        <div class="flex items-center justify-between gap-2">
          <div>
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">
              Автовыбор: Эвакуация / Битва
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              Работает на экране «Сделайте выбор» в т.ч. без автохода
            </p>
          </div>
          <span
            data-testid="endless-wave-badge"
            class="wf-well wf-mono rounded px-2 py-0.5 text-[10px]"
            classList={{
              "text-[var(--wf-ok-text)]": props.snapshot.endlessPromptOpen,
              "text-[var(--wf-subtle)]": !props.snapshot.endlessPromptOpen,
            }}
          >
            {props.snapshot.endlessPromptOpen
              ? `Выбор · волна ${props.snapshot.completedWaves}`
              : `Волна ${props.snapshot.completedWaves}`}
          </span>
        </div>

        <div class="wf-well grid grid-cols-3 gap-1 rounded-lg p-1">
          <For each={ENDLESS_VOTE_MODES}>
            {(m) => (
              <button
                type="button"
                data-testid={`endless-vote-mode-${m.id}`}
                disabled={!props.connected}
                aria-pressed={props.tune.endless_vote_mode === m.id}
                onClick={() => props.onTune({ endless_vote_mode: m.id })}
                class="wf-btn py-1.5 text-xs font-medium"
                classList={{
                  "wf-btn-ok": props.tune.endless_vote_mode === m.id && m.id === "continue",
                  "wf-btn-accent": props.tune.endless_vote_mode === m.id && m.id !== "continue",
                  "border-transparent bg-transparent": props.tune.endless_vote_mode !== m.id,
                }}
              >
                {m.label}
              </button>
            )}
          </For>
        </div>

        <Show when={props.tune.endless_vote_mode === "extract"}>
          <label class="flex flex-col gap-1 text-[11px] text-[var(--wf-muted)]">
            <span>Минимум волн до эвакуации (1–200)</span>
            <input
              type="number"
              min="1"
              max="200"
              disabled={!props.connected}
              data-testid="input-endless-min-waves"
              value={props.tune.endless_min_waves}
              onChange={(e) => {
                const n = Number.parseInt(e.currentTarget.value, 10);
                const next = Number.isFinite(n)
                  ? Math.max(1, Math.min(200, n))
                  : props.tune.endless_min_waves;
                e.currentTarget.value = String(next);
                if (Number.isFinite(n)) {
                  props.onTune({ endless_min_waves: next });
                }
              }}
              class="wf-input wf-mono px-2.5 py-1.5 text-xs"
            />
          </label>
          <p class="text-[11px] leading-relaxed text-[var(--wf-muted)]">
            Пока волн меньше {props.tune.endless_min_waves} — выбирает «Битва», затем
            автоматически нажимает «Эвакуироваться».
          </p>
        </Show>
        <Show when={props.tune.endless_vote_mode === "continue"}>
          <p class="text-[11px] leading-relaxed text-[var(--wf-muted)]">
            На каждом экране выбора автоматически нажимает «Битва» для дальнейшего прохождения.
          </p>
        </Show>
      </section>

      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex items-center justify-between">
          <h2 class="text-xs font-semibold text-[var(--wf-ink)]">3D маршрут и зазоры</h2>
          <button
            type="button"
            data-testid="route-audit-btn"
            disabled={!props.connected || props.auditingRoute}
            onClick={() => props.onAuditRoute()}
            class="wf-btn px-2 py-1 text-[11px] font-medium"
          >
            <RefreshIcon
              class={props.auditingRoute ? "h-3 w-3 motion-safe:animate-spin" : "h-3 w-3"}
            />
            {props.auditingRoute ? "Аудит..." : "Аудит"}
          </button>
        </div>

        <div class="grid grid-cols-2 gap-1.5 text-xs">
          <div class="wf-well rounded-md px-2.5 py-1.5">
            <div class="text-[11px] text-[var(--wf-subtle)]">Точки / дистанция</div>
            <div class="wf-mono mt-0.5 font-medium text-[var(--wf-ink)]">
              {props.snapshot.route.stops} · {props.snapshot.route.total_m.toFixed(0)} м
            </div>
          </div>
          <div class="wf-well rounded-md px-2.5 py-1.5">
            <div class="text-[11px] text-[var(--wf-subtle)]">До цели / dY</div>
            <div class="wf-mono mt-0.5 font-medium text-[var(--wf-accent-text)]">
              {props.snapshot.stopDist.toFixed(1)} м ({props.snapshot.stopDy >= 0 ? "+" : ""}
              {props.snapshot.stopDy.toFixed(1)})
            </div>
          </div>
          <div class="wf-well rounded-md px-2.5 py-1.5">
            <div class="text-[11px] text-[var(--wf-subtle)]">Wall clips / прыжки</div>
            <div
              class="wf-mono mt-0.5 font-medium"
              classList={{
                "text-[var(--wf-ok)]": props.snapshot.route.wall_clips === 0,
                "text-[var(--wf-err)]": props.snapshot.route.wall_clips > 0,
              }}
            >
              {props.snapshot.route.wall_clips} clips · {props.snapshot.route.jumps} jmp
            </div>
          </div>
          <div class="wf-well rounded-md px-2.5 py-1.5">
            <div class="text-[11px] text-[var(--wf-subtle)]">Режим / ребилд</div>
            <div class="wf-mono mt-0.5 truncate font-medium text-[var(--wf-ink)]">
              {props.snapshot.route.rebuild_reason || props.snapshot.route.mode}
            </div>
          </div>
        </div>

        <Show when={props.routeAudit?.audit}>
          {(audit) => (
            <div
              data-testid="route-audit-result"
              class="flex items-center justify-between rounded-md border border-[var(--wf-border-accent)] bg-[var(--wf-accent-soft)] px-2.5 py-1.5 text-[11px] text-[var(--wf-accent-text)]"
            >
              <span>Сегментов: {audit().checked_segments}</span>
              <span class="wf-mono">
                min {audit().min_clearance_m?.toFixed(2) ?? "—"} м · clips{" "}
                {audit().wall_clips.length}
              </span>
            </div>
          )}
        </Show>

        <button
          type="button"
          data-testid="ctrl-cancel-btn"
          disabled={!props.connected}
          onClick={() => props.onCancel()}
          class="wf-btn wf-btn-err w-full py-2 text-xs font-semibold"
        >
          <StopIcon />
          Экстренная остановка (/cancel)
        </button>
      </section>
    </div>
  );
};

export interface CombatTabProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
  tune: TuneState;
  onCtrl: (payload: CtrlPayload) => void;
  onTune: (patch: TunePatch) => void;
}

function aimSmoothnessLabel(smoothness: number): string {
  const pct = Math.round(Math.min(1, Math.max(0, smoothness)) * 100);
  if (pct <= 1) return "Моментальная";
  if (pct <= 25) return "Быстрая";
  if (pct <= 60) return "Средняя";
  if (pct <= 85) return "Плавная";
  return "Очень плавная";
}

export const CombatTab: Component<CombatTabProps> = (props) => {
  const smoothnessPct = () =>
    Math.round(Math.min(1, Math.max(0, props.snapshot.aimSmoothness)) * 100);
  const fovDeg = () => Math.round(Math.min(360, Math.max(0, props.snapshot.aimFovDeg)));
  const combatRangeM = () => Math.round(Math.min(500, Math.max(0, props.snapshot.combatRangeM)));
  const abcurves = () => props.snapshot.abcurves;
  const abTimeScale = () => Math.min(3, Math.max(0.25, abcurves().time_scale));
  const abReanchorMs = () => Math.round(Math.min(2000, Math.max(50, abcurves().reanchor_ms)));

  const commitAbSeed = (field: "abcurves_seed" | "abcurves_renderer_seed", raw: string, fallback: number) => {
    const parsed = Number.parseInt(raw, 10);
    if (!Number.isFinite(parsed) || parsed < 0) return;
    const clamped = Math.min(Number.MAX_SAFE_INTEGER, Math.max(0, parsed));
    if (clamped !== fallback) {
      props.onCtrl({ [field]: clamped });
    }
  };

  const commitAbRadPerCount = (raw: string) => {
    const parsed = Number.parseFloat(raw);
    if (!Number.isFinite(parsed) || parsed <= 0) {
      props.onCtrl({ abcurves_rad_per_count: 0 });
      return;
    }
    const clamped = Math.min(0.02, Math.max(0.00005, parsed));
    props.onCtrl({ abcurves_rad_per_count: Number(clamped.toFixed(6)) });
  };

  return (
    <div
      id="panel-combat"
      role="tabpanel"
      aria-labelledby="tab-combat"
      class="flex flex-col gap-3"
      data-testid="tab-panel-combat"
    >
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex items-center justify-between">
          <div>
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Наведение и стрельба</h2>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              Автонаведение и автострельба работают независимо, в том числе без автопередвижения
            </p>
          </div>
          <span class="wf-mono shrink-0 text-[11px] text-[var(--wf-muted)]">
            врагов: {props.snapshot.counts.enemies}
          </span>
        </div>

        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
          <button
            type="button"
            data-testid="combat-autoaim-toggle"
            disabled={!props.connected}
            aria-pressed={props.snapshot.autoAimOn}
            onClick={() => props.onCtrl({ auto_aim: !props.snapshot.autoAimOn })}
            class="wf-btn py-2 text-xs font-medium"
            classList={{ "wf-btn-accent": props.snapshot.autoAimOn }}
          >
            <CrosshairIcon />
            Автонаведение: {props.snapshot.autoAimOn ? "Вкл" : "Выкл"}
          </button>
          <button
            type="button"
            data-testid="combat-autofire-toggle"
            disabled={!props.connected}
            aria-pressed={props.snapshot.autofireOn}
            onClick={() => props.onCtrl({ autofire: !props.snapshot.autofireOn })}
            class="wf-btn py-2 text-xs font-medium"
            classList={{ "wf-btn-warn": props.snapshot.autofireOn }}
          >
            <FlameIcon />
            Автострельба: {props.snapshot.autofireOn ? "Вкл" : "Выкл"}
          </button>
        </div>

        <div
          class="rounded-md px-2 py-1.5 space-y-1"
          classList={{ "opacity-50": abcurves().enabled }}
        >
          <div class="flex items-center justify-between text-[11px]">
            <span>Плавность наводки</span>
            <span class="wf-mono text-[var(--wf-accent)]" data-testid="aim-smoothness-label">
              {abcurves().enabled
                ? "ABCurves активен"
                : `${aimSmoothnessLabel(props.snapshot.aimSmoothness)} (${smoothnessPct()}%)`}
            </span>
          </div>
          <input
            type="range"
            min="0"
            max="100"
            step="5"
            disabled={!props.connected || abcurves().enabled}
            data-testid="slider-aim-smoothness"
            value={smoothnessPct()}
            onInput={(e) =>
              props.onCtrl({
                aim_smoothness: Number(e.currentTarget.value) / 100,
              })
            }
            class="w-full accent-[var(--wf-accent)]"
          />
          <div class="flex justify-between text-[10px] text-[var(--wf-muted)]">
            <span>Моментальная</span>
            <span>Средняя</span>
            <span>Очень плавная</span>
          </div>
        </div>

        <div class="rounded-md px-2 py-1.5 space-y-1">
          <div class="flex items-center justify-between text-[11px]">
            <span>FOV наводки</span>
            <span class="wf-mono text-[var(--wf-accent)]" data-testid="aim-fov-label">
              {fovDeg() >= 360 ? "360° (вокруг)" : `${fovDeg()}°`}
            </span>
          </div>
          <input
            type="range"
            min="0"
            max="360"
            step="5"
            disabled={!props.connected}
            data-testid="slider-aim-fov"
            value={fovDeg()}
            onInput={(e) =>
              props.onCtrl({
                aim_fov_deg: Number(e.currentTarget.value),
              })
            }
            class="w-full accent-[var(--wf-accent)]"
          />
          <div class="flex justify-between text-[10px] text-[var(--wf-muted)]">
            <span>0°</span>
            <span>180°</span>
            <span>360°</span>
          </div>
        </div>

        <div class="rounded-md px-2 py-1.5 space-y-1">
          <div class="flex items-center justify-between text-[11px]">
            <span>Дальность боя</span>
            <span class="wf-mono text-[var(--wf-accent)]" data-testid="combat-range-label">
              {combatRangeM()} м
            </span>
          </div>
          <input
            type="range"
            min="0"
            max="500"
            step="5"
            disabled={!props.connected}
            data-testid="slider-combat-range"
            value={combatRangeM()}
            onInput={(e) =>
              props.onCtrl({
                combat_range_m: Number(e.currentTarget.value),
              })
            }
            class="w-full accent-[var(--wf-accent)]"
          />
          <div class="flex justify-between text-[10px] text-[var(--wf-muted)]">
            <span>0 м</span>
            <span>250 м</span>
            <span>500 м</span>
          </div>
        </div>

        <label
          class="flex items-center justify-between rounded-md px-2 py-1.5"
          classList={{
            "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
            "cursor-not-allowed opacity-60": !props.connected,
          }}
        >
          <span>Только видимые (наводиться и стрелять без прострела стен)</span>
          <input
            type="checkbox"
            disabled={!props.connected}
            data-testid="toggle-visible-only"
            checked={props.snapshot.visibleOnly}
            onChange={(e) => props.onCtrl({ visible_only: e.currentTarget.checked })}
            class="wf-checkbox h-3.5 w-3.5"
          />
        </label>

        <label
          class="flex items-center justify-between rounded-md px-2 py-1.5"
          classList={{
            "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
            "cursor-not-allowed opacity-60": !props.connected,
          }}
        >
          <span>Наводиться только на слабые места (макс. множитель урона)</span>
          <input
            type="checkbox"
            disabled={!props.connected}
            data-testid="toggle-weakpoint-only"
            checked={props.snapshot.weakpointOnly}
            onChange={(e) => props.onCtrl({ weakpoint_only: e.currentTarget.checked })}
            class="wf-checkbox h-3.5 w-3.5"
          />
        </label>

        <label
          class="flex items-center justify-between rounded-md px-2 py-1.5"
          classList={{
            "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
            "cursor-not-allowed opacity-60": !props.connected,
          }}
        >
          <span>Авто-Инкарнон при полном заряде</span>
          <input
            type="checkbox"
            disabled={!props.connected}
            data-testid="toggle-auto-incarnon"
            checked={props.snapshot.autoIncarnon}
            onChange={(e) => props.onCtrl({ auto_incarnon: e.currentTarget.checked })}
            class="wf-checkbox h-3.5 w-3.5"
          />
        </label>

        <label
          class="flex items-center justify-between rounded-md px-2 py-1.5"
          classList={{
            "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
            "cursor-not-allowed opacity-60": !props.connected,
          }}
        >
          <span>Прицеливание при стрельбе (ПКМ / зум для модов)</span>
          <input
            type="checkbox"
            disabled={!props.connected}
            data-testid="toggle-auto-ads"
            checked={props.snapshot.autoAds}
            onChange={(e) => props.onCtrl({ auto_ads: e.currentTarget.checked })}
            class="wf-checkbox h-3.5 w-3.5"
          />
        </label>

        <label
          class="flex items-center justify-between rounded-md px-2 py-1.5"
          classList={{
            "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
            "cursor-not-allowed opacity-60": !props.connected,
          }}
        >
          <span>Разрешить Melee Slam в паркуре</span>
          <input
            type="checkbox"
            disabled={!props.connected}
            data-testid="toggle-melee-slam"
            checked={props.tune.allow_melee_slam}
            onChange={(e) => props.onTune({ allow_melee_slam: e.currentTarget.checked })}
            class="wf-checkbox h-3.5 w-3.5"
          />
        </label>
      </section>

      <section class="wf-surface-card rounded-lg p-3 space-y-2.5" data-testid="combat-abcurves-section">
        <label
          class="flex items-center justify-between gap-2 rounded-md px-1 py-0.5"
          classList={{
            "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
            "cursor-not-allowed opacity-60": !props.connected,
          }}
        >
          <div>
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">
              ABCurves — человеческое наведение
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              Нейросетевой Continuous Planner (ProDMP) + C99 Renderer 1 кГц вместо S-кривой
            </p>
          </div>
          <input
            type="checkbox"
            disabled={!props.connected}
            data-testid="toggle-abcurves-aim"
            checked={abcurves().enabled}
            onChange={(e) => props.onCtrl({ abcurves_aim: e.currentTarget.checked })}
            class="wf-checkbox h-4 w-4 shrink-0"
          />
        </label>

        <Show when={abcurves().enabled}>
          <div class="space-y-2.5 border-t border-[var(--wf-border)] pt-2.5">
            <label
              class="flex items-center justify-between rounded-md px-2 py-1.5 text-xs"
              classList={{
                "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
                "cursor-not-allowed opacity-60": !props.connected,
              }}
            >
              <span>C99 Renderer (микро-текстура мыши Global H80)</span>
              <input
                type="checkbox"
                disabled={!props.connected}
                data-testid="toggle-abcurves-renderer"
                checked={abcurves().renderer}
                onChange={(e) => props.onCtrl({ abcurves_renderer: e.currentTarget.checked })}
                class="wf-checkbox h-3.5 w-3.5"
              />
            </label>

            <label
              class="flex items-center justify-between rounded-md px-2 py-1.5 text-xs"
              classList={{
                "cursor-pointer hover:bg-[var(--wf-surface-hi)]": props.connected,
                "cursor-not-allowed opacity-60": !props.connected,
              }}
            >
              <span>Human Start (продолжение движения камеры, фильтр W5)</span>
              <input
                type="checkbox"
                disabled={!props.connected}
                data-testid="toggle-abcurves-human-start"
                checked={abcurves().human_start}
                onChange={(e) => props.onCtrl({ abcurves_human_start: e.currentTarget.checked })}
                class="wf-checkbox h-3.5 w-3.5"
              />
            </label>

            <div class="rounded-md px-2 py-1.5 space-y-1">
              <div class="flex items-center justify-between text-[11px]">
                <span>Скорость потока ABCurves (1 кГц)</span>
                <span class="wf-mono text-[var(--wf-accent)]" data-testid="abcurves-time-scale-label">
                  {abTimeScale().toFixed(2)}×
                </span>
              </div>
              <input
                type="range"
                min="0.25"
                max="3"
                step="0.05"
                disabled={!props.connected}
                data-testid="slider-abcurves-time-scale"
                value={abTimeScale()}
                onInput={(e) =>
                  props.onCtrl({
                    abcurves_time_scale: Number(e.currentTarget.value),
                  })
                }
                class="w-full accent-[var(--wf-accent)]"
              />
              <div class="flex justify-between text-[10px] text-[var(--wf-muted)]">
                <span>0.25× (медленнее)</span>
                <span>1.0× (человек)</span>
                <span>3.0× (быстрее)</span>
              </div>
            </div>

            <div class="rounded-md px-2 py-1.5 space-y-1">
              <div class="flex items-center justify-between text-[11px]">
                <span>Сброс потока при паузе цели</span>
                <span class="wf-mono text-[var(--wf-accent)]" data-testid="abcurves-reanchor-label">
                  {abReanchorMs()} мс
                </span>
              </div>
              <input
                type="range"
                min="50"
                max="2000"
                step="25"
                disabled={!props.connected}
                data-testid="slider-abcurves-reanchor-ms"
                value={abReanchorMs()}
                onInput={(e) =>
                  props.onCtrl({
                    abcurves_reanchor_ms: Number(e.currentTarget.value),
                  })
                }
                class="w-full accent-[var(--wf-accent)]"
              />
              <div class="flex justify-between text-[10px] text-[var(--wf-muted)]">
                <span>50 мс</span>
                <span>250 мс</span>
                <span>2000 мс</span>
              </div>
            </div>

            <div class="rounded-md px-2 py-1.5 space-y-1">
              <div class="flex items-center justify-between text-[11px]">
                <span>Чувствительность CountTransform (rad/count)</span>
                <span class="wf-mono text-[var(--wf-accent)]">
                  {abcurves().rad_per_count > 0
                    ? abcurves().rad_per_count.toFixed(5)
                    : "Авто (калибратор)"}
                </span>
              </div>
              <div class="flex items-center gap-2">
                <input
                  type="number"
                  min="0"
                  max="0.02"
                  step="0.0001"
                  disabled={!props.connected}
                  data-testid="input-abcurves-rad-per-count"
                  value={abcurves().rad_per_count}
                  onChange={(e) => commitAbRadPerCount(e.currentTarget.value)}
                  class="wf-input wf-mono flex-1 px-2 py-1 text-xs"
                />
                <button
                  type="button"
                  disabled={!props.connected || abcurves().rad_per_count === 0}
                  onClick={() => props.onCtrl({ abcurves_rad_per_count: 0 })}
                  class="wf-btn px-2 py-1 text-[11px]"
                >
                  Авто
                </button>
              </div>
            </div>

            <div class="grid grid-cols-2 gap-2 px-2">
              <label class="space-y-1 text-[11px]">
                <span class="block text-[var(--wf-muted)]">Seed планировщика</span>
                <input
                  type="number"
                  min="0"
                  step="1"
                  disabled={!props.connected}
                  data-testid="input-abcurves-seed"
                  value={abcurves().seed}
                  onChange={(e) =>
                    commitAbSeed("abcurves_seed", e.currentTarget.value, abcurves().seed)
                  }
                  class="wf-input wf-mono w-full px-2 py-1 text-xs"
                />
              </label>
              <label class="space-y-1 text-[11px]" classList={{ "opacity-50": !abcurves().renderer }}>
                <span class="block text-[var(--wf-muted)]">Seed рендерера</span>
                <input
                  type="number"
                  min="0"
                  step="1"
                  disabled={!props.connected || !abcurves().renderer}
                  data-testid="input-abcurves-renderer-seed"
                  value={abcurves().renderer_seed}
                  onChange={(e) =>
                    commitAbSeed(
                      "abcurves_renderer_seed",
                      e.currentTarget.value,
                      abcurves().renderer_seed,
                    )
                  }
                  class="wf-input wf-mono w-full px-2 py-1 text-xs"
                />
              </label>
            </div>
          </div>
        </Show>
      </section>

      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div>
          <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Разрешённые слоты оружия</h2>
          <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
            Снятый слот блокируется в боевом контроллере
          </p>
        </div>

        <div class="grid grid-cols-3 gap-2">
          <button
            type="button"
            data-testid="loadout-primary-btn"
            disabled={!props.connected}
            aria-pressed={props.snapshot.loadout.primary}
            onClick={() =>
              props.onCtrl({ allow_primary: !props.snapshot.loadout.primary })
            }
            class="wf-btn py-2 text-xs font-medium"
            classList={{ "wf-btn-ok": props.snapshot.loadout.primary }}
          >
            Основное
          </button>
          <button
            type="button"
            data-testid="loadout-secondary-btn"
            disabled={!props.connected}
            aria-pressed={props.snapshot.loadout.secondary}
            onClick={() =>
              props.onCtrl({ allow_secondary: !props.snapshot.loadout.secondary })
            }
            class="wf-btn py-2 text-xs font-medium"
            classList={{ "wf-btn-ok": props.snapshot.loadout.secondary }}
          >
            Вторичное
          </button>
          <button
            type="button"
            data-testid="loadout-melee-btn"
            disabled={!props.connected}
            aria-pressed={props.snapshot.loadout.melee}
            onClick={() => props.onCtrl({ allow_melee: !props.snapshot.loadout.melee })}
            class="wf-btn py-2 text-xs font-medium"
            classList={{ "wf-btn-ok": props.snapshot.loadout.melee }}
          >
            Ближний [E]
          </button>
        </div>
      </section>
    </div>
  );
};

export interface ObjectsTabProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
  objects: ObjectsResponse;
  filter: string;
  category: string;
  loading: boolean;
  espConfig: EspConfig;
  onFilterChange: (value: string) => void;
  onCategoryChange: (value: string) => void;
  onRefresh: () => void;
  onEspPatch: (patch: EspConfigPatch) => void;
}

const ESP_CATEGORIES = OBJECT_CATEGORIES.filter((c) => c.id !== "all");

export const ObjectsTab: Component<ObjectsTabProps> = (props) => {
  const exactSet = createMemo(() => new Set(props.espConfig.exact));
  const categorySet = createMemo(() => new Set(props.espConfig.categories));
  const selectedCount = createMemo(
    () => props.espConfig.categories.length + props.espConfig.exact.length,
  );

  const toggleEspCategory = (catId: string) => {
    const next = new Set(props.espConfig.categories);
    if (next.has(catId)) {
      next.delete(catId);
    } else {
      next.add(catId);
    }
    props.onEspPatch({ categories: Array.from(next) });
  };

  const toggleEspExact = (kind: string) => {
    const next = new Set(props.espConfig.exact);
    if (next.has(kind)) {
      next.delete(kind);
    } else {
      next.add(kind);
    }
    props.onEspPatch({ exact: Array.from(next) });
  };

  const commitMaxDist = (input: HTMLInputElement) => {
    const parsed = Number.parseFloat(input.value);
    if (!Number.isFinite(parsed)) {
      input.value = String(props.espConfig.max_dist_m);
      return;
    }
    const clamped = Math.max(0, Math.min(5000, Math.round(parsed)));
    input.value = String(clamped);
    props.onEspPatch({ max_dist_m: clamped });
  };

  const isItemDrawn = (kind: string, categories: string[]) =>
    exactSet().has(kind) || categories.some((c) => categorySet().has(c.toLowerCase()));

  return (
    <div
      id="panel-objects"
      role="tabpanel"
      aria-labelledby="tab-objects"
      class="flex flex-col gap-3"
      data-testid="tab-panel-objects"
    >
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <button
              type="button"
              data-testid="esp-toggle-btn"
              disabled={!props.connected}
              aria-pressed={props.espConfig.enabled}
              onClick={() => props.onEspPatch({ enabled: !props.espConfig.enabled })}
              class="wf-btn px-2.5 py-1.5 text-xs font-semibold"
              classList={{ "wf-btn-ok": props.espConfig.enabled }}
            >
              {props.espConfig.enabled ? "ESP: ВКЛ" : "ESP: ВЫКЛ"}
            </button>
            <label class="flex items-center gap-1.5 text-[11px] text-[var(--wf-muted)]">
              <span>Дист.</span>
              <input
                type="number"
                min={0}
                max={5000}
                step={25}
                disabled={!props.connected}
                data-testid="esp-max-dist-input"
                aria-label="Максимальная дистанция ESP в метрах"
                value={props.espConfig.max_dist_m}
                onChange={(e) => commitMaxDist(e.currentTarget)}
                class="wf-input wf-mono w-16 px-1.5 py-1 text-xs"
              />
              <span>м</span>
            </label>
          </div>
          <Show when={selectedCount() > 0}>
            <button
              type="button"
              data-testid="esp-clear-btn"
              disabled={!props.connected}
              onClick={() => props.onEspPatch({ categories: [], exact: [] })}
              class="wf-btn wf-btn-err px-2 py-1 text-[11px] font-medium"
            >
              Сбросить ({selectedCount()})
            </button>
          </Show>
        </div>

        <div class="space-y-1">
          <div class="text-[10px] font-medium uppercase tracking-wider text-[var(--wf-subtle)]">
            ESP категории (или клик по строке ниже)
          </div>
          <div class="flex flex-wrap gap-1">
            <For each={ESP_CATEGORIES}>
              {(cat) => {
                const active = () => categorySet().has(cat.id);
                return (
                  <button
                    type="button"
                    data-testid={`esp-cat-${cat.id}`}
                    disabled={!props.connected}
                    aria-pressed={active()}
                    onClick={() => toggleEspCategory(cat.id)}
                    class="wf-btn px-2 py-1 text-[11px] font-medium"
                    classList={{ "wf-btn-ok": active() }}
                  >
                    {cat.label}
                  </button>
                );
              }}
            </For>
          </div>
        </div>
      </section>

      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex items-center gap-2">
          <div class="relative flex-1">
            <SearchIcon class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--wf-subtle)]" />
            <input
              type="search"
              data-testid="objects-search-input"
              aria-label="Поиск сущностей"
              placeholder="Фильтр по типу сущности..."
              value={props.filter}
              onInput={(e) => props.onFilterChange(e.currentTarget.value)}
              class="wf-input w-full py-1.5 pr-2.5 pl-8 text-xs"
            />
          </div>
          <button
            type="button"
            data-testid="objects-refresh-btn"
            disabled={!props.connected || props.loading}
            onClick={() => props.onRefresh()}
            aria-label="Обновить список объектов"
            class="wf-btn px-2.5 py-1.5 text-xs"
          >
            <RefreshIcon
              class={props.loading ? "h-3.5 w-3.5 motion-safe:animate-spin" : "h-3.5 w-3.5"}
            />
          </button>
        </div>

        <div class="flex flex-wrap gap-1">
          <For each={OBJECT_CATEGORIES}>
            {(cat) => (
              <button
                type="button"
                data-testid={`objects-cat-${cat.id}`}
                aria-pressed={props.category === cat.id}
                onClick={() => props.onCategoryChange(cat.id)}
                class="wf-btn px-2 py-1 text-[11px] font-medium"
                classList={{ "wf-btn-accent": props.category === cat.id }}
              >
                {cat.label}
              </button>
            )}
          </For>
        </div>

        <div class="flex items-center justify-between text-[11px] text-[var(--wf-muted)]">
          <span>
            Показано <strong class="wf-mono text-[var(--wf-ink)]">{props.objects.items.length}</strong>{" "}
            из <strong class="wf-mono text-[var(--wf-ink)]">{props.objects.total_matched}</strong>
          </span>
          <span class="wf-mono text-[var(--wf-subtle)]">
            Coll {props.snapshot.counts.coll_shapes} · View {props.snapshot.counts.view_shapes}
          </span>
        </div>

        <div class="wf-well max-h-60 overflow-y-auto rounded-md">
          <Show
            when={props.objects.items.length > 0}
            fallback={
              <div class="px-3 py-5 text-center text-xs text-[var(--wf-muted)]">
                {props.connected
                  ? "Нет объектов по текущему фильтру."
                  : "Подключите wf-bot, чтобы загрузить живой список сущностей."}
              </div>
            }
          >
            <div class="divide-y divide-[var(--wf-border)]">
              <For each={props.objects.items}>
                {(item) => {
                  const exactOn = () => exactSet().has(item.kind);
                  const drawn = () => isItemDrawn(item.kind, item.categories);
                  return (
                    <button
                      type="button"
                      disabled={!props.connected}
                      onClick={() => toggleEspExact(item.kind)}
                      aria-pressed={exactOn()}
                      class="flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left text-xs transition-colors hover:bg-white/[0.04]"
                      classList={{ "bg-emerald-500/[0.08]": drawn() }}
                    >
                      <div class="min-w-0">
                        <div class="flex items-center gap-1.5">
                          <span class="truncate font-medium text-[var(--wf-ink)]">
                            {item.label || item.kind}
                          </span>
                          <Show when={drawn()}>
                            <span class="shrink-0 rounded bg-emerald-500/20 px-1 py-0.5 text-[9px] font-semibold text-emerald-300">
                              ESP
                            </span>
                          </Show>
                        </div>
                        <div class="truncate text-[10px] text-[var(--wf-subtle)]">
                          {item.label && item.label !== item.kind
                            ? `${item.kind}${item.categories.length > 0 ? ` · ${item.categories.join(", ")}` : ""}`
                            : item.categories.join(", ")}
                        </div>
                      </div>
                      <div class="wf-mono shrink-0 text-right text-[11px]">
                        <div class="text-[var(--wf-accent-text)]">{item.distance.toFixed(1)} м</div>
                        <div class="text-[var(--wf-subtle)]">
                          {item.dy >= 0 ? "+" : ""}
                          {item.dy.toFixed(1)} y
                        </div>
                      </div>
                    </button>
                  );
                }}
              </For>
            </div>
          </Show>
        </div>
      </section>
    </div>
  );
};

export type KeybindField = keyof KeybindsConfig;

interface KeybindRowDef {
  key: KeybindField;
  label: string;
  desc: string;
  clearable: boolean;
  allowExtended: boolean;
}

const BOT_HOTKEY_ROWS: readonly KeybindRowDef[] = [
  {
    key: "toggle_autopilot",
    label: "Автоход (Старт / Пауза)",
    desc: "Запуск и пауза автоматического прохождения маршрута",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "toggle_combat",
    label: "Бой (Наведение + Стрельба)",
    desc: "Одновременное переключение автонаведения и автострельбы",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "toggle_auto_aim",
    label: "Автонаведение",
    desc: "Независимое переключение автонаведения",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "toggle_autofire",
    label: "Автострельба",
    desc: "Независимое переключение автострельбы",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "toggle_abilities",
    label: "Способности (Автокаст)",
    desc: "Включение и выключение автономного каста способностей",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "toggle_esp",
    label: "ESP (Отрисовка объектов)",
    desc: "Показать или скрыть ESP-оверлей в игре",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "cancel_hotkey",
    label: "Экстренная остановка",
    desc: "Мгновенная остановка автохода и миниигр (/cancel)",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "toggle_overlay",
    label: "Оверлей (Показать / скрыть)",
    desc: "Открыть или свернуть панель управления WF Overlay",
    clearable: true,
    allowExtended: true,
  },
  {
    key: "shutdown_hotkey",
    label: "Завершение wf-bot",
    desc: "Безопасное закрытие демона с сохранением настроек",
    clearable: true,
    allowExtended: true,
  },
];

const INGAME_KEYBIND_ROWS: readonly KeybindRowDef[] = [
  {
    key: "interact_key",
    label: "Взаимодействие",
    desc: "Активация консолей, дверей и игровых объектов",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "cipher_hotkey",
    label: "Дешифратор",
    desc: "Клавиша мгновенного применения дешифратора при взломе",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "transference_key",
    label: "Перенос (Оператор)",
    desc: "Переключение между Варфреймом и Оператором",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "archwing_launcher",
    label: "Арчвинг (снаряжение)",
    desc: "Слот колеса снаряжения для призыва Арчвинга",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "kdrive_launcher",
    label: "K-Drive (снаряжение)",
    desc: "Слот колеса снаряжения для призыва K-Drive",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "ability_1",
    label: "Способность 1",
    desc: "Игровая клавиша 1-го слота способностей",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "ability_2",
    label: "Способность 2",
    desc: "Игровая клавиша 2-го слота способностей",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "ability_3",
    label: "Способность 3",
    desc: "Игровая клавиша 3-го слота способностей",
    clearable: false,
    allowExtended: false,
  },
  {
    key: "ability_4",
    label: "Способность 4",
    desc: "Игровая клавиша 4-го слота способностей",
    clearable: false,
    allowExtended: false,
  },
];

const CODE_TO_KEY_EXTENDED: Record<string, string> = {
  Insert: "Insert",
  Delete: "Delete",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Pause: "Pause",
  CapsLock: "CapsLock",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  ArrowUp: "Up",
  ArrowDown: "Down",
};

const CODE_TO_KEY_BASE: Record<string, string> = {
  Tab: "Tab",
  Space: "Space",
  Backspace: "Backspace",
  Enter: "Enter",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Backquote: "`",
  Comma: ",",
  Period: ".",
  Slash: "/",
};

export function keyboardEventToKeyName(
  event: KeyboardEvent,
  allowExtended: boolean,
): string | null {
  const code = event.code || "";
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (allowExtended && /^Numpad[0-9]$/.test(code)) return code;
  if (code in CODE_TO_KEY_BASE) return CODE_TO_KEY_BASE[code];
  if (allowExtended && code in CODE_TO_KEY_EXTENDED) return CODE_TO_KEY_EXTENDED[code];

  // Fallback for synthetic events without `code` (e.g. unit tests / virtual keyboards).
  const k = (event.key || "").trim();
  const up = k.toUpperCase();
  if (/^[A-Z0-9]$/.test(up)) return up;
  if (/^F([1-9]|1[0-2])$/.test(up)) return up;
  if (up === " " || up === "SPACE" || up === "SPACEBAR") return "Space";
  if (up === "TAB") return "Tab";
  if (up === "BACKSPACE") return "Backspace";
  if (up === "ENTER") return "Enter";
  if ("-=[]\\;'`,./".includes(k) && k.length === 1) return k;
  if (allowExtended) {
    if (up === "INSERT") return "Insert";
    if (up === "DELETE") return "Delete";
    if (up === "HOME") return "Home";
    if (up === "END") return "End";
    if (up === "PAGEUP") return "PageUp";
    if (up === "PAGEDOWN") return "PageDown";
    if (up === "PAUSE") return "Pause";
    if (up === "CAPSLOCK") return "CapsLock";
    if (up === "ARROWLEFT" || up === "LEFT") return "Left";
    if (up === "ARROWRIGHT" || up === "RIGHT") return "Right";
    if (up === "ARROWUP" || up === "UP") return "Up";
    if (up === "ARROWDOWN" || up === "DOWN") return "Down";
    if (/^NUMPAD[0-9]$/.test(up)) return `Numpad${up.slice(6)}`;
  }
  return null;
}

export interface ControlsTabProps {
  connected: boolean;
  keybinds: KeybindsConfig;
  busy: boolean;
  onUpdateKeybinds: (patch: KeybindsPatch) => void;
  onResetKeybinds: () => void;
  onCaptureChange: (active: boolean) => void;
}

export const ControlsTab: Component<ControlsTabProps> = (props) => {
  const [recording, setRecording] = createSignal<KeybindRowDef | null>(null);
  const [hintError, setHintError] = createSignal<string | null>(null);

  const stopRecording = () => {
    if (recording() !== null) {
      setRecording(null);
      props.onCaptureChange(false);
    }
  };

  const startRecording = (row: KeybindRowDef) => {
    if (!props.connected || props.busy) return;
    if (recording()?.key === row.key) {
      stopRecording();
      return;
    }
    setHintError(null);
    setRecording(row);
    props.onCaptureChange(true);
  };

  createEffect(() => {
    const active = recording();
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        setHintError(null);
        stopRecording();
        return;
      }
      if (
        event.key === "Shift" ||
        event.key === "Control" ||
        event.key === "Alt" ||
        event.key === "Meta"
      ) {
        return;
      }
      const mapped = keyboardEventToKeyName(event, active.allowExtended);
      if (!mapped) {
        setHintError(
          active.allowExtended
            ? `Клавиша «${event.key || event.code}» не поддерживается.`
            : `Клавиша «${event.key || event.code}» недоступна для игровой привязки (используйте A–Z, 0–9, F1–F12, Tab, Space).`,
        );
        return;
      }
      setHintError(null);
      setRecording(null);
      props.onCaptureChange(false);
      props.onUpdateKeybinds({ [active.key]: mapped });
    };
    window.addEventListener("keydown", onKeyDown, true);
    onCleanup(() => {
      window.removeEventListener("keydown", onKeyDown, true);
    });
  });

  onCleanup(() => {
    if (recording() !== null) {
      props.onCaptureChange(false);
    }
  });

  const duplicateBotKeys = createMemo(() => {
    const counts = new Map<string, number>();
    for (const row of BOT_HOTKEY_ROWS) {
      const val = (props.keybinds[row.key] ?? "").trim().toUpperCase();
      if (!val) continue;
      counts.set(val, (counts.get(val) ?? 0) + 1);
    }
    const dups = new Set<string>();
    for (const [k, n] of counts) {
      if (n > 1) dups.add(k);
    }
    return dups;
  });

  const renderRows = (rows: readonly KeybindRowDef[], checkDups: boolean) => (
    <div class="divide-y divide-[var(--wf-border)]">
      <For each={rows}>
        {(row) => {
          const isRec = () => recording()?.key === row.key;
          const rawVal = () => (props.keybinds[row.key] ?? "").trim();
          const hasConflict = () =>
            checkDups && rawVal().length > 0 && duplicateBotKeys().has(rawVal().toUpperCase());

          return (
            <div class="flex items-center justify-between gap-3 py-2 first:pt-0 last:pb-0">
              <div class="min-w-0">
                <div class="flex items-center gap-1.5">
                  <span class="truncate text-xs font-medium text-[var(--wf-ink)]">
                    {row.label}
                  </span>
                  <Show when={hasConflict()}>
                    <span class="rounded bg-[var(--wf-err-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[#fda4af]">
                      Конфликт
                    </span>
                  </Show>
                </div>
                <p class="mt-0.5 truncate text-[11px] text-[var(--wf-muted)]">{row.desc}</p>
              </div>

              <div class="flex shrink-0 items-center gap-1.5">
                <button
                  type="button"
                  data-testid={`keybind-btn-${row.key}`}
                  disabled={!props.connected || props.busy}
                  aria-pressed={isRec()}
                  onClick={() => startRecording(row)}
                  class="wf-btn wf-mono min-w-[92px] justify-center px-2.5 py-1.5 text-[11px] font-medium"
                  classList={{
                    "wf-btn-accent": isRec(),
                    "wf-btn-err": !isRec() && hasConflict(),
                    "text-[var(--wf-subtle)]": !isRec() && !rawVal(),
                  }}
                >
                  {isRec() ? "Нажмите..." : rawVal() || "Не задано"}
                </button>
                <Show when={row.clearable && rawVal().length > 0}>
                  <button
                    type="button"
                    data-testid={`keybind-clear-${row.key}`}
                    disabled={!props.connected || props.busy}
                    aria-label={`Очистить клавишу: ${row.label}`}
                    title="Снять назначение"
                    onClick={() => {
                      if (isRec()) stopRecording();
                      props.onUpdateKeybinds({
                        [row.key]: row.key === "toggle_autopilot" ? "" : null,
                      });
                    }}
                    class="wf-btn h-7 w-7 justify-center p-0 text-[var(--wf-subtle)] hover:text-[var(--wf-ink)]"
                  >
                    <CloseIcon class="h-3 w-3" />
                  </button>
                </Show>
              </div>
            </div>
          );
        }}
      </For>
    </div>
  );

  return (
    <div
      id="panel-controls"
      role="tabpanel"
      aria-labelledby="tab-controls"
      class="flex flex-col gap-3"
      data-testid="tab-panel-controls"
    >
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">
              Глобальные хоткеи управления ботом
            </h2>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              Кликните по клавише и нажмите нужную на клавиатуре (Esc — отмена). Сохраняется в
              config/keybinds.toml.
            </p>
          </div>
          <button
            type="button"
            data-testid="keybinds-reset-btn"
            disabled={!props.connected || props.busy}
            onClick={() => {
              stopRecording();
              setHintError(null);
              props.onResetKeybinds();
            }}
            class="wf-btn wf-btn-err px-2.5 py-1.5 text-[11px] font-medium"
          >
            Сбросить по умолчанию
          </button>
        </div>

        <Show when={hintError()}>
          {(msg) => (
            <div
              role="status"
              data-testid="keybind-hint-error"
              class="rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]"
            >
              {msg()}
            </div>
          )}
        </Show>

        {renderRows(BOT_HOTKEY_ROWS, true)}
      </section>

      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div>
          <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Игровые привязки Warframe</h2>
          <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
            Должны совпадать с назначенными клавишами в настройках Warframe — бот отправляет их в
            игру
          </p>
        </div>
        {renderRows(INGAME_KEYBIND_ROWS, false)}
      </section>
    </div>
  );
};

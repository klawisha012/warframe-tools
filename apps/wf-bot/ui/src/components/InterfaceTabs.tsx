import { For, Show, createSignal, type Component } from "solid-js";
import type {
  HackMode,
  MiningState,
  PortauMode,
  PortauMove,
  PortauOverridePayload,
  PortauSlot,
  PortauState,
  TunePatch,
  TuneState,
} from "../types";
import { RefreshIcon } from "./Icons";

const PORTAU_RANKS = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"] as const;
const CARD_OPTIONS = ["—", ...PORTAU_RANKS, "JOKER"] as const;

const PORTAU_MODES: readonly { id: PortauMode; label: string }[] = [
  { id: "off", label: "Выкл" },
  { id: "advisor", label: "Советник" },
  { id: "autoplay", label: "Автоигра" },
];

const HACK_MODES: readonly { id: HackMode; label: string; desc: string }[] = [
  {
    id: "auto",
    label: "Авто",
    desc: "Автоматический решатель консолей Гринир, Корпус и Нармер.",
  },
  {
    id: "cipher",
    label: "Шифр",
    desc: "Мгновенно применяет дешифратор по назначенной клавише.",
  },
  {
    id: "manual",
    label: "Ручной",
    desc: "Бот не вмешивается во взлом консолей — игрок решает вручную.",
  },
];

function nextSlotState(cur: PortauSlot): PortauSlot {
  if (cur === "empty") return "normal";
  if (cur === "normal") return "joker";
  return "empty";
}

function formatMoveBadge(mv: PortauMove): string {
  if (mv.kind === "steal_joker") return "0 · Захват";
  if (mv.kind === "swap_one") return "-1 · Обмен";
  if (mv.kind === "swap_all") return "0 · Все";
  return `+${mv.immediate_pts}`;
}

export interface MinigamesTabProps {
  connected: boolean;
  portau: PortauState;
  busy: boolean;
  mining: MiningState;
  miningBusy: boolean;
  onSetMode: (mode: PortauMode) => void;
  onRescan: () => void;
  onOverride: (payload: PortauOverridePayload) => void;
  onDebugFrame: () => void;
  onMiningSetEnabled: (enabled: boolean) => void;
}

export const MinigamesTab: Component<MinigamesTabProps> = (props) => {
  const [selectedGame, setSelectedGame] = createSignal<"portau" | "mining">("portau");

  const toggleBoardSlot = (idx: number) => {
    const next = [...props.portau.board];
    next[idx] = nextSlotState(next[idx] ?? "empty");
    props.onOverride({ board: next });
  };

  const updateHandCard = (side: "my" | "opp", idx: number, value: string) => {
    const cur = side === "my" ? [...props.portau.my_hand] : [...props.portau.opp_hand];
    cur[idx] = value;
    props.onOverride(side === "my" ? { my_hand: cur } : { opp_hand: cur });
  };

  return (
    <div
      id="panel-minigames"
      role="tabpanel"
      aria-labelledby="tab-minigames"
      class="flex flex-col gap-3"
      data-testid="tab-panel-minigames"
    >
      {/* Minigame Selector */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex items-center justify-between gap-2">
          <div>
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Миниигры</h2>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              {selectedGame() === "portau"
                ? "Выбор настольной мини-игры и режима работы алгоритма"
                : "Ассистент добычи руды: автоотпускание ЛКМ в крит- или целевой зоне"}
            </p>
          </div>
          <div class="wf-well flex items-center gap-1 rounded-md p-0.5">
            <button
              type="button"
              data-testid="portau-game-pill"
              aria-pressed={selectedGame() === "portau"}
              onClick={() => setSelectedGame("portau")}
              class="wf-btn px-2 py-0.5 text-[11px] font-medium"
              classList={{
                "wf-btn-accent": selectedGame() === "portau",
                "border-transparent bg-transparent": selectedGame() !== "portau",
              }}
            >
              Порто
            </button>
            <button
              type="button"
              data-testid="mining-game-pill"
              aria-pressed={selectedGame() === "mining"}
              onClick={() => setSelectedGame("mining")}
              class="wf-btn px-2 py-0.5 text-[11px] font-medium"
              classList={{
                "wf-btn-ok": selectedGame() === "mining" && props.mining.enabled,
                "wf-btn-accent": selectedGame() === "mining" && !props.mining.enabled,
                "border-transparent bg-transparent": selectedGame() !== "mining",
              }}
            >
              Майнинг
            </button>
          </div>
        </div>

        <Show
          when={selectedGame() === "portau"}
          fallback={
            <div class="space-y-2.5" data-testid="mining-panel">
              <div class="wf-well grid grid-cols-2 gap-1 rounded-lg p-1">
                <button
                  type="button"
                  data-testid="mining-mode-off"
                  disabled={!props.connected || props.miningBusy}
                  aria-pressed={!props.mining.enabled}
                  onClick={() => props.onMiningSetEnabled(false)}
                  class="wf-btn py-1.5 text-xs font-medium"
                  classList={{
                    "wf-btn-accent": !props.mining.enabled,
                    "border-transparent bg-transparent": props.mining.enabled,
                  }}
                >
                  Выкл
                </button>
                <button
                  type="button"
                  data-testid="mining-mode-on"
                  disabled={!props.connected || props.miningBusy}
                  aria-pressed={props.mining.enabled}
                  onClick={() => props.onMiningSetEnabled(true)}
                  class="wf-btn py-1.5 text-xs font-medium"
                  classList={{
                    "wf-btn-ok": props.mining.enabled,
                    "border-transparent bg-transparent": !props.mining.enabled,
                  }}
                >
                  Вкл
                </button>
              </div>

              <div class="wf-well rounded-md px-2.5 py-2">
                <div
                  data-testid="mining-status"
                  class="truncate text-xs font-medium text-[var(--wf-ink)]"
                >
                  {props.mining.status}
                </div>
                <div class="wf-mono mt-0.5 text-[10px] text-[var(--wf-subtle)]">
                  отпусканий {props.mining.releases}
                  <Show when={props.mining.last_target_kind}>
                    {(k) => ` · цель ${k() === "crit" ? "крит" : "зона"}`}
                  </Show>
                  <Show when={props.mining.last_diff !== null}>
                    {` · diff ${props.mining.last_diff}`}
                  </Show>
                </div>
                <Show when={props.mining.last_error}>
                  {(err) => (
                    <div class="mt-1 text-[10px] text-[var(--wf-err-text)]">{err()}</div>
                  )}
                </Show>
              </div>

              <p class="text-[11px] leading-relaxed text-[var(--wf-muted)]">
                Зажмите ЛКМ на жиле с резаком — ассистент отслеживает шкалу вокруг прицела и
                отпускает ЛКМ в крит-точке (или в центре скобок, если крит-зоны нет).
              </p>
            </div>
          }
        >

        {/* Mode Switcher */}
        <div class="wf-well grid grid-cols-3 gap-1 rounded-lg p-1">
          <For each={PORTAU_MODES}>
            {(m) => (
              <button
                type="button"
                data-testid={`portau-mode-${m.id}`}
                disabled={!props.connected || props.busy}
                aria-pressed={props.portau.mode === m.id}
                onClick={() => props.onSetMode(m.id)}
                class="wf-btn py-1.5 text-xs font-medium"
                classList={{
                  "wf-btn-ok": props.portau.mode === m.id && m.id === "autoplay",
                  "wf-btn-accent": props.portau.mode === m.id && m.id === "advisor",
                  "border-transparent bg-transparent": props.portau.mode !== m.id,
                }}
              >
                {m.label}
              </button>
            )}
          </For>
        </div>

        {/* Live Status + Actions */}
        <div class="wf-well flex flex-wrap items-center justify-between gap-2 rounded-md px-2.5 py-2">
          <div class="min-w-0 flex-1">
            <div
              data-testid="portau-status"
              class="truncate text-xs font-medium text-[var(--wf-ink)]"
            >
              {props.portau.status}
            </div>
            <div class="wf-mono mt-0.5 text-[10px] text-[var(--wf-subtle)]">
              колода {props.portau.deck_remaining} · обмены {props.portau.my_swaps_left}/4
              <Show when={props.portau.depth_reached > 0}>
                {` · d${props.portau.depth_reached} · ${props.portau.solve_ms} ms`}
              </Show>
            </div>
          </div>
          <div class="flex items-center gap-1.5">
            <button
              type="button"
              data-testid="portau-rescan-btn"
              disabled={!props.connected || props.busy}
              onClick={() => props.onRescan()}
              class="wf-btn px-2 py-1 text-[11px]"
              title="Пересканировать стол Порто"
            >
              <RefreshIcon class="h-3 w-3" />
              Скан
            </button>
            <button
              type="button"
              data-testid="portau-debug-btn"
              disabled={!props.connected || props.busy}
              onClick={() => props.onDebugFrame()}
              class="wf-btn px-2 py-1 text-[11px]"
              title="Сохранить debug-снимок с разметкой ROI"
            >
              ROI
            </button>
          </div>
        </div>

        <Show when={props.portau.last_error}>
          {(err) => (
            <div class="rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]">
              {err()}
            </div>
          )}
        </Show>

        <Show when={props.portau.last_debug_path}>
          {(path) => (
            <div
              data-testid="portau-debug-path"
              class="wf-mono truncate rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2 py-1 text-[10px] text-[var(--wf-muted)]"
              title={path()}
            >
              ROI: {path()}
            </div>
          )}
        </Show>
        </Show>
      </section>

      <Show when={selectedGame() === "portau"}>
      {/* Single Best Move + Multi-Move Forecast */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2">
        <div class="flex items-center justify-between">
          <h3 class="text-xs font-semibold text-[var(--wf-ink)]">Лучший ход (Expectiminimax)</h3>
          <span class="wf-mono text-[11px] text-[var(--wf-subtle)]">
            {props.portau.my_turn ? "Ваш ход" : "Соперник"}
          </span>
        </div>

        <Show
          when={props.portau.best_move ?? props.portau.ranked_moves[0]}
          fallback={
            <div class="wf-well rounded-md px-2.5 py-2 text-[11px] text-[var(--wf-muted)]">
              Включите «Советник» или «Автоигру» на столе Порто (или задайте карты ниже вручную).
            </div>
          }
        >
          {(best) => (
            <div class="flex flex-col gap-2" data-testid="portau-ranked-moves">
              <div class="flex items-center justify-between rounded-md border border-[var(--wf-border-accent)] bg-[var(--wf-accent-soft)] px-2.5 py-1.5">
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5 text-xs font-semibold text-[var(--wf-ink)]">
                    <span>
                      {best().card_label} → {best().slot_label}
                    </span>
                  </div>
                  <div class="wf-mono text-[10px] text-[var(--wf-muted)]">
                    Шанс {Math.round(best().win_prob * 100)}% · EV{" "}
                    {best().expected_value >= 0 ? "+" : ""}
                    {best().expected_value.toFixed(1)}
                  </div>
                </div>
                <span
                  class="wf-mono shrink-0 rounded px-1.5 py-0.5 text-[11px] font-semibold"
                  classList={{
                    "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]": best().immediate_pts >= 7,
                    "bg-white/[0.08] text-[var(--wf-ink)]":
                      best().immediate_pts > 0 && best().immediate_pts < 7,
                    "bg-[var(--wf-warn)]/20 text-[#fcd34d]": best().immediate_pts <= 0,
                  }}
                >
                  {formatMoveBadge(best())}
                </span>
              </div>

              <Show when={props.portau.forecast.length > 1}>
                <div
                  class="rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2 py-1.5 space-y-1"
                  data-testid="portau-forecast"
                >
                  <div class="flex items-center justify-between text-[10px] text-[var(--wf-subtle)]">
                    <span>Прогноз ({props.portau.forecast.length} ходов)</span>
                    <span class="wf-mono">Счёт</span>
                  </div>
                  <For each={props.portau.forecast}>
                    {(step, idx) => (
                      <div class="wf-mono flex items-center justify-between gap-2 text-[10px]">
                        <div class="flex items-center gap-1.5 min-w-0 truncate">
                          <span class="text-[var(--wf-subtle)]">{idx() + 1}.</span>
                          <span
                            class={
                              step.my_turn ? "text-[var(--wf-ok)]" : "text-[#fca5a5]"
                            }
                          >
                            {step.my_turn ? "Вы" : "Соп"}
                          </span>
                          <span class="text-[var(--wf-ink)] truncate">
                            {step.card_label} → {step.slot_label}
                          </span>
                          <span class="text-[var(--wf-subtle)]">
                            ({step.immediate_pts >= 0 ? `+${step.immediate_pts}` : step.immediate_pts})
                          </span>
                        </div>
                        <span class="shrink-0 text-[var(--wf-muted)]">
                          {step.score_after[0]}:{step.score_after[1]}
                        </span>
                      </div>
                    )}
                  </For>
                </div>
              </Show>
            </div>
          )}
        </Show>
      </section>

      {/* Recognized Board & Hands with Instant Manual Correction */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex items-center justify-between gap-2">
          <h3 class="text-xs font-semibold text-[var(--wf-ink)]">
            Стол и карты {props.portau.manual_override ? "(ручной режим)" : "(CV)"}
          </h3>
          <Show when={props.portau.manual_override}>
            <button
              type="button"
              data-testid="portau-clear-override-btn"
              disabled={!props.connected || props.busy}
              onClick={() => props.onOverride({ clear: true })}
              class="wf-btn px-2 py-0.5 text-[10px]"
            >
              Вернуться к CV
            </button>
          </Show>
        </div>

        {/* 13 Board Slots A..K */}
        <div>
          <div class="mb-1 text-[10px] text-[var(--wf-subtle)]">
            Слоты A–K (клик: пусто → карта → JOKER)
          </div>
          <div class="grid grid-cols-7 gap-1 sm:grid-cols-13">
            <For each={PORTAU_RANKS}>
              {(rank, idx) => {
                const state = () => props.portau.board[idx()] ?? "empty";
                return (
                  <button
                    type="button"
                    data-testid={`portau-slot-${idx()}`}
                    disabled={!props.connected || props.busy}
                    onClick={() => toggleBoardSlot(idx())}
                    class="wf-mono flex h-7 flex-col items-center justify-center rounded border text-[10px] font-semibold transition-colors"
                    classList={{
                      "border-[var(--wf-border)] bg-[var(--wf-workspace)] text-[var(--wf-subtle)]":
                        state() === "empty",
                      "border-[var(--wf-ok)]/50 bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]":
                        state() === "normal",
                      "border-amber-400/60 bg-amber-500/20 text-amber-200": state() === "joker",
                    }}
                    title={`${rank}: ${state()}`}
                  >
                    <span>{state() === "joker" ? "JK" : rank}</span>
                  </button>
                );
              }}
            </For>
          </div>
        </div>

        {/* Hands */}
        <div class="grid grid-cols-1 gap-2">
          <div>
            <div class="mb-1 text-[10px] text-[var(--wf-subtle)]">Моя рука</div>
            <div class="grid grid-cols-4 gap-1">
              <For each={[0, 1, 2, 3]}>
                {(i) => (
                  <select
                    aria-label={`Моя карта ${i + 1}`}
                    data-testid={`portau-my-card-${i}`}
                    disabled={!props.connected || props.busy}
                    value={props.portau.my_hand[i] ?? "—"}
                    onChange={(e) => updateHandCard("my", i, e.currentTarget.value)}
                    class="wf-input wf-mono px-1.5 py-1 text-[11px]"
                  >
                    <For each={CARD_OPTIONS}>{(opt) => <option value={opt}>{opt}</option>}</For>
                  </select>
                )}
              </For>
            </div>
          </div>

          <div>
            <div class="mb-1 text-[10px] text-[var(--wf-subtle)]">Рука соперника</div>
            <div class="grid grid-cols-4 gap-1">
              <For each={[0, 1, 2, 3]}>
                {(i) => (
                  <select
                    aria-label={`Карта соперника ${i + 1}`}
                    data-testid={`portau-opp-card-${i}`}
                    disabled={!props.connected || props.busy}
                    value={props.portau.opp_hand[i] ?? "—"}
                    onChange={(e) => updateHandCard("opp", i, e.currentTarget.value)}
                    class="wf-input wf-mono px-1.5 py-1 text-[11px]"
                  >
                    <For each={CARD_OPTIONS}>{(opt) => <option value={opt}>{opt}</option>}</For>
                  </select>
                )}
              </For>
            </div>
          </div>
        </div>

        {/* Scores & Turn */}
        <div class="grid grid-cols-3 gap-1.5">
          <label class="flex flex-col gap-0.5 text-[10px] text-[var(--wf-subtle)]">
            <span>Мои очки</span>
            <input
              type="number"
              data-testid="portau-my-score"
              disabled={!props.connected || props.busy}
              value={props.portau.my_score}
              onChange={(e) => {
                const n = Number.parseInt(e.currentTarget.value, 10);
                if (Number.isFinite(n)) props.onOverride({ my_score: n });
              }}
              class="wf-input wf-mono px-2 py-1 text-xs"
            />
          </label>
          <label class="flex flex-col gap-0.5 text-[10px] text-[var(--wf-subtle)]">
            <span>Очки соп.</span>
            <input
              type="number"
              data-testid="portau-opp-score"
              disabled={!props.connected || props.busy}
              value={props.portau.opp_score}
              onChange={(e) => {
                const n = Number.parseInt(e.currentTarget.value, 10);
                if (Number.isFinite(n)) props.onOverride({ opp_score: n });
              }}
              class="wf-input wf-mono px-2 py-1 text-xs"
            />
          </label>
          <div class="flex flex-col justify-end">
            <button
              type="button"
              data-testid="portau-toggle-turn-btn"
              disabled={!props.connected || props.busy}
              onClick={() => props.onOverride({ my_turn: !props.portau.my_turn })}
              class="wf-btn py-1 text-[11px] font-medium"
              classList={{ "wf-btn-accent": props.portau.my_turn }}
            >
              {props.portau.my_turn ? "Мой ход" : "Ход соп."}
            </button>
          </div>
        </div>
      </section>
      </Show>
    </div>
  );
};

export interface ConsoleHackTabProps {
  connected: boolean;
  tune: TuneState;
  onTune: (patch: TunePatch) => void;
}

export const ConsoleHackTab: Component<ConsoleHackTabProps> = (props) => {
  const activeDesc = () =>
    HACK_MODES.find((m) => m.id === props.tune.hack_mode)?.desc ?? HACK_MODES[0].desc;

  return (
    <div
      id="panel-hacking"
      role="tabpanel"
      aria-labelledby="tab-hacking"
      class="flex flex-col gap-3"
      data-testid="tab-panel-hacking"
    >
      <section class="wf-surface-card rounded-lg p-3 space-y-3">
        <div>
          <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Взлом консолей</h2>
          <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
            Режим работы Console Hacking Worker при взломе терминалов в миссиях
          </p>
        </div>

        <div class="wf-well grid grid-cols-3 gap-1 rounded-lg p-1">
          <For each={HACK_MODES}>
            {(mode) => (
              <button
                type="button"
                data-testid={`hack-mode-${mode.id}`}
                disabled={!props.connected}
                aria-pressed={props.tune.hack_mode === mode.id}
                onClick={() => props.onTune({ hack_mode: mode.id })}
                class="wf-btn py-1.5 text-xs font-medium"
                classList={{
                  "wf-btn-accent": props.tune.hack_mode === mode.id,
                  "border-transparent bg-transparent": props.tune.hack_mode !== mode.id,
                }}
              >
                {mode.label}
              </button>
            )}
          </For>
        </div>

        <div class="wf-well rounded-md px-2.5 py-2 text-[11px] text-[var(--wf-muted)]">
          {activeDesc()}
        </div>
      </section>
    </div>
  );
};

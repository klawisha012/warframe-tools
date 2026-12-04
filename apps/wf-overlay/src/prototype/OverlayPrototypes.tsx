// THROWAWAY PROTOTYPE: Three structurally different layouts, button labels, and styles
// for wf-overlay, switchable via `?variant=A|B|C|current` on the main route (dev-only).
// Mutations are local in-memory stubs so flipping toggles never touches the live bot.

import { For, Match, Show, Switch, createSignal, type Component } from "solid-js";
import { createStore } from "solid-js/store";
import {
  SUPPORTED_FRAMES,
  type ObjectsResponse,
  type OverlaySnapshot,
  type SupportedFrame,
} from "../types";
import type { PrototypeVariantOption } from "./PrototypeSwitcher";

export const PROTOTYPE_VARIANTS: readonly PrototypeVariantOption[] = [
  { key: "A", name: "Командный пульт (Left Rail + Switches)" },
  { key: "B", name: "Всё на одном экране (Bento без вкладок)" },
  { key: "C", name: "Игровой док (Compact Stack + Drawer)" },
  { key: "current", name: "Текущая версия" },
];

export interface PrototypeViewProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
  objects: ObjectsResponse;
}

interface ProtoState {
  running: boolean;
  autoCombat: boolean;
  autoAim: boolean;
  autoFire: boolean;
  director: boolean;
  operator: boolean;
  archwing: boolean;
  kdrive: boolean;
  frameMode: "auto" | "manual" | "off";
  manualFrame: SupportedFrame;
  frames: Record<SupportedFrame, boolean>;
  primary: boolean;
  secondary: boolean;
  melee: boolean;
  hackMode: "auto" | "cipher" | "manual";
  trace: boolean;
}

function useProtoState(snapshot: OverlaySnapshot) {
  return createStore<ProtoState>({
    running: snapshot.walkOn,
    autoCombat: snapshot.aimOn,
    autoAim: snapshot.autoAimOn,
    autoFire: snapshot.autofireOn,
    director: snapshot.directorEnabled,
    operator: snapshot.locomotion.policy.allow_operator,
    archwing: snapshot.locomotion.policy.allow_archwing,
    kdrive: snapshot.locomotion.policy.allow_kdrive,
    frameMode: "auto",
    manualFrame: "Titania",
    frames: {
      Titania: snapshot.locomotion.policy.frames.titania,
      Wukong: snapshot.locomotion.policy.frames.wukong,
      Nova: snapshot.locomotion.policy.frames.nova,
      Volt: snapshot.locomotion.policy.frames.volt,
      Gauss: snapshot.locomotion.policy.frames.gauss,
      Zephyr: snapshot.locomotion.policy.frames.zephyr,
    },
    primary: snapshot.loadout.primary,
    secondary: snapshot.loadout.secondary,
    melee: snapshot.loadout.melee,
    hackMode: "auto",
    trace: snapshot.traceRecording,
  });
}

const PillSwitch: Component<{
  checked: boolean;
  onToggle: () => void;
  label: string;
  hint?: string;
  accent?: "gold" | "green" | "amber";
}> = (props) => (
  <button
    type="button"
    role="switch"
    aria-checked={props.checked}
    onClick={() => props.onToggle()}
    class="flex w-full cursor-pointer items-center justify-between gap-3 rounded-xl px-3 py-2.5 text-left transition-colors hover:bg-white/[0.04]"
  >
    <div class="min-w-0">
      <div class="text-[13px] font-medium text-[#eceff4]">{props.label}</div>
      <Show when={props.hint}>
        <div class="mt-0.5 text-[11px] text-[#8d99af]">{props.hint}</div>
      </Show>
    </div>
    <span
      class="relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors"
      classList={{
        "bg-[#d4a853]": props.checked && (props.accent ?? "gold") === "gold",
        "bg-[#34d399]": props.checked && props.accent === "green",
        "bg-[#f59e0b]": props.checked && props.accent === "amber",
        "bg-[#2a2f3b]": !props.checked,
      }}
    >
      <span
        class="inline-block h-3.5 w-3.5 rounded-full bg-[#0c0d10] transition-transform"
        classList={{
          "translate-x-4.5": props.checked,
          "translate-x-1": !props.checked,
        }}
      />
    </span>
  </button>
);

/**
 * Variant A: "Командный пульт"
 * Left navigation rail + full-width Hero Start/Stop dock + iOS-style pill switches + plain Russian labels.
 */
export const VariantA: Component<PrototypeViewProps> = (props) => {
  const [st, setSt] = useProtoState(props.snapshot);
  const [section, setSection] = createSignal<"main" | "move" | "combat" | "radar">("main");

  const navItems = [
    { id: "main" as const, label: "Пуск и миссия" },
    { id: "move" as const, label: "Движение и фрейм" },
    { id: "combat" as const, label: "Бой и оружие" },
    { id: "radar" as const, label: "Объекты и статус" },
  ];

  return (
    <div class="mx-auto flex min-h-screen max-w-5xl flex-col gap-5 px-5 pt-6 pb-20 text-[#eceff4]">
      {/* Hero Launch Dock */}
      <div class="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-[#2a2f3b] bg-[#13151a] p-4">
        <div class="flex items-center gap-3.5">
          <button
            type="button"
            onClick={() => setSt("running", (v) => !v)}
            class="cursor-pointer rounded-xl px-5 py-3 text-sm font-semibold transition-transform active:scale-[0.98]"
            classList={{
              "bg-[#34d399] text-[#0b0f0e]": st.running,
              "bg-[#d4a853] text-[#12100b]": !st.running,
            }}
          >
            {st.running ? "Остановить бота (F8)" : "Запустить бота (F8)"}
          </button>
          <div>
            <div class="flex items-center gap-2 text-sm font-semibold">
              <span
                class="h-2 w-2 rounded-full"
                classList={{
                  "bg-[#34d399]": props.connected,
                  "bg-[#f59e0b]": !props.connected,
                }}
              />
              <span>{props.snapshot.phase}</span>
              <span class="text-[#8d99af]">·</span>
              <span class="text-[#f3d799]">{props.snapshot.locomotion.effective_frame}</span>
            </div>
            <div class="wf-mono mt-0.5 text-xs text-[#8d99af]">
              {props.snapshot.speed.toFixed(1)} м/с · {props.snapshot.topology} ·{" "}
              {props.connected ? `PID ${props.snapshot.pid || "—"}` : "демон не найден"}
            </div>
          </div>
        </div>

        <div class="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setSt("trace", (v) => !v)}
            class="cursor-pointer rounded-lg border px-3 py-2 text-xs font-medium"
            classList={{
              "border-[#f43f5e]/60 bg-[#f43f5e]/15 text-[#fda4af]": st.trace,
              "border-[#2a2f3b] bg-[#1a1d25] text-[#9aa6ba]": !st.trace,
            }}
          >
            {st.trace ? "Остановить запись" : "Записать трейс"}
          </button>
          <button
            type="button"
            onClick={() => setSt("running", false)}
            class="cursor-pointer rounded-lg border border-[#f43f5e]/40 bg-[#f43f5e]/10 px-3 py-2 text-xs font-medium text-[#fda4af] hover:bg-[#f43f5e]/20"
          >
            Экстренный стоп
          </button>
        </div>
      </div>

      {/* Left Rail + Single Focused Content Canvas */}
      <div class="grid grid-cols-1 gap-5 md:grid-cols-12">
        <aside class="flex flex-row gap-1.5 overflow-x-auto md:col-span-3 md:flex-col">
          <For each={navItems}>
            {(item) => (
              <button
                type="button"
                onClick={() => setSection(item.id)}
                class="cursor-pointer rounded-xl px-3.5 py-2.5 text-left text-[13px] font-medium whitespace-nowrap transition-colors"
                classList={{
                  "bg-[#d4a853]/15 text-[#f3d799] border border-[#d4a853]/40":
                    section() === item.id,
                  "text-[#9aa6ba] hover:bg-white/[0.04] border border-transparent":
                    section() !== item.id,
                }}
              >
                {item.label}
              </button>
            )}
          </For>
        </aside>

        <main class="rounded-2xl border border-[#2a2f3b] bg-[#13151a] p-5 md:col-span-9">
          <Switch>
            <Match when={section() === "main"}>
              <h2 class="mb-3 text-base font-semibold">Пуск и поведение в миссии</h2>
              <div class="divide-y divide-[#2a2f3b]">
                <PillSwitch
                  checked={st.director}
                  onToggle={() => setSt("director", (v) => !v)}
                  label="Автоматическое прохождение миссии"
                  hint="Бот сам ведёт по целям, взламывает консоли и идёт на выход"
                />
                <PillSwitch
                  checked={st.autoCombat}
                  onToggle={() => setSt("autoCombat", (v) => !v)}
                  label="Бить врагов по пути"
                  hint="Общий переключатель боевого режима"
                  accent="green"
                />
                <PillSwitch
                  checked={st.autoAim}
                  onToggle={() => setSt("autoAim", (v) => !v)}
                  label="Автонаведение на цель"
                  hint="Автоматический доворот камеры на врагов и решётки"
                />
                <PillSwitch
                  checked={st.autoFire}
                  onToggle={() => setSt("autoFire", (v) => !v)}
                  label="Стрелять автоматически"
                  hint="Нажимать ЛКМ и ближний бой [E] при наведении"
                  accent="amber"
                />
              </div>

              <div class="mt-4 flex flex-wrap items-center justify-between gap-2 rounded-xl bg-[#0c0d10] p-3">
                <span class="text-xs text-[#9aa6ba]">Взлом консолей</span>
                <div class="flex gap-1.5">
                  {(
                    [
                      ["auto", "Авто (шифр → вручную)"],
                      ["cipher", "Только шифр"],
                      ["manual", "Вручную"],
                    ] as const
                  ).map(([id, lbl]) => (
                    <button
                      type="button"
                      onClick={() => setSt("hackMode", id)}
                      class="cursor-pointer rounded-lg px-2.5 py-1.5 text-xs font-medium"
                      classList={{
                        "bg-[#d4a853]/20 text-[#f3d799]": st.hackMode === id,
                        "text-[#8d99af] hover:text-[#eceff4]": st.hackMode !== id,
                      }}
                    >
                      {lbl}
                    </button>
                  ))}
                </div>
              </div>
            </Match>

            <Match when={section() === "move"}>
              <h2 class="mb-3 text-base font-semibold">Движение и способности фрейма</h2>
              <div class="divide-y divide-[#2a2f3b]">
                <PillSwitch
                  checked={st.operator}
                  onToggle={() => setSt("operator", (v) => !v)}
                  label="Переход в Оператора (Void Sling)"
                  hint="По умолчанию выключено — включайте только если нужен слинк"
                />
                <PillSwitch
                  checked={st.archwing}
                  onToggle={() => setSt("archwing", (v) => !v)}
                  label="Полёт на Арчвинге"
                  hint="Автовызов в открытых мирах"
                />
                <PillSwitch
                  checked={st.kdrive}
                  onToggle={() => setSt("kdrive", (v) => !v)}
                  label="Доска K-Drive"
                />
              </div>

              <div class="mt-4 space-y-2.5">
                <div class="flex items-center justify-between">
                  <span class="text-xs font-medium text-[#9aa6ba]">Выбор способностей</span>
                  <div class="flex gap-1 rounded-lg bg-[#0c0d10] p-1">
                    {(
                      [
                        ["auto", "Автоопределение"],
                        ["manual", "Указать вручную"],
                        ["off", "Без способностей"],
                      ] as const
                    ).map(([id, lbl]) => (
                      <button
                        type="button"
                        onClick={() => setSt("frameMode", id)}
                        class="cursor-pointer rounded-md px-2.5 py-1 text-xs"
                        classList={{
                          "bg-[#d4a853]/20 text-[#f3d799]": st.frameMode === id,
                          "text-[#8d99af]": st.frameMode !== id,
                        }}
                      >
                        {lbl}
                      </button>
                    ))}
                  </div>
                </div>

                <div class="grid grid-cols-3 gap-2">
                  <For each={SUPPORTED_FRAMES}>
                    {(frame) => (
                      <button
                        type="button"
                        onClick={() => setSt("frames", frame, (v) => !v)}
                        class="cursor-pointer rounded-xl border px-3 py-2 text-xs font-medium transition-colors"
                        classList={{
                          "border-[#d4a853]/50 bg-[#d4a853]/15 text-[#f3d799]": st.frames[frame],
                          "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st.frames[frame],
                        }}
                      >
                        {frame}
                      </button>
                    )}
                  </For>
                </div>
              </div>
            </Match>

            <Match when={section() === "combat"}>
              <h2 class="mb-3 text-base font-semibold">Бой и разрешённое оружие</h2>
              <div class="divide-y divide-[#2a2f3b]">
                <PillSwitch
                  checked={st.autoCombat}
                  onToggle={() => setSt("autoCombat", (v) => !v)}
                  label="Боевой режим"
                  accent="green"
                />
                <PillSwitch
                  checked={st.autoAim}
                  onToggle={() => setSt("autoAim", (v) => !v)}
                  label="Автонаведение камеры"
                />
                <PillSwitch
                  checked={st.autoFire}
                  onToggle={() => setSt("autoFire", (v) => !v)}
                  label="Автоматическая стрельба"
                  accent="amber"
                />
              </div>

              <div class="mt-4">
                <div class="mb-2 text-xs text-[#9aa6ba]">Чем можно атаковать</div>
                <div class="grid grid-cols-3 gap-2">
                  <button
                    type="button"
                    onClick={() => setSt("primary", (v) => !v)}
                    class="cursor-pointer rounded-xl border py-2.5 text-xs font-medium"
                    classList={{
                      "border-[#34d399]/50 bg-[#34d399]/15 text-[#34d399]": st.primary,
                      "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st.primary,
                    }}
                  >
                    Основное оружие
                  </button>
                  <button
                    type="button"
                    onClick={() => setSt("secondary", (v) => !v)}
                    class="cursor-pointer rounded-xl border py-2.5 text-xs font-medium"
                    classList={{
                      "border-[#34d399]/50 bg-[#34d399]/15 text-[#34d399]": st.secondary,
                      "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st.secondary,
                    }}
                  >
                    Вторичное оружие
                  </button>
                  <button
                    type="button"
                    onClick={() => setSt("melee", (v) => !v)}
                    class="cursor-pointer rounded-xl border py-2.5 text-xs font-medium"
                    classList={{
                      "border-[#34d399]/50 bg-[#34d399]/15 text-[#34d399]": st.melee,
                      "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st.melee,
                    }}
                  >
                    Ближний бой [E]
                  </button>
                </div>
              </div>
            </Match>

            <Match when={section() === "radar"}>
              <h2 class="mb-3 text-base font-semibold">Объекты рядом и телеметрия</h2>
              <div class="mb-4 grid grid-cols-3 gap-2 text-center">
                <div class="rounded-xl bg-[#0c0d10] p-2.5">
                  <div class="wf-mono text-sm font-semibold">
                    {props.snapshot.counters.bullet_jumps}
                  </div>
                  <div class="text-[11px] text-[#8d99af]">Bullet Jump</div>
                </div>
                <div class="rounded-xl bg-[#0c0d10] p-2.5">
                  <div class="wf-mono text-sm font-semibold text-[#34d399]">
                    {props.snapshot.counters.wall_hits}
                  </div>
                  <div class="text-[11px] text-[#8d99af]">Удары в стены</div>
                </div>
                <div class="rounded-xl bg-[#0c0d10] p-2.5">
                  <div class="wf-mono text-sm font-semibold">
                    {props.snapshot.route.total_m.toFixed(0)} м
                  </div>
                  <div class="text-[11px] text-[#8d99af]">Длина маршрута</div>
                </div>
              </div>
              <div class="divide-y divide-[#2a2f3b] rounded-xl bg-[#0c0d10]">
                <For
                  each={
                    props.objects.items.length > 0
                      ? props.objects.items.slice(0, 8)
                      : [
                          { kind: "CaptureTarget", distance: 18.2, dy: 0.4, pos: [0, 0, 0], categories: [] },
                          { kind: "ExitMarkerInfo", distance: 84.0, dy: -1.5, pos: [0, 0, 0], categories: [] },
                        ]
                  }
                >
                  {(item) => (
                    <div class="flex items-center justify-between px-3 py-2 text-xs">
                      <span>{item.kind}</span>
                      <span class="wf-mono text-[#f3d799]">{item.distance.toFixed(1)} м</span>
                    </div>
                  )}
                </For>
              </div>
            </Match>
          </Switch>
        </main>
      </div>
    </div>
  );
};

/**
 * Variant B: "Всё на одном экране" (Zero-Tab Tactical Bento)
 * Sharp 4px corners, dense 3-column command deck, zero tab switching needed.
 */
export const VariantB: Component<PrototypeViewProps> = (props) => {
  const [st, setSt] = useProtoState(props.snapshot);

  return (
    <div class="mx-auto flex min-h-screen max-w-6xl flex-col gap-3 px-4 pt-4 pb-20 text-xs text-[#f3f4f6]">
      {/* Thin Utilitarian Status Ribbon */}
      <header class="flex flex-wrap items-center justify-between gap-3 border border-[#323640] bg-[#111317] px-3.5 py-2 rounded-[4px]">
        <div class="flex items-center gap-3">
          <span class="font-semibold tracking-wide text-[#f3d799]">WARFRAME AUTOPILOT</span>
          <span class="wf-mono text-[#8d99af]">
            {props.snapshot.phase} · {props.snapshot.speed.toFixed(1)} м/с ·{" "}
            {props.snapshot.locomotion.effective_frame}
          </span>
        </div>
        <div class="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setSt("running", (v) => !v)}
            class="cursor-pointer rounded-[4px] border px-3.5 py-1.5 font-semibold"
            classList={{
              "border-[#34d399] bg-[#34d399]/20 text-[#34d399]": st.running,
              "border-[#d4a853] bg-[#d4a853]/20 text-[#f3d799]": !st.running,
            }}
          >
            {st.running ? "ПАУЗА [F8]" : "СТАРТ [F8]"}
          </button>
          <button
            type="button"
            onClick={() => setSt("running", false)}
            class="cursor-pointer rounded-[4px] border border-[#f43f5e]/60 bg-[#f43f5e]/15 px-2.5 py-1.5 font-medium text-[#fda4af]"
          >
            СТОП
          </button>
        </div>
      </header>

      {/* 3-Column Zero-Tab Grid */}
      <div class="grid grid-cols-1 gap-3 lg:grid-cols-12">
        {/* Col 1: Combat & Weapon Controls */}
        <section class="flex flex-col gap-3 border border-[#323640] bg-[#13151a] p-3 rounded-[4px] lg:col-span-4">
          <div class="border-b border-[#2a2f3b] pb-1.5 font-semibold text-[#f3d799]">
            Бой, наведение и оружие
          </div>
          <div class="grid grid-cols-1 gap-1.5">
            {(
              [
                ["autoCombat", "Автобой", "Поиск врагов и выбор оружия"],
                ["autoAim", "Автонаведение", "Доворот прицела на цель"],
                ["autoFire", "Автострельба", "Выстрел ЛКМ / удар [E]"],
              ] as const
            ).map(([key, title, desc]) => (
              <button
                type="button"
                onClick={() => setSt(key, (v) => !v)}
                class="flex cursor-pointer items-center justify-between rounded-[4px] border px-2.5 py-2 text-left"
                classList={{
                  "border-[#d4a853]/60 bg-[#d4a853]/12 text-[#eceff4]": st[key],
                  "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st[key],
                }}
              >
                <div>
                  <div class="font-semibold">{title}</div>
                  <div class="text-[11px] text-[#8d99af]">{desc}</div>
                </div>
                <span
                  class="wf-mono rounded-[3px] px-1.5 py-0.5 text-[11px]"
                  classList={{
                    "bg-[#34d399]/20 text-[#34d399]": st[key],
                    "bg-[#1a1d25] text-[#8d99af]": !st[key],
                  }}
                >
                  {st[key] ? "ВКЛ" : "ВЫКЛ"}
                </span>
              </button>
            ))}
          </div>

          <div class="pt-1">
            <div class="mb-1.5 text-[11px] text-[#8d99af]">Слоты оружия</div>
            <div class="grid grid-cols-3 gap-1.5">
              {(
                [
                  ["primary", "Основное"],
                  ["secondary", "Пистолет"],
                  ["melee", "Ближний"],
                ] as const
              ).map(([k, lbl]) => (
                <button
                  type="button"
                  onClick={() => setSt(k, (v) => !v)}
                  class="cursor-pointer rounded-[4px] border py-1.5 font-medium"
                  classList={{
                    "border-[#34d399]/60 bg-[#34d399]/15 text-[#34d399]": st[k],
                    "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st[k],
                  }}
                >
                  {lbl}
                </button>
              ))}
            </div>
          </div>

          <div class="pt-1">
            <div class="mb-1.5 text-[11px] text-[#8d99af]">Взлом и сценарий</div>
            <div class="grid grid-cols-4 gap-1">
              <button
                type="button"
                onClick={() => setSt("director", (v) => !v)}
                class="cursor-pointer rounded-[4px] border py-1.5 text-[11px] font-medium"
                classList={{
                  "border-[#d4a853]/60 bg-[#d4a853]/15 text-[#f3d799]": st.director,
                  "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st.director,
                }}
              >
                Сценарий
              </button>
              {(["auto", "cipher", "manual"] as const).map((m) => (
                <button
                  type="button"
                  onClick={() => setSt("hackMode", m)}
                  class="cursor-pointer rounded-[4px] border py-1.5 text-[11px]"
                  classList={{
                    "border-[#d4a853]/60 bg-[#d4a853]/15 text-[#f3d799]": st.hackMode === m,
                    "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": st.hackMode !== m,
                  }}
                >
                  {m === "auto" ? "Авто" : m === "cipher" ? "Шифр" : "Ручн."}
                </button>
              ))}
            </div>
          </div>
        </section>

        {/* Col 2: Locomotion & Warframes */}
        <section class="flex flex-col gap-3 border border-[#323640] bg-[#13151a] p-3 rounded-[4px] lg:col-span-4">
          <div class="border-b border-[#2a2f3b] pb-1.5 font-semibold text-[#f3d799]">
            Передвижение и варфреймы
          </div>
          <div class="grid grid-cols-3 gap-1.5">
            {(
              [
                ["operator", "Оператор"],
                ["archwing", "Арчвинг"],
                ["kdrive", "K-Drive"],
              ] as const
            ).map(([k, lbl]) => (
              <button
                type="button"
                onClick={() => setSt(k, (v) => !v)}
                class="cursor-pointer rounded-[4px] border py-2 font-medium"
                classList={{
                  "border-[#d4a853]/60 bg-[#d4a853]/15 text-[#f3d799]": st[k],
                  "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st[k],
                }}
              >
                {lbl}
              </button>
            ))}
          </div>

          <div class="grid grid-cols-3 gap-1 bg-[#0c0d10] p-1 rounded-[4px]">
            {(
              [
                ["auto", "Авто фрейм"],
                ["manual", "Вручную"],
                ["off", "Без скиллов"],
              ] as const
            ).map(([m, lbl]) => (
              <button
                type="button"
                onClick={() => setSt("frameMode", m)}
                class="cursor-pointer rounded-[3px] py-1.5 text-[11px] font-medium"
                classList={{
                  "bg-[#d4a853]/20 text-[#f3d799]": st.frameMode === m,
                  "text-[#8d99af]": st.frameMode !== m,
                }}
              >
                {lbl}
              </button>
            ))}
          </div>

          <div class="grid grid-cols-2 gap-1.5">
            <For each={SUPPORTED_FRAMES}>
              {(frame) => (
                <button
                  type="button"
                  onClick={() => setSt("frames", frame, (v) => !v)}
                  class="flex cursor-pointer items-center justify-between rounded-[4px] border px-2.5 py-2"
                  classList={{
                    "border-[#d4a853]/50 bg-[#d4a853]/12 text-[#eceff4]": st.frames[frame],
                    "border-[#2a2f3b] bg-[#0c0d10] text-[#8d99af]": !st.frames[frame],
                  }}
                >
                  <span>{frame}</span>
                  <span class="wf-mono text-[10px]">{st.frames[frame] ? "ON" : "OFF"}</span>
                </button>
              )}
            </For>
          </div>
        </section>

        {/* Col 3: Live Telemetry & Nearby Entities */}
        <section class="flex flex-col gap-3 border border-[#323640] bg-[#13151a] p-3 rounded-[4px] lg:col-span-4">
          <div class="flex items-center justify-between border-b border-[#2a2f3b] pb-1.5">
            <span class="font-semibold text-[#f3d799]">Живая сводка</span>
            <span class="wf-mono text-[11px] text-[#34d399]">
              {props.snapshot.guardVerdict ?? "Allow"}
            </span>
          </div>
          <div class="grid grid-cols-2 gap-1.5 wf-mono text-[11px]">
            <div class="bg-[#0c0d10] px-2 py-1.5">
              Действие: <span class="text-[#f3d799]">{props.snapshot.walkAction}</span>
            </div>
            <div class="bg-[#0c0d10] px-2 py-1.5">
              Зазор: <span class="text-[#eceff4]">{props.snapshot.minClearance.toFixed(2)} м</span>
            </div>
            <div class="bg-[#0c0d10] px-2 py-1.5">
              WallHits: <span class="text-[#34d399]">{props.snapshot.counters.wall_hits}</span>
            </div>
            <div class="bg-[#0c0d10] px-2 py-1.5">
              BJ: <span class="text-[#eceff4]">{props.snapshot.counters.bullet_jumps}</span>
            </div>
          </div>

          <div class="flex-1 divide-y divide-[#2a2f3b] bg-[#0c0d10]">
            <For
              each={
                props.objects.items.length > 0
                  ? props.objects.items.slice(0, 6)
                  : [
                      { kind: "UIConsoleTrigger", distance: 1.2, dy: 0.0, pos: [0, 0, 0], categories: [] },
                      { kind: "ExitMarkerInfo", distance: 62.5, dy: -0.8, pos: [0, 0, 0], categories: [] },
                    ]
              }
            >
              {(item) => (
                <div class="flex items-center justify-between px-2.5 py-1.5">
                  <span class="truncate">{item.kind}</span>
                  <span class="wf-mono text-[11px] text-[#f3d799]">
                    {item.distance.toFixed(1)} м
                  </span>
                </div>
              )}
            </For>
          </div>
        </section>
      </div>
    </div>
  );
};

/**
 * Variant C: "Игровой док" (Compact Centered Overlay Stack + Expandable Drawer)
 * Designed around the 440px in-game overlay footprint with big tactile 2x2 action tiles.
 */
export const VariantC: Component<PrototypeViewProps> = (props) => {
  const [st, setSt] = useProtoState(props.snapshot);
  const [drawerOpen, setDrawerOpen] = createSignal(false);

  return (
    <div class="mx-auto flex min-h-screen max-w-[460px] flex-col justify-start gap-3 px-3 pt-6 pb-20 text-[#eceff4]">
      <div class="overflow-hidden rounded-2xl border border-[#2f3545] bg-[#13151a]/95">
        {/* Gold Accent Top Hairline */}
        <div class="h-0.5 w-full bg-gradient-to-r from-transparent via-[#d4a853] to-transparent" />

        {/* Status Header */}
        <div class="flex items-center justify-between px-4 py-3">
          <div>
            <div class="text-sm font-semibold">
              {props.snapshot.locomotion.effective_frame} · {props.snapshot.phase}
            </div>
            <div class="wf-mono text-[11px] text-[#8d99af]">
              {props.snapshot.speed.toFixed(1)} м/с · {props.snapshot.walkAction}
            </div>
          </div>
          <button
            type="button"
            onClick={() => setSt("running", (v) => !v)}
            class="cursor-pointer rounded-full px-4 py-1.5 text-xs font-semibold"
            classList={{
              "bg-[#34d399] text-[#08120e]": st.running,
              "bg-[#d4a853] text-[#141008]": !st.running,
            }}
          >
            {st.running ? "Пауза (F8)" : "Старт (F8)"}
          </button>
        </div>

        {/* 2x2 Tactile Big Tile Matrix */}
        <div class="grid grid-cols-2 gap-2 px-4 pb-3">
          {(
            [
              ["autoCombat", "Автобой", "Поиск целей"],
              ["autoAim", "Автонаведение", "Доворот камеры"],
              ["autoFire", "Автострельба", "ЛКМ / Ближний [E]"],
              ["director", "Автомиссия", "Цели и выход"],
            ] as const
          ).map(([key, title, sub]) => (
            <button
              type="button"
              onClick={() => setSt(key, (v) => !v)}
              class="flex cursor-pointer flex-col items-start rounded-xl border p-3 text-left transition-colors"
              classList={{
                "border-[#d4a853]/55 bg-[#d4a853]/14": st[key],
                "border-[#262b38] bg-[#1a1d26]": !st[key],
              }}
            >
              <div class="flex w-full items-center justify-between">
                <span class="text-[13px] font-semibold">{title}</span>
                <span
                  class="h-2 w-2 rounded-full"
                  classList={{
                    "bg-[#34d399]": st[key],
                    "bg-[#475066]": !st[key],
                  }}
                />
              </div>
              <span class="mt-1 text-[11px] text-[#8d99af]">{sub}</span>
            </button>
          ))}
        </div>

        {/* Compact Weapon & Transport Strip */}
        <div class="space-y-2 border-t border-[#262b38] px-4 py-3">
          <div class="flex items-center justify-between text-[11px] text-[#8d99af]">
            <span>Оружие</span>
            <div class="flex gap-1.5">
              {(
                [
                  ["primary", "Основное"],
                  ["secondary", "Вторичное"],
                  ["melee", "Ближний"],
                ] as const
              ).map(([k, lbl]) => (
                <button
                  type="button"
                  onClick={() => setSt(k, (v) => !v)}
                  class="cursor-pointer rounded-md px-2 py-1 text-[11px] font-medium"
                  classList={{
                    "bg-[#34d399]/18 text-[#34d399]": st[k],
                    "bg-[#1a1d26] text-[#8d99af]": !st[k],
                  }}
                >
                  {lbl}
                </button>
              ))}
            </div>
          </div>

          <div class="flex items-center justify-between text-[11px] text-[#8d99af]">
            <span>Транспорт</span>
            <div class="flex gap-1.5">
              {(
                [
                  ["operator", "Оператор"],
                  ["archwing", "Арчвинг"],
                  ["kdrive", "K-Drive"],
                ] as const
              ).map(([k, lbl]) => (
                <button
                  type="button"
                  onClick={() => setSt(k, (v) => !v)}
                  class="cursor-pointer rounded-md px-2 py-1 text-[11px] font-medium"
                  classList={{
                    "bg-[#d4a853]/18 text-[#f3d799]": st[k],
                    "bg-[#1a1d26] text-[#8d99af]": !st[k],
                  }}
                >
                  {lbl}
                </button>
              ))}
            </div>
          </div>
        </div>

        {/* Expandable Drawer for Frames & Details */}
        <div class="border-t border-[#262b38] px-4 py-2.5">
          <button
            type="button"
            onClick={() => setDrawerOpen((v) => !v)}
            class="flex w-full cursor-pointer items-center justify-between text-xs font-medium text-[#9aa6ba] hover:text-[#eceff4]"
          >
            <span>Фреймы, объекты и тонкие настройки</span>
            <span>{drawerOpen() ? "Скрыть ▲" : "Открыть ▼"}</span>
          </button>

          <Show when={drawerOpen()}>
            <div class="mt-3 space-y-2.5">
              <div class="grid grid-cols-3 gap-1.5">
                <For each={SUPPORTED_FRAMES}>
                  {(frame) => (
                    <button
                      type="button"
                      onClick={() => setSt("frames", frame, (v) => !v)}
                      class="cursor-pointer rounded-lg border py-1.5 text-xs"
                      classList={{
                        "border-[#d4a853]/50 bg-[#d4a853]/14 text-[#f3d799]": st.frames[frame],
                        "border-[#262b38] bg-[#0c0d10] text-[#8d99af]": !st.frames[frame],
                      }}
                    >
                      {frame}
                    </button>
                  )}
                </For>
              </div>
              <div class="flex items-center justify-between rounded-lg bg-[#0c0d10] px-3 py-2 wf-mono text-[11px] text-[#8d99af]">
                <span>BJ: {props.snapshot.counters.bullet_jumps}</span>
                <span>Hits: {props.snapshot.counters.wall_hits}</span>
                <span>Объектов: {props.snapshot.counts.objects}</span>
              </div>
            </div>
          </Show>
        </div>
      </div>
    </div>
  );
};

import { For, Show, createMemo, type Component } from "solid-js";
import {
  SUPPORTED_FRAMES,
  type CtrlPayload,
  type FrameSourceTuneValue,
  type OverlaySnapshot,
  type SupportedFrame,
  type TunePatch,
  frameToToggleField,
  frameToTuneKey,
  resolveFrameSource,
} from "../types";

export interface ControlPanelProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
  lastError: string | null;
  onCollapse: () => void;
  onCtrl: (payload: CtrlPayload) => void;
  onTune: (patch: TunePatch) => void;
}

export const ControlPanel: Component<ControlPanelProps> = (props) => {
  const sourceInfo = createMemo(() =>
    resolveFrameSource(props.snapshot.locomotion.policy.frame_source),
  );

  const selectFrameSourceMode = (mode: "auto" | "manual" | "abilities_off") => {
    let value: FrameSourceTuneValue;
    if (mode === "manual") {
      value = frameToToggleField(sourceInfo().manualFrame);
    } else {
      value = mode;
    }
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
      data-testid="control-panel"
      class="flex h-full w-full flex-col overflow-hidden rounded-xl border border-slate-700/80 bg-slate-950/92 text-xs text-slate-100 shadow-2xl backdrop-blur-md"
    >
      {/* Draggable header */}
      <header
        data-tauri-drag-region
        class="flex cursor-move items-center justify-between border-b border-slate-800 bg-slate-900/90 px-3 py-2"
      >
        <div data-tauri-drag-region class="flex items-center gap-2">
          <span
            class="h-2.5 w-2.5 rounded-full"
            classList={{
              "bg-emerald-400": props.connected && props.snapshot.attached,
              "bg-sky-400": props.connected && !props.snapshot.attached,
              "bg-amber-400 animate-pulse": !props.connected,
            }}
          />
          <span data-tauri-drag-region class="font-semibold tracking-wide text-slate-100">
            WF Overlay
          </span>
          <span class="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-slate-400">
            Insert
          </span>
        </div>
        <button
          type="button"
          aria-label="Свернуть панель"
          onClick={() => props.onCollapse()}
          class="rounded px-1.5 py-0.5 text-slate-400 transition hover:bg-slate-800 hover:text-slate-100"
        >
          ✕
        </button>
      </header>

      <div class="flex flex-1 flex-col gap-3 overflow-y-auto p-3">
        {/* Connection / Telemetry */}
        <section class="rounded-lg border border-slate-800 bg-slate-900/70 p-2.5">
          <Show
            when={props.connected}
            fallback={
              <div
                data-testid="waiting-indicator"
                class="flex items-center justify-between text-amber-300"
              >
                <span>Ожидание подключения к warframe-tas...</span>
                <span class="font-mono text-[10px] text-amber-400/80">250 ms</span>
              </div>
            }
          >
            <div class="grid grid-cols-2 gap-x-3 gap-y-1 text-[11px]">
              <div class="text-slate-400">
                Фаза:{" "}
                <span data-testid="telemetry-phase" class="font-medium text-slate-100">
                  {props.snapshot.phase}
                </span>
              </div>
              <div class="text-right text-slate-400">
                Скорость:{" "}
                <span data-testid="telemetry-speed" class="font-mono font-medium text-cyan-300">
                  {props.snapshot.speed.toFixed(1)} m/s
                </span>
              </div>
              <div class="text-slate-400">
                Фрейм:{" "}
                <span data-testid="telemetry-frame" class="font-medium text-slate-100">
                  {props.snapshot.locomotion.detected_frame}
                </span>
              </div>
              <div class="text-right text-slate-400">
                Транспорт:{" "}
                <span data-testid="telemetry-vehicle" class="font-medium text-slate-100">
                  {props.snapshot.locomotion.active_vehicle}
                </span>
              </div>
            </div>
          </Show>

          <Show when={props.lastError}>
            <div class="mt-1.5 truncate text-[10px] text-rose-400">
              {props.lastError}
            </div>
          </Show>
        </section>

        {/* Primary Controls: Start/Pause + Combat toggles */}
        <section class="flex items-center gap-2">
          <button
            type="button"
            data-testid="ctrl-walk-btn"
            onClick={() => props.onCtrl({ walk: !props.snapshot.walkOn })}
            class="flex-1 rounded-lg px-3 py-2 font-semibold transition"
            classList={{
              "bg-emerald-500/20 text-emerald-300 ring-1 ring-emerald-500/50 hover:bg-emerald-500/30":
                props.snapshot.walkOn,
              "bg-slate-800 text-slate-200 ring-1 ring-slate-700 hover:bg-slate-700":
                !props.snapshot.walkOn,
            }}
          >
            {props.snapshot.walkOn ? "Пауза (F8)" : "Старт (F8)"}
          </button>

          <button
            type="button"
            data-testid="ctrl-aim-btn"
            onClick={() => props.onCtrl({ aim: !props.snapshot.aimOn })}
            class="rounded-lg px-2.5 py-2 font-medium transition"
            classList={{
              "bg-cyan-500/20 text-cyan-300 ring-1 ring-cyan-500/50": props.snapshot.aimOn,
              "bg-slate-800 text-slate-400 ring-1 ring-slate-700 hover:text-slate-200":
                !props.snapshot.aimOn,
            }}
          >
            Бой
          </button>

          <button
            type="button"
            data-testid="ctrl-autofire-btn"
            onClick={() => props.onCtrl({ autofire: !props.snapshot.autofireOn })}
            class="rounded-lg px-2.5 py-2 font-medium transition"
            classList={{
              "bg-amber-500/20 text-amber-300 ring-1 ring-amber-500/50":
                props.snapshot.autofireOn,
              "bg-slate-800 text-slate-400 ring-1 ring-slate-700 hover:text-slate-200":
                !props.snapshot.autofireOn,
            }}
          >
            Автоогонь
          </button>
        </section>

        {/* Locomotion Modes */}
        <section class="rounded-lg border border-slate-800 bg-slate-900/70 p-2.5">
          <h2 class="mb-2 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            Способы передвижения
          </h2>

          <div class="flex flex-col gap-1.5">
            <label class="flex cursor-not-allowed items-center justify-between rounded px-1.5 py-1 text-slate-300 opacity-85">
              <span class="flex items-center gap-2">
                <input
                  type="checkbox"
                  data-testid="toggle-warframe-parkour"
                  checked={true}
                  disabled={true}
                  class="h-3.5 w-3.5 accent-emerald-500"
                />
                <span>Варфрейм (паркур)</span>
              </span>
              <span class="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-400">
                базовый фоллбэк
              </span>
            </label>

            <label class="flex cursor-pointer items-center justify-between rounded px-1.5 py-1 hover:bg-slate-800/60">
              <span class="flex items-center gap-2">
                <input
                  type="checkbox"
                  data-testid="toggle-operator"
                  checked={props.snapshot.locomotion.policy.allow_operator}
                  onChange={(e) =>
                    props.onTune({ allow_operator: e.currentTarget.checked })
                  }
                  class="h-3.5 w-3.5 accent-cyan-400"
                />
                <span>Оператор (Void Sling)</span>
              </span>
              <span class="text-[10px] text-slate-500">выкл. по умолч.</span>
            </label>

            <label class="flex cursor-pointer items-center justify-between rounded px-1.5 py-1 hover:bg-slate-800/60">
              <span class="flex items-center gap-2">
                <input
                  type="checkbox"
                  data-testid="toggle-archwing"
                  checked={props.snapshot.locomotion.policy.allow_archwing}
                  onChange={(e) =>
                    props.onTune({ allow_archwing: e.currentTarget.checked })
                  }
                  class="h-3.5 w-3.5 accent-cyan-400"
                />
                <span>Арчвинг</span>
              </span>
            </label>

            <label class="flex cursor-pointer items-center justify-between rounded px-1.5 py-1 hover:bg-slate-800/60">
              <span class="flex items-center gap-2">
                <input
                  type="checkbox"
                  data-testid="toggle-kdrive"
                  checked={props.snapshot.locomotion.policy.allow_kdrive}
                  onChange={(e) =>
                    props.onTune({ allow_kdrive: e.currentTarget.checked })
                  }
                  class="h-3.5 w-3.5 accent-cyan-400"
                />
                <span>K-Drive</span>
              </span>
            </label>
          </div>
        </section>

        {/* Warframes & Abilities */}
        <section class="rounded-lg border border-slate-800 bg-slate-900/70 p-2.5">
          <h2 class="mb-2 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            Варфреймы и способности
          </h2>

          <div class="mb-2 grid grid-cols-3 gap-1 rounded-lg bg-slate-950/80 p-1">
            <button
              type="button"
              data-testid="frame-source-auto"
              onClick={() => selectFrameSourceMode("auto")}
              class="rounded-md px-2 py-1 text-[11px] font-medium transition"
              classList={{
                "bg-cyan-500/20 text-cyan-200 ring-1 ring-cyan-500/50":
                  sourceInfo().kind === "auto",
                "text-slate-400 hover:text-slate-200": sourceInfo().kind !== "auto",
              }}
            >
              Авто
            </button>
            <button
              type="button"
              data-testid="frame-source-manual"
              onClick={() => selectFrameSourceMode("manual")}
              class="rounded-md px-2 py-1 text-[11px] font-medium transition"
              classList={{
                "bg-cyan-500/20 text-cyan-200 ring-1 ring-cyan-500/50":
                  sourceInfo().kind === "manual",
                "text-slate-400 hover:text-slate-200": sourceInfo().kind !== "manual",
              }}
            >
              Ручной
            </button>
            <button
              type="button"
              data-testid="frame-source-off"
              onClick={() => selectFrameSourceMode("abilities_off")}
              class="rounded-md px-2 py-1 text-[11px] font-medium transition"
              classList={{
                "bg-rose-500/20 text-rose-200 ring-1 ring-rose-500/50":
                  sourceInfo().kind === "abilities_off",
                "text-slate-400 hover:text-slate-200":
                  sourceInfo().kind !== "abilities_off",
              }}
            >
              Без спос.
            </button>
          </div>

          <Show when={sourceInfo().kind === "manual"}>
            <div class="mb-2">
              <select
                aria-label="Выбор варфрейма"
                data-testid="manual-frame-select"
                value={sourceInfo().manualFrame}
                onChange={(e) =>
                  selectManualFrame(e.currentTarget.value as SupportedFrame)
                }
                class="w-full rounded-md border border-slate-700 bg-slate-950 px-2 py-1.5 text-xs text-slate-100 outline-none focus:border-cyan-500"
              >
                <For each={SUPPORTED_FRAMES}>
                  {(frame) => <option value={frame}>{frame}</option>}
                </For>
              </select>
            </div>
          </Show>

          <div class="grid grid-cols-2 gap-1">
            <For each={SUPPORTED_FRAMES}>
              {(frame) => {
                const field = frameToToggleField(frame);
                return (
                  <label class="flex cursor-pointer items-center gap-2 rounded px-1.5 py-1 hover:bg-slate-800/60">
                    <input
                      type="checkbox"
                      data-testid={`toggle-frame-${field}`}
                      checked={props.snapshot.locomotion.policy.frames[field]}
                      onChange={(e) =>
                        toggleFrameAbility(frame, e.currentTarget.checked)
                      }
                      class="h-3.5 w-3.5 accent-cyan-400"
                    />
                    <span>{frame}</span>
                  </label>
                );
              }}
            </For>
          </div>
        </section>
      </div>
    </div>
  );
};

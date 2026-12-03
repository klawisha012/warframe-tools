import { For, Match, Show, Switch, createMemo, type Component, type JSX } from "solid-js";
import type {
  CtrlPayload,
  ObjectsResponse,
  OverlaySnapshot,
  OverlayTab,
  RouteResponse,
  TunePatch,
  TuneState,
} from "../types";
import {
  CloseIcon,
  CompassIcon,
  CrosshairIcon,
  FlameIcon,
  PauseIcon,
  PlayIcon,
  RadarIcon,
  RadioIcon,
  ShieldIcon,
  SlidersIcon,
  ZapIcon,
} from "./Icons";
import {
  AutorunTab,
  CombatTab,
  LiveInspector,
  LocomotionTab,
  ObjectsTab,
  TuneTab,
} from "./TabViews";

export interface ControlPanelProps {
  mode: "overlay" | "web";
  port: number;
  connected: boolean;
  snapshot: OverlaySnapshot;
  tune: TuneState;
  objects: ObjectsResponse;
  inspectorObjects: ObjectsResponse;
  objectFilter: string;
  objectCategory: string;
  objectsLoading: boolean;
  routeAudit: RouteResponse | null;
  auditingRoute: boolean;
  activeTab: OverlayTab;
  lastError: string | null;
  onSelectTab: (tab: OverlayTab) => void;
  onPortChange: (port: number) => void;
  onCollapse: () => void;
  onCtrl: (payload: CtrlPayload) => void;
  onTune: (patch: TunePatch) => void;
  onTuneReset: () => void;
  onToggleTrace: () => void;
  onCancel: () => void;
  onObjectFilterChange: (value: string) => void;
  onObjectCategoryChange: (value: string) => void;
  onRefreshObjects: () => void;
  onAuditRoute: () => void;
}

interface TabDef {
  id: OverlayTab;
  label: string;
  icon: () => JSX.Element;
}

const TABS: readonly TabDef[] = [
  { id: "locomotion", label: "Локомоция", icon: () => <ZapIcon /> },
  { id: "autorun", label: "Автоход", icon: () => <CompassIcon /> },
  { id: "combat", label: "Бой", icon: () => <ShieldIcon /> },
  { id: "objects", label: "Объекты", icon: () => <RadarIcon /> },
  { id: "tune", label: "Тюнинг", icon: () => <SlidersIcon /> },
];

export const ControlPanel: Component<ControlPanelProps> = (props) => {
  const isWeb = () => props.mode === "web";

  const statusLabel = createMemo(() => {
    if (!props.connected) return "Демон warframe-tas не подключён";
    return props.snapshot.attached
      ? "Подключено к игре Warframe"
      : "Демон активен, ожидание окна игры";
  });

  const handleTabKeyDown = (index: number, event: KeyboardEvent) => {
    let nextIndex = index;
    if (event.key === "ArrowRight") {
      nextIndex = (index + 1) % TABS.length;
    } else if (event.key === "ArrowLeft") {
      nextIndex = (index - 1 + TABS.length) % TABS.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = TABS.length - 1;
    } else {
      return;
    }
    event.preventDefault();
    const targetTab = TABS[nextIndex];
    props.onSelectTab(targetTab.id);
    document.getElementById(`tab-${targetTab.id}`)?.focus();
  };

  const renderPrimaryActions = () => (
    <section class="flex items-center gap-2">
      <button
        type="button"
        data-testid="ctrl-walk-btn"
        disabled={!props.connected}
        aria-pressed={props.snapshot.walkOn}
        onClick={() => props.onCtrl({ walk: !props.snapshot.walkOn })}
        class="wf-btn flex-1 px-3 py-2 text-xs font-semibold"
        classList={{
          "wf-btn-ok": props.snapshot.walkOn,
          "text-[var(--wf-ink)]": !props.snapshot.walkOn,
        }}
      >
        <Show when={props.snapshot.walkOn} fallback={<PlayIcon />}>
          <PauseIcon />
        </Show>
        {props.snapshot.walkOn ? "Пауза (F8)" : "Старт (F8)"}
      </button>

      <button
        type="button"
        data-testid="ctrl-aim-btn"
        disabled={!props.connected}
        aria-pressed={props.snapshot.aimOn}
        onClick={() => props.onCtrl({ aim: !props.snapshot.aimOn })}
        class="wf-btn px-2.5 py-2 text-xs font-medium"
        classList={{ "wf-btn-accent": props.snapshot.aimOn }}
      >
        <CrosshairIcon />
        Автобой
      </button>

      <button
        type="button"
        data-testid="ctrl-autofire-btn"
        disabled={!props.connected}
        aria-pressed={props.snapshot.autofireOn}
        onClick={() => props.onCtrl({ autofire: !props.snapshot.autofireOn })}
        class="wf-btn px-2.5 py-2 text-xs font-medium"
        classList={{ "wf-btn-warn": props.snapshot.autofireOn }}
      >
        <FlameIcon />
        Автоогонь
      </button>
    </section>
  );

  const renderTabBar = () => (
    <div
      aria-label="Разделы управления"
      class="flex flex-wrap gap-1"
      role="tablist"
    >
      <For each={TABS}>
        {(tab, idx) => (
          <button
            id={`tab-${tab.id}`}
            type="button"
            role="tab"
            aria-selected={props.activeTab === tab.id}
            aria-controls={`panel-${tab.id}`}
            tabIndex={props.activeTab === tab.id ? 0 : -1}
            data-testid={`tab-btn-${tab.id}`}
            onClick={() => props.onSelectTab(tab.id)}
            onKeyDown={(e) => handleTabKeyDown(idx(), e)}
            class="wf-btn flex-auto px-2 py-1.5 text-[11px] font-medium sm:flex-initial sm:px-2.5 sm:text-xs"
            classList={{ "wf-btn-accent": props.activeTab === tab.id }}
          >
            <span class={isWeb() ? "hidden sm:inline-flex" : "hidden"}>{tab.icon()}</span>
            <span>{tab.label}</span>
          </button>
        )}
      </For>
    </div>
  );

  const renderActiveTab = () => (
    <Switch>
      <Match when={props.activeTab === "locomotion"}>
        <LocomotionTab
          connected={props.connected}
          snapshot={props.snapshot}
          tune={props.tune}
          onTune={props.onTune}
        />
      </Match>
      <Match when={props.activeTab === "autorun"}>
        <AutorunTab
          connected={props.connected}
          snapshot={props.snapshot}
          tune={props.tune}
          routeAudit={props.routeAudit}
          auditingRoute={props.auditingRoute}
          onCtrl={props.onCtrl}
          onTune={props.onTune}
          onAuditRoute={props.onAuditRoute}
          onCancel={props.onCancel}
        />
      </Match>
      <Match when={props.activeTab === "combat"}>
        <CombatTab
          connected={props.connected}
          snapshot={props.snapshot}
          tune={props.tune}
          onCtrl={props.onCtrl}
          onTune={props.onTune}
        />
      </Match>
      <Match when={props.activeTab === "objects"}>
        <ObjectsTab
          connected={props.connected}
          snapshot={props.snapshot}
          objects={props.objects}
          filter={props.objectFilter}
          category={props.objectCategory}
          loading={props.objectsLoading}
          onFilterChange={props.onObjectFilterChange}
          onCategoryChange={props.onObjectCategoryChange}
          onRefresh={props.onRefreshObjects}
        />
      </Match>
      <Match when={props.activeTab === "tune"}>
        <TuneTab
          connected={props.connected}
          snapshot={props.snapshot}
          tune={props.tune}
          onTune={props.onTune}
          onTuneReset={props.onTuneReset}
          onToggleTrace={props.onToggleTrace}
        />
      </Match>
    </Switch>
  );

  return (
    <div
      data-testid="control-panel"
      class="flex w-full flex-col text-xs text-[var(--wf-ink)]"
      classList={{
        "wf-surface-panel h-full overflow-hidden rounded-xl": !isWeb(),
        "mx-auto max-w-6xl gap-4 px-4 py-5 md:px-6": isWeb(),
      }}
    >
      {/* Header / Top Command Bar */}
      <header
        data-tauri-drag-region={!isWeb() ? "" : undefined}
        class="flex flex-wrap items-center justify-between gap-2 border-[var(--wf-border)]"
        classList={{
          "cursor-move border-b bg-[var(--wf-surface)] px-3 py-2.5": !isWeb(),
          "wf-surface-panel rounded-xl px-4 py-3": isWeb(),
        }}
      >
        <div
          data-tauri-drag-region={!isWeb() ? "" : undefined}
          class="flex items-center gap-2.5"
        >
          <span
            title={statusLabel()}
            class="h-2.5 w-2.5 shrink-0 rounded-full"
            classList={{
              "bg-[var(--wf-ok)]": props.connected && props.snapshot.attached,
              "bg-[var(--wf-info)]": props.connected && !props.snapshot.attached,
              "bg-[var(--wf-warn)] wf-status-pulse": !props.connected,
            }}
          />
          <span class="sr-only">{statusLabel()}</span>
          <h1
            data-tauri-drag-region={!isWeb() ? "" : undefined}
            class="font-semibold tracking-tight text-[var(--wf-ink)]"
            classList={{ "text-sm": isWeb(), "text-xs": !isWeb() }}
          >
            WF Overlay
          </h1>
          <Show when={props.connected && props.snapshot.pid > 0}>
            <span class="wf-mono wf-well rounded-md px-1.5 py-0.5 text-[11px] text-[var(--wf-muted)]">
              PID {props.snapshot.pid}
            </span>
          </Show>
          <Show when={!isWeb()}>
            <kbd class="wf-mono wf-well rounded-md px-1.5 py-0.5 text-[10px] text-[var(--wf-subtle)]">
              Insert
            </kbd>
          </Show>
        </div>

        <div class="flex items-center gap-2">
          <Show when={isWeb()}>
            <label class="flex items-center gap-1.5 text-[11px] text-[var(--wf-muted)]">
              <span>127.0.0.1:</span>
              <input
                type="number"
                min="1"
                max="65535"
                aria-label="Порт демона warframe-tas"
                data-testid="daemon-port-input"
                value={props.port}
                onChange={(e) => {
                  const next = Number.parseInt(e.currentTarget.value, 10);
                  if (Number.isInteger(next) && next > 0 && next <= 65535) {
                    e.currentTarget.value = String(next);
                    props.onPortChange(next);
                  } else {
                    e.currentTarget.value = String(props.port);
                  }
                }}
                class="wf-input wf-mono w-20 px-2 py-1 text-xs"
              />
            </label>

            <button
              type="button"
              data-testid="web-trace-btn"
              disabled={!props.connected}
              aria-pressed={props.snapshot.traceRecording}
              onClick={() => props.onToggleTrace()}
              class="wf-btn px-2.5 py-1.5 text-xs font-medium"
              classList={{ "wf-btn-err": props.snapshot.traceRecording }}
            >
              <RadioIcon />
              {props.snapshot.traceRecording ? "Стоп трейс" : "Трейс"}
            </button>
          </Show>

          <button
            type="button"
            aria-label={isWeb() ? undefined : "Свернуть панель"}
            title={isWeb() ? "Переключиться на компактный HUD-бейдж" : "Свернуть панель"}
            data-testid="collapse-panel-btn"
            onClick={() => props.onCollapse()}
            class="wf-btn px-2 py-1 text-xs"
          >
            <Show when={isWeb()} fallback={<CloseIcon />}>
              <span>HUD (Insert)</span>
            </Show>
          </button>
        </div>
      </header>

      {/* Error Banner */}
      <Show when={props.lastError || (props.connected && props.snapshot.error)}>
        <div
          role="alert"
          data-testid="error-banner"
          class="rounded-lg border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-3 py-2 text-xs text-[#fda4af]"
          classList={{ "mx-3 mt-2": !isWeb() }}
        >
          {props.lastError || props.snapshot.error}
        </div>
      </Show>

      {/* Connection / Telemetry Summary */}
      <section
        classList={{
          "border-b border-[var(--wf-border)] bg-[var(--wf-surface)] px-3 py-2.5": !isWeb(),
          "wf-surface-card rounded-lg p-3": isWeb(),
        }}
      >
        <Show
          when={props.connected}
          fallback={
            <div
              role="status"
              data-testid="waiting-indicator"
              class="flex flex-wrap items-center justify-between gap-2 text-[#fcd34d]"
            >
              <span>
                Ожидание подключения к warframe-tas на 127.0.0.1:{props.port}...
              </span>
              <span class="wf-mono text-[11px] text-[var(--wf-muted)]">опрос 250 ms</span>
            </div>
          }
        >
          <div
            class="grid gap-2.5"
            classList={{
              "grid-cols-2": !isWeb(),
              "grid-cols-2 md:grid-cols-4": isWeb(),
            }}
          >
            <div>
              <div class="text-[11px] text-[var(--wf-subtle)]">Фаза</div>
              <div
                data-testid="telemetry-phase"
                class="mt-0.5 truncate font-semibold text-[var(--wf-ink)]"
                classList={{ "text-sm": isWeb() }}
              >
                {props.snapshot.phase}
              </div>
            </div>
            <div classList={{ "text-right": !isWeb() }}>
              <div class="text-[11px] text-[var(--wf-subtle)]">Скорость</div>
              <div
                data-testid="telemetry-speed"
                class="wf-mono mt-0.5 font-semibold text-[var(--wf-accent-text)]"
                classList={{ "text-sm": isWeb() }}
              >
                {props.snapshot.speed.toFixed(1)} m/s
              </div>
            </div>
            <div>
              <div class="text-[11px] text-[var(--wf-subtle)]">Фрейм</div>
              <div
                data-testid="telemetry-frame"
                class="mt-0.5 truncate font-semibold text-[var(--wf-ink)]"
                classList={{ "text-sm": isWeb() }}
              >
                {props.snapshot.locomotion.detected_frame}
              </div>
            </div>
            <div classList={{ "text-right": !isWeb() }}>
              <div class="text-[11px] text-[var(--wf-subtle)]">Транспорт</div>
              <div
                data-testid="telemetry-vehicle"
                class="mt-0.5 truncate font-semibold text-[var(--wf-ink)]"
                classList={{ "text-sm": isWeb() }}
              >
                {props.snapshot.locomotion.active_vehicle}
              </div>
            </div>
          </div>
        </Show>
      </section>

      {/* Main Workspace */}
      <Show
        when={isWeb()}
        fallback={
          <div class="flex flex-1 flex-col gap-2.5 overflow-y-auto p-3">
            {renderPrimaryActions()}
            {renderTabBar()}
            {renderActiveTab()}
          </div>
        }
      >
        <div class="grid grid-cols-1 items-start gap-4 lg:grid-cols-12">
          <div class="flex flex-col gap-3 lg:col-span-7">
            {renderPrimaryActions()}
            {renderTabBar()}
            {renderActiveTab()}
          </div>
          <div class="lg:col-span-5">
            <LiveInspector
              connected={props.connected}
              snapshot={props.snapshot}
              objects={props.inspectorObjects}
            />
          </div>
        </div>
      </Show>
    </div>
  );
};

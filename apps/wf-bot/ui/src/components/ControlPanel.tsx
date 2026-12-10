import {
  For,
  Match,
  Show,
  Switch,
  createMemo,
  createSignal,
  type Component,
  type JSX,
} from "solid-js";
import type {
  AbilityProfile,
  AbilitySystemConfig,
  CtrlPayload,
  EspConfig,
  EspConfigPatch,
  ObjectsResponse,
  OverlaySnapshot,
  OverlayTab,
  PortauMode,
  PortauOverridePayload,
  PortauState,
  PresetsListResponse,
  RouteResponse,
  TunePatch,
  TuneState,
} from "../types";
import { AbilitiesTab } from "./AbilitiesTab";
import {
  CardsIcon,
  CloseIcon,
  CompassIcon,
  CrosshairIcon,
  FlameIcon,
  PanelLeftCloseIcon,
  PanelLeftOpenIcon,
  PauseIcon,
  PlayIcon,
  RadarIcon,
  RadioIcon,
  ShieldIcon,
  SlidersIcon,
  SparkIcon,
  TerminalIcon,
  ZapIcon,
} from "./Icons";
import { ConsoleHackTab, MinigamesTab } from "./InterfaceTabs";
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
  espConfig: EspConfig;
  presets: PresetsListResponse;
  presetBusy: boolean;
  abilitiesConfig: AbilitySystemConfig;
  abilitiesBusy: boolean;
  portauState: PortauState;
  portauBusy: boolean;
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
  onEspPatch: (patch: EspConfigPatch) => void;
  onSavePreset: (name: string) => void;
  onLoadPreset: (name: string) => void;
  onDeletePreset: (name: string) => void;
  onUpdateAbilityProfile: (profileKey: string, profile: AbilityProfile) => void;
  onResetAbilityProfile: (profileKey: string) => void;
  onPortauSetMode: (mode: PortauMode) => void;
  onPortauRescan: () => void;
  onPortauOverride: (payload: PortauOverridePayload) => void;
  onPortauDebugFrame: () => void;
}

interface NavTabDef {
  id: OverlayTab;
  label: string;
  icon: () => JSX.Element;
}

interface NavGroupDef {
  heading?: string;
  items: readonly NavTabDef[];
}

const NAV_GROUPS: readonly NavGroupDef[] = [
  {
    items: [
      { id: "locomotion", label: "Локомоция", icon: () => <ZapIcon /> },
      { id: "autorun", label: "Автоход", icon: () => <CompassIcon /> },
      { id: "combat", label: "Бой", icon: () => <ShieldIcon /> },
      { id: "abilities", label: "Способности", icon: () => <SparkIcon /> },
    ],
  },
  {
    heading: "Интерфейс",
    items: [
      { id: "minigames", label: "Миниигры", icon: () => <CardsIcon /> },
      { id: "hacking", label: "Взлом консолей", icon: () => <TerminalIcon /> },
    ],
  },
  {
    heading: "Мониторинг",
    items: [{ id: "objects", label: "Объекты", icon: () => <RadarIcon /> }],
  },
  {
    heading: "Система",
    items: [{ id: "tune", label: "Тюнинг", icon: () => <SlidersIcon /> }],
  },
];

const FLAT_TABS: readonly NavTabDef[] = NAV_GROUPS.flatMap((group) => group.items);

export const ControlPanel: Component<ControlPanelProps> = (props) => {
  const isWeb = () => props.mode === "web";
  const [sidebarOpen, setSidebarOpen] = createSignal<boolean>(props.mode === "web");

  const statusLabel = createMemo(() => {
    if (!props.connected) return "Демон wf-bot не подключён";
    return props.snapshot.attached
      ? "Подключено к игре Warframe"
      : "Демон активен, ожидание окна игры";
  });

  const activeTabLabel = createMemo(
    () => FLAT_TABS.find((t) => t.id === props.activeTab)?.label ?? "Локомоция",
  );

  const subtitleLabel = createMemo(() => {
    if (!props.connected) return "Офлайн";
    if (!props.snapshot.attached) return "Ожидание игры";
    return props.snapshot.locomotion.effective_frame || "Warframe";
  });

  const tabBadge = (id: OverlayTab): { text: string; tone: "neutral" | "ok" | "accent" | "err" } | null => {
    if (!props.connected) return null;
    if (id === "objects") {
      if (props.espConfig.enabled) return { text: "ESP", tone: "ok" };
      if (props.snapshot.counts.objects > 0) {
        return { text: String(props.snapshot.counts.objects), tone: "neutral" };
      }
    }
    if (id === "autorun" && props.snapshot.walkOn) {
      return { text: "ON", tone: "ok" };
    }
    if (id === "combat" && (props.snapshot.autoAimOn || props.snapshot.autofireOn)) {
      return { text: "ON", tone: "accent" };
    }
    if (id === "abilities" && props.snapshot.abilities.enabled) {
      return { text: "ON", tone: "ok" };
    }
    if (id === "minigames") {
      if (props.portauState.mode === "autoplay") return { text: "AUTO", tone: "ok" };
      if (props.portauState.mode === "advisor") return { text: "ADV", tone: "accent" };
    }
    if (id === "hacking") {
      if (props.tune.hack_mode === "cipher") return { text: "ШИФР", tone: "accent" };
      if (props.tune.hack_mode === "manual") return { text: "РУЧН", tone: "neutral" };
    }
    if (id === "tune" && props.snapshot.traceRecording) {
      return { text: "REC", tone: "err" };
    }
    return null;
  };

  const handleTabKeyDown = (tabId: OverlayTab, event: KeyboardEvent) => {
    const index = FLAT_TABS.findIndex((t) => t.id === tabId);
    if (index < 0) return;
    let nextIndex = index;
    if (event.key === "ArrowDown" || event.key === "ArrowRight") {
      nextIndex = (index + 1) % FLAT_TABS.length;
    } else if (event.key === "ArrowUp" || event.key === "ArrowLeft") {
      nextIndex = (index - 1 + FLAT_TABS.length) % FLAT_TABS.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = FLAT_TABS.length - 1;
    } else {
      return;
    }
    event.preventDefault();
    const targetTab = FLAT_TABS[nextIndex];
    props.onSelectTab(targetTab.id);
    document.getElementById(`tab-${targetTab.id}`)?.focus();
  };

  const renderPrimaryActions = () => (
    <section class="flex flex-wrap items-center gap-2">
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
        aria-pressed={props.snapshot.autoAimOn}
        onClick={() => props.onCtrl({ auto_aim: !props.snapshot.autoAimOn })}
        class="wf-btn px-2.5 py-2 text-xs font-medium"
        classList={{ "wf-btn-accent": props.snapshot.autoAimOn }}
      >
        <CrosshairIcon />
        Автонаведение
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
        Автострельба
      </button>

      <button
        type="button"
        data-testid="ctrl-abilities-btn"
        disabled={!props.connected}
        aria-pressed={props.snapshot.abilities.enabled}
        onClick={() => props.onCtrl({ abilities: !props.snapshot.abilities.enabled })}
        class="wf-btn px-2.5 py-2 text-xs font-medium"
        classList={{ "wf-btn-ok": props.snapshot.abilities.enabled }}
      >
        <SparkIcon />
        Способности
      </button>
    </section>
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
      <Match when={props.activeTab === "abilities"}>
        <AbilitiesTab
          connected={props.connected}
          state={props.snapshot.abilities}
          config={props.abilitiesConfig}
          busy={props.abilitiesBusy}
          onToggleEnabled={(enabled) => props.onCtrl({ abilities: enabled })}
          onUpdateProfile={props.onUpdateAbilityProfile}
          onResetProfile={props.onResetAbilityProfile}
        />
      </Match>
      <Match when={props.activeTab === "minigames"}>
        <MinigamesTab
          connected={props.connected}
          portau={props.portauState}
          busy={props.portauBusy}
          onSetMode={props.onPortauSetMode}
          onRescan={props.onPortauRescan}
          onOverride={props.onPortauOverride}
          onDebugFrame={props.onPortauDebugFrame}
        />
      </Match>
      <Match when={props.activeTab === "hacking"}>
        <ConsoleHackTab
          connected={props.connected}
          tune={props.tune}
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
          espConfig={props.espConfig}
          onFilterChange={props.onObjectFilterChange}
          onCategoryChange={props.onObjectCategoryChange}
          onRefresh={props.onRefreshObjects}
          onEspPatch={props.onEspPatch}
        />
      </Match>
      <Match when={props.activeTab === "tune"}>
        <TuneTab
          connected={props.connected}
          snapshot={props.snapshot}
          tune={props.tune}
          presets={props.presets}
          presetBusy={props.presetBusy}
          onTune={props.onTune}
          onTuneReset={props.onTuneReset}
          onToggleTrace={props.onToggleTrace}
          onSavePreset={props.onSavePreset}
          onLoadPreset={props.onLoadPreset}
          onDeletePreset={props.onDeletePreset}
        />
      </Match>
    </Switch>
  );

  const showLabels = () => isWeb() || sidebarOpen();

  return (
    <div
      class="w-full"
      classList={{
        "h-full": !isWeb(),
        "mx-auto max-w-7xl px-3 py-4 md:px-6 md:py-5": isWeb(),
      }}
    >
      <div
        data-testid="control-panel"
        class="wf-surface-panel flex w-full overflow-hidden rounded-xl text-xs text-[var(--wf-ink)] ring-1 ring-white/[0.04]"
        classList={{
          "h-full": !isWeb(),
          "min-h-[calc(100vh-2.5rem)] shadow-2xl": isWeb(),
        }}
      >
        {/* Collapsible Charcoal Ink Sidebar */}
        <aside
          data-testid="dashboard-sidebar"
          class="flex shrink-0 flex-col overflow-hidden bg-[var(--wf-sidebar)] transition-[width,opacity] duration-200 ease-out"
          classList={{
            "w-[232px] border-r border-[var(--wf-border)] opacity-100": isWeb() && sidebarOpen(),
            "w-0 border-r-0 opacity-0 pointer-events-none": isWeb() && !sidebarOpen(),
            "w-[152px] border-r border-[var(--wf-border)]": !isWeb() && sidebarOpen(),
            "w-[46px] border-r border-[var(--wf-border)]": !isWeb() && !sidebarOpen(),
          }}
        >
          <div
            class="flex h-full flex-col"
            classList={{
              "w-[232px] p-3": isWeb(),
              "w-[152px] p-2": !isWeb() && sidebarOpen(),
              "w-[46px] items-center px-1.5 py-2": !isWeb() && !sidebarOpen(),
            }}
          >
            {/* Workspace Identity Block */}
            <div
              data-tauri-drag-region={!isWeb() ? "" : undefined}
              class="mb-4 flex items-center gap-2.5 rounded-lg px-1.5 py-1.5"
              classList={{ "justify-center px-0": !showLabels(), "cursor-move": !isWeb() }}
            >
              <div class="relative flex h-7 w-7 shrink-0 items-center justify-center rounded-[6px] bg-[var(--wf-ink)] text-[11px] font-bold tracking-tight text-[#09090b] shadow-sm">
                WF
                <span
                  title={statusLabel()}
                  class="absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full border-2 border-[var(--wf-sidebar)]"
                  classList={{
                    "bg-[var(--wf-ok)]": props.connected && props.snapshot.attached,
                    "bg-[var(--wf-info)]": props.connected && !props.snapshot.attached,
                    "bg-[var(--wf-warn)] wf-status-pulse": !props.connected,
                  }}
                />
              </div>
              <Show when={showLabels()}>
                <div class="min-w-0 flex-1">
                  <div class="truncate text-[13px] font-medium leading-none text-[var(--wf-ink)]">
                    WF Overlay
                  </div>
                  <div class="mt-1 truncate text-[11px] leading-none text-[var(--wf-subtle)]">
                    {subtitleLabel()}
                  </div>
                </div>
              </Show>
            </div>

            {/* Grouped Navigation Rail */}
            <nav
              aria-label="Разделы управления"
              aria-orientation="vertical"
              role="tablist"
              class="flex flex-1 flex-col gap-4 overflow-y-auto"
              classList={{ "items-center gap-1.5": !showLabels() }}
            >
              <For each={NAV_GROUPS}>
                {(group) => (
                  <div
                    class="flex flex-col gap-0.5"
                    classList={{ "w-full": showLabels(), "items-center gap-1": !showLabels() }}
                  >
                    <Show when={group.heading && showLabels()}>
                      <span class="mb-1 px-2.5 text-[10px] font-semibold tracking-wider text-[var(--wf-subtle)] uppercase">
                        {group.heading}
                      </span>
                    </Show>
                    <For each={group.items}>
                      {(tab) => {
                        const isActive = () => props.activeTab === tab.id;
                        const badge = () => tabBadge(tab.id);
                        return (
                          <button
                            id={`tab-${tab.id}`}
                            type="button"
                            role="tab"
                            title={showLabels() ? undefined : tab.label}
                            aria-label={showLabels() ? undefined : tab.label}
                            aria-selected={isActive()}
                            aria-controls={`panel-${tab.id}`}
                            tabIndex={isActive() ? 0 : -1}
                            data-testid={`tab-btn-${tab.id}`}
                            onClick={() => props.onSelectTab(tab.id)}
                            onKeyDown={(e) => handleTabKeyDown(tab.id, e)}
                            class="wf-nav-item relative"
                            classList={{
                              "wf-nav-item-active": isActive(),
                              "!w-8 !h-8 !justify-center !p-0": !showLabels(),
                            }}
                          >
                            <span class="flex min-w-0 items-center gap-2.5">
                              <span
                                class="shrink-0 transition-colors"
                                classList={{
                                  "text-[var(--wf-ink)]": isActive(),
                                  "text-[var(--wf-subtle)]": !isActive(),
                                }}
                              >
                                {tab.icon()}
                              </span>
                              <Show when={showLabels()}>
                                <span class="truncate text-[13px]">{tab.label}</span>
                              </Show>
                            </span>

                            <Show when={badge()}>
                              {(b) => (
                                <Show
                                  when={showLabels()}
                                  fallback={
                                    <span
                                      class="absolute top-1 right-1 h-1.5 w-1.5 rounded-full"
                                      classList={{
                                        "bg-[var(--wf-ok)]": b().tone === "ok",
                                        "bg-[var(--wf-accent)]": b().tone === "accent",
                                        "bg-[var(--wf-err)]": b().tone === "err",
                                        "bg-[var(--wf-muted)]": b().tone === "neutral",
                                      }}
                                    />
                                  }
                                >
                                  <span
                                    class="wf-mono inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-full px-1.5 text-[10px] font-medium"
                                    classList={{
                                      "bg-white/[0.08] text-[var(--wf-muted)]":
                                        b().tone === "neutral",
                                      "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]":
                                        b().tone === "ok",
                                      "bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]":
                                        b().tone === "accent",
                                      "bg-[var(--wf-err-soft)] text-[#fda4af]":
                                        b().tone === "err",
                                    }}
                                  >
                                    {b().text}
                                  </span>
                                </Show>
                              )}
                            </Show>
                          </button>
                        );
                      }}
                    </For>
                  </div>
                )}
              </For>
            </nav>

            {/* Bottom Pinned Controls */}
            <div
              class="mt-auto flex flex-col gap-1 border-t border-[var(--wf-border)] pt-3"
              classList={{ "items-center pt-2": !showLabels() }}
            >
              <Show when={isWeb()}>
                <button
                  type="button"
                  data-testid="web-trace-btn"
                  disabled={!props.connected}
                  aria-pressed={props.snapshot.traceRecording}
                  onClick={() => props.onToggleTrace()}
                  class="wf-nav-item text-[12px] disabled:cursor-not-allowed disabled:opacity-45"
                  classList={{
                    "!bg-[var(--wf-err-soft)] !text-[#fda4af]": props.snapshot.traceRecording,
                  }}
                >
                  <span class="flex items-center gap-2.5">
                    <RadioIcon />
                    <span>{props.snapshot.traceRecording ? "Стоп трейс" : "Запись трейса"}</span>
                  </span>
                  <Show when={props.snapshot.traceRecording}>
                    <span class="h-2 w-2 rounded-full bg-[var(--wf-err)] wf-status-pulse" />
                  </Show>
                </button>
              </Show>

              <Show when={showLabels()}>
                <div class="flex items-center justify-between px-2.5 py-1 text-[11px] text-[var(--wf-subtle)]">
                  <span class="wf-mono truncate">127.0.0.1:{props.port}</span>
                  <Show when={props.connected && props.snapshot.pid > 0}>
                    <span class="wf-mono text-[10px] text-[var(--wf-muted)]">
                      PID {props.snapshot.pid}
                    </span>
                  </Show>
                </div>
              </Show>
            </div>
          </div>
        </aside>

        {/* Right Workspace Column */}
        <div class="flex min-w-0 flex-1 flex-col bg-[var(--wf-workspace)]">
          {/* Top Breadcrumb Bar */}
          <header
            data-tauri-drag-region={!isWeb() ? "" : undefined}
            class="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--wf-border)] bg-[var(--wf-panel)]"
            classList={{
              "h-12 px-4": isWeb(),
              "h-10 cursor-move px-2.5": !isWeb(),
            }}
          >
            <div
              data-tauri-drag-region={!isWeb() ? "" : undefined}
              class="flex min-w-0 items-center gap-2"
            >
              <button
                type="button"
                data-testid="sidebar-toggle-btn"
                aria-expanded={sidebarOpen()}
                aria-label={sidebarOpen() ? "Скрыть боковую панель" : "Показать боковую панель"}
                title={sidebarOpen() ? "Скрыть боковую панель" : "Показать боковую панель"}
                onClick={() => setSidebarOpen((prev) => !prev)}
                class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-[var(--wf-muted)] transition-colors hover:bg-white/[0.06] hover:text-[var(--wf-ink)]"
              >
                <Show when={sidebarOpen()} fallback={<PanelLeftOpenIcon class="h-4 w-4" />}>
                  <PanelLeftCloseIcon class="h-4 w-4" />
                </Show>
              </button>

              <div
                data-testid="active-breadcrumb"
                data-tauri-drag-region={!isWeb() ? "" : undefined}
                class="flex min-w-0 items-center gap-1.5 text-[13px]"
              >
                <Show when={isWeb()}>
                  <span class="truncate text-[var(--wf-subtle)]">WF Overlay</span>
                  <span class="text-[var(--wf-subtle)]/60">/</span>
                </Show>
                <span class="truncate font-medium text-[var(--wf-ink)]">{activeTabLabel()}</span>
              </div>
              <span class="sr-only">{statusLabel()}</span>
            </div>

            <div class="flex shrink-0 items-center gap-2">
              <Show when={isWeb()}>
                <label class="hidden items-center gap-1.5 rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2 py-1 text-[11px] text-[var(--wf-subtle)] sm:flex">
                  <span class="wf-mono">127.0.0.1:</span>
                  <input
                    type="number"
                    min="1"
                    max="65535"
                    aria-label="Порт демона wf-bot"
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
                    class="wf-mono w-14 bg-transparent text-xs text-[var(--wf-ink)] outline-none"
                  />
                </label>
              </Show>

              <Show when={!isWeb()}>
                <kbd class="wf-mono rounded border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-1.5 py-0.5 text-[10px] text-[var(--wf-subtle)]">
                  Insert
                </kbd>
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

          {/* Workspace Scrollable Frame */}
          <div
            class="flex flex-1 flex-col overflow-y-auto"
            classList={{
              "gap-4 p-4 md:p-6": isWeb(),
              "gap-2.5 p-2.5": !isWeb(),
            }}
          >
            {/* Error Banner */}
            <Show when={props.lastError || (props.connected && props.snapshot.error)}>
              <div
                role="alert"
                data-testid="error-banner"
                class="rounded-lg border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-3 py-2 text-xs text-[#fda4af]"
              >
                {props.lastError || props.snapshot.error}
              </div>
            </Show>

            {/* Telemetry Summary Cards */}
            <Show
              when={props.connected}
              fallback={
                <section
                  role="status"
                  data-testid="waiting-indicator"
                  class="wf-surface-card flex flex-wrap items-center justify-between gap-2 rounded-xl px-3.5 py-2.5 text-[#fcd34d]"
                >
                  <span>
                    Ожидание подключения к wf-bot на 127.0.0.1:{props.port}...
                  </span>
                  <span class="wf-mono text-[11px] text-[var(--wf-subtle)]">опрос 250 ms</span>
                </section>
              }
            >
              <section
                class="grid gap-2.5"
                classList={{
                  "grid-cols-2": !isWeb(),
                  "grid-cols-2 md:grid-cols-4": isWeb(),
                }}
              >
                <div class="wf-surface-card rounded-xl px-3 py-2.5">
                  <div class="text-[11px] text-[var(--wf-subtle)]">Фаза</div>
                  <div
                    data-testid="telemetry-phase"
                    class="mt-1 truncate font-semibold text-[var(--wf-ink)]"
                    classList={{ "text-sm": isWeb() }}
                  >
                    {props.snapshot.phase}
                  </div>
                </div>
                <div class="wf-surface-card rounded-xl px-3 py-2.5">
                  <div class="text-[11px] text-[var(--wf-subtle)]">Скорость</div>
                  <div
                    data-testid="telemetry-speed"
                    class="wf-mono mt-1 font-semibold text-[var(--wf-accent-text)]"
                    classList={{ "text-sm": isWeb() }}
                  >
                    {props.snapshot.speed.toFixed(1)} m/s
                  </div>
                </div>
                <div class="wf-surface-card rounded-xl px-3 py-2.5">
                  <div class="text-[11px] text-[var(--wf-subtle)]">Фрейм</div>
                  <div
                    data-testid="telemetry-frame"
                    class="mt-1 truncate font-semibold text-[var(--wf-ink)]"
                    classList={{ "text-sm": isWeb() }}
                  >
                    {props.snapshot.locomotion.detected_frame}
                  </div>
                </div>
                <div class="wf-surface-card rounded-xl px-3 py-2.5">
                  <div class="text-[11px] text-[var(--wf-subtle)]">Транспорт</div>
                  <div
                    data-testid="telemetry-vehicle"
                    class="mt-1 truncate font-semibold text-[var(--wf-ink)]"
                    classList={{ "text-sm": isWeb() }}
                  >
                    {props.snapshot.locomotion.active_vehicle}
                  </div>
                </div>
              </section>
            </Show>

            {/* Primary Actions + Active View (+ LiveInspector in Web) */}
            <Show
              when={isWeb()}
              fallback={
                <div class="flex flex-col gap-2.5">
                  {renderPrimaryActions()}
                  {renderActiveTab()}
                </div>
              }
            >
              <div class="grid grid-cols-1 items-start gap-4 lg:grid-cols-12">
                <div class="flex flex-col gap-3 lg:col-span-7">
                  {renderPrimaryActions()}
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
        </div>
      </div>
    </div>
  );
};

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
  ChatConfigPayload,
  ChatFeed,
  ChatSendPayload,
  ChatState,
  CtrlPayload,
  EspConfig,
  EspConfigPatch,
  MarketScanState,
  MiningState,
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
  WorkspaceSection,
} from "../types";
import { AbilitiesTab } from "./AbilitiesTab";
import { ChatTab } from "./ChatTab";
import {
  CardsIcon,
  ChatIcon,
  CloseIcon,
  CompassIcon,
  CrosshairIcon,
  FlameIcon,
  MarketIcon,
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
import { MarketTab } from "./MarketTab";
import {
  AutorunTab,
  CombatTab,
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
  miningState: MiningState;
  miningBusy: boolean;
  chatState: ChatState;
  chatFeed: ChatFeed;
  chatBusy: boolean;
  marketState: MarketScanState;
  activeSection: WorkspaceSection;
  activeTab: OverlayTab;
  lastError: string | null;
  onSelectSection: (section: WorkspaceSection) => void;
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
  onMiningSetEnabled: (enabled: boolean) => void;
  onChatUpdateConfig: (payload: ChatConfigPayload) => void;
  onChatSendNow: (payload: ChatSendPayload) => void;
  onChatRefreshFeed: () => void;
  onMarketStateChange: (next: MarketScanState) => void;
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
      { id: "chat", label: "Чат", icon: () => <ChatIcon /> },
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
  const [sidebarOpen, setSidebarOpen] = createSignal<boolean>(true);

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
      if (props.miningState.enabled) return { text: "MINE", tone: "ok" };
    }
    if (id === "hacking") {
      if (props.tune.hack_mode === "cipher") return { text: "ШИФР", tone: "accent" };
      if (props.tune.hack_mode === "manual") return { text: "РУЧН", tone: "neutral" };
    }
    if (id === "chat" && props.chatState.enabled) {
      return { text: "AUTO", tone: "ok" };
    }
    if (id === "tune" && props.snapshot.traceRecording) {
      return { text: "REC", tone: "err" };
    }
    return null;
  };

  const tradeBadge = createMemo((): { text: string; tone: "neutral" | "ok" | "accent" } | null => {
    if (!props.connected) return null;
    if (props.marketState.running) return { text: "SCAN", tone: "ok" };
    if (props.marketState.ws.subscribed_orders) return { text: "WS", tone: "ok" };
    if (props.marketState.priced_items > 0) {
      return { text: String(props.marketState.priced_items), tone: "neutral" };
    }
    return null;
  });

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
          mining={props.miningState}
          miningBusy={props.miningBusy}
          onSetMode={props.onPortauSetMode}
          onRescan={props.onPortauRescan}
          onOverride={props.onPortauOverride}
          onDebugFrame={props.onPortauDebugFrame}
          onMiningSetEnabled={props.onMiningSetEnabled}
        />
      </Match>
      <Match when={props.activeTab === "hacking"}>
        <ConsoleHackTab
          connected={props.connected}
          tune={props.tune}
          onTune={props.onTune}
        />
      </Match>
      <Match when={props.activeTab === "chat"}>
        <ChatTab
          connected={props.connected}
          chat={props.chatState}
          feed={props.chatFeed}
          busy={props.chatBusy}
          onUpdateConfig={props.onChatUpdateConfig}
          onSendNow={props.onChatSendNow}
          onRefreshFeed={props.onChatRefreshFeed}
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
        class="wf-surface-panel flex w-full overflow-hidden rounded-xl text-xs text-[var(--wf-ink)] ring-1 ring-white/[0.04] shadow-2xl"
        classList={{
          "h-full": !isWeb(),
          "min-h-[calc(100vh-2.5rem)]": isWeb(),
        }}
      >
        {/* Collapsible Charcoal Ink Sidebar (Bot workspace only) */}
        <Show when={props.activeSection === "bot"}>
          <aside
            data-testid="dashboard-sidebar"
            class="flex shrink-0 flex-col overflow-hidden bg-[var(--wf-sidebar)] transition-[width,opacity] duration-200 ease-out"
            classList={{
              "w-[232px] border-r border-[var(--wf-border)] opacity-100": sidebarOpen(),
              "w-0 border-r-0 opacity-0 pointer-events-none": !sidebarOpen(),
            }}
          >
          <div class="flex h-full w-[232px] flex-col p-3">
            {/* Workspace Identity Block */}
            <div
              data-tauri-drag-region={!isWeb() ? "" : undefined}
              class="mb-4 flex items-center gap-2.5 rounded-lg px-1.5 py-1.5"
              classList={{ "cursor-move": !isWeb() }}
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
              <div class="min-w-0 flex-1">
                <div class="truncate text-[13px] font-medium leading-none text-[var(--wf-ink)]">
                  WF Overlay
                </div>
                <div class="mt-1 truncate text-[11px] leading-none text-[var(--wf-subtle)]">
                  {subtitleLabel()}
                </div>
              </div>
            </div>

            {/* Grouped Navigation Rail */}
            <nav
              aria-label="Разделы управления"
              aria-orientation="vertical"
              role="tablist"
              class="flex flex-1 flex-col gap-4 overflow-y-auto"
            >
              <For each={NAV_GROUPS}>
                {(group) => (
                  <div class="flex w-full flex-col gap-0.5">
                    <Show when={group.heading}>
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
                            aria-selected={isActive()}
                            aria-controls={`panel-${tab.id}`}
                            tabIndex={isActive() ? 0 : -1}
                            data-testid={`tab-btn-${tab.id}`}
                            onClick={() => props.onSelectTab(tab.id)}
                            onKeyDown={(e) => handleTabKeyDown(tab.id, e)}
                            class="wf-nav-item relative"
                            classList={{
                              "wf-nav-item-active": isActive(),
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
                              <span class="truncate text-[13px]">{tab.label}</span>
                            </span>

                            <Show when={badge()}>
                              {(b) => (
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
            <div class="mt-auto flex flex-col gap-1 border-t border-[var(--wf-border)] pt-3">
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

              <div class="flex items-center justify-between px-2.5 py-1 text-[11px] text-[var(--wf-subtle)]">
                <span class="wf-mono truncate">127.0.0.1:{props.port}</span>
                <Show when={props.connected && props.snapshot.pid > 0}>
                  <span class="wf-mono text-[10px] text-[var(--wf-muted)]">
                    PID {props.snapshot.pid}
                  </span>
                </Show>
              </div>
            </div>
          </div>
        </aside>
        </Show>

        {/* Right Workspace Column */}
        <div class="flex min-w-0 flex-1 flex-col bg-[var(--wf-workspace)]">
          {/* Top Breadcrumb & Workspace Section Switcher Bar */}
          <header
            data-tauri-drag-region={!isWeb() ? "" : undefined}
            class="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-[var(--wf-border)] bg-[var(--wf-panel)] px-4"
            classList={{ "cursor-move": !isWeb() }}
          >
            <div
              data-tauri-drag-region={!isWeb() ? "" : undefined}
              class="flex min-w-0 items-center gap-2.5"
            >
              <Show when={props.activeSection === "bot"}>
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
              </Show>

              {/* Top-Level Workspace Switcher: Bot vs Trade (AlecaFrame) */}
              <div
                role="tablist"
                aria-label="Разделы приложения"
                class="wf-well flex shrink-0 items-center gap-0.5 rounded-lg p-0.5"
              >
                <button
                  type="button"
                  role="tab"
                  data-testid="section-btn-bot"
                  aria-selected={props.activeSection === "bot"}
                  onClick={() => props.onSelectSection("bot")}
                  class="wf-btn px-2.5 py-1 text-[11px] font-medium"
                  classList={{
                    "wf-btn-accent": props.activeSection === "bot",
                    "border-transparent bg-transparent text-[var(--wf-muted)]":
                      props.activeSection !== "bot",
                  }}
                >
                  <ZapIcon />
                  <span>Бот</span>
                </button>
                <button
                  type="button"
                  role="tab"
                  data-testid="section-btn-trade"
                  aria-selected={props.activeSection === "trade"}
                  onClick={() => props.onSelectSection("trade")}
                  class="wf-btn px-2.5 py-1 text-[11px] font-medium"
                  classList={{
                    "wf-btn-accent": props.activeSection === "trade",
                    "border-transparent bg-transparent text-[var(--wf-muted)]":
                      props.activeSection !== "trade",
                  }}
                >
                  <MarketIcon />
                  <span>Торговля</span>
                  <Show when={tradeBadge()}>
                    {(b) => (
                      <span
                        class="wf-mono ml-0.5 inline-flex h-[16px] min-w-[16px] items-center justify-center rounded-full px-1 text-[9px] font-semibold"
                        classList={{
                          "bg-white/[0.08] text-[var(--wf-muted)]": b().tone === "neutral",
                          "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]": b().tone === "ok",
                          "bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]":
                            b().tone === "accent",
                        }}
                      >
                        {b().text}
                      </span>
                    )}
                  </Show>
                </button>
              </div>

              <div
                data-testid="active-breadcrumb"
                data-tauri-drag-region={!isWeb() ? "" : undefined}
                class="hidden min-w-0 items-center gap-1.5 text-[13px] sm:flex"
              >
                <span class="truncate text-[var(--wf-subtle)]">WF Overlay</span>
                <span class="text-[var(--wf-subtle)]/60">/</span>
                <span class="truncate font-medium text-[var(--wf-ink)]">
                  {props.activeSection === "trade" ? "Торговля" : activeTabLabel()}
                </span>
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
                aria-label={isWeb() ? undefined : "Скрыть панель"}
                title={isWeb() ? "Переключиться на компактный HUD-бейдж" : "Скрыть панель (Insert)"}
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
            class="flex flex-1 flex-col gap-4 overflow-y-auto"
            classList={{
              "p-4 md:p-6": props.activeSection === "bot",
              "p-0": props.activeSection === "trade",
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

            {/* Offline Waiting Indicator */}
            <Show when={!props.connected}>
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
            </Show>

            {/* Primary Actions + Active View (Bot) OR Dedicated Full-Width Trade Section */}
            <Show
              when={props.activeSection === "bot"}
              fallback={
                <div data-testid="trade-workspace-section" class="flex min-h-0 flex-1 flex-col">
                  <MarketTab
                    connected={props.connected}
                    port={props.port}
                    scanState={props.marketState}
                    onStateChange={props.onMarketStateChange}
                  />
                </div>
              }
            >
              <div class="flex flex-col gap-3">
                {renderPrimaryActions()}
                {renderActiveTab()}
              </div>
            </Show>
          </div>
        </div>
      </div>
    </div>
  );
};

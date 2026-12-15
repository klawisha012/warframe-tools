import {
  Show,
  batch,
  createEffect,
  createSignal,
  onCleanup,
  onMount,
  type Component,
} from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import {
  DEFAULT_DAEMON_PORT,
  POLL_INTERVAL_MS,
  deleteAbilityProfile,
  fetchChatFeed,
  fetchChatState,
  fetchEspConfig,
  fetchKeybinds,
  fetchMarketStatus,
  fetchMiningState,
  fetchObjects,
  fetchPortauState,
  fetchRouteAudit,
  fetchState,
  fetchTune,
  getAbilities,
  postCancel,
  postChatConfig,
  postChatSend,
  postCtrl,
  postEspConfig,
  postKeybinds,
  postKeybindsCapture,
  postKeybindsReset,
  postMiningEnabled,
  postPortauDebugFrame,
  postPortauMode,
  postPortauOverride,
  postPortauRescan,
  postTrace,
  postTune,
  updateAbilities,
} from "./api";
import { ControlPanel } from "./components/ControlPanel";
import { HudBadge } from "./components/HudBadge";
import { keyboardEventToKeyName } from "./components/TabViews";
import {
  getDaemonPort,
  isTauriRuntime,
  listenOverlayModeChanged,
  setOverlayExpanded,
} from "./tauriBridge";
import {
  type AbilityProfile,
  type AbilitySystemConfig,
  type ChatConfigPayload,
  type ChatFeed,
  type ChatSendPayload,
  type ChatState,
  type CtrlPayload,
  type EspConfig,
  type EspConfigPatch,
  type KeybindsConfig,
  type KeybindsPatch,
  type MarketScanState,
  type MiningState,
  type ObjectsResponse,
  type OverlaySnapshot,
  type OverlayTab,
  type PortauMode,
  type PortauOverridePayload,
  type PortauState,
  type RouteResponse,
  type TunePatch,
  type TuneState,
  type WorkspaceSection,
  defaultAbilitySystemConfig,
  defaultChatFeed,
  defaultChatState,
  defaultEspConfig,
  defaultKeybindsConfig,
  defaultMarketScanState,
  defaultMiningState,
  defaultOverlaySnapshot,
  defaultPortauState,
  defaultTuneState,
} from "./types";

const STORED_PORT_KEY = "wf-overlay:daemon-port";
const FILTER_DEBOUNCE_MS = 150;

function readStoredPort(): number | null {
  try {
    const raw = window.localStorage.getItem(STORED_PORT_KEY);
    if (!raw) return null;
    const parsed = Number.parseInt(raw, 10);
    return Number.isInteger(parsed) && parsed > 0 && parsed <= 65535 ? parsed : null;
  } catch {
    return null;
  }
}

export interface AppProps {
  initialExpanded?: boolean;
  pollIntervalMs?: number;
}

export const App: Component<AppProps> = (props) => {
  const tauri = isTauriRuntime();
  const [port, setPort] = createSignal<number>(
    (!tauri ? readStoredPort() : null) ?? DEFAULT_DAEMON_PORT,
  );
  const [expanded, setExpanded] = createSignal<boolean>(props.initialExpanded ?? !tauri);
  const [activeSection, setActiveSection] = createSignal<WorkspaceSection>("bot");
  const [activeTab, setActiveTab] = createSignal<OverlayTab>("locomotion");
  const [connected, setConnected] = createSignal<boolean>(false);
  const [lastError, setLastError] = createSignal<string | null>(null);
  const [snapshot, setSnapshot] = createStore<OverlaySnapshot>(defaultOverlaySnapshot());
  const [tune, setTune] = createStore<TuneState>(defaultTuneState());
  const [objects, setObjects] = createSignal<ObjectsResponse>({ total_matched: 0, items: [] });
  const [objectFilter, setObjectFilter] = createSignal<string>("");
  const [debouncedFilter, setDebouncedFilter] = createSignal<string>("");
  const [objectCategory, setObjectCategory] = createSignal<string>("all");
  const [objectsLoading, setObjectsLoading] = createSignal<boolean>(false);
  const [routeAudit, setRouteAudit] = createSignal<RouteResponse | null>(null);
  const [auditingRoute, setAuditingRoute] = createSignal<boolean>(false);
  const [espConfig, setEspConfig] = createSignal<EspConfig>(defaultEspConfig());
  const [keybinds, setKeybinds] = createSignal<KeybindsConfig>(defaultKeybindsConfig());
  const [keybindsBusy, setKeybindsBusy] = createSignal<boolean>(false);
  const [capturingKeybind, setCapturingKeybind] = createSignal<boolean>(false);
  const [abilitiesConfig, setAbilitiesConfig] = createSignal<AbilitySystemConfig>(
    defaultAbilitySystemConfig(),
  );
  const [abilitiesBusy, setAbilitiesBusy] = createSignal<boolean>(false);
  const [portauState, setPortauState] = createSignal<PortauState>(defaultPortauState());
  const [portauBusy, setPortauBusy] = createSignal<boolean>(false);
  const [miningState, setMiningState] = createSignal<MiningState>(defaultMiningState());
  const [miningBusy, setMiningBusy] = createSignal<boolean>(false);
  const [chatState, setChatState] = createSignal<ChatState>(defaultChatState());
  const [chatFeed, setChatFeed] = createSignal<ChatFeed>(defaultChatFeed());
  const [chatBusy, setChatBusy] = createSignal<boolean>(false);
  const [marketState, setMarketState] = createSignal<MarketScanState>(defaultMarketScanState());

  let objectsController: AbortController | null = null;
  let abilitiesController: AbortController | null = null;
  let portauController: AbortController | null = null;
  let miningController: AbortController | null = null;
  let chatController: AbortController | null = null;
  let chatFeedController: AbortController | null = null;
  let keybindsUserEdited = false;

  const reportError = (err: unknown) => {
    setLastError(err instanceof Error ? err.message : String(err));
  };

  const applyLocalCtrl = (payload: CtrlPayload) => {
    if (payload.walk !== undefined) setSnapshot("walkOn", payload.walk);
    if (payload.aim !== undefined) setSnapshot("aimOn", payload.aim);
    if (payload.auto_aim !== undefined) setSnapshot("autoAimOn", payload.auto_aim);
    if (payload.weakpoint_only !== undefined) setSnapshot("weakpointOnly", payload.weakpoint_only);
    if (payload.visible_only !== undefined) setSnapshot("visibleOnly", payload.visible_only);
    if (payload.aim_smoothness !== undefined) setSnapshot("aimSmoothness", payload.aim_smoothness);
    if (payload.aim_fov_deg !== undefined) setSnapshot("aimFovDeg", payload.aim_fov_deg);
    if (payload.combat_range_m !== undefined) setSnapshot("combatRangeM", payload.combat_range_m);
    if (payload.auto_incarnon !== undefined) setSnapshot("autoIncarnon", payload.auto_incarnon);
    if (payload.auto_ads !== undefined) setSnapshot("autoAds", payload.auto_ads);
    if (payload.autofire !== undefined) setSnapshot("autofireOn", payload.autofire);
    if (payload.abilities !== undefined) {
      setSnapshot("abilities", "enabled", payload.abilities);
      setAbilitiesConfig((prev) => ({ ...prev, enabled: payload.abilities! }));
    }
    if (payload.allow_primary !== undefined) {
      setSnapshot("loadout", "primary", payload.allow_primary);
    }
    if (payload.allow_secondary !== undefined) {
      setSnapshot("loadout", "secondary", payload.allow_secondary);
    }
    if (payload.allow_melee !== undefined) {
      setSnapshot("loadout", "melee", payload.allow_melee);
    }
    if (payload.abcurves_aim !== undefined) {
      setSnapshot("abcurves", "enabled", payload.abcurves_aim);
    }
    if (payload.abcurves_renderer !== undefined) {
      setSnapshot("abcurves", "renderer", payload.abcurves_renderer);
    }
    if (payload.abcurves_human_start !== undefined) {
      setSnapshot("abcurves", "human_start", payload.abcurves_human_start);
    }
    if (payload.abcurves_time_scale !== undefined) {
      setSnapshot("abcurves", "time_scale", payload.abcurves_time_scale);
    }
    if (payload.abcurves_rad_per_count !== undefined) {
      setSnapshot("abcurves", "rad_per_count", payload.abcurves_rad_per_count);
    }
    if (payload.abcurves_seed !== undefined) {
      setSnapshot("abcurves", "seed", payload.abcurves_seed);
    }
    if (payload.abcurves_renderer_seed !== undefined) {
      setSnapshot("abcurves", "renderer_seed", payload.abcurves_renderer_seed);
    }
    if (payload.abcurves_reanchor_ms !== undefined) {
      setSnapshot("abcurves", "reanchor_ms", payload.abcurves_reanchor_ms);
    }
    if (payload.scenario !== undefined) {
      setSnapshot("directorEnabled", payload.scenario !== "off");
    }
  };

  const applyLocalTune = (patch: TunePatch) => {
    setTune((prev) => ({ ...prev, ...patch }));
    if (patch.allow_operator !== undefined) {
      setSnapshot("locomotion", "policy", "allow_operator", patch.allow_operator);
    }
    if (patch.allow_archwing !== undefined) {
      setSnapshot("locomotion", "policy", "allow_archwing", patch.allow_archwing);
    }
    if (patch.allow_kdrive !== undefined) {
      setSnapshot("locomotion", "policy", "allow_kdrive", patch.allow_kdrive);
    }
    if (patch.frame_source !== undefined) {
      setSnapshot("locomotion", "policy", "frame_source", patch.frame_source);
    }
    if (patch.allow_titania !== undefined) {
      setSnapshot("locomotion", "policy", "frames", "titania", patch.allow_titania);
    }
    if (patch.allow_wukong !== undefined) {
      setSnapshot("locomotion", "policy", "frames", "wukong", patch.allow_wukong);
    }
    if (patch.allow_nova !== undefined) {
      setSnapshot("locomotion", "policy", "frames", "nova", patch.allow_nova);
    }
    if (patch.allow_volt !== undefined) {
      setSnapshot("locomotion", "policy", "frames", "volt", patch.allow_volt);
    }
    if (patch.allow_gauss !== undefined) {
      setSnapshot("locomotion", "policy", "frames", "gauss", patch.allow_gauss);
    }
    if (patch.allow_zephyr !== undefined) {
      setSnapshot("locomotion", "policy", "frames", "zephyr", patch.allow_zephyr);
    }
  };

  const handleCtrl = (payload: CtrlPayload) => {
    applyLocalCtrl(payload);
    void postCtrl(port(), payload).catch(reportError);
  };

  const handleTune = (patch: TunePatch) => {
    applyLocalTune(patch);
    void postTune(port(), patch).catch(reportError);
  };

  const handleUpdateKeybinds = (patch: KeybindsPatch) => {
    keybindsUserEdited = true;
    setKeybinds((prev) => ({ ...prev, ...patch }));
    setKeybindsBusy(true);
    void postKeybinds(port(), patch)
      .then((next) => {
        batch(() => {
          setKeybinds(next);
          setLastError(null);
          setKeybindsBusy(false);
        });
      })
      .catch((err) => {
        batch(() => {
          reportError(err);
          setKeybindsBusy(false);
        });
        void fetchKeybinds(port())
          .then((fresh) => setKeybinds(fresh))
          .catch(() => {});
      });
  };

  const handleResetKeybinds = () => {
    keybindsUserEdited = true;
    setKeybindsBusy(true);
    void postKeybindsReset(port())
      .then((next) => {
        batch(() => {
          setKeybinds(next);
          setLastError(null);
          setKeybindsBusy(false);
        });
      })
      .catch((err) => {
        batch(() => {
          reportError(err);
          setKeybindsBusy(false);
        });
      });
  };

  const handleKeybindsCaptureChange = (active: boolean) => {
    setCapturingKeybind(active);
    if (connected()) {
      void postKeybindsCapture(port(), active);
    }
  };

  const handleToggleTrace = () => {
    const next = !snapshot.traceRecording;
    setSnapshot("traceRecording", next);
    void postTrace(port(), next).catch(reportError);
  };

  const handleCancel = () => {
    setSnapshot("walkOn", false);
    setPortauState((prev) => ({ ...prev, mode: "off", esp_hint: null }));
    void postCancel(port()).catch(reportError);
  };

  const handleAuditRoute = () => {
    setAuditingRoute(true);
    void fetchRouteAudit(port())
      .then((res) => {
        setRouteAudit(res);
        setLastError(null);
      })
      .catch(reportError)
      .finally(() => setAuditingRoute(false));
  };

  const handleEspPatch = (patch: EspConfigPatch) => {
    setEspConfig((prev) => ({ ...prev, ...patch }));
    void postEspConfig(port(), patch)
      .then((next) => {
        setEspConfig(next);
        setLastError(null);
      })
      .catch(reportError);
  };

  const handleUpdateAbilityProfile = (profileKey: string, profile: AbilityProfile) => {
    batch(() => {
      setAbilitiesConfig((prev) => ({
        ...prev,
        profiles: { ...prev.profiles, [profileKey]: profile },
      }));
      for (let i = 0; i < 4; i++) {
        setSnapshot("abilities", "slots", i, "rule", profile.slots[i]);
      }
    });
    void updateAbilities(port(), { profile_key: profileKey, profile })
      .then((res) => {
        batch(() => {
          setAbilitiesConfig(res.config);
          setSnapshot("abilities", reconcile(res.state));
          setLastError(null);
        });
      })
      .catch(reportError);
  };

  const handleResetAbilityProfile = (profileKey: string) => {
    const targetPort = port();
    setAbilitiesBusy(true);
    void deleteAbilityProfile(targetPort, profileKey)
      .then(async (res) => {
        const refreshed = await getAbilities(targetPort).catch(() => null);
        batch(() => {
          setAbilitiesConfig(refreshed ? refreshed.config : res.config);
          if (refreshed) {
            setSnapshot("abilities", reconcile(refreshed.state));
          }
          setLastError(null);
        });
      })
      .catch(reportError)
      .finally(() => setAbilitiesBusy(false));
  };

  const loadPortauState = async () => {
    portauController?.abort();
    const controller = new AbortController();
    portauController = controller;
    try {
      const next = await fetchPortauState(port(), controller.signal);
      if (portauController === controller) {
        setPortauState(next);
      }
    } catch {
      // Non-fatal: older daemons or offline state keep defaults.
    }
  };

  const loadMiningState = async () => {
    miningController?.abort();
    const controller = new AbortController();
    miningController = controller;
    try {
      const next = await fetchMiningState(port(), controller.signal);
      if (miningController === controller) {
        setMiningState(next);
      }
    } catch {
      // Non-fatal: older daemons or offline state keep defaults.
    }
  };

  const handleMiningSetEnabled = (enabled: boolean) => {
    setMiningState((prev) => ({ ...prev, enabled }));
    setMiningBusy(true);
    void postMiningEnabled(port(), enabled)
      .then((next) => {
        setMiningState(next);
        setLastError(null);
      })
      .catch(reportError)
      .finally(() => setMiningBusy(false));
  };

  const loadChatState = async () => {
    chatController?.abort();
    const controller = new AbortController();
    chatController = controller;
    try {
      const next = await fetchChatState(port(), controller.signal);
      if (chatController === controller) {
        setChatState(next);
      }
    } catch {
      // Non-fatal: older daemons or offline state keep defaults.
    }
  };

  const loadChatFeed = async () => {
    chatFeedController?.abort();
    const controller = new AbortController();
    chatFeedController = controller;
    try {
      const next = await fetchChatFeed(port(), controller.signal);
      if (chatFeedController === controller) {
        setChatFeed(next);
      }
    } catch {
      // Non-fatal: older daemons or offline state keep defaults.
    }
  };

  const handleChatUpdateConfig = (payload: ChatConfigPayload) => {
    setChatBusy(true);
    void postChatConfig(port(), payload)
      .then((next) => {
        batch(() => {
          setChatState(next);
          setLastError(null);
          setChatBusy(false);
        });
      })
      .catch((err) => {
        batch(() => {
          reportError(err);
          setChatBusy(false);
        });
      });
  };

  const handleChatSendNow = (payload: ChatSendPayload) => {
    setChatBusy(true);
    void postChatSend(port(), payload)
      .then((next) => {
        batch(() => {
          setChatState(next);
          setLastError(null);
          setChatBusy(false);
        });
      })
      .catch((err) => {
        batch(() => {
          reportError(err);
          setChatBusy(false);
        });
      });
  };

  const handlePortauSetMode = (mode: PortauMode) => {
    setPortauState((prev) => ({ ...prev, mode }));
    setPortauBusy(true);
    void postPortauMode(port(), mode)
      .then((next) => {
        setPortauState(next);
        setLastError(null);
      })
      .catch(reportError)
      .finally(() => setPortauBusy(false));
  };

  const handlePortauRescan = () => {
    setPortauBusy(true);
    void postPortauRescan(port())
      .then((next) => {
        setPortauState(next);
        setLastError(null);
      })
      .catch(reportError)
      .finally(() => setPortauBusy(false));
  };

  const handlePortauOverride = (payload: PortauOverridePayload) => {
    setPortauBusy(true);
    void postPortauOverride(port(), payload)
      .then((next) => {
        setPortauState(next);
        setLastError(null);
      })
      .catch(reportError)
      .finally(() => setPortauBusy(false));
  };

  const handlePortauDebugFrame = () => {
    setPortauBusy(true);
    void postPortauDebugFrame(port())
      .then((next) => {
        setPortauState(next);
        setLastError(null);
      })
      .catch(reportError)
      .finally(() => setPortauBusy(false));
  };

  const handlePortChange = (nextPort: number) => {
    setPort(nextPort);
    try {
      window.localStorage.setItem(STORED_PORT_KEY, String(nextPort));
    } catch {
      // Ignore storage quota / privacy mode errors in browser preview.
    }
  };

  const handleCollapse = () => {
    setExpanded(false);
    void setOverlayExpanded(false).catch(() => {});
  };

  const handleExpand = () => {
    setExpanded(true);
    void setOverlayExpanded(true).catch(() => {});
  };

  const loadFilteredObjects = async () => {
    objectsController?.abort();
    const controller = new AbortController();
    objectsController = controller;
    setObjectsLoading(true);
    try {
      const res = await fetchObjects(
        port(),
        {
          filter: debouncedFilter(),
          category: objectCategory(),
          limit: 50,
        },
        controller.signal,
      );
      if (!controller.signal.aborted) {
        setObjects(res);
      }
    } catch (err: unknown) {
      if (err instanceof DOMException && err.name === "AbortError") return;
    } finally {
      if (!controller.signal.aborted) {
        setObjectsLoading(false);
      }
    }
  };

  const loadAbilities = async () => {
    abilitiesController?.abort();
    const controller = new AbortController();
    abilitiesController = controller;
    try {
      const res = await getAbilities(port(), controller.signal);
      if (!controller.signal.aborted) {
        batch(() => {
          setAbilitiesConfig(res.config);
          setSnapshot("abilities", reconcile(res.state));
        });
      }
    } catch (err: unknown) {
      if (err instanceof DOMException && err.name === "AbortError") return;
    }
  };

  createEffect(() => {
    if (connected() && expanded() && activeTab() === "minigames") {
      void loadPortauState();
      void loadMiningState();
    }
  });

  createEffect(() => {
    if (connected() && expanded() && activeTab() === "chat") {
      void loadChatState();
      void loadChatFeed();
    }
  });

  createEffect(() => {
    const raw = objectFilter();
    if (!raw) {
      setDebouncedFilter("");
      return;
    }
    const timer = window.setTimeout(() => setDebouncedFilter(raw), FILTER_DEBOUNCE_MS);
    onCleanup(() => window.clearTimeout(timer));
  });

  // Fetch filtered /objects only when the Objects tab is active.
  createEffect(() => {
    const isConnected = connected();
    const onObjectsTab = expanded() && activeTab() === "objects";
    const _filter = debouncedFilter();
    const _cat = objectCategory();
    const _port = port();
    void _filter;
    void _cat;
    void _port;
    if (!isConnected || !onObjectsTab) return;

    void loadFilteredObjects();
    onCleanup(() => objectsController?.abort());
  });

  // Refresh /abilities config and state when the Abilities tab opens.
  createEffect(() => {
    const isConnected = connected();
    const onAbilitiesTab = expanded() && activeTab() === "abilities";
    const _port = port();
    void _port;
    if (!isConnected || !onAbilitiesTab) return;

    void loadAbilities();
    onCleanup(() => abilitiesController?.abort());
  });

  onMount(() => {
    document.body.dataset.runtime = tauri ? "tauri" : "web";
    let disposed = false;
    let stateController: AbortController | null = null;
    let pollTimerId: number | null = null;
    let unlistenMode: (() => void) | null = null;
    let tuneLoadedForPort: number | null = null;
    let pollTick = 0;

    const intervalMs = props.pollIntervalMs ?? POLL_INTERVAL_MS;

    const syncTune = async (targetPort: number) => {
      try {
        const [nextTune, nextEsp, nextKeybinds, nextAbilities, nextMarket, nextChat] =
          await Promise.all([
            fetchTune(targetPort),
            fetchEspConfig(targetPort).catch(() => null),
            fetchKeybinds(targetPort).catch(() => null),
            getAbilities(targetPort).catch(() => null),
            fetchMarketStatus(targetPort).catch(() => null),
            fetchChatState(targetPort).catch(() => null),
          ]);
        if (!disposed) {
          batch(() => {
            setTune(reconcile(nextTune));
            if (nextEsp) setEspConfig(nextEsp);
            if (nextKeybinds && !keybindsUserEdited) setKeybinds(nextKeybinds);
            if (nextAbilities) setAbilitiesConfig(nextAbilities.config);
            if (nextMarket) setMarketState(nextMarket);
            if (nextChat) setChatState(nextChat);
          });
          tuneLoadedForPort = targetPort;
        }
      } catch {
        // Non-fatal: older mocks or offline state keep defaults.
      }
    };

    const scheduleNextPoll = () => {
      if (disposed) return;
      if (pollTimerId !== null) window.clearTimeout(pollTimerId);
      pollTimerId = window.setTimeout(() => {
        void pollOnce();
      }, intervalMs);
    };

    const pollOnce = async () => {
      if (disposed) return;
      const currentPort = port();
      const controller = new AbortController();
      stateController = controller;
      try {
        const next = await fetchState(currentPort, controller.signal);
        if (disposed) return;
        const justConnected = !connected() || tuneLoadedForPort !== currentPort;
        batch(() => {
          setSnapshot(reconcile(next));
          setConnected(true);
          setLastError(null);
        });
        if (justConnected) {
          void syncTune(currentPort);
        }
        pollTick += 1;
        if (expanded() && (activeTab() === "minigames" || portauState().mode !== "off")) {
          if (pollTick % 2 === 0) {
            void loadPortauState();
          }
        }
        if (expanded() && (activeTab() === "minigames" || miningState().enabled)) {
          if (pollTick % 2 === 0) {
            void loadMiningState();
          }
        }
        if (expanded() && (activeTab() === "chat" || chatState().enabled)) {
          if (pollTick % 2 === 0) {
            void loadChatState();
          }
        }
        if (pollTick % 4 === 0 && expanded()) {
          if (activeTab() === "objects") {
            void loadFilteredObjects();
          }
          if (activeTab() === "chat") {
            void loadChatFeed();
          }
          if (activeSection() !== "trade" && marketState().running) {
            void fetchMarketStatus(currentPort)
              .then((st) => {
                if (!disposed) setMarketState(st);
              })
              .catch(() => {});
          }
        }
      } catch (err: unknown) {
        if (disposed) return;
        if (err instanceof DOMException && err.name === "AbortError") return;
        setConnected(false);
      } finally {
        scheduleNextPoll();
      }
    };

    void getDaemonPort().then((resolvedPort) => {
      if (disposed) return;
      if (tauri) {
        setPort(resolvedPort);
      }
      void pollOnce();
    });

    void listenOverlayModeChanged((nextExpanded) => {
      if (!disposed) {
        setExpanded(nextExpanded);
      }
    }).then((unlisten) => {
      if (disposed) {
        unlisten();
      } else {
        unlistenMode = unlisten;
      }
    });

    const onBrowserKeyDown = (event: KeyboardEvent) => {
      if (tauri || capturingKeybind()) return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }
      const bound = (keybinds().toggle_overlay ?? "").trim();
      if (!bound) return;
      const pressed = keyboardEventToKeyName(event, true);
      if (pressed && pressed.toUpperCase() === bound.toUpperCase()) {
        setExpanded((prev) => !prev);
      }
    };
    window.addEventListener("keydown", onBrowserKeyDown);

    onCleanup(() => {
      disposed = true;
      if (pollTimerId !== null) window.clearTimeout(pollTimerId);
      stateController?.abort();
      objectsController?.abort();
      abilitiesController?.abort();
      portauController?.abort();
      miningController?.abort();
      chatController?.abort();
      chatFeedController?.abort();
      unlistenMode?.();
      window.removeEventListener("keydown", onBrowserKeyDown);
      delete document.body.dataset.runtime;
    });
  });

  const renderProductionApp = () => (
    <Show
      when={expanded()}
      fallback={
        <Show when={!tauri}>
          <div class="mx-auto max-w-sm p-6">
            <HudBadge
              connected={connected()}
              snapshot={snapshot}
              overlayHotkey={keybinds().toggle_overlay}
              interactive={true}
              onExpand={handleExpand}
            />
          </div>
        </Show>
      }
    >
      <ControlPanel
        mode={tauri ? "overlay" : "web"}
        port={port()}
        connected={connected()}
        snapshot={snapshot}
        tune={tune}
        keybinds={keybinds()}
        keybindsBusy={keybindsBusy()}
        objects={objects()}
        objectFilter={objectFilter()}
        objectCategory={objectCategory()}
        objectsLoading={objectsLoading()}
        routeAudit={routeAudit()}
        auditingRoute={auditingRoute()}
        espConfig={espConfig()}
        abilitiesConfig={abilitiesConfig()}
        abilitiesBusy={abilitiesBusy()}
        portauState={portauState()}
        portauBusy={portauBusy()}
        miningState={miningState()}
        miningBusy={miningBusy()}
        chatState={chatState()}
        chatFeed={chatFeed()}
        chatBusy={chatBusy()}
        marketState={marketState()}
        activeSection={activeSection()}
        activeTab={activeTab()}
        lastError={lastError()}
        onSelectSection={setActiveSection}
        onSelectTab={setActiveTab}
        onPortChange={handlePortChange}
        onCollapse={handleCollapse}
        onCtrl={handleCtrl}
        onTune={handleTune}
        onUpdateKeybinds={handleUpdateKeybinds}
        onResetKeybinds={handleResetKeybinds}
        onKeybindsCaptureChange={handleKeybindsCaptureChange}
        onToggleTrace={handleToggleTrace}
        onCancel={handleCancel}
        onObjectFilterChange={setObjectFilter}
        onObjectCategoryChange={setObjectCategory}
        onRefreshObjects={() => void loadFilteredObjects()}
        onAuditRoute={handleAuditRoute}
        onEspPatch={handleEspPatch}
        onUpdateAbilityProfile={handleUpdateAbilityProfile}
        onResetAbilityProfile={handleResetAbilityProfile}
        onPortauSetMode={handlePortauSetMode}
        onPortauRescan={handlePortauRescan}
        onPortauOverride={handlePortauOverride}
        onPortauDebugFrame={handlePortauDebugFrame}
        onMiningSetEnabled={handleMiningSetEnabled}
        onChatUpdateConfig={handleChatUpdateConfig}
        onChatSendNow={handleChatSendNow}
        onChatRefreshFeed={() => void loadChatFeed()}
        onMarketStateChange={setMarketState}
      />
    </Show>
  );

  return (
    <main
      class="w-full"
      classList={{
        "h-full p-1": tauri,
        "min-h-full": !tauri,
      }}
    >
      {renderProductionApp()}
    </main>
  );
};

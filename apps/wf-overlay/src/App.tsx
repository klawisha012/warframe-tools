import {
  Match,
  Show,
  Switch,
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
  fetchObjects,
  fetchRouteAudit,
  fetchState,
  fetchTune,
  postCancel,
  postCtrl,
  postTrace,
  postTune,
  postTuneReset,
} from "./api";
import { ControlPanel } from "./components/ControlPanel";
import { HudBadge } from "./components/HudBadge";
import {
  PROTOTYPE_VARIANTS,
  VariantA,
  VariantB,
  VariantC,
} from "./prototype/OverlayPrototypes";
import { PrototypeSwitcher } from "./prototype/PrototypeSwitcher";
import {
  getDaemonPort,
  isTauriRuntime,
  listenOverlayModeChanged,
  setOverlayExpanded,
} from "./tauriBridge";
import {
  type CtrlPayload,
  type ObjectsResponse,
  type OverlaySnapshot,
  type OverlayTab,
  type RouteResponse,
  type TunePatch,
  type TuneState,
  defaultOverlaySnapshot,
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
  const initialProtoVariant =
    import.meta.env.DEV && !tauri && typeof window !== "undefined"
      ? new URLSearchParams(window.location.search).get("variant")
      : null;
  const [protoVariant, setProtoVariant] = createSignal<string | null>(initialProtoVariant);

  const selectProtoVariant = (next: string) => {
    setProtoVariant(next);
    const url = new URL(window.location.href);
    url.searchParams.set("variant", next);
    window.history.replaceState(null, "", url.toString());
  };
  const [port, setPort] = createSignal<number>(
    (!tauri ? readStoredPort() : null) ?? DEFAULT_DAEMON_PORT,
  );
  const [expanded, setExpanded] = createSignal<boolean>(props.initialExpanded ?? !tauri);
  const [activeTab, setActiveTab] = createSignal<OverlayTab>("locomotion");
  const [connected, setConnected] = createSignal<boolean>(false);
  const [lastError, setLastError] = createSignal<string | null>(null);
  const [snapshot, setSnapshot] = createStore<OverlaySnapshot>(defaultOverlaySnapshot());
  const [tune, setTune] = createStore<TuneState>(defaultTuneState());
  const [objects, setObjects] = createSignal<ObjectsResponse>({ total_matched: 0, items: [] });
  const [inspectorObjects, setInspectorObjects] = createSignal<ObjectsResponse>({
    total_matched: 0,
    items: [],
  });
  const [objectFilter, setObjectFilter] = createSignal<string>("");
  const [debouncedFilter, setDebouncedFilter] = createSignal<string>("");
  const [objectCategory, setObjectCategory] = createSignal<string>("all");
  const [objectsLoading, setObjectsLoading] = createSignal<boolean>(false);
  const [routeAudit, setRouteAudit] = createSignal<RouteResponse | null>(null);
  const [auditingRoute, setAuditingRoute] = createSignal<boolean>(false);

  let objectsController: AbortController | null = null;
  let inspectorController: AbortController | null = null;

  const reportError = (err: unknown) => {
    setLastError(err instanceof Error ? err.message : String(err));
  };

  const applyLocalCtrl = (payload: CtrlPayload) => {
    if (payload.walk !== undefined) setSnapshot("walkOn", payload.walk);
    if (payload.aim !== undefined) setSnapshot("aimOn", payload.aim);
    if (payload.auto_aim !== undefined) setSnapshot("autoAimOn", payload.auto_aim);
    if (payload.autofire !== undefined) setSnapshot("autofireOn", payload.autofire);
    if (payload.allow_primary !== undefined) {
      setSnapshot("loadout", "primary", payload.allow_primary);
    }
    if (payload.allow_secondary !== undefined) {
      setSnapshot("loadout", "secondary", payload.allow_secondary);
    }
    if (payload.allow_melee !== undefined) {
      setSnapshot("loadout", "melee", payload.allow_melee);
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

  const handleTuneReset = () => {
    void postTuneReset(port())
      .then((nextTune) => {
        batch(() => {
          setTune(reconcile(nextTune));
          setLastError(null);
        });
      })
      .catch(reportError);
  };

  const handleToggleTrace = () => {
    const next = !snapshot.traceRecording;
    setSnapshot("traceRecording", next);
    void postTrace(port(), next).catch(reportError);
  };

  const handleCancel = () => {
    setSnapshot("walkOn", false);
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

  const loadInspectorObjects = async () => {
    inspectorController?.abort();
    const controller = new AbortController();
    inspectorController = controller;
    try {
      const res = await fetchObjects(port(), { limit: 8 }, controller.signal);
      if (!controller.signal.aborted) {
        setInspectorObjects(res);
      }
    } catch {
      // Non-fatal background sidebar refresh.
    }
  };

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

  // Keep Web Console's right-hand LiveInspector decoupled from ObjectsTab search filters.
  createEffect(() => {
    const isConnected = connected();
    const showInspector = !tauri && expanded();
    const _port = port();
    void _port;
    if (!isConnected || !showInspector) return;

    void loadInspectorObjects();
    onCleanup(() => inspectorController?.abort());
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
        const nextTune = await fetchTune(targetPort);
        if (!disposed) {
          setTune(reconcile(nextTune));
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
        if (pollTick % 4 === 0 && expanded()) {
          if (activeTab() === "objects") {
            void loadFilteredObjects();
          }
          if (!tauri) {
            void loadInspectorObjects();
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
      if (!tauri && event.key === "Insert") {
        setExpanded((prev) => !prev);
      }
    };
    window.addEventListener("keydown", onBrowserKeyDown);

    onCleanup(() => {
      disposed = true;
      if (pollTimerId !== null) window.clearTimeout(pollTimerId);
      stateController?.abort();
      objectsController?.abort();
      inspectorController?.abort();
      unlistenMode?.();
      window.removeEventListener("keydown", onBrowserKeyDown);
      delete document.body.dataset.runtime;
    });
  });

  const renderProductionApp = () => (
    <Show
      when={expanded()}
      fallback={
        <div classList={{ "mx-auto max-w-sm p-6": !tauri, "w-full": tauri }}>
          <HudBadge
            connected={connected()}
            snapshot={snapshot}
            interactive={!tauri}
            onExpand={handleExpand}
          />
        </div>
      }
    >
      <ControlPanel
        mode={tauri ? "overlay" : "web"}
        port={port()}
        connected={connected()}
        snapshot={snapshot}
        tune={tune}
        objects={objects()}
        inspectorObjects={inspectorObjects()}
        objectFilter={objectFilter()}
        objectCategory={objectCategory()}
        objectsLoading={objectsLoading()}
        routeAudit={routeAudit()}
        auditingRoute={auditingRoute()}
        activeTab={activeTab()}
        lastError={lastError()}
        onSelectTab={setActiveTab}
        onPortChange={handlePortChange}
        onCollapse={handleCollapse}
        onCtrl={handleCtrl}
        onTune={handleTune}
        onTuneReset={handleTuneReset}
        onToggleTrace={handleToggleTrace}
        onCancel={handleCancel}
        onObjectFilterChange={setObjectFilter}
        onObjectCategoryChange={setObjectCategory}
        onRefreshObjects={() => void loadFilteredObjects()}
        onAuditRoute={handleAuditRoute}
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
      <Show when={import.meta.env.DEV && !tauri && protoVariant() !== null} fallback={renderProductionApp()}>
        <Switch fallback={renderProductionApp()}>
          <Match when={protoVariant() === "A"}>
            <VariantA connected={connected()} snapshot={snapshot} objects={inspectorObjects()} />
          </Match>
          <Match when={protoVariant() === "B"}>
            <VariantB connected={connected()} snapshot={snapshot} objects={inspectorObjects()} />
          </Match>
          <Match when={protoVariant() === "C"}>
            <VariantC connected={connected()} snapshot={snapshot} objects={inspectorObjects()} />
          </Match>
        </Switch>
        <PrototypeSwitcher
          variants={PROTOTYPE_VARIANTS}
          current={protoVariant() ?? "A"}
          onChange={selectProtoVariant}
        />
      </Show>
    </main>
  );
};

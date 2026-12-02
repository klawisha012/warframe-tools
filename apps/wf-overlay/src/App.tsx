import { Show, batch, createSignal, onCleanup, onMount, type Component } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import {
  DEFAULT_DAEMON_PORT,
  POLL_INTERVAL_MS,
  fetchState,
  postCtrl,
  postTune,
} from "./api";
import { ControlPanel } from "./components/ControlPanel";
import { HudBadge } from "./components/HudBadge";
import {
  getDaemonPort,
  isTauriRuntime,
  listenOverlayModeChanged,
  setOverlayExpanded,
} from "./tauriBridge";
import {
  type CtrlPayload,
  type OverlaySnapshot,
  type TunePatch,
  defaultOverlaySnapshot,
} from "./types";

export interface AppProps {
  initialExpanded?: boolean;
  pollIntervalMs?: number;
}

export const App: Component<AppProps> = (props) => {
  const [port, setPort] = createSignal<number>(DEFAULT_DAEMON_PORT);
  const [expanded, setExpanded] = createSignal<boolean>(props.initialExpanded ?? false);
  const [connected, setConnected] = createSignal<boolean>(false);
  const [lastError, setLastError] = createSignal<string | null>(null);
  const [snapshot, setSnapshot] = createStore<OverlaySnapshot>(defaultOverlaySnapshot());

  const applyLocalCtrl = (payload: CtrlPayload) => {
    if (payload.walk !== undefined) setSnapshot("walkOn", payload.walk);
    if (payload.aim !== undefined) setSnapshot("aimOn", payload.aim);
    if (payload.autofire !== undefined) setSnapshot("autofireOn", payload.autofire);
  };

  const applyLocalTune = (patch: TunePatch) => {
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
    void postCtrl(port(), payload).catch((err: unknown) => {
      setLastError(err instanceof Error ? err.message : String(err));
    });
  };

  const handleTune = (patch: TunePatch) => {
    applyLocalTune(patch);
    void postTune(port(), patch).catch((err: unknown) => {
      setLastError(err instanceof Error ? err.message : String(err));
    });
  };

  const handleCollapse = () => {
    setExpanded(false);
    void setOverlayExpanded(false).catch(() => {});
  };

  onMount(() => {
    let disposed = false;
    let activeController: AbortController | null = null;
    let unlistenMode: (() => void) | null = null;

    const pollOnce = async () => {
      if (disposed) return;
      activeController?.abort();
      const controller = new AbortController();
      activeController = controller;
      try {
        const next = await fetchState(port(), controller.signal);
        if (disposed) return;
        batch(() => {
          setSnapshot(reconcile(next));
          setConnected(true);
          setLastError(null);
        });
      } catch (err: unknown) {
        if (disposed) return;
        if (err instanceof DOMException && err.name === "AbortError") return;
        setConnected(false);
      }
    };

    const intervalMs = props.pollIntervalMs ?? POLL_INTERVAL_MS;
    const timerId = window.setInterval(() => {
      void pollOnce();
    }, intervalMs);

    void getDaemonPort().then((resolvedPort) => {
      if (disposed) return;
      setPort(resolvedPort);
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
      if (!isTauriRuntime() && event.key === "Insert") {
        setExpanded((prev) => !prev);
      }
    };
    window.addEventListener("keydown", onBrowserKeyDown);

    onCleanup(() => {
      disposed = true;
      window.clearInterval(timerId);
      activeController?.abort();
      unlistenMode?.();
      window.removeEventListener("keydown", onBrowserKeyDown);
    });
  });

  return (
    <main class="h-full w-full p-1">
      <Show
        when={expanded()}
        fallback={<HudBadge connected={connected()} snapshot={snapshot} />}
      >
        <ControlPanel
          connected={connected()}
          snapshot={snapshot}
          lastError={lastError()}
          onCollapse={handleCollapse}
          onCtrl={handleCtrl}
          onTune={handleTune}
        />
      </Show>
    </main>
  );
};

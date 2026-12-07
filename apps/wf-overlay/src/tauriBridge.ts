import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { DEFAULT_DAEMON_PORT } from "./api";
import type { OverlayModeChangedPayload } from "./types";

export const MODE_CHANGED_EVENT = "overlay://mode-changed";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function getDaemonPort(): Promise<number> {
  if (!isTauriRuntime()) {
    return DEFAULT_DAEMON_PORT;
  }
  try {
    const port = await invoke<number>("get_daemon_port");
    return Number.isInteger(port) && port > 0 ? port : DEFAULT_DAEMON_PORT;
  } catch {
    return DEFAULT_DAEMON_PORT;
  }
}

export async function setOverlayExpanded(expanded: boolean): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invoke("set_overlay_expanded", { expanded });
}

export async function syncEspWindow(
  visible: boolean,
  rect: [number, number, number, number],
): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invoke("sync_esp_window", { visible, rect });
}

export async function listenOverlayModeChanged(
  handler: (expanded: boolean) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<OverlayModeChangedPayload>(MODE_CHANGED_EVENT, (event) => {
    handler(Boolean(event.payload?.expanded));
  });
}

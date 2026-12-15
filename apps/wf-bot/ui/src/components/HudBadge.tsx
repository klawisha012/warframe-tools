import { Show, createMemo, type Component } from "solid-js";
import type { OverlaySnapshot } from "../types";

export interface HudBadgeProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
  overlayHotkey?: string | null;
  interactive?: boolean;
  onExpand?: () => void;
}

function formatLocomotionLabel(snapshot: OverlaySnapshot): string {
  const { active_vehicle, active_family } = snapshot.locomotion;
  if (active_vehicle && active_vehicle !== "None") {
    return active_vehicle;
  }
  return active_family || "Parkour";
}

export const HudBadge: Component<HudBadgeProps> = (props) => {
  const statusLabel = createMemo(() => {
    if (!props.connected) return "Демон wf-bot не подключён";
    return props.snapshot.attached
      ? "Подключено к игре Warframe"
      : "Демон активен, ожидание окна игры";
  });

  return (
    <div
      data-testid="hud-badge"
      class="wf-surface-panel flex h-12 w-full items-center justify-between gap-2.5 rounded-xl px-3 text-xs text-[var(--wf-ink)] ring-1 ring-white/[0.04]"
    >
      <div class="flex min-w-0 items-center gap-2.5">
        <div class="relative flex h-7 w-7 shrink-0 items-center justify-center rounded-[6px] bg-[var(--wf-ink)] text-[10px] font-bold tracking-tight text-[#09090b]">
          WF
          <span
            data-testid="hud-connection-dot"
            title={statusLabel()}
            class="absolute -right-0.5 -bottom-0.5 h-2.5 w-2.5 rounded-full border-2 border-[var(--wf-panel)]"
            classList={{
              "bg-[var(--wf-ok)]": props.connected && props.snapshot.attached,
              "bg-[var(--wf-info)]": props.connected && !props.snapshot.attached,
              "bg-[var(--wf-warn)] wf-status-pulse": !props.connected,
            }}
          />
        </div>
        <span class="sr-only">{statusLabel()}</span>
        <div class="min-w-0">
          <div class="flex items-center gap-1.5 truncate font-medium">
            <Show
              when={props.connected}
              fallback={
                <span role="status" class="text-[#fcd34d]">
                  Ожидание wf-bot...
                </span>
              }
            >
              <span class="truncate text-[var(--wf-ink)]">{props.snapshot.phase}</span>
              <span class="text-[var(--wf-subtle)]">/</span>
              <span class="truncate text-[var(--wf-accent-text)]">
                {props.snapshot.locomotion.effective_frame}
              </span>
            </Show>
          </div>
          <Show when={props.connected}>
            <div class="flex items-center gap-2 truncate text-[11px] text-[var(--wf-muted)]">
              <span class="wf-mono">{props.snapshot.speed.toFixed(1)} m/s</span>
              <span class="truncate">{formatLocomotionLabel(props.snapshot)}</span>
            </div>
          </Show>
        </div>
      </div>

      <Show
        when={props.interactive && props.onExpand}
        fallback={
          <kbd class="wf-mono shrink-0 rounded-md border border-[var(--wf-border-strong)] bg-[var(--wf-surface)] px-1.5 py-0.5 text-[10px] text-[var(--wf-muted)]">
            {props.overlayHotkey || "Insert"}
          </kbd>
        }
      >
        <button
          type="button"
          data-testid="hud-expand-btn"
          onClick={() => props.onExpand?.()}
          class="wf-btn wf-btn-accent shrink-0 px-2.5 py-1 text-[11px] font-medium"
        >
          Открыть
        </button>
      </Show>
    </div>
  );
};

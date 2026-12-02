import { Show, type Component } from "solid-js";
import type { OverlaySnapshot } from "../types";

export interface HudBadgeProps {
  connected: boolean;
  snapshot: OverlaySnapshot;
}

function formatLocomotionLabel(snapshot: OverlaySnapshot): string {
  const { active_vehicle, active_family } = snapshot.locomotion;
  if (active_vehicle && active_vehicle !== "None") {
    return active_vehicle;
  }
  return active_family || "Parkour";
}

export const HudBadge: Component<HudBadgeProps> = (props) => {
  return (
    <div
      data-testid="hud-badge"
      class="flex h-12 w-full items-center justify-between gap-2 rounded-xl border border-slate-700/80 bg-slate-950/85 px-3 text-xs text-slate-100 shadow-lg backdrop-blur-md"
    >
      <div class="flex min-w-0 items-center gap-2">
        <span
          data-testid="hud-connection-dot"
          class="h-2.5 w-2.5 shrink-0 rounded-full"
          classList={{
            "bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.85)]":
              props.connected && props.snapshot.attached,
            "bg-sky-400": props.connected && !props.snapshot.attached,
            "bg-amber-400 animate-pulse": !props.connected,
          }}
        />
        <div class="min-w-0">
          <div class="flex items-center gap-1.5 truncate font-medium">
            <Show
              when={props.connected}
              fallback={<span class="text-amber-300">Ожидание warframe-tas...</span>}
            >
              <span class="truncate text-slate-100">{props.snapshot.phase}</span>
              <span class="text-slate-500">·</span>
              <span class="truncate text-cyan-300">
                {props.snapshot.locomotion.effective_frame}
              </span>
            </Show>
          </div>
          <Show when={props.connected}>
            <div class="truncate text-[10px] text-slate-400">
              {formatLocomotionLabel(props.snapshot)}
            </div>
          </Show>
        </div>
      </div>

      <kbd class="shrink-0 rounded border border-slate-600/80 bg-slate-800/90 px-1.5 py-0.5 font-mono text-[10px] text-slate-300">
        Insert
      </kbd>
    </div>
  );
};

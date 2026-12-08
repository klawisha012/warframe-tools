import { onCleanup, onMount, type Component } from "solid-js";
import { DEFAULT_DAEMON_PORT, fetchEspFrame } from "../api";
import { getDaemonPort, syncEspWindow } from "../tauriBridge";
import type { EspItem } from "../types";

const ACTIVE_POLL_MS = 33;
const IDLE_POLL_MS = 350;

const RARITY_COLORS: Record<string, string> = {
  common: "#D3D3D3",
  uncommon: "#70CFEF",
  rare: "#FFD778",
  unknown: "#A6BDC3",
};

function itemColor(item: EspItem, isNearest: boolean): string {
  if (isNearest) return "#FF3B30";
  if (item.categories.includes("enemies")) return "#F87171";
  return RARITY_COLORS[item.rarity] ?? RARITY_COLORS.unknown;
}

function drawEspFrame(canvas: HTMLCanvasElement, items: EspItem[]) {
  const dpr = window.devicePixelRatio || 1;
  const cssW = window.innerWidth;
  const cssH = window.innerHeight;
  const targetW = Math.max(1, Math.round(cssW * dpr));
  const targetH = Math.max(1, Math.round(cssH * dpr));
  if (canvas.width !== targetW || canvas.height !== targetH) {
    canvas.width = targetW;
    canvas.height = targetH;
  }
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, cssW, cssH);
  if (items.length === 0) return;

  ctx.font = '600 12px "Segoe UI", system-ui, sans-serif';
  ctx.textAlign = "center";
  ctx.textBaseline = "bottom";

  for (let i = 0; i < items.length; i += 1) {
    const item = items[i];
    const isNearest = i === 0;
    const x = item.x * cssW;
    const y = item.y * cssH;
    const color = itemColor(item, isNearest);
    const radius = isNearest ? 8 : 5;

    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.lineWidth = isNearest ? 2.5 : 2;
    ctx.strokeStyle = "rgba(0, 0, 0, 0.85)";
    ctx.stroke();

    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.lineWidth = isNearest ? 2 : 1.5;
    ctx.strokeStyle = color;
    ctx.stroke();

    const text = `${item.label}  ${Math.round(item.dist)}м`;
    const textY = y - radius - 4;
    ctx.lineWidth = 3;
    ctx.strokeStyle = "rgba(0, 0, 0, 0.85)";
    ctx.strokeText(text, x, textY);
    ctx.fillStyle = color;
    ctx.fillText(text, x, textY);
  }
}

export const EspCanvas: Component = () => {
  let canvasRef: HTMLCanvasElement | undefined;

  onMount(() => {
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";

    let disposed = false;
    let port = DEFAULT_DAEMON_PORT;
    let timerId: number | null = null;
    let controller: AbortController | null = null;

    const schedule = (delayMs: number) => {
      if (disposed) return;
      if (timerId !== null) window.clearTimeout(timerId);
      timerId = window.setTimeout(() => {
        void pollOnce();
      }, delayMs);
    };

    const pollOnce = async () => {
      if (disposed) return;
      controller = new AbortController();
      let active = false;
      try {
        const frame = await fetchEspFrame(port, controller.signal);
        if (disposed) return;
        const visible = frame.enabled && !frame.hidden && frame.rect[2] > 0 && frame.rect[3] > 0;
        active = frame.enabled && !frame.hidden;
        void syncEspWindow(visible, frame.rect).catch(() => {});
        if (canvasRef) {
          drawEspFrame(canvasRef, visible ? frame.items : []);
        }
      } catch {
        if (!disposed) {
          void syncEspWindow(false, [0, 0, 0, 0]).catch(() => {});
          if (canvasRef) {
            drawEspFrame(canvasRef, []);
          }
        }
      } finally {
        schedule(active ? ACTIVE_POLL_MS : IDLE_POLL_MS);
      }
    };

    void getDaemonPort().then((resolved) => {
      if (disposed) return;
      port = resolved;
      void pollOnce();
    });

    onCleanup(() => {
      disposed = true;
      if (timerId !== null) window.clearTimeout(timerId);
      controller?.abort();
    });
  });

  return (
    <canvas
      ref={canvasRef}
      data-testid="esp-canvas"
      class="pointer-events-none fixed inset-0 h-screen w-screen"
    />
  );
};

import { onCleanup, onMount, type Component } from "solid-js";
import { DEFAULT_DAEMON_PORT, fetchEspFrame } from "../api";
import { getDaemonPort, syncEspWindow } from "../tauriBridge";
import type { EspItem, PortauEspHint, SpyConsoleEsp } from "../types";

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

function hintColor(kind: PortauEspHint["kind"]): string {
  if (kind === "steal_joker") return "#FBBF24";
  if (kind === "swap_one") return "#FB923C";
  if (kind === "swap_all") return "#C084FC";
  return "#34D399";
}

function drawPortauHint(
  ctx: CanvasRenderingContext2D,
  cssW: number,
  cssH: number,
  hint: PortauEspHint,
) {
  const fx = hint.from_x * cssW;
  const fy = hint.from_y * cssH;
  const tx = hint.to_x * cssW;
  const ty = hint.to_y * cssH;
  const color = hintColor(hint.kind);
  const cardW = Math.max(48, cssH * 0.11);
  const cardH = Math.max(66, cssH * 0.16);

  ctx.save();
  // Highlight source card (or swap-all button)
  ctx.lineWidth = 3;
  ctx.strokeStyle = color;
  ctx.fillStyle = `${color}22`;
  const srcW = hint.kind === "swap_all" ? Math.max(120, cssH * 0.24) : cardW;
  const srcH = hint.kind === "swap_all" ? Math.max(30, cssH * 0.05) : cardH;
  ctx.beginPath();
  ctx.roundRect(fx - srcW / 2, fy - srcH / 2, srcW, srcH, 8);
  ctx.fill();
  ctx.stroke();

  if (hint.kind !== "swap_all") {
    // Target slot highlight
    const dstW = Math.max(42, cssH * 0.085);
    const dstH = Math.max(60, cssH * 0.15);
    ctx.beginPath();
    ctx.roundRect(tx - dstW / 2, ty - dstH / 2, dstW, dstH, 8);
    ctx.fill();
    ctx.stroke();

    // Directional arrow from card to slot
    const dx = tx - fx;
    const dy = ty - fy;
    const len = Math.hypot(dx, dy);
    if (len > 12) {
      const ux = dx / len;
      const uy = dy / len;
      const startX = fx + ux * 24;
      const startY = fy + uy * 24;
      const endX = tx - ux * 24;
      const endY = ty - uy * 24;

      ctx.beginPath();
      ctx.moveTo(startX, startY);
      ctx.lineTo(endX, endY);
      ctx.lineWidth = 6;
      ctx.strokeStyle = "rgba(0, 0, 0, 0.75)";
      ctx.stroke();

      ctx.beginPath();
      ctx.moveTo(startX, startY);
      ctx.lineTo(endX, endY);
      ctx.lineWidth = 3;
      ctx.strokeStyle = color;
      ctx.stroke();

      const head = 13;
      const ang = Math.atan2(dy, dx);
      ctx.beginPath();
      ctx.moveTo(endX, endY);
      ctx.lineTo(endX - head * Math.cos(ang - 0.45), endY - head * Math.sin(ang - 0.45));
      ctx.lineTo(endX - head * Math.cos(ang + 0.45), endY - head * Math.sin(ang + 0.45));
      ctx.closePath();
      ctx.fillStyle = color;
      ctx.fill();
    }
  }

  // Crisp label pill above target
  const badgeY = Math.max(26, ty - cardH / 2 - 14);
  const title = hint.label;
  const sub = hint.detail;
  ctx.font = '700 13px "Segoe UI", system-ui, sans-serif';
  const w1 = ctx.measureText(title).width;
  ctx.font = '500 11px "Segoe UI", system-ui, sans-serif';
  const w2 = ctx.measureText(sub).width;
  const boxW = Math.max(w1, w2) + 20;
  const boxH = 38;
  const bx = Math.min(Math.max(12, tx - boxW / 2), cssW - boxW - 12);
  const by = Math.max(10, badgeY - boxH);

  ctx.fillStyle = "rgba(9, 11, 16, 0.88)";
  ctx.strokeStyle = color;
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.roundRect(bx, by, boxW, boxH, 7);
  ctx.fill();
  ctx.stroke();

  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  ctx.font = '700 13px "Segoe UI", system-ui, sans-serif';
  ctx.fillStyle = color;
  ctx.fillText(title, bx + boxW / 2, by + 5);
  ctx.font = '500 11px "Segoe UI", system-ui, sans-serif';
  ctx.fillStyle = "#E4E4E7";
  ctx.fillText(sub, bx + boxW / 2, by + 21);
  ctx.restore();
}

function drawSpyConsoles(
  ctx: CanvasRenderingContext2D,
  cssW: number,
  cssH: number,
  consoles: SpyConsoleEsp[],
) {
  if (consoles.length === 0) return;

  ctx.save();
  // Group by vault to draw subtle connecting dashed lines in step order (1 -> 2 -> 3).
  const byVault = new Map<string, SpyConsoleEsp[]>();
  for (const c of consoles) {
    const list = byVault.get(c.vault) ?? [];
    list.push(c);
    byVault.set(c.vault, list);
  }
  for (const list of byVault.values()) {
    if (list.length < 2) continue;
    list.sort((a, b) => a.step - b.step);
    ctx.setLineDash([6, 5]);
    ctx.lineWidth = 2;
    ctx.strokeStyle = "rgba(251, 191, 36, 0.55)";
    ctx.beginPath();
    for (let i = 0; i < list.length; i += 1) {
      const px = list[i].x * cssW;
      const py = list[i].y * cssH;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();
    ctx.setLineDash([]);
  }

  for (const c of consoles) {
    const x = c.x * cssW;
    const y = c.y * cssH;
    const color = c.is_next ? "#22C55E" : "#FBBF24";
    const font = c.is_next
      ? '800 18px "Segoe UI", system-ui, sans-serif'
      : '700 15px "Segoe UI", system-ui, sans-serif';
    ctx.font = font;
    const textW = ctx.measureText(c.label).width;
    const pillH = c.is_next ? 30 : 25;
    const pillW = Math.max(pillH, textW + (c.is_next ? 18 : 14));
    const px = x - pillW / 2;
    const py = y - pillH / 2;

    if (c.is_next) {
      ctx.beginPath();
      ctx.roundRect(px - 4, py - 4, pillW + 8, pillH + 8, pillH / 2 + 4);
      ctx.fillStyle = "rgba(34, 197, 94, 0.22)";
      ctx.fill();
    }

    ctx.beginPath();
    ctx.roundRect(px, py, pillW, pillH, pillH / 2);
    ctx.fillStyle = "rgba(9, 11, 16, 0.90)";
    ctx.fill();
    ctx.lineWidth = c.is_next ? 2.5 : 2;
    ctx.strokeStyle = color;
    ctx.stroke();

    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = color;
    ctx.fillText(c.label, x, y + 0.5);

    const distText = `${Math.round(c.dist)}м`;
    ctx.font = '600 11px "Segoe UI", system-ui, sans-serif';
    ctx.textBaseline = "top";
    ctx.lineWidth = 3;
    ctx.strokeStyle = "rgba(0, 0, 0, 0.85)";
    ctx.strokeText(distText, x, py + pillH + 3);
    ctx.fillStyle = "#E4E4E7";
    ctx.fillText(distText, x, py + pillH + 3);
  }
  ctx.restore();
}

function drawEspFrame(
  canvas: HTMLCanvasElement,
  items: EspItem[],
  portauHint: PortauEspHint | null = null,
  spyConsoles: SpyConsoleEsp[] = [],
) {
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
  if (items.length === 0 && !portauHint && spyConsoles.length === 0) return;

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

  if (spyConsoles.length > 0) {
    drawSpyConsoles(ctx, cssW, cssH, spyConsoles);
  }

  if (portauHint) {
    drawPortauHint(ctx, cssW, cssH, portauHint);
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
          drawEspFrame(
            canvasRef,
            visible ? frame.items : [],
            visible ? (frame.portau_hint ?? null) : null,
            visible ? (frame.spy_consoles ?? []) : [],
          );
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

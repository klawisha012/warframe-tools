import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  type Component,
} from "solid-js";
import {
  fetchMarketItemDetail,
  fetchMarketItems,
  postMarketScanStart,
  postMarketScanStop,
  postMarketSync,
} from "../api";
import type {
  MarketItemPrice,
  MarketOrder,
  MarketPlatform,
  MarketScanState,
  MarketSort,
} from "../types";
import { RefreshIcon, SearchIcon } from "./Icons";

export interface MarketTabProps {
  connected: boolean;
  port: number;
  scanState: MarketScanState;
  onStateChange: (next: MarketScanState) => void;
}

const PLATFORMS: readonly { id: MarketPlatform; label: string }[] = [
  { id: "pc", label: "PC" },
  { id: "ps4", label: "PS" },
  { id: "xbox", label: "Xbox" },
  { id: "switch", label: "Switch" },
  { id: "mobile", label: "Mobile" },
];

const TAG_FILTERS: readonly { id: string; label: string }[] = [
  { id: "all", label: "Все" },
  { id: "prime", label: "Прайм" },
  { id: "set", label: "Сеты" },
  { id: "mod", label: "Моды" },
  { id: "arcane_enhancement", label: "Мистики" },
  { id: "relic", label: "Реликвии" },
  { id: "weapon", label: "Оружие" },
  { id: "syndicate", label: "Синдикаты" },
];

const SORT_OPTIONS: readonly { id: MarketSort; label: string }[] = [
  { id: "sell_desc", label: "Продажа ↓" },
  { id: "sell_asc", label: "Продажа ↑" },
  { id: "buy_desc", label: "Скупка ↓" },
  { id: "spread_desc", label: "Спред ↓" },
  { id: "updated_desc", label: "Свежие" },
  { id: "name_asc", label: "По имени" },
];

const PAGE_SIZE = 40;

function formatAge(unixSec: number): string {
  if (!unixSec) return "—";
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSec);
  if (diff < 60) return `${diff}с`;
  if (diff < 3600) return `${Math.floor(diff / 60)}м`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}ч`;
  return `${Math.floor(diff / 86400)}д`;
}

function buildWhisper(item: MarketItemPrice, order: MarketOrder, side: "buy" | "sell"): string {
  const rankPart = order.rank !== null ? ` (rank ${order.rank})` : "";
  const verb = side === "buy" ? "buy" : "sell";
  return `/w ${order.ingame_name} Hi! I want to ${verb}: "${item.name_en}${rankPart}" for ${order.platinum} platinum. (warframe.market)`;
}

export const MarketTab: Component<MarketTabProps> = (props) => {
  const [query, setQuery] = createSignal<string>("");
  const [debouncedQuery, setDebouncedQuery] = createSignal<string>("");
  const [tag, setTag] = createSignal<string>("all");
  const [sort, setSort] = createSignal<MarketSort>("sell_desc");
  const [pricedOnly, setPricedOnly] = createSignal<boolean>(false);
  const [offset, setOffset] = createSignal<number>(0);

  const [platform, setPlatform] = createSignal<MarketPlatform>(props.scanState.platform);
  const [crossplay, setCrossplay] = createSignal<boolean>(props.scanState.crossplay);

  const [items, setItems] = createSignal<MarketItemPrice[]>([]);
  const [totalMatched, setTotalMatched] = createSignal<number>(0);
  const [loading, setLoading] = createSignal<boolean>(false);
  const [actionBusy, setActionBusy] = createSignal<boolean>(false);
  const [localError, setLocalError] = createSignal<string | null>(null);

  const [selectedSlug, setSelectedSlug] = createSignal<string | null>(null);
  const [detail, setDetail] = createSignal<MarketItemPrice | null>(null);
  const [detailLoading, setDetailLoading] = createSignal<boolean>(false);
  const [copiedKey, setCopiedKey] = createSignal<string | null>(null);

  let listController: AbortController | null = null;
  let detailController: AbortController | null = null;

  createEffect(() => {
    const raw = query();
    const timer = window.setTimeout(() => {
      setDebouncedQuery(raw);
      setOffset(0);
    }, 180);
    onCleanup(() => window.clearTimeout(timer));
  });

  const loadList = async () => {
    if (!props.connected) return;
    listController?.abort();
    const controller = new AbortController();
    listController = controller;
    setLoading(true);
    try {
      const res = await fetchMarketItems(
        props.port,
        {
          q: debouncedQuery(),
          tag: tag(),
          sort: sort(),
          pricedOnly: pricedOnly(),
          limit: PAGE_SIZE,
          offset: offset(),
        },
        controller.signal,
      );
      setItems(res.items);
      setTotalMatched(res.total_matched);
      props.onStateChange(res.state);
      setLocalError(null);
    } catch (err: unknown) {
      if (err instanceof DOMException && err.name === "AbortError") return;
      setLocalError(err instanceof Error ? err.message : String(err));
    } finally {
      if (listController === controller) {
        setLoading(false);
      }
    }
  };

  createEffect(() => {
    const _connected = props.connected;
    const _port = props.port;
    const _q = debouncedQuery();
    const _tag = tag();
    const _sort = sort();
    const _priced = pricedOnly();
    const _offset = offset();
    void [_port, _q, _tag, _sort, _priced, _offset];
    if (!_connected) return;
    void loadList();
    onCleanup(() => listController?.abort());
  });

  // Refresh price table every 2 s while a full-catalog background scan is running.
  createEffect(() => {
    if (!props.connected || !props.scanState.running) return;
    const id = window.setInterval(() => {
      void loadList();
    }, 2000);
    onCleanup(() => window.clearInterval(id));
  });

  const progressPct = createMemo(() => {
    const total = props.scanState.total_items;
    if (total <= 0) return 0;
    return Math.min(100, Math.round((props.scanState.priced_items / total) * 100));
  });

  const handleSync = () => {
    setActionBusy(true);
    setLocalError(null);
    void postMarketSync(props.port, {
      platform: platform(),
      crossplay: crossplay(),
    })
      .then((next) => {
        props.onStateChange(next);
        return loadList();
      })
      .catch((err: unknown) => {
        setLocalError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => setActionBusy(false));
  };

  const handleStartScan = (forceRescan = false) => {
    setActionBusy(true);
    setLocalError(null);
    void postMarketScanStart(props.port, {
      platform: platform(),
      crossplay: crossplay(),
      force_rescan: forceRescan,
    })
      .then((next) => {
        props.onStateChange(next);
        return loadList();
      })
      .catch((err: unknown) => {
        setLocalError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => setActionBusy(false));
  };

  const handleStopScan = () => {
    setActionBusy(true);
    void postMarketScanStop(props.port)
      .then((next) => {
        props.onStateChange(next);
      })
      .catch((err: unknown) => {
        setLocalError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => setActionBusy(false));
  };

  const handleInspectItem = (slug: string, live = true) => {
    setSelectedSlug(slug);
    detailController?.abort();
    const controller = new AbortController();
    detailController = controller;
    setDetailLoading(true);
    setLocalError(null);
    void fetchMarketItemDetail(props.port, slug, live, controller.signal)
      .then((res) => {
        setDetail(res.item);
        setItems((prev) =>
          prev.map((row) =>
            row.slug === res.item.slug
              ? {
                  ...row,
                  sell_min: res.item.sell_min,
                  buy_max: res.item.buy_max,
                  spread: res.item.spread,
                  sell_count: res.item.sell_count,
                  buy_count: res.item.buy_count,
                  updated_at_unix: res.item.updated_at_unix,
                }
              : row,
          ),
        );
      })
      .catch((err: unknown) => {
        if (err instanceof DOMException && err.name === "AbortError") return;
        setLocalError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (detailController === controller) {
          setDetailLoading(false);
        }
      });
  };

  const handleCopyWhisper = (key: string, text: string) => {
    if (navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(text);
    }
    setCopiedKey(key);
    window.setTimeout(() => {
      if (copiedKey() === key) setCopiedKey(null);
    }, 1500);
  };

  const pageFrom = createMemo(() => (totalMatched() === 0 ? 0 : offset() + 1));
  const pageTo = createMemo(() => Math.min(totalMatched(), offset() + items().length));

  return (
    <div
      id="panel-market"
      role="tabpanel"
      aria-labelledby="tab-market"
      class="flex flex-col gap-3"
      data-testid="tab-panel-market"
    >
      {/* Parser Controls & Progress */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="min-w-0">
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">
              Warframe Market · API v2
            </h2>
            <p
              data-testid="market-status-text"
              class="mt-0.5 truncate text-[11px] text-[var(--wf-muted)]"
            >
              {props.scanState.status}
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <select
              aria-label="Платформа Warframe Market"
              data-testid="market-platform-select"
              disabled={!props.connected || props.scanState.running}
              value={platform()}
              onChange={(e) => setPlatform(e.currentTarget.value as MarketPlatform)}
              class="wf-input px-2 py-1 text-[11px]"
            >
              <For each={PLATFORMS}>
                {(p) => <option value={p.id}>{p.label}</option>}
              </For>
            </select>

            <label class="flex items-center gap-1 rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2 py-1 text-[11px] text-[var(--wf-muted)]">
              <input
                type="checkbox"
                data-testid="market-crossplay-checkbox"
                disabled={!props.connected || props.scanState.running}
                checked={crossplay()}
                onChange={(e) => setCrossplay(e.currentTarget.checked)}
              />
              <span>Crossplay</span>
            </label>
          </div>
        </div>

        {/* Action Row */}
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="market-sync-btn"
            disabled={!props.connected || actionBusy()}
            onClick={handleSync}
            class="wf-btn px-2.5 py-1.5 text-xs font-medium"
          >
            <RefreshIcon
              class={actionBusy() ? "h-3.5 w-3.5 motion-safe:animate-spin" : "h-3.5 w-3.5"}
            />
            Каталог + Свежие
          </button>

          <Show
            when={props.scanState.running}
            fallback={
              <button
                type="button"
                data-testid="market-scan-start-btn"
                disabled={!props.connected || actionBusy()}
                onClick={() => handleStartScan(false)}
                class="wf-btn wf-btn-ok px-2.5 py-1.5 text-xs font-semibold"
              >
                Парсить все цены
              </button>
            }
          >
            <button
              type="button"
              data-testid="market-scan-stop-btn"
              disabled={!props.connected || actionBusy()}
              onClick={handleStopScan}
              class="wf-btn wf-btn-err px-2.5 py-1.5 text-xs font-semibold"
            >
              Стоп парсинг
            </button>
          </Show>

          <Show when={!props.scanState.running && props.scanState.priced_items > 0}>
            <button
              type="button"
              data-testid="market-rescan-btn"
              disabled={!props.connected || actionBusy()}
              onClick={() => handleStartScan(true)}
              class="wf-btn px-2 py-1.5 text-[11px] text-[var(--wf-muted)]"
              title="Пересканировать все цены с нуля"
            >
              Обновить всё
            </button>
          </Show>
        </div>

        {/* Progress Bar + Counters */}
        <div class="space-y-1">
          <div class="flex items-center justify-between text-[11px] text-[var(--wf-subtle)]">
            <span class="wf-mono">
              С ценой: {props.scanState.priced_items} / {props.scanState.total_items} (
              {progressPct()}%)
            </span>
            <span class="wf-mono">
              OK {props.scanState.requests_ok}
              <Show when={props.scanState.rate_limited > 0}>
                {` · 429:${props.scanState.rate_limited}`}
              </Show>
              <Show when={props.scanState.requests_err > 0}>
                {` · ERR:${props.scanState.requests_err}`}
              </Show>
            </span>
          </div>
          <div class="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.06]">
            <div
              class="h-full rounded-full bg-[var(--wf-ok)] transition-[width] duration-300"
              style={{ width: `${progressPct()}%` }}
            />
          </div>
        </div>

        <Show when={localError() || props.scanState.last_error}>
          <div
            role="alert"
            data-testid="market-error-banner"
            class="rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]"
          >
            {localError() || props.scanState.last_error}
          </div>
        </Show>
      </section>

      {/* Search, Tags & Sort */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative min-w-[180px] flex-1">
            <SearchIcon class="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--wf-subtle)]" />
            <input
              type="search"
              data-testid="market-search-input"
              aria-label="Поиск предметов Warframe Market"
              placeholder="Поиск (RU / EN / slug)..."
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
              class="wf-input w-full py-1.5 pr-2.5 pl-8 text-xs"
            />
          </div>

          <select
            aria-label="Сортировка цен"
            data-testid="market-sort-select"
            value={sort()}
            onChange={(e) => {
              setSort(e.currentTarget.value as MarketSort);
              setOffset(0);
            }}
            class="wf-input px-2 py-1.5 text-xs"
          >
            <For each={SORT_OPTIONS}>
              {(opt) => <option value={opt.id}>{opt.label}</option>}
            </For>
          </select>

          <label class="flex items-center gap-1.5 text-[11px] text-[var(--wf-muted)]">
            <input
              type="checkbox"
              data-testid="market-priced-only-checkbox"
              checked={pricedOnly()}
              onChange={(e) => {
                setPricedOnly(e.currentTarget.checked);
                setOffset(0);
              }}
            />
            <span>Только с ценой</span>
          </label>
        </div>

        <div class="flex flex-wrap gap-1">
          <For each={TAG_FILTERS}>
            {(f) => {
              const active = () => tag() === f.id;
              return (
                <button
                  type="button"
                  data-testid={`market-tag-${f.id}`}
                  aria-pressed={active()}
                  onClick={() => {
                    setTag(f.id);
                    setOffset(0);
                  }}
                  class="wf-btn px-2 py-1 text-[11px] font-medium"
                  classList={{ "wf-btn-accent": active() }}
                >
                  {f.label}
                </button>
              );
            }}
          </For>
        </div>
      </section>

      {/* Live Item Detail Panel */}
      <Show when={selectedSlug()}>
        <section
          data-testid="market-detail-panel"
          class="wf-surface-card rounded-lg p-3 space-y-2.5"
        >
          <Show
            when={detail()}
            fallback={
              <div class="text-[11px] text-[var(--wf-muted)]">
                Загрузка живых ордеров ({selectedSlug()})...
              </div>
            }
          >
            {(item) => (
              <>
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="min-w-0">
                    <div class="truncate text-xs font-semibold text-[var(--wf-ink)]">
                      {item().name_ru}
                      <Show when={item().max_rank !== null}>
                        <span class="wf-mono ml-1.5 rounded bg-white/[0.08] px-1 py-0.5 text-[10px] text-[var(--wf-muted)]">
                          R{item().max_rank}
                        </span>
                      </Show>
                    </div>
                    <div class="truncate text-[11px] text-[var(--wf-subtle)]">
                      {item().name_en} · <span class="wf-mono">{item().slug}</span>
                    </div>
                  </div>
                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      data-testid="market-detail-refresh-btn"
                      disabled={detailLoading()}
                      onClick={() => handleInspectItem(item().slug, true)}
                      class="wf-btn px-2 py-1 text-[11px]"
                    >
                      <RefreshIcon
                        class={
                          detailLoading()
                            ? "h-3 w-3 motion-safe:animate-spin"
                            : "h-3 w-3"
                        }
                      />
                      Живые цены
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setSelectedSlug(null);
                        setDetail(null);
                      }}
                      class="wf-btn px-2 py-1 text-[11px] text-[var(--wf-muted)]"
                    >
                      Закрыть
                    </button>
                  </div>
                </div>

                <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  {/* Top Sell Orders */}
                  <div class="wf-well rounded-md p-2 space-y-1">
                    <div class="text-[10px] font-semibold uppercase tracking-wider text-[var(--wf-ok)]">
                      Продажа (Купить у игрока)
                    </div>
                    <Show
                      when={item().top_sell.length > 0}
                      fallback={
                        <div class="text-[11px] text-[var(--wf-subtle)]">Нет онлайн-продавцов</div>
                      }
                    >
                      <For each={item().top_sell}>
                        {(o, idx) => {
                          const key = () => `sell-${o.ingame_name}-${idx()}`;
                          return (
                            <div class="flex items-center justify-between gap-1.5 rounded bg-white/[0.03] px-1.5 py-1 text-[11px]">
                              <div class="flex min-w-0 items-center gap-1.5">
                                <span
                                  class="h-1.5 w-1.5 shrink-0 rounded-full"
                                  classList={{
                                    "bg-[var(--wf-ok)]": o.status === "ingame",
                                    "bg-[var(--wf-info)]": o.status !== "ingame",
                                  }}
                                />
                                <span class="truncate text-[var(--wf-ink)]">{o.ingame_name}</span>
                                <Show when={o.rank !== null}>
                                  <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                                    R{o.rank}
                                  </span>
                                </Show>
                              </div>
                              <div class="flex shrink-0 items-center gap-1.5">
                                <span class="wf-mono font-semibold text-[var(--wf-ok)]">
                                  {o.platinum}p
                                </span>
                                <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                                  ×{o.quantity}
                                </span>
                                <button
                                  type="button"
                                  onClick={() =>
                                    handleCopyWhisper(key(), buildWhisper(item(), o, "buy"))
                                  }
                                  class="wf-btn px-1.5 py-0.5 text-[10px]"
                                  title="Скопировать /w шёпот для игры"
                                >
                                  {copiedKey() === key() ? "OK" : "/w"}
                                </button>
                              </div>
                            </div>
                          );
                        }}
                      </For>
                    </Show>
                  </div>

                  {/* Top Buy Orders */}
                  <div class="wf-well rounded-md p-2 space-y-1">
                    <div class="text-[10px] font-semibold uppercase tracking-wider text-[var(--wf-accent-text)]">
                      Скупка (Продать игроку)
                    </div>
                    <Show
                      when={item().top_buy.length > 0}
                      fallback={
                        <div class="text-[11px] text-[var(--wf-subtle)]">
                          Нет онлайн-покупателей
                        </div>
                      }
                    >
                      <For each={item().top_buy}>
                        {(o, idx) => {
                          const key = () => `buy-${o.ingame_name}-${idx()}`;
                          return (
                            <div class="flex items-center justify-between gap-1.5 rounded bg-white/[0.03] px-1.5 py-1 text-[11px]">
                              <div class="flex min-w-0 items-center gap-1.5">
                                <span
                                  class="h-1.5 w-1.5 shrink-0 rounded-full"
                                  classList={{
                                    "bg-[var(--wf-ok)]": o.status === "ingame",
                                    "bg-[var(--wf-info)]": o.status !== "ingame",
                                  }}
                                />
                                <span class="truncate text-[var(--wf-ink)]">{o.ingame_name}</span>
                                <Show when={o.rank !== null}>
                                  <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                                    R{o.rank}
                                  </span>
                                </Show>
                              </div>
                              <div class="flex shrink-0 items-center gap-1.5">
                                <span class="wf-mono font-semibold text-[var(--wf-accent-text)]">
                                  {o.platinum}p
                                </span>
                                <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                                  ×{o.quantity}
                                </span>
                                <button
                                  type="button"
                                  onClick={() =>
                                    handleCopyWhisper(key(), buildWhisper(item(), o, "sell"))
                                  }
                                  class="wf-btn px-1.5 py-0.5 text-[10px]"
                                  title="Скопировать /w шёпот для игры"
                                >
                                  {copiedKey() === key() ? "OK" : "/w"}
                                </button>
                              </div>
                            </div>
                          );
                        }}
                      </For>
                    </Show>
                  </div>
                </div>
              </>
            )}
          </Show>
        </section>
      </Show>

      {/* Price Table */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2">
        <Show
          when={items().length > 0}
          fallback={
            <div class="py-6 text-center text-xs text-[var(--wf-subtle)]">
              <Show
                when={props.scanState.catalog_loaded}
                fallback={
                  <span>
                    Нажмите «Каталог + Свежие» или «Парсить все цены» для загрузки цен с Warframe
                    Market.
                  </span>
                }
              >
                <span>Ничего не найдено по текущему фильтру.</span>
              </Show>
            </div>
          }
        >
          <div class="overflow-x-auto">
            <table class="w-full border-collapse text-left text-xs">
              <thead>
                <tr class="border-b border-[var(--wf-border)] text-[10px] uppercase tracking-wider text-[var(--wf-subtle)]">
                  <th class="py-1.5 pr-2 font-medium">Предмет</th>
                  <th class="px-2 py-1.5 text-right font-medium">Продажа</th>
                  <th class="px-2 py-1.5 text-right font-medium">Скупка</th>
                  <th class="px-2 py-1.5 text-right font-medium">Спред</th>
                  <th class="py-1.5 pl-2 text-right font-medium">Обн.</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-white/[0.04]">
                <For each={items()}>
                  {(row) => (
                    <tr
                      data-testid={`market-row-${row.slug}`}
                      onClick={() => handleInspectItem(row.slug, true)}
                      class="cursor-pointer transition-colors hover:bg-white/[0.04]"
                      classList={{
                        "bg-white/[0.06]": selectedSlug() === row.slug,
                      }}
                    >
                      <td class="max-w-[240px] py-1.5 pr-2">
                        <div class="truncate font-medium text-[var(--wf-ink)]">
                          {row.name_ru}
                          <Show when={row.max_rank !== null}>
                            <span class="wf-mono ml-1 text-[10px] text-[var(--wf-subtle)]">
                              R{row.max_rank}
                            </span>
                          </Show>
                        </div>
                        <Show when={row.name_en !== row.name_ru}>
                          <div class="truncate text-[10px] text-[var(--wf-subtle)]">
                            {row.name_en}
                          </div>
                        </Show>
                      </td>
                      <td class="wf-mono px-2 py-1.5 text-right font-semibold text-[var(--wf-ok)]">
                        {row.sell_min !== null ? `${row.sell_min}p` : "—"}
                      </td>
                      <td class="wf-mono px-2 py-1.5 text-right text-[var(--wf-accent-text)]">
                        {row.buy_max !== null ? `${row.buy_max}p` : "—"}
                      </td>
                      <td class="wf-mono px-2 py-1.5 text-right text-[var(--wf-muted)]">
                        {row.spread !== null ? `${row.spread > 0 ? "+" : ""}${row.spread}` : "—"}
                      </td>
                      <td class="wf-mono py-1.5 pl-2 text-right text-[10px] text-[var(--wf-subtle)]">
                        {formatAge(row.updated_at_unix)}
                      </td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>

          <div class="flex items-center justify-between pt-1 text-[11px] text-[var(--wf-subtle)]">
            <span class="wf-mono">
              {pageFrom()}–{pageTo()} из {totalMatched()}
              {loading() ? " · ..." : ""}
            </span>
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                disabled={offset() <= 0}
                onClick={() => setOffset((o) => Math.max(0, o - PAGE_SIZE))}
                class="wf-btn px-2 py-1 text-[11px]"
              >
                Назад
              </button>
              <button
                type="button"
                disabled={offset() + PAGE_SIZE >= totalMatched()}
                onClick={() => setOffset((o) => o + PAGE_SIZE)}
                class="wf-btn px-2 py-1 text-[11px]"
              >
                Вперёд
              </button>
            </div>
          </div>
        </Show>
      </section>
    </div>
  );
};

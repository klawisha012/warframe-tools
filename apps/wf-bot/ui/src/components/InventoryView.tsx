import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  type Component,
} from "solid-js";
import { fetchMarketInventory, postMarketInventoryReload } from "../api";
import {
  type InventoryCategory,
  type InventoryResponse,
  type InventorySort,
  defaultInventoryResponse,
} from "../types";
import { RefreshIcon, SearchIcon } from "./Icons";

export interface InventoryViewProps {
  connected: boolean;
  port: number;
  onOpenQuotes: (slug: string, mode: "sell" | "buy", quantity?: number) => void;
}

const INV_CATEGORIES: readonly { id: InventoryCategory; label: string; icon: string }[] = [
  { id: "parts", label: "Части", icon: "/aleca/prime.png" },
  { id: "relics", label: "Реликвии", icon: "/aleca/axi.png" },
  { id: "mods", label: "Моды", icon: "/aleca/mods.png" },
  { id: "arcanes", label: "Мистики", icon: "/aleca/arcane.png" },
  { id: "sets", label: "Сеты", icon: "/aleca/set.png" },
  { id: "misc", label: "Прочее", icon: "/aleca/misc.png" },
];

const INV_SORTS: readonly { id: InventorySort; label: string; cats?: InventoryCategory[] }[] = [
  { id: "plat", label: "Платина" },
  { id: "amount", label: "Количество" },
  { id: "ducats", label: "Дукаты", cats: ["parts"] },
  { id: "ducanator", label: "Дуканатор", cats: ["parts"] },
  { id: "complete", label: "Готовность сета", cats: ["sets"] },
  { id: "name", label: "Имя" },
];

function formatCompact(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

export const InventoryView: Component<InventoryViewProps> = (props) => {
  const [data, setData] = createSignal<InventoryResponse>(defaultInventoryResponse());
  const [category, setCategory] = createSignal<InventoryCategory>("parts");
  const [search, setSearch] = createSignal<string>("");
  const [debouncedSearch, setDebouncedSearch] = createSignal<string>("");
  const [sort, setSort] = createSignal<InventorySort>("plat");
  const [desc, setDesc] = createSignal<boolean>(true);
  const [vaulted, setVaulted] = createSignal<"all" | "yes" | "no">("all");
  const [listed, setListed] = createSignal<"all" | "yes" | "no">("all");
  const [minPlat, setMinPlat] = createSignal<number>(0);
  const [completeOnly, setCompleteOnly] = createSignal<boolean>(false);
  const [loading, setLoading] = createSignal<boolean>(false);
  const [error, setError] = createSignal<string | null>(null);

  let controller: AbortController | null = null;

  createEffect(() => {
    const raw = search();
    const timer = window.setTimeout(() => setDebouncedSearch(raw), 180);
    onCleanup(() => window.clearTimeout(timer));
  });

  const loadInventory = async () => {
    if (!props.connected) return;
    controller?.abort();
    const next = new AbortController();
    controller = next;
    setLoading(true);
    try {
      const res = await fetchMarketInventory(
        props.port,
        {
          category: category(),
          q: debouncedSearch(),
          sort: sort(),
          desc: desc(),
          vaulted: vaulted(),
          listed: listed(),
          minPlat: minPlat(),
          completeOnly: completeOnly(),
          limit: 120,
        },
        next.signal,
      );
      setData(res);
      setError(res.summary.last_error);
    } catch (err) {
      if (err instanceof DOMException && err.name === "AbortError") return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (controller === next) setLoading(false);
    }
  };

  createEffect(() => {
    const _connected = props.connected;
    const _port = props.port;
    const _cat = category();
    const _q = debouncedSearch();
    const _sort = sort();
    const _desc = desc();
    const _vaulted = vaulted();
    const _listed = listed();
    const _minPlat = minPlat();
    const _complete = completeOnly();
    void _port;
    void _cat;
    void _q;
    void _sort;
    void _desc;
    void _vaulted;
    void _listed;
    void _minPlat;
    void _complete;
    if (_connected) {
      void loadInventory();
    }
  });

  onCleanup(() => controller?.abort());

  const availableSorts = createMemo(() =>
    INV_SORTS.filter((s) => !s.cats || s.cats.includes(category())),
  );

  const handleSelectCategory = (next: InventoryCategory) => {
    setCategory(next);
    if (
      (sort() === "ducats" || sort() === "ducanator") &&
      next !== "parts"
    ) {
      setSort("plat");
    }
    if (sort() === "complete" && next !== "sets") {
      setSort("plat");
    }
    if (next !== "sets") {
      setCompleteOnly(false);
    }
  };

  const handleReload = () => {
    if (!props.connected) return;
    setLoading(true);
    setError(null);
    void postMarketInventoryReload(props.port)
      .then(() => loadInventory())
      .catch((err: unknown) => {
        setError(err instanceof Error ? err.message : String(err));
        setLoading(false);
      });
  };

  const summary = () => data().summary;

  return (
    <section data-testid="market-inventory-panel" class="space-y-3">
      {/* AlecaFrame Inventory Header & Totals */}
      <div class="wf-surface-card flex flex-wrap items-center justify-between gap-3 rounded-lg p-3">
        <div class="flex flex-wrap items-center gap-3">
          <div>
            <div class="text-xs font-semibold text-[var(--wf-ink)]">Инвентарь Warframe</div>
            <Show when={summary().available}>
              <div class="wf-mono mt-1 flex flex-wrap items-center gap-3 text-[11px] text-[var(--wf-muted)]">
                <span class="inline-flex items-center gap-1">
                  <img src="/aleca/mastery.png" alt="" class="af-icon-xs" />
                  MR {summary().player_level}
                </span>
                <span class="inline-flex items-center gap-1 text-[var(--wf-ok)]">
                  <img src="/aleca/platinum.png" alt="" class="af-icon-xs" />
                  {summary().platinum}
                </span>
                <span class="inline-flex items-center gap-1">
                  <img src="/aleca/credits.png" alt="" class="af-icon-xs" />
                  {formatCompact(summary().credits)}
                </span>
                <span class="inline-flex items-center gap-1">
                  <img src="/aleca/endo.png" alt="" class="af-icon-xs" />
                  {formatCompact(summary().endo)}
                </span>
                <span class="inline-flex items-center gap-1">
                  <img src="/aleca/trade.png" alt="" class="af-icon-xs" />
                  {summary().trades_remaining}
                </span>
              </div>
            </Show>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-3">
          <div class="flex items-center gap-4 text-xs">
            <div class="flex items-center gap-1.5">
              <img src="/aleca/platinum.png" alt="" class="af-icon-md" />
              <div>
                <div class="text-[10px] text-[var(--wf-subtle)]">Оценка (фильтр)</div>
                <div
                  data-testid="inventory-total-plat"
                  class="wf-mono font-semibold text-[var(--wf-ok)]"
                >
                  {data().filtered_sell_plat.toLocaleString()}p
                </div>
              </div>
            </div>
            <Show when={category() === "parts" && data().filtered_ducats > 0}>
              <div class="flex items-center gap-1.5">
                <img src="/aleca/ducats.png" alt="" class="af-icon-md" />
                <div>
                  <div class="text-[10px] text-[var(--wf-subtle)]">Дукаты</div>
                  <div
                    data-testid="inventory-total-ducats"
                    class="wf-mono font-semibold text-[#fcd34d]"
                  >
                    {data().filtered_ducats.toLocaleString()}d
                  </div>
                </div>
              </div>
            </Show>
          </div>

          <button
            type="button"
            data-testid="inventory-reload-btn"
            disabled={!props.connected || loading()}
            onClick={handleReload}
            class="wf-btn px-2 py-1 text-[11px]"
            title="Перечитать lastData.dat"
          >
            <RefreshIcon class={loading() ? "h-3 w-3 motion-safe:animate-spin" : "h-3 w-3"} />
            <span>Обновить</span>
          </button>
        </div>
      </div>

      {/* Category & Filter Toolbar */}
      <div class="wf-surface-card space-y-2 rounded-lg p-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-1">
            <For each={INV_CATEGORIES}>
              {(cat) => (
                <button
                  type="button"
                  data-testid={`inventory-cat-${cat.id}`}
                  onClick={() => handleSelectCategory(cat.id)}
                  class="wf-btn flex items-center gap-1.5 px-2.5 py-1 text-[11px] font-medium"
                  classList={{
                    "wf-btn-accent": category() === cat.id,
                  }}
                >
                  <img src={cat.icon} alt="" class="af-icon-xs" />
                  <span>{cat.label}</span>
                </button>
              )}
            </For>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <div class="relative">
              <SearchIcon class="pointer-events-none absolute top-1/2 left-2 h-3.5 w-3.5 -translate-y-1/2 text-[var(--wf-subtle)]" />
              <input
                type="search"
                data-testid="inventory-search-input"
                placeholder="Поиск предмета..."
                value={search()}
                onInput={(e) => setSearch(e.currentTarget.value)}
                class="wf-input w-44 py-1 pr-2 pl-7 text-xs"
              />
            </div>

            <select
              aria-label="Сортировка инвентаря"
              value={sort()}
              onChange={(e) => setSort(e.currentTarget.value as InventorySort)}
              class="wf-input px-2 py-1 text-[11px]"
            >
              <For each={availableSorts()}>
                {(s) => <option value={s.id}>{s.label}</option>}
              </For>
            </select>
            <button
              type="button"
              onClick={() => setDesc((d) => !d)}
              class="wf-btn px-2 py-1 text-[11px]"
              title="Направление сортировки"
            >
              {desc() ? "↓" : "↑"}
            </button>
          </div>
        </div>

        {/* AlecaFrame Quick Filters */}
        <div class="flex flex-wrap items-center gap-2 text-[11px]">
          <Show when={["parts", "relics", "sets"].includes(category())}>
            <select
              aria-label="Статус хранилища"
              value={vaulted()}
              onChange={(e) => setVaulted(e.currentTarget.value as "all" | "yes" | "no")}
              class="wf-input px-2 py-0.5 text-[11px]"
            >
              <option value="all">Хранилище: все</option>
              <option value="yes">В хранилище (Vaulted)</option>
              <option value="no">Доступны</option>
            </select>
          </Show>

          <select
            aria-label="Наличие ордера"
            value={listed()}
            onChange={(e) => setListed(e.currentTarget.value as "all" | "yes" | "no")}
            class="wf-input px-2 py-0.5 text-[11px]"
          >
            <option value="all">Ордера: все</option>
            <option value="yes">Выставлены на WFM</option>
            <option value="no">Не выставлены</option>
          </select>

          <select
            aria-label="Минимальная цена продажи"
            value={String(minPlat())}
            onChange={(e) => setMinPlat(Number.parseInt(e.currentTarget.value, 10) || 0)}
            class="wf-input px-2 py-0.5 text-[11px]"
          >
            <option value="0">Мин. цена: любая</option>
            <option value="5">Цена ≥ 5p</option>
            <option value="10">Цена ≥ 10p</option>
            <option value="20">Цена ≥ 20p</option>
            <option value="50">Цена ≥ 50p</option>
          </select>

          <Show when={category() === "sets"}>
            <label class="flex cursor-pointer items-center gap-1.5 text-[var(--wf-muted)]">
              <input
                type="checkbox"
                checked={completeOnly()}
                onChange={(e) => setCompleteOnly(e.currentTarget.checked)}
              />
              <span>Только полные сеты</span>
            </label>
          </Show>

          <span class="wf-mono ml-auto text-[10px] text-[var(--wf-subtle)]">
            Найдено: {data().total_matched}
          </span>
        </div>
      </div>

      <Show when={error()}>
        <div class="rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]">
          {error()}
        </div>
      </Show>

      {/* Cards Grid */}
      <Show
        when={data().items.length > 0}
        fallback={
          <div class="wf-surface-card rounded-lg py-8 text-center text-xs text-[var(--wf-subtle)]">
            {loading()
              ? "Загрузка инвентаря..."
              : !summary().available
                ? "Снимок инвентаря lastData.dat ещё не загружен. Запустите Warframe или нажмите «Обновить»."
                : "Нет предметов по выбранным фильтрам."}
          </div>
        }
      >
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
          <For each={data().items}>
            {(item) => {
              const setPct = () =>
                item.set_total_parts > 0
                  ? Math.min(100, Math.round((item.set_owned_parts / item.set_total_parts) * 100))
                  : 0;
              const overlisted = () => item.listed_for_sale > item.quantity;
              const toList = () => Math.max(0, item.quantity - item.listed_for_sale);
              const readyToList = () => !overlisted() && toList() > 0 && item.quantity > 1;
              const fallbackIcon = () =>
                INV_CATEGORIES.find((c) => c.id === item.category)?.icon ?? "/aleca/prime.png";
              return (
                <article
                  data-testid={`inventory-card-${item.slug}`}
                  class="flex items-stretch gap-2.5 rounded-lg border px-2.5 py-2 transition-colors"
                  classList={{
                    "border-[#844257] bg-[#452737] hover:bg-[#522e41]": overlisted(),
                    "border-[#2f6f66] bg-[#214543] hover:bg-[#27514f]": readyToList(),
                    "border-white/[0.08] bg-[#20283e] hover:bg-[#272f47]":
                      !overlisted() && !readyToList(),
                  }}
                >
                  {/* Left Artwork Square with ×N badge and Vaulted icon (exact AlecaFrame layout) */}
                  <div class="relative flex h-12 w-12 shrink-0 items-center justify-center rounded-md bg-[#101623]/75 p-1">
                    <img
                      src={item.image_url || fallbackIcon()}
                      alt=""
                      loading="lazy"
                      onError={(e) => {
                        e.currentTarget.src = fallbackIcon();
                      }}
                      class="h-10 w-10 object-contain"
                    />
                    <Show when={item.vaulted}>
                      <img
                        src="/aleca/vaulted.png"
                        alt="Vaulted"
                        title="Vaulted"
                        class="absolute top-0.5 right-0.5 h-3.5 w-3.5 object-contain"
                      />
                    </Show>
                    <span class="wf-mono absolute right-0.5 bottom-0.5 rounded bg-[#101623]/90 px-1 text-[10px] font-bold leading-tight text-white">
                      ×{item.quantity}
                    </span>
                  </div>

                  {/* Right Content: Top (Name + Plat + Ducats) / Bottom (Status + Trade button) */}
                  <div class="flex min-w-0 flex-1 flex-col justify-between gap-1">
                    <div class="flex items-start justify-between gap-2">
                      <div class="min-w-0">
                        <div
                          class="truncate text-[12px] font-semibold leading-snug text-white"
                          title={item.name_ru}
                        >
                          {item.name_ru}
                        </div>
                        <div class="flex flex-wrap items-center gap-1 text-[10px] text-[#8a8c95]">
                          <Show when={item.vaulted}>
                            <span class="sr-only">Vaulted</span>
                          </Show>
                          <Show when={item.subtype}>
                            <span class="capitalize">{item.subtype}</span>
                          </Show>
                          <Show when={item.rank !== null}>
                            <span class="wf-mono">
                              R{item.rank}
                              {item.max_rank !== null ? `/${item.max_rank}` : ""}
                            </span>
                          </Show>
                        </div>
                      </div>

                      <div class="wf-mono flex shrink-0 items-center gap-2 text-[12px] font-semibold">
                        <span
                          class="inline-flex items-center gap-1 text-white"
                          title="Минимальная продажа WFM"
                        >
                          {item.sell_price !== null ? item.sell_price : "—"}
                          <img src="/aleca/platinum.png" alt="p" class="af-icon-xs" />
                        </span>
                        <Show when={item.ducats > 0}>
                          <span class="inline-flex items-center gap-0.5 text-[#e6c16c]">
                            {item.ducats}
                            <img src="/aleca/ducats.png" alt="d" class="af-icon-xs" />
                          </span>
                        </Show>
                      </div>
                    </div>

                    <Show when={item.category === "sets" && item.set_total_parts > 0}>
                      <div class="h-1 w-full overflow-hidden rounded-full bg-black/30">
                        <div
                          class="h-full transition-[width]"
                          classList={{
                            "bg-[#2dd48f]": item.set_owned_parts >= item.set_total_parts,
                            "bg-[#b59dff]": item.set_owned_parts < item.set_total_parts,
                          }}
                          style={{ width: `${setPct()}%` }}
                        />
                      </div>
                    </Show>

                    <div class="flex items-center justify-between gap-2">
                      <span
                        class="truncate text-[11px] font-medium"
                        classList={{
                          "text-[#f2b866]": overlisted(),
                          "text-[#5ce0a8]": readyToList(),
                          "text-[#8a8c95]": !overlisted() && !readyToList(),
                        }}
                      >
                        {overlisted()
                          ? `${item.listed_for_sale - item.quantity} лишних в ордерах`
                          : item.category === "sets"
                            ? `${item.set_owned_parts}/${item.set_total_parts} частей`
                            : `${toList()} к продаже`}
                      </span>

                      <div class="flex shrink-0 items-center gap-1">
                        <button
                          type="button"
                          data-testid={`inventory-sell-${item.slug}`}
                          onClick={() =>
                            props.onOpenQuotes(item.slug, "sell", Math.max(1, toList() || item.quantity))
                          }
                          class="rounded-md border border-white/10 bg-[#101623]/75 px-2.5 py-0.5 text-[11px] font-medium text-white transition-colors hover:border-[#b59dff]/50 hover:bg-[#5923cb]"
                        >
                          Trade →
                        </button>
                      </div>
                    </div>
                  </div>
                </article>
              );
            }}
          </For>
        </div>
      </Show>
    </section>
  );
};

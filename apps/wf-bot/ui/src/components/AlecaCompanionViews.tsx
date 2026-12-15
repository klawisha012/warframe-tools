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
  fetchMarketFoundry,
  fetchMarketMastery,
  fetchMarketRelics,
  fetchMarketRivens,
  fetchMarketWorldTimers,
} from "../api";
import type {
  FoundryResponse,
  MasteryHelperResponse,
  RelicPlannerResponse,
  RivenExplorerResponse,
  WorldTimersResponse,
} from "../types";
import { RefreshIcon, SearchIcon } from "./Icons";

export interface CompanionViewProps {
  connected: boolean;
  port: number;
  onOpenQuotes: (slug: string, mode: "sell" | "buy", quantity?: number) => void;
}

const CATEGORY_RU: Record<string, string> = {
  all: "Все",
  warframes: "Варфреймы",
  primary: "Основное",
  secondary: "Вторичное",
  melee: "Ближний бой",
  archwing: "Арчвинг",
  companions: "Компаньоны",
};

const CATEGORY_ICON: Record<string, string> = {
  warframes: "/aleca/warframe.png",
  primary: "/aleca/primary.png",
  secondary: "/aleca/pistol.png",
  melee: "/aleca/melee.png",
  archwing: "/aleca/arch.png",
  companions: "/aleca/companion.png",
};

const RELIC_TIER_ICON: Record<string, string> = {
  lith: "/aleca/lith.png",
  meso: "/aleca/meso.png",
  neo: "/aleca/neo.png",
  axi: "/aleca/axi.png",
  requiem: "/aleca/requiem.png",
};

const CYCLE_ICON: Record<string, string> = {
  cetus: "/aleca/earth.png",
  vallis: "/aleca/venus.png",
  cambion: "/aleca/deimos.png",
  duviri: "/aleca/duviriCircuit.png",
  zariman: "/aleca/world.png",
};

function rarityClass(rarity: string): string {
  const r = rarity.toLowerCase();
  if (r === "rare") return "text-[#fcd34d]";
  if (r === "uncommon") return "text-sky-300";
  return "text-[var(--wf-muted)]";
}

// ── 1. RELIC PLANNER ────────────────────────────────────────────────────────────────────────

export const RelicPlannerView: Component<CompanionViewProps> = (props) => {
  const [data, setData] = createSignal<RelicPlannerResponse>({
    available: false,
    total_matched: 0,
    total_owned_relics: 0,
    items: [],
  });
  const [tier, setTier] = createSignal<string>("all");
  const [search, setSearch] = createSignal<string>("");
  const [debounced, setDebounced] = createSignal<string>("");
  const [sort, setSort] = createSignal<string>("plat");
  const [desc, setDesc] = createSignal<boolean>(true);
  const [ownedOnly, setOwnedOnly] = createSignal<boolean>(true);
  const [vaulted, setVaulted] = createSignal<string>("all");
  const [loading, setLoading] = createSignal<boolean>(false);

  let controller: AbortController | null = null;

  createEffect(() => {
    const raw = search();
    const t = window.setTimeout(() => setDebounced(raw), 180);
    onCleanup(() => window.clearTimeout(t));
  });

  createEffect(() => {
    const connected = props.connected;
    const port = props.port;
    const params = {
      tier: tier(),
      q: debounced(),
      sort: sort(),
      desc: desc(),
      ownedOnly: ownedOnly(),
      vaulted: vaulted(),
      limit: 80,
    };
    if (!connected) return;
    controller?.abort();
    const next = new AbortController();
    controller = next;
    setLoading(true);
    void fetchMarketRelics(port, params, next.signal)
      .then((res) => setData(res))
      .catch(() => {})
      .finally(() => {
        if (controller === next) setLoading(false);
      });
  });

  onCleanup(() => controller?.abort());

  return (
    <section data-testid="market-relics-panel" class="space-y-3">
      <div class="wf-surface-card space-y-2 rounded-lg p-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-1">
            {(["all", "lith", "meso", "neo", "axi", "requiem"] as const).map((t) => (
              <button
                type="button"
                onClick={() => setTier(t)}
                class="wf-btn flex items-center gap-1.5 px-2.5 py-1 text-[11px] font-medium uppercase"
                classList={{ "wf-btn-accent": tier() === t }}
              >
                <Show when={RELIC_TIER_ICON[t]}>
                  {(src) => <img src={src()} alt="" class="af-icon-xs" />}
                </Show>
                <span>{t === "all" ? "Все" : t}</span>
              </button>
            ))}
          </div>
          <span class="wf-mono text-[11px] text-[var(--wf-muted)]">
            Реликвий в инв.: <strong class="text-[var(--wf-ink)]">{data().total_owned_relics}</strong> ·
            найдено: {data().total_matched}
          </span>
        </div>

        <div class="flex flex-wrap items-center gap-2 text-[11px]">
          <div class="relative min-w-[180px] flex-1">
            <SearchIcon class="pointer-events-none absolute top-1/2 left-2 h-3.5 w-3.5 -translate-y-1/2 text-[var(--wf-subtle)]" />
            <input
              type="search"
              placeholder="Поиск реликвии или награды..."
              value={search()}
              onInput={(e) => setSearch(e.currentTarget.value)}
              class="wf-input w-full py-1 pr-2 pl-7 text-xs"
            />
          </div>
          <label class="flex cursor-pointer items-center gap-1.5 text-[var(--wf-muted)]">
            <input
              type="checkbox"
              checked={ownedOnly()}
              onChange={(e) => setOwnedOnly(e.currentTarget.checked)}
            />
            <span>Только мои</span>
          </label>
          <select
            value={vaulted()}
            onChange={(e) => setVaulted(e.currentTarget.value)}
            class="wf-input px-2 py-1 text-[11px]"
          >
            <option value="all">Хранилище: все</option>
            <option value="yes">Vaulted</option>
            <option value="no">Доступны</option>
          </select>
          <select
            value={sort()}
            onChange={(e) => setSort(e.currentTarget.value)}
            class="wf-input px-2 py-1 text-[11px]"
          >
            <option value="plat">Соло EV (пл)</option>
            <option value="squad">4x Радшара EV</option>
            <option value="ducats">Дукаты EV</option>
            <option value="amount">Количество</option>
            <option value="name">Имя</option>
          </select>
          <button
            type="button"
            onClick={() => setDesc((d) => !d)}
            class="wf-btn px-2 py-1 text-[11px]"
          >
            {desc() ? "↓" : "↑"}
          </button>
        </div>
      </div>

      <Show
        when={data().items.length > 0}
        fallback={
          <div class="wf-surface-card rounded-lg py-8 text-center text-xs text-[var(--wf-subtle)]">
            {loading() ? "Анализ реликвий..." : "Реликвии по заданным фильтрам не найдены."}
          </div>
        }
      >
        <div class="grid grid-cols-1 gap-2 lg:grid-cols-2">
          <For each={data().items}>
            {(rel) => (
              <article
                data-testid={`relic-card-${rel.slug}`}
                class="wf-surface-card space-y-2 rounded-lg p-3"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex items-center gap-2">
                    <Show when={RELIC_TIER_ICON[rel.tier]}>
                      {(src) => <img src={src()} alt="" class="af-icon-md" />}
                    </Show>
                    <strong class="text-xs text-[var(--wf-ink)]">{rel.name}</strong>
                    <span class="rounded bg-white/[0.06] px-1.5 py-0.5 text-[10px] capitalize text-[var(--wf-muted)]">
                      {rel.refinement}
                    </span>
                    <Show when={rel.vaulted}>
                      <span class="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-[#fcd34d]">
                        Vaulted
                      </span>
                    </Show>
                    <span class="wf-mono text-[11px] font-semibold text-[var(--wf-ink)]">
                      ×{rel.quantity}
                    </span>
                  </div>
                  <div class="wf-mono flex items-center gap-2 text-[11px]">
                    <span class="text-[var(--wf-ok)]" title="Средняя цена в соло">
                      1x: {rel.ev_plat_solo.toFixed(1)}p
                    </span>
                    <span class="font-semibold text-[var(--wf-accent-text)]" title="Средняя цена в 4x радшаре">
                      4x: {rel.ev_plat_squad4.toFixed(1)}p
                    </span>
                    <span class="text-[#fcd34d]">{rel.ev_ducats_solo.toFixed(0)}d</span>
                    <button
                      type="button"
                      onClick={() => props.onOpenQuotes(rel.slug, "sell", Math.max(1, rel.quantity))}
                      class="wf-btn px-1.5 py-0.5 text-[10px]"
                    >
                      WFM
                    </button>
                  </div>
                </div>

                <div class="space-y-1">
                  <For each={rel.rewards}>
                    {(rw) => (
                      <div class="wf-well flex items-center justify-between gap-2 rounded px-2 py-1 text-[11px]">
                        <div class="flex min-w-0 items-center gap-1.5">
                          <span class={`wf-mono text-[10px] ${rarityClass(rw.rarity)}`}>
                            {rw.chance.toFixed(0)}%
                          </span>
                          <button
                            type="button"
                            onClick={() => props.onOpenQuotes(rw.slug, "sell", 1)}
                            class={`truncate text-left hover:underline ${rarityClass(rw.rarity)}`}
                          >
                            {rw.name_ru}
                          </button>
                          <Show when={rw.owned_qty > 0}>
                            <span class="wf-mono rounded bg-[var(--wf-ok-soft)] px-1 text-[9px] text-[var(--wf-ok)]">
                              ×{rw.owned_qty}
                            </span>
                          </Show>
                        </div>
                        <div class="wf-mono flex shrink-0 items-center gap-2 text-[10px]">
                          <span class="text-[var(--wf-ok)]">
                            {rw.sell_price !== null ? `${rw.sell_price}p` : "—"}
                          </span>
                          <Show when={rw.ducats > 0}>
                            <span class="text-[#fcd34d]">{rw.ducats}d</span>
                          </Show>
                        </div>
                      </div>
                    )}
                  </For>
                </div>
              </article>
            )}
          </For>
        </div>
      </Show>
    </section>
  );
};

// ── 2. FOUNDRY ──────────────────────────────────────────────────────────────────────────────

export const FoundryView: Component<CompanionViewProps> = (props) => {
  const [data, setData] = createSignal<FoundryResponse>({
    available: false,
    total_matched: 0,
    ready_count: 0,
    crafting_count: 0,
    owned_count: 0,
    mastered_count: 0,
    items: [],
  });
  const [category, setCategory] = createSignal<string>("all");
  const [status, setStatus] = createSignal<string>("all");
  const [search, setSearch] = createSignal<string>("");
  const [debounced, setDebounced] = createSignal<string>("");
  const [loading, setLoading] = createSignal<boolean>(false);

  let controller: AbortController | null = null;

  createEffect(() => {
    const raw = search();
    const t = window.setTimeout(() => setDebounced(raw), 180);
    onCleanup(() => window.clearTimeout(t));
  });

  createEffect(() => {
    const connected = props.connected;
    const port = props.port;
    const params = { category: category(), status: status(), q: debounced(), limit: 90 };
    if (!connected) return;
    controller?.abort();
    const next = new AbortController();
    controller = next;
    setLoading(true);
    void fetchMarketFoundry(port, params, next.signal)
      .then((res) => setData(res))
      .catch(() => {})
      .finally(() => {
        if (controller === next) setLoading(false);
      });
  });

  onCleanup(() => controller?.abort());

  return (
    <section data-testid="market-foundry-panel" class="space-y-3">
      <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
        <div class="wf-surface-card rounded-lg p-2.5">
          <div class="text-[10px] text-[var(--wf-subtle)]">Готово к крафту</div>
          <div class="wf-mono mt-0.5 text-sm font-semibold text-[var(--wf-ok)]">
            {data().ready_count}
          </div>
        </div>
        <div class="wf-surface-card rounded-lg p-2.5">
          <div class="text-[10px] text-[var(--wf-subtle)]">В кузнице</div>
          <div class="wf-mono mt-0.5 text-sm font-semibold text-[#fcd34d]">
            {data().crafting_count}
          </div>
        </div>
        <div class="wf-surface-card rounded-lg p-2.5">
          <div class="text-[10px] text-[var(--wf-subtle)]">В арсенале</div>
          <div class="wf-mono mt-0.5 text-sm font-semibold text-[var(--wf-ink)]">
            {data().owned_count}
          </div>
        </div>
        <div class="wf-surface-card rounded-lg p-2.5">
          <div class="text-[10px] text-[var(--wf-subtle)]">Изучено (MR)</div>
          <div class="wf-mono mt-0.5 text-sm font-semibold text-[var(--wf-accent-text)]">
            {data().mastered_count}
          </div>
        </div>
      </div>

      <div class="wf-surface-card space-y-2 rounded-lg p-2.5">
        <div class="flex flex-wrap items-center gap-1">
          {(["all", "warframes", "primary", "secondary", "melee", "archwing", "companions"] as const).map(
            (c) => (
              <button
                type="button"
                onClick={() => setCategory(c)}
                class="wf-btn flex items-center gap-1.5 px-2 py-1 text-[11px]"
                classList={{ "wf-btn-accent": category() === c }}
              >
                <Show when={CATEGORY_ICON[c]}>
                  {(src) => <img src={src()} alt="" class="af-icon-xs" />}
                </Show>
                <span>{CATEGORY_RU[c] ?? c}</span>
              </button>
            ),
          )}
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative min-w-[180px] flex-1">
            <SearchIcon class="pointer-events-none absolute top-1/2 left-2 h-3.5 w-3.5 -translate-y-1/2 text-[var(--wf-subtle)]" />
            <input
              type="search"
              placeholder="Поиск варфрейма или оружия..."
              value={search()}
              onInput={(e) => setSearch(e.currentTarget.value)}
              class="wf-input w-full py-1 pr-2 pl-7 text-xs"
            />
          </div>
          <select
            value={status()}
            onChange={(e) => setStatus(e.currentTarget.value)}
            class="wf-input px-2 py-1 text-[11px]"
          >
            <option value="all">Статус: все</option>
            <option value="ready">Готово к крафту</option>
            <option value="crafting">В кузнице</option>
            <option value="missing">Не хватает частей</option>
            <option value="unmastered">Не изучено</option>
            <option value="owned">В арсенале</option>
            <option value="mastered">Изучено</option>
          </select>
        </div>
      </div>

      <Show
        when={data().items.length > 0}
        fallback={
          <div class="wf-surface-card rounded-lg py-8 text-center text-xs text-[var(--wf-subtle)]">
            {loading() ? "Загрузка кузницы..." : "Предметы не найдены."}
          </div>
        }
      >
        <div class="grid grid-cols-1 gap-2 md:grid-cols-2 lg:grid-cols-3">
          <For each={data().items}>
            {(item) => (
              <article class="wf-surface-card flex flex-col justify-between gap-2 rounded-lg p-2.5">
                <div class="space-y-1.5">
                  <div class="flex items-start justify-between gap-2">
                    <div class="flex min-w-0 items-center gap-2">
                      <Show when={item.image_url}>
                        {(src) => (
                          <img
                            src={src()}
                            alt=""
                            loading="lazy"
                            class="h-10 w-10 shrink-0 rounded bg-[#101623]/75 object-contain p-0.5"
                          />
                        )}
                      </Show>
                      <div class="min-w-0">
                        <div class="truncate text-xs font-semibold text-[var(--wf-ink)]">
                          {item.name}
                        </div>
                        <div class="text-[10px] text-[var(--wf-subtle)]">
                          {CATEGORY_RU[item.category] ?? item.category}
                          {item.mastery_req > 0 ? ` · MR ${item.mastery_req}` : ""}
                        </div>
                      </div>
                    </div>
                    <div class="flex shrink-0 flex-wrap gap-1 text-[9px] font-semibold">
                      <Show when={item.ready_to_build}>
                        <span class="rounded bg-[var(--wf-ok-soft)] px-1.5 py-0.5 text-[var(--wf-ok)]">
                          ГОТОВО
                        </span>
                      </Show>
                      <Show when={item.crafting}>
                        <span class="rounded bg-amber-500/15 px-1.5 py-0.5 text-[#fcd34d]">
                          КРАФТ
                        </span>
                      </Show>
                      <Show when={item.mastered}>
                        <span class="inline-flex items-center gap-1 rounded bg-[var(--wf-accent-soft)] px-1.5 py-0.5 text-[var(--wf-accent-text)]">
                          <img src="/aleca/mastered_laurel.png" alt="" class="h-3 w-3 object-contain" />
                          MR
                        </span>
                      </Show>
                    </div>
                  </div>

                  <Show when={item.components.length > 0}>
                    <div class="space-y-1">
                      <For each={item.components}>
                        {(c) => (
                          <div class="wf-well flex items-center justify-between gap-1.5 rounded px-2 py-0.5 text-[10px]">
                            <span
                              class="truncate"
                              classList={{
                                "text-[var(--wf-ok)]": c.owned >= c.needed,
                                "text-[var(--wf-muted)]": c.owned < c.needed,
                              }}
                            >
                              {c.name_ru}
                            </span>
                            <div class="flex shrink-0 items-center gap-1.5">
                              <span class="wf-mono">
                                {c.owned}/{c.needed}
                              </span>
                              <Show when={c.owned < c.needed && c.tradable}>
                                <button
                                  type="button"
                                  onClick={() => props.onOpenQuotes(c.slug, "buy", c.needed - c.owned)}
                                  class="wf-btn px-1 py-0 text-[9px]"
                                  title="Купить недостающую часть на WFM"
                                >
                                  {c.sell_price ? `${c.sell_price}p` : "WFM"}
                                </button>
                              </Show>
                            </div>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </div>
              </article>
            )}
          </For>
        </div>
      </Show>
    </section>
  );
};

// ── 3. RIVEN EXPLORER ───────────────────────────────────────────────────────────────────────

export const RivenExplorerView: Component<CompanionViewProps> = (props) => {
  const [data, setData] = createSignal<RivenExplorerResponse>({
    available: false,
    total_rivens: 0,
    veiled_count: 0,
    unveiled_count: 0,
    items: [],
  });
  const [filter, setFilter] = createSignal<string>("all");
  const [search, setSearch] = createSignal<string>("");
  const [loading, setLoading] = createSignal<boolean>(false);

  let controller: AbortController | null = null;

  createEffect(() => {
    const connected = props.connected;
    const port = props.port;
    const params = { filter: filter(), q: search() };
    if (!connected) return;
    controller?.abort();
    const next = new AbortController();
    controller = next;
    setLoading(true);
    void fetchMarketRivens(port, params, next.signal)
      .then((res) => setData(res))
      .catch(() => {})
      .finally(() => {
        if (controller === next) setLoading(false);
      });
  });

  onCleanup(() => controller?.abort());

  return (
    <section data-testid="market-rivens-panel" class="space-y-3">
      <div class="wf-surface-card flex flex-wrap items-center justify-between gap-2 rounded-lg p-3">
        <div class="flex items-center gap-3 text-xs">
          <span>
            Всего: <strong class="wf-mono text-[var(--wf-ink)]">{data().total_rivens}</strong>
          </span>
          <span class="text-[var(--wf-ok)]">
            Открытых: <strong class="wf-mono">{data().unveiled_count}</strong>
          </span>
          <span class="text-[var(--wf-muted)]">
            Закрытых: <strong class="wf-mono">{data().veiled_count}</strong>
          </span>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <div class="wf-well flex items-center gap-0.5 rounded-md p-0.5">
            {(
              [
                ["all", "Все"],
                ["unveiled", "Открытые"],
                ["veiled", "Закрытые"],
              ] as const
            ).map(([id, label]) => (
              <button
                type="button"
                onClick={() => setFilter(id)}
                class="wf-btn px-2 py-0.5 text-[11px]"
                classList={{
                  "wf-btn-accent": filter() === id,
                  "border-transparent bg-transparent": filter() !== id,
                }}
              >
                {label}
              </button>
            ))}
          </div>
          <input
            type="search"
            placeholder="Поиск по оружию или стату..."
            value={search()}
            onInput={(e) => setSearch(e.currentTarget.value)}
            class="wf-input w-48 px-2.5 py-1 text-xs"
          />
        </div>
      </div>

      <Show
        when={data().items.length > 0}
        fallback={
          <div class="wf-surface-card rounded-lg py-8 text-center text-xs text-[var(--wf-subtle)]">
            {loading() ? "Загрузка модов разлома..." : "Моды разлома не найдены."}
          </div>
        }
      >
        <div class="grid grid-cols-1 gap-2 md:grid-cols-2 lg:grid-cols-3">
          <For each={data().items}>
            {(rv) => (
              <article class="wf-surface-card space-y-2 rounded-lg p-3">
                <div class="flex items-start justify-between gap-2">
                  <div class="flex items-start gap-2">
                    <img src="/aleca/rivenIcon.png" alt="" class="af-icon-md mt-0.5" />
                    <div>
                      <div class="text-xs font-semibold text-purple-300">{rv.weapon_name}</div>
                      <div class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                        {rv.riven_type} · {rv.polarity}
                        {rv.mastery_req > 0 ? ` · MR ${rv.mastery_req}` : ""}
                      </div>
                    </div>
                  </div>
                  <div class="wf-mono flex shrink-0 items-center gap-1 text-[10px]">
                    <span class="rounded bg-white/[0.06] px-1.5 py-0.5">R{rv.rank}</span>
                    <Show when={rv.rerolls > 0}>
                      <span class="rounded bg-purple-500/15 px-1.5 py-0.5 text-purple-200">
                        ↻{rv.rerolls}
                      </span>
                    </Show>
                  </div>
                </div>

                <Show
                  when={!rv.veiled}
                  fallback={
                    <div class="wf-well rounded px-2 py-1.5 text-[11px] text-[var(--wf-muted)]">
                      Испытание: {rv.challenge ?? "Неизвестно"}
                    </div>
                  }
                >
                  <div class="space-y-1">
                    <For each={rv.stats}>
                      {(st) => (
                        <div
                          class="wf-well flex items-center justify-between rounded px-2 py-1 text-[11px]"
                          classList={{
                            "text-[var(--wf-ok)]": !st.is_curse,
                            "text-[#fda4af]": st.is_curse,
                          }}
                        >
                          <span>{st.label}</span>
                          <span class="wf-mono font-semibold">
                            {st.is_curse ? "-" : "+"}
                            {(Math.abs(st.value) * 100).toFixed(1)}%
                          </span>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
              </article>
            )}
          </For>
        </div>
      </Show>
    </section>
  );
};

// ── 4. MASTERY HELPER ───────────────────────────────────────────────────────────────────────

export const MasteryHelperView: Component<CompanionViewProps> = (props) => {
  const [data, setData] = createSignal<MasteryHelperResponse>({
    available: false,
    player_level: 0,
    total_mastery_xp: 0,
    current_rank_xp: 0,
    next_rank_xp: 1,
    mastered_items: 0,
    total_masterable: 0,
    categories: [],
    unmastered: [],
  });
  const [category, setCategory] = createSignal<string>("all");
  const [search, setSearch] = createSignal<string>("");
  const [debounced, setDebounced] = createSignal<string>("");
  const [loading, setLoading] = createSignal<boolean>(false);

  let controller: AbortController | null = null;

  createEffect(() => {
    const raw = search();
    const t = window.setTimeout(() => setDebounced(raw), 180);
    onCleanup(() => window.clearTimeout(t));
  });

  createEffect(() => {
    const connected = props.connected;
    const port = props.port;
    const params = { category: category(), q: debounced(), limit: 90 };
    if (!connected) return;
    controller?.abort();
    const next = new AbortController();
    controller = next;
    setLoading(true);
    void fetchMarketMastery(port, params, next.signal)
      .then((res) => setData(res))
      .catch(() => {})
      .finally(() => {
        if (controller === next) setLoading(false);
      });
  });

  onCleanup(() => controller?.abort());

  const pct = createMemo(() => {
    const d = data();
    return Math.min(100, Math.round((d.current_rank_xp / Math.max(1, d.next_rank_xp)) * 100));
  });

  return (
    <section data-testid="market-mastery-panel" class="space-y-3">
      {/* MR Progress Header */}
      <div class="wf-surface-card space-y-2 rounded-lg p-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2.5">
            <span class="wf-mono flex h-9 w-9 items-center justify-center rounded-lg bg-[var(--wf-accent-soft)] text-sm font-bold text-[var(--wf-accent-text)]">
              {data().player_level}
            </span>
            <div>
              <div class="text-xs font-semibold text-[var(--wf-ink)]">
                Ранг мастерства {data().player_level} → {data().player_level + 1}
              </div>
              <div class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                Изучено {data().mastered_items} / {data().total_masterable} предметов · Всего{" "}
                {data().total_mastery_xp.toLocaleString()} XP
              </div>
            </div>
          </div>
          <span class="wf-mono text-xs font-semibold text-[var(--wf-ink)]">{pct()}%</span>
        </div>
        <div class="h-2 w-full overflow-hidden rounded-full bg-white/[0.06]">
          <div class="h-full bg-[var(--wf-accent-text)] transition-[width]" style={{ width: `${pct()}%` }} />
        </div>
        <div class="grid grid-cols-2 gap-1.5 pt-1 sm:grid-cols-3 lg:grid-cols-6">
          <For each={data().categories}>
            {(c) => (
              <div class="wf-well rounded px-2 py-1 text-[10px]">
                <div class="text-[var(--wf-muted)]">{CATEGORY_RU[c.category] ?? c.category}</div>
                <div class="wf-mono font-semibold text-[var(--wf-ink)]">
                  {c.mastered}/{c.total}
                </div>
              </div>
            )}
          </For>
        </div>
      </div>

      {/* Unmastered Filter & List */}
      <div class="wf-surface-card flex flex-wrap items-center justify-between gap-2 rounded-lg p-2.5">
        <div class="flex flex-wrap items-center gap-1">
          {(["all", "warframes", "primary", "secondary", "melee", "archwing", "companions"] as const).map(
            (c) => (
              <button
                type="button"
                onClick={() => setCategory(c)}
                class="wf-btn px-2 py-0.5 text-[11px]"
                classList={{ "wf-btn-accent": category() === c }}
              >
                {CATEGORY_RU[c] ?? c}
              </button>
            ),
          )}
        </div>
        <input
          type="search"
          placeholder="Поиск неизученного..."
          value={search()}
          onInput={(e) => setSearch(e.currentTarget.value)}
          class="wf-input w-48 px-2.5 py-1 text-xs"
        />
      </div>

      <Show
        when={data().unmastered.length > 0}
        fallback={
          <div class="wf-surface-card rounded-lg py-6 text-center text-xs text-[var(--wf-subtle)]">
            {loading() ? "Загрузка мастерства..." : "Нет неизученных предметов по фильтру."}
          </div>
        }
      >
        <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-2 lg:grid-cols-3">
          <For each={data().unmastered}>
            {(item) => (
              <div class="wf-surface-card flex items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-xs">
                <div class="flex min-w-0 items-center gap-2">
                  <Show when={item.image_url}>
                    {(src) => (
                      <img
                        src={src()}
                        alt=""
                        loading="lazy"
                        class="h-8 w-8 shrink-0 rounded bg-[#101623]/75 object-contain p-0.5"
                      />
                    )}
                  </Show>
                  <div class="min-w-0">
                    <div class="flex items-center gap-1.5">
                      <span class="truncate font-medium text-[var(--wf-ink)]">{item.name}</span>
                      <Show when={item.owned}>
                        <span class="rounded bg-[var(--wf-ok-soft)] px-1 text-[9px] font-semibold text-[var(--wf-ok)]">
                          В арсенале
                        </span>
                      </Show>
                      <Show when={!item.owned && item.ready_to_build}>
                        <span class="rounded bg-amber-500/15 px-1 text-[9px] font-semibold text-[#fcd34d]">
                          Скрафтить
                        </span>
                      </Show>
                    </div>
                    <div class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                      {CATEGORY_RU[item.category] ?? item.category} · +{item.potential_mastery_xp} XP
                    </div>
                  </div>
                </div>
                <Show when={item.is_prime}>
                  <button
                    type="button"
                    onClick={() => props.onOpenQuotes(item.slug, "buy", 1)}
                    class="wf-btn shrink-0 px-1.5 py-0.5 text-[10px]"
                  >
                    WFM
                  </button>
                </Show>
              </div>
            )}
          </For>
        </div>
      </Show>
    </section>
  );
};

// ── 5. WORLD TIMERS & ACCOUNT STATS ─────────────────────────────────────────────────────────

export const WorldTimersView: Component<{ connected: boolean; port: number }> = (props) => {
  const [data, setData] = createSignal<WorldTimersResponse | null>(null);
  const [fissureTier, setFissureTier] = createSignal<string>("all");
  const [steelPathOnly, setSteelPathOnly] = createSignal<boolean>(false);
  const [loading, setLoading] = createSignal<boolean>(false);

  const load = (force = false) => {
    if (!props.connected) return;
    setLoading(true);
    void fetchMarketWorldTimers(props.port, force)
      .then((res) => setData(res))
      .finally(() => setLoading(false));
  };

  createEffect(() => {
    if (props.connected) load(false);
  });

  const filteredFissures = createMemo(() => {
    const d = data();
    if (!d) return [];
    return d.fissures.filter((f) => {
      if (steelPathOnly() && !f.is_hard) return false;
      if (fissureTier() !== "all" && f.tier.toLowerCase() !== fissureTier()) return false;
      return true;
    });
  });

  return (
    <section data-testid="market-world-panel" class="space-y-3">
      {/* Account Stats + Refresh */}
      <div class="wf-surface-card flex flex-wrap items-center justify-between gap-3 rounded-lg p-3">
        <div class="flex flex-wrap items-center gap-3 text-xs">
          <span class="font-semibold text-[var(--wf-ink)]">Мир и Статистика</span>
          <Show when={data()?.summary.available}>
            <span class="wf-mono text-[11px] text-[var(--wf-muted)]">
              MR {data()!.summary.player_level} · Варфреймы: {data()!.owned_warframes} · Оружие:{" "}
              {data()!.owned_weapons} · Компаньоны: {data()!.owned_companions} · Разломы:{" "}
              {data()!.owned_rivens}
            </span>
          </Show>
        </div>
        <button
          type="button"
          disabled={!props.connected || loading()}
          onClick={() => load(true)}
          class="wf-btn px-2 py-1 text-[11px]"
        >
          <RefreshIcon class={loading() ? "h-3 w-3 motion-safe:animate-spin" : "h-3 w-3"} />
          <span>Обновить мир</span>
        </button>
      </div>

      <Show when={data()?.last_error}>
        <div class="rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]">
          {data()!.last_error}
        </div>
      </Show>

      {/* Open-World Cycles + Baro */}
      <Show when={data()}>
        {(d) => (
          <>
            <div class="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-6">
              <For each={d().cycles}>
                {(c) => (
                  <div class="wf-surface-card flex items-center gap-2.5 rounded-lg p-2.5">
                    <img
                      src={CYCLE_ICON[c.id] ?? "/aleca/world.png"}
                      alt=""
                      class="h-7 w-7 shrink-0 rounded object-contain"
                    />
                    <div class="min-w-0">
                      <div class="truncate text-[10px] text-[var(--wf-subtle)]">{c.name}</div>
                      <div class="mt-0.5 text-xs font-semibold capitalize text-[var(--wf-ink)]">
                        {c.state}
                      </div>
                      <div class="wf-mono text-[10px] text-[var(--wf-muted)]">{c.time_left}</div>
                    </div>
                  </div>
                )}
              </For>
              <div class="wf-surface-card flex items-center gap-2.5 rounded-lg p-2.5">
                <img src="/aleca/ducats.png" alt="" class="h-7 w-7 shrink-0 object-contain" />
                <div class="min-w-0">
                  <div class="text-[10px] text-[var(--wf-subtle)]">Баро Ки'Тиир</div>
                  <div
                    class="mt-0.5 text-xs font-semibold"
                    classList={{
                      "text-[var(--wf-ok)]": d().baro.active,
                      "text-[var(--wf-ink)]": !d().baro.active,
                    }}
                  >
                    {d().baro.active ? "В Реле!" : "В пути"}
                  </div>
                  <div class="wf-mono truncate text-[10px] text-[var(--wf-muted)]" title={d().baro.location}>
                    {d().baro.time_left}
                  </div>
                </div>
              </div>
            </div>

            {/* Sortie & Archon Hunt */}
            <div class="grid grid-cols-1 gap-2 md:grid-cols-2">
              <Show when={d().sortie.missions.length > 0}>
                <div class="wf-surface-card space-y-1.5 rounded-lg p-3">
                  <div class="flex items-center justify-between text-xs">
                    <strong class="text-[var(--wf-ink)]">Вылазка: {d().sortie.boss}</strong>
                    <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">{d().sortie.eta}</span>
                  </div>
                  <For each={d().sortie.missions}>
                    {(m, i) => (
                      <div class="wf-well rounded px-2 py-1 text-[11px]">
                        <span class="font-medium text-[var(--wf-ink)]">
                          {i() + 1}. {m.mission_type}
                        </span>{" "}
                        <span class="text-[var(--wf-subtle)]">· {m.node}</span>
                        <Show when={m.modifier}>
                          <div class="text-[10px] text-[var(--wf-muted)]">{m.modifier}</div>
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </Show>

              <Show when={d().archon_hunt.missions.length > 0}>
                <div class="wf-surface-card space-y-1.5 rounded-lg p-3">
                  <div class="flex items-center justify-between text-xs">
                    <strong class="text-[var(--wf-ink)]">Охота на Архонта: {d().archon_hunt.boss}</strong>
                    <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                      {d().archon_hunt.eta}
                    </span>
                  </div>
                  <For each={d().archon_hunt.missions}>
                    {(m, i) => (
                      <div class="wf-well rounded px-2 py-1 text-[11px]">
                        <span class="font-medium text-[var(--wf-ink)]">
                          {i() + 1}. {m.mission_type}
                        </span>{" "}
                        <span class="text-[var(--wf-subtle)]">· {m.node}</span>
                      </div>
                    )}
                  </For>
                </div>
              </Show>
            </div>

            {/* Void Fissures */}
            <div class="wf-surface-card space-y-2 rounded-lg p-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1">
                  <span class="mr-1 text-xs font-semibold text-[var(--wf-ink)]">Разрывы Бездны</span>
                  {(["all", "lith", "meso", "neo", "axi", "requiem", "omnia"] as const).map((t) => (
                    <button
                      type="button"
                      onClick={() => setFissureTier(t)}
                      class="wf-btn px-2 py-0.5 text-[10px] uppercase"
                      classList={{ "wf-btn-accent": fissureTier() === t }}
                    >
                      {t === "all" ? "Все" : t}
                    </button>
                  ))}
                </div>
                <label class="flex cursor-pointer items-center gap-1.5 text-[11px] text-[var(--wf-muted)]">
                  <input
                    type="checkbox"
                    checked={steelPathOnly()}
                    onChange={(e) => setSteelPathOnly(e.currentTarget.checked)}
                  />
                  <span>Только Стальной путь</span>
                </label>
              </div>
              <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-2 lg:grid-cols-3">
                <For each={filteredFissures()}>
                  {(f) => (
                    <div class="wf-well flex items-center justify-between gap-2 rounded px-2.5 py-1.5 text-[11px]">
                      <div class="min-w-0">
                        <div class="flex items-center gap-1.5">
                          <span class="font-semibold text-[var(--wf-ink)]">{f.tier}</span>
                          <span class="truncate text-[var(--wf-muted)]">{f.mission_type}</span>
                          <Show when={f.is_hard}>
                            <span class="rounded bg-amber-500/15 px-1 text-[9px] font-semibold text-[#fcd34d]">
                              SP
                            </span>
                          </Show>
                          <Show when={f.is_storm}>
                            <span class="rounded bg-sky-500/15 px-1 text-[9px] font-semibold text-sky-300">
                              RJ
                            </span>
                          </Show>
                        </div>
                        <div class="truncate text-[10px] text-[var(--wf-subtle)]">
                          {f.node} · {f.enemy}
                        </div>
                      </div>
                      <span class="wf-mono shrink-0 text-[10px] text-[var(--wf-muted)]">
                        {f.eta}
                      </span>
                    </div>
                  )}
                </For>
              </div>
            </div>
          </>
        )}
      </Show>
    </section>
  );
};

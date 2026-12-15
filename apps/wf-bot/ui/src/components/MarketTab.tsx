import {
  For,
  Match,
  Show,
  Switch,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  type Component,
} from "solid-js";
import {
  deleteMarketTrade,
  fetchMarketAccount,
  fetchMarketAnalytics,
  fetchMarketItemDetail,
  fetchMarketItems,
  fetchMarketLiveFeed,
  fetchMarketMyOrders,
  postMarketBulkRepriceStart,
  postMarketBulkRepriceStop,
  postMarketCloseOrder,
  postMarketCreateOrder,
  postMarketDeleteAllOrders,
  postMarketDeleteOrder,
  postMarketLogin,
  postMarketLogout,
  postMarketManualTrade,
  postMarketScanStart,
  postMarketScanStop,
  postMarketSync,
  postMarketUpdateOrder,
  postMarketVisibilityAll,
  postMarketWsReconnect,
  postMarketWsStatus,
} from "../api";
import {
  type MarketAccount,
  type MarketAnalyticsResponse,
  type MarketItemPrice,
  type MarketLiveEvent,
  type MarketMyOrder,
  type MarketMyOrdersResponse,
  type MarketOrder,
  type MarketPlatform,
  type MarketScanState,
  type MarketSort,
  type MarketWsState,
  defaultMarketAccount,
  defaultMarketAnalyticsResponse,
  defaultMarketMyOrdersResponse,
  defaultMarketWsState,
} from "../types";
import {
  FoundryView,
  MasteryHelperView,
  RelicPlannerView,
  RivenExplorerView,
  WorldTimersView,
} from "./AlecaCompanionViews";
import { RefreshIcon, SearchIcon } from "./Icons";
import { InventoryView } from "./InventoryView";

export interface MarketTabProps {
  connected: boolean;
  port: number;
  scanState: MarketScanState;
  onStateChange: (next: MarketScanState) => void;
}

type MarketSubView =
  | "quotes"
  | "orders"
  | "inventory"
  | "relics"
  | "foundry"
  | "rivens"
  | "mastery"
  | "world"
  | "analytics"
  | "live";
type AnalyticsDetailTab = "history" | "sales" | "purchases" | "partners";
type OrderCategory = "all" | "parts" | "relics" | "mods" | "arcanes" | "sets" | "misc";
type OrderSortKey = "name" | "platinum" | "quantity";
type CategorySortKey = "net" | "received" | "spent";

const ORDER_CATEGORIES: readonly { id: OrderCategory; label: string }[] = [
  { id: "all", label: "Все" },
  { id: "parts", label: "Части" },
  { id: "relics", label: "Реликвии" },
  { id: "mods", label: "Моды" },
  { id: "arcanes", label: "Мистики" },
  { id: "sets", label: "Сеты" },
  { id: "misc", label: "Прочее" },
];

function orderMatchesCategory(o: MarketMyOrder, cat: OrderCategory): boolean {
  if (cat === "all") return true;
  const tags = o.tags;
  const isSet = tags.includes("set");
  const isRelic = tags.includes("relic");
  const isMod = tags.includes("mod");
  const isArcane = tags.includes("arcane_enhancement");
  const isPart = !isSet && (tags.includes("prime") || tags.includes("component") || tags.includes("blueprint"));
  if (cat === "sets") return isSet;
  if (cat === "relics") return isRelic;
  if (cat === "mods") return isMod;
  if (cat === "arcanes") return isArcane;
  if (cat === "parts") return isPart;
  return !isSet && !isRelic && !isMod && !isArcane && !isPart;
}

function isSignificantPriceDiff(current: number, ref: number | null): boolean {
  if (ref === null || ref <= 0 || ref === current) return false;
  return Math.abs(ref - current) >= Math.max(5, current * 0.2);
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

const CATEGORY_LABELS: Record<string, string> = {
  set: "Сеты",
  prime: "Прайм",
  mod: "Моды",
  arcane: "Мистики",
  relic: "Реликвии",
  riven: "Разломы",
  other: "Прочее",
};

const PAGE_SIZE = 40;

function formatAge(unixSec: number): string {
  if (!unixSec) return "—";
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - unixSec);
  if (diff < 60) return `${diff}с`;
  if (diff < 3600) return `${Math.floor(diff / 60)}м`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}ч`;
  return `${Math.floor(diff / 86400)}д`;
}

function orderVariantKey(o: MarketOrder): string {
  if (o.rank !== null) return `r:${o.rank}`;
  if (o.subtype) return `s:${o.subtype}`;
  return "";
}

function orderVariantLabel(key: string): string {
  if (key.startsWith("r:")) return `Ранг ${key.slice(2)}`;
  if (key.startsWith("s:")) return key.slice(2);
  return key;
}

function buildWhisper(item: MarketItemPrice, order: MarketOrder, side: "buy" | "sell"): string {
  const rankPart = order.rank !== null ? ` (rank ${order.rank})` : "";
  const subPart = order.subtype ? ` (${order.subtype})` : "";
  const verb = side === "buy" ? "buy" : "sell";
  return `/w ${order.ingame_name} Hi! I want to ${verb}: "${item.name_en}${rankPart}${subPart}" for ${order.platinum} platinum. (warframe.market)`;
}

function unitPrice(o: MarketOrder): number {
  return o.platinum / Math.max(1, o.per_trade);
}

export const MarketTab: Component<MarketTabProps> = (props) => {
  const [subView, setSubView] = createSignal<MarketSubView>("quotes");

  // ── Quotes & Catalog state ───────────────────────────────────────────────────────────────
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
  const [notice, setNotice] = createSignal<string | null>(null);

  // AlecaFrame Buy/Sell Quotes drawer state
  const [selectedSlug, setSelectedSlug] = createSignal<string | null>(null);
  const [detail, setDetail] = createSignal<MarketItemPrice | null>(null);
  const [detailLoading, setDetailLoading] = createSignal<boolean>(false);
  const [quoteMode, setQuoteMode] = createSignal<"sell" | "buy">("sell");
  const [inGameOnly, setInGameOnly] = createSignal<boolean>(true);
  const [variantFilter, setVariantFilter] = createSignal<string>("");
  const [copiedKey, setCopiedKey] = createSignal<string | null>(null);

  // Inline Order Composer (AlecaFrame marketQuotes)
  const [composerOpen, setComposerOpen] = createSignal<boolean>(false);
  const [compPrice, setCompPrice] = createSignal<string>("");
  const [compQty, setCompQty] = createSignal<string>("1");
  const [compRank, setCompRank] = createSignal<string>("0");
  const [compSubtype, setCompSubtype] = createSignal<string>("");
  const [compBusy, setCompBusy] = createSignal<boolean>(false);

  // ── My Orders & Account state (AlecaFrame warframeMarket.html) ───────────────────────────
  const [account, setAccount] = createSignal<MarketAccount>(defaultMarketAccount());
  const [myOrders, setMyOrders] = createSignal<MarketMyOrdersResponse>(
    defaultMarketMyOrdersResponse(),
  );
  const [ordersLoading, setOrdersLoading] = createSignal<boolean>(false);
  const [ordersSearch, setOrdersSearch] = createSignal<string>("");
  const [ordersCategory, setOrdersCategory] = createSignal<OrderCategory>("all");
  const [ordersTypeFilter, setOrdersTypeFilter] = createSignal<"all" | "sell" | "buy">("all");
  const [ordersVisFilter, setOrdersVisFilter] = createSignal<"all" | "visible" | "hidden">("all");
  const [ordersSort, setOrdersSort] = createSignal<OrderSortKey>("name");
  const [ordersSortDesc, setOrdersSortDesc] = createSignal<boolean>(false);
  const [confirmDeleteId, setConfirmDeleteId] = createSignal<string | null>(null);
  const [confirmDeleteAll, setConfirmDeleteAll] = createSignal<boolean>(false);
  const [editingId, setEditingId] = createSignal<string | null>(null);
  const [editPrice, setEditPrice] = createSignal<string>("");
  const [editQty, setEditQty] = createSignal<string>("");
  const [loginEmail, setLoginEmail] = createSignal<string>("");
  const [loginPass, setLoginPass] = createSignal<string>("");
  const [loginBusy, setLoginBusy] = createSignal<boolean>(false);

  // ── WebSocket Live Feed & Presence state ────────────────────────────────────────────────
  const [wsState, setWsState] = createSignal<MarketWsState>(
    props.scanState.ws ?? defaultMarketWsState(),
  );
  const [liveEvents, setLiveEvents] = createSignal<MarketLiveEvent[]>([]);
  const [showLiveFeed, setShowLiveFeed] = createSignal<boolean>(true);
  const [liveFilterType, setLiveFilterType] = createSignal<"all" | "sell" | "buy">("all");
  const [liveSearch, setLiveSearch] = createSignal<string>("");
  const [wsBusy, setWsBusy] = createSignal<boolean>(false);

  // ── Analytics & EE.log Trade History state (AlecaFrame proAnalytics.html) ────────────────
  const [analytics, setAnalytics] = createSignal<MarketAnalyticsResponse>(
    defaultMarketAnalyticsResponse(),
  );
  const [analyticsTab, setAnalyticsTab] = createSignal<AnalyticsDetailTab>("history");
  const [analyticsCatSort, setAnalyticsCatSort] = createSignal<CategorySortKey>("net");
  const [analyticsRankSearch, setAnalyticsRankSearch] = createSignal<string>("");
  const [analyticsPage, setAnalyticsPage] = createSignal<number>(1);
  const [tradePartner, setTradePartner] = createSignal<string>("");
  const [tradeItem, setTradeItem] = createSignal<string>("");
  const [tradePlat, setTradePlat] = createSignal<string>("");
  const [tradeQty, setTradeQty] = createSignal<string>("1");
  const [tradeSide, setTradeSide] = createSignal<"sale" | "purchase">("sale");

  let listController: AbortController | null = null;
  let detailController: AbortController | null = null;

  const flashNotice = (msg: string) => {
    setNotice(msg);
    window.setTimeout(() => {
      if (notice() === msg) setNotice(null);
    }, 3500);
  };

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
      if (listController === controller) setLoading(false);
    }
  };

  const loadAccount = async () => {
    if (!props.connected) return;
    try {
      setAccount(await fetchMarketAccount(props.port));
    } catch {
      // Non-fatal
    }
  };

  const loadMyOrders = async () => {
    if (!props.connected) return;
    setOrdersLoading(true);
    try {
      const res = await fetchMarketMyOrders(props.port);
      setMyOrders(res);
      setAccount(res.account);
      setLocalError(null);
    } catch (err: unknown) {
      setLocalError(err instanceof Error ? err.message : String(err));
    } finally {
      setOrdersLoading(false);
    }
  };

  const loadAnalytics = async () => {
    if (!props.connected) return;
    try {
      setAnalytics(await fetchMarketAnalytics(props.port));
    } catch (err: unknown) {
      setLocalError(err instanceof Error ? err.message : String(err));
    }
  };

  const loadLiveFeed = async () => {
    if (!props.connected) return;
    try {
      const feed = await fetchMarketLiveFeed(props.port);
      setWsState(feed.ws);
      setLiveEvents(feed.events);
    } catch {
      // Non-fatal
    }
  };

  createEffect(() => {
    if (!props.connected) return;
    const _port = props.port;
    void _port;
    void loadAccount();
    void loadLiveFeed();
    const id = window.setInterval(() => {
      void loadLiveFeed();
    }, 1500);
    onCleanup(() => window.clearInterval(id));
  });

  createEffect(() => {
    const _connected = props.connected;
    const _port = props.port;
    const _q = debouncedQuery();
    const _tag = tag();
    const _sort = sort();
    const _priced = pricedOnly();
    const _offset = offset();
    void [_port, _q, _tag, _sort, _priced, _offset];
    if (!_connected || subView() !== "quotes") return;
    void loadList();
    onCleanup(() => listController?.abort());
  });

  createEffect(() => {
    if (!props.connected) return;
    const view = subView();
    if (view === "orders") void loadMyOrders();
    if (view === "analytics") void loadAnalytics();
  });

  createEffect(() => {
    if (!props.connected || !props.scanState.running) return;
    const id = window.setInterval(() => {
      if (subView() === "quotes") void loadList();
    }, 2000);
    onCleanup(() => window.clearInterval(id));
  });

  // Poll bulk reprice progress while running
  createEffect(() => {
    if (!props.connected || !myOrders().bulk_reprice.running) return;
    const id = window.setInterval(() => {
      void loadMyOrders();
    }, 1500);
    onCleanup(() => window.clearInterval(id));
  });

  const progressPct = createMemo(() => {
    const total = props.scanState.total_items;
    if (total <= 0) return 0;
    return Math.min(100, Math.round((props.scanState.priced_items / total) * 100));
  });

  const availableVariants = createMemo(() => {
    const d = detail();
    if (!d) return [];
    const set = new Set<string>();
    for (const o of [...d.top_sell, ...d.top_buy]) {
      const k = orderVariantKey(o);
      if (k) set.add(k);
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
  });

  const filteredQuotes = createMemo(() => {
    const d = detail();
    if (!d) return [];
    const list = quoteMode() === "sell" ? d.top_sell : d.top_buy;
    const vf = variantFilter();
    const ig = inGameOnly();
    return list.filter((o) => {
      if (ig && !o.is_own && o.status !== "ingame") return false;
      if (vf && orderVariantKey(o) !== vf) return false;
      return true;
    });
  });

  const quoteBestSell = createMemo(() => {
    const d = detail();
    if (!d) return null;
    const vf = variantFilter();
    const ig = inGameOnly();
    const prices = d.top_sell
      .filter((o) => (!ig || o.status === "ingame") && (!vf || orderVariantKey(o) === vf))
      .map(unitPrice);
    return prices.length ? Math.min(...prices) : null;
  });

  const quoteBestBuy = createMemo(() => {
    const d = detail();
    if (!d) return null;
    const vf = variantFilter();
    const ig = inGameOnly();
    const prices = d.top_buy
      .filter((o) => (!ig || o.status === "ingame") && (!vf || orderVariantKey(o) === vf))
      .map(unitPrice);
    return prices.length ? Math.max(...prices) : null;
  });

  const filteredMyOrders = createMemo(() => {
    const q = ordersSearch().trim().toLowerCase();
    const cat = ordersCategory();
    const tf = ordersTypeFilter();
    const vf = ordersVisFilter();
    const sortKey = ordersSort();
    const desc = ordersSortDesc();
    const rows = myOrders().orders.filter((o) => {
      if (!orderMatchesCategory(o, cat)) return false;
      if (tf !== "all" && o.order_type !== tf) return false;
      if (vf === "visible" && !o.visible) return false;
      if (vf === "hidden" && o.visible) return false;
      if (
        q &&
        !o.name_ru.toLowerCase().includes(q) &&
        !o.name_en.toLowerCase().includes(q) &&
        !o.slug.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
    const dir = desc ? -1 : 1;
    return [...rows].sort((a, b) => {
      if (sortKey === "platinum") return (a.platinum - b.platinum) * dir;
      if (sortKey === "quantity") return (a.quantity - b.quantity) * dir;
      return a.name_ru.localeCompare(b.name_ru) * dir;
    });
  });

  const filteredLiveEvents = createMemo(() => {
    const ft = liveFilterType();
    const q = liveSearch().trim().toLowerCase();
    return liveEvents().filter((ev) => {
      if (ft !== "all" && ev.order_type !== ft) return false;
      if (
        q &&
        !ev.name_ru.toLowerCase().includes(q) &&
        !ev.name_en.toLowerCase().includes(q) &&
        !ev.ingame_name.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  });

  const sortedCategories = createMemo(() => {
    const key = analyticsCatSort();
    return [...analytics().categories].sort((a, b) => b[key] - a[key]);
  });

  const largestSale = createMemo(() => {
    let best: { name: string; plat: number } | null = null;
    for (const t of analytics().recent_trades) {
      if (t.plat_received > (best?.plat ?? 0)) {
        const name = t.offered.map((i) => i.name).join(", ") || t.partner;
        best = { name, plat: t.plat_received };
      }
    }
    return best;
  });

  const largestPurchase = createMemo(() => {
    let best: { name: string; plat: number } | null = null;
    for (const t of analytics().recent_trades) {
      if (t.plat_spent > (best?.plat ?? 0)) {
        const name = t.received.map((i) => i.name).join(", ") || t.partner;
        best = { name, plat: t.plat_spent };
      }
    }
    return best;
  });

  // ── Action handlers ──────────────────────────────────────────────────────────────────────

  const handleSync = () => {
    setActionBusy(true);
    setLocalError(null);
    void postMarketSync(props.port, { platform: platform(), crossplay: crossplay() })
      .then((next) => {
        props.onStateChange(next);
        return loadList();
      })
      .catch((err: unknown) => setLocalError(err instanceof Error ? err.message : String(err)))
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
      .catch((err: unknown) => setLocalError(err instanceof Error ? err.message : String(err)))
      .finally(() => setActionBusy(false));
  };

  const handleStopScan = () => {
    setActionBusy(true);
    void postMarketScanStop(props.port)
      .then((next) => props.onStateChange(next))
      .catch((err: unknown) => setLocalError(err instanceof Error ? err.message : String(err)))
      .finally(() => setActionBusy(false));
  };

  const handleInspectItem = (slug: string, live = true) => {
    setSelectedSlug(slug);
    setVariantFilter("");
    setComposerOpen(false);
    detailController?.abort();
    const controller = new AbortController();
    detailController = controller;
    setDetailLoading(true);
    setLocalError(null);
    void fetchMarketItemDetail(props.port, slug, live, controller.signal)
      .then((res) => {
        setDetail(res.item);
        const suggested = quoteMode() === "sell" ? res.item.sell_min : res.item.buy_max;
        setCompPrice(suggested !== null ? String(suggested) : "");
        setCompQty("1");
        setCompRank("0");
        setCompSubtype(res.item.tags.includes("relic") ? "intact" : "");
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
        if (detailController === controller) setDetailLoading(false);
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

  const handlePostOrder = (e: Event) => {
    e.preventDefault();
    const d = detail();
    if (!d) return;
    if (!account().logged_in) {
      setSubView("orders");
      return;
    }
    const price = Number.parseInt(compPrice(), 10);
    const qty = Number.parseInt(compQty(), 10);
    if (!Number.isInteger(price) || price < 1 || !Number.isInteger(qty) || qty < 1) {
      setLocalError("Укажите корректную цену и количество");
      return;
    }
    setCompBusy(true);
    setLocalError(null);
    const isRelic = d.tags.includes("relic");
    const rankNum = d.max_rank !== null ? Number.parseInt(compRank(), 10) : null;
    void postMarketCreateOrder(props.port, {
      slug: d.slug,
      order_type: quoteMode(),
      platinum: price,
      quantity: qty,
      visible: true,
      rank: rankNum !== null && Number.isInteger(rankNum) && rankNum >= 0 ? rankNum : null,
      subtype: isRelic && compSubtype() ? compSubtype() : null,
    })
      .then(() => {
        flashNotice(`Ордер выставлен: ${qty} × ${d.name_ru} за ${price}p`);
        setComposerOpen(false);
        handleInspectItem(d.slug, true);
      })
      .catch((err: unknown) => setLocalError(err instanceof Error ? err.message : String(err)))
      .finally(() => setCompBusy(false));
  };

  const handleLogin = (e: Event) => {
    e.preventDefault();
    setLoginBusy(true);
    setLocalError(null);
    void postMarketLogin(props.port, loginEmail(), loginPass())
      .then((acc) => {
        setAccount(acc);
        setLoginPass("");
        flashNotice(`Вход выполнен: ${acc.ingame_name ?? ""}`);
        return loadMyOrders();
      })
      .catch((err: unknown) => setLocalError(err instanceof Error ? err.message : String(err)))
      .finally(() => setLoginBusy(false));
  };

  const handleLogout = () => {
    void postMarketLogout(props.port).then((acc) => {
      setAccount(acc);
      setMyOrders(defaultMarketMyOrdersResponse());
      flashNotice("Выход из аккаунта выполнен");
    });
  };

  const handleOrderMutation = (fn: () => Promise<void>, okMsg: string) => {
    setOrdersLoading(true);
    setLocalError(null);
    void fn()
      .then(() => {
        flashNotice(okMsg);
        return loadMyOrders();
      })
      .catch((err: unknown) => {
        setLocalError(err instanceof Error ? err.message : String(err));
        setOrdersLoading(false);
      });
  };

  const handleMatchLowest = (o: MarketMyOrder) => {
    const target = o.order_type === "sell" ? o.lowest_sell : o.highest_buy;
    if (!target || target === o.platinum) return;
    handleOrderMutation(
      () => postMarketUpdateOrder(props.port, o.id, target, o.quantity, o.visible),
      `Цена ${o.name_ru} обновлена до ${target}p`,
    );
  };

  const handleSaveEditOrder = (o: MarketMyOrder, e: Event) => {
    e.preventDefault();
    const p = Number.parseInt(editPrice(), 10);
    const q = Number.parseInt(editQty(), 10);
    if (!Number.isInteger(p) || p < 1 || !Number.isInteger(q) || q < 1) {
      setLocalError("Некорректная цена или количество");
      return;
    }
    setEditingId(null);
    handleOrderMutation(
      () => postMarketUpdateOrder(props.port, o.id, p, q, o.visible),
      "Ордер обновлён",
    );
  };

  const handleAddManualTrade = (e: Event) => {
    e.preventDefault();
    const plat = Number.parseInt(tradePlat(), 10);
    const qty = Number.parseInt(tradeQty(), 10);
    if (!tradeItem().trim() || !Number.isInteger(plat) || plat < 0) {
      setLocalError("Укажите предмет и цену сделки");
      return;
    }
    void postMarketManualTrade(props.port, {
      partner: tradePartner().trim() || "Игрок",
      classification: tradeSide(),
      item_name: tradeItem().trim(),
      quantity: Number.isInteger(qty) && qty > 0 ? qty : 1,
      platinum: plat,
    })
      .then((next) => {
        setAnalytics(next);
        setTradeItem("");
        setTradePlat("");
        setTradeQty("1");
        flashNotice("Сделка добавлена в аналитику");
      })
      .catch((err: unknown) => setLocalError(err instanceof Error ? err.message : String(err)));
  };

  const pageFrom = createMemo(() => (totalMatched() === 0 ? 0 : offset() + 1));
  const pageTo = createMemo(() => Math.min(totalMatched(), offset() + items().length));
  const maxCatVal = createMemo(() =>
    Math.max(1, ...analytics().categories.flatMap((c) => [c.received, c.spent])),
  );

  const AF_NAV_GROUPS: readonly {
    heading: string;
    items: readonly { id: MarketSubView; label: string; icon: string }[];
  }[] = [
    {
      heading: "Collection",
      items: [
        { id: "foundry", label: "Кузница", icon: "/aleca/wrench.png" },
        { id: "mastery", label: "Мастерство", icon: "/aleca/mastery.png" },
      ],
    },
    {
      heading: "Inventory",
      items: [
        { id: "inventory", label: "Инвентарь", icon: "/aleca/sugar-cubes.png" },
        { id: "relics", label: "Реликвии", icon: "/aleca/axi.png" },
      ],
    },
    {
      heading: "Trading",
      items: [
        { id: "rivens", label: "Разломы", icon: "/aleca/rivenIcon.png" },
        { id: "quotes", label: "Котировки WFM", icon: "/aleca/market.png" },
        { id: "orders", label: "Мои ордера", icon: "/aleca/wfMarketIcon.png" },
        { id: "analytics", label: "Аналитика", icon: "/aleca/analytics.png" },
        { id: "live", label: "Лента WS", icon: "/aleca/trade.png" },
      ],
    },
    {
      heading: "Overview",
      items: [{ id: "world", label: "Мир и Стат.", icon: "/aleca/world.png" }],
    },
  ];

  const activeNavMeta = createMemo(() => {
    for (const g of AF_NAV_GROUPS) {
      const hit = g.items.find((i) => i.id === subView());
      if (hit) return hit;
    }
    return { id: "quotes" as MarketSubView, label: "Котировки WFM", icon: "/aleca/market.png" };
  });

  const navBadge = (id: MarketSubView): string | null => {
    if (id === "orders" && account().logged_in && myOrders().orders.length > 0) {
      return String(myOrders().orders.length);
    }
    if (id === "analytics" && analytics().total_trades > 0) {
      return String(analytics().total_trades);
    }
    if (id === "live" && liveEvents().length > 0) {
      return String(liveEvents().length);
    }
    return null;
  };

  return (
    <div
      id="panel-market"
      role="tabpanel"
      aria-labelledby="tab-market"
      class="af-shell flex min-h-0 flex-1 flex-col md:flex-row"
      data-testid="tab-panel-market"
    >
      {/* Authentic AlecaFrame Left Sidebar Navigation (main.html nav.expandableMenu) */}
      <aside
        data-testid="aleca-sidebar"
        class="af-sidebar flex shrink-0 flex-col md:w-[216px]"
      >
        <div class="flex items-center gap-2.5 border-b border-white/[0.07] px-3.5 py-3">
          <img
            src="/aleca/AlecaFrame.svg"
            alt="AlecaFrame"
            class="h-6 w-6 shrink-0 object-contain"
          />
          <div class="min-w-0">
            <div class="truncate text-[13px] font-semibold tracking-wide text-white">
              AlecaFrame
            </div>
            <div class="truncate text-[10px] text-[#8a8c95]">Warframe Companion</div>
          </div>
        </div>

        <nav
          aria-label="Навигация AlecaFrame"
          class="flex flex-row gap-1 overflow-x-auto p-2 md:flex-1 md:flex-col md:overflow-y-auto"
        >
          <For each={AF_NAV_GROUPS}>
            {(group) => (
              <div class="flex shrink-0 flex-row items-center gap-1 md:flex-col md:items-stretch md:gap-0.5">
                <div class="af-menu-section hidden md:block">{group.heading}</div>
                <For each={group.items}>
                  {(item) => {
                    const active = () => subView() === item.id;
                    const badge = () => navBadge(item.id);
                    return (
                      <button
                        type="button"
                        data-testid={`market-subtab-${item.id}`}
                        aria-pressed={active()}
                        onClick={() => setSubView(item.id)}
                        class="af-menu-item shrink-0 whitespace-nowrap"
                        classList={{ selected: active() }}
                      >
                        <img src={item.icon} alt="" class="af-menu-icon" />
                        <span class="flex-1 truncate">{item.label}</span>
                        <Show when={badge()}>
                          {(b) => (
                            <span class="wf-mono rounded-full bg-white/10 px-1.5 py-0.5 text-[10px] text-white/90">
                              {b()}
                            </span>
                          )}
                        </Show>
                      </button>
                    );
                  }}
                </For>
              </div>
            )}
          </For>
        </nav>
      </aside>

      {/* Right Main Area: AlecaFrame Top Bar + Canvas */}
      <div class="af-canvas flex min-w-0 flex-1 flex-col">
        <header class="af-topbar flex flex-wrap items-center justify-between gap-2 px-4 py-2.5">
          <div class="flex items-center gap-2">
            <img src={activeNavMeta().icon} alt="" class="af-icon-md" />
            <h2 class="text-sm font-semibold text-white">{activeNavMeta().label}</h2>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <div
              data-testid="market-ws-badge"
              title={wsState().last_error || wsState().status}
              class="flex items-center gap-1.5 rounded-md border border-white/10 bg-[#171e30] px-2 py-1 text-[11px]"
            >
              <span
                class="h-1.5 w-1.5 rounded-full"
                classList={{
                  "bg-[#11a64f] wf-status-pulse": wsState().subscribed_orders,
                  "bg-[#b59dff]": wsState().connected && !wsState().subscribed_orders,
                  "bg-amber-400": !wsState().connected,
                }}
              />
              <span class="wf-mono font-medium text-white">
                {wsState().subscribed_orders ? "WS LIVE" : wsState().connected ? "WS" : "WS OFF"}
              </span>
              <Show when={wsState().online_connections > 0}>
                <span class="wf-mono text-[10px] text-[#8a8c95]">
                  {Math.round(wsState().online_connections / 1000)}k
                </span>
              </Show>
              <Show when={wsState().events_received > 0}>
                <span class="wf-mono text-[10px] text-[#2dd48f]">
                  +{wsState().events_received}
                </span>
              </Show>
              <button
                type="button"
                disabled={!props.connected || wsBusy()}
                onClick={() => {
                  setWsBusy(true);
                  void postMarketWsReconnect(props.port)
                    .then((next) => setWsState(next))
                    .finally(() => setWsBusy(false));
                }}
                class="ml-0.5 text-[10px] text-[#8a8c95] hover:text-white"
                title="Переподключить WebSocket"
              >
                ↻
              </button>
            </div>

            <Show
              when={account().logged_in}
              fallback={
                <button
                  type="button"
                  onClick={() => setSubView("orders")}
                  class="wf-btn flex items-center gap-1.5 px-2.5 py-1 text-[11px]"
                >
                  <img src="/aleca/wfMarketIcon.png" alt="" class="af-icon-xs" />
                  <span>Войти в WFM</span>
                </button>
              }
            >
              <div class="flex items-center gap-1.5 rounded-md border border-white/10 bg-[#171e30] px-2 py-0.5">
                <img src="/aleca/wfMarketIcon.png" alt="" class="af-icon-xs" />
                <select
                  aria-label="Статус в Warframe Market (WebSocket)"
                  data-testid="market-ws-presence-select"
                  disabled={!props.connected || wsBusy()}
                  value={wsState().user_status === "offline" ? "invisible" : wsState().user_status}
                  onChange={(e) => {
                    const next = e.currentTarget.value as "ingame" | "online" | "invisible";
                    setWsBusy(true);
                    void postMarketWsStatus(props.port, next)
                      .then((st) => {
                        setWsState(st);
                        flashNotice(`Статус WFM (WS): ${next}`);
                      })
                      .catch((err: unknown) =>
                        setLocalError(err instanceof Error ? err.message : String(err)),
                      )
                      .finally(() => setWsBusy(false));
                  }}
                  class="bg-transparent py-0.5 text-[11px] font-medium text-white outline-none"
                >
                  <option value="ingame" class="bg-[#101623]">
                    В игре
                  </option>
                  <option value="online" class="bg-[#101623]">
                    Онлайн
                  </option>
                  <option value="invisible" class="bg-[#101623]">
                    Невидимый
                  </option>
                </select>
                <span class="border-l border-white/10 pl-1.5 text-[11px] font-medium text-[#b59dff]">
                  {account().ingame_name}
                </span>
              </div>
            </Show>
          </div>
        </header>

        <div class="flex flex-1 flex-col gap-3 overflow-y-auto p-3 md:p-4">

      <Show when={notice()}>
        <div class="rounded-md border border-[var(--wf-ok)]/30 bg-[var(--wf-ok-soft)] px-2.5 py-1.5 text-[11px] text-[var(--wf-ok)]">
          {notice()}
        </div>
      </Show>

      <Show when={localError() || props.scanState.last_error}>
        <div
          role="alert"
          data-testid="market-error-banner"
          class="flex items-center justify-between gap-2 rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]"
        >
          <span>{localError() || props.scanState.last_error}</span>
          <Show when={localError()}>
            <button
              type="button"
              onClick={() => setLocalError(null)}
              class="text-[10px] underline opacity-80 hover:opacity-100"
            >
              Скрыть
            </button>
          </Show>
        </div>
      </Show>

      <Switch>
        {/* ═══════════════ VIEW 1: QUOTES & FULL CATALOG SCANNER ═══════════════ */}
        <Match when={subView() === "quotes"}>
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
          </section>

          {/* Live WebSocket Order Stream (wss://ws.warframe.market/socket) */}
          <section
            data-testid="market-ws-feed-panel"
            class="wf-surface-card rounded-lg p-3 space-y-2"
          >
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <span class="text-xs font-semibold text-[var(--wf-ink)]">
                  Поток ордеров · WebSocket
                </span>
                <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                  {wsState().status}
                </span>
              </div>
              <button
                type="button"
                onClick={() => setShowLiveFeed((v) => !v)}
                class="wf-btn px-2 py-0.5 text-[10px]"
              >
                {showLiveFeed() ? "Свернуть" : `Показать (${liveEvents().length})`}
              </button>
            </div>

            <Show when={showLiveFeed()}>
              <Show
                when={liveEvents().length > 0}
                fallback={
                  <div class="py-2 text-[11px] text-[var(--wf-subtle)]">
                    Ожидание живых ордеров с wss://ws.warframe.market/socket...
                  </div>
                }
              >
                <div class="wf-well max-h-36 space-y-1 overflow-y-auto rounded-md p-1.5">
                  <For each={liveEvents().slice(0, 15)}>
                    {(ev) => {
                      const wKey = () => `ws-${ev.id}`;
                      const whisper = () => {
                        const r = ev.rank !== null ? ` (rank ${ev.rank})` : "";
                        const verb = ev.order_type === "sell" ? "buy" : "sell";
                        return `/w ${ev.ingame_name} Hi! I want to ${verb}: "${ev.name_en}${r}" for ${ev.platinum} platinum. (warframe.market)`;
                      };
                      return (
                        <div class="flex items-center justify-between gap-2 rounded bg-white/[0.03] px-2 py-1 text-[11px] hover:bg-white/[0.06]">
                          <button
                            type="button"
                            onClick={() => handleInspectItem(ev.slug, true)}
                            class="flex min-w-0 flex-1 items-center gap-1.5 text-left"
                          >
                            <span
                              class="shrink-0 rounded px-1 py-0.5 text-[9px] font-semibold uppercase"
                              classList={{
                                "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]":
                                  ev.order_type === "sell",
                                "bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]":
                                  ev.order_type === "buy",
                              }}
                            >
                              {ev.order_type === "sell" ? "WTS" : "WTB"}
                            </span>
                            <span class="truncate font-medium text-[var(--wf-ink)]">
                              {ev.name_ru}
                            </span>
                            <Show when={ev.rank !== null}>
                              <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                                R{ev.rank}
                              </span>
                            </Show>
                            <span class="truncate text-[10px] text-[var(--wf-subtle)]">
                              · {ev.ingame_name}
                            </span>
                          </button>
                          <div class="flex shrink-0 items-center gap-1.5">
                            <span
                              class="wf-mono font-semibold"
                              classList={{
                                "text-[var(--wf-ok)]": ev.order_type === "sell",
                                "text-[var(--wf-accent-text)]": ev.order_type === "buy",
                              }}
                            >
                              {ev.platinum}p
                            </span>
                            <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                              ×{ev.quantity}
                            </span>
                            <button
                              type="button"
                              onClick={() => handleCopyWhisper(wKey(), whisper())}
                              class="wf-btn px-1.5 py-0.5 text-[10px]"
                              title="Скопировать /w шёпот"
                            >
                              {copiedKey() === wKey() ? "OK" : "/w"}
                            </button>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </Show>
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

          {/* AlecaFrame-style Live Buy/Sell Quotes Drawer */}
          <Show when={selectedSlug()}>
            <section
              data-testid="market-detail-panel"
              class="wf-surface-card rounded-lg p-3 space-y-2.5"
            >
              <Show
                when={detail()}
                fallback={
                  <div class="text-[11px] text-[var(--wf-muted)]">
                    Загрузка живых котировок ({selectedSlug()})...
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
                              detailLoading() ? "h-3 w-3 motion-safe:animate-spin" : "h-3 w-3"
                            }
                          />
                          Обновить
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

                    {/* Segmented Sell / Buy Summary (AlecaFrame marketQuotes) */}
                    <div class="wf-well grid grid-cols-2 gap-1 rounded-lg p-1">
                      <button
                        type="button"
                        data-testid="market-quote-mode-sell"
                        aria-pressed={quoteMode() === "sell"}
                        onClick={() => {
                          setQuoteMode("sell");
                          const p = quoteBestSell();
                          if (p !== null) setCompPrice(String(Math.ceil(p)));
                        }}
                        class="wf-btn flex items-center justify-between px-2.5 py-1.5 text-xs"
                        classList={{
                          "wf-btn-ok": quoteMode() === "sell",
                          "border-transparent bg-transparent": quoteMode() !== "sell",
                        }}
                      >
                        <span>Продажа (WTS)</span>
                        <span class="wf-mono font-semibold">
                          {quoteBestSell() !== null ? `${Math.round(quoteBestSell()!)}p` : "—"}
                        </span>
                      </button>
                      <button
                        type="button"
                        data-testid="market-quote-mode-buy"
                        aria-pressed={quoteMode() === "buy"}
                        onClick={() => {
                          setQuoteMode("buy");
                          const p = quoteBestBuy();
                          if (p !== null) setCompPrice(String(Math.ceil(p)));
                        }}
                        class="wf-btn flex items-center justify-between px-2.5 py-1.5 text-xs"
                        classList={{
                          "wf-btn-accent": quoteMode() === "buy",
                          "border-transparent bg-transparent": quoteMode() !== "buy",
                        }}
                      >
                        <span>Скупка (WTB)</span>
                        <span class="wf-mono font-semibold">
                          {quoteBestBuy() !== null ? `${Math.round(quoteBestBuy()!)}p` : "—"}
                        </span>
                      </button>
                    </div>

                    {/* Variant Filter + In-Game-Only + Post Order Button */}
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <div class="flex flex-wrap items-center gap-2">
                        <label class="flex items-center gap-1 text-[11px] text-[var(--wf-muted)]">
                          <input
                            type="checkbox"
                            data-testid="market-ingame-only-checkbox"
                            checked={inGameOnly()}
                            onChange={(e) => setInGameOnly(e.currentTarget.checked)}
                          />
                          <span>Только в игре</span>
                        </label>

                        <Show when={availableVariants().length > 0}>
                          <select
                            aria-label="Фильтр по рангу или варианту"
                            data-testid="market-variant-select"
                            value={variantFilter()}
                            onChange={(e) => setVariantFilter(e.currentTarget.value)}
                            class="wf-input px-2 py-0.5 text-[11px]"
                          >
                            <option value="">Любой ранг/вариант</option>
                            <For each={availableVariants()}>
                              {(v) => <option value={v}>{orderVariantLabel(v)}</option>}
                            </For>
                          </select>
                        </Show>
                      </div>

                      <button
                        type="button"
                        data-testid="market-open-composer-btn"
                        onClick={() => {
                          if (!account().logged_in) {
                            setSubView("orders");
                            return;
                          }
                          setComposerOpen((prev) => !prev);
                        }}
                        class="wf-btn wf-btn-accent px-2.5 py-1 text-[11px] font-medium"
                      >
                        {account().logged_in
                          ? composerOpen()
                            ? "Скрыть форму"
                            : `+ Создать ${quoteMode() === "sell" ? "продажу" : "скупку"}`
                          : "Войти для ордера"}
                      </button>
                    </div>

                    {/* Inline Order Composer */}
                    <Show when={composerOpen()}>
                      <form
                        onSubmit={handlePostOrder}
                        class="wf-well flex flex-wrap items-end gap-2 rounded-md p-2.5"
                      >
                        <label class="flex flex-col gap-0.5 text-[10px] text-[var(--wf-subtle)]">
                          <span>Цена (p)</span>
                          <input
                            type="number"
                            min={1}
                            max={800000}
                            value={compPrice()}
                            onInput={(e) => setCompPrice(e.currentTarget.value)}
                            class="wf-input wf-mono w-20 px-2 py-1 text-xs"
                          />
                        </label>
                        <label class="flex flex-col gap-0.5 text-[10px] text-[var(--wf-subtle)]">
                          <span>Кол-во</span>
                          <input
                            type="number"
                            min={1}
                            max={9998}
                            value={compQty()}
                            onInput={(e) => setCompQty(e.currentTarget.value)}
                            class="wf-input wf-mono w-16 px-2 py-1 text-xs"
                          />
                        </label>
                        <Show when={item().max_rank !== null}>
                          <label class="flex flex-col gap-0.5 text-[10px] text-[var(--wf-subtle)]">
                            <span>Ранг</span>
                            <input
                              type="number"
                              min={0}
                              max={item().max_rank ?? 10}
                              value={compRank()}
                              onInput={(e) => setCompRank(e.currentTarget.value)}
                              class="wf-input wf-mono w-14 px-2 py-1 text-xs"
                            />
                          </label>
                        </Show>
                        <Show when={item().tags.includes("relic")}>
                          <label class="flex flex-col gap-0.5 text-[10px] text-[var(--wf-subtle)]">
                            <span>Улучшение</span>
                            <select
                              value={compSubtype()}
                              onChange={(e) => setCompSubtype(e.currentTarget.value)}
                              class="wf-input px-2 py-1 text-xs"
                            >
                              <option value="intact">Intact</option>
                              <option value="exceptional">Exceptional</option>
                              <option value="flawless">Flawless</option>
                              <option value="radiant">Radiant</option>
                            </select>
                          </label>
                        </Show>
                        <button
                          type="submit"
                          disabled={compBusy()}
                          class="wf-btn wf-btn-ok px-3 py-1 text-xs font-semibold"
                        >
                          {compBusy() ? "..." : "Опубликовать"}
                        </button>
                      </form>
                    </Show>

                    {/* Live Quotes List */}
                    <div class="wf-well max-h-56 space-y-1 overflow-y-auto rounded-md p-2">
                      <Show
                        when={filteredQuotes().length > 0}
                        fallback={
                          <div class="py-3 text-center text-[11px] text-[var(--wf-subtle)]">
                            Нет подходящих ордеров
                          </div>
                        }
                      >
                        <For each={filteredQuotes()}>
                          {(o, idx) => {
                            const key = () => `${quoteMode()}-${o.ingame_name}-${idx()}`;
                            return (
                              <div
                                class="flex items-center justify-between gap-2 rounded bg-white/[0.03] px-2 py-1 text-[11px]"
                                classList={{ "ring-1 ring-[var(--wf-accent-text)]/40": o.is_own }}
                              >
                                <div class="flex min-w-0 items-center gap-1.5">
                                  <span
                                    title={o.status}
                                    class="h-1.5 w-1.5 shrink-0 rounded-full"
                                    classList={{
                                      "bg-[var(--wf-ok)]": o.status === "ingame",
                                      "bg-[var(--wf-info)]": o.status === "online",
                                      "bg-[var(--wf-subtle)]":
                                        o.status !== "ingame" && o.status !== "online",
                                    }}
                                  />
                                  <span class="truncate font-medium text-[var(--wf-ink)]">
                                    {o.ingame_name}
                                  </span>
                                  <Show when={o.is_own}>
                                    <span class="rounded bg-[var(--wf-accent-soft)] px-1 text-[9px] text-[var(--wf-accent-text)]">
                                      Ваш
                                    </span>
                                  </Show>
                                  <Show when={o.platform}>
                                    <span class="wf-mono text-[9px] uppercase text-[var(--wf-subtle)]">
                                      {o.platform}
                                    </span>
                                  </Show>
                                  <Show when={o.locale}>
                                    <span class="wf-mono text-[9px] uppercase text-[var(--wf-subtle)]">
                                      {o.locale}
                                    </span>
                                  </Show>
                                  <Show when={o.rank !== null}>
                                    <span class="wf-mono rounded bg-white/[0.06] px-1 text-[10px] text-[var(--wf-muted)]">
                                      R{o.rank}
                                    </span>
                                  </Show>
                                  <Show when={o.subtype}>
                                    <span class="rounded bg-white/[0.06] px-1 text-[10px] text-[var(--wf-muted)]">
                                      {o.subtype}
                                    </span>
                                  </Show>
                                </div>
                                <div class="flex shrink-0 items-center gap-2">
                                  <span
                                    class="wf-mono font-semibold"
                                    classList={{
                                      "text-[var(--wf-ok)]": quoteMode() === "sell",
                                      "text-[var(--wf-accent-text)]": quoteMode() === "buy",
                                    }}
                                  >
                                    {o.platinum}p
                                    <Show when={o.per_trade > 1}>
                                      <span class="ml-0.5 text-[10px] font-normal text-[var(--wf-subtle)]">
                                        /{o.per_trade}шт
                                      </span>
                                    </Show>
                                  </span>
                                  <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                                    ×{o.quantity}
                                  </span>
                                  <Show when={!o.is_own}>
                                    <button
                                      type="button"
                                      onClick={() =>
                                        handleCopyWhisper(
                                          key(),
                                          buildWhisper(
                                            item(),
                                            o,
                                            quoteMode() === "sell" ? "buy" : "sell",
                                          ),
                                        )
                                      }
                                      class="wf-btn px-1.5 py-0.5 text-[10px]"
                                      title="Скопировать /w шёпот для игры"
                                    >
                                      {copiedKey() === key() ? "OK" : "/w"}
                                    </button>
                                  </Show>
                                </div>
                              </div>
                            );
                          }}
                        </For>
                      </Show>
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
                        Нажмите «Каталог + Свежие» или «Парсить все цены» для загрузки цен с
                        Warframe Market.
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
                          classList={{ "bg-white/[0.06]": selectedSlug() === row.slug }}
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
                            {row.spread !== null
                              ? `${row.spread > 0 ? "+" : ""}${row.spread}`
                              : "—"}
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
        </Match>

        {/* ═══════════════ VIEW 2: MY ORDERS (ALECAFRAME WFM MANAGER) ═══════════════ */}
        <Match when={subView() === "orders"}>
          <Show
            when={account().logged_in}
            fallback={
              <section
                data-testid="market-login-panel"
                class="wf-surface-card rounded-lg p-4 space-y-3"
              >
                <div>
                  <h2 class="text-xs font-semibold text-[var(--wf-ink)]">
                    Вход в Warframe Market
                  </h2>
                  <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
                    Управляйте ордерами, массово подгоняйте цены под рынок и отмечайте продажи в
                    один клик (как в AlecaFrame).
                  </p>
                </div>
                <form onSubmit={handleLogin} class="space-y-2.5">
                  <label class="block space-y-1 text-[11px] text-[var(--wf-muted)]">
                    <span>Email</span>
                    <input
                      type="email"
                      required
                      data-testid="market-login-email"
                      value={loginEmail()}
                      onInput={(e) => setLoginEmail(e.currentTarget.value)}
                      class="wf-input w-full px-2.5 py-1.5 text-xs"
                    />
                  </label>
                  <label class="block space-y-1 text-[11px] text-[var(--wf-muted)]">
                    <span>Пароль</span>
                    <input
                      type="password"
                      required
                      data-testid="market-login-password"
                      value={loginPass()}
                      onInput={(e) => setLoginPass(e.currentTarget.value)}
                      class="wf-input w-full px-2.5 py-1.5 text-xs"
                    />
                  </label>
                  <button
                    type="submit"
                    data-testid="market-login-submit"
                    disabled={!props.connected || loginBusy()}
                    class="wf-btn wf-btn-ok px-3 py-1.5 text-xs font-semibold"
                  >
                    {loginBusy() ? "Вход..." : "Войти"}
                  </button>
                </form>
                <p class="text-[10px] text-[var(--wf-subtle)]">
                  Обычно входите через Steam? Задайте email и пароль в настройках аккаунта на
                  warframe.market/settings/account. Токен хранится только локально.
                </p>
              </section>
            }
          >
            {/* My Orders Summary & Bulk Actions */}
            <section
              data-testid="market-my-orders-panel"
              class="wf-surface-card rounded-lg p-3 space-y-2.5"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-3 text-xs">
                  <div>
                    <span class="text-[10px] text-[var(--wf-subtle)]">Продажи: </span>
                    <span class="wf-mono font-semibold text-[var(--wf-ok)]">
                      {myOrders().total_sell_plat}p
                    </span>
                  </div>
                  <div>
                    <span class="text-[10px] text-[var(--wf-subtle)]">Скупка: </span>
                    <span class="wf-mono font-semibold text-[var(--wf-accent-text)]">
                      {myOrders().total_buy_plat}p
                    </span>
                  </div>
                  <div class="text-[11px] text-[var(--wf-muted)]">
                    Видимых: <span class="wf-mono">{myOrders().visible_count}</span>/
                    <span class="wf-mono">{myOrders().orders.length}</span>
                  </div>
                </div>

                <div class="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    disabled={ordersLoading()}
                    onClick={() => void loadMyOrders()}
                    class="wf-btn px-2 py-1 text-[11px]"
                  >
                    <RefreshIcon
                      class={ordersLoading() ? "h-3 w-3 motion-safe:animate-spin" : "h-3 w-3"}
                    />
                  </button>
                  <Show
                    when={myOrders().bulk_reprice.running}
                    fallback={
                      <button
                        type="button"
                        data-testid="market-bulk-reprice-btn"
                        disabled={ordersLoading()}
                        onClick={() =>
                          void postMarketBulkRepriceStart(props.port)
                            .then(() => loadMyOrders())
                            .catch((err: unknown) =>
                              setLocalError(err instanceof Error ? err.message : String(err)),
                            )
                        }
                        class="wf-btn wf-btn-ok px-2 py-1 text-[11px] font-medium"
                        title="Подогнать все ордера под минимальную цену продажи / максимальную цену скупки онлайн-игроков"
                      >
                        Авто-цены всех
                      </button>
                    }
                  >
                    <button
                      type="button"
                      onClick={() =>
                        void postMarketBulkRepriceStop(props.port).then(() => loadMyOrders())
                      }
                      class="wf-btn wf-btn-err px-2 py-1 text-[11px]"
                    >
                      Стоп ({myOrders().bulk_reprice.processed}/{myOrders().bulk_reprice.total})
                    </button>
                  </Show>
                  <button
                    type="button"
                    disabled={ordersLoading()}
                    onClick={() =>
                      handleOrderMutation(
                        () => postMarketVisibilityAll(props.port, true),
                        "Все ордера показаны",
                      )
                    }
                    class="wf-btn px-2 py-1 text-[11px]"
                  >
                    Показать все
                  </button>
                  <button
                    type="button"
                    disabled={ordersLoading()}
                    onClick={() =>
                      handleOrderMutation(
                        () => postMarketVisibilityAll(props.port, false),
                        "Все ордера скрыты",
                      )
                    }
                    class="wf-btn px-2 py-1 text-[11px]"
                  >
                    Скрыть все
                  </button>
                  <button
                    type="button"
                    disabled={ordersLoading() || myOrders().orders.length === 0}
                    onClick={() => setConfirmDeleteAll((v) => !v)}
                    class="wf-btn wf-btn-err px-2 py-1 text-[11px]"
                    title="Удалить все ордера с warframe.market"
                  >
                    Удалить все
                  </button>
                  <button
                    type="button"
                    onClick={handleLogout}
                    class="wf-btn px-2 py-1 text-[11px] text-[var(--wf-muted)]"
                  >
                    Выйти
                  </button>
                </div>
              </div>

              <Show when={confirmDeleteAll()}>
                <div class="flex flex-wrap items-center justify-between gap-2 rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]">
                  <span>Удалить все {myOrders().orders.length} ордеров на warframe.market?</span>
                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => setConfirmDeleteAll(false)}
                      class="wf-btn px-2 py-0.5 text-[10px]"
                    >
                      Отмена
                    </button>
                    <button
                      type="button"
                      disabled={ordersLoading()}
                      onClick={() => {
                        setConfirmDeleteAll(false);
                        handleOrderMutation(
                          () => postMarketDeleteAllOrders(props.port),
                          "Все ордера удалены",
                        );
                      }}
                      class="wf-btn wf-btn-err px-2 py-0.5 text-[10px] font-semibold"
                    >
                      Подтвердить удаление
                    </button>
                  </div>
                </div>
              </Show>

              <Show
                when={
                  myOrders().bulk_reprice.running ||
                  myOrders().bulk_reprice.processed > 0
                }
              >
                {(() => {
                  const br = () => myOrders().bulk_reprice;
                  const pct = () =>
                    br().total > 0
                      ? Math.min(100, Math.round((br().processed / br().total) * 100))
                      : 0;
                  return (
                    <div
                      data-testid="market-bulk-reprice-progress"
                      class="wf-well space-y-1.5 rounded-md px-2.5 py-2 text-[11px] text-[var(--wf-muted)]"
                    >
                      <div class="flex items-center justify-between gap-2">
                        <span class="truncate text-[var(--wf-ink)]">{br().status}</span>
                        <span class="wf-mono shrink-0 text-[10px]">
                          {br().processed}/{br().total} ({pct()}%)
                        </span>
                      </div>
                      <div class="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.06]">
                        <div
                          class="h-full bg-[var(--wf-ok)] transition-[width] duration-150"
                          style={{ width: `${pct()}%` }}
                        />
                      </div>
                      <div class="wf-mono flex flex-wrap gap-3 text-[10px] text-[var(--wf-subtle)]">
                        <span>обновлено: {br().updated}</span>
                        <span>без изм.: {br().unchanged}</span>
                        <span>пропущено: {br().skipped}</span>
                        <Show when={br().failed > 0}>
                          <span class="text-[#fda4af]">ошибок: {br().failed}</span>
                        </Show>
                      </div>
                    </div>
                  );
                })()}
              </Show>

              {/* AlecaFrame Order Categories */}
              <div class="flex flex-wrap items-center gap-1">
                <For each={ORDER_CATEGORIES}>
                  {(cat) => (
                    <button
                      type="button"
                      onClick={() => setOrdersCategory(cat.id)}
                      class="wf-btn px-2 py-0.5 text-[11px]"
                      classList={{
                        "wf-btn-accent": ordersCategory() === cat.id,
                      }}
                    >
                      {cat.label}
                    </button>
                  )}
                </For>
              </div>

              <div class="flex flex-wrap items-center gap-2">
                <input
                  type="search"
                  placeholder="Фильтр ваших ордеров..."
                  value={ordersSearch()}
                  onInput={(e) => setOrdersSearch(e.currentTarget.value)}
                  class="wf-input min-w-[160px] flex-1 px-2.5 py-1 text-xs"
                />
                <div class="wf-well flex items-center gap-0.5 rounded-md p-0.5">
                  {(["all", "sell", "buy"] as const).map((t) => (
                    <button
                      type="button"
                      onClick={() => setOrdersTypeFilter(t)}
                      class="wf-btn px-2 py-0.5 text-[11px]"
                      classList={{
                        "wf-btn-accent": ordersTypeFilter() === t,
                        "border-transparent bg-transparent": ordersTypeFilter() !== t,
                      }}
                    >
                      {t === "all" ? "Все" : t === "sell" ? "Продажа" : "Скупка"}
                    </button>
                  ))}
                </div>
                <div class="wf-well flex items-center gap-0.5 rounded-md p-0.5">
                  {(["all", "visible", "hidden"] as const).map((v) => (
                    <button
                      type="button"
                      onClick={() => setOrdersVisFilter(v)}
                      class="wf-btn px-2 py-0.5 text-[11px]"
                      classList={{
                        "wf-btn-accent": ordersVisFilter() === v,
                        "border-transparent bg-transparent": ordersVisFilter() !== v,
                      }}
                    >
                      {v === "all" ? "Все" : v === "visible" ? "Видимые" : "Скрытые"}
                    </button>
                  ))}
                </div>
                <div class="flex items-center gap-1">
                  <select
                    aria-label="Сортировка ордеров"
                    value={ordersSort()}
                    onChange={(e) => setOrdersSort(e.currentTarget.value as OrderSortKey)}
                    class="wf-input px-2 py-1 text-[11px]"
                  >
                    <option value="name">Имя</option>
                    <option value="platinum">Платина</option>
                    <option value="quantity">Кол-во</option>
                  </select>
                  <button
                    type="button"
                    onClick={() => setOrdersSortDesc((d) => !d)}
                    class="wf-btn px-2 py-1 text-[11px]"
                    title="Изменить направление сортировки"
                  >
                    {ordersSortDesc() ? "↓" : "↑"}
                  </button>
                </div>
              </div>

              <div class="space-y-1.5">
                <Show
                  when={filteredMyOrders().length > 0}
                  fallback={
                    <div class="py-5 text-center text-xs text-[var(--wf-subtle)]">
                      {ordersLoading() ? "Загрузка ордеров..." : "Активных ордеров нет."}
                    </div>
                  }
                >
                  <For each={filteredMyOrders()}>
                    {(o) => {
                      const refPrice = () =>
                        o.order_type === "sell" ? o.lowest_sell : o.highest_buy;
                      return (
                        <div
                          class="wf-well rounded-md p-2 space-y-1.5"
                          classList={{ "opacity-60": !o.visible }}
                        >
                          <div class="flex flex-wrap items-center justify-between gap-2">
                            <div class="min-w-0 flex-1">
                              <div class="flex items-center gap-1.5">
                                <span
                                  class="rounded px-1 py-0.5 text-[9px] font-semibold uppercase"
                                  classList={{
                                    "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]":
                                      o.order_type === "sell",
                                    "bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]":
                                      o.order_type === "buy",
                                  }}
                                >
                                  {o.order_type === "sell" ? "WTS" : "WTB"}
                                </span>
                                <span class="truncate text-xs font-medium text-[var(--wf-ink)]">
                                  {o.name_ru}
                                </span>
                                <Show when={o.rank !== null}>
                                  <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                                    R{o.rank}
                                  </span>
                                </Show>
                                <Show when={o.subtype}>
                                  <span class="text-[10px] text-[var(--wf-subtle)]">
                                    {o.subtype}
                                  </span>
                                </Show>
                              </div>
                            </div>

                            <div class="flex flex-wrap items-center gap-1.5">
                              <span class="wf-mono text-xs font-semibold text-[var(--wf-ink)]">
                                {o.platinum}p ×{o.quantity}
                              </span>
                              <Show when={o.amount_owned !== null && o.amount_owned !== undefined}>
                                <span
                                  class="wf-mono rounded px-1.5 py-0.5 text-[10px]"
                                  classList={{
                                    "bg-amber-500/15 text-[#fcd34d]":
                                      o.order_type === "sell" && o.quantity > (o.amount_owned ?? 0),
                                    "bg-white/[0.05] text-[var(--wf-subtle)]":
                                      o.order_type !== "sell" || o.quantity <= (o.amount_owned ?? 0),
                                  }}
                                  title="Количество копий в вашем инвентаре (lastData.dat)"
                                >
                                  {o.amount_owned} в инв.
                                </span>
                              </Show>
                              <Show when={refPrice() !== null}>
                                <button
                                  type="button"
                                  disabled={ordersLoading() || refPrice() === o.platinum}
                                  onClick={() => handleMatchLowest(o)}
                                  class="wf-btn px-1.5 py-0.5 text-[10px]"
                                  classList={{
                                    "wf-btn-warn": isSignificantPriceDiff(o.platinum, refPrice()),
                                  }}
                                  title="Поставить лучшую рыночную цену"
                                >
                                  ← {refPrice()}p
                                </button>
                              </Show>
                              <button
                                type="button"
                                onClick={() => {
                                  setQuoteMode(o.order_type === "buy" ? "buy" : "sell");
                                  setSubView("quotes");
                                  handleInspectItem(o.slug, true);
                                }}
                                class="wf-btn px-1.5 py-0.5 text-[10px]"
                                title="Открыть живые котировки предмета"
                              >
                                Сравнить
                              </button>
                              <button
                                type="button"
                                disabled={ordersLoading()}
                                onClick={() =>
                                  handleOrderMutation(
                                    () => postMarketCloseOrder(props.port, o.id, 1),
                                    o.order_type === "sell"
                                      ? "Отмечена продажа 1 шт."
                                      : "Отмечена покупка 1 шт.",
                                  )
                                }
                                class="wf-btn wf-btn-ok px-1.5 py-0.5 text-[10px]"
                              >
                                {o.order_type === "sell" ? "Продано 1" : "Куплено 1"}
                              </button>
                              <button
                                type="button"
                                disabled={ordersLoading()}
                                onClick={() =>
                                  handleOrderMutation(
                                    () =>
                                      postMarketUpdateOrder(
                                        props.port,
                                        o.id,
                                        o.platinum,
                                        o.quantity + 1,
                                        o.visible,
                                      ),
                                    "Количество +1",
                                  )
                                }
                                class="wf-btn px-1.5 py-0.5 text-[10px]"
                              >
                                +1
                              </button>
                              <button
                                type="button"
                                disabled={ordersLoading()}
                                onClick={() =>
                                  handleOrderMutation(
                                    () =>
                                      postMarketUpdateOrder(
                                        props.port,
                                        o.id,
                                        o.platinum,
                                        o.quantity,
                                        !o.visible,
                                      ),
                                    o.visible ? "Ордер скрыт" : "Ордер показан",
                                  )
                                }
                                class="wf-btn px-1.5 py-0.5 text-[10px]"
                              >
                                {o.visible ? "Скрыть" : "Показать"}
                              </button>
                              <button
                                type="button"
                                onClick={() => {
                                  setConfirmDeleteId(null);
                                  if (editingId() === o.id) {
                                    setEditingId(null);
                                  } else {
                                    setEditingId(o.id);
                                    setEditPrice(String(o.platinum));
                                    setEditQty(String(o.quantity));
                                  }
                                }}
                                class="wf-btn px-1.5 py-0.5 text-[10px]"
                              >
                                Ред.
                              </button>
                              <button
                                type="button"
                                disabled={ordersLoading()}
                                onClick={() =>
                                  setConfirmDeleteId((cur) => (cur === o.id ? null : o.id))
                                }
                                class="wf-btn wf-btn-err px-1.5 py-0.5 text-[10px]"
                                title="Удалить ордер"
                              >
                                ×
                              </button>
                            </div>
                          </div>

                          <Show when={confirmDeleteId() === o.id}>
                            <div class="flex flex-wrap items-center justify-between gap-2 rounded border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2 py-1 text-[10px] text-[#fda4af]">
                              <span>Удалить ордер «{o.name_ru}» с warframe.market?</span>
                              <div class="flex items-center gap-1.5">
                                <button
                                  type="button"
                                  onClick={() => setConfirmDeleteId(null)}
                                  class="wf-btn px-2 py-0.5 text-[10px]"
                                >
                                  Отмена
                                </button>
                                <button
                                  type="button"
                                  disabled={ordersLoading()}
                                  onClick={() => {
                                    setConfirmDeleteId(null);
                                    handleOrderMutation(
                                      () => postMarketDeleteOrder(props.port, o.id),
                                      "Ордер удалён",
                                    );
                                  }}
                                  class="wf-btn wf-btn-err px-2 py-0.5 text-[10px] font-semibold"
                                >
                                  Удалить
                                </button>
                              </div>
                            </div>
                          </Show>

                          <Show when={editingId() === o.id}>
                            <form
                              onSubmit={(e) => handleSaveEditOrder(o, e)}
                              onKeyDown={(e) => {
                                if (e.key === "Escape") setEditingId(null);
                              }}
                              class="flex flex-wrap items-center gap-2 pt-1"
                            >
                              <label class="flex items-center gap-1 text-[10px] text-[var(--wf-subtle)]">
                                <span>Цена</span>
                                <input
                                  type="number"
                                  min={1}
                                  max={800000}
                                  value={editPrice()}
                                  onInput={(e) => setEditPrice(e.currentTarget.value)}
                                  class="wf-input wf-mono w-20 px-1.5 py-0.5 text-xs"
                                />
                              </label>
                              <label class="flex items-center gap-1 text-[10px] text-[var(--wf-subtle)]">
                                <span>Кол-во</span>
                                <input
                                  type="number"
                                  min={1}
                                  max={9998}
                                  value={editQty()}
                                  onInput={(e) => setEditQty(e.currentTarget.value)}
                                  class="wf-input wf-mono w-16 px-1.5 py-0.5 text-xs"
                                />
                              </label>
                              <span class="wf-mono text-[10px] text-[var(--wf-muted)]">
                                Итого:{" "}
                                {Math.max(
                                  0,
                                  (Number.parseInt(editPrice(), 10) || 0) *
                                    (Number.parseInt(editQty(), 10) || 0),
                                )}
                                p
                              </span>
                              <button
                                type="submit"
                                class="wf-btn wf-btn-ok px-2 py-0.5 text-[10px] font-semibold"
                              >
                                Сохранить
                              </button>
                              <button
                                type="button"
                                onClick={() => setEditingId(null)}
                                class="wf-btn px-2 py-0.5 text-[10px]"
                              >
                                Отмена
                              </button>
                            </form>
                          </Show>
                        </div>
                      );
                    }}
                  </For>
                </Show>
              </div>
            </section>
          </Show>
        </Match>

        {/* ═══════════════ VIEW 3: ALECAFRAME INVENTORY ═══════════════ */}
        <Match when={subView() === "inventory"}>
          <InventoryView
            connected={props.connected}
            port={props.port}
            onOpenQuotes={(slug, mode, qty) => {
              setQuoteMode(mode);
              if (qty && qty > 0) setCompQty(String(qty));
              setSubView("quotes");
              handleInspectItem(slug, true);
            }}
          />
        </Match>

        {/* ═══════════════ VIEWS 4-8: RELICS, FOUNDRY, RIVENS, MASTERY, WORLD ═══════════════ */}
        <Match when={subView() === "relics"}>
          <RelicPlannerView
            connected={props.connected}
            port={props.port}
            onOpenQuotes={(slug, mode, qty) => {
              setQuoteMode(mode);
              if (qty && qty > 0) setCompQty(String(qty));
              setSubView("quotes");
              handleInspectItem(slug, true);
            }}
          />
        </Match>
        <Match when={subView() === "foundry"}>
          <FoundryView
            connected={props.connected}
            port={props.port}
            onOpenQuotes={(slug, mode, qty) => {
              setQuoteMode(mode);
              if (qty && qty > 0) setCompQty(String(qty));
              setSubView("quotes");
              handleInspectItem(slug, true);
            }}
          />
        </Match>
        <Match when={subView() === "rivens"}>
          <RivenExplorerView
            connected={props.connected}
            port={props.port}
            onOpenQuotes={(slug, mode, qty) => {
              setQuoteMode(mode);
              if (qty && qty > 0) setCompQty(String(qty));
              setSubView("quotes");
              handleInspectItem(slug, true);
            }}
          />
        </Match>
        <Match when={subView() === "mastery"}>
          <MasteryHelperView
            connected={props.connected}
            port={props.port}
            onOpenQuotes={(slug, mode, qty) => {
              setQuoteMode(mode);
              if (qty && qty > 0) setCompQty(String(qty));
              setSubView("quotes");
              handleInspectItem(slug, true);
            }}
          />
        </Match>
        <Match when={subView() === "world"}>
          <WorldTimersView connected={props.connected} port={props.port} />
        </Match>

        {/* ═══════════════ VIEW 4: PRO ANALYTICS & EE.LOG TRADE TRACKER ═══════════════ */}
        <Match when={subView() === "analytics"}>
          <section
            data-testid="market-analytics-panel"
            class="space-y-3"
          >
            {/* 3 KPI Cards (AlecaFrame ProAnalytics) */}
            <div class="grid grid-cols-3 gap-2">
              <div class="wf-surface-card rounded-lg p-2.5">
                <div class="text-[10px] text-[var(--wf-subtle)]">Получено</div>
                <div
                  data-testid="analytics-received"
                  class="wf-mono mt-1 text-sm font-semibold text-[var(--wf-ok)]"
                >
                  +{analytics().plat_received}p
                </div>
              </div>
              <div class="wf-surface-card rounded-lg p-2.5">
                <div class="text-[10px] text-[var(--wf-subtle)]">Потрачено</div>
                <div
                  data-testid="analytics-spent"
                  class="wf-mono mt-1 text-sm font-semibold text-[#fda4af]"
                >
                  -{analytics().plat_spent}p
                </div>
              </div>
              <div class="wf-surface-card rounded-lg p-2.5">
                <div class="text-[10px] text-[var(--wf-subtle)]">
                  Баланс ({analytics().total_trades} сд.)
                </div>
                <div
                  data-testid="analytics-net"
                  class="wf-mono mt-1 text-sm font-semibold"
                  classList={{
                    "text-[var(--wf-ok)]": analytics().net_plat > 0,
                    "text-[#fda4af]": analytics().net_plat < 0,
                    "text-[var(--wf-ink)]": analytics().net_plat === 0,
                  }}
                >
                  {analytics().net_plat > 0 ? "+" : ""}
                  {analytics().net_plat}p
                </div>
              </div>
            </div>

            {/* Highlights: Largest Sale & Largest Purchase (AlecaFrame proAnalytics.html) */}
            <Show when={largestSale() || largestPurchase()}>
              <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <div class="wf-surface-card flex items-center justify-between gap-2 rounded-lg px-3 py-2">
                  <div class="min-w-0">
                    <div class="text-[10px] text-[var(--wf-subtle)]">Крупнейшая продажа</div>
                    <div class="truncate text-xs font-medium text-[var(--wf-ink)]">
                      {largestSale()?.name ?? "Нет данных"}
                    </div>
                  </div>
                  <span class="wf-mono shrink-0 text-xs font-semibold text-[var(--wf-ok)]">
                    {largestSale() ? `+${largestSale()!.plat}p` : "—"}
                  </span>
                </div>
                <div class="wf-surface-card flex items-center justify-between gap-2 rounded-lg px-3 py-2">
                  <div class="min-w-0">
                    <div class="text-[10px] text-[var(--wf-subtle)]">Крупнейшая покупка</div>
                    <div class="truncate text-xs font-medium text-[var(--wf-ink)]">
                      {largestPurchase()?.name ?? "Нет данных"}
                    </div>
                  </div>
                  <span class="wf-mono shrink-0 text-xs font-semibold text-[#fda4af]">
                    {largestPurchase() ? `-${largestPurchase()!.plat}p` : "—"}
                  </span>
                </div>
              </div>
            </Show>

            {/* Category Breakdown */}
            <Show when={analytics().categories.length > 0}>
              <div class="wf-surface-card rounded-lg p-3 space-y-2">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="text-[11px] font-semibold text-[var(--wf-ink)]">
                    Торговля по категориям
                  </div>
                  <select
                    aria-label="Сортировка категорий"
                    value={analyticsCatSort()}
                    onChange={(e) => setAnalyticsCatSort(e.currentTarget.value as CategorySortKey)}
                    class="wf-input px-2 py-0.5 text-[11px]"
                  >
                    <option value="net">По балансу</option>
                    <option value="received">По полученному</option>
                    <option value="spent">По потраченному</option>
                  </select>
                </div>
                <div class="space-y-1.5">
                  <For each={sortedCategories()}>
                    {(c) => (
                      <div class="space-y-0.5 text-[11px]">
                        <div class="flex items-center justify-between">
                          <span class="text-[var(--wf-ink)]">
                            {CATEGORY_LABELS[c.category] ?? c.category} ({c.trades})
                          </span>
                          <span class="wf-mono text-[var(--wf-muted)]">
                            +{c.received}p / -{c.spent}p (
                            <span
                              classList={{
                                "text-[var(--wf-ok)]": c.net > 0,
                                "text-[#fda4af]": c.net < 0,
                              }}
                            >
                              {c.net > 0 ? "+" : ""}
                              {c.net}p
                            </span>
                            )
                          </span>
                        </div>
                        <div class="flex gap-1">
                          <div class="h-1 flex-1 overflow-hidden rounded bg-white/[0.06]">
                            <div
                              class="h-full bg-[var(--wf-ok)]"
                              style={{
                                width: `${Math.round((c.received / maxCatVal()) * 100)}%`,
                              }}
                            />
                          </div>
                          <div class="h-1 flex-1 overflow-hidden rounded bg-white/[0.06]">
                            <div
                              class="h-full bg-[#fb7185]"
                              style={{
                                width: `${Math.round((c.spent / maxCatVal()) * 100)}%`,
                              }}
                            />
                          </div>
                        </div>
                      </div>
                    )}
                  </For>
                </div>
              </div>
            </Show>

            {/* Detail Rankings & Trade Journal */}
            <div class="wf-surface-card rounded-lg p-3 space-y-2.5">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="wf-well flex items-center gap-0.5 rounded-md p-0.5">
                  {(
                    [
                      ["history", "Сделки (EE.log)"],
                      ["sales", "Топ продаж"],
                      ["purchases", "Топ покупок"],
                      ["partners", "Партнёры"],
                    ] as const
                  ).map(([id, label]) => (
                    <button
                      type="button"
                      onClick={() => setAnalyticsTab(id)}
                      class="wf-btn px-2 py-0.5 text-[11px]"
                      classList={{
                        "wf-btn-accent": analyticsTab() === id,
                        "border-transparent bg-transparent": analyticsTab() !== id,
                      }}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  onClick={() => void loadAnalytics()}
                  class="wf-btn px-2 py-1 text-[11px]"
                >
                  <RefreshIcon class="h-3 w-3" />
                </button>
              </div>

              <Switch>
                <Match when={analyticsTab() === "history"}>
                  <p class="text-[10px] text-[var(--wf-subtle)]">
                    Сделки в игре записываются автоматически из Warframe EE.log (EN/RU), также
                    можно добавить запись вручную:
                  </p>
                  <form
                    onSubmit={handleAddManualTrade}
                    class="wf-well flex flex-wrap items-end gap-1.5 rounded-md p-2"
                  >
                    <select
                      value={tradeSide()}
                      onChange={(e) => setTradeSide(e.currentTarget.value as "sale" | "purchase")}
                      class="wf-input px-1.5 py-1 text-[11px]"
                    >
                      <option value="sale">Продажа</option>
                      <option value="purchase">Покупка</option>
                    </select>
                    <input
                      type="text"
                      placeholder="Предмет..."
                      value={tradeItem()}
                      onInput={(e) => setTradeItem(e.currentTarget.value)}
                      class="wf-input min-w-[120px] flex-1 px-2 py-1 text-xs"
                    />
                    <input
                      type="text"
                      placeholder="Ник"
                      value={tradePartner()}
                      onInput={(e) => setTradePartner(e.currentTarget.value)}
                      class="wf-input w-24 px-2 py-1 text-xs"
                    />
                    <input
                      type="number"
                      min={1}
                      placeholder="Кол-во"
                      value={tradeQty()}
                      onInput={(e) => setTradeQty(e.currentTarget.value)}
                      class="wf-input wf-mono w-14 px-1.5 py-1 text-xs"
                    />
                    <input
                      type="number"
                      min={0}
                      placeholder="Плат."
                      value={tradePlat()}
                      onInput={(e) => setTradePlat(e.currentTarget.value)}
                      class="wf-input wf-mono w-16 px-1.5 py-1 text-xs"
                    />
                    <button
                      type="submit"
                      class="wf-btn wf-btn-ok px-2.5 py-1 text-[11px] font-medium"
                    >
                      + Записать
                    </button>
                  </form>

                  <Show
                    when={analytics().recent_trades.length > 0}
                    fallback={
                      <div class="py-4 text-center text-xs text-[var(--wf-subtle)]">
                        Сделок пока нет. Проведите обмен в Warframe или добавьте вручную.
                      </div>
                    }
                  >
                    <div class="space-y-1">
                      <For each={analytics().recent_trades}>
                        {(t) => (
                          <div class="wf-well flex items-center justify-between gap-2 rounded px-2 py-1 text-[11px]">
                            <div class="min-w-0 flex-1">
                              <span class="font-medium text-[var(--wf-ink)]">
                                {t.offered.map((i) => `${i.name} ×${i.quantity}`).join(", ") ||
                                  t.received.map((i) => `${i.name} ×${i.quantity}`).join(", ") ||
                                  "Обмен"}
                              </span>
                              <span class="ml-1.5 text-[10px] text-[var(--wf-subtle)]">
                                · {t.partner} · {t.source === "eelog" ? "EE.log" : "вручную"}
                              </span>
                            </div>
                            <div class="flex shrink-0 items-center gap-2">
                              <Show when={t.plat_received > 0}>
                                <span class="wf-mono font-semibold text-[var(--wf-ok)]">
                                  +{t.plat_received}p
                                </span>
                              </Show>
                              <Show when={t.plat_spent > 0}>
                                <span class="wf-mono font-semibold text-[#fda4af]">
                                  -{t.plat_spent}p
                                </span>
                              </Show>
                              <button
                                type="button"
                                onClick={() =>
                                  void deleteMarketTrade(props.port, t.id).then(setAnalytics)
                                }
                                class="text-[10px] text-[var(--wf-subtle)] hover:text-[#fda4af]"
                                title="Удалить запись"
                              >
                                ×
                              </button>
                            </div>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </Match>

                <Match when={analyticsTab() === "sales" || analyticsTab() === "purchases"}>
                  {(() => {
                    const source = () =>
                      analyticsTab() === "sales"
                        ? analytics().top_sales
                        : analytics().top_purchases;
                    const filtered = () => {
                      const q = analyticsRankSearch().trim().toLowerCase();
                      return q ? source().filter((r) => r.name.toLowerCase().includes(q)) : source();
                    };
                    const totalPages = () => Math.max(1, Math.ceil(filtered().length / 10));
                    const curPage = () => Math.min(analyticsPage(), totalPages());
                    const pageRows = () => filtered().slice((curPage() - 1) * 10, curPage() * 10);
                    return (
                      <div class="space-y-2">
                        <input
                          type="search"
                          placeholder="Поиск в рейтинге..."
                          value={analyticsRankSearch()}
                          onInput={(e) => {
                            setAnalyticsRankSearch(e.currentTarget.value);
                            setAnalyticsPage(1);
                          }}
                          class="wf-input w-full px-2 py-1 text-xs"
                        />
                        <Show
                          when={pageRows().length > 0}
                          fallback={
                            <div class="py-4 text-center text-xs text-[var(--wf-subtle)]">
                              Нет данных
                            </div>
                          }
                        >
                          <div class="space-y-1">
                            <For each={pageRows()}>
                              {(row, idx) => (
                                <div class="wf-well flex items-center justify-between rounded px-2 py-1 text-[11px]">
                                  <span class="truncate text-[var(--wf-ink)]">
                                    <span class="wf-mono mr-1.5 text-[10px] text-[var(--wf-subtle)]">
                                      {(curPage() - 1) * 10 + idx() + 1}.
                                    </span>
                                    {row.name}
                                  </span>
                                  <span class="wf-mono text-[var(--wf-muted)]">
                                    ×{row.quantity} ·{" "}
                                    <strong class="text-[var(--wf-ink)]">{row.total_plat}p</strong>
                                  </span>
                                </div>
                              )}
                            </For>
                          </div>
                          <Show when={totalPages() > 1}>
                            <div class="flex items-center justify-between text-[10px] text-[var(--wf-subtle)]">
                              <span>
                                Стр. {curPage()} / {totalPages()} ({filtered().length})
                              </span>
                              <div class="flex items-center gap-1">
                                <button
                                  type="button"
                                  disabled={curPage() <= 1}
                                  onClick={() => setAnalyticsPage(Math.max(1, curPage() - 1))}
                                  class="wf-btn px-2 py-0.5 text-[10px]"
                                >
                                  ←
                                </button>
                                <button
                                  type="button"
                                  disabled={curPage() >= totalPages()}
                                  onClick={() =>
                                    setAnalyticsPage(Math.min(totalPages(), curPage() + 1))
                                  }
                                  class="wf-btn px-2 py-0.5 text-[10px]"
                                >
                                  →
                                </button>
                              </div>
                            </div>
                          </Show>
                        </Show>
                      </div>
                    );
                  })()}
                </Match>

                <Match when={analyticsTab() === "partners"}>
                  <Show
                    when={analytics().top_partners.length > 0}
                    fallback={
                      <div class="py-4 text-center text-xs text-[var(--wf-subtle)]">
                        Нет данных
                      </div>
                    }
                  >
                    <div class="space-y-1">
                      <For each={analytics().top_partners}>
                        {(p) => (
                          <div class="wf-well flex items-center justify-between rounded px-2 py-1 text-[11px]">
                            <span class="truncate font-medium text-[var(--wf-ink)]">
                              {p.partner}
                            </span>
                            <span class="wf-mono text-[var(--wf-muted)]">
                              +{p.sale_plat}p / -{p.purchase_plat}p ({p.total_count} сд.)
                            </span>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </Match>
              </Switch>
            </div>
          </section>
        </Match>

        {/* ═══════════════ VIEW 4: DEDICATED LIVE WEBSOCKET FEED ═══════════════ */}
        <Match when={subView() === "live"}>
          <section
            data-testid="market-live-tab-panel"
            class="wf-surface-card space-y-2.5 rounded-lg p-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <input
                  type="search"
                  placeholder="Поиск по предмету или игроку..."
                  value={liveSearch()}
                  onInput={(e) => setLiveSearch(e.currentTarget.value)}
                  class="wf-input min-w-[180px] px-2.5 py-1 text-xs"
                />
                <div class="wf-well flex items-center gap-0.5 rounded-md p-0.5">
                  {(["all", "sell", "buy"] as const).map((t) => (
                    <button
                      type="button"
                      onClick={() => setLiveFilterType(t)}
                      class="wf-btn px-2 py-0.5 text-[11px]"
                      classList={{
                        "wf-btn-accent": liveFilterType() === t,
                        "border-transparent bg-transparent": liveFilterType() !== t,
                      }}
                    >
                      {t === "all" ? "Все" : t === "sell" ? "WTS" : "WTB"}
                    </button>
                  ))}
                </div>
              </div>
              <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                {filteredLiveEvents().length} событий · {wsState().status}
              </span>
            </div>

            <Show
              when={filteredLiveEvents().length > 0}
              fallback={
                <div class="py-8 text-center text-xs text-[var(--wf-subtle)]">
                  Ожидание новых ордеров из Warframe Market WebSocket...
                </div>
              }
            >
              <div class="space-y-1">
                <For each={filteredLiveEvents()}>
                  {(ev) => (
                    <div class="wf-well flex flex-wrap items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-xs">
                      <div class="flex min-w-0 flex-1 items-center gap-2">
                        <span
                          class="rounded px-1.5 py-0.5 text-[9px] font-semibold uppercase"
                          classList={{
                            "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]": ev.order_type === "sell",
                            "bg-[var(--wf-accent-soft)] text-[var(--wf-accent-text)]":
                              ev.order_type === "buy",
                          }}
                        >
                          {ev.order_type === "sell" ? "WTS" : "WTB"}
                        </span>
                        <button
                          type="button"
                          onClick={() => {
                            setQuoteMode(ev.order_type === "buy" ? "buy" : "sell");
                            setSubView("quotes");
                            handleInspectItem(ev.slug, true);
                          }}
                          class="truncate text-left font-medium text-[var(--wf-ink)] hover:underline"
                        >
                          {ev.name_ru}
                        </button>
                        <Show when={ev.rank !== null}>
                          <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                            R{ev.rank}
                          </span>
                        </Show>
                        <span class="truncate text-[11px] text-[var(--wf-muted)]">
                          {ev.ingame_name}
                        </span>
                      </div>
                      <div class="flex shrink-0 items-center gap-2">
                        <span class="wf-mono font-semibold text-[var(--wf-ink)]">
                          {ev.platinum}p ×{ev.quantity}
                        </span>
                        <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                          {formatAge(ev.received_at_unix)}
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            handleCopyWhisper(
                              `live-${ev.id}`,
                              `/w ${ev.ingame_name} Hi! I want to ${ev.order_type === "sell" ? "buy" : "sell"}: "${ev.name_en}" for ${ev.platinum} platinum. (warframe.market)`,
                            )
                          }
                          class="wf-btn px-1.5 py-0.5 text-[10px]"
                        >
                          {copiedKey() === `live-${ev.id}` ? "Скопировано" : "Шёпот"}
                        </button>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </Show>
          </section>
        </Match>
      </Switch>
        </div>
      </div>
    </div>
  );
};

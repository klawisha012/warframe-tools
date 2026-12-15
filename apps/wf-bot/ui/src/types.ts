export const SUPPORTED_FRAMES = [
  "Titania",
  "Wukong",
  "Nova",
  "Volt",
  "Gauss",
  "Zephyr",
] as const;

export type SupportedFrame = (typeof SUPPORTED_FRAMES)[number];
export type FrameKind = "Generic" | SupportedFrame;
export type VehicleKind = "None" | "Operator" | "Archwing" | "KDrive" | "Necramech";
export type HackMode = "auto" | "cipher" | "manual";
export type WorkspaceSection = "bot" | "trade";
export type OverlayTab =
  | "autorun"
  | "locomotion"
  | "combat"
  | "abilities"
  | "minigames"
  | "hacking"
  | "chat"
  | "objects"
  | "controls";

export interface KeybindsConfig {
  toggle_autopilot: string;
  toggle_combat: string | null;
  toggle_auto_aim: string | null;
  toggle_autofire: string | null;
  toggle_abilities: string | null;
  toggle_esp: string | null;
  cancel_hotkey: string | null;
  shutdown_hotkey: string | null;
  toggle_overlay: string | null;
  archwing_launcher: string;
  kdrive_launcher: string;
  cipher_hotkey: string;
  transference_key: string;
  interact_key: string;
  ability_1: string;
  ability_2: string;
  ability_3: string;
  ability_4: string;
}

export type KeybindsPatch = Partial<KeybindsConfig>;

export type PortauMode = "off" | "advisor" | "autoplay";
export type PortauSlot = "empty" | "normal" | "joker";
export type PortauMoveKind = "place" | "steal_joker" | "swap_one" | "swap_all";

export interface PortauMove {
  kind: PortauMoveKind;
  hand_idx: number | null;
  slot: number | null;
  card_label: string;
  slot_label: string;
  immediate_pts: number;
  expected_value: number;
  win_prob: number;
}

export interface PortauForecastStep {
  my_turn: boolean;
  kind: PortauMoveKind;
  card_label: string;
  slot_label: string;
  immediate_pts: number;
  score_after: [number, number];
}

export interface PortauEspHint {
  kind: PortauMoveKind;
  from_x: number;
  from_y: number;
  to_x: number;
  to_y: number;
  label: string;
  detail: string;
}

export interface PortauState {
  mode: PortauMode;
  detected: boolean;
  status: string;
  board: PortauSlot[];
  my_hand: string[];
  opp_hand: string[];
  my_score: number;
  opp_score: number;
  my_turn: boolean;
  my_swaps_left: number;
  opp_swaps_left: number;
  deck_remaining: number;
  manual_override: boolean;
  depth_reached: number;
  nodes_searched: number;
  solve_ms: number;
  best_move: PortauMove | null;
  ranked_moves: PortauMove[];
  forecast: PortauForecastStep[];
  esp_hint: PortauEspHint | null;
  last_error: string | null;
  last_debug_path: string | null;
}

export interface PortauOverridePayload {
  clear?: boolean;
  board?: PortauSlot[];
  my_hand?: string[];
  opp_hand?: string[];
  my_score?: number;
  opp_score?: number;
  my_turn?: boolean;
  my_swaps_left?: number;
  opp_swaps_left?: number;
}

export interface MiningState {
  enabled: boolean;
  status: string;
  releases: number;
  last_target_kind: string | null;
  last_diff: number | null;
  last_error: string | null;
}

export interface ChatState {
  enabled: boolean;
  message: string;
  interval_s: number;
  open_key: string;
  close_after_send: boolean;
  status: string;
  sent_count: number;
  next_send_in_s: number | null;
  last_sent_ms: number | null;
  last_error: string | null;
}

export interface ChatConfigPayload {
  enabled?: boolean;
  message?: string;
  interval_s?: number;
  open_key?: string;
  close_after_send?: boolean;
}

export interface ChatSendPayload {
  message?: string;
  open_key?: string;
  close_after_send?: boolean;
}

export interface ChatMessage {
  sender: string | null;
  timestamp: string;
  text: string;
  message_type: number;
}

export interface ChatChannel {
  id: string;
  name: string;
  channel_type: number;
  active: boolean;
  messages: ChatMessage[];
}

export interface ChatFeed {
  attached: boolean;
  connected: boolean;
  user: string;
  active_channel: string;
  channels: ChatChannel[];
  error: string | null;
}

export type MarketPlatform = "pc" | "ps4" | "xbox" | "switch" | "mobile";
export type MarketSort =
  | "sell_desc"
  | "sell_asc"
  | "buy_desc"
  | "spread_desc"
  | "updated_desc"
  | "name_asc";

export interface MarketOrder {
  id: string;
  platinum: number;
  quantity: number;
  per_trade: number;
  rank: number | null;
  subtype: string | null;
  cyan_stars: number | null;
  amber_stars: number | null;
  ingame_name: string;
  status: string;
  platform: string;
  locale: string;
  reputation: number;
  updated_at: string;
  is_own: boolean;
}

export interface MarketItemPrice {
  id: string;
  slug: string;
  name_ru: string;
  name_en: string;
  tags: string[];
  max_rank: number | null;
  sell_min: number | null;
  buy_max: number | null;
  spread: number | null;
  sell_count: number;
  buy_count: number;
  updated_at_unix: number;
  top_sell: MarketOrder[];
  top_buy: MarketOrder[];
}

export interface MarketWsState {
  connected: boolean;
  authenticated: boolean;
  subscribed_orders: boolean;
  user_status: "ingame" | "online" | "invisible" | "offline";
  online_connections: number;
  authorized_users: number;
  events_received: number;
  last_event_at_unix: number;
  status: string;
  last_error: string | null;
}

export interface MarketLiveEvent {
  id: string;
  item_id: string;
  slug: string;
  name_ru: string;
  name_en: string;
  order_type: "sell" | "buy";
  platinum: number;
  quantity: number;
  per_trade: number;
  rank: number | null;
  subtype: string | null;
  ingame_name: string;
  user_status: string;
  platform: string;
  locale: string;
  received_at_unix: number;
}

export interface MarketLiveFeedResponse {
  ws: MarketWsState;
  events: MarketLiveEvent[];
}

export function defaultMarketWsState(): MarketWsState {
  return {
    connected: false,
    authenticated: false,
    subscribed_orders: false,
    user_status: "invisible",
    online_connections: 0,
    authorized_users: 0,
    events_received: 0,
    last_event_at_unix: 0,
    status: "Отключено",
    last_error: null,
  };
}

export interface MarketScanState {
  running: boolean;
  catalog_loaded: boolean;
  platform: MarketPlatform;
  crossplay: boolean;
  total_items: number;
  priced_items: number;
  scanned_this_run: number;
  requests_ok: number;
  requests_err: number;
  rate_limited: number;
  current_slug: string | null;
  status: string;
  last_error: string | null;
  catalog_updated_at_unix: number;
  ws: MarketWsState;
}

export interface MarketItemsResponse {
  state: MarketScanState;
  total_matched: number;
  items: MarketItemPrice[];
}

export interface MarketItemDetailResponse {
  item: MarketItemPrice;
  fetched_live: boolean;
}

export interface MarketScanRequest {
  platform?: MarketPlatform;
  crossplay?: boolean;
  force_rescan?: boolean;
}

export function defaultMarketScanState(): MarketScanState {
  return {
    running: false,
    catalog_loaded: false,
    platform: "pc",
    crossplay: true,
    total_items: 0,
    priced_items: 0,
    scanned_this_run: 0,
    requests_ok: 0,
    requests_err: 0,
    rate_limited: 0,
    current_slug: null,
    status: "Ожидание",
    last_error: null,
    catalog_updated_at_unix: 0,
    ws: defaultMarketWsState(),
  };
}

export function defaultMarketItemsResponse(): MarketItemsResponse {
  return {
    state: defaultMarketScanState(),
    total_matched: 0,
    items: [],
  };
}

export interface MarketAccount {
  logged_in: boolean;
  ingame_name: string | null;
  slug: string | null;
  platform: MarketPlatform;
}

export interface MarketMyOrder {
  id: string;
  item_id: string;
  slug: string;
  name_ru: string;
  name_en: string;
  tags: string[];
  order_type: "sell" | "buy";
  platinum: number;
  quantity: number;
  per_trade: number;
  visible: boolean;
  rank: number | null;
  subtype: string | null;
  cyan_stars: number | null;
  amber_stars: number | null;
  lowest_sell: number | null;
  highest_buy: number | null;
  amount_owned?: number | null;
  updated_at: string;
}

export interface MarketBulkRepriceState {
  running: boolean;
  total: number;
  processed: number;
  updated: number;
  unchanged: number;
  skipped: number;
  failed: number;
  status: string;
  last_error: string | null;
}

export interface MarketMyOrdersResponse {
  account: MarketAccount;
  total_sell_plat: number;
  total_buy_plat: number;
  visible_count: number;
  orders: MarketMyOrder[];
  bulk_reprice: MarketBulkRepriceState;
}

export interface MarketCreateOrderRequest {
  slug: string;
  order_type: "sell" | "buy";
  platinum: number;
  quantity: number;
  per_trade?: number;
  visible?: boolean;
  rank?: number | null;
  subtype?: string | null;
  cyan_stars?: number | null;
  amber_stars?: number | null;
}

export interface TradeRecordItem {
  name: string;
  quantity: number;
  category: string;
}

export interface TradeRecord {
  id: number;
  timestamp_unix: number;
  partner: string;
  classification: string;
  plat_received: number;
  plat_spent: number;
  offered: TradeRecordItem[];
  received: TradeRecordItem[];
  source: string;
}

export interface TradeCategoryStat {
  category: string;
  received: number;
  spent: number;
  net: number;
  trades: number;
}

export interface TradeRankedItem {
  name: string;
  quantity: number;
  total_plat: number;
  trades: number;
}

export interface TradePartnerStat {
  partner: string;
  sale_plat: number;
  sale_count: number;
  purchase_plat: number;
  purchase_count: number;
  total_plat: number;
  total_count: number;
}

export interface MarketAnalyticsResponse {
  total_trades: number;
  plat_received: number;
  plat_spent: number;
  net_plat: number;
  categories: TradeCategoryStat[];
  top_sales: TradeRankedItem[];
  top_purchases: TradeRankedItem[];
  top_partners: TradePartnerStat[];
  recent_trades: TradeRecord[];
}

export interface ManualTradeRequest {
  partner: string;
  classification: "sale" | "purchase";
  item_name: string;
  quantity: number;
  platinum: number;
  category?: string;
}

export function defaultMarketAccount(): MarketAccount {
  return { logged_in: false, ingame_name: null, slug: null, platform: "pc" };
}

export function defaultMarketBulkRepriceState(): MarketBulkRepriceState {
  return {
    running: false,
    total: 0,
    processed: 0,
    updated: 0,
    unchanged: 0,
    skipped: 0,
    failed: 0,
    status: "Ожидание",
    last_error: null,
  };
}

export function defaultMarketMyOrdersResponse(): MarketMyOrdersResponse {
  return {
    account: defaultMarketAccount(),
    total_sell_plat: 0,
    total_buy_plat: 0,
    visible_count: 0,
    orders: [],
    bulk_reprice: defaultMarketBulkRepriceState(),
  };
}

export function defaultMarketAnalyticsResponse(): MarketAnalyticsResponse {
  return {
    total_trades: 0,
    plat_received: 0,
    plat_spent: 0,
    net_plat: 0,
    categories: [],
    top_sales: [],
    top_purchases: [],
    top_partners: [],
    recent_trades: [],
  };
}

export type InventoryCategory = "parts" | "relics" | "mods" | "arcanes" | "misc" | "sets";
export type InventorySort = "plat" | "amount" | "ducats" | "ducanator" | "name" | "complete";

export interface InventoryItem {
  unique_name: string;
  slug: string;
  name_en: string;
  name_ru: string;
  image_url?: string;
  category: InventoryCategory;
  quantity: number;
  ducats: number;
  sell_price: number | null;
  buy_price: number | null;
  vaulted: boolean;
  is_prime: boolean;
  rank: number | null;
  max_rank: number | null;
  subtype: string | null;
  listed_for_sale: number;
  set_owned_parts: number;
  set_total_parts: number;
}

export interface InventorySummary {
  available: boolean;
  source_path: string | null;
  updated_at_unix: number;
  player_level: number;
  credits: number;
  platinum: number;
  endo: number;
  trades_remaining: number;
  total_items: number;
  total_sell_plat: number;
  total_ducats: number;
  last_error: string | null;
}

export interface InventoryResponse {
  summary: InventorySummary;
  total_matched: number;
  filtered_sell_plat: number;
  filtered_ducats: number;
  items: InventoryItem[];
}

export function defaultInventoryResponse(): InventoryResponse {
  return {
    summary: {
      available: false,
      source_path: null,
      updated_at_unix: 0,
      player_level: 0,
      credits: 0,
      platinum: 0,
      endo: 0,
      trades_remaining: 0,
      total_items: 0,
      total_sell_plat: 0,
      total_ducats: 0,
      last_error: null,
    },
    total_matched: 0,
    filtered_sell_plat: 0,
    filtered_ducats: 0,
    items: [],
  };
}

export interface RelicReward {
  name_en: string;
  name_ru: string;
  image_url?: string;
  slug: string;
  rarity: string;
  chance: number;
  ducats: number;
  sell_price: number | null;
  owned_qty: number;
}

export interface RelicPlannerItem {
  unique_name: string;
  slug: string;
  name: string;
  tier: string;
  refinement: string;
  quantity: number;
  vaulted: boolean;
  ev_plat_solo: number;
  ev_plat_squad4: number;
  ev_ducats_solo: number;
  relic_price: number | null;
  rewards: RelicReward[];
}

export interface RelicPlannerResponse {
  available: boolean;
  total_matched: number;
  total_owned_relics: number;
  items: RelicPlannerItem[];
}

export interface FoundryComponent {
  unique_name: string;
  name_en: string;
  name_ru: string;
  slug: string;
  needed: number;
  owned: number;
  tradable: boolean;
  sell_price: number | null;
}

export interface FoundryItem {
  unique_name: string;
  name: string;
  image_url?: string;
  slug: string;
  category: string;
  is_prime: boolean;
  vaulted: boolean;
  mastery_req: number;
  owned: boolean;
  mastered: boolean;
  crafting: boolean;
  ready_to_build: boolean;
  owned_parts: number;
  total_parts: number;
  components: FoundryComponent[];
}

export interface FoundryResponse {
  available: boolean;
  total_matched: number;
  ready_count: number;
  crafting_count: number;
  owned_count: number;
  mastered_count: number;
  items: FoundryItem[];
}

export interface RivenStat {
  tag: string;
  label: string;
  value: number;
  is_curse: boolean;
}

export interface RivenItem {
  id: string;
  riven_type: string;
  weapon_name: string;
  veiled: boolean;
  challenge: string | null;
  polarity: string;
  rank: number;
  rerolls: number;
  mastery_req: number;
  stats: RivenStat[];
}

export interface RivenExplorerResponse {
  available: boolean;
  total_rivens: number;
  veiled_count: number;
  unveiled_count: number;
  items: RivenItem[];
}

export interface MasteryCategoryStat {
  category: string;
  mastered: number;
  total: number;
  earned_xp: number;
  max_xp: number;
}

export interface MasteryItem {
  unique_name: string;
  name: string;
  image_url?: string;
  slug: string;
  category: string;
  is_prime: boolean;
  vaulted: boolean;
  mastery_req: number;
  owned: boolean;
  ready_to_build: boolean;
  current_xp: number;
  potential_mastery_xp: number;
}

export interface MasteryHelperResponse {
  available: boolean;
  player_level: number;
  total_mastery_xp: number;
  current_rank_xp: number;
  next_rank_xp: number;
  mastered_items: number;
  total_masterable: number;
  categories: MasteryCategoryStat[];
  unmastered: MasteryItem[];
}

export interface WorldCycle {
  id: string;
  name: string;
  state: string;
  time_left: string;
}

export interface VoidFissure {
  id: string;
  node: string;
  mission_type: string;
  enemy: string;
  tier: string;
  eta: string;
  is_hard: boolean;
  is_storm: boolean;
}

export interface BaroState {
  active: boolean;
  location: string;
  time_left: string;
  inventory_count: number;
}

export interface SortieMission {
  mission_type: string;
  modifier: string;
  node: string;
}

export interface SortieData {
  boss: string;
  faction: string;
  eta: string;
  missions: SortieMission[];
}

export interface WorldTimersResponse {
  fetched_at_unix: number;
  cycles: WorldCycle[];
  baro: BaroState;
  sortie: SortieData;
  archon_hunt: SortieData;
  fissures: VoidFissure[];
  summary: InventorySummary;
  owned_warframes: number;
  owned_weapons: number;
  owned_companions: number;
  owned_rivens: number;
  last_error: string | null;
}

export function defaultMiningState(): MiningState {
  return {
    enabled: false,
    status: "Выключено",
    releases: 0,
    last_target_kind: null,
    last_diff: null,
    last_error: null,
  };
}

export function defaultChatState(): ChatState {
  return {
    enabled: false,
    message: "",
    interval_s: 120,
    open_key: "t",
    close_after_send: true,
    status: "Выключено",
    sent_count: 0,
    next_send_in_s: null,
    last_sent_ms: null,
    last_error: null,
  };
}

export function defaultChatFeed(): ChatFeed {
  return {
    attached: false,
    connected: false,
    user: "",
    active_channel: "",
    channels: [],
    error: null,
  };
}

export function defaultPortauState(): PortauState {
  return {
    mode: "off",
    detected: false,
    status: "Выключено",
    board: Array<PortauSlot>(13).fill("empty"),
    my_hand: ["—", "—", "—", "—"],
    opp_hand: ["—", "—", "—", "—"],
    my_score: 0,
    opp_score: 0,
    my_turn: false,
    my_swaps_left: 4,
    opp_swaps_left: 4,
    deck_remaining: 56,
    manual_override: false,
    depth_reached: 0,
    nodes_searched: 0,
    solve_ms: 0,
    best_move: null,
    ranked_moves: [],
    forecast: [],
    esp_hint: null,
    last_error: null,
    last_debug_path: null,
  };
}

export type AvatarForm = "warframe" | "archwing" | "necramech" | "operator";

export type AbilityRuleMode =
  | { kind: "off" }
  | { kind: "upkeep"; threshold_s: number }
  | { kind: "keep_active" }
  | { kind: "periodic"; interval_s: number };

export type CastGesture =
  | { kind: "tap" }
  | { kind: "hold"; hold_ms: number };

export interface AbilitySlotRule {
  mode: AbilityRuleMode;
  gesture: CastGesture;
  min_energy: number;
  auto_start: boolean;
}

export interface AbilityProfile {
  slots: [AbilitySlotRule, AbilitySlotRule, AbilitySlotRule, AbilitySlotRule];
}

export interface AbilitySystemConfig {
  version: number;
  enabled: boolean;
  profiles: Record<string, AbilityProfile>;
}

export type AbilitySlotTelemetry =
  | { status: "unavailable" }
  | {
      status: "ready";
      active: boolean;
      remaining_s: number;
      cooldown_s: number;
      channeled: boolean;
      usable: boolean;
    };

export type SlotRuntimeStatus =
  | "disabled"
  | "mem_unavailable"
  | "waiting_for_manual_cast"
  | "armed"
  | "policy_owned"
  | "guard_blocked"
  | "low_energy"
  | "lockout"
  | "casting";

export interface AbilitySlotStateDto {
  slot: number;
  telemetry: AbilitySlotTelemetry;
  status: SlotRuntimeStatus;
  armed: boolean;
  rule: AbilitySlotRule;
}

export interface AbilitySystemStateDto {
  enabled: boolean;
  form: AvatarForm;
  suit_class: string | null;
  active_profile_key: string;
  in_combat_zone: boolean;
  guard_reason: string | null;
  slots: [
    AbilitySlotStateDto,
    AbilitySlotStateDto,
    AbilitySlotStateDto,
    AbilitySlotStateDto,
  ];
}

export interface AbilitiesResponse {
  ok?: boolean;
  config: AbilitySystemConfig;
  state: AbilitySystemStateDto;
}

export type AbilitiesUpdateRequest =
  | {
      enabled?: boolean;
      profile_key?: string;
      profile?: AbilityProfile;
    }
  | AbilitySystemConfig;

export interface AbilityProfileDeleteResponse {
  ok: boolean;
  config: AbilitySystemConfig;
}

export type FrameTuneKey =
  | "allow_titania"
  | "allow_wukong"
  | "allow_nova"
  | "allow_volt"
  | "allow_gauss"
  | "allow_zephyr";

export type FrameToggleField = Lowercase<SupportedFrame>;

export type FrameSourceTuneValue = "auto" | "abilities_off" | FrameToggleField;

export type FrameSourceMode =
  | "auto"
  | "abilities_off"
  | { manual: FrameKind }
  | FrameToggleField;

export interface FrameAbilityToggles {
  titania: boolean;
  wukong: boolean;
  nova: boolean;
  volt: boolean;
  gauss: boolean;
  zephyr: boolean;
}

export interface LocomotionPolicy {
  allow_operator: boolean;
  allow_archwing: boolean;
  allow_kdrive: boolean;
  frame_source: FrameSourceMode;
  frames: FrameAbilityToggles;
}

export interface LocomotionStateDto {
  policy: LocomotionPolicy;
  detected_frame: FrameKind;
  effective_frame: FrameKind;
  active_vehicle: VehicleKind;
  active_family: string;
}

export interface LoadoutPolicyDto {
  primary: boolean;
  secondary: boolean;
  melee: boolean;
}

export interface ScenarioInfo {
  mode: string;
  active: string | null;
  switched_from: string | null;
  phase: string;
}

export interface WalkInfo {
  on: boolean;
  status: string;
  action: string;
  stop_dist?: number;
  stop_dy?: number;
  sector_id?: string;
  close_block?: boolean;
  aiming?: boolean;
  bj_reject?: string;
  keys?: [boolean, boolean, boolean, boolean, boolean];
}

export interface RouteSummary {
  stops: number;
  unreachable: number;
  total_m: number;
  first_m: number;
  jumps: number;
  objective: boolean;
  mark_visited: boolean;
  label: string | null;
  mode: string;
  generation: number;
  rebuild_reason: string;
  wall_clips: number;
}

export interface WalkCounters {
  bullet_jumps: number;
  double_jumps: number;
  air_rolls: number;
  ground_rolls: number;
  air_redirects: number;
  jumps: number;
  stuck_events: number;
  backtracks: number;
  wall_hits: number;
  route_refreshes: number;
  speed_buffs: number;
  void_slings: number;
}

export interface WorldCounts {
  objects: number;
  enemies: number;
  objectives: number;
  exits: number;
  coll_shapes: number;
  view_shapes: number;
}

export interface AbCurvesConfigDto {
  enabled: boolean;
  renderer: boolean;
  human_start: boolean;
  time_scale: number;
  rad_per_count: number;
  seed: number;
  renderer_seed: number;
  reanchor_ms: number;
}

export function defaultAbCurvesConfig(): AbCurvesConfigDto {
  return {
    enabled: false,
    renderer: true,
    human_start: true,
    time_scale: 1.0,
    rad_per_count: 0.0,
    seed: 2026,
    renderer_seed: 101,
    reanchor_ms: 250,
  };
}

export interface StateResponse {
  attached: boolean;
  error: string;
  pid?: number;
  focused?: boolean;
  player?: [number, number, number];
  speed: number;
  vy?: number;
  grounded?: boolean;
  aim_on: boolean;
  auto_aim_on?: boolean;
  weakpoint_only?: boolean;
  visible_only?: boolean;
  aim_smoothness?: number;
  aim_fov_deg?: number;
  combat_range_m?: number;
  auto_incarnon?: boolean;
  auto_ads?: boolean;
  autofire_on: boolean;
  loadout?: LoadoutPolicyDto;
  abcurves?: Partial<AbCurvesConfigDto>;
  scenario: ScenarioInfo;
  walk: WalkInfo;
  route?: Partial<RouteSummary>;
  counters?: Partial<WalkCounters>;
  counts?: Partial<WorldCounts>;
  trace_recording?: boolean;
  trace_events?: number;
  mpc_ms?: number;
  eval_branches?: number;
  topology?: string;
  min_clearance?: number;
  active_worker?: string | null;
  input_lease?: string;
  guard_verdict?: string | null;
  transition_state?: string;
  locomotion?: LocomotionStateDto;
  abilities?: AbilitySystemStateDto;
  completed_waves?: number;
  endless_prompt_open?: boolean;
}

export interface CtrlPayload {
  walk?: boolean;
  aim?: boolean;
  auto_aim?: boolean;
  weakpoint_only?: boolean;
  visible_only?: boolean;
  aim_smoothness?: number;
  aim_fov_deg?: number;
  combat_range_m?: number;
  auto_incarnon?: boolean;
  auto_ads?: boolean;
  autofire?: boolean;
  abilities?: boolean;
  allow_primary?: boolean;
  allow_secondary?: boolean;
  allow_melee?: boolean;
  abcurves_aim?: boolean;
  abcurves_renderer?: boolean;
  abcurves_human_start?: boolean;
  abcurves_time_scale?: number;
  abcurves_rad_per_count?: number;
  abcurves_seed?: number;
  abcurves_renderer_seed?: number;
  abcurves_reanchor_ms?: number;
  scenario?: string;
}

export type EndlessVoteMode = "off" | "continue" | "extract";

export interface TuneState {
  depth: number;
  step_dt: number;
  beam_width: number;
  tau_lag_s: number;
  r_comfort: number;
  w_clear: number;
  w_energy: number;
  w_switch: number;
  hysteresis_bonus: number;
  allow_melee_slam: boolean;
  allow_operator: boolean;
  allow_archwing: boolean;
  allow_kdrive: boolean;
  frame_source: FrameSourceTuneValue;
  allow_titania: boolean;
  allow_wukong: boolean;
  allow_volt: boolean;
  allow_gauss: boolean;
  allow_nova: boolean;
  allow_zephyr: boolean;
  titania_energy_min: number;
  titania_capsule_radius: number;
  cloud_duration_s: number;
  cloud_energy_cost: number;
  speed_duration_s: number;
  target_rotations: number;
  hack_mode: HackMode;
  bounty_tier: number;
  auto_accept_hub_bounty: boolean;
  bounty_repeat: boolean;
  endless_vote_mode: EndlessVoteMode;
  endless_min_waves: number;
  auto_capabilities: boolean;
}

export type TunePatch = Partial<TuneState>;

export interface ObjectEntry {
  kind: string;
  label?: string;
  distance: number;
  pos: [number, number, number];
  dy: number;
  categories: string[];
}

export interface ObjectsResponse {
  total_matched: number;
  items: ObjectEntry[];
}

export interface EspConfig {
  enabled: boolean;
  categories: string[];
  exact: string[];
  max_dist_m: number;
}

export type EspConfigPatch = Partial<EspConfig>;

export interface EspItem {
  kind: string;
  label: string;
  x: number;
  y: number;
  dist: number;
  rarity: string;
  categories: string[];
}

export interface SpyConsoleEsp {
  vault: string;
  label: string;
  step: number;
  is_next: boolean;
  x: number;
  y: number;
  dist: number;
}

export interface EspFrameResponse {
  enabled: boolean;
  hidden: boolean;
  rect: [number, number, number, number];
  items: EspItem[];
  portau_hint?: PortauEspHint | null;
  spy_consoles?: SpyConsoleEsp[];
}

export interface PresetsListResponse {
  active: string | null;
  presets: string[];
}

export function defaultEspConfig(): EspConfig {
  return {
    enabled: false,
    categories: [],
    exact: [],
    max_dist_m: 250,
  };
}

export interface RouteWallClip {
  seg_idx: number;
  from: [number, number, number];
  to: [number, number, number];
  hit_t: number;
  hit_pos: [number, number, number];
}

export interface RouteAuditDto {
  checked_segments: number;
  wall_clips: RouteWallClip[];
  min_clearance_m: number | null;
  avg_clearance_m: number | null;
}

export interface RouteResponse {
  summary: RouteSummary;
  stops: [number, number, number][];
  audit: RouteAuditDto | null;
}

export interface OverlayModeChangedPayload {
  expanded: boolean;
}

export interface OverlaySnapshot {
  attached: boolean;
  error: string;
  pid: number;
  focused: boolean;
  player: [number, number, number];
  speed: number;
  vy: number;
  grounded: boolean;
  walkOn: boolean;
  aimOn: boolean;
  autoAimOn: boolean;
  weakpointOnly: boolean;
  visibleOnly: boolean;
  aimSmoothness: number;
  aimFovDeg: number;
  combatRangeM: number;
  autoIncarnon: boolean;
  autoAds: boolean;
  autofireOn: boolean;
  directorEnabled: boolean;
  loadout: LoadoutPolicyDto;
  abcurves: AbCurvesConfigDto;
  phase: string;
  scenarioMode: string;
  walkStatus: string;
  walkAction: string;
  stopDist: number;
  stopDy: number;
  sectorId: string;
  closeBlock: boolean;
  aiming: boolean;
  bjReject: string;
  route: RouteSummary;
  counters: WalkCounters;
  counts: WorldCounts;
  traceRecording: boolean;
  traceEvents: number;
  mpcMs: number;
  evalBranches: number;
  topology: string;
  minClearance: number;
  activeWorker: string | null;
  inputLease: string;
  guardVerdict: string | null;
  transitionState: string;
  locomotion: LocomotionStateDto;
  abilities: AbilitySystemStateDto;
  completedWaves: number;
  endlessPromptOpen: boolean;
}

export function defaultAbilitySlotRule(): AbilitySlotRule {
  return {
    mode: { kind: "off" },
    gesture: { kind: "tap" },
    min_energy: 25,
    auto_start: false,
  };
}

export function defaultAbilityProfile(): AbilityProfile {
  return {
    slots: [
      defaultAbilitySlotRule(),
      defaultAbilitySlotRule(),
      defaultAbilitySlotRule(),
      defaultAbilitySlotRule(),
    ],
  };
}

export function defaultAbilitySystemConfig(): AbilitySystemConfig {
  return {
    version: 1,
    enabled: false,
    profiles: {},
  };
}

export function defaultAbilitySlotState(slot: number): AbilitySlotStateDto {
  return {
    slot,
    telemetry: { status: "unavailable" },
    status: "disabled",
    armed: false,
    rule: defaultAbilitySlotRule(),
  };
}

export function defaultAbilitySystemState(): AbilitySystemStateDto {
  return {
    enabled: false,
    form: "warframe",
    suit_class: null,
    active_profile_key: "warframe:default",
    in_combat_zone: false,
    guard_reason: null,
    slots: [
      defaultAbilitySlotState(1),
      defaultAbilitySlotState(2),
      defaultAbilitySlotState(3),
      defaultAbilitySlotState(4),
    ],
  };
}

export function defaultFrameAbilityToggles(): FrameAbilityToggles {
  return {
    titania: true,
    wukong: true,
    nova: true,
    volt: true,
    gauss: true,
    zephyr: true,
  };
}

export function defaultLocomotionPolicy(): LocomotionPolicy {
  return {
    allow_operator: false,
    allow_archwing: true,
    allow_kdrive: true,
    frame_source: "auto",
    frames: defaultFrameAbilityToggles(),
  };
}

export function defaultRouteSummary(): RouteSummary {
  return {
    stops: 0,
    unreachable: 0,
    total_m: 0,
    first_m: 0,
    jumps: 0,
    objective: false,
    mark_visited: false,
    label: null,
    mode: "local_3d",
    generation: 0,
    rebuild_reason: "",
    wall_clips: 0,
  };
}

export function defaultWalkCounters(): WalkCounters {
  return {
    bullet_jumps: 0,
    double_jumps: 0,
    air_rolls: 0,
    ground_rolls: 0,
    air_redirects: 0,
    jumps: 0,
    stuck_events: 0,
    backtracks: 0,
    wall_hits: 0,
    route_refreshes: 0,
    speed_buffs: 0,
    void_slings: 0,
  };
}

export function defaultWorldCounts(): WorldCounts {
  return {
    objects: 0,
    enemies: 0,
    objectives: 0,
    exits: 0,
    coll_shapes: 0,
    view_shapes: 0,
  };
}

export function defaultTuneState(): TuneState {
  return {
    depth: 2,
    step_dt: 0.35,
    beam_width: 8,
    tau_lag_s: 0.04,
    r_comfort: 0.65,
    w_clear: 1.5,
    w_energy: 0.1,
    w_switch: 0.25,
    hysteresis_bonus: 0.15,
    allow_melee_slam: true,
    allow_operator: false,
    allow_archwing: true,
    allow_kdrive: true,
    frame_source: "auto",
    allow_titania: true,
    allow_wukong: true,
    allow_volt: true,
    allow_gauss: true,
    allow_nova: true,
    allow_zephyr: true,
    titania_energy_min: 35,
    titania_capsule_radius: 0.28,
    cloud_duration_s: 2.0,
    cloud_energy_cost: 25,
    speed_duration_s: 10.0,
    target_rotations: 1,
    hack_mode: "auto",
    bounty_tier: 1,
    auto_accept_hub_bounty: false,
    bounty_repeat: false,
    endless_vote_mode: "off",
    endless_min_waves: 5,
    auto_capabilities: true,
  };
}

export function defaultOverlaySnapshot(): OverlaySnapshot {
  return {
    attached: false,
    error: "",
    pid: 0,
    focused: false,
    player: [0, 0, 0],
    speed: 0,
    vy: 0,
    grounded: true,
    walkOn: false,
    aimOn: false,
    autoAimOn: true,
    weakpointOnly: false,
    visibleOnly: true,
    aimSmoothness: 0.25,
    aimFovDeg: 100,
    combatRangeM: 45,
    autoIncarnon: true,
    autoAds: false,
    autofireOn: false,
    directorEnabled: true,
    loadout: { primary: true, secondary: true, melee: true },
    abcurves: defaultAbCurvesConfig(),
    phase: "Idle",
    scenarioMode: "MissionDirector",
    walkStatus: "",
    walkAction: "idle",
    stopDist: 0,
    stopDy: 0,
    sectorId: "",
    closeBlock: false,
    aiming: false,
    bjReject: "",
    route: defaultRouteSummary(),
    counters: defaultWalkCounters(),
    counts: defaultWorldCounts(),
    traceRecording: false,
    traceEvents: 0,
    mpcMs: 0,
    evalBranches: 0,
    topology: "Indoor",
    minClearance: 0,
    activeWorker: null,
    inputLease: "None",
    guardVerdict: null,
    transitionState: "Idle",
    locomotion: {
      policy: defaultLocomotionPolicy(),
      detected_frame: "Generic",
      effective_frame: "Generic",
      active_vehicle: "None",
      active_family: "UniversalParkour",
    },
    abilities: defaultAbilitySystemState(),
    completedWaves: 0,
    endlessPromptOpen: false,
  };
}

export function defaultKeybindsConfig(): KeybindsConfig {
  return {
    toggle_autopilot: "F8",
    toggle_combat: "F7",
    toggle_auto_aim: null,
    toggle_autofire: null,
    toggle_abilities: null,
    toggle_esp: null,
    cancel_hotkey: null,
    shutdown_hotkey: "End",
    toggle_overlay: "Insert",
    archwing_launcher: "F9",
    kdrive_launcher: "F10",
    cipher_hotkey: "Y",
    transference_key: "5",
    interact_key: "X",
    ability_1: "1",
    ability_2: "2",
    ability_3: "3",
    ability_4: "4",
  };
}

export function frameToToggleField(frame: SupportedFrame): FrameToggleField {
  return frame.toLowerCase() as FrameToggleField;
}

export function frameToTuneKey(frame: SupportedFrame): FrameTuneKey {
  return `allow_${frame.toLowerCase()}` as FrameTuneKey;
}

export function isSupportedFrame(frame: string): frame is SupportedFrame {
  return (SUPPORTED_FRAMES as readonly string[]).includes(frame);
}

export function resolveFrameSource(mode: FrameSourceMode): {
  kind: "auto" | "manual" | "abilities_off";
  manualFrame: SupportedFrame;
} {
  if (mode === "auto") {
    return { kind: "auto", manualFrame: "Titania" };
  }
  if (mode === "abilities_off") {
    return { kind: "abilities_off", manualFrame: "Titania" };
  }
  if (typeof mode === "object" && mode !== null && "manual" in mode) {
    const manualFrame = isSupportedFrame(mode.manual) ? mode.manual : "Titania";
    return { kind: "manual", manualFrame };
  }
  const matched = SUPPORTED_FRAMES.find(
    (frame) => frame.toLowerCase() === String(mode).toLowerCase(),
  );
  return { kind: "manual", manualFrame: matched ?? "Titania" };
}

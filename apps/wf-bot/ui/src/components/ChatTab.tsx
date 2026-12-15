import { For, Show, createEffect, createMemo, createSignal, type Component } from "solid-js";
import type { ChatConfigPayload, ChatFeed, ChatSendPayload, ChatState } from "../types";
import { RefreshIcon } from "./Icons";

const MAX_CHAT_LEN = 255;
const MIN_INTERVAL_S = 5;
const MAX_INTERVAL_S = 3600;

const INTERVAL_PRESETS = [30, 60, 120, 180] as const;

const SLASH_PREFIXES: readonly { cmd: string; title: string }[] = [
  { cmd: "/w ", title: "Личное сообщение (/w Ник текст)" },
  { cmd: "/g ", title: "Чат отряда" },
  { cmd: "/c ", title: "Чат клана" },
  { cmd: "/a ", title: "Чат альянса" },
  { cmd: "/invite ", title: "Пригласить в отряд (/invite Ник)" },
];

const OPEN_KEY_OPTIONS: readonly { id: string; label: string }[] = [
  { id: "t", label: "T (по умолчанию)" },
  { id: "enter", label: "Enter" },
  { id: "none", label: "Не открывать (поле уже активно)" },
];

export interface ChatTabProps {
  connected: boolean;
  chat: ChatState;
  feed: ChatFeed;
  busy: boolean;
  onUpdateConfig: (payload: ChatConfigPayload) => void;
  onSendNow: (payload: ChatSendPayload) => void;
  onRefreshFeed: () => void;
}

export const ChatTab: Component<ChatTabProps> = (props) => {
  const [draftMessage, setDraftMessage] = createSignal(props.chat.message);
  const [draftInterval, setDraftInterval] = createSignal(props.chat.interval_s);
  const [draftOpenKey, setDraftOpenKey] = createSignal(props.chat.open_key);
  const [draftCloseAfter, setDraftCloseAfter] = createSignal(props.chat.close_after_send);
  const [dirty, setDirty] = createSignal(false);
  const [selectedChannelId, setSelectedChannelId] = createSignal<string>("");
  const [feedFilter, setFeedFilter] = createSignal<string>("");

  const activeInGameChannel = createMemo(
    () => props.feed.channels.find((ch) => ch.active) ?? null,
  );

  const selectedChannel = createMemo(() => {
    const channels = props.feed.channels;
    if (channels.length === 0) return null;
    const chosen = selectedChannelId();
    if (chosen) {
      const exact = channels.find((ch) => ch.id === chosen);
      if (exact) return exact;
    }
    return channels.find((ch) => ch.active) ?? channels[0];
  });

  const filteredMessages = createMemo(() => {
    const ch = selectedChannel();
    if (!ch) return [];
    const q = feedFilter().trim().toLowerCase();
    if (!q) return ch.messages;
    return ch.messages.filter(
      (m) =>
        m.text.toLowerCase().includes(q) ||
        (m.sender?.toLowerCase().includes(q) ?? false),
    );
  });

  createEffect(() => {
    const server = props.chat;
    if (!dirty()) {
      setDraftMessage(server.message);
      setDraftInterval(server.interval_s);
      setDraftOpenKey(server.open_key);
      setDraftCloseAfter(server.close_after_send);
    }
  });

  const clampedInterval = () => {
    const raw = Number(draftInterval());
    if (!Number.isFinite(raw)) return 120;
    return Math.min(MAX_INTERVAL_S, Math.max(MIN_INTERVAL_S, Math.round(raw)));
  };

  const trimmedMessage = () => draftMessage().replace(/[\r\n\t]+/g, " ").trim();
  const charCount = () => trimmedMessage().length;
  const canSend = () =>
    props.connected && !props.busy && charCount() > 0 && charCount() <= MAX_CHAT_LEN;

  const handleSendNow = () => {
    if (!canSend()) return;
    const msg = trimmedMessage();
    setDirty(false);
    props.onSendNow({
      message: msg,
      open_key: draftOpenKey(),
      close_after_send: draftCloseAfter(),
    });
  };

  const handleToggleAuto = () => {
    if (!props.connected || props.busy) return;
    if (props.chat.enabled) {
      setDirty(false);
      props.onUpdateConfig({ enabled: false });
      return;
    }
    if (charCount() === 0 || charCount() > MAX_CHAT_LEN) return;
    setDirty(false);
    props.onUpdateConfig({
      enabled: true,
      message: trimmedMessage(),
      interval_s: clampedInterval(),
      open_key: draftOpenKey(),
      close_after_send: draftCloseAfter(),
    });
  };

  const handleSaveConfig = () => {
    if (!props.connected || props.busy) return;
    if (props.chat.enabled && (charCount() === 0 || charCount() > MAX_CHAT_LEN)) return;
    setDirty(false);
    props.onUpdateConfig({
      message: trimmedMessage(),
      interval_s: clampedInterval(),
      open_key: draftOpenKey(),
      close_after_send: draftCloseAfter(),
    });
  };

  const applyPrefix = (prefix: string) => {
    const cur = draftMessage().trimStart();
    const stripped = cur.replace(/^\/\S+\s*/, "");
    setDraftMessage(`${prefix}${stripped}`);
    setDirty(true);
  };

  const replyToSender = (sender: string) => {
    const cur = draftMessage().trimStart();
    const stripped = cur.replace(/^\/w\s+\S+\s*/i, "");
    setDraftMessage(`/w ${sender} ${stripped}`);
    setDirty(true);
  };

  const formatLastSent = () => {
    const ms = props.chat.last_sent_ms;
    if (!ms) return null;
    try {
      return new Date(ms).toLocaleTimeString([], {
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
      });
    } catch {
      return null;
    }
  };

  return (
    <div
      id="panel-chat"
      role="tabpanel"
      aria-labelledby="tab-chat"
      class="flex flex-col gap-3"
      data-testid="tab-panel-chat"
    >
      {/* Header & Live Status */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 class="text-xs font-semibold text-[var(--wf-ink)]">Авточат Warframe</h2>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              Отправка сообщений и периодическая рассылка в активную вкладку игрового чата
            </p>
          </div>
          <span
            class="wf-mono inline-flex items-center rounded-full px-2 py-0.5 text-[10px] font-medium"
            classList={{
              "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]": props.chat.enabled,
              "bg-white/[0.08] text-[var(--wf-muted)]": !props.chat.enabled,
            }}
          >
            {props.chat.enabled ? "АВТО" : "ВЫКЛ"}
          </span>
        </div>

        <div class="wf-well rounded-md px-2.5 py-2">
          <div
            data-testid="chat-status"
            class="truncate text-xs font-medium text-[var(--wf-ink)]"
          >
            {props.chat.status}
          </div>
          <div class="wf-mono mt-0.5 text-[10px] text-[var(--wf-subtle)]">
            отправлено {props.chat.sent_count}
            <Show when={props.chat.enabled && props.chat.next_send_in_s !== null}>
              {` · следующая через ${props.chat.next_send_in_s}с`}
            </Show>
            <Show when={formatLastSent()}>{(ts) => ` · последнее ${ts()}`}</Show>
          </div>
          <Show when={props.chat.last_error}>
            {(err) => (
              <div
                data-testid="chat-error"
                class="mt-1 text-[10px] text-[#fda4af]"
              >
                {err()}
              </div>
            )}
          </Show>
        </div>

        {/* Message Composer */}
        <div class="space-y-1.5">
          <div class="flex flex-wrap items-center justify-between gap-1.5">
            <label for="chat-message-input" class="text-[11px] font-medium text-[var(--wf-ink)]">
              Текст сообщения
            </label>
            <div class="flex flex-wrap items-center gap-1">
              <For each={SLASH_PREFIXES}>
                {(item) => (
                  <button
                    type="button"
                    title={item.title}
                    disabled={!props.connected}
                    onClick={() => applyPrefix(item.cmd)}
                    class="wf-btn wf-mono px-1.5 py-0.5 text-[10px]"
                  >
                    {item.cmd.trim()}
                  </button>
                )}
              </For>
              <span
                class="wf-mono ml-1 text-[10px]"
                classList={{
                  "text-[#fda4af]": charCount() > MAX_CHAT_LEN,
                  "text-[var(--wf-subtle)]": charCount() <= MAX_CHAT_LEN,
                }}
              >
                {charCount()}/{MAX_CHAT_LEN}
              </span>
            </div>
          </div>

          <textarea
            id="chat-message-input"
            data-testid="chat-message-input"
            rows={3}
            maxLength={MAX_CHAT_LEN + 20}
            disabled={!props.connected}
            placeholder="Например: Продам [Прайм] 40пл или /w Ник Привет!"
            value={draftMessage()}
            onInput={(e) => {
              setDraftMessage(e.currentTarget.value);
              setDirty(true);
            }}
            class="w-full resize-y rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2.5 py-2 text-xs text-[var(--wf-ink)] placeholder:text-[var(--wf-subtle)] focus:border-[var(--wf-accent-border)] focus:outline-none disabled:opacity-50"
          />
        </div>

        {/* Action Buttons */}
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="chat-send-now-btn"
            disabled={!canSend()}
            onClick={handleSendNow}
            class="wf-btn wf-btn-accent px-3 py-1.5 text-xs font-medium disabled:cursor-not-allowed disabled:opacity-45"
          >
            Отправить сейчас
          </button>

          <button
            type="button"
            data-testid="chat-auto-toggle-btn"
            disabled={!props.connected || props.busy || (!props.chat.enabled && !canSend())}
            aria-pressed={props.chat.enabled}
            onClick={handleToggleAuto}
            class="wf-btn px-3 py-1.5 text-xs font-medium disabled:cursor-not-allowed disabled:opacity-45"
            classList={{
              "wf-btn-ok": props.chat.enabled,
            }}
          >
            {props.chat.enabled ? "Остановить автоотправку" : "Запустить автоотправку"}
          </button>

          <Show when={dirty()}>
            <button
              type="button"
              data-testid="chat-save-btn"
              disabled={!props.connected || props.busy}
              onClick={handleSaveConfig}
              class="wf-btn px-2.5 py-1.5 text-xs"
            >
              Применить
            </button>
          </Show>
        </div>
      </section>

      {/* Timing & Input Settings */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5">
        <h3 class="text-xs font-semibold text-[var(--wf-ink)]">Настройки отправки</h3>

        <div class="grid gap-3 sm:grid-cols-2">
          <div class="space-y-1.5">
            <label for="chat-interval-input" class="block text-[11px] text-[var(--wf-muted)]">
              Интервал повтора (сек)
            </label>
            <div class="flex items-center gap-1.5">
              <input
                id="chat-interval-input"
                data-testid="chat-interval-input"
                type="number"
                min={MIN_INTERVAL_S}
                max={MAX_INTERVAL_S}
                disabled={!props.connected}
                value={draftInterval()}
                onInput={(e) => {
                  const next = Number.parseInt(e.currentTarget.value, 10);
                  if (Number.isFinite(next)) {
                    setDraftInterval(next);
                    setDirty(true);
                  }
                }}
                class="wf-mono w-20 rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2 py-1 text-xs text-[var(--wf-ink)] outline-none"
              />
              <div class="flex flex-wrap gap-1">
                <For each={INTERVAL_PRESETS}>
                  {(sec) => (
                    <button
                      type="button"
                      disabled={!props.connected}
                      onClick={() => {
                        setDraftInterval(sec);
                        setDirty(true);
                      }}
                      class="wf-btn wf-mono px-1.5 py-1 text-[10px]"
                      classList={{ "wf-btn-accent": draftInterval() === sec }}
                    >
                      {sec}с
                    </button>
                  )}
                </For>
              </div>
            </div>
          </div>

          <div class="space-y-1.5">
            <label for="chat-open-key-select" class="block text-[11px] text-[var(--wf-muted)]">
              Клавиша открытия чата
            </label>
            <select
              id="chat-open-key-select"
              data-testid="chat-open-key-select"
              disabled={!props.connected}
              value={draftOpenKey()}
              onChange={(e) => {
                setDraftOpenKey(e.currentTarget.value);
                setDirty(true);
              }}
              class="w-full rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2 py-1 text-xs text-[var(--wf-ink)] outline-none"
            >
              <For each={OPEN_KEY_OPTIONS}>
                {(opt) => <option value={opt.id}>{opt.label}</option>}
              </For>
            </select>
          </div>
        </div>

        <label class="flex cursor-pointer items-center gap-2 text-[11px] text-[var(--wf-ink)]">
          <input
            type="checkbox"
            data-testid="chat-close-after-checkbox"
            disabled={!props.connected}
            checked={draftCloseAfter()}
            onChange={(e) => {
              setDraftCloseAfter(e.currentTarget.checked);
              setDirty(true);
            }}
            class="accent-[var(--wf-accent)]"
          />
          <span>Закрывать чат после отправки (Esc), чтобы не блокировать управление</span>
        </label>

        <p class="text-[11px] leading-relaxed text-[var(--wf-muted)]">
          Ввод выполняется через аппаратный Unicode SendInput (работает при любой раскладке).
          Кнопка «Отправить сейчас» сама переводит фокус на Warframe; автоотправка работает только
          когда окно игры в фокусе. Для Торговли/Рекрутинга используйте интервал от 120с.
        </p>
      </section>

      {/* Live In-Game Chat Feed (Read-Only Lua VM) */}
      <section class="wf-surface-card rounded-lg p-3 space-y-2.5" data-testid="chat-feed-section">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 class="text-xs font-semibold text-[var(--wf-ink)]">Игровой чат (Lua VM)</h3>
            <p class="mt-0.5 text-[11px] text-[var(--wf-muted)]">
              <Show
                when={activeInGameChannel()}
                fallback="Прямое read-only чтение вкладок и сообщений из ChatRedux.lua"
              >
                {(ch) => `Активная вкладка в игре: ${ch().name}`}
              </Show>
            </p>
          </div>
          <div class="flex items-center gap-1.5">
            <span
              data-testid="chat-feed-conn"
              class="wf-mono inline-flex items-center rounded-full px-2 py-0.5 text-[10px] font-medium"
              classList={{
                "bg-[var(--wf-ok-soft)] text-[var(--wf-ok)]": props.feed.connected,
                "bg-white/[0.08] text-[var(--wf-muted)]": !props.feed.connected,
              }}
            >
              {props.feed.connected ? "IRC ON" : "IRC OFF"}
            </span>
            <button
              type="button"
              data-testid="chat-feed-refresh-btn"
              disabled={!props.connected}
              onClick={() => props.onRefreshFeed()}
              class="wf-btn px-2 py-1 text-[11px]"
              title="Обновить сообщения из памяти игры"
            >
              <RefreshIcon class="h-3 w-3" />
              Обновить
            </button>
          </div>
        </div>

        <Show when={props.feed.error}>
          {(err) => (
            <div class="rounded-md border border-[var(--wf-err-border)] bg-[var(--wf-err-soft)] px-2.5 py-1.5 text-[11px] text-[#fda4af]">
              {err()}
            </div>
          )}
        </Show>

        <Show
          when={props.feed.channels.length > 0}
          fallback={
            <div class="wf-well rounded-md px-2.5 py-3 text-center text-[11px] text-[var(--wf-subtle)]">
              {props.feed.attached
                ? "Открытые вкладки чата не найдены"
                : "Ожидание подключения к процессу Warframe..."}
            </div>
          }
        >
          {/* Channel Tabs */}
          <div class="flex flex-wrap items-center gap-1" role="tablist" aria-label="Вкладки чата">
            <For each={props.feed.channels}>
              {(ch) => {
                const isSelected = () => selectedChannel()?.id === ch.id;
                return (
                  <button
                    type="button"
                    role="tab"
                    aria-selected={isSelected()}
                    data-testid={`chat-channel-btn-${ch.id}`}
                    onClick={() => setSelectedChannelId(ch.id)}
                    class="wf-btn px-2 py-1 text-[11px]"
                    classList={{
                      "wf-btn-accent": isSelected(),
                    }}
                  >
                    <Show when={ch.active}>
                      <span
                        title="Активная вкладка в игре"
                        class="h-1.5 w-1.5 rounded-full bg-[var(--wf-ok)]"
                      />
                    </Show>
                    <span class="max-w-[140px] truncate">{ch.name}</span>
                    <Show when={ch.messages.length > 0}>
                      <span class="wf-mono text-[10px] text-[var(--wf-subtle)]">
                        {ch.messages.length}
                      </span>
                    </Show>
                  </button>
                );
              }}
            </For>
          </div>

          {/* Search Filter */}
          <input
            type="text"
            data-testid="chat-feed-filter"
            placeholder="Фильтр по тексту или нику..."
            value={feedFilter()}
            onInput={(e) => setFeedFilter(e.currentTarget.value)}
            class="w-full rounded-md border border-[var(--wf-border)] bg-[var(--wf-workspace)] px-2.5 py-1.5 text-xs text-[var(--wf-ink)] placeholder:text-[var(--wf-subtle)] focus:border-[var(--wf-accent-border)] focus:outline-none"
          />

          {/* Message List */}
          <div
            data-testid="chat-feed-messages"
            class="wf-well max-h-72 space-y-1 overflow-y-auto rounded-md p-2 text-[11px]"
          >
            <Show
              when={filteredMessages().length > 0}
              fallback={
                <div class="py-4 text-center text-[var(--wf-subtle)]">
                  {feedFilter().trim() ? "Совпадений не найдено" : "В этой вкладке пока нет сообщений"}
                </div>
              }
            >
              <For each={filteredMessages()}>
                {(msg) => (
                  <div class="flex items-baseline gap-1.5 leading-snug break-words">
                    <Show when={msg.timestamp}>
                      <span class="wf-mono shrink-0 text-[10px] text-[var(--wf-subtle)]">
                        {msg.timestamp}
                      </span>
                    </Show>
                    <Show
                      when={msg.sender}
                      fallback={<span class="text-[var(--wf-muted)] italic">{msg.text}</span>}
                    >
                      {(who) => (
                        <span class="min-w-0">
                          <button
                            type="button"
                            title={`Ответить /w ${who()}`}
                            onClick={() => replyToSender(who())}
                            class="mr-1 font-semibold hover:underline"
                            classList={{
                              "text-[var(--wf-ok)]": msg.message_type === 12 || msg.message_type === 13,
                              "text-[var(--wf-accent-text)]":
                                msg.message_type !== 12 && msg.message_type !== 13,
                            }}
                          >
                            {who()}:
                          </button>
                          <span class="text-[var(--wf-ink)]">{msg.text}</span>
                        </span>
                      )}
                    </Show>
                  </div>
                )}
              </For>
            </Show>
          </div>
        </Show>
      </section>
    </div>
  );
};

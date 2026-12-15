import type { Component } from "solid-js";

interface IconProps {
  class?: string;
}

const DEFAULT_ICON_CLASS = "h-3.5 w-3.5 shrink-0";

export const PlayIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <polygon points="4.5,3 13,8 4.5,13" fill="currentColor" stroke="none" />
  </svg>
);

export const PauseIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <rect x="4" y="3" width="2.8" height="10" rx="0.8" fill="currentColor" stroke="none" />
    <rect x="9.2" y="3" width="2.8" height="10" rx="0.8" fill="currentColor" stroke="none" />
  </svg>
);

export const CrosshairIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <circle cx="8" cy="8" r="4.5" />
    <path d="M8 1.5v2.2M8 12.3v2.2M1.5 8h2.2M12.3 8h2.2" />
  </svg>
);

export const FlameIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="M8.5 2.2c.6 2.1 3 3.2 3 6.2a3.5 3.5 0 1 1-7 0c0-1.5.7-2.7 1.7-3.6.1 1 .7 1.6 1.5 1.8-.3-1.4-.1-3.1.8-4.4Z" />
  </svg>
);

export const CompassIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <circle cx="8" cy="8" r="6" />
    <polygon points="10.4,5.6 8.9,8.9 5.6,10.4 7.1,7.1" />
  </svg>
);

export const ZapIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <polygon points="8.8,1.8 3.6,8.8 7.8,8.8 7.2,14.2 12.4,7.2 8.2,7.2" />
  </svg>
);

export const ShieldIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="M8 2 13 4v4c0 3-2.1 5.1-5 6-2.9-.9-5-3-5-6V4l5-2Z" />
  </svg>
);

export const RadarIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <circle cx="8" cy="8" r="6" />
    <circle cx="8" cy="8" r="2.7" />
    <path d="M8 8 12.2 3.8" />
  </svg>
);

export const SlidersIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="M2.5 4h11M2.5 8h11M2.5 12h11" />
    <circle cx="5.5" cy="4" r="1.4" fill="var(--wf-surface)" />
    <circle cx="10.5" cy="8" r="1.4" fill="var(--wf-surface)" />
    <circle cx="6.5" cy="12" r="1.4" fill="var(--wf-surface)" />
  </svg>
);

export const SearchIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <circle cx="7" cy="7" r="4.5" />
    <path d="m10.5 10.5 3 3" />
  </svg>
);

export const RefreshIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="M13 8a5 5 0 1 1-1.4-3.5" />
    <path d="M13 2.8v2.6h-2.6" />
  </svg>
);

export const StopIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <rect x="3.5" y="3.5" width="9" height="9" rx="1.5" fill="currentColor" stroke="none" />
  </svg>
);

export const CloseIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="m4 4 8 8M12 4l-8 8" />
  </svg>
);

export const RadioIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <circle cx="8" cy="8" r="2" fill="currentColor" stroke="none" />
    <path d="M4.8 11.2a4.5 4.5 0 0 1 0-6.4M11.2 4.8a4.5 4.5 0 0 1 0 6.4" />
  </svg>
);

export const PanelLeftCloseIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="M6 2.5v11" />
    <path d="M10.5 6.2 8.7 8l1.8 1.8" />
  </svg>
);

export const PanelLeftOpenIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="M6 2.5v11" />
    <path d="M8.7 6.2 10.5 8l-1.8 1.8" />
  </svg>
);

export const SparkIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.6"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="M8 1.8 9.7 6.3 14.2 8 9.7 9.7 8 14.2 6.3 9.7 1.8 8 6.3 6.3Z" />
  </svg>
);

export const CardsIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <rect x="4.5" y="2.2" width="8.5" height="11.2" rx="1.6" />
    <path d="M3 4.8v7.6A1.6 1.6 0 0 0 4.6 14h5.4" />
    <path d="M8.75 6.2 10 7.8 8.75 9.4 7.5 7.8Z" fill="currentColor" stroke="none" />
  </svg>
);

export const TerminalIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="m4.8 6.3 2.2 1.8-2.2 1.8M8.4 9.9h2.8" />
  </svg>
);

export const MarketIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="M2.2 12.5h11.6" />
    <path d="M3.2 10.2 6.2 7l2.5 2 4.1-4.8" />
    <path d="M10.2 4.2h2.6v2.6" />
  </svg>
);

export const ChatIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <path d="M2.5 3.5A1.5 1.5 0 0 1 4 2h8a1.5 1.5 0 0 1 1.5 1.5v6A1.5 1.5 0 0 1 12 11H6.2L3 13.5V11h-.5A1.5 1.5 0 0 1 2.5 9.5v-6Z" />
    <path d="M5.5 5.5h5M5.5 8h3.5" />
  </svg>
);

export const KeyboardIcon: Component<IconProps> = (props) => (
  <svg
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
    class={props.class ?? DEFAULT_ICON_CLASS}
  >
    <rect x="1.5" y="3.5" width="13" height="9" rx="1.8" />
    <path d="M4.2 6.5h.01M6.7 6.5h.01M9.3 6.5h.01M11.8 6.5h.01M5 9.5h6" />
  </svg>
);

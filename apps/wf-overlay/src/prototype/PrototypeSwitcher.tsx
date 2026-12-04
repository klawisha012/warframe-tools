// THROWAWAY PROTOTYPE — floating variant switcher (dev-only, never ships in prod).
import { onCleanup, onMount, type Component } from "solid-js";

export interface PrototypeVariantOption {
  key: string;
  name: string;
}

export interface PrototypeSwitcherProps {
  variants: readonly PrototypeVariantOption[];
  current: string;
  onChange: (key: string) => void;
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

export const PrototypeSwitcher: Component<PrototypeSwitcherProps> = (props) => {
  const currentIndex = () => {
    const idx = props.variants.findIndex((v) => v.key === props.current);
    return idx >= 0 ? idx : 0;
  };

  const currentOption = () => props.variants[currentIndex()] ?? props.variants[0];

  const step = (delta: number) => {
    const len = props.variants.length;
    if (len === 0) return;
    const nextIdx = (currentIndex() + delta + len) % len;
    props.onChange(props.variants[nextIdx].key);
  };

  onMount(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isEditableTarget(event.target)) return;
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        step(-1);
      } else if (event.key === "ArrowRight") {
        event.preventDefault();
        step(1);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    onCleanup(() => window.removeEventListener("keydown", onKeyDown));
  });

  return (
    <div
      data-testid="prototype-switcher"
      class="fixed bottom-4 left-1/2 z-50 flex -translate-x-1/2 items-center gap-2 rounded-full border border-neutral-300 bg-white px-2.5 py-1.5 text-xs font-medium text-neutral-950 shadow-2xl"
    >
      <button
        type="button"
        aria-label="Предыдущий вариант"
        onClick={() => step(-1)}
        class="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full bg-neutral-100 text-neutral-900 hover:bg-neutral-200"
      >
        ←
      </button>
      <span class="px-1.5 whitespace-nowrap">
        <strong class="font-semibold">{currentOption().key}</strong>
        <span class="mx-1 text-neutral-400">·</span>
        <span>{currentOption().name}</span>
      </span>
      <button
        type="button"
        aria-label="Следующий вариант"
        onClick={() => step(1)}
        class="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full bg-neutral-100 text-neutral-900 hover:bg-neutral-200"
      >
        →
      </button>
    </div>
  );
};

import { type KeyboardEvent, type KeyboardEventHandler, useCallback } from "react";

const NESTED_INTERACTIVE_SELECTOR = [
  "button",
  "a[href]",
  "input",
  "select",
  "textarea",
  "summary",
  "[role='button']",
  "[role='link']",
  "[role='checkbox']",
  "[role='switch']",
  "[role='slider']",
  "[role='menuitem']",
  "[tabindex]:not([tabindex='-1'])",
].join(", ");

export interface KeyboardActivateOptions<E extends HTMLElement = HTMLElement> {
  disabled?: boolean;
  /** Ignore key events originating from nested interactive descendants (default: true). */
  ignoreNestedInteractive?: boolean;
  /** Optional secondary handler invoked on Shift+Enter. */
  onShiftEnter?: (event: KeyboardEvent<E>) => void;
}

/**
 * Returns true when an event target is a nested interactive element inside
 * `currentTarget` (distinct from `currentTarget` itself).
 */
export function isNestedInteractiveTarget(target: EventTarget | null, currentTarget: EventTarget | null): boolean {
  if (!target || target === currentTarget) return false;
  const el = target as { closest?: (selector: string) => unknown };
  if (typeof el.closest !== "function") return false;
  const match = el.closest(NESTED_INTERACTIVE_SELECTOR);
  return Boolean(match && match !== currentTarget);
}

export interface KeyboardEventLike {
  key: string;
  shiftKey?: boolean;
  altKey?: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
  target: EventTarget | null;
  currentTarget: EventTarget | null;
  preventDefault: () => void;
}

/**
 * Pure keyboard activation handler implementing WCAG 2.2 G90 / G202 / SCR29.
 * Activates on Enter and Space, prevents Space from scrolling the page,
 * and skips bubbled key events from nested interactive controls.
 */
export function handleKeyboardActivate<E extends KeyboardEventLike>(
  event: E,
  onActivate?: (event: E) => void,
  options?: {
    disabled?: boolean;
    ignoreNestedInteractive?: boolean;
    onShiftEnter?: (event: E) => void;
  },
): boolean {
  if (options?.disabled || !onActivate) return false;
  if (event.altKey || event.ctrlKey || event.metaKey) return false;
  if (options?.ignoreNestedInteractive !== false && isNestedInteractiveTarget(event.target, event.currentTarget)) {
    return false;
  }

  if (event.key === "Enter") {
    event.preventDefault();
    if (event.shiftKey && options?.onShiftEnter) {
      options.onShiftEnter(event);
    } else {
      onActivate(event);
    }
    return true;
  }

  if (event.key === " " || event.key === "Spacebar") {
    event.preventDefault();
    onActivate(event);
    return true;
  }

  return false;
}

/**
 * Shared React hook for keyboard activation via Enter and Space.
 */
export function useKeyboardActivate<E extends HTMLElement = HTMLElement>(
  onActivate?: (event: KeyboardEvent<E>) => void,
  options?: KeyboardActivateOptions<E>,
): KeyboardEventHandler<E> {
  const disabled = options?.disabled;
  const ignoreNestedInteractive = options?.ignoreNestedInteractive ?? true;
  const onShiftEnter = options?.onShiftEnter;

  return useCallback(
    (event: KeyboardEvent<E>) => {
      handleKeyboardActivate(event, onActivate, {
        disabled,
        ignoreNestedInteractive,
        onShiftEnter,
      });
    },
    [onActivate, disabled, ignoreNestedInteractive, onShiftEnter],
  );
}

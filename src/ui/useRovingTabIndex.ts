// Roving tabIndex helper shared by Tabs, RadioGroup, and other composite
// widgets implementing the WAI-ARIA keyboard navigation pattern.

import { useCallback, useRef, type KeyboardEvent } from "react";

export type RovingOrientation = "horizontal" | "vertical" | "both";

/** Computes the next index for a roving-tabIndex navigation key, or null if unhandled. */
export function nextRovingIndex(
  currentIndex: number,
  count: number,
  key: string,
  orientation: RovingOrientation = "horizontal",
  loop = true,
): number | null {
  if (count <= 0) return null;
  const clamped = currentIndex >= 0 && currentIndex < count ? currentIndex : 0;

  const isNext =
    (orientation === "horizontal" && key === "ArrowRight") ||
    (orientation === "vertical" && key === "ArrowDown") ||
    (orientation === "both" && (key === "ArrowRight" || key === "ArrowDown"));

  const isPrev =
    (orientation === "horizontal" && key === "ArrowLeft") ||
    (orientation === "vertical" && key === "ArrowUp") ||
    (orientation === "both" && (key === "ArrowLeft" || key === "ArrowUp"));

  if (isNext) {
    if (clamped + 1 < count) return clamped + 1;
    return loop ? 0 : count - 1;
  }
  if (isPrev) {
    if (clamped - 1 >= 0) return clamped - 1;
    return loop ? count - 1 : 0;
  }
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return null;
}

export interface UseRovingTabIndexOptions {
  count: number;
  activeIndex: number;
  orientation?: RovingOrientation;
  loop?: boolean;
  onSelect: (index: number) => void;
}

export interface RovingItemProps {
  ref: (el: HTMLElement | null) => void;
  tabIndex: number;
  onKeyDown: (e: KeyboardEvent<HTMLElement>) => void;
}

/**
 * Manages roving tabIndex and arrow/Home/End keyboard navigation across a
 * composite widget's items. When `activeIndex` is out of range (e.g. -1 when
 * no option is selected), index 0 remains tabbable so keyboard users can enter
 * the widget.
 */
export function useRovingTabIndex({
  count,
  activeIndex,
  orientation = "horizontal",
  loop = true,
  onSelect,
}: UseRovingTabIndexOptions) {
  const refs = useRef<Array<HTMLElement | null>>([]);
  const tabbableIndex = activeIndex >= 0 && activeIndex < count ? activeIndex : 0;

  const focusItem = useCallback((index: number) => {
    refs.current[index]?.focus();
  }, []);

  const getItemProps = useCallback(
    (index: number): RovingItemProps => ({
      ref: (el) => {
        refs.current[index] = el;
      },
      tabIndex: index === tabbableIndex ? 0 : -1,
      onKeyDown: (e) => {
        const next = nextRovingIndex(index, count, e.key, orientation, loop);
        if (next === null) return;
        e.preventDefault();
        onSelect(next);
        refs.current[next]?.focus();
      },
    }),
    [count, loop, onSelect, orientation, tabbableIndex],
  );

  return { tabbableIndex, focusItem, getItemProps };
}

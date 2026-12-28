// Pure helpers for Planner keyboard shortcuts (physical e.code so RU/EN
// layouts behave identically) and responsive drawer/view breakpoint rules.

import type { ViewKind } from "./dates";

/** Below this width, an open Mentor drawer auto-collapses and header tightens. */
export const MENTOR_COLLAPSE_WIDTH = 1200;

/** Below this width, the left sidebar becomes an overlay drawer and week falls back to 4day. */
export const NARROW_LAYOUT_WIDTH = 960;

export type PlannerShortcutAction =
  { type: "today" } | { type: "view"; view: ViewKind } | { type: "step"; dir: 1 | -1 } | { type: "create" };

const SHORTCUT_MAP: Record<string, PlannerShortcutAction> = {
  KeyT: { type: "today" },
  KeyD: { type: "view", view: "day" },
  KeyW: { type: "view", view: "week" },
  KeyM: { type: "view", view: "month" },
  KeyX: { type: "view", view: "4day" },
  KeyJ: { type: "step", dir: 1 },
  KeyN: { type: "step", dir: 1 },
  ArrowRight: { type: "step", dir: 1 },
  KeyK: { type: "step", dir: -1 },
  KeyP: { type: "step", dir: -1 },
  ArrowLeft: { type: "step", dir: -1 },
  KeyC: { type: "create" },
};

/** Maps a physical KeyboardEvent.code to its Planner action. */
export function plannerShortcutAction(code: string): PlannerShortcutAction | null {
  return SHORTCUT_MAP[code] ?? null;
}

/**
 * Determines whether Mentor should start open on launch.
 * Defaults to closed when no saved preference exists, and never starts open
 * below the 1200px breakpoint.
 */
export function initialMentorOpen(savedValue: string | null, viewportWidth: number): boolean {
  return savedValue === "1" && viewportWidth >= MENTOR_COLLAPSE_WIDTH;
}

export interface NarrowTransitionResult {
  nextView: ViewKind | null;
  autoFourDay: boolean;
}

/**
 * Computes view fallback when transitioning across the 960px breakpoint.
 * Never overrides a user's manual view selection.
 */
export function viewForNarrowTransition(
  isNarrow: boolean,
  currentView: ViewKind,
  wasAutoFourDay: boolean,
): NarrowTransitionResult {
  if (isNarrow) {
    if (currentView === "week") {
      return { nextView: "4day", autoFourDay: true };
    }
    return { nextView: null, autoFourDay: false };
  }
  if (wasAutoFourDay && currentView === "4day") {
    return { nextView: "week", autoFourDay: false };
  }
  return { nextView: null, autoFourDay: false };
}

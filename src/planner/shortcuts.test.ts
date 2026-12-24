import { afterEach, beforeEach, describe, expect, it } from "vitest";
import {
  MENTOR_COLLAPSE_WIDTH,
  NARROW_LAYOUT_WIDTH,
  initialMentorOpen,
  plannerShortcutAction,
  viewForNarrowTransition,
} from "./shortcuts";
import { usePlanner } from "../store/planner";

describe("plannerShortcutAction", () => {
  it("maps physical e.code values identically regardless of keyboard layout", () => {
    expect(plannerShortcutAction("KeyT")).toEqual({ type: "today" });
    expect(plannerShortcutAction("KeyD")).toEqual({ type: "view", view: "day" });
    expect(plannerShortcutAction("KeyW")).toEqual({ type: "view", view: "week" });
    expect(plannerShortcutAction("KeyM")).toEqual({ type: "view", view: "month" });
    expect(plannerShortcutAction("KeyX")).toEqual({ type: "view", view: "4day" });
    expect(plannerShortcutAction("KeyJ")).toEqual({ type: "step", dir: 1 });
    expect(plannerShortcutAction("KeyN")).toEqual({ type: "step", dir: 1 });
    expect(plannerShortcutAction("ArrowRight")).toEqual({ type: "step", dir: 1 });
    expect(plannerShortcutAction("KeyK")).toEqual({ type: "step", dir: -1 });
    expect(plannerShortcutAction("KeyP")).toEqual({ type: "step", dir: -1 });
    expect(plannerShortcutAction("ArrowLeft")).toEqual({ type: "step", dir: -1 });
    expect(plannerShortcutAction("KeyC")).toEqual({ type: "create" });
  });

  it("ignores unmapped physical keys", () => {
    expect(plannerShortcutAction("KeyA")).toBeNull();
    expect(plannerShortcutAction("Space")).toBeNull();
    expect(plannerShortcutAction("Escape")).toBeNull();
  });
});

describe("initialMentorOpen", () => {
  it("defaults to closed when no saved preference exists", () => {
    expect(initialMentorOpen(null, 1440)).toBe(false);
    expect(initialMentorOpen("", 1440)).toBe(false);
    expect(initialMentorOpen("0", 1440)).toBe(false);
  });

  it("opens on desktop when explicitly saved as open, but stays closed below 1200px", () => {
    expect(initialMentorOpen("1", MENTOR_COLLAPSE_WIDTH)).toBe(true);
    expect(initialMentorOpen("1", 1440)).toBe(true);
    expect(initialMentorOpen("1", MENTOR_COLLAPSE_WIDTH - 1)).toBe(false);
    expect(initialMentorOpen("1", NARROW_LAYOUT_WIDTH - 1)).toBe(false);
  });
});

describe("viewForNarrowTransition", () => {
  it("switches week to 4day when entering narrow mode", () => {
    expect(viewForNarrowTransition(true, "week", false)).toEqual({ nextView: "4day", autoFourDay: true });
  });

  it("keeps day, month, and 4day unchanged when entering narrow mode", () => {
    expect(viewForNarrowTransition(true, "day", false)).toEqual({ nextView: null, autoFourDay: false });
    expect(viewForNarrowTransition(true, "month", false)).toEqual({ nextView: null, autoFourDay: false });
    expect(viewForNarrowTransition(true, "4day", false)).toEqual({ nextView: null, autoFourDay: false });
  });

  it("restores week on widening only when 4day was set automatically", () => {
    expect(viewForNarrowTransition(false, "4day", true)).toEqual({ nextView: "week", autoFourDay: false });
    expect(viewForNarrowTransition(false, "4day", false)).toEqual({ nextView: null, autoFourDay: false });
    expect(viewForNarrowTransition(false, "day", true)).toEqual({ nextView: null, autoFourDay: false });
    expect(viewForNarrowTransition(false, "week", true)).toEqual({ nextView: null, autoFourDay: false });
  });
});

describe("usePlanner.setView persistence", () => {
  const store = new Map<string, string>();
  const origLocalStorage = globalThis.localStorage;

  beforeEach(() => {
    store.clear();
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => {
          store.set(k, v);
        },
        removeItem: (k: string) => {
          store.delete(k);
        },
        clear: () => store.clear(),
      },
    });
    usePlanner.setState({ view: "week" });
  });

  afterEach(() => {
    Object.defineProperty(globalThis, "localStorage", {
      configurable: true,
      value: origLocalStorage,
    });
  });

  it("does not overwrite jarvis.planner.view when persist is false", () => {
    localStorage.setItem("jarvis.planner.view", JSON.stringify("week"));
    usePlanner.getState().setView("4day", { persist: false });
    expect(usePlanner.getState().view).toBe("4day");
    expect(localStorage.getItem("jarvis.planner.view")).toBe(JSON.stringify("week"));
  });

  it("persists jarvis.planner.view by default for manual view selections", () => {
    usePlanner.getState().setView("day");
    expect(usePlanner.getState().view).toBe("day");
    expect(localStorage.getItem("jarvis.planner.view")).toBe(JSON.stringify("day"));
  });
});

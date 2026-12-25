import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createCompanionDriver,
  hasImmediateCompanionWork,
  nextDelayedWakeAt,
  readCachedBubbleSize,
  type BubbleDimensions,
} from "./companionLoop";
import { attachInteractiveObservers } from "./OverlayApp";

function createFakeRafEnv() {
  const frames = new Map<number, FrameRequestCallback>();
  let nextFrameId = 0;
  let rafCalls = 0;

  const env = {
    requestAnimationFrame: (cb: FrameRequestCallback) => {
      rafCalls++;
      const id = ++nextFrameId;
      frames.set(id, cb);
      return id;
    },
    cancelAnimationFrame: (id: number) => {
      frames.delete(id);
    },
    setTimeout: (cb: () => void, ms: number) => Number(globalThis.setTimeout(cb, ms)),
    clearTimeout: (id: number) => globalThis.clearTimeout(id),
  };

  const stepFrame = () => {
    for (const [id, cb] of [...frames]) {
      frames.delete(id);
      cb(performance.now());
    }
  };

  return {
    env,
    frames,
    stepFrame,
    getRafCalls: () => rafCalls,
  };
}

describe("companion on-demand loop", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("schedules 0 rAF frames when idle and after flying home", () => {
    vi.useFakeTimers();
    const { env, frames, stepFrame, getRafCalls } = createFakeRafEnv();
    const progress = new Map<string, number>();

    // Idle startup: no cursor, not visible, no marks, no bubbles.
    const idleStart = hasImmediateCompanionWork({
      cursorVisible: false,
      visible: false,
      phaseKind: "idle",
      hasRenderedBubble: false,
      marks: [],
      progress,
      bubbles: [],
      now: 1000,
    });
    expect(idleStart).toBe(false);
    expect(nextDelayedWakeAt([], progress, [], 1000)).toBeNull();

    // Active flight -> returns home after 3 frames -> stops scheduling rAF.
    let remainingActiveFrames = 3;
    let visible = true;
    const driver = createCompanionDriver(() => {
      remainingActiveFrames--;
      if (remainingActiveFrames <= 0) {
        visible = false;
        // Post-flight hide: do not reschedule rAF when nothing delayed remains.
        const dueAt = nextDelayedWakeAt([], progress, [], Date.now());
        if (dueAt !== null) driver.scheduleWake(dueAt - Date.now());
        return;
      }
      driver.requestFrame();
    }, env);

    expect(getRafCalls()).toBe(0);
    driver.requestFrame();
    expect(getRafCalls()).toBe(1);

    stepFrame();
    stepFrame();
    stepFrame();

    expect(visible).toBe(false);
    expect(frames.size).toBe(0);
    expect(getRafCalls()).toBe(3);

    // Advancing 1 second of idle time produces 0 additional rAF calls (was 60/sec).
    vi.advanceTimersByTime(1000);
    expect(frames.size).toBe(0);
    expect(getRafCalls()).toBe(3);

    driver.dispose();
  });

  it("wakes on delayed marks and bubbles via a single setTimeout and clears on cleanup", () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    const { env, frames, stepFrame, getRafCalls } = createFakeRafEnv();
    const progress = new Map<string, number>();
    const marks = [
      { key: "m-done", startAt: 500 },
      { key: "m-later", startAt: 2600 },
    ];
    progress.set("m-done", 1);
    const bubbles = [{ showAt: 1600 }];

    expect(
      hasImmediateCompanionWork({
        cursorVisible: false,
        visible: false,
        phaseKind: "idle",
        hasRenderedBubble: false,
        marks,
        progress,
        bubbles,
        now: 1000,
      }),
    ).toBe(false);

    const earliest = nextDelayedWakeAt(marks, progress, bubbles, 1000);
    expect(earliest).toBe(1600);

    const onFrame = vi.fn();
    const driver = createCompanionDriver(onFrame, env);
    driver.scheduleWake(earliest! - 1000);

    // Before due time: 0 rAF calls.
    vi.advanceTimersByTime(599);
    expect(getRafCalls()).toBe(0);
    expect(onFrame).not.toHaveBeenCalled();

    // At due time (600ms): wakes with 1 rAF.
    vi.advanceTimersByTime(1);
    expect(getRafCalls()).toBe(1);
    expect(frames.size).toBe(1);
    stepFrame();
    expect(onFrame).toHaveBeenCalledTimes(1);

    // Schedule another wake for the later mark and dispose before it fires.
    const nextDue = nextDelayedWakeAt(marks, progress, [], 1600);
    expect(nextDue).toBe(2600);
    driver.scheduleWake(nextDue! - 1600);
    driver.dispose();

    vi.advanceTimersByTime(5000);
    expect(getRafCalls()).toBe(1);
    expect(onFrame).toHaveBeenCalledTimes(1);
  });

  it("treats cursor becoming visible as immediate work even if cursor.state is unchanged", () => {
    const progress = new Map<string, number>();
    expect(
      hasImmediateCompanionWork({
        cursorVisible: false,
        visible: false,
        phaseKind: "idle",
        hasRenderedBubble: false,
        marks: [],
        progress,
        bubbles: [],
        now: 1000,
      }),
    ).toBe(false);

    expect(
      hasImmediateCompanionWork({
        cursorVisible: true,
        visible: false,
        phaseKind: "idle",
        hasRenderedBubble: false,
        marks: [],
        progress,
        bubbles: [],
        now: 1000,
      }),
    ).toBe(true);
  });

  it("reads cached bubble dimensions without per-frame reflows and falls back once when unmeasured", () => {
    let widthReads = 0;
    let heightReads = 0;
    const fakeBubble = {
      get offsetWidth() {
        widthReads++;
        return 240;
      },
      get offsetHeight() {
        heightReads++;
        return 64;
      },
    };

    // Case 1: Cache already populated by ResizeObserver -> 0 layout reads across 60 frames.
    const populatedCache: { current: BubbleDimensions } = { current: { w: 220, h: 52 } };
    for (let i = 0; i < 60; i++) {
      expect(readCachedBubbleSize(fakeBubble, populatedCache)).toEqual({ w: 220, h: 52 });
    }
    expect(widthReads).toBe(0);
    expect(heightReads).toBe(0);

    // Case 2: Cache starts at zero (e.g. ResizeObserver unavailable or late) -> 1 fallback read, then cached.
    const emptyCache: { current: BubbleDimensions } = { current: { w: 0, h: 0 } };
    for (let i = 0; i < 60; i++) {
      expect(readCachedBubbleSize(fakeBubble, emptyCache)).toEqual({ w: 240, h: 64 });
    }
    expect(widthReads).toBe(1);
    expect(heightReads).toBe(1);
  });
});

describe("overlay MutationObserver isolation", () => {
  it("observes only the interactive container and ignores Companion mutations", () => {
    const rootNode = { id: "ov-root" } as unknown as Element;
    const interactiveNode = { id: "ov-interactive" } as unknown as Node;
    const companionNode = { id: "ov-companion" } as unknown as Node;

    let observedMoTarget: Node | null = null;
    let moCallback: (() => void) | null = null;
    let observedRoTarget: Element | null = null;
    const moDisconnect = vi.fn();
    const roDisconnect = vi.fn();
    const reportInteractiveRects = vi.fn();

    const detach = attachInteractiveObservers(rootNode, interactiveNode, reportInteractiveRects, {
      createMutationObserver: (cb) => {
        moCallback = cb;
        return {
          observe: (target) => {
            observedMoTarget = target;
          },
          disconnect: moDisconnect,
        };
      },
      createResizeObserver: () => ({
        observe: (target) => {
          observedRoTarget = target;
        },
        disconnect: roDisconnect,
      }),
    });

    expect(observedMoTarget).toBe(interactiveNode);
    expect(observedMoTarget).not.toBe(rootNode);
    expect(observedRoTarget).toBe(rootNode);

    // Simulate 60 frames of style mutations on the sibling Companion node.
    const emitStyleMutation = (target: Node) => {
      if (target === observedMoTarget) moCallback?.();
    };
    for (let i = 0; i < 60; i++) {
      emitStyleMutation(companionNode);
    }
    expect(reportInteractiveRects).toHaveBeenCalledTimes(0);

    // Mutations inside the interactive container (e.g. dragging a card) still trigger hit-test updates.
    emitStyleMutation(interactiveNode);
    expect(reportInteractiveRects).toHaveBeenCalledTimes(1);

    detach();
    expect(moDisconnect).toHaveBeenCalledTimes(1);
    expect(roDisconnect).toHaveBeenCalledTimes(1);
  });
});

export interface ScheduledMark {
  key: string;
  startAt: number;
}

export interface ScheduledBubble {
  showAt: number;
}

export interface CompanionWorkState {
  cursorVisible: boolean;
  visible: boolean;
  phaseKind: string;
  hasRenderedBubble: boolean;
  marks: readonly ScheduledMark[];
  progress: ReadonlyMap<string, number>;
  bubbles: readonly ScheduledBubble[];
  now: number;
}

export interface BubbleDimensions {
  w: number;
  h: number;
}

export interface CompanionDriverEnv {
  requestAnimationFrame: (cb: FrameRequestCallback) => number;
  cancelAnimationFrame: (id: number) => void;
  setTimeout: (cb: () => void, ms: number) => number;
  clearTimeout: (id: number) => void;
}

export interface CompanionDriver {
  requestFrame: () => void;
  scheduleWake: (delayMs: number) => void;
  dispose: () => void;
}

/**
 * Returns the earliest future timestamp (`> now`) when a delayed undrawn mark
 * or delayed bubble becomes due, or `null` if no delayed items remain.
 */
export function nextDelayedWakeAt(
  marks: readonly ScheduledMark[],
  progress: ReadonlyMap<string, number>,
  bubbles: readonly ScheduledBubble[],
  now: number,
): number | null {
  let earliest: number | null = null;
  for (const m of marks) {
    if ((progress.get(m.key) ?? 0) < 1 && m.startAt > now) {
      if (earliest === null || m.startAt < earliest) earliest = m.startAt;
    }
  }
  for (const b of bubbles) {
    if (b.showAt > now) {
      if (earliest === null || b.showAt < earliest) earliest = b.showAt;
    }
  }
  return earliest;
}

/**
 * Returns true if the companion rAF loop needs to run immediately at `now`.
 */
export function hasImmediateCompanionWork(state: CompanionWorkState): boolean {
  if (state.cursorVisible || state.visible || state.phaseKind !== "idle" || state.hasRenderedBubble) {
    return true;
  }
  for (const m of state.marks) {
    if ((state.progress.get(m.key) ?? 0) < 1 && m.startAt <= state.now) return true;
  }
  for (const b of state.bubbles) {
    if (b.showAt <= state.now) return true;
  }
  return false;
}

/**
 * Manages an on-demand rAF loop with a single wake-up timeout for delayed items.
 */
export function createCompanionDriver(
  onFrame: () => void,
  env: CompanionDriverEnv = {
    requestAnimationFrame: (cb) => window.requestAnimationFrame(cb),
    cancelAnimationFrame: (id) => window.cancelAnimationFrame(id),
    setTimeout: (cb, ms) => window.setTimeout(cb, ms),
    clearTimeout: (id) => window.clearTimeout(id),
  },
): CompanionDriver {
  let rafId: number | null = null;
  let wakeTimerId: number | null = null;
  let disposed = false;

  const clearWake = () => {
    if (wakeTimerId !== null) {
      env.clearTimeout(wakeTimerId);
      wakeTimerId = null;
    }
  };

  const requestFrame = () => {
    if (disposed || rafId !== null) return;
    clearWake();
    rafId = env.requestAnimationFrame(() => {
      rafId = null;
      if (!disposed) onFrame();
    });
  };

  const scheduleWake = (delayMs: number) => {
    if (disposed || rafId !== null) return;
    clearWake();
    wakeTimerId = env.setTimeout(
      () => {
        wakeTimerId = null;
        requestFrame();
      },
      Math.max(0, Math.ceil(delayMs)),
    );
  };

  const dispose = () => {
    disposed = true;
    if (rafId !== null) {
      env.cancelAnimationFrame(rafId);
      rafId = null;
    }
    clearWake();
  };

  return { requestFrame, scheduleWake, dispose };
}

/**
 * Returns cached bubble dimensions without touching layout properties on every frame.
 * Falls back to a one-time offsetWidth/offsetHeight read when the cache is zero
 * (e.g. before ResizeObserver fires or when ResizeObserver is unavailable).
 */
export function readCachedBubbleSize(
  el: Pick<HTMLElement, "offsetWidth" | "offsetHeight">,
  cache: { current: BubbleDimensions },
): BubbleDimensions {
  const current = cache.current;
  if (current.w > 0 || current.h > 0) return current;
  const measured = { w: el.offsetWidth, h: el.offsetHeight };
  cache.current = measured;
  return measured;
}

// Shared persistent ARIA live regions for WCAG 2.2 SC 4.1.3 (Status Messages).
// Mount <LiveAnnouncer /> once at the root of each window so polite (`role="status"`)
// and assertive (`role="alert"`) nodes stay in the DOM before any status text arrives.

import { useSyncExternalStore } from "react";

export type Politeness = "polite" | "assertive";

export interface LiveAnnouncerState {
  polite: string;
  assertive: string;
}

/** Auto-clear stale announcements after this many milliseconds so old messages
 *  do not linger in screen-reader virtual buffers. */
export const LIVE_ANNOUNCER_CLEAR_MS = 5000;

let state: LiveAnnouncerState = { polite: "", assertive: "" };
const listeners = new Set<() => void>();

const pendingFrame: Record<Politeness, number | ReturnType<typeof setTimeout> | null> = {
  polite: null,
  assertive: null,
};
const clearTimer: Record<Politeness, ReturnType<typeof setTimeout> | null> = {
  polite: null,
  assertive: null,
};

function emit() {
  for (const listener of listeners) {
    listener();
  }
}

function cancelPendingFrame(politeness: Politeness) {
  const handle = pendingFrame[politeness];
  if (handle === null) return;
  pendingFrame[politeness] = null;
  if (typeof cancelAnimationFrame === "function" && typeof handle === "number") {
    cancelAnimationFrame(handle);
  } else {
    clearTimeout(handle);
  }
}

function cancelClearTimer(politeness: Politeness) {
  const timer = clearTimer[politeness];
  if (timer === null) return;
  clearTimer[politeness] = null;
  clearTimeout(timer);
}

function scheduleNextFrame(politeness: Politeness, cb: () => void) {
  if (typeof requestAnimationFrame === "function") {
    pendingFrame[politeness] = requestAnimationFrame(() => {
      pendingFrame[politeness] = null;
      cb();
    });
  } else {
    pendingFrame[politeness] = setTimeout(() => {
      pendingFrame[politeness] = null;
      cb();
    }, 0);
  }
}

function setChannel(politeness: Politeness, text: string) {
  if (state[politeness] === text) return;
  state = { ...state, [politeness]: text };
  emit();
}

function scheduleAutoClear(politeness: Politeness, message: string) {
  cancelClearTimer(politeness);
  clearTimer[politeness] = setTimeout(() => {
    clearTimer[politeness] = null;
    if (state[politeness] === message) {
      setChannel(politeness, "");
    }
  }, LIVE_ANNOUNCER_CLEAR_MS);
}

/** Announce a status message to assistive technologies without moving focus. */
export function announce(rawMessage: string, politeness: Politeness = "polite"): void {
  const message = rawMessage.replace(/\s+/g, " ").trim();
  if (!message) return;

  cancelPendingFrame(politeness);
  cancelClearTimer(politeness);

  if (state[politeness] === message) {
    // Identical consecutive cue: clear immediately and re-insert on the next
    // animation frame so screen readers reliably announce the repetition.
    setChannel(politeness, "");
    scheduleNextFrame(politeness, () => {
      setChannel(politeness, message);
      scheduleAutoClear(politeness, message);
    });
    return;
  }

  setChannel(politeness, message);
  scheduleAutoClear(politeness, message);
}

/** Clear all active announcements and cancel pending timers/frames. */
export function clearAnnouncements(): void {
  cancelPendingFrame("polite");
  cancelPendingFrame("assertive");
  cancelClearTimer("polite");
  cancelClearTimer("assertive");
  if (state.polite !== "" || state.assertive !== "") {
    state = { polite: "", assertive: "" };
    emit();
  }
}

export function getLiveAnnouncerSnapshot(): LiveAnnouncerState {
  return state;
}

export function subscribeLiveAnnouncer(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

const API = { announce, clear: clearAnnouncements } as const;

export function useLiveAnnouncer(): typeof API {
  return API;
}

export function LiveAnnouncer() {
  const current = useSyncExternalStore(
    subscribeLiveAnnouncer,
    getLiveAnnouncerSnapshot,
    getLiveAnnouncerSnapshot,
  );

  return (
    <>
      <div
        className="sr-only"
        role="status"
        aria-live="polite"
        aria-atomic="true"
        data-live-announcer="polite"
      >
        {current.polite}
      </div>
      <div
        className="sr-only"
        role="alert"
        aria-live="assertive"
        aria-atomic="true"
        data-live-announcer="assertive"
      >
        {current.assertive}
      </div>
    </>
  );
}

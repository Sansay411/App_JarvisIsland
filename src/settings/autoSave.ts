// Serialized auto-save pipeline and external-event reconciliation for Settings.

export type SaveMode = "immediate" | "debounced";
export type AutoSaveState = "idle" | "pending" | "saving" | "saved" | "error";

export interface AutoSaveSnapshot {
  state: AutoSaveState;
  error: string | null;
}

export const AUTO_SAVE_DEBOUNCE_MS = 400;

interface AutoSaverOptions<T> {
  persist: (snapshot: T) => Promise<void>;
  debounceMs?: number;
  savedDisplayMs?: number;
  formatError?: (err: unknown) => string;
  onStatusChange?: (status: AutoSaveSnapshot) => void;
  onCommitted?: (snapshot: T) => void;
}

/**
 * Serializes settings persistence so rapid edits never commit out of order.
 * Discrete controls save immediately; free-text/numeric inputs debounce by 400 ms
 * and flush on blur or window close.
 */
export class SettingsAutoSaver<T> {
  private readonly persist: (snapshot: T) => Promise<void>;
  private readonly debounceMs: number;
  private readonly savedDisplayMs: number;
  private readonly formatError: (err: unknown) => string;
  private readonly onStatusChange?: (status: AutoSaveSnapshot) => void;
  private readonly onCommitted?: (snapshot: T) => void;

  private status: AutoSaveSnapshot = { state: "idle", error: null };
  private inFlight = false;
  private pending: T | null = null;
  private failed: T | null = null;
  private lastCommitted: T | null = null;
  private debounceTimer: ReturnType<typeof setTimeout> | null = null;
  private savedTimer: ReturnType<typeof setTimeout> | null = null;
  private flushWaiters: Array<(ok: boolean) => void> = [];
  private disposed = false;

  constructor(options: AutoSaverOptions<T>) {
    this.persist = options.persist;
    this.debounceMs = options.debounceMs ?? AUTO_SAVE_DEBOUNCE_MS;
    this.savedDisplayMs = options.savedDisplayMs ?? 2000;
    this.formatError = options.formatError ?? ((e) => (e instanceof Error ? e.message : String(e)));
    this.onStatusChange = options.onStatusChange;
    this.onCommitted = options.onCommitted;
  }

  getStatus(): AutoSaveSnapshot {
    return this.status;
  }

  getLastCommitted(): T | null {
    return this.lastCommitted;
  }

  hasPendingOrInFlight(): boolean {
    return this.inFlight || this.pending !== null || this.debounceTimer !== null;
  }

  isBusy(): boolean {
    return this.hasPendingOrInFlight() || this.status.state === "error";
  }

  markCommitted(snapshot: T): void {
    this.lastCommitted = structuredClone(snapshot);
  }

  /**
   * Patches any queued or failed snapshot (e.g. when a live-persisted toggle
   * like `agent.fullControl` changes while another field is debouncing).
   */
  patchPending(updater: (snapshot: T) => T): void {
    if (this.pending !== null) {
      this.pending = updater(structuredClone(this.pending));
    }
    if (this.failed !== null) {
      this.failed = updater(structuredClone(this.failed));
    }
    if (this.lastCommitted !== null) {
      this.lastCommitted = updater(structuredClone(this.lastCommitted));
    }
  }

  schedule(snapshot: T, mode: SaveMode = "immediate"): void {
    if (this.disposed) return;
    this.pending = structuredClone(snapshot);
    this.failed = null;
    this.clearSavedTimer();
    this.clearDebounceTimer();

    if (mode === "immediate") {
      if (!this.inFlight) {
        void this.pump();
      }
      return;
    }

    this.setStatus(this.inFlight ? "saving" : "pending", null);
    this.debounceTimer = setTimeout(() => {
      this.debounceTimer = null;
      if (!this.inFlight) {
        void this.pump();
      }
    }, this.debounceMs);
  }

  /** Cancels any debounce timer and waits until all pending/in-flight saves settle. */
  flush(): Promise<boolean> {
    if (this.disposed) return Promise.resolve(true);
    this.clearDebounceTimer();

    if (this.pending !== null && !this.inFlight) {
      void this.pump();
    }

    if (!this.inFlight && this.pending === null) {
      return Promise.resolve(this.status.state !== "error");
    }

    return new Promise<boolean>((resolve) => {
      this.flushWaiters.push(resolve);
    });
  }

  /** `flush` for a closing window: a save that hangs must not keep it open. */
  flushWithin(ms: number): Promise<boolean> {
    return new Promise((resolve) => {
      const timer = setTimeout(() => resolve(false), ms);
      void this.flush().then((ok) => {
        clearTimeout(timer);
        resolve(ok);
      });
    });
  }

  /** Retries the last failed save (or flushes any pending edit). */
  retry(): Promise<boolean> {
    if (this.disposed) return Promise.resolve(false);
    if (this.pending === null && this.failed !== null) {
      this.pending = structuredClone(this.failed);
      this.failed = null;
    }
    return this.flush();
  }

  dispose(): void {
    this.disposed = true;
    this.clearDebounceTimer();
    this.clearSavedTimer();
    this.resolveFlushWaiters(true);
  }

  private async pump(): Promise<void> {
    if (this.inFlight || this.disposed) return;
    if (this.pending === null) {
      this.resolveFlushWaiters(this.status.state !== "error");
      return;
    }

    this.inFlight = true;
    try {
      while (!this.disposed && this.pending !== null && this.debounceTimer === null) {
        const snapshot = this.pending;
        this.pending = null;
        this.failed = null;
        this.clearSavedTimer();
        this.setStatus("saving", null);

        try {
          await this.persist(snapshot);
          if (this.disposed) return;
          this.lastCommitted = structuredClone(snapshot);
          this.onCommitted?.(snapshot);
        } catch (err) {
          if (this.disposed) return;
          if (this.pending === null) {
            this.failed = snapshot;
            this.setStatus("error", this.formatError(err));
            this.inFlight = false;
            this.resolveFlushWaiters(false);
            return;
          }
          // A newer edit arrived while this failed save was in flight; continue loop to persist the newer edit.
        }
      }

      this.inFlight = false;
      if (this.disposed) return;

      if (this.pending !== null && this.debounceTimer !== null) {
        // A debounced edit arrived while the previous save was in flight; let its timer run.
        this.setStatus("pending", null);
        return;
      }

      this.setStatus("saved", null);
      this.resolveFlushWaiters(true);
      if (this.savedDisplayMs > 0) {
        this.savedTimer = setTimeout(() => {
          this.savedTimer = null;
          if (!this.disposed && this.status.state === "saved") {
            this.setStatus("idle", null);
          }
        }, this.savedDisplayMs);
      }
    } finally {
      this.inFlight = false;
    }
  }

  private setStatus(state: AutoSaveState, error: string | null): void {
    if (this.status.state === state && this.status.error === error) return;
    this.status = { state, error };
    this.onStatusChange?.(this.status);
  }

  private clearDebounceTimer(): void {
    if (this.debounceTimer !== null) {
      clearTimeout(this.debounceTimer);
      this.debounceTimer = null;
    }
  }

  private clearSavedTimer(): void {
    if (this.savedTimer !== null) {
      clearTimeout(this.savedTimer);
      this.savedTimer = null;
    }
  }

  private resolveFlushWaiters(ok: boolean): void {
    if (this.flushWaiters.length === 0) return;
    const waiters = this.flushWaiters.splice(0, this.flushWaiters.length);
    for (const resolve of waiters) resolve(ok);
  }
}

export interface ReconcileOptions {
  /** True when the auto-saver has a pending, debouncing, in-flight, or failed write. */
  hasLocalPending: boolean;
  /** True when a text/number/textarea input inside the settings page currently has focus. */
  hasFocusedInput: boolean;
}

/**
 * Reconciles an incoming backend `settings:changed` snapshot against the local draft.
 * Self-triggered save echoes never clobber active typing in focused inputs or
 * pending local edits, while genuine external updates (voice commands, Telegram/Google
 * bindings) still merge into clean top-level sections.
 */
export function reconcileExternalSettings<
  T extends {
    planner: { googleClientId: string };
    telegram: { chatId: number; botUsername: string };
    onboarding: unknown;
  },
>(
  prevCommitted: T | null,
  incoming: T,
  currentDraft: T | null,
  opts: ReconcileOptions,
): { nextDraft: T; changed: boolean } {
  if (!prevCommitted || !currentDraft) {
    return { nextDraft: structuredClone(incoming), changed: true };
  }

  const draftJson = JSON.stringify(currentDraft);
  const incomingJson = JSON.stringify(incoming);
  if (draftJson === incomingJson) {
    return { nextDraft: currentDraft, changed: false };
  }

  // If the draft is completely clean and no input is actively focused, adopt incoming directly.
  if (!opts.hasLocalPending && !opts.hasFocusedInput && JSON.stringify(prevCommitted) === draftJson) {
    return { nextDraft: structuredClone(incoming), changed: true };
  }

  // Merge only top-level sections that are clean locally AND actually changed externally.
  const next = structuredClone(currentDraft);
  const keys = Object.keys(incoming) as Array<keyof T>;
  for (const k of keys) {
    const prevSec = JSON.stringify(prevCommitted[k]);
    const curSec = JSON.stringify(currentDraft[k]);
    const incSec = JSON.stringify(incoming[k]);
    if (prevSec === curSec && incSec !== prevSec) {
      // If a text input is focused, avoid overwriting sections while a self-save is in progress.
      if (opts.hasFocusedInput && opts.hasLocalPending) continue;
      next[k] = structuredClone(incoming[k]);
    }
  }

  // Always keep backend-owned metadata synchronized.
  next.planner.googleClientId = incoming.planner.googleClientId;
  next.telegram.chatId = incoming.telegram.chatId;
  next.telegram.botUsername = incoming.telegram.botUsername;
  next.onboarding = structuredClone(incoming.onboarding);

  const changed = JSON.stringify(next) !== draftJson;
  return { nextDraft: changed ? next : currentDraft, changed };
}

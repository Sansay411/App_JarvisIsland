import { describe, expect, it, vi } from "vitest";
import capability from "../../src-tauri/capabilities/default.json";
import { SettingsAutoSaver } from "./autoSave";

const sources = import.meta.glob("../**/*.{ts,tsx}", { query: "?raw", import: "default", eager: true }) as Record<
  string,
  string
>;

describe("closing a window", () => {
  it("may destroy a window whose close is intercepted", () => {
    // Tauri finishes an `onCloseRequested` close with `destroy()`. Without the
    // permission the cross did nothing and Settings stayed open for good.
    const intercepts = Object.entries(sources).some(
      ([p, s]) => !p.includes(".test.") && s.includes("onCloseRequested"),
    );
    expect(intercepts).toBe(true);
    expect(capability.permissions).toContain("core:window:allow-destroy");
  });

  it("does not wait for a save that hangs", async () => {
    vi.useFakeTimers();
    try {
      const saver = new SettingsAutoSaver<{ a: number }>({ persist: () => new Promise(() => {}) });
      saver.schedule({ a: 1 });
      const done = saver.flushWithin(1500);
      await vi.advanceTimersByTimeAsync(1500);
      expect(await done).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("waits for a save that is on its way", async () => {
    const persist = vi.fn(async () => {});
    const saver = new SettingsAutoSaver<{ a: number }>({ persist, savedDisplayMs: 0 });
    saver.schedule({ a: 1 }, "debounced");
    expect(await saver.flushWithin(1500)).toBe(true);
    expect(persist).toHaveBeenCalledOnce();
  });
});

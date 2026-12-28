import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AUTO_SAVE_DEBOUNCE_MS, type AutoSaveSnapshot, reconcileExternalSettings, SettingsAutoSaver } from "./autoSave";

interface MockSettings {
  persona: { userName: string; humor: number };
  agent: { fullControl: boolean; learnSkills: boolean };
  shortcuts: { workspace: string };
  planner: { googleClientId: string; workStart: string };
  telegram: { chatId: number; botUsername: string; enabled: boolean };
  onboarding: { done: boolean };
}

function makeSettings(overrides: Partial<MockSettings> = {}): MockSettings {
  return {
    persona: { userName: "Алексей", humor: 65 },
    agent: { fullControl: true, learnSkills: true },
    shortcuts: { workspace: "Ctrl+Alt+J" },
    planner: { googleClientId: "", workStart: "09:00" },
    telegram: { chatId: 0, botUsername: "", enabled: false },
    onboarding: { done: true },
    ...overrides,
  };
}

describe("SettingsAutoSaver", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("persists discrete immediate changes without debounce delay", async () => {
    const saved: MockSettings[] = [];
    const statuses: AutoSaveSnapshot[] = [];
    const saver = new SettingsAutoSaver<MockSettings>({
      persist: async (s) => {
        saved.push(s);
      },
      onStatusChange: (st) => statuses.push(st),
    });

    const next = makeSettings({ agent: { fullControl: true, learnSkills: false } });
    saver.schedule(next, "immediate");
    await Promise.resolve();

    expect(saved).toHaveLength(1);
    expect(saved[0]?.agent.learnSkills).toBe(false);
    expect(statuses.map((s) => s.state)).toEqual(["saving", "saved"]);

    vi.advanceTimersByTime(2000);
    expect(saver.getStatus().state).toBe("idle");
    saver.dispose();
  });

  it("debounces text/number inputs by 400 ms and coalesces rapid keystrokes", async () => {
    const saved: MockSettings[] = [];
    const saver = new SettingsAutoSaver<MockSettings>({
      persist: async (s) => {
        saved.push(s);
      },
    });

    saver.schedule(makeSettings({ persona: { userName: "А", humor: 65 } }), "debounced");
    vi.advanceTimersByTime(200);
    saver.schedule(makeSettings({ persona: { userName: "Ал", humor: 65 } }), "debounced");
    vi.advanceTimersByTime(399);
    expect(saved).toHaveLength(0);

    vi.advanceTimersByTime(1);
    await Promise.resolve();
    expect(saved).toHaveLength(1);
    expect(saved[0]?.persona.userName).toBe("Ал");
    expect(AUTO_SAVE_DEBOUNCE_MS).toBe(400);
    saver.dispose();
  });

  it("flushes debounced writes immediately on blur or window close", async () => {
    const saved: MockSettings[] = [];
    const saver = new SettingsAutoSaver<MockSettings>({
      persist: async (s) => {
        saved.push(s);
      },
    });

    saver.schedule(makeSettings({ shortcuts: { workspace: "Ctrl+Shift+J" } }), "debounced");
    expect(saved).toHaveLength(0);

    const ok = await saver.flush();
    expect(ok).toBe(true);
    expect(saved).toHaveLength(1);
    expect(saved[0]?.shortcuts.workspace).toBe("Ctrl+Shift+J");
    saver.dispose();
  });

  it("serializes overlapping in-flight saves so edits never commit out of order", async () => {
    const started: string[] = [];
    const resolvers: Array<() => void> = [];
    const saver = new SettingsAutoSaver<MockSettings>({
      persist: (s) =>
        new Promise<void>((resolve) => {
          started.push(s.persona.userName);
          resolvers.push(resolve);
        }),
    });

    saver.schedule(makeSettings({ persona: { userName: "first", humor: 65 } }), "immediate");
    expect(started).toEqual(["first"]);

    // While "first" is in-flight, two rapid edits arrive; only the latest ("third") should run next.
    saver.schedule(makeSettings({ persona: { userName: "second", humor: 65 } }), "immediate");
    saver.schedule(makeSettings({ persona: { userName: "third", humor: 65 } }), "immediate");
    expect(started).toEqual(["first"]);

    const flushPromise = saver.flush();
    resolvers.shift()!();
    await Promise.resolve();
    expect(started).toEqual(["first", "third"]);

    resolvers.shift()!();
    expect(await flushPromise).toBe(true);
    expect(saver.getLastCommitted()?.persona.userName).toBe("third");
    saver.dispose();
  });

  it("surfaces error state on failure and retries cleanly while preserving the draft", async () => {
    let attempts = 0;
    const saver = new SettingsAutoSaver<MockSettings>({
      persist: async () => {
        attempts += 1;
        if (attempts === 1) throw new Error("Disk full");
      },
    });

    const edited = makeSettings({ persona: { userName: "Новое имя", humor: 80 } });
    saver.schedule(edited, "immediate");
    await Promise.resolve();
    await Promise.resolve();

    expect(saver.getStatus()).toEqual({ state: "error", error: "Disk full" });
    expect(saver.getLastCommitted()).toBeNull();

    const ok = await saver.retry();
    expect(ok).toBe(true);
    expect(saver.getStatus().state).toBe("saved");
    expect(saver.getLastCommitted()?.persona.userName).toBe("Новое имя");
    saver.dispose();
  });

  it("keeps live-toggled fields synchronized in pending debounced snapshots", async () => {
    const saved: MockSettings[] = [];
    const saver = new SettingsAutoSaver<MockSettings>({
      persist: async (s) => {
        saved.push(s);
      },
    });

    saver.schedule(
      makeSettings({ persona: { userName: "Typing", humor: 65 }, agent: { fullControl: true, learnSkills: true } }),
      "debounced",
    );
    // Autopilot is toggled live while typing is still debouncing.
    saver.patchPending((s) => ({ ...s, agent: { ...s.agent, fullControl: false } }));

    await saver.flush();
    expect(saved).toHaveLength(1);
    expect(saved[0]?.persona.userName).toBe("Typing");
    expect(saved[0]?.agent.fullControl).toBe(false);
    saver.dispose();
  });
});

describe("reconcileExternalSettings", () => {
  it("does not overwrite active typing in a focused input when a self-save echo arrives", () => {
    const prev = makeSettings({ persona: { userName: "А", humor: 65 } });
    const incomingEcho = makeSettings({ persona: { userName: "А", humor: 65 } });
    const currentDraft = makeSettings({ persona: { userName: "Алек", humor: 65 } });

    const { nextDraft, changed } = reconcileExternalSettings(prev, incomingEcho, currentDraft, {
      hasLocalPending: true,
      hasFocusedInput: true,
    });

    expect(changed).toBe(false);
    expect(nextDraft.persona.userName).toBe("Алек");
  });

  it("merges genuine external section updates while preserving dirty local sections", () => {
    const prev = makeSettings({
      persona: { userName: "Алексей", humor: 65 },
      telegram: { chatId: 0, botUsername: "", enabled: false },
    });
    const incoming = makeSettings({
      persona: { userName: "Алексей", humor: 65 },
      telegram: { chatId: 42, botUsername: "my_bot", enabled: true },
    });
    const currentDraft = makeSettings({
      persona: { userName: "Алексей Новое", humor: 65 },
      telegram: { chatId: 0, botUsername: "", enabled: false },
    });

    const { nextDraft, changed } = reconcileExternalSettings(prev, incoming, currentDraft, {
      hasLocalPending: false,
      hasFocusedInput: true,
    });

    expect(changed).toBe(true);
    expect(nextDraft.persona.userName).toBe("Алексей Новое");
    expect(nextDraft.telegram.chatId).toBe(42);
    expect(nextDraft.telegram.botUsername).toBe("my_bot");
    expect(nextDraft.telegram.enabled).toBe(true);
  });

  it("returns changed=false when incoming matches current draft to avoid cursor jumps", () => {
    const base = makeSettings();
    const { nextDraft, changed } = reconcileExternalSettings(base, structuredClone(base), base, {
      hasLocalPending: false,
      hasFocusedInput: true,
    });

    expect(changed).toBe(false);
    expect(nextDraft).toBe(base);
  });
});

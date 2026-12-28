import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

type Listener = (event: { payload: unknown }) => void;

describe("workspace-ipc workspaceTtsLevel", () => {
  const listeners = new Map<string, Listener>();

  beforeEach(() => {
    vi.resetModules();
    vi.clearAllMocks();
    listeners.clear();
    vi.mocked(invoke).mockResolvedValue(null);
    vi.mocked(listen).mockImplementation(async (eventName, cb) => {
      listeners.set(eventName, cb as Listener);
      return () => {};
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("updates workspaceTtsLevel on voice:level without notifying useWorkspaceTts subscribers", async () => {
    vi.stubGlobal("window", {
      __TAURI_INTERNALS__: {},
      setTimeout,
      clearTimeout,
      setInterval,
      clearInterval,
    });

    const { ensureWorkspaceFeeds, useWorkspaceTts, workspaceTtsLevel } = await import("./workspace-ipc");
    await ensureWorkspaceFeeds();

    const ttsState = listeners.get("tts:state");
    const voiceLevel = listeners.get("voice:level");
    expect(ttsState).toBeDefined();
    expect(voiceLevel).toBeDefined();

    // Start speaking via tts:state
    ttsState!({ payload: { speaking: true, text: "Привет", voice: "edge:ru-RU-DmitryNeural", latencyMs: 120 } });
    expect(useWorkspaceTts.getState().speaking).toBe(true);

    const storeSubscriber = vi.fn();
    const unsubStore = useWorkspaceTts.subscribe(storeSubscriber);

    const motionSubscriber = vi.fn();
    const unsubMotion = workspaceTtsLevel.on("change", motionSubscriber);

    // Emit 30 voice:level ticks (simulating 1 second at 30 Hz)
    for (let i = 1; i <= 30; i++) {
      voiceLevel!({ payload: { input: 0.05, output: i / 30 } });
    }

    expect(workspaceTtsLevel.get()).toBeCloseTo(1);
    expect(motionSubscriber).toHaveBeenCalledTimes(30);
    expect(storeSubscriber).not.toHaveBeenCalled();

    // tts:state reporting speaking: false resets workspaceTtsLevel to 0
    ttsState!({ payload: { speaking: false, text: "", voice: "edge:ru-RU-DmitryNeural", latencyMs: null } });
    expect(useWorkspaceTts.getState().speaking).toBe(false);
    expect(workspaceTtsLevel.get()).toBe(0);
    expect(storeSubscriber).toHaveBeenCalledTimes(1);

    // voice:level while not speaking is ignored
    voiceLevel!({ payload: { input: 0.1, output: 0.75 } });
    expect(workspaceTtsLevel.get()).toBe(0);

    unsubStore();
    unsubMotion();
  });

  it("resets workspaceTtsLevel to 0 when speak fails or stop runs", async () => {
    vi.stubGlobal("window", {
      __TAURI_INTERNALS__: {},
      setTimeout,
      clearTimeout,
      setInterval,
      clearInterval,
    });

    const { useWorkspaceTts, workspaceTtsLevel } = await import("./workspace-ipc");

    // Non-started outcome resets level
    workspaceTtsLevel.set(0.6);
    vi.mocked(invoke).mockResolvedValueOnce({ started: false, voice: "edge:ru-RU-DmitryNeural" });
    await useWorkspaceTts.getState().speak("Тест");
    expect(workspaceTtsLevel.get()).toBe(0);
    expect(useWorkspaceTts.getState().speaking).toBe(false);

    // Rejected invoke resets level and rethrows for fallback handling
    workspaceTtsLevel.set(0.7);
    vi.mocked(invoke).mockRejectedValueOnce(new Error("tts failed"));
    await expect(useWorkspaceTts.getState().speak("Тест")).rejects.toThrow("tts failed");
    expect(workspaceTtsLevel.get()).toBe(0);
    expect(useWorkspaceTts.getState().speaking).toBe(false);

    // stop() resets level
    workspaceTtsLevel.set(0.8);
    vi.mocked(invoke).mockResolvedValueOnce(undefined);
    await useWorkspaceTts.getState().stop();
    expect(workspaceTtsLevel.get()).toBe(0);
    expect(useWorkspaceTts.getState().speaking).toBe(false);
  });

  it("drives browser preview timer via workspaceTtsLevel without firing store subscribers", async () => {
    vi.useFakeTimers();
    vi.stubGlobal("window", {
      setTimeout: globalThis.setTimeout,
      clearTimeout: globalThis.clearTimeout,
      setInterval: globalThis.setInterval,
      clearInterval: globalThis.clearInterval,
    });

    const { useWorkspaceTts, workspaceTtsLevel } = await import("./workspace-ipc");
    await useWorkspaceTts.getState().speak("Проверка браузерного превью");
    expect(useWorkspaceTts.getState().speaking).toBe(true);
    expect(workspaceTtsLevel.get()).toBe(0.45);

    const storeSubscriber = vi.fn();
    const unsubStore = useWorkspaceTts.subscribe(storeSubscriber);

    vi.advanceTimersByTime(600);
    expect(storeSubscriber).not.toHaveBeenCalled();
    expect(workspaceTtsLevel.get()).toBeGreaterThan(0);

    // Stop clears timers and resets motion value
    await useWorkspaceTts.getState().stop();
    expect(workspaceTtsLevel.get()).toBe(0);
    expect(useWorkspaceTts.getState().speaking).toBe(false);
    expect(storeSubscriber).toHaveBeenCalledTimes(1);

    unsubStore();
  });
});

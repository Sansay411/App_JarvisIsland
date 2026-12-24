import { describe, expect, it } from "vitest";
import type { Settings } from "../settings/SettingsApp";
import {
  ONBOARDING_MAX_DISMISSALS,
  ONBOARDING_VERSION,
  STEP_LABELS,
  answersFromSettings,
  applyOnboardingToSettings,
  buildMemoryFacts,
  shouldAutoOpenOnboarding,
  type OnboardingAnswers,
} from "./onboarding";

function makeSettings(overrides: Partial<Settings> = {}): Settings {
  return {
    provider: { preset: "jarvis-cloud", baseUrl: "", model: "deepseek-flash", visionModel: "", temperature: 0.3 },
    voice: {
      enabled: true,
      engine: "local",
      ttsVoice: "",
      ttsRate: 1.1,
      autoSpeakReplies: false,
      wakeWord: false,
      realtimeUrl: "",
      model: "",
      voice: "",
      reuseLlmKey: true,
      inputDevice: "",
      outputDevice: "",
      duckMedia: true,
      cloudStt: true,
      circleToAsk: true,
      micGainMode: "auto",
      micGainDb: 0,
      noiseSuppression: "auto",
    },
    appearance: { skin: "amber" },
    persona: { userName: "", address: "ty", style: "witty", humor: 65 },
    shortcuts: { workspace: "Ctrl+Alt+J", voice: "Ctrl+Alt+K", clipboard: "Ctrl+Alt+V", area: "Ctrl+Alt+A" },
    privacy: { storeHistory: true, allowScreen: true, allowClipboardRead: false },
    clipboard: { enabled: true, maxItems: 100, keepDays: 7, skipSecrets: true, ignoredApps: [] },
    agent: { maxSteps: 24, confirmModerate: true, fullControl: false, virtualCursor: true, projectRoots: [], learnSkills: true, selfLearning: true },
    launchAtStartup: false,
    reduceMotion: false,
    updates: { autoCheck: true },
    planner: { workStart: "09:00", workEnd: "18:00", dayStartHour: 8, googleClientId: "", googleCalendarId: "primary", islandRemind: 10 },
    mentor: {
      guard: true,
      shortMinutes: 10,
      youtubeMinutes: 30,
      earn: true,
      strictFocus: true,
      speak: true,
      tracks: ["code", "english", "mind", "body", "projects"],
      learningWords: [],
      nightFrom: "",
      nightTo: "",
      ifThen: "",
    },
    telegram: { enabled: true, chatId: 0, botUsername: "", morning: "08:30", evening: "21:30", remindBefore: 10, agent: true },
    onboarding: { done: false, version: 0, dismissedCount: 0 },
    ...overrides,
  };
}

describe("onboarding flow structure", () => {
  it("defines exactly three steps and stops auto-opening after one dismissal", () => {
    expect(STEP_LABELS).toHaveLength(3);
    expect(STEP_LABELS.map((s) => s.step)).toEqual([0, 1, 2]);
    expect(ONBOARDING_MAX_DISMISSALS).toBe(1);
  });
});

describe("shouldAutoOpenOnboarding", () => {
  it("opens for a brand-new user with no name or memories", () => {
    expect(shouldAutoOpenOnboarding(makeSettings(), 0)).toBe(true);
  });

  it("skips when already completed", () => {
    const s = makeSettings({ onboarding: { done: true, version: 1, dismissedCount: 0 } });
    expect(shouldAutoOpenOnboarding(s, 0)).toBe(false);
  });

  it("stops auto-opening after a single dismissal", () => {
    expect(shouldAutoOpenOnboarding(makeSettings({ onboarding: { done: false, version: 0, dismissedCount: 0 } }), 0)).toBe(true);
    expect(shouldAutoOpenOnboarding(makeSettings({ onboarding: { done: false, version: 0, dismissedCount: 1 } }), 0)).toBe(false);
    expect(shouldAutoOpenOnboarding(makeSettings({ onboarding: { done: false, version: 0, dismissedCount: 3 } }), 0)).toBe(false);
  });

  it("treats existing persona name or memories as already onboarded", () => {
    expect(shouldAutoOpenOnboarding(makeSettings({ persona: { userName: "Мария", address: "vy", style: "warm", humor: 65 } }), 0)).toBe(false);
    expect(shouldAutoOpenOnboarding(makeSettings({ persona: { userName: "   ", address: "ty", style: "witty", humor: 65 } }), 0)).toBe(true);
    expect(shouldAutoOpenOnboarding(makeSettings(), 2)).toBe(false);
  });
});

describe("buildMemoryFacts", () => {
  it("never emits unconfirmed schedule, occupation, or goal memory facts", () => {
    const answers: OnboardingAnswers = {
      userName: "Алексей",
      address: "ty",
      style: "warm",
      inputDevice: "USB Mic",
      wakeWord: true,
    };
    expect(buildMemoryFacts(answers, new Set(), new Set([0, 1]))).toEqual([]);
    expect(buildMemoryFacts(answers, new Set([0]), new Set([1]))).toEqual([]);
  });
});

describe("applyOnboardingToSettings", () => {
  it("writes only visited, non-skipped sections and marks onboarding done", () => {
    const base = makeSettings();
    const answers: OnboardingAnswers = {
      ...answersFromSettings(base),
      userName: "  Анна ",
      address: "vy",
      style: "warm",
      inputDevice: "Shure MV7",
      wakeWord: true,
    };

    const updated = applyOnboardingToSettings(base, answers, new Set(), new Set([0, 1]));
    expect(updated.persona).toEqual({ userName: "Анна", address: "vy", style: "warm", humor: 65 });
    expect(updated.voice.inputDevice).toBe("Shure MV7");
    expect(updated.voice.wakeWord).toBe(true);
    expect(updated.mentor.tracks).toEqual(base.mentor.tracks);
    expect(updated.planner.workStart).toBe("09:00");
    expect(updated.planner.workEnd).toBe("18:00");
    expect(updated.onboarding).toEqual({ done: true, version: ONBOARDING_VERSION, dismissedCount: 0 });
  });

  it("writes zero persona fields when jumping directly to Step 2 without visiting Step 1", () => {
    const base = makeSettings({
      persona: { userName: "Исходное", address: "vy", style: "concise", humor: 65 },
    });
    const answers: OnboardingAnswers = {
      userName: "Новое имя",
      address: "ty",
      style: "warm",
      inputDevice: "Shure MV7",
      wakeWord: true,
    };

    // Only step 1 (Mic Check) was visited; step 0 (Name & Tone) was never visited.
    const updated = applyOnboardingToSettings(base, answers, new Set(), new Set([1]));
    expect(updated.persona).toEqual(base.persona);
    expect(updated.voice.inputDevice).toBe("Shure MV7");
    expect(updated.voice.wakeWord).toBe(true);
    expect(updated.onboarding.done).toBe(true);
  });

  it("does not overwrite sections that were visited and explicitly skipped", () => {
    const base = makeSettings();
    const answers: OnboardingAnswers = {
      userName: "Иван",
      address: "vy",
      style: "warm",
      inputDevice: "USB Mic",
      wakeWord: true,
    };

    const updated = applyOnboardingToSettings(base, answers, new Set([0, 1]), new Set([0, 1]));
    expect(updated.persona).toEqual(base.persona);
    expect(updated.voice.inputDevice).toBe("");
    expect(updated.voice.wakeWord).toBe(false);
    expect(updated.onboarding.done).toBe(true);
  });
});

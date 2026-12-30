import { describe, expect, it } from "vitest";
import type { ProviderPreset } from "../settings/ModelSection";
import {
  formatCountdown,
  formatLocalResetTime,
  pickQuickSwitchProvider,
  type QuotaSettingsSnapshot,
} from "./quotaLimit";

const PRESETS: ProviderPreset[] = [
  {
    id: "jarvis-cloud",
    label: "Jarvis Cloud — бесплатно, без ключа",
    baseUrl: "https://jarvis-cloud.credo-x5.workers.dev/v1",
    defaultModel: "deepseek-flash",
    needsKey: false,
    dashscope: false,
  },
  {
    id: "deepseek",
    label: "DeepSeek V4.1 Flash",
    baseUrl: "https://api.deepseek.com/v1",
    defaultModel: "deepseek-flash",
    needsKey: true,
    dashscope: false,
  },
  {
    id: "gemini",
    label: "Google Gemini — свой ключ AI Studio",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    defaultModel: "gemini-3.1-flash-lite",
    needsKey: true,
    dashscope: false,
  },
  {
    id: "ollama",
    label: "Ollama (локально)",
    baseUrl: "http://localhost:11434/v1",
    defaultModel: "",
    needsKey: false,
    dashscope: false,
  },
];

function baseSnapshot(overrides: Partial<QuotaSettingsSnapshot> = {}): QuotaSettingsSnapshot {
  return {
    settings: {
      provider: {
        mode: "cloud",
        preset: "jarvis-cloud",
        baseUrl: "",
        model: "deepseek-flash",
        visionModel: "",
        temperature: 0.3,
        fallbacks: [],
      },
    },
    presets: PRESETS,
    hasLlmKey: false,
    llmKeyOrigin: "",
    hasGeminiKey: false,
    ...overrides,
  };
}

describe("quotaLimit helpers", () => {
  it("formats countdown in Russian with hours, minutes, and seconds", () => {
    expect(formatCountdown(3665)).toBe("1 ч 1 мин 5 с");
    expect(formatCountdown(125)).toBe("2 мин 5 с");
    expect(formatCountdown(9)).toBe("9 с");
    expect(formatCountdown(0)).toBe("0 с");
  });

  it("formats local reset time for today and tomorrow", () => {
    const now = new Date(2026, 11, 24, 14, 0, 0).getTime();
    const sameDay = new Date(2026, 11, 24, 19, 30, 0).getTime();
    const tomorrow = new Date(2026, 11, 25, 3, 0, 0).getTime();
    expect(formatLocalResetTime(sameDay, now)).toMatch(/^в \d{2}:\d{2}$/);
    expect(formatLocalResetTime(tomorrow, now)).toMatch(/^завтра в \d{2}:\d{2}$/);
  });

  it("picks configured local fallback before falling back to saved keys", () => {
    const view = baseSnapshot({
      hasGeminiKey: true,
      settings: {
        provider: {
          mode: "cloud",
          preset: "jarvis-cloud",
          baseUrl: "",
          model: "deepseek-flash",
          visionModel: "",
          temperature: 0.3,
          fallbacks: [{ preset: "ollama", model: "qwen3.5:2b" }],
        },
      },
    });
    const option = pickQuickSwitchProvider(view);
    expect(option?.label).toBe("Ollama");
    expect(option?.nextSettings.provider).toMatchObject({ mode: "local", preset: "ollama", model: "qwen3.5:2b" });
  });

  it("offers a connected account: ChatGPT as the chosen backup, Claude with its key", () => {
    const account = { baseUrl: "", needsKey: false, dashscope: false };
    const presets = [
      ...PRESETS,
      { ...account, id: "chatgpt", label: "ChatGPT — своя подписка", defaultModel: "gpt-6.3-astra" },
      { ...account, id: "anthropic", label: "Claude — свой ключ", defaultModel: "claude-opus-5-6" },
    ];
    expect(pickQuickSwitchProvider(baseSnapshot({ presets }))).toBeNull();
    const claude = pickQuickSwitchProvider(baseSnapshot({ presets, hasAnthropicKey: true }));
    expect(claude?.label).toBe("Claude");
    expect(claude?.nextSettings.provider).toMatchObject({ mode: "own", preset: "anthropic", model: "claude-opus-5-6" });
    const view = baseSnapshot({ presets });
    view.settings.provider.fallbacks = [{ preset: "chatgpt", model: "" }];
    expect(pickQuickSwitchProvider(view)?.nextSettings.provider).toMatchObject({
      preset: "chatgpt",
      model: "gpt-6.3-astra",
    });
  });

  it("picks Gemini when a Gemini key is saved and no fallback is configured", () => {
    const option = pickQuickSwitchProvider(baseSnapshot({ hasGeminiKey: true }));
    expect(option?.label).toBe("Gemini");
    expect(option?.nextSettings.provider).toMatchObject({
      mode: "own",
      preset: "gemini",
      model: "gemini-3.1-flash-lite",
    });
  });

  it("picks a matching BYOK provider when an LLM key is saved for its origin", () => {
    const option = pickQuickSwitchProvider(baseSnapshot({ hasLlmKey: true, llmKeyOrigin: "https://api.deepseek.com" }));
    expect(option?.label).toBe("DeepSeek V4.1 Flash");
    expect(option?.nextSettings.provider).toMatchObject({ mode: "own", preset: "deepseek", model: "deepseek-flash" });
  });

  it("returns null when no backup or key is configured", () => {
    expect(pickQuickSwitchProvider(baseSnapshot())).toBeNull();
  });
});

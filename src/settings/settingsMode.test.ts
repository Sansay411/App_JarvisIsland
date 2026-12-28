import { describe, expect, it } from "vitest";
import { fallbackOptions, type ProviderPreset } from "./ModelSection";
import type { Settings } from "./SettingsApp";
import { chooseMode, isLoopbackEndpoint, presetsForMode, selectOfflineOllamaProvider } from "./settingsMode";

const presets = [
  { id: "jarvis-cloud", defaultModel: "deepseek-flash" },
  { id: "gemini", defaultModel: "gemini-3.1-flash-lite" },
  { id: "ollama", defaultModel: "" },
  { id: "lmstudio", defaultModel: "" },
  { id: "auto", defaultModel: "" },
];

const legacy: Pick<Settings, "provider" | "voice"> = {
  provider: {
    preset: "auto",
    baseUrl: "https://example.com",
    model: "old",
    visionModel: "old",
    temperature: 0.3,
    fallbacks: [{ preset: "jarvis-cloud", model: "deepseek-flash" }],
  },
  voice: {
    enabled: true,
    engine: "gemini-live",
    sttModel: "gigaam-v4",
    sttLanguage: "ru",
    ttsVoice: "edge:ru-RU-SvetlanaNeural",
    ttsRate: 1.2,
    autoSpeakReplies: false,
    wakeWord: true,
    inputDevice: "USB",
    outputDevice: "",
    duckMedia: false,
    circleToAsk: true,
    micGainMode: "manual",
    micGainDb: 8,
    noiseSuppression: "strong",
  },
};

describe("settings modes", () => {
  it("keeps the Ollama endpoint and screen model when selecting a ready chat model", () => {
    const provider = {
      ...legacy.provider,
      preset: "ollama",
      baseUrl: "http://127.0.0.1:21434/v1",
      visionModel: "llava:7b",
    };
    expect(selectOfflineOllamaProvider(provider, "jarvis-qwen3.5:2b")).toMatchObject({
      mode: "local",
      preset: "ollama",
      model: "jarvis-qwen3.5:2b",
      baseUrl: provider.baseUrl,
      visionModel: "llava:7b",
    });
    expect(selectOfflineOllamaProvider(legacy.provider, "jarvis-qwen3.5:2b")).toMatchObject({
      mode: "local",
      preset: "ollama",
      baseUrl: "",
      visionModel: "",
    });
  });

  it("falls back to the local Ollama preset address if the prior host is not loopback", () => {
    const provider = { ...legacy.provider, preset: "ollama", baseUrl: "http://MYPC:11434/v1", visionModel: "llava:7b" };
    expect(selectOfflineOllamaProvider(provider, "jarvis-qwen3.5:2b")).toMatchObject({
      mode: "local",
      preset: "ollama",
      model: "jarvis-qwen3.5:2b",
      baseUrl: "",
      visionModel: "",
    });
  });

  it("switches the text model and speech together without resetting hardware preferences", () => {
    const local = chooseMode(legacy, "local", presets);
    expect(local.provider).toMatchObject({
      mode: "local",
      preset: "ollama",
      baseUrl: "",
      model: "",
      visionModel: "",
      fallbacks: [],
    });
    expect(local.voice).toMatchObject({
      engine: "local",
      sttModel: "gigaam-v4",
      ttsVoice: "local:auto",
      wakeWord: true,
      inputDevice: "USB",
      micGainDb: 8,
    });
    expect(chooseMode(local, "local", presets)).toBe(local);
    const cloud = chooseMode(local, "cloud", presets);
    expect(cloud.provider).toMatchObject({ preset: "jarvis-cloud", model: "deepseek-flash" });
    expect(cloud.voice).toMatchObject({ ttsVoice: "edge:ru-RU-DmitryNeural" });
    const own = chooseMode(cloud, "own", presets);
    expect(own.provider).toMatchObject({ preset: "gemini", model: "gemini-3.1-flash-lite" });
    expect(own.voice).toMatchObject({ engine: "local", ttsVoice: "local:auto" });
  });

  it("does not offer conflicting providers and only accepts loopback model endpoints in local mode", () => {
    expect(presetsForMode(presets, "own").map((p) => p.id)).toEqual(["gemini"]);
    expect(presetsForMode(presets, "local").map((p) => p.id)).toEqual(["ollama", "lmstudio"]);
    expect(isLoopbackEndpoint("http://127.0.0.1:11434/v1")).toBe(true);
    expect(isLoopbackEndpoint("http://[::1]:1234/v1")).toBe(true);
    expect(isLoopbackEndpoint("https://localhost.example/v1")).toBe(false);
    expect(isLoopbackEndpoint("http://127.example.com/v1")).toBe(false);
    expect(isLoopbackEndpoint("file://localhost/v1")).toBe(false);
  });

  it("offers non-cloud backup presets in cloud mode and hides jarvis-cloud", () => {
    const fullPresets: ProviderPreset[] = [
      {
        id: "jarvis-cloud",
        label: "Jarvis Cloud",
        baseUrl: "https://jarvis-cloud.credo-x5.workers.dev/v1",
        defaultModel: "deepseek-flash",
        needsKey: false,
        dashscope: false,
      },
      {
        id: "deepseek",
        label: "DeepSeek",
        baseUrl: "https://api.deepseek.com/v1",
        defaultModel: "deepseek-flash",
        needsKey: true,
        dashscope: false,
      },
      {
        id: "gemini",
        label: "Gemini",
        baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
        defaultModel: "gemini-3.1-flash-lite",
        needsKey: true,
        dashscope: false,
      },
      {
        id: "auto",
        label: "Auto",
        baseUrl: "https://jarvis-cloud.credo-x5.workers.dev/v1",
        defaultModel: "deepseek-flash",
        needsKey: false,
        dashscope: false,
      },
      {
        id: "ollama",
        label: "Ollama",
        baseUrl: "http://localhost:11434/v1",
        defaultModel: "",
        needsKey: false,
        dashscope: false,
      },
      {
        id: "lmstudio",
        label: "LM Studio",
        baseUrl: "http://localhost:1234/v1",
        defaultModel: "",
        needsKey: false,
        dashscope: false,
      },
      { id: "custom", label: "Custom", baseUrl: "", defaultModel: "", needsKey: true, dashscope: false },
    ];
    const cloudProvider = {
      mode: "cloud" as const,
      preset: "jarvis-cloud",
      baseUrl: "",
      model: "deepseek-flash",
      visionModel: "",
      temperature: 0.3,
    };
    expect(fallbackOptions(cloudProvider, fullPresets).map((p) => p.id)).toEqual([
      "deepseek",
      "gemini",
      "ollama",
      "lmstudio",
    ]);
  });
});

import type { Settings } from "./SettingsApp";
import { LOCAL_AUTO_VOICE, ONLINE_VOICES } from "./voiceChoices";

export type AssistantMode = "cloud" | "own" | "local";

export const MODES = [
  { id: "cloud", label: "Jarvis Cloud" },
  { id: "own", label: "Свой аккаунт" },
  { id: "local", label: "На компьютере" },
] as const;

export const MODE_HINTS: Record<AssistantMode, string> = {
  cloud:
    "Модель через Jarvis Cloud по подписке, ключи не нужны. Речь распознаётся на компьютере, голос на выбор: онлайн или с компьютера.",
  own: "Своя подписка ChatGPT или свой API-ключ: Claude, Gemini, OpenAI и другие. Речь распознаётся на компьютере, голос на выбор: онлайн или с компьютера.",
  local:
    "Модель, распознавание и озвучка на этом компьютере. Скачивание, поиск, обновления и подключённые сервисы по-прежнему требуют сети.",
};

export function apiOrigin(value: string): string {
  try {
    return new URL(value.trim()).origin;
  } catch {
    return "";
  }
}

export function isLoopbackEndpoint(value: string): boolean {
  try {
    const url = new URL(value);
    return (
      /^(https?):$/.test(url.protocol) &&
      (url.hostname === "localhost" || url.hostname === "[::1]" || /^127(?:\.\d+){3}$/.test(url.hostname))
    );
  } catch {
    return false;
  }
}

type Preset = { id: string; defaultModel: string };

export function selectOfflineOllamaProvider(provider: Settings["provider"], model: string): Settings["provider"] {
  const keepServer = provider.preset === "ollama" && (!provider.baseUrl.trim() || isLoopbackEndpoint(provider.baseUrl));
  return {
    ...provider,
    mode: "local",
    preset: "ollama",
    baseUrl: keepServer ? provider.baseUrl : "",
    model,
    visionModel: keepServer ? provider.visionModel : "",
    fallbacks: [],
  };
}

export function presetsForMode<T extends Preset>(presets: readonly T[], mode?: AssistantMode): T[] {
  if (mode === "local") return presets.filter((p) => p.id === "ollama" || p.id === "lmstudio");
  if (mode === "own") return presets.filter((p) => !["auto", "jarvis-cloud", "ollama", "lmstudio"].includes(p.id));
  return [...presets];
}

export type AccountId = "chatgpt" | "antigravity" | "anthropic";

/** Switches the answers to a connected account; the voice stays as it is. */
export function pickAccount(
  provider: Settings["provider"],
  id: AccountId,
  presets: readonly Preset[],
): Settings["provider"] {
  return {
    ...provider,
    // Installs from before the modes keep their backup in Jarvis Cloud.
    ...(provider.mode ? { mode: "own" as const } : {}),
    preset: id,
    baseUrl: "",
    model: presets.find((p) => p.id === id)?.defaultModel ?? "",
    visionModel: "",
  };
}

export function chooseMode<T extends Pick<Settings, "provider" | "voice">>(
  current: T,
  mode: AssistantMode,
  presets: readonly Preset[],
): T {
  if (current.provider.mode === mode) return current;
  const preset = mode === "local" ? "ollama" : mode === "own" ? "gemini" : "jarvis-cloud";
  return {
    ...current,
    provider: {
      ...current.provider,
      mode,
      preset,
      baseUrl: "",
      model: presets.find((p) => p.id === preset)?.defaultModel ?? "",
      visionModel: "",
      fallbacks: [],
    },
    voice: {
      ...current.voice,
      engine: "local",
      ttsVoice: mode === "cloud" ? ONLINE_VOICES[0].id : LOCAL_AUTO_VOICE,
    },
  };
}

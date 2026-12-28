import type { Settings } from "./SettingsApp";

export type AssistantMode = "cloud" | "own" | "local";

export const MODES = [
  { id: "cloud", label: "Jarvis Cloud" },
  { id: "own", label: "Свои ключи" },
  { id: "local", label: "На компьютере" },
] as const;

export const MODE_HINTS: Record<AssistantMode, string> = {
  cloud:
    "Модель и помощь в распознавании через Jarvis Cloud. Озвучка через Microsoft Edge или на компьютере. Ключи не нужны.",
  own: "Модель по вашему ключу. Распознавание и озвучка по умолчанию на компьютере. Облачные голосовые службы подключаются отдельно.",
  local:
    "Модель, распознавание и озвучка на этом компьютере. Скачивание, поиск, обновления и подключённые сервисы по-прежнему требуют сети.",
};

export const LOCAL_AUTO_VOICE = "local:auto";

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
      cloudStt: mode === "cloud",
      ttsVoice: mode === "cloud" ? "edge:ru-RU-DmitryNeural" : LOCAL_AUTO_VOICE,
    },
  };
}

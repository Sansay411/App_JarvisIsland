// Pure helpers for the Workspace Jarvis Cloud quota-limit notice card:
// local reset time formatting, live countdown text, and one-click provider switch.

import type { FallbackModel, ProviderPreset } from "../settings/ModelSection";
import { apiOrigin } from "../settings/settingsMode";

export interface QuotaSettingsSnapshot {
  settings: {
    provider: {
      mode?: "cloud" | "own" | "local";
      preset: string;
      baseUrl: string;
      model: string;
      visionModel: string;
      temperature: number;
      fallbacks?: FallbackModel[];
    };
    [key: string]: unknown;
  };
  presets: ProviderPreset[];
  hasLlmKey?: boolean;
  llmKeyOrigin?: string;
  hasGeminiKey?: boolean;
  hasAnthropicKey?: boolean;
}

export interface QuickSwitchOption {
  label: string;
  nextSettings: QuotaSettingsSnapshot["settings"];
}

/** Format `resetAt` (epoch ms) in the user's local timezone (Russian). */
export function formatLocalResetTime(resetAt: number, now = Date.now()): string {
  const target = new Date(resetAt);
  const current = new Date(now);
  const hhmm = new Intl.DateTimeFormat("ru-RU", {
    hour: "2-digit",
    minute: "2-digit",
  }).format(target);

  const sameDay =
    target.getFullYear() === current.getFullYear() &&
    target.getMonth() === current.getMonth() &&
    target.getDate() === current.getDate();
  if (sameDay) return `в ${hhmm}`;

  const tomorrow = new Date(current.getFullYear(), current.getMonth(), current.getDate() + 1);
  const isTomorrow =
    target.getFullYear() === tomorrow.getFullYear() &&
    target.getMonth() === tomorrow.getMonth() &&
    target.getDate() === tomorrow.getDate();
  if (isTomorrow) return `завтра в ${hhmm}`;

  const date = new Intl.DateTimeFormat("ru-RU", {
    day: "numeric",
    month: "short",
  }).format(target);
  return `${date} в ${hhmm}`;
}

/** Format remaining seconds into a Russian relative countdown string. */
export function formatCountdown(secondsLeft: number): string {
  const total = Math.max(0, Math.floor(secondsLeft));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  if (hours > 0) return `${hours} ч ${minutes} мин ${seconds} с`;
  if (minutes > 0) return `${minutes} мин ${seconds} с`;
  return `${seconds} с`;
}

function shortPresetLabel(preset: ProviderPreset): string {
  return preset.label.split(/[—(]/)[0]?.trim() || preset.label;
}

function ownProvider(settings: QuotaSettingsSnapshot["settings"], preset: string, model: string) {
  return {
    ...settings,
    provider: { ...settings.provider, mode: "own" as const, preset, baseUrl: "", model, visionModel: "" },
  };
}

/**
 * Pick a ready-to-use non-cloud provider the user can switch to in one click
 * when Jarvis Cloud hits its daily cap.
 */
export function pickQuickSwitchProvider(view: QuotaSettingsSnapshot): QuickSwitchOption | null {
  const { settings, presets, hasGeminiKey, hasAnthropicKey, hasLlmKey, llmKeyOrigin } = view;
  const byId = (id: string) => presets.find((p) => p.id === id);

  // 1. Prefer an already-configured non-cloud fallback that can serve immediately.
  for (const fb of settings.provider.fallbacks ?? []) {
    if (!fb.preset || fb.preset === "jarvis-cloud" || fb.preset === "auto") continue;
    const preset = byId(fb.preset);
    if (!preset) continue;
    const model = fb.model.trim() || preset.defaultModel;
    if (!model) continue;

    if (preset.id === "ollama" || preset.id === "lmstudio") {
      return {
        label: shortPresetLabel(preset),
        nextSettings: {
          ...settings,
          provider: {
            ...settings.provider,
            mode: "local",
            preset: preset.id,
            baseUrl: "",
            model,
            visionModel: "",
            fallbacks: [],
          },
        },
      };
    }

    // An account is only a backup once the user has signed in to it.
    if (preset.id === "chatgpt" || preset.id === "antigravity" || (preset.id === "anthropic" && hasAnthropicKey)) {
      return { label: shortPresetLabel(preset), nextSettings: ownProvider(settings, preset.id, model) };
    }

    if (preset.id === "gemini" && hasGeminiKey) {
      return {
        label: "Gemini",
        nextSettings: {
          ...settings,
          provider: {
            ...settings.provider,
            mode: "own",
            preset: "gemini",
            baseUrl: "",
            model,
            visionModel: "",
          },
        },
      };
    }

    if (hasLlmKey && llmKeyOrigin && preset.baseUrl && apiOrigin(preset.baseUrl) === llmKeyOrigin) {
      return {
        label: shortPresetLabel(preset),
        nextSettings: {
          ...settings,
          provider: {
            ...settings.provider,
            mode: "own",
            preset: preset.id,
            baseUrl: "",
            model,
            visionModel: "",
          },
        },
      };
    }
  }

  // 2. Otherwise, if a Gemini key is already saved, offer switching to Gemini.
  if (hasGeminiKey) {
    const gemini = byId("gemini");
    return {
      label: "Gemini",
      nextSettings: {
        ...settings,
        provider: {
          ...settings.provider,
          mode: "own",
          preset: "gemini",
          baseUrl: "",
          model: gemini?.defaultModel || "gemini-helium",
          visionModel: "",
        },
      },
    };
  }

  const claude = byId("anthropic");
  if (hasAnthropicKey && claude) {
    return { label: "Claude", nextSettings: ownProvider(settings, claude.id, claude.defaultModel) };
  }

  // 3. Otherwise, if a BYOK LLM key is saved for a known preset with a default model, offer it.
  if (hasLlmKey && llmKeyOrigin) {
    const matched = presets.find(
      (p) =>
        p.id !== "jarvis-cloud" &&
        p.id !== "auto" &&
        p.id !== "ollama" &&
        p.id !== "lmstudio" &&
        p.baseUrl &&
        p.defaultModel &&
        apiOrigin(p.baseUrl) === llmKeyOrigin,
    );
    if (matched) {
      return {
        label: shortPresetLabel(matched),
        nextSettings: {
          ...settings,
          provider: {
            ...settings.provider,
            mode: "own",
            preset: matched.id,
            baseUrl: "",
            model: matched.defaultModel,
            visionModel: "",
          },
        },
      };
    }
  }

  return null;
}

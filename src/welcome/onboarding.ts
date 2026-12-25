// Pure logic for the condensed 3-step first-run «Знакомство» onboarding flow:
// trigger rules, step metadata, and applying answers to settings while
// respecting both visited and skipped steps.

import type { PersonaStyle, Settings } from "../settings/SettingsApp";

export const ONBOARDING_VERSION = 1;
export const ONBOARDING_MAX_DISMISSALS = 1;

export type OnboardingStep = 0 | 1 | 2;

export const STEP_LABELS: ReadonlyArray<{ step: OnboardingStep; label: string }> = [
  { step: 0, label: "1. Имя и тон" },
  { step: 1, label: "2. Микрофон" },
  { step: 2, label: "3. Первый запуск" },
];

export interface OnboardingSettings {
  done: boolean;
  version: number;
  dismissedCount: number;
}

export interface OnboardingAnswers {
  userName: string;
  address: "ty" | "vy";
  style: PersonaStyle;
  inputDevice: string;
  wakeWord: boolean;
}

export const STYLE_OPTIONS: ReadonlyArray<{
  id: "warm" | "witty" | "concise";
  label: string;
  hint: string;
}> = [
  { id: "warm", label: "Тепло", hint: "Живой и дружелюбный тон" },
  { id: "witty", label: "С юмором", hint: "Лёгкая ирония и остроумие" },
  { id: "concise", label: "Кратко", hint: "Чётко и только по делу" },
];

/** Whether the first-run «Знакомство» flow should auto-open on island start. */
export function shouldAutoOpenOnboarding(
  settings: Pick<Settings, "persona"> & { onboarding?: Partial<OnboardingSettings> },
  memoriesCount: number,
): boolean {
  const ob = settings.onboarding;
  if (ob?.done) return false;
  if ((ob?.dismissedCount ?? 0) >= ONBOARDING_MAX_DISMISSALS) return false;
  if ((settings.persona?.userName ?? "").trim().length > 0) return false;
  if (memoriesCount > 0) return false;
  return true;
}

/**
 * Build short Russian memory facts from visited, non-skipped onboarding steps.
 * The condensed 3-step flow defers occupation, goals, and schedule configuration
 * to Settings and Mentor flows, so onboarding writes no unconfirmed memory facts.
 */
export function buildMemoryFacts(
  _answers: OnboardingAnswers,
  _skippedSteps: ReadonlySet<number>,
  _visitedSteps: ReadonlySet<number> = new Set(),
): string[] {
  return [];
}

export interface SpeechModelInfo {
  id: string;
  kind: "stt" | "vad" | "tts";
  size?: number;
  installed: boolean;
}

export interface ApplyOnboardingOptions {
  /** Whether local speech models (STT + VAD) are installed. Defaults to true. */
  modelsReady?: boolean;
}

/** Combined size of gigaam-v4 + silero-vad (~168 MB) used before stt_models resolves. */
export const DEFAULT_SPEECH_DOWNLOAD_BYTES = 166_999_918 + 643_854;

/** True when at least one local STT model and one VAD model are installed. */
export function areSpeechModelsReady(models: readonly Pick<SpeechModelInfo, "kind" | "installed">[]): boolean {
  const sttReady = models.some((m) => m.kind === "stt" && m.installed);
  const vadReady = models.some((m) => m.kind === "vad" && m.installed);
  return sttReady && vadReady;
}

/** Remaining bytes to download for gigaam-v4 + silero-vad. */
export function remainingSpeechDownloadBytes(models: readonly SpeechModelInfo[]): number {
  const target = models.filter((m) => m.id === "gigaam-v4" || m.id === "silero-vad");
  if (target.length === 0) return DEFAULT_SPEECH_DOWNLOAD_BYTES;
  const remaining = target.filter((m) => !m.installed).reduce((sum, m) => sum + (m.size ?? 0), 0);
  return remaining > 0 ? remaining : DEFAULT_SPEECH_DOWNLOAD_BYTES;
}

/** Format bytes in megabytes for inline download labels (e.g. «168 МБ»). */
export function formatMegabytes(bytes: number): string {
  const mb = Math.max(1, Math.round(bytes / 1_000_000));
  return `${mb} МБ`;
}

/** Friendly Russian error message for speech model download failures. */
export function welcomeDownloadErrorText(message: string): string {
  const lower = message.toLowerCase();
  if (message.includes("повреждён")) return message;
  if (lower.includes("no space") || lower.includes("not enough space") || lower.includes("disk full")) {
    return "Не хватает места на диске. Освободите место и попробуйте ещё раз.";
  }
  if (message.includes("нет данных") || lower.includes("timed out") || lower.includes("timeout")) {
    return "Загрузка остановилась. Проверьте интернет и попробуйте ещё раз.";
  }
  return "Не удалось скачать речевую модель. Проверьте интернет и попробуйте ещё раз.";
}

/** Final step only advertises wake word activation when both enabled and backed by local models. */
export function isWakeWordTipActive(wakeWord: boolean, modelsReady: boolean): boolean {
  return Boolean(wakeWord && modelsReady);
}

/** Apply visited, non-skipped onboarding answers to a copy of the user's settings. */
export function applyOnboardingToSettings(
  base: Settings,
  answers: OnboardingAnswers,
  skippedSteps: ReadonlySet<number>,
  visitedSteps: ReadonlySet<number> = new Set([0, 1]),
  options?: ApplyOnboardingOptions,
): Settings {
  const next: Settings = structuredClone(base);

  if (visitedSteps.has(0) && !skippedSteps.has(0)) {
    next.persona.userName = answers.userName.trim();
    next.persona.address = answers.address;
    next.persona.style = answers.style;
  }

  if (visitedSteps.has(1) && !skippedSteps.has(1)) {
    next.voice.inputDevice = answers.inputDevice;
    const canEnableWakeWord = options?.modelsReady ?? true;
    next.voice.wakeWord = canEnableWakeWord ? answers.wakeWord : false;
  }

  next.onboarding = {
    done: true,
    version: ONBOARDING_VERSION,
    dismissedCount: base.onboarding?.dismissedCount ?? 0,
  };

  return next;
}

export function answersFromSettings(settings: Settings): OnboardingAnswers {
  return {
    userName: settings.persona.userName ?? "",
    address: settings.persona.address === "vy" ? "vy" : "ty",
    // Sarcasm and «балагур» are chosen in Settings; the first-run cards keep them.
    style:
      (["witty", "sarcastic", "playful", "warm", "concise"] as const).find(
        (st) => st === settings.persona.style,
      ) ?? "witty",
    inputDevice: settings.voice.inputDevice ?? "",
    wakeWord: Boolean(settings.voice.wakeWord),
  };
}

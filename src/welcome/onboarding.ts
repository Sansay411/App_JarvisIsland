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

export const DEFAULT_ONBOARDING: OnboardingSettings = {
  done: false,
  version: 0,
  dismissedCount: 0,
};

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

/** Apply visited, non-skipped onboarding answers to a copy of the user's settings. */
export function applyOnboardingToSettings(
  base: Settings,
  answers: OnboardingAnswers,
  skippedSteps: ReadonlySet<number>,
  visitedSteps: ReadonlySet<number> = new Set([0, 1]),
): Settings {
  const next: Settings = structuredClone(base);

  if (visitedSteps.has(0) && !skippedSteps.has(0)) {
    next.persona.userName = answers.userName.trim();
    next.persona.address = answers.address;
    next.persona.style = answers.style;
  }

  if (visitedSteps.has(1) && !skippedSteps.has(1)) {
    next.voice.inputDevice = answers.inputDevice;
    next.voice.wakeWord = answers.wakeWord;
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

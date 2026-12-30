// Skin definitions, palette tokens and shared face types.

import type { MotionValue } from "motion/react";
import type { CSSProperties } from "react";
import type { Activity, Emote } from "../../store/emote";

export type EyeMood = "idle" | "attentive" | "thinking" | "listening" | "speaking" | "happy" | "error" | "sleep";

export type SkinId = "octopus" | "fox" | "whale" | "mushroom" | "cactus" | "moon" | "amber" | "pixel" | "mercury";

export const DEFAULT_SKIN: SkinId = "octopus";

export interface SkinMeta {
  id: SkinId;
  label: string;
  desc: string;
  accent: string;
  accentHi: string;
  accentLo: string;
  glow: string;
  rgb: string;
}

export const SKINS: SkinMeta[] = [
  {
    id: "octopus",
    label: "Осьминог",
    desc: "Весь слух, и рук хватит на всё",
    accent: "#a855f7",
    accentHi: "#dcb8ff",
    accentLo: "#7422c4",
    glow: "rgba(168, 85, 247, 0.46)",
    rgb: "168, 85, 247",
  },
  {
    id: "fox",
    label: "Лис",
    desc: "Быстрый и любопытный",
    accent: "#ff6a1f",
    accentHi: "#ffc49c",
    accentLo: "#cf4300",
    glow: "rgba(255, 106, 31, 0.46)",
    rgb: "255, 106, 31",
  },
  {
    id: "whale",
    label: "Кит",
    desc: "Говорит фонтаном",
    accent: "#3f8cff",
    accentHi: "#bcd8ff",
    accentLo: "#1459c8",
    glow: "rgba(63, 140, 255, 0.46)",
    rgb: "63, 140, 255",
  },
  {
    id: "mushroom",
    label: "Гриб",
    desc: "Тихий, пока не позовут",
    accent: "#ff4a42",
    accentHi: "#ffb9b3",
    accentLo: "#c21a14",
    glow: "rgba(255, 74, 66, 0.46)",
    rgb: "255, 74, 66",
  },
  {
    id: "cactus",
    label: "Кактус",
    desc: "Колючий только с виду",
    accent: "#4fbf3f",
    accentHi: "#bdeeb0",
    accentLo: "#2b8520",
    glow: "rgba(79, 191, 63, 0.46)",
    rgb: "79, 191, 63",
  },
  {
    id: "moon",
    label: "Месяц",
    desc: "Ночной дежурный в тёплой шапке",
    accent: "#ffc21a",
    accentHi: "#ffe79c",
    accentLo: "#cf9200",
    glow: "rgba(255, 194, 26, 0.46)",
    rgb: "255, 194, 26",
  },
  {
    id: "amber",
    label: "Янтарь",
    desc: "Классические тёплые линзы",
    accent: "#ffc700",
    accentHi: "#ffe27a",
    accentLo: "#d99f00",
    glow: "rgba(255, 199, 0, 0.5)",
    rgb: "255, 199, 0",
  },
  {
    id: "pixel",
    label: "Изумруд",
    desc: "Гранёные глаза, шаговая мимика",
    accent: "#6ff0a6",
    accentHi: "#c8ffe0",
    accentLo: "#2bb56e",
    glow: "rgba(111, 240, 166, 0.44)",
    rgb: "111, 240, 166",
  },
  {
    id: "mercury",
    label: "Ртуть",
    desc: "Капли жидкого металла, сливаются в мысль",
    accent: "#c3d2e4",
    accentHi: "#f6f9ff",
    accentLo: "#6f7f94",
    glow: "rgba(195, 210, 228, 0.42)",
    rgb: "195, 210, 228",
  },
];

const SKIN_MAP = new Map<string, SkinMeta>(SKINS.map((s) => [s.id, s]));

export function normalizeSkin(raw?: string | null): SkinId {
  if (raw && SKIN_MAP.has(raw)) return raw as SkinId;
  return DEFAULT_SKIN;
}

export function skinMeta(skin: SkinId): SkinMeta {
  return SKIN_MAP.get(skin) ?? SKINS[0]!;
}

/** CSS custom properties exposing the active skin's presence accent. */
export function skinCssVars(skin: SkinId): CSSProperties {
  const m = skinMeta(skin);
  return {
    ["--skin-accent" as string]: m.accent,
    ["--skin-accent-hi" as string]: m.accentHi,
    ["--skin-accent-lo" as string]: m.accentLo,
    ["--skin-glow" as string]: m.glow,
    ["--skin-rgb" as string]: m.rgb,
  };
}

export interface EyesProps {
  mood: EyeMood;
  /** Visual look override; omit to follow the saved setting in `usePrefs`. */
  skin?: SkinId;
  /** 0..1 live audio level (listening/speaking). */
  level?: MotionValue<number>;
  /** -1..1 horizontal gaze. */
  lookX?: MotionValue<number>;
  /** Vertical gaze offset in px (e.g. looking down at a drop zone). */
  lookY?: number;
  scale?: number;
  /** A one-shot expression; `emoteSeq` replays the same one. */
  emote?: Emote | null;
  emoteSeq?: number;
  /** Music is playing: nod along. */
  bob?: boolean;
  /** Late night: heavy lids, slow blinks. */
  sleepy?: boolean;
  /** A timer's last seconds: look at it (to the right), blink often. */
  watch?: boolean;
  /** A timer or reminder is ringing: jump. */
  alarm?: boolean;
  /** What JARVIS is busy with while a tool runs. */
  activity?: Activity | null;
  /** Double click on the eyes. */
  onBoop?: () => void;
}

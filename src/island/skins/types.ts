// Skin definitions, palette tokens and shared face types.

import type { MotionValue } from "motion/react";
import type { CSSProperties } from "react";
import type { Activity, Emote } from "../../store/emote";

export type EyeMood = "idle" | "attentive" | "thinking" | "listening" | "speaking" | "happy" | "error" | "sleep";

export type SkinId = "amber" | "pixel" | "silk" | "mochi" | "synapse" | "eclipse" | "mercury" | "plasma";

export const DEFAULT_SKIN: SkinId = "amber";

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
    id: "amber",
    label: "Янтарь",
    desc: "Классические тёплые линзы",
    accent: "#ffb23f",
    accentHi: "#ffd88f",
    accentLo: "#e2861c",
    glow: "rgba(255, 178, 63, 0.5)",
    rgb: "255, 178, 63",
  },
  {
    id: "pixel",
    label: "Пиксель",
    desc: "Чёткий ретро-экран и шаговая мимика",
    accent: "#6ff0a6",
    accentHi: "#c8ffe0",
    accentLo: "#2bb56e",
    glow: "rgba(111, 240, 166, 0.44)",
    rgb: "111, 240, 166",
  },
  {
    id: "silk",
    label: "Шёлк",
    desc: "Фиолетовые волны из тысяч частиц, дышат голосом",
    accent: "#a77bff",
    accentHi: "#e6d8ff",
    accentLo: "#6a3df0",
    glow: "rgba(167, 123, 255, 0.5)",
    rgb: "167, 123, 255",
  },
  {
    id: "mochi",
    label: "Моти",
    desc: "Мягкий белый комочек с живыми глазками",
    accent: "#f4f1ea",
    accentHi: "#ffffff",
    accentLo: "#c9c4ba",
    glow: "rgba(244, 241, 234, 0.4)",
    rgb: "244, 241, 234",
  },
  {
    id: "synapse",
    label: "Синапс",
    desc: "Сфера-нейросеть из светящихся нитей",
    accent: "#dfe8ff",
    accentHi: "#ffffff",
    accentLo: "#8f9cb8",
    glow: "rgba(223, 232, 255, 0.42)",
    rgb: "223, 232, 255",
  },
  {
    id: "eclipse",
    label: "Затмение",
    desc: "Два чёрных солнца с живой короной",
    accent: "#ff9cbc",
    accentHi: "#fff1f5",
    accentLo: "#d9507e",
    glow: "rgba(255, 156, 188, 0.46)",
    rgb: "255, 156, 188",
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
  {
    id: "plasma",
    label: "Плазма",
    desc: "Шаровые молнии, тянутся к голосу",
    accent: "#56e4ff",
    accentHi: "#e2fbff",
    accentLo: "#7b5cff",
    glow: "rgba(86, 228, 255, 0.48)",
    rgb: "86, 228, 255",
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

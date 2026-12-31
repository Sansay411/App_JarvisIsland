// The voices and recognisers Settings offers (src-tauri/src/voice: tts.rs, models.rs).

import type { IconName } from "../ui/Icon";

export interface VoiceChoice {
  id: string;
  name: string;
}

export const ONLINE_VOICES = [
  { id: "edge:ru-RU-DmitryNeural", name: "Дмитрий" },
  { id: "edge:ru-RU-SvetlanaNeural", name: "Светлана" },
] as const satisfies readonly VoiceChoice[];

export const OFFLINE_VOICES = [
  { id: "pokka-mini:ru", name: "Мужской" },
  { id: "pokka-mini:ru-f", name: "Женский" },
] as const satisfies readonly VoiceChoice[];

/** No speaker picked: the offline voice decides. */
export const LOCAL_AUTO_VOICE = "local:auto";

export function isOfflineVoice(id: string): boolean {
  return id === LOCAL_AUTO_VOICE || id.startsWith("pokka-mini:");
}

/** Whether `choice` is what plays when the setting is `value`. */
export function isVoiceChosen(choice: string, value: string, offlineOnly: boolean): boolean {
  if (offlineOnly && !isOfflineVoice(value)) return choice === OFFLINE_VOICES[0].id;
  if (value === "") return choice === ONLINE_VOICES[0].id;
  if (value === LOCAL_AUTO_VOICE) return choice === OFFLINE_VOICES[0].id;
  return choice === value;
}

export function voiceName(value: string): string {
  const all: readonly VoiceChoice[] = [...ONLINE_VOICES, ...OFFLINE_VOICES];
  const known = all.find((v) => isVoiceChosen(v.id, value, false));
  if (known) return isOfflineVoice(known.id) ? `${known.name}, на компьютере` : known.name;
  return ONLINE_VOICES[0].name;
}

export type RecogniserId = "tinyasr" | "gigaam-v4";
export type SpeechLanguage = "ru" | "en" | "uk";

/** Dots out of five follow `cargo run --example asr_bench`. */
export const RECOGNISERS: readonly {
  id: RecogniserId;
  name: string;
  tag: string;
  text: string;
  icon: IconName;
  speed: number;
  noise: number;
}[] = [
  {
    id: "tinyasr",
    name: "TinyASR",
    tag: "Быстрее",
    text: "Новое распознавание от Telegram. Отвечает быстрее всего и знает названия программ, скачивать всего 33 МБ.",
    icon: "bolt",
    speed: 5,
    noise: 3,
  },
  {
    id: "gigaam-v4",
    name: "GigaAM v4",
    tag: "Точнее",
    text: "Модель Сбера. Перечитывает каждую просьбу второй раз: в шуме точнее, но ответ начинается чуть позже.",
    icon: "mic",
    speed: 3,
    noise: 5,
  },
];

/** The recogniser that listens now: the chosen one, or the other until it is downloaded. */
export function activeRecogniser(value: RecogniserId, installed: (id: RecogniserId) => boolean): RecogniserId | null {
  if (installed(value)) return value;
  return RECOGNISERS.find((r) => installed(r.id))?.id ?? null;
}

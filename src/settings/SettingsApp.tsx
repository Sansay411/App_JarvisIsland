// Settings. The face from the island lives in the left rail — its eyes follow
// the pointer, become real audio bars while a voice sample plays, and smile
// when changes are saved. Eight short sections, plain words, only the
// settings people actually change. Secrets go straight to the system key
// store through `secret_set`; the UI only ever learns whether a key exists.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AnimatePresence, MotionConfig, type MotionValue, motion, useMotionValue, useSpring } from "motion/react";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type EyeMood, Eyes, type SkinId } from "../island/Eyes";
import { DEFAULT_SKIN, normalizeSkin, skinCssVars } from "../island/skins/types";
import { errorMessage } from "../lib/ipc";
import { settingsPlatformCopy } from "../lib/platform";
import { taskStatusLabel, tone } from "../lib/tone";
import {
  CURATED_EDGE_VOICES,
  ensureWorkspaceFeeds,
  hasTauri,
  type RoutineItem,
  useWorkspaceRoutines,
  useWorkspaceTts,
  workspaceIpc,
  workspaceTtsLevel,
} from "../lib/workspace-ipc";
import { AsyncErrorBanner } from "../ui/AsyncErrorBanner";
import { type AutoSaveSnapshot, reconcileExternalSettings, type SaveMode, SettingsAutoSaver } from "./autoSave";
import { LOCAL_TTS_ID, offlineVoiceAfterPackDownload, offlineVoiceDownloadCompleted } from "./offlineVoice";
import {
  type AssistantMode,
  apiOrigin,
  chooseMode,
  LOCAL_AUTO_VOICE,
  MODE_HINTS,
  MODES,
  presetsForMode,
  selectOfflineOllamaProvider,
} from "./settingsMode";
import { parseSectionParam, resolveInitialSection } from "./settingsNavigation";
import "./settings.css";
import type {
  SettingsNavigatePayload,
  ShortcutAction,
  ShortcutProbeResult,
  ShortcutProblem,
  ShortcutSettings,
} from "../lib/types";
import { ACTIVITIES, type Activity, EMOTES, emote, useEmote } from "../store/emote";
import { usePrefs } from "../store/prefs";
import { startUpdatesFeed, useUpdates } from "../store/updates";
import { Icon } from "../ui/Icon";
import { useLiveAnnouncer } from "../ui/LiveAnnouncer";
import { LiveAudioBars, routineIconName, WsIcon } from "../workspace/WorkspaceIcons";
import { BrainSection, type BrainSettings } from "./BrainSection";
import { ClampedNumberInput, ConfirmButton, Group, ListTextarea, Row, Segmented, Switch } from "./controls";
import { CalendarSection, MentorSection, TelegramSection } from "./GrowthSections";
import { LessonsSection } from "./LessonsSection";
import { McpSection } from "./McpSection";
import { MicCheck } from "./MicCheck";
import { ModelSection, type ModelSectionQaMock } from "./ModelSection";
import type { MicGainMode, NoiseMode } from "./micLevels";
import { ShortcutRecorder } from "./ShortcutRecorder";
import { SkillsSection } from "./SkillsSection";
import { SkinGallery } from "./SkinGallery";
import { filterNavGroups, SECTIONS, type Section } from "./settingsNav";
import { DEFAULT_SHORTCUTS } from "./shortcuts";
import {
  buildIssueUrl,
  type DiagnosticsSnapshot,
  type ExportLogsResult,
  formatDiagnosticsSummary,
  formatMonitor,
  formatUptime,
  GITHUB_DOCS_URL,
  isLongTaskError,
} from "./support";
import { TitleBar } from "./TitleBar";

export type { Section } from "./settingsNav";

interface Preset {
  id: string;
  label: string;
  baseUrl: string;
  defaultModel: string;
  needsKey: boolean;
  dashscope: boolean;
}

export type PersonaStyle = "witty" | "sarcastic" | "playful" | "warm" | "concise";

export interface Settings {
  provider: {
    mode?: AssistantMode;
    preset: string;
    baseUrl: string;
    model: string;
    visionModel: string;
    temperature: number;
    fallbacks?: { preset: string; model: string }[];
  };
  voice: {
    enabled: boolean;
    engine: "auto" | "local" | "gemini-live";
    liveModel?: string;
    liveVoice?: string;
    ttsVoice: string;
    ttsRate: number;
    autoSpeakReplies: boolean;
    wakeWord: boolean;
    inputDevice: string;
    outputDevice: string;
    duckMedia: boolean;
    cloudStt: boolean;
    circleToAsk: boolean;
    micGainMode: MicGainMode;
    micGainDb: number;
    noiseSuppression: NoiseMode;
  };
  persona: { userName: string; address: "ty" | "vy"; style: PersonaStyle; humor: number };
  appearance: { skin: SkinId };
  shortcuts: { workspace: string; voice: string; clipboard: string; area: string };
  privacy: { storeHistory: boolean; allowScreen: boolean; allowClipboardRead: boolean };
  clipboard: { enabled: boolean; maxItems: number; keepDays: number; skipSecrets: boolean; ignoredApps: string[] };
  agent: {
    maxSteps: number;
    confirmModerate: boolean;
    fullControl: boolean;
    virtualCursor: boolean;
    morningBrief?: boolean;
    projectRoots: string[];
    learnSkills: boolean;
    selfLearning: boolean;
  };
  launchAtStartup: boolean;
  reduceMotion: boolean;
  updates: { autoCheck: boolean };
  planner: {
    workStart: string;
    workEnd: string;
    dayStartHour: number;
    googleClientId: string;
    googleCalendarId: string;
    islandRemind: number;
  };
  mentor: {
    guard: boolean;
    shortMinutes: number;
    youtubeMinutes: number;
    earn: boolean;
    strictFocus: boolean;
    speak: boolean;
    tracks: string[];
    learningWords: string[];
    nightFrom: string;
    nightTo: string;
    ifThen: string;
  };
  telegram: {
    enabled: boolean;
    chatId: number;
    botUsername: string;
    morning: string;
    evening: string;
    remindBefore: number;
    agent: boolean;
  };
  onboarding: { done: boolean; version: number; dismissedCount: number };
  brain?: BrainSettings;
}

interface SettingsView {
  settings: Settings;
  presets: Preset[];
  hasLlmKey: boolean;
  llmKeyMatchesOrigin?: boolean;
  llmKeyOrigin?: string;
  hasAzureKey: boolean;
  azureRegion?: string;
  hasElevenlabsKey: boolean;
  hasYandexKey: boolean;
  hasGeminiKey?: boolean;
  geminiUsage?: GeminiUsage | null;
  logPath: string | null;
  dataPath: string | null;
  appVersion?: string;
  osInfo?: string;
}

interface GeminiUsage {
  promptTokenCount: number;
  responseTokenCount: number;
  thoughtsTokenCount: number;
  totalTokenCount: number;
  promptTokensDetails: { modality: string; tokenCount: number }[];
  responseTokensDetails: { modality: string; tokenCount: number }[];
}

const modalityNames: Record<string, string> = { TEXT: "текст", AUDIO: "звук", IMAGE: "снимки", VIDEO: "видео" };

function liveTokenBreakdown(tokens: number, details: GeminiUsage["promptTokensDetails"]) {
  return details.length
    ? `${tokens} (${details.map(({ modality, tokenCount }) => `${modalityNames[modality] ?? modality}: ${tokenCount}`).join(", ")})`
    : String(tokens);
}

interface Memory {
  id: number;
  text: string;
  createdAt: string;
}

interface AudioDevices {
  inputs: string[];
  outputs: string[];
  defaultInput: string | null;
  defaultOutput: string | null;
}

export interface SpeechModel {
  id: string;
  kind: "stt" | "vad" | "tts";
  label: string;
  size: number;
  installed: boolean;
}

interface ModelProgress {
  id: string;
  done: number;
  total: number;
  state: "downloading" | "done" | "cancelled" | "error";
  error: string | null;
}

interface TtsVoice {
  id: string;
  name: string;
  language: string;
}

export interface TaskRecord {
  id: string;
  request: string;
  status: string;
  steps: number;
  error: string | null;
  startedAt: string;
}

type Tone = "ok" | "error" | "info";

const OFFLINE_MODEL_NEEDS_PACK = "Модель выбрана. Скачайте голосовой пакет ниже — без переключения раздела.";
const OFFLINE_MODEL_PACK_READY = "Голосовой пакет готов.";
const CLOUD_TTS_ID = /^(edge|yandex|eleven|azure|gemini):/;

const FALLBACK_SETTINGS_VIEW: SettingsView = {
  settings: {
    provider: {
      preset: "auto",
      baseUrl: "",
      model: "deepseek-flash",
      visionModel: "",
      temperature: 0.3,
    },
    voice: {
      enabled: true,
      engine: "auto",
      ttsVoice: "yandex:kirill",
      ttsRate: 1.0,
      autoSpeakReplies: true,
      wakeWord: true,
      inputDevice: "",
      outputDevice: "",
      duckMedia: true,
      cloudStt: true,
      circleToAsk: true,
      micGainMode: "auto",
      micGainDb: 0,
      noiseSuppression: "auto",
    },
    persona: { userName: "", address: "ty", style: "witty", humor: 65 },
    appearance: { skin: DEFAULT_SKIN },
    shortcuts: { workspace: "Ctrl+Alt+J", voice: "Ctrl+Alt+K", clipboard: "Ctrl+Alt+V", area: "Ctrl+Alt+A" },
    privacy: { storeHistory: true, allowScreen: true, allowClipboardRead: true },
    clipboard: { enabled: true, maxItems: 200, keepDays: 30, skipSecrets: true, ignoredApps: ["KeepassXC.exe"] },
    agent: {
      maxSteps: 32,
      confirmModerate: false,
      fullControl: true,
      virtualCursor: true,
      morningBrief: true,
      projectRoots: [],
      learnSkills: true,
      selfLearning: true,
    },
    launchAtStartup: true,
    reduceMotion: false,
    updates: { autoCheck: true },
    planner: {
      workStart: "09:00",
      workEnd: "18:00",
      dayStartHour: 8,
      googleClientId: "",
      googleCalendarId: "primary",
      islandRemind: 10,
    },
    mentor: {
      guard: true,
      shortMinutes: 10,
      youtubeMinutes: 30,
      earn: true,
      strictFocus: true,
      speak: true,
      tracks: ["code", "english", "body", "projects"],
      learningWords: ["урок", "курс", "tutorial", "course", "english"],
      nightFrom: "",
      nightTo: "",
      ifThen: "",
    },
    telegram: {
      enabled: true,
      chatId: 0,
      botUsername: "",
      morning: "08:30",
      evening: "21:30",
      remindBefore: 10,
      agent: true,
    },
    onboarding: { done: false, version: 0, dismissedCount: 0 },
    brain: { enabled: false, root: "" },
  },
  presets: [
    {
      id: "auto",
      label: "Авто — Gemini с ключом, иначе Jarvis Cloud",
      baseUrl: "https://jarvis-cloud.credo-x5.workers.dev",
      defaultModel: "deepseek-flash",
      needsKey: false,
      dashscope: false,
    },
    {
      id: "jarvis-cloud",
      label: "Jarvis Cloud (встроенно)",
      baseUrl: "https://jarvis-cloud.credo-x5.workers.dev",
      defaultModel: "deepseek-flash",
      needsKey: false,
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
      id: "dashscope",
      label: "Alibaba Model Studio (Qwen)",
      baseUrl: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
      defaultModel: "qwen3.8-max",
      needsKey: true,
      dashscope: true,
    },
    {
      id: "deepseek",
      label: "DeepSeek",
      baseUrl: "https://api.deepseek.com/v1",
      defaultModel: "deepseek-chat",
      needsKey: true,
      dashscope: false,
    },
    {
      id: "openai",
      label: "OpenAI",
      baseUrl: "https://api.openai.com/v1",
      defaultModel: "",
      needsKey: true,
      dashscope: false,
    },
    {
      id: "openrouter",
      label: "OpenRouter",
      baseUrl: "https://openrouter.ai/api/v1",
      defaultModel: "",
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
    {
      id: "lmstudio",
      label: "LM Studio (локально)",
      baseUrl: "http://localhost:1234/v1",
      defaultModel: "",
      needsKey: false,
      dashscope: false,
    },
    {
      id: "custom",
      label: "Другой OpenAI-совместимый",
      baseUrl: "",
      defaultModel: "",
      needsKey: true,
      dashscope: false,
    },
  ],
  hasLlmKey: false,
  llmKeyMatchesOrigin: false,
  hasAzureKey: false,
  azureRegion: "westeurope",
  hasElevenlabsKey: false,
  hasYandexKey: false,
  hasGeminiKey: false,
  logPath: null,
  dataPath: null,
  appVersion: "0.13.0",
  osInfo: "windows (x86_64)",
};

function normalizeSettingsView(v: SettingsView): SettingsView {
  return {
    ...v,
    settings: {
      ...v.settings,
      appearance: {
        skin: normalizeSkin(v.settings.appearance?.skin),
      },
      updates: v.settings.updates ?? { autoCheck: true },
      agent: {
        ...v.settings.agent,
        virtualCursor: v.settings.agent?.virtualCursor ?? true,
        morningBrief: v.settings.agent?.morningBrief ?? true,
        learnSkills: v.settings.agent?.learnSkills ?? true,
        selfLearning: v.settings.agent?.selfLearning ?? true,
      },
      persona: {
        ...v.settings.persona,
        style: STYLES.some((st) => st.id === v.settings.persona?.style) ? v.settings.persona.style : "witty",
        humor: typeof v.settings.persona?.humor === "number" ? v.settings.persona.humor : 65,
      },
      brain: { enabled: Boolean(v.settings.brain?.enabled), root: v.settings.brain?.root ?? "" },
      provider: { ...v.settings.provider, fallbacks: v.settings.provider?.fallbacks ?? [] },
      onboarding: {
        done: Boolean(v.settings.onboarding?.done),
        version: typeof v.settings.onboarding?.version === "number" ? v.settings.onboarding.version : 0,
        dismissedCount:
          typeof v.settings.onboarding?.dismissedCount === "number" ? v.settings.onboarding.dismissedCount : 0,
      },
      voice: {
        ...v.settings.voice,
        // Qwen realtime left the settings (2026-11-23); Gemini Live is the live engine now.
        engine:
          v.settings.voice.engine === "gemini-live" || v.settings.voice.engine === "auto"
            ? v.settings.voice.engine
            : "local",
        liveModel: v.settings.voice.liveModel || "gemini-4-live",
        liveVoice: v.settings.voice.liveVoice || "Charon",
        ttsVoice: v.settings.voice.ttsVoice ?? "",
        ttsRate: typeof v.settings.voice.ttsRate === "number" ? v.settings.voice.ttsRate : 1.0,
        autoSpeakReplies: !!v.settings.voice.autoSpeakReplies,
        circleToAsk: v.settings.voice.circleToAsk ?? true,
        micGainMode: v.settings.voice.micGainMode === "manual" ? "manual" : "auto",
        micGainDb: typeof v.settings.voice.micGainDb === "number" ? v.settings.voice.micGainDb : 0,
        noiseSuppression: (["off", "auto", "strong"] as const).includes(v.settings.voice.noiseSuppression)
          ? v.settings.voice.noiseSuppression
          : "auto",
      },
      shortcuts: {
        ...v.settings.shortcuts,
        area: v.settings.shortcuts?.area ?? "Ctrl+Alt+A",
      },
    },
  };
}

/** Sections, with one plain line under each title. */
/** Gemini Live models (src-tauri/src/voice/gemini_live.rs `MODELS`). */
const LIVE_MODELS = [
  { id: "gemini-4-live", label: "Gemini 4 Live" },
  { id: "gemini-3.8-live", label: "Gemini 3.8 Live — умнее, ответ ≈0,6 с" },
  { id: "gemini-3.1-flash-live-preview", label: "Gemini 3.1 Flash Live — быстрее и дешевле" },
  { id: "gemini-2.5-flash-native-audio-latest", label: "Gemini 2.5 Native Audio — прошлое поколение" },
];

/** Gemini voices that speak Russian well (voice/gemini_tts.rs `VOICES`). */
const LIVE_VOICES = [
  { id: "Charon", label: "Харон — спокойный мужской" },
  { id: "Orus", label: "Орус — твёрдый мужской" },
  { id: "Iapetus", label: "Япет — ясный мужской" },
  { id: "Algenib", label: "Альгениб — низкий с хрипотцой" },
  { id: "Rasalgethi", label: "Расальгети — деловой мужской" },
  { id: "Fenrir", label: "Фенрир — живой мужской" },
  { id: "Puck", label: "Пак — бодрый мужской" },
  { id: "Kore", label: "Кора — уверенный женский" },
  { id: "Sulafat", label: "Сулафат — тёплый женский" },
  { id: "Aoede", label: "Аэда — лёгкий женский" },
  { id: "Despina", label: "Деспина — мягкий женский" },
  { id: "Zephyr", label: "Зефир — яркий женский" },
];

type VoiceSubTab = "playback" | "conversation" | "devices";
type AutomationSubTab = "routines" | "skills";

const VOICE_SUBTABS: readonly { id: VoiceSubTab; label: string }[] = [
  { id: "playback", label: "Озвучка" },
  { id: "conversation", label: "Разговор и пакеты" },
  { id: "devices", label: "Устройства" },
];

const AUTOMATION_SUBTABS: readonly { id: AutomationSubTab; label: string }[] = [
  { id: "routines", label: "Быстрые сценарии" },
  { id: "skills", label: "Навыки агента" },
];

const STYLES: { id: PersonaStyle; label: string; sample: [string, string] }[] = [
  {
    id: "witty",
    label: "С юмором",
    sample: ["Кухня в темноте. Холодильник теперь за главного.", "Кухня в темноте. Холодильник теперь за главного."],
  },
  {
    id: "sarcastic",
    label: "Сарказм",
    sample: [
      "Открыл ютуб. Одно коротенькое видео, конечно. Засекаю.",
      "Открыл ютуб. Одно коротенькое видео, конечно. Засекаю.",
    ],
  },
  {
    id: "playful",
    label: "Балагур",
    sample: ["Погнали! Диджей Джарвис за пультом.", "Погнали! Диджей Джарвис за пультом."],
  },
  {
    id: "warm",
    label: "Тёплая",
    sample: [
      "Готово, громкость тридцать. Как ты сегодня — не устал?",
      "Готово, громкость тридцать. Как вы сегодня — не устали?",
    ],
  },
  { id: "concise", label: "Деловая", sample: ["Громкость тридцать процентов.", "Громкость тридцать процентов."] },
];

/** What a humour setting means, said plainly (TARS-style percent). */
function humorHint(level: number): string {
  if (level <= 15) return "Почти без шуток: дружелюбно и по делу.";
  if (level <= 40) return "Изредка, к месту — примерно каждый четвёртый ответ.";
  if (level <= 70) return "Регулярно: в разговоре почти всегда, после дел — иногда.";
  if (level <= 90) return "Очень смешно: шутка почти в каждом ответе.";
  return "Максимум: шутит всегда, но дело — в первую очередь.";
}

const mb = (bytes: number) => `${Math.round(bytes / 1_000_000)} МБ`;

// ---------- the face ----------

/** Eyes follow the pointer anywhere in the window. */
function useGaze(anchor: React.RefObject<HTMLElement | null>) {
  const lookX = useSpring(0, { stiffness: 160, damping: 22 });
  const [lookY, setLookY] = useState(0);
  useEffect(() => {
    let raf = 0;
    const onMove = (e: PointerEvent) => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        const r = anchor.current?.getBoundingClientRect();
        if (!r) return;
        const cx = r.left + r.width / 2;
        const cy = r.top + r.height / 2;
        lookX.set(Math.max(-1, Math.min(1, (e.clientX - cx) / 420)));
        setLookY(Math.round(Math.max(-2, Math.min(3, (e.clientY - cy) / 120))));
      });
    };
    window.addEventListener("pointermove", onMove);
    return () => {
      window.removeEventListener("pointermove", onMove);
      cancelAnimationFrame(raf);
    };
  }, [anchor, lookX]);
  return { lookX, lookY };
}

function Face({
  mood,
  skin,
  level,
  caption,
  activity = null,
}: {
  mood: EyeMood;
  skin: SkinId;
  level: MotionValue<number>;
  caption: ReactNode;
  activity?: Activity | null;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const { lookX, lookY } = useGaze(ref);
  const { emote: current, seq } = useEmote();
  const still = mood === "speaking" || !!activity;
  return (
    <div className="face" ref={ref}>
      <div className="face-notch">
        <Eyes
          mood={mood}
          skin={skin}
          level={level}
          lookX={still ? undefined : lookX}
          lookY={still ? 0 : lookY}
          scale={1.9}
          emote={current}
          emoteSeq={seq}
          activity={activity}
          onBoop={() => emote("boop")}
        />
      </div>
      <div className="face-caption">{caption}</div>
    </div>
  );
}

/** Plays a voice sample via native `tts_speak` and turns real loudness into a motion value. */
function useVoicePreview() {
  const level = useMotionValue(0);
  const [playing, setPlaying] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const ttsSpeaking = useWorkspaceTts((s) => s.speaking);

  useEffect(() => {
    if (ttsSpeaking) {
      level.set(Math.max(0.18, workspaceTtsLevel.get()));
      return workspaceTtsLevel.on("change", (v) => {
        level.set(Math.max(0.18, v));
      });
    } else {
      level.set(0);
      setPlaying((prev) => (prev?.startsWith("tts:") ? null : prev));
    }
  }, [ttsSpeaking, level]);

  const stop = useCallback(() => {
    level.set(0);
    setPlaying(null);
    void workspaceIpc.tts.stop();
  }, [level]);

  useEffect(() => () => stop(), [stop]);

  const play = useCallback(
    async (
      key: string,
      voice: string,
      rate: number,
      text?: string,
      opts?: { outputDevice?: string; localOnly?: boolean },
    ) => {
      stop();
      setError(null);
      setPlaying(`tts:${key}`);
      const phrase = text?.trim() || "Доброе утро. Все системы Джарвиса работают штатно, задержка синтеза минимальна.";
      try {
        await workspaceIpc.tts.speak(phrase, {
          voice: voice || undefined,
          rate,
          interrupt: true,
          outputDevice: opts?.outputDevice,
          localOnly: opts?.localOnly,
        });
      } catch (e) {
        setError(errorMessage(e));
        setPlaying(null);
      }
    },
    [stop],
  );

  return { level, playing, error, play, stop };
}

// ---------- building blocks ----------

/** Yandex SpeechKit through the user's own Yandex Cloud: native Russian voices, streamed. */
function YandexVoice({
  has,
  notify,
  onSaved,
  onCleared,
}: {
  has: boolean;
  notify: (tone: Tone, text: string) => void;
  onSaved: (id: string) => void;
  onCleared: () => void;
}) {
  return (
    <>
      <p className="note">
        Яндекс SpeechKit: родные русские голоса с правильными ударениями. Без ключа работают бесплатно через Jarvis
        Cloud с дневным лимитом на устройство. Свой ключ от сервисного аккаунта Яндекс Облака с доступом к синтезу речи
        снимает лимит. Наружу уходит только текст ответа; без интернета говорит локальный голос.
      </p>
      <KeyField
        kind="yandex"
        has={has}
        notify={notify}
        onSaved={() => onSaved("yandex:kirill")}
        onCleared={onCleared}
      />
    </>
  );
}

/** ElevenLabs through the user's own plan: the most natural voice, streamed. */
function ElevenVoice({
  has,
  notify,
  onSaved,
  onCleared,
}: {
  has: boolean;
  notify: (tone: Tone, text: string) => void;
  onSaved: (id: string) => void;
  onCleared: () => void;
}) {
  return (
    <>
      <p className="note">
        Опциональный коммерческий облачный движок ElevenLabs v4 Turbo. Наружу уходит только текст ответа. Без интернета
        или когда кредиты кончились, автоматически включается бесплатный Edge Neural HD или локальный голос.
      </p>
      <KeyField
        kind="elevenlabs"
        has={has}
        notify={notify}
        onSaved={() => onSaved("eleven:rQOBu7YxCDxGiFdTm28w")}
        onCleared={onCleared}
      />
    </>
  );
}

/** Microsoft neural voices through the user's own free Azure Speech (F0). */
function AzureVoice({
  has,
  azureRegion,
  notify,
  onSaved,
  onCleared,
}: {
  has: boolean;
  azureRegion?: string;
  notify: (tone: Tone, text: string) => void;
  onSaved: (id: string) => void;
  onCleared: () => void;
}) {
  const [region, setRegion] = useState(azureRegion || "westeurope");
  useEffect(() => {
    if (azureRegion) setRegion(azureRegion);
  }, [azureRegion]);
  return (
    <>
      <p className="note">
        Дополнительное подключение через личный ключ Azure Speech (тариф Free F0 — 500 000 символов в месяц). Не
        требуется для работы встроенных голосов Edge Neural HD.
      </p>
      <Row label="Регион" hint="Как в Azure, латиницей: westeurope, eastus, swedencentral…">
        {({ id, hintId }) => (
          <input
            id={id}
            aria-describedby={hintId}
            className="mono"
            value={region}
            spellCheck={false}
            onChange={(e) => setRegion(e.target.value.trim().toLowerCase())}
          />
        )}
      </Row>
      <KeyField
        kind="azure"
        has={has}
        baseUrl={region}
        notify={notify}
        onSaved={() => onSaved("azure:ru-RU-DmitryNeural")}
        onCleared={onCleared}
      />
    </>
  );
}

function KeyField({
  kind,
  has,
  onSaved,
  onCleared,
  baseUrl,
  notify,
}: {
  kind: "llm" | "azure" | "elevenlabs" | "yandex" | "gemini";
  has: boolean;
  onSaved: () => void;
  onCleared?: () => void;
  baseUrl?: string;
  notify: (tone: Tone, text: string) => void;
}) {
  const [value, setValue] = useState("");
  const [editing, setEditing] = useState(!has);
  const platformCopy = settingsPlatformCopy();
  useEffect(() => setEditing(!has), [has]);

  const save = async () => {
    try {
      await invoke("secret_set", { kind, value, baseUrl: baseUrl ?? null });
      setValue("");
      notify("ok", `Ключ сохранён в ${platformCopy.keyStoreLocation}`);
      onSaved();
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };
  const clear = async () => {
    try {
      await invoke("secret_clear", { kind });
      notify("ok", "Ключ удалён");
      (onCleared ?? onSaved)();
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  return (
    <Row
      label="API-ключ"
      hint={`Хранится в ${platformCopy.keyStoreLocation}, не в файлах приложения.${kind === "llm" ? " Отправляется только на адрес, для которого сохранён." : kind === "gemini" ? " Один ключ для модели и голосов Gemini, уходит только в Google (aistudio.google.com/apikey)." : ""}`}
      group={!editing}
    >
      {({ id, hintId }) =>
        editing ? (
          <div className="inline">
            <input
              id={id}
              aria-describedby={hintId}
              type="password"
              value={value}
              autoComplete="off"
              spellCheck={false}
              placeholder="Вставьте ключ"
              onChange={(e) => setValue(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && value.trim() && void save()}
            />
            <button className="btn btn-primary" disabled={!value.trim()} onClick={() => void save()}>
              Сохранить
            </button>
            {has && (
              <button type="button" className="btn" onClick={() => setEditing(false)}>
                Отмена
              </button>
            )}
          </div>
        ) : (
          <div className="inline">
            <span className="ok-text">Ключ сохранён</span>
            <button className="btn" onClick={() => setEditing(true)}>
              Заменить
            </button>
            <ConfirmButton label="Удалить" confirmLabel="Удалить?" onConfirm={clear} />
          </div>
        )
      }
    </Row>
  );
}

/** Download state of the speech models. */
function useModels(qaModels?: SpeechModel[]) {
  const [models, setModels] = useState<SpeechModel[]>(qaModels ?? []);
  const [progress, setProgress] = useState<ModelProgress | null>(null);
  const [offlinePackActive, setOfflinePackActive] = useState(false);
  const [offlinePackDoneIds, setOfflinePackDoneIds] = useState<string[]>([]);
  const [offlineVoiceCompletion, setOfflineVoiceCompletion] = useState(0);
  const offlinePackRequested = useRef(false);
  const refresh = useCallback(() => {
    if (!hasTauri()) return;
    void invoke<SpeechModel[]>("stt_models")
      .then(setModels)
      .catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    if (!hasTauri()) return;
    const un = listen<ModelProgress>("voice:model", (e) => {
      setProgress(e.payload);
      if (e.payload.state === "done" && ["gigaam-v4", "silero-vad", "supertonic-3"].includes(e.payload.id)) {
        setOfflinePackDoneIds((ids) => (ids.includes(e.payload.id) ? ids : [...ids, e.payload.id]));
      }
      if (offlineVoiceDownloadCompleted(e.payload.id, e.payload.state, offlinePackRequested.current)) {
        setOfflineVoiceCompletion((n) => n + 1);
      }
      if (offlinePackRequested.current) {
        const packDone = e.payload.id === "gigaam-v4" && e.payload.state === "done";
        if (e.payload.state === "error" || e.payload.state === "cancelled" || packDone) {
          offlinePackRequested.current = false;
          setOfflinePackActive(false);
        } else {
          setOfflinePackActive(true);
        }
      }
      if (e.payload.state !== "downloading") refresh();
    });
    return () => void un.then((f) => f());
  }, [refresh]);
  const download = async (id: string) => {
    try {
      setProgress({ id, done: 0, total: 1, state: "downloading", error: null });
      await invoke("stt_download", { id });
    } catch (e) {
      const message = errorMessage(e);
      if (!message.toLowerCase().includes("отмен")) {
        setProgress({ id, done: 0, total: 1, state: "error", error: message });
      }
    }
  };
  const downloadOfflinePack = async () => {
    try {
      offlinePackRequested.current = true;
      setOfflinePackActive(true);
      setProgress({ id: "supertonic-3", done: 0, total: 1, state: "downloading", error: null });
      await invoke("stt_download_offline_pack");
    } catch (e) {
      offlinePackRequested.current = false;
      setOfflinePackActive(false);
      const message = errorMessage(e);
      if (!message.toLowerCase().includes("отмен")) {
        setProgress({ id: "supertonic-3", done: 0, total: 1, state: "error", error: message });
      }
    }
  };
  return {
    models,
    progress,
    offlinePackActive,
    offlinePackDoneIds,
    offlineVoiceCompletion,
    download,
    downloadOfflinePack,
  };
}

function speechDownloadErrorText(message: string): string {
  const lower = message.toLowerCase();
  if (message.includes("повреждён")) return message;
  if (lower.includes("no space") || lower.includes("not enough space") || lower.includes("disk full")) {
    return "Не хватает места на диске. Освободите место и попробуйте ещё раз.";
  }
  if (message.includes("нет данных") || lower.includes("timed out") || lower.includes("timeout")) {
    return "Загрузка остановилась. Проверьте интернет и попробуйте ещё раз.";
  }
  return "Не удалось скачать модель. Проверьте интернет и попробуйте ещё раз.";
}

function DownloadControl({
  model,
  progress,
  onDownload,
}: {
  model: SpeechModel;
  progress: ModelProgress | null;
  onDownload: () => void;
}) {
  const mine = progress?.id === model.id ? progress : null;
  if (model.installed) return <span className="ok-text">Скачана</span>;
  if (mine?.state === "downloading") {
    const pct = Math.min(100, (mine.done / Math.max(1, mine.total)) * 100);
    return (
      <span className="progress">
        <span className="meter">
          <i style={{ width: `${pct}%` }} />
        </span>
        <span className="progress-text">{pct >= 100 ? "Распаковка" : `${Math.floor(pct)}%`}</span>
        <button className="btn" onClick={() => void invoke("stt_download_cancel")}>
          Отмена
        </button>
      </span>
    );
  }
  return (
    <span className="inline">
      {mine?.state === "error" && <span className="error-text">{speechDownloadErrorText(mine.error ?? "")}</span>}
      <button className="btn" disabled={progress?.state === "downloading"} onClick={onDownload}>
        Скачать, {mb(model.size)}
      </button>
    </span>
  );
}

function OfflinePackControl({
  assetsCount,
  ready,
  active,
  percent,
  error,
  size,
  onDownload,
}: {
  assetsCount: number;
  ready: boolean;
  active: boolean;
  percent: number | null;
  error: string | null;
  size: number;
  onDownload: () => void;
}) {
  if (assetsCount === 0) return <span className="progress-text">Проверяю…</span>;
  if (ready) return <span className="ok-text">Готово</span>;
  if (active) {
    return (
      <span className="progress">
        <span className="meter">
          <i style={{ width: `${percent ?? 0}%` }} />
        </span>
        <span className="progress-text">Скачиваю{percent !== null ? `, ${percent}%` : "…"}</span>
        <button type="button" className="btn" onClick={() => void invoke("stt_download_cancel")}>
          Отмена
        </button>
      </span>
    );
  }
  return (
    <span className="offline-pack-action">
      {error && <span className="error-text">{error}</span>}
      <button type="button" className="btn btn-primary" disabled={!hasTauri()} onClick={onDownload}>
        {error ? "Попробовать снова" : `Скачать, ${mb(size)}`}
      </button>
    </span>
  );
}

// ---------- Routines Manager in Settings (Агент и управление) ----------

function RoutinesSettingsManager({ notify }: { notify: (tone: Tone, text: string) => void }) {
  const routines = useWorkspaceRoutines((s) => s.routines);
  const loadRoutines = useWorkspaceRoutines((s) => s.load);
  const saveRoutine = useWorkspaceRoutines((s) => s.save);
  const removeRoutine = useWorkspaceRoutines((s) => s.remove);
  const runRoutine = useWorkspaceRoutines((s) => s.run);

  const [editing, setEditing] = useState<{
    id: string | null;
    title: string;
    subtitle: string;
    icon: string;
    prompt: string;
    autonomy: boolean;
  } | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void loadRoutines();
  }, [loadRoutines]);

  const startNew = () =>
    setEditing({
      id: null,
      title: "",
      subtitle: "",
      icon: "bolt",
      prompt: "",
      autonomy: true,
    });

  const startEdit = (r: RoutineItem) =>
    setEditing({
      id: r.id,
      title: r.title,
      subtitle: r.subtitle,
      icon: r.icon,
      prompt: r.prompt,
      autonomy: r.autonomy,
    });

  const handleSave = async () => {
    if (!editing || !editing.title.trim() || !editing.prompt.trim()) return;
    setBusy(true);
    try {
      await saveRoutine({
        id: editing.id,
        title: editing.title.trim(),
        subtitle: editing.subtitle.trim() || "Сценарий",
        icon: editing.icon,
        prompt: editing.prompt.trim(),
        autonomy: editing.autonomy,
      });
      setEditing(null);
      notify("ok", "Сценарий сохранён");
    } catch (e) {
      notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRemove = async (id: string, title: string) => {
    try {
      await removeRoutine(id);
      notify("ok", `Сценарий «${title}» удалён`);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  const handleRun = async (r: RoutineItem) => {
    try {
      await runRoutine(r.id);
      notify("ok", `Запущен сценарий «${r.title}»`);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  return (
    <Group title="Быстрые сценарии">
      <p className="note" style={{ marginTop: 10, marginBottom: 14 }}>
        Готовые многошаговые поручения для ручного запуска в один клик — на стартовом экране и в нижней панели активного
        чата.
      </p>

      <div className="settings-routines-list">
        {routines.map((r) => (
          <div key={r.id} className="settings-routine-row">
            <span className="settings-routine-icon">
              <WsIcon name={routineIconName(r.icon)} size={16} />
            </span>
            <div className="settings-routine-body">
              <div className="settings-routine-head">
                <span className="settings-routine-title">{r.title}</span>
                {r.autonomy && (
                  <span className="settings-routine-badge">
                    <WsIcon name="bolt" size={10} />
                    Автопилот
                  </span>
                )}
                <span className="settings-routine-sub">{r.subtitle}</span>
              </div>
              <div className="settings-routine-prompt mono">{r.prompt}</div>
            </div>
            <div className="settings-routine-actions">
              <button type="button" className="btn" onClick={() => void handleRun(r)} title="Запустить сейчас">
                <WsIcon name="play" size={11} />
                <span>Запустить</span>
              </button>
              <button type="button" className="btn" onClick={() => startEdit(r)} title="Изменить">
                Изменить
              </button>
              <ConfirmButton
                label="Удалить"
                confirmLabel="Удалить?"
                title="Удалить"
                onConfirm={() => handleRemove(r.id, r.title)}
              />
            </div>
          </div>
        ))}
      </div>

      {editing ? (
        <div className="settings-routine-editor">
          <div className="settings-routine-editor-title">
            {editing.id ? `Редактирование сценария «${editing.title}»` : "Новый сценарий автопилота"}
          </div>
          <Row label="Название">
            {({ id }) => (
              <input
                id={id}
                value={editing.title}
                placeholder="Например, Глубокая работа"
                onChange={(e) => setEditing({ ...editing, title: e.target.value })}
              />
            )}
          </Row>
          <Row label="Краткое описание">
            {({ id }) => (
              <input
                id={id}
                value={editing.subtitle}
                placeholder="Фокус 45 мин · чистый стол · код + браузер"
                onChange={(e) => setEditing({ ...editing, subtitle: e.target.value })}
              />
            )}
          </Row>
          <Row label="Значок">
            <Segmented
              label="Значок сценария"
              value={editing.icon as "target" | "sun" | "window" | "cpu" | "bolt"}
              options={[
                { id: "target", label: "Фокус" },
                { id: "sun", label: "Брифинг" },
                { id: "window", label: "Окна" },
                { id: "cpu", label: "ПК" },
                { id: "bolt", label: "Авто" },
              ]}
              onChange={(v) => setEditing({ ...editing, icon: v })}
            />
          </Row>
          <Row label="Инструкция для агента" hint="Какие инструменты вызвать и какой результат получить.">
            {({ id, hintId }) => (
              <textarea
                id={id}
                aria-describedby={hintId}
                rows={3}
                value={editing.prompt}
                placeholder="Сверни лишние окна и включи фокус на 45 минут…"
                onChange={(e) => setEditing({ ...editing, prompt: e.target.value })}
              />
            )}
          </Row>
          <Row
            label="Выполнять в режиме Автопилота"
            hint="Разрешить умеренные действия с окнами и таймером без лишних вопросов."
          >
            <Switch
              label="Выполнять в режиме Автопилота"
              checked={editing.autonomy}
              onChange={(v) => setEditing({ ...editing, autonomy: v })}
            />
          </Row>
          <div className="actions" style={{ gap: 8 }}>
            <button type="button" className="btn" disabled={busy} onClick={() => setEditing(null)}>
              Отмена
            </button>
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy || !editing.title.trim() || !editing.prompt.trim()}
              onClick={() => void handleSave()}
            >
              {busy ? "Сохраняю…" : "Сохранить сценарий"}
            </button>
          </div>
        </div>
      ) : (
        <div className="actions">
          <button type="button" className="btn btn-primary" onClick={startNew}>
            <WsIcon name="plus" size={13} />
            <span>Добавить сценарий</span>
          </button>
        </div>
      )}
    </Group>
  );
}

// ---------- the window ----------

export default function SettingsApp({
  initialSection = "model",
  qaInitialProvider,
  qaModelMock,
  qaSpeechModels,
  qaTasks,
  qaDiagnostics,
  qaPaths,
  qaShortcutProblems,
  qaShortcutProbe,
}: {
  initialSection?: Section;
  qaInitialProvider?: Partial<Settings["provider"]>;
  qaModelMock?: ModelSectionQaMock | null;
  qaSpeechModels?: SpeechModel[];
  qaTasks?: TaskRecord[];
  qaDiagnostics?: DiagnosticsSnapshot | null;
  qaPaths?: { logPath: string; dataPath: string };
  qaShortcutProblems?: ShortcutProblem[];
  qaShortcutProbe?: (action: ShortcutAction, value: string, all: ShortcutSettings) => Promise<ShortcutProbeResult>;
} = {}) {
  const initialQuery = useMemo(() => {
    if (typeof window === "undefined") return { section: null as Section | null, focus: null as string | null };
    const params = new URLSearchParams(window.location.search);
    const sec = params.get("section");
    const validSec = SECTIONS.some((s) => s.id === sec) ? (sec as Section) : null;
    const focus = params.get("focus");
    return { section: validSec, focus };
  }, []);
  const [view, setView] = useState<SettingsView | null>(null);
  const [draft, setDraft] = useState<Settings | null>(null);
  const platformCopy = settingsPlatformCopy();
  const [section, setSection] = useState<Section>(
    () =>
      initialQuery.section ??
      resolveInitialSection(typeof window !== "undefined" ? window.location.search : "", initialSection),
  );
  const [focusTarget, setFocusTarget] = useState<string | null>(initialQuery.focus);
  const [shortcutsHighlight, setShortcutsHighlight] = useState(false);
  const [navQuery, setNavQuery] = useState("");
  const [voiceTab, setVoiceTab] = useState<VoiceSubTab>("playback");
  const [automationTab, setAutomationTab] = useState<AutomationSubTab>("routines");
  const [status, setStatus] = useState<{ tone: Tone; text: string } | null>(null);
  const [autoSave, setAutoSave] = useState<AutoSaveSnapshot>({ state: "idle", error: null });
  const { announce } = useLiveAnnouncer();
  const [busy, setBusy] = useState(false);
  const [happy, setHappy] = useState(false);
  const [memories, setMemories] = useState<Memory[]>([]);
  const [memoriesError, setMemoriesError] = useState<string | null>(null);
  const [tasks, setTasks] = useState<TaskRecord[]>(() => qaTasks ?? []);
  const [tasksError, setTasksError] = useState<string | null>(null);
  const [expandedTasks, setExpandedTasks] = useState<Record<string, boolean>>({});
  const [exportingLogs, setExportingLogs] = useState(false);
  const [diagOpen, setDiagOpen] = useState(() => Boolean(qaDiagnostics));
  const [diagLoading, setDiagLoading] = useState(false);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsSnapshot | null>(() => qaDiagnostics ?? null);
  const [diagError, setDiagError] = useState<string | null>(null);
  const [shortcutProblems, setShortcutProblems] = useState<ShortcutProblem[]>(qaShortcutProblems ?? []);
  const [shortcutError, setShortcutError] = useState<string | null>(null);
  const shortcutsGroupRef = useRef<HTMLDivElement>(null);
  const shortcutPadRefs = useRef<Partial<Record<ShortcutAction, HTMLButtonElement | null>>>({});
  const memoriesReq = useRef(0);
  const tasksReq = useRef(0);
  const shortcutReq = useRef(0);
  const [devices, setDevices] = useState<AudioDevices | null>(null);
  const [ttsVoices, setTtsVoices] = useState<TtsVoice[]>([]);

  const [samplePhrase, setSamplePhrase] = useState("Доброе утро. Всё готово: почта разобрана, на сегодня три встречи.");
  const updates = useUpdates();
  const ttsSpeaking = useWorkspaceTts((s) => s.speaking);

  const preview = useVoicePreview();
  const {
    models,
    progress,
    offlinePackActive,
    offlinePackDoneIds,
    offlineVoiceCompletion,
    download,
    downloadOfflinePack,
  } = useModels(qaSpeechModels);
  const handledOfflineVoiceCompletion = useRef(0);
  const statusTimer = useRef<number | undefined>(undefined);
  const happyTimer = useRef<number | undefined>(undefined);
  const demoTimer = useRef<number | undefined>(undefined);
  const scrollRef = useRef<HTMLDivElement>(null);
  const closingRef = useRef(false);

  const prevInitialSection = useRef(initialSection);
  useEffect(() => {
    if (prevInitialSection.current !== initialSection) {
      prevInitialSection.current = initialSection;
      if (!initialQuery.section) setSection(initialSection);
    }
  }, [initialSection, initialQuery.section]);

  useEffect(() => {
    if (scrollRef.current && focusTarget !== "shortcuts") scrollRef.current.scrollTop = 0;
  }, [section, focusTarget]);

  useEffect(() => {
    if (section !== "general" || focusTarget !== "shortcuts" || !draft) return;
    const frame = window.requestAnimationFrame(() => {
      shortcutsGroupRef.current?.scrollIntoView({ behavior: "smooth", block: "center" });
      const firstBlocked = shortcutProblems[0]?.action as ShortcutAction | undefined;
      const pad = (firstBlocked && shortcutPadRefs.current[firstBlocked]) || shortcutPadRefs.current.workspace;
      pad?.focus();
      setShortcutsHighlight(true);
      setFocusTarget(null);
    });
    const clear = window.setTimeout(() => setShortcutsHighlight(false), 1800);
    return () => {
      window.cancelAnimationFrame(frame);
      window.clearTimeout(clear);
    };
  }, [section, focusTarget, draft, shortcutProblems]);

  useEffect(
    () => () => {
      window.clearTimeout(statusTimer.current);
      window.clearTimeout(happyTimer.current);
      window.clearTimeout(demoTimer.current);
      memoriesReq.current += 1;
      tasksReq.current += 1;
      shortcutReq.current += 1;
    },
    [],
  );

  const notify = useCallback((tone: Tone, text: string) => {
    setStatus({ tone, text });
    window.clearTimeout(statusTimer.current);
    if (tone !== "info") statusTimer.current = window.setTimeout(() => setStatus(null), 5000);
  }, []);

  const copyText = useCallback(
    async (text: string, okMessage: string) => {
      try {
        await navigator.clipboard.writeText(text);
        notify("ok", okMessage);
      } catch (e) {
        notify("error", `Не удалось скопировать: ${errorMessage(e)}`);
      }
    },
    [notify],
  );

  const openSupportUrl = useCallback(
    async (url: string) => {
      if (!hasTauri()) {
        window.open(url, "_blank", "noopener,noreferrer");
        notify("info", "Ссылка открыта в браузере");
        return;
      }
      try {
        await invoke("open_url", { url });
      } catch (e) {
        notify("error", errorMessage(e));
      }
    },
    [notify],
  );

  const revealSupportPath = useCallback(
    async (target: "logs" | "data") => {
      if (!hasTauri()) {
        notify(
          "info",
          target === "logs"
            ? "Открытие папки журнала доступно в приложении"
            : "Открытие папки данных доступно в приложении",
        );
        return;
      }
      try {
        await invoke("support_reveal_path", { target });
      } catch (e) {
        notify("error", errorMessage(e));
      }
    },
    [notify],
  );

  const exportRedactedLogs = useCallback(async () => {
    if (exportingLogs) return;
    if (!hasTauri()) {
      notify("ok", "Архив диагностики сохранён (демо-режим)");
      return;
    }
    setExportingLogs(true);
    try {
      const res = await invoke<ExportLogsResult>("support_export_logs");
      notify("ok", `Логи сохранены: ${res.path}`);
    } catch (e) {
      notify("error", `Не удалось экспортировать логи: ${errorMessage(e)}`);
    } finally {
      setExportingLogs(false);
    }
  }, [exportingLogs, notify]);

  const loadDiagnostics = useCallback(async () => {
    setDiagOpen(true);
    setDiagError(null);
    if (!hasTauri()) {
      setDiagnostics(
        (prev) =>
          prev ??
          qaDiagnostics ?? {
            uptimeSecs: 4215,
            trackerHz: 60.0,
            workingSetMb: 118.4,
            monitors: [
              {
                id: 1,
                name: "\\\\.\\DISPLAY1",
                primary: true,
                bounds: { x: 0, y: 0, width: 2560, height: 1440 },
                workArea: { x: 0, y: 0, width: 2560, height: 1400 },
                scale: 1.25,
              },
            ],
          },
      );
      return;
    }
    setDiagLoading(true);
    try {
      const snap = await invoke<DiagnosticsSnapshot>("diagnostics_get");
      setDiagnostics(snap);
    } catch (e) {
      const msg = errorMessage(e);
      setDiagError(msg);
      notify("error", `Не удалось загрузить диагностику: ${msg}`);
    } finally {
      setDiagLoading(false);
    }
  }, [notify, qaDiagnostics]);

  const load = async () => {
    if (!hasTauri()) {
      const norm = normalizeSettingsView(FALLBACK_SETTINGS_VIEW);
      if (qaPaths) {
        norm.logPath = qaPaths.logPath;
        norm.dataPath = qaPaths.dataPath;
      }
      if (qaInitialProvider) {
        if (qaInitialProvider.mode) {
          norm.settings = chooseMode(norm.settings, qaInitialProvider.mode, norm.presets);
        }
        norm.settings.provider = { ...norm.settings.provider, ...qaInitialProvider };
      }
      setView(norm);
      setDraft(structuredClone(norm.settings));
      autoSaverRef.current?.markCommitted(norm.settings);
      return;
    }
    try {
      const v = await invoke<SettingsView>("settings_get");
      const norm = normalizeSettingsView(v ?? FALLBACK_SETTINGS_VIEW);
      setView(norm);
      setDraft(structuredClone(norm.settings));
      autoSaverRef.current?.markCommitted(norm.settings);
    } catch (e) {
      notify("error", `Не удалось загрузить настройки: ${errorMessage(e)}`);
      if (!latest.current.view) {
        const norm = normalizeSettingsView(FALLBACK_SETTINGS_VIEW);
        setView(norm);
        setDraft(structuredClone(norm.settings));
        autoSaverRef.current?.markCommitted(norm.settings);
      }
    }
  };

  // A key was saved or removed: refresh what is stored (key flags), but keep
  // the unsaved draft. Reloading the draft here used to throw away a freshly
  // picked provider and put Jarvis Cloud back.
  const refreshStored = async () => {
    if (!hasTauri()) return;
    try {
      const v = await invoke<SettingsView>("settings_get");
      setView(normalizeSettingsView(v ?? FALLBACK_SETTINGS_VIEW));
    } catch {
      /* keep the current view */
    }
  };

  const refreshDevices = useCallback(() => {
    if (!hasTauri()) return;
    void invoke<AudioDevices>("audio_devices")
      .then(setDevices)
      .catch((e) => notify("error", errorMessage(e)));
  }, [notify]);

  const loadVoices = () => {
    if (!hasTauri()) {
      setTtsVoices(CURATED_EDGE_VOICES.map((v) => ({ id: v.id, name: v.name, language: v.lang })));
      return;
    }
    void invoke<TtsVoice[]>("tts_voices")
      .then((list) => {
        if (Array.isArray(list) && list.length > 0) setTtsVoices(list);
        else setTtsVoices(CURATED_EDGE_VOICES.map((v) => ({ id: v.id, name: v.name, language: v.lang })));
      })
      .catch(() => setTtsVoices(CURATED_EDGE_VOICES.map((v) => ({ id: v.id, name: v.name, language: v.lang }))));
  };

  const loadShortcutProblems = useCallback(() => {
    if (!hasTauri()) return;
    const seq = ++shortcutReq.current;
    void invoke<ShortcutProblem[]>("shortcut_problems")
      .then((list) => {
        if (seq !== shortcutReq.current) return;
        setShortcutProblems(Array.isArray(list) ? list : []);
        setShortcutError(null);
      })
      .catch((e) => {
        if (seq !== shortcutReq.current) return;
        setShortcutError(errorMessage(e));
      });
  }, []);

  const loadMemories = useCallback(() => {
    if (!hasTauri()) return;
    const seq = ++memoriesReq.current;
    void invoke<Memory[]>("memories_list")
      .then((list) => {
        if (seq !== memoriesReq.current) return;
        setMemories(list);
        setMemoriesError(null);
      })
      .catch((e) => {
        if (seq !== memoriesReq.current) return;
        setMemoriesError(errorMessage(e));
      });
  }, []);

  const loadTasks = useCallback(() => {
    if (!hasTauri()) return;
    const seq = ++tasksReq.current;
    void invoke<TaskRecord[]>("tasks_recent")
      .then((list) => {
        if (seq !== tasksReq.current) return;
        setTasks(list);
        setTasksError(null);
      })
      .catch((e) => {
        if (seq !== tasksReq.current) return;
        setTasksError(errorMessage(e));
      });
  }, []);

  useEffect(() => {
    void ensureWorkspaceFeeds();
    void startUpdatesFeed();
    void load();
    loadVoices();
    loadShortcutProblems();
  }, [loadShortcutProblems]);

  // «Юмор на восемьдесят» or a Telegram/Google bind changes the settings while this
  // window is open: reconcile backend updates without overwriting active typing.
  const latest = useRef<{ view: SettingsView | null; draft: Settings | null }>({ view: null, draft: null });
  latest.current = { view, draft };

  const persistSettings = useCallback(
    async (snapshot: Settings) => {
      if (hasTauri()) {
        await invoke("settings_save", { settings: snapshot });
        setView((cur) => (cur ? { ...cur, settings: structuredClone(snapshot) } : cur));
        loadShortcutProblems();
      } else {
        setView((cur) => (cur ? { ...cur, settings: structuredClone(snapshot) } : cur));
        usePrefs.getState().setSkin(snapshot.appearance.skin);
      }
    },
    [loadShortcutProblems],
  );

  const autoSaverRef = useRef<SettingsAutoSaver<Settings> | null>(null);
  if (!autoSaverRef.current) {
    autoSaverRef.current = new SettingsAutoSaver<Settings>({
      persist: (snapshot) => persistSettings(snapshot),
      formatError: errorMessage,
      onStatusChange: (next) => setAutoSave(next),
      onCommitted: () => {
        setHappy(true);
        window.clearTimeout(happyTimer.current);
        happyTimer.current = window.setTimeout(() => setHappy(false), 1600);
      },
    });
  }

  useEffect(
    () => () => {
      autoSaverRef.current?.dispose();
    },
    [],
  );

  const flushPendingSave = useCallback(() => autoSaverRef.current?.flush() ?? Promise.resolve(true), []);
  const retrySave = useCallback(() => autoSaverRef.current?.retry() ?? Promise.resolve(false), []);

  const handleClose = useCallback(async () => {
    if (closingRef.current) return;
    closingRef.current = true;
    try {
      await flushPendingSave();
    } finally {
      if (hasTauri()) {
        try {
          await getCurrentWindow().close();
        } catch {
          /* ignore in browser preview */
        }
      }
      closingRef.current = false;
    }
  }, [flushPendingSave]);

  useEffect(() => {
    const onBeforeUnload = () => {
      if (autoSaverRef.current?.hasPendingOrInFlight()) {
        void flushPendingSave();
      }
    };
    window.addEventListener("beforeunload", onBeforeUnload);

    if (!hasTauri()) {
      return () => window.removeEventListener("beforeunload", onBeforeUnload);
    }

    let unlisten: (() => void) | undefined;
    try {
      const win = getCurrentWindow();
      void win
        .onCloseRequested(async (event) => {
          if (closingRef.current) return;
          if (!autoSaverRef.current?.hasPendingOrInFlight()) return;
          event.preventDefault();
          closingRef.current = true;
          try {
            await flushPendingSave();
          } finally {
            try {
              await win.close();
            } catch {
              /* ignore */
            }
            closingRef.current = false;
          }
        })
        .then((fn) => {
          unlisten = fn;
        })
        .catch(() => {});
    } catch {
      /* ignore in browser preview */
    }

    return () => {
      window.removeEventListener("beforeunload", onBeforeUnload);
      unlisten?.();
    };
  }, [flushPendingSave]);

  useEffect(() => {
    if (!hasTauri()) return;
    const offSettings = listen("settings:changed", () => {
      void invoke<SettingsView>("settings_get")
        .then((v) => {
          const norm = normalizeSettingsView(v);
          const { view: old, draft: cur } = latest.current;
          const saver = autoSaverRef.current;
          const active = document.activeElement;
          const hasFocusedInput = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement;
          const prevCommitted = saver?.getLastCommitted() ?? old?.settings ?? null;

          setView(norm);
          if (!saver?.isBusy()) {
            saver?.markCommitted(norm.settings);
          }

          const { nextDraft, changed } = reconcileExternalSettings(prevCommitted, norm.settings, cur, {
            hasLocalPending: saver?.isBusy() ?? false,
            hasFocusedInput,
          });
          if (changed) {
            latest.current = { ...latest.current, draft: nextDraft };
            setDraft(nextDraft);
          }
        })
        .catch((e) => notify("error", `Не удалось обновить настройки: ${errorMessage(e)}`));
    });
    const offLearn = listen("learn:changed", () => {
      loadMemories();
    });
    const offGeminiUsage = listen<GeminiUsage>("voice:gemini-usage", ({ payload }) => {
      setView((current) => current && { ...current, geminiUsage: payload });
    });
    const offShortcutProblems = listen<ShortcutProblem[]>("shortcuts:problems", ({ payload }) => {
      setShortcutProblems(Array.isArray(payload) ? payload : []);
      setShortcutError(null);
    });
    const offNavigate = listen<string | SettingsNavigatePayload>("settings:navigate", ({ payload }) => {
      const rawSection = typeof payload === "string" ? payload : (payload?.section ?? null);
      const target = rawSection ? parseSectionParam(rawSection) : null;
      if (target) {
        setNavQuery("");
        setSection(target);
      }
      if (typeof payload !== "string" && payload?.focus) {
        setFocusTarget(payload.focus);
      }
    });
    return () => {
      void offSettings.then((f) => f());
      void offLearn.then((f) => f());
      void offGeminiUsage.then((f) => f());
      void offShortcutProblems.then((f) => f());
      void offNavigate.then((f) => f());
    };
  }, [notify, loadMemories]);

  useEffect(() => {
    if (!hasTauri()) return;
    if (section === "memory") {
      loadMemories();
      loadTasks();
    }
    if (section === "voice") {
      refreshDevices();
    }
  }, [section, refreshDevices, loadMemories, loadTasks]);

  useEffect(() => {
    if (progress?.state === "done") loadVoices();
  }, [progress]);

  const [demoMood, setDemoMood] = useState<EyeMood | null>(null);
  const [demoActivity, setDemoActivity] = useState<Activity | null>(null);
  const navGroups = useMemo(() => filterNavGroups(navQuery), [navQuery]);
  const set = useCallback((patch: (s: Settings) => Settings, mode: SaveMode = "immediate") => {
    const cur = latest.current.draft;
    if (!cur) return;
    const next = patch(structuredClone(cur));
    latest.current = { ...latest.current, draft: next };
    setDraft(next);
    autoSaverRef.current?.schedule(next, mode);
  }, []);
  const offlineVoiceAssets = models.filter(
    (m) => m.id === "gigaam-v4" || m.id === "silero-vad" || m.id === "supertonic-3",
  );
  const offlineVoiceReady =
    offlineVoiceAssets.length === 3 &&
    offlineVoiceAssets.every((m) => m.installed || offlinePackDoneIds.includes(m.id));
  const offlineVoiceSize = offlineVoiceAssets
    .filter((m) => !m.installed && !offlinePackDoneIds.includes(m.id))
    .reduce((sum, m) => sum + m.size, 0);
  const offlineVoiceTotalSize = offlineVoiceAssets.reduce((sum, m) => sum + m.size, 0);
  const offlineVoiceDoneSize = offlineVoiceAssets.reduce((sum, m) => {
    if (m.installed || offlinePackDoneIds.includes(m.id)) return sum + m.size;
    if (offlinePackActive && progress?.id === m.id && progress.state === "downloading")
      return sum + Math.min(progress.done, m.size);
    return sum;
  }, 0);
  const offlineVoicePercent =
    offlinePackActive && offlineVoiceTotalSize > 0
      ? Math.min(100, Math.floor((offlineVoiceDoneSize / offlineVoiceTotalSize) * 100))
      : null;
  const offlineVoiceError =
    !offlinePackActive && progress?.state === "error" && offlineVoiceAssets.some((m) => m.id === progress.id)
      ? "Не удалось скачать голосовой пакет. Проверьте интернет и попробуйте ещё раз."
      : null;
  const useOfflineModel = useCallback(
    (model: string) => {
      const supertonicVoice = ttsVoices.find((voice) => voice.id.startsWith("supertonic-3:"))?.id;
      const localVoice = supertonicVoice ?? ttsVoices.find((voice) => LOCAL_TTS_ID.test(voice.id))?.id;
      set((current) => ({
        ...current,
        provider: selectOfflineOllamaProvider(current.provider, model),
        voice: {
          ...current.voice,
          engine: "local",
          cloudStt: false,
          ttsVoice: localVoice ?? LOCAL_AUTO_VOICE,
        },
      }));
      notify(
        offlineVoiceReady ? "ok" : "info",
        offlineVoiceReady ? "Офлайн-модель выбрана." : OFFLINE_MODEL_NEEDS_PACK,
      );
    },
    [notify, offlineVoiceReady, set, ttsVoices],
  );

  const patchProvider = useCallback(
    (patch: Partial<Settings["provider"]>, mode: SaveMode = "immediate") =>
      set((current) => ({ ...current, provider: { ...current.provider, ...patch } }), mode),
    [set],
  );

  useEffect(() => {
    if (!offlineVoiceReady) return;
    setStatus((current) =>
      current?.text === OFFLINE_MODEL_NEEDS_PACK ? { tone: "info", text: OFFLINE_MODEL_PACK_READY } : current,
    );
  }, [offlineVoiceReady]);

  useEffect(() => {
    if (offlineVoiceCompletion === 0 || handledOfflineVoiceCompletion.current === offlineVoiceCompletion) return;
    const supertonicVoice = ttsVoices.find((voice) => voice.id.startsWith("supertonic-3:"))?.id;
    // The voice list is reloaded asynchronously after the model event. Keep
    // the completion pending until Supertonic is visible there.
    if (!supertonicVoice) return;
    handledOfflineVoiceCompletion.current = offlineVoiceCompletion;
    const cur = latest.current.draft;
    if (!cur) return;
    const nextVoice = offlineVoiceAfterPackDownload(cur.provider.model, cur.voice.ttsVoice, supertonicVoice);
    if (nextVoice !== cur.voice.ttsVoice) {
      set((d) => ({ ...d, voice: { ...d.voice, ttsVoice: nextVoice } }), "immediate");
    }
  }, [offlineVoiceCompletion, set, ttsVoices]);

  const missingGeminiKey = Boolean(
    section === "voice" &&
      view &&
      draft &&
      !(draft.provider.mode === "local" || draft.provider.model.trim().toLowerCase().startsWith("jarvis-qwen")) &&
      draft.voice.engine === "gemini-live" &&
      !view.hasGeminiKey,
  );

  useEffect(() => {
    if (status?.text) {
      announce(status.text, status.tone === "error" ? "assertive" : "polite");
    }
  }, [status, announce]);

  useEffect(() => {
    if (missingGeminiKey) {
      announce("Добавьте ключ Gemini в разделе «Режим работы» или ниже, в «Облачной озвучке».", "assertive");
    }
  }, [missingGeminiKey, announce]);

  const shortcutErrorText = shortcutProblems
    .map((p) => (typeof p === "string" ? p : `${p.action}: ${p.reason}`))
    .join(". ");
  useEffect(() => {
    if (shortcutErrorText) {
      announce(shortcutErrorText, "assertive");
    }
  }, [shortcutErrorText, announce]);

  if (!view || !draft) {
    return (
      <div className="settings-loading" role="status" aria-live="polite">
        <div className="settings-loading-inner">
          <span className="settings-loading-dot" aria-hidden="true" />
          <span>Загружаю настройки…</span>
        </div>
      </div>
    );
  }

  const vy = draft.persona.address === "vy";
  const preset = view.presets.find((p) => p.id === draft.provider.preset) ?? view.presets[0]!;
  const mode = draft.provider.mode;
  const providerOrigin = apiOrigin(draft.provider.baseUrl.trim() || preset.baseUrl);
  const sharedGeminiKey =
    draft.provider.preset === "auto" ||
    (draft.provider.preset === "gemini" && providerOrigin === "https://generativelanguage.googleapis.com");
  const compact = draft.provider.model.trim().toLowerCase().startsWith("jarvis-qwen");
  const offlineSpeech = mode === "local" || compact;
  const liveSpeech =
    !offlineSpeech && (draft.voice.engine === "gemini-live" || (draft.voice.engine === "auto" && view.hasGeminiKey));
  const current = SECTIONS.find((s) => s.id === section)!;

  const activeCurated = CURATED_EDGE_VOICES.find((v) => v.id === draft.voice.ttsVoice);
  const selectedOfflineVoice = activeCurated
    ? undefined
    : ttsVoices.find((v) => v.id === draft.voice.ttsVoice && !CLOUD_TTS_ID.test(v.id));
  const voiceName =
    activeCurated?.shortName ??
    ttsVoices.find((v) => v.id === draft.voice.ttsVoice)?.name ??
    (draft.voice.ttsVoice === LOCAL_AUTO_VOICE ? "Автовыбор на компьютере" : draft.voice.ttsVoice || "Автовыбор");

  const mood: EyeMood =
    demoMood ??
    (preview.playing || ttsSpeaking
      ? "speaking"
      : happy
        ? "happy"
        : busy || updates.checking
          ? "thinking"
          : "attentive");

  const showMood = (m: EyeMood) => {
    window.clearTimeout(demoTimer.current);
    setDemoActivity(null);
    setDemoMood(m);
    demoTimer.current = window.setTimeout(() => setDemoMood(null), 2600);
  };
  const showActivity = (a: Activity) => {
    window.clearTimeout(demoTimer.current);
    setDemoMood("thinking");
    setDemoActivity(a);
    demoTimer.current = window.setTimeout(() => {
      setDemoMood(null);
      setDemoActivity(null);
    }, 3200);
  };

  const selectCloudVoice = (id: string) => set((s) => ({ ...s, voice: { ...s.voice, ttsVoice: id } }));

  const test = async () => {
    setBusy(true);
    notify("info", "Проверяю подключение…");
    try {
      const r = await invoke<{ latencyMs: number; model: string; reply: string | null }>("provider_test", {
        settings: draft,
      });
      notify(
        "ok",
        r.reply === null
          ? `Подключение к ${r.model} подтверждено (${r.latencyMs} мс): модель израсходовала лимит проверки на рассуждение.`
          : `Модель ${r.model} ответила «${r.reply}» за ${r.latencyMs} мс`,
      );
    } catch (e) {
      notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const toggleFullControlLive = async (enabled: boolean) => {
    const applyLocal = (val: boolean) => {
      const cur = latest.current.draft;
      if (!cur) return;
      const next = { ...cur, agent: { ...cur.agent, fullControl: val } };
      latest.current = { ...latest.current, draft: next };
      setDraft(next);
    };
    applyLocal(enabled);
    try {
      await workspaceIpc.agent.setFullControl(enabled);
      setView((cur) =>
        cur ? { ...cur, settings: { ...cur.settings, agent: { ...cur.settings.agent, fullControl: enabled } } } : cur,
      );
      autoSaverRef.current?.patchPending((s) => ({ ...s, agent: { ...s.agent, fullControl: enabled } }));
      notify("ok", enabled ? "Автопилот включён" : "Автопилот выключен");
    } catch (e) {
      applyLocal(!enabled);
      notify("error", errorMessage(e));
    }
  };

  const ttsModels = models.filter((m) => m.kind === "tts");
  const sttModels = models.filter(
    (m) => m.kind === "vad" || (m.kind === "stt" && (m.id !== "gigaam-v3" || m.installed)),
  );
  const nonEdgeVoices = [
    { id: LOCAL_AUTO_VOICE, name: "Автовыбор на компьютере" },
    ...ttsVoices.filter((v) => LOCAL_TTS_ID.test(v.id)),
  ];
  const extraVoiceChoices = ttsVoices.filter(
    (v) =>
      !CURATED_EDGE_VOICES.some((edge) => edge.id === v.id) &&
      !LOCAL_TTS_ID.test(v.id) &&
      (!mode || (mode === "own" && /^(gemini|azure|eleven):/.test(v.id))),
  );
  const voiceChoices = [...nonEdgeVoices, ...(!offlineSpeech ? extraVoiceChoices : [])];
  const rateMin = /^(eleven|yandex):/.test(draft.voice.ttsVoice) ? 0.7 : 0.6;
  const rateMax = draft.voice.ttsVoice.startsWith("eleven:")
    ? 1.2
    : draft.voice.ttsVoice.startsWith("yandex:")
      ? 1.4
      : 1.8;
  const shownRate = Math.max(rateMin, Math.min(rateMax, draft.voice.ttsRate));
  const previewOpts = { outputDevice: draft.voice.outputDevice, localOnly: offlineSpeech };
  const samplePreviewBlocked = !samplePhrase.trim() || (offlineSpeech && CLOUD_TTS_ID.test(draft.voice.ttsVoice));

  return (
    <MotionConfig reducedMotion={draft.reduceMotion ? "always" : "user"}>
      <div
        className="settings"
        data-motion={draft.reduceMotion ? "reduce" : undefined}
        data-skin={draft.appearance.skin}
        style={skinCssVars(draft.appearance.skin)}
      >
        <TitleBar onClose={() => void handleClose()} />
        <aside className="rail">
          <Face
            mood={mood}
            skin={draft.appearance.skin}
            activity={demoActivity}
            level={preview.level}
            caption={
              <>
                <strong>Джарвис</strong>
                <span>{updates.status ? `версия ${updates.status.current}` : voiceName}</span>
              </>
            }
          />
          <div className="rail-search">
            <Icon name="search" size={14} className="rail-search-icon" />
            <input
              type="text"
              className="rail-search-input"
              value={navQuery}
              placeholder="Поиск настроек…"
              aria-label="Поиск настроек"
              onChange={(e) => setNavQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape" && navQuery) {
                  e.preventDefault();
                  setNavQuery("");
                }
              }}
            />
            {navQuery && (
              <button
                type="button"
                className="rail-search-clear"
                aria-label="Очистить поиск"
                onClick={() => setNavQuery("")}
              >
                <Icon name="close" size={12} />
              </button>
            )}
          </div>
          <nav className="nav" aria-label="Разделы">
            {navGroups.length === 0 ? (
              <p className="nav-empty">Ничего не нашлось</p>
            ) : (
              navGroups.map((g) => (
                <div key={g.id} className="nav-group">
                  <div className="nav-group-title">{g.label}</div>
                  <div className="nav-group-list">
                    {g.sections.map((s) => (
                      <button
                        key={s.id}
                        type="button"
                        className={`nav-item${section === s.id ? " is-active" : ""}`}
                        aria-current={section === s.id ? "page" : undefined}
                        onClick={() => setSection(s.id)}
                      >
                        {section === s.id && (
                          <motion.span
                            layoutId="nav-mark"
                            className="nav-mark"
                            transition={{ type: "spring", stiffness: 520, damping: 40 }}
                          />
                        )}
                        <Icon name={s.icon} size={16} className="nav-icon" />
                        <span>{s.label}</span>
                      </button>
                    ))}
                  </div>
                </div>
              ))
            )}
          </nav>
        </aside>

        <main className="page">
          <div
            className="page-scroll"
            ref={scrollRef}
            onBlur={(e) => {
              if (
                (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) &&
                autoSaverRef.current?.hasPendingOrInFlight()
              ) {
                void flushPendingSave();
              }
            }}
          >
            <header className="page-head" key={section}>
              <h1>{current.label}</h1>
              <p className="says">{current.hint}</p>
            </header>

            {section === "persona" && (
              <>
                <Group title="Облик">
                  <SkinGallery
                    value={draft.appearance.skin}
                    reduceMotion={draft.reduceMotion}
                    onChange={(skin) => set((s) => ({ ...s, appearance: { ...s.appearance, skin } }))}
                  />
                </Group>
                <Group title="Мимика">
                  <p className="note">Нажмите — лицо слева покажет выражение. Двойной клик по глазам — «тык».</p>
                  <div className="expr-grid">
                    {EMOTES.map((e) => (
                      <button key={e.id} className="expr-chip" onClick={() => emote(e.id)}>
                        {e.label}
                      </button>
                    ))}
                  </div>
                  <div className="expr-caption">Пока работает</div>
                  <div className="expr-grid">
                    {ACTIVITIES.map((a) => (
                      <button key={a.id} className="expr-chip" onClick={() => showActivity(a.id)}>
                        {a.label}
                      </button>
                    ))}
                  </div>
                  <div className="expr-caption">Состояния</div>
                  <div className="expr-grid">
                    {(
                      [
                        ["thinking", "Думает"],
                        ["listening", "Слушает"],
                        ["happy", "Радость"],
                        ["error", "Ошибка"],
                        ["sleep", "Сон"],
                      ] as [EyeMood, string][]
                    ).map(([m, label]) => (
                      <button key={m} className="expr-chip" onClick={() => showMood(m)}>
                        {label}
                      </button>
                    ))}
                  </div>
                </Group>
                <Group>
                  <Row
                    label={tone(vy, "Как вас зовут", "Как тебя зовут")}
                    hint="Я буду иногда обращаться по имени — не в каждой фразе."
                  >
                    <input
                      value={draft.persona.userName}
                      placeholder="Имя"
                      spellCheck={false}
                      onChange={(e) =>
                        set((s) => ({ ...s, persona: { ...s.persona, userName: e.target.value } }), "debounced")
                      }
                    />
                  </Row>
                  <Row label="Обращение">
                    <Segmented
                      label="Обращение"
                      value={draft.persona.address}
                      options={[
                        { id: "ty", label: "на «ты»" },
                        { id: "vy", label: "на «вы»" },
                      ]}
                      onChange={(v) => set((s) => ({ ...s, persona: { ...s.persona, address: v } }))}
                    />
                  </Row>
                </Group>
                <Group title="Манера разговора">
                  <div className="styles" role="radiogroup" aria-label="Манера разговора">
                    {STYLES.map((st) => {
                      const on = draft.persona.style === st.id;
                      const sample = vy ? st.sample[1] : st.sample[0];
                      const pKey = `tts:${st.id}`;
                      return (
                        <div key={st.id} className={`style${on ? " is-on" : ""}`}>
                          <button
                            role="radio"
                            aria-checked={on}
                            className="style-pick"
                            onClick={() => set((s) => ({ ...s, persona: { ...s.persona, style: st.id } }))}
                          >
                            <span className="style-label">{st.label}</span>
                            <span className="style-sample">«{sample}»</span>
                          </button>
                          <button
                            className="play"
                            aria-label={`Послушать: ${st.label}`}
                            onClick={() =>
                              preview.playing === pKey
                                ? preview.stop()
                                : void preview.play(
                                    st.id,
                                    draft.voice.ttsVoice,
                                    draft.voice.ttsRate,
                                    sample,
                                    previewOpts,
                                  )
                            }
                          >
                            {preview.playing === pKey ? <span className="play-stop" /> : <span className="play-tri" />}
                          </button>
                        </div>
                      );
                    })}
                  </div>
                  <Row
                    label={`Юмор: ${draft.persona.humor}%`}
                    hint={`${humorHint(draft.persona.humor)} Можно сказать и голосом: «юмор на восемьдесят процентов».`}
                  >
                    <div className="inline">
                      <input
                        className="slider"
                        type="range"
                        min={0}
                        max={100}
                        step={5}
                        value={draft.persona.humor}
                        aria-label="Уровень юмора"
                        onChange={(e) =>
                          set((s) => ({ ...s, persona: { ...s.persona, humor: Number(e.target.value) } }), "debounced")
                        }
                      />
                      <span className="slider-readout mono">{draft.persona.humor}%</span>
                    </div>
                  </Row>
                  <p className="note">
                    Я разговариваю не только о задачах: можно просто поболтать о дне, фильмах, идеях. Что{" "}
                    {tone(vy, "вы расскажете", "ты расскажешь")} о себе, я запомню — список в разделе «Память».
                  </p>
                </Group>
                <Group title="Знакомство">
                  <Row
                    label="Настройка профиля и голоса"
                    hint="Имя, обращение, цели, ритм дня и проверка микрофона — в одном коротком окне."
                  >
                    <button
                      type="button"
                      className="btn"
                      onClick={() => {
                        if (hasTauri()) {
                          void invoke("welcome_open").catch((e) => notify("error", errorMessage(e)));
                        } else {
                          notify("info", "Окно знакомства открывается в приложении");
                        }
                      }}
                    >
                      Пройти знакомство заново
                    </button>
                  </Row>
                </Group>
              </>
            )}

            {section === "voice" && (
              <>
                <div className="subtabs" role="tablist" aria-label="Разделы голоса">
                  {VOICE_SUBTABS.map((t) => {
                    const active = voiceTab === t.id;
                    return (
                      <button
                        key={t.id}
                        type="button"
                        role="tab"
                        aria-selected={active}
                        className={`subtab${active ? " is-active" : ""}`}
                        onClick={() => setVoiceTab(t.id)}
                      >
                        {t.label}
                      </button>
                    );
                  })}
                </div>

                {voiceTab === "playback" && (
                  <>
                    <section className="tts-studio-card" aria-label="Голос">
                      <div className="tts-studio-head">
                        <div className="tts-studio-title-wrap">
                          <h2 className="tts-studio-title">Голос Джарвиса</h2>
                          <p className="tts-studio-desc">
                            {liveSpeech
                              ? "Этот голос читает ответы в чате. В разговоре Gemini Live использует свой голос."
                              : `${tone(vy, "Выберите", "Выбери")} голос для разговора и чтения ответов в чате. Прослушать можно сразу, без сохранения.`}
                          </p>
                        </div>
                      </div>

                      <div className="tts-hd-grid" role="radiogroup" aria-label="Голоса Джарвиса">
                        {selectedOfflineVoice && (
                          <div className="tts-hd-card tts-hd-card--offline is-selected">
                            <button
                              type="button"
                              role="radio"
                              aria-checked="true"
                              className="tts-hd-pick"
                              onClick={() =>
                                set((s) => ({ ...s, voice: { ...s.voice, ttsVoice: selectedOfflineVoice.id } }))
                              }
                            >
                              <div className="tts-hd-top">
                                <span className="tts-hd-mark" />
                                <span className="tts-hd-name">
                                  {selectedOfflineVoice.name.replace(/\s*\([^)]*\)$/, "")}
                                </span>
                                <span className="tts-hd-badge">Офлайн</span>
                              </div>
                              <div className="tts-hd-desc">Говорит на этом компьютере без интернета.</div>
                            </button>
                            <button
                              type="button"
                              className={`tts-hd-play${preview.playing === "tts:hd-offline" ? " is-playing" : ""}`}
                              aria-label={
                                preview.playing === "tts:hd-offline"
                                  ? "Остановить офлайн-голос"
                                  : "Прослушать офлайн-голос"
                              }
                              onClick={() =>
                                preview.playing === "tts:hd-offline"
                                  ? preview.stop()
                                  : void preview.play(
                                      "hd-offline",
                                      selectedOfflineVoice.id,
                                      draft.voice.ttsRate,
                                      samplePhrase,
                                      previewOpts,
                                    )
                              }
                            >
                              {preview.playing === "tts:hd-offline" ? (
                                <>
                                  <LiveAudioBars active />
                                  <span>Стоп</span>
                                </>
                              ) : (
                                <>
                                  <WsIcon name="play" size={11} />
                                  <span>Тест</span>
                                </>
                              )}
                            </button>
                          </div>
                        )}
                        {!offlineSpeech &&
                          mode !== "own" &&
                          CURATED_EDGE_VOICES.map((cv) => {
                            const selected = draft.voice.ttsVoice === cv.id;
                            const pKey = `tts:hd-${cv.id}`;
                            const isPlayingThis = preview.playing === pKey;
                            return (
                              <div key={cv.id} className={`tts-hd-card${selected ? " is-selected" : ""}`}>
                                <button
                                  type="button"
                                  role="radio"
                                  aria-checked={selected}
                                  className="tts-hd-pick"
                                  onClick={() => set((s) => ({ ...s, voice: { ...s.voice, ttsVoice: cv.id } }))}
                                >
                                  <div className="tts-hd-top">
                                    <span className="tts-hd-mark" />
                                    <span className="tts-hd-name">{cv.shortName}</span>
                                    <span className="tts-hd-badge">{cv.badge}</span>
                                  </div>
                                  <div className="tts-hd-desc">{cv.desc}</div>
                                </button>
                                <button
                                  type="button"
                                  className={`tts-hd-play${isPlayingThis ? " is-playing" : ""}`}
                                  aria-label={
                                    isPlayingThis ? `Остановить ${cv.shortName}` : `Прослушать ${cv.shortName}`
                                  }
                                  onClick={() =>
                                    isPlayingThis
                                      ? preview.stop()
                                      : void preview.play(
                                          `hd-${cv.id}`,
                                          cv.id,
                                          draft.voice.ttsRate,
                                          samplePhrase,
                                          previewOpts,
                                        )
                                  }
                                >
                                  {isPlayingThis ? (
                                    <>
                                      <LiveAudioBars active />
                                      <span>Стоп</span>
                                    </>
                                  ) : (
                                    <>
                                      <WsIcon name="play" size={11} />
                                      <span>Тест</span>
                                    </>
                                  )}
                                </button>
                              </div>
                            );
                          })}
                      </div>

                      <div className="tts-bench-box">
                        <Row
                          label="Другие голоса"
                          hint="Скачанные и подключённые голоса. Прослушать можно сразу, до сохранения."
                        >
                          <select
                            aria-label="Другие голоса"
                            value={voiceChoices.some((v) => v.id === draft.voice.ttsVoice) ? draft.voice.ttsVoice : ""}
                            onChange={(e) => selectCloudVoice(e.target.value)}
                          >
                            <option value="" disabled>
                              Выберите голос
                            </option>
                            {voiceChoices.map((v) => (
                              <option key={v.id} value={v.id}>
                                {v.name}
                              </option>
                            ))}
                          </select>
                        </Row>
                        <div className="tts-bench-label-row">
                          <span className="tts-bench-label">Проверить</span>
                          <span className="tts-bench-active-voice mono">{voiceName}</span>
                        </div>
                        <div className="tts-bench-input-row">
                          <input
                            value={samplePhrase}
                            onChange={(e) => setSamplePhrase(e.target.value)}
                            placeholder="Фраза, которую я скажу…"
                            aria-label="Тестовая фраза для озвучки"
                          />
                          {ttsSpeaking || preview.playing ? (
                            <button type="button" className="btn tts-bench-stop-btn" onClick={() => preview.stop()}>
                              <LiveAudioBars active />
                              <span>Стоп</span>
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="btn btn-primary"
                              disabled={samplePreviewBlocked}
                              onClick={() =>
                                void preview.play(
                                  "studio-sample",
                                  draft.voice.ttsVoice,
                                  draft.voice.ttsRate,
                                  samplePhrase,
                                  previewOpts,
                                )
                              }
                            >
                              <WsIcon name="speaker" size={14} />
                              <span>Прослушать</span>
                            </button>
                          )}
                        </div>
                        {preview.error && <p className="error-text">{preview.error}</p>}
                      </div>
                    </section>

                    <Group title="Речь">
                      <Row label="Озвучивать ответы в чате" hint="Читать вслух ответы, написанные в чате.">
                        <Switch
                          label="Озвучивать ответы в чате"
                          checked={draft.voice.autoSpeakReplies}
                          onChange={(v) => set((s) => ({ ...s, voice: { ...s.voice, autoSpeakReplies: v } }))}
                        />
                      </Row>
                      <Row
                        label="Скорость речи"
                        hint={
                          liveSpeech
                            ? "Темп разговора Gemini Live задаёт Google."
                            : "Доступный диапазон зависит от выбранного голоса."
                        }
                      >
                        <div className="inline">
                          <input
                            className="slider"
                            type="range"
                            min={rateMin}
                            max={rateMax}
                            step={0.05}
                            value={shownRate}
                            disabled={draft.voice.ttsVoice.startsWith("gemini:")}
                            aria-label="Скорость речи"
                            onChange={(e) =>
                              set(
                                (s) => ({ ...s, voice: { ...s.voice, ttsRate: Number(e.target.value) } }),
                                "debounced",
                              )
                            }
                          />
                          <span className="slider-readout mono">
                            {draft.voice.ttsVoice.startsWith("gemini:")
                              ? "Gemini задаёт сам"
                              : `${shownRate.toFixed(2).replace(".", ",")}×`}
                          </span>
                        </div>
                      </Row>
                      <p className="note">
                        Громкость регулируется в системном микшере. Чтобы прервать голосовой ответ, начните говорить;
                        Джарвис отличает речь от фоновых звуков.
                      </p>
                    </Group>
                  </>
                )}

                {voiceTab === "conversation" && (
                  <>
                    <Group title="Что используется">
                      <Row
                        label="Режим работы"
                        hint={
                          mode
                            ? MODE_HINTS[mode]
                            : "Модель и голос настроены отдельно. Их можно объединить одним режимом."
                        }
                      >
                        <button type="button" className="btn" onClick={() => setSection("model")}>
                          Сменить режим
                        </button>
                      </Row>
                      <Row
                        label="Распознавание"
                        hint={
                          liveSpeech
                            ? "Разговор идёт через Google. Для отклика на имя нужны локальные модели."
                            : "Для разговора нужны GigaAM и Silero VAD, даже если подключено облако."
                        }
                      >
                        <span>
                          {liveSpeech
                            ? view.hasGeminiKey
                              ? "Gemini Live: ключ сохранён"
                              : "Gemini Live: нет ключа"
                            : offlineSpeech || !draft.voice.cloudStt
                              ? "На компьютере"
                              : "На компьютере + Jarvis Cloud"}
                        </span>
                      </Row>
                      <Row
                        label="Голосовые модели"
                        hint="GigaAM и Silero VAD нужны, чтобы слышать вас. Supertonic отвечает голосом без сети."
                      >
                        <span>
                          {offlineVoiceAssets.length === 0
                            ? "Статус недоступен"
                            : offlineVoiceReady
                              ? "Пакет скачан"
                              : "Пакет скачан не полностью"}
                        </span>
                      </Row>
                      <p className="note">
                        Изменения применяются после «Сохранить». При смене режима, устройств или параметров Gemini Live
                        текущий разговор перезапускается.
                      </p>
                    </Group>

                    <Group title="Разговор">
                      <Row
                        label="Голосовой режим"
                        hint={`${draft.shortcuts.voice || "Горячая клавиша"} или кнопка микрофона на острове.`}
                      >
                        <Switch
                          label="Голосовой режим"
                          checked={draft.voice.enabled}
                          onChange={(v) => set((s) => ({ ...s, voice: { ...s.voice, enabled: v } }))}
                        />
                      </Row>
                      {(!mode || mode === "own") && !offlineSpeech && (
                        <Row
                          label="Как разговаривать"
                          hint={
                            draft.voice.engine === "auto"
                              ? "С ключом используется Gemini Live, без ключа речь распознаётся на компьютере."
                              : draft.voice.engine === "gemini-live"
                                ? "Gemini Live: микрофон передаёт звук в Google. Нужен ключ Google AI Studio."
                                : "Обычный: речь распознаётся на компьютере, отвечает выбранная модель, говорит выбранный голос."
                          }
                        >
                          <Segmented
                            label="Как разговаривать"
                            value={draft.voice.engine}
                            options={[
                              ...(!mode ? [{ id: "auto" as const, label: "Авто" }] : []),
                              { id: "local", label: "Обычный" },
                              { id: "gemini-live", label: "Gemini Live" },
                            ]}
                            onChange={(engine) => set((s) => ({ ...s, voice: { ...s.voice, engine } }))}
                          />
                        </Row>
                      )}
                      {liveSpeech && (
                        <>
                          {!view.hasGeminiKey && (
                            <p className="error-text">
                              Добавьте ключ Gemini в разделе «Режим работы» или ниже, в «Облачной озвучке».
                            </p>
                          )}
                          <Row label="Модель Live">
                            <select
                              value={draft.voice.liveModel ?? "gemini-4-live"}
                              onChange={(e) => set((s) => ({ ...s, voice: { ...s.voice, liveModel: e.target.value } }))}
                            >
                              {LIVE_MODELS.map((m) => (
                                <option key={m.id} value={m.id}>
                                  {m.label}
                                </option>
                              ))}
                            </select>
                          </Row>
                          <Row
                            label="Голос Live"
                            hint="Свой голос живого разговора: Gemini говорит им сам, без отдельного синтеза."
                          >
                            <select
                              value={draft.voice.liveVoice ?? "Charon"}
                              onChange={(e) => set((s) => ({ ...s, voice: { ...s.voice, liveVoice: e.target.value } }))}
                            >
                              {LIVE_VOICES.map((v) => (
                                <option key={v.id} value={v.id}>
                                  {v.label}
                                </option>
                              ))}
                            </select>
                          </Row>
                        </>
                      )}
                      {liveSpeech && view.geminiUsage && (
                        <Row label="Токены Gemini Live" hint="Последний отчёт Google, не остаток квоты.">
                          <div>
                            Вход:{" "}
                            {liveTokenBreakdown(
                              view.geminiUsage.promptTokenCount,
                              view.geminiUsage.promptTokensDetails,
                            )}
                            <br />
                            Ответ:{" "}
                            {liveTokenBreakdown(
                              view.geminiUsage.responseTokenCount,
                              view.geminiUsage.responseTokensDetails,
                            )}
                            <br />
                            Рассуждение: {view.geminiUsage.thoughtsTokenCount} · Всего:{" "}
                            {view.geminiUsage.totalTokenCount}
                          </div>
                        </Row>
                      )}
                      <Row
                        label="Откликаться на имя"
                        hint="Микрофон остаётся включённым и ждёт «Джарвис». Для этого нужны скачанные GigaAM и Silero VAD."
                      >
                        <Switch
                          label="Откликаться на имя"
                          checked={draft.voice.wakeWord}
                          onChange={(v) => set((s) => ({ ...s, voice: { ...s.voice, wakeWord: v } }))}
                        />
                      </Row>
                      {!liveSpeech && (
                        <Row
                          label="Приглушать музыку"
                          hint={`Пока ${tone(vy, "вы говорите", "ты говоришь")} с Джарвисом, остальные приложения звучат тише.`}
                        >
                          <Switch
                            label="Приглушать музыку"
                            checked={draft.voice.duckMedia}
                            onChange={(v) => set((s) => ({ ...s, voice: { ...s.voice, duckMedia: v } }))}
                          />
                        </Row>
                      )}
                      <Row
                        label="Обвести курсором, пока говорю"
                        hint={`Пока ${tone(vy, "задаёте", "задаёшь")} вопрос голосом, ${tone(vy, "обведите", "обведи")} нужный участок экрана кругом — он автоматически прикрепится к запросу.`}
                      >
                        <Switch
                          label="Обвести курсором, пока говорю"
                          checked={draft.voice.circleToAsk}
                          onChange={(v) => set((s) => ({ ...s, voice: { ...s.voice, circleToAsk: v } }))}
                        />
                      </Row>
                    </Group>

                    <Group title="Офлайн-пакет для голоса">
                      <Row
                        label="GigaAM v4 + Silero VAD + Supertonic 3"
                        hint="Одно скачивание для полностью локального голосового режима: распознавание речи, ожидание имени и нейросетевой голос без интернета."
                      >
                        <OfflinePackControl
                          assetsCount={offlineVoiceAssets.length}
                          ready={offlineVoiceReady}
                          active={offlinePackActive}
                          percent={offlineVoicePercent}
                          error={offlineVoiceError}
                          size={offlineVoiceSize}
                          onDownload={() => void downloadOfflinePack()}
                        />
                      </Row>
                    </Group>

                    <Group title="Распознавание речи">
                      {!mode && !offlineSpeech && !liveSpeech && (
                        <Row
                          label="Распознавание Яндекса"
                          hint="Готовая просьба уходит ещё и в SpeechKit через Jarvis Cloud, это бесплатно. Имя «Джарвис» слушает модель на компьютере, и она же отвечает, если сети нет."
                        >
                          <Switch
                            label="Распознавание Яндекса"
                            checked={draft.voice.cloudStt}
                            onChange={(v) => set((s) => ({ ...s, voice: { ...s.voice, cloudStt: v } }))}
                          />
                        </Row>
                      )}
                      {sttModels.map((m) => (
                        <Row
                          key={m.id}
                          label={m.label}
                          hint={
                            m.kind === "vad"
                              ? "Определяет начало и конец фразы на этом компьютере."
                              : m.id === "gigaam-v4"
                                ? "Лучшее локальное распознавание русской и английской речи. Нужна для голосового режима без интернета."
                                : "Запасная модель для старых установок; для новых лучше GigaAM v4."
                          }
                        >
                          <DownloadControl model={m} progress={progress} onDownload={() => void download(m.id)} />
                        </Row>
                      ))}
                    </Group>

                    <details className="more">
                      <summary>Дополнительные голоса для скачивания</summary>
                      {preview.error && <p className="error-text">{preview.error}</p>}
                      {ttsModels.some((m) => !m.installed) && (
                        <div className="packs">
                          {ttsModels
                            .filter((m) => !m.installed)
                            .map((m) => (
                              <Row key={m.id} label={m.label} hint="Офлайн-голос для работы без интернета.">
                                <DownloadControl model={m} progress={progress} onDownload={() => void download(m.id)} />
                              </Row>
                            ))}
                        </div>
                      )}
                    </details>

                    {!offlineSpeech && mode !== "cloud" && (
                      <details className="more">
                        <summary>Облачная озвучка</summary>
                        {!mode && (
                          <YandexVoice
                            has={view.hasYandexKey}
                            notify={notify}
                            onSaved={(id) => {
                              loadVoices();
                              void refreshStored();
                              void selectCloudVoice(id);
                            }}
                            onCleared={() => {
                              loadVoices();
                              void refreshStored();
                            }}
                          />
                        )}
                        {sharedGeminiKey ? (
                          <p className="note">
                            Ключ Gemini для модели, разговора и озвучки общий. Изменить его можно в разделе «Режим
                            работы».
                          </p>
                        ) : (
                          <KeyField
                            kind="gemini"
                            has={!!view.hasGeminiKey}
                            notify={notify}
                            onSaved={() => {
                              loadVoices();
                              void refreshStored();
                              selectCloudVoice("gemini:Charon");
                            }}
                            onCleared={() => {
                              loadVoices();
                              void refreshStored();
                            }}
                          />
                        )}
                        <ElevenVoice
                          has={view.hasElevenlabsKey}
                          notify={notify}
                          onSaved={(id) => {
                            loadVoices();
                            void refreshStored();
                            void selectCloudVoice(id);
                          }}
                          onCleared={() => {
                            loadVoices();
                            void refreshStored();
                          }}
                        />
                        <AzureVoice
                          has={view.hasAzureKey}
                          azureRegion={view.azureRegion}
                          notify={notify}
                          onSaved={(id) => {
                            loadVoices();
                            void refreshStored();
                            void selectCloudVoice(id);
                          }}
                          onCleared={() => {
                            loadVoices();
                            void refreshStored();
                          }}
                        />
                      </details>
                    )}
                  </>
                )}

                {voiceTab === "devices" && (
                  <>
                    <Group title="Устройства">
                      <Row label="Микрофон">
                        <div className="inline">
                          <select
                            value={draft.voice.inputDevice}
                            onChange={(e) => set((s) => ({ ...s, voice: { ...s.voice, inputDevice: e.target.value } }))}
                          >
                            <option value="">
                              По умолчанию{devices?.defaultInput ? ` (${devices.defaultInput})` : ""}
                            </option>
                            {draft.voice.inputDevice && !devices?.inputs.includes(draft.voice.inputDevice) && (
                              <option value={draft.voice.inputDevice}>{draft.voice.inputDevice} (отключено)</option>
                            )}
                            {devices?.inputs.map((d) => (
                              <option key={d} value={d}>
                                {d}
                              </option>
                            ))}
                          </select>
                          <button type="button" className="btn" onClick={refreshDevices}>
                            Обновить
                          </button>
                        </div>
                      </Row>
                      <Row
                        label="Вывод звука"
                        hint="Проверка сразу играет на выбранном устройстве — сохранять заранее не нужно."
                      >
                        <div className="inline">
                          <select
                            value={draft.voice.outputDevice}
                            onChange={(e) =>
                              set((s) => ({ ...s, voice: { ...s.voice, outputDevice: e.target.value } }))
                            }
                          >
                            <option value="">
                              По умолчанию{devices?.defaultOutput ? ` (${devices.defaultOutput})` : ""}
                            </option>
                            {draft.voice.outputDevice && !devices?.outputs.includes(draft.voice.outputDevice) && (
                              <option value={draft.voice.outputDevice}>{draft.voice.outputDevice} (отключено)</option>
                            )}
                            {devices?.outputs.map((d) => (
                              <option key={d} value={d}>
                                {d}
                              </option>
                            ))}
                          </select>
                          <button
                            type="button"
                            className="btn"
                            onClick={() =>
                              preview.playing === "tts:output-device"
                                ? preview.stop()
                                : void preview.play(
                                    "output-device",
                                    draft.voice.ttsVoice,
                                    draft.voice.ttsRate,
                                    samplePhrase,
                                    previewOpts,
                                  )
                            }
                          >
                            {preview.playing === "tts:output-device" ? (
                              <>
                                <LiveAudioBars active />
                                <span>Стоп</span>
                              </>
                            ) : (
                              <>
                                <WsIcon name="play" size={11} />
                                <span>Тест</span>
                              </>
                            )}
                          </button>
                        </div>
                      </Row>
                    </Group>

                    <MicCheck
                      value={{
                        inputDevice: draft.voice.inputDevice,
                        micGainMode: draft.voice.micGainMode,
                        micGainDb: draft.voice.micGainDb,
                        noiseSuppression: draft.voice.noiseSuppression,
                      }}
                      onChange={(patch, mode) => set((s) => ({ ...s, voice: { ...s.voice, ...patch } }), mode)}
                    />
                  </>
                )}
              </>
            )}

            {section === "model" && (
              <>
                <Group title="Режим работы">
                  <Row
                    label="Где работает Джарвис"
                    hint={
                      mode
                        ? MODE_HINTS[mode]
                        : `${tone(vy, "Выберите", "Выбери")} режим, чтобы настроить модель и голос вместе, или ${tone(vy, "оставьте", "оставь")} текущие настройки.`
                    }
                  >
                    <Segmented<AssistantMode | "">
                      label="Режим работы"
                      value={mode ?? ""}
                      options={[...MODES]}
                      onChange={(next) => {
                        if (next) set((s) => chooseMode(s, next, view.presets));
                      }}
                    />
                  </Row>
                  {offlineSpeech && (
                    <Row
                      label="Офлайн-пакет для голоса"
                      hint={`GigaAM v4 + Silero VAD + Supertonic 3 — ${tone(vy, "скачайте", "скачай")} прямо здесь, чтобы говорить и слышать без интернета.`}
                    >
                      <OfflinePackControl
                        assetsCount={offlineVoiceAssets.length}
                        ready={offlineVoiceReady}
                        active={offlinePackActive}
                        percent={offlineVoicePercent}
                        error={offlineVoiceError}
                        size={offlineVoiceSize}
                        onDownload={() => void downloadOfflinePack()}
                      />
                    </Row>
                  )}
                  <Row
                    label="Речь и микрофон"
                    hint={
                      mode === "cloud"
                        ? `Для распознавания на компьютере сначала ${tone(vy, "скачайте", "скачай")} модели.`
                        : "Здесь можно настроить голос, устройства и проверить микрофон."
                    }
                  >
                    <button type="button" className="btn" onClick={() => setSection("voice")}>
                      Настроить голос
                    </button>
                  </Row>
                </Group>
                <ModelSection
                  provider={draft.provider}
                  presets={presetsForMode(view.presets, mode)}
                  preset={preset}
                  hasLlmKey={view.hasLlmKey}
                  llmKeyMatchesOrigin={
                    view.hasLlmKey &&
                    (view.llmKeyOrigin === undefined
                      ? (view.llmKeyMatchesOrigin ?? true) &&
                        draft.provider.preset === view.settings.provider.preset &&
                        draft.provider.baseUrl.trim() === view.settings.provider.baseUrl.trim()
                      : !view.llmKeyOrigin || view.llmKeyOrigin === providerOrigin)
                  }
                  busy={busy}
                  onPatchProvider={patchProvider}
                  onTest={() => void test()}
                  onUseOfflineModel={useOfflineModel}
                  onChooseMode={(next) => set((s) => chooseMode(s, next, view.presets))}
                  qaMock={qaModelMock}
                  renderKeyField={(baseUrl) =>
                    sharedGeminiKey ? (
                      <KeyField
                        kind="gemini"
                        has={!!view.hasGeminiKey}
                        onSaved={() => void refreshStored()}
                        onCleared={() => void refreshStored()}
                        notify={notify}
                      />
                    ) : (
                      <KeyField
                        kind="llm"
                        has={view.hasLlmKey}
                        baseUrl={baseUrl}
                        onSaved={() => void refreshStored()}
                        onCleared={() => void refreshStored()}
                        notify={notify}
                      />
                    )
                  }
                />
              </>
            )}

            {section === "behaviour" && (
              <>
                <section className={`autopilot-hero-card${draft.agent.fullControl ? " is-on" : ""}`}>
                  <div className="autopilot-hero-main">
                    <div className="autopilot-hero-badge">
                      <WsIcon name="bolt" size={12} />
                      <span>Автопилот</span>
                    </div>
                    <h2>Полное управление</h2>
                    <p>
                      Окна, программы, файлы и таймеры без лишних вопросов. Удаление, покупки и отправку сообщений
                      Джарвис всё равно сначала покажет {tone(vy, "вам", "тебе")}.
                    </p>
                  </div>
                  <div className="autopilot-hero-switch">
                    <Switch
                      label="Полное управление (Автопилот)"
                      checked={draft.agent.fullControl}
                      onChange={(v) => void toggleFullControlLive(v)}
                    />
                  </div>
                </section>

                <Group title="Разрешения">
                  {!draft.agent.fullControl && (
                    <Row
                      label="Спрашивать перед изменениями"
                      hint="Чтение файлов, команды, меняющие проект, закрытие окон. Отправка сообщений, удаление и покупки подтверждаются всегда."
                    >
                      <Switch
                        label="Спрашивать перед изменениями"
                        checked={draft.agent.confirmModerate}
                        onChange={(v) => set((s) => ({ ...s, agent: { ...s.agent, confirmModerate: v } }))}
                      />
                    </Row>
                  )}
                  <Row
                    label="Второй курсор Джарвиса"
                    hint={`Джарвис сам управляет компьютером своим курсором: долетает до кнопки, кликает, печатает и прокручивает, а ${tone(vy, "ваша", "твоя")} мышь остаётся на месте. Рядом летит его мини-остров с глазками.`}
                  >
                    <Switch
                      label="Второй курсор Джарвиса"
                      checked={draft.agent.virtualCursor}
                      onChange={(v) => set((s) => ({ ...s, agent: { ...s.agent, virtualCursor: v } }))}
                    />
                  </Row>
                  <Row
                    label="Сводка дня"
                    hint="В первом разговоре за день Джарвис коротко скажет, что сегодня в календаре и напоминаниях."
                  >
                    <Switch
                      label="Сводка дня"
                      checked={draft.agent.morningBrief ?? true}
                      onChange={(v) => set((s) => ({ ...s, agent: { ...s.agent, morningBrief: v } }))}
                    />
                  </Row>
                  <Row
                    label="Папки проектов"
                    hint="По одной на строке: здесь Джарвис ищет код, отсюда берёт коммиты для «Стрика»."
                  >
                    <ListTextarea
                      className="mono"
                      rows={3}
                      values={draft.agent.projectRoots}
                      separator={"\n"}
                      spellCheck={false}
                      onChange={(projectRoots) =>
                        set((s) => ({ ...s, agent: { ...s.agent, projectRoots } }), "debounced")
                      }
                    />
                  </Row>
                </Group>
              </>
            )}

            {section === "skills" && (
              <>
                <div className="subtabs" role="tablist" aria-label="Сценарии и навыки">
                  {AUTOMATION_SUBTABS.map((t) => {
                    const active = automationTab === t.id;
                    return (
                      <button
                        key={t.id}
                        type="button"
                        role="tab"
                        aria-selected={active}
                        className={`subtab${active ? " is-active" : ""}`}
                        onClick={() => setAutomationTab(t.id)}
                      >
                        {t.label}
                      </button>
                    );
                  })}
                </div>
                {automationTab === "routines" ? (
                  <RoutinesSettingsManager notify={notify} />
                ) : (
                  <SkillsSection draft={draft} set={set} notify={notify} vy={vy} />
                )}
              </>
            )}
            {section === "mcp" && <McpSection notify={notify} vy={vy} />}
            {section === "mentor" && <MentorSection draft={draft} set={set} notify={notify} />}
            {section === "calendar" && <CalendarSection draft={draft} set={set} notify={notify} />}
            {section === "telegram" && <TelegramSection draft={draft} set={set} notify={notify} />}

            {section === "general" && (
              <>
                <Group title="Запуск">
                  <Row label={platformCopy.startup}>
                    <Switch
                      label={platformCopy.startup}
                      checked={draft.launchAtStartup}
                      onChange={(v) => set((s) => ({ ...s, launchAtStartup: v }))}
                    />
                  </Row>
                  <Row label="Меньше движения" hint="Мгновенные переходы вместо пружинной анимации.">
                    <Switch
                      label="Меньше движения"
                      checked={draft.reduceMotion}
                      onChange={(v) => set((s) => ({ ...s, reduceMotion: v }))}
                    />
                  </Row>
                </Group>

                <Group title="Обновления">
                  <Row
                    label={
                      updates.status?.available
                        ? `Доступна версия ${updates.status.available.version}`
                        : updates.error
                          ? "Не удалось проверить обновления"
                          : updates.status?.checkedAt
                            ? "Установлена последняя версия"
                            : "Проверка обновлений не выполнялась"
                    }
                    hint={
                      updates.error ??
                      (updates.progress
                        ? updates.progress.total
                          ? `Скачиваю — ${Math.round((updates.progress.downloaded / updates.progress.total) * 100)}%`
                          : "Скачиваю…"
                        : updates.status?.available
                          ? "Скачается, проверится подписью и установится, затем Джарвис перезапустится."
                          : updates.status
                            ? `Сейчас ${updates.status.current}${updates.status.checkedAt ? `, проверено в ${new Date(updates.status.checkedAt).toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}` : ""}`
                            : undefined)
                    }
                  >
                    {updates.status?.available ? (
                      <button
                        type="button"
                        className="btn btn-primary"
                        disabled={updates.progress !== null || updates.status.installing}
                        onClick={() => void updates.install()}
                      >
                        {updates.progress || updates.status.installing ? "Устанавливаю…" : "Обновить и перезапустить"}
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="btn"
                        disabled={updates.checking}
                        onClick={() => void updates.check()}
                      >
                        {updates.checking ? "Проверяю…" : "Проверить"}
                      </button>
                    )}
                  </Row>
                  <Row
                    label="Проверять автоматически"
                    hint={`Раз в шесть часов. Устанавливается только по ${tone(vy, "вашей", "твоей")} команде.`}
                  >
                    <Switch
                      label="Проверять обновления автоматически"
                      checked={draft.updates.autoCheck}
                      onChange={(v) => set((s) => ({ ...s, updates: { ...s.updates, autoCheck: v } }))}
                    />
                  </Row>
                </Group>

                <div ref={shortcutsGroupRef} className={shortcutsHighlight ? "shortcuts-focus-ring" : undefined}>
                  <Group title="Сочетания клавиш">
                    <Row
                      label="Открыть или свернуть чат"
                      hint={`${tone(vy, "Нажмите", "Нажми")} на поле и ${tone(vy, "задайте", "задай")} сочетание. Сочетания с ${platformCopy.shortcutReservedKey} заняты системой.`}
                    >
                      <ShortcutRecorder
                        action="workspace"
                        label="Открыть или свернуть чат"
                        value={draft.shortcuts.workspace}
                        defaultValue={DEFAULT_SHORTCUTS.workspace}
                        allShortcuts={draft.shortcuts}
                        activeProblem={shortcutProblems.find((p) => p.action === "workspace") ?? null}
                        onProbe={qaShortcutProbe}
                        inputRef={(el) => {
                          shortcutPadRefs.current.workspace = el;
                        }}
                        onChange={(next) => set((s) => ({ ...s, shortcuts: { ...s.shortcuts, workspace: next } }))}
                      />
                    </Row>
                    <Row label="Голосовой режим">
                      <ShortcutRecorder
                        action="voice"
                        label="Голосовой режим"
                        value={draft.shortcuts.voice}
                        defaultValue={DEFAULT_SHORTCUTS.voice}
                        allShortcuts={draft.shortcuts}
                        activeProblem={shortcutProblems.find((p) => p.action === "voice") ?? null}
                        onProbe={qaShortcutProbe}
                        inputRef={(el) => {
                          shortcutPadRefs.current.voice = el;
                        }}
                        onChange={(next) => set((s) => ({ ...s, shortcuts: { ...s.shortcuts, voice: next } }))}
                      />
                    </Row>
                    <Row
                      label="История буфера обмена"
                      hint="Открывает историю с поиском: Enter вставляет, Esc закрывает."
                    >
                      <ShortcutRecorder
                        action="clipboard"
                        label="История буфера обмена"
                        value={draft.shortcuts.clipboard}
                        defaultValue={DEFAULT_SHORTCUTS.clipboard}
                        allShortcuts={draft.shortcuts}
                        activeProblem={shortcutProblems.find((p) => p.action === "clipboard") ?? null}
                        onProbe={qaShortcutProbe}
                        inputRef={(el) => {
                          shortcutPadRefs.current.clipboard = el;
                        }}
                        onChange={(next) => set((s) => ({ ...s, shortcuts: { ...s.shortcuts, clipboard: next } }))}
                      />
                    </Row>
                    <Row
                      label="Спроси про область"
                      hint={`${tone(vy, "Выделите", "Выдели")} область экрана или ${tone(vy, "кликните", "кликни")} по окну, чтобы сразу задать вопрос.`}
                    >
                      <ShortcutRecorder
                        action="area"
                        label="Спроси про область"
                        value={draft.shortcuts.area}
                        defaultValue={DEFAULT_SHORTCUTS.area}
                        allShortcuts={draft.shortcuts}
                        activeProblem={shortcutProblems.find((p) => p.action === "area") ?? null}
                        onProbe={qaShortcutProbe}
                        inputRef={(el) => {
                          shortcutPadRefs.current.area = el;
                        }}
                        onChange={(next) => set((s) => ({ ...s, shortcuts: { ...s.shortcuts, area: next } }))}
                      />
                    </Row>
                  </Group>
                </div>
                {shortcutError && (
                  <AsyncErrorBanner
                    title="Не удалось проверить горячие клавиши"
                    detail={shortcutError}
                    onRetry={loadShortcutProblems}
                    compact
                  />
                )}
                {!shortcutError && shortcutProblems.length > 0 && (
                  <div className="callout">
                    {shortcutProblems.map((p) => (
                      <div key={`${p.action}:${p.shortcut}`}>
                        <strong>{p.label}:</strong> {p.reason}
                      </div>
                    ))}
                  </div>
                )}
                <Group title="О программе">
                  <Row label="Журнал" wide>
                    <div className="path-row">
                      <span className="value mono path">{view.logPath ?? "—"}</span>
                      <div className="path-actions">
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={!view.logPath}
                          onClick={() => void revealSupportPath("logs")}
                        >
                          Открыть папку
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={!view.logPath}
                          onClick={() => view.logPath && void copyText(view.logPath, "Путь к журналу скопирован")}
                        >
                          Копировать
                        </button>
                      </div>
                    </div>
                  </Row>
                  <Row label="Данные" wide>
                    <div className="path-row">
                      <span className="value mono path">{view.dataPath ?? "—"}</span>
                      <div className="path-actions">
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={!view.dataPath}
                          onClick={() => void revealSupportPath("data")}
                        >
                          Открыть папку
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={!view.dataPath}
                          onClick={() => view.dataPath && void copyText(view.dataPath, "Путь к данным скопирован")}
                        >
                          Копировать
                        </button>
                      </div>
                    </div>
                  </Row>
                  <Row
                    label="Поддержка"
                    hint="Экспорт собирает очищенный ZIP без ключей, токенов, базы и истории переписки."
                    wide
                  >
                    <div className="about-actions">
                      <button
                        type="button"
                        className="btn btn-primary"
                        disabled={exportingLogs}
                        onClick={() => void exportRedactedLogs()}
                      >
                        {exportingLogs ? "Собираю архив…" : "Экспорт логов"}
                      </button>
                      <button
                        type="button"
                        className="btn"
                        onClick={() =>
                          void openSupportUrl(
                            buildIssueUrl({
                              appVersion: updates.status?.current ?? view.appVersion,
                              osInfo: view.osInfo,
                              diagnostics,
                            }),
                          )
                        }
                      >
                        Сообщить об ошибке
                      </button>
                      <button type="button" className="btn" onClick={() => void openSupportUrl(GITHUB_DOCS_URL)}>
                        Документация
                      </button>
                    </div>
                  </Row>
                  <Row
                    label="Диагностика"
                    hint="Снимает замер трекера (~0,5 с), память процесса и параметры мониторов по запросу."
                    wide
                  >
                    <div className="about-actions">
                      <button
                        type="button"
                        className="btn"
                        disabled={diagLoading}
                        onClick={() => {
                          if (diagOpen) {
                            setDiagOpen(false);
                          } else {
                            void loadDiagnostics();
                          }
                        }}
                      >
                        {diagLoading ? "Замеряю…" : diagOpen ? "Скрыть диагностику" : "Загрузить диагностику"}
                      </button>
                      {diagOpen && (
                        <>
                          <button
                            type="button"
                            className="btn"
                            disabled={diagLoading}
                            onClick={() => void loadDiagnostics()}
                          >
                            Обновить
                          </button>
                          <button
                            type="button"
                            className="btn"
                            disabled={!diagnostics}
                            onClick={() =>
                              diagnostics &&
                              void copyText(
                                formatDiagnosticsSummary(diagnostics, {
                                  appVersion: updates.status?.current ?? view.appVersion,
                                  osInfo: view.osInfo,
                                }),
                                "Диагностика скопирована",
                              )
                            }
                          >
                            Копировать диагностику
                          </button>
                        </>
                      )}
                    </div>
                  </Row>
                  {diagOpen && (
                    <div className="diag-panel">
                      {diagError && <div className="error-text">{diagError}</div>}
                      {diagLoading && !diagnostics ? (
                        <div className="diag-empty">Собираю телеметрию…</div>
                      ) : diagnostics ? (
                        <>
                          <div className="diag-grid">
                            <div className="diag-card">
                              <span className="diag-label">Время работы</span>
                              <span className="diag-value mono">{formatUptime(diagnostics.uptimeSecs)}</span>
                            </div>
                            <div className="diag-card">
                              <span className="diag-label">Трекер острова</span>
                              <span className="diag-value mono">{diagnostics.trackerHz.toFixed(1)} Гц</span>
                            </div>
                            <div className="diag-card">
                              <span className="diag-label">Память процесса</span>
                              <span className="diag-value mono">{diagnostics.workingSetMb.toFixed(1)} МБ</span>
                            </div>
                          </div>
                          <div className="diag-monitors">
                            <div className="diag-label">Мониторы ({diagnostics.monitors.length})</div>
                            {diagnostics.monitors.length === 0 ? (
                              <div className="diag-empty">Мониторы не определены.</div>
                            ) : (
                              <ul>
                                {diagnostics.monitors.map((m) => (
                                  <li key={`${m.id}-${m.name}`} className="mono">
                                    {formatMonitor(m)}
                                  </li>
                                ))}
                              </ul>
                            )}
                          </div>
                        </>
                      ) : null}
                    </div>
                  )}
                </Group>
              </>
            )}

            {section === "privacy" && (
              <>
                <Group>
                  <Row
                    label="Хранить историю разговоров"
                    hint="Локально, в базе на этом компьютере. Снимки экрана и звук не сохраняются никогда."
                  >
                    <Switch
                      label="Хранить историю разговоров"
                      checked={draft.privacy.storeHistory}
                      onChange={(v) => set((s) => ({ ...s, privacy: { ...s.privacy, storeHistory: v } }))}
                    />
                  </Row>
                  <Row
                    label="Разрешить снимки экрана"
                    hint="Только по ходу задачи, которой это нужно. Снимок уходит выбранной модели."
                  >
                    <Switch
                      label="Разрешить снимки экрана"
                      checked={draft.privacy.allowScreen}
                      onChange={(v) => set((s) => ({ ...s, privacy: { ...s.privacy, allowScreen: v } }))}
                    />
                  </Row>
                  <Row label="Читать буфер обмена без вопроса">
                    <Switch
                      label="Читать буфер обмена без вопроса"
                      checked={draft.privacy.allowClipboardRead}
                      onChange={(v) => set((s) => ({ ...s, privacy: { ...s.privacy, allowClipboardRead: v } }))}
                    />
                  </Row>
                </Group>
                <Group title="История буфера обмена">
                  <Row
                    label="Запоминать, что копируется"
                    hint="Текст, картинки и списки файлов — только на этом компьютере, в той же базе. Если выключить, буфер вообще не читается."
                  >
                    <Switch
                      label="Запоминать, что копируется"
                      checked={draft.clipboard.enabled}
                      onChange={(v) => set((s) => ({ ...s, clipboard: { ...s.clipboard, enabled: v } }))}
                    />
                  </Row>
                  <Row
                    label="Не запоминать похожее на пароль"
                    hint="Ключи API, токены, закрытые ключи и номера банковских карт пропускаются. Менеджеры паролей и так помечают свои копии как приватные — их я не читаю."
                  >
                    <Switch
                      label="Не запоминать похожее на пароль"
                      checked={draft.clipboard.skipSecrets}
                      onChange={(v) => set((s) => ({ ...s, clipboard: { ...s.clipboard, skipSecrets: v } }))}
                    />
                  </Row>
                  <Row
                    label="Программы, которые не слушать"
                    hint="Часть имени процесса, по одной на строке: keepass подойдёт к KeePassXC.exe."
                  >
                    <ListTextarea
                      className="mono"
                      rows={4}
                      values={draft.clipboard.ignoredApps}
                      separator={"\n"}
                      spellCheck={false}
                      onChange={(ignoredApps) =>
                        set(
                          (s) => ({
                            ...s,
                            clipboard: { ...s.clipboard, ignoredApps },
                          }),
                          "debounced",
                        )
                      }
                    />
                  </Row>
                  <Row label="Сколько записей хранить" hint="Закреплённые не считаются и не удаляются сами.">
                    <ClampedNumberInput
                      className="narrow"
                      min={10}
                      max={1000}
                      fallback={100}
                      value={draft.clipboard.maxItems}
                      onChange={(maxItems) =>
                        set(
                          (s) => ({
                            ...s,
                            clipboard: { ...s.clipboard, maxItems },
                          }),
                          "debounced",
                        )
                      }
                    />
                  </Row>
                  <Row label="Сколько дней хранить" hint="0 — пока не вытеснят новые.">
                    <ClampedNumberInput
                      className="narrow"
                      min={0}
                      max={365}
                      fallback={0}
                      value={draft.clipboard.keepDays}
                      onChange={(keepDays) =>
                        set(
                          (s) => ({
                            ...s,
                            clipboard: { ...s.clipboard, keepDays },
                          }),
                          "debounced",
                        )
                      }
                    />
                  </Row>
                  <div className="actions">
                    <ConfirmButton
                      label="Очистить историю буфера"
                      confirmLabel="Точно очистить"
                      onConfirm={async () => {
                        if (!hasTauri()) {
                          notify("ok", "История буфера уже пуста");
                          return;
                        }
                        try {
                          const n = await invoke<number>("clips_clear", { keepPinned: true });
                          notify("ok", n ? `Из истории буфера удалено: ${n}` : "История буфера уже пуста");
                        } catch (e) {
                          notify("error", errorMessage(e));
                        }
                      }}
                    />
                  </div>
                </Group>
              </>
            )}

            {section === "memory" && (
              <>
                <Group title="Что я помню">
                  {memoriesError ? (
                    <AsyncErrorBanner
                      title="Не удалось загрузить воспоминания"
                      detail={memoriesError}
                      onRetry={loadMemories}
                      compact
                    />
                  ) : memories.length === 0 ? (
                    <p className="empty">
                      Пока ничего. {vy ? "Скажите" : "Скажи"} «запомни, что…» — или просто{" "}
                      {vy ? "расскажите" : "расскажи"} о себе.
                    </p>
                  ) : (
                    <ul className="memories">
                      {memories.map((m) => (
                        <li key={m.id}>
                          <span>{m.text}</span>
                          <ConfirmButton
                            label="Забыть"
                            confirmLabel="Забыть?"
                            onConfirm={async () => {
                              if (!hasTauri()) {
                                setMemories((prev) => prev.filter((x) => x.id !== m.id));
                                return;
                              }
                              try {
                                await invoke("memory_delete", { id: m.id });
                                setMemories(await invoke<Memory[]>("memories_list"));
                              } catch (e) {
                                notify("error", errorMessage(e));
                              }
                            }}
                          />
                        </li>
                      ))}
                    </ul>
                  )}
                </Group>
                <BrainSection
                  brain={draft.brain ?? { enabled: false, root: "" }}
                  onChange={(brain, mode) => set((s) => ({ ...s, brain }), mode)}
                  notify={notify}
                  vy={vy}
                />
                <LessonsSection draft={draft} set={set} notify={notify} vy={vy} />
                <Group title="Последние задачи">
                  {tasksError ? (
                    <AsyncErrorBanner
                      title="Не удалось загрузить последние задачи"
                      detail={tasksError}
                      onRetry={loadTasks}
                      compact
                    />
                  ) : tasks.length === 0 ? (
                    <p className="empty">Задач ещё не было.</p>
                  ) : (
                    <ul className="tasks">
                      {tasks.map((t) => {
                        const statusLabel = taskStatusLabel(t.status);
                        const errText = t.error?.trim() ?? "";
                        const showError = errText.length > 0;
                        const longError = showError && isLongTaskError(errText);
                        const isExpanded = Boolean(expandedTasks[t.id]);
                        return (
                          <li key={t.id} className={showError ? "has-error" : undefined}>
                            <div className="task-main">
                              <span className={`dot dot-${t.status}`} title={statusLabel} aria-label={statusLabel} />
                              <span className="task-text">{t.request}</span>
                              <span className="task-time">
                                {new Date(t.startedAt).toLocaleString("ru-RU", {
                                  day: "2-digit",
                                  month: "2-digit",
                                  hour: "2-digit",
                                  minute: "2-digit",
                                })}
                              </span>
                            </div>
                            {showError && (
                              <div className="task-error">
                                <div className={`task-error-text mono${longError && !isExpanded ? " is-clamped" : ""}`}>
                                  {errText}
                                </div>
                                <div className="task-error-actions">
                                  {longError && (
                                    <button
                                      type="button"
                                      className="btn btn-sm"
                                      onClick={() => setExpandedTasks((prev) => ({ ...prev, [t.id]: !prev[t.id] }))}
                                    >
                                      {isExpanded ? "Свернуть" : "Показать полностью"}
                                    </button>
                                  )}
                                  <button
                                    type="button"
                                    className="btn btn-sm"
                                    onClick={() => void copyText(errText, "Текст ошибки скопирован")}
                                  >
                                    Копировать ошибку
                                  </button>
                                </div>
                              </div>
                            )}
                          </li>
                        );
                      })}
                    </ul>
                  )}
                  <div className="actions">
                    <ConfirmButton
                      label="Очистить историю"
                      confirmLabel="Точно очистить"
                      onConfirm={async () => {
                        if (!hasTauri()) {
                          setTasks([]);
                          notify("ok", "История очищена");
                          return;
                        }
                        try {
                          await invoke("history_clear");
                          setTasks([]);
                          notify("ok", "История очищена");
                        } catch (e) {
                          notify("error", errorMessage(e));
                        }
                      }}
                    />
                  </div>
                </Group>
              </>
            )}
          </div>

          <AnimatePresence>
            {(autoSave.state === "error" || status || autoSave.state === "saving" || autoSave.state === "saved") && (
              <motion.footer
                className="savebar"
                initial={{ y: 16, opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: 16, opacity: 0 }}
                transition={{ type: "spring", stiffness: 420, damping: 34 }}
              >
                <div className={`savebar-pill${autoSave.state === "error" ? " is-error" : ""}`}>
                  {autoSave.state === "error" ? (
                    <>
                      <span className="savebar-dot is-error" aria-hidden="true" />
                      <span className="savebar-status error" role="status">
                        {autoSave.error || "Не удалось сохранить настройки"}
                      </span>
                      <button type="button" className="btn btn-primary" onClick={() => void retrySave()}>
                        Повторить
                      </button>
                    </>
                  ) : status ? (
                    <>
                      <span
                        className={`savebar-dot is-${status.tone === "ok" ? "ok" : status.tone === "error" ? "error" : "saving"}`}
                        aria-hidden="true"
                      />
                      <span className={`savebar-status ${status.tone}`} role="status">
                        {status.text}
                      </span>
                    </>
                  ) : autoSave.state === "saving" ? (
                    <>
                      <span className="savebar-dot is-saving" aria-hidden="true" />
                      <span className="savebar-status" role="status">
                        Сохраняю…
                      </span>
                    </>
                  ) : (
                    <>
                      <span className="savebar-dot is-ok" aria-hidden="true" />
                      <span className="savebar-status ok" role="status">
                        Сохранено
                      </span>
                    </>
                  )}
                </div>
              </motion.footer>
            )}
          </AnimatePresence>
        </main>
      </div>
    </MotionConfig>
  );
}

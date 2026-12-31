// First-run «Знакомство» flow: 3 fast-value steps — Name & Tone, Mic Check,
// and First Try — so new users reach JARVIS voice and chat value within a minute.
// Every step is skippable and unvisited steps never mutate settings or memory.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, type MotionValue, motion, useMotionValue, useReducedMotion, useSpring } from "motion/react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type EyeMood, Eyes } from "../island/Eyes";
import { errorMessage, ipc } from "../lib/ipc";
import type { ShortcutProblem } from "../lib/types";
import { hasTauri } from "../lib/workspace-ipc";
import {
  clampGain,
  type MicTestPhase,
  type MicTestResult,
  meterFraction,
  type MicMeter as NativeMicMeter,
  phasePrompt,
  testProgress,
} from "../settings/micLevels";
import type { Settings } from "../settings/SettingsApp";
import { TitleBar } from "../settings/TitleBar";
import type { Emote } from "../store/emote";
import { Icon } from "../ui/Icon";
import { useLiveAnnouncer } from "../ui/LiveAnnouncer";
import { RadioGroup, RadioItem } from "../ui/RadioGroup";
import {
  answersFromSettings,
  applyOnboardingToSettings,
  areSpeechModelsReady,
  buildMemoryFacts,
  DEFAULT_SPEECH_DOWNLOAD_BYTES,
  formatMegabytes,
  isWakeWordTipActive,
  type OnboardingAnswers,
  type OnboardingStep,
  remainingSpeechDownloadBytes,
  type SpeechModelInfo,
  STEP_LABELS,
  STYLE_OPTIONS,
  welcomeDownloadErrorText,
} from "./onboarding";
import "./welcome.css";

interface AudioDevices {
  inputs: string[];
  outputs: string[];
  defaultInput: string | null;
  defaultOutput: string | null;
}

interface ModelProgress {
  id: string;
  done: number;
  total: number;
  state: "downloading" | "done" | "cancelled" | "error";
  error: string | null;
}

interface BannerError {
  message: string;
  retry?: () => void;
}

const MIC_MONITOR_PING_MS = 2000;
const PRIMARY_STT_MODEL_ID = "tinyasr";

const FALLBACK_SETTINGS: Settings = {
  provider: { preset: "jarvis-cloud", baseUrl: "", model: "deepseek-flash", visionModel: "", temperature: 0.3 },
  voice: {
    enabled: true,
    engine: "local",
    sttModel: "tinyasr",
    sttLanguage: "ru",
    ttsVoice: "edge:ru-RU-DmitryNeural",
    ttsRate: 1.1,
    autoSpeakReplies: false,
    wakeWord: false,
    inputDevice: "",
    outputDevice: "",
    duckMedia: true,
    circleToAsk: false,
    micGainMode: "auto",
    micGainDb: 0,
    noiseSuppression: "auto",
  },
  appearance: { skin: "octopus", theme: "system" },
  persona: { userName: "", address: "ty", style: "witty", humor: 65 },
  shortcuts: { workspace: "Ctrl+Alt+J", voice: "Ctrl+Alt+K", clipboard: "Ctrl+Alt+V", area: "Ctrl+Alt+A" },
  privacy: { storeHistory: true, allowScreen: true, allowClipboardRead: false },
  clipboard: { enabled: true, maxItems: 100, keepDays: 7, skipSecrets: true, ignoredApps: [] },
  agent: {
    maxSteps: 24,
    confirmModerate: true,
    fullControl: false,
    virtualCursor: true,
    projectRoots: [],
    learnSkills: true,
    selfLearning: true,
  },
  launchAtStartup: false,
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
    guard: false,
    shortMinutes: 10,
    youtubeMinutes: 30,
    earn: true,
    strictFocus: true,
    speak: true,
    tracks: ["code", "english", "mind", "body", "projects"],
    learningWords: [],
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
};

const EMPTY_DEVICES: AudioDevices = {
  inputs: [],
  outputs: [],
  defaultInput: null,
  defaultOutput: null,
};

/** Strictly for browser preview and QA mode (never shown in live Tauri). */
const FALLBACK_DEVICES: AudioDevices = {
  inputs: ["Built-in Microphone", "AirPods Pro (Hands-Free)", "USB Condenser Mic"],
  outputs: ["Динамики (Realtek Audio)"],
  defaultInput: "Built-in Microphone",
  defaultOutput: "Динамики (Realtek Audio)",
};

const TOTAL_STEPS = STEP_LABELS.length; // 3 steps: 0 (Name & Tone), 1 (Mic Check), 2 (First Try)

function Keycaps({ value }: { value: string }) {
  const keys = value
    .split("+")
    .map((k) => k.trim())
    .filter(Boolean);
  if (keys.length === 0) return null;
  return (
    <span className="w-keycaps" aria-hidden="true">
      {keys.map((k, i) => (
        <kbd key={`${k}-${i}`}>{k}</kbd>
      ))}
    </span>
  );
}

/** 16-bar live microphone level visualiser driven without React re-renders. */
function MicMeter({ level, active }: { level: MotionValue<number>; active: boolean }) {
  const barsRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const update = (v: number) => {
      const container = barsRef.current;
      if (!container) return;
      const clamped = Math.max(0, Math.min(1, v));
      const children = container.children;
      const n = children.length;
      for (let i = 0; i < n; i++) {
        const el = children[i] as HTMLElement;
        const threshold = (i + 0.6) / n;
        const lit = active && clamped >= threshold * 0.85;
        el.dataset.lit = lit ? "1" : "0";
        const weight = 0.35 + 0.65 * Math.sin(((i + 0.5) / n) * Math.PI);
        const h = active ? Math.max(6, Math.round(6 + clamped * 20 * weight)) : 6;
        el.style.height = `${h}px`;
      }
    };
    update(level.get());
    return level.on("change", update);
  }, [level, active]);

  return (
    <div className={`w-meter${active ? " is-active" : ""}`} ref={barsRef} aria-hidden="true">
      {Array.from({ length: 16 }, (_, i) => (
        <span key={i} className="w-meter-bar" data-lit="0" />
      ))}
    </div>
  );
}

export interface WelcomeAppProps {
  initialStep?: OnboardingStep;
  initialModelsReady?: boolean;
  qaMode?: boolean;
  qaShortcutProblems?: ShortcutProblem[];
  onQaSaved?: (payload: { settings: Settings; facts: string[] }) => void;
}

export default function WelcomeApp({
  initialStep = 0,
  initialModelsReady,
  qaMode = false,
  qaShortcutProblems,
  onQaSaved,
}: WelcomeAppProps = {}) {
  const isLiveTauri = hasTauri() && !qaMode;
  const [step, setStep] = useState<OnboardingStep>(initialStep);
  const [dir, setDir] = useState<1 | -1>(1);
  const [baseSettings, setBaseSettings] = useState<Settings>(FALLBACK_SETTINGS);
  const [answers, setAnswers] = useState<OnboardingAnswers>(() => answersFromSettings(FALLBACK_SETTINGS));
  const [skipped, setSkipped] = useState<Set<number>>(() => new Set());
  const [visited, setVisited] = useState<Set<number>>(() => new Set());
  const [devices, setDevices] = useState<AudioDevices>(() => (isLiveTauri ? EMPTY_DEVICES : FALLBACK_DEVICES));
  const [audioError, setAudioError] = useState<string | null>(null);
  const [loadingDevices, setLoadingDevices] = useState(false);
  const [modelsReady, setModelsReady] = useState<boolean>(() => initialModelsReady ?? (qaMode || !hasTauri()));
  const [speechDownloadBytes, setSpeechDownloadBytes] = useState<number>(DEFAULT_SPEECH_DOWNLOAD_BYTES);
  const [modelProgress, setModelProgress] = useState<ModelProgress | null>(null);
  const [wakeWordAfterDownload, setWakeWordAfterDownload] = useState(false);
  const [shortcutProblems, setShortcutProblems] = useState<ShortcutProblem[]>(qaShortcutProblems ?? []);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<BannerError | null>(null);
  const { announce } = useLiveAnnouncer();

  useEffect(() => {
    if (error) {
      announce(error.message, "assertive");
    }
  }, [error, announce]);

  // Voice monitor & isolated MicLab test state on Step 2 (index 1).
  const [micMeterError, setMicMeterError] = useState<string | null>(null);
  const [micTestPhase, setMicTestPhase] = useState<MicTestPhase>("idle");
  const [micTestProgress, setMicTestProgress] = useState(0);
  const [micTestResult, setMicTestResult] = useState<MicTestResult | null>(null);
  const [micTestError, setMicTestError] = useState<string | null>(null);
  const micLevel = useMotionValue(0);
  const testRunIdRef = useRef(0);
  const qaSimTimers = useRef<number[]>([]);
  const qaDownloadTimer = useRef<number | null>(null);

  const micTestRunning = micTestPhase === "silence" || micTestPhase === "speech" || micTestPhase === "analyzing";
  const modelDownloading = modelProgress?.state === "downloading";
  const modelDownloadError =
    modelProgress?.state === "error" ? welcomeDownloadErrorText(modelProgress.error ?? "") : null;
  const modelDownloadPct = modelDownloading
    ? Math.min(100, (modelProgress.done / Math.max(1, modelProgress.total)) * 100)
    : 0;

  // Eye presence: gaze + reactive mood & one-shot emotes.
  const notchRef = useRef<HTMLDivElement>(null);
  const lookX = useSpring(0, { stiffness: 160, damping: 22 });
  const [lookY, setLookY] = useState(0);
  const [eyeMood, setEyeMood] = useState<EyeMood>("attentive");
  const [eyeEmote, setEyeEmote] = useState<Emote | null>("wake");
  const [eyeEmoteSeq, setEyeEmoteSeq] = useState(1);
  const reactTimer = useRef<number | undefined>(undefined);
  const reduced = Boolean(useReducedMotion() || baseSettings.reduceMotion);

  const micParams = useMemo(
    () => ({
      device: answers.inputDevice,
      gainMode: baseSettings.voice.micGainMode,
      gainDb: clampGain(baseSettings.voice.micGainDb),
      noise: baseSettings.voice.noiseSuppression,
    }),
    [
      answers.inputDevice,
      baseSettings.voice.micGainDb,
      baseSettings.voice.micGainMode,
      baseSettings.voice.noiseSuppression,
    ],
  );
  const micParamsRef = useRef(micParams);
  micParamsRef.current = micParams;

  const markVisited = useCallback((s: OnboardingStep) => {
    setVisited((prev) => {
      if (prev.has(s)) return prev;
      const next = new Set(prev);
      next.add(s);
      return next;
    });
  }, []);

  const pulseHappy = useCallback((kind?: Emote) => {
    window.clearTimeout(reactTimer.current);
    setEyeMood("happy");
    if (kind) {
      setEyeEmote(kind);
      setEyeEmoteSeq((n) => n + 1);
    }
    reactTimer.current = window.setTimeout(
      () => {
        setEyeMood("attentive");
        setEyeEmote(null);
      },
      kind ? 1200 : 950,
    );
  }, []);

  // Sync external initialStep changes in QA harness.
  useEffect(() => {
    setStep(initialStep);
    if (initialStep === 2) {
      setEyeMood("happy");
      setEyeEmote("star");
      setEyeEmoteSeq((n) => n + 1);
    } else if (initialStep === 0) {
      setEyeMood("attentive");
      setEyeEmote("wake");
      setEyeEmoteSeq((n) => n + 1);
    } else {
      setEyeMood("attentive");
      setEyeEmote(null);
    }
  }, [initialStep]);

  // Sync external initialModelsReady changes in QA harness.
  useEffect(() => {
    if (typeof initialModelsReady === "boolean") {
      setModelsReady(initialModelsReady);
      if (qaDownloadTimer.current !== null) {
        window.clearInterval(qaDownloadTimer.current);
        qaDownloadTimer.current = null;
      }
      setModelProgress(null);
      setWakeWordAfterDownload(false);
    }
  }, [initialModelsReady]);

  const refreshModels = useCallback(() => {
    if (!hasTauri() || qaMode) return;
    void invoke<SpeechModelInfo[]>("stt_models")
      .then((list) => {
        if (!Array.isArray(list)) return;
        setModelsReady(areSpeechModelsReady(list));
        setSpeechDownloadBytes(remainingSpeechDownloadBytes(list));
      })
      .catch(() => {});
  }, [qaMode]);

  const loadAudioDevices = useCallback(async () => {
    if (!hasTauri() || qaMode) {
      setDevices(FALLBACK_DEVICES);
      setAudioError(null);
      return;
    }
    setLoadingDevices(true);
    setAudioError(null);
    try {
      const d = await invoke<AudioDevices>("audio_devices");
      setDevices(d ?? EMPTY_DEVICES);
    } catch (e) {
      setDevices(EMPTY_DEVICES);
      setAudioError(errorMessage(e) || "Не удалось получить список микрофонов");
    } finally {
      setLoadingDevices(false);
    }
  }, [qaMode]);

  // Load real settings, audio devices, and STT model readiness in live Tauri.
  useEffect(() => {
    if (!hasTauri() || qaMode) return;
    let active = true;
    void invoke<Settings>("settings_read")
      .then((settings) => {
        if (!active || !settings) return;
        const merged: Settings = {
          ...FALLBACK_SETTINGS,
          ...settings,
          onboarding: settings.onboarding ?? FALLBACK_SETTINGS.onboarding,
        };
        setBaseSettings(merged);
        setAnswers(answersFromSettings(merged));
      })
      .catch(() => {});
    void loadAudioDevices();
    refreshModels();
    void invoke<ShortcutProblem[]>("shortcut_problems")
      .then((list) => {
        if (active && Array.isArray(list)) setShortcutProblems(list);
      })
      .catch(() => {});
    const offProblems = listen<ShortcutProblem[]>("shortcuts:problems", ({ payload }) => {
      if (active && Array.isArray(payload)) setShortcutProblems(payload);
    });
    return () => {
      active = false;
      void offProblems.then((f) => f());
    };
  }, [loadAudioDevices, qaMode, refreshModels]);

  // Subscribe to native speech model download events.
  useEffect(() => {
    if (!hasTauri() || qaMode) return;
    let alive = true;
    const off = listen<ModelProgress>("voice:model", (e) => {
      if (!alive) return;
      if (e.payload.id !== PRIMARY_STT_MODEL_ID && e.payload.id !== "silero-vad") return;
      setModelProgress(e.payload);
      if (e.payload.state !== "downloading") {
        if (e.payload.state === "cancelled" || e.payload.state === "error") {
          setWakeWordAfterDownload(false);
        }
        refreshModels();
      }
    });
    return () => {
      alive = false;
      void off.then((f) => f());
    };
  }, [qaMode, refreshModels]);

  // Auto-enable wake word once an inline download triggered by the wake word switch finishes.
  useEffect(() => {
    if (modelsReady && wakeWordAfterDownload) {
      markVisited(1);
      setAnswers((a) => ({ ...a, wakeWord: true }));
      setWakeWordAfterDownload(false);
      pulseHappy("heart");
    }
  }, [markVisited, modelsReady, pulseHappy, wakeWordAfterDownload]);

  // Gaze tracks the pointer across the welcome window.
  useEffect(() => {
    if (reduced) {
      lookX.set(0);
      setLookY(0);
      return;
    }
    let raf = 0;
    const onMove = (e: PointerEvent) => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        const r = notchRef.current?.getBoundingClientRect();
        if (!r) return;
        const cx = r.left + r.width / 2;
        const cy = r.top + r.height / 2;
        lookX.set(Math.max(-1, Math.min(1, (e.clientX - cx) / 360)));
        setLookY(Math.round(Math.max(-2, Math.min(3, (e.clientY - cy) / 140))));
      });
    };
    window.addEventListener("pointermove", onMove);
    return () => {
      window.removeEventListener("pointermove", onMove);
      cancelAnimationFrame(raf);
    };
  }, [lookX, reduced]);

  const stopMicActivity = useCallback(() => {
    testRunIdRef.current += 1;
    for (const t of qaSimTimers.current) window.clearTimeout(t);
    qaSimTimers.current = [];
    setMicTestPhase("idle");
    setMicTestProgress(0);
    micLevel.set(0);
    if (hasTauri() && !qaMode) {
      void invoke("voice_mic_monitor", { on: false, mic: micParamsRef.current }).catch(() => {});
    }
  }, [micLevel, qaMode]);

  // Clean up simulated download timer on unmount.
  useEffect(
    () => () => {
      if (qaDownloadTimer.current !== null) {
        window.clearInterval(qaDownloadTimer.current);
        qaDownloadTimer.current = null;
      }
    },
    [],
  );

  // Keep native MicLab monitor running while on Step 2 (index 1), and release the mic when leaving or closing.
  useEffect(() => {
    if (step !== 1) {
      stopMicActivity();
      return;
    }

    if (!hasTauri() || qaMode) {
      // Browser/QA preview: animate a live level meter immediately on Step 2.
      let t = 0;
      const id = window.setInterval(() => {
        t += 0.05;
        const word = Math.max(0, Math.sin(t * 2.1)) * Math.abs(Math.sin(t * 9));
        micLevel.set(meterFraction(-62 + word * 42));
      }, 50);
      return () => {
        window.clearInterval(id);
        micLevel.set(0);
      };
    }

    let alive = true;
    const ping = () => {
      if (document.visibilityState === "visible") {
        void invoke("voice_mic_monitor", { on: true, mic: micParamsRef.current }).catch(() => {});
      }
    };
    ping();
    const keepalive = window.setInterval(ping, MIC_MONITOR_PING_MS);
    const onUnload = () => {
      void invoke("voice_mic_monitor", { on: false, mic: micParamsRef.current }).catch(() => {});
    };
    window.addEventListener("beforeunload", onUnload);

    const offMeter = listen<NativeMicMeter>("voice:mic-meter", (e) => {
      if (!alive) return;
      micLevel.set(meterFraction(e.payload.db));
      setMicMeterError(e.payload.error);
    });
    const offTest = listen<{ phase: MicTestPhase; progress: number }>("voice:mic-test", (e) => {
      if (!alive) return;
      if (e.payload.phase === "done" || e.payload.phase === "error") return;
      setMicTestPhase(e.payload.phase);
      setMicTestProgress(e.payload.progress);
    });

    return () => {
      alive = false;
      testRunIdRef.current += 1;
      window.clearInterval(keepalive);
      window.removeEventListener("beforeunload", onUnload);
      void offMeter.then((f) => f());
      void offTest.then((f) => f());
      void invoke("voice_mic_monitor", { on: false, mic: micParamsRef.current }).catch(() => {});
      micLevel.set(0);
    };
  }, [step, micLevel, qaMode, stopMicActivity]);

  // Switch the live native meter immediately whenever the selected input device or conditioning params change.
  const firstMicParams = useRef(true);
  useEffect(() => {
    if (firstMicParams.current) {
      firstMicParams.current = false;
      return;
    }
    setMicTestResult(null);
    setMicTestError(null);
    if (step === 1 && hasTauri() && !qaMode && document.visibilityState === "visible") {
      void invoke("voice_mic_monitor", { on: true, mic: micParams }).catch(() => {});
    }
  }, [step, micParams, qaMode]);

  const startModelDownload = useCallback(async () => {
    if (modelDownloading) return;

    if (!hasTauri() || qaMode) {
      if (qaDownloadTimer.current !== null) {
        window.clearInterval(qaDownloadTimer.current);
      }
      const total = speechDownloadBytes;
      let done = 0;
      setModelProgress({ id: PRIMARY_STT_MODEL_ID, done: 0, total, state: "downloading", error: null });
      qaDownloadTimer.current = window.setInterval(() => {
        done = Math.min(total, done + Math.round(total * 0.08));
        if (done >= total) {
          if (qaDownloadTimer.current !== null) {
            window.clearInterval(qaDownloadTimer.current);
            qaDownloadTimer.current = null;
          }
          setModelProgress({ id: PRIMARY_STT_MODEL_ID, done: total, total, state: "done", error: null });
          setModelsReady(true);
        } else {
          setModelProgress({ id: PRIMARY_STT_MODEL_ID, done, total, state: "downloading", error: null });
        }
      }, 120);
      return;
    }

    try {
      setModelProgress({
        id: PRIMARY_STT_MODEL_ID,
        done: 0,
        total: speechDownloadBytes,
        state: "downloading",
        error: null,
      });
      await invoke("stt_download", { id: PRIMARY_STT_MODEL_ID });
    } catch (e) {
      const msg = errorMessage(e);
      if (!msg.toLowerCase().includes("отмен")) {
        setWakeWordAfterDownload(false);
        setModelProgress({
          id: PRIMARY_STT_MODEL_ID,
          done: 0,
          total: speechDownloadBytes,
          state: "error",
          error: msg,
        });
      }
    }
  }, [modelDownloading, qaMode, speechDownloadBytes]);

  const cancelModelDownload = useCallback(() => {
    setWakeWordAfterDownload(false);
    if (!hasTauri() || qaMode) {
      if (qaDownloadTimer.current !== null) {
        window.clearInterval(qaDownloadTimer.current);
        qaDownloadTimer.current = null;
      }
      setModelProgress(null);
      return;
    }
    void invoke("stt_download_cancel").catch(() => {});
  }, [qaMode]);

  const startMicTest = useCallback(async () => {
    if (micTestRunning) return;
    markVisited(1);
    const runId = ++testRunIdRef.current;
    setMicTestResult(null);
    setMicTestError(null);
    setMicTestPhase("silence");
    setMicTestProgress(0);

    if (!hasTauri() || qaMode) {
      const phases: ReadonlyArray<readonly [MicTestPhase, number]> = [
        ["silence", 900],
        ["speech", 1600],
        ["analyzing", 400],
      ];
      for (const [phase, ms] of phases) {
        if (runId !== testRunIdRef.current) return;
        setMicTestPhase(phase);
        const start = performance.now();
        while (performance.now() - start < ms) {
          if (runId !== testRunIdRef.current) return;
          setMicTestProgress((performance.now() - start) / ms);
          await new Promise<void>((resolve) => {
            const id = window.setTimeout(resolve, 60);
            qaSimTimers.current.push(id);
          });
        }
      }
      if (runId !== testRunIdRef.current) return;
      const demo: MicTestResult = {
        deviceName: answers.inputDevice || devices.defaultInput || "Микрофон (демо)",
        noiseFloorDb: -63,
        postFloorDb: -84,
        speechLevelDb: -41,
        postSpeechDb: -21,
        snrDb: 22,
        appliedGainDb: 21,
        recommendedGainDb: 21,
        transcript: modelsReady ? "Джарвис, какая сегодня погода?" : "",
        wakeDetected: modelsReady,
        sttAvailable: modelsReady,
        advice: modelsReady
          ? "Микрофон настроен отлично — голос и обращение слышно чисто."
          : "Микрофон слышно хорошо. Скачайте речевую модель ниже, чтобы проверить распознавание фразы.",
        severity: "ok",
      };
      setMicTestResult(demo);
      setMicTestPhase("done");
      setMicTestProgress(1);
      pulseHappy("heart");
      return;
    }

    try {
      const result = await invoke<MicTestResult>("voice_mic_test", { mic: micParams });
      if (runId !== testRunIdRef.current) return;
      setMicTestResult(result);
      setMicTestPhase("done");
      setMicTestProgress(1);
      if (result.severity !== "error" || result.transcript.trim().length > 0) {
        pulseHappy("heart");
      }
    } catch (e) {
      if (runId !== testRunIdRef.current) return;
      setMicTestError(errorMessage(e));
      setMicTestPhase("error");
    }
  }, [
    answers.inputDevice,
    devices.defaultInput,
    markVisited,
    micParams,
    micTestRunning,
    modelsReady,
    pulseHappy,
    qaMode,
  ]);

  const goTo = useCallback(
    (next: OnboardingStep, direction?: 1 | -1) => {
      setError(null);
      setDir(direction ?? (next >= step ? 1 : -1));
      setStep(next);
      if (next === 2) {
        setEyeMood("happy");
        setEyeEmote("star");
        setEyeEmoteSeq((n) => n + 1);
      }
    },
    [step],
  );

  const commitAll = useCallback(
    async (skippedFinal: Set<number>, visitedFinal: Set<number>) => {
      stopMicActivity();
      setSaving(true);
      setError(null);
      try {
        const updatedSettings = applyOnboardingToSettings(baseSettings, answers, skippedFinal, visitedFinal, {
          modelsReady,
        });
        const facts = buildMemoryFacts(answers, skippedFinal, visitedFinal);
        if (hasTauri() && !qaMode) {
          await invoke("settings_save", { settings: updatedSettings });
          for (const text of facts) {
            await invoke("memory_add", { text });
          }
        }
        setBaseSettings(updatedSettings);
        onQaSaved?.({ settings: updatedSettings, facts });
        goTo(2, 1);
      } catch (e) {
        setError({
          message: `Не удалось сохранить настройки: ${errorMessage(e)}`,
          retry: () => void commitAll(skippedFinal, visitedFinal),
        });
      } finally {
        setSaving(false);
      }
    },
    [answers, baseSettings, goTo, modelsReady, onQaSaved, qaMode, stopMicActivity],
  );

  const handleNext = useCallback(() => {
    if (saving) return;
    const nextSkipped = new Set(skipped);
    nextSkipped.delete(step);
    setSkipped(nextSkipped);

    const nextVisited = new Set(visited);
    nextVisited.add(step);
    setVisited(nextVisited);

    if (step === 0) {
      goTo(1, 1);
    } else if (step === 1) {
      void commitAll(nextSkipped, nextVisited);
    }
  }, [commitAll, goTo, saving, skipped, step, visited]);

  const handleSkip = useCallback(() => {
    if (saving) return;
    const nextSkipped = new Set(skipped);
    nextSkipped.add(step);
    setSkipped(nextSkipped);

    if (step === 0) {
      goTo(1, 1);
    } else if (step === 1) {
      void commitAll(nextSkipped, visited);
    }
  }, [commitAll, goTo, saving, skipped, step, visited]);

  const handleBack = useCallback(() => {
    if (saving || step <= 0 || step >= 2) return;
    goTo((step - 1) as OnboardingStep, -1);
  }, [goTo, saving, step]);

  const handleLater = useCallback(async () => {
    stopMicActivity();
    setError(null);
    if (hasTauri() && !qaMode) {
      try {
        await invoke("welcome_dismiss");
      } catch (e) {
        setError({
          message: `Не удалось закрыть окно: ${errorMessage(e)}`,
          retry: () => void handleLater(),
        });
      }
    }
  }, [qaMode, stopMicActivity]);

  const handleFinish = useCallback(async () => {
    stopMicActivity();
    setError(null);
    if (hasTauri() && !qaMode) {
      try {
        await invoke("welcome_complete");
      } catch (e) {
        setError({
          message: `Не удалось завершить знакомство: ${errorMessage(e)}`,
          retry: () => void handleFinish(),
        });
      }
    }
  }, [qaMode, stopMicActivity]);

  // Keyboard navigation: Enter advances, Alt+ArrowLeft steps back.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || saving) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (e.key === "Enter" && tag !== "BUTTON" && tag !== "SELECT" && tag !== "TEXTAREA") {
        e.preventDefault();
        if (step === 2) void handleFinish();
        else handleNext();
      } else if (e.altKey && e.key === "ArrowLeft" && step > 0 && step < 2) {
        e.preventDefault();
        handleBack();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [handleBack, handleFinish, handleNext, saving, step]);

  const vy = answers.address === "vy";
  const trimmedName = answers.userName.trim();

  const effectiveMood: EyeMood = step === 1 && micTestRunning ? "listening" : eyeMood;
  const stillEyes = effectiveMood === "listening" || effectiveMood === "speaking" || reduced;
  const wakeWordTipActive = isWakeWordTipActive(answers.wakeWord, modelsReady);
  const wakeWordChecked = modelsReady && answers.wakeWord;
  const micTestTotalProgress = testProgress(micTestPhase, micTestProgress);

  const slideVariants = {
    enter: (d: number) => (reduced ? { opacity: 0 } : { opacity: 0, x: d * 24 }),
    center: { opacity: 1, x: 0 },
    exit: (d: number) => (reduced ? { opacity: 0 } : { opacity: 0, x: -d * 24 }),
  };

  return (
    <div className="welcome" data-motion={reduced ? "reduce" : undefined}>
      <TitleBar allowMaximize={false} onClose={step === 2 ? () => void handleFinish() : () => void handleLater()} />

      <header className="w-head" data-tauri-drag-region>
        <div className="w-notch" ref={notchRef}>
          <Eyes
            mood={effectiveMood}
            level={step === 1 ? micLevel : undefined}
            lookX={stillEyes ? undefined : lookX}
            lookY={stillEyes ? 0 : lookY}
            scale={1.72}
            emote={eyeEmote}
            emoteSeq={eyeEmoteSeq}
            onBoop={() => pulseHappy("boop")}
          />
        </div>

        <div className="w-progress">
          <nav className="w-dots" aria-label="Шаги знакомства">
            {STEP_LABELS.map((item, idx) => {
              const active = step === idx;
              const passed = idx < step;
              return (
                <button
                  key={item.step}
                  type="button"
                  className={`hit-target w-dot${active ? " is-active" : passed ? " is-done" : ""}`}
                  aria-label={`Шаг ${idx + 1} из ${TOTAL_STEPS}: ${item.label}`}
                  aria-current={active ? "step" : undefined}
                  onClick={() => goTo(item.step)}
                />
              );
            })}
          </nav>
          <div className="w-step-labels" aria-hidden="true">
            {STEP_LABELS.map((item, idx) => {
              const active = step === idx;
              const passed = idx < step;
              return (
                <span
                  key={item.step}
                  className={`w-step-label${active ? " is-active" : passed ? " is-done" : ""}`}
                  onClick={() => goTo(item.step)}
                >
                  {item.label}
                </span>
              );
            })}
          </div>
        </div>
      </header>

      <main className="w-stage">
        <AnimatePresence mode="wait" custom={dir} initial={false}>
          <motion.section
            key={step}
            custom={dir}
            variants={slideVariants}
            initial="enter"
            animate="center"
            exit="exit"
            transition={{ duration: reduced ? 0 : 0.22, ease: [0.22, 1, 0.36, 1] }}
            className={`w-step w-step-${step}`}
          >
            {step === 0 && (
              <div className="w-form">
                <div className="w-title-block is-center">
                  <h1>{vy ? "Как к вам обращаться?" : "Как к тебе обращаться?"}</h1>
                  <p className="w-sub">
                    {vy
                      ? "Выберите имя и тон — так я сразу заговорю как нужно."
                      : "Выбери имя и тон — так я сразу заговорю как нужно."}
                  </p>
                </div>

                <div className="w-field-row">
                  <label className="w-label" htmlFor="w-name">
                    Имя
                  </label>
                  <input
                    id="w-name"
                    className="w-input"
                    value={answers.userName}
                    placeholder="Например, Алексей"
                    autoFocus={!qaMode}
                    spellCheck={false}
                    onChange={(e) => {
                      markVisited(0);
                      setAnswers((a) => ({ ...a, userName: e.target.value }));
                    }}
                    onBlur={() => {
                      if (answers.userName.trim()) pulseHappy("wink");
                    }}
                  />
                </div>

                <div className="w-field-row">
                  <span className="w-label">Обращение</span>
                  <RadioGroup
                    className="w-seg"
                    label="Обращение"
                    value={answers.address}
                    options={["ty", "vy"] as const}
                    onChange={(id) => {
                      setAnswers((a) => ({ ...a, address: id }));
                      pulseHappy();
                    }}
                  >
                    {(
                      [
                        { id: "ty", label: "На «ты»" },
                        { id: "vy", label: "На «вы»" },
                      ] as const
                    ).map((opt) => (
                      <RadioItem
                        key={opt.id}
                        value={opt.id}
                        className={`w-seg-btn${answers.address === opt.id ? " is-on" : ""}`}
                      >
                        {opt.label}
                      </RadioItem>
                    ))}
                  </RadioGroup>
                </div>

                <div className="w-field-col">
                  <span className="w-label">Манера общения</span>
                  <RadioGroup
                    className="w-style-grid"
                    label="Манера общения"
                    value={answers.style}
                    options={STYLE_OPTIONS.map((o) => o.id)}
                    onChange={(id) => {
                      markVisited(0);
                      setAnswers((a) => ({ ...a, style: id }));
                      pulseHappy(id === "witty" ? "wink" : undefined);
                    }}
                  >
                    {STYLE_OPTIONS.map((opt) => {
                      const on = answers.style === opt.id;
                      return (
                        <RadioItem key={opt.id} value={opt.id} className={`w-style-card${on ? " is-on" : ""}`}>
                          <span className="w-style-title">{opt.label}</span>
                          <span className="w-style-hint">{opt.hint}</span>
                        </RadioItem>
                      );
                    })}
                  </RadioGroup>
                </div>
              </div>
            )}

            {step === 1 && (
              <div className="w-form">
                <div className="w-title-block is-center">
                  <h1>Проверим голос</h1>
                  <p className="w-sub">
                    {vy
                      ? "Выберите микрофон и проверьте, что Джарвис вас слышит."
                      : "Выбери микрофон и проверь, что Джарвис тебя слышит."}
                  </p>
                </div>

                <div className="w-field-row">
                  <label className="w-label" htmlFor="w-mic">
                    Микрофон
                  </label>
                  <select
                    id="w-mic"
                    className="w-select"
                    value={answers.inputDevice}
                    disabled={loadingDevices}
                    onChange={(e) => {
                      markVisited(1);
                      setAnswers((a) => ({ ...a, inputDevice: e.target.value }));
                    }}
                  >
                    <option value="">По умолчанию{devices.defaultInput ? ` (${devices.defaultInput})` : ""}</option>
                    {devices.inputs.map((d) => (
                      <option key={d} value={d}>
                        {d}
                      </option>
                    ))}
                  </select>
                </div>

                {audioError && (
                  <div className="w-inline-error" role="alert">
                    <span>Не удалось загрузить микрофоны: {audioError}</span>
                    <button
                      type="button"
                      className="w-error-retry"
                      disabled={loadingDevices}
                      onClick={() => void loadAudioDevices()}
                    >
                      {loadingDevices ? "Обновляю…" : "Повторить"}
                    </button>
                  </div>
                )}

                <div className="w-voice-box">
                  <div className="w-voice-top">
                    <div className="w-voice-copy">
                      <div className="w-voice-prompt">
                        {micTestRunning
                          ? phasePrompt(micTestPhase)
                          : modelsReady
                            ? vy
                              ? "Скажите: «Джарвис, какая сегодня погода?»"
                              : "Скажи: «Джарвис, какая сегодня погода?»"
                            : "Уровень выбранного микрофона"}
                      </div>
                      <div className={`w-voice-state${micTestRunning ? " is-listening" : ""}`}>
                        {micTestRunning && <span className="w-voice-dot" aria-hidden="true" />}
                        {micMeterError ? (
                          <span className="w-voice-err">{micMeterError}</span>
                        ) : micTestRunning ? (
                          "Изолированная проверка — без записи в чат"
                        ) : micTestError ? (
                          <span className="w-voice-err">{micTestError}</span>
                        ) : micTestResult ? (
                          micTestResult.advice
                        ) : modelsReady ? (
                          vy ? (
                            "Нажмите «Проверить», чтобы убедиться, что Джарвис чисто слышит"
                          ) : (
                            "Нажми «Проверить», чтобы убедиться, что Джарвис чисто слышит"
                          )
                        ) : (
                          "Говорите в микрофон — уровень видно сразу, проверка речи откроется после загрузки модели"
                        )}
                      </div>
                    </div>
                    <button
                      type="button"
                      className={`w-btn ${micTestRunning ? "w-btn-quiet" : "w-btn-primary"}`}
                      disabled={micTestRunning}
                      onClick={() => void startMicTest()}
                    >
                      <Icon name="mic" size={14} />
                      <span>
                        {micTestRunning ? "Слушаю…" : micTestResult || micTestError ? "Ещё раз" : "Проверить"}
                      </span>
                    </button>
                  </div>

                  <MicMeter level={micLevel} active={!micMeterError} />

                  {micTestRunning && (
                    <div className="w-progress-bar" aria-hidden="true">
                      <span style={{ transform: `scaleX(${micTestTotalProgress})` }} />
                    </div>
                  )}

                  {micTestResult && !micTestRunning && micTestResult.sttAvailable && (
                    <div className={`w-heard${micTestResult.transcript ? "" : " is-empty"}`} role="status">
                      <Icon name={micTestResult.transcript ? "check" : "alert"} size={13} />
                      <span>
                        {micTestResult.transcript
                          ? `Услышал: «${micTestResult.transcript}»`
                          : "Речь не разобрана — проверьте микрофон и попробуйте ещё раз"}
                      </span>
                    </div>
                  )}
                  <p className="w-voice-note">Проверка работает локально и не меняет настройки до сохранения</p>
                </div>

                {!modelsReady && (
                  <div className="w-model-card">
                    <div className="w-model-info">
                      <div className="w-rhythm-title">Локальная речевая модель</div>
                      <div className="w-rhythm-hint">
                        {modelDownloadError ? (
                          <span className="w-voice-err">{modelDownloadError}</span>
                        ) : modelDownloading ? (
                          modelDownloadPct >= 100 ? (
                            "Распаковка модели распознавания…"
                          ) : (
                            `Скачиваю распознавание речи: ${Math.floor(modelDownloadPct)}%`
                          )
                        ) : (
                          "Нужна для распознавания фраз и отклика на «Джарвис, …»"
                        )}
                      </div>
                      {modelDownloading && (
                        <div className="w-progress-bar" aria-hidden="true">
                          <span style={{ width: `${modelDownloadPct}%` }} />
                        </div>
                      )}
                    </div>
                    <div className="w-model-actions">
                      {modelDownloading ? (
                        <button type="button" className="w-btn w-btn-quiet w-btn-sm" onClick={cancelModelDownload}>
                          Отмена
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="w-btn w-btn-primary w-btn-sm"
                          onClick={() => void startModelDownload()}
                        >
                          <Icon name="drop" size={14} />
                          <span>
                            {modelDownloadError ? "Повторить" : `Скачать, ${formatMegabytes(speechDownloadBytes)}`}
                          </span>
                        </button>
                      )}
                    </div>
                  </div>
                )}

                <div className={`w-switch-row${!modelsReady ? " is-pending" : ""}`}>
                  <div>
                    <div className="w-rhythm-title">Откликаться на «Джарвис, …»</div>
                    <div className="w-rhythm-hint">
                      {modelsReady
                        ? "Держать микрофон готовым к обращению по имени"
                        : modelDownloading && wakeWordAfterDownload
                          ? "Ожидает загрузки модели — включится сразу после скачивания"
                          : "Доступно после загрузки речевой модели — нажмите, чтобы скачать и включить"}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={wakeWordChecked}
                    aria-label="Откликаться на имя"
                    className={`w-switch${wakeWordChecked ? " is-on" : ""}${!modelsReady && wakeWordAfterDownload ? " is-pending" : ""}`}
                    onClick={() => {
                      markVisited(1);
                      if (modelsReady) {
                        setAnswers((a) => ({ ...a, wakeWord: !a.wakeWord }));
                        pulseHappy();
                      } else if (modelDownloading) {
                        setWakeWordAfterDownload((v) => !v);
                      } else {
                        setWakeWordAfterDownload(true);
                        void startModelDownload();
                      }
                    }}
                  >
                    <span />
                  </button>
                </div>
              </div>
            )}

            {step === 2 && (
              <div className="w-done">
                <div className="w-title-block is-center">
                  <h1>{trimmedName ? `Готово, ${trimmedName}!` : "Всё готово!"}</h1>
                  <p className="w-sub">
                    {vy
                      ? "Я запомнил ваши настройки. Попробуйте первую команду:"
                      : "Я запомнил твои настройки. Попробуй первую команду:"}
                  </p>
                </div>

                <ul className="w-tips">
                  <li>
                    <span className="w-tip-icon">
                      <Icon name="chat" size={16} />
                    </span>
                    <div className="w-tip-body">
                      <strong>Быстрый чат</strong>
                      <span>
                        {vy
                          ? "Откройте или сверните окно разговора с любого экрана"
                          : "Открой или сверни окно разговора с любого экрана"}
                      </span>
                    </div>
                    <Keycaps value={baseSettings.shortcuts.workspace} />
                  </li>
                  <li>
                    <span className="w-tip-icon">
                      <Icon name="mic" size={16} />
                    </span>
                    <div className="w-tip-body">
                      <strong>{wakeWordTipActive ? "Голосом: «Джарвис, …»" : "Голосовой режим"}</strong>
                      <span>
                        {wakeWordTipActive
                          ? vy
                            ? "Зовите по имени или включайте клавишей"
                            : "Зови по имени или включай клавишей"
                          : vy
                            ? "Включайте голосовой режим клавишей или кнопкой на острове"
                            : "Включай голосовой режим клавишей или кнопкой на острове"}
                      </span>
                    </div>
                    <Keycaps value={baseSettings.shortcuts.voice} />
                  </li>
                  <li>
                    <span className="w-tip-icon">
                      <Icon name="clipboard" size={16} />
                    </span>
                    <div className="w-tip-body">
                      <strong>История буфера обмена</strong>
                      <span>Поиск по скопированным текстам и вставка по Enter</span>
                    </div>
                    <Keycaps value={baseSettings.shortcuts.clipboard} />
                  </li>
                  <li>
                    <span className="w-tip-icon">
                      <Icon name="area" size={16} />
                    </span>
                    <div className="w-tip-body">
                      <strong>Спроси про область</strong>
                      <span>Выделите область экрана или окно, чтобы задать вопрос</span>
                    </div>
                    <Keycaps value={baseSettings.shortcuts.area} />
                  </li>
                </ul>

                {shortcutProblems.length > 0 && (
                  <div className="w-shortcut-warn" role="status">
                    <span className="w-shortcut-warn-icon" aria-hidden="true">
                      <Icon name="alert" size={15} />
                    </span>
                    <span className="w-shortcut-warn-text">
                      {shortcutProblems.length === 1
                        ? `«${shortcutProblems[0]!.shortcut}» (${shortcutProblems[0]!.label}) занято другой программой.`
                        : `Занято сочетаний: ${shortcutProblems.length} (${shortcutProblems.map((p) => p.shortcut || p.label).join(", ")}).`}
                    </span>
                    <button
                      type="button"
                      className="w-shortcut-warn-btn"
                      onClick={() => void ipc.settings.open({ section: "general", focus: "shortcuts" })}
                    >
                      Настройки
                    </button>
                  </div>
                )}
              </div>
            )}
          </motion.section>
        </AnimatePresence>
      </main>

      {error && (
        <div className="w-error" role="alert">
          <span>{error.message}</span>
          {error.retry && (
            <button type="button" className="w-error-retry" onClick={error.retry}>
              Повторить
            </button>
          )}
        </div>
      )}

      <footer className="w-foot">
        {step === 0 ? (
          <>
            <button type="button" className="w-btn w-btn-ghost" disabled={saving} onClick={() => void handleLater()}>
              Позже
            </button>
            <div className="w-foot-right">
              <button type="button" className="w-btn w-btn-ghost" disabled={saving} onClick={handleSkip}>
                Пропустить
              </button>
              <button type="button" className="w-btn w-btn-primary" disabled={saving} onClick={handleNext}>
                Дальше
              </button>
            </div>
          </>
        ) : step === 1 ? (
          <>
            <button type="button" className="w-btn w-btn-ghost" disabled={saving} onClick={handleBack}>
              Назад
            </button>
            <div className="w-foot-right">
              <button type="button" className="w-btn w-btn-ghost" disabled={saving} onClick={handleSkip}>
                Пропустить
              </button>
              <button type="button" className="w-btn w-btn-primary" disabled={saving} onClick={handleNext}>
                {saving ? "Сохраняю…" : "Сохранить"}
              </button>
            </div>
          </>
        ) : (
          <div className="w-foot-center">
            <button type="button" className="w-btn w-btn-primary w-btn-wide" onClick={() => void handleFinish()}>
              Готово
            </button>
          </div>
        )}
      </footer>
    </div>
  );
}

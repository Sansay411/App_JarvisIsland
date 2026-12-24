// First-run «Знакомство» flow: a calm, 6-step introduction so JARVIS knows
// who it is talking to, what matters to them, their daily rhythm, and their
// microphone from the very first minute. Every step is skippable.

import { AnimatePresence, motion, useMotionValue, useReducedMotion, useSpring, type MotionValue } from "motion/react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { errorMessage } from "../lib/ipc";
import { hasTauri } from "../lib/workspace-ipc";
import { Eyes, type EyeMood } from "../island/Eyes";
import type { Emote } from "../store/emote";
import { TitleBar } from "../settings/TitleBar";
import type { Settings } from "../settings/SettingsApp";
import { Icon } from "../ui/Icon";
import {
  clampGain,
  meterFraction,
  phasePrompt,
  testProgress,
  type MicMeter as NativeMicMeter,
  type MicTestPhase,
  type MicTestResult,
} from "../settings/micLevels";
import {
  DEFAULT_SPEECH_DOWNLOAD_BYTES,
  GOAL_OPTIONS,
  OCCUPATION_OPTIONS,
  STYLE_OPTIONS,
  answersFromSettings,
  applyOnboardingToSettings,
  areSpeechModelsReady,
  buildMemoryFacts,
  formatMegabytes,
  isWakeWordTipActive,
  mapGoalsToMentorTracks,
  remainingSpeechDownloadBytes,
  welcomeDownloadErrorText,
  type GoalId,
  type OnboardingAnswers,
  type OnboardingStep,
  type SpeechModelInfo,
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

const MIC_MONITOR_PING_MS = 2000;
const PRIMARY_STT_MODEL_ID = "gigaam-v4";

const FALLBACK_SETTINGS: Settings = {
  provider: { preset: "jarvis-cloud", baseUrl: "", model: "deepseek-flash", visionModel: "", temperature: 0.3 },
  voice: {
    enabled: true,
    engine: "local",
    ttsVoice: "edge:ru-RU-DmitryNeural",
    ttsRate: 1.1,
    autoSpeakReplies: false,
    wakeWord: false,
    realtimeUrl: "",
    model: "",
    voice: "",
    reuseLlmKey: true,
    inputDevice: "",
    outputDevice: "",
    duckMedia: true,
    cloudStt: true,
    circleToAsk: true,
    micGainMode: "auto",
    micGainDb: 0,
    noiseSuppression: "auto",
  },
  appearance: { skin: "amber" },
  persona: { userName: "", address: "ty", style: "witty", humor: 65 },
  shortcuts: { workspace: "Ctrl+Alt+J", voice: "Ctrl+Alt+K", clipboard: "Ctrl+Alt+V", area: "Ctrl+Alt+A" },
  privacy: { storeHistory: true, allowScreen: true, allowClipboardRead: false },
  clipboard: { enabled: true, maxItems: 100, keepDays: 7, skipSecrets: true, ignoredApps: [] },
  agent: { maxSteps: 24, confirmModerate: true, fullControl: false, virtualCursor: true, projectRoots: [], learnSkills: true, selfLearning: true },
  launchAtStartup: false,
  reduceMotion: false,
  updates: { autoCheck: true },
  planner: { workStart: "09:00", workEnd: "18:00", dayStartHour: 8, googleClientId: "", googleCalendarId: "primary", islandRemind: 10 },
  mentor: {
    guard: true,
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
  telegram: { enabled: true, chatId: 0, botUsername: "", morning: "08:30", evening: "21:30", remindBefore: 10, agent: true },
  onboarding: { done: false, version: 0, dismissedCount: 0 },
};

const FALLBACK_DEVICES: AudioDevices = {
  inputs: ["Микрофон (USB Audio)", "Гарнитура (Bluetooth Hands-Free)"],
  outputs: ["Динамики (Realtek Audio)"],
  defaultInput: "Микрофон (USB Audio)",
  defaultOutput: "Динамики (Realtek Audio)",
};

const TRACK_LABELS: Record<string, string> = {
  code: "код",
  english: "английский",
  mind: "логика",
  body: "спорт",
  projects: "проекты",
};

const TOTAL_STEPS = 6; // steps 0..5, then step 6 = «Готово»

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
        const h = active ? Math.max(4, Math.round(4 + clamped * 20 * weight)) : 4;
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
  onQaSaved?: (payload: { settings: Settings; facts: string[] }) => void;
}

export default function WelcomeApp({ initialStep = 0, initialModelsReady, qaMode = false, onQaSaved }: WelcomeAppProps = {}) {
  const [step, setStep] = useState<OnboardingStep>(initialStep);
  const [dir, setDir] = useState<1 | -1>(1);
  const [baseSettings, setBaseSettings] = useState<Settings>(FALLBACK_SETTINGS);
  const [answers, setAnswers] = useState<OnboardingAnswers>(() => answersFromSettings(FALLBACK_SETTINGS));
  const [skipped, setSkipped] = useState<Set<number>>(() => new Set());
  const [devices, setDevices] = useState<AudioDevices>(FALLBACK_DEVICES);
  const [modelsReady, setModelsReady] = useState<boolean>(() => initialModelsReady ?? (qaMode || !hasTauri()));
  const [speechDownloadBytes, setSpeechDownloadBytes] = useState<number>(DEFAULT_SPEECH_DOWNLOAD_BYTES);
  const [modelProgress, setModelProgress] = useState<ModelProgress | null>(null);
  const [wakeWordAfterDownload, setWakeWordAfterDownload] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Voice monitor & isolated MicLab test state on Step 5.
  const [micMeterError, setMicMeterError] = useState<string | null>(null);
  const [micTestPhase, setMicTestPhase] = useState<MicTestPhase>("idle");
  const [micTestProgress, setMicTestProgress] = useState(0);
  const [micTestResult, setMicTestResult] = useState<MicTestResult | null>(null);
  const [micTestError, setMicTestError] = useState<string | null>(null);
  const micLevel = useMotionValue(0);
  const testRunIdRef = useRef(0);
  const qaSimTimers = useRef<number[]>([]);
  const qaDownloadTimer = useRef<number | null>(null);

  const micParams = useMemo(
    () => ({
      device: answers.inputDevice,
      gainMode: baseSettings.voice.micGainMode ?? "auto",
      gainDb: clampGain(baseSettings.voice.micGainDb ?? 0),
      noise: baseSettings.voice.noiseSuppression ?? "auto",
    }),
    [answers.inputDevice, baseSettings.voice.micGainMode, baseSettings.voice.micGainDb, baseSettings.voice.noiseSuppression],
  );
  const micParamsRef = useRef(micParams);
  micParamsRef.current = micParams;
  const micTestRunning = micTestPhase === "silence" || micTestPhase === "speech" || micTestPhase === "analyzing";
  const modelDownloading = modelProgress?.state === "downloading";
  const modelDownloadError = modelProgress?.state === "error" ? welcomeDownloadErrorText(modelProgress.error ?? "") : null;
  const modelDownloadPct = modelDownloading ? Math.min(100, (modelProgress.done / Math.max(1, modelProgress.total)) * 100) : 0;

  // Eye presence: gaze + reactive mood & one-shot emotes.
  const notchRef = useRef<HTMLDivElement>(null);
  const lookX = useSpring(0, { stiffness: 160, damping: 22 });
  const [lookY, setLookY] = useState(0);
  const [eyeMood, setEyeMood] = useState<EyeMood>("attentive");
  const [eyeEmote, setEyeEmote] = useState<Emote | null>("wake");
  const [eyeEmoteSeq, setEyeEmoteSeq] = useState(1);
  const reactTimer = useRef<number | undefined>(undefined);
  const reduced = Boolean(useReducedMotion() || baseSettings.reduceMotion);

  const pulseHappy = useCallback((kind?: Emote) => {
    window.clearTimeout(reactTimer.current);
    setEyeMood("happy");
    if (kind) {
      setEyeEmote(kind);
      setEyeEmoteSeq((n) => n + 1);
    }
    reactTimer.current = window.setTimeout(() => {
      setEyeMood("attentive");
      setEyeEmote(null);
    }, kind ? 1200 : 950);
  }, []);

  // Sync external initialStep changes in QA harness.
  useEffect(() => {
    setStep(initialStep);
    if (initialStep === 6) {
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

  // Load real settings, audio devices, and STT model readiness in Tauri.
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
    void invoke<AudioDevices>("audio_devices")
      .then((d) => active && d && setDevices(d))
      .catch(() => {});
    refreshModels();
    return () => {
      active = false;
    };
  }, [qaMode, refreshModels]);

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
      setAnswers((a) => ({ ...a, wakeWord: true }));
      setWakeWordAfterDownload(false);
      pulseHappy("heart");
    }
  }, [modelsReady, pulseHappy, wakeWordAfterDownload]);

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

  // Keep native MicLab monitor running while on Step 5, and release the mic when leaving or closing.
  useEffect(() => {
    if (step !== 5) {
      stopMicActivity();
      return;
    }

    if (!hasTauri() || qaMode) {
      // Browser/QA preview: animate a live level meter immediately on Step 5.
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
    if (step === 5 && hasTauri() && !qaMode && document.visibilityState === "visible") {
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
  }, [answers.inputDevice, devices.defaultInput, micParams, micTestRunning, modelsReady, pulseHappy, qaMode]);

  const goTo = useCallback(
    (next: OnboardingStep, direction?: 1 | -1) => {
      setError(null);
      setDir(direction ?? (next >= step ? 1 : -1));
      setStep(next);
      if (next === 6) {
        setEyeMood("happy");
        setEyeEmote("star");
        setEyeEmoteSeq((n) => n + 1);
      }
    },
    [step],
  );

  const commitAll = useCallback(
    async (skippedFinal: Set<number>) => {
      stopMicActivity();
      setSaving(true);
      setError(null);
      try {
        const updatedSettings = applyOnboardingToSettings(baseSettings, answers, skippedFinal, { modelsReady });
        const facts = buildMemoryFacts(answers, skippedFinal);
        if (hasTauri() && !qaMode) {
          await invoke("settings_save", { settings: updatedSettings });
          for (const text of facts) {
            await invoke("memory_add", { text });
          }
        }
        setBaseSettings(updatedSettings);
        onQaSaved?.({ settings: updatedSettings, facts });
        goTo(6, 1);
      } catch (e) {
        setError(`Не удалось сохранить настройки: ${errorMessage(e)}`);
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

    if (step < 5) {
      goTo((step + 1) as OnboardingStep, 1);
    } else if (step === 5) {
      void commitAll(nextSkipped);
    }
  }, [commitAll, goTo, saving, skipped, step]);

  const handleSkip = useCallback(() => {
    if (saving) return;
    const nextSkipped = new Set(skipped);
    nextSkipped.add(step);
    setSkipped(nextSkipped);

    if (step < 5) {
      goTo((step + 1) as OnboardingStep, 1);
    } else if (step === 5) {
      void commitAll(nextSkipped);
    }
  }, [commitAll, goTo, saving, skipped, step]);

  const handleBack = useCallback(() => {
    if (saving || step <= 0 || step >= 6) return;
    goTo((step - 1) as OnboardingStep, -1);
  }, [goTo, saving, step]);

  const handleLater = useCallback(() => {
    stopMicActivity();
    if (hasTauri() && !qaMode) {
      void invoke("welcome_dismiss").catch(() => {});
    }
  }, [qaMode, stopMicActivity]);

  const handleFinish = useCallback(() => {
    stopMicActivity();
    if (hasTauri() && !qaMode) {
      void invoke("welcome_complete").catch(() => {});
    }
  }, [qaMode, stopMicActivity]);

  // Keyboard navigation: Enter advances, Alt+ArrowLeft steps back.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || saving) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (e.key === "Enter" && tag !== "BUTTON" && tag !== "SELECT" && tag !== "TEXTAREA") {
        e.preventDefault();
        if (step === 6) handleFinish();
        else handleNext();
      } else if (e.altKey && e.key === "ArrowLeft" && step > 0 && step < 6) {
        e.preventDefault();
        handleBack();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [handleBack, handleFinish, handleNext, saving, step]);

  const vy = answers.address === "vy";
  const trimmedName = answers.userName.trim();
  const mappedTracks = useMemo(() => mapGoalsToMentorTracks(answers.goals), [answers.goals]);
  const activeOccupation = OCCUPATION_OPTIONS.find((o) => o.id === answers.occupation);

  const toggleGoal = (id: GoalId) => {
    setAnswers((a) => {
      const has = a.goals.includes(id);
      const goals = has ? a.goals.filter((g) => g !== id) : [...a.goals, id];
      if (!has) pulseHappy();
      return { ...a, goals };
    });
  };

  const effectiveMood: EyeMood = step === 5 && micTestRunning ? "listening" : eyeMood;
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
      <TitleBar allowMaximize={false} onClose={step === 6 ? handleFinish : handleLater} />

      <header className="w-head" data-tauri-drag-region>
        <div className="w-notch" ref={notchRef}>
          <Eyes
            mood={effectiveMood}
            level={step === 5 ? micLevel : undefined}
            lookX={stillEyes ? undefined : lookX}
            lookY={stillEyes ? 0 : lookY}
            scale={1.72}
            emote={eyeEmote}
            emoteSeq={eyeEmoteSeq}
            onBoop={() => pulseHappy("boop")}
          />
        </div>

        {step < TOTAL_STEPS && (
          <nav className="w-dots" aria-label="Шаги знакомства">
            {Array.from({ length: TOTAL_STEPS }, (_, idx) => {
              const active = step === idx;
              const passed = idx < step;
              return (
                <button
                  key={idx}
                  type="button"
                  className={`w-dot${active ? " is-active" : passed ? " is-done" : ""}`}
                  aria-label={`Шаг ${idx + 1} из ${TOTAL_STEPS}`}
                  aria-current={active ? "step" : undefined}
                  onClick={() => goTo(idx as OnboardingStep)}
                />
              );
            })}
          </nav>
        )}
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
              <div className="w-hero">
                <h1>Привет, я Джарвис</h1>
                <p className="w-lead">
                  Живу в острове наверху экрана и помогаю с делами, планами и голосом. Давай познакомимся за минуту, чтобы я сразу говорил как надо.
                </p>
                <div className="w-pillars" aria-hidden="true">
                  <div className="w-pillar">
                    <Icon name="chat" size={16} />
                    <span>Имя и тон</span>
                  </div>
                  <div className="w-pillar">
                    <Icon name="target" size={16} />
                    <span>Цели и ритм</span>
                  </div>
                  <div className="w-pillar">
                    <Icon name="mic" size={16} />
                    <span>Голос</span>
                  </div>
                </div>
              </div>
            )}

            {step === 1 && (
              <div className="w-form">
                <div className="w-title-block">
                  <h1>{vy ? "Как к вам обращаться?" : "Как к тебе обращаться?"}</h1>
                  <p className="w-sub">Буду иногда называть по имени — без навязчивости.</p>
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
                    onChange={(e) => setAnswers((a) => ({ ...a, userName: e.target.value }))}
                    onBlur={() => {
                      if (answers.userName.trim()) pulseHappy("wink");
                    }}
                  />
                </div>

                <div className="w-field-row">
                  <span className="w-label">Обращение</span>
                  <div className="w-seg" role="radiogroup" aria-label="Обращение">
                    {(
                      [
                        { id: "ty", label: "На «ты»" },
                        { id: "vy", label: "На «вы»" },
                      ] as const
                    ).map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        role="radio"
                        aria-checked={answers.address === opt.id}
                        className={`w-seg-btn${answers.address === opt.id ? " is-on" : ""}`}
                        onClick={() => {
                          setAnswers((a) => ({ ...a, address: opt.id }));
                          pulseHappy();
                        }}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="w-field-col">
                  <span className="w-label">Манера общения</span>
                  <div className="w-style-grid" role="radiogroup" aria-label="Манера общения">
                    {STYLE_OPTIONS.map((opt) => {
                      const on = answers.style === opt.id;
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          role="radio"
                          aria-checked={on}
                          className={`w-style-card${on ? " is-on" : ""}`}
                          onClick={() => {
                            setAnswers((a) => ({ ...a, style: opt.id }));
                            pulseHappy(opt.id === "witty" ? "wink" : undefined);
                          }}
                        >
                          <span className="w-style-title">{opt.label}</span>
                          <span className="w-style-hint">{opt.hint}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
            )}

            {step === 2 && (
              <div className="w-form">
                <div className="w-title-block">
                  <h1>{vy ? "Чем вы занимаетесь?" : "Чем ты занимаешься?"}</h1>
                  <p className="w-sub">Запомню в разделе «Память», чтобы лучше понимать контекст задач.</p>
                </div>

                <div className="w-chips" role="radiogroup" aria-label="Занятие">
                  {OCCUPATION_OPTIONS.map((opt) => {
                    const on = answers.occupation === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        role="radio"
                        aria-checked={on}
                        className={`w-chip${on ? " is-on" : ""}`}
                        onClick={() => {
                          setAnswers((a) => ({ ...a, occupation: a.occupation === opt.id ? null : opt.id }));
                          if (!on) pulseHappy("determined");
                        }}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>

                <div className="w-field-col">
                  <label className="w-label" htmlFor="w-occupation-detail">
                    Коротко о главном <span className="w-opt">(необязательно)</span>
                  </label>
                  <input
                    id="w-occupation-detail"
                    className="w-input"
                    value={answers.occupationDetail}
                    placeholder={activeOccupation?.placeholder ?? "Например: разработка на Rust, дизайн, учёба…"}
                    onChange={(e) => setAnswers((a) => ({ ...a, occupationDetail: e.target.value }))}
                  />
                </div>
              </div>
            )}

            {step === 3 && (
              <div className="w-form">
                <div className="w-title-block">
                  <h1>Что сейчас важнее всего?</h1>
                  <p className="w-sub">Можно выбрать несколько — подстрою советы и треки наставника.</p>
                </div>

                <div className="w-chips w-chips-multi" role="group" aria-label="Цели и интересы">
                  {GOAL_OPTIONS.map((g) => {
                    const on = answers.goals.includes(g.id);
                    return (
                      <button
                        key={g.id}
                        type="button"
                        aria-pressed={on}
                        className={`w-chip${on ? " is-on" : ""}`}
                        onClick={() => toggleGoal(g.id)}
                      >
                        {on && <Icon name="check" size={13} className="w-chip-check" />}
                        <span>{g.label}</span>
                      </button>
                    );
                  })}
                </div>

                {mappedTracks && (
                  <p className="w-meta">
                    Треки наставника: {mappedTracks.map((t) => TRACK_LABELS[t] ?? t).join(", ")}.
                  </p>
                )}
              </div>
            )}

            {step === 4 && (
              <div className="w-form">
                <div className="w-title-block">
                  <h1>{vy ? "Ваш ритм дня" : "Твой ритм дня"}</h1>
                  <p className="w-sub">Поможет планировать глубокую работу и не отвлекать не вовремя.</p>
                </div>

                <div className="w-rhythm-card">
                  <div className="w-rhythm-row">
                    <div>
                      <div className="w-rhythm-title">Рабочие или учебные часы</div>
                      <div className="w-rhythm-hint">Сохранится в настройках планировщика</div>
                    </div>
                    <div className="w-time-pair">
                      <input
                        type="time"
                        className="w-time"
                        aria-label="Начало рабочего дня"
                        value={answers.workStart}
                        onChange={(e) => {
                          setAnswers((a) => ({ ...a, workStart: e.target.value }));
                          pulseHappy();
                        }}
                      />
                      <span className="w-dash">—</span>
                      <input
                        type="time"
                        className="w-time"
                        aria-label="Конец рабочего дня"
                        value={answers.workEnd}
                        onChange={(e) => {
                          setAnswers((a) => ({ ...a, workEnd: e.target.value }));
                          pulseHappy();
                        }}
                      />
                    </div>
                  </div>

                  <div className="w-rhythm-row">
                    <div>
                      <div className="w-rhythm-title">Обычный подъём и сон</div>
                      <div className="w-rhythm-hint">Запомню в «Памяти» для режима дня</div>
                    </div>
                    <div className="w-time-pair">
                      <input
                        type="time"
                        className="w-time"
                        aria-label="Время подъёма"
                        value={answers.wakeTime}
                        onChange={(e) => setAnswers((a) => ({ ...a, wakeTime: e.target.value }))}
                      />
                      <span className="w-dash">—</span>
                      <input
                        type="time"
                        className="w-time"
                        aria-label="Время сна"
                        value={answers.sleepTime}
                        onChange={(e) => setAnswers((a) => ({ ...a, sleepTime: e.target.value }))}
                      />
                    </div>
                  </div>
                </div>
              </div>
            )}

            {step === 5 && (
              <div className="w-form">
                <div className="w-title-block">
                  <h1>Проверим голос</h1>
                  <p className="w-sub">Можно выбрать микрофон и сразу убедиться, что Джарвис хорошо слышит.</p>
                </div>

                <div className="w-field-row">
                  <label className="w-label" htmlFor="w-mic">
                    Микрофон
                  </label>
                  <select
                    id="w-mic"
                    className="w-select"
                    value={answers.inputDevice}
                    onChange={(e) => setAnswers((a) => ({ ...a, inputDevice: e.target.value }))}
                  >
                    <option value="">По умолчанию{devices.defaultInput ? ` (${devices.defaultInput})` : ""}</option>
                    {devices.inputs.map((d) => (
                      <option key={d} value={d}>
                        {d}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="w-voice-box">
                  <div className="w-voice-top">
                    <div className="w-voice-copy">
                      <div className="w-voice-prompt">
                        {micTestRunning
                          ? phasePrompt(micTestPhase)
                          : modelsReady
                            ? "Скажите: «Джарвис, какая сегодня погода?»"
                            : "Уровень выбранного микрофона"}
                      </div>
                      <div className="w-voice-state">
                        {micMeterError ? (
                          <span className="w-voice-err">{micMeterError}</span>
                        ) : micTestRunning ? (
                          "Изолированная проверка — без записи в чат"
                        ) : micTestError ? (
                          <span className="w-voice-err">{micTestError}</span>
                        ) : micTestResult ? (
                          micTestResult.advice
                        ) : modelsReady ? (
                          "Нажмите «Проверить», чтобы убедиться, что Джарвис чисто слышит"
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
                      <span>{micTestRunning ? "Слушаю…" : micTestResult || micTestError ? "Ещё раз" : "Проверить"}</span>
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
                </div>

                {!modelsReady && (
                  <div className="w-model-card">
                    <div className="w-model-info">
                      <div className="w-rhythm-title">Локальная речевая модель</div>
                      <div className="w-rhythm-hint">
                        {modelDownloadError ? (
                          <span className="w-voice-err">{modelDownloadError}</span>
                        ) : modelDownloading ? (
                          modelDownloadPct >= 100
                            ? "Распаковка модели распознавания…"
                            : `Скачиваю GigaAM v4 и Silero VAD — ${Math.floor(modelDownloadPct)}%`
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

            {step === 6 && (
              <div className="w-done">
                <div className="w-title-block is-center">
                  <h1>{trimmedName ? `Готово, ${trimmedName}!` : "Всё готово!"}</h1>
                  <p className="w-sub">
                    {vy ? "Я запомнил ваши предпочтения. Три короткие подсказки на старт:" : "Я всё запомнил. Три короткие подсказки на старт:"}
                  </p>
                </div>

                <ul className="w-tips">
                  <li>
                    <span className="w-tip-icon">
                      <Icon name="chat" size={16} />
                    </span>
                    <div className="w-tip-body">
                      <strong>Быстрый чат</strong>
                      <span>Открыть или свернуть окно разговора с любого экрана</span>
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
                          ? "Зовите по имени или включайте клавишей"
                          : "Включайте голосовой режим клавишей или кнопкой на острове"}
                      </span>
                    </div>
                    <Keycaps value={baseSettings.shortcuts.voice} />
                  </li>
                  <li>
                    <span className="w-tip-icon">
                      <Icon name="settings" size={16} />
                    </span>
                    <div className="w-tip-body">
                      <strong>Настройки и память</strong>
                      <span>Иконка в трее или шестерёнка на острове — там можно изменить всё</span>
                    </div>
                  </li>
                </ul>
              </div>
            )}
          </motion.section>
        </AnimatePresence>
      </main>

      {error && (
        <div className="w-error" role="alert">
          {error}
        </div>
      )}

      <footer className="w-foot">
        {step === 0 ? (
          <>
            <button type="button" className="w-btn w-btn-ghost" onClick={handleLater}>
              Позже
            </button>
            <button type="button" className="w-btn w-btn-primary" onClick={handleNext}>
              Познакомиться
            </button>
          </>
        ) : step < 6 ? (
          <>
            <button type="button" className="w-btn w-btn-ghost" disabled={saving} onClick={handleBack}>
              Назад
            </button>
            <div className="w-foot-right">
              <button type="button" className="w-btn w-btn-ghost" disabled={saving} onClick={handleSkip}>
                Пропустить
              </button>
              <button type="button" className="w-btn w-btn-primary" disabled={saving} onClick={handleNext}>
                {saving ? "Сохраняю…" : step === 5 ? "Сохранить" : "Дальше"}
              </button>
            </div>
          </>
        ) : (
          <div className="w-foot-center">
            <button type="button" className="w-btn w-btn-primary w-btn-wide" onClick={handleFinish}>
              Готово
            </button>
          </div>
        )}
      </footer>
    </div>
  );
}

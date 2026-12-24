// First-run «Знакомство» flow: 3 fast-value steps — Name & Tone, Mic Check,
// and First Try — so new users reach JARVIS voice and chat value within a minute.
// Every step is skippable and unvisited steps never mutate settings or memory.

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
import { clampGain, meterFraction, type MicMeter as MicMeterPayload } from "../settings/micLevels";
import { Icon } from "../ui/Icon";
import {
  STEP_LABELS,
  STYLE_OPTIONS,
  answersFromSettings,
  applyOnboardingToSettings,
  buildMemoryFacts,
  type OnboardingAnswers,
  type OnboardingStep,
} from "./onboarding";
import "./welcome.css";

interface AudioDevices {
  inputs: string[];
  outputs: string[];
  defaultInput: string | null;
  defaultOutput: string | null;
}

interface BannerError {
  message: string;
  retry?: () => void;
}

type MicPhase = "idle" | "connecting" | "listening" | "heard";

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
const MIC_PING_MS = 2000;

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
  qaMode?: boolean;
  onQaSaved?: (payload: { settings: Settings; facts: string[] }) => void;
}

export default function WelcomeApp({ initialStep = 0, qaMode = false, onQaSaved }: WelcomeAppProps = {}) {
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
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<BannerError | null>(null);

  // Isolated microphone check state on Step 2 (index 1).
  const [micTesting, setMicTesting] = useState(false);
  const [micPhase, setMicPhase] = useState<MicPhase>("idle");
  const [micHint, setMicHint] = useState<string | null>(null);
  const [heardSpeech, setHeardSpeech] = useState(false);
  const micLevel = useMotionValue(0);
  const browserMicCleanup = useRef<(() => void) | null>(null);
  const qaSimTimers = useRef<number[]>([]);
  const monitorPingRef = useRef<number | null>(null);
  const monitorActiveRef = useRef(false);
  const heardSpeechRef = useRef(false);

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
    [answers.inputDevice, baseSettings.voice.micGainDb, baseSettings.voice.micGainMode, baseSettings.voice.noiseSuppression],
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
    reactTimer.current = window.setTimeout(() => {
      setEyeMood("attentive");
      setEyeEmote(null);
    }, kind ? 1200 : 950);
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

  // Load real settings and audio devices in live Tauri.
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
    return () => {
      active = false;
    };
  }, [loadAudioDevices, qaMode]);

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

  const stopMicTest = useCallback(() => {
    for (const t of qaSimTimers.current) window.clearTimeout(t);
    qaSimTimers.current = [];
    if (monitorPingRef.current !== null) {
      window.clearInterval(monitorPingRef.current);
      monitorPingRef.current = null;
    }
    browserMicCleanup.current?.();
    browserMicCleanup.current = null;
    setMicTesting(false);
    setMicPhase("idle");
    micLevel.set(0);
    if (hasTauri() && !qaMode && monitorActiveRef.current) {
      monitorActiveRef.current = false;
      void invoke("voice_mic_monitor", { on: false, mic: micParamsRef.current }).catch(() => {});
    }
  }, [micLevel, qaMode]);

  // Clean up mic test when leaving Step 2 or unmounting.
  useEffect(() => {
    if (step !== 1 && micTesting) {
      stopMicTest();
    }
  }, [step, micTesting, stopMicTest]);

  useEffect(() => () => stopMicTest(), [stopMicTest]);

  // Update isolated mic monitor immediately if the user switches microphones while testing.
  useEffect(() => {
    if (!micTesting || !hasTauri() || qaMode || !monitorActiveRef.current) return;
    void invoke("voice_mic_monitor", { on: true, mic: micParams }).catch((e) => {
      setMicHint(errorMessage(e));
    });
  }, [micParams, micTesting, qaMode]);

  // Listen to isolated voice:mic-meter events while testing microphone on Step 2.
  useEffect(() => {
    if (!micTesting || !hasTauri() || qaMode) return;
    let alive = true;
    const offMeter = listen<MicMeterPayload>("voice:mic-meter", (e) => {
      if (!alive) return;
      const payload = e.payload;
      if (payload.error) {
        setMicHint(payload.error);
        stopMicTest();
        return;
      }
      micLevel.set(meterFraction(payload.db));
      if (payload.speech) {
        setMicPhase("heard");
        if (!heardSpeechRef.current) {
          heardSpeechRef.current = true;
          setHeardSpeech(true);
          pulseHappy("heart");
        }
      } else if (!heardSpeechRef.current) {
        setMicPhase("listening");
      }
    });
    return () => {
      alive = false;
      void offMeter.then((off) => off());
    };
  }, [micLevel, micTesting, pulseHappy, qaMode, stopMicTest]);

  // Browser Web Audio fallback when voice_mic_monitor is unavailable.
  const startBrowserMeter = useCallback(async (): Promise<boolean> => {
    if (typeof navigator === "undefined" || !navigator.mediaDevices?.getUserMedia) return false;
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const ctx = new AudioContext();
      const src = ctx.createMediaStreamSource(stream);
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 512;
      src.connect(analyser);
      const buf = new Float32Array(analyser.fftSize);
      let raf = 0;
      const tick = () => {
        analyser.getFloatTimeDomainData(buf);
        let sum = 0;
        for (const v of buf) sum += v * v;
        const rms = Math.sqrt(sum / buf.length);
        const db = 20 * Math.log10(Math.max(rms, 1e-5));
        micLevel.set(Math.max(0, Math.min(1, (db + 52) / 42)));
        raf = requestAnimationFrame(tick);
      };
      raf = requestAnimationFrame(tick);
      browserMicCleanup.current = () => {
        cancelAnimationFrame(raf);
        stream.getTracks().forEach((t) => t.stop());
        void ctx.close().catch(() => {});
      };
      return true;
    } catch {
      return false;
    }
  }, [micLevel]);

  const startMicTest = useCallback(async () => {
    markVisited(1);
    setMicHint(null);
    setHeardSpeech(false);
    heardSpeechRef.current = false;
    setMicTesting(true);

    if (!hasTauri() || qaMode) {
      setMicPhase("listening");
      let t = 0;
      const iv = window.setInterval(() => {
        t += 1;
        const wave = 0.28 + 0.54 * Math.abs(Math.sin(t * 0.42)) * Math.abs(Math.cos(t * 0.19));
        micLevel.set(wave);
      }, 65);
      qaSimTimers.current.push(iv);
      const done = window.setTimeout(() => {
        heardSpeechRef.current = true;
        setHeardSpeech(true);
        setMicPhase("heard");
        pulseHappy("heart");
      }, 1400);
      qaSimTimers.current.push(done);
      return;
    }

    try {
      setMicPhase("connecting");
      await invoke("voice_mic_monitor", { on: true, mic: micParamsRef.current });
      monitorActiveRef.current = true;
      setMicPhase("listening");
      monitorPingRef.current = window.setInterval(() => {
        if (document.visibilityState === "visible" && monitorActiveRef.current) {
          void invoke("voice_mic_monitor", { on: true, mic: micParamsRef.current }).catch(() => {});
        }
      }, MIC_PING_MS);
    } catch (e) {
      const ok = await startBrowserMeter();
      setMicHint(errorMessage(e));
      if (!ok) {
        setMicTesting(false);
        setMicPhase("idle");
      } else {
        setMicPhase("listening");
      }
    }
  }, [markVisited, micLevel, pulseHappy, qaMode, startBrowserMeter]);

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
      stopMicTest();
      setSaving(true);
      setError(null);
      try {
        const updatedSettings = applyOnboardingToSettings(baseSettings, answers, skippedFinal, visitedFinal);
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
    [answers, baseSettings, goTo, onQaSaved, qaMode, stopMicTest],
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
    stopMicTest();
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
  }, [qaMode, stopMicTest]);

  const handleFinish = useCallback(async () => {
    stopMicTest();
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
  }, [qaMode, stopMicTest]);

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

  const micStatusText = useMemo(() => {
    if (micPhase === "connecting") return "Подключаю микрофон…";
    if (micPhase === "listening") return vy ? "Слушаю — скажите фразу" : "Слушаю — скажи фразу";
    if (micPhase === "heard") return vy ? "Отлично вас слышу!" : "Отлично тебя слышу!";
    return vy ? "Нажмите «Проверить», чтобы увидеть уровень звука" : "Нажми «Проверить», чтобы увидеть уровень звука";
  }, [micPhase, vy]);

  const effectiveMood: EyeMood = step === 1 && micTesting ? "listening" : eyeMood;
  const stillEyes = effectiveMood === "listening" || effectiveMood === "speaking" || reduced;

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
            level={step === 1 && micTesting ? micLevel : undefined}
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
                  className={`w-dot${active ? " is-active" : passed ? " is-done" : ""}`}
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
                          markVisited(0);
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
                            markVisited(0);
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
                    <div>
                      <div className="w-voice-prompt">
                        {vy ? "Скажите: «Джарвис, привет»" : "Скажи: «Джарвис, привет»"}
                      </div>
                      <div className={`w-voice-state${micTesting ? " is-listening" : ""}`}>
                        {micTesting && <span className="w-voice-dot" aria-hidden="true" />}
                        <span>{micStatusText}</span>
                      </div>
                    </div>
                    <button
                      type="button"
                      className={`w-btn ${micTesting ? "w-btn-quiet" : "w-btn-primary"}`}
                      onClick={() => (micTesting ? stopMicTest() : void startMicTest())}
                    >
                      <Icon name="mic" size={14} />
                      <span>{micTesting ? "Остановить" : "Проверить"}</span>
                    </button>
                  </div>

                  <MicMeter level={micLevel} active={micTesting} />

                  {heardSpeech && (
                    <div className="w-heard" role="status">
                      <Icon name="check" size={13} />
                      <span>{vy ? "Сигнал есть — микрофон вас слышит" : "Сигнал есть — микрофон тебя слышит"}</span>
                    </div>
                  )}
                  {micHint && <p className="w-voice-hint">{micHint}</p>}
                  <p className="w-voice-note">Проверка работает локально и не меняет настройки до сохранения</p>
                </div>

                <div className="w-switch-row">
                  <div>
                    <div className="w-rhythm-title">Откликаться на «Джарвис, …»</div>
                    <div className="w-rhythm-hint">Держать микрофон готовым к обращению по имени</div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={answers.wakeWord}
                    aria-label="Откликаться на имя"
                    className={`w-switch${answers.wakeWord ? " is-on" : ""}`}
                    onClick={() => {
                      markVisited(1);
                      setAnswers((a) => ({ ...a, wakeWord: !a.wakeWord }));
                      pulseHappy();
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
                      <strong>Голосом: «Джарвис, …»</strong>
                      <span>
                        {answers.wakeWord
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

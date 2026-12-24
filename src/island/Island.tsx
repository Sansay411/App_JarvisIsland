// The Dynamic Island: one continuous hardware surface that morphs between states.
// Geometry is driven by springs; the native hit-tester receives the target
// rect on every state change so the transparent canvas never blocks clicks.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { AnimatePresence, LayoutGroup, motion, useMotionValue, useSpring, useTransform } from "motion/react";
import { type PointerEvent as ReactPointerEvent, useEffect, useMemo, useRef, useState } from "react";
import { ipc, isTauri, on } from "../lib/ipc";
import { useAgenda } from "../store/agenda";
import { useAgent, useAgentMood } from "../store/agent";
import { useArea } from "../store/area";
import { useBluetooth } from "../store/bluetooth";
import { closeClips, toggleClips, useClips } from "../store/clips";
import { activityOf, dismissGreet, emote, useEmote } from "../store/emote";
import { closeFiles, runFileAction, showFiles, useFiles } from "../store/files";
import { useHub } from "../store/hub";
import { endInlineInput, resolveMode, useIsland } from "../store/island";
import { useRunningJobs } from "../store/jobs";
import { useMcpPrompt } from "../store/mcpPrompt";
import { useMentor } from "../store/mentor";
import { usePrefs } from "../store/prefs";
import { useAlerts, useNextTimer } from "../store/reminders";
import { useStopwatch } from "../store/stopwatch";
import { hasActiveMedia, useSystem } from "../store/system";
import { useTts } from "../store/tts";
import { useUpdates } from "../store/updates";
import { inputLevel, outputLevel, toggleVoice, useVoice, type VoiceState } from "../store/voice";
import { useWeather } from "../store/weather";
import { duration, easeOut, instant, springs, useInterfaceReducedMotion } from "../styles/motion";
import { WorkspaceView } from "../workspace/WorkspaceView";
import { dropGoesToSend, isOwnDrag } from "./dragGuard";
import { type EyeMood, Eyes } from "./Eyes";
import {
  BROW_H,
  bottomRadius,
  CANVAS_W,
  dimsFor,
  type IslandMode,
  type NotchGeometry,
  notchLayout,
  notchPath,
  shapeRect,
  shellReady,
  shoulderFor,
} from "./geometry";
import { skinCssVars } from "./skins/types";
import { useMissionActive } from "./views/AgentMissionBar";
import { ClipsView } from "./views/ClipsView";
import { useClockRows } from "./views/ClocksStrip";
import { CompactView } from "./views/CompactView";
import { DropView } from "./views/DropView";
import { EventCard } from "./views/EventCard";
import { FilesView } from "./views/FilesView";
import { MomentCard } from "./views/MomentCard";
import { NoticeView } from "./views/NoticeView";
import { PeekView } from "./views/PeekView";
import { SecretPromptView } from "./views/SecretPromptView";
import { HeadsetHello } from "./views/SoundDeck";
import { UpdateCard } from "./views/UpdateCard";
import { useVoiceClock, VoiceView } from "./views/VoiceView";
import { WeatherView } from "./views/WeatherView";
import "./island.css";

/** Measure real frame pacing for ~700 ms after a shape change and log it
 *  natively (Settings → Diagnostics reads the log). Costs nothing at rest. */
function sampleFrames(label: string): () => void {
  if (!isTauri()) return () => {};
  let raf = 0;
  const times: number[] = [];
  const start = performance.now();
  const step = (t: number) => {
    times.push(t);
    if (t - start < 700) raf = requestAnimationFrame(step);
    else if (times.length > 2) {
      const gaps = times.slice(1).map((v, i) => v - times[i]!);
      const avg = gaps.reduce((a, b) => a + b, 0) / gaps.length;
      void invoke("perf_report", {
        label,
        fps: Math.round(1000 / avg),
        worstMs: Math.round(Math.max(...gaps)),
        frames: gaps.length,
      }).catch(() => {});
    }
  };
  raf = requestAnimationFrame(step);
  return () => cancelAnimationFrame(raf);
}

function useIslandController(nativeGeometry: NotchGeometry | null) {
  const macIsland = useRef(nativeGeometry !== null);
  useEffect(() => {
    macIsland.current = nativeGeometry !== null;
  }, [nativeGeometry]);
  const enterTimer = useRef<number | undefined>(undefined);
  const leaveTimer = useRef<number | undefined>(undefined);

  useEffect(() => {
    const set = useIsland.getState().set;
    const unsubs: Array<Promise<() => void>> = [];

    unsubs.push(
      on("island:pointer", ({ inside }) => {
        window.clearTimeout(enterTimer.current);
        window.clearTimeout(leaveTimer.current);
        if (inside) {
          const dwell = useIsland.getState().topCovered ? 150 : 30;
          enterTimer.current = window.setTimeout(() => set({ hovered: true }), dwell);
        } else {
          leaveTimer.current = window.setTimeout(() => {
            const s = useIsland.getState();
            // Keep open while typing inside an inline input on the notch.
            if (s.inputFocused) return;
            set({ hovered: false, focusBannerDismissed: false });
            if (s.clipsOpen && !s.clipsKeyboard) closeClips();
          }, 260);
        }
      }),
    );
    unsubs.push(on("island:presence", ({ visible }) => set({ visible })));
    unsubs.push(on("island:context", ({ topCovered }) => set({ topCovered })));
    if (isTauri()) {
      void invoke<{ topCovered: boolean }>("island_context")
        .then(({ topCovered }) => set({ topCovered }))
        .catch(() => {});
    }
    unsubs.push(
      on("island:blur", () => {
        if (useIsland.getState().areaVoiceInvited && isTauri()) {
          void invoke("voice_stop").catch(() => {});
        }
        set({
          workspaceOpen: false,
          areaVoiceInvited: false,
          hovered: false,
          clipsOpen: false,
          clipsKeyboard: false,
          inputFocused: false,
          focusBannerDismissed: false,
        });
      }),
    );
    unsubs.push(
      on("island:command", (cmd) => {
        const s = useIsland.getState();
        if (cmd === "toggle-workspace") set({ workspaceOpen: !s.workspaceOpen, areaVoiceInvited: false });
        else if (cmd === "open-workspace") set({ workspaceOpen: true, areaVoiceInvited: false });
        else if (cmd === "area-picked") {
          set({ workspaceOpen: true, areaVoiceInvited: true });
          if (s.workspaceOpen) {
            void ipc.island.beginInput().then(() => window.dispatchEvent(new Event("jarvis:input-ready")));
          }
        } else if (cmd === "toggle-voice") {
          set({ areaVoiceInvited: false });
          void toggleVoice();
        } else if (cmd === "toggle-clips") toggleClips();
      }),
    );

    // Physical pixels inside the island → is the cursor over «В Telegram»?
    const overSend = (x?: number | null, y?: number | null): boolean | null => {
      if (x == null || y == null) return null;
      const el = document.querySelector<HTMLElement>('[data-drop-target="telegram"]');
      if (!el) return null;
      const r = el.getBoundingClientRect();
      const cx = x / window.devicePixelRatio;
      const cy = y / window.devicePixelRatio;
      return cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom;
    };

    const onFileDrag = (type: string, paths: string[], x?: number | null, y?: number | null) => {
      // Our own drag-out passing over the island is not a drop onto it.
      if (isOwnDrag(paths)) {
        if (useIsland.getState().dragOver) set({ dragOver: false, dropOnSend: false });
        return;
      }
      if (type === "enter" || type === "over") {
        if (!useIsland.getState().dragOver) emote("surprised");
        set({ dragOver: true, dropOnSend: overSend(x, y) ?? useIsland.getState().dropOnSend });
      } else if (type === "leave") {
        set({ dragOver: false, dropOnSend: false });
      } else if (type === "drop") {
        const toSend = dropGoesToSend(overSend(x, y), useIsland.getState().dropOnSend);
        set({ dragOver: false, dropOnSend: false });
        const cur = useIsland.getState();
        if (toSend && paths.length > 0) {
          // The file card follows the send and shows the verified result.
          void showFiles(paths).then(() => runFileAction("telegram", paths));
          emote("wink");
        } else if (cur.workspaceOpen) {
          cur.addAttachments(paths.map((path) => ({ path, name: path.split(/[\\/]/).pop() ?? path })));
        } else if (cur.hovered && cur.peekDeck === "tray" && paths.length > 0) {
          void useHub.getState().shelfAddFiles(paths);
          emote("wink");
        } else if (paths.length > 0) {
          void showFiles(paths);
        }
      }
    };

    unsubs.push(on("island:file-drop", ({ type, paths, x, y }) => onFileDrag(type, paths, x, y)));
    if (isTauri()) {
      unsubs.push(
        getCurrentWebview().onDragDropEvent(({ payload: p }) =>
          onFileDrag(
            p.type,
            "paths" in p ? p.paths : [],
            "position" in p ? p.position.x : null,
            "position" in p ? p.position.y : null,
          ),
        ),
      );
    }

    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        const s = useIsland.getState();
        if (macIsland.current && s.inputFocused && !s.workspaceOpen && !s.clipsOpen) {
          e.preventDefault();
          window.clearTimeout(enterTimer.current);
          void endInlineInput(() => {
            if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
          }).catch(console.error);
          return;
        }
        if (useMcpPrompt.getState().prompt) {
          e.preventDefault();
          void useMcpPrompt.getState().cancel();
          return;
        }
        if (useFiles.getState().open) closeFiles();
        else if (s.workspaceOpen) set({ workspaceOpen: false });
        else if (s.voiceOpen) {
          if (isTauri()) void invoke("voice_stop");
          else set({ voiceOpen: false });
        } else if (useTts.getState().speaking) {
          void useTts.getState().stop();
        } else if (s.clipsOpen) closeClips();
        else if (s.hovered) set({ hovered: false, focusBannerDismissed: false });
      }
    };
    window.addEventListener("keydown", onKey);

    let disposed = false;
    if (isTauri()) {
      void Promise.all(unsubs)
        .then(() => {
          if (!disposed) return invoke("island_frontend_ready");
        })
        .catch(console.error);
    }

    return () => {
      disposed = true;
      window.removeEventListener("keydown", onKey);
      for (const u of unsubs) {
        void u.then((f) => f());
      }
    };
  }, []);

  // Keyboard focus follows the workspace: grab it on open, give it back on close.
  const workspaceOpen = useIsland((s) => s.workspaceOpen);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    if (workspaceOpen) void ipc.island.beginInput().then(() => window.dispatchEvent(new Event("jarvis:input-ready")));
    else void ipc.island.endInput(true);
  }, [workspaceOpen]);

  const clipsKeyboard = useIsland((s) => s.clipsOpen && s.clipsKeyboard);
  const clipsInput = useRef(false);
  useEffect(() => {
    if (clipsKeyboard === clipsInput.current) return;
    clipsInput.current = clipsKeyboard;
    if (clipsKeyboard) void ipc.island.beginInput().then(() => window.dispatchEvent(new Event("jarvis:input-ready")));
    else if (!useIsland.getState().workspaceOpen && !useMcpPrompt.getState().prompt) void ipc.island.endInput(true);
  }, [clipsKeyboard]);

  const secretOpen = useMcpPrompt((s) => s.prompt !== null);
  const secretInput = useRef(false);
  useEffect(() => {
    if (secretOpen === secretInput.current) return;
    secretInput.current = secretOpen;
    if (secretOpen) void ipc.island.beginInput().then(() => window.dispatchEvent(new Event("jarvis:input-ready")));
    else {
      const s = useIsland.getState();
      if (!s.workspaceOpen && !(s.clipsOpen && s.clipsKeyboard)) void ipc.island.endInput(true);
    }
  }, [secretOpen]);

  useEffect(() => {
    if (workspaceOpen) closeClips();
    else useIsland.getState().set({ areaVoiceInvited: false });
  }, [workspaceOpen]);
}

/** The companion flew out of the island onto the screen (`overlay/Companion`):
 *  the island's own eyes step aside until it comes back. */
function useCompanionOut(): boolean {
  const [out, setOut] = useState(false);
  useEffect(() => {
    if (!isTauri()) return;
    let off: (() => void) | undefined;
    let alive = true;
    void listen<{ out: boolean }>("companion:out", (e) => setOut(!!e.payload?.out)).then((f) => {
      if (alive) off = f;
      else f();
    });
    // Never stay eyeless if the overlay went away mid-flight.
    const t = out ? window.setTimeout(() => setOut(false), 20_000) : undefined;
    return () => {
      alive = false;
      off?.();
      if (t) window.clearTimeout(t);
    };
  }, [out]);
  return out;
}

/** After 23:00 and before 6:00 the eyes blink slower. */
function useNight(): boolean {
  const [night, setNight] = useState(() => isNight());
  useEffect(() => {
    const id = window.setInterval(() => setNight(isNight()), 60_000);
    return () => window.clearInterval(id);
  }, []);
  return night;
}

function isNight(): boolean {
  const h = new Date().getHours();
  return h >= 23 || h < 6;
}

/** True during the last ten seconds of the running timer. */
function useTimerFinale(dueAt: string | null): boolean {
  const [onState, setOnState] = useState(false);
  useEffect(() => {
    setOnState(false);
    if (!dueAt) return;
    const left = Date.parse(dueAt) - Date.now();
    if (left <= 0) return;
    const start = window.setTimeout(() => setOnState(true), Math.max(0, left - 10_000));
    const end = window.setTimeout(() => setOnState(false), left);
    return () => {
      window.clearTimeout(start);
      window.clearTimeout(end);
    };
  }, [dueAt]);
  return onState;
}

function voiceMood(state: VoiceState, agentMood: EyeMood | null): EyeMood {
  if (state === "error") return "error";
  if (agentMood === "happy" || agentMood === "error") return agentMood;
  if (state === "speaking") return "speaking";
  if (state === "thinking") return "thinking";
  if (state === "hearing" || state === "listening") return "listening";
  return "attentive";
}

function moodFor(mode: IslandMode, agentMood: EyeMood | null, hovered: boolean, ttsSpeaking: boolean): EyeMood {
  if (ttsSpeaking) return "speaking";
  if (agentMood) return agentMood;
  if (
    mode === "drop" ||
    mode === "files" ||
    mode === "notice" ||
    mode === "clips" ||
    mode === "weather" ||
    mode === "hello" ||
    mode === "event" ||
    mode === "moment" ||
    mode === "secret"
  )
    return "attentive";
  if (mode === "peek" || mode === "workspace" || hovered) return "attentive";
  return "idle";
}

export function Island() {
  const [notchGeometry, setNotchGeometry] = useState<NotchGeometry | null>(null);
  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    const update = (value: NotchGeometry | null) => {
      if (active) setNotchGeometry(value);
    };
    const unlisten = listen<NotchGeometry>("island:notch-geometry", (event) => update(event.payload));
    void invoke<NotchGeometry | null>("island_notch_geometry")
      .then(update)
      .catch(() => {});
    return () => {
      active = false;
      void unlisten.then((off) => off());
    };
  }, []);
  const notch = notchLayout(notchGeometry);
  useIslandController(notchGeometry);
  const visible = useIsland((s) => s.visible);
  const hovered = useIsland((s) => s.hovered);
  const topCovered = useIsland((s) => s.topCovered);
  const peekDeck = useIsland((s) => s.peekDeck);
  const growthCard = useIsland((s) => s.growthCard);
  const forceFocusBanner = useIsland((s) => s.forceFocusBanner);
  const focusBannerDismissed = useIsland((s) => s.focusBannerDismissed);
  const workspaceOpen = useIsland((s) => s.workspaceOpen);
  const voiceOpen = useIsland((s) => s.voiceOpen);
  const dragOver = useIsland((s) => s.dragOver);
  const clipsOpen = useIsland((s) => s.clipsOpen);
  const pinned = useIsland((s) => s.pinned);
  const inputFocused = useIsland((s) => s.inputFocused);
  const setIsland = useIsland((s) => s.set);
  const withMedia = useSystem((s) => hasActiveMedia(s.media));
  const mediaPlaying = useSystem((s) => s.media?.status === "playing");
  const artworkRgb = useSystem((s) => s.artworkRgb);
  const refreshControls = useSystem((s) => s.refreshControls);
  const agentMood = useAgentMood();
  const reduceMotion = usePrefs((p) => p.reduceMotion);
  const reduced = useInterfaceReducedMotion(reduceMotion);
  const skin = usePrefs((p) => p.skin);

  const filesOpen = useFiles((s) => s.open);
  const filesH = useFiles((s) => s.height);
  const clipsH = useClips((s) => s.height);
  const secretPrompt = useMcpPrompt((s) => s.prompt !== null);
  const secretH = useMcpPrompt((s) => s.height);
  const alerting = useAlerts().length > 0;
  const timer = useNextTimer();
  const stopwatch = useStopwatch((s) => s.active);
  const focusActive = useHub((s) => s.focus.active);
  const ttsSpeaking = useTts((s) => s.speaking);
  const missionActive = useMissionActive();
  const watching = useMentor((s) => s.watching !== null);
  const momentCard = useMentor((s) => s.moment !== null);
  const xpGain = useMentor((s) => s.gain !== null);
  const eventCard = useAgenda((s) => s.card !== null);
  const eventSoon = useAgenda((s) => s.soon !== null);
  const pendingArea = useArea((s) => s.pending !== null);

  const { emote: currentEmote, seq: emoteSeq, greet } = useEmote();
  const runningTool = useAgent((s) => {
    const it = s.items.findLast((i) => i.kind === "tool" && i.status === "running");
    return it?.kind === "tool" ? it.tool : null;
  });
  const activity = runningTool ? activityOf(runningTool) : null;
  const night = useNight();
  const companionOut = useCompanionOut();
  const voiceState = useVoice((s) => s.state);

  const voiceLevel = voiceState === "speaking" || ttsSpeaking ? outputLevel : inputLevel;

  const timerFinale = useTimerFinale(timer?.dueAt ?? null);
  const clockRows = useClockRows();
  const voiceClock = useVoiceClock();
  const base = resolveMode({
    hovered,
    workspaceOpen,
    voiceOpen,
    dragOver,
    clipsOpen,
    pinned,
    inputFocused,
  });
  const weatherCard = useWeather((s) => s.card !== null);
  const helloCard = useBluetooth((s) => s.hello !== null);
  const updateCard = useUpdates((s) => s.card && s.status?.available != null);
  const greetCard = greet !== null;
  // A calendar reminder holds under the pointer so its buttons can be used;
  // a growth moment gives way to «Рост» as soon as the pointer comes.
  const mode: IslandMode =
    base === "drop"
      ? "drop"
      : secretPrompt
        ? "secret"
        : filesOpen
          ? "files"
          : weatherCard && base !== "workspace"
            ? "weather"
            : base === "voice"
              ? "voice"
              : alerting
                ? "notice"
                : eventCard && (base === "compact" || base === "peek")
                  ? "event"
                  : (helloCard || updateCard || greetCard) && base === "compact"
                    ? "hello"
                    : momentCard && base === "compact"
                      ? "moment"
                      : base;

  useEffect(() => {
    if (!hovered || !useMentor.getState().moment) return;
    useMentor.getState().dismissMoment();
    useIsland.getState().setDeck("growth");
  }, [hovered]);
  useEffect(() => {
    if (mode !== "peek" && useIsland.getState().growthCard) useIsland.getState().set({ growthCard: false });
  }, [mode]);

  const [workspaceWarm, setWorkspaceWarm] = useState(false);
  useEffect(() => {
    if (!isTauri()) return;
    if (typeof window.requestIdleCallback === "function") {
      const id = window.requestIdleCallback(() => setWorkspaceWarm(true), { timeout: 1200 });
      return () => window.cancelIdleCallback(id);
    }
    const id = window.setTimeout(() => setWorkspaceWarm(true), 800);
    return () => window.clearTimeout(id);
  }, []);
  useEffect(() => {
    if (mode === "workspace") setWorkspaceWarm(true);
  }, [mode]);

  const agentThinking = useAgent((s) => Boolean(s.activeTurn));
  const jobRows = Math.min(2, useRunningJobs().length);
  const confirmPending = useAgent((s) => s.items.some((it) => it.kind === "tool" && it.status === "awaiting"));
  const showFocusBanner = forceFocusBanner || (focusActive && !focusBannerDismissed);

  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional dependency list for effect/memo timing
  const dims = useMemo(
    () =>
      dimsFor(mode, {
        notch: notchGeometry,
        hasMedia: withMedia,
        hasActivity: jobRows > 0 || !!timer || stopwatch || missionActive || watching || xpGain || eventSoon,
        hasFocus: focusActive,
        thinking: agentThinking,
        ttsSpeaking,
        missionActive: mode === "peek" && missionActive,
        peekDeck,
        growthCard,
        focusBanner: mode === "peek" && showFocusBanner,
        jobRows,
        clockRows,
        voiceClock,
        voiceArea: pendingArea,
        lip: topCovered,
        confirm: confirmPending,
        filesH,
        clipsH,
        secretH,
      }),
    [
      mode,
      notchGeometry,
      withMedia,
      jobRows,
      clockRows,
      voiceClock,
      pendingArea,
      topCovered,
      peekDeck,
      growthCard,
      showFocusBanner,
      focusActive,
      ttsSpeaking,
      missionActive,
      confirmPending,
      filesH,
      clipsH,
      secretH,
      !!timer,
      stopwatch,
      agentThinking,
      watching,
      xpGain,
      eventSoon,
    ],
  );

  const interactiveSpanW = dims.w;

  const lip = mode === "compact" && topCovered;
  const workspaceDims = dimsFor("workspace", {
    notch: notchGeometry,
    hasMedia: withMedia,
    hasActivity: jobRows > 0,
    jobRows,
    lip: false,
    confirm: confirmPending,
  });

  const w = useSpring(dims.w, springs.shell);
  const h = useSpring(dims.h, springs.shell);
  useEffect(() => {
    if (reduced) {
      w.jump(dims.w);
      h.jump(dims.h);
    } else {
      w.set(dims.w);
      h.set(dims.h);
    }
    void ipc.island.setShape(shapeRect(dims, interactiveSpanW));
    return sampleFrames(`${mode} ${dims.w}x${dims.h}`);
  }, [dims, interactiveSpanW, mode, reduced, w, h]);

  const [revealedMode, setRevealedMode] = useState<IslandMode | null>(null);
  const reveal = reduced || mode === "compact" || revealedMode === mode;
  const { w: targetW, h: targetH } = dims;
  useEffect(() => {
    const ready = () => shellReady(w.get(), h.get(), targetW, targetH);
    if (reduced || mode === "compact" || ready()) {
      setRevealedMode(mode);
      return;
    }
    setRevealedMode((previous) => (previous === mode ? previous : null));
    const tryReveal = () => {
      if (!ready()) return;
      stop();
      setRevealedMode(mode);
    };
    const offWidth = w.on("change", tryReveal);
    const offHeight = h.on("change", tryReveal);
    const stop = () => {
      offWidth();
      offHeight();
    };
    return stop;
  }, [mode, reduced, targetW, targetH, w, h]);

  useEffect(() => {
    if (mode === "peek") void refreshControls();
  }, [mode, refreshControls]);

  const r = useTransform(h, (hv) => bottomRadius(hv));
  const d = useTransform(() => notchPath(w.get(), h.get(), r.get(), notch.hasNotch ? 0 : shoulderFor(h.get())));
  const svgW = useTransform(() => w.get() + (notch.hasNotch ? 0 : shoulderFor(h.get()) * 2));
  const svgLeft = useTransform(h, (hv) => (notch.hasNotch ? 0 : -shoulderFor(hv)));

  // Gaze follows the pointer while it is over the island.
  const lookX = useSpring(0, { stiffness: 200, damping: 24 });
  const onPointerMove = (e: ReactPointerEvent) => {
    const cx = window.innerWidth / 2 || CANVAS_W / 2;
    lookX.set(Math.max(-1, Math.min(1, (e.clientX - cx) / Math.max(80, dims.w / 2))));
  };
  const zero = useMotionValue(0);

  return (
    <div
      className={`stage${notch.hasNotch ? " has-notch" : ""}${visible ? "" : " is-hidden"}${withMedia && mediaPlaying ? " is-music" : ""}`}
      data-motion={reduced ? "reduce" : undefined}
      data-skin={skin}
      style={{
        ...skinCssVars(skin),
        ["--art" as string]: artworkRgb ?? "236, 235, 230",
        ["--notch-width" as string]: `${notch.exclusion}px`,
        ["--compact-height" as string]: `${dims.h}px`,
      }}
    >
      <LayoutGroup id="island">
        <motion.div
          className="island"
          style={{ width: w, height: h }}
          onPointerMove={onPointerMove}
          onPointerLeave={() => lookX.set(0)}
          onMouseEnter={() => {
            if (!isTauri()) setIsland({ hovered: true });
          }}
          onMouseLeave={() => {
            if (!isTauri() && !inputFocused && !forceFocusBanner) {
              // In standalone browser QA, keep pinned decks open if QA harness pinned them;
              // natural hover works seamlessly when testing interactive states.
            }
          }}
        >
          <motion.svg className="island-shape" style={{ width: svgW, height: h, left: svgLeft }} aria-hidden="true">
            <motion.path d={d} fill="#000" />
          </motion.svg>

          <motion.div
            className="island-clip"
            style={{ top: mode === "compact" ? 0 : notch.top, borderBottomLeftRadius: r, borderBottomRightRadius: r }}
          >
            <AnimatePresence initial={false} mode="popLayout">
              {mode !== "workspace" && (
                <motion.div
                  key={mode}
                  className="island-content"
                  style={{ width: dims.w, height: dims.h - (mode === "compact" ? 0 : notch.top) }}
                  inert={!reveal}
                  initial={reduced ? false : { opacity: 0, scale: mode === "compact" ? 1 : 0.975 }}
                  animate={{ opacity: reveal ? 1 : 0, scale: reveal ? 1 : 0.975 }}
                  transition={reduced ? instant : { duration: duration.enter, ease: easeOut }}
                  exit={{ opacity: 0, transition: { duration: reduced ? 0 : duration.exit } }}
                >
                  {mode === "compact" && <CompactView />}
                  {mode === "peek" && <PeekView />}
                  {mode === "drop" && <DropView />}
                  {mode === "voice" && <VoiceView />}
                  {mode === "files" && <FilesView />}
                  {mode === "notice" && <NoticeView />}
                  {mode === "weather" && <WeatherView />}
                  {mode === "clips" && <ClipsView interactive={reveal} />}
                  {mode === "hello" &&
                    (helloCard ? (
                      <HeadsetHello />
                    ) : updateCard ? (
                      <UpdateCard />
                    ) : greet ? (
                      // biome-ignore lint/a11y/useKeyWithClickEvents: pointer-driven overlay/widget handled alongside existing keyboard controls
                      <div className="view view-hello" role="status" onClick={dismissGreet}>
                        <div className="hello-main">
                          <div className="hello-text">
                            <span className="hello-title">{greet.title}</span>
                            <span className="hello-sub">{greet.sub}</span>
                          </div>
                        </div>
                      </div>
                    ) : null)}
                  {mode === "event" && <EventCard />}
                  {mode === "moment" && <MomentCard />}
                  {mode === "secret" && <SecretPromptView interactive={reveal} />}
                </motion.div>
              )}
            </AnimatePresence>

            {(workspaceWarm || mode === "workspace") && (
              <motion.div
                className="island-content"
                style={{
                  width: workspaceDims.w,
                  height: workspaceDims.h - notch.top,
                  visibility: mode === "workspace" ? "visible" : "hidden",
                  pointerEvents: mode === "workspace" ? "auto" : "none",
                }}
                aria-hidden={mode !== "workspace"}
                inert={mode !== "workspace" || !reveal}
                initial={false}
                animate={{
                  opacity: mode === "workspace" && reveal ? 1 : 0,
                  scale: (mode === "workspace" && reveal) || reduced ? 1 : 0.975,
                }}
                transition={
                  reduced
                    ? instant
                    : {
                        duration: mode === "workspace" ? duration.enter : duration.exit,
                        ease: easeOut,
                      }
                }
              >
                <WorkspaceView visible={mode === "workspace" && reveal} />
              </motion.div>
            )}
          </motion.div>

          <motion.div
            className={`island-eyes${companionOut && !lip ? " is-hidden" : ""}${mode === "peek" && peekDeck === "nook" ? " is-monochrome" : ""}`}
            initial={false}
            animate={{ height: lip || (mode === "compact" && notch.compactHeight) ? dims.h : BROW_H }}
            transition={reduced ? instant : springs.shell}
          >
            {visible && !(companionOut && !lip) && !notch.hasNotch && (
              <Eyes
                mood={
                  mode === "voice" ? voiceMood(voiceState, agentMood) : moodFor(mode, agentMood, hovered, ttsSpeaking)
                }
                level={voiceLevel}
                lookX={mode === "compact" ? zero : lookX}
                lookY={mode === "drop" ? 2 : 0}
                scale={lip ? 0.36 : 1}
                emote={currentEmote}
                emoteSeq={emoteSeq}
                bob={mediaPlaying && !ttsSpeaking}
                sleepy={night}
                watch={timerFinale && (mode === "compact" || mode === "peek")}
                alarm={mode === "notice"}
                activity={activity}
                onBoop={lip ? undefined : () => emote("boop")}
              />
            )}
          </motion.div>
        </motion.div>
      </LayoutGroup>
    </div>
  );
}

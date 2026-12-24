// Voice conversation, built around the face: the eyes stay in the centre of
// the brow and the sound spreads from them as two short wings.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef } from "react";
import { ipc, isTauri } from "../../lib/ipc";
import { useAgent } from "../../store/agent";
import { useArea } from "../../store/area";
import { useIsland } from "../../store/island";
import { type Reminder, useNextTimer } from "../../store/reminders";
import { clock, elapsedMs, useStopwatch, useTick } from "../../store/stopwatch";
import { inputLevel, outputLevel, useVoice, type VoiceState } from "../../store/voice";
import { Icon } from "../../ui/Icon";

const WING = 4;
const LABEL: Record<VoiceState, string> = {
  idle: "",
  dormant: "",
  connecting: "Запускаю",
  listening: "Слушаю",
  hearing: "Слышу",
  thinking: "Думаю",
  speaking: "Говорю",
  error: "Голос недоступен",
};

/** Two mirrored wings of bars on either side of the eyes. */
function Wings({ state }: { state: VoiceState }) {
  const bars = useRef<(HTMLSpanElement | null)[]>([]);

  useEffect(() => {
    const signal =
      state === "speaking" ? outputLevel : state === "hearing" || state === "listening" ? inputLevel : null;
    let frame: number | null = null;
    const paint = () => {
      frame = null;
      const level = Math.max(0, Math.min(1, signal?.get() ?? 0));
      for (let i = 0; i < WING * 2; i++) {
        const step = i < WING ? WING - 1 - i : i - WING;
        const el = bars.current[i];
        if (el) {
          el.style.height = `${(4 + level * (18 - step * 3)).toFixed(1)}px`;
        }
      }
    };
    paint();
    const off = signal?.on("change", () => {
      if (frame === null && !document.hidden) frame = requestAnimationFrame(paint);
    });
    return () => {
      off?.();
      if (frame !== null) cancelAnimationFrame(frame);
    };
  }, [state]);

  const bar = (i: number) => (
    <span
      key={i}
      ref={(el) => {
        bars.current[i] = el;
      }}
      className="wing-bar"
      style={{ opacity: 1 - (i < WING ? WING - 1 - i : i - WING) * 0.18 }}
    />
  );
  return (
    <div className={`wings is-${state}`} aria-hidden="true">
      <div className="wing">{Array.from({ length: WING }, (_, i) => bar(i))}</div>
      <div className="wing-gap" />
      <div className="wing">{Array.from({ length: WING }, (_, i) => bar(i + WING))}</div>
    </div>
  );
}

function TimerPill({ t }: { t: Reminder }) {
  useTick(250);
  const due = Date.parse(t.dueAt);
  const total = Math.max(1000, due - Date.parse(t.createdAt));
  const left = Math.max(0, due - Date.now());
  const C = 2 * Math.PI * 6;
  return (
    <div className={`voice-clock${left <= 10_000 ? " is-urgent" : ""}`}>
      <svg className="timer-ring" viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="8" r="6" className="timer-ring-track" />
        <circle
          cx="8"
          cy="8"
          r="6"
          className="timer-ring-fill"
          strokeDasharray={C}
          strokeDashoffset={C * (1 - left / total)}
        />
      </svg>
      <span className="voice-clock-digits">{clock(left + 999)}</span>
      <span className="voice-clock-label">{t.text || "Таймер"}</span>
    </div>
  );
}

function StopwatchPill() {
  const s = useStopwatch();
  useTick(100, s.running);
  return (
    <div className={`voice-clock is-stopwatch${s.running ? " is-running" : ""}`}>
      <span className="clock-dot" aria-hidden="true" />
      <span className="voice-clock-digits">{clock(elapsedMs(s), true)}</span>
      <span className="voice-clock-label">{s.running ? "Секундомер" : "На паузе"}</span>
    </div>
  );
}

/** Whether the voice view shows a clock pill (the island grows for it). */
export function useVoiceClock(): boolean {
  const timer = useNextTimer();
  const sw = useStopwatch((s) => s.active);
  return !!timer || sw;
}

function VoiceClock() {
  const timer = useNextTimer();
  const sw = useStopwatch((s) => s.active);
  if (timer) return <TimerPill t={timer} />;
  return sw ? <StopwatchPill /> : null;
}

function VoiceAreaPill() {
  const area = useArea((s) => s.pending);
  const clear = useArea((s) => s.clear);
  if (!area) return null;
  return (
    <div className="voice-area-chip" role="status" aria-live="polite">
      <img className="voice-area-thumb" src={area.thumbDataUrl} alt="" />
      <span className="voice-area-label">Область прикреплена</span>
      <span className="voice-area-dims">
        {area.width}×{area.height}
      </span>
      <button type="button" className="voice-area-clear" aria-label="Убрать область" onClick={() => void clear()}>
        <Icon name="close" size={11} />
      </button>
    </div>
  );
}

function VoiceConfirm() {
  const pending = useAgent((s) => s.items.find((it) => it.kind === "tool" && it.status === "awaiting"));
  const confirm = useAgent((s) => s.confirm);
  if (!pending || pending.kind !== "tool") return null;
  return (
    // biome-ignore lint/a11y/useSemanticElements: custom-styled widget preserving existing DOM and CSS layout
    <div className={`voice-confirm risk-${pending.risk ?? "moderate"}`} role="group" aria-label="Нужно подтверждение">
      <span className="voice-confirm-title">{pending.title}</span>
      <button type="button" className="btn btn-quiet" onClick={() => void confirm(pending.id, false)}>
        Отклонить
      </button>
      <button type="button" className="btn btn-solid" onClick={() => void confirm(pending.id, true)}>
        Разрешить
      </button>
    </div>
  );
}

export function VoiceView() {
  const { state, error, userLine, assistantLine } = useVoice();
  const line =
    state === "error"
      ? error
      : state === "speaking" || (state === "listening" && assistantLine)
        ? assistantLine
        : userLine;
  const words = (line ?? "").trim().split(/\s+/).filter(Boolean).slice(-18);
  const mine = !(state === "speaking" || (state === "listening" && assistantLine));

  return (
    <div className="view view-voice">
      <div className="brow">
        <span className={`brow-name${state === "error" ? " is-error" : ""}`}>{LABEL[state]}</span>
        <Wings state={state} />
        <div className="brow-actions">
          {state === "error" && (
            <button type="button" className="btn btn-quiet" onClick={() => void ipc.settings.open()}>
              Настройки
            </button>
          )}
          <button
            type="button"
            className="stop-ring"
            aria-label="Завершить голосовой режим"
            onClick={() => {
              if (isTauri()) {
                void invoke("voice_stop");
              } else {
                inputLevel.set(0);
                outputLevel.set(0);
                useVoice.setState({ state: "idle", error: null, userLine: "", assistantLine: "" });
                useIsland.getState().set({ voiceOpen: false });
              }
            }}
          >
            <Icon name="stop" size={10} />
          </button>
        </div>
      </div>
      <p className={`voice-line${mine ? " is-user" : ""}`} aria-live="polite">
        {words.length === 0 && state !== "error" ? (
          <span className="voice-hint">{state === "thinking" ? "Секунду…" : "Говорите — я слушаю"}</span>
        ) : (
          words.map((w, i) => (
            <span
              // biome-ignore lint/suspicious/noArrayIndexKey: static positional list/grid where order never changes
              key={`${words.length}-${i}`}
              className={i === words.length - 1 && state !== "error" ? "word is-new" : "word"}
            >
              {w}{" "}
            </span>
          ))
        )}
      </p>
      <VoiceAreaPill />
      <VoiceClock />
      <VoiceConfirm />
    </div>
  );
}

// A focus session, running timers and the stopwatch in the opened island: big
// digits, a bar that drains, and the buttons you reach for («+1 мин», pause).

import { emote } from "../../store/emote";
import { useHub } from "../../store/hub";
import { useIsland } from "../../store/island";
import { usePrefs } from "../../store/prefs";
import { type Reminder, reminderDone, reminderExtend, useTimers } from "../../store/reminders";
import { clock, elapsedMs, stopwatchAction, useStopwatch, useTick } from "../../store/stopwatch";
import { useWidgets } from "../../store/widgets";
import { Icon } from "../../ui/Icon";
import { onIsland } from "../../widgets/model";

/** A focus widget on the open board already shows the session. */
function useFocusRow(): boolean {
  const active = useHub((s) => s.focus.active);
  const nook = useIsland((s) => s.peekDeck === "nook");
  const tile = useWidgets((s) => onIsland(s.list).some((w) => w.kind === "focus"));
  const hidden = usePrefs((s) => s.board === "hidden");
  return active && !(nook && tile && !hidden);
}

/** Rows the strip takes (the island grows by 30px for each). */
export function useClockRows(): number {
  const timers = useTimers().length;
  const sw = useStopwatch((s) => s.active);
  const focus = useFocusRow();
  return Math.min(2, timers) + (sw ? 1 : 0) + (focus ? 1 : 0);
}

function FocusRow() {
  const focus = useHub((s) => s.focus);
  const pauseToggle = useHub((s) => s.focusPauseToggle);
  const complete = useHub((s) => s.focusComplete);
  const cancel = useHub((s) => s.focusCancel);
  const total = Math.max(1, focus.totalSec);
  const left = Math.max(0, focus.remainingSec);
  return (
    <div className={`clock-row is-focus${focus.paused ? " is-paused" : ""}`}>
      <Icon name="focus" size={13} />
      <span className="clock-digits">{clock(left * 1000)}</span>
      <span className="clock-track" aria-hidden="true">
        <span style={{ transform: `scaleX(${Math.min(1, left / total)})` }} />
      </span>
      <span className="clock-label">{focus.title || "Фокус"}</span>
      <button className="clock-btn" onClick={() => void pauseToggle()}>
        {focus.paused ? "Дальше" : "Пауза"}
      </button>
      <button
        className="clock-btn"
        onClick={() => {
          emote("star");
          void complete();
        }}
      >
        Готово
      </button>
      <button className="icon-btn" aria-label="Отменить фокус" onClick={() => void cancel()}>
        <Icon name="close" size={12} />
      </button>
    </div>
  );
}

function TimerRow({ t }: { t: Reminder }) {
  useTick(250);
  const due = Date.parse(t.dueAt);
  const total = Math.max(1000, due - Date.parse(t.createdAt));
  const left = Math.max(0, due - Date.now());
  const urgent = left <= 10_000;
  return (
    <div className={`clock-row${urgent ? " is-urgent" : ""}`}>
      <Icon name="timer" size={13} />
      <span className="clock-digits">{clock(left + 999)}</span>
      <span className="clock-track" aria-hidden="true">
        <span style={{ transform: `scaleX(${left / total})` }} />
      </span>
      <span className="clock-label">{t.text || "Таймер"}</span>
      <button className="clock-btn" aria-label="Добавить минуту" onClick={() => void reminderExtend(t.id, 60)}>
        +1 мин
      </button>
      <button className="icon-btn" aria-label="Отменить таймер" onClick={() => void reminderDone(t.id)}>
        <Icon name="close" size={12} />
      </button>
    </div>
  );
}

function StopwatchRow() {
  const s = useStopwatch();
  useTick(100, s.running);
  const ms = elapsedMs(s);
  const lastMark = s.laps.at(-1);
  const lastLap = lastMark === undefined ? null : ms - lastMark;
  return (
    <div className={`clock-row is-stopwatch${s.running ? " is-running" : ""}`}>
      <span className="clock-dot" aria-hidden="true" />
      <span className="clock-digits">{clock(ms, true)}</span>
      <span className="clock-label">
        {s.laps.length
          ? `Круг ${s.laps.length + 1}, ${clock(lastLap ?? 0, true)}`
          : s.running
            ? "Секундомер"
            : "На паузе"}
      </span>
      <button className="clock-btn" onClick={() => void stopwatchAction(s.running ? "pause" : "start")}>
        {s.running ? "Пауза" : "Дальше"}
      </button>
      {s.running ? (
        <button className="clock-btn" onClick={() => void stopwatchAction("lap")}>
          Круг
        </button>
      ) : (
        <button className="clock-btn" onClick={() => void stopwatchAction("reset")}>
          Сброс
        </button>
      )}
    </div>
  );
}

export function ClocksStrip() {
  const timers = useTimers();
  const sw = useStopwatch((s) => s.active);
  const focus = useFocusRow();
  if (!timers.length && !sw && !focus) return null;
  return (
    <div className="clocks-strip">
      {focus && <FocusRow />}
      {timers.slice(0, 2).map((t) => (
        <TimerRow key={t.id} t={t} />
      ))}
      {sw && <StopwatchRow />}
    </div>
  );
}

// The small built-in widgets: clock, focus, note, countdown.

import { useEffect, useRef, useState } from "react";
import { emote } from "../store/emote";
import { useHub } from "../store/hub";
import { islandInputHandlers } from "../store/island";
import { clock, useTick } from "../store/stopwatch";
import { Icon } from "../ui/Icon";
import { countdownOf, noteText, plural, timeLeft, type Widget, type WidgetSize } from "./model";

// ---------- clock ----------

const TICKS = Array.from({ length: 12 }, (_, i) => i * 30);

function Dial({ now }: { now: Date }) {
  const m = now.getMinutes() + now.getSeconds() / 60;
  const h = (now.getHours() % 12) + m / 60;
  return (
    <svg className="w-dial" viewBox="0 0 100 100" aria-hidden="true">
      {TICKS.map((a) => (
        <line
          key={a}
          className={a % 90 ? "" : "is-big"}
          x1="50"
          x2="50"
          y1="5"
          y2="11"
          transform={`rotate(${a} 50 50)`}
        />
      ))}
      <line className="is-hour" x1="50" x2="50" y1="52" y2="27" transform={`rotate(${h * 30} 50 50)`} />
      <line className="is-minute" x1="50" x2="50" y1="52" y2="14" transform={`rotate(${m * 6} 50 50)`} />
      <line className="is-second" x1="50" x2="50" y1="58" y2="12" transform={`rotate(${now.getSeconds() * 6} 50 50)`} />
      <circle cx="50" cy="50" r="2.6" />
    </svg>
  );
}

export function ClockTile({ size }: { size: WidgetSize }) {
  useTick(1000);
  const now = new Date();
  const time = now.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  const weekday = now.toLocaleDateString("ru-RU", { weekday: size === "s" ? "short" : "long" });
  const date = now
    .toLocaleDateString("ru-RU", { day: "numeric", month: size === "s" ? "short" : "long" })
    .replace(" ", "\u00a0");
  return (
    <div className={`w-clock is-${size}`}>
      {size === "l" && <Dial now={now} />}
      <div className="w-clock-words">
        <time className="w-big">{time}</time>
        <span className="w-dim">
          {weekday}, {date.replace(".", "")}
        </span>
      </div>
    </div>
  );
}

// ---------- focus ----------

const PRESETS = [15, 25, 50] as const;
const AROUND = 2 * Math.PI * 21;

export function FocusTile({ size }: { size: WidgetSize }) {
  const f = useHub((s) => s.focus);
  const start = useHub((s) => s.focusStart);
  const pause = useHub((s) => s.focusPauseToggle);
  const complete = useHub((s) => s.focusComplete);
  const cancel = useHub((s) => s.focusCancel);
  const begin = (minutes: number) => {
    emote("determined");
    void start("Фокус", minutes, null);
  };
  const left = f.active ? Math.min(1, f.remainingSec / Math.max(1, f.totalSec)) : 1;
  const ring = (
    <svg className="w-ring" viewBox="0 0 48 48" aria-hidden="true">
      <circle cx="24" cy="24" r="21" />
      <circle className="is-left" cx="24" cy="24" r="21" strokeDasharray={`${AROUND * left} ${AROUND}`} />
    </svg>
  );
  const done = f.completedToday;
  return (
    <div className={`w-focus is-${size}${f.active ? " is-on" : ""}${f.paused ? " is-paused" : ""}`}>
      <button
        type="button"
        className="w-focus-go"
        aria-label={f.active ? (f.paused ? "Продолжить фокус" : "Пауза") : "Начать фокус на 25 минут"}
        title={f.active ? (f.paused ? "Продолжить" : "Пауза") : "Начать на 25 минут"}
        onClick={() => (f.active ? void pause() : begin(25))}
      >
        {ring}
        <Icon name={f.active && !f.paused ? "pause" : "play"} size={size === "l" ? 26 : 16} />
      </button>
      <div className="w-focus-words">
        <span className="w-focus-time">{f.active ? clock(f.remainingSec * 1000) : "Фокус"}</span>
        <span className="w-dim">
          {f.active
            ? size === "s"
              ? "осталось"
              : f.title || "Фокус"
            : done > 0
              ? `${done} ${plural(done, "раз", "раза", "раз")} сегодня`
              : "25 минут"}
        </span>
      </div>
      {size !== "s" && (
        <div className="w-focus-keys">
          {f.active ? (
            <>
              <button
                type="button"
                className="w-chip"
                onClick={() => {
                  emote("star");
                  void complete();
                }}
              >
                Готово
              </button>
              <button type="button" className="w-chip is-quiet" onClick={() => void cancel()}>
                Отменить
              </button>
            </>
          ) : (
            PRESETS.map((m) => (
              <button
                key={m}
                type="button"
                className="w-chip"
                aria-label={`Фокус на ${m} минут`}
                onClick={() => begin(m)}
              >
                {m}
              </button>
            ))
          )}
        </div>
      )}
    </div>
  );
}

// ---------- note ----------

export function NoteTile({
  widget,
  island,
  onChange,
}: {
  widget: Widget;
  island: boolean;
  onChange: (config: unknown) => void;
}) {
  const stored = noteText(widget.config);
  const [text, setText] = useState(stored);
  const typing = useRef(false);
  const timer = useRef<number | undefined>(undefined);
  // Words from outside (JARVIS, another window) come in when nobody types.
  useEffect(() => {
    if (!typing.current) setText(stored);
  }, [stored]);
  const keep = (value: string) => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    if (value !== stored) onChange({ text: value });
  };
  const keys = island ? islandInputHandlers() : null;
  return (
    <textarea
      className={`w-note is-${widget.size} scroll`}
      aria-label={widget.title}
      placeholder="Напишите что-нибудь"
      maxLength={8000}
      spellCheck={false}
      value={text}
      onFocus={() => {
        typing.current = true;
        keys?.onFocus();
      }}
      onBlur={() => {
        typing.current = false;
        keys?.onBlur();
        keep(text);
      }}
      onChange={(e) => {
        const value = e.target.value;
        setText(value);
        window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => keep(value), 700);
      }}
    />
  );
}

// ---------- countdown ----------

export function CountdownTile({ widget }: { widget: Widget }) {
  useTick(20_000);
  const now = new Date();
  const c = countdownOf(widget.config, now);
  const t = timeLeft(c.date, now);
  return (
    <div className={`w-count is-${widget.size}`}>
      <span className="w-big">{t.past ? "Пора" : t.value}</span>
      <span className="w-count-words">
        {!t.past && <span>{t.unit}</span>}
        <span className="w-dim" title={c.label}>
          {c.label || (t.past ? t.unit : "осталось")}
        </span>
      </span>
    </div>
  );
}

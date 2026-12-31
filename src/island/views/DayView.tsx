// The right half of «Обзор»: one day as a short list of events, tasks and
// reminders. A block opens in the planner; one on now or next starts focus
// right here. The arrows to other days appear under the pointer.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { isTauri } from "../../lib/ipc";
import { durationLabel, parseLocal } from "../../planner/dates";
import { type AgendaRow, type CalEvent, comingUp, dayRows, focusable, inLabel, useAgenda } from "../../store/agenda";
import { emote } from "../../store/emote";
import { localDateIso, useHub } from "../../store/hub";
import { reminderCancel, reminderDone, useReminders } from "../../store/reminders";
import { useTick } from "../../store/stopwatch";
import { deg, useWeather } from "../../store/weather";
import { Icon } from "../../ui/Icon";
import { WeatherGlyph } from "../../ui/WeatherGlyph";
import { dayTitle, stepDay } from "./dayTitle";
import "./day.css";

const toFocus = (ms: number) => Math.min(240, Math.max(5, Math.round(ms / 300_000) * 5));

function openPlanner(date: string) {
  if (isTauri()) void invoke("planner_open", { date });
  else window.open("/qa/planner.html?plan=1", "_blank");
}

function EventRow({ row, now }: { row: Extract<AgendaRow, { kind: "event" }>; now: Date }) {
  const focusActive = useHub((s) => s.focus.active);
  const focusStart = useHub((s) => s.focusStart);
  const e = row.event;
  const t = now.getTime();
  const start = parseLocal(e.start).getTime();
  const end = parseLocal(e.end).getTime();
  const live = row.state === "now";
  const toStart = Math.ceil((start - t) / 60_000);
  const label =
    row.state === "allday"
      ? "весь день"
      : live
        ? `ещё ${durationLabel(Math.max(1, Math.ceil((end - t) / 60_000)))}`
        : row.state === "next" && toStart <= 180
          ? inLabel(toStart)
          : row.time;
  const canFocus = (live || row.state === "next") && focusable(e) && !focusActive && !e.done;
  return (
    <div data-key={row.key} className={`agenda-row is-event is-${row.state}${e.done ? " is-done" : ""}`}>
      <span className="agenda-mark" aria-hidden="true" />
      <button
        type="button"
        className="agenda-title"
        title={e.location ? `${e.title}, ${e.location}` : e.title}
        onClick={() => openPlanner(e.start.slice(0, 10))}
      >
        {e.title}
      </button>
      <span className="agenda-time">{label}</span>
      {canFocus && (
        <button
          type="button"
          className="hit-target agenda-go"
          aria-label="Начать фокус"
          title={live ? "Фокус до конца блока" : "Фокус на весь блок"}
          onClick={() => {
            emote("determined");
            void focusStart(e.title, toFocus(end - Math.max(start, t)), null);
          }}
        >
          <Icon name="play" size={9} />
        </button>
      )}
    </div>
  );
}

/** Nothing on the day: today says what comes next, any day can be planned. */
function EmptyDay({ today, iso, ahead, now }: { today: boolean; iso: string; ahead: CalEvent[]; now: Date }) {
  return (
    <div className="day-free">
      <p>{today ? "Свободный день" : "Ничего не запланировано"}</p>
      {ahead.map((e) => {
        const date = e.start.slice(0, 10);
        const day = dayTitle(date, now);
        return (
          <button key={e.id} type="button" className="day-ahead" onClick={() => openPlanner(date)}>
            <span className="day-ahead-title">{e.title}</span>
            <span className="agenda-time">
              {day.name === "Завтра" ? "завтра" : day.date}
              {!e.allDay && `, ${e.start.slice(11, 16)}`}
            </span>
          </button>
        );
      })}
      <button type="button" className="day-plan" onClick={() => openPlanner(iso)}>
        <Icon name="plus" size={13} />
        Запланировать
      </button>
    </div>
  );
}

export function DayView() {
  useTick(30_000);
  const now = new Date();
  const todayIso = localDateIso(now);
  const [picked, setPicked] = useState<string | null>(null);
  const iso = picked ?? todayIso;

  const tasks = useHub((s) => s.tasks);
  const taskToggle = useHub((s) => s.taskToggle);
  const reminders = useReminders((s) => s.list);
  const events = useAgenda((s) => s.events);
  const here = useWeather((s) => s.here);
  const showWeather = useWeather((s) => s.show);
  const loadHere = useWeather((s) => s.loadHere);
  useEffect(() => {
    void loadHere();
  }, [loadHere]);

  const rows = dayRows(events, tasks, reminders, iso, now);
  const ahead = rows.length === 0 && iso === todayIso ? comingUp(events, now) : [];
  const title = dayTitle(iso, now);
  const go = (dir: 1 | -1) => {
    const next = stepDay(iso, dir, now);
    setPicked(next === todayIso ? null : next);
  };

  // Today opens on what is on now (or next); the morning is a scroll up.
  const listRef = useRef<HTMLDivElement>(null);
  const anchor =
    iso === todayIso
      ? (rows.find((r) => r.kind === "event" && (r.state === "now" || r.state === "next"))?.key ?? null)
      : null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: another day starts from its own top
  useEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const el = anchor ? list.querySelector<HTMLElement>(`[data-key="${anchor}"]`) : null;
    if (!el) {
      list.scrollTop = 0;
      return;
    }
    const top = el.getBoundingClientRect().top - list.getBoundingClientRect().top + list.scrollTop;
    if (top + el.offsetHeight > list.clientHeight) list.scrollTop = Math.max(0, top - 2);
  }, [anchor, iso]);

  return (
    <section className="day" aria-label={`${title.name}, ${title.date}`}>
      <header className="day-head">
        <button type="button" className="day-title" title="Открыть планировщик" onClick={() => openPlanner(iso)}>
          <strong>{title.name}</strong>
          <span>{title.date}</span>
        </button>
        {iso !== todayIso ? (
          <button type="button" className="day-back" onClick={() => setPicked(null)}>
            К сегодня
          </button>
        ) : (
          here && (
            <button type="button" className="day-weather" title={here.text} onClick={() => showWeather(here)}>
              <WeatherGlyph kind={here.kind} night={!here.isDay} size={14} />
              <span>{deg(here.temp)}</span>
            </button>
          )
        )}
        <div className="day-nav">
          <button type="button" className="icon-btn" aria-label="Предыдущий день" onClick={() => go(-1)}>
            <Icon name="chevronLeft" size={12} />
          </button>
          <button type="button" className="icon-btn" aria-label="Следующий день" onClick={() => go(1)}>
            <Icon name="chevron" size={12} />
          </button>
        </div>
      </header>

      <div ref={listRef} className="day-list scroll">
        {rows.length === 0 ? (
          <EmptyDay today={iso === todayIso} iso={iso} ahead={ahead} now={now} />
        ) : (
          rows.map((row) =>
            row.kind === "event" ? (
              <EventRow key={row.key} row={row} now={now} />
            ) : row.kind === "task" ? (
              <div key={row.key} className={`agenda-row${row.task.completed ? " is-done" : ""}`}>
                <button
                  type="button"
                  className={`hit-target task-ring ring-${row.task.color || "blue"}${row.task.completed ? " is-checked" : ""}`}
                  aria-label={row.task.completed ? "Вернуть задачу" : "Отметить выполненной"}
                  onClick={() => void taskToggle(row.task.id)}
                >
                  {row.task.completed && <Icon name="check" size={10} />}
                </button>
                <span className="agenda-title" title={row.task.title}>
                  {row.task.title}
                </span>
                {row.time && <span className="agenda-time">{row.time}</span>}
              </div>
            ) : (
              <div key={row.key} className="agenda-row">
                <button
                  type="button"
                  className="hit-target task-ring ring-amber"
                  aria-label={row.reminder.repeatLabel ? "Отменить серию напоминаний" : "Завершить напоминание"}
                  title={
                    row.reminder.repeatLabel ? `Отменить серию (${row.reminder.repeatLabel})` : "Завершить напоминание"
                  }
                  onClick={() =>
                    void (row.reminder.repeatLabel ? reminderCancel(row.reminder.id) : reminderDone(row.reminder.id))
                  }
                >
                  <Icon name={row.reminder.repeatLabel ? "close" : "check"} size={10} />
                </button>
                <span className="agenda-title" title={row.reminder.text}>
                  {row.reminder.text || "Напоминание"}
                </span>
                {row.reminder.repeatLabel && (
                  <span className="agenda-repeat" title={`${row.reminder.repeatLabel}, следующее в ${row.time}`}>
                    <Icon name="restart" size={10} />
                    <span>{row.reminder.repeatLabel}</span>
                  </span>
                )}
                <span className="agenda-time">{row.time}</span>
              </div>
            ),
          )
        )}
      </div>
    </section>
  );
}

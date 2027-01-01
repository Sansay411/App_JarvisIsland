// The day: in the big size the whole list, in the small ones the date and
// what comes next.

import { DayView, openPlanner } from "../island/views/DayView";
import { dayRows, useAgenda } from "../store/agenda";
import { localDateIso, useHub } from "../store/hub";
import { useReminders } from "../store/reminders";
import { useTick } from "../store/stopwatch";
import type { WidgetSize } from "./model";

function Brief({ size }: { size: "s" | "m" }) {
  useTick(30_000);
  const now = new Date();
  const iso = localDateIso(now);
  const tasks = useHub((s) => s.tasks);
  const reminders = useReminders((s) => s.list);
  const events = useAgenda((s) => s.events);
  const rows = dayRows(events, tasks, reminders, iso, now)
    .filter((r) =>
      r.kind === "event" ? r.state !== "past" && !r.event.done : r.kind === "task" ? !r.task.completed : true,
    )
    .slice(0, size === "m" ? 3 : 1);
  const words = (r: (typeof rows)[number]) =>
    r.kind === "event" ? r.event.title : r.kind === "task" ? r.task.title : r.reminder.text || "Напоминание";
  return (
    <button type="button" className={`w-day is-${size}`} title="Открыть планировщик" onClick={() => openPlanner(iso)}>
      <span className="w-day-date">
        <span className="w-day-week">{now.toLocaleDateString("ru-RU", { weekday: "short" })}</span>
        <span className="w-big">{now.getDate()}</span>
      </span>
      <span className="w-day-rows">
        {rows.length === 0 ? (
          <span className="w-dim">{size === "m" ? "Свободный день" : "Свободно"}</span>
        ) : (
          rows.map((r) => (
            <span key={r.key} className="w-day-row">
              {size === "m" && <span className="w-dim">{r.time || "день"}</span>}
              <span>{words(r)}</span>
            </span>
          ))
        )}
      </span>
    </button>
  );
}

export function DayTile({ size }: { size: WidgetSize }) {
  return size === "l" ? <DayView /> : <Brief size={size} />;
}

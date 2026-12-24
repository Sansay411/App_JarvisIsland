// A timer ran out or a reminder is due: the island stays open with it until
// the user marks it done or puts it off.

import { localTime, reminderCancel, reminderDone, reminderSnooze, useAlerts } from "../../store/reminders";
import { Icon } from "../../ui/Icon";

export function NoticeView() {
  const alerts = useAlerts();
  const r = alerts[0];
  if (!r) return null;
  const title = r.kind === "timer" ? (r.text ? `Таймер «${r.text}»` : "Таймер") : "Напоминание";
  const body = r.kind === "timer" ? `Время вышло · ${localTime(r.dueAt)}` : r.text;
  const repeating = Boolean(r.repeat || r.repeatLabel);
  return (
    <div className="view view-notice">
      <div className="brow">
        <span className="brow-name notice-title">{title}</span>
        {r.repeatLabel && (
          <span className="notice-repeat" title={r.repeatLabel}>
            <Icon name="restart" size={11} />
            <span>{r.repeatLabel}</span>
          </span>
        )}
        {alerts.length > 1 && <span className="notice-more">ещё {alerts.length - 1}</span>}
      </div>
      <div className="notice-body">
        <p className="notice-text">{body}</p>
        <div className="notice-actions">
          {repeating && (
            <button
              type="button"
              className="btn btn-quiet notice-stop"
              title="Остановить всю серию напоминаний"
              onClick={() => void reminderCancel(r.id)}
            >
              Остановить
            </button>
          )}
          <button type="button" className="btn btn-quiet" onClick={() => void reminderSnooze(r.id, 5)}>
            Через 5 мин
          </button>
          <button type="button" className="btn btn-quiet" onClick={() => void reminderSnooze(r.id, 15)}>
            Через 15 мин
          </button>
          <button type="button" className="btn btn-solid" onClick={() => void reminderDone(r.id)}>
            <Icon name="check" size={14} /> Готово
          </button>
        </div>
      </div>
    </div>
  );
}

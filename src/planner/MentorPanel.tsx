// The planner's right panel: JARVIS as a mentor. Level and streak, today's
// XP towards a counted day, the short-video minutes left (and earned), the
// week at a glance, the user's own «если потянет — то я…» plan and the
// evening review: what went well, what I learned, tomorrow's main thing.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useId, useState } from "react";
import { isTauri } from "../lib/ipc";
import { ART } from "../mentor/art";
import { daysRu, mentorIpc, minutesRu, type ResetScreen, startMentorFeed, useMentor } from "../store/mentor";
import { usePlanner } from "../store/planner";
import { AsyncErrorBanner } from "../ui/AsyncErrorBanner";
import { Icon } from "../ui/Icon";

const WD = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

const QUICK: Array<{ screen: ResetScreen; label: string }> = [
  { screen: "feed", label: "Лента" },
  { screen: "workout", label: "Разминка" },
  { screen: "breath", label: "Дыхание" },
  { screen: "step", label: "Шаг" },
];

export function MentorPanel({ now, onClose }: { now: Date; onClose?: () => void }) {
  const st = useMentor((s) => s.state);
  const status = useMentor((s) => s.status);
  const error = useMentor((s) => s.error);
  const refresh = useMentor((s) => s.refresh);
  const showToast = usePlanner((s) => s.showToast);
  const [ifThen, setIfThen] = useState("");
  const [review, setReview] = useState(false);
  const [r, setR] = useState({ wentWell: "", learned: "", tomorrow: "" });
  const ifThenId = useId();
  const ifThenNoteId = useId();
  useEffect(() => {
    void startMentorFeed();
  }, []);
  useEffect(() => {
    if (st) setIfThen(st.ifThen);
  }, [st?.ifThen]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!st) {
    return (
      <aside className="pl-mentor" aria-label="Наставник">
        <div className="pl-mentor-head">
          <span className="pl-eyes" aria-hidden="true">
            <i />
            <i />
          </span>
          <b>Наставник</b>
          {onClose && (
            <button
              type="button"
              className="pl-icon-btn is-sm pl-mentor-close"
              aria-label="Закрыть наставника"
              title="Закрыть (Esc)"
              onClick={onClose}
            >
              <Icon name="close" size={18} />
            </button>
          )}
        </div>
        {status === "error" ? (
          <AsyncErrorBanner
            title="Не удалось загрузить данные наставника"
            detail={error}
            onRetry={() => void refresh()}
            compact
          />
        ) : (
          <div className="pl-m-card pl-m-note" role="status" aria-live="polite">
            Загружаю данные наставника…
          </div>
        )}
      </aside>
    );
  }
  const levelPct = Math.min(100, ((st.xpTotal - st.levelFrom) / Math.max(1, st.levelTo - st.levelFrom)) * 100);
  const dayPct = Math.min(100, (st.todayXp / Math.max(1, st.goalXp)) * 100);
  const shortLeft = Math.max(0, st.short.limitSec - st.short.usedSec);
  const maxXp = Math.max(st.goalXp, ...st.week.map((d) => d.xp));
  const evening = now.getHours() >= 18;

  const saveIfThen = async () => {
    if (!isTauri()) return;
    try {
      const current = await invoke<Record<string, unknown> & { mentor: Record<string, unknown> }>("settings_read");
      const settings = { ...current, mentor: { ...current.mentor, ifThen: ifThen.trim() } };
      await invoke("settings_save", { settings });
      showToast("План запомнил — напомню, когда потянет");
    } catch {
      showToast("Не удалось сохранить план");
    }
  };

  return (
    <aside className="pl-mentor" aria-label="Наставник">
      <div className="pl-mentor-head">
        <span className="pl-eyes" aria-hidden="true">
          <i />
          <i />
        </span>
        <b>Наставник</b>
        {onClose && (
          <button
            type="button"
            className="pl-icon-btn is-sm pl-mentor-close"
            aria-label="Закрыть наставника"
            title="Закрыть (Esc)"
            onClick={onClose}
          >
            <Icon name="close" size={18} />
          </button>
        )}
      </div>

      <div className="pl-m-card">
        <div className="pl-m-row">
          <b className="pl-m-title">
            <Icon name="rank" size={16} />
            Уровень {st.level} · {st.levelName}
          </b>
          <span>
            {st.xpTotal} / {st.levelTo}
          </span>
        </div>
        <div className="pl-m-bar">
          <i style={{ width: `${levelPct}%` }} />
        </div>
        <div className="pl-m-stats">
          <div className={`pl-m-stat${st.todayXp >= st.goalXp ? " is-lit" : ""}`}>
            <img className="pl-m-art" src={ART.streak} alt="" draggable={false} />
            <span>
              <b>{daysRu(st.streak)}</b>
              <small>рекорд {st.bestStreak}</small>
            </span>
          </div>
          <div className="pl-m-stat">
            <span className="pl-m-icon">
              <Icon name="spark" size={17} />
            </span>
            <span>
              <b>{st.todayXp} XP</b>
              <small>{st.todayXp >= st.goalXp ? "день засчитан" : `до зачёта ${st.goalXp - st.todayXp}`}</small>
            </span>
          </div>
        </div>
        <div className="pl-m-bar is-day">
          <i style={{ width: `${dayPct}%` }} />
        </div>
      </div>

      <div className="pl-m-card">
        <div className="pl-m-row">
          <b className="pl-m-title">
            <Icon name="reels" size={16} />
            Короткие видео
          </b>
          <span>
            {st.guard ? (st.strict ? "закрыты" : `осталось ${minutesRu(Math.ceil(shortLeft / 60))}`) : "без контроля"}
          </span>
        </div>
        <div className="pl-m-bar is-video">
          <i style={{ width: `${Math.min(100, (st.short.usedSec / Math.max(1, st.short.limitSec)) * 100)}%` }} />
        </div>
        <p className="pl-m-note">
          {st.strict
            ? `${st.strict} — TikTok и Shorts закрываются сразу.`
            : st.earnedSec > 0
              ? `Заработано сегодня +${minutesRu(Math.round(st.earnedSec / 60))}: польза открывает минуты.`
              : "Карточки, разминка и фокус добавляют минуты."}
          {st.closesToday > 0 ? ` Закрыто сегодня: ${st.closesToday}.` : ""}
        </p>
        <div className="pl-m-quick" role="group" aria-label="Три минуты пользы">
          {QUICK.map((q) => (
            <button key={q.screen} type="button" className="pl-m-q" onClick={() => void mentorIpc.openReset(q.screen)}>
              <img src={ART[q.screen]} alt="" draggable={false} />
              <span>{q.label}</span>
            </button>
          ))}
        </div>
        <button type="button" className="pl-m-btn" onClick={() => void mentorIpc.openReset()}>
          <Icon name="restart" size={15} />
          Перезагрузка · 3 минуты
        </button>
      </div>

      {st.week.length > 0 && (
        <div className="pl-m-card">
          <div className="pl-m-row">
            <b className="pl-m-title">
              <Icon name="calendar" size={16} />
              Неделя
            </b>
            <span>{st.week.filter((d) => d.growth).length} из 7 дней роста</span>
          </div>
          <div className="pl-m-week">
            {st.week.map((d) => {
              const wd = (new Date(d.date + "T12:00").getDay() + 6) % 7;
              return (
                <div
                  key={d.date}
                  className={`pl-m-day${d.growth ? " is-growth" : ""}`}
                  title={`${d.xp} XP · фокус ${d.focusMin} мин · короткие ${d.shortMin} мин`}
                >
                  <span className="pl-m-col">
                    <i style={{ height: `${Math.max(4, (d.xp / maxXp) * 100)}%` }} />
                  </span>
                  <span>{WD[wd]}</span>
                </div>
              );
            })}
          </div>
        </div>
      )}

      <div className="pl-m-card">
        <div className="pl-m-row">
          <label className="pl-m-title" htmlFor={ifThenId}>
            <Icon name="bolt" size={16} />
            <b>Если потянет в ленту, то я…</b>
          </label>
        </div>
        <input
          id={ifThenId}
          aria-describedby={ifThenNoteId}
          className="pl-field"
          placeholder="сделаю 20 приседаний и одну карточку"
          value={ifThen}
          onChange={(e) => setIfThen(e.target.value)}
          onBlur={() => ifThen.trim() !== st.ifThen && void saveIfThen()}
          onKeyDown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()}
        />
        <p className="pl-m-note" id={ifThenNoteId}>
          Свой план «если — то» срабатывает в 2–3 раза чаще простого намерения. Джарвис покажет его в момент тяги.
        </p>
      </div>

      {(evening || review) && (
        <div className="pl-m-card">
          <div className="pl-m-row">
            <b className="pl-m-title">
              <Icon name="book" size={16} />
              Итог дня
            </b>
            {!review && (
              <button type="button" className="pl-btn-text is-sm" onClick={() => setReview(true)}>
                Начать
              </button>
            )}
          </div>
          {review ? (
            <>
              <textarea
                className="pl-field pl-notes"
                rows={2}
                aria-label="Что получилось сегодня?"
                placeholder="Что получилось сегодня?"
                value={r.wentWell}
                onChange={(e) => setR({ ...r, wentWell: e.target.value })}
              />
              <textarea
                className="pl-field pl-notes"
                rows={2}
                aria-label="Что я узнал сегодня?"
                placeholder="Что я узнал? (своими словами — так запоминается)"
                value={r.learned}
                onChange={(e) => setR({ ...r, learned: e.target.value })}
              />
              <input
                className="pl-field"
                aria-label="Главное дело на завтра"
                placeholder="Главное на завтра — одно дело"
                value={r.tomorrow}
                onChange={(e) => setR({ ...r, tomorrow: e.target.value })}
              />
              <button
                type="button"
                className="pl-m-btn"
                onClick={async () => {
                  const reward = await mentorIpc.review(r.wentWell, r.learned, r.tomorrow);
                  setReview(false);
                  setR({ wentWell: "", learned: "", tomorrow: "" });
                  showToast(
                    `Итог записан: +${reward.xp} XP${r.tomorrow.trim() ? ", главное на завтра — в задачах" : ""}`,
                  );
                }}
              >
                Сохранить итог
              </button>
            </>
          ) : (
            <p className="pl-m-note">Три вопроса на две минуты. Вспомнить выученное — лучший способ его не забыть.</p>
          )}
        </div>
      )}
    </aside>
  );
}

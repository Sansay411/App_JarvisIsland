// What a day on the island is called and which days it can show. Pure, tested.

import { addDays, dayDiff, isoDate, parseLocal } from "../../planner/dates";

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** «Сегодня», «Завтра», «Вчера», or the weekday; and the date next to it. */
export function dayTitle(iso: string, now: Date): { name: string; date: string } {
  const day = parseLocal(iso);
  const diff = dayDiff(now, day);
  const near: Record<string, string> = { "-1": "Вчера", "0": "Сегодня", "1": "Завтра" };
  return {
    name: near[String(diff)] ?? capital(day.toLocaleDateString("ru-RU", { weekday: "long" })),
    date: day.toLocaleDateString("ru-RU", { day: "numeric", month: "long" }),
  };
}

/** The island keeps a week back and four weeks ahead. */
export function stepDay(iso: string, dir: 1 | -1, now: Date): string {
  const next = addDays(parseLocal(iso), dir);
  const diff = dayDiff(now, next);
  return diff < -7 || diff > 28 ? iso : isoDate(next);
}

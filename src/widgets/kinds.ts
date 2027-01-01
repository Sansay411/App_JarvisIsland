// The widgets the app draws itself: what the gallery shows about them.

import type { NewWidget, WidgetKind } from "./model";

export interface Kind {
  id: Exclude<WidgetKind, "html">;
  label: string;
  about: string;
  /** How a new one comes out of the gallery. */
  fresh: Omit<NewWidget, "kind">;
}

export const KINDS: readonly Kind[] = [
  { id: "player", label: "Плеер", about: "Что играет, с цветом обложки", fresh: { size: "m" } },
  { id: "weather", label: "Погода", about: "Сейчас и по часам", fresh: { size: "s" } },
  { id: "clock", label: "Часы", about: "Цифры или циферблат", fresh: { size: "s" } },
  { id: "day", label: "День", about: "События, задачи, напоминания", fresh: { size: "l" } },
  { id: "focus", label: "Фокус", about: "Таймер на 25 минут и больше", fresh: { size: "s" } },
  { id: "note", label: "Заметка", about: "Листок, в котором можно писать", fresh: { size: "s", color: "sun" } },
  { id: "countdown", label: "Отсчёт", about: "Сколько осталось до даты", fresh: { size: "s", color: "violet" } },
];

export const kindOf = (id: WidgetKind) => KINDS.find((k) => k.id === id);

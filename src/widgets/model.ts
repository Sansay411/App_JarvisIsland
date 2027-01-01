// What a widget is (the same fields as `widgets/mod.rs`) and the small sums
// around it: where tiles stand on the board, how a date is counted down.

export type WidgetKind = "player" | "weather" | "clock" | "day" | "focus" | "note" | "countdown" | "html";
export type WidgetPlace = "island" | "window";
export type WidgetSize = "s" | "m" | "l";
export type WidgetColor = "graphite" | "black" | "clear" | "sky" | "violet" | "coral" | "sun" | "mint" | "none";

export interface Widget {
  id: string;
  kind: WidgetKind;
  title: string;
  place: WidgetPlace;
  size: WidgetSize;
  shown: boolean;
  color: WidgetColor;
  onTop: boolean;
  /** A window that is neither dragged nor stretched. */
  locked: boolean;
  config: unknown;
  /** Sites a page of JARVIS asks for, and the user's word about them. */
  hosts: string[];
  net: boolean;
  rev: number;
  /** Address of the page, empty for built-in widgets. */
  src: string;
}

export type WidgetPatch = Partial<
  Pick<Widget, "title" | "place" | "size" | "shown" | "color" | "onTop" | "locked" | "config" | "net">
>;
export type NewWidget = { kind: WidgetKind } & Partial<
  Pick<Widget, "title" | "place" | "size" | "color" | "onTop" | "config">
>;

export const SIZES: readonly { id: WidgetSize; label: string; name: string }[] = [
  { id: "s", label: "S", name: "Маленький" },
  { id: "m", label: "M", name: "Средний" },
  { id: "l", label: "L", name: "Большой" },
];

export const COLORS: readonly { id: WidgetColor; label: string }[] = [
  { id: "graphite", label: "Обычный" },
  { id: "black", label: "Чёрный" },
  { id: "clear", label: "Прозрачный" },
  { id: "sky", label: "Синий" },
  { id: "violet", label: "Фиолетовый" },
  { id: "coral", label: "Красный" },
  { id: "sun", label: "Янтарный" },
  { id: "mint", label: "Зелёный" },
  { id: "none", label: "Без фона" },
];

/** The whole board: cards, words on the black without cards, or nothing. */
export type BoardLook = "cards" | "bare" | "hidden";
export const LOOKS: readonly { id: BoardLook; name: string }[] = [
  { id: "cards", name: "Карточки" },
  { id: "bare", name: "Без фона" },
  { id: "hidden", name: "Скрыть" },
];
export const normalizeLook = (v: unknown): BoardLook => LOOKS.find((l) => l.id === v)?.id ?? "cards";

/** What a stretched window looks most like. The same sum is `Size::of` in
 *  `widgets/mod.rs`. */
export function sizeOfBox(width: number, height: number): WidgetSize {
  if (width >= height * 1.45) return "m";
  return Math.min(width, height) >= 260 ? "l" : "s";
}

/** The size a tile gets when its corner is pulled this far, in cells. */
export function sizeByReach(cols: number, rows: number): WidgetSize {
  if (rows >= 1.5) return "l";
  return cols >= 1.5 ? "m" : "s";
}

// ---------- the board ----------

export const COLS = 4;
/** Height of one row and the gap between tiles on the island. */
export const CELL_H = 92;
export const GAP = 10;
/** Never lower than the other deck, never taller than what fits the screen. */
export const MIN_ROWS = 2;
export const MAX_ROWS = 4;

const SPAN: Record<WidgetSize, [number, number]> = { s: [1, 1], m: [2, 1], l: [2, 2] };

export interface Spot {
  id: string;
  col: number;
  row: number;
  w: number;
  h: number;
}

/** Tiles in their order, each in the first place where it fits. */
export function arrange(list: readonly Pick<Widget, "id" | "size">[]): { spots: Spot[]; rows: number } {
  const taken = new Set<string>();
  const spots: Spot[] = [];
  let rows = 0;
  for (const { id, size } of list) {
    const [w, h] = SPAN[size];
    for (let at = 0; ; at++) {
      const row = Math.floor(at / COLS);
      const col = at % COLS;
      if (col + w > COLS) continue;
      const cells = Array.from({ length: w * h }, (_, i) => `${row + Math.floor(i / w)}:${col + (i % w)}`);
      if (cells.some((c) => taken.has(c))) continue;
      for (const c of cells) taken.add(c);
      spots.push({ id, col, row, w, h });
      rows = Math.max(rows, row + h);
      break;
    }
  }
  return { spots, rows };
}

export const onIsland = (list: readonly Widget[]) => list.filter((w) => w.place === "island" && w.shown);

export function boardRows(list: readonly Widget[]): number {
  return Math.min(MAX_ROWS, Math.max(MIN_ROWS, arrange(onIsland(list)).rows));
}

/** `id` is put where `over` stands; the rest close up. */
export function moved(ids: readonly string[], id: string, over: string): string[] {
  const from = ids.indexOf(id);
  const to = ids.indexOf(over);
  if (from < 0 || to < 0 || from === to) return [...ids];
  const next = ids.filter((x) => x !== id);
  next.splice(to, 0, id);
  return next;
}

// ---------- the countdown ----------

export interface CountdownConfig {
  /** Local time, `YYYY-MM-DDTHH:MM` or a whole day. */
  date: string;
  label: string;
}

export function countdownOf(config: unknown, now: Date): CountdownConfig {
  const c = (config ?? {}) as Partial<CountdownConfig>;
  const date = typeof c.date === "string" && !Number.isNaN(Date.parse(c.date)) ? c.date : "";
  if (date) return { date, label: typeof c.label === "string" ? c.label : "" };
  return { date: `${now.getFullYear() + 1}-01-01T00:00`, label: "до Нового года" };
}

export function plural(n: number, one: string, few: string, many: string): string {
  const d = Math.abs(n) % 100;
  const u = d % 10;
  if (d > 10 && d < 20) return many;
  if (u === 1) return one;
  return u > 1 && u < 5 ? few : many;
}

/** The biggest thing to say about what is left: days, then hours, then minutes. */
export function timeLeft(date: string, now: Date): { value: string; unit: string; past: boolean } {
  // A bare day is local midnight, not midnight in London.
  const at = new Date(date.length === 10 ? `${date}T00:00` : date).getTime();
  const ms = at - now.getTime();
  if (ms <= 0) return { value: "0", unit: "время пришло", past: true };
  const min = Math.ceil(ms / 60_000);
  if (min < 60) return { value: String(min), unit: plural(min, "минута", "минуты", "минут"), past: false };
  if (min < 48 * 60) {
    const h = Math.floor(min / 60);
    return { value: String(h), unit: plural(h, "час", "часа", "часов"), past: false };
  }
  const d = Math.floor(min / 1440);
  return { value: String(d), unit: plural(d, "день", "дня", "дней"), past: false };
}

export const noteText = (config: unknown): string => {
  const t = (config as { text?: unknown } | null)?.text;
  return typeof t === "string" ? t : "";
};

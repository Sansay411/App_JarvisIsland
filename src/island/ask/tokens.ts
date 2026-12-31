// What is being typed in the island's chat: «/» opens the actions, «@» points
// at a window, a monitor, a program or a file.

import type { IconName } from "../../ui/Icon";

export interface Token {
  kind: "/" | "@";
  query: string;
  from: number;
  to: number;
}

/** The «/…» or «@…» the caret stands in. «/» counts only as the first
 *  character, «@» at the start of a word: «a@b.ru» is an address. A target
 *  already picked (`known`) is not being searched for any more. */
export function tokenAt(text: string, caret: number, known: readonly string[] = []): Token | null {
  const before = text.slice(0, caret);
  const slash = /^\s*\/([^\n]*)$/.exec(before);
  if (slash) return { kind: "/", query: slash[1]!.trim(), from: 0, to: caret };
  const at = /(^|\s)@([^@\n]{0,40})$/.exec(before);
  if (!at) return null;
  const query = at[2]!;
  if (known.some((k) => query === k || query.startsWith(`${k} `))) return null;
  const from = at.index + at[1]!.length;
  return { kind: "@", query, from, to: caret };
}

export interface Action {
  id: string;
  /** Typed after the slash. */
  name: string;
  hint: string;
  icon: IconName;
  /** Other words that find it, Russian and English. */
  also: string;
  /** Sent to JARVIS as it is. */
  say?: string;
  /** Put into the line for the user to finish. */
  write?: string;
}

export const ACTIONS: readonly Action[] = [
  {
    id: "open",
    name: "открой",
    hint: "Программу, сайт или папку",
    icon: "window",
    also: "запусти open app",
    write: "Открой ",
  },
  {
    id: "find",
    name: "найди",
    hint: "В интернете",
    icon: "search",
    also: "поиск загугли search web",
    write: "Найди в интернете ",
  },
  {
    id: "screen",
    name: "экран",
    hint: "Рассказать, что на экране",
    icon: "eye",
    also: "посмотри screen look",
    say: "Посмотри на мой экран и скажи, что там",
  },
  { id: "area", name: "область", hint: "Спросить о куске экрана", icon: "area", also: "обведи выдели crop area" },
  {
    id: "shot",
    name: "снимок",
    hint: "Снимок окна в буфер обмена",
    icon: "copy",
    also: "скриншот screenshot",
    say: "сделай скриншот",
  },
  {
    id: "numbers",
    name: "номера",
    hint: "Пронумеровать кнопки в окне",
    icon: "grid",
    also: "кнопки numbers",
    say: "покажи номера",
  },
  {
    id: "show",
    name: "запиши дело",
    hint: "Показать один раз, потом повторит сам",
    icon: "record",
    also: "запомни смотри покажу повтори макрос record task macro",
    say: "Смотри, как я делаю",
  },
  {
    id: "write",
    name: "напиши",
    hint: "Сообщение, письмо или текст",
    icon: "edit",
    also: "отправь сообщение message write",
    write: "Напиши ",
  },
  {
    id: "windows",
    name: "окна",
    hint: "Разложить окна по местам",
    icon: "maximize",
    also: "разложи мониторы windows layout",
    write: "Разложи окна: ",
  },
  {
    id: "remind",
    name: "напомни",
    hint: "Напоминание к сроку",
    icon: "clock",
    also: "напоминание remind",
    write: "Напомни ",
  },
  {
    id: "timer",
    name: "таймер",
    hint: "Поставить на время",
    icon: "timer",
    also: "засеки timer",
    write: "Поставь таймер на ",
  },
  {
    id: "plan",
    name: "план",
    hint: "Разложить день по часам",
    icon: "calendar",
    also: "день календарь plan day",
    write: "Спланируй мой день. Важно: ",
  },
  { id: "voice", name: "голос", hint: "Говорить, а не печатать", icon: "mic", also: "микрофон voice" },
  { id: "new", name: "новый", hint: "Начать разговор заново", icon: "plus", also: "сброс очистить забудь new clear" },
  { id: "chat", name: "чат", hint: "Весь разговор и история", icon: "chat", also: "история chat history" },
  { id: "settings", name: "настройки", hint: "Голос, модель, поведение", icon: "settings", also: "settings" },
];

const plain = (s: string) => s.toLowerCase().replace(/ё/g, "е").trim();

/** Actions that fit, those whose own name begins so first. */
export function matchActions<T extends Pick<Action, "name" | "also" | "hint">>(list: readonly T[], query: string): T[] {
  const q = plain(query);
  if (!q) return [...list];
  const rank = (a: T) => {
    if (plain(a.name).startsWith(q)) return 0;
    const words = plain(`${a.name} ${a.also} ${a.hint}`).split(/[^\p{L}\p{N}]+/u);
    return words.some((w) => w.startsWith(q)) ? 1 : 2;
  };
  return list
    .map((a) => ({ a, r: rank(a) }))
    .filter((x) => x.r < 2)
    .sort((x, y) => x.r - y.r)
    .map((x) => x.a);
}

export interface Mention {
  kind: "screen" | "monitor" | "window" | "app" | "file";
  label: string;
  hwnd?: number;
  path?: string;
}

const LONGEST = 32;

/** The name of a target inside the line: long window titles are cut. */
export function mentionLabel(label: string): string {
  const one = label.replace(/[@\s]+/g, " ").trim();
  return one.length > LONGEST ? `${one.slice(0, LONGEST - 1).trimEnd()}…` : one;
}

/** What goes to JARVIS: the words without «@», and what they point at. A
 *  mention the user has erased from the line no longer counts. */
export function compose(text: string, mentions: readonly Mention[]) {
  const used = mentions.filter((m) => text.includes(`@${m.label}`));
  let words = text;
  // Longer names first: «@Figma» must not cut «@Figma, макет» in half.
  for (const m of [...used].sort((a, b) => b.label.length - a.label.length)) {
    words = words.split(`@${m.label}`).join(m.kind === "window" || m.kind === "file" ? `«${m.label}»` : m.label);
  }
  return {
    text: words.replace(/[ \t]+/g, " ").trim(),
    windows: [...new Set(used.flatMap((m) => (m.hwnd === undefined ? [] : [m.hwnd])))],
    files: [...new Set(used.flatMap((m) => (m.path === undefined ? [] : [m.path])))],
  };
}

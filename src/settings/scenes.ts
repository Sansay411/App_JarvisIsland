// Scenarios in Settings: their pictures and the ideas one press away.

import type { SaveRoutineInput } from "../lib/workspace-ipc";
import bolt from "./art/bolt.webp";
import call from "./art/call.webp";
import computer from "./art/computer.webp";
import evening from "./art/evening.webp";
import focus from "./art/focus.webp";
import folder from "./art/folder.webp";
import morning from "./art/morning.webp";
import movie from "./art/movie.webp";
import windows from "./art/windows.webp";

export const PICTURES = [
  { id: "target", label: "Фокус", src: focus },
  { id: "sun", label: "Утро", src: morning },
  { id: "moon", label: "Вечер", src: evening },
  { id: "window", label: "Окна", src: windows },
  { id: "cpu", label: "Компьютер", src: computer },
  { id: "call", label: "Созвон", src: call },
  { id: "movie", label: "Кино", src: movie },
  { id: "folder", label: "Файлы", src: folder },
  { id: "bolt", label: "Другое", src: bolt },
] as const;

/** Names the app used for the same pictures before. */
const OLD: Record<string, string> = { focus: "target", morning: "sun", layout: "window", activity: "cpu", diag: "cpu" };

export const pictureOf = (icon: string) =>
  PICTURES.find((p) => p.id === (OLD[icon] ?? icon)) ?? PICTURES[PICTURES.length - 1]!;

export type Idea = Omit<SaveRoutineInput, "id">;

/** Ready scenarios. The instructions are plain words: which tool fits is up to JARVIS. */
export const IDEAS: readonly Idea[] = [
  {
    title: "Перед созвоном",
    subtitle: "Музыка на паузу, лишние окна свёрнуты, встреча под рукой",
    icon: "call",
    prompt:
      "Подготовь компьютер к созвону: поставь музыку на паузу, сверни лишние окна, поставь громкость 50% и скажи, какая встреча ближайшая в календаре и во сколько она начинается.",
    autonomy: true,
  },
  {
    title: "Итог дня",
    subtitle: "Что сделано, что осталось и что завтра",
    icon: "moon",
    prompt:
      "Подведи итог дня: посмотри мои задачи и календарь, коротко скажи, что сделано и что осталось, назови первые дела на завтра. Ничего не переноси без моего согласия.",
    autonomy: false,
  },
  {
    title: "Вечер кино",
    subtitle: "Окна свёрнуты, звук погромче, экран потемнее",
    icon: "movie",
    prompt:
      "Подготовь компьютер к просмотру фильма: сверни все окна, кроме браузера или плеера, поставь громкость 60% и яркость экрана 40%.",
    autonomy: true,
  },
  {
    title: "Разбор загрузок",
    subtitle: "Что лежит в папке и что можно убрать",
    icon: "folder",
    prompt:
      "Посмотри папку «Загрузки»: сгруппируй файлы по видам, назови самые большие и самые старые и предложи, что убрать и куда. Сам ничего не перемещай и не удаляй, сначала спроси.",
    autonomy: false,
  },
];

const same = (s: string) => s.trim().toLowerCase().replace(/ё/g, "е");

/** The ideas the user has not taken yet. */
export const ideasLeft = (have: ReadonlyArray<{ title: string }>): Idea[] =>
  IDEAS.filter((i) => !have.some((r) => same(r.title) === same(i.title)));

// Tasks the user has shown once: what Settings, the chat and the pill share.

export interface RecipeSummary {
  id: string;
  name: string;
  created: string;
  programs: string[];
  /** Every step in words. */
  steps: string[];
  /** How many passwords and codes are asked for on a repeat. */
  hidden: number;
  runs: number;
  last?: { at: string; ok: boolean; note: string } | null;
}

const plural = (n: number, one: string, few: string, many: string) => {
  const d = n % 10;
  const h = n % 100;
  if (d === 1 && h !== 11) return one;
  return d >= 2 && d <= 4 && (h < 12 || h > 14) ? few : many;
};

/** «1 шаг», «3 шага», «12 шагов». */
export const countOf = (n: number) => `${n} ${plural(n, "шаг", "шага", "шагов")}`;

/** The line under the name: where, how long, how it went the last time. */
export function describeRecipe(r: RecipeSummary): string {
  const parts = [r.programs.join(", "), countOf(r.steps.length)].filter(Boolean);
  if (r.last && !r.last.ok) parts.push("в прошлый раз не дошло до конца");
  else if (r.runs > 0) parts.push(`${r.runs} ${plural(r.runs, "повтор", "повтора", "повторов")}`);
  return parts.join(", ");
}

/** The words that repeat it, exactly as the app understands them. */
export const sayToRun = (r: Pick<RecipeSummary, "name">) => `Повтори дело «${r.name}»`;

export const SAMPLE_RECIPES: RecipeSummary[] = [
  {
    id: "sample-post",
    name: "Пост в канал",
    created: "2026-12-30T09:00:00Z",
    programs: ["Telegram"],
    steps: [
      "нажать «Канал про кофе»",
      "набрать «Доброе утро! Сегодня новый сорт.» в поле «Сообщение»",
      "клавиши enter",
    ],
    hidden: 0,
    runs: 4,
    last: { at: "2026-12-31T07:00:00Z", ok: true, note: "Готово" },
  },
  {
    id: "sample-render",
    name: "Рендер сцены",
    created: "2026-12-29T09:00:00Z",
    programs: ["Blender", "Проводник"],
    steps: ["навести на место 700,420", "клавиши num0", "клавиши f12", "клавиши alt+s", "нажать «Сохранить»"],
    hidden: 0,
    runs: 1,
    last: { at: "2026-12-30T17:00:00Z", ok: false, note: "Нет окна «Сохранить»" },
  },
];

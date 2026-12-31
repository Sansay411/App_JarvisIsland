import { describe, expect, it } from "vitest";
import { countOf, describeRecipe, SAMPLE_RECIPES, sayToRun } from "./recipesModel";

describe("recorded tasks", () => {
  it("counts steps in Russian", () => {
    expect([1, 3, 5, 11, 12, 21, 22, 112].map(countOf)).toEqual([
      "1 шаг",
      "3 шага",
      "5 шагов",
      "11 шагов",
      "12 шагов",
      "21 шаг",
      "22 шага",
      "112 шагов",
    ]);
  });

  it("says where, how long and how it went", () => {
    const [post, render] = SAMPLE_RECIPES;
    expect(describeRecipe(post!)).toBe("Telegram, 3 шага, 4 повтора");
    expect(describeRecipe(render!)).toBe("Blender, Проводник, 5 шагов, в прошлый раз не дошло до конца");
    expect(describeRecipe({ ...post!, programs: [], runs: 0, last: null })).toBe("3 шага");
  });

  it("asks for a task with words the app knows", () => {
    expect(sayToRun({ name: "Пост в канал" })).toBe("Повтори дело «Пост в канал»");
  });
});

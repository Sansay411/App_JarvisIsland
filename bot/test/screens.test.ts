import { describe, expect, it } from "vitest";
import { delta, streamText } from "../src/ask";
import { copy } from "../src/copy";
import { systemPrompt } from "../src/knowledge";
import * as S from "../src/screens";
import { SCENES } from "../src/stage";
import type { User } from "../src/store";
import { cut, mdToHtml } from "../src/ui";
import { checkHtml, RELEASES, sse } from "./fakes";

const user = (lang: "ru" | "en") => ({ id: 1, name: "A", lang, os: null, subscribed: 0 }) as User;

function words(value: unknown): string[] {
  if (typeof value === "string") return [value];
  return value && typeof value === "object" ? Object.values(value).flatMap(words) : [];
}
function shape(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(shape);
  return value && typeof value === "object"
    ? Object.fromEntries(Object.entries(value).map(([k, v]) => [k, shape(v)]))
    : typeof value;
}

describe("copy", () => {
  it("has the same shape in both languages", () => {
    expect(shape(copy.en)).toEqual(shape(copy.ru));
  });
  it("has no long dashes and only valid markup", () => {
    for (const text of [...words(copy.ru), ...words(copy.en)]) {
      expect(text).not.toMatch(/[—–]|--/);
      checkHtml(text);
    }
    expect(systemPrompt("ru", "1.0.0")).not.toMatch(/[—–]/);
  });
});

describe("screens", () => {
  it("are valid in both languages, for every release", () => {
    for (const lang of ["ru", "en"] as const) {
      const u = user(lang);
      const list = [
        S.download(u),
        S.download(u, RELEASES[0]),
        S.help(u),
        S.settings(u),
        S.wipe(u),
        S.askHint(u),
        S.pro(u, { stars: 400, perDay: 200, devices: 3, link: "https://t.me/$x", paid: null }),
        S.pro(u, { stars: 400, perDay: 200, devices: 3, link: null, paid: null }),
        S.pro(u, { stars: 400, perDay: 200, devices: 3, link: null, paid: { until: 1, code: "JV-1" } }),
        S.pro(u, { stars: 400, perDay: 200, devices: 3, link: null, paid: { until: 1, code: null } }),
        ...RELEASES.map((_, i) => S.news(u, RELEASES, i)),
      ];
      for (const s of list) {
        checkHtml(s.html);
        expect(SCENES).toContain(s.scene);
        for (const b of s.keys.flat()) expect(b.text.length).toBeLessThan(40);
      }
    }
  });
  it("cut very long release notes", () => {
    const big = {
      ...RELEASES[0],
      notes: Array.from({ length: 40 }, (_, i) => ({
        title: `Раздел ${i}`,
        items: Array.from({ length: 20 }, () => ({ lead: "Пункт", text: "слово ".repeat(200) })),
      })),
    };
    const s = S.news(user("ru"), [big as (typeof RELEASES)[0]], 0);
    checkHtml(s.html);
    expect(s.html).toContain("Остальные пункты");
  });
});

describe("text", () => {
  it("turns a model's Markdown into safe HTML", () => {
    const html = mdToHtml(
      "## Шаги\n1. **Раз** — `a<b`\n2. Два\n\nСсылка [сайт](https://x.io/?a=1&b=2) и [плохая](javascript:alert(1))\n- пункт",
    );
    checkHtml(html);
    expect(html).toContain("<ol><li><b>Раз</b> - <code>a&lt;b</code></li><li>Два</li></ol>");
    expect(html).toContain('<a href="https://x.io/?a=1&amp;b=2">сайт</a>');
    expect(html).not.toContain('href="javascript');
    checkHtml(mdToHtml("оборванный **жирный и `код\n```js\nx < 1\n```"));
  });
  it("cuts at a word and never breaks an emoji", () => {
    expect(cut("один два три", 9)).toBe("один два…");
    expect(cut("ab😀😀", 4)).toBe("ab…");
  });
  it("reads both kinds of model streams, split anywhere", async () => {
    expect(delta('data: {"choices":[{"delta":{"content":"да"}}]}')).toBe("да");
    expect(delta('data: {"choices":[{"delta":{"content":null}}]}')).toBe("");
    let all = "";
    for await (const piece of streamText(sse("При", "вет, ", "мир"))) all += piece;
    expect(all).toBe("Привет, мир");
  });
});

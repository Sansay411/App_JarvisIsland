import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { copy } from "../src/copy.js";

const strings = (value, path = "") =>
  typeof value === "string" ? [[path, value]] : Object.entries(value).flatMap(([k, v]) => strings(v, `${path}.${k}`));

describe("copy", () => {
  it("has the same shape in both languages", () =>
    expect(strings(copy.en).map(([k]) => k)).toEqual(strings(copy.ru).map(([k]) => k)));
  it("never uses long dashes", () => expect(strings(copy).filter(([, s]) => /[—–]|--/.test(s))).toEqual([]));
  it("offers what the bot sells and the cloud gives", () => {
    const value = (file, key) => readFileSync(new URL(`../../../${file}`, import.meta.url), "utf8").match(`"${key}": "(\\d+)"`)[1];
    for (const { plans } of [copy.ru, copy.en]) {
      expect(plans.cloud.price).toBe(value("bot/wrangler.jsonc", "CLOUD_STARS"));
      expect(plans.cloud.list[0]).toContain(value("cloud/wrangler.jsonc", "LIMIT_CHAT"));
      expect(plans.cloud.list[0]).toContain(value("cloud/wrangler.jsonc", "LIMIT_WEB"));
    }
  });
  it("names only objects that were rendered", () => {
    const names = (t) => t.does.text.match(/(?<=\{)\w+(?=\})/g);
    expect(names(copy.en)).toEqual(names(copy.ru));
    for (const name of names(copy.ru)) expect(existsSync(new URL(`../src/art/${name}.webp`, import.meta.url)), name).toBe(true);
  });
});

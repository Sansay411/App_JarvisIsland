import { describe, expect, it } from "vitest";
import { copy } from "../src/copy.js";

const strings = (value, path = "") =>
  typeof value === "string" ? [[path, value]] : Object.entries(value).flatMap(([k, v]) => strings(v, `${path}.${k}`));

describe("copy", () => {
  it("has the same shape in both languages", () =>
    expect(strings(copy.en).map(([k]) => k)).toEqual(strings(copy.ru).map(([k]) => k)));
  it("never uses long dashes", () => expect(strings(copy).filter(([, s]) => /[—–]|--/.test(s))).toEqual([]));
});

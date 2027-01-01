import { describe, expect, it } from "vitest";
import rust from "../../src-tauri/src/widgets/mod.rs?raw";
import { KINDS } from "./kinds";
import {
  arrange,
  boardRows,
  COLORS,
  countdownOf,
  moved,
  normalizeLook,
  noteText,
  sizeByReach,
  sizeOfBox,
  timeLeft,
  type Widget,
} from "./model";

const tile = (id: string, size: "s" | "m" | "l", extra: Partial<Widget> = {}) =>
  ({ id, size, place: "island", shown: true, ...extra }) as Widget;

describe("board", () => {
  it("puts the first board of a new user into two full rows", () => {
    const { spots, rows } = arrange([tile("player", "m"), tile("day", "l"), tile("weather", "s"), tile("focus", "s")]);
    expect(rows).toBe(2);
    expect(spots.map((s) => [s.id, s.col, s.row])).toEqual([
      ["player", 0, 0],
      ["day", 2, 0],
      ["weather", 0, 1],
      ["focus", 1, 1],
    ]);
  });

  it("never covers one tile with another", () => {
    const sizes = ["s", "l", "m", "s", "s", "l", "m", "m", "s"] as const;
    const { spots } = arrange(sizes.map((s, i) => tile(String(i), s)));
    const cells = spots.flatMap((s) =>
      Array.from({ length: s.w * s.h }, (_, i) => `${s.row + Math.floor(i / s.w)}:${s.col + (i % s.w)}`),
    );
    expect(new Set(cells).size).toBe(cells.length);
    expect(spots.every((s) => s.col + s.w <= 4)).toBe(true);
  });

  it("is as tall as its tiles, within limits", () => {
    expect(boardRows([])).toBe(2);
    expect(boardRows([tile("a", "l"), tile("b", "l"), tile("c", "s")])).toBe(3);
    expect(boardRows([tile("a", "l"), tile("b", "l"), tile("c", "s", { place: "window" })])).toBe(2);
    expect(boardRows(Array.from({ length: 12 }, (_, i) => tile(String(i), "l")))).toBe(4);
  });

  it("moves a tile to the place of another", () => {
    expect(moved(["a", "b", "c"], "a", "c")).toEqual(["b", "c", "a"]);
    expect(moved(["a", "b", "c"], "c", "a")).toEqual(["c", "a", "b"]);
    expect(moved(["a", "b"], "a", "x")).toEqual(["a", "b"]);
  });
});

describe("sizes by hand", () => {
  it("follows the corner of a tile on the board", () => {
    expect(sizeByReach(0.9, 0.9)).toBe("s");
    expect(sizeByReach(1.7, 1.1)).toBe("m");
    expect(sizeByReach(1.7, 1.8)).toBe("l");
  });
  it("draws a stretched window by its shape", () => {
    expect(sizeOfBox(170, 170)).toBe("s");
    expect(sizeOfBox(350, 170)).toBe("m");
    expect(sizeOfBox(700, 340)).toBe("m");
    expect(sizeOfBox(350, 350)).toBe("l");
    expect(sizeOfBox(240, 250)).toBe("s");
  });
  it("shows cards when the look is unknown", () => {
    expect(normalizeLook("hidden")).toBe("hidden");
    expect(normalizeLook("glass")).toBe("cards");
    expect(normalizeLook(undefined)).toBe("cards");
  });
});

describe("countdown", () => {
  const now = new Date(2027, 0, 1, 12, 0);
  it("says the biggest unit in the right form", () => {
    expect(timeLeft("2027-01-22", now)).toMatchObject({ value: "20", unit: "дней" });
    expect(timeLeft("2027-01-03T13:00", now)).toMatchObject({ value: "2", unit: "дня" });
    expect(timeLeft("2027-01-02T09:00", now)).toMatchObject({ value: "21", unit: "час" });
    expect(timeLeft("2027-01-01T12:05", now)).toMatchObject({ value: "5", unit: "минут" });
    expect(timeLeft("2026-12-31", now).past).toBe(true);
  });
  it("counts to the New Year until the user names a date", () => {
    expect(countdownOf(null, now).date).toBe("2028-01-01T00:00");
    expect(countdownOf({ date: "nonsense" }, now).date).toBe("2028-01-01T00:00");
    expect(countdownOf({ date: "2027-05-01", label: "отпуск" }, now).label).toBe("отпуск");
  });
  it("reads a note whatever is stored", () => {
    expect(noteText(null)).toBe("");
    expect(noteText({ text: "молоко" })).toBe("молоко");
  });
});

it("knows the same kinds and colours as the native side", () => {
  const listed = (name: string) =>
    [...(rust.match(new RegExp(`pub const ${name}: &\\[&str\\] = &\\[([^\\]]+)\\]`))?.[1] ?? "").matchAll(/"(\w+)"/g)]
      .map((m) => m[1]!)
      .sort();
  expect(KINDS.map((k) => k.id as string).sort()).toEqual(listed("KINDS"));
  expect(COLORS.map((c) => c.id as string).sort()).toEqual(listed("COLORS"));
});

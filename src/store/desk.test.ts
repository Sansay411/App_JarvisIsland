import { expect, test } from "vitest";
import { folderNote } from "./desk";

test("a folder says how much is in it and when it last changed", () => {
  const now = new Date(2026, 11, 31, 15, 0);
  const note = (count: number | null, at: Date | null, more = false) =>
    folderNote({ count, more, changed: at?.getTime() ?? null }, now);
  expect(note(0, now)).toBe("пусто");
  expect(note(25, new Date(2026, 11, 31, 14, 19))).toBe("25 шт, 14:19");
  expect(note(10_000, new Date(2026, 11, 30, 23, 59), true)).toBe("10000+ шт, вчера");
  expect(note(3, new Date(2026, 10, 12))).toBe("3 шт, 12 нояб");
  expect(note(3, null)).toBe("3 шт");
  expect(note(null, null)).toBe("открыть");
});

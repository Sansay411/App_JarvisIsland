import { expect, test } from "vitest";
import { normalizeTheme, resolveTheme } from "./surfaceTheme";

test("a chosen theme beats the one of the computer", () => {
  expect(resolveTheme("system", true)).toBe("dark");
  expect(resolveTheme("system", false)).toBe("light");
  expect(resolveTheme("light", true)).toBe("light");
  expect(resolveTheme("dark", false)).toBe("dark");
});

test("anything unknown follows the computer", () => {
  expect(normalizeTheme(undefined)).toBe("system");
  expect(normalizeTheme("sepia")).toBe("system");
  expect(normalizeTheme("dark")).toBe("dark");
});

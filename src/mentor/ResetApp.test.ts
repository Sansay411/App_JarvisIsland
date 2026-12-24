import { afterEach, describe, expect, it, vi } from "vitest";
import { initialTheme } from "./ResetApp";

function mockBrowser(search = "", saved: string | null = null) {
  vi.stubGlobal("location", { search });
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => (key === "jarvis.reset.theme" ? saved : null),
  });
}

describe("ResetApp initialTheme", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("defaults to light when no URL parameter or localStorage entry exists", () => {
    mockBrowser("", null);
    expect(initialTheme()).toBe("light");
  });

  it("respects saved localStorage theme preference", () => {
    mockBrowser("", "dark");
    expect(initialTheme()).toBe("dark");
    mockBrowser("", "light");
    expect(initialTheme()).toBe("light");
  });

  it("respects URL theme query override in browser QA mode", () => {
    mockBrowser("?theme=dark", "light");
    expect(initialTheme()).toBe("dark");
    mockBrowser("?theme=light", "dark");
    expect(initialTheme()).toBe("light");
  });
});

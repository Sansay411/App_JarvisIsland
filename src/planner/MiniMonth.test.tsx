import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { MiniMonth } from "./MiniMonth";

describe("MiniMonth", () => {
  it("starts every day button aria-label with its visible unpadded day number", () => {
    const anchor = new Date(2026, 11, 15);
    const html = renderToStaticMarkup(
      <MiniMonth anchor={anchor} now={anchor} rangeStart={anchor} rangeDays={7} onPick={() => {}} />,
    );

    const buttons = [
      ...html.matchAll(/<button[^>]*class="pl-mini-day[^"]*"[^>]*aria-label="([^"]+)"[^>]*>(\d+)<\/button>/g),
    ].map((m) => ({
      ariaLabel: m[1] ?? "",
      visibleText: m[2] ?? "",
    }));
    expect(buttons).toHaveLength(42);

    const singleDigit = buttons.filter(({ visibleText }) => visibleText.length === 1);
    const doubleDigit = buttons.filter(({ visibleText }) => visibleText.length === 2);
    expect(singleDigit.length).toBeGreaterThanOrEqual(9);
    expect(doubleDigit.length).toBeGreaterThanOrEqual(22);

    for (const { ariaLabel, visibleText } of buttons) {
      expect(ariaLabel.startsWith(`${visibleText} `)).toBe(true);
      expect(ariaLabel).not.toMatch(/^0\d/);
      expect(ariaLabel).toMatch(/\d{4}/);
    }

    const dec1 = buttons.find(({ ariaLabel, visibleText }) => visibleText === "1" && ariaLabel.includes("декабря"));
    expect(dec1?.ariaLabel).toMatch(/^1 декабря 2026/);
  });
});

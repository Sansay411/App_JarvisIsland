import { describe, expect, it } from "vitest";
import { deckDirection, middleTruncate, parentTopDeck, resolveSwipeDeck } from "./motion";

describe("deckDirection", () => {
  it("follows tab order", () => {
    expect(deckDirection("nook", "tray")).toBe(1);
    expect(deckDirection("sound", "nook")).toBe(-1);
    expect(deckDirection("tray", "tray")).toBe(0);
  });
});

describe("resolveSwipeDeck", () => {
  it("moves between the two tabs", () => {
    expect(resolveSwipeDeck("nook", "nook", 40)).toBe("tray");
    expect(resolveSwipeDeck("tray", "tray", -40)).toBe("nook");
    expect(resolveSwipeDeck("tray", "tray", 40)).toBeNull();
  });

  it("resolves sound swipes relative to the last top-level tab", () => {
    expect(parentTopDeck("sound", "tray")).toBe("tray");
    expect(resolveSwipeDeck("sound", "tray", -40)).toBe("nook");
    expect(resolveSwipeDeck("sound", "nook", 40)).toBe("tray");
    expect(resolveSwipeDeck("sound", "nook", -40)).toBeNull();
  });
});

describe("middleTruncate", () => {
  it("cuts the middle", () => {
    const s = middleTruncate("Bartender Materials", 16);
    expect(s).toBe("Barten…aterials");
    expect(s.length).toBeLessThanOrEqual(16);
  });
  it("keeps the extension of cyrillic names", () => {
    const s = middleTruncate("Отчёт_за_ноябрь_финальный.pdf", 14);
    expect(s.endsWith(".pdf")).toBe(true);
    expect(s.length).toBeLessThanOrEqual(14);
    expect(s).toContain("…");
  });
  it("leaves short names and handles names without extension", () => {
    expect(middleTruncate("a.txt", 16)).toBe("a.txt");
    expect(middleTruncate("README", 4).length).toBeLessThanOrEqual(4);
  });
});

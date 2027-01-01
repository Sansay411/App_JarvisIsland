import { describe, expect, it } from "vitest";
import {
  type DimsContext,
  dimsFor,
  NOTCH_WINGS,
  type NotchGeometry,
  notchLayout,
  roomFor,
  shapeRect,
  shellReady,
} from "./geometry";

const ctx: DimsContext = { hasMedia: false, hasActivity: false, jobRows: 0, lip: false, confirm: false };
const notch: NotchGeometry = { has_notch: true, notch_width: 200, notch_height: 32, menu_bar_height: 32 };

describe("notch geometry", () => {
  it("reveals expanded content only when both shell dimensions are near their targets", () => {
    const { w, h } = dimsFor("peek", ctx);
    expect(shellReady(w - 30, h, w, h)).toBe(false);
    expect(shellReady(w, h - 20, w, h)).toBe(false);
    expect(shellReady(w + 30, h, w, h)).toBe(false);
    expect(shellReady(w - 8, h - 4, w, h)).toBe(true);
    expect(shellReady(w, h, w, h)).toBe(true);
  });

  it("lets the content in while the shell is still growing, not while it shrinks", () => {
    const { w, h } = dimsFor("peek", ctx);
    expect(roomFor(w * 0.5, h * 0.7, w, h)).toBe(false);
    expect(roomFor(w * 0.9, h * 0.4, w, h)).toBe(false);
    expect(roomFor(w * 0.9, h * 0.6, w, h)).toBe(true);
    expect(roomFor(w, h + 60, w, h)).toBe(false);
    expect(roomFor(w + 80, h, w, h)).toBe(false);
  });

  it("preserves Windows and missing-geometry dimensions", () => {
    expect(dimsFor("compact", ctx)).toEqual({ w: 174, h: 36 });
    expect(dimsFor("peek", ctx)).toEqual({ w: 640, h: 300 });
    // Switching tabs moves nothing while the board has its two rows.
    expect(dimsFor("peek", { ...ctx, peekDeck: "tray" })).toEqual(
      dimsFor("peek", { ...ctx, peekDeck: "nook", boardRows: 2 }),
    );
    expect(dimsFor("peek", { ...ctx, peekDeck: "nook", boardRows: 3 }).h).toBe(402);
    // Hidden widgets leave the tabs and the chat line.
    expect(dimsFor("peek", { ...ctx, peekDeck: "nook", boardRows: 0 }).h).toBe(98);
    // Arranged, even the tallest board ends inside the island's window.
    expect(dimsFor("peek", { ...ctx, peekDeck: "nook", boardRows: 2, boardEditing: true }).h).toBe(442);
    expect(dimsFor("peek", { ...ctx, peekDeck: "nook", boardRows: 4, boardEditing: true }).h).toBe(612);
    expect(dimsFor("compact", { ...ctx, notch: null })).toEqual(dimsFor("compact", ctx));
  });

  it("reserves the notch exclusion and wings in every compact state", () => {
    for (const state of [{}, { hasMedia: true }, { thinking: true }, { lip: true }]) {
      const dims = dimsFor("compact", { ...ctx, ...state, notch });
      expect(dims).toEqual({ w: 200 + NOTCH_WINGS, h: 32 });
      expect(shapeRect(dims)).toEqual({ x: (760 - dims.w) / 2, y: 0, width: dims.w, height: 32 });
    }
    expect(dimsFor("compact", { ...ctx, thinking: true, notch: { ...notch, notch_width: 100 } }).w).toBe(332);
  });

  it("adds a black notch header above expanded content", () => {
    for (const mode of [
      "peek",
      "workspace",
      "voice",
      "drop",
      "files",
      "clips",
      "weather",
      "notice",
      "event",
    ] as const) {
      const base = dimsFor(mode, ctx);
      const expanded = dimsFor(mode, { ...ctx, notch });
      expect(expanded.h).toBe(base.h + 32);
      expect(expanded.w).toBeGreaterThanOrEqual(200 + NOTCH_WINGS);
    }
  });

  it("keeps one deck width; strip rows only make it taller", () => {
    const nook = dimsFor("peek", ctx);
    for (const peekDeck of ["tray", "sound"] as const) expect(dimsFor("peek", { ...ctx, peekDeck }).w).toBe(nook.w);
    expect(dimsFor("peek", { ...ctx, clockRows: 2 }).h).toBe(nook.h + 56);
    // A block about to start widens the compact island like any activity.
    expect(dimsFor("compact", { ...ctx, hasActivity: true }).w).toBe(228);
  });

  it("grows with the conversation up to a limit", () => {
    expect(dimsFor("peek", { ...ctx, askH: 120 }).h).toBe(36 + 120 + 54);
    expect(dimsFor("peek", { ...ctx, askH: 4000 }).h).toBeLessThanOrEqual(490);
    expect(dimsFor("peek", { ...ctx, askH: 0 }).h).toBe(36 + 64 + 54);
  });

  it("uses menu-bar height only for notchless macOS compact mode", () => {
    const mac = { ...notch, has_notch: false, notch_width: 0, notch_height: 0, menu_bar_height: 24 };
    expect(dimsFor("compact", { ...ctx, notch: mac })).toEqual({ w: 174, h: 24 });
    expect(dimsFor("peek", { ...ctx, notch: mac })).toEqual(dimsFor("peek", ctx));
  });

  it("ignores invalid or empty geometry", () => {
    for (const geometry of [
      undefined,
      null,
      { ...notch, notch_width: NaN },
      { ...notch, notch_height: -1 },
      { ...notch, notch_width: 0, notch_height: 0, menu_bar_height: 0 },
    ]) {
      expect(notchLayout(geometry).hasNotch).toBe(false);
      expect(dimsFor("compact", { ...ctx, notch: geometry })).toEqual({ w: 174, h: 36 });
    }
  });

  it("grows the voice view when an area chip is attached", () => {
    const plain = dimsFor("voice", ctx);
    const withArea = dimsFor("voice", { ...ctx, voiceArea: true });
    expect(withArea.w).toBe(plain.w);
    expect(withArea.h).toBeGreaterThan(plain.h);
  });
});

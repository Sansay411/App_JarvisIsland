import { describe, expect, it } from "vitest";
import { inkOf } from "./Companion";
import { toneColors } from "./OverlayApp";
import type { OverlayTone } from "./types";

const TONES: Array<OverlayTone | undefined> = ["ok", "warn", "danger", "amber", undefined];

describe("overlay status color tokens", () => {
  it("uses CSS custom properties for toneColors with zero hardcoded hex literals", () => {
    for (const tone of TONES) {
      const c = toneColors(tone);
      expect(c.ink).toMatch(/^var\(--[a-z0-9-]+\)$/);
      expect(c.hi).toMatch(/^var\(--[a-z0-9-]+\)$/);
      expect(c.glow).toMatch(/^var\(--[a-z0-9-]+\)$/);
    }
    expect(toneColors("ok")).toEqual({ ink: "var(--ok)", hi: "var(--ok-hi)", glow: "var(--ok-glow)" });
    expect(toneColors("warn")).toEqual({ ink: "var(--warn)", hi: "var(--warn-hi)", glow: "var(--warn-glow)" });
    expect(toneColors("danger")).toEqual({ ink: "var(--danger)", hi: "var(--danger-hi)", glow: "var(--danger-glow)" });
    expect(toneColors("amber")).toEqual({ ink: "var(--amber)", hi: "var(--amber-hi)", glow: "var(--amber-glow)" });
  });

  it("uses CSS custom properties for Companion inkOf with zero hardcoded hex literals", () => {
    for (const tone of TONES) {
      expect(inkOf(tone)).toMatch(/^var\(--[a-z0-9-]+\)$/);
    }
    expect(inkOf("ok")).toBe("var(--ok)");
    expect(inkOf("warn")).toBe("var(--warn)");
    expect(inkOf("danger")).toBe("var(--danger)");
    expect(inkOf(undefined)).toBe("var(--amber)");
  });
});

import { describe, expect, it } from "vitest";
import { DEFAULT_SKIN, normalizeSkin, SKINS, skinCssVars, skinMeta } from "./types";

describe("skins", () => {
  it("defaults to the octopus and exposes every skin with Russian labels", () => {
    expect(DEFAULT_SKIN).toBe("octopus");
    expect(SKINS.map((s) => [s.id, s.label])).toEqual([
      ["octopus", "Осьминог"],
      ["fox", "Лис"],
      ["whale", "Кит"],
      ["mushroom", "Гриб"],
      ["cactus", "Кактус"],
      ["moon", "Месяц"],
      ["amber", "Янтарь"],
      ["pixel", "Изумруд"],
      ["mercury", "Ртуть"],
    ]);
    expect(SKINS.every((s) => s.desc.trim().length > 0)).toBe(true);
  });

  it("normalizes unknown, empty or missing skin ids to the default", () => {
    expect(normalizeSkin(undefined)).toBe("octopus");
    expect(normalizeSkin(null)).toBe("octopus");
    expect(normalizeSkin("")).toBe("octopus");
    expect(normalizeSkin("neon-purple")).toBe("octopus");
    // Looks that were removed fall back to the default.
    expect(normalizeSkin("orb")).toBe("octopus");
    expect(normalizeSkin("ice")).toBe("octopus");
    expect(normalizeSkin("minimal")).toBe("octopus");
    expect(normalizeSkin("sky")).toBe("octopus");
    expect(normalizeSkin("plasma")).toBe("octopus");
    for (const s of SKINS) {
      expect(normalizeSkin(s.id)).toBe(s.id);
    }
  });

  it("produces matching CSS variables and keeps the classic amber", () => {
    const amberVars = skinCssVars("amber") as Record<string, string>;
    expect(amberVars["--skin-accent"]).toBe("#ffc700");
    expect(amberVars["--skin-rgb"]).toBe("255, 199, 0");

    for (const s of SKINS) {
      const vars = skinCssVars(s.id) as Record<string, string>;
      const meta = skinMeta(s.id);
      expect(vars["--skin-accent"]).toBe(meta.accent);
      expect(vars["--skin-accent-hi"]).toBe(meta.accentHi);
      expect(vars["--skin-accent-lo"]).toBe(meta.accentLo);
      expect(vars["--skin-glow"]).toBe(meta.glow);
      expect(vars["--skin-rgb"]).toBe(meta.rgb);
    }
  });
});

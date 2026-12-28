import { describe, expect, it } from "vitest";
import { filterNavGroups, NAV_GROUPS, SECTIONS } from "./settingsNav";

describe("settingsNav", () => {
  it("groups all 12 sections into the 4 labeled categories", () => {
    const groups = filterNavGroups("");
    expect(groups.map((g) => g.id)).toEqual(["core", "automation", "integrations", "data"]);
    expect(groups.map((g) => g.label)).toEqual(["Основы", "Автоматизация", "Интеграции", "Данные"]);
    const total = groups.reduce((acc, g) => acc + g.sections.length, 0);
    expect(total).toBe(SECTIONS.length);
    expect(NAV_GROUPS).toHaveLength(4);
  });

  it("places Autopilot and unified Routines & Skills under Automation", () => {
    const groups = filterNavGroups("");
    const automation = groups.find((g) => g.id === "automation");
    expect(automation?.sections.map((s) => s.id)).toEqual(["behaviour", "skills"]);
  });

  it("filters sections by label, hint, and keywords", () => {
    const byLabel = filterNavGroups("Приватность");
    expect(byLabel).toHaveLength(1);
    expect(byLabel[0]?.sections.map((s) => s.id)).toEqual(["privacy"]);

    const byHint = filterNavGroups("сочетания клавиш");
    expect(byHint).toHaveLength(1);
    expect(byHint[0]?.sections.map((s) => s.id)).toEqual(["general"]);

    const byKeyword = filterNavGroups("микрофон");
    expect(byKeyword).toHaveLength(1);
    expect(byKeyword[0]?.sections.map((s) => s.id)).toEqual(["voice"]);
  });

  it("returns an empty array when nothing matches", () => {
    expect(filterNavGroups("несуществующий-раздел-xyz")).toEqual([]);
  });
});

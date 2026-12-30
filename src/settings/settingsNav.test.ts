import { describe, expect, it } from "vitest";
import { PAGES, pageOf, SECTIONS, sectionById } from "./settingsNav";
import { filterSections, SECTION_IDS } from "./settingsNavigation";

describe("settings pages", () => {
  it("puts every section on exactly one page, so old links keep working", () => {
    const placed = PAGES.flatMap((p) => p.sections);
    expect([...placed].sort()).toEqual([...SECTION_IDS].sort());
    expect(SECTIONS.map((s) => s.id).sort()).toEqual([...SECTION_IDS].sort());
    for (const id of SECTION_IDS) {
      expect(pageOf(id).sections).toContain(id);
      expect(sectionById(id).id).toBe(id);
    }
  });

  it("stays short", () => {
    expect(PAGES.length).toBeLessThanOrEqual(7);
  });

  it("finds sections by what people call them", () => {
    const find = (q: string) => filterSections(SECTIONS, q).map((s) => s.id);
    expect(find("микрофон")).toEqual(["voice"]);
    expect(find("горячие клавиши")).toEqual(["general"]);
    expect(find("автопилот")).toEqual(["behaviour"]);
    expect(find("буфер обмена")).toEqual(["privacy"]);
    expect(find("облик")).toEqual(["persona"]);
    expect(find("второй курсор")).toEqual(["behaviour"]);
    expect(find("нет такого раздела")).toEqual([]);
  });
});

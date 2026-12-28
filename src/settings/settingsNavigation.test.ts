import { describe, expect, it } from "vitest";
import {
  filterSections,
  parseSectionParam,
  resolveInitialSection,
  SECTION_IDS,
  type Section,
} from "./settingsNavigation";

const TEST_SECTIONS: Array<{ id: Section; label: string; hint: string }> = [
  { id: "model", label: "Режим работы", hint: "Где работает модель и куда отправляется речь." },
  { id: "voice", label: "Голос", hint: "Как Джарвис говорит и как слышит." },
  { id: "general", label: "Основное", hint: "Запуск, обновления и сочетания клавиш." },
  { id: "persona", label: "Характер", hint: "Облик, обращение и манера разговора." },
  { id: "behaviour", label: "Самостоятельность", hint: "Что Джарвис делает сам и для чего спрашивает разрешение." },
  { id: "mentor", label: "Наставник", hint: "Короткие видео по минутам, а польза — в награду." },
  { id: "calendar", label: "Календарь", hint: "Планировщик и синхронизация с Google Календарём." },
  { id: "telegram", label: "Telegram", hint: "Свой бот: план утром, итог вечером, Джарвис с телефона." },
  { id: "privacy", label: "Приватность", hint: "Что можно видеть и что хранить на этом компьютере." },
  { id: "memory", label: "Память", hint: "Что Джарвис помнит о вас. Любую запись можно стереть." },
  { id: "skills", label: "Навыки", hint: "Пошаговые инструкции, которым Джарвис научился или которые вы сохранили." },
  { id: "mcp", label: "Подключения", hint: "Инструменты других программ по протоколу MCP." },
];

describe("settingsNavigation", () => {
  it("validates all known section IDs and rejects unknown values", () => {
    for (const id of SECTION_IDS) {
      expect(parseSectionParam(id)).toBe(id);
      expect(parseSectionParam(`  ${id.toUpperCase()}  `)).toBe(id);
    }
    expect(parseSectionParam("unknown")).toBeNull();
    expect(parseSectionParam("")).toBeNull();
    expect(parseSectionParam("   ")).toBeNull();
    expect(parseSectionParam(null)).toBeNull();
    expect(parseSectionParam(undefined)).toBeNull();
  });

  it("resolves initial section from query string with fallback", () => {
    expect(resolveInitialSection("?section=voice")).toBe("voice");
    expect(resolveInitialSection("?foo=1&section=calendar")).toBe("calendar");
    expect(resolveInitialSection("?section=VOICE")).toBe("voice");
    expect(resolveInitialSection("?section=not-a-section")).toBe("model");
    expect(resolveInitialSection("?section=not-a-section", "privacy")).toBe("privacy");
    expect(resolveInitialSection("")).toBe("model");
    expect(resolveInitialSection("?scene=settings-voice", "voice")).toBe("voice");
  });

  it("returns all sections for empty or whitespace queries", () => {
    expect(filterSections(TEST_SECTIONS, "")).toHaveLength(12);
    expect(filterSections(TEST_SECTIONS, "   ")).toHaveLength(12);
  });

  it("matches Russian labels, hints, and ё/е variants case-insensitively", () => {
    expect(filterSections(TEST_SECTIONS, "голос").map((s) => s.id)).toEqual(["voice"]);
    expect(filterSections(TEST_SECTIONS, "КАЛЕНДАРЕМ").map((s) => s.id)).toEqual(["calendar"]);
    expect(filterSections(TEST_SECTIONS, "микрофон").map((s) => s.id)).toEqual(["voice"]);
    expect(filterSections(TEST_SECTIONS, "сочетания клавиш").map((s) => s.id)).toEqual(["general"]);
  });

  it("matches English section IDs and keywords case-insensitively", () => {
    expect(filterSections(TEST_SECTIONS, "MCP").map((s) => s.id)).toEqual(["mcp"]);
    expect(filterSections(TEST_SECTIONS, "ollama").map((s) => s.id)).toEqual(["model"]);
    expect(filterSections(TEST_SECTIONS, "google").map((s) => s.id)).toEqual(["calendar"]);
    expect(filterSections(TEST_SECTIONS, "hotkey").map((s) => s.id)).toEqual(["general"]);
    expect(filterSections(TEST_SECTIONS, "home assistant").map((s) => s.id)).toEqual(["mcp"]);
  });

  it("returns an empty list when no sections match", () => {
    expect(filterSections(TEST_SECTIONS, "nonexistent-xyz-123")).toEqual([]);
  });
});

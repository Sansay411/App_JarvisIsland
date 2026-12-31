import { describe, expect, it } from "vitest";
import { dayTitle, stepDay } from "./dayTitle";

const now = new Date(2026, 10, 23, 12, 0);

describe("days on the island", () => {
  it("names near days and stops where the island's calendar ends", () => {
    expect(dayTitle("2026-11-23", now)).toEqual({ name: "Сегодня", date: "23 ноября" });
    expect(dayTitle("2026-11-24", now).name).toBe("Завтра");
    expect(dayTitle("2026-11-27", now).name).toBe("Пятница");
    expect(stepDay("2026-11-23", 1, now)).toBe("2026-11-24");
    expect(stepDay("2026-11-16", -1, now)).toBe("2026-11-16");
  });
});

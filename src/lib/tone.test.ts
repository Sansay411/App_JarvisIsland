import { describe, expect, it } from "vitest";
import { taskStatusLabel, tone } from "./tone";

describe("tone", () => {
  it("returns formal Russian text when vy is true", () => {
    expect(tone(true, "вы говорите", "ты говоришь")).toBe("вы говорите");
    expect(tone(true, "вашего", "твоего")).toBe("вашего");
  });

  it("returns informal Russian text when vy is false", () => {
    expect(tone(false, "вы говорите", "ты говоришь")).toBe("ты говоришь");
    expect(tone(false, "вашего", "твоего")).toBe("твоего");
  });
});

describe("taskStatusLabel", () => {
  it("maps known task statuses to localized Russian labels", () => {
    expect(taskStatusLabel("completed")).toBe("Выполнено");
    expect(taskStatusLabel("failed")).toBe("Ошибка");
    expect(taskStatusLabel("running")).toBe("Выполняется");
    expect(taskStatusLabel("cancelled")).toBe("Остановлено");
  });

  it("falls back cleanly for unknown statuses", () => {
    expect(taskStatusLabel("queued")).toBe("Статус задачи");
    expect(taskStatusLabel("")).toBe("Статус задачи");
  });
});

import { expect, test } from "vitest";
import { clock, doingLine } from "./ControlFrame";

test("the pill says what is being done, about him and not from him", () => {
  expect(doingLine("Экспорт PDF", false)).toBe("Экспорт PDF");
  expect(doingLine("Прокрутка", false)).toBe("Прокручивает");
  expect(doingLine("Печатаю", true)).toBe("Печатает");
  expect(doingLine(null, true)).toBe("Печатает");
  expect(doingLine("Ctrl+S", true)).toBe("Нажимает Ctrl+S");
  expect(doingLine("  ", false)).toBe("Работает");
  expect(doingLine("Вставляю", true)).toBe("Вставляет");
  expect(doingLine("Открываю", false)).toBe("Открывает");
  expect(doingLine("Ищу «Сохранить»", false)).toBe("Ищет «Сохранить»");
});

test("time at the controls", () => {
  expect(clock(0)).toBe("0:00");
  expect(clock(64)).toBe("1:04");
  expect(clock(725)).toBe("12:05");
});

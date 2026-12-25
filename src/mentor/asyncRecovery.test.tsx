import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { UseAsyncDataResult } from "../lib/useAsyncData";

const useAsyncDataMock = vi.fn<() => UseAsyncDataResult<unknown>>();

vi.mock("../lib/useAsyncData", () => ({
  useAsyncData: () => useAsyncDataMock(),
}));

import { Feed } from "./Feed";
import { Workout } from "./Body";
import { StepScreen } from "./ResetApp";
import { Game, GamePicker } from "./Games";

describe("Reset activities async error recovery", () => {
  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders AsyncErrorBanner with retry in Feed when mentor_feed fails", () => {
    useAsyncDataMock.mockReturnValue({
      status: "error",
      error: "Служба карточек недоступна",
      retry: vi.fn(),
      setData: vi.fn(),
    });
    const html = renderToStaticMarkup(<Feed onDone={vi.fn()} />);
    expect(html).toContain('role="alert"');
    expect(html).toContain("Не удалось загрузить ленту");
    expect(html).toContain("Служба карточек недоступна");
    expect(html).toContain("Повторить");
    expect(html).not.toContain("Собираю ленту");
  });

  it("renders AsyncErrorBanner with retry in Workout when mentor_workout fails", () => {
    useAsyncDataMock.mockReturnValue({
      status: "error",
      error: "Ошибка чтения упражнений",
      retry: vi.fn(),
      setData: vi.fn(),
    });
    const html = renderToStaticMarkup(<Workout onDone={vi.fn()} />);
    expect(html).toContain('role="alert"');
    expect(html).toContain("Не удалось загрузить разминку");
    expect(html).toContain("Ошибка чтения упражнений");
    expect(html).toContain("Повторить");
    expect(html).not.toContain("Готовлю разминку");
  });

  it("renders AsyncErrorBanner with retry in StepScreen when mentor_steps fails while keeping custom input", () => {
    useAsyncDataMock.mockReturnValue({
      status: "error",
      error: "Не удалось прочитать задачи",
      retry: vi.fn(),
      setData: vi.fn(),
    });
    const html = renderToStaticMarkup(<StepScreen onStarted={vi.fn()} />);
    expect(html).toContain('role="alert"');
    expect(html).toContain("Не удалось загрузить шаги");
    expect(html).toContain("Не удалось прочитать задачи");
    expect(html).toContain("Повторить");
    expect(html).toContain("Или своё: над чем поработать");
  });

  it("keeps GamePicker and Game playable even when high score metadata fails", () => {
    const pickerHtml = renderToStaticMarkup(<GamePicker onPick={vi.fn()} />);
    expect(pickerHtml).toContain("Шахматы");
    expect(pickerHtml).toContain("Спринт счёта");

    const gameHtml = renderToStaticMarkup(<Game game="sprint" onDone={vi.fn()} />);
    expect(gameHtml).toContain("рекорд 0");
    expect(gameHtml).toContain("Ответ и Enter");
  });
});

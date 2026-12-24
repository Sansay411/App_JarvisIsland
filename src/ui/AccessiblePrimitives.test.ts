import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { AccessibleBoardGrid, nextGridIndex } from "./AccessibleBoardGrid";
import { AccessibleChartFigure } from "./AccessibleChartFigure";

describe("nextGridIndex", () => {
  it("moves across rows and columns and clamps at board edges", () => {
    expect(nextGridIndex(0, 4, 4, "ArrowRight")).toBe(1);
    expect(nextGridIndex(0, 4, 4, "ArrowDown")).toBe(4);
    expect(nextGridIndex(0, 4, 4, "ArrowLeft")).toBe(0);
    expect(nextGridIndex(0, 4, 4, "ArrowUp")).toBe(0);
    expect(nextGridIndex(15, 4, 4, "ArrowRight")).toBe(15);
    expect(nextGridIndex(15, 4, 4, "ArrowDown")).toBe(15);
    expect(nextGridIndex(5, 4, 4, "ArrowUp")).toBe(1);
    expect(nextGridIndex(5, 4, 4, "ArrowLeft")).toBe(4);
  });

  it("supports Home, End, Ctrl+Home, and Ctrl+End", () => {
    expect(nextGridIndex(6, 4, 4, "Home", false)).toBe(4);
    expect(nextGridIndex(6, 4, 4, "End", false)).toBe(7);
    expect(nextGridIndex(6, 4, 4, "Home", true)).toBe(0);
    expect(nextGridIndex(6, 4, 4, "End", true)).toBe(15);
    expect(nextGridIndex(6, 4, 4, "Enter", false)).toBeNull();
  });
});

describe("AccessibleBoardGrid", () => {
  it("renders role=grid -> role=row -> role=gridcell with roving tabIndex", () => {
    const html = renderToStaticMarkup(
      createElement(AccessibleBoardGrid, {
        rows: 2,
        cols: 3,
        ariaLabel: "Тестовая доска",
        activeIndex: 4,
        renderCell: (cell) =>
          createElement(
            "button",
            {
              key: cell.index,
              type: "button",
              role: cell.role,
              tabIndex: cell.tabIndex,
              "aria-label": `Клетка ${cell.row + 1}-${cell.col + 1}`,
            },
            String(cell.index),
          ),
      }),
    );

    expect(html).toContain('role="grid"');
    expect(html).toContain('aria-label="Тестовая доска"');
    expect(html.match(/role="row"/g)?.length).toBe(2);
    expect(html.match(/role="gridcell"/g)?.length).toBe(6);
    expect(html.match(/tabindex="0"/g)?.length).toBe(1);
    expect(html.match(/tabindex="-1"/g)?.length).toBe(5);
  });
});

describe("AccessibleChartFigure", () => {
  it("renders figure, figcaption, aria-hidden visual wrapper, and sr-only table", () => {
    const html = renderToStaticMarkup(
      createElement(AccessibleChartFigure, {
        className: "jcard-chart",
        caption: "Выручка",
        data: {
          kind: "table",
          caption: "Выручка",
          headers: ["Квартал", "Сумма"],
          rows: [
            ["Q1", "42"],
            ["Q2", "58"],
          ],
        },
        children: createElement("svg", { viewBox: "0 0 10 10" }),
      }),
    );

    expect(html).toContain("<figure");
    expect(html).toContain("<figcaption");
    expect(html).toContain('aria-hidden="true"');
    expect(html).toContain('<table class="sr-only">');
    expect(html).toContain("Q1");
    expect(html).toContain("58");
  });

  it("renders sr-only ordered list for flow diagrams", () => {
    const html = renderToStaticMarkup(
      createElement(AccessibleChartFigure, {
        className: "jcard-flow",
        caption: "Схема процесса",
        data: {
          kind: "list",
          label: "Этапы",
          items: ["Узел: Клиент", "Переход: Клиент → Сервер"],
        },
        children: createElement("svg", { viewBox: "0 0 10 10" }),
      }),
    );

    expect(html).toContain("<figure");
    expect(html).toContain('<ol aria-label="Этапы">');
    expect(html).toContain("Переход: Клиент → Сервер");
  });
});

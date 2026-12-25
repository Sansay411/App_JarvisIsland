import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import mainSrc from "../main.tsx?raw";
import { defaultVariantForWindow, WindowErrorBoundary } from "./WindowErrorBoundary";

describe("WindowErrorBoundary", () => {
  it("maps compact and standard default variants to window kinds", () => {
    expect(defaultVariantForWindow("island")).toBe("compact");
    expect(defaultVariantForWindow("overlay")).toBe("compact");
    expect(defaultVariantForWindow("areapick")).toBe("compact");
    expect(defaultVariantForWindow("reset")).toBe("standard");
    expect(defaultVariantForWindow("planner")).toBe("standard");
    expect(defaultVariantForWindow("welcome")).toBe("standard");
    expect(defaultVariantForWindow("settings")).toBe("standard");
  });

  it("catches render errors, renders standard fallback, and recovers on reload", () => {
    const onReload = vi.fn();
    const onClose = vi.fn();
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});

    const boundary = new WindowErrorBoundary({
      windowLabel: "settings",
      variant: "standard",
      onReload,
      onClose,
      children: <div>ok</div>,
    });

    const boom = new Error("render boom");
    const derived = WindowErrorBoundary.getDerivedStateFromError(boom);
    expect(derived).toEqual({ hasError: true, error: boom });

    boundary.state = derived;
    boundary.componentDidCatch(boom, { componentStack: "\n at BrokenChild" });
    expect(consoleSpy).toHaveBeenCalledWith("[WindowErrorBoundary:settings]", boom, "\n at BrokenChild");

    const fallback = boundary.render();
    const html = renderToStaticMarkup(<>{fallback}</>);
    expect(html).toContain('role="alert"');
    expect(html).toContain("Что-то пошло не так");
    expect(html).toContain("Перезагрузить");
    expect(html).toContain("Закрыть");
    expect(html).not.toContain("render boom");

    const setStateSpy = vi.spyOn(boundary, "setState").mockImplementation((next) => {
      if (typeof next === "object" && next !== null) {
        boundary.state = { ...boundary.state, ...next };
      }
    });
    boundary.handleReload();
    expect(onReload).toHaveBeenCalledTimes(1);
    expect(setStateSpy).toHaveBeenCalledWith({ hasError: false, error: null });
    expect(boundary.state.hasError).toBe(false);

    boundary.handleClose();
    expect(onClose).toHaveBeenCalledTimes(1);

    consoleSpy.mockRestore();
  });

  it("renders compact fallback for island/overlay/areapick windows", () => {
    const boundary = new WindowErrorBoundary({
      windowLabel: "island",
      variant: "compact",
      children: <div>ok</div>,
    });
    boundary.state = WindowErrorBoundary.getDerivedStateFromError(new Error("crash"));

    const html = renderToStaticMarkup(<>{boundary.render()}</>);
    expect(html).toContain("win-err-compact");
    expect(html).toContain("Ошибка отображения");
    expect(html).toContain("Обновить");
    expect(html).toContain("data-overlay-interactive");
  });

  it("wraps all seven windows in src/main.tsx", () => {
    const expected: Array<[string, string]> = [
      ["areapick", "compact"],
      ["overlay", "compact"],
      ["reset", "standard"],
      ["planner", "standard"],
      ["welcome", "standard"],
      ["settings", "standard"],
      ["island", "compact"],
    ];
    for (const [label, variant] of expected) {
      expect(mainSrc).toContain(`<WindowErrorBoundary windowLabel="${label}" variant="${variant}">`);
    }
  });
});

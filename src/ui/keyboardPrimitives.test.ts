import { describe, expect, it, vi } from "vitest";
import { handleKeyboardActivate, isNestedInteractiveTarget } from "./useKeyboardActivate";
import { stepSliderValue } from "./useRangeSlider";

function makeTarget(matchedElement: unknown = null) {
  return {
    closest: () => matchedElement,
  } as unknown as EventTarget;
}

describe("useKeyboardActivate helpers", () => {
  it("activates on Enter and Space and calls preventDefault", () => {
    const container = makeTarget();
    const onActivate = vi.fn();

    const enterPrevent = vi.fn();
    expect(
      handleKeyboardActivate(
        { key: "Enter", target: container, currentTarget: container, preventDefault: enterPrevent },
        onActivate,
      ),
    ).toBe(true);
    expect(enterPrevent).toHaveBeenCalledTimes(1);
    expect(onActivate).toHaveBeenCalledTimes(1);

    const spacePrevent = vi.fn();
    expect(
      handleKeyboardActivate(
        { key: " ", target: container, currentTarget: container, preventDefault: spacePrevent },
        onActivate,
      ),
    ).toBe(true);
    expect(spacePrevent).toHaveBeenCalledTimes(1);
    expect(onActivate).toHaveBeenCalledTimes(2);
  });

  it("supports Shift+Enter secondary activation", () => {
    const container = makeTarget();
    const onActivate = vi.fn();
    const onShiftEnter = vi.fn();
    const preventDefault = vi.fn();

    expect(
      handleKeyboardActivate(
        { key: "Enter", shiftKey: true, target: container, currentTarget: container, preventDefault },
        onActivate,
        { onShiftEnter },
      ),
    ).toBe(true);
    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(onShiftEnter).toHaveBeenCalledTimes(1);
    expect(onActivate).not.toHaveBeenCalled();
  });

  it("ignores bubbled key events from nested interactive descendants", () => {
    const container = makeTarget();
    const nestedButton = makeTarget();
    const nestedIcon = makeTarget(nestedButton);
    const onActivate = vi.fn();
    const preventDefault = vi.fn();

    expect(isNestedInteractiveTarget(nestedIcon, container)).toBe(true);
    expect(isNestedInteractiveTarget(container, container)).toBe(false);

    expect(
      handleKeyboardActivate(
        { key: "Enter", target: nestedIcon, currentTarget: container, preventDefault },
        onActivate,
      ),
    ).toBe(false);
    expect(onActivate).not.toHaveBeenCalled();
    expect(preventDefault).not.toHaveBeenCalled();
  });

  it("does not activate when disabled or modifier keys are pressed", () => {
    const container = makeTarget();
    const onActivate = vi.fn();
    const preventDefault = vi.fn();

    expect(
      handleKeyboardActivate(
        { key: "Enter", target: container, currentTarget: container, preventDefault },
        onActivate,
        { disabled: true },
      ),
    ).toBe(false);
    expect(
      handleKeyboardActivate(
        { key: "Enter", ctrlKey: true, target: container, currentTarget: container, preventDefault },
        onActivate,
      ),
    ).toBe(false);
    expect(
      handleKeyboardActivate(
        { key: "Escape", target: container, currentTarget: container, preventDefault },
        onActivate,
      ),
    ).toBe(false);
    expect(onActivate).not.toHaveBeenCalled();
  });
});

describe("useRangeSlider stepSliderValue", () => {
  it("handles Arrow, Shift+Arrow, PageUp/PageDown, Home, and End keys with clamping", () => {
    const opts = { min: 1, max: 60, step: 1, shiftStep: 5, largeStep: 5 };
    expect(stepSliderValue(25, "ArrowRight", opts)).toBe(26);
    expect(stepSliderValue(25, "ArrowUp", opts)).toBe(26);
    expect(stepSliderValue(25, "ArrowLeft", opts)).toBe(24);
    expect(stepSliderValue(25, "ArrowDown", opts)).toBe(24);
    expect(stepSliderValue(25, "ArrowRight", { ...opts, shiftKey: true })).toBe(30);
    expect(stepSliderValue(25, "ArrowLeft", { ...opts, shiftKey: true })).toBe(20);
    expect(stepSliderValue(25, "PageUp", opts)).toBe(30);
    expect(stepSliderValue(25, "PageDown", opts)).toBe(20);
    expect(stepSliderValue(25, "Home", opts)).toBe(1);
    expect(stepSliderValue(25, "End", opts)).toBe(60);

    // Clamps to bounds
    expect(stepSliderValue(1, "ArrowDown", opts)).toBe(1);
    expect(stepSliderValue(60, "PageUp", opts)).toBe(60);
  });

  it("returns null for non-slider keys or when disabled", () => {
    expect(stepSliderValue(25, "Enter", { min: 1, max: 60 })).toBeNull();
    expect(stepSliderValue(25, "ArrowRight", { min: 1, max: 60, disabled: true })).toBeNull();
  });
});

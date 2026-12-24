import { describe, expect, it } from "vitest";
import { nextRovingIndex } from "./useRovingTabIndex";
import { nextComboboxIndex } from "./Combobox";

describe("nextRovingIndex", () => {
  it("moves horizontally with wrapping by default", () => {
    expect(nextRovingIndex(0, 7, "ArrowRight", "horizontal")).toBe(1);
    expect(nextRovingIndex(6, 7, "ArrowRight", "horizontal")).toBe(0);
    expect(nextRovingIndex(0, 7, "ArrowLeft", "horizontal")).toBe(6);
    expect(nextRovingIndex(3, 7, "ArrowLeft", "horizontal")).toBe(2);
    expect(nextRovingIndex(3, 7, "Home", "horizontal")).toBe(0);
    expect(nextRovingIndex(3, 7, "End", "horizontal")).toBe(6);
    expect(nextRovingIndex(3, 7, "ArrowDown", "horizontal")).toBeNull();
    expect(nextRovingIndex(3, 7, "ArrowUp", "horizontal")).toBeNull();
  });

  it("supports both axes for radiogroups", () => {
    expect(nextRovingIndex(0, 4, "ArrowRight", "both")).toBe(1);
    expect(nextRovingIndex(0, 4, "ArrowDown", "both")).toBe(1);
    expect(nextRovingIndex(0, 4, "ArrowLeft", "both")).toBe(3);
    expect(nextRovingIndex(0, 4, "ArrowUp", "both")).toBe(3);
    expect(nextRovingIndex(2, 4, "Home", "both")).toBe(0);
    expect(nextRovingIndex(2, 4, "End", "both")).toBe(3);
  });

  it("clamps when loop is false and handles empty or out-of-range indices", () => {
    expect(nextRovingIndex(0, 3, "ArrowLeft", "horizontal", false)).toBe(0);
    expect(nextRovingIndex(2, 3, "ArrowRight", "horizontal", false)).toBe(2);
    expect(nextRovingIndex(-1, 3, "ArrowRight", "both")).toBe(1);
    expect(nextRovingIndex(0, 0, "ArrowRight", "horizontal")).toBeNull();
    expect(nextRovingIndex(1, 3, "Enter", "both")).toBeNull();
  });
});

describe("nextComboboxIndex", () => {
  it("steps through options with ArrowDown and ArrowUp", () => {
    expect(nextComboboxIndex(-1, 3, "ArrowDown")).toBe(0);
    expect(nextComboboxIndex(0, 3, "ArrowDown")).toBe(1);
    expect(nextComboboxIndex(2, 3, "ArrowDown")).toBe(0);
    expect(nextComboboxIndex(-1, 3, "ArrowUp")).toBe(2);
    expect(nextComboboxIndex(0, 3, "ArrowUp")).toBe(2);
    expect(nextComboboxIndex(2, 3, "ArrowUp")).toBe(1);
    expect(nextComboboxIndex(0, 0, "ArrowDown")).toBeNull();
    expect(nextComboboxIndex(0, 3, "Home")).toBeNull();
  });
});

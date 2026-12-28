import { beforeEach, describe, expect, it } from "vitest";
import { useShortcuts } from "./shortcuts";

describe("useShortcuts store", () => {
  beforeEach(() => {
    useShortcuts.setState({ problems: [], card: false, dismissedKey: null });
  });

  it("opens the island conflict card when startup problems arrive and clears when resolved", () => {
    useShortcuts.getState().setProblems([
      {
        action: "workspace",
        label: "Чат",
        shortcut: "Ctrl+Alt+J",
        reason: "«Ctrl+Alt+J» уже занято другой программой",
      },
    ]);
    expect(useShortcuts.getState().card).toBe(true);
    expect(useShortcuts.getState().problems).toHaveLength(1);

    useShortcuts.getState().setProblems([]);
    expect(useShortcuts.getState().card).toBe(false);
    expect(useShortcuts.getState().problems).toHaveLength(0);
  });

  it("keeps the card dismissed for the same problem set until a new problem appears", () => {
    const p1 = {
      action: "clipboard",
      label: "История буфера",
      shortcut: "Ctrl+Alt+V",
      reason: "«Ctrl+Alt+V» уже занято другой программой",
    };
    useShortcuts.getState().setProblems([p1]);
    useShortcuts.getState().dismiss();
    expect(useShortcuts.getState().card).toBe(false);

    // Same problems re-emitted: stay dismissed
    useShortcuts.getState().setProblems([p1]);
    expect(useShortcuts.getState().card).toBe(false);

    // Different conflict set appears: surface the card again
    useShortcuts.getState().setProblems([
      p1,
      {
        action: "area",
        label: "Спроси про область",
        shortcut: "Ctrl+Alt+A",
        reason: "«Ctrl+Alt+A» уже занято другой программой",
      },
    ]);
    expect(useShortcuts.getState().card).toBe(true);
  });
});

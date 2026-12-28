import { describe, expect, it } from "vitest";
import {
  canonicalShortcutKey,
  captureShortcutEvent,
  DEFAULT_SHORTCUTS,
  splitKeycaps,
  validateShortcutLocal,
} from "./shortcuts";

describe("captureShortcutEvent", () => {
  it("cancels capture on Escape without modifying the shortcut", () => {
    expect(
      captureShortcutEvent({
        code: "Escape",
        key: "Escape",
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: false,
      }),
    ).toEqual({ kind: "cancel" });
  });

  it("clears the shortcut on bare Backspace or Delete", () => {
    expect(
      captureShortcutEvent({
        code: "Backspace",
        key: "Backspace",
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: false,
      }),
    ).toEqual({ kind: "clear" });

    expect(
      captureShortcutEvent({
        code: "Delete",
        key: "Delete",
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: false,
      }),
    ).toEqual({ kind: "clear" });
  });

  it("captures layout-independent modifier + key combinations", () => {
    // Russian keyboard layout presses physical KeyJ which reports key="о"
    expect(
      captureShortcutEvent({
        code: "KeyJ",
        key: "о",
        ctrlKey: true,
        altKey: true,
        shiftKey: false,
        metaKey: false,
      }),
    ).toEqual({ kind: "capture", shortcut: "Ctrl+Alt+J" });

    expect(
      captureShortcutEvent({
        code: "Space",
        key: " ",
        ctrlKey: true,
        altKey: false,
        shiftKey: true,
        metaKey: false,
      }),
    ).toEqual({ kind: "capture", shortcut: "Ctrl+Shift+Space" });

    expect(
      captureShortcutEvent({
        code: "F9",
        key: "F9",
        ctrlKey: false,
        altKey: true,
        shiftKey: false,
        metaKey: false,
      }),
    ).toEqual({ kind: "capture", shortcut: "Alt+F9" });
  });

  it("shows live held modifiers while waiting for a primary key", () => {
    expect(
      captureShortcutEvent({
        code: "ControlLeft",
        key: "Control",
        ctrlKey: true,
        altKey: true,
        shiftKey: false,
        metaKey: false,
      }),
    ).toEqual({ kind: "modifiers", modifiers: ["Ctrl", "Alt"] });
  });

  it("rejects single keys without a required modifier with a Russian hint", () => {
    const res = captureShortcutEvent({
      code: "KeyK",
      key: "k",
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      metaKey: false,
    });
    expect(res.kind).toBe("error");
    if (res.kind === "error") {
      expect(res.message).toMatch(/модификатор/i);
    }
  });

  it("rejects Windows-reserved Win combinations with a Russian hint", () => {
    const res = captureShortcutEvent(
      {
        code: "KeyV",
        key: "v",
        ctrlKey: false,
        altKey: false,
        shiftKey: false,
        metaKey: true,
      },
      { isMac: false },
    );
    expect(res.kind).toBe("error");
    if (res.kind === "error") {
      expect(res.message).toMatch(/Win/i);
    }
  });
});

describe("validateShortcutLocal", () => {
  it("accepts empty shortcuts as disabled", () => {
    expect(validateShortcutLocal("voice", "", DEFAULT_SHORTCUTS)).toEqual({
      ok: true,
      normalized: "",
      status: "empty",
      message: null,
    });
  });

  it("detects duplicates across Jarvis actions regardless of modifier order", () => {
    const res = validateShortcutLocal("voice", "Alt+Ctrl+J", DEFAULT_SHORTCUTS);
    expect(res.ok).toBe(false);
    expect(res.status).toBe("duplicate");
    expect(res.message).toContain("Чат");
  });

  it("rejects Windows-reserved Win combinations", () => {
    const res = validateShortcutLocal("clipboard", "Win+V", DEFAULT_SHORTCUTS, { isMac: false });
    expect(res.ok).toBe(false);
    expect(res.status).toBe("reserved");
  });

  it("normalizes canonical keys and splits keycaps", () => {
    expect(canonicalShortcutKey("Alt + Ctrl + J")).toBe(canonicalShortcutKey("Ctrl+Alt+J"));
    expect(splitKeycaps("Ctrl+Alt+A")).toEqual(["Ctrl", "Alt", "A"]);
  });
});

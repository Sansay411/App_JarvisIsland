// Pure shortcut capture, formatting, and validation helpers for SettingsApp
// and ShortcutRecorder. Produces strings accepted by `global-hotkey` /
// `tauri-plugin-global-shortcut` (`Ctrl+Alt+J`, `Ctrl+Shift+Space`, etc.).

import type { ShortcutAction, ShortcutProbeResult, ShortcutSettings } from "../lib/types";

export const DEFAULT_SHORTCUTS: ShortcutSettings = {
  workspace: "Ctrl+Alt+J",
  voice: "Ctrl+Alt+K",
  clipboard: "Ctrl+Alt+V",
  area: "Ctrl+Alt+A",
};

export const SHORTCUT_LABELS: Record<ShortcutAction, string> = {
  workspace: "Чат",
  voice: "Голос",
  clipboard: "История буфера",
  area: "Спроси про область",
};

export interface ShortcutKeyLike {
  code: string;
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

export type CaptureOutcome =
  | { kind: "cancel" }
  | { kind: "clear" }
  | { kind: "modifiers"; modifiers: string[] }
  | { kind: "capture"; shortcut: string }
  | { kind: "error"; message: string };

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
]);

const MODIFIER_KEYS = new Set(["Control", "Alt", "Shift", "Meta", "OS", "AltGraph"]);

const CODE_TO_KEY: Record<string, string> = {
  Space: "Space",
  Tab: "Tab",
  Enter: "Enter",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Insert: "Insert",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Backquote: "`",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Pause: "Pause",
  PrintScreen: "PrintScreen",
};

export function isModifierOnly(e: ShortcutKeyLike): boolean {
  return MODIFIER_CODES.has(e.code) || MODIFIER_KEYS.has(e.key);
}

/** Map a physical keyboard event code (layout-independent) to a global-hotkey token. */
export function primaryKeyFromEvent(e: ShortcutKeyLike): string | null {
  const { code, key } = e;
  if (/^Key([A-Z])$/.test(code)) {
    return code.slice(3);
  }
  if (/^Digit([0-9])$/.test(code)) {
    return code.slice(5);
  }
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) {
    return code;
  }
  if (code in CODE_TO_KEY) {
    return CODE_TO_KEY[code]!;
  }
  if (/^Numpad([0-9])$/.test(code)) {
    return code;
  }
  // Fallback for synthetic events without `code`
  if (!code && key) {
    if (/^[a-zA-Z0-9]$/.test(key)) return key.toUpperCase();
    if (/^F([1-9]|1[0-9]|2[0-4])$/i.test(key)) return key.toUpperCase();
    if (key === " ") return "Space";
  }
  return null;
}

export function activeModifiers(e: ShortcutKeyLike, isMac = false): string[] {
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push(isMac ? "Cmd" : "Win");
  return mods;
}

/**
 * Interpret a keydown event while the ShortcutRecorder is armed.
 * - Escape cancels without modifying the shortcut.
 * - Backspace/Delete clears the shortcut.
 * - Windows-reserved Win/Meta combinations are rejected with a Russian hint.
 * - Single keys without a modifier are rejected with a Russian hint.
 */
export function captureShortcutEvent(e: ShortcutKeyLike, opts: { isMac?: boolean } = {}): CaptureOutcome {
  const isMac = opts.isMac ?? false;

  if (e.code === "Escape" || e.key === "Escape") {
    return { kind: "cancel" };
  }

  if (
    !e.ctrlKey &&
    !e.altKey &&
    !e.shiftKey &&
    !e.metaKey &&
    (e.code === "Backspace" || e.key === "Backspace" || e.code === "Delete" || e.key === "Delete")
  ) {
    return { kind: "clear" };
  }

  if (
    !isMac &&
    (e.metaKey || e.code === "MetaLeft" || e.code === "MetaRight" || e.code === "OSLeft" || e.code === "OSRight")
  ) {
    return {
      kind: "error",
      message: "Сочетания с Win заняты системой Windows — используйте Ctrl, Alt или Shift.",
    };
  }

  const mods = activeModifiers(e, isMac);
  if (isModifierOnly(e)) {
    return { kind: "modifiers", modifiers: mods };
  }

  const primary = primaryKeyFromEvent(e);
  if (!primary) {
    return {
      kind: "error",
      message: "Эта клавиша не поддерживается для глобальных сочетаний.",
    };
  }

  if (mods.length === 0) {
    return {
      kind: "error",
      message: "Добавьте клавишу-модификатор (Ctrl, Alt или Shift).",
    };
  }

  return { kind: "capture", shortcut: [...mods, primary].join("+") };
}

/** Canonical comparison key for duplicate detection independent of modifier order. */
export function canonicalShortcutKey(text: string): string {
  const parts = text
    .split("+")
    .map((p) => p.trim().toLowerCase())
    .filter(Boolean);
  if (parts.length === 0) return "";
  const mods: string[] = [];
  const rest: string[] = [];
  for (const p of parts) {
    if (p === "ctrl" || p === "control") mods.push("ctrl");
    else if (p === "alt" || p === "option") mods.push("alt");
    else if (p === "shift") mods.push("shift");
    else if (p === "win" || p === "super" || p === "meta" || p === "cmd" || p === "command") mods.push("super");
    else rest.push(p);
  }
  const uniqueMods = Array.from(new Set(mods)).sort();
  return [...uniqueMods, ...rest].join("+");
}

/** Local validation used before/without backend OS probe (also powers QA mode). */
export function validateShortcutLocal(
  action: ShortcutAction,
  shortcut: string,
  all: ShortcutSettings,
  opts: { isMac?: boolean } = {},
): ShortcutProbeResult {
  const trimmed = shortcut.trim();
  if (!trimmed) {
    return { ok: true, normalized: "", status: "empty", message: null };
  }
  const parts = trimmed
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  const isMac = opts.isMac ?? false;
  if (!isMac && parts.some((p) => /^(win|super|meta|cmd|command)$/i.test(p))) {
    return {
      ok: false,
      normalized: trimmed,
      status: "reserved",
      message: "Сочетания с Win заняты системой Windows — используйте Ctrl, Alt или Shift.",
    };
  }
  const hasModifier = parts.some((p) => /^(ctrl|control|alt|option|shift|super|cmd|command)$/i.test(p));
  if (!hasModifier || parts.length < 2) {
    return {
      ok: false,
      normalized: trimmed,
      status: "invalid",
      message: "Добавьте клавишу-модификатор (Ctrl, Alt или Shift).",
    };
  }
  const canon = canonicalShortcutKey(trimmed);
  for (const other of Object.keys(SHORTCUT_LABELS) as ShortcutAction[]) {
    if (other === action) continue;
    const otherVal = all[other]?.trim();
    if (otherVal && canonicalShortcutKey(otherVal) === canon) {
      return {
        ok: false,
        normalized: trimmed,
        status: "duplicate",
        message: `Уже назначено действию «${SHORTCUT_LABELS[other]}»`,
      };
    }
  }
  return { ok: true, normalized: trimmed, status: "ok", message: null };
}

export function splitKeycaps(value: string): string[] {
  return value
    .split("+")
    .map((k) => k.trim())
    .filter(Boolean);
}

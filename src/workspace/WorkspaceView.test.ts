import { describe, expect, test } from "vitest";
import type { ChatItem } from "../store/agent";
import { shouldShowStarterDeck } from "./WorkspaceView";

describe("shouldShowStarterDeck", () => {
  test("returns true for an empty conversation with no active turn", () => {
    expect(shouldShowStarterDeck([], null)).toBe(true);
  });

  test("returns true after a single passive onboarding greeting report", () => {
    const items: ChatItem[] = [
      {
        kind: "assistant",
        id: "greet-1",
        turnId: "",
        text: "Привет! Я готов помочь с задачами.",
        streaming: false,
      },
    ];
    expect(shouldShowStarterDeck(items, null)).toBe(true);
  });

  test("returns true for reloaded non-streaming assistant history and passive notices", () => {
    const items: ChatItem[] = [
      {
        kind: "assistant",
        id: "hist-1",
        turnId: "",
        text: "Добро пожаловать! Чем займёмся?",
        streaming: false,
      },
      {
        kind: "notice",
        id: "notice-1",
        tone: "info",
        text: "Обновление готово.",
      },
      {
        kind: "assistant",
        id: "hist-2",
        turnId: "",
        text: "Сводка за утро готова.",
        streaming: false,
      },
    ];
    expect(shouldShowStarterDeck(items, null)).toBe(true);
  });

  test("returns false while a turn is active", () => {
    const greeting: ChatItem[] = [
      {
        kind: "assistant",
        id: "greet-1",
        turnId: "",
        text: "Привет!",
        streaming: false,
      },
    ];
    expect(shouldShowStarterDeck([], "turn-1")).toBe(false);
    expect(shouldShowStarterDeck(greeting, "turn-1")).toBe(false);
  });

  test("returns false once a user message exists", () => {
    const items: ChatItem[] = [
      {
        kind: "assistant",
        id: "greet-1",
        turnId: "",
        text: "Привет!",
        streaming: false,
      },
      {
        kind: "user",
        id: "user-1",
        text: "Разбери рабочий стол",
        attachments: [],
      },
    ];
    expect(shouldShowStarterDeck(items, null)).toBe(false);
  });

  test("returns false when a tool item exists", () => {
    const items: ChatItem[] = [
      {
        kind: "tool",
        id: "tool-1",
        turnId: "turn-1",
        tool: "system_diagnostics",
        title: "Диагностика системы",
        status: "ok",
        args: null,
      },
    ];
    expect(shouldShowStarterDeck(items, null)).toBe(false);
  });

  test("returns false when an assistant message is streaming", () => {
    const items: ChatItem[] = [
      {
        kind: "assistant",
        id: "stream-1",
        turnId: "turn-1",
        text: "Проверяю…",
        streaming: true,
      },
    ];
    expect(shouldShowStarterDeck(items, null)).toBe(false);
  });
});

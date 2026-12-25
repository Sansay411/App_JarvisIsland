import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { UseAsyncDataResult } from "../lib/useAsyncData";
import settingsSrc from "./SettingsApp.tsx?raw";
import brainSrc from "./BrainSection.tsx?raw";
import growthSrc from "./GrowthSections.tsx?raw";
import mcpSrc from "./McpSection.tsx?raw";
import lessonsSrc from "./LessonsSection.tsx?raw";

const useAsyncDataMock = vi.fn<() => UseAsyncDataResult<unknown>>();

vi.mock("../lib/useAsyncData", () => ({
  useAsyncData: () => useAsyncDataMock(),
}));

import { McpSection } from "./McpSection";
import { LessonsSection } from "./LessonsSection";
import type { Settings } from "./SettingsApp";

const minimalDraft = {
  agent: { selfLearning: true },
} as Settings;

describe("Settings sections async error recovery", () => {
  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders AsyncErrorBanner in McpSection on mcp_list failure instead of a false empty list", () => {
    useAsyncDataMock.mockReturnValue({
      status: "error",
      error: "Не удалось прочитать конфигурацию MCP",
      retry: vi.fn(),
      setData: vi.fn(),
    });
    const html = renderToStaticMarkup(<McpSection notify={vi.fn()} vy={true} />);
    expect(html).toContain('role="alert"');
    expect(html).toContain("Не удалось загрузить список MCP-серверов");
    expect(html).toContain("Не удалось прочитать конфигурацию MCP");
    expect(html).toContain("Повторить");
    expect(html).not.toContain("Пока ни одного");
  });

  it("renders AsyncErrorBanner in LessonsSection on lessons_list failure instead of a false empty list", () => {
    useAsyncDataMock.mockReturnValue({
      status: "error",
      error: "Ошибка SQLite",
      retry: vi.fn(),
      setData: vi.fn(),
    });
    const html = renderToStaticMarkup(
      <LessonsSection draft={minimalDraft} set={vi.fn()} notify={vi.fn()} vy={true} />,
    );
    expect(html).toContain('role="alert"');
    expect(html).toContain("Не удалось загрузить выводы");
    expect(html).toContain("Ошибка SQLite");
    expect(html).toContain("Повторить");
    expect(html).not.toContain("Пока ничего.");
  });

  it("removes silent .catch(() => {}) handlers from audited Settings IPC call sites", () => {
    expect(settingsSrc).toContain("Загружаю настройки…");
    expect(settingsSrc).toContain("Не удалось загрузить воспоминания");
    expect(settingsSrc).toContain("Не удалось загрузить последние задачи");
    expect(settingsSrc).toContain("Не удалось проверить горячие клавиши");
    expect(settingsSrc).toContain("Не удалось обновить настройки");
    expect(brainSrc).toContain("Не удалось проверить папку заметок");
    expect(growthSrc).toContain("Не удалось проверить статус Google Календаря");
    expect(growthSrc).toContain("Не удалось проверить статус Telegram-бота");
    expect(growthSrc).not.toContain(".catch(() => {})");
    expect(mcpSrc).not.toContain("setServers([])");
    expect(lessonsSrc).not.toContain(".catch(() => {})");
  });
});

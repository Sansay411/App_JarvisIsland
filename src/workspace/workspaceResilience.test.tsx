import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, test, vi } from "vitest";
import type { AgentStore } from "../store/agent";

const mockAgentState = {
  items: [],
  activeTurn: null,
  phase: null,
  status: { configured: true, provider: "DashScope", model: "qwen3.8-max", problem: null },
  flash: null,
  waitUntil: null,
  planSteps: [],
  planTurnId: null,
  loadStatus: vi.fn(async () => {}),
  loadHistory: vi.fn(async () => {}),
  send: vi.fn(async () => ({ ok: true as const })),
  retryNotice: vi.fn(async () => true),
  cancel: vi.fn(async () => {}),
  confirm: vi.fn(async () => {}),
  newConversation: vi.fn(async () => {}),
  clearPlan: vi.fn(),
} as unknown as AgentStore;

vi.mock("../store/agent", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../store/agent")>();
  const useAgentMock = (<T,>(selector?: (s: AgentStore) => T) =>
    selector ? selector(mockAgentState) : mockAgentState) as typeof actual.useAgent;
  Object.assign(useAgentMock, {
    getState: () => mockAgentState,
    setState: (patch: Partial<AgentStore>) => Object.assign(mockAgentState, patch),
  });
  return {
    ...actual,
    useAgent: useAgentMock,
  };
});

import { MissionPlanCard } from "./MissionPlanCard";
import { ToolRow } from "./ToolRow";
import { WorkspaceView } from "./WorkspaceView";

afterEach(() => {
  Object.assign(mockAgentState, {
    items: [],
    activeTurn: null,
    phase: null,
    status: { configured: true, provider: "DashScope", model: "qwen3.8-max", problem: null },
    flash: null,
    waitUntil: null,
    planSteps: [],
    planTurnId: null,
  });
});

test("ToolRow omits autoFocus on Allow button for high-risk confirmations and sets tabIndex on card", () => {
  const highHtml = renderToStaticMarkup(
    <ToolRow
      item={{
        kind: "tool",
        id: "t-high",
        turnId: "turn-1",
        tool: "shell",
        title: "Удалить папку",
        status: "awaiting",
        args: null,
        risk: "high",
        details: "rm -rf ./dist",
      }}
    />,
  );
  expect(highHtml).toContain('tabindex="-1"');
  expect(highHtml).not.toContain("autofocus");

  const moderateHtml = renderToStaticMarkup(
    <ToolRow
      item={{
        kind: "tool",
        id: "t-mod",
        turnId: "turn-1",
        tool: "shell",
        title: "Проверить статус",
        status: "awaiting",
        args: null,
        risk: "moderate",
        details: "git status",
      }}
    />,
  );
  expect(moderateHtml).not.toContain('tabindex="-1"');
});

test("MissionPlanCard shows dismiss button when a step failed and no turn is active, and hides it while active", () => {
  const failedSteps = [
    { id: "s1", title: "Чтение конфигурации", status: "done" as const },
    { id: "s2", title: "Проверка сборки", status: "failed" as const },
    { id: "s3", title: "Обновление отчёта", status: "pending" as const },
  ];

  mockAgentState.activeTurn = null;
  mockAgentState.planSteps = failedSteps;
  const idleHtml = renderToStaticMarkup(<MissionPlanCard steps={failedSteps} />);
  expect(idleHtml).toContain('aria-label="Закрыть план"');

  mockAgentState.activeTurn = "turn-active";
  const activeHtml = renderToStaticMarkup(<MissionPlanCard steps={failedSteps} />);
  expect(activeHtml).not.toContain('aria-label="Закрыть план"');
});

test("WorkspaceView renders inline Retry and Settings buttons for failed provider send notices", () => {
  mockAgentState.items = [
    {
      kind: "notice",
      id: "n1",
      tone: "error",
      text: "Не удалось отправить запрос: проверьте API-ключ",
      retry: { text: "Проверь сборку", attachments: ["/tmp/report.pdf"] },
      providerError: true,
    },
  ];

  const html = renderToStaticMarkup(<WorkspaceView visible />);
  expect(html).toContain("Повторить");
  expect(html).toContain("Настройки");
  expect(html).toContain("notice-error has-actions");
});

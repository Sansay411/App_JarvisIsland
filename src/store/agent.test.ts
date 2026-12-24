import { afterEach, expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { applyAgentEvent, isProviderSetupError, useAgent } from "./agent";
import { useArea } from "./area";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../lib/workspace-ipc", () => ({
  hasTauri: () => true,
  ensureWorkspaceFeeds: vi.fn(),
  stripMarkdownForSpeech: vi.fn(),
  workspaceIpc: {},
}));

afterEach(() => {
  vi.clearAllMocks();
  vi.unstubAllGlobals();
  useArea.setState({ pending: null });
  useAgent.setState({ items: [], activeTurn: null, phase: null, flash: null, status: null, planSteps: [], planTurnId: null });
});

test("reserves one submission before IPC replies and preserves another active turn on rejection", async () => {
  let reject!: (error: Error) => void;
  vi.mocked(invoke).mockImplementationOnce(() => new Promise((_resolve, fail) => { reject = fail; }));
  const first = useAgent.getState().send("Первый", []);
  await useAgent.getState().send("Второй", []);
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(useAgent.getState().items).toEqual([expect.objectContaining({ text: "Первый" })]);
  applyAgentEvent({ type: "turnStarted", turnId: "voice", conversationId: "chat", userText: "Голос", voice: true });
  reject(new Error("Занято"));
  await first;
  expect(useAgent.getState().activeTurn).toBe("voice");
});

test("a late completion does not clear a newer active turn", () => {
  vi.stubGlobal("window", { clearTimeout });
  useAgent.setState({ activeTurn: "new", phase: "thinking" });
  applyAgentEvent({ type: "turnFinished", turnId: "old", status: "cancelled", error: null });
  expect(useAgent.getState()).toMatchObject({ activeTurn: "new", phase: "thinking" });
});

test("an early provider error shows one user bubble and leaves the turn finished", async () => {
  vi.stubGlobal("window", { setTimeout, clearTimeout });
  vi.mocked(invoke).mockImplementation(async (_command, args) => {
    const { turnId, text } = args as { turnId: string; text: string };
    applyAgentEvent({ type: "turnStarted", turnId, conversationId: "chat", userText: text, voice: false });
    applyAgentEvent({ type: "turnFinished", turnId, status: "failed", error: "HTTP 400" });
    return { turnId, conversationId: "chat" };
  });
  await useAgent.getState().send("Hello", ["attachment"]);
  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({ kind: "user", text: "Hello", attachments: ["attachment"] }),
    expect.objectContaining({ kind: "notice", tone: "error", text: "HTTP 400" }),
  ]);
  expect(useAgent.getState().activeTurn).toBeNull();
});

test("agent_send rejection returns false, restores pending area, and attaches retry + providerError metadata", async () => {
  const area = {
    id: "a1",
    width: 320,
    height: 180,
    screenRect: { x: 0, y: 0, width: 320, height: 180 },
    thumbDataUrl: "data:image/png;base64,AA==",
    source: "picker" as const,
    windowTitle: "Code",
  };
  useArea.setState({ pending: area });
  vi.mocked(invoke).mockRejectedValueOnce(new Error("Не удалось отправить запрос: проверьте API-ключ"));

  const ok = await useAgent.getState().send("Проверь сборку", ["/tmp/report.pdf"]);
  expect(ok).toBe(false);
  expect(useArea.getState().pending).toEqual(area);
  expect(useAgent.getState().activeTurn).toBeNull();
  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({
      kind: "notice",
      tone: "error",
      text: "Не удалось отправить запрос: проверьте API-ключ",
      providerError: true,
      retry: { text: "Проверь сборку", attachments: ["/tmp/report.pdf"], area },
    }),
  ]);
});

test("retryNotice resends failed payload and removes the previous error notice", async () => {
  const area = {
    id: "a2",
    width: 200,
    height: 100,
    screenRect: { x: 10, y: 10, width: 200, height: 100 },
    thumbDataUrl: "data:image/png;base64,AA==",
    source: "picker" as const,
    windowTitle: null,
  };
  useAgent.setState({
    items: [
      {
        kind: "notice",
        id: "err-1",
        tone: "error",
        text: "Сеть недоступна",
        retry: { text: "Повтори запрос", attachments: ["/tmp/doc.txt"], area },
        providerError: false,
      },
    ],
  });
  vi.mocked(invoke).mockResolvedValueOnce({ turnId: "t-retry", conversationId: "chat" });

  const ok = await useAgent.getState().retryNotice("err-1");
  expect(ok).toBe(true);
  expect(invoke).toHaveBeenCalledWith(
    "agent_send",
    expect.objectContaining({ text: "Повтори запрос", attachments: ["/tmp/doc.txt"] }),
  );
  expect(useAgent.getState().items.some((it) => it.id === "err-1")).toBe(false);
  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({ kind: "user", text: "Повтори запрос", attachments: ["/tmp/doc.txt"], area }),
  ]);
});

test("agent_confirm rejection rolls back tool status to awaiting and appends error notice", async () => {
  useAgent.setState({
    items: [
      {
        kind: "tool",
        id: "call-1",
        turnId: "t1",
        tool: "shell",
        title: "Удалить временные файлы",
        status: "awaiting",
        args: null,
        risk: "high",
      },
    ],
  });
  vi.mocked(invoke).mockRejectedValueOnce(new Error("IPC timeout"));

  await useAgent.getState().confirm("call-1", true);

  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({ kind: "tool", id: "call-1", status: "awaiting" }),
    expect.objectContaining({ kind: "notice", tone: "error", text: expect.stringContaining("IPC timeout") }),
  ]);
});

test("agent_new_conversation rejection preserves existing items and plan steps", async () => {
  const existingItems = [{ kind: "user" as const, id: "u1", text: "Привет", attachments: [] }];
  const existingPlan = [{ id: "s1", title: "Шаг 1", status: "failed" as const }];
  useAgent.setState({ items: existingItems, planSteps: existingPlan, planTurnId: "t1" });
  vi.mocked(invoke).mockRejectedValueOnce(new Error("Backend busy"));

  await useAgent.getState().newConversation();

  expect(useAgent.getState().items).toEqual([
    ...existingItems,
    expect.objectContaining({ kind: "notice", tone: "error", text: expect.stringContaining("Backend busy") }),
  ]);
  expect(useAgent.getState().planSteps).toEqual(existingPlan);
  expect(useAgent.getState().planTurnId).toBe("t1");
});

test("isProviderSetupError identifies provider/key errors and ignores unrelated errors", () => {
  expect(isProviderSetupError("Проверьте API-ключ")).toBe(true);
  expect(isProviderSetupError("HTTP 401 Unauthorized")).toBe(true);
  expect(isProviderSetupError("Провайдер не настроен")).toBe(true);
  expect(isProviderSetupError("Не удалось подключиться к локальному серверу Ollama")).toBe(true);
  expect(isProviderSetupError("Тайм-аут соединения")).toBe(false);
});

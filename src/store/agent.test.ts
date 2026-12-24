import { afterEach, expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { applyAgentEvent, formatItemsAsMarkdown, useAgent } from "./agent";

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
  useAgent.setState({
    items: [],
    activeTurn: null,
    phase: null,
    flash: null,
    activeConversationId: null,
    conversations: [],
    conversationsLoading: false,
    searchQuery: "",
    searchResults: [],
    searchLoading: false,
    historyOpen: false,
  });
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

test("loads, switches, renames, deletes, and exports conversations while guarding active turns", async () => {
  const sampleList = {
    activeId: "c1",
    conversations: [
      { id: "c1", title: "Первый чат", preview: "Ответ 1", messageCount: 2, createdAt: "2026-12-01T10:00:00Z", updatedAt: "2026-12-01T10:05:00Z" },
      { id: "c2", title: "Второй чат", preview: "Ответ 2", messageCount: 3, createdAt: "2026-12-01T09:00:00Z", updatedAt: "2026-12-01T09:05:00Z" },
    ],
  };
  vi.mocked(invoke).mockResolvedValueOnce(sampleList);
  await useAgent.getState().loadConversations();
  expect(useAgent.getState().activeConversationId).toBe("c1");
  expect(useAgent.getState().conversations).toHaveLength(2);

  // Blocked while activeTurn is running
  useAgent.setState({ activeTurn: "turn-busy" });
  await useAgent.getState().switchConversation("c2");
  await useAgent.getState().deleteConversation("c1");
  expect(invoke).toHaveBeenCalledTimes(1);

  // Switching when idle reloads items and closes drawer
  useAgent.setState({ activeTurn: null, historyOpen: true });
  vi.mocked(invoke).mockResolvedValueOnce([
    { role: "user", text: "Привет", toolTitle: null, toolOk: null, createdAt: "2026-12-01T09:00:00Z" },
    { role: "assistant", text: "Здравствуйте!", toolTitle: null, toolOk: null, createdAt: "2026-12-01T09:01:00Z" },
  ]);
  await useAgent.getState().switchConversation("c2");
  expect(invoke).toHaveBeenLastCalledWith("agent_conversation_switch", { id: "c2" });
  expect(useAgent.getState().activeConversationId).toBe("c2");
  expect(useAgent.getState().historyOpen).toBe(false);
  expect(useAgent.getState().items).toHaveLength(2);

  // Renaming updates local summary
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  await useAgent.getState().renameConversation("c2", "Docker настройка");
  expect(invoke).toHaveBeenLastCalledWith("agent_conversation_rename", { id: "c2", title: "Docker настройка" });
  expect(useAgent.getState().conversations.find((c) => c.id === "c2")?.title).toBe("Docker настройка");

  // Deleting active conversation clears items and switches to new active id
  vi.mocked(invoke).mockResolvedValueOnce("c3-fresh");
  await useAgent.getState().deleteConversation("c2");
  expect(useAgent.getState().activeConversationId).toBe("c3-fresh");
  expect(useAgent.getState().items).toEqual([]);
  expect(useAgent.getState().conversations.map((c) => c.id)).toEqual(["c1"]);

  // Export delegates to IPC
  vi.mocked(invoke).mockResolvedValueOnce("# Первый чат\n\n**Вы**\n\nТест\n");
  const md = await useAgent.getState().exportConversation("c1");
  expect(md).toContain("# Первый чат");
});

test("ignores stale search responses and formats Markdown without tool items", async () => {
  let resolveFirst!: (value: unknown) => void;
  let resolveSecond!: (value: unknown) => void;
  vi.mocked(invoke)
    .mockImplementationOnce(() => new Promise((r) => { resolveFirst = r; }))
    .mockImplementationOnce(() => new Promise((r) => { resolveSecond = r; }));

  const first = useAgent.getState().searchConversations("doc");
  const second = useAgent.getState().searchConversations("docker");

  resolveSecond([{ conversationId: "c2", title: "Docker", snippet: "\x1edocker\x1f compose", updatedAt: "2026-12-01T10:00:00Z", matchCount: 2 }]);
  await second;
  resolveFirst([{ conversationId: "c1", title: "Docs", snippet: "\x1edoc\x1f", updatedAt: "2026-12-01T09:00:00Z", matchCount: 1 }]);
  await first;

  expect(useAgent.getState().searchResults).toHaveLength(1);
  expect(useAgent.getState().searchResults[0]?.conversationId).toBe("c2");

  const md = formatItemsAsMarkdown("Тест", [
    { kind: "user", id: "1", text: "Вопрос", attachments: [] },
    { kind: "tool", id: "2", turnId: "t1", tool: "shell", title: "cmd", status: "ok", args: null, summary: "ok" },
    { kind: "assistant", id: "3", turnId: "t1", text: "Ответ", streaming: false },
  ]);
  expect(md).toBe("# Тест\n\n**Вы**\n\nВопрос\n\n**JARVIS**\n\nОтвет\n");
});

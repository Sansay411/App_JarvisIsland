import { invoke } from "@tauri-apps/api/core";
import { afterEach, expect, test, vi } from "vitest";
import { stripMarkdownForSpeech } from "../lib/workspace-ipc";
import { applyAgentEvent, flushTextDelta, formatItemsAsMarkdown, isProviderSetupError, useAgent } from "./agent";
import { useArea } from "./area";
import { usePrefs } from "./prefs";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../lib/workspace-ipc", () => ({
  hasTauri: () => true,
  ensureWorkspaceFeeds: vi.fn(),
  stripMarkdownForSpeech: vi.fn((text: string) => text.replace(/[*_`]/g, "").trim()),
  workspaceIpc: { tts: { speak: vi.fn(), stop: vi.fn() } },
}));

afterEach(() => {
  flushTextDelta();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
  usePrefs.setState({ autoSpeakReplies: false });
  useArea.setState({ pending: null });
  useAgent.setState({
    items: [],
    activeTurn: null,
    phase: null,
    flash: null,
    status: null,
    waitUntil: null,
    planSteps: [],
    planTurnId: null,
    runningTool: null,
    awaitingCount: 0,
    awaitingToolTitle: null,
    failedDraft: null,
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
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((_resolve, fail) => {
        reject = fail;
      }),
  );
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

test("batches 100 textDelta events inside one animation frame into a single store update", () => {
  const rafQueue: Array<FrameRequestCallback> = [];
  let nextId = 1;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    rafQueue.push(cb);
    return nextId++;
  });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());

  applyAgentEvent({ type: "turnStarted", turnId: "t1", conversationId: "c1", userText: "Hi", voice: false });

  let updates = 0;
  const unsub = useAgent.subscribe(() => {
    updates++;
  });

  for (let i = 0; i < 100; i++) {
    applyAgentEvent({ type: "textDelta", turnId: "t1", text: `tok${i} ` });
  }

  expect(updates).toBe(0);
  expect(rafQueue).toHaveLength(1);

  rafQueue.shift()!(16);
  unsub();

  expect(updates).toBe(1);
  const items = useAgent.getState().items;
  expect(items).toHaveLength(2);
  expect(items[1]).toMatchObject({
    kind: "assistant",
    turnId: "t1",
    streaming: true,
    text: Array.from({ length: 100 }, (_, i) => `tok${i} `).join(""),
  });
});

test("flushes buffered textDelta synchronously before toolStarted, confirmationRequired, and turnFinished preserving order and autoSpeakReplies", () => {
  const rafQueue: Array<FrameRequestCallback> = [];
  const cancelSpy = vi.fn();
  vi.stubGlobal("window", { setTimeout, clearTimeout });
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    rafQueue.push(cb);
    return rafQueue.length;
  });
  vi.stubGlobal("cancelAnimationFrame", cancelSpy);
  vi.mocked(invoke).mockResolvedValue(undefined);
  usePrefs.setState({ autoSpeakReplies: true });

  applyAgentEvent({ type: "turnStarted", turnId: "t2", conversationId: "c1", userText: "Check weather", voice: false });
  applyAgentEvent({ type: "textDelta", turnId: "t2", text: "Checking " });
  applyAgentEvent({ type: "textDelta", turnId: "t2", text: "**weather**..." });

  // toolStarted must flush buffered text before adding tool row
  applyAgentEvent({
    type: "toolStarted",
    turnId: "t2",
    callId: "call-1",
    tool: "web_search",
    title: "Searching weather",
    args: {},
  });
  applyAgentEvent({ type: "toolFinished", turnId: "t2", callId: "call-1", ok: true, summary: "Sunny", error: null });

  // confirmationRequired must flush buffered text before adding awaiting tool row
  applyAgentEvent({ type: "textDelta", turnId: "t2", text: "Need permission." });
  applyAgentEvent({
    type: "confirmationRequired",
    turnId: "t2",
    callId: "call-2",
    tool: "shell",
    title: "Run command",
    risk: "moderate",
    details: "echo ok",
  });
  applyAgentEvent({ type: "toolFinished", turnId: "t2", callId: "call-2", ok: true, summary: "ok", error: null });

  // turnFinished must flush final buffered text before computing assistantReply
  applyAgentEvent({ type: "textDelta", turnId: "t2", text: "Done! " });
  applyAgentEvent({ type: "textDelta", turnId: "t2", text: "It is sunny." });
  applyAgentEvent({ type: "turnFinished", turnId: "t2", status: "completed", error: null });

  expect(cancelSpy).toHaveBeenCalled();
  const items = useAgent.getState().items;
  expect(items.map((it) => it.kind)).toEqual(["user", "assistant", "tool", "assistant", "tool", "assistant"]);
  expect(items[1]).toMatchObject({ kind: "assistant", text: "Checking **weather**...", streaming: false });
  expect(items[3]).toMatchObject({ kind: "assistant", text: "Need permission.", streaming: false });
  expect(items[5]).toMatchObject({ kind: "assistant", text: "Done! It is sunny.", streaming: false });

  expect(stripMarkdownForSpeech).toHaveBeenCalledWith(
    "Checking **weather**...\n\nNeed permission.\n\nDone! It is sunny.",
  );
  expect(invoke).toHaveBeenCalledWith("tts_speak", {
    text: "Checking weather...\n\nNeed permission.\n\nDone! It is sunny.",
    interrupt: true,
  });
});

test("flushes buffered textDelta before newConversation and loadHistory so stale frames cannot leak", async () => {
  const rafQueue: Array<FrameRequestCallback> = [];
  const cancelSpy = vi.fn();
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    rafQueue.push(cb);
    return rafQueue.length;
  });
  vi.stubGlobal("cancelAnimationFrame", cancelSpy);
  vi.mocked(invoke).mockImplementation(async (cmd) => {
    if (cmd === "agent_history") return [{ role: "user", text: "Old message" }];
    return undefined;
  });

  applyAgentEvent({ type: "textDelta", turnId: "t-stale", text: "stale chunk" });
  await useAgent.getState().newConversation();
  expect(useAgent.getState().items).toEqual([]);
  expect(cancelSpy).toHaveBeenCalled();

  applyAgentEvent({ type: "textDelta", turnId: "t-stale-2", text: "another stale chunk" });
  await useAgent.getState().loadHistory();
  expect(useAgent.getState().items).toEqual([expect.objectContaining({ kind: "user", text: "Old message" })]);
  expect(useAgent.getState().runningTool).toBeNull();
  expect(useAgent.getState().awaitingCount).toBe(0);
});

test("falls back synchronously when requestAnimationFrame is unavailable", () => {
  vi.stubGlobal("requestAnimationFrame", undefined);
  applyAgentEvent({ type: "textDelta", turnId: "t-sync", text: "Hello " });
  applyAgentEvent({ type: "textDelta", turnId: "t-sync", text: "world" });
  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({ kind: "assistant", turnId: "t-sync", text: "Hello world", streaming: true }),
  ]);
});

test("maintains O(1) runningTool and awaitingCount scalars without changing on textDelta", async () => {
  vi.mocked(invoke).mockResolvedValue(undefined);
  applyAgentEvent({ type: "turnStarted", turnId: "t3", conversationId: "c1", userText: "Do work", voice: false });
  expect(useAgent.getState().runningTool).toBeNull();
  expect(useAgent.getState().awaitingCount).toBe(0);

  applyAgentEvent({
    type: "toolStarted",
    turnId: "t3",
    callId: "c1",
    tool: "web_search",
    title: "Searching docs",
    args: {},
  });
  const runningRef = useAgent.getState().runningTool;
  expect(runningRef).toEqual({ tool: "web_search", title: "Searching docs" });
  expect(useAgent.getState().awaitingCount).toBe(0);

  // Streaming textDelta must not mutate runningTool or awaitingCount
  applyAgentEvent({ type: "textDelta", turnId: "t3", text: "token 1" });
  applyAgentEvent({ type: "textDelta", turnId: "t3", text: "token 2" });
  expect(useAgent.getState().runningTool).toBe(runningRef);
  expect(useAgent.getState().awaitingCount).toBe(0);

  applyAgentEvent({
    type: "confirmationRequired",
    turnId: "t3",
    callId: "c2",
    tool: "shell",
    title: "Delete temp files",
    risk: "moderate",
    details: "rm -rf /tmp/x",
  });
  expect(useAgent.getState().awaitingCount).toBe(1);
  expect(useAgent.getState().awaitingToolTitle).toBe("Delete temp files");

  await useAgent.getState().confirm("c2", true);
  expect(useAgent.getState().awaitingCount).toBe(0);
  expect(useAgent.getState().awaitingToolTitle).toBeNull();
  expect(useAgent.getState().runningTool).toEqual({ tool: "shell", title: "Delete temp files" });

  applyAgentEvent({ type: "toolFinished", turnId: "t3", callId: "c2", ok: true, summary: "done", error: null });
  expect(useAgent.getState().runningTool).toEqual({ tool: "web_search", title: "Searching docs" });

  applyAgentEvent({ type: "toolFinished", turnId: "t3", callId: "c1", ok: true, summary: "done", error: null });
  expect(useAgent.getState().runningTool).toBeNull();
});

test("saves failed draft, returns error outcome, and attaches retry payload on agent_send rejection", async () => {
  vi.mocked(invoke).mockRejectedValueOnce(new Error("Нет сети"));
  const outcome = await useAgent.getState().send("Проверь отчёт", ["C:\\docs\\report.pdf", "C:\\docs\\data.csv"]);

  expect(outcome).toEqual({ ok: false, reason: "error", error: "Нет сети" });
  expect(useAgent.getState().activeTurn).toBeNull();
  expect(useAgent.getState().failedDraft).toEqual(
    expect.objectContaining({
      text: "Проверь отчёт",
      attachments: ["C:\\docs\\report.pdf", "C:\\docs\\data.csv"],
    }),
  );
  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({
      kind: "notice",
      tone: "error",
      text: "Нет сети",
      retry: { text: "Проверь отчёт", attachments: ["C:\\docs\\report.pdf", "C:\\docs\\data.csv"] },
    }),
  ]);

  useAgent.getState().clearFailedDraft();
  expect(useAgent.getState().failedDraft).toBeNull();
});

test("agent_send rejection returns error outcome, restores pending area, and attaches retry + providerError metadata", async () => {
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

  const outcome = await useAgent.getState().send("Проверь сборку", ["/tmp/report.pdf"]);
  expect(outcome.ok).toBe(false);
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

test("retrying from an error notice resends the saved prompt and attachments", async () => {
  vi.mocked(invoke)
    .mockRejectedValueOnce(new Error("API недоступен"))
    .mockResolvedValueOnce({ turnId: "turn-retry", conversationId: "chat" });

  await useAgent.getState().send("Собери сводку", ["/tmp/notes.md"]);
  const notice = useAgent.getState().items.find((it) => it.kind === "notice");
  expect(notice?.kind === "notice" ? notice.retry : undefined).toEqual({
    text: "Собери сводку",
    attachments: ["/tmp/notes.md"],
  });

  if (notice?.kind !== "notice" || !notice.retry) throw new Error("Expected retry payload on error notice");
  const retryOutcome = await useAgent.getState().send(notice.retry.text, notice.retry.attachments);

  expect(retryOutcome).toEqual({ ok: true });
  expect(useAgent.getState().activeTurn).toBe("turn-retry");
  expect(useAgent.getState().failedDraft).toBeNull();
  expect(invoke).toHaveBeenNthCalledWith(
    2,
    "agent_send",
    expect.objectContaining({ text: "Собери сводку", attachments: ["/tmp/notes.md"] }),
  );
});

test("attaches retry payload when a turn fails after starting", async () => {
  vi.stubGlobal("window", { setTimeout, clearTimeout });
  vi.mocked(invoke).mockImplementationOnce(async (_command, args) => {
    const { turnId, text } = args as { turnId: string; text: string };
    applyAgentEvent({ type: "turnStarted", turnId, conversationId: "chat", userText: text, voice: false });
    applyAgentEvent({ type: "turnFinished", turnId, status: "failed", error: "Upstream 502" });
    return { turnId, conversationId: "chat" };
  });

  await useAgent.getState().send("Анализ логов", ["/tmp/app.log"]);

  expect(useAgent.getState().items).toContainEqual(
    expect.objectContaining({
      kind: "notice",
      tone: "error",
      text: "Upstream 502",
      retry: { text: "Анализ логов", attachments: ["/tmp/app.log"] },
    }),
  );
});

test("settles running planSteps to failed on failed or cancelled turnFinished and turn_done", () => {
  vi.stubGlobal("window", { setTimeout, clearTimeout });

  useAgent.setState({
    activeTurn: "turn-fail",
    phase: "acting",
    planTurnId: "turn-fail",
    planSteps: [
      { id: "s1", title: "Step 1", status: "done" },
      { id: "s2", title: "Step 2", status: "running" },
      { id: "s3", title: "Step 3", status: "pending" },
    ],
  });

  applyAgentEvent({ type: "turnFinished", turnId: "turn-fail", status: "failed", error: "Timeout" });

  expect(useAgent.getState().planSteps).toEqual([
    { id: "s1", title: "Step 1", status: "done" },
    { id: "s2", title: "Step 2", status: "failed" },
    { id: "s3", title: "Step 3", status: "pending" },
  ]);

  useAgent.setState({
    activeTurn: "turn-cancel",
    phase: "acting",
    planTurnId: "turn-cancel",
    planSteps: [
      { id: "s1", title: "Step 1", status: "running" },
      { id: "s2", title: "Step 2", status: "pending" },
    ],
  });

  applyAgentEvent({ type: "turn_done", turnId: "turn-cancel", status: "cancelled", error: null });

  expect(useAgent.getState().planSteps).toEqual([
    { id: "s1", title: "Step 1", status: "failed" },
    { id: "s2", title: "Step 2", status: "pending" },
  ]);

  // A stale turnFinished must not mutate a newer plan's steps
  useAgent.setState({
    activeTurn: "turn-current",
    planTurnId: "turn-current",
    planSteps: [{ id: "s1", title: "Active step", status: "running" }],
  });
  applyAgentEvent({ type: "turnFinished", turnId: "turn-stale", status: "failed", error: "Old error" });
  expect(useAgent.getState().planSteps).toEqual([{ id: "s1", title: "Active step", status: "running" }]);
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

test("loads, switches, renames, deletes, and exports conversations while guarding active turns", async () => {
  const sampleList = {
    activeId: "c1",
    conversations: [
      {
        id: "c1",
        title: "Первый чат",
        preview: "Ответ 1",
        messageCount: 2,
        createdAt: "2026-12-01T10:00:00Z",
        updatedAt: "2026-12-01T10:05:00Z",
      },
      {
        id: "c2",
        title: "Второй чат",
        preview: "Ответ 2",
        messageCount: 3,
        createdAt: "2026-12-01T09:00:00Z",
        updatedAt: "2026-12-01T09:05:00Z",
      },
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
    .mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolveFirst = r;
        }),
    )
    .mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolveSecond = r;
        }),
    );

  const first = useAgent.getState().searchConversations("doc");
  const second = useAgent.getState().searchConversations("docker");

  resolveSecond([
    {
      conversationId: "c2",
      title: "Docker",
      snippet: "\x1edocker\x1f compose",
      updatedAt: "2026-12-01T10:00:00Z",
      matchCount: 2,
    },
  ]);
  await second;
  resolveFirst([
    { conversationId: "c1", title: "Docs", snippet: "\x1edoc\x1f", updatedAt: "2026-12-01T09:00:00Z", matchCount: 1 },
  ]);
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

test("displays clean displayText in chat while sending full prompt to agent_send", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ turnId: "t-1", conversationId: "chat" });
  const internalPrompt = "Захвати выделенный текст через selection_grab и озвучь через speak_aloud.";
  const displayText = "Озвучь выделенный текст";

  await useAgent.getState().send(internalPrompt, [], displayText);

  expect(useAgent.getState().items).toEqual([expect.objectContaining({ kind: "user", text: displayText })]);
  expect(invoke).toHaveBeenCalledWith(
    "agent_send",
    expect.objectContaining({
      text: internalPrompt,
      attachments: [],
      displayText,
    }),
  );
});

test("attaches jarvis_limit code and resetAt epoch ms to notice on quota failure", () => {
  vi.stubGlobal("window", { setTimeout, clearTimeout });
  vi.spyOn(Date, "now").mockReturnValue(1_700_000_000_000);
  applyAgentEvent({
    type: "turnFinished",
    turnId: "t-limit",
    status: "failed",
    error: "Дневной лимит Jarvis Cloud исчерпан.",
    errorCode: "jarvis_limit",
    retryAfterSecs: 3600,
  });
  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({
      kind: "notice",
      tone: "error",
      text: "Дневной лимит Jarvis Cloud исчерпан.",
      code: "jarvis_limit",
      resetAt: 1_700_000_000_000 + 3600 * 1000,
    }),
  ]);
});

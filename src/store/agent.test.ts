import { afterEach, expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { applyAgentEvent, useAgent } from "./agent";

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
    planSteps: [],
    planTurnId: null,
    failedDraft: null,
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

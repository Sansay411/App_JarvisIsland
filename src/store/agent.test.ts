import { afterEach, expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { applyAgentEvent, flushTextDelta, useAgent } from "./agent";
import { usePrefs } from "./prefs";
import { stripMarkdownForSpeech } from "../lib/workspace-ipc";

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
  useAgent.setState({
    items: [],
    activeTurn: null,
    phase: null,
    flash: null,
    waitUntil: null,
    planSteps: [],
    planTurnId: null,
    runningTool: null,
    awaitingCount: 0,
    awaitingToolTitle: null,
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
  applyAgentEvent({ type: "toolStarted", turnId: "t2", callId: "call-1", tool: "web_search", title: "Searching weather", args: {} });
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

  expect(stripMarkdownForSpeech).toHaveBeenCalledWith("Checking **weather**...\n\nNeed permission.\n\nDone! It is sunny.");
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
  vi.mocked(invoke).mockResolvedValueOnce(undefined).mockResolvedValueOnce([
    { role: "user", text: "Old message" },
  ]);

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

  applyAgentEvent({ type: "toolStarted", turnId: "t3", callId: "c1", tool: "web_search", title: "Searching docs", args: {} });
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

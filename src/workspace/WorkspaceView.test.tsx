import { afterEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { createElement } from "react";
import { applyAgentEvent, flushTextDelta, useAgent, type AgentStore } from "../store/agent";
import { stripMarkdownForSpeech } from "../lib/workspace-ipc";
import { WorkspaceView, groupRows } from "./WorkspaceView";

let mockTtsState = { speaking: false, text: "", level: 0 };

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../store/agent", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../store/agent")>();
  const liveUseAgent = ((selector?: (s: AgentStore) => unknown) =>
    selector ? selector(actual.useAgent.getState()) : actual.useAgent.getState()) as typeof actual.useAgent;
  Object.assign(liveUseAgent, actual.useAgent);
  return { ...actual, useAgent: liveUseAgent };
});
vi.mock("../lib/workspace-ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/workspace-ipc")>();
  return {
    ...actual,
    hasTauri: () => false,
    ensureWorkspaceFeeds: vi.fn(),
    stripMarkdownForSpeech: vi.fn((text: string) => text.replace(/[*_`]/g, "").trim()),
    useWorkspaceTts: (selector: (s: typeof mockTtsState) => unknown) => selector(mockTtsState),
    workspaceIpc: { ...actual.workspaceIpc, tts: { speak: vi.fn(), stop: vi.fn() } },
  };
});

afterEach(() => {
  flushTextDelta();
  vi.clearAllMocks();
  mockTtsState = { speaking: false, text: "", level: 0 };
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

test("hidden WorkspaceView keeps shell and composer mounted while rendering zero messages or Markdown", () => {
  applyAgentEvent({ type: "turnStarted", turnId: "t1", conversationId: "c1", userText: "Hello", voice: false });
  applyAgentEvent({ type: "textDelta", turnId: "t1", text: "**Streaming reply** with `code`" });

  const html = renderToStaticMarkup(createElement(WorkspaceView, { visible: false }));

  expect(html).toContain("view-workspace");
  expect(html).toContain("composer");
  expect(html).not.toContain("msg-assistant");
  expect(html).not.toContain("Streaming reply");
  expect(html).not.toContain('class="md"');
  expect(stripMarkdownForSpeech).not.toHaveBeenCalled();
});

test("visible WorkspaceView renders messages and skips stripMarkdownForSpeech when not speaking or streaming", () => {
  useAgent.setState({
    items: [
      { kind: "user", id: "u1", text: "Question", attachments: [] },
      { kind: "assistant", id: "a1", turnId: "t1", text: "**Done** reply", streaming: false },
      { kind: "assistant", id: "a2", turnId: "t2", text: "**Streaming** reply", streaming: true },
    ],
  });

  // With ttsSpeaking = false, neither finished nor streaming message calls stripMarkdownForSpeech
  const htmlQuiet = renderToStaticMarkup(createElement(WorkspaceView, { visible: true }));
  expect(htmlQuiet).toContain("<strong>Done</strong>");
  expect(htmlQuiet).toContain("<strong>Streaming</strong>");
  expect(stripMarkdownForSpeech).not.toHaveBeenCalled();

  // With ttsSpeaking = true, only the non-streaming message calls stripMarkdownForSpeech
  mockTtsState = { speaking: true, text: "Done reply", level: 0.5 };
  const htmlSpeaking = renderToStaticMarkup(createElement(WorkspaceView, { visible: true }));
  expect(stripMarkdownForSpeech).toHaveBeenCalledTimes(1);
  expect(stripMarkdownForSpeech).toHaveBeenCalledWith("**Done** reply");
  expect(htmlSpeaking).toContain("is-speaking");
});

test("groupRows folds consecutive finished tool calls while keeping running and awaiting tools separate", () => {
  const rows = groupRows([
    { kind: "tool", id: "t1", turnId: "1", tool: "read", title: "Read A", status: "ok", args: {} },
    { kind: "tool", id: "t2", turnId: "1", tool: "read", title: "Read B", status: "failed", args: {} },
    { kind: "tool", id: "t3", turnId: "1", tool: "shell", title: "Run C", status: "running", args: {} },
    { kind: "tool", id: "t4", turnId: "1", tool: "shell", title: "Confirm D", status: "awaiting", args: {} },
  ]);
  expect(rows).toHaveLength(3);
  expect(rows[0]).toMatchObject({ kind: "tools", id: "t1" });
  expect(rows[1]).toMatchObject({ kind: "item", item: { id: "t3", status: "running" } });
  expect(rows[2]).toMatchObject({ kind: "item", item: { id: "t4", status: "awaiting" } });
});

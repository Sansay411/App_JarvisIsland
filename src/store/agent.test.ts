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
  useAgent.setState({ items: [], activeTurn: null, phase: null, flash: null });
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

test("displays clean displayText in chat while sending full prompt to agent_send", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ turnId: "t-1", conversationId: "chat" });
  const internalPrompt = "Захвати выделенный текст через selection_grab и озвучь через speak_aloud.";
  const displayText = "Озвучь выделенный текст";

  await useAgent.getState().send(internalPrompt, [], displayText);

  expect(useAgent.getState().items).toEqual([
    expect.objectContaining({ kind: "user", text: displayText }),
  ]);
  expect(invoke).toHaveBeenCalledWith(
    "agent_send",
    expect.objectContaining({
      text: internalPrompt,
      attachments: [],
      displayText,
    }),
  );
});

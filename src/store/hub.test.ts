import { expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { EMPTY_FOCUS, startHubFeed, useHub } from "./hub";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

test("startHubFeed loads active hub slices without routines IPC or hub:routines listener", async () => {
  (globalThis as unknown as { window: Record<string, unknown> }).window = {
    __TAURI_INTERNALS__: {},
  };

  vi.mocked(listen).mockResolvedValue(() => {});
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === "hub_tasks_list") return [];
    if (cmd === "hub_focus_get") return EMPTY_FOCUS;
    if (cmd === "hub_shelf_list") return [];
    if (cmd === "hub_activity_get") return null;
    throw new Error(`Unexpected IPC command: ${cmd}`);
  });

  await startHubFeed();

  const listenedEvents = vi.mocked(listen).mock.calls.map(([event]) => event);
  expect(listenedEvents).toEqual(["hub:tasks", "hub:focus", "hub:shelf", "agent:event"]);
  expect(listenedEvents).not.toContain("hub:routines");

  const invokedCommands = vi.mocked(invoke).mock.calls.map(([cmd]) => cmd);
  expect(invokedCommands).toEqual([
    "hub_tasks_list",
    "hub_focus_get",
    "hub_shelf_list",
    "hub_activity_get",
  ]);
  expect(invokedCommands).not.toContain("hub_routines_list");

  const state = useHub.getState() as unknown as Record<string, unknown>;
  expect("routines" in state).toBe(false);
  expect("fullControl" in state).toBe(false);
});

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { expect, test, vi } from "vitest";
import { startPrefsFeed, usePrefs } from "./prefs";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("../lib/workspace-ipc", () => ({ hasTauri: () => true, workspaceIpc: {} }));

test("preferences use one credential-free startup read and one listener", async () => {
  vi.mocked(listen).mockResolvedValue(() => {});
  vi.mocked(invoke).mockResolvedValue({ agent: { fullControl: true } });
  await Promise.all([startPrefsFeed(), startPrefsFeed()]);

  expect(invoke).toHaveBeenCalledExactlyOnceWith("settings_read");
  expect(listen).toHaveBeenCalledExactlyOnceWith("settings:changed", expect.any(Function));
  expect(usePrefs.getState().fullControl).toBe(true);

  vi.mocked(invoke).mockResolvedValue({ agent: { fullControl: false } });
  const callback = vi.mocked(listen).mock.calls[0]?.[1];
  if (!callback) throw new Error("preferences listener not registered");
  callback({ event: "settings:changed", id: 0, payload: null });
  await vi.waitFor(() => expect(usePrefs.getState().fullControl).toBe(false));
  expect(vi.mocked(invoke).mock.calls).toEqual([["settings_read"], ["settings_read"]]);
});

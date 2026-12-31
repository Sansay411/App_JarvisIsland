import { afterEach, describe, expect, it, vi } from "vitest";

const calls: Array<[string, unknown]> = [];
let taken = true;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: unknown) => {
    calls.push([cmd, args]);
    return cmd === "agent_add" ? taken : null;
  },
}));
vi.stubGlobal("document", { activeElement: null });
vi.stubGlobal("HTMLElement", class {});
vi.stubGlobal("window", { ...globalThis, __TAURI_INTERNALS__: {} });

const { useAsk, readingMs } = await import("./ask");
const { useAgent } = await import("./agent");

afterEach(() => {
  calls.length = 0;
  useAsk.setState({ text: "", mentions: [], from: null });
  useAgent.setState({ activeTurn: null, items: [] });
});

describe("the island's chat", () => {
  it("gives the keyboard back and points at the window before the request goes out", async () => {
    useAsk.getState().setText("закрой @Figma");
    useAsk.getState().mention({ kind: "window", label: "Figma", hwnd: 42 });
    await useAsk.getState().send();
    expect(calls.map((c) => c[0])).toEqual(["island_end_input", "ask_point", "agent_send"]);
    expect(calls[1]![1]).toEqual({ windows: [42] });
    expect(calls[2]![1]).toMatchObject({ text: "закрой «Figma»" });
    expect(useAsk.getState()).toMatchObject({ text: "", from: 0 });
  });

  it("adds words to a running task and keeps them when it takes no more", async () => {
    useAgent.setState({ activeTurn: "t" });
    useAsk.getState().setText("и побыстрее");
    await useAsk.getState().send();
    expect(calls).toEqual([["agent_add", { text: "и побыстрее" }]]);
    expect(useAgent.getState().items).toHaveLength(1);
    taken = false;
    useAsk.getState().setText("ещё одно");
    await useAsk.getState().send();
    expect(useAsk.getState().text).toBe("ещё одно");
  });

  it("holds an answer long enough to read it", () => {
    expect(readingMs("Готово.")).toBeLessThan(6_000);
    expect(readingMs("x".repeat(5_000))).toBe(22_000);
  });
});

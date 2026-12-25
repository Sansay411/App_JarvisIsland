import { afterEach, describe, expect, it, vi } from "vitest";
import { endInlineInput, islandInputHandlers, resolveMode, resolveOverlayMode, useIsland } from "./island";
import { ipc } from "../lib/ipc";
import { endInlineInput, resolveMode, useIsland } from "./island";

vi.mock("../lib/ipc", () => ({ ipc: { island: { beginInput: vi.fn(), endInput: vi.fn() } } }));

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

describe("pinned island", () => {
  it("stays open without the pointer and only the pin closes it", () => {
    vi.stubGlobal("localStorage", { getItem: vi.fn(), setItem: vi.fn() });
    useIsland.setState({
      pinned: false,
      hovered: false,
      inputFocused: false,
      dragOver: false,
      voiceOpen: false,
      workspaceOpen: false,
      clipsOpen: false,
    });
    useIsland.getState().togglePinned();
    expect(resolveMode(useIsland.getState())).toBe("peek");
    // The pointer leaving changes nothing while pinned.
    useIsland.getState().set({ hovered: false });
    expect(resolveMode(useIsland.getState())).toBe("peek");
    // Voice and the workspace still take over, and give the pinned deck back.
    useIsland.getState().set({ voiceOpen: true });
    expect(resolveMode(useIsland.getState())).toBe("voice");
    useIsland.getState().set({ voiceOpen: false });
    expect(resolveMode(useIsland.getState())).toBe("peek");
    useIsland.getState().togglePinned();
    expect(resolveMode(useIsland.getState())).toBe("compact");
    expect(localStorage.setItem).toHaveBeenLastCalledWith("jarvis.islandPinned", "0");
  });
});

describe("inline input Escape", () => {
  it("blurs before releasing native input and collapses", async () => {
    vi.stubGlobal("window", { clearTimeout: vi.fn() });
    useIsland.setState({ inputFocused: true, hovered: true });
    const blur = vi.fn();
    vi.mocked(ipc.island.endInput).mockImplementation(async () => {
      expect(blur).toHaveBeenCalledOnce();
      expect(resolveMode(useIsland.getState())).toBe("compact");
    });
    await endInlineInput(blur);
    expect(ipc.island.endInput).toHaveBeenCalledWith(true);
  });

  it("handles an already blurred input", async () => {
    vi.stubGlobal("window", { clearTimeout: vi.fn() });
    useIsland.setState({ inputFocused: false, hovered: false });
    await endInlineInput(() => {});
    expect(useIsland.getState().inputFocused).toBe(false);
  });

  it("still clears input state if native focus restoration fails", async () => {
    vi.stubGlobal("window", { clearTimeout: vi.fn() });
    useIsland.setState({ inputFocused: true, hovered: true });
    vi.mocked(ipc.island.endInput).mockRejectedValueOnce(new Error("native failure"));
    await expect(endInlineInput(() => {})).rejects.toThrow("native failure");
    expect(resolveMode(useIsland.getState())).toBe("compact");
  });
});

describe("area pick invited voice", () => {
  it("keeps workspace visible while voice is auto-listening for a picked area", () => {
    expect(
      resolveMode({
        hovered: false,
        dragOver: false,
        workspaceOpen: true,
        voiceOpen: true,
        clipsOpen: false,
        inputFocused: false,
        areaVoiceInvited: true,
      }),
    ).toBe("workspace");
    expect(
      resolveMode({
        hovered: false,
        dragOver: false,
        workspaceOpen: true,
        voiceOpen: true,
        clipsOpen: false,
        inputFocused: false,
        areaVoiceInvited: false,
      }),
    ).toBe("voice");
  });
});

describe("updateCard overlay mode", () => {
  const baseState = {
    hovered: false,
    dragOver: false,
    workspaceOpen: false,
    voiceOpen: false,
    clipsOpen: false,
    inputFocused: false,
    pinned: false,
  };

  it("stays in hello mode while hovered or pinned and returns after dismissal", () => {
    const compactBase = resolveMode(baseState);
    expect(compactBase).toBe("compact");
    expect(resolveOverlayMode(compactBase, { updateCard: true })).toBe("hello");
    expect(resolveOverlayMode(compactBase, { updateCard: false })).toBe("compact");

    const hoveredBase = resolveMode({ ...baseState, hovered: true });
    expect(hoveredBase).toBe("peek");
    expect(resolveOverlayMode(hoveredBase, { updateCard: true, inputFocused: false })).toBe("hello");
    expect(resolveOverlayMode(hoveredBase, { updateCard: false, inputFocused: false })).toBe("peek");

    const pinnedBase = resolveMode({ ...baseState, pinned: true });
    expect(pinnedBase).toBe("peek");
    expect(resolveOverlayMode(pinnedBase, { updateCard: true, inputFocused: false })).toBe("hello");
    expect(resolveOverlayMode(pinnedBase, { updateCard: false, inputFocused: false })).toBe("peek");
  });

  it("yields to peek while an inline input is focused", () => {
    const focusedBase = resolveMode({ ...baseState, inputFocused: true });
    expect(focusedBase).toBe("peek");
    expect(resolveOverlayMode(focusedBase, { updateCard: true, inputFocused: true })).toBe("peek");
    expect(resolveOverlayMode(resolveMode({ ...baseState, hovered: true, inputFocused: true }), { updateCard: true, inputFocused: true })).toBe("peek");
  });

  it("yields to higher-priority modes and overlays", () => {
    expect(resolveOverlayMode(resolveMode({ ...baseState, dragOver: true }), { updateCard: true })).toBe("drop");
    expect(resolveOverlayMode("peek", { updateCard: true, secretPrompt: true })).toBe("secret");
    expect(resolveOverlayMode("peek", { updateCard: true, filesOpen: true })).toBe("files");
    expect(resolveOverlayMode("peek", { updateCard: true, weatherCard: true })).toBe("weather");
    expect(resolveOverlayMode(resolveMode({ ...baseState, voiceOpen: true }), { updateCard: true })).toBe("voice");
    expect(resolveOverlayMode("peek", { updateCard: true, alerting: true })).toBe("notice");
    expect(resolveOverlayMode("peek", { updateCard: true, eventCard: true })).toBe("event");
    expect(resolveOverlayMode(resolveMode({ ...baseState, workspaceOpen: true }), { updateCard: true })).toBe("workspace");
    expect(resolveOverlayMode(resolveMode({ ...baseState, clipsOpen: true }), { updateCard: true })).toBe("clips");
  });

  it("keeps passive banners and growth moments compact-only", () => {
    expect(resolveOverlayMode("compact", { helloCard: true })).toBe("hello");
    expect(resolveOverlayMode("peek", { helloCard: true })).toBe("peek");
    expect(resolveOverlayMode("compact", { greetCard: true })).toBe("hello");
    expect(resolveOverlayMode("peek", { greetCard: true })).toBe("peek");
    expect(resolveOverlayMode("compact", { momentCard: true })).toBe("moment");
    expect(resolveOverlayMode("peek", { momentCard: true })).toBe("peek");
    expect(resolveOverlayMode("peek", { helloCard: true, updateCard: true, inputFocused: false })).toBe("hello");
  });
});

describe("islandInputHandlers", () => {
  it("sets inputFocused, calls beginInput on focus, and releases via endInput(true) after 90ms on blur", () => {
    vi.useFakeTimers();
    vi.stubGlobal("window", { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout });
    useIsland.setState({
      inputFocused: false,
      hovered: false,
      pinned: false,
      dragOver: false,
      voiceOpen: false,
      workspaceOpen: false,
      clipsOpen: false,
      clipsKeyboard: false,
    });

    const handlers = islandInputHandlers();
    handlers.onFocus();
    expect(useIsland.getState().inputFocused).toBe(true);
    expect(resolveMode(useIsland.getState())).toBe("peek");
    expect(ipc.island.beginInput).toHaveBeenCalledOnce();

    handlers.onBlur();
    vi.advanceTimersByTime(89);
    expect(useIsland.getState().inputFocused).toBe(true);
    expect(ipc.island.endInput).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1);
    expect(useIsland.getState().inputFocused).toBe(false);
    expect(resolveMode(useIsland.getState())).toBe("compact");
    expect(ipc.island.endInput).toHaveBeenCalledWith(true);
  });

  it("cancels the 90ms blur release when refocused before timeout elapses", () => {
    vi.useFakeTimers();
    vi.stubGlobal("window", { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout });
    useIsland.setState({
      inputFocused: false,
      hovered: false,
      pinned: false,
      dragOver: false,
      voiceOpen: false,
      workspaceOpen: false,
      clipsOpen: false,
      clipsKeyboard: false,
    });

    const handlers = islandInputHandlers();
    handlers.onFocus();
    handlers.onBlur();
    vi.advanceTimersByTime(50);
    handlers.onFocus();
    vi.advanceTimersByTime(100);

    expect(useIsland.getState().inputFocused).toBe(true);
    expect(ipc.island.beginInput).toHaveBeenCalledTimes(2);
    expect(ipc.island.endInput).not.toHaveBeenCalled();

    // Clean up module-level focus count.
    handlers.onBlur();
    vi.advanceTimersByTime(90);
    expect(useIsland.getState().inputFocused).toBe(false);
    expect(ipc.island.endInput).toHaveBeenCalledWith(true);
  });

  it("clears inputFocused without calling endInput while workspace is open", () => {
    vi.useFakeTimers();
    vi.stubGlobal("window", { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout });
    useIsland.setState({
      inputFocused: false,
      hovered: false,
      pinned: false,
      dragOver: false,
      voiceOpen: false,
      workspaceOpen: true,
      clipsOpen: false,
      clipsKeyboard: false,
    });

    const handlers = islandInputHandlers();
    handlers.onFocus();
    handlers.onBlur();
    vi.advanceTimersByTime(90);

    expect(useIsland.getState().inputFocused).toBe(false);
    expect(ipc.island.endInput).not.toHaveBeenCalled();
  });
});

describe("sub-deck lastTopDeck tracking", () => {
  it("remembers the prior top-level tab when opening sound or activity", () => {
    useIsland.setState({ peekDeck: "nook", lastTopDeck: "nook" });
    useIsland.getState().setDeck("focus");
    expect(useIsland.getState().lastTopDeck).toBe("focus");

    useIsland.getState().setDeck("sound");
    expect(useIsland.getState().peekDeck).toBe("sound");
    expect(useIsland.getState().lastTopDeck).toBe("focus");

    useIsland.getState().setDeck("growth");
    expect(useIsland.getState().lastTopDeck).toBe("growth");

    useIsland.getState().setDeck("activity");
    expect(useIsland.getState().peekDeck).toBe("activity");
    expect(useIsland.getState().lastTopDeck).toBe("growth");

    // Switching from one sub-deck directly to another preserves the last top-level tab.
    useIsland.getState().setDeck("sound");
    expect(useIsland.getState().peekDeck).toBe("sound");
    expect(useIsland.getState().lastTopDeck).toBe("growth");
  });
});

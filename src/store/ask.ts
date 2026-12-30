// The chat on the island: the line being typed, the conversation shown over it
// and when the island opens by itself with an answer.

import { invoke } from "@tauri-apps/api/core";
import { useEffect } from "react";
import { create } from "zustand";
import { compose, type Mention } from "../island/ask/tokens";
import { hasTauri } from "../lib/workspace-ipc";
import { useAgent } from "./agent";
import { giveKeyboardBack, useIsland } from "./island";

interface AskStore {
  text: string;
  mentions: Mention[];
  /** Position in the chat where the shown conversation begins; `null`: closed. */
  from: number | null;
  /** Measured height of the conversation. */
  height: number;
  setText: (text: string) => void;
  mention: (m: Mention) => void;
  /** Send the line, or words of an action. */
  send: (words?: string) => Promise<void>;
  close: () => void;
}

export const useAsk = create<AskStore>((set, get) => ({
  text: "",
  mentions: [],
  from: null,
  height: 0,
  setText: (text) => set(text.trim() ? { text } : { text, mentions: [] }),
  mention: (m) => set((s) => ({ mentions: [...s.mentions.filter((x) => x.label !== m.label), m] })),
  send: async (words) => {
    const typed = words ?? get().text;
    const { text, windows, files } = compose(typed, words === undefined ? get().mentions : []);
    if (!text) return;
    const agent = useAgent.getState();
    const from = Math.min(get().from ?? agent.items.length, agent.items.length);
    if (agent.activeTurn) {
      // Said while he works: he reads it with his next step.
      const taken = hasTauri() && (await invoke<boolean>("agent_add", { text }).catch(() => false));
      if (!taken) return;
      useAgent.setState((s) => ({
        items: [...s.items, { kind: "user", id: `add${Date.now()}`, text, attachments: [] }],
      }));
      set({ text: "", mentions: [], from });
      return;
    }
    set({ text: "", mentions: [], from });
    // Keys and clicks of the task must land in the user's window, not here.
    await giveKeyboardBack();
    if (hasTauri()) await invoke("ask_point", { windows }).catch(() => {});
    const sent = await useAgent.getState().send(text, files);
    if (!sent.ok && sent.reason === "busy") set({ text: typed });
  },
  close: () => set({ from: null }),
}));

/** How long an answer that opened the island by itself stays: time to read it. */
export function readingMs(text: string): number {
  return Math.min(22_000, 5_000 + text.length * 45);
}

/** An answer or a question of the island's chat opens the island when the
 *  pointer has left it meanwhile. */
export function useAskAnswers() {
  const open = useAsk((s) => s.from !== null);
  const busy = useAgent((s) => s.activeTurn !== null);
  const awaiting = useAgent((s) => s.awaitingCount > 0);

  useEffect(() => {
    if (!open) return;
    if (awaiting) {
      useIsland.setState({ answerOpen: true });
      return () => useIsland.setState({ answerOpen: false });
    }
    if (busy) {
      return () => {
        // The turn has just ended.
        const { items } = useAgent.getState();
        const last = items[items.length - 1];
        const text = last && "text" in last ? last.text : "";
        if (!text || useIsland.getState().pointerInside) return;
        useIsland.setState({ answerOpen: true });
        window.clearTimeout(timer);
        timer = window.setTimeout(() => useIsland.setState({ answerOpen: false }), readingMs(text));
      };
    }
  }, [open, busy, awaiting]);

  const here = useIsland((s) => s.pointerInside || s.inputFocused || s.answerOpen);
  useEffect(() => {
    if (!open || busy || awaiting || here) return;
    const t = window.setTimeout(() => useAsk.getState().close(), LEAVE_MS);
    return () => window.clearTimeout(t);
  }, [open, busy, awaiting, here]);
}
let timer: number | undefined;

/** A finished conversation leaves the island this long after the user did. */
const LEAVE_MS = 60_000;

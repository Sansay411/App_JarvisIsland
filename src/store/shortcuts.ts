// Startup & post-save global shortcut conflicts (`shortcuts:problems`).
// The island shows a dismissible conflict card when any configured shortcut
// failed to register, and hides it automatically once resolved in Settings.

import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { ipc, isTauri, on } from "../lib/ipc";
import type { ShortcutProblem } from "../lib/types";

export function problemsSignature(problems: ShortcutProblem[]): string {
  return problems.map((p) => `${p.action}:${p.shortcut}:${p.reason}`).join("|");
}

interface ShortcutsStore {
  problems: ShortcutProblem[];
  /** Whether the island conflict card is currently visible. */
  card: boolean;
  /** Signature of the last problem set the user dismissed. */
  dismissedKey: string | null;
  setProblems: (problems: ShortcutProblem[]) => void;
  dismiss: () => void;
  openSettings: () => Promise<void>;
}

export const useShortcuts = create<ShortcutsStore>((set, get) => ({
  problems: [],
  card: false,
  dismissedKey: null,
  setProblems: (problems) => {
    if (problems.length === 0) {
      set({ problems: [], card: false, dismissedKey: null });
      return;
    }
    const sig = problemsSignature(problems);
    const dismissed = get().dismissedKey === sig;
    set({ problems, card: !dismissed });
  },
  dismiss: () => {
    const problems = get().problems;
    set({ card: false, dismissedKey: problems.length > 0 ? problemsSignature(problems) : null });
  },
  openSettings: async () => {
    get().dismiss();
    await ipc.settings.open({ section: "general", focus: "shortcuts" });
  },
}));

export async function startShortcutsFeed() {
  if (!isTauri()) return;
  await on("shortcuts:problems", (problems) => {
    useShortcuts.getState().setProblems(Array.isArray(problems) ? problems : []);
  });
  try {
    const problems = await invoke<ShortcutProblem[]>("shortcut_problems");
    useShortcuts.getState().setProblems(Array.isArray(problems) ? problems : []);
  } catch {
    /* backend also pushes shortcuts:problems on island_frontend_ready */
  }
}

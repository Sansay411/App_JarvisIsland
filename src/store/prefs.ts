// UI-relevant preferences mirrored from native settings.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { DEFAULT_SKIN, normalizeSkin, type SkinId } from "../island/skins/types";
import { hasTauri, workspaceIpc } from "../lib/workspace-ipc";
import { type BoardLook, normalizeLook } from "../widgets/model";

export interface Prefs {
  reduceMotion: boolean;
  workspaceShortcut: string;
  fullControl: boolean;
  autoSpeakReplies: boolean;
  /** Minutes before a calendar event the island shows it; 0 = off. */
  islandRemind: number;
  /** Visual look for JARVIS's eyes and island accents. */
  skin: SkinId;
  /** How the widgets of the island look, or that they are hidden. */
  board: BoardLook;
  setFullControl: (enabled: boolean) => Promise<boolean>;
  setAutoSpeakReplies: (enabled: boolean) => Promise<boolean>;
  setSkin: (skin: SkinId) => void;
  setBoard: (board: BoardLook) => Promise<void>;
}

export const usePrefs = create<Prefs>((set) => ({
  reduceMotion: false,
  workspaceShortcut: "Ctrl+Alt+J",
  fullControl: false,
  autoSpeakReplies: false,
  islandRemind: 10,
  skin: DEFAULT_SKIN,
  board: "cards",

  setSkin: (skin: SkinId) => set({ skin: normalizeSkin(skin) }),

  setBoard: async (board) => {
    set({ board });
    if (!hasTauri()) return;
    try {
      const settings = await invoke<Record<string, unknown>>("settings_read");
      const appearance = (settings.appearance as Record<string, unknown> | undefined) ?? {};
      await invoke("settings_save", { settings: { ...settings, appearance: { ...appearance, board } } });
    } catch {
      await load();
    }
  },

  setFullControl: async (enabled: boolean) => {
    set({ fullControl: enabled });
    const result = await workspaceIpc.agent.setFullControl(enabled);
    set({ fullControl: result });
    return result;
  },

  setAutoSpeakReplies: async (enabled: boolean) => {
    set({ autoSpeakReplies: enabled });
    if (hasTauri()) {
      try {
        const settings = await invoke<Record<string, unknown>>("settings_read");
        if (settings) {
          const voice = (settings.voice as Record<string, unknown> | undefined) ?? {};
          const next = {
            ...settings,
            voice: {
              ...voice,
              autoSpeakReplies: enabled,
            },
          };
          await invoke("settings_save", { settings: next });
        }
      } catch {
        /* local state stays updated */
      }
    }
    return enabled;
  },
}));

async function load() {
  if (!hasTauri()) return;
  try {
    const settings = await invoke<{
      reduceMotion?: boolean;
      shortcuts?: { workspace?: string };
      agent?: { fullControl?: boolean };
      voice?: { autoSpeakReplies?: boolean };
      planner?: { islandRemind?: number };
      appearance?: { skin?: string; board?: string };
    }>("settings_read");
    if (settings) {
      usePrefs.setState({
        reduceMotion: !!settings.reduceMotion,
        workspaceShortcut: settings.shortcuts?.workspace ?? "Ctrl+Alt+J",
        fullControl: !!settings.agent?.fullControl,
        autoSpeakReplies: !!settings.voice?.autoSpeakReplies,
        islandRemind: settings.planner?.islandRemind ?? 10,
        skin: normalizeSkin(settings.appearance?.skin),
        board: normalizeLook(settings.appearance?.board),
      });
    }
  } catch {
    /* defaults stay */
  }
}

let started = false;

export async function startPrefsFeed() {
  if (started || !hasTauri()) return;
  started = true;
  try {
    await listen("settings:changed", () => void load());
  } catch {
    /* ignore */
  }
  await load();
}

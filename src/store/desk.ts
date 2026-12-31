// The user's everyday folders and newest pictures for «Полка». Asked for when
// the tab opens and not more often than twice a minute; the last answer stays
// on screen while the new one is on its way.

import { create } from "zustand";
import { ipc, isTauri } from "../lib/ipc";
import type { Desk, DeskFolder } from "../lib/types";

const FRESH_MS = 30_000;

interface DeskStore extends Desk {
  loadedAt: number;
  load: () => Promise<void>;
}

export const useDesk = create<DeskStore>((set, get) => ({
  folders: [],
  recent: [],
  loadedAt: 0,
  load: async () => {
    if (!isTauri() || Date.now() - get().loadedAt < FRESH_MS) return;
    set({ loadedAt: Date.now() });
    try {
      set(await ipc.hub.desk());
    } catch {
      // The folders stay as they were; the next opening asks again.
      set({ loadedAt: 0 });
    }
  },
}));

export const FOLDER_NAME: Record<DeskFolder["id"], string> = {
  screenshots: "Скриншоты",
  downloads: "Загрузки",
  desktop: "Рабочий стол",
  documents: "Документы",
};

/** How much is in a folder, for its card: «25 шт», «пусто». */
export function folderCount(f: Pick<DeskFolder, "count" | "more">): string {
  if (f.count === null) return "открыть";
  return f.count === 0 ? "пусто" : `${f.count}${f.more ? "+" : ""} шт`;
}

/** The same with the last change, for the hint: «25 шт, 14:19», «1204 шт, вчера». */
export function folderNote(f: Pick<DeskFolder, "count" | "more" | "changed">, now: Date): string {
  const count = folderCount(f);
  if (!f.count || !f.changed) return count;
  const at = new Date(f.changed);
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const when =
    f.changed >= midnight
      ? at.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })
      : f.changed >= midnight - 86_400_000
        ? "вчера"
        : at.toLocaleDateString("ru-RU", { day: "numeric", month: "short" }).replace(".", "");
  return `${count}, ${when}`;
}

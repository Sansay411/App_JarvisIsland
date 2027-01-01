// The user's widgets, mirrored from the native list (`widgets/mod.rs`).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { isTauri } from "../lib/ipc";
import { kindOf } from "../widgets/kinds";
import type { NewWidget, Widget, WidgetPatch } from "../widgets/model";

export const widgetIpc = {
  list: () => invoke<Widget[]>("widgets_list"),
  get: (id: string) => invoke<Widget>("widget_get", { id }),
  create: (input: NewWidget) => invoke<Widget>("widget_create", { input }),
  update: (id: string, patch: WidgetPatch) => invoke<Widget>("widget_update", { id, patch }),
  remove: (id: string) => invoke<void>("widget_delete", { id }),
  reorder: (ids: string[]) => invoke<void>("widgets_reorder", { ids }),
  menu: (id: string) => invoke<void>("widget_menu", { id }),
  saveData: (id: string, data: unknown) => invoke<void>("widget_save_data", { id, data }),
  report: (id: string, rev: number, error: string | null) => invoke<void>("widget_report", { id, rev, error }),
};

interface WidgetsStore {
  list: Widget[];
  /** The board of the island is being arranged. */
  editing: boolean;
  setEditing: (editing: boolean) => void;
  load: () => Promise<void>;
  add: (input: NewWidget) => Promise<Widget>;
  change: (id: string, patch: WidgetPatch) => Promise<void>;
  remove: (id: string) => Promise<void>;
  /** New order of some of the widgets; the others stay behind them. */
  reorder: (ids: string[]) => Promise<void>;
}

const FIRST = (kind: "player" | "day" | "weather" | "focus", size: Widget["size"]): Widget => ({
  id: kind,
  kind,
  title: kindOf(kind)!.label,
  place: "island",
  size,
  shown: true,
  color: "graphite",
  onTop: false,
  locked: false,
  config: null,
  hosts: [],
  net: false,
  rev: 0,
  src: "",
});

export const useWidgets = create<WidgetsStore>((set, get) => ({
  // The board a new user has: drawn at once, the real list follows.
  list: [FIRST("player", "m"), FIRST("day", "l"), FIRST("weather", "s"), FIRST("focus", "s")],
  editing: false,
  setEditing: (editing) => set({ editing }),

  load: async () => {
    if (!isTauri()) return;
    set({ list: await widgetIpc.list() });
  },

  add: async (input) => {
    const fresh = { ...kindOf(input.kind)?.fresh, title: kindOf(input.kind)?.label ?? "Виджет", ...input };
    if (isTauri()) return widgetIpc.create(fresh);
    const made: Widget = { ...FIRST("player", "m"), ...fresh, id: `qa-${Date.now()}` };
    set((s) => ({ list: [...s.list, made] }));
    return made;
  },

  change: async (id, patch) => {
    // On screen at once; a refusal brings the real list back.
    set((s) => ({ list: s.list.map((w) => (w.id === id ? { ...w, ...patch } : w)) }));
    if (!isTauri()) return;
    try {
      await widgetIpc.update(id, patch);
    } catch (e) {
      await get().load();
      throw e;
    }
  },

  remove: async (id) => {
    set((s) => ({ list: s.list.filter((w) => w.id !== id) }));
    if (!isTauri()) return;
    try {
      await widgetIpc.remove(id);
    } catch (e) {
      await get().load();
      throw e;
    }
  },

  reorder: async (ids) => {
    const at = (w: Widget) => (ids.includes(w.id) ? ids.indexOf(w.id) : ids.length);
    set((s) => ({ list: [...s.list].sort((a, b) => at(a) - at(b)) }));
    if (isTauri()) await widgetIpc.reorder(ids).catch(() => get().load());
  },
}));

let fed = false;

export async function startWidgetsFeed() {
  if (fed || !isTauri()) return;
  fed = true;
  await listen<unknown>("widgets:changed", () => void useWidgets.getState().load());
  await useWidgets.getState().load();
}

// The shelf list after files were added: the added items go first, and
// everything that was already there stays (Rust returns only the added ones).

import type { ShelfItem } from "./types";

export function mergeShelf(prev: ShelfItem[], added: ShelfItem[]): ShelfItem[] {
  const ids = new Set(added.map((i) => i.id));
  return [...added, ...prev.filter((i) => !ids.has(i.id))];
}

export interface ShelfSelection {
  ids: Set<string>;
  anchorId: string | null;
}

export const EMPTY_SHELF_SELECTION: ShelfSelection = {
  ids: new Set(),
  anchorId: null,
};

export interface SelectModifiers {
  shift?: boolean;
  toggle?: boolean;
}

/** Update multi-select state on tile click (plain, Ctrl/Cmd toggle, or Shift range). */
export function selectShelfItem(
  sel: ShelfSelection,
  shelf: readonly ShelfItem[],
  id: string,
  mod: SelectModifiers = {},
): ShelfSelection {
  const targetIdx = shelf.findIndex((i) => i.id === id);
  if (targetIdx === -1) return sel;

  if (mod.shift) {
    const anchorIdx = sel.anchorId ? shelf.findIndex((i) => i.id === sel.anchorId) : -1;
    if (anchorIdx === -1) {
      return { ids: new Set([id]), anchorId: id };
    }
    const lo = Math.min(anchorIdx, targetIdx);
    const hi = Math.max(anchorIdx, targetIdx);
    const nextIds = mod.toggle ? new Set(sel.ids) : new Set<string>();
    for (let i = lo; i <= hi; i++) {
      nextIds.add(shelf[i]!.id);
    }
    return { ids: nextIds, anchorId: sel.anchorId };
  }

  if (mod.toggle) {
    const nextIds = new Set(sel.ids);
    if (nextIds.has(id)) {
      nextIds.delete(id);
      const nextAnchor =
        sel.anchorId && sel.anchorId !== id && nextIds.has(sel.anchorId)
          ? sel.anchorId
          : (shelf.find((i) => nextIds.has(i.id))?.id ?? null);
      return { ids: nextIds, anchorId: nextAnchor };
    }
    nextIds.add(id);
    return { ids: nextIds, anchorId: id };
  }

  return { ids: new Set([id]), anchorId: id };
}

export function selectAllShelf(shelf: readonly ShelfItem[]): ShelfSelection {
  if (shelf.length === 0) return clearShelfSelection();
  return {
    ids: new Set(shelf.map((i) => i.id)),
    anchorId: shelf[0]!.id,
  };
}

export function clearShelfSelection(): ShelfSelection {
  return { ids: new Set(), anchorId: null };
}

/** Remove IDs that are no longer present in `shelf`, preserving referential stability when unchanged. */
export function pruneShelfSelection(sel: ShelfSelection, shelf: readonly ShelfItem[]): ShelfSelection {
  if (sel.ids.size === 0 && sel.anchorId === null) return sel;
  const present = new Set(shelf.map((i) => i.id));
  let changed = false;
  const nextIds = new Set<string>();
  for (const id of sel.ids) {
    if (present.has(id)) {
      nextIds.add(id);
    } else {
      changed = true;
    }
  }
  const nextAnchor =
    sel.anchorId && nextIds.has(sel.anchorId)
      ? sel.anchorId
      : (shelf.find((i) => nextIds.has(i.id))?.id ?? null);
  if (nextAnchor !== sel.anchorId) changed = true;
  return changed ? { ids: nextIds, anchorId: nextAnchor } : sel;
}

/** Selected shelf items in shelf order. */
export function selectedShelfItems(shelf: readonly ShelfItem[], selectedIds: ReadonlySet<string>): ShelfItem[] {
  if (selectedIds.size === 0) return [];
  return shelf.filter((i) => selectedIds.has(i.id));
}

/** Existing file paths only (excludes missing files and non-file items). */
export function existingFilePaths(items: readonly ShelfItem[]): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const item of items) {
    if (item.kind === "file" && item.exists && !seen.has(item.value)) {
      seen.add(item.value);
      out.push(item.value);
    }
  }
  return out;
}

/** File paths to drag out when initiating a native drag on `item`. */
export function dragOutPathsForItem(
  item: ShelfItem,
  shelf: readonly ShelfItem[],
  selectedIds: ReadonlySet<string>,
): string[] {
  if (item.kind !== "file" || !item.exists) return [];
  if (selectedIds.has(item.id)) {
    return existingFilePaths(selectedShelfItems(shelf, selectedIds));
  }
  return [item.value];
}

/** Existing file targets for the Telegram tile: selected existing files, or the newest existing file when nothing is selected. */
export function telegramTargets(shelf: readonly ShelfItem[], selectedIds: ReadonlySet<string>): ShelfItem[] {
  if (selectedIds.size > 0) {
    return selectedShelfItems(shelf, selectedIds).filter((i) => i.kind === "file" && i.exists);
  }
  const first = shelf.find((i) => i.kind === "file" && i.exists);
  return first ? [first] : [];
}

/** Split selected shelf items into file attachments and a combined text/URL prompt for Jarvis chat. */
export function buildBatchChatPayload(items: readonly ShelfItem[]): {
  files: Array<{ path: string; name: string }>;
  textPrompt: string | null;
} {
  const files: Array<{ path: string; name: string }> = [];
  const seenPaths = new Set<string>();
  const notes: string[] = [];

  for (const item of items) {
    if (item.kind === "file") {
      if (item.exists && !seenPaths.has(item.value)) {
        seenPaths.add(item.value);
        files.push({ path: item.value, name: item.label });
      }
    } else if (item.value.trim()) {
      notes.push(item.value);
    }
  }

  let textPrompt: string | null = null;
  if (notes.length === 1) {
    textPrompt = `Разбери этот материал с полки:\n\n${notes[0]}`;
  } else if (notes.length > 1) {
    textPrompt = `Разбери эти материалы с полки:\n\n${notes.join("\n\n")}`;
  }

  return { files, textPrompt };
}

/** Russian pluralized file count label for Telegram caption & tooltips. */
export function formatFileCount(count: number): string {
  const n = Math.abs(Math.trunc(count));
  const mod100 = n % 100;
  const mod10 = n % 10;
  if (mod100 >= 11 && mod100 <= 14) return `${n} файлов`;
  if (mod10 === 1) return `${n} файл`;
  if (mod10 >= 2 && mod10 <= 4) return `${n} файла`;
  return `${n} файлов`;
}


import { describe, expect, it } from "vitest";
import { isSafeHttpUrl } from "./ipc";
import {
  buildBatchChatPayload,
  clearShelfSelection,
  dragOutPathsForItem,
  EMPTY_SHELF_SELECTION,
  existingFilePaths,
  formatFileCount,
  mergeShelf,
  pruneShelfSelection,
  selectAllShelf,
  selectShelfItem,
  telegramTargets,
} from "./shelf";
import type { ShelfItem } from "./types";

const item = (id: string, kind = "file", opts: Partial<ShelfItem> = {}): ShelfItem => ({
  id,
  kind,
  label: opts.label ?? id,
  value: opts.value ?? id,
  subtitle: "",
  sizeBytes: null,
  exists: opts.exists ?? true,
  pinned: false,
  createdAt: "",
});

describe("mergeShelf", () => {
  it("keeps what was on the shelf when files are added", () => {
    const prev = [item("text-1", "text")];
    const next = mergeShelf(prev, [item("img-1")]);
    expect(next.map((i) => i.id)).toEqual(["img-1", "text-1"]);
  });

  it("moves a re-added file to the front without duplicating it", () => {
    const prev = [item("a"), item("b"), item("c")];
    const next = mergeShelf(prev, [item("c")]);
    expect(next.map((i) => i.id)).toEqual(["c", "a", "b"]);
  });
});

describe("shelf multi-select state transitions", () => {
  const shelf = [
    item("f1", "file", { value: "C:\\a.png" }),
    item("f2", "file", { value: "C:\\b.png" }),
    item("f3", "file", { value: "C:\\c.png", exists: false }),
    item("t1", "text", { value: "Quick note" }),
    item("u1", "url", { value: "https://example.com" }),
  ];

  it("plain click selects a single tile and sets anchor", () => {
    const s1 = selectShelfItem(EMPTY_SHELF_SELECTION, shelf, "f1");
    expect([...s1.ids]).toEqual(["f1"]);
    expect(s1.anchorId).toBe("f1");

    const s2 = selectShelfItem(s1, shelf, "t1");
    expect([...s2.ids]).toEqual(["t1"]);
    expect(s2.anchorId).toBe("t1");
  });

  it("Ctrl/Cmd+click toggles tiles in and out of selection", () => {
    let sel = selectShelfItem(EMPTY_SHELF_SELECTION, shelf, "f1");
    sel = selectShelfItem(sel, shelf, "f2", { toggle: true });
    sel = selectShelfItem(sel, shelf, "t1", { toggle: true });
    expect([...sel.ids]).toEqual(["f1", "f2", "t1"]);
    expect(sel.anchorId).toBe("t1");

    sel = selectShelfItem(sel, shelf, "t1", { toggle: true });
    expect([...sel.ids]).toEqual(["f1", "f2"]);
    expect(sel.anchorId).toBe("f1");

    sel = selectShelfItem(sel, shelf, "f1", { toggle: true });
    sel = selectShelfItem(sel, shelf, "f2", { toggle: true });
    expect(sel.ids.size).toBe(0);
    expect(sel.anchorId).toBeNull();
  });

  it("Shift+click selects a contiguous range forward and backward from the anchor", () => {
    const start = selectShelfItem(EMPTY_SHELF_SELECTION, shelf, "f1");
    const forward = selectShelfItem(start, shelf, "t1", { shift: true });
    expect([...forward.ids]).toEqual(["f1", "f2", "f3", "t1"]);
    expect(forward.anchorId).toBe("f1");

    // Changing range from a later anchor backward
    const mid = selectShelfItem(EMPTY_SHELF_SELECTION, shelf, "t1");
    const backward = selectShelfItem(mid, shelf, "f2", { shift: true });
    expect([...backward.ids]).toEqual(["f2", "f3", "t1"]);
    expect(backward.anchorId).toBe("t1");
  });

  it("Shift+click without an anchor selects just the clicked tile", () => {
    const sel = selectShelfItem(EMPTY_SHELF_SELECTION, shelf, "f2", { shift: true });
    expect([...sel.ids]).toEqual(["f2"]);
    expect(sel.anchorId).toBe("f2");
  });

  it("selectAllShelf and clearShelfSelection select/clear all items", () => {
    const all = selectAllShelf(shelf);
    expect(all.ids.size).toBe(shelf.length);
    expect(all.anchorId).toBe("f1");

    const cleared = clearShelfSelection();
    expect(cleared.ids.size).toBe(0);
    expect(cleared.anchorId).toBeNull();
  });

  it("pruneShelfSelection removes deleted IDs and updates stale anchor", () => {
    let sel = selectShelfItem(EMPTY_SHELF_SELECTION, shelf, "f1");
    sel = selectShelfItem(sel, shelf, "f2", { toggle: true });
    // Remove f2 (which is also the anchor)
    const remaining = shelf.filter((i) => i.id !== "f2");
    const pruned = pruneShelfSelection(sel, remaining);
    expect([...pruned.ids]).toEqual(["f1"]);
    expect(pruned.anchorId).toBe("f1");

    // Referential stability when nothing changed
    expect(pruneShelfSelection(pruned, remaining)).toBe(pruned);
  });
});

describe("batch path extraction & actions", () => {
  const f1 = item("f1", "file", { label: "one.png", value: "C:\\one.png" });
  const f2 = item("f2", "file", { label: "two.png", value: "C:\\two.png" });
  const f3 = item("f3", "file", { label: "three.pdf", value: "C:\\three.pdf" });
  const missing = item("f4", "file", { label: "gone.pdf", value: "C:\\gone.pdf", exists: false });
  const note = item("t1", "text", { value: "Remember to deploy" });
  const link = item("u1", "url", { value: "https://tauri.app" });
  const shelf = [f1, f2, f3, missing, note, link];

  it("existingFilePaths excludes missing files and non-file items", () => {
    expect(existingFilePaths(shelf)).toEqual(["C:\\one.png", "C:\\two.png", "C:\\three.pdf"]);
  });

  it("dragOutPathsForItem returns all selected existing file paths when dragging a selected file", () => {
    const selected = new Set(["f1", "f2", "f4", "t1"]);
    expect(dragOutPathsForItem(f1, shelf, selected)).toEqual(["C:\\one.png", "C:\\two.png"]);
  });

  it("dragOutPathsForItem returns only the dragged file when it is not in the selection", () => {
    const selected = new Set(["f1", "f2"]);
    expect(dragOutPathsForItem(f3, shelf, selected)).toEqual(["C:\\three.pdf"]);
  });

  it("dragOutPathsForItem returns empty for missing files and non-file items", () => {
    const selected = new Set(["f1", "f4", "t1"]);
    expect(dragOutPathsForItem(missing, shelf, selected)).toEqual([]);
    expect(dragOutPathsForItem(note, shelf, selected)).toEqual([]);
    expect(dragOutPathsForItem(link, shelf, selected)).toEqual([]);
  });

  it("telegramTargets filters mixed selections to existing files and falls back when nothing is selected", () => {
    // Mixed selection: 2 existing files + 1 missing file + 1 text note
    expect(telegramTargets(shelf, new Set(["f1", "f2", "f4", "t1"])).map((i) => i.value)).toEqual([
      "C:\\one.png",
      "C:\\two.png",
    ]);

    // Text-only selection disables Telegram
    expect(telegramTargets(shelf, new Set(["t1", "u1"]))).toEqual([]);

    // Empty selection falls back to the newest existing file
    expect(telegramTargets(shelf, new Set()).map((i) => i.id)).toEqual(["f1"]);
  });

  it("buildBatchChatPayload attaches existing files and formats text/URL notes together", () => {
    const mixed = buildBatchChatPayload([f1, f2, missing, note]);
    expect(mixed.files).toEqual([
      { path: "C:\\one.png", name: "one.png" },
      { path: "C:\\two.png", name: "two.png" },
    ]);
    expect(mixed.textPrompt).toBe("Разбери этот материал с полки:\n\nRemember to deploy");

    const multiNotes = buildBatchChatPayload([note, link]);
    expect(multiNotes.files).toEqual([]);
    expect(multiNotes.textPrompt).toBe("Разбери эти материалы с полки:\n\nRemember to deploy\n\nhttps://tauri.app");
  });

  it("formatFileCount handles Russian plural forms", () => {
    expect(formatFileCount(1)).toBe("1 файл");
    expect(formatFileCount(2)).toBe("2 файла");
    expect(formatFileCount(4)).toBe("4 файла");
    expect(formatFileCount(5)).toBe("5 файлов");
    expect(formatFileCount(11)).toBe("11 файлов");
    expect(formatFileCount(21)).toBe("21 файл");
    expect(formatFileCount(23)).toBe("23 файла");
  });

  it("isSafeHttpUrl allows only http and https URLs", () => {
    expect(isSafeHttpUrl("https://tauri.app/v2")).toBe(true);
    expect(isSafeHttpUrl("http://localhost:1420")).toBe(true);
    expect(isSafeHttpUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeHttpUrl("file:///etc/passwd")).toBe(false);
    expect(isSafeHttpUrl("mailto:test@example.com")).toBe(false);
    expect(isSafeHttpUrl("not a url")).toBe(false);
  });
});


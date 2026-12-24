// `Полка`: what the user put aside — files, text snippets, links — as a row of
// tiles with real previews. A file tile can be dragged out of the island into
// Explorer or any window; the big tile on the right sends the chosen file to
// Telegram «Избранное». Everything animates once per event, never in idle.

import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type MouseEvent as RMouseEvent,
  type PointerEvent as RPointerEvent,
  type WheelEvent,
} from "react";
import { AnimatePresence, motion, useAnimate, useReducedMotion } from "motion/react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "../../ui/Icon";
import { ipc, isSafeHttpUrl, isTauri } from "../../lib/ipc";
import {
  buildBatchChatPayload,
  clearShelfSelection,
  dragOutPathsForItem,
  EMPTY_SHELF_SELECTION,
  formatFileCount,
  pruneShelfSelection,
  selectAllShelf,
  selectedShelfItems,
  selectShelfItem,
  telegramTargets,
  type ShelfSelection,
} from "../../lib/shelf";
import { useAgent } from "../../store/agent";
import { islandInputHandlers, useIsland } from "../../store/island";
import { useHub } from "../../store/hub";
import type { ShelfItem } from "../../lib/types";
import { middleTruncate } from "../motion";
import { useShelfThumb } from "../shelfThumbs";
import { beginDragOut, endDragOut, rowCapturesWheel } from "../dragGuard";
import { runFileAction, showFiles } from "../../store/files";

const TILE_SPRING = { type: "spring", stiffness: 520, damping: 34 } as const;

const GHOSTS: Array<{ icon: "file" | "globe" | "clipboard"; label: string }> = [
  { icon: "file", label: "Файл" },
  { icon: "globe", label: "Ссылка" },
  { icon: "clipboard", label: "Текст" },
];

function sendBatchToChat(items: readonly ShelfItem[]) {
  const { files, textPrompt } = buildBatchChatPayload(items);
  if (files.length === 0 && !textPrompt) return;
  const island = useIsland.getState();
  if (textPrompt) {
    island.set({ workspaceOpen: true });
    if (!useAgent.getState().activeTurn) {
      void useAgent.getState().send(
        textPrompt,
        files.map((f) => f.path),
      );
    } else if (files.length > 0) {
      island.addAttachments(files);
    }
  } else {
    island.addAttachments(files);
    island.set({ workspaceOpen: true });
  }
}

function sendToChat(item: ShelfItem) {
  sendBatchToChat([item]);
}

function revealInFolder(item: ShelfItem) {
  if (!isTauri() || item.kind !== "file") return;
  void invoke("files_action", { paths: [item.value], action: "reveal" });
}

function extOf(name: string): string {
  const m = /.([a-z0-9]{1,5})$/i.exec(name);
  return m ? m[1]!.toUpperCase() : "";
}

function hostOf(url: string): string {
  try {
    return new URL(url).host.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** Starts the native drag once the pointer moved 4 px with the button down. */
function useDragOut(item: ShelfItem, dragPaths: string[]) {
  const start = useRef<{ x: number; y: number } | null>(null);
  const pathsRef = useRef(dragPaths);
  pathsRef.current = dragPaths;
  const canDrag = item.kind === "file" && item.exists && dragPaths.length > 0;
  return {
    onPointerDown: (e: RPointerEvent) => {
      if (!canDrag || e.button !== 0) return;
      start.current = { x: e.clientX, y: e.clientY };
    },
    onPointerMove: (e: RPointerEvent) => {
      const s = start.current;
      if (!s || (e.buttons & 1) === 0) {
        start.current = null;
        return;
      }
      if (Math.hypot(e.clientX - s.x, e.clientY - s.y) < 4) return;
      start.current = null;
      const paths = pathsRef.current;
      if (!isTauri() || paths.length === 0) return;
      beginDragOut(paths);
      void ipc.hub
        .shelfDragOut(paths)
        .catch(() => undefined)
        // Events queued during the modal drag loop may still arrive just after it.
        .finally(() => window.setTimeout(endDragOut, 400));
    },
    onPointerUp: () => {
      start.current = null;
    },
  };
}

function ShelfTile({
  item,
  index,
  fresh,
  selected,
  selectionBadge,
  dragPaths,
  onSelect,
  onRemove,
}: {
  item: ShelfItem;
  index: number;
  /** Put on the shelf while it was open: falls in from above. */
  fresh: boolean;
  selected: boolean;
  /** 1-based badge shown when multiple tiles are selected. */
  selectionBadge: number | null;
  dragPaths: string[];
  onSelect: (e: RMouseEvent) => void;
  onRemove: () => void;
}) {
  const missing = item.kind === "file" && !item.exists;
  const thumb = useShelfThumb(item.kind === "file" && item.exists ? item.value : null);
  const drag = useDragOut(item, dragPaths);
  const reduced = useReducedMotion();
  const isFolder = item.kind === "file" && item.sizeBytes == null && !/\.[a-z0-9]{1,5}$/i.test(item.label);
  const canOpenUrl = item.kind === "url" && isSafeHttpUrl(item.value);

  const [copied, setCopied] = useState(false);
  const copyTimer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(copyTimer.current), []);

  const copyValue = async () => {
    try {
      await navigator.clipboard.writeText(item.value);
    } catch {
      /* ignore in restricted frame */
    }
    setCopied(true);
    window.clearTimeout(copyTimer.current);
    copyTimer.current = window.setTimeout(() => setCopied(false), 1500);
  };

  return (
    <motion.div
      layout
      data-shelf-tile={item.id}
      data-exists={String(!missing)}
      data-selected={String(selected)}
      aria-selected={selected}
      className={`shelf-tile is-${item.kind}${thumb ? " has-thumb" : ""}${missing ? " is-missing" : ""}${selected ? " is-selected" : ""}${copied ? " is-copied" : ""}`}
      initial={
        reduced
          ? { opacity: 0 }
          : fresh
            ? { opacity: 0, y: -36, scale: 0.92 }
            : { opacity: 0, y: 12, scale: 0.88 }
      }
      animate={{
        opacity: missing ? 0.45 : 1,
        y: 0,
        scale: 1,
        transition: fresh
          ? { type: "spring", stiffness: 420, damping: 22 }
          : { ...TILE_SPRING, delay: reduced ? 0 : Math.min(index, 6) * 0.035 },
      }}
      exit={reduced ? { opacity: 0 } : { opacity: 0, y: 18, scale: 0.72, transition: { duration: 0.16 } }}
      transition={TILE_SPRING}
      whileHover={reduced || missing ? undefined : { y: -2, zIndex: 3 }}
      whileTap={reduced || missing ? undefined : { scale: 0.96 }}
      title={item.value}
      onClick={onSelect}
      onDoubleClick={() => {
        if (item.kind === "file") {
          if (!missing && isTauri()) void invoke("files_action", { paths: [item.value], action: "open" });
        } else if (item.kind === "text") {
          void copyValue();
        } else if (item.kind === "url") {
          if (canOpenUrl) void ipc.openUrl(item.value);
        }
      }}
      onPointerDown={drag.onPointerDown}
      onPointerMove={drag.onPointerMove}
      onPointerUp={drag.onPointerUp}
    >
      {selected && <span className="shelf-tile-sel" aria-hidden="true" />}
      {selectionBadge !== null && (
        <span className="shelf-tile-badge" aria-hidden="true">
          {selectionBadge}
        </span>
      )}
      <div className="shelf-tile-face">
        {thumb ? (
          <motion.img
            src={thumb}
            alt=""
            draggable={false}
            initial={reduced ? false : { opacity: 0, scale: 1.05 }}
            animate={{ opacity: 1, scale: 1 }}
            transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
          />
        ) : item.kind === "text" ? (
          <p className="shelf-tile-text">{item.value}</p>
        ) : item.kind === "url" ? (
          <div className="shelf-tile-glyph">
            <Icon name="globe" size={22} />
            <span>{hostOf(item.value)}</span>
          </div>
        ) : (
          <div className="shelf-tile-glyph">
            <Icon name={isFolder ? "folder" : "file"} size={26} />
          </div>
        )}
      </div>

      {selectionBadge === null && item.kind === "file" && !thumb && !isFolder && extOf(item.label) && (
        <span className="shelf-tile-ext">{extOf(item.label)}</span>
      )}
      <span className="shelf-tile-label">{middleTruncate(item.label, 13)}</span>

      <div
        className="shelf-tile-actions"
        onPointerDown={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
      >
        {item.kind === "url" && (
          <button
            type="button"
            title="Открыть ссылку в браузере"
            aria-label="Открыть ссылку"
            disabled={!canOpenUrl}
            onClick={(e) => {
              e.stopPropagation();
              void ipc.openUrl(item.value);
            }}
          >
            <Icon name="external" size={11} />
          </button>
        )}
        {(item.kind === "text" || item.kind === "url") && (
          <button
            type="button"
            className={copied ? "is-copied" : undefined}
            title={copied ? "Скопировано" : item.kind === "url" ? "Скопировать ссылку" : "Скопировать текст"}
            aria-label={copied ? "Скопировано" : "Скопировать"}
            onClick={(e) => {
              e.stopPropagation();
              void copyValue();
            }}
          >
            <Icon name={copied ? "check" : "copy"} size={11} />
          </button>
        )}
        <button
          type="button"
          title="Передать в чат Джарвису"
          aria-label="В чат"
          disabled={missing}
          onClick={(e) => {
            e.stopPropagation();
            sendToChat(item);
          }}
        >
          <Icon name="chat" size={11} />
        </button>
        {item.kind === "file" && (
          <button
            type="button"
            title="Показать в папке"
            aria-label="Показать в папке"
            disabled={missing}
            onClick={(e) => {
              e.stopPropagation();
              revealInFolder(item);
            }}
          >
            <Icon name="folder" size={11} />
          </button>
        )}
        <button
          type="button"
          title="Убрать с полки"
          aria-label="Убрать"
          onClick={(e) => {
            e.stopPropagation();
            onRemove();
          }}
        >
          <Icon name="close" size={10} />
        </button>
      </div>
    </motion.div>
  );
}

/** Sends through the file card, like a drop on «В Telegram»: the card keeps
 *  the job and its verified result even if the pointer leaves the island. */
function TelegramTile({ targets }: { targets: ShelfItem[] }) {
  const enabled = targets.length > 0;
  const reduced = useReducedMotion();
  const [scope, animate] = useAnimate();
  const [ripple, setRipple] = useState(0);
  const send = async () => {
    if (!enabled || !isTauri()) return;
    const paths = targets.map((t) => t.value);
    setRipple((n) => n + 1);
    if (!reduced && scope.current) {
      // The plane takes off up-right, then the file card takes over.
      await animate(scope.current, { x: 46, y: -40, rotate: -18, opacity: 0, scale: 0.7 }, { duration: 0.34, ease: [0.5, 0, 0.75, 0] });
      void animate(scope.current, { x: 0, y: 0, rotate: 0, opacity: 1, scale: 1 }, { duration: 0 });
    }
    void showFiles(paths).then(() => runFileAction("telegram", paths));
  };
  const caption =
    targets.length === 0
      ? "Нет файла"
      : targets.length === 1
        ? middleTruncate(targets[0]!.label, 18)
        : formatFileCount(targets.length);
  const tooltip =
    targets.length > 1
      ? `Отправить ${formatFileCount(targets.length)} в Telegram, в «Избранное»`
      : "Отправить выбранный файл в Telegram, в «Избранное»";
  return (
    <motion.button
      type="button"
      className={`shelf-send${enabled ? " is-ready" : ""}`}
      disabled={!enabled}
      title={tooltip}
      onClick={() => void send()}
      whileHover={enabled && !reduced ? "hover" : undefined}
      whileTap={enabled && !reduced ? { scale: 0.96 } : undefined}
    >
      <AnimatePresence>
        {ripple > 0 && (
          <motion.span
            key={ripple}
            className="shelf-send-ripple"
            initial={{ scale: 0.3, opacity: 0.55 }}
            animate={{ scale: 2.4, opacity: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.7, ease: [0.22, 1, 0.36, 1] }}
          />
        )}
      </AnimatePresence>
      <span className="shelf-send-icon">
        <motion.span
          ref={scope}
          style={{ display: "grid" }}
          variants={{ hover: { x: 2, y: -2, rotate: -10 } }}
          transition={{ type: "spring", stiffness: 420, damping: 18 }}
        >
          <Icon name="plane" size={20} />
        </motion.span>
      </span>
      <strong>В Telegram</strong>
      <span className="shelf-send-caption">{caption}</span>
    </motion.button>
  );
}

export function TrayDeck() {
  const shelf = useHub((s) => s.shelf);
  const shelfAddText = useHub((s) => s.shelfAddText);
  const shelfRemove = useHub((s) => s.shelfRemove);
  const shelfClear = useHub((s) => s.shelfClear);

  const [snippet, setSnippet] = useState("");
  const [selection, setSelection] = useState<ShelfSelection>(EMPTY_SHELF_SELECTION);
  // Items present when the deck opened cascade in; later ones fall from above.
  const seenAtOpen = useRef<Set<string>>(new Set(shelf.map((i) => i.id)));
  const inputProps = islandInputHandlers();

  // Keep selection pruned against the live shelf list so removed items never leave stale counts.
  const effectiveSel = useMemo(() => pruneShelfSelection(selection, shelf), [selection, shelf]);
  useEffect(() => {
    if (effectiveSel !== selection) setSelection(effectiveSel);
  }, [effectiveSel, selection]);

  const selectedItems = useMemo(() => selectedShelfItems(shelf, effectiveSel.ids), [shelf, effectiveSel.ids]);
  const tgTargets = useMemo(() => telegramTargets(shelf, effectiveSel.ids), [shelf, effectiveSel.ids]);
  const selectedCount = selectedItems.length;
  const allSelected = shelf.length > 0 && selectedCount === shelf.length;
  const batchChatPayload = useMemo(() => buildBatchChatPayload(selectedItems), [selectedItems]);
  const canBatchChat = batchChatPayload.files.length > 0 || batchChatPayload.textPrompt !== null;

  const badgeIndex = useMemo(() => {
    const map = new Map<string, number>();
    if (selectedCount >= 2) {
      selectedItems.forEach((item, idx) => map.set(item.id, idx + 1));
    }
    return map;
  }, [selectedItems, selectedCount]);

  const onAddText = async (e: FormEvent) => {
    e.preventDefault();
    if (!snippet.trim()) return;
    await shelfAddText(snippet);
    setSnippet("");
  };

  const handleRemoveOne = (id: string) => {
    setSelection((prev) => pruneShelfSelection(prev, shelf.filter((i) => i.id !== id)));
    void shelfRemove(id);
  };

  const handleRemoveSelected = () => {
    const ids = selectedItems.map((i) => i.id);
    if (ids.length === 0) return;
    setSelection(clearShelfSelection());
    void Promise.all(ids.map((id) => shelfRemove(id)));
  };

  const rowRef = useRef<HTMLDivElement>(null);
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    const el = rowRef.current;
    if (!el || !rowCapturesWheel(el.scrollWidth, el.clientWidth)) return;
    // The row scrolls; the deck swipe in PeekView must not see this wheel.
    e.stopPropagation();
    if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) el.scrollLeft += e.deltaY;
  };

  return (
    <div className="tray-deck">
      <div className="tray-head">
        <form className="tray-quick-input" onSubmit={(e) => void onAddText(e)}>
          <Icon name="plus" size={11} />
          <input
            type="text"
            value={snippet}
            onChange={(e) => setSnippet(e.target.value)}
            placeholder="Отложить текст или ссылку…"
            aria-label="Добавить заметку на полку"
            {...inputProps}
          />
        </form>

        {selectedCount >= 2 && (
          <div className="tray-batch-bar" role="group" aria-label="Действия с выбранными">
            <span className="tray-batch-count" title={`Выбрано: ${selectedCount}`}>
              {selectedCount}
            </span>
            <button
              type="button"
              className="tray-batch-btn"
              title="Передать выбранное в чат Джарвису"
              aria-label="Передать выбранное в чат"
              disabled={!canBatchChat}
              onClick={() => sendBatchToChat(selectedItems)}
            >
              <Icon name="chat" size={11} />
              <span>В чат</span>
            </button>
            <button
              type="button"
              className="tray-batch-btn is-icon"
              title="Убрать выбранное с полки"
              aria-label="Убрать выбранное"
              onClick={handleRemoveSelected}
            >
              <Icon name="trash" size={11} />
            </button>
            <button
              type="button"
              className="tray-batch-btn is-icon"
              title="Снять выделение"
              aria-label="Снять выделение"
              onClick={() => setSelection(clearShelfSelection())}
            >
              <Icon name="close" size={10} />
            </button>
          </div>
        )}

        {shelf.length > 0 && (
          <>
            {selectedCount < 2 || !allSelected ? (
              <button
                type="button"
                className="tray-select-btn"
                title={allSelected ? "Снять выделение" : "Выбрать все элементы на полке"}
                onClick={() => setSelection(allSelected ? clearShelfSelection() : selectAllShelf(shelf))}
              >
                {allSelected ? "Снять" : "Все"}
              </button>
            ) : null}
            {selectedCount < 2 && (
              <button
                type="button"
                className="tray-clear-btn"
                onClick={() => {
                  setSelection(clearShelfSelection());
                  void shelfClear();
                }}
              >
                Очистить
              </button>
            )}
          </>
        )}
      </div>

      {shelf.length === 0 ? (
        <div className="shelf-body">
          <div className="shelf-row is-empty">
            {GHOSTS.map((g, i) => (
              <motion.div
                key={g.label}
                className="shelf-ghost"
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ delay: 0.04 * i, duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
              >
                <motion.span
                  style={{ display: "grid" }}
                  initial={{ y: 0 }}
                  animate={{ y: [0, -5, 0] }}
                  transition={{ delay: 0.25 + 0.08 * i, duration: 0.5, ease: "easeOut" }}
                >
                  <Icon name={g.icon} size={18} />
                </motion.span>
                <span>{g.label}</span>
              </motion.div>
            ))}
            <div className="shelf-empty-copy">
              <strong>Полка пуста</strong>
              <span>Перетащите файл на остров или вставьте текст и ссылку выше</span>
            </div>
          </div>
          <TelegramTile targets={[]} />
        </div>
      ) : (
        <div className="shelf-body">
          <div className="shelf-row" ref={rowRef} onWheel={onWheel}>
            <AnimatePresence mode="popLayout">
              {shelf.map((item, i) => (
                <ShelfTile
                  key={item.id}
                  index={i}
                  fresh={!seenAtOpen.current.has(item.id)}
                  item={item}
                  selected={effectiveSel.ids.has(item.id)}
                  selectionBadge={badgeIndex.get(item.id) ?? null}
                  dragPaths={dragOutPathsForItem(item, shelf, effectiveSel.ids)}
                  onSelect={(e) =>
                    setSelection((prev) =>
                      selectShelfItem(pruneShelfSelection(prev, shelf), shelf, item.id, {
                        shift: e.shiftKey,
                        toggle: e.ctrlKey || e.metaKey,
                      }),
                    )
                  }
                  onRemove={() => handleRemoveOne(item.id)}
                />
              ))}
            </AnimatePresence>
          </div>
          <TelegramTile targets={tgTargets} />
        </div>
      )}
    </div>
  );
}

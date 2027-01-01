// «Обзор»: the user's widgets as tiles. «Изменить» (or a press with the right
// button) turns on arranging: a press on a tile opens its settings below, a
// drag moves it, its corner stretches it. The same board stands in Settings,
// where it is always being arranged (`fixed`).

import { AnimatePresence, motion } from "motion/react";
import { type PointerEvent, useEffect, useRef, useState } from "react";
import { useIsland } from "../store/island";
import { usePrefs } from "../store/prefs";
import { useWidgets } from "../store/widgets";
import { instant, useInterfaceReducedMotion } from "../styles/motion";
import { Icon } from "../ui/Icon";
import { BoardPanel } from "./BoardPanel";
import {
  arrange,
  type BoardLook,
  CELL_H,
  COLS,
  GAP,
  moved,
  onIsland,
  SIZES,
  sizeByReach,
  type Widget,
  type WidgetSize,
} from "./model";
import { WidgetCard } from "./WidgetCard";

const SETTLE = { type: "spring", stiffness: 480, damping: 38, mass: 0.8 } as const;
/** A press that travels less than this is a press, not a drag. */
const SLOP = 5;
/** Left alone for this long, the island stops being arranged and folds. */
const FORGOTTEN_MS = 60_000;

interface Grab {
  id: string;
  x: number;
  y: number;
  moving: boolean;
  changed: boolean;
}

interface Stretch {
  id: string;
  /** Corner of the tile that stays. */
  left: number;
  top: number;
  cell: number;
  from: WidgetSize;
}

const setLocally = (change: (list: Widget[]) => Widget[]) => useWidgets.setState((s) => ({ list: change(s.list) }));

export function Board({
  look,
  onLook,
  fixed = false,
}: {
  look: BoardLook;
  onLook: (look: BoardLook) => void;
  fixed?: boolean;
}) {
  const list = useWidgets((s) => s.list);
  const arranging = useWidgets((s) => s.editing);
  const editing = fixed || arranging;
  const { change, reorder, setEditing } = useWidgets.getState();
  const reduced = useInterfaceReducedMotion(usePrefs((s) => s.reduceMotion));
  const away = useIsland((s) => !s.hovered && !s.pinned && !s.inputFocused);
  const tiles = onIsland(list);
  const { spots, rows } = arrange(tiles);
  const [chosen, setChosen] = useState<string | null>(null);
  const [held, setHeld] = useState<string | null>(null);
  const [stretched, setStretched] = useState<string | null>(null);
  const [shift, setShift] = useState({ x: 0, y: 0 });
  const grab = useRef<Grab | null>(null);
  const stretch = useRef<Stretch | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  const picked = editing ? tiles.find((w) => w.id === chosen) : undefined;

  useEffect(() => {
    if (!editing) setChosen(null);
  }, [editing]);
  useEffect(() => {
    if (fixed) return;
    return () => useWidgets.getState().setEditing(false);
  }, [fixed]);
  // A tall board scrolls: what is being set up stays in sight.
  const pickedId = picked?.id;
  const pickedSize = picked?.size;
  useEffect(() => {
    if (pickedId && pickedSize)
      grid.current?.querySelector(`[data-widget="${CSS.escape(pickedId)}"]`)?.scrollIntoView({ block: "nearest" });
  }, [pickedId, pickedSize]);
  // The pointer may leave the island while it is arranged; nobody coming back
  // ends it.
  useEffect(() => {
    if (fixed || !arranging || !away) return;
    const t = window.setTimeout(() => setEditing(false), FORGOTTEN_MS);
    return () => window.clearTimeout(t);
  }, [fixed, arranging, away, setEditing]);
  useEffect(() => {
    if (!editing) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || (fixed && !chosen)) return;
      // First the settings of a tile, then the arranging, then the island.
      e.stopImmediatePropagation();
      e.preventDefault();
      if (chosen) setChosen(null);
      else setEditing(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [editing, chosen, fixed, setEditing]);

  const keepOrder = () => void reorder(useWidgets.getState().list.map((w) => w.id));

  const onMove = (e: PointerEvent<HTMLDivElement>) => {
    const from = grab.current;
    const box = grid.current?.getBoundingClientRect();
    if (!from || !box) return;
    const dx = e.clientX - from.x;
    const dy = e.clientY - from.y;
    if (!from.moving) {
      if (Math.hypot(dx, dy) < SLOP) return;
      from.moving = true;
      setHeld(from.id);
    }
    setShift({ x: dx, y: dy });
    // The tile under the pointer gives its place away.
    const col = Math.floor(((e.clientX - box.left) / box.width) * COLS);
    const row = Math.floor((e.clientY - box.top) / (CELL_H + GAP));
    const over = spots.find((s) => col >= s.col && col < s.col + s.w && row >= s.row && row < s.row + s.h);
    if (!over || over.id === from.id) return;
    const ids = moved(
      tiles.map((w) => w.id),
      from.id,
      over.id,
    );
    const before = spots.find((s) => s.id === from.id);
    const after = arrange(ids.map((i) => tiles.find((w) => w.id === i)!)).spots.find((s) => s.id === from.id);
    if (!before || !after || (after.col === before.col && after.row === before.row)) return;
    // The held tile stays under the hand while its home moves away.
    from.x += (after.col - before.col) * ((box.width + GAP) / COLS);
    from.y += (after.row - before.row) * (CELL_H + GAP);
    from.changed = true;
    setShift({ x: e.clientX - from.x, y: e.clientY - from.y });
    setLocally((all) => [...ids.map((i) => all.find((w) => w.id === i)!), ...all.filter((w) => !ids.includes(w.id))]);
  };
  const onDrop = (pressed: boolean) => {
    const from = grab.current;
    grab.current = null;
    setHeld(null);
    if (!from) return;
    if (from.changed) keepOrder();
    if (pressed && !from.moving) setChosen((c) => (c === from.id ? null : from.id));
  };

  const drag = (id: string) => ({
    onPointerDown: (e: PointerEvent<HTMLDivElement>) => {
      if (!editing || e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      grab.current = { id, x: e.clientX, y: e.clientY, moving: false, changed: false };
      setShift({ x: 0, y: 0 });
    },
    onPointerMove: onMove,
    onPointerUp: () => onDrop(true),
    onPointerCancel: () => onDrop(false),
  });

  const endStretch = () => {
    const from = stretch.current;
    stretch.current = null;
    setStretched(null);
    const now = from && useWidgets.getState().list.find((w) => w.id === from.id)?.size;
    if (from && now && now !== from.from) void change(from.id, { size: now }).catch(() => {});
  };
  const corner = (w: Widget) => ({
    onPointerDown: (e: PointerEvent<HTMLSpanElement>) => {
      e.stopPropagation();
      const box = grid.current?.getBoundingClientRect();
      const tile = e.currentTarget.parentElement?.getBoundingClientRect();
      if (e.button !== 0 || !box || !tile) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      stretch.current = { id: w.id, left: tile.left, top: tile.top, cell: (box.width + GAP) / COLS, from: w.size };
      setStretched(w.id);
      setChosen(w.id);
    },
    onPointerMove: (e: PointerEvent<HTMLSpanElement>) => {
      const from = stretch.current;
      if (!from) return;
      e.stopPropagation();
      const size = sizeByReach((e.clientX - from.left) / from.cell, (e.clientY - from.top) / (CELL_H + GAP));
      setLocally((all) => all.map((x) => (x.id === from.id && x.size !== size ? { ...x, size } : x)));
    },
    onPointerUp: (e: PointerEvent<HTMLSpanElement>) => {
      e.stopPropagation();
      endStretch();
    },
    onPointerCancel: endStretch,
  });

  if (look === "hidden" && !editing) return <div className="board" />;

  return (
    <div
      className={`board${editing ? " is-editing" : ""}${look === "hidden" ? " is-hidden" : ""}`}
      onContextMenu={(e) => {
        if (e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLInputElement) return;
        e.preventDefault();
        const id = e.target instanceof Element && e.target.closest<HTMLElement>("[data-widget]")?.dataset.widget;
        setEditing(true);
        if (id) setChosen(id);
      }}
    >
      <div
        className="board-view"
        onPointerDown={(e) => {
          // A press beside the tiles lets the chosen one go.
          if (editing && !(e.target instanceof Element && e.target.closest("[data-widget]"))) setChosen(null);
        }}
      >
        <div
          ref={grid}
          className="board-grid"
          style={{ gridTemplateRows: `repeat(${Math.max(2, rows)}, ${CELL_H}px)` }}
        >
          <AnimatePresence initial={false} mode="popLayout">
            {tiles.map((w) => {
              const at = spots.find((s) => s.id === w.id)!;
              const mine = held === w.id;
              const state = `${mine ? " is-held" : ""}${picked?.id === w.id ? " is-chosen" : ""}${stretched === w.id ? " is-stretched" : ""}`;
              return (
                <motion.div
                  key={w.id}
                  data-widget={w.id}
                  layout={reduced || mine ? false : true}
                  className={`board-tile${state}`}
                  style={{ gridColumn: `${at.col + 1} / span ${at.w}`, gridRow: `${at.row + 1} / span ${at.h}` }}
                  initial={reduced ? false : { opacity: 0, scale: 0.86 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={reduced ? { opacity: 0 } : { opacity: 0, scale: 0.86 }}
                  transition={reduced ? instant : SETTLE}
                >
                  <div
                    className="board-hold rise"
                    style={mine ? { transform: `translate(${shift.x}px, ${shift.y}px) scale(1.04)` } : undefined}
                    {...drag(w.id)}
                  >
                    {/* While arranging, a tile is one piece: nothing in it is pressed. */}
                    <div className="board-inside" inert={editing}>
                      <WidgetCard
                        widget={w}
                        island
                        bare={look === "bare"}
                        onChange={(p) => void change(w.id, p).catch(() => {})}
                      />
                    </div>
                    {editing && (
                      <>
                        <button
                          type="button"
                          className="board-pick"
                          aria-label={`Настроить «${w.title}»`}
                          aria-pressed={picked?.id === w.id}
                          // The pointer is answered by the tile itself.
                          onKeyDown={(e) => {
                            if (e.key !== "Enter" && e.key !== " ") return;
                            e.preventDefault();
                            setChosen(w.id);
                          }}
                        />
                        <span
                          className="board-corner"
                          title="Потяните, чтобы изменить размер"
                          aria-hidden="true"
                          {...corner(w)}
                        />
                        {stretched === w.id && (
                          <span className="board-size">{SIZES.find((s) => s.id === w.size)?.name}</span>
                        )}
                      </>
                    )}
                  </div>
                </motion.div>
              );
            })}
          </AnimatePresence>
          {tiles.length === 0 && (
            <button type="button" className="board-empty" disabled={editing} onClick={() => setEditing(true)}>
              {editing ? (
                "Здесь пусто. Выберите виджет ниже"
              ) : (
                <>
                  <Icon name="plus" size={18} />
                  Добавить виджет
                </>
              )}
            </button>
          )}
        </div>
      </div>
      {editing && <BoardPanel list={list} widget={picked} look={look} onLook={onLook} choose={setChosen} />}
    </div>
  );
}

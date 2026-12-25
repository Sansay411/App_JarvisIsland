import { invoke } from "@tauri-apps/api/core";
import {
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { errorMessage, isTauri } from "../lib/ipc";
import {
  cycleWindowIndex,
  hitTestWindow,
  isClickGesture,
  normalizeLogicalRect,
  nudgeRect,
  physicalSizeOf,
  resizeRect,
  sizeLabelPosition,
  type LogicalRect,
  normalizeLogicalRect,
  type PickerState,
  type PickerWindow,
  physicalSizeOf,
  sizeLabelPosition,
} from "./selection";
import "./areapick.css";

export interface AreaPickProps {
  /** Optional mock state for the standalone browser QA page (`qa/areapick.html`). */
  qaState?: PickerState;
  onQaConfirmRect?: (rect: LogicalRect, phys: { width: number; height: number }) => void;
  onQaConfirmWindow?: (win: PickerWindow) => void;
  onQaCancel?: () => void;
}

type PickMode = "pick" | "corner";

const KB_STEP = 10;
const KB_LARGE_STEP = 40;

export default function AreaPickApp({ qaState, onQaConfirmRect, onQaConfirmWindow, onQaCancel }: AreaPickProps = {}) {
  const maskId = useId();
  const rootRef = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<PickerState | null>(qaState ?? null);
  const [drag, setDrag] = useState<{ x1: number; y1: number; x2: number; y2: number } | null>(null);
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const [mode, setMode] = useState<PickMode>("pick");
  const [kbWindowIdx, setKbWindowIdx] = useState<number | null>(null);
  const [corner1, setCorner1] = useState<{ x: number; y: number } | null>(null);
  const [kbRect, setKbRect] = useState<LogicalRect | null>(null);
  const [kbCursor, setKbCursor] = useState<{ x: number; y: number } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pointerIdRef = useRef<number | null>(null);

  useEffect(() => {
    rootRef.current?.focus({ preventScroll: true });
  }, []);

  useEffect(() => {
    if (qaState) {
      setState(qaState);
      return;
    }
    if (!isTauri()) return;
    let cancelled = false;
    void invoke<PickerState | null>("area_picker_state")
      .then((s) => {
        if (!cancelled && s) setState(s);
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) void invoke("area_picker_ready").catch(() => {});
      });
    return () => {
      cancelled = true;
    };
  }, [qaState]);

  const scale = state?.scale ?? window.devicePixelRatio ?? 1;
  const viewW = state?.logicalWidth ?? window.innerWidth;
  const viewH = state?.logicalHeight ?? window.innerHeight;

  const enterCornerMode = useCallback(() => {
    setMode("corner");
    setDrag(null);
    setKbWindowIdx(null);
    setCorner1(null);
    setKbRect(null);
    setKbCursor((prev) => prev ?? cursor ?? { x: Math.round(viewW / 2), y: Math.round(viewH / 2) });
    rootRef.current?.focus({ preventScroll: true });
  }, [cursor, viewW, viewH]);

  const exitCornerMode = useCallback(() => {
    setMode("pick");
    setCorner1(null);
    setKbRect(null);
    setKbCursor(null);
    rootRef.current?.focus({ preventScroll: true });
  }, []);

  const toggleCornerMode = useCallback(() => {
    if (mode === "corner") exitCornerMode();
    else enterCornerMode();
  }, [mode, enterCornerMode, exitCornerMode]);

  const selection = useMemo<LogicalRect | null>(() => {
    if (kbRect) return kbRect;
    if (mode === "corner" && corner1) {
      const target = cursor ?? kbCursor;
      if (target && !isClickGesture(corner1.x, corner1.y, target.x, target.y)) {
        return normalizeLogicalRect(corner1.x, corner1.y, target.x, target.y, viewW, viewH);
      }
      return null;
    }
    if (!drag) return null;
    if (isClickGesture(drag.x1, drag.y1, drag.x2, drag.y2)) return null;
    return normalizeLogicalRect(drag.x1, drag.y1, drag.x2, drag.y2, viewW, viewH);
  }, [kbRect, mode, corner1, cursor, kbCursor, drag, viewW, viewH]);

  const hoveredWindow = useMemo<PickerWindow | null>(() => {
    if (selection || mode === "corner" || !state?.windows.length) return null;
    if (kbWindowIdx !== null && state.windows[kbWindowIdx]) {
      return state.windows[kbWindowIdx]!;
    }
    if (!cursor) return null;
    return hitTestWindow(cursor.x, cursor.y, state.windows);
  }, [selection, mode, state, kbWindowIdx, cursor]);

  const cancel = useCallback(() => {
    if (submitting) return;
    setDrag(null);
    setCorner1(null);
    setKbRect(null);
    setMode("pick");
    if (onQaCancel) {
      onQaCancel();
      return;
    }
    if (isTauri()) {
      void invoke("area_cancel");
    }
  }, [submitting, onQaCancel]);

  const confirmRect = useCallback(
    async (x1: number, y1: number, x2: number, y2: number) => {
      if (submitting) return;
      const rect = normalizeLogicalRect(x1, y1, x2, y2, viewW, viewH);
      const phys = physicalSizeOf(rect, scale);
      if (phys.width < 4 || phys.height < 4) {
        setDrag(null);
        return;
      }
      if (onQaConfirmRect) {
        onQaConfirmRect(rect, phys);
        setDrag(null);
        setCorner1(null);
        setKbRect(null);
        setMode("pick");
        return;
      }
      if (!isTauri()) return;
      setSubmitting(true);
      setError(null);
      try {
        await invoke("area_confirm_rect", { x1, y1, x2, y2 });
      } catch (e) {
        setSubmitting(false);
        setError(errorMessage(e));
      }
    },
    [submitting, viewW, viewH, scale, onQaConfirmRect],
  );

  const confirmClick = useCallback(
    async (x: number, y: number, win: PickerWindow | null) => {
      if (submitting) return;
      if (onQaConfirmWindow) {
        if (win) onQaConfirmWindow(win);
        setDrag(null);
        return;
      }
      if (!isTauri()) return;
      setSubmitting(true);
      setError(null);
      try {
        await invoke("area_confirm_click", { x, y, hwnd: win?.hwnd ?? null });
      } catch (e) {
        setSubmitting(false);
        setError(errorMessage(e));
      }
    },
    [submitting, onQaConfirmWindow],
  );

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (submitting) return;
      const targetEl = e.target as HTMLElement | null;
      const onToolbarBtn = Boolean(targetEl?.closest(".areapick-hint button"));

      if (e.key === "Escape") {
        e.preventDefault();
        if (mode === "corner") {
          exitCornerMode();
        } else {
          cancel();
        }
        return;
      }

      if (e.key === "r" || e.key === "R" || e.key === "к" || e.key === "К") {
        e.preventDefault();
        toggleCornerMode();
        return;
      }

      if (onToolbarBtn && (e.key === "Enter" || e.key === " ")) {
        return;
      }

      const windows = state?.windows ?? [];

      if (mode === "pick") {
        if (e.key === "Tab" && windows.length > 0 && !onToolbarBtn) {
          e.preventDefault();
          setKbWindowIdx((prev) => cycleWindowIndex(prev, windows.length, e.shiftKey ? -1 : 1));
          return;
        }
        if ((e.key === "ArrowRight" || e.key === "ArrowDown") && windows.length > 0) {
          e.preventDefault();
          setKbWindowIdx((prev) => cycleWindowIndex(prev, windows.length, 1));
          return;
        }
        if ((e.key === "ArrowLeft" || e.key === "ArrowUp") && windows.length > 0) {
          e.preventDefault();
          setKbWindowIdx((prev) => cycleWindowIndex(prev, windows.length, -1));
          return;
        }
        if (e.key === "Enter") {
          e.preventDefault();
          if (drag && !isClickGesture(drag.x1, drag.y1, drag.x2, drag.y2)) {
            void confirmRect(drag.x1, drag.y1, drag.x2, drag.y2);
          } else if (hoveredWindow) {
            const cx = hoveredWindow.localX + hoveredWindow.localWidth / 2;
            const cy = hoveredWindow.localY + hoveredWindow.localHeight / 2;
            void confirmClick(cx, cy, hoveredWindow);
          } else if (cursor) {
            void confirmClick(cursor.x, cursor.y, null);
          }
        }
        return;
      }

      // Corner-pick / keyboard rectangle mode
      const step = e.shiftKey || e.ctrlKey ? KB_LARGE_STEP : KB_STEP;
      const dx = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
      const dy = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;

      if (dx !== 0 || dy !== 0) {
        e.preventDefault();
        if (kbRect) {
          if (e.shiftKey) {
            const resizeStep = e.altKey ? KB_LARGE_STEP : KB_STEP;
            setKbRect((prev) => (prev ? resizeRect(prev, dx * resizeStep, dy * resizeStep, viewW, viewH) : prev));
          } else {
            const moveStep = e.ctrlKey ? KB_LARGE_STEP : KB_STEP;
            setKbRect((prev) => (prev ? nudgeRect(prev, dx * moveStep, dy * moveStep, viewW, viewH) : prev));
          }
        } else {
          setKbCursor((prev) => {
            const base = prev ?? { x: Math.round(viewW / 2), y: Math.round(viewH / 2) };
            return {
              x: Math.max(0, Math.min(viewW, base.x + dx * step)),
              y: Math.max(0, Math.min(viewH, base.y + dy * step)),
            };
          });
        }
        return;
      }

      if (e.key === " " || e.key === "Spacebar") {
        e.preventDefault();
        if (!corner1) {
          const pt = kbCursor ?? cursor ?? { x: Math.round(viewW / 4), y: Math.round(viewH / 4) };
          setCorner1(pt);
          const w = Math.min(280, Math.max(40, viewW - pt.x));
          const h = Math.min(180, Math.max(40, viewH - pt.y));
          setKbRect(normalizeLogicalRect(pt.x, pt.y, pt.x + w, pt.y + h, viewW, viewH));
        } else if (kbRect) {
          void confirmRect(kbRect.x, kbRect.y, kbRect.x + kbRect.width, kbRect.y + kbRect.height);
        }
        return;
      }

      if (e.key === "Enter") {
        e.preventDefault();
        if (kbRect) {
          void confirmRect(kbRect.x, kbRect.y, kbRect.x + kbRect.width, kbRect.y + kbRect.height);
        } else if (selection) {
          void confirmRect(selection.x, selection.y, selection.x + selection.width, selection.y + selection.height);
        } else {
          const pt = kbCursor ?? cursor ?? { x: Math.round(viewW / 4), y: Math.round(viewH / 4) };
          setCorner1(pt);
          const w = Math.min(280, Math.max(40, viewW - pt.x));
          const h = Math.min(180, Math.max(40, viewH - pt.y));
          setKbRect(normalizeLogicalRect(pt.x, pt.y, pt.x + w, pt.y + h, viewW, viewH));
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    submitting,
    mode,
    exitCornerMode,
    cancel,
    toggleCornerMode,
    state,
    drag,
    hoveredWindow,
    cursor,
    kbRect,
    kbCursor,
    corner1,
    selection,
    viewW,
    viewH,
    confirmRect,
    confirmClick,
  ]);

  const localPoint = (e: ReactPointerEvent<HTMLDivElement>) => {
    const box = rootRef.current?.getBoundingClientRect();
    const rawX = e.clientX - (box?.left ?? 0);
    const rawY = e.clientY - (box?.top ?? 0);
    const w = box && box.width > 0 ? box.width : viewW;
    const h = box && box.height > 0 ? box.height : viewH;
    // Map DOM CSS coordinates into PickerState logical space cleanly even if
    // DPR or window resize hasn't settled identically.
    const x = Math.max(0, Math.min(viewW, (rawX / w) * viewW));
    const y = Math.max(0, Math.min(viewH, (rawY / h) * viewH));
    return { x, y };
  };

  const resetPointer = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (pointerIdRef.current === e.pointerId) {
      pointerIdRef.current = null;
      if (e.currentTarget.hasPointerCapture(e.pointerId)) {
        try {
          e.currentTarget.releasePointerCapture(e.pointerId);
        } catch {
          /* ignore */
        }
      }
      setDrag(null);
    }
  };

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (submitting) return;
    if ((e.target as HTMLElement | null)?.closest(".areapick-hint")) return;
    if (e.button === 2) {
      e.preventDefault();
      cancel();
      return;
    }
    if (e.button !== 0) return;
    const p = localPoint(e);
    setError(null);

    if (mode === "corner") {
      setCursor(p);
      setKbCursor(p);
      if (!corner1) {
        setCorner1(p);
        setKbRect(null);
      } else {
        void confirmRect(corner1.x, corner1.y, p.x, p.y);
      }
      return;
    }

    pointerIdRef.current = e.pointerId;
    e.currentTarget.setPointerCapture(e.pointerId);
    setKbWindowIdx(null);
    setCursor(p);
    setDrag({ x1: p.x, y1: p.y, x2: p.x, y2: p.y });
  };

  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (submitting) return;
    const p = localPoint(e);
    setCursor(p);
    if (mode === "pick") {
      setKbWindowIdx(null);
    }
    if (pointerIdRef.current === e.pointerId) {
      setDrag((prev) => (prev ? { ...prev, x2: p.x, y2: p.y } : prev));
    }
  };

  const onPointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (pointerIdRef.current !== e.pointerId) return;
    pointerIdRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    if (!drag || submitting) return;
    const p = localPoint(e);
    if (isClickGesture(drag.x1, drag.y1, p.x, p.y)) {
      const targetWin = state?.windows.length ? hitTestWindow(p.x, p.y, state.windows) : null;
      setDrag(null);
      void confirmClick(p.x, p.y, targetWin);
    } else {
      void confirmRect(drag.x1, drag.y1, p.x, p.y);
    }
  };

  // Cutout rect for the SVG mask: either the active drag/keyboard selection or the
  // hovered/focused window so the target stands out crisply against the 35% dim.
  const cutout: LogicalRect | null = selection
    ? selection
    : hoveredWindow
      ? {
          x: hoveredWindow.localX,
          y: hoveredWindow.localY,
          width: hoveredWindow.localWidth,
          height: hoveredWindow.localHeight,
        }
      : null;

  const physSize = selection ? physicalSizeOf(selection, scale) : null;
  const pillPos = selection ? sizeLabelPosition(selection, viewW, viewH) : null;

  const liveAnnouncement = useMemo(() => {
    if (selection && physSize) {
      return `Область ${physSize.width} на ${physSize.height} пикселей, позиция ${Math.round(selection.x)}, ${Math.round(selection.y)}. Enter для захвата.`;
    }
    if (mode === "corner") {
      if (corner1) {
        return `Первый угол задан (${Math.round(corner1.x)}, ${Math.round(corner1.y)}). Кликните второй угол или используйте стрелки.`;
      }
      const pt = kbCursor ?? cursor;
      return `Режим углов: выберите первый угол кликом или клавишами со стрелками и Пробелом${pt ? ` (${Math.round(pt.x)}, ${Math.round(pt.y)})` : ""}.`;
    }
    if (hoveredWindow) {
      return `Окно: ${hoveredWindow.title || hoveredWindow.process}, ${hoveredWindow.rect.width} на ${hoveredWindow.rect.height}. Enter для захвата.`;
    }
    return "Выбор области экрана. Tab или стрелки для выбора окна, R для режима углов, Esc для отмены.";
  }, [selection, physSize, mode, corner1, kbCursor, cursor, hoveredWindow]);

  return (
    <div
      ref={rootRef}
      tabIndex={0}
      className={`areapick-root${mode === "corner" ? " is-corner-mode" : ""}`}
      role="application"
      aria-label="Выбор области экрана"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={resetPointer}
      onLostPointerCapture={resetPointer}
      onContextMenu={(e) => {
        e.preventDefault();
        cancel();
      }}
    >
      <svg className="areapick-backdrop" aria-hidden="true">
        <defs>
          <mask id={maskId}>
            <rect x="0" y="0" width="100%" height="100%" fill="white" />
            {cutout && (
              <rect
                x={cutout.x}
                y={cutout.y}
                width={cutout.width}
                height={cutout.height}
                rx={selection ? 4 : 8}
                fill={selection ? "black" : "rgba(0,0,0,0.45)"}
              />
            )}
          </mask>
        </defs>
        <rect x="0" y="0" width="100%" height="100%" fill="rgba(4, 4, 6, 0.36)" mask={`url(#${maskId})`} />
      </svg>

      <div className="areapick-sr-only" role="status" aria-live="polite" aria-atomic="true">
        {liveAnnouncement}
      </div>

      <div className="areapick-hint" onPointerDown={(e) => e.stopPropagation()}>
        <span className="areapick-hint-dot" aria-hidden="true" />
        <span>
          {mode === "corner"
            ? corner1
              ? "Выберите второй угол · Enter — захват"
              : "Выберите первый угол (клик или Пробел)"
            : "Выделите область · клик или Tab — окно"}
        </span>
        <span className="areapick-hint-sep" aria-hidden="true">·</span>
        <button
          type="button"
          className={`areapick-hint-btn${mode === "corner" ? " is-active" : ""}`}
          aria-pressed={mode === "corner"}
          onClick={toggleCornerMode}
        >
          {mode === "corner" ? "Окна (R)" : "Два клика (R)"}
        </button>
        <button type="button" className="areapick-hint-btn" onClick={cancel}>
          Отмена (Esc)
        </button>
      </div>

      {hoveredWindow && !selection && (
        <div
          className="areapick-window-hover"
          style={{
            left: hoveredWindow.localX,
            top: hoveredWindow.localY,
            width: hoveredWindow.localWidth,
            height: hoveredWindow.localHeight,
          }}
        >
          <div className="areapick-window-tag">
            <span>{hoveredWindow.title || hoveredWindow.process}</span>
            <span className="areapick-window-tag-dim">
              {hoveredWindow.rect.width}×{hoveredWindow.rect.height}
            </span>
          </div>
        </div>
      )}

      {mode === "corner" && corner1 && (
        <div
          className="areapick-anchor"
          style={{ left: corner1.x, top: corner1.y }}
          aria-hidden="true"
        />
      )}

      {mode === "corner" && !corner1 && kbCursor && (
        <div
          className="areapick-crosshair"
          style={{ left: kbCursor.x, top: kbCursor.y }}
          aria-hidden="true"
        />
      )}

      {selection && (
        <div
          className="areapick-selection"
          style={{
            left: selection.x,
            top: selection.y,
            width: selection.width,
            height: selection.height,
          }}
        >
          <span className="areapick-handle is-tl" />
          <span className="areapick-handle is-tr" />
          <span className="areapick-handle is-bl" />
          <span className="areapick-handle is-br" />
        </div>
      )}

      {selection && physSize && pillPos && (
        <div className="areapick-size-pill" style={{ left: pillPos.left, top: pillPos.top }}>
          {physSize.width} × {physSize.height}
        </div>
      )}

      {error && (
        <div className="areapick-error" role="alert">
          {error}
        </div>
      )}
    </div>
  );
}

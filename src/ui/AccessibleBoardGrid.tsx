// Shared accessible 2D board grid primitive.
// Renders semantic role="grid" -> role="row" -> role="gridcell" (without
// display: contents so WebKit/Safari preserve row semantics) and provides
// roving tabIndex + arrow-key DOM focus navigation.

import {
  useCallback,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";

export interface GridCellRenderProps {
  /** Linear visual index in [0, rows * cols). */
  index: number;
  /** Zero-based visual row index. */
  row: number;
  /** Zero-based visual column index. */
  col: number;
  /** Roving tabIndex (0 for active cell, -1 for others). */
  tabIndex: 0 | -1;
  /** Required ARIA role for the cell element. */
  role: "gridcell";
  /** Attach to the focusable cell element so arrow keys move real DOM focus. */
  ref: (el: HTMLElement | null) => void;
  /** Attach to the cell element to enable keyboard navigation. */
  onKeyDown: (e: KeyboardEvent<HTMLElement>) => void;
  /** Attach to the cell element to sync roving tabIndex on focus. */
  onFocus: () => void;
}

export interface AccessibleBoardGridProps {
  rows: number;
  cols: number;
  ariaLabel: string;
  className?: string;
  rowClassName?: string;
  style?: CSSProperties;
  rowStyle?: CSSProperties;
  /** Optional controlled active cell index (linear visual index). */
  activeIndex?: number;
  /** Called whenever keyboard navigation or focus changes the active cell. */
  onActiveIndexChange?: (index: number) => void;
  onMouseLeave?: (e: MouseEvent<HTMLDivElement>) => void;
  onBlur?: (e: FocusEvent<HTMLDivElement>) => void;
  renderCell: (cell: GridCellRenderProps) => ReactNode;
}

/** Computes the next cell index for a grid navigation key, or null if unhandled. */
export function nextGridIndex(
  current: number,
  rows: number,
  cols: number,
  key: string,
  ctrlKey = false,
): number | null {
  const total = rows * cols;
  if (total <= 0) return null;
  const clamped = Math.min(total - 1, Math.max(0, current));
  const r = Math.floor(clamped / cols);
  const c = clamped % cols;

  switch (key) {
    case "ArrowLeft":
      return c > 0 ? r * cols + (c - 1) : clamped;
    case "ArrowRight":
      return c < cols - 1 ? r * cols + (c + 1) : clamped;
    case "ArrowUp":
      return r > 0 ? (r - 1) * cols + c : clamped;
    case "ArrowDown":
      return r < rows - 1 ? (r + 1) * cols + c : clamped;
    case "Home":
      return ctrlKey ? 0 : r * cols;
    case "End":
      return ctrlKey ? total - 1 : r * cols + (cols - 1);
    default:
      return null;
  }
}

export function AccessibleBoardGrid({
  rows,
  cols,
  ariaLabel,
  className,
  rowClassName,
  style,
  rowStyle,
  activeIndex,
  onActiveIndexChange,
  onMouseLeave,
  onBlur,
  renderCell,
}: AccessibleBoardGridProps) {
  const total = rows * cols;
  const [internalActive, setInternalActive] = useState(0);
  const cellRefs = useRef<Array<HTMLElement | null>>([]);

  const rawActive = activeIndex !== undefined ? activeIndex : internalActive;
  const currentActive = total > 0 && rawActive >= 0 && rawActive < total ? rawActive : 0;

  const setActive = useCallback(
    (next: number) => {
      if (activeIndex === undefined) setInternalActive(next);
      onActiveIndexChange?.(next);
    },
    [activeIndex, onActiveIndexChange],
  );

  const handleKeyDown = useCallback(
    (index: number, e: KeyboardEvent<HTMLElement>) => {
      const next = nextGridIndex(index, rows, cols, e.key, e.ctrlKey || e.metaKey);
      if (next === null) return;
      e.preventDefault();
      e.stopPropagation();
      if (next !== index) {
        setActive(next);
      }
      const target = cellRefs.current[next];
      if (target) target.focus();
    },
    [rows, cols, setActive],
  );

  return (
    <div
      role="grid"
      aria-label={ariaLabel}
      className={className}
      style={style}
      onMouseLeave={onMouseLeave}
      onBlur={onBlur}
    >
      {Array.from({ length: rows }, (_, row) => (
        <div key={row} role="row" className={rowClassName} style={rowStyle}>
          {Array.from({ length: cols }, (_, col) => {
            const index = row * cols + col;
            const tabIndex: 0 | -1 = index === currentActive ? 0 : -1;
            return renderCell({
              index,
              row,
              col,
              tabIndex,
              role: "gridcell",
              ref: (el) => {
                cellRefs.current[index] = el;
              },
              onKeyDown: (e) => handleKeyDown(index, e),
              onFocus: () => {
                if (index !== currentActive) setActive(index);
              },
            });
          })}
        </div>
      ))}
    </div>
  );
}

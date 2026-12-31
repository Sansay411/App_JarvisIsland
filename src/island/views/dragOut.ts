// Dragging files out of the island into Explorer or any window.

import { type PointerEvent as RPointerEvent, useRef } from "react";
import { ipc, isTauri } from "../../lib/ipc";
import { beginDragOut, endDragOut } from "../dragGuard";

/** Starts the native drag once the pointer moved 4 px with the button down.
 *  With no paths there is nothing to drag. */
export function useDragOut(paths: string[]) {
  const start = useRef<{ x: number; y: number } | null>(null);
  const pathsRef = useRef(paths);
  pathsRef.current = paths;
  return {
    onPointerDown: (e: RPointerEvent) => {
      if (pathsRef.current.length === 0 || e.button !== 0) return;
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
      const files = pathsRef.current;
      if (!isTauri() || files.length === 0) return;
      beginDragOut(files);
      void ipc.hub
        .shelfDragOut(files)
        .catch(() => undefined)
        // Events queued during the modal drag loop may still arrive just after it.
        .finally(() => window.setTimeout(endDragOut, 400));
    },
    onPointerUp: () => {
      start.current = null;
    },
  };
}

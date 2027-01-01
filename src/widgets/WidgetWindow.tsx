// A widget in a window of its own. The window is the card: drag it by any
// empty place, stretch it by any edge. Everything else is in an ordinary menu
// in words (`widgets/menu.rs`): the right button, or «Меню» under the pointer.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { type PointerEvent, type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { errorMessage, isTauri } from "../lib/ipc";
import { widgetIpc } from "../store/widgets";
import { startFeeds } from "./feeds";
import { sizeOfBox, type Widget, type WidgetPatch, type WidgetSize } from "./model";
import { WidgetCard } from "./WidgetCard";

/** The sizes a widget is drawn for; a stretched window scales them. */
const DRAWN: Record<WidgetSize, [number, number]> = { s: [170, 170], m: [350, 170], l: [350, 350] };

/** What the window has become under the hand: the drawing that suits its shape
 *  and how much bigger it is. A page of JARVIS lays itself out. */
function useShape(ref: RefObject<HTMLDivElement | null>, w: Widget): { size: WidgetSize; scale: number } {
  const [shape, setShape] = useState({ size: w.size, scale: 1 });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => {
      const { clientWidth: width, clientHeight: height } = el;
      if (!width || !height) return;
      const size = sizeOfBox(width, height);
      const [dw, dh] = DRAWN[size];
      const scale = Math.min(4, Math.max(0.55, Math.min(width / dw, height / dh)));
      setShape((old) => (old.size === size && Math.abs(old.scale - scale) < 0.004 ? old : { size, scale }));
    };
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(el);
    return () => seen.disconnect();
  }, [ref]);
  return w.kind === "html" ? { size: w.size, scale: 1 } : shape;
}

const PRESSED = "button, a, input, textarea, select, [role='slider'], [data-no-drag]";

const EDGES = ["North", "South", "West", "East", "NorthWest", "NorthEast", "SouthWest", "SouthEast"] as const;

export function WidgetShell({
  widget,
  change,
  error,
  onMenu,
}: {
  widget: Widget;
  change: (p: WidgetPatch) => void;
  error?: string | null;
  onMenu: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const { size, scale } = useShape(box, widget);
  const drag = () => {
    if (isTauri() && !widget.locked) void getCurrentWindow().startDragging();
  };
  return (
    <div
      ref={box}
      className={`ww${widget.locked ? " is-locked" : ""}`}
      style={{ ["--ww-scale" as string]: scale }}
      onPointerDown={(e: PointerEvent<HTMLDivElement>) => {
        if (e.button === 0 && e.target instanceof Element && !e.target.closest(PRESSED)) drag();
      }}
      onContextMenu={(e) => {
        if (e.target instanceof HTMLTextAreaElement) return;
        e.preventDefault();
        onMenu();
      }}
    >
      <WidgetCard
        widget={size === widget.size ? widget : { ...widget, size }}
        island={false}
        onChange={change}
        onDrag={drag}
        onMenu={onMenu}
      >
        <button type="button" className="ww-more" aria-haspopup="menu" onClick={onMenu}>
          Меню
        </button>
        {error && (
          <p className="ww-error" role="alert">
            {error}
          </p>
        )}
        {!widget.locked &&
          EDGES.map((edge) => (
            <span
              key={edge}
              className={`ww-edge is-${edge.toLowerCase()}`}
              data-no-drag
              aria-hidden="true"
              onPointerDown={(e) => {
                e.stopPropagation();
                if (isTauri() && e.button === 0) void getCurrentWindow().startResizeDragging(edge);
              }}
            />
          ))}
      </WidgetCard>
    </div>
  );
}

export default function WidgetWindow({ id }: { id: string }) {
  const [widget, setWidget] = useState<Widget | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setWidget(await widgetIpc.get(id));
    } catch {
      /* deleted: the window is being closed */
    }
  }, [id]);

  useEffect(() => {
    void load();
    const again = () => void load();
    window.addEventListener("jarvis:widget", again);
    return () => window.removeEventListener("jarvis:widget", again);
  }, [load]);

  const kind = widget?.kind;
  // biome-ignore lint/correctness/useExhaustiveDependencies: the kind of a widget never changes
  useEffect(() => {
    // A page's window may not call the rest of the app and needs none of it.
    if (widget && kind !== "html") void startFeeds([widget.kind]);
  }, [kind]);

  useEffect(() => {
    if (!error) return;
    const t = window.setTimeout(() => setError(null), 5000);
    return () => window.clearTimeout(t);
  }, [error]);

  const change = (patch: WidgetPatch) => {
    setWidget((w) => w && { ...w, ...patch });
    widgetIpc.update(id, patch).then(setWidget, (e) => {
      setError(errorMessage(e));
      void load();
    });
  };
  const onMenu = () => void widgetIpc.menu(id).catch((e) => setError(errorMessage(e)));
  return widget && <WidgetShell widget={widget} change={change} error={error} onMenu={onMenu} />;
}

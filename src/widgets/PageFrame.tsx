// The page JARVIS has written, in a sandboxed frame. It can only send a few
// messages; whatever it says is checked here and again in Rust. `data` and
// `save` are how it remembers what the user has entered.

import { useEffect, useRef, useState } from "react";
import { isTauri } from "../lib/ipc";
import { widgetIpc } from "../store/widgets";
import type { Widget } from "./model";

/** QA outside the app: pages by widget id. */
export const QA_PAGES: Record<string, string> = {};

export function PageFrame({ widget, onDrag, onMenu }: { widget: Widget; onDrag?: () => void; onMenu?: () => void }) {
  const ref = useRef<HTMLIFrameElement>(null);
  const [loaded, setLoaded] = useState(false);
  const { id, rev } = widget;
  const calls = useRef({ onDrag, onMenu });
  calls.current = { onDrag, onMenu };

  useEffect(() => {
    let saving: number | undefined;
    let last: unknown;
    const store = () => {
      saving = undefined;
      if (isTauri()) void widgetIpc.saveData(id, last).catch(() => {});
    };
    const onMessage = (e: MessageEvent) => {
      if (!ref.current || e.source !== ref.current.contentWindow) return;
      const m = (e.data as { jarvis?: { type?: unknown; text?: unknown; data?: unknown } } | null)?.jarvis;
      if (!m || typeof m !== "object") return;
      if (m.type === "ready") {
        setLoaded(true);
        if (isTauri()) void widgetIpc.report(id, rev, null).catch(() => {});
      } else if (m.type === "error" && typeof m.text === "string") {
        if (isTauri()) void widgetIpc.report(id, rev, m.text.slice(0, 300)).catch(() => {});
      } else if (m.type === "save") {
        last = m.data ?? null;
        if (saving === undefined) saving = window.setTimeout(store, 400);
      } else if (m.type === "drag") calls.current.onDrag?.();
      else if (m.type === "menu") calls.current.onMenu?.();
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
      if (saving !== undefined) {
        window.clearTimeout(saving);
        store();
      }
    };
  }, [id, rev]);

  const page = isTauri() ? { src: widget.src } : { srcDoc: QA_PAGES[id] ?? "" };
  return (
    <iframe
      ref={ref}
      key={widget.src || id}
      className={`w-page${loaded ? " is-loaded" : ""}`}
      title={widget.title}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      onLoad={() => setLoaded(true)}
      {...page}
    />
  );
}

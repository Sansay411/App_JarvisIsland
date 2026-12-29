import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { isTauri } from "../lib/ipc";
import { startPrefsFeed, usePrefs } from "../store/prefs";
import { Companion } from "./Companion";
import { ControlFrame } from "./ControlFrame";
import { CardView } from "./cards/CardView";
import {
  clampToViewport,
  computeArrowGeometry,
  cssToPhysicalRect,
  physicalToCssPoint,
  physicalToCssRect,
  placeCaption,
  placeCard,
  rectsOverlap,
  type ViewportSize,
} from "./coords";
import { type ActiveItem, liveItems, mergeItems, wrapItem } from "./items";
import { manageOverlayListeners } from "./listeners";
import type {
  CssRect,
  OverlayArrowItem,
  OverlayBubbleItem,
  OverlayCaptionItem,
  OverlayCardItem,
  OverlayCursorPayload,
  OverlayCursorState,
  OverlayDrawPayload,
  OverlayItem,
  OverlayMarkItem,
  OverlayMonitor,
  OverlayNumberItem,
  OverlayRingItem,
  OverlaySnapshot,
  OverlayTone,
  Point2D,
  ScreenRect,
} from "./types";
import "./overlay.css";

export interface OverlayQaProps {
  items: OverlayItem[];
  monitor: OverlayMonitor;
  cursor?: OverlayCursorState | null;
  pulseSeq?: number;
  reducedMotion?: boolean;
  onDismissCard?: (id: string) => void;
  onCancelGuide?: () => void;
}

export interface OverlayAppProps {
  qa?: OverlayQaProps;
}

const DEFAULT_MONITOR: OverlayMonitor = {
  originX: 0,
  originY: 0,
  width: 1920,
  height: 1080,
  scale: 1,
};

const CARD_DEFAULT_W = 416;
const CARD_DEFAULT_H = 160;
const PILL_EST_W = 340;
const PILL_EST_H = 92;

export function toneColors(tone: OverlayTone | undefined): { ink: string; hi: string; glow: string } {
  switch (tone) {
    case "ok":
      return { ink: "var(--ok)", hi: "var(--ok-hi)", glow: "var(--ok-glow)" };
    case "warn":
      return { ink: "var(--warn)", hi: "var(--warn-hi)", glow: "var(--warn-glow)" };
    case "danger":
      return { ink: "var(--danger)", hi: "var(--danger-hi)", glow: "var(--danger-glow)" };
    default:
      return { ink: "var(--amber)", hi: "var(--amber-hi)", glow: "var(--amber-glow)" };
  }
}

function rectsEqual(a: ScreenRect[], b: ScreenRect[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const ra = a[i];
    const rb = b[i];
    if (!ra || !rb || ra.x !== rb.x || ra.y !== rb.y || ra.width !== rb.width || ra.height !== rb.height) {
      return false;
    }
  }
  return true;
}

interface DraggableCardProps {
  card: OverlayCardItem;
  monitor: OverlayMonitor;
  viewport: ViewportSize;
  onClose: (id: string) => void;
  onMoved: () => void;
}

function DraggableCard({ card, monitor, viewport, onClose, onMoved }: DraggableCardProps) {
  const shellRef = useRef<HTMLDivElement | null>(null);
  const anchorCss = useMemo(
    () => (card.anchor ? physicalToCssRect(card.anchor, monitor) : undefined),
    [card.anchor, monitor],
  );
  const [size, setSize] = useState({ w: CARD_DEFAULT_W, h: CARD_DEFAULT_H });
  const initial = useMemo(() => placeCard(anchorCss, viewport, size.w, size.h), [anchorCss, viewport, size]);
  const [offset, setOffset] = useState<Point2D>({ x: 0, y: 0 });
  const pos = clampToViewport(initial.x + offset.x, initial.y + offset.y, size.w, size.h, viewport, 12, 12);
  const [dragging, setDragging] = useState(false);
  const dragOrigin = useRef<{ pointerX: number; pointerY: number; startX: number; startY: number } | null>(null);

  useLayoutEffect(() => {
    const el = shellRef.current;
    if (!el) return;
    const measure = () =>
      setSize((s) =>
        s.w === el.offsetWidth && s.h === el.offsetHeight ? s : { w: el.offsetWidth, h: el.offsetHeight },
      );
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    onMoved();
  }, [pos.x, pos.y, onMoved]);

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragOrigin.current = { pointerX: e.clientX, pointerY: e.clientY, startX: pos.x, startY: pos.y };
    setDragging(true);
  };

  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const o = dragOrigin.current;
    if (!o) return;
    const el = shellRef.current;
    const w = el ? el.offsetWidth : CARD_DEFAULT_W;
    const h = el ? el.offsetHeight : CARD_DEFAULT_H;
    const next = clampToViewport(
      o.startX + (e.clientX - o.pointerX),
      o.startY + (e.clientY - o.pointerY),
      w,
      h,
      viewport,
      12,
      12,
    );
    setOffset({ x: next.x - initial.x, y: next.y - initial.y });
  };

  const onPointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragOrigin.current) return;
    dragOrigin.current = null;
    setDragging(false);
    try {
      e.currentTarget.releasePointerCapture(e.pointerId);
    } catch {
      // Ignore if pointer capture already ended.
    }
    onMoved();
  };

  return (
    <div
      ref={shellRef}
      className={`ov-card-shell${dragging ? " ov-card-shell--dragging" : ""}`}
      data-overlay-interactive=""
      style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
    >
      <div
        className="ov-card-grip"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        title="Перетащить"
      >
        <span className="ov-card-grip-bar" aria-hidden="true" />
      </div>
      <CardView spec={card.spec} onClose={() => onClose(card.id)} />
    </div>
  );
}

export interface OverlayObserverFactory {
  createMutationObserver: (cb: () => void) => {
    observe: (target: Node, options?: MutationObserverInit) => void;
    disconnect: () => void;
  };
  createResizeObserver: (cb: () => void) => {
    observe: (target: Element) => void;
    disconnect: () => void;
  };
}

/**
 * Observes mutations only inside the interactive container (captions & cards)
 * while keeping ResizeObserver on the overlay root. Non-interactive siblings
 * like Companion stay outside the MutationObserver subtree.
 */
export function attachInteractiveObservers(
  root: Element,
  interactive: Node | null,
  onChange: () => void,
  factory: OverlayObserverFactory = {
    createMutationObserver: (cb) => new MutationObserver(cb),
    createResizeObserver: (cb) => new ResizeObserver(cb),
  },
): () => void {
  const mo = interactive ? factory.createMutationObserver(onChange) : null;
  if (mo && interactive) {
    mo.observe(interactive, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["style", "class", "data-overlay-interactive"],
    });
  }
  const ro = factory.createResizeObserver(onChange);
  ro.observe(root);
  return () => {
    mo?.disconnect();
    ro.disconnect();
  };
}

export default function OverlayApp({ qa }: OverlayAppProps) {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const interactiveRef = useRef<HTMLDivElement | null>(null);
  const lastReportedRef = useRef<ScreenRect[]>([]);
  const rafRef = useRef<number | null>(null);

  const [active, setActive] = useState<ActiveItem[]>(() => (qa ? qa.items.map((it) => wrapItem(it, Date.now())) : []));
  const [reportedMonitor, setMonitor] = useState<OverlayMonitor>(() => qa?.monitor ?? DEFAULT_MONITOR);
  const [cursor, setCursor] = useState<OverlayCursorState | null>(() => qa?.cursor ?? null);
  const [pulseSeq, setPulseSeq] = useState<number>(() => qa?.pulseSeq ?? 0);
  const nativeReducedMotion = usePrefs((s) => s.reduceMotion);
  const reducedMotion = qa ? (qa.reducedMotion ?? false) : nativeReducedMotion;
  const [viewport, setViewport] = useState(() => ({
    width: window.innerWidth,
    height: window.innerHeight,
    scale: window.devicePixelRatio,
  }));
  const monitor = useMemo(
    () =>
      qa || !isTauri()
        ? reportedMonitor
        : {
            ...reportedMonitor,
            scale: viewport.scale || reportedMonitor.scale,
          },
    [reportedMonitor, qa, viewport.scale],
  );

  // Real sizes of captions and ring labels (`data-measure`), so they are
  // placed by what they are, not by a guess.
  const [sizes, setSizes] = useState<Record<string, { w: number; h: number }>>({});
  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const next: Record<string, { w: number; h: number }> = {};
    root.querySelectorAll<HTMLElement>("[data-measure]").forEach((el) => {
      const k = el.dataset.measure;
      if (k) next[k] = { w: el.offsetWidth, h: el.offsetHeight };
    });
    const keys = Object.keys(next);
    setSizes((prev) => {
      const same =
        keys.length === Object.keys(prev).length &&
        keys.every((k) => prev[k]?.w === next[k]?.w && prev[k]?.h === next[k]?.h);
      return same ? prev : next;
    });
  }, [active, viewport]);

  // Sync QA harness props directly.
  useEffect(() => {
    if (!qa) return;
    setActive(qa.items.map((it) => wrapItem(it, Date.now())));
    setMonitor(qa.monitor);
    setCursor(qa.cursor ?? null);
  }, [qa?.items, qa?.monitor, qa?.cursor]);

  useEffect(() => {
    if (qa?.pulseSeq !== undefined) setPulseSeq(qa.pulseSeq);
  }, [qa?.pulseSeq]);

  // Track viewport size.
  useEffect(() => {
    const onResize = () =>
      setViewport({ width: window.innerWidth, height: window.innerHeight, scale: window.devicePixelRatio });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  // Connect to Tauri backend when running inside the real overlay window.
  useEffect(() => {
    if (qa || !isTauri()) return;
    let alive = true;

    const applyDraw = (payload: OverlayDrawPayload) => {
      if (!alive) return;
      if (payload.monitor) setMonitor(payload.monitor);
      const now = Date.now();
      const incoming = payload.items.map((it) => wrapItem(it, now));
      setActive((prev) => mergeItems(prev, incoming, payload.replace));
    };

    // The companion wears the island's current look.
    void startPrefsFeed();

    const listeners = manageOverlayListeners([
      listen<OverlayDrawPayload>("overlay:draw", (e) => applyDraw(e.payload)),
      listen("overlay:clear", () => {
        if (alive) {
          setActive([]);
          setCursor(null);
        }
      }),
      listen<OverlayCursorPayload>("overlay:cursor", (e) => {
        if (!alive) return;
        if (e.payload.monitor) setMonitor(e.payload.monitor);
        setCursor(e.payload.cursor ?? null);
      }),
      listen("overlay:pulse", () => {
        if (alive) setPulseSeq((n) => n + 1);
      }),
    ]);
    void listeners.ready.then(() => {
      if (!alive) return;
      void invoke<OverlaySnapshot>("overlay_ready")
        .then((snap) => {
          if (!alive) return;
          setMonitor(snap.monitor);
          const now = Date.now();
          setActive(snap.items.map((it) => wrapItem(it, now)));
          setCursor(snap.cursor ?? null);
        })
        .catch(() => {});
    });

    return () => {
      alive = false;
      listeners.dispose();
    };
  }, [qa]);

  // Auto-hide timed items and tell Rust to hide the window once empty.
  useEffect(() => {
    if (qa) return;
    const timed = active.filter((a) => a.expiresAt !== null);
    if (timed.length === 0) return;

    const soonest = Math.min(...timed.map((a) => a.expiresAt as number));
    const delay = Math.max(40, soonest - Date.now() + 20);
    const timer = window.setTimeout(() => {
      const now = Date.now();
      setActive((prev) => {
        const remaining = liveItems(prev, now);
        if (remaining.length === 0 && prev.length > 0 && isTauri()) {
          void invoke("overlay_dismiss_item", { id: null, empty: true }).catch(() => {});
        }
        return remaining;
      });
    }, delay);

    return () => window.clearTimeout(timer);
  }, [active, qa]);

  // Report all [data-overlay-interactive] bounding rects to Rust for cursor hit-testing.
  const reportInteractiveRects = useCallback(() => {
    if (qa || !isTauri()) return;
    if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
    rafRef.current = requestAnimationFrame(() => {
      rafRef.current = null;
      const container = interactiveRef.current ?? rootRef.current;
      if (!container) return;
      const nodes = container.querySelectorAll<HTMLElement>("[data-overlay-interactive]");
      const rects: ScreenRect[] = [];
      nodes.forEach((el) => {
        const r = el.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) {
          rects.push(cssToPhysicalRect(r, monitor));
        }
      });
      if (!rectsEqual(rects, lastReportedRef.current)) {
        lastReportedRef.current = rects;
        void invoke("overlay_set_interactive_rects", { rects }).catch(() => {});
      }
    });
  }, [monitor, qa]);

  useEffect(() => {
    reportInteractiveRects();
    if (qa || !isTauri() || !rootRef.current) return;

    const detach = attachInteractiveObservers(rootRef.current, interactiveRef.current, reportInteractiveRects);

    return () => {
      detach();
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
    };
  }, [active, monitor, viewport, reportInteractiveRects, qa]);

  const handleDismissCard = useCallback(
    (id: string) => {
      if (qa?.onDismissCard) {
        qa.onDismissCard(id);
        return;
      }
      setActive((prev) => {
        const next = prev.filter((a) => a.key !== id);
        if (isTauri()) {
          void invoke("overlay_dismiss_item", { id, empty: next.length === 0 }).catch(() => {});
        }
        return next;
      });
    },
    [qa],
  );

  const handleCancelGuide = useCallback(() => {
    if (qa?.onCancelGuide) {
      qa.onCancelGuide();
      return;
    }
    setActive([]);
    if (isTauri()) {
      void invoke("overlay_cancel_guide").catch(() => {});
    }
  }, [qa]);

  const rings = active.filter((a): a is ActiveItem & { item: OverlayRingItem } => a.item.kind === "ring");
  const arrows = active.filter((a): a is ActiveItem & { item: OverlayArrowItem } => a.item.kind === "arrow");
  const captions = active.filter((a): a is ActiveItem & { item: OverlayCaptionItem } => a.item.kind === "caption");
  const cards = active.filter((a): a is ActiveItem & { item: OverlayCardItem } => {
    if (a.item.kind !== "card") return false;
    if (!a.item.anchor) return true;
    const box = physicalToCssRect(a.item.anchor, monitor);
    return rectsOverlap(
      { ...box, w: Math.max(box.w, 1), h: Math.max(box.h, 1) },
      { x: 0, y: 0, w: monitor.width / monitor.scale, h: monitor.height / monitor.scale },
    );
  });
  const numbers = active.filter((a): a is ActiveItem & { item: OverlayNumberItem } => a.item.kind === "number");
  const lastCardId = cards.at(-1)?.item.id;
  useEffect(() => {
    if (!lastCardId) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.repeat) return;
      event.preventDefault();
      handleDismissCard(lastCardId);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [lastCardId, handleDismissCard]);
  const marks = useMemo(
    () =>
      active
        .filter((a): a is ActiveItem & { item: OverlayMarkItem } => a.item.kind === "mark")
        .map(({ key, item }) => ({ key, item })),
    [active],
  );
  const bubbles = useMemo(
    () =>
      active
        .filter((a): a is ActiveItem & { item: OverlayBubbleItem } => a.item.kind === "bubble")
        .map(({ key, item }) => ({ key, item })),
    [active],
  );

  const primaryRingCss: CssRect | undefined = rings[0]
    ? physicalToCssRect({ x: rings[0].item.x, y: rings[0].item.y, w: rings[0].item.w, h: rings[0].item.h }, monitor)
    : undefined;

  const sizeOf = (k: string, w: number, h: number) => sizes[k] ?? { w, h };

  const captionBoxes = new Map<string, CssRect>();
  for (const { key, item } of captions) {
    const explicit =
      typeof item.x === "number" && typeof item.y === "number"
        ? physicalToCssPoint({ x: item.x, y: item.y }, monitor)
        : undefined;
    const targetCss = item.targetRect ? physicalToCssRect(item.targetRect, monitor) : primaryRingCss;
    const size = sizeOf(`cap-${key}`, PILL_EST_W, PILL_EST_H);
    const pos = placeCaption(explicit, targetCss, viewport, size.w, size.h);
    captionBoxes.set(key, { x: pos.x, y: pos.y, w: size.w, h: size.h });
  }

  const labelBoxes = new Map<string, CssRect>();
  for (const { key, item } of rings) {
    if (!item.label || !item.label.trim()) continue;
    const css = physicalToCssRect({ x: item.x, y: item.y, w: item.w, h: item.h }, monitor);
    const size = sizeOf(`lbl-${key}`, 160, 28);
    const cx = css.x + css.w / 2 - size.w / 2;
    const tries = [
      { x: cx, y: css.y - size.h - 14 },
      { x: cx, y: css.y + css.h + 14 },
      { x: css.x + css.w + 14, y: css.y + css.h / 2 - size.h / 2 },
      { x: css.x - size.w - 14, y: css.y + css.h / 2 - size.h / 2 },
    ].map((p) => clampToViewport(p.x, p.y, size.w, size.h, viewport, 12, 12));
    const fits = (p: Point2D) => {
      const box = { x: p.x, y: p.y, w: size.w, h: size.h };
      return !rectsOverlap(box, css, 4) && ![...captionBoxes.values()].some((c) => rectsOverlap(box, c, 6));
    };
    const pos = tries.find(fits) ?? tries[0]!;
    labelBoxes.set(key, { x: pos.x, y: pos.y, w: size.w, h: size.h });
  }
  const arrowAvoid = [...captionBoxes.values(), ...labelBoxes.values()];

  return (
    <div ref={rootRef} className="ov-root" data-reduced-motion={reducedMotion ? "true" : "false"} aria-live="polite">
      <ControlFrame active={!!cursor?.visible} typing={cursor?.state === "typing"} reducedMotion={reducedMotion} />

      {/* Vector layer: rings and curved arrows */}
      <svg className="ov-svg" shapeRendering="geometricPrecision">
        <defs>
          <filter id="ov-amber-blur" x="-40%" y="-40%" width="180%" height="180%">
            <feGaussianBlur stdDeviation="5" />
          </filter>
        </defs>

        {rings.map(({ key, item }) => {
          const css = physicalToCssRect({ x: item.x, y: item.y, w: item.w, h: item.h }, monitor);
          const pad = 5;
          const x = css.x - pad;
          const y = css.y - pad;
          const w = Math.max(16, css.w + pad * 2);
          const h = Math.max(16, css.h + pad * 2);
          const rx = Math.min(14, Math.max(8, Math.min(w, h) * 0.28));
          const c = toneColors(item.tone);

          return (
            <g key={key}>
              <rect
                className="ov-ring-halo"
                x={x}
                y={y}
                width={w}
                height={h}
                rx={rx}
                stroke={c.glow}
                filter="url(#ov-amber-blur)"
              />
              <rect className="ov-ring-underlay" x={x} y={y} width={w} height={h} rx={rx} strokeWidth={5} />
              <rect
                className="ov-ring-stroke"
                x={x}
                y={y}
                width={w}
                height={h}
                rx={rx}
                stroke={c.ink}
                strokeWidth={2.4}
                pathLength={1}
              />
              <rect
                className="ov-ring-inner"
                x={x + 1.5}
                y={y + 1.5}
                width={Math.max(4, w - 3)}
                height={Math.max(4, h - 3)}
                rx={Math.max(4, rx - 1.5)}
                stroke={c.hi}
                strokeWidth={1}
              />
              {pulseSeq > 0 ? (
                <rect
                  key={`${key}-pulse-${pulseSeq}`}
                  className="ov-ring-ripple"
                  x={x}
                  y={y}
                  width={w}
                  height={h}
                  rx={rx}
                  stroke={c.hi}
                />
              ) : null}
            </g>
          );
        })}

        {arrows.map(({ key, item }) => {
          const toCss = physicalToCssPoint(item.to, monitor);
          const fromCss = item.from ? physicalToCssPoint(item.from, monitor) : undefined;
          const targetCss = item.targetRect ? physicalToCssRect(item.targetRect, monitor) : primaryRingCss;
          const curve = computeArrowGeometry(toCss, fromCss, targetCss, viewport, arrowAvoid);
          const c = toneColors(item.tone);
          const d = `M ${curve.start.x.toFixed(1)} ${curve.start.y.toFixed(1)} Q ${curve.control.x.toFixed(1)} ${curve.control.y.toFixed(1)} ${curve.end.x.toFixed(1)} ${curve.end.y.toFixed(1)}`;

          return (
            <g key={key} className="ov-arrow-group">
              <path d={d} className="ov-arrow-underlay" />
              <path
                d={d}
                className="ov-arrow-path"
                stroke={c.ink}
                pathLength={1}
                style={{ filter: `drop-shadow(0 0 6px ${c.glow})` }}
              />
              <g
                transform={`translate(${curve.end.x.toFixed(1)} ${curve.end.y.toFixed(1)}) rotate(${curve.angleDeg.toFixed(1)})`}
              >
                <path d="M -11 -6.5 L 0 0 L -11 6.5" className="ov-arrow-underlay" />
                <path d="M -11 -6.5 L 0 0 L -11 6.5" className="ov-arrow-head" stroke={c.hi} />
              </g>
            </g>
          );
        })}
      </svg>

      {/* Ring floating labels */}
      {rings.map(({ key, item }) => {
        const box = labelBoxes.get(key);
        if (!box || !item.label) return null;
        const c = toneColors(item.tone);
        return (
          <div
            key={`${key}-lbl`}
            className="ov-ring-label"
            data-measure={`lbl-${key}`}
            style={{ left: `${box.x}px`, top: `${box.y}px` }}
          >
            <span className="ov-ring-label-dot" style={{ background: c.ink, color: c.ink }} />
            <span>{item.label}</span>
          </div>
        );
      })}

      {/* Numbered badges: «нажми семь» */}
      {numbers.map(({ key, item }) => {
        const css = physicalToCssRect({ x: item.x, y: item.y, w: item.w, h: item.h }, monitor);
        return (
          <span
            key={key}
            className="ov-number"
            style={{ left: `${Math.max(2, css.x - 6)}px`, top: `${Math.max(2, css.y - 6)}px` }}
          >
            {item.n}
          </span>
        );
      })}

      {/* Interactive layer: isolated from Companion mutations for hit-test observation */}
      <div ref={interactiveRef} style={{ display: "contents" }}>
        {/* Caption pills */}
        {captions.map(({ key, item }) => {
          const pos = captionBoxes.get(key) ?? { x: 0, y: 0 };
          const hasSteps = typeof item.step === "number" && typeof item.total === "number" && item.total > 0;
          const stepCount = hasSteps ? Math.min(item.total as number, 10) : 0;

          return (
            <div
              key={key}
              className={`ov-caption${item.tone === "ok" ? " ov-caption--ok" : ""}`}
              data-measure={`cap-${key}`}
              style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
            >
              {hasSteps || item.badge || item.closable ? (
                <div className="ov-caption-top">
                  <div className="ov-caption-meta">
                    {item.badge ? <span className="ov-caption-badge">{item.badge}</span> : null}
                    {hasSteps ? (
                      <>
                        <span className="ov-step-dots" aria-hidden="true">
                          {Array.from({ length: stepCount }, (_, idx) => {
                            const n = idx + 1;
                            const cls =
                              n < (item.step as number)
                                ? "ov-step-dot ov-step-dot--done"
                                : n === item.step
                                  ? "ov-step-dot ov-step-dot--active"
                                  : "ov-step-dot";
                            return <span key={n} className={cls} />;
                          })}
                        </span>
                        <span className="ov-caption-step">
                          Шаг {item.step} из {item.total}
                        </span>
                      </>
                    ) : null}
                  </div>
                  {item.closable ? (
                    <button
                      type="button"
                      className="icon-btn ov-caption-close"
                      data-overlay-interactive=""
                      onClick={handleCancelGuide}
                      aria-label="Остановить подсказку"
                      title="Остановить (Esc)"
                    >
                      <svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true">
                        <path
                          d="M2.5 2.5L9.5 9.5M9.5 2.5L2.5 9.5"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                        />
                      </svg>
                    </button>
                  ) : null}
                </div>
              ) : null}

              <p className="ov-caption-text">{item.text}</p>

              {item.hint ? (
                <div className="ov-caption-hint">
                  <span>{item.hint}</span>
                  <span>·</span>
                  <kbd className="ov-kbd">Esc</kbd>
                  <span>отмена</span>
                </div>
              ) : null}
            </div>
          );
        })}

        {/* Draggable interactive cards */}
        {cards.map(({ key, item }) => (
          <DraggableCard
            key={key}
            card={item}
            monitor={monitor}
            viewport={viewport}
            onClose={handleDismissCard}
            onMoved={reportInteractiveRects}
          />
        ))}
      </div>

      {/* The flying companion: marks, bubbles, rides the second cursor */}
      <Companion
        marks={marks}
        bubbles={bubbles}
        cursor={cursor}
        monitor={monitor}
        viewport={viewport}
        reducedMotion={reducedMotion}
      />

      {/* Click-through virtual second cursor for Jarvis */}
      {cursor &&
        cursor.visible &&
        (() => {
          const pt = physicalToCssPoint({ x: cursor.x, y: cursor.y }, monitor);
          const cx = Math.max(0, Math.min(viewport.width, pt.x));
          const cy = Math.max(0, Math.min(viewport.height, pt.y));
          const nearRight = cx > viewport.width - 190;
          const nearBottom = cy > viewport.height - 46;
          return (
            <div
              className={`ov-vcursor ov-vcursor--${cursor.state}`}
              style={{ transform: `translate3d(${cx}px, ${cy}px, 0)` }}
              aria-hidden="true"
            >
              {cursor.clickSeq > 0 && <span key={cursor.clickSeq} className="ov-vcursor-ripple" />}
              <svg className="ov-vcursor-svg" width="24" height="24" viewBox="0 0 24 24" fill="none">
                <path
                  d="M4.2 2.8L18.4 12.1L11.7 13.7L8.4 20.1L4.2 2.8Z"
                  fill="var(--amber)"
                  stroke="#121318"
                  strokeWidth="1.75"
                  strokeLinejoin="round"
                />
                <circle cx="9.6" cy="11.2" r="2.1" fill="#fff4dc" />
              </svg>
              <div className={`ov-vcursor-tag${nearRight ? " is-left" : ""}${nearBottom ? " is-above" : ""}`}>
                <span className="ov-vcursor-dot" />
                <span>{cursor.label ? `Джарвис · ${cursor.label}` : "Джарвис"}</span>
              </div>
            </div>
          );
        })()}
    </div>
  );
}

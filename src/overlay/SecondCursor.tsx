// JARVIS's own cursor. It flies to where he works, presses, types, and never
// takes the user's mouse. A ribbon of light follows it. One rAF loop moves
// both while the cursor flies and the light fades, and stops after that.

import { useEffect, useRef, useState } from "react";
import { physicalToCssPoint, type ViewportSize } from "./coords";
import { fallbackTravelMs, flightPoint, freshTrail, leanFor, ribbon, type TrailPoint } from "./cursorFlight";
import { homePoint } from "./marks";
import type { OverlayCursorState, OverlayMonitor, Point2D } from "./types";

interface Props {
  cursor: OverlayCursorState | null;
  monitor: OverlayMonitor;
  viewport: ViewportSize;
  reducedMotion: boolean;
}

/** The label goes once the cursor has rested this long. */
const LABEL_MS = 1800;

/** The ribbon from the outside in: a soft edge, the colour, a white core. */
const LIGHT: { width: number; colour: string }[] = [
  { width: 26, colour: "rgba(64, 160, 255, 0.1)" },
  { width: 18, colour: "rgba(72, 176, 255, 0.2)" },
  { width: 11, colour: "rgba(120, 206, 255, 0.5)" },
  { width: 5, colour: "rgba(255, 255, 255, 0.95)" },
];

function drawLight(canvas: HTMLCanvasElement | null, points: TrailPoint[], now: number) {
  const g = canvas?.getContext("2d");
  if (!canvas || !g) return;
  g.clearRect(0, 0, canvas.width, canvas.height);
  for (const { width, colour } of LIGHT) {
    const shape = ribbon(points, now, width);
    if (shape.length === 0) continue;
    g.beginPath();
    shape.forEach((p, i) => (i === 0 ? g.moveTo(p.x, p.y) : g.lineTo(p.x, p.y)));
    g.closePath();
    g.fillStyle = colour;
    g.fill();
  }
}

export function SecondCursor({ cursor, monitor, viewport, reducedMotion }: Props) {
  const root = useRef<HTMLDivElement | null>(null);
  const arrow = useRef<HTMLDivElement | null>(null);
  const light = useRef<HTMLCanvasElement | null>(null);
  const trail = useRef<TrailPoint[]>([]);
  const pos = useRef<Point2D | null>(null);
  const angle = useRef(0);
  const [resting, setResting] = useState(false);
  // What was last shown stays on while the cursor fades out.
  const last = useRef<OverlayCursorState | null>(null);
  if (cursor?.visible) last.current = cursor;
  const shown = Boolean(cursor?.visible);
  const view = last.current;

  const target = view ? physicalToCssPoint({ x: view.x, y: view.y }, monitor) : null;
  const tx = target?.x ?? 0;
  const ty = target?.y ?? 0;
  const travelMs = view?.travelMs;

  useEffect(() => {
    if (!shown) {
      // The next request starts from the island again.
      const t = window.setTimeout(() => {
        pos.current = null;
        angle.current = 0;
        trail.current = [];
        drawLight(light.current, [], 0);
      }, 260);
      return () => window.clearTimeout(t);
    }
    const to = { x: tx, y: ty };
    const from = pos.current ?? homePoint(viewport);
    const dur = reducedMotion ? 0 : (travelMs ?? fallbackTravelMs(from, to));
    const put = (p: Point2D) => {
      pos.current = p;
      if (root.current) root.current.style.transform = `translate3d(${p.x.toFixed(2)}px, ${p.y.toFixed(2)}px, 0)`;
      if (arrow.current) arrow.current.style.rotate = `${angle.current.toFixed(2)}deg`;
    };
    if (dur <= 0) {
      angle.current = 0;
      put(to);
      return;
    }
    put(from);
    let raf = 0;
    let t0 = 0;
    let prevT = 0;
    const step = (now: number) => {
      if (!t0) {
        t0 = now;
        prevT = now;
      }
      const t = Math.min(1, (now - t0) / dur);
      const before = pos.current ?? from;
      const p = flightPoint(from, to, t);
      const dt = Math.max(1, now - prevT);
      prevT = now;
      const wish = t < 1 ? leanFor((p.x - before.x) / dt) : 0;
      angle.current += (wish - angle.current) * Math.min(1, dt / 70);
      // The light starts at the middle of the arrow, not at its tip.
      if (t < 1) trail.current.push({ x: p.x + 9, y: p.y + 10, at: now });
      trail.current = freshTrail(trail.current, now);
      drawLight(light.current, trail.current, now);
      if (t >= 1 && trail.current.length === 0 && Math.abs(angle.current) < 0.2) {
        angle.current = 0;
        put(p);
        return;
      }
      put(p);
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [shown, tx, ty, travelMs, viewport, reducedMotion]);

  const mode = view?.state ?? "moving";
  const label = view?.label?.trim();
  const clickSeq = view?.clickSeq ?? 0;
  useEffect(() => {
    setResting(false);
    if (mode === "typing") return;
    const t = window.setTimeout(() => setResting(true), LABEL_MS);
    return () => window.clearTimeout(t);
    // Any new step of the cursor brings the label back.
  }, [tx, ty, label, mode, clickSeq]);

  if (!view) return null;
  const toLeft = tx > viewport.width - 220;
  const above = ty > viewport.height - 64;
  return (
    <>
      <canvas
        ref={light}
        className={`ov-cursor-light${shown ? "" : " is-gone"}`}
        width={Math.round(viewport.width)}
        height={Math.round(viewport.height)}
      />
      <div ref={root} className={`ov-cursor${shown ? "" : " is-gone"}`} data-mode={mode} aria-hidden="true">
        <span className="ov-cursor-halo" />
        {mode === "click" && <span key={`ring-${clickSeq}`} className="ov-cursor-ring" />}
        <div ref={arrow} className="ov-cursor-lean">
          <svg key={`arrow-${mode === "click" ? clickSeq : 0}`} className="ov-cursor-arrow" viewBox="0 0 28 28">
            <path d="M2.7 4.9C2.1 3.2 3.7 1.7 5.4 2.3L23.8 9.2C25.8 10 25.7 12.8 23.6 13.4L16.6 15.4C16 15.6 15.6 16 15.4 16.6L13.4 23.6C12.8 25.7 10 25.8 9.2 23.8Z" />
          </svg>
        </div>
        {label && (
          <div
            className={`ov-cursor-label${resting ? " is-quiet" : ""}${toLeft ? " is-left" : ""}${above ? " is-above" : ""}`}
          >
            <span>{label}</span>
            {mode === "typing" && <i className="ov-cursor-caret" />}
          </div>
        )}
      </div>
    </>
  );
}

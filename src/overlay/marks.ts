// Hand-drawn marks the companion draws on screen: a loose circle around a
// control, an underline, a box, an arrow. Each mark is a polyline in CSS
// pixels sampled densely enough to look smooth; the pen (and the flying
// companion) follow it by length, so drawing speed is even on any shape.

import type { CssRect, Point2D } from "./types";

export type MarkShape = "circle" | "underline" | "box" | "arrow";

/** Small deterministic noise so a mark looks drawn by hand, the same on every render. */
function rng(seed: number): () => number {
  let s = Math.floor(Math.abs(seed) * 9973) % 2147483647 || 7;
  return () => {
    s = (s * 48271) % 2147483647;
    return s / 2147483647;
  };
}

export function seedOf(id: string): number {
  let h = 0;
  for (let i = 0; i < id.length; i++) h = (h * 31 + id.charCodeAt(i)) | 0;
  return Math.abs(h) + 1;
}

/** Loose ellipse around `r`: starts upper-left, goes round a bit more than
 *  once (the pen overshoots like a real hand) with a gentle wobble. */
function circlePoints(r: CssRect, rand: () => number): Point2D[] {
  const pad = Math.max(10, Math.min(r.w, r.h) * 0.22);
  const cx = r.x + r.w / 2;
  const cy = r.y + r.h / 2;
  const rx = r.w / 2 + pad;
  const ry = r.h / 2 + pad * 0.85;
  const turns = 1.12 + rand() * 0.08;
  const start = Math.PI * (1.12 + rand() * 0.1);
  const n = 96;
  const wob1 = 0.02 + rand() * 0.02;
  const wob2 = rand() * Math.PI * 2;
  const pts: Point2D[] = [];
  for (let i = 0; i <= n; i++) {
    const t = i / n;
    const a = start + t * turns * Math.PI * 2;
    // The second lap drifts outward a touch: two lines, not one.
    const drift = 1 + t * 0.045 + Math.sin(a * 2 + wob2) * wob1;
    pts.push({ x: cx + Math.cos(a) * rx * drift, y: cy + Math.sin(a) * ry * drift });
  }
  return pts;
}

function underlinePoints(r: CssRect, rand: () => number): Point2D[] {
  const y = r.y + r.h + Math.max(5, r.h * 0.12);
  const x0 = r.x - 6;
  const x1 = r.x + r.w + 8;
  const n = 40;
  const pts: Point2D[] = [];
  for (let i = 0; i <= n; i++) {
    const t = i / n;
    pts.push({ x: x0 + (x1 - x0) * t, y: y + Math.sin(t * Math.PI) * 2.5 + (rand() - 0.5) * 0.8 - t * 2 });
  }
  return pts;
}

/** A neat rounded box (a hand-drawn pill around text): rounded corners, a
 *  barely-there wobble, the pen closing a little past where it started. */
function boxPoints(r: CssRect, rand: () => number): Point2D[] {
  const p = 6;
  const x0 = r.x - p;
  const y0 = r.y - p;
  const w = r.w + p * 2;
  const h = r.h + p * 2;
  const rad = Math.min(14, h / 2, w / 2);
  const wob = () => (rand() - 0.5) * 0.9;
  const pts: Point2D[] = [];
  const line = (ax: number, ay: number, bx: number, by: number, n: number) => {
    for (let i = 0; i < n; i++) {
      const t = i / n;
      pts.push({ x: ax + (bx - ax) * t + wob(), y: ay + (by - ay) * t + wob() });
    }
  };
  const arc = (cx: number, cy: number, a0: number, a1: number) => {
    for (let i = 0; i < 8; i++) {
      const a = a0 + ((a1 - a0) * i) / 8;
      pts.push({ x: cx + Math.cos(a) * rad, y: cy + Math.sin(a) * rad });
    }
  };
  // Clockwise from the top-left, after the corner.
  line(x0 + rad, y0, x0 + w - rad, y0, 14);
  arc(x0 + w - rad, y0 + rad, -Math.PI / 2, 0);
  line(x0 + w, y0 + rad, x0 + w, y0 + h - rad, 6);
  arc(x0 + w - rad, y0 + h - rad, 0, Math.PI / 2);
  line(x0 + w - rad, y0 + h, x0 + rad, y0 + h, 14);
  arc(x0 + rad, y0 + h - rad, Math.PI / 2, Math.PI);
  line(x0, y0 + h - rad, x0, y0 + rad, 6);
  arc(x0 + rad, y0 + rad, Math.PI, Math.PI * 1.5);
  // Overshoot along the top, like a pen that does not stop exactly.
  line(x0 + rad, y0, x0 + rad + Math.min(24, w * 0.15), y0 - 1, 4);
  pts.push({ x: x0 + rad + Math.min(24, w * 0.15), y: y0 - 1 });
  return pts;
}

/** A curved arrow from up-left (or wherever there is room) into the rect's edge. */
function arrowPoints(r: CssRect, viewport: { width: number; height: number }, rand: () => number): Point2D[] {
  const cx = r.x + r.w / 2;
  const cy = r.y + r.h / 2;
  const fromLeft = cx > viewport.width / 2;
  const fromAbove = cy > viewport.height / 2;
  const len = 120 + rand() * 30;
  const sx = cx + (fromLeft ? -1 : 1) * len;
  const sy = cy + (fromAbove ? -1 : 1) * len * 0.7;
  // End just outside the rect, on the side facing the start.
  const ex = cx + (fromLeft ? -1 : 1) * (r.w / 2 + 8);
  const ey = cy + (fromAbove ? -1 : 1) * Math.min(r.h / 2 + 4, 14);
  const bend = (fromLeft ? 1 : -1) * 40;
  const mx = (sx + ex) / 2 + bend * 0.3;
  const my = (sy + ey) / 2 - Math.abs(bend);
  const pts: Point2D[] = [];
  const n = 36;
  for (let i = 0; i <= n; i++) {
    const t = i / n;
    const u = 1 - t;
    pts.push({ x: u * u * sx + 2 * u * t * mx + t * t * ex, y: u * u * sy + 2 * u * t * my + t * t * ey });
  }
  // Head: two short strokes back from the tip, drawn as one path.
  const a = pts[n - 3]!;
  const ang = Math.atan2(ey - a.y, ex - a.x);
  const head = 14;
  const h1 = { x: ex - Math.cos(ang - 0.5) * head, y: ey - Math.sin(ang - 0.5) * head };
  const h2 = { x: ex - Math.cos(ang + 0.5) * head, y: ey - Math.sin(ang + 0.5) * head };
  pts.push(h1, { x: ex, y: ey }, h2);
  return pts;
}

export function markPoints(
  shape: MarkShape,
  r: CssRect,
  viewport: { width: number; height: number },
  seed: number,
): Point2D[] {
  const rand = rng(seed);
  switch (shape) {
    case "underline":
      return underlinePoints(r, rand);
    case "box":
      return boxPoints(r, rand);
    case "arrow":
      return arrowPoints(r, viewport, rand);
    case "circle":
    default:
      // A long line of text in an ellipse swallows its neighbours: a pill hugs it.
      return r.w > r.h * 3.2 ? boxPoints(r, rand) : circlePoints(r, rand);
  }
}

export function normalizeShape(s: unknown): MarkShape {
  return s === "underline" || s === "box" || s === "arrow" ? s : "circle";
}

/** Cumulative lengths along the polyline (first is 0). */
export function cumulative(pts: Point2D[]): number[] {
  const out = [0];
  for (let i = 1; i < pts.length; i++) {
    out.push(out[i - 1]! + Math.hypot(pts[i]!.x - pts[i - 1]!.x, pts[i]!.y - pts[i - 1]!.y));
  }
  return out;
}

/** The point at fraction `t` (0..1) of the polyline's length. */
export function pointAt(pts: Point2D[], cum: number[], t: number): Point2D {
  if (pts.length === 0) return { x: 0, y: 0 };
  const total = cum[cum.length - 1]!;
  const want = Math.max(0, Math.min(1, t)) * total;
  let i = 1;
  while (i < cum.length - 1 && cum[i]! < want) i++;
  const seg = cum[i]! - cum[i - 1]! || 1;
  const k = (want - cum[i - 1]!) / seg;
  const a = pts[i - 1]!;
  const b = pts[Math.min(i, pts.length - 1)]!;
  return { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k };
}

/** Smooth SVG path through the points (quadratic midpoints). */
export function pathD(pts: Point2D[]): string {
  if (pts.length < 2) return "";
  let d = `M${pts[0]!.x.toFixed(1)} ${pts[0]!.y.toFixed(1)}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const mx = (pts[i]!.x + pts[i + 1]!.x) / 2;
    const my = (pts[i]!.y + pts[i + 1]!.y) / 2;
    d += ` Q${pts[i]!.x.toFixed(1)} ${pts[i]!.y.toFixed(1)} ${mx.toFixed(1)} ${my.toFixed(1)}`;
  }
  const last = pts[pts.length - 1]!;
  d += ` L${last.x.toFixed(1)} ${last.y.toFixed(1)}`;
  return d;
}

/** How long drawing a mark takes: longer marks take a little longer. */
export function drawMs(pts: Point2D[]): number {
  const cum = cumulative(pts);
  const len = cum[cum.length - 1]!;
  return Math.round(Math.max(520, Math.min(1400, 380 + len * 0.9)));
}

/** Where the island sits on the overlay (top centre of the monitor). */
export function homePoint(viewport: { width: number; height: number }): Point2D {
  return { x: viewport.width / 2, y: 18 };
}

/** Flight time from `a` to `b`: quick for short hops, never sluggish. */
export function flightMs(a: Point2D, b: Point2D): number {
  const d = Math.hypot(b.x - a.x, b.y - a.y);
  return Math.round(Math.max(220, Math.min(820, 180 + d * 0.42)));
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

function overlaps(a: Box, b: Box, gap = 4): boolean {
  return a.x < b.x + b.w + gap && b.x < a.x + a.w + gap && a.y < b.y + b.h + gap && b.y < a.y + a.h + gap;
}

/** Where a mark's tag goes: above its left end, else below, else to the
 *  side — never over a mark or another tag. `size` is the tag's box. */
export function placeLabel(
  target: Box,
  size: { w: number; h: number },
  avoid: Box[],
  viewport: { width: number; height: number },
): Box {
  const tries: Box[] = [
    { x: target.x - 2, y: target.y - size.h - 12, ...size },
    { x: target.x - 2, y: target.y + target.h + 12, ...size },
    { x: target.x - size.w - 16, y: target.y + target.h / 2 - size.h / 2, ...size },
    { x: target.x + target.w + 16, y: target.y + target.h / 2 - size.h / 2, ...size },
  ].map((b) => ({
    ...b,
    x: Math.max(8, Math.min(viewport.width - b.w - 8, b.x)),
    y: Math.max(8, Math.min(viewport.height - b.h - 8, b.y)),
  }));
  return tries.find((b) => !avoid.some((a) => overlaps(a, b))) ?? tries[0]!;
}

/** A spot for the speech bubble next to the companion that covers no mark. */
export function placeBubble(
  buddy: Point2D,
  size: { w: number; h: number },
  avoid: Box[],
  viewport: { width: number; height: number },
  half: { w: number; h: number },
): Box {
  const tries: Box[] = [
    { x: buddy.x + half.w + 10, y: buddy.y - size.h / 2, ...size },
    { x: buddy.x - half.w - 10 - size.w, y: buddy.y - size.h / 2, ...size },
    { x: buddy.x - size.w / 2, y: buddy.y + half.h + 10, ...size },
    { x: buddy.x - size.w / 2, y: buddy.y - half.h - 10 - size.h, ...size },
  ].map((b) => ({
    ...b,
    x: Math.max(12, Math.min(viewport.width - b.w - 12, b.x)),
    y: Math.max(12, Math.min(viewport.height - b.h - 12, b.y)),
  }));
  return tries.find((b) => !avoid.some((a) => overlaps(a, b, 6))) ?? tries[0]!;
}

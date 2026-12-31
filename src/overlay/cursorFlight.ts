// How the second cursor travels: like a hand, not like a slide. The way is
// slightly bowed, slow at both ends, and the arrow leans into the turn.
// The native side waits `travelMs` before it clicks, so the picture and the
// real click land together.

import type { Point2D } from "./types";

/** Used when the native side did not say how long the flight takes. */
export function fallbackTravelMs(from: Point2D, to: Point2D): number {
  const d = Math.hypot(to.x - from.x, to.y - from.y);
  return d < 3 ? 0 : Math.round(Math.min(620, Math.max(180, 200 + d / 3)));
}

/** Smooth start and stop (minimum jerk, the way an arm moves). */
export function handEase(t: number): number {
  const x = Math.min(1, Math.max(0, t));
  return x * x * x * (10 + x * (6 * x - 15));
}

/** The point the way bends around: to the side, upwards where there is one. */
function bend(from: Point2D, to: Point2D): Point2D {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const d = Math.hypot(dx, dy);
  const mid = { x: (from.x + to.x) / 2, y: (from.y + to.y) / 2 };
  if (d < 24) return mid;
  let nx = dy / d;
  let ny = -dx / d;
  if (ny > 0 || (ny === 0 && nx > 0)) {
    nx = -nx;
    ny = -ny;
  }
  const bow = Math.min(120, d * 0.22);
  return { x: mid.x + nx * bow, y: mid.y + ny * bow };
}

/** Where the tip is at `t` (0..1) of the flight. */
export function flightPoint(from: Point2D, to: Point2D, t: number): Point2D {
  const e = handEase(t);
  if (e >= 1) return { ...to };
  const b = bend(from, to);
  const u = 1 - e;
  return {
    x: u * u * from.x + 2 * u * e * b.x + e * e * to.x,
    y: u * u * from.y + 2 * u * e * b.y + e * e * to.y,
  };
}

/** How far the arrow leans (degrees) at a sideways speed in px per ms. */
export function leanFor(vx: number): number {
  return Math.max(-18, Math.min(18, vx * 7));
}

/** How long the light behind the cursor stays. */
export const TRAIL_MS = 460;

export interface TrailPoint extends Point2D {
  /** When the cursor was here. */
  at: number;
}

/** The part of the way that still glows. */
export function freshTrail(points: TrailPoint[], now: number): TrailPoint[] {
  return points.filter((p) => now - p.at < TRAIL_MS);
}

/**
 * Outline of the ribbon of light: `width` wide at the cursor, a point at the
 * tail. Goes along one side and comes back along the other.
 */
export function ribbon(points: TrailPoint[], now: number, width: number): Point2D[] {
  if (points.length < 2) return [];
  // By the way covered, not by the number of points: a slow start would
  // otherwise leave a wide stump behind.
  const way = [0];
  for (let i = 1; i < points.length; i++) {
    way.push(way[i - 1]! + Math.hypot(points[i]!.x - points[i - 1]!.x, points[i]!.y - points[i - 1]!.y));
  }
  const whole = way[way.length - 1]!;
  if (whole < 1) return [];
  const left: Point2D[] = [];
  const right: Point2D[] = [];
  points.forEach((p, i) => {
    const a = points[Math.max(0, i - 1)]!;
    const b = points[Math.min(points.length - 1, i + 1)]!;
    const d = Math.hypot(b.x - a.x, b.y - a.y) || 1;
    const fresh = Math.max(0, 1 - (now - p.at) / TRAIL_MS);
    const half = (width / 2) * fresh * Math.sqrt(way[i]! / whole);
    const nx = (-(b.y - a.y) / d) * half;
    const ny = ((b.x - a.x) / d) * half;
    left.push({ x: p.x + nx, y: p.y + ny });
    right.push({ x: p.x - nx, y: p.y - ny });
  });
  return [...left, ...right.reverse()];
}

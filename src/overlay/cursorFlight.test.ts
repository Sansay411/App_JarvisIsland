import { describe, expect, it } from "vitest";
import { fallbackTravelMs, flightPoint, freshTrail, handEase, leanFor, ribbon, TRAIL_MS } from "./cursorFlight";

const a = { x: 100, y: 500 };
const b = { x: 900, y: 500 };

describe("second cursor flight", () => {
  it("starts and lands exactly on the points", () => {
    expect(flightPoint(a, b, 0)).toEqual(a);
    expect(flightPoint(a, b, 1)).toEqual(b);
    expect(flightPoint(a, b, 7)).toEqual(b);
  });

  it("bows upwards whichever way it goes, and never far", () => {
    for (const [from, to] of [
      [a, b],
      [b, a],
    ] as const) {
      const mid = flightPoint(from, to, 0.5);
      expect(mid.x).toBeCloseTo(500, 5);
      expect(mid.y).toBeLessThan(500);
      expect(mid.y).toBeGreaterThan(420);
    }
  });

  it("is slow at both ends", () => {
    expect(handEase(0.1)).toBeLessThan(0.02);
    expect(handEase(0.5)).toBeCloseTo(0.5, 5);
    expect(handEase(0.9)).toBeGreaterThan(0.98);
  });

  it("does not travel to where it already is", () => {
    expect(fallbackTravelMs(a, { x: 101, y: 500 })).toBe(0);
    expect(fallbackTravelMs(a, b)).toBeGreaterThan(180);
    expect(fallbackTravelMs(a, { x: 9000, y: 500 })).toBe(620);
  });

  it("leans a little, never topples", () => {
    expect(leanFor(0)).toBe(0);
    expect(leanFor(50)).toBe(18);
    expect(leanFor(-50)).toBe(-18);
  });
});

describe("the light behind the cursor", () => {
  const way = [0, 1, 2, 3].map((i) => ({ x: i * 40, y: 100, at: i * 50 }));

  it("fades from the tail and is gone when the cursor rests", () => {
    expect(freshTrail(way, 150)).toHaveLength(4);
    expect(freshTrail(way, TRAIL_MS + 60)).toHaveLength(2);
    expect(freshTrail(way, TRAIL_MS + 200)).toEqual([]);
  });

  it("is widest at the cursor and a point at the tail", () => {
    const shape = ribbon(way, 150, 20);
    expect(shape).toHaveLength(8);
    const wide = (i: number) => Math.abs(shape[i]!.y - shape[7 - i]!.y);
    expect(wide(0)).toBe(0);
    expect(wide(3)).toBeCloseTo(20, 5);
    expect(wide(1)).toBeLessThan(wide(2));
    expect(ribbon(way.slice(0, 1), 0, 20)).toEqual([]);
  });
});

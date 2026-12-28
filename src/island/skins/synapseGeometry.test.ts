import { describe, expect, it } from "vitest";
import { makeDust, makeEdges, makeNodes, NODE_COUNT, project, rotate } from "./synapseGeometry";

describe("synapse geometry", () => {
  const nodes = makeNodes();

  it("spreads the nodes over the unit sphere", () => {
    expect(nodes).toHaveLength(NODE_COUNT);
    for (const n of nodes) {
      expect(Math.hypot(n.x, n.y, n.z)).toBeCloseTo(1, 6);
      expect(n.r).toBeGreaterThanOrEqual(0.88);
      expect(n.r).toBeLessThanOrEqual(1.12);
    }
    // Both hemispheres get the same number of nodes.
    expect(nodes.filter((n) => n.y > 0)).toHaveLength(NODE_COUNT / 2);
  });

  it("joins every node, without duplicates or loops", () => {
    const edges = makeEdges(nodes);
    const keys = edges.map(([a, b]) => `${a}-${b}`);
    expect(new Set(keys).size).toBe(edges.length);
    expect(edges.every(([a, b]) => a < b && b < NODE_COUNT)).toBe(true);
    const touched = new Set(edges.flat());
    expect(touched.size).toBe(NODE_COUNT);
    expect(edges.length).toBeGreaterThan(NODE_COUNT);
    expect(makeEdges(nodes)).toEqual(edges);
  });

  it("keeps the dust inside the ball", () => {
    for (const d of makeDust()) expect(Math.hypot(d.x, d.y, d.z)).toBeLessThan(0.93);
  });

  it("rotates without changing length and projects the front bigger", () => {
    const [x, y, z] = rotate(0.3, -0.5, 0.81, 1.1, -0.4);
    expect(Math.hypot(x, y, z)).toBeCloseTo(Math.hypot(0.3, -0.5, 0.81), 9);
    expect(project(0, 0, 0.9, 10).s).toBeGreaterThan(project(0, 0, -0.9, 10).s);
    expect(project(1, 0, 0, 10).px).toBeCloseTo(10, 9);
  });
});

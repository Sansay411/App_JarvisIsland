// Pure geometry for «Синапс»: nodes spread evenly over a sphere, the
// filaments between near neighbours plus a few long fibres through the
// middle, rotation and perspective. No DOM, so it is tested on its own.

export const NODE_COUNT = 46;
export const DUST_COUNT = 120;
export const SPHERE_R = 10.2;
export const FOCAL = 3.3; // camera distance in sphere radii

export interface Node {
  /** Unit position on the sphere, slightly jittered in radius. */
  x: number;
  y: number;
  z: number;
  r: number;
  seed: number;
}

const GOLDEN = Math.PI * (3 - Math.sqrt(5));

/** Deterministic pseudo-random 0..1. */
export function rand(n: number): number {
  const s = Math.sin(n * 91.3458 + 47.853) * 24634.6345;
  return s - Math.floor(s);
}

/** Even spread over a sphere (Fibonacci lattice), radius jittered ±12 %. */
export function makeNodes(count = NODE_COUNT): Node[] {
  const out: Node[] = [];
  for (let i = 0; i < count; i++) {
    const y = 1 - ((i + 0.5) / count) * 2;
    const ring = Math.sqrt(Math.max(0, 1 - y * y));
    const a = i * GOLDEN;
    out.push({ x: Math.cos(a) * ring, y, z: Math.sin(a) * ring, r: 0.88 + rand(i) * 0.24, seed: rand(i + 101) });
  }
  return out;
}

/** Points inside the ball for the faint dust. */
export function makeDust(count = DUST_COUNT): Node[] {
  const out: Node[] = [];
  for (let i = 0; i < count; i++) {
    const u = rand(i * 3 + 1) * 2 - 1;
    const a = rand(i * 3 + 2) * Math.PI * 2;
    const ring = Math.sqrt(1 - u * u);
    const r = Math.cbrt(rand(i * 3 + 3)) * 0.92;
    out.push({ x: Math.cos(a) * ring * r, y: u * r, z: Math.sin(a) * ring * r, r: 1, seed: rand(i + 7) });
  }
  return out;
}

/** Each node joined to its `k` nearest neighbours, no duplicates, plus
 *  `fibres` long chords between far nodes. Pairs are [lower, higher]. */
export function makeEdges(nodes: Node[], k = 3, fibres = 7): [number, number][] {
  const seen = new Set<string>();
  const edges: [number, number][] = [];
  const add = (a: number, b: number) => {
    const lo = Math.min(a, b);
    const hi = Math.max(a, b);
    const key = `${lo}-${hi}`;
    if (lo === hi || seen.has(key)) return;
    seen.add(key);
    edges.push([lo, hi]);
  };
  nodes.forEach((n, i) => {
    const near = nodes
      .map((m, j) => ({ j, d: (m.x - n.x) ** 2 + (m.y - n.y) ** 2 + (m.z - n.z) ** 2 }))
      .filter((e) => e.j !== i)
      .sort((a, b) => a.d - b.d)
      .slice(0, k);
    for (const e of near) add(i, e.j);
  });
  for (let f = 0; f < fibres; f++) {
    const a = Math.floor(rand(f * 17 + 5) * nodes.length);
    // The node farthest from `a` among a few candidates: a chord through the middle.
    let best = (a + Math.floor(nodes.length / 2)) % nodes.length;
    let bestD = -1;
    for (let c = 0; c < 6; c++) {
      const b = Math.floor(rand(f * 31 + c * 7 + 9) * nodes.length);
      const d = (nodes[a]!.x - nodes[b]!.x) ** 2 + (nodes[a]!.y - nodes[b]!.y) ** 2 + (nodes[a]!.z - nodes[b]!.z) ** 2;
      if (d > bestD) {
        bestD = d;
        best = b;
      }
    }
    add(a, best);
  }
  return edges;
}

/** Rotate by yaw (around Y) then pitch (around X). */
export function rotate(x: number, y: number, z: number, yaw: number, pitch: number): [number, number, number] {
  const cy = Math.cos(yaw);
  const sy = Math.sin(yaw);
  const x1 = x * cy + z * sy;
  const z1 = -x * sy + z * cy;
  const cp = Math.cos(pitch);
  const sp = Math.sin(pitch);
  return [x1, y * cp - z1 * sp, y * sp + z1 * cp];
}

/** Perspective projection of a unit-sphere point to face units; `s` is the
 *  depth scale (bigger in front). */
export function project(
  x: number,
  y: number,
  z: number,
  radius: number,
  focal = FOCAL,
): { px: number; py: number; s: number } {
  const s = focal / (focal - z);
  return { px: x * radius * s, py: y * radius * s, s };
}

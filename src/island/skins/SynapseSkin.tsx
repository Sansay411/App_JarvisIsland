// «Синапс» — a slowly turning sphere woven from white filaments: nodes on
// its surface, curved threads between neighbours, a few long fibres through
// the middle, faint dust inside and loose strands drifting off it. Light
// leaves short trails, so every motion smears like silk in the dark.
// Thinking fires sparks along the threads and spins it up, the voice makes
// it breathe and bristle, a blink squeezes it, the gaze turns it, an error
// shakes it red and breaks threads, sleep shrinks it to a dim ember, and for
// joy, hearts and stars the nodes leave the sphere and redraw themselves
// into the shape.

import { useRef } from "react";
import {
  approach,
  arcPoint,
  CanvasFace,
  clamp,
  type FaceFrame,
  heartPoint,
  mix,
  starPoint,
  wobble,
} from "./CanvasFace";
import {
  DUST_COUNT,
  makeDust,
  makeEdges,
  makeNodes,
  NODE_COUNT,
  project,
  rand,
  rotate,
  SPHERE_R,
} from "./synapseGeometry";
import type { EyesProps } from "./types";
import { BOX_H, BOX_W, useFaceMotion } from "./useFaceMotion";

const PAD = 10;
const NODES = makeNodes();
const EDGES = makeEdges(NODES, 4, 9);
const DUST = makeDust();
const SPARKS = 9;
const TENDRILS = [3, 11, 19, 27, 34, 42];

interface Spark {
  edge: number;
  t: number;
  speed: number;
}

interface State {
  yaw: number;
  pitch: number;
  spin: number;
  radius: number;
  bright: number;
  err: number;
  bristle: number;
  shape: number;
  shapeKind: "heart" | "star" | "arc";
  ring: number;
  sparks: Spark[];
  sx: Float32Array;
  sy: Float32Array;
  sz: Float32Array;
}

type Rgb = [number, number, number];
const COLD: Rgb = [232, 240, 255];
const BLOOD: Rgb = [255, 96, 92];

export function SynapseSkin(props: EyesProps) {
  const m = useFaceMotion(props, { calmness: 0.85 });
  const st = useRef<State | null>(null);
  if (!st.current) {
    st.current = {
      yaw: 0.6,
      pitch: 0.25,
      spin: 0.22,
      radius: 1,
      bright: 1,
      err: 0,
      bristle: 0,
      shape: 0,
      shapeKind: "arc",
      ring: 0,
      sparks: Array.from({ length: SPARKS }, (_, i) => ({
        edge: Math.floor(rand(i * 5) * EDGES.length),
        t: rand(i * 9),
        speed: 1.4 + rand(i),
      })),
      sx: new Float32Array(NODE_COUNT),
      sy: new Float32Array(NODE_COUNT),
      sz: new Float32Array(NODE_COUNT),
    };
  }

  const draw = (f: FaceFrame) => {
    const { ctx, dt, t } = f;
    const s = st.current!;
    const voice = f.mood === "listening" || f.mood === "speaking";
    const busy = f.mood === "thinking" || Boolean(f.activity);
    const wantShape = f.hearts || f.stars || f.arcL || f.arcR;
    if (f.hearts) s.shapeKind = "heart";
    else if (f.stars) s.shapeKind = "star";
    else if (f.arcL || f.arcR) s.shapeKind = "arc";

    s.spin = approach(
      s.spin,
      f.mood === "sleep"
        ? 0.06
        : busy
          ? 1.15
          : voice
            ? 0.5
            : f.mood === "attentive"
              ? 0.35
              : f.mood === "error"
                ? 0.9
                : 0.2,
      2,
      dt,
    );
    s.radius = approach(s.radius, f.mood === "sleep" ? 0.72 : busy ? 0.92 : f.mood === "attentive" ? 1.06 : 1, 4, dt);
    s.bright = approach(s.bright, f.mood === "sleep" ? 0.4 : f.mood === "attentive" || voice || busy ? 1.15 : 1, 3, dt);
    s.err = approach(s.err, f.mood === "error" ? 1 : 0, 5, dt);
    s.bristle = approach(s.bristle, voice ? f.lvl : 0, 18, dt);
    s.shape = approach(s.shape, wantShape ? 1 : 0, wantShape ? 5 : 3.5, dt);
    if (!f.reduced) {
      s.yaw += s.spin * dt;
      s.ring = f.mood === "speaking" ? (s.ring + dt * (0.9 + f.lvl)) % 1 : 0;
    }
    const pitch = 0.32 + Math.sin(t * 0.21) * 0.18 - f.lift * 0.06;
    const yaw = s.yaw + f.gx * 0.22;

    // Keep light trails only while the animation clock advances.
    if (dt <= 0) f.clear();
    else f.fade(1 - Math.exp(-dt * 11));

    const cx = BOX_W / 2 + f.gx * 0.7;
    const cy = BOX_H / 2 + f.lift * 0.5;
    const blink = Math.min(f.blinkL, f.blinkR);
    const squeeze = 0.3 + 0.7 * clamp(blink, 0, 1.3);
    const R = SPHERE_R * s.radius * (1 + (f.widen - 1) * 0.5);
    const col: Rgb = [mix(COLD[0], BLOOD[0], s.err), mix(COLD[1], BLOOD[1], s.err), mix(COLD[2], BLOOD[2], s.err)];
    const rgb = `${col[0] | 0},${col[1] | 0},${col[2] | 0}`;
    const life = f.life * s.bright;

    // Node positions: on the sphere, or flown into the shape.
    for (let i = 0; i < NODE_COUNT; i++) {
      const n = NODES[i]!;
      let rr = n.r;
      if (s.bristle > 0.01) rr *= 1 + s.bristle * 0.42 * (0.5 + 0.5 * wobble(t * 7 + i, n.seed * 9));
      if (s.err > 0.01 && !f.reduced) rr *= 1 + s.err * 0.12 * wobble(t * 31 + i * 3, n.seed);
      if (!f.reduced) rr *= 1 + 0.035 * Math.sin(t * 1.3 + n.seed * 20);
      const [x, y, z] = rotate(n.x * rr, n.y * rr, n.z * rr, yaw, pitch);
      const p = project(x, y, z, R);
      let px = cx + p.px;
      let py = cy + p.py * squeeze;
      let pz = z;
      if (s.shape > 0.001) {
        const left = i < NODE_COUNT / 2;
        const u = ((left ? i : i - NODE_COUNT / 2) / (NODE_COUNT / 2) + t * 0.05) % 1;
        const ex = left ? f.lx : f.rx;
        const ey = BOX_H / 2 + f.hop;
        const [tx, ty] =
          s.shapeKind === "heart"
            ? heartPoint(u, ex, ey, 5.6)
            : s.shapeKind === "star"
              ? starPoint(u, ex, ey, 6.4)
              : arcPoint(u, ex, (left ? f.ly : f.ry) - 0.5, 9.5);
        // Each node flies on its own delay: the sphere comes apart, not fades.
        const k = clamp(s.shape * 1.6 - n.seed * 0.6, 0, 1);
        const e = k * k * (3 - 2 * k);
        px = mix(px, tx, e);
        py = mix(py, ty, e);
        pz = mix(pz, 0.9, e);
      }
      s.sx[i] = px;
      s.sy[i] = py;
      s.sz[i] = pz;
    }

    ctx.globalCompositeOperation = "lighter";
    ctx.lineCap = "round";
    const hair = Math.max(0.22, 0.75 / f.px);
    const sphereA = 1 - s.shape;

    // A faint core of light, so the sphere has a body.
    if (sphereA > 0.02) {
      const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, R * 1.05);
      g.addColorStop(0, `rgba(${rgb},${(0.06 * life * sphereA).toFixed(3)})`);
      g.addColorStop(1, `rgba(${rgb},0)`);
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(cx, cy, R * 1.05, 0, Math.PI * 2);
      ctx.fill();
    }

    // Dust inside, turning slower than the shell.
    if (sphereA > 0.02) {
      ctx.fillStyle = `rgb(${rgb})`;
      const dyaw = yaw * 0.6;
      for (let i = 0; i < DUST_COUNT; i++) {
        const d = DUST[i]!;
        const [x, y, z] = rotate(d.x, d.y, d.z, dyaw, pitch);
        const p = project(x, y, z, R);
        const a = (0.08 + 0.22 * (z + 1) * 0.5) * life * sphereA * (0.6 + 0.4 * Math.sin(t * 2 + d.seed * 30));
        if (a < 0.01) continue;
        ctx.globalAlpha = clamp(a, 0, 1);
        const sz = 0.3;
        ctx.fillRect(cx + p.px - sz / 2, cy + p.py * squeeze - sz / 2, sz, sz);
      }
      ctx.globalAlpha = 1;
    }

    // Filaments: curved threads that bow and sway; back ones dimmer.
    ctx.lineWidth = hair;
    for (let e = 0; e < EDGES.length; e++) {
      const [a, b] = EDGES[e]!;
      const depth = clamp(((s.sz[a]! + s.sz[b]!) * 0.5 + 1) / 2, 0, 1);
      let alpha = (0.05 + 0.42 * depth * depth) * life * sphereA;
      if (s.err > 0.05 && Math.sin(t * 19 + e * 2.3) > 1 - s.err * 0.7) alpha *= 0.1; // breaking threads
      if (alpha < 0.012) continue;
      const ax = s.sx[a]!;
      const ay = s.sy[a]!;
      const bx = s.sx[b]!;
      const by = s.sy[b]!;
      const mx = (ax + bx) / 2;
      const my = (ay + by) / 2;
      // Bow the thread away from (or into) the centre, swaying in time.
      const bow = 0.22 + 0.2 * Math.sin(t * 0.9 + e * 1.7);
      const qx = mx + (mx - cx) * bow + (by - ay) * 0.18 * Math.sin(t * 1.3 + e);
      const qy = my + (my - cy) * bow - (bx - ax) * 0.18 * Math.sin(t * 1.3 + e);
      ctx.strokeStyle = `rgba(${rgb},${alpha.toFixed(3)})`;
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.quadraticCurveTo(qx, qy, bx, by);
      ctx.stroke();
      // A fainter twin thread bowing the other way: the wisps of silk.
      const tw = 0.5 + 0.5 * Math.sin(t * 0.6 + e * 0.77);
      ctx.strokeStyle = `rgba(${rgb},${(alpha * 0.35 * tw).toFixed(3)})`;
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.quadraticCurveTo(mx * 2 - qx * 0.6 - mx * 0.4, my * 2 - qy * 0.6 - my * 0.4, bx, by);
      ctx.stroke();
    }

    // Loose strands drifting off the surface.
    if (sphereA > 0.05) {
      for (const i of TENDRILS) {
        const x0 = s.sx[i]!;
        const y0 = s.sy[i]!;
        const depth = clamp((s.sz[i]! + 1) / 2, 0, 1);
        const dx = x0 - cx;
        const dy = y0 - cy;
        const len = 0.35 + 0.25 * Math.sin(t * 0.7 + i);
        const x1 = x0 + dx * len + Math.sin(t * 1.1 + i) * 2;
        const y1 = y0 + dy * len + Math.cos(t * 0.9 + i) * 2;
        ctx.strokeStyle = `rgba(${rgb},${(0.22 * depth * life * sphereA).toFixed(3)})`;
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.quadraticCurveTo(
          x0 + dx * len * 0.5 + Math.cos(t + i) * 2.4,
          y0 + dy * len * 0.5 + Math.sin(t * 1.2 + i) * 2.4,
          x1,
          y1,
        );
        ctx.stroke();
      }
    }

    // Shape mode: join the nodes along the outline.
    if (s.shape > 0.02) {
      const half = NODE_COUNT / 2;
      for (const side of [0, 1]) {
        ctx.beginPath();
        const order = Array.from({ length: half }, (_, k) => side * half + k);
        order.sort(
          (p, q) =>
            Math.atan2(s.sy[p]! - BOX_H / 2, s.sx[p]! - (side ? f.rx : f.lx)) -
            Math.atan2(s.sy[q]! - BOX_H / 2, s.sx[q]! - (side ? f.rx : f.lx)),
        );
        if (s.shapeKind === "arc") order.sort((p, q) => s.sx[p]! - s.sx[q]!);
        order.forEach((k, j) => {
          if (j === 0) ctx.moveTo(s.sx[k]!, s.sy[k]!);
          else ctx.lineTo(s.sx[k]!, s.sy[k]!);
        });
        if (s.shapeKind !== "arc") ctx.closePath();
        ctx.strokeStyle = `rgba(${rgb},${(0.2 * s.shape * life).toFixed(3)})`;
        ctx.lineWidth = 1.6;
        ctx.stroke();
        ctx.strokeStyle = `rgba(${rgb},${(0.7 * s.shape * life).toFixed(3)})`;
        ctx.lineWidth = hair * 1.4;
        ctx.stroke();
      }
    }

    // Sparks running along the threads while it thinks.
    if (busy && sphereA > 0.2 && !f.reduced) {
      for (const sp of s.sparks) {
        sp.t += dt * sp.speed;
        if (sp.t >= 1) {
          sp.t = 0;
          sp.edge = Math.floor(Math.random() * EDGES.length);
          sp.speed = 1.3 + Math.random() * 1.4;
        }
        const [a, b] = EDGES[sp.edge]!;
        const depth = clamp(((s.sz[a]! + s.sz[b]!) * 0.5 + 1) / 2, 0, 1);
        const x = mix(s.sx[a]!, s.sx[b]!, sp.t);
        const y = mix(s.sy[a]!, s.sy[b]!, sp.t);
        const g = ctx.createRadialGradient(x, y, 0, x, y, 1.6);
        g.addColorStop(0, `rgba(255,255,255,${(0.95 * depth).toFixed(3)})`);
        g.addColorStop(1, `rgba(${rgb},0)`);
        ctx.fillStyle = g;
        ctx.beginPath();
        ctx.arc(x, y, 1.6, 0, Math.PI * 2);
        ctx.fill();
      }
    }

    // A ring of sound rolling out while it speaks.
    if (s.ring > 0 && sphereA > 0.2) {
      const rr = R * (1.02 + s.ring * 0.6);
      ctx.strokeStyle = `rgba(${rgb},${((1 - s.ring) * (0.15 + f.lvl * 0.35) * life).toFixed(3)})`;
      ctx.lineWidth = hair * 1.2;
      ctx.beginPath();
      ctx.ellipse(cx, cy, rr, rr * squeeze, 0, 0, Math.PI * 2);
      ctx.stroke();
    }

    // Nodes: bright points with a little halo in front.
    for (let i = 0; i < NODE_COUNT; i++) {
      const z = s.sz[i]!;
      const depth = clamp((z + 1) / 2, 0, 1);
      const a = clamp((0.18 + 0.82 * depth * depth) * life, 0, 1);
      const x = s.sx[i]!;
      const y = s.sy[i]!;
      const hub = NODES[i]!.seed > 0.72;
      if (hub && depth > 0.5) {
        ctx.fillStyle = `rgba(${rgb},${(a * 0.2).toFixed(3)})`;
        ctx.beginPath();
        ctx.arc(x, y, 1.1, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.fillStyle = `rgba(255,255,255,${(a * (hub ? 1 : 0.8)).toFixed(3)})`;
      ctx.beginPath();
      ctx.arc(x, y, Math.max(0.2, (hub ? 0.34 : 0.22) + depth * 0.16), 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.globalCompositeOperation = "source-over";
  };

  return <CanvasFace face={props} m={m} pad={PAD} draw={draw} glyphColor="#eef3ff" />;
}

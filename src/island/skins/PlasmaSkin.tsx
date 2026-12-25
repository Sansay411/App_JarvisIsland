// «Плазма» — each eye is a small plasma globe: a dark glass ball with a hot
// core and violet-cyan lightning crawling from the core to the glass. The
// filaments drift and flicker, and like a real globe touched by a finger
// they lean toward where JARVIS looks. The voice feeds the storm (more,
// brighter bolts, and loud words arc from one globe to the other), thinking
// keeps a bolt jumping between the eyes, a blink squashes the globes, joy
// draws the arcs in lightning, hearts and stars are written in it, an error
// burns orange and violent, sleep leaves one lazy thread.

import { useRef } from "react";
import { approach, arcPoint, CanvasFace, clamp, type FaceFrame, heartPoint, mix, starPoint } from "./CanvasFace";
import type { EyesProps } from "./types";
import { BOX_H, HEIGHT_FOR, useFaceMotion } from "./useFaceMotion";

const PAD = 8;
const GLOBE_R = 4.7;
const MAX_BOLTS = 10;
const SEGS = 9;

type Rgb = [number, number, number];
const VIOLET: Rgb = [150, 92, 255];
const CYAN: Rgb = [176, 242, 255];
const EMBER: Rgb = [255, 120, 60];
const GOLD: Rgb = [255, 214, 160];
const c = (k: Rgb, a: number) => `rgba(${k[0] | 0},${k[1] | 0},${k[2] | 0},${clamp(a, 0, 1).toFixed(3)})`;
const blend = (a: Rgb, b: Rgb, t: number): Rgb => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];

interface Bolt {
  angle: number;
  drift: number;
  /** Perpendicular offsets of the inner points, regenerated on flicker. */
  jag: Float32Array;
  branch: number;
}

interface State {
  bolts: Bolt[][];
  bridge: Float32Array;
  flickerIn: number;
  power: number;
  err: number;
  shape: number;
}

const rnd = () => Math.random() * 2 - 1;

function newJag(n: number, out?: Float32Array): Float32Array {
  const j = out ?? new Float32Array(n);
  for (let i = 0; i < n; i++) j[i] = rnd();
  return j;
}

/** A jagged bolt from (x0, y0) to (x1, y1); `amp` is its wildness. */
function boltPath(
  ctx: CanvasRenderingContext2D,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  jag: Float32Array,
  amp: number,
) {
  const dx = x1 - x0;
  const dy = y1 - y0;
  const len = Math.hypot(dx, dy) || 1;
  const nx = -dy / len;
  const ny = dx / len;
  ctx.moveTo(x0, y0);
  const n = jag.length;
  for (let i = 1; i <= n; i++) {
    const s = i / (n + 1);
    const env = Math.sin(s * Math.PI);
    const o = jag[i - 1]! * amp * env;
    ctx.lineTo(x0 + dx * s + nx * o, y0 + dy * s + ny * o);
  }
  ctx.lineTo(x1, y1);
}

export function PlasmaSkin(props: EyesProps) {
  const m = useFaceMotion(props, { calmness: 0.9 });
  const st = useRef<State | null>(null);
  if (!st.current) {
    st.current = {
      bolts: [0, 1].map((k) =>
        Array.from({ length: MAX_BOLTS }, (_, i) => ({
          angle: (i / MAX_BOLTS) * Math.PI * 2 + k,
          drift: rnd(),
          jag: newJag(SEGS),
          branch: Math.random(),
        })),
      ),
      bridge: newJag(14),
      flickerIn: 0,
      power: 0.5,
      err: 0,
      shape: 0,
    };
  }

  const draw = (f: FaceFrame) => {
    const { ctx, dt, t } = f;
    const s = st.current!;
    const voice = f.mood === "listening" || f.mood === "speaking";
    const busy = f.mood === "thinking" || Boolean(f.activity);
    const sleep = f.mood === "sleep";
    s.power = approach(
      s.power,
      sleep
        ? 0.2
        : voice
          ? 0.55 + f.lvl * 0.9
          : busy
            ? 0.85
            : f.mood === "attentive"
              ? 0.75
              : f.mood === "error"
                ? 1.1
                : 0.55,
      voice ? 14 : 3,
      dt,
    );
    s.err = approach(s.err, f.mood === "error" ? 1 : 0, 6, dt);
    s.shape = approach(s.shape, f.hearts || f.stars ? 1 : 0, 8, dt);

    // Flicker: new jags every few frames (slower when calm).
    s.flickerIn -= dt;
    const flick = !f.reduced && s.flickerIn <= 0;
    if (flick) s.flickerIn = sleep ? 0.35 : 0.05 + (1 - Math.min(1, s.power)) * 0.08;

    const glowC = blend(VIOLET, EMBER, s.err);
    const hotC = blend(CYAN, GOLD, s.err);
    const life = f.life;
    const count = sleep ? 1 : Math.round(clamp(3 + s.power * 6, 3, MAX_BOLTS));
    const wild = 0.55 + s.power * 0.55 + s.err * 0.6;
    // The gaze pulls the filaments like a finger on the glass.
    const pull = clamp(Math.abs(f.gx) / 2.4, 0, 1) * 0.85;
    const pullAngle = f.gx >= 0 ? 0 : Math.PI;

    f.clear();
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    const hair = Math.max(0.25, 0.8 / f.px);

    const eyes = [
      { k: 0, side: "l" as const, x: f.lx, y: f.ly, h: f.hL, arc: f.arcL, lid: f.lidL },
      { k: 1, side: "r" as const, x: f.rx, y: f.ry, h: f.hR, arc: f.arcR, lid: f.lidR },
    ];

    const stroke = (build: () => void, power: number) => {
      ctx.globalCompositeOperation = "lighter";
      ctx.beginPath();
      build();
      ctx.strokeStyle = c(glowC, 0.22 * power * life);
      ctx.lineWidth = 2.1;
      ctx.stroke();
      ctx.strokeStyle = c(glowC, 0.5 * power * life);
      ctx.lineWidth = 0.9;
      ctx.stroke();
      ctx.strokeStyle = c(hotC, 0.95 * power * life);
      ctx.lineWidth = hair;
      ctx.stroke();
    };

    for (const e of eyes) {
      ctx.save();
      if (e.lid > 0.02) ctx.clip(f.lid(e.side));

      if (s.shape > 0.5 || e.arc) {
        // Lightning drawn as the shape itself.
        const n = 34;
        const at = (u: number): [number, number] =>
          s.shape > 0.5
            ? f.hearts
              ? heartPoint(u, e.x, BOX_H / 2 + f.hop, 5)
              : starPoint(u, e.x, BOX_H / 2 + f.hop, 5.8)
            : arcPoint(u, e.x, e.y, 9);
        if (flick)
          newJag(
            n + 1,
            s.bolts[e.k]![0]!.jag.length === n + 1
              ? s.bolts[e.k]![0]!.jag
              : (s.bolts[e.k]![0]!.jag = new Float32Array(n + 1)),
          );
        const jag = s.bolts[e.k]![0]!.jag;
        stroke(() => {
          for (let i = 0; i <= n; i++) {
            const [x, y] = at(i / n);
            const j = (jag[i % jag.length] ?? 0) * 0.35;
            if (i === 0) ctx.moveTo(x + j, y - j);
            else ctx.lineTo(x + j, y - j);
          }
        }, 1);
        ctx.restore();
        continue;
      }

      const open = clamp(e.h / HEIGHT_FOR.idle, 0.08, 1.3);
      const rx = GLOBE_R * (1 + (f.widen - 1) * 0.35);
      const ry = rx * open;

      // The glass: dark violet inside, a faint rim, a highlight.
      ctx.globalCompositeOperation = "source-over";
      const glass = ctx.createRadialGradient(e.x, e.y, 0, e.x, e.y, rx);
      glass.addColorStop(0, c(blend([60, 30, 110], [90, 30, 20], s.err), 0.55));
      glass.addColorStop(0.85, c(blend([24, 12, 52], [40, 12, 8], s.err), 0.6));
      glass.addColorStop(1, c([10, 6, 24], 0.2));
      ctx.fillStyle = glass;
      ctx.beginPath();
      ctx.ellipse(e.x, e.y, rx, ry, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.globalCompositeOperation = "lighter";
      ctx.strokeStyle = c(hotC, 0.22 * life);
      ctx.lineWidth = hair;
      ctx.stroke();
      ctx.strokeStyle = c([255, 255, 255], 0.35 * life);
      ctx.beginPath();
      ctx.ellipse(e.x, e.y, rx * 0.78, ry * 0.78, 0, Math.PI * 1.1, Math.PI * 1.45);
      ctx.stroke();

      // Bolts from the core to the glass.
      const bolts = s.bolts[e.k]!;
      for (let i = 0; i < count; i++) {
        const b = bolts[i]!;
        if (!f.reduced) {
          b.angle += b.drift * dt * (0.6 + s.power) + Math.sin(t * 0.7 + i) * dt * 0.4;
          if (pull > 0) {
            // Ease each filament toward the pull side, keeping a little spread.
            const target = pullAngle + (i / count - 0.5) * (Math.PI * (1.6 - pull));
            const d = Math.atan2(Math.sin(target - b.angle), Math.cos(target - b.angle));
            b.angle += d * Math.min(1, dt * 3 * pull);
          }
          if (flick) {
            newJag(SEGS, b.jag);
            if (Math.random() < 0.08) b.drift = rnd();
            b.branch = Math.random();
          }
        }
        const ex = e.x + Math.cos(b.angle) * rx * 0.97;
        const ey = e.y + Math.sin(b.angle) * ry * 0.97;
        const amp = wild * 0.9;
        const pw = sleep ? 0.5 : 0.75 + 0.25 * Math.sin(t * 9 + i * 2.1);
        stroke(() => {
          boltPath(ctx, e.x, e.y, ex, ey, b.jag, amp);
          // Now and then a small fork off the middle.
          if (b.branch > 0.6) {
            const mx = mix(e.x, ex, 0.55) + b.jag[4]! * amp * 0.8;
            const my = mix(e.y, ey, 0.55) - b.jag[3]! * amp * 0.8;
            ctx.moveTo(mx, my);
            ctx.lineTo(
              mx + Math.cos(b.angle + b.jag[1]! * 1.2) * rx * 0.38,
              my + Math.sin(b.angle + b.jag[1]! * 1.2) * ry * 0.38,
            );
          }
        }, pw);
        // Where it touches the glass.
        const sp = ctx.createRadialGradient(ex, ey, 0, ex, ey, 1.2);
        sp.addColorStop(0, c(hotC, 0.7 * pw * life));
        sp.addColorStop(1, c(glowC, 0));
        ctx.fillStyle = sp;
        ctx.beginPath();
        ctx.arc(ex, ey, 1.2, 0, Math.PI * 2);
        ctx.fill();
      }

      // The hot core.
      const coreR = 1.5 + s.power * 0.9 + (f.reduced ? 0 : Math.sin(t * 11) * 0.15);
      const core = ctx.createRadialGradient(e.x, e.y, 0, e.x, e.y, coreR * 1.8);
      core.addColorStop(0, c([255, 255, 255], 0.95 * life));
      core.addColorStop(0.3, c(hotC, 0.7 * life));
      core.addColorStop(1, c(glowC, 0));
      ctx.fillStyle = core;
      ctx.beginPath();
      ctx.arc(e.x, e.y, coreR * 1.8, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }

    // A bolt between the globes: always while thinking, on loud words.
    const arcOn =
      s.shape < 0.5 && !f.arcL && (busy || (voice && f.lvl > 0.55) || (s.err > 0.5 && Math.sin(t * 13) > 0.6));
    if (arcOn) {
      if (flick) newJag(14, s.bridge);
      const x0 = f.lx + GLOBE_R * 0.95;
      const x1 = f.rx - GLOBE_R * 0.95;
      const yMid = (f.ly + f.ry) / 2;
      stroke(() => boltPath(ctx, x0, f.ly, x1, f.ry + (yMid - f.ry) * 0.2, s.bridge, 1.3), busy ? 0.9 : f.lvl);
    }
    ctx.globalCompositeOperation = "source-over";
  };

  return <CanvasFace face={props} m={m} pad={PAD} draw={draw} glyphColor="#c9f6ff" />;
}

// «Затмение» — each eye is a total solar eclipse: a black moon with a
// pearly corona of streamers, a thin rose rim with little prominences and a
// diamond-ring glint on the side away from the gaze, under a few faint
// stars. The corona lives: it drifts and breathes at rest, becomes a ring
// spectrum of the voice when listening or speaking, spins with a running
// sweep while thinking, flares red on an error and shrinks to a thin dim
// ring in sleep. A blink slides the moon flat; joy turns the eyes into
// crescents; hearts and stars are black shapes eclipsing the light.

import { useRef } from "react";
import {
  approach,
  arcPoint,
  CanvasFace,
  clamp,
  type FaceFrame,
  hash01,
  heartPoint,
  mix,
  starPoint,
  wobble,
} from "./CanvasFace";
import type { EyesProps } from "./types";
import { BOX_H, BOX_W, HEIGHT_FOR, useFaceMotion } from "./useFaceMotion";

const PAD = 9;
const RAYS = 72;
const MOON_R = 4.1;
const STARS = Array.from({ length: 16 }, (_, i) => ({
  x: -PAD + 1 + hash01(i * 3 + 1) * (BOX_W + PAD * 2 - 2),
  y: -PAD + 1 + hash01(i * 3 + 2) * (BOX_H + PAD * 2 - 2),
  s: 0.18 + hash01(i * 3 + 3) * 0.22,
  ph: hash01(i * 7) * 6.28,
}));

type Rgb = [number, number, number];
const PEARL: Rgb = [255, 245, 250];
const ROSE: Rgb = [255, 112, 162];
const FIRE: Rgb = [255, 150, 96];
const RED: Rgb = [255, 70, 52];
const c = (k: Rgb, a: number) => `rgba(${k[0] | 0},${k[1] | 0},${k[2] | 0},${clamp(a, 0, 1).toFixed(3)})`;
const blend = (a: Rgb, b: Rgb, t: number): Rgb => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];

interface State {
  spin: number;
  reach: number;
  bright: number;
  err: number;
  sleep: number;
  sweep: number;
  shape: number;
  flare: number;
  lastBlink: number;
  spec: Float32Array;
}

/** An outline: point and outward direction at u in 0..1. */
type Rim = (u: number) => { x: number; y: number; nx: number; ny: number };

export function EclipseSkin(props: EyesProps) {
  const m = useFaceMotion(props, { calmness: 0.9 });
  const st = useRef<State>({
    spin: 0,
    reach: 1,
    bright: 1,
    err: 0,
    sleep: 0,
    sweep: 0,
    shape: 0,
    flare: 0,
    lastBlink: 1,
    spec: new Float32Array(RAYS * 2),
  });

  const draw = (f: FaceFrame) => {
    const { ctx, dt, t } = f;
    const s = st.current;
    const voice = f.mood === "listening" || f.mood === "speaking";
    const busy = f.mood === "thinking" || Boolean(f.activity);
    s.spin += (f.reduced ? 0 : busy ? 0.9 : f.mood === "sleep" ? 0.02 : 0.08) * dt;
    s.reach = approach(
      s.reach,
      f.mood === "sleep" ? 0.25 : f.mood === "attentive" ? 1.2 : f.mood === "error" ? 1.4 : 1,
      3,
      dt,
    );
    s.bright = approach(s.bright, f.mood === "sleep" ? 0.38 : 1, 3, dt);
    s.err = approach(s.err, f.mood === "error" ? 1 : 0, 6, dt);
    s.sleep = approach(s.sleep, f.mood === "sleep" ? 1 : 0, 2, dt);
    s.sweep = busy && !f.reduced ? (s.sweep + dt * 0.85) % 1 : s.sweep;
    s.shape = approach(s.shape, f.hearts || f.stars ? 1 : 0, 7, dt);
    // The diamond ring flashes as the eyes reopen after a blink.
    const blink = Math.min(f.blinkL, f.blinkR);
    if (s.lastBlink < 0.4 && blink > 0.85 && !f.reduced) s.flare = 1;
    s.lastBlink = blink;
    s.flare = approach(s.flare, 0, 3.2, dt);
    // A spectrum per ray, eased: the voice rings around the moon.
    for (let i = 0; i < RAYS * 2; i++) {
      const target = voice ? f.lvl * (0.45 + 0.55 * Math.abs(wobble(t * 5.5 + i * 0.37, (i % RAYS) * 0.13))) : 0;
      s.spec[i] = approach(s.spec[i]!, target, target > s.spec[i]! ? 22 : 7, dt);
    }

    const corona = blend(PEARL, FIRE, s.err);
    const rim = blend(ROSE, RED, s.err);
    const life = f.life * s.bright;

    f.clear();

    // A few faint stars far behind.
    ctx.fillStyle = "#fff";
    for (const star of STARS) {
      ctx.globalAlpha =
        (0.18 + 0.3 * (f.reduced ? 0.5 : 0.5 + 0.5 * Math.sin(t * 1.3 + star.ph))) * (0.5 + 0.5 * s.bright);
      ctx.fillRect(star.x - star.s / 2, star.y - star.s / 2, star.s, star.s);
    }
    ctx.globalAlpha = 1;

    const eyes = [
      { side: "l" as const, x: f.lx, y: f.ly, h: f.hL, arc: f.arcL, k: 0 },
      { side: "r" as const, x: f.rx, y: f.ry, h: f.hR, arc: f.arcR, k: 1 },
    ];

    for (const e of eyes) {
      ctx.save();
      // Only a lowered lid cuts the eye; at rest the corona stays whole.
      if ((e.k ? f.lidR : f.lidL) > 0.02) ctx.clip(f.lid(e.side));

      if (e.arc && s.shape < 0.5) {
        drawCrescent(ctx, e.x, e.y, corona, rim, life, f.px);
        ctx.restore();
        continue;
      }

      const open = clamp(e.h / HEIGHT_FOR.idle, 0.05, 1.3);
      const rx = MOON_R * (1 + (f.widen - 1) * 0.4);
      const ry = rx * open;
      const ellipse: Rim = (u) => {
        const a = u * Math.PI * 2;
        const ca = Math.cos(a);
        const sa = Math.sin(a);
        const nx = ca * ry;
        const ny = sa * rx;
        const nl = Math.hypot(nx, ny) || 1;
        return { x: e.x + ca * rx, y: e.y + sa * ry, nx: nx / nl, ny: ny / nl };
      };
      const shapeRim: Rim = (u) => {
        const [x, y] = f.hearts
          ? heartPoint(u, e.x, BOX_H / 2 + f.hop, 4.6)
          : starPoint(u, e.x, BOX_H / 2 + f.hop, 5.4);
        const dx = x - e.x;
        const dy = y - (BOX_H / 2 + f.hop);
        const l = Math.hypot(dx, dy) || 1;
        return { x, y, nx: dx / l, ny: dy / l };
      };
      const rimAt: Rim = s.shape > 0.5 ? shapeRim : ellipse;

      // Soft glow of the corona.
      ctx.globalCompositeOperation = "lighter";
      const gr = rx + 5.5 * s.reach + 1;
      const glow = ctx.createRadialGradient(e.x, e.y, rx * 0.7, e.x, e.y, gr);
      glow.addColorStop(0, c(corona, 0.55 * life));
      glow.addColorStop(0.35, c(rim, 0.16 * life));
      glow.addColorStop(1, c(rim, 0));
      ctx.fillStyle = glow;
      ctx.save();
      ctx.translate(e.x, e.y);
      ctx.scale(1, Math.max(0.35, open));
      ctx.translate(-e.x, -e.y);
      ctx.beginPath();
      ctx.arc(e.x, e.y, gr, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();

      // Streamers.
      ctx.lineCap = "round";
      const hair = Math.max(0.2, 0.7 / f.px);
      for (let i = 0; i < RAYS; i++) {
        const u = (i / RAYS + s.spin * (e.k ? -1 : 1) * 0.15) % 1;
        const p = rimAt((u + 1) % 1);
        const seed = i * 1.37 + e.k * 50;
        let len = (0.8 + 2.6 * (0.5 + 0.5 * wobble(t * 0.35 + seed, seed))) * s.reach;
        // Longer streamers along the "equator", like a real corona.
        len *= 0.7 + 0.5 * Math.abs(p.nx);
        len += s.spec[i + e.k * RAYS]! * 6.5;
        if (s.err > 0.02) len *= 1 + s.err * 0.8 * Math.max(0, wobble(t * 17 + seed, seed));
        let a = 0.34 * life * (0.6 + 0.4 * hash01(i + e.k * 97));
        if (s.sweep > 0) {
          const d = Math.abs(((u - s.sweep + 1.5) % 1) - 0.5);
          a *= 0.55 + 1.6 * Math.exp(-((d * 9) ** 2));
          len *= 1 + 0.8 * Math.exp(-((d * 9) ** 2));
        }
        const x0 = p.x + p.nx * 0.15;
        const y0 = p.y + p.ny * 0.15;
        const xm = p.x + p.nx * len * 0.45;
        const ym = p.y + p.ny * len * 0.45;
        const x1 = p.x + p.nx * len + Math.sin(t * 0.5 + seed) * 0.35;
        const y1 = p.y + p.ny * len + Math.cos(t * 0.4 + seed) * 0.35;
        ctx.lineWidth = hair * 1.5;
        ctx.strokeStyle = c(corona, a);
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.lineTo(xm, ym);
        ctx.stroke();
        ctx.lineWidth = hair;
        ctx.strokeStyle = c(corona, a * 0.4);
        ctx.beginPath();
        ctx.moveTo(xm, ym);
        ctx.lineTo(x1, y1);
        ctx.stroke();
      }

      // The rose rim and its prominences.
      ctx.lineWidth = Math.max(0.3, 1 / f.px);
      ctx.strokeStyle = c(rim, 0.9 * life);
      ctx.beginPath();
      for (let i = 0; i <= 64; i++) {
        const p = rimAt(i / 64);
        if (i === 0) ctx.moveTo(p.x, p.y);
        else ctx.lineTo(p.x, p.y);
      }
      ctx.closePath();
      ctx.stroke();
      if (s.shape < 0.5 && open > 0.4) {
        for (let k = 0; k < 3; k++) {
          const u0 = hash01(k * 13 + e.k * 29) + Math.sin(t * 0.07 + k) * 0.04;
          const p = rimAt((u0 + 1) % 1);
          const hgt = (0.5 + 0.5 * Math.sin(t * 0.6 + k * 2 + e.k)) * 0.9 + 0.3;
          ctx.strokeStyle = c(rim, 0.75 * life);
          ctx.lineWidth = Math.max(0.3, 0.9 / f.px);
          ctx.beginPath();
          ctx.moveTo(p.x - p.ny * 0.6, p.y + p.nx * 0.6);
          ctx.quadraticCurveTo(p.x + p.nx * hgt * 1.6, p.y + p.ny * hgt * 1.6, p.x + p.ny * 0.6, p.y - p.nx * 0.6);
          ctx.stroke();
        }
      }

      // The diamond ring: a glint on the side away from the gaze.
      const ga = Math.atan2(-0.6, -Math.sign(f.gx || 0.4) * 0.8) / (Math.PI * 2);
      const dp = rimAt(((ga % 1) + 1) % 1);
      const gl = (0.55 + s.flare * 0.9) * life * (s.shape > 0.5 ? 0.6 : 1);
      const flareR = 1.3 + s.flare * 2.6;
      const dg = ctx.createRadialGradient(dp.x, dp.y, 0, dp.x, dp.y, flareR);
      dg.addColorStop(0, c([255, 255, 255], gl));
      dg.addColorStop(0.3, c(corona, gl * 0.5));
      dg.addColorStop(1, c(corona, 0));
      ctx.fillStyle = dg;
      ctx.beginPath();
      ctx.arc(dp.x, dp.y, flareR, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = c([255, 255, 255], gl * 0.6);
      ctx.lineWidth = Math.max(0.2, 0.6 / f.px);
      ctx.beginPath();
      ctx.moveTo(dp.x - flareR * 1.6, dp.y);
      ctx.lineTo(dp.x + flareR * 1.6, dp.y);
      ctx.moveTo(dp.x, dp.y - flareR * 1.6);
      ctx.lineTo(dp.x, dp.y + flareR * 1.6);
      ctx.stroke();

      // The moon itself: near-black with a hint of earthshine.
      ctx.globalCompositeOperation = "source-over";
      const moon = ctx.createRadialGradient(e.x - rx * 0.3, e.y - ry * 0.3, 0, e.x, e.y, rx);
      moon.addColorStop(0, s.err > 0.5 ? "#140606" : "#0b0b12");
      moon.addColorStop(1, "#000000");
      ctx.fillStyle = moon;
      ctx.beginPath();
      for (let i = 0; i <= 64; i++) {
        const p = rimAt(i / 64);
        if (i === 0) ctx.moveTo(p.x, p.y);
        else ctx.lineTo(p.x, p.y);
      }
      ctx.closePath();
      ctx.fill();

      ctx.restore();
    }
    ctx.globalCompositeOperation = "source-over";
  };

  return <CanvasFace face={props} m={m} pad={PAD} draw={draw} glyphColor="#ffe6ef" />;
}

/** Joy: a thin crescent of the sun peeking over the moon (∩). */
function drawCrescent(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  corona: Rgb,
  rim: Rgb,
  life: number,
  px: number,
) {
  ctx.globalCompositeOperation = "lighter";
  ctx.lineCap = "round";
  const path = () => {
    ctx.beginPath();
    for (let i = 0; i <= 24; i++) {
      const [ax, ay] = arcPoint(i / 24, x, y, 9);
      if (i === 0) ctx.moveTo(ax, ay);
      else ctx.lineTo(ax, ay);
    }
  };
  path();
  ctx.strokeStyle = c(rim, 0.3 * life);
  ctx.lineWidth = 4;
  ctx.stroke();
  ctx.strokeStyle = c(corona, 0.55 * life);
  ctx.lineWidth = 2;
  ctx.stroke();
  ctx.strokeStyle = c([255, 255, 255], 0.95 * life);
  ctx.lineWidth = Math.max(0.5, 1.6 / px);
  ctx.stroke();
}

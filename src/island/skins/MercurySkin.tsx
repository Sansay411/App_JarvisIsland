// «Ртуть» — eyes of liquid metal. Each eye is a few metaballs fused into a
// drop and shaded like chrome: a bright sky reflected on top, a dark horizon
// band, a warm floor below and a hard glint, with a dark rim where the
// surface turns away. Being liquid, it behaves like one: a small droplet
// circles and rejoins an eye at rest, thinking pulls a bridge between the
// eyes so they flow into one thought and part again, the voice throws
// droplets up between them, a blink flattens the drops, joy pours them into
// arcs, hearts and stars are cast in metal, an error makes them tremble and
// glow red hot, sleep lets them sag into puddles.

import { useRef } from "react";
import { approach, arcPoint, CanvasFace, clamp, type FaceFrame, heartPoint, mix, starPoint } from "./CanvasFace";
import type { EyesProps } from "./types";
import { BOX_H, BOX_W, HEIGHT_FOR, useFaceMotion } from "./useFaceMotion";

const PAD = 8;
const CW = BOX_W + PAD * 2;
const CH = BOX_H + PAD * 2;
const MAX_RES = 4.5; // field samples per face unit at most
const DROP_R = 3;

export interface Ball {
  x: number;
  y: number;
  r: number;
  /** Vertical squash of this ball's field (1 = round). */
  ys: number;
}

/** The field at (x, y): sum of r² / d² of every ball, and its gradient. */
export function field(balls: Ball[], x: number, y: number): [number, number, number] {
  let f = 0;
  let gx = 0;
  let gy = 0;
  for (let i = 0; i < balls.length; i++) {
    const b = balls[i]!;
    const dx = x - b.x;
    const dy = (y - b.y) / b.ys;
    const d2 = dx * dx + dy * dy + 1e-4;
    const v = (b.r * b.r) / d2;
    f += v;
    const k = (-2 * v) / d2;
    gx += k * dx;
    gy += (k * dy) / b.ys;
  }
  return [f, gx, gy];
}

interface State {
  bridge: number;
  hot: number;
  sag: number;
  shape: number;
  orbit: number;
  bright: number;
  img: ImageData | null;
  off: HTMLCanvasElement | null;
}

export function MercurySkin(props: EyesProps) {
  const m = useFaceMotion(props, { calmness: 0.9 });
  const st = useRef<State>({ bridge: 0, hot: 0, sag: 0, shape: 0, orbit: 0, bright: 1, img: null, off: null });

  const draw = (f: FaceFrame) => {
    const { ctx, dt, t } = f;
    const s = st.current;
    const voice = f.mood === "listening" || f.mood === "speaking";
    const busy = f.mood === "thinking" || Boolean(f.activity);
    s.bridge = approach(s.bridge, busy ? 1 : 0, 2.2, dt);
    s.hot = approach(s.hot, f.mood === "error" ? 1 : 0, 5, dt);
    s.sag = approach(s.sag, f.mood === "sleep" ? 1 : 0, 2, dt);
    s.shape = approach(s.shape, f.hearts || f.stars ? 1 : 0, 6, dt);
    s.bright = approach(s.bright, f.mood === "sleep" ? 0.55 : 1, 3, dt);
    if (!f.reduced) s.orbit += dt * (busy ? 2.4 : 0.9);

    // The drops this frame.
    const balls: Ball[] = [];
    const jit = (k: number) => (s.hot > 0.02 && !f.reduced ? Math.sin(t * 47 + k * 3.1) * 0.35 * s.hot : 0);
    const eyes = [
      { x: f.lx, y: f.ly, h: f.hL, arc: f.arcL },
      { x: f.rx, y: f.ry, h: f.hR, arc: f.arcR },
    ];
    eyes.forEach((e, k) => {
      if (s.shape > 0.5) {
        const n = 11;
        for (let i = 0; i < n; i++) {
          const [x, y] = f.hearts
            ? heartPoint(i / n, e.x, BOX_H / 2 + f.hop, 4.3)
            : starPoint(i / n, e.x, BOX_H / 2 + f.hop, 5.2);
          balls.push({ x, y, r: 1.05, ys: 1 });
        }
        return;
      }
      if (e.arc) {
        for (let i = 0; i < 6; i++) {
          const [x, y] = arcPoint(i / 5, e.x, e.y, 8.4);
          balls.push({ x, y, r: 1.45, ys: 1 });
        }
        return;
      }
      // One drop per eye: a ball stretched to the eye's height.
      const open = e.h / HEIGHT_FOR.idle;
      const r = DROP_R * (1 + s.sag * 0.45) * (open < 0.4 ? 1.12 : 1);
      const ys = clamp(e.h / (2 * r), 0.22, 3) * (1 - s.sag * 0.3);
      balls.push({ x: e.x + jit(k), y: e.y + s.sag * 2.2, r, ys });
    });

    if (s.shape < 0.5) {
      const midX = (f.lx + f.rx) / 2;
      const midY = (f.ly + f.ry) / 2;
      // Thinking: a liquid bridge that swells until the eyes flow together.
      if (s.bridge > 0.02) {
        const pulse = 0.5 + 0.5 * Math.sin(t * 2.2);
        balls.push({ x: midX, y: midY, r: (1.2 + pulse * 1.1) * s.bridge, ys: 0.75 });
        balls.push({ x: midX + Math.cos(s.orbit) * 3.2, y: midY + Math.sin(s.orbit) * 1.6, r: 0.75 * s.bridge, ys: 1 });
      }
      // Voice: droplets thrown up between the eyes.
      if (voice) {
        for (let i = 0; i < 3; i++) {
          const ph = (t * (1.3 + i * 0.35) + i * 0.33) % 1;
          const up = Math.sin(ph * Math.PI) * (2 + f.lvl * 9);
          balls.push({ x: midX + (i - 1) * 2.4, y: midY + 3.4 - up, r: 0.45 + f.lvl * 0.7, ys: 1 });
        }
      } else if (s.bridge < 0.5 && f.mood !== "sleep") {
        // At rest: one droplet slowly circles the left eye, dips in and out.
        const a = s.orbit * 0.6;
        const rr = 4.2 + Math.sin(s.orbit * 0.37) * 1.3;
        balls.push({ x: f.lx + Math.cos(a) * rr, y: f.ly + Math.sin(a) * rr * 0.9, r: 0.62, ys: 1 });
      }
    }

    // Field resolution: as fine as the screen, but bounded.
    const res = Math.min(f.px, MAX_RES);
    const w = Math.max(1, Math.round(CW * res));
    const h = Math.max(1, Math.round(CH * res));
    if (!s.off) s.off = document.createElement("canvas");
    if (s.off.width !== w || s.off.height !== h) {
      s.off.width = w;
      s.off.height = h;
      s.img = null;
    }
    const octx = s.off.getContext("2d");
    if (!octx) return;
    if (!s.img) s.img = octx.createImageData(w, h);
    const data = new Uint32Array(s.img.data.buffer);
    data.fill(0);

    // Only scan around the drops.
    let x0 = Infinity;
    let y0 = Infinity;
    let x1 = -Infinity;
    let y1 = -Infinity;
    for (const b of balls) {
      const reach = b.r * 1.9;
      x0 = Math.min(x0, b.x - reach);
      x1 = Math.max(x1, b.x + reach);
      y0 = Math.min(y0, b.y - reach * b.ys);
      y1 = Math.max(y1, b.y + reach * b.ys);
    }
    const px0 = clamp(Math.floor((x0 + PAD) * res), 0, w);
    const px1 = clamp(Math.ceil((x1 + PAD) * res), 0, w);
    const py0 = clamp(Math.floor((y0 + PAD) * res), 0, h);
    const py1 = clamp(Math.ceil((y1 + PAD) * res), 0, h);

    const hot = s.hot;
    const bright = s.bright * f.life;
    const unit = 1 / res;
    const lx = -0.45;
    const ly = -0.72;
    const lz = 0.53;
    for (let py = py0; py < py1; py++) {
      const y = py * unit - PAD + unit / 2;
      for (let px = px0; px < px1; px++) {
        const x = px * unit - PAD + unit / 2;
        const [F, gx, gy] = field(balls, x, y);
        if (F < 0.82) continue;
        const gl = Math.hypot(gx, gy) + 1e-6;
        const cover = clamp((F - 1) / (gl * unit) + 0.5, 0, 1);
        if (cover <= 0) continue;
        // Surface normal from the slope of 1 - 1/F: steep at the edge,
        // flat deep inside, so fused drops read as one smooth surface.
        const inv = 1 / (F * F);
        let nx = -gx * inv * 1.6;
        let ny = -gy * inv * 1.6;
        let nz = 1;
        const nl = Math.hypot(nx, ny, nz);
        nx /= nl;
        ny /= nl;
        nz /= nl;
        // Reflected view ray.
        const rx = 2 * nz * nx;
        const ry = 2 * nz * ny;
        const rz = 2 * nz * nz - 1;
        // Environment: sky above, a dark horizon, a warm floor below.
        const e = -ry;
        let r: number;
        let g: number;
        let b: number;
        if (e > 0.06) {
          const k = Math.min(1, (e - 0.06) / 0.55);
          r = mix(70, 236, k);
          g = mix(80, 244, k);
          b = mix(96, 255, k);
        } else if (e > -0.08) {
          r = 22;
          g = 26;
          b = 34;
        } else {
          const k = Math.min(1, (-e - 0.08) / 0.7);
          r = mix(96, 52, k);
          g = mix(92, 48, k);
          b = mix(88, 46, k);
        }
        // Facing straight at us it mirrors the dark room, a little lifted.
        const face = rz * rz;
        r = mix(r, 58, face * 0.55);
        g = mix(g, 64, face * 0.55);
        b = mix(b, 76, face * 0.55);
        // Hard glint from the upper left.
        const spec = Math.max(0, rx * lx + ry * ly + rz * lz) ** 36;
        r += spec * 255;
        g += spec * 255;
        b += spec * 255;
        // A thin dark rim where the surface turns away.
        const depth = clamp((1 - 1 / F) * 4, 0, 1);
        const shade = 0.5 + 0.5 * depth;
        r *= shade;
        g *= shade;
        b *= shade;
        if (hot > 0.01) {
          r = mix(r, Math.min(255, r * 0.6 + 200), hot);
          g = mix(g, g * 0.45 + 30, hot);
          b = mix(b, b * 0.35 + 18, hot);
        }
        r *= bright;
        g *= bright;
        b *= bright;
        const a = Math.round(cover * 255);
        data[py * w + px] =
          (a << 24) |
          (clamp(Math.round(b), 0, 255) << 16) |
          (clamp(Math.round(g), 0, 255) << 8) |
          clamp(Math.round(r), 0, 255);
      }
    }
    octx.putImageData(s.img, 0, 0);

    f.clear();
    // A soft cool reflection of light around the metal on the dark island.
    ctx.globalCompositeOperation = "lighter";
    for (const e of eyes) {
      const g = ctx.createRadialGradient(e.x, e.y, 0, e.x, e.y, 7.5);
      g.addColorStop(0, hot > 0.5 ? "rgba(255,90,60,0.16)" : `rgba(190,210,235,${(0.1 * bright).toFixed(3)})`);
      g.addColorStop(1, "rgba(190,210,235,0)");
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(e.x, e.y, 7.5, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalCompositeOperation = "source-over";
    ctx.imageSmoothingEnabled = true;
    const lids = f.lidL > 0.02 || f.lidR > 0.02;
    if (!lids) {
      ctx.drawImage(s.off, -PAD, -PAD, CW, CH);
    } else {
      // A lowered lid cuts its own half of the face.
      for (const side of ["l", "r"] as const) {
        ctx.save();
        ctx.beginPath();
        ctx.rect(side === "l" ? -PAD : BOX_W / 2, -PAD, CW / 2, CH);
        ctx.clip();
        if ((side === "l" ? f.lidL : f.lidR) > 0.02) ctx.clip(f.lid(side));
        ctx.drawImage(s.off, -PAD, -PAD, CW, CH);
        ctx.restore();
      }
    }
  };

  return <CanvasFace face={props} m={m} pad={PAD} draw={draw} glyphColor="#eef4ff" />;
}

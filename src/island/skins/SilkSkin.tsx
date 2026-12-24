// «Шёлк» — no eyes, only light: four sheets of violet silk float across the
// face and drift through each other. Each sheet is a band between two waves,
// striated with fine fibres; the middle one carries a mesh of light dust; the
// upper edges catch a soft travelling light; a low-resolution copy of it all
// is laid back on top as the haze, so the cloth glows like the reference.
// The face lives in the motion: the voice swells the waves (speaking sends
// them out from the middle), thinking runs pulses of light along the mesh,
// the gaze moves the light, a blink breathes the cloth in, joy and hearts
// warm it to rose and lift it, stars scatter sparkles, an error tears it
// red, sleep lays it almost flat and dim.

import { useRef } from "react";
import { approach, CanvasFace, clamp, type FaceFrame, hash01, mix, wobble } from "./CanvasFace";
import type { EyesProps } from "./types";
import { BOX_H, BOX_W, useFaceMotion } from "./useFaceMotion";

const PAD = 10;
const X0 = -PAD;
const X1 = BOX_W + PAD;
const N = 84; // samples along the width
const GLOW_RES = 1.1; // haze pixels per face unit: low on purpose, it blurs

interface Wave {
  off: number;
  amp: number;
  k: number;
  sp: number;
  ph: number;
  k2: number;
  sp2: number;
  ph2: number;
}

interface Band {
  a: Wave;
  b: Wave;
  bright: number;
  fibres: number;
  mesh: boolean;
}

const BANDS: Band[] = [
  // A faint sheet far behind.
  {
    a: { off: -6.2, amp: 0.7, k: 0.8, sp: 0.6, ph: 1.2, k2: 1.7, sp2: 0.4, ph2: 0.3 },
    b: { off: -4.4, amp: 0.8, k: 0.9, sp: 0.55, ph: 1.5, k2: 1.4, sp2: 0.5, ph2: 2.2 },
    bright: 0.4,
    fibres: 6,
    mesh: false,
  },
  // The glossy upper sheet with the brightest crest.
  {
    a: { off: -3.4, amp: 1, k: 0.95, sp: 1, ph: 0, k2: 1.9, sp2: 0.7, ph2: 1.1 },
    b: { off: -0.6, amp: 0.85, k: 0.85, sp: 0.9, ph: 0.6, k2: 1.5, sp2: 0.6, ph2: 2.9 },
    bright: 1,
    fibres: 9,
    mesh: false,
  },
  // The middle sheet: the striated mesh of light dust.
  {
    a: { off: -1.2, amp: 0.9, k: 0.75, sp: -0.8, ph: 2.4, k2: 1.6, sp2: 0.9, ph2: 0.4 },
    b: { off: 3.2, amp: 0.75, k: 0.7, sp: -0.7, ph: 2.9, k2: 1.3, sp2: 0.8, ph2: 1.7 },
    bright: 0.85,
    fibres: 16,
    mesh: true,
  },
  // The lower sheet, curling the other way.
  {
    a: { off: 2.4, amp: 0.8, k: 1.05, sp: 0.75, ph: 4.1, k2: 2.1, sp2: 0.5, ph2: 3.3 },
    b: { off: 5.2, amp: 0.65, k: 0.95, sp: 0.7, ph: 4.6, k2: 1.8, sp2: 0.6, ph2: 0.9 },
    bright: 0.7,
    fibres: 8,
    mesh: false,
  },
];

type Rgb = [number, number, number];
interface Pal {
  deep: Rgb;
  mid: Rgb;
  lav: Rgb;
  hot: Rgb;
}
const VIOLET: Pal = { deep: [58, 22, 168], mid: [132, 86, 255], lav: [196, 172, 255], hot: [244, 238, 255] };
const ROSE: Pal = { deep: [120, 30, 170], mid: [206, 104, 255], lav: [236, 176, 255], hot: [255, 238, 252] };
const BLOOD: Pal = { deep: [140, 16, 44], mid: [255, 70, 98], lav: [255, 160, 172], hot: [255, 232, 234] };

const rgba = (c: Rgb, a: number) => `rgba(${c[0] | 0},${c[1] | 0},${c[2] | 0},${clamp(a, 0, 1).toFixed(3)})`;
const blend = (a: Rgb, b: Rgb, t: number): Rgb => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];
const blendPal = (a: Pal, b: Pal, t: number): Pal =>
  t <= 0.001
    ? a
    : {
        deep: blend(a.deep, b.deep, t),
        mid: blend(a.mid, b.mid, t),
        lav: blend(a.lav, b.lav, t),
        hot: blend(a.hot, b.hot, t),
      };

interface State {
  phase: number;
  amp: number;
  speed: number;
  bright: number;
  err: number;
  joy: number;
  sleep: number;
  pulse: number;
  ripple: number;
  sparkle: number;
  light: number;
  glow: HTMLCanvasElement | null;
  ya: Float32Array;
  yb: Float32Array;
}

export function SilkSkin(props: EyesProps) {
  const m = useFaceMotion(props, { calmness: 0.9 });
  const st = useRef<State>({
    phase: 0,
    amp: 4,
    speed: 0.5,
    bright: 1,
    err: 0,
    joy: 0,
    sleep: 0,
    pulse: 0,
    ripple: 0,
    sparkle: 0,
    light: 0.5,
    glow: null,
    ya: new Float32Array((N + 1) * BANDS.length),
    yb: new Float32Array((N + 1) * BANDS.length),
  });

  const draw = (f: FaceFrame) => {
    const { ctx, dt, t } = f;
    const s = st.current;
    const voice = f.mood === "listening" || f.mood === "speaking";
    const busy = f.mood === "thinking" || Boolean(f.activity);
    const warm = f.mood === "happy" || f.arcL || f.hearts;

    const tAmp =
      f.mood === "sleep"
        ? 1.1
        : busy
          ? 3.4
          : voice
            ? 3.2 + f.lvl * 8.5
            : f.mood === "attentive"
              ? 4.4
              : warm
                ? 4.6
                : f.mood === "error"
                  ? 4
                  : 3.8;
    const tSpeed =
      f.mood === "sleep"
        ? 0.12
        : busy
          ? 1.25
          : f.mood === "speaking"
            ? 1.1 + f.lvl * 0.8
            : voice
              ? 0.8
              : f.mood === "error"
                ? 1.8
                : f.mood === "attentive"
                  ? 0.7
                  : 0.45;
    s.amp = approach(s.amp, tAmp, voice ? 12 : 2.5, dt);
    s.speed = approach(s.speed, tSpeed, 2, dt);
    s.bright = approach(
      s.bright,
      f.mood === "sleep" ? 0.38 : f.mood === "attentive" || voice || warm ? 1.15 : 1,
      3,
      dt,
    );
    s.err = approach(s.err, f.mood === "error" ? 1 : 0, 5, dt);
    s.joy = approach(s.joy, warm ? 1 : 0, 3, dt);
    s.sleep = approach(s.sleep, f.mood === "sleep" ? 1 : 0, 2, dt);
    s.pulse = approach(s.pulse, busy ? 1 : 0, 3, dt);
    s.ripple = approach(s.ripple, f.mood === "speaking" ? 1 : 0, 3, dt);
    s.sparkle = approach(s.sparkle, f.stars || f.mood === "happy" ? 1 : 0, f.stars ? 8 : 2, dt);
    // The light on the crests wanders slowly and follows the gaze.
    s.light = approach(s.light, 0.5 + f.gx * 0.09 + (f.reduced ? 0 : Math.sin(t * 0.23) * 0.14), 2, dt);
    if (!f.reduced) s.phase += s.speed * dt;

    const pal = blendPal(blendPal(VIOLET, ROSE, s.joy), BLOOD, s.err);
    const life = f.life * s.bright;
    // A blink breathes the cloth in a little; surprise swells it.
    const breathe = (0.72 + 0.28 * clamp(Math.min(f.blinkL, f.blinkR), 0, 1.3)) * (1 + (f.widen - 1) * 0.6);
    const cy = BOX_H / 2 + f.lift * 0.45 - s.joy * 0.6;
    const amp = s.amp * breathe;
    const ph = s.phase;

    // Wave samples for every band.
    const yAt = (w: Wave, u: number, env: number) => {
      const along = mix(u, Math.abs(u - 0.5) * 1.7, s.ripple);
      let y =
        cy +
        w.off * 1.35 * (1 - s.sleep * 0.55) +
        env *
          amp *
          w.amp *
          (Math.sin(Math.PI * 2 * w.k * along - ph * w.sp * 2 + w.ph) * 0.74 +
            Math.sin(Math.PI * 2 * w.k2 * along + ph * w.sp2 * 1.6 + w.ph2) * 0.26);
      if (s.err > 0.01) y += s.err * env * 1.1 * wobble(u * 40 + t * 21, w.ph);
      y += s.joy * 1.8 * ((2 * u - 1) ** 2 - 0.4) * env;
      return y;
    };
    for (let bi = 0; bi < BANDS.length; bi++) {
      const band = BANDS[bi]!;
      for (let i = 0; i <= N; i++) {
        const u = i / N;
        const env = 0.38 + 0.62 * Math.sin(Math.PI * u) ** 0.9;
        s.ya[bi * (N + 1) + i] = yAt(band.a, u, env);
        s.yb[bi * (N + 1) + i] = yAt(band.b, u, env);
      }
    }
    const xAt = (i: number) => mix(X0, X1, i / N);
    const edge = (bi: number, arr: Float32Array) => {
      for (let i = 0; i <= N; i++) {
        const y = arr[bi * (N + 1) + i]!;
        if (i === 0) ctx.moveTo(xAt(i), y);
        else ctx.lineTo(xAt(i), y);
      }
    };
    // Light along a crest: brightest where the wandering light is.
    const crestGrad = (alpha: number, c: Rgb, soft: Rgb) => {
      const g = ctx.createLinearGradient(X0, 0, X1, 0);
      for (let k = 0; k <= 8; k++) {
        const u = k / 8;
        const spot = Math.exp(-(((u - s.light) * 2.6) ** 2));
        g.addColorStop(u, rgba(blend(soft, c, spot), alpha * (0.25 + 0.75 * spot) * Math.sin(Math.PI * u) ** 0.6));
      }
      return g;
    };

    f.clear();

    // The deep violet haze behind the cloth.
    ctx.save();
    ctx.translate(BOX_W / 2, cy);
    ctx.scale(1.7, 0.62);
    const haze = ctx.createRadialGradient(0, 0, 0, 0, 0, 17);
    haze.addColorStop(0, rgba(pal.deep, 0.34 * life));
    haze.addColorStop(0.5, rgba(pal.deep, 0.12 * life));
    haze.addColorStop(1, rgba(pal.deep, 0));
    ctx.fillStyle = haze;
    ctx.fillRect(-20, -20, 40, 40);
    ctx.restore();

    ctx.globalCompositeOperation = "lighter";
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    const hair = Math.max(0.2, 0.7 / f.px);

    for (let bi = 0; bi < BANDS.length; bi++) {
      const band = BANDS[bi]!;
      const a = band.bright * life;

      // The sheet's body: a soft fill, lighter toward the lit edge.
      ctx.beginPath();
      edge(bi, s.ya);
      for (let i = N; i >= 0; i--) ctx.lineTo(xAt(i), s.yb[bi * (N + 1) + i]!);
      ctx.closePath();
      const body = ctx.createLinearGradient(0, cy - 8, 0, cy + 8);
      body.addColorStop(0, rgba(pal.mid, 0.16 * a));
      body.addColorStop(1, rgba(pal.deep, 0.1 * a));
      ctx.fillStyle = body;
      ctx.fill();

      // Fibres: fine threads running along the sheet.
      ctx.lineWidth = hair;
      for (let k = 1; k < band.fibres; k++) {
        const fk = k / band.fibres;
        ctx.beginPath();
        for (let i = 0; i <= N; i++) {
          const ya = s.ya[bi * (N + 1) + i]!;
          const yb = s.yb[bi * (N + 1) + i]!;
          const y = mix(ya, yb, fk) + Math.sin(i * 0.35 + fk * 9 + ph * 1.3) * 0.12;
          if (i === 0) ctx.moveTo(xAt(i), y);
          else ctx.lineTo(xAt(i), y);
        }
        ctx.strokeStyle = crestGrad(0.2 * a * (0.5 + 0.5 * Math.sin(fk * Math.PI)), pal.lav, pal.mid);
        ctx.stroke();
      }

      // The mesh of dust on the middle sheet, with pulses while thinking.
      if (band.mesh) {
        ctx.fillStyle = rgba(pal.hot, 1);
        const dot = clamp(0.6 / f.px, 0.18, 0.42);
        const rows = 9;
        for (let i = 0; i <= N; i++) {
          const u = i / N;
          const env = Math.sin(Math.PI * u);
          const spot = Math.exp(-(((u - s.light) * 2.2) ** 2));
          const pulse = s.pulse > 0.01 ? s.pulse * Math.exp(-(((u - (((t * 0.5) % 1.4) - 0.2)) * 7) ** 2)) * 1.6 : 0;
          const ya = s.ya[bi * (N + 1) + i]!;
          const yb = s.yb[bi * (N + 1) + i]!;
          for (let r = 0; r < rows; r++) {
            const fr = (r + 0.5) / rows;
            const seed = i * 31 + r;
            const tw = f.reduced
              ? 0
              : Math.max(0, Math.sin(t * 2.4 + hash01(seed) * 60)) ** 20 * (0.8 + s.sparkle * 2.5);
            const al = (0.12 + 0.3 * spot + pulse) * env * a * Math.sin(fr * Math.PI) * (1 + tw);
            if (al < 0.015) continue;
            ctx.globalAlpha = clamp(al, 0, 1);
            const x = xAt(i) + (hash01(seed * 1.7) - 0.5) * 0.4 + (r % 2) * 0.25;
            ctx.fillRect(x - dot / 2, mix(ya, yb, fr) - dot / 2, dot, dot);
          }
        }
        ctx.globalAlpha = 1;
      }

      // The lit crest: a wide soft glow, a glow, then a fine bright thread.
      ctx.beginPath();
      edge(bi, s.ya);
      ctx.strokeStyle = crestGrad(0.12 * a, pal.lav, pal.mid);
      ctx.lineWidth = 2.8;
      ctx.stroke();
      ctx.strokeStyle = crestGrad(0.3 * a, pal.lav, pal.mid);
      ctx.lineWidth = 1.1;
      ctx.stroke();
      ctx.strokeStyle = crestGrad(0.7 * a, pal.hot, pal.lav);
      ctx.lineWidth = hair * 1.2;
      ctx.stroke();
      // The lower edge, dimmer.
      ctx.beginPath();
      edge(bi, s.yb);
      ctx.strokeStyle = crestGrad(0.3 * a, pal.lav, pal.mid);
      ctx.lineWidth = hair;
      ctx.stroke();
    }

    // The haze: the cloth drawn again at low resolution and laid on top,
    // which blurs it into a glow without any filter.
    const gw = Math.max(8, Math.round((X1 - X0) * GLOW_RES));
    const gh = Math.max(8, Math.round((BOX_H + PAD * 2) * GLOW_RES));
    if (!s.glow) s.glow = document.createElement("canvas");
    const glow = s.glow;
    if (glow.width !== gw || glow.height !== gh) {
      glow.width = gw;
      glow.height = gh;
    }
    const g = glow.getContext("2d");
    if (g) {
      g.setTransform(GLOW_RES, 0, 0, GLOW_RES, PAD * GLOW_RES, PAD * GLOW_RES);
      g.clearRect(-PAD, -PAD, X1 - X0, BOX_H + PAD * 2);
      g.globalCompositeOperation = "lighter";
      g.lineCap = "round";
      for (let bi = 0; bi < BANDS.length; bi++) {
        const a = BANDS[bi]!.bright * life;
        g.beginPath();
        for (let i = 0; i <= N; i++) {
          const y = s.ya[bi * (N + 1) + i]!;
          if (i === 0) g.moveTo(xAt(i), y);
          else g.lineTo(xAt(i), y);
        }
        for (let i = N; i >= 0; i--) g.lineTo(xAt(i), s.yb[bi * (N + 1) + i]!);
        g.closePath();
        g.fillStyle = rgba(pal.mid, 0.22 * a);
        g.fill();
        g.strokeStyle = rgba(pal.lav, 0.4 * a);
        g.lineWidth = 2.2;
        g.stroke();
      }
      ctx.imageSmoothingEnabled = true;
      ctx.globalAlpha = 0.75;
      ctx.drawImage(glow, X0, -PAD, X1 - X0, BOX_H + PAD * 2);
      ctx.globalAlpha = 1;
    }

    // Fade the ends of the cloth into the dark.
    ctx.globalCompositeOperation = "destination-in";
    const fadeX = ctx.createLinearGradient(X0, 0, X1, 0);
    fadeX.addColorStop(0, "rgba(0,0,0,0)");
    fadeX.addColorStop(0.12, "rgba(0,0,0,0.35)");
    fadeX.addColorStop(0.3, "rgba(0,0,0,0.9)");
    fadeX.addColorStop(0.42, "rgba(0,0,0,1)");
    fadeX.addColorStop(0.58, "rgba(0,0,0,1)");
    fadeX.addColorStop(0.7, "rgba(0,0,0,0.9)");
    fadeX.addColorStop(0.88, "rgba(0,0,0,0.35)");
    fadeX.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = fadeX;
    ctx.fillRect(X0, -PAD, X1 - X0, BOX_H + PAD * 2);
    ctx.globalCompositeOperation = "source-over";
  };

  return <CanvasFace face={props} m={m} pad={PAD} draw={draw} glyphColor="#e6d8ff" />;
}

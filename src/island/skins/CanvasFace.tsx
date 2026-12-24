// Shared HiDPI canvas host for the looks drawn frame by frame («Шёлк»,
// «Синапс», «Затмение», «Ртуть», «Плазма»). It sizes the backing store to
// scale × devicePixelRatio, maps drawing units to the 44×30 face box (with a
// margin of `pad` units around it for glow, trails and corona), snapshots the
// shared face motion into a plain `FaceFrame`.

import { useEffect, useRef } from "react";
import type { Activity, Emote } from "../../store/emote";
import { ActivityGlyph } from "./ActivityGlyph";
import { createFrameDriver } from "./frameDriver";
import type { EyeMood, EyesProps } from "./types";
import { BOX_H, BOX_W, EYE_W, type FaceMotion, lidClip } from "./useFaceMotion";

export interface FaceFrame {
  ctx: CanvasRenderingContext2D;
  /** Seconds of animation so far (frozen under reduced motion). */
  t: number;
  /** Seconds since the previous frame; 0 on the first one or a redraw. */
  dt: number;
  /** The margin around the box, in face units; the box origin is (0, 0). */
  pad: number;
  /** Device pixels per face unit (scale × DPR): for hairline widths. */
  px: number;
  scale: number;
  mood: EyeMood;
  emote: Emote | null;
  activity: Activity | null;
  reduced: boolean;
  bob: boolean;
  alarm: boolean;
  first: boolean;
  // Shared face motion, sampled for this frame.
  gx: number;
  lift: number;
  hop: number;
  lvl: number;
  life: number;
  widen: number;
  blinkL: number;
  blinkR: number;
  sizeL: number;
  sizeR: number;
  lidL: number;
  lidR: number;
  tiltL: number;
  tiltR: number;
  /** Eye centres and heights in box units. */
  lx: number;
  ly: number;
  rx: number;
  ry: number;
  hL: number;
  hR: number;
  arcL: boolean;
  arcR: boolean;
  hearts: boolean;
  stars: boolean;
  /** Clears the whole canvas, margin included. */
  clear: () => void;
  /** Erases a fraction of what is there (0..1): for light trails. */
  fade: (amount: number) => void;
  /** The open part of an eye under its lid, as a clip path. */
  lid: (side: "l" | "r") => Path2D;
}

export interface CanvasFaceProps {
  face: EyesProps;
  m: FaceMotion;
  pad: number;
  draw: (f: FaceFrame) => void;
  glyphColor: string;
}

const LIVE: ReadonlySet<EyeMood> = new Set(["thinking", "listening", "speaking"]);

export function CanvasFace({ face, m, pad, draw, glyphColor }: CanvasFaceProps) {
  const { mood, scale = 1, emote = null, emoteSeq, bob = false, alarm = false, activity = null, onBoop } = face;
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const clock = useRef({ t: 0, first: true });
  const drawRef = useRef(draw);
  drawRef.current = draw;
  const live = useRef({ mood, emote, activity, bob, alarm, scale, reduced: m.reduced });
  live.current = { mood, emote, activity, bob, alarm, scale, reduced: m.reduced };

  const cw = BOX_W + pad * 2;
  const ch = BOX_H + pad * 2;

  const frame = (dt: number) => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const s = live.current;
    const dpr = Math.min(3, window.devicePixelRatio || 1);
    const k = s.scale * dpr;
    const bw = Math.max(1, Math.round(cw * k));
    const bh = Math.max(1, Math.round(ch * k));
    if (canvas.width !== bw || canvas.height !== bh) {
      canvas.width = bw;
      canvas.height = bh;
      clock.current.first = true;
    }
    ctx.setTransform(bw / cw, 0, 0, bh / ch, pad * (bw / cw), pad * (bh / ch));
    ctx.globalCompositeOperation = "source-over";
    ctx.globalAlpha = 1;

    const hL = m.hL.get();
    const hR = m.hR.get();
    const lx = m.leftX.get() + EYE_W / 2;
    const rx = m.rightX.get() + EYE_W / 2;
    const ly = m.yL.get() + hL / 2;
    const ry = m.yR.get() + hR / 2;
    const lidL = m.lidL.get();
    const lidR = m.lidR.get();
    const tiltL = m.tiltL.get();
    const tiltR = m.tiltR.get();
    const first = clock.current.first;
    clock.current.first = false;

    drawRef.current({
      ctx,
      t: clock.current.t,
      dt: first ? 0 : dt,
      pad,
      px: k,
      scale: s.scale,
      mood: s.mood,
      emote: s.emote,
      activity: s.activity,
      reduced: s.reduced,
      bob: s.bob,
      alarm: s.alarm,
      first,
      gx: m.gx.get(),
      lift: m.lift.get(),
      hop: m.hop.get(),
      lvl: m.lvl.get(),
      life: m.life.get(),
      widen: m.widen.get(),
      blinkL: m.blinkL.get(),
      blinkR: m.blinkR.get(),
      sizeL: m.sizeL.get(),
      sizeR: m.sizeR.get(),
      lidL,
      lidR,
      tiltL,
      tiltR,
      lx,
      ly,
      rx,
      ry,
      hL,
      hR,
      arcL: m.arcL,
      arcR: m.arcR,
      hearts: m.showHearts,
      stars: m.showStars,
      clear: () => ctx.clearRect(-pad, -pad, cw, ch),
      fade: (amount) => {
        if (amount <= 0) return;
        ctx.save();
        ctx.globalCompositeOperation = "destination-out";
        ctx.fillStyle = `rgba(0,0,0,${Math.min(1, amount).toFixed(3)})`;
        ctx.fillRect(-pad, -pad, cw, ch);
        ctx.restore();
      },
      lid: (side) =>
        new Path2D(side === "l" ? lidClip(lx, m.yL.get(), hL, lidL, tiltL) : lidClip(rx, m.yR.get(), hR, lidR, tiltR)),
    });
  };
  const frameRef = useRef(frame);
  frameRef.current = frame;

  const {
    gx,
    lift,
    lvl,
    hL,
    hR,
    leftX,
    rightX,
    yL,
    yR,
    lidL,
    lidR,
    tiltL,
    tiltR,
    life,
    hop,
    widen,
    blinkL,
    blinkR,
    sizeL,
    sizeR,
    reduced,
  } = m;

  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional dependency list for effect/memo timing
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const continuous = !reduced && (LIVE.has(mood) || Boolean(activity) || Boolean(emote) || bob || alarm);
    let last: number | null = null;
    const driver = createFrameDriver(
      (now) => {
        const dt = continuous && last !== null ? Math.min(0.07, (now - last) / 1000) : 0;
        last = now;
        clock.current.t += dt;
        frameRef.current(dt);
      },
      { request: (cb) => window.requestAnimationFrame(cb), cancel: (id) => window.cancelAnimationFrame(id) },
      continuous,
    );
    let intersecting = typeof IntersectionObserver === "undefined";
    const sync = () => {
      const visible = intersecting && !document.hidden;
      if (!visible) last = null;
      driver.setVisible(visible);
    };
    const observer =
      typeof IntersectionObserver === "undefined"
        ? null
        : new IntersectionObserver(([entry]) => {
            intersecting = Boolean(entry?.isIntersecting);
            sync();
          });
    observer?.observe(canvas);
    document.addEventListener("visibilitychange", sync);
    window.addEventListener("resize", driver.invalidate);
    const values = [
      gx,
      lift,
      lvl,
      hL,
      hR,
      leftX,
      rightX,
      yL,
      yR,
      lidL,
      lidR,
      tiltL,
      tiltR,
      life,
      hop,
      widen,
      blinkL,
      blinkR,
      sizeL,
      sizeR,
    ];
    const offs = values.map((v) => v.on("change", driver.invalidate));
    sync();
    return () => {
      driver.setVisible(false);
      observer?.disconnect();
      document.removeEventListener("visibilitychange", sync);
      window.removeEventListener("resize", driver.invalidate);
      for (const off of offs) off();
    };
  }, [
    mood,
    emote,
    emoteSeq,
    activity,
    bob,
    alarm,
    scale,
    pad,
    reduced,
    gx,
    lift,
    lvl,
    hL,
    hR,
    leftX,
    rightX,
    yL,
    yR,
    lidL,
    lidR,
    tiltL,
    tiltR,
    life,
    hop,
    widen,
    blinkL,
    blinkR,
    sizeL,
    sizeR,
  ]);

  return (
    <span
      style={{
        position: "relative",
        display: "block",
        width: BOX_W * scale,
        height: BOX_H * scale,
        overflow: "visible",
        pointerEvents: onBoop ? "auto" : undefined,
      }}
      aria-hidden="true"
      onDoubleClick={onBoop}
    >
      <canvas
        ref={canvasRef}
        style={{
          position: "absolute",
          left: -pad * scale,
          top: -pad * scale,
          width: cw * scale,
          height: ch * scale,
          display: "block",
          pointerEvents: "none",
        }}
      />
      {activity && (
        <svg
          aria-hidden="true"
          width={BOX_W * scale}
          height={BOX_H * scale}
          viewBox={`0 0 ${BOX_W} ${BOX_H}`}
          style={{ position: "relative", overflow: "visible", display: "block", pointerEvents: "none" }}
        >
          <ActivityGlyph activity={activity} color={glyphColor} variant="soft" reduced={m.reduced} scale={scale} />
        </svg>
      )}
    </span>
  );
}

// ---------- small shared helpers ----------

export const clamp = (v: number, lo: number, hi: number) => (v < lo ? lo : v > hi ? hi : v);
export const mix = (a: number, b: number, t: number) => a + (b - a) * t;
/** Frame-rate independent approach of `cur` to `target` at `rate` per second. */
export const approach = (cur: number, target: number, rate: number, dt: number) =>
  dt <= 0 ? target : cur + (target - cur) * (1 - Math.exp(-rate * dt));

/** Cheap smooth 1D value noise in -1..1 (sum of incommensurate sines). */
export function wobble(x: number, seed: number): number {
  return (
    Math.sin(x * 1.0 + seed * 12.9898) * 0.5 +
    Math.sin(x * 2.31 + seed * 78.233) * 0.3 +
    Math.sin(x * 4.73 + seed * 37.719) * 0.2
  );
}

/** Deterministic pseudo-random 0..1 for an integer seed. */
export function hash01(n: number): number {
  const s = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return s - Math.floor(s);
}

/** Points along a heart outline (closed), centred at (cx, cy), about 2s wide. */
export function heartPoint(u: number, cx: number, cy: number, s: number): [number, number] {
  const a = u * Math.PI * 2;
  const x = 16 * Math.sin(a) ** 3;
  const y = 13 * Math.cos(a) - 5 * Math.cos(2 * a) - 2 * Math.cos(3 * a) - Math.cos(4 * a);
  return [cx + (x / 16) * s, cy - (y / 16) * s + s * 0.1];
}

/** Points along a four-point sparkle outline (closed). */
export function starPoint(u: number, cx: number, cy: number, r: number): [number, number] {
  const a = u * Math.PI * 2 - Math.PI / 2;
  // An astroid-like curve: deep concave sides between four sharp tips.
  const c = Math.cos(a);
  const s = Math.sin(a);
  const k = 3;
  return [cx + r * Math.sign(c) * Math.abs(c) ** k, cy + r * Math.sign(s) * Math.abs(s) ** k];
}

/** A point on the smiling arc (∩) of an eye, u in 0..1 from left to right. */
export function arcPoint(u: number, cx: number, cy: number, w: number): [number, number] {
  const x = cx + (u - 0.5) * w;
  const y = cy + 1.6 - Math.sin(u * Math.PI) * w * 0.55;
  return [x, y];
}

export function tracePath(ctx: CanvasRenderingContext2D, n: number, at: (u: number) => [number, number], close = true) {
  ctx.beginPath();
  for (let i = 0; i <= n; i++) {
    const [x, y] = at(i / n);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  if (close) ctx.closePath();
}

// «Моти» — a soft white blob with two little black eyes, like a mochi that
// came alive. It is jelly: it stretches when it jumps and squashes when it
// lands (from the speed of the shared hop), leans toward where it looks,
// perks up when you come near, tilts its head while thinking, sags into a
// puddle when it sleeps and wobbles when you poke it. The eyes do all the
// shared moods and expressions in a cartoon way: ^ ^ for joy, hearts and
// stars, > < for an error, spirals when dizzy, a tiny mouth that talks with
// the voice, pink cheeks when happy. Idle it costs nothing between blinks.

import { animate, type MotionValue, motion, useMotionValue, useSpring, useTransform, useVelocity } from "motion/react";
import { useEffect, useId } from "react";
import { ActivityGlyph } from "./ActivityGlyph";
import { heartPoint, starPoint } from "./CanvasFace";
import type { EyesProps } from "./types";
import { BOX_H, BOX_W, HEIGHT_FOR, useFaceMotion } from "./useFaceMotion";

const CX = BOX_W / 2;
const CY = 16.6;
const RX = 15.6;
const RY = 11.4;
const EYE_DX = 6.7;
const EYE_DY = 2.6;
const EYE_RX = 1.62;
const EYE_RY = 2.12;
const INK = "#121216";
const BODY = "#f7f5f0";
const SEGMENTS = 72;
/** The blob is drawn larger than the shared 44×30 face box (it is one round
 *  body, not two thin eyes, and read as tiny on the island at 1×): the view
 *  is zoomed about the body's centre, still inside the 36 px brow. */
export const MOCHI_ZOOM = 1.3;
const VIEW_W = BOX_W / MOCHI_ZOOM;
const VIEW_H = BOX_H / MOCHI_ZOOM;
const VIEW_BOX = `${(CX - VIEW_W / 2).toFixed(2)} ${(CY - VIEW_H / 2).toFixed(2)} ${VIEW_W.toFixed(2)} ${VIEW_H.toFixed(2)}`;

/** The blob's outline: a superellipse, rounder on top and flatter below,
 *  stretched by `sx`/`sy` about its bottom and leaned (top shifted) by `lean`. */
export function blobPath(sx: number, sy: number, lean: number, wob = 0, t = 0): string {
  const base = CY + RY; // squash about the floor it sits on
  let d = "";
  for (let i = 0; i < SEGMENTS; i++) {
    const a = (i / SEGMENTS) * Math.PI * 2;
    const c = Math.cos(a);
    const s = Math.sin(a);
    const n = s < 0 ? 2.35 : 3.3; // top rounder, bottom flatter
    const r = 1 + wob * Math.sin(a * 3 + t) * 0.5;
    let x = Math.sign(c) * Math.abs(c) ** (2 / n) * RX * r;
    let y = Math.sign(s) * Math.abs(s) ** (2 / n) * RY * r;
    x = CX + x * sx;
    y = base + (y - RY) * sy;
    x += lean * ((base - y) / (RY * 2));
    d += `${i === 0 ? "M" : "L"}${x.toFixed(2)} ${y.toFixed(2)}`;
  }
  return d + "Z";
}

function shapePath(at: (u: number) => [number, number], n = 40): string {
  let d = "";
  for (let i = 0; i <= n; i++) {
    const [x, y] = at(i / n);
    d += `${i === 0 ? "M" : "L"}${x.toFixed(2)} ${y.toFixed(2)}`;
  }
  return d + "Z";
}

function spiral(cx: number, cy: number): string {
  let d = "";
  for (let i = 0; i <= 28; i++) {
    const a = (i / 28) * Math.PI * 4.2;
    const r = 0.25 + (i / 28) * 2;
    d += `${i === 0 ? "M" : "L"}${(cx + Math.cos(a) * r).toFixed(2)} ${(cy + Math.sin(a) * r).toFixed(2)}`;
  }
  return d;
}

/** A smiling eye (∩) at `x`. */
function useArcPath(x: MotionValue<number>, faceY: MotionValue<number>) {
  return useTransform(() => {
    const cx = x.get();
    const y = faceY.get() + 0.6;
    return `M${cx - 1.75} ${y} Q${cx} ${y - 2.6} ${cx + 1.75} ${y}`;
  });
}

/** One eye: an ink oval that blinks, squints and takes the lid's slant. */
function Eye({
  cx,
  cy,
  h,
  lid,
  tilt,
}: {
  cx: MotionValue<number>;
  cy: MotionValue<number>;
  h: MotionValue<number>;
  lid: MotionValue<number>;
  tilt: MotionValue<number>;
}) {
  const ry = useTransform(() => Math.max(0.2, EYE_RY * Math.min(1.45, h.get() / HEIGHT_FOR.idle)));
  const rx = useTransform(() => EYE_RX * (ry.get() < 0.5 ? 1.15 : 1));
  const glintX = useTransform(() => cx.get() - 0.5);
  const glintY = useTransform(() => cy.get() - ry.get() * 0.42);
  const glintR = useTransform(() => (ry.get() > 1.1 ? 0.46 : 0));
  // The lid: body colour laid over the top of the eye along a slanted line.
  const lidD = useTransform(() => {
    const drop = lid.get();
    if (drop < 0.02) return "M0 0Z";
    const x0 = cx.get();
    const r = ry.get();
    const line = cy.get() - r - 0.3 + drop * r * 2 * 0.62;
    // Same slant as the shared lid: negative tilt drops the left end.
    const k = Math.tan((tilt.get() * Math.PI) / 180);
    const w = 2.6;
    return `M${x0 - w} ${line - k * w} L${x0 + w} ${line + k * w} L${x0 + w} ${cy.get() - 6} L${x0 - w} ${cy.get() - 6}Z`;
  });
  return (
    <>
      <motion.ellipse cx={cx} cy={cy} rx={rx} ry={ry} fill={INK} />
      <motion.circle cx={glintX} cy={glintY} r={glintR} fill="#ffffff" />
      <motion.path d={lidD} fill={BODY} />
    </>
  );
}

export function MochiSkin(props: EyesProps) {
  const { mood, scale = 1, activity = null, emote = null, emoteSeq = 0, onBoop } = props;
  const uid = useId().replace(/[^a-zA-Z0-9]/g, "");
  const glowId = `mochi-glow-${uid}`;
  const shadeId = `mochi-shade-${uid}`;
  const m = useFaceMotion(props, { calmness: 0.85 });

  // Body posture, sprung like jelly.
  const jelly = { stiffness: 260, damping: 11, mass: 0.6 };
  const tx = mood === "sleep" ? 1.12 : mood === "error" ? 1.05 : mood === "attentive" ? 0.97 : 1;
  const ty =
    mood === "sleep" ? 0.8 : mood === "error" ? 0.94 : mood === "attentive" ? 1.05 : mood === "thinking" ? 0.98 : 1;
  const sxBase = useSpring(tx, jelly);
  const syBase = useSpring(ty, jelly);
  const tilt = useSpring(mood === "thinking" ? -7 : mood === "sleep" ? 4 : 0, { stiffness: 120, damping: 14 });
  useEffect(() => {
    sxBase.set(tx);
    syBase.set(ty);
    tilt.set(mood === "thinking" ? -7 : mood === "sleep" ? 4 : 0);
  }, [tx, ty, mood, sxBase, syBase, tilt]);

  // A poke, a laugh or joy: a jiggle; sleep: slow breathing.
  const squish = useMotionValue(0);
  const breath = useMotionValue(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional dependency list for effect/memo timing
  useEffect(() => {
    if (m.reduced) return;
    if (emote === "boop" || emote === "laugh" || emote === "surprised") {
      animate(squish, [0, 1, -0.7, 0.45, -0.2, 0], { duration: 0.75, ease: "easeOut" });
    }
  }, [emote, emoteSeq, m.reduced, squish]);
  useEffect(() => {
    if (m.reduced || mood !== "happy") return;
    const c = animate(squish, [0, 0.55, -0.35, 0], { duration: 0.62, ease: "easeInOut", repeat: 2 });
    return () => c.stop();
  }, [mood, m.reduced, squish]);
  useEffect(() => {
    if (m.reduced || mood !== "sleep") {
      breath.set(0);
      return;
    }
    const c = animate(breath, [0, 1, 0], { duration: 3.6, ease: "easeInOut", repeat: Infinity });
    return () => c.stop();
  }, [mood, m.reduced, breath]);

  const hopVel = useVelocity(m.hop);
  const voice = mood === "listening" || mood === "speaking";
  const lean = useTransform(() => m.gx.get() * 0.9 + (mood === "listening" ? 0.8 : 0));
  const stretch = useTransform(() => Math.max(-0.16, Math.min(0.16, -hopVel.get() * 0.0042)));
  const sx = useTransform(
    () => sxBase.get() * (1 - stretch.get() * 0.6 + squish.get() * 0.09) * (1 + breath.get() * 0.025),
  );
  const sy = useTransform(
    () =>
      syBase.get() *
      (1 + stretch.get() - squish.get() * 0.12) *
      (1 - breath.get() * 0.035) *
      (1 + (voice ? m.lvl.get() * 0.07 : 0)),
  );
  const body = useTransform(() => blobPath(sx.get(), sy.get(), lean.get()));
  const bodyY = useTransform(() => m.hop.get() * 0.95);

  // The face rides on the body: it follows the squash, the lean and the gaze.
  const faceY = useTransform(() => CY + RY - (RY - EYE_DY) * sy.get() + (m.lift.get() - m.hop.get()) * 0.5);
  const lean01 = useTransform(() => lean.get() * ((RY - EYE_DY) / (RY * 2)) + m.gx.get() * 0.85);
  const lx = useTransform(() => CX - EYE_DX * sx.get() + lean01.get());
  const rx = useTransform(() => CX + EYE_DX * sx.get() + lean01.get());
  const mouthX = useTransform(() => CX + lean01.get());
  const mouthY = useTransform(() => faceY.get() + 2.1);

  const arcs = m.arcL || m.arcR;
  const cheeks = mood === "happy" || m.showHearts || emote === "laugh" || emote === "boop" || emote === "wink";
  const error = mood === "error";
  const sleep = mood === "sleep";
  const dizzy = emote === "dizzy";
  const plainEyes = !m.pillsHidden && !error && !sleep && !dizzy;

  const mouthRy = useTransform(() =>
    mood === "speaking" ? 0.25 + m.lvl.get() * 1.5 : emote === "yawn" ? 1.7 : emote === "surprised" ? 0.95 : 0,
  );
  const mouthRx = useTransform(() => (emote === "yawn" ? 1.3 : emote === "surprised" ? 0.8 : 0.95));
  const openMouth = mood === "speaking" || emote === "yawn" || emote === "surprised";
  const smile = !openMouth && (mood === "happy" || emote === "laugh" || emote === "boop" || m.showHearts);
  const frown = !openMouth && (emote === "sad" || error);

  const cheekL = useTransform(() => lx.get() - 2.9);
  const cheekR = useTransform(() => rx.get() + 2.9);
  const cheekY = useTransform(() => faceY.get() + 2.2);
  const smileD = useTransform(() => {
    const x = mouthX.get();
    const y = mouthY.get() - 0.5;
    return `M${x - 1.5} ${y} Q${x - 0.75} ${y + 1.3} ${x} ${y + 0.2} Q${x + 0.75} ${y + 1.3} ${x + 1.5} ${y}`;
  });
  const frownD = useTransform(() => {
    const x = mouthX.get();
    const y = mouthY.get() + 0.4;
    return error
      ? `M${x - 1.6} ${y} q0.4 -0.6 0.8 0 t0.8 0 t0.8 0 t0.8 0`
      : `M${x - 1.3} ${y + 0.5} Q${x} ${y - 0.8} ${x + 1.3} ${y + 0.5}`;
  });
  const arcDL = useArcPath(lx, faceY);
  const arcDR = useArcPath(rx, faceY);
  const closedD = useTransform(() => {
    const y = faceY.get() + 0.2;
    const a = lx.get();
    const b = rx.get();
    return `M${a - 1.6} ${y} Q${a} ${y + 1.4} ${a + 1.6} ${y} M${b - 1.6} ${y} Q${b} ${y + 1.4} ${b + 1.6} ${y}`;
  });
  const crossD = useTransform(() => {
    const y = faceY.get();
    const a = lx.get();
    const b = rx.get();
    return `M${a - 1.2} ${y - 1.3} L${a + 1.1} ${y} L${a - 1.2} ${y + 1.3} M${b + 1.2} ${y - 1.3} L${b - 1.1} ${y} L${b + 1.2} ${y + 1.3}`;
  });
  const spiralD = useTransform(() => `${spiral(lx.get(), faceY.get())} ${spiral(rx.get(), faceY.get())}`);
  const heartD = useTransform(
    () =>
      `${shapePath((u) => heartPoint(u, lx.get(), faceY.get(), 2.3))} ${shapePath((u) => heartPoint(u, rx.get(), faceY.get(), 2.3))}`,
  );
  const starD = useTransform(
    () =>
      `${shapePath((u) => starPoint(u, lx.get(), faceY.get(), 2.7))} ${shapePath((u) => starPoint(u, rx.get(), faceY.get(), 2.7))}`,
  );
  const bodyFill = error ? "#ffe9e6" : BODY;

  return (
    <svg
      width={BOX_W * scale}
      height={BOX_H * scale}
      viewBox={VIEW_BOX}
      style={{ overflow: "visible", display: "block", pointerEvents: onBoop ? "auto" : undefined }}
      aria-hidden="true"
      onDoubleClick={onBoop}
    >
      <defs>
        <filter id={glowId} x="-40%" y="-60%" width="180%" height="220%">
          <feGaussianBlur in="SourceAlpha" stdDeviation="2.4" result="b" />
          <feFlood floodColor="#ffffff" floodOpacity="0.22" />
          <feComposite in2="b" operator="in" result="g" />
          <feMerge>
            <feMergeNode in="g" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
        </filter>
        <radialGradient id={shadeId} cx="0.36" cy="0.22" r="0.95">
          <stop offset="0" stopColor="#ffffff" stopOpacity="0.95" />
          <stop offset="0.55" stopColor="#ffffff" stopOpacity="0" />
          <stop offset="1" stopColor="#bdb6aa" stopOpacity="0.32" />
        </radialGradient>
      </defs>

      <motion.g
        style={{ y: bodyY, rotate: tilt, transformOrigin: `${CX}px ${CY + RY}px`, transformBox: "view-box" }}
        initial={false}
        animate={{ opacity: sleep ? 0.82 : 1 }}
        transition={{ duration: 0.4 }}
      >
        <motion.path d={body} fill={bodyFill} filter={`url(#${glowId})`} style={{ transition: "fill 300ms" }} />
        <motion.path d={body} fill={`url(#${shadeId})`} />

        {/* Cheeks */}
        <motion.g initial={false} animate={{ opacity: cheeks ? 0.85 : 0 }} transition={{ duration: 0.25 }}>
          <motion.ellipse cx={cheekL} cy={cheekY} rx={1.9} ry={1.05} fill="#ffa3b8" />
          <motion.ellipse cx={cheekR} cy={cheekY} rx={1.9} ry={1.05} fill="#ffa3b8" />
        </motion.g>

        {/* Plain eyes, or ^ ^ when smiling */}
        {plainEyes && (
          <motion.g style={{ opacity: m.life }}>
            <motion.g initial={false} animate={{ opacity: m.arcL ? 0 : 1 }} transition={{ duration: 0.1 }}>
              <Eye cx={lx} cy={faceY} h={m.hL} lid={m.lidL} tilt={m.tiltL} />
            </motion.g>
            <motion.g initial={false} animate={{ opacity: m.arcR ? 0 : 1 }} transition={{ duration: 0.1 }}>
              <Eye cx={rx} cy={faceY} h={m.hR} lid={m.lidR} tilt={m.tiltR} />
            </motion.g>
          </motion.g>
        )}
        {arcs && !m.pillsHidden && (
          <g stroke={INK} strokeWidth={0.95} strokeLinecap="round" fill="none">
            {m.arcL && <motion.path d={arcDL} />}
            {m.arcR && <motion.path d={arcDR} />}
          </g>
        )}
        {sleep && <motion.path d={closedD} stroke={INK} strokeWidth={0.8} strokeLinecap="round" fill="none" />}
        {error && (
          <motion.path
            d={crossD}
            stroke={INK}
            strokeWidth={0.85}
            strokeLinecap="round"
            strokeLinejoin="round"
            fill="none"
          />
        )}
        {dizzy && !error && !sleep && (
          <motion.path d={spiralD} stroke={INK} strokeWidth={0.55} strokeLinecap="round" fill="none" />
        )}
        {m.showHearts && (
          <motion.path
            d={heartD}
            fill="#ff4f7e"
            initial={{ scale: 0.4 }}
            animate={{ scale: [0.4, 1.25, 1, 1.12, 1] }}
            transition={{ duration: 0.8 }}
            style={{ transformOrigin: `${CX}px ${CY + EYE_DY}px`, transformBox: "view-box" }}
          />
        )}
        {m.showStars && (
          <motion.path
            d={starD}
            fill="#ffbf1f"
            stroke="#c98500"
            strokeWidth={0.3}
            initial={{ scale: 0.4, rotate: -30 }}
            animate={{ scale: [0.4, 1.3, 1], rotate: [-30, 10, 0] }}
            transition={{ duration: 0.7 }}
            style={{ transformOrigin: `${CX}px ${CY + EYE_DY}px`, transformBox: "view-box" }}
          />
        )}

        {/* Mouth */}
        {openMouth && <motion.ellipse cx={mouthX} cy={mouthY} rx={mouthRx} ry={mouthRy} fill="#3a1a22" />}
        {smile && <motion.path d={smileD} stroke={INK} strokeWidth={0.6} strokeLinecap="round" fill="none" />}
        {frown && <motion.path d={frownD} stroke={INK} strokeWidth={0.6} strokeLinecap="round" fill="none" />}
      </motion.g>

      {/* Sleep: little z's float up from the top right */}
      {sleep && !m.reduced && (
        <g fill="#f7f5f0" fontFamily="Onest Variable, sans-serif" fontWeight={700}>
          {[0, 1, 2].map((i) => (
            <motion.text
              key={i}
              x={CX + RX * 0.7 + i * 2.2}
              y={CY - RY * 0.4}
              fontSize={3 + i * 0.9}
              initial={{ opacity: 0, y: 0 }}
              animate={{ opacity: [0, 0.85, 0], y: [0, -5 - i * 2] }}
              transition={{ duration: 2.4, delay: i * 0.8, repeat: Infinity, repeatDelay: 0.2 }}
            >
              z
            </motion.text>
          ))}
        </g>
      )}

      <ActivityGlyph activity={activity} color="#f7f5f0" variant="soft" reduced={m.reduced} scale={scale} />
    </svg>
  );
}

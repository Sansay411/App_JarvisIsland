// Eyes of the plush heroes and the way their bodies move. An eye has a pupil
// that looks and a lid that really comes down over it; joy, sleep, trouble,
// hearts, stars and dizziness are drawn in its place. The body is a soft toy: it
// stretches as it jumps, squashes as it lands, leans while thinking. Idle,
// nothing runs between two blinks.

import { animate, type MotionValue, motion, useMotionValue, useSpring, useTransform, useVelocity } from "motion/react";
import { useEffect, useId } from "react";
import { heartPoint, starPoint } from "./CanvasFace";
import type { EyesProps } from "./types";
import { type FaceMotion, HEIGHT_FOR } from "./useFaceMotion";

export interface Body {
  sx: MotionValue<number>;
  sy: MotionValue<number>;
  y: MotionValue<number>;
  rotate: MotionValue<number>;
}

/** Posture of the whole character for its mood, sprung like jelly. */
export function useBody(props: EyesProps, m: FaceMotion): Body {
  const { mood, emote = null, emoteSeq = 0 } = props;
  const jelly = { stiffness: 260, damping: 12, mass: 0.6 };
  const tx = mood === "sleep" ? 1.08 : mood === "error" ? 1.04 : mood === "attentive" ? 0.98 : 1;
  const ty = mood === "sleep" ? 0.88 : mood === "error" ? 0.95 : mood === "attentive" ? 1.04 : 1;
  const lean = mood === "thinking" ? -8 : mood === "sleep" ? 6 : mood === "listening" ? 5 : 0;
  const baseX = useSpring(tx, jelly);
  const baseY = useSpring(ty, jelly);
  const tilt = useSpring(lean, { stiffness: 120, damping: 13 });
  const squish = useMotionValue(0);
  const breath = useMotionValue(0);

  useEffect(() => {
    baseX.set(tx);
    baseY.set(ty);
    tilt.set(lean);
  }, [tx, ty, lean, baseX, baseY, tilt]);

  useEffect(() => {
    if (m.reduced) return;
    if (emote === "boop" || emote === "laugh" || emote === "surprised" || emote === "wake") {
      animate(squish, [0, 1, -0.7, 0.45, -0.2, 0], { duration: 0.75, ease: "easeOut" });
    }
  }, [emote, emoteSeq, m.reduced, squish]);
  useEffect(() => {
    if (m.reduced || mood !== "happy") return;
    const c = animate(squish, [0, 0.6, -0.4, 0], { duration: 0.6, ease: "easeInOut", repeat: 2 });
    return () => c.stop();
  }, [mood, m.reduced, squish]);
  useEffect(() => {
    if (m.reduced || mood !== "sleep") {
      breath.set(0);
      return;
    }
    const c = animate(breath, [0, 1, 0], { duration: 3.8, ease: "easeInOut", repeat: Infinity });
    return () => c.stop();
  }, [mood, m.reduced, breath]);

  const velocity = useVelocity(m.hop);
  const voice = mood === "listening" || mood === "speaking";
  const stretch = useTransform(() => Math.max(-0.14, Math.min(0.14, -velocity.get() * 0.004)));
  const sx = useTransform(
    () => baseX.get() * (1 - stretch.get() * 0.6 + squish.get() * 0.09) * (1 + breath.get() * 0.02),
  );
  const sy = useTransform(
    () =>
      baseY.get() *
      (1 + stretch.get() - squish.get() * 0.12) *
      (1 - breath.get() * 0.03) *
      (1 + (voice ? m.lvl.get() * 0.08 : 0)),
  );
  const y = useTransform(() => m.hop.get() * 0.95);
  const rotate = useTransform(() => tilt.get() + m.gx.get() * 1.1);
  return { sx, sy, y, rotate };
}

function closedShape(at: (u: number) => [number, number], n = 40): string {
  let d = "";
  for (let i = 0; i <= n; i++) {
    const [x, y] = at(i / n);
    d += `${i === 0 ? "M" : "L"}${x.toFixed(2)} ${y.toFixed(2)}`;
  }
  return `${d}Z`;
}

function spiral(cx: number, cy: number, r: number): string {
  let d = "";
  for (let i = 0; i <= 28; i++) {
    const a = (i / 28) * Math.PI * 4.2;
    const k = (0.12 + (i / 28) * 0.88) * r;
    d += `${i === 0 ? "M" : "L"}${(cx + Math.cos(a) * k).toFixed(2)} ${(cy + Math.sin(a) * k).toFixed(2)}`;
  }
  return d;
}

/** An ellipse as a path, for the shape of an eye. */
function oval(x: number, y: number, rx: number, ry: number): string {
  return `M${x - rx} ${y}A${rx} ${ry} 0 1 1 ${x + rx} ${y}A${rx} ${ry} 0 1 1 ${x - rx} ${y}Z`;
}

const clamp = (v: number, k = 1) => Math.max(-k, Math.min(k, v));

export interface EyeSpec {
  /** Centre and half-size of the open eye. */
  x: number;
  y: number;
  rx: number;
  ry: number;
  white: string;
  ink: string;
  /** Skin of the lid, and the line a closed eye leaves on it. */
  lid: string;
  line: string;
  stroke?: number;
  /** Radius of the pupil, how far it travels. */
  pupil: number;
  look: number;
}

/** One eye: a pupil that looks, a lid that really comes down over it, and the
 *  drawn stand-ins for joy, sleep, trouble, hearts, stars and dizziness. */
export function Eye({ m, props, side, spec }: { m: FaceMotion; props: EyesProps; side: "L" | "R"; spec: EyeSpec }) {
  const { x, y, rx, ry, white, ink, lid, line, pupil, look, stroke = 1.1 } = spec;
  const id = useId().replace(/[^a-zA-Z0-9]/g, "");
  const { mood, emote = null } = props;
  const height = side === "L" ? m.hL : m.hR;
  const drop = side === "L" ? m.lidL : m.lidR;
  const slant = side === "L" ? m.tiltL : m.tiltR;
  const shape = oval(x, y, rx, ry);

  const px = useTransform(() => x + clamp(m.gx.get() / 2.4, 1.15) * look);
  const py = useTransform(() => y + clamp((m.lift.get() - m.hop.get()) / 2.4, 1.15) * look * 0.8);
  const lidD = useTransform(() => {
    const shut = 1 - Math.min(1, height.get() / HEIGHT_FOR.idle);
    const at = y - ry - 0.3 + shut * ry * 2.1 + drop.get() * ry * 1.1;
    const slope = Math.tan((slant.get() * Math.PI) / 180) * (rx + 1);
    const up = y - ry - 3;
    return `M${x - rx - 1} ${up}H${x + rx + 1}V${at + slope}Q${x} ${at + Math.min(1, shut * 3) * 0.7} ${x - rx - 1} ${at - slope}Z`;
  });
  const pr = useTransform(() => pupil * clamp(m.widen.get(), 1.2));
  const gx = useTransform(() => px.get() - pupil * 0.36);
  const gy = useTransform(() => py.get() - pupil * 0.4);

  const joy = side === "L" ? m.arcL : m.arcR;
  const error = mood === "error";
  const sleep = mood === "sleep";
  const dizzy = emote === "dizzy" && !error && !sleep;
  const shut = joy || error || sleep;
  const w = Math.min(rx, ry) * 0.92;
  const mark = joy
    ? `M${x - w} ${y + w * 0.45}Q${x} ${y - w * 1.15} ${x + w} ${y + w * 0.45}`
    : sleep
      ? `M${x - w} ${y}Q${x} ${y + w * 0.95} ${x + w} ${y}`
      : side === "L"
        ? `M${x - w * 0.6} ${y - w * 0.7}L${x + w * 0.6} ${y}L${x - w * 0.6} ${y + w * 0.7}`
        : `M${x + w * 0.6} ${y - w * 0.7}L${x - w * 0.6} ${y}L${x + w * 0.6} ${y + w * 0.7}`;

  return (
    <g>
      <clipPath id={`eye-${id}`}>
        <path d={shape} />
      </clipPath>
      {!shut && <path d={shape} fill={white} />}
      {!shut && (
        <g clipPath={`url(#eye-${id})`}>
          {dizzy ? (
            <motion.path
              d={spiral(x, y, w)}
              fill="none"
              stroke={ink}
              strokeWidth={stroke * 0.7}
              strokeLinecap="round"
              animate={{ rotate: 360 }}
              transition={{ duration: 0.9, ease: "linear", repeat: Infinity }}
              style={{ transformOrigin: `${x}px ${y}px`, transformBox: "view-box" }}
            />
          ) : m.showHearts || m.showStars ? (
            <motion.path
              d={closedShape((u) => (m.showHearts ? heartPoint(u, x, y, w * 1.05) : starPoint(u, x, y, w * 1.15)))}
              fill={m.showHearts ? "#ff3d5a" : "#ffb300"}
              animate={{ scale: [0.3, 1.2, 1, 1.12, 1] }}
              transition={{ duration: 0.8 }}
              style={{ transformOrigin: `${x}px ${y}px`, transformBox: "view-box" }}
            />
          ) : (
            <>
              <motion.circle cx={px} cy={py} r={pr} fill={ink} />
              <motion.circle cx={gx} cy={gy} r={Math.max(0.45, pupil * 0.3)} fill="#fff" />
            </>
          )}
          <motion.path d={lidD} fill={lid} />
        </g>
      )}
      {shut && (
        <path d={mark} fill="none" stroke={line} strokeWidth={stroke} strokeLinecap="round" strokeLinejoin="round" />
      )}
    </g>
  );
}

/** Little z's floating up from a sleeping face. */
export function Snores({ x, y, color }: { x: number; y: number; color: string }) {
  return (
    <g fill={color} fontFamily="Onest Variable, sans-serif" fontWeight={700}>
      {[0, 1, 2].map((i) => (
        <motion.text
          key={i}
          x={x + i * 2.2}
          y={y}
          fontSize={3 + i * 0.9}
          initial={{ opacity: 0, y: 0 }}
          animate={{ opacity: [0, 0.85, 0], y: [0, -5 - i * 2] }}
          transition={{ duration: 2.4, delay: i * 0.8, repeat: Infinity, repeatDelay: 0.2 }}
        >
          z
        </motion.text>
      ))}
    </g>
  );
}

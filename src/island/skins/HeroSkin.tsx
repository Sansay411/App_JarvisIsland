// The plush heroes: a felt toy rendered once (`art/*.webp`, no face on it) with
// a live face over it. Each blinks with its own lids, follows the pointer, talks
// with the voice and shows the same feelings as the drawn looks.

import { motion, useTransform } from "motion/react";
import { ActivityGlyph } from "./ActivityGlyph";
import cactus from "./art/cactus.webp";
import fox from "./art/fox.webp";
import moon from "./art/moon.webp";
import mushroom from "./art/mushroom.webp";
import octopus from "./art/octopus.webp";
import whale from "./art/whale.webp";
import { Eye, type EyeSpec, Snores, useBody } from "./eyes";
import type { EyesProps, SkinId } from "./types";
import { BOX_H, BOX_W, type FaceMotion, useFaceMotion } from "./useFaceMotion";

export type HeroId = Extract<SkinId, "octopus" | "cactus" | "mushroom" | "fox" | "whale" | "moon">;

/** Side of the square picture in face units, and one hundredth of it. */
const SIZE = 34;
const U = SIZE / 100;
const LEFT = (BOX_W - SIZE) / 2;
const TOP = (BOX_H - SIZE) / 2;
const INK = "#0d0b12";

interface Hero {
  src: string;
  /** Middle of the face, half the distance between the eyes, the mouth below
   *  them: in hundredths of the picture. */
  x: number;
  y: number;
  dx: number;
  mouth: number;
  /** Half-size of an eye; `bead` is a black shiny one, else white with a pupil. */
  r: [number, number];
  bead?: boolean;
  /** Felt under the face: the lids are made of it. */
  felt: string;
  cheek: string;
  nose?: boolean;
}

const HEROES: Record<HeroId, Hero> = {
  octopus: { src: octopus, x: 50, y: 37, dx: 11.5, mouth: 13, r: [6.8, 7.8], felt: "#7a1fc9", cheek: "#e05cff" },
  cactus: { src: cactus, x: 50, y: 48, dx: 10.5, mouth: 13, r: [6.2, 7.2], felt: "#1f7016", cheek: "#ff7fae" },
  mushroom: {
    src: mushroom,
    x: 50,
    y: 74,
    dx: 11.5,
    mouth: 9.5,
    r: [3.9, 6],
    bead: true,
    felt: "#e6dac5",
    cheek: "#ff8d85",
  },
  fox: { src: fox, x: 50, y: 53, dx: 16, mouth: 19, r: [6.4, 7.6], felt: "#e94a0b", cheek: "#ffb27d", nose: true },
  whale: { src: whale, x: 47.8, y: 53, dx: 14, mouth: 12, r: [6, 7], felt: "#1564dc", cheek: "#8fd0ff" },
  moon: { src: moon, x: 27.5, y: 47, dx: 8, mouth: 11, r: [3.6, 5.8], bead: true, felt: "#f2b705", cheek: "#ff9a4a" },
};

export function HeroSkin({ hero, ...props }: EyesProps & { hero: HeroId }) {
  const { mood, scale = 1, activity = null, onBoop } = props;
  const h = HEROES[hero];
  const m = useFaceMotion(props, { calmness: 0.85 });
  const body = useBody(props, m);
  const cx = BOX_W / 2;
  const floor = TOP + SIZE * 0.96;
  const transform = useTransform(
    () =>
      `translate(${cx} ${floor + body.y.get()}) rotate(${(body.rotate.get() * 0.8).toFixed(2)}) scale(${body.sx.get().toFixed(4)} ${body.sy.get().toFixed(4)}) translate(${-cx} ${-floor})`,
  );
  // The whole face slides a little after the look, as if the head turned.
  const face = useTransform(
    () => `translate(${(m.gx.get() * 0.32).toFixed(2)} ${((m.lift.get() - m.hop.get()) * 0.2).toFixed(2)})`,
  );
  const at = (px: number) => LEFT + px * U;
  const eye = (side: -1 | 1): EyeSpec => ({
    x: at(h.x + side * h.dx),
    y: TOP + h.y * U,
    rx: h.r[0] * U,
    ry: h.r[1] * U,
    white: h.bead ? INK : "#ffffff",
    ink: INK,
    lid: h.felt,
    line: INK,
    pupil: h.r[0] * U * (h.bead ? 0.95 : 0.66),
    look: h.bead ? 0.3 : 0.62,
    stroke: 1.05,
  });

  return (
    <svg
      width={BOX_W * scale}
      height={BOX_H * scale}
      viewBox={`0 0 ${BOX_W} ${BOX_H}`}
      style={{ overflow: "visible", display: "block", pointerEvents: onBoop ? "auto" : undefined }}
      aria-hidden="true"
      onDoubleClick={onBoop}
    >
      <motion.g transform={transform}>
        {hero === "whale" && <Spout props={props} m={m} />}
        <image href={h.src} x={LEFT} y={TOP} width={SIZE} height={SIZE} />
        <motion.g transform={face}>
          <Cheeks hero={h} props={props} m={m} />
          <Eye m={m} props={props} side="L" spec={eye(-1)} />
          <Eye m={m} props={props} side="R" spec={eye(1)} />
          <Mouth hero={h} props={props} m={m} />
        </motion.g>
        {hero === "octopus" && <Hum props={props} m={m} />}
      </motion.g>
      {mood === "sleep" && !m.reduced && <Snores x={cx + SIZE * 0.36} y={TOP + SIZE * 0.2} color="#f2f6ff" />}
      <ActivityGlyph activity={activity} color="#e6f4ff" variant="soft" reduced={m.reduced} scale={scale} />
    </svg>
  );
}

interface Part {
  props: EyesProps;
  m: FaceMotion;
}

const glad = ({ props, m }: Part) =>
  props.mood === "happy" || m.showHearts || props.emote === "laugh" || props.emote === "boop";

function Cheeks({ hero, props, m }: Part & { hero: Hero }) {
  const y = TOP + (hero.y + hero.r[1] * 1.15) * U;
  const x = (side: number) => LEFT + (hero.x + side * (hero.dx + hero.r[0] * 1.15)) * U;
  return (
    <motion.g
      initial={false}
      animate={{ opacity: glad({ props, m }) ? 0.85 : 0 }}
      transition={{ duration: 0.25 }}
      fill={hero.cheek}
    >
      <ellipse cx={x(-1)} cy={y} rx={1.5} ry={0.85} />
      <ellipse cx={x(1)} cy={y} rx={1.5} ry={0.85} />
    </motion.g>
  );
}

/** Closed it is a short calm line, with the voice it opens and shows a tongue. */
function Mouth({ hero, props, m }: Part & { hero: Hero }) {
  const { mood, emote = null } = props;
  const x = LEFT + hero.x * U;
  const y = TOP + (hero.y + hero.mouth) * U;
  const happy = glad({ props, m });
  const upset = mood === "error" || emote === "sad";
  const open = useTransform(() =>
    mood === "speaking" ? m.lvl.get() * 3.2 : emote === "yawn" ? 2.6 : emote === "surprised" ? 1.7 : happy ? 1.5 : 0,
  );
  const w = happy ? 2 : 1.35;
  const line = useTransform(() => {
    const o = open.get();
    const bend = upset ? -1.1 : 0.9;
    return `M${x - w} ${y}Q${x} ${y + bend - o * 0.1} ${x + w} ${y}Q${x} ${y + bend + o * 1.7} ${x - w} ${y}Z`;
  });
  const tongue = useTransform(open, [0.9, 1.6], [0, 1]);
  const tongueY = useTransform(() => y + open.get() * 0.72);
  return (
    <>
      {hero.nose && (
        <path
          d={`M${x - 1.5} ${y - 2.9}Q${x} ${y - 3.7} ${x + 1.5} ${y - 2.9}Q${x + 0.8} ${y - 1.3} ${x} ${y - 1.1}Q${x - 0.8} ${y - 1.3} ${x - 1.5} ${y - 2.9}Z`}
          fill={INK}
        />
      )}
      <motion.path d={line} fill={INK} stroke={INK} strokeWidth={0.75} strokeLinecap="round" strokeLinejoin="round" />
      <motion.ellipse cx={x} cy={tongueY} rx={w * 0.42} ry={0.45} fill="#ff6b81" style={{ opacity: tongue }} />
    </>
  );
}

/** The whale speaks with a fountain. */
function Spout({ props, m }: Part) {
  const voice = props.mood === "speaking" || props.mood === "listening";
  const h = useTransform(() => (voice ? m.lvl.get() * 6.5 : glad({ props, m }) ? 4 : 0));
  const x = LEFT + 45 * U;
  const y = TOP + 27 * U;
  const water = useTransform(() => {
    const t = y - h.get();
    const w = 1 + h.get() * 0.45;
    return `M${x} ${y}V${t}M${x} ${t}Q${x - w} ${t - 1.8} ${x - w - 0.7} ${t + 1.4}M${x} ${t}Q${x + w} ${t - 1.8} ${x + w + 0.7} ${t + 1.4}`;
  });
  const wet = useTransform(h, [0.2, 1.4], [0, 1]);
  return (
    <motion.path
      d={water}
      fill="none"
      stroke="#a9dcff"
      strokeWidth={1.35}
      strokeLinecap="round"
      style={{ opacity: wet }}
    />
  );
}

/** Sound at the headphones of the octopus while he listens. */
function Hum({ props, m }: Part) {
  const hears = props.mood === "listening" || props.bob;
  const near = useTransform(() => (hears ? 0.35 + m.lvl.get() : 0));
  const far = useTransform(() => (hears ? Math.max(0, m.lvl.get() * 1.6 - 0.2) : 0));
  const y = TOP + 43 * U;
  const wave = (out: number, r: number) =>
    `M${LEFT + 3 * U - out} ${y - r}Q${LEFT + 3 * U - out - r * 0.6} ${y} ${LEFT + 3 * U - out} ${y + r}M${LEFT + 97 * U + out} ${y - r}Q${LEFT + 97 * U + out + r * 0.6} ${y} ${LEFT + 97 * U + out} ${y + r}`;
  return (
    <g fill="none" stroke="#d9b3ff" strokeWidth={0.9} strokeLinecap="round">
      <motion.path d={wave(0.6, 1.7)} style={{ opacity: near }} />
      <motion.path d={wave(2.4, 2.8)} style={{ opacity: far }} />
    </g>
  );
}

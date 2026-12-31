import { invoke } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { JarvisFace } from "../island/skins/JarvisFace";
import { hasTauri } from "../lib/workspace-ipc";
import { easeOut, instant } from "../styles/motion";
import type { Point2D } from "./types";

/** The pill stands this high over the lower edge and gives this much room. */
const LOW = 190;
const HALF = 260;

/** Where JARVIS works under the pill, the pill steps up: his own click must
 * never land on the stop button, and the user has to see the place. */
export function inTheWay(at: Point2D | null, viewport: { width: number; height: number }): boolean {
  return at !== null && at.y > viewport.height - LOW && Math.abs(at.x - viewport.width / 2) < HALF;
}

/** The native side speaks in the first person, the pill about him. */
const ABOUT_HIM: Record<string, string> = {
  Прокрутка: "Прокручивает",
  Печатаю: "Печатает",
  Ввожу: "Вводит",
  Вставляю: "Вставляет",
  Открываю: "Открывает",
  Работаю: "Работает",
};
/** The same with a name after it: «Ищу «Сохранить»». */
const WITH_NAME: [string, string][] = [
  ["Ищу «", "Ищет «"],
  ["Жду «", "Ждёт «"],
];

/** What the pill says: the thing under the cursor, or what the hands do. */
export function doingLine(label: string | null | undefined, typing: boolean): string {
  const said = label?.trim() ?? "";
  if (said === "") return typing ? "Печатает" : "Работает";
  const named = WITH_NAME.find(([mine]) => said.startsWith(mine));
  if (named) return named[1] + said.slice(named[0].length);
  return ABOUT_HIM[said] ?? (typing ? `Нажимает ${said}` : said);
}

export const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

/** Seconds at the controls, from the moment the pill came up. */
function useSeconds(): number {
  const [s, setS] = useState(0);
  useEffect(() => {
    const t0 = Date.now();
    const t = window.setInterval(() => setS(Math.floor((Date.now() - t0) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, []);
  return s;
}

function Pill({ typing, label, reducedMotion }: { typing: boolean; label?: string | null; reducedMotion: boolean }) {
  const seconds = useSeconds();
  const [stopping, setStopping] = useState(false);
  const stop = () => {
    if (stopping || !hasTauri()) return;
    setStopping(true);
    void invoke("overlay_stop_control")
      .catch(console.error)
      .finally(() => setStopping(false));
  };
  const doing = doingLine(label, typing);
  return (
    <>
      <span className="ov-control-face" aria-hidden="true">
        <JarvisFace mood="attentive" activity={typing ? "type" : null} scale={1.35} />
      </span>
      <span className="ov-control-text">
        <span className="ov-control-doing" role="status">
          <AnimatePresence initial={false}>
            <motion.strong
              key={doing}
              initial={reducedMotion ? { opacity: 0 } : { opacity: 0, y: 9 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: -9 }}
              transition={reducedMotion ? instant : { duration: 0.2, ease: easeOut }}
            >
              {doing}
            </motion.strong>
          </AnimatePresence>
        </span>
        <span className="ov-control-time">За компьютером {clock(seconds)}</span>
      </span>
      <button
        type="button"
        className="ov-control-stop"
        data-overlay-interactive=""
        aria-label="Остановить Джарвиса (Esc)"
        disabled={stopping}
        onClick={stop}
      >
        <i aria-hidden="true" />
        Стоп
        <kbd>Esc</kbd>
      </button>
    </>
  );
}

/**
 * Shown while JARVIS works with the mouse and keyboard: a black pill, like the
 * island, with his face, what he is doing, for how long, and a stop button (Esc
 * does the same). No line around the screen: the owner had it removed.
 */
export function ControlFrame({
  active,
  typing,
  label,
  aside = false,
  reducedMotion,
}: {
  active: boolean;
  typing: boolean;
  /** What is under the cursor: the name of a button, «Прокрутка». */
  label?: string | null;
  aside?: boolean;
  reducedMotion: boolean;
}) {
  return (
    <AnimatePresence>
      {active ? (
        <motion.div
          key="control"
          className="ov-pill ov-control"
          initial={reducedMotion ? { opacity: 0 } : { opacity: 0, y: 26, scale: 0.92 }}
          animate={{ opacity: 1, y: aside ? -LOW : 0, scale: 1 }}
          exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: 16, scale: 0.96 }}
          transition={
            reducedMotion
              ? instant
              : { type: "spring", stiffness: 330, damping: 27, mass: 0.8, opacity: { duration: 0.2, ease: easeOut } }
          }
        >
          <Pill typing={typing} label={label} reducedMotion={reducedMotion} />
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}

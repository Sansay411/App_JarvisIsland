import { AnimatePresence, motion } from "motion/react";
import { easeOut, instant } from "../styles/motion";

/**
 * Shown while JARVIS works with the mouse and keyboard: a soft light along
 * the screen edge and one line on how to stop it. The user always knows who
 * is moving the cursor.
 */
export function ControlFrame({
  active,
  typing,
  reducedMotion,
}: {
  active: boolean;
  typing: boolean;
  reducedMotion: boolean;
}) {
  return (
    <AnimatePresence>
      {active ? (
        <motion.div
          key="control"
          className="ov-control"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={reducedMotion ? instant : { duration: 0.32, ease: easeOut }}
        >
          <div className="ov-control-edge" aria-hidden="true" />
          <motion.div
            className="ov-control-pill"
            role="status"
            initial={reducedMotion ? false : { y: 18, scale: 0.96 }}
            animate={{ y: 0, scale: 1 }}
            exit={reducedMotion ? undefined : { y: 12, scale: 0.98 }}
            transition={reducedMotion ? instant : { type: "spring", stiffness: 380, damping: 30, mass: 0.7 }}
          >
            <span className="ov-control-live" aria-hidden="true" />
            <span>{typing ? "Джарвис печатает" : "Джарвис управляет компьютером"}</span>
            <span className="ov-control-sep" aria-hidden="true" />
            <kbd className="ov-kbd">Esc</kbd>
            <span className="ov-control-stop">остановить</span>
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}

import { invoke } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";
import { hasTauri } from "../lib/workspace-ipc";
import { countOf } from "../settings/recipesModel";
import { easeOut, instant } from "../styles/motion";

/**
 * On screen for as long as JARVIS watches the user's hands: nobody is ever
 * recorded without seeing it, and it ends with one click.
 */
export function RecordingPill({ steps, reducedMotion }: { steps: number | null; reducedMotion: boolean }) {
  const [ending, setEnding] = useState(false);
  const end = (command: "recipe_record_stop" | "recipe_record_cancel") => {
    if (ending || !hasTauri()) return;
    setEnding(true);
    void invoke(command)
      .catch(console.error)
      .finally(() => setEnding(false));
  };
  return (
    <AnimatePresence>
      {steps === null ? null : (
        <motion.div
          key="recording"
          className="ov-pill ov-recording"
          role="status"
          initial={reducedMotion ? { opacity: 0 } : { opacity: 0, y: 18 }}
          animate={{ opacity: 1, y: 0 }}
          exit={reducedMotion ? { opacity: 0 } : { opacity: 0, y: 12 }}
          transition={reducedMotion ? instant : { duration: 0.24, ease: easeOut }}
        >
          <span className="ov-recording-dot" aria-hidden="true" />
          <span className="ov-recording-text">
            <strong>{steps === 0 ? "Показывай, я запоминаю" : "Запоминаю"}</strong>
            <span>{steps === 0 ? "Пароли не записываю" : countOf(steps)}</span>
          </span>
          <button
            type="button"
            className="ov-pill-btn"
            data-overlay-interactive=""
            disabled={ending}
            onClick={() => end("recipe_record_cancel")}
          >
            Отмена
          </button>
          <button
            type="button"
            className="ov-pill-btn is-main"
            data-overlay-interactive=""
            disabled={ending}
            onClick={() => end("recipe_record_stop")}
          >
            {ending ? "Сохраняю" : "Готово"}
          </button>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

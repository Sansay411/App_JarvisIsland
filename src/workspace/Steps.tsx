// What JARVIS does about a request, the way a person would tell it: one line
// that says what is going on, a thread with the steps under it and the screen
// as he saw it last. Used by the chat and by the talk on the island.

import { AnimatePresence, motion } from "motion/react";
import { memo, useState } from "react";
import type { AgentPhase } from "../lib/agent-types";
import type { ChatItem } from "../store/agent";
import { usePrefs } from "../store/prefs";
import { useInterfaceReducedMotion } from "../styles/motion";
import { Icon } from "../ui/Icon";
import { ToolRow } from "./ToolRow";
import { WsIcon } from "./WorkspaceIcons";
import "./thread.css";

export type ToolItem = Extract<ChatItem, { kind: "tool" }>;
export type ThreadRow = { kind: "item"; item: ChatItem } | { kind: "tools"; id: string; tools: ToolItem[] };

/** Consecutive steps become one thread. A step that waits for permission or
 *  carries an explanation card stays on its own. */
export function groupRows(items: readonly ChatItem[]): ThreadRow[] {
  const rows: ThreadRow[] = [];
  let run: ToolItem[] = [];
  const flush = () => {
    if (run.length > 0) rows.push({ kind: "tools", id: run[0]!.id, tools: run });
    run = [];
  };
  for (const it of items) {
    const card = it.kind === "tool" && it.status === "ok" && (it.tool === "explain_card" || it.card !== undefined);
    if (it.kind === "tool" && it.status !== "awaiting" && !card) {
      run.push(it);
      continue;
    }
    flush();
    rows.push({ kind: "item", item: it });
  }
  flush();
  return rows;
}

/** Whether the thinking line has to stand after `rows`: he is busy, and
 *  nothing on the screen says so yet. */
export function needsThinking(rows: readonly ThreadRow[]): boolean {
  const last = rows.at(-1);
  if (!last) return true;
  if (last.kind === "tools") return false;
  const it = last.item;
  if (it.kind === "assistant") return !it.streaming;
  return !(it.kind === "tool" && it.status === "awaiting");
}

export function plural(n: number, one: string, few: string, many: string): string {
  const d = n % 10;
  const h = n % 100;
  if (d === 1 && h !== 11) return one;
  if (d >= 2 && d <= 4 && (h < 12 || h > 14)) return few;
  return many;
}

const LIVE_LABEL: Record<AgentPhase, string> = {
  thinking: "Думаю",
  acting: "Делаю",
  verifying: "Проверяю",
};

export function liveLabel(phase: AgentPhase | null, waitLeft = 0): string {
  return waitLeft > 0 ? `Жду лимит, ${waitLeft} с` : LIVE_LABEL[phase ?? "thinking"];
}

function doneLabel(tools: readonly ToolItem[]): string {
  const failed = tools.filter((t) => t.status === "failed").length;
  const steps = `${tools.length} ${plural(tools.length, "шаг", "шага", "шагов")}`;
  return failed > 0 ? `${steps}, не вышло: ${failed}` : steps;
}

/** Three dots of the thinking line: they jump one after another. */
export function Dots({ live }: { live: boolean }) {
  return (
    <span className={`th-dots${live ? " is-live" : ""}`} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  );
}

/** The screen as he saw it after his last step. */
export function ScreenShot({ src, live }: { src: string; live: boolean }) {
  const [big, setBig] = useState(false);
  return (
    <button
      type="button"
      className={`th-shot${live ? " is-live" : ""}${big ? " is-big" : ""}`}
      aria-expanded={big}
      aria-label={big ? "Уменьшить снимок экрана" : "Увеличить снимок экрана"}
      onClick={() => setBig((v) => !v)}
    >
      <img src={src} alt="Экран, каким его видит Джарвис" draggable={false} />
      <span className="th-shot-key" aria-hidden="true">
        <WsIcon name={big ? "shrink" : "expand"} size={14} />
      </span>
    </button>
  );
}

export const Steps = memo(
  function Steps({
    tools,
    live = false,
    phase = null,
    waitLeft = 0,
    last = 0,
  }: {
    tools: readonly ToolItem[];
    /** The turn is still going and this is where it is. */
    live?: boolean;
    phase?: AgentPhase | null;
    waitLeft?: number;
    /** Show only so many newest steps until asked for all (0: all). */
    last?: number;
  }) {
    const [picked, setPicked] = useState<boolean | null>(null);
    const reduced = useInterfaceReducedMotion(usePrefs((s) => s.reduceMotion));
    const open = picked ?? live;
    const shown = last > 0 && picked === null ? tools.slice(-last) : tools;
    const preview = tools.findLast((t) => t.preview)?.preview;
    return (
      <div className={`th${live ? " is-live" : ""}`}>
        <button
          type="button"
          className="th-head"
          aria-expanded={open}
          disabled={tools.length === 0}
          onClick={() => setPicked(!open)}
        >
          <Dots live={live} />
          <span className={live ? "th-label is-shimmer" : "th-label"}>
            {live ? liveLabel(phase, waitLeft) : doneLabel(tools)}
          </span>
          {tools.length > 0 && (
            <span className={`th-chevron${open ? " is-open" : ""}`} aria-hidden="true">
              <Icon name="chevron" size={12} />
            </span>
          )}
        </button>
        <AnimatePresence initial={false}>
          {open && shown.length > 0 && (
            <motion.div
              className="th-list"
              initial={reduced ? false : { height: 0, opacity: 0 }}
              animate={{ height: "auto", opacity: 1 }}
              exit={reduced ? { opacity: 0, transition: { duration: 0 } } : { height: 0, opacity: 0 }}
              transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
            >
              {shown.map((t) => (
                <ToolRow key={t.id} item={t} />
              ))}
            </motion.div>
          )}
        </AnimatePresence>
        {preview && <ScreenShot src={preview} live={live} />}
      </div>
    );
  },
  (a, b) =>
    a.live === b.live &&
    a.phase === b.phase &&
    a.waitLeft === b.waitLeft &&
    a.last === b.last &&
    a.tools.length === b.tools.length &&
    a.tools.every((t, i) => t === b.tools[i]),
);

/** The user's words; «@окно» is set in bold, as it was picked. */
export function Words({ text }: { text: string }) {
  const parts = text.split(/(@[\p{L}\p{N}][^\s,;!?]*)/gu);
  return (
    <>
      {parts.map((p, i) =>
        // biome-ignore lint/suspicious/noArrayIndexKey: pieces of one fixed string
        p.startsWith("@") && p.length > 1 ? <strong key={i}>{p}</strong> : p,
      )}
    </>
  );
}

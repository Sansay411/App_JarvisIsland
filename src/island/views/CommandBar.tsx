// One line under «Обзор»: say what to do in words. The keyboard goes back to the
// window the user was in before anything runs, so scrolling, clicking and keys
// land there. The answer stays in the same line.

import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { ipc, isTauri } from "../../lib/ipc";
import { useAgent } from "../../store/agent";
import { islandInputHandlers, useIsland } from "../../store/island";
import { Icon, type IconName } from "../../ui/Icon";
import { plainReply, replySince } from "./commandReply";

/** Where the chat stood when the last command went out; kept while the island
 *  is closed, so the answer is there on the next hover. */
const useCommand = create<{ from: number | null }>(() => ({ from: null }));

/** Visual QA: show the answer that follows position `from`. */
export const showCommandReply = (from: number) => useCommand.setState({ from });

const QUICK: Array<{ label: string; command: string; icon: IconName; title: string }> = [
  { label: "Номера", command: "покажи номера", icon: "grid", title: "Пронумеровать кнопки в окне" },
  { label: "Снимок", command: "сделай скриншот", icon: "area", title: "Снимок окна в буфер обмена" },
];

/** How long a finished answer stays on the line. */
const ANSWER_MS = 12_000;

async function run(command: string) {
  const value = command.trim();
  if (!value || useAgent.getState().activeTurn) return;
  const island = useIsland.getState();
  // Give the keyboard back first: keys and clicks must reach the user's window.
  await ipc.island.endInput(true).catch(() => {});
  useIsland.setState({ inputFocused: false, hovered: isTauri() ? island.pointerInside : true });
  useCommand.setState({ from: useAgent.getState().items.length });
  await useAgent.getState().send(value, []);
}

export function CommandBar() {
  const [text, setText] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const busy = useAgent((s) => s.activeTurn !== null);
  const awaiting = useAgent((s) => s.awaitingCount > 0);
  const action = useAgent((s) => s.runningTool?.title ?? null);
  const from = useCommand((s) => s.from);
  const reply = useAgent((s) => (from === null ? null : replySince(s.items, from)));
  const cancel = useAgent((s) => s.cancel);
  const handlers = islandInputHandlers();

  const answered = !busy && reply !== null;
  useEffect(() => {
    if (!answered) return;
    const t = window.setTimeout(() => useCommand.setState({ from: null }), ANSWER_MS);
    return () => window.clearTimeout(t);
  }, [answered, reply]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const value = text;
    if (!value.trim() || busy) return;
    setText("");
    input.current?.blur();
    void run(value);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Escape") return;
    setText("");
    input.current?.blur();
  };

  const openChat = () => useIsland.setState({ workspaceOpen: true });
  const status = awaiting ? "Нужно подтверждение" : busy ? (action ?? "Думаю…") : reply ? plainReply(reply) : "";

  return (
    <form className={`command-bar${busy ? " is-busy" : ""}${awaiting ? " is-waiting" : ""}`} onSubmit={submit}>
      <Icon name="spark" size={13} className="command-mark" />
      <input
        ref={input}
        className="command-input"
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          if (from !== null && !busy) useCommand.setState({ from: null });
        }}
        onKeyDown={onKeyDown}
        onFocus={handlers.onFocus}
        onBlur={handlers.onBlur}
        placeholder={status ? "" : "Что сделать? «прокрути вниз», «открой Телеграм»"}
        aria-label="Команда Джарвису"
        spellCheck={false}
        autoComplete="off"
      />
      {status && !text && (
        <button type="button" className="command-status" title={status} onClick={openChat} aria-live="polite">
          {status}
        </button>
      )}
      {busy ? (
        <button type="button" className="command-btn" aria-label="Остановить" onClick={() => void cancel()}>
          <Icon name="stop" size={12} />
          <span>Стоп</span>
        </button>
      ) : text.trim() ? (
        <button type="submit" className="command-btn is-go" aria-label="Выполнить">
          <Icon name="send" size={13} />
        </button>
      ) : (
        QUICK.map((q) => (
          <button
            key={q.label}
            type="button"
            className="command-btn"
            title={q.title}
            onClick={() => void run(q.command)}
          >
            <Icon name={q.icon} size={12} />
            <span>{q.label}</span>
          </button>
        ))
      )}
    </form>
  );
}
